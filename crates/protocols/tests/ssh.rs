//! Against real OpenSSH servers: run with `scripts/test-ssh.sh`.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use sshh_core::{
    AuthMethod, Credentials, Database, Forward, ForwardKind, HostKind, Id, Identity, Owner,
    Protocol, Secret, SecretKind, SessionData, Trust,
};
use sshh_protocols::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

struct TestUi {
    accept: bool,
    answer: Option<&'static str>,
    confirmations: AtomicUsize,
}

impl TestUi {
    fn new(accept: bool, answer: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            accept,
            answer,
            confirmations: AtomicUsize::new(0),
        })
    }
}

impl Ui for TestUi {
    fn confirm_host(&self, _: HostQuestion) -> BoxFuture<'_, bool> {
        self.confirmations.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { self.accept })
    }
    fn ask(&self, _: Prompt) -> BoxFuture<'_, Option<Secret>> {
        Box::pin(async move { self.answer.map(Secret::new) })
    }
}

fn port() -> u16 {
    std::env::var("SSHH_TEST_SSH_PORT")
        .expect("usa scripts/test-ssh.sh")
        .parse()
        .unwrap()
}

fn keys() -> PathBuf {
    std::env::var("SSHH_TEST_KEYS").unwrap().into()
}

fn database() -> SharedDb {
    let mut db = Database::open_in_memory().unwrap();
    db.create_vault(&Secret::new("integration test vault"))
        .unwrap();
    Arc::new(Mutex::new(db))
}

fn add(db: &SharedDb, name: &str, identity: Identity, jump: Option<Id>) -> Id {
    let mut data = SessionData::new(name, Protocol::Ssh, "127.0.0.1");
    data.port = port();
    if jump.is_some() {
        data.host = "inner".into();
        data.port = 22;
    }
    data.credentials = Credentials::Custom(identity);
    data.jump_id = jump;
    lock(db).create_session(&data).unwrap()
}

fn identity(auth: AuthMethod) -> Identity {
    Identity {
        username: "tester".into(),
        auth,
        ..Default::default()
    }
}

fn password_session(db: &SharedDb, name: &str, password: &str, jump: Option<Id>) -> Id {
    let id = add(db, name, identity(AuthMethod::Password), jump);
    lock(db)
        .set_secret(
            Owner::Session(id),
            SecretKind::Password,
            &Secret::new(password),
        )
        .unwrap();
    id
}

async fn connect(db: &SharedDb, ui: &Arc<TestUi>, id: Id) -> Result<Connection> {
    let plan = Plan::prepare(&lock(db), id, &[])?;
    let context = Context {
        db: db.clone(),
        ui: ui.clone(),
        cols: 91,
        rows: 33,
    };
    connector(plan.protocol).connect(plan, context).await
}

/// Reads output until `needle` shows up.
async fn expect(connection: &mut Connection, needle: &str) -> String {
    let mut text = String::new();
    let wait = async {
        while let Some(event) = connection.events.recv().await {
            match event {
                Event::Output(data) => text.push_str(&String::from_utf8_lossy(&data)),
                Event::Notice(n) => text.push_str(&n),
                Event::Lost => text.push_str("[lost]"),
                Event::Closed(_) => break,
            }
            if text.contains(needle) {
                return;
            }
        }
        panic!("closed before {needle:?}: {text}");
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .unwrap_or_else(|_| panic!("timeout waiting for {needle:?}"));
    text
}

async fn run(connection: &Connection, line: &str) {
    let data = Command::Data(format!("{line}\n").into_bytes());
    connection.commands.send(data).await.unwrap();
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn password_shell_resize_exit_and_host_key_memory() {
    let db = database();
    let ui = TestUi::new(true, None);
    let id = password_session(&db, "a", "test-password", None);
    let mut c = connect(&db, &ui, id).await.unwrap();
    run(&c, "stty size; echo done-$((40+2))").await;
    assert!(expect(&mut c, "done-42").await.contains("33 91"));
    c.commands
        .send(Command::Resize { cols: 70, rows: 20 })
        .await
        .unwrap();
    run(&c, "stty size").await;
    expect(&mut c, "20 70").await;
    run(&c, "exit 3").await;
    let status = loop {
        match c.events.recv().await {
            Some(Event::Closed(status)) => break status,
            Some(_) => {}
            None => panic!("no close event"),
        }
    };
    assert_eq!(status, Some(3));
    connect(&db, &ui, id).await.unwrap();
    assert_eq!(
        ui.confirmations.load(Ordering::SeqCst),
        1,
        "asked only once"
    );
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn refused_and_changed_host_keys_block_the_connection() {
    let db = database();
    let id = password_session(&db, "a", "test-password", None);
    let refused = connect(&db, &TestUi::new(false, None), id).await;
    assert!(matches!(refused, Err(Error::HostRejected(_))));

    let other = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    lock(&db)
        .trust_host(HostKind::Ssh, "127.0.0.1", port(), other)
        .unwrap();
    let ui = TestUi::new(true, None);
    let changed = connect(&db, &ui, id).await;
    assert!(matches!(changed, Err(Error::HostKeyChanged { .. })));
    assert_eq!(
        ui.confirmations.load(Ordering::SeqCst),
        0,
        "no way to accept"
    );
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn wrong_password_and_cancelled_prompt() {
    let db = database();
    let ui = TestUi::new(true, None);
    let id = password_session(&db, "a", "nope", None);
    assert!(matches!(
        connect(&db, &ui, id).await,
        Err(Error::AuthFailed(_))
    ));
    let id = add(&db, "b", identity(AuthMethod::Password), None);
    assert!(matches!(connect(&db, &ui, id).await, Err(Error::Cancelled)));
    let typed = TestUi::new(true, Some("test-password"));
    connect(&db, &typed, id).await.unwrap();
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn key_file_stored_key_and_agent() {
    let db = database();
    let ui = TestUi::new(true, None);

    let mut with_file = identity(AuthMethod::KeyFile);
    with_file.key_path = Some(keys().join("id_locked"));
    let id = add(&db, "rsa-file", with_file, None);
    lock(&db)
        .set_secret(
            Owner::Session(id),
            SecretKind::KeyPassphrase,
            &Secret::new("test-passphrase"),
        )
        .unwrap();
    connect(&db, &ui, id).await.expect("encrypted RSA key file");

    let id = add(&db, "stored", identity(AuthMethod::StoredKey), None);
    let pem = std::fs::read_to_string(keys().join("id_plain")).unwrap();
    lock(&db)
        .set_secret(
            Owner::Session(id),
            SecretKind::PrivateKey,
            &Secret::new(pem),
        )
        .unwrap();
    connect(&db, &ui, id)
        .await
        .expect("key stored in the vault");

    let id = add(&db, "agent", identity(AuthMethod::Agent), None);
    connect(&db, &ui, id).await.expect("ssh-agent");
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn jump_host() {
    let db = database();
    let ui = TestUi::new(true, None);
    let bastion = password_session(&db, "bastion", "test-password", None);
    let inner = password_session(&db, "inner", "test-password", Some(bastion));
    let mut c = connect(&db, &ui, inner).await.unwrap();
    run(&c, "echo on-$(hostname)-done").await;
    expect(&mut c, "-done").await;
    assert_eq!(ui.confirmations.load(Ordering::SeqCst), 2, "one per host");
    // The inner host is remembered together with the way to reach it.
    let stored = format!("inner via 127.0.0.1:{}", port());
    let known = |name: &str| {
        lock(&db)
            .check_host(HostKind::Ssh, name, 22, "other")
            .unwrap()
    };
    assert!(matches!(known(&stored), Trust::Changed { .. }));
    assert_eq!(known("inner"), Trust::Unknown);
    assert!(lock(&db).forget_host(HostKind::Ssh, "inner", 22).unwrap());
    assert_eq!(known(&stored), Trust::Unknown);
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh (takes 30 s)"]
async fn silent_server_times_out() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let silent = listener.local_addr().unwrap().port();
    let db = database();
    let mut data = SessionData::new("mute", Protocol::Ssh, "127.0.0.1");
    data.port = silent;
    let id = lock(&db).create_session(&data).unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(45),
        connect(&db, &TestUi::new(true, None), id),
    )
    .await
    .expect("no time limit on the handshake");
    assert!(matches!(result, Err(Error::Timeout(_))));
}

/// Asks the tunnel for `host`, as the web view does, and returns the SOCKS status and stream.
async fn socks(port: u16, host: &str, to: u16) -> (u8, TcpStream) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(&[5, 1, 0]).await.unwrap();
    stream.read_exact(&mut [0; 2]).await.unwrap();
    let mut request = vec![5, 1, 0, 3, host.len() as u8];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&to.to_be_bytes());
    stream.write_all(&request).await.unwrap();
    let mut reply = [0; 10];
    stream.read_exact(&mut reply).await.unwrap();
    (reply[1], stream)
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn a_web_page_is_reached_through_a_host_and_nothing_else_is() {
    let db = database();
    let bastion = password_session(&db, "bastion", "test-password", None);
    let mut page = SessionData::new("router", Protocol::Web, "http://inner:22/admin");
    page.port = 0;
    page.jump_id = Some(bastion);
    let page = lock(&db).create_session(&page).unwrap();
    let ui: Arc<dyn Ui> = TestUi::new(true, None);

    let plan = Plan::through(&lock(&db), page, &[]).unwrap().unwrap();
    let tunnel = Tunnel::open(plan, "inner", 22, &db, &ui).await.unwrap();
    assert_eq!(
        tunnel.trust_name("inner"),
        format!("inner via 127.0.0.1:{}", port())
    );

    let (status, mut stream) = socks(tunnel.port(), "inner", 22).await;
    assert_eq!(status, 0);
    assert_eq!(banner(&mut stream).await, "SSH-");
    // Whoever finds the local port gets this page and not the rest of the far network.
    let (status, _) = socks(tunnel.port(), "localhost", 22).await;
    assert_ne!(status, 0);
    let (status, _) = socks(tunnel.port(), "inner", 2222).await;
    assert_ne!(status, 0, "another port of the same host");
    assert!(tunnel.leads_to("INNER", 22));
    assert!(!tunnel.leads_to("inner", 80));

    let local = tunnel.port();
    tunnel.close().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(TcpStream::connect(("127.0.0.1", local)).await.is_err());
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn only_a_broken_connection_is_reported_as_lost() {
    let db = database();
    let id = password_session(&db, "lost", "test-password", None);
    let ui = TestUi::new(true, None);

    let mut logout = connect(&db, &ui, id).await.unwrap();
    run(&logout, "exit").await;
    assert!(!lost_before_closing(&mut logout).await);

    let mut cut = connect(&db, &ui, id).await.unwrap();
    // The server side of this connection dies without saying anything to the channel.
    run(&cut, "kill -9 $PPID").await;
    assert!(lost_before_closing(&mut cut).await);
}

/// Reads to the end of the session.
async fn lost_before_closing(connection: &mut Connection) -> bool {
    let wait = async {
        let mut lost = false;
        while let Some(event) = connection.events.recv().await {
            match event {
                Event::Lost => lost = true,
                Event::Closed(_) => break,
                _ => {}
            }
        }
        lost
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("the session did not end")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn banner(stream: &mut TcpStream) -> String {
    let mut buf = [0; 4];
    stream.read_exact(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).into_owned()
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn local_dynamic_and_remote_forwarding() {
    let db = database();
    let ui = TestUi::new(true, None);
    let id = password_session(&db, "a", "test-password", None);
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_port = echo.local_addr().unwrap().port();
    let (local, socks) = (free_port(), free_port());
    let forward = |kind, bind_port, dest_host: &str, dest_port| Forward {
        kind,
        bind_host: "127.0.0.1".into(),
        bind_port,
        dest_host: dest_host.into(),
        dest_port,
    };
    let mut data = lock(&db).session(id).unwrap().data;
    data.forwards = vec![
        forward(ForwardKind::Local, local, "inner", 22),
        forward(ForwardKind::Dynamic, socks, "", 0),
        forward(ForwardKind::Remote, 2999, "127.0.0.1", echo_port),
    ];
    // update_session would drop nothing here: the credentials are unchanged.
    lock(&db).update_session(id, &data).unwrap();
    let mut c = connect(&db, &ui, id).await.unwrap();

    let mut stream = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    assert_eq!(banner(&mut stream).await, "SSH-");

    let mut stream = TcpStream::connect(("127.0.0.1", socks)).await.unwrap();
    stream.write_all(&[5, 1, 0]).await.unwrap();
    let mut reply = [0; 2];
    stream.read_exact(&mut reply).await.unwrap();
    assert_eq!(reply, [5, 0]);
    stream
        .write_all(&[5, 1, 0, 3, 5, b'i', b'n', b'n', b'e', b'r', 0, 22])
        .await
        .unwrap();
    let mut reply = [0; 10];
    stream.read_exact(&mut reply).await.unwrap();
    assert_eq!(reply[1], 0);
    assert_eq!(banner(&mut stream).await, "SSH-");

    let server = tokio::spawn(async move {
        let (mut socket, _) = echo.accept().await.unwrap();
        socket.write_all(b"from-the-client-side\n").await.unwrap();
    });
    run(&c, "sleep 1; nc 127.0.0.1 2999 </dev/null").await;
    run(&c, "(sleep 1; echo) | nc 127.0.0.1 2999").await;
    expect(&mut c, "from-the-client-side").await;
    server.await.unwrap();
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn file_transfer() {
    let db = database();
    let ui = TestUi::new(true, None);
    let id = password_session(&db, "a", "test-password", None);
    let plan = Plan::prepare(&lock(&db), id, &[]).unwrap();
    let context = Context {
        db: db.clone(),
        ui,
        cols: 80,
        rows: 24,
    };
    let files = files::open(plan, context).await.unwrap();
    let home = files.home().await.unwrap();
    let local = tempfile::tempdir().unwrap();
    let tree = local.path().join("albero");
    std::fs::create_dir_all(tree.join("sotto")).unwrap();
    let big: Vec<u8> = (0..1_500_000_u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(tree.join("grande.bin"), &big).unwrap();
    std::fs::write(tree.join("sotto/nota con spazi.txt"), "ciao").unwrap();
    let progress: files::Progress = Arc::new(|_, _, _| true);

    let up = files.upload(&tree, &home, false, &progress).await.unwrap();
    assert_eq!((up.files, up.bytes), (2, 1_500_004));
    assert!(files.upload(&tree, &home, false, &progress).await.is_err());
    // Replacing keeps the permissions the file has on the server.
    let mut shell = connect(&db, &TestUi::new(true, None), id).await.unwrap();
    run(&shell, "chmod 600 albero/grande.bin; echo ok-$((1+1))").await;
    expect(&mut shell, "ok-2").await;
    std::fs::write(tree.join("sotto/nota con spazi.txt"), "nuovo").unwrap();
    files.upload(&tree, &home, true, &progress).await.unwrap();
    run(&shell, "stat -c %a-%n albero/grande.bin").await;
    expect(&mut shell, "600-albero").await;

    let remote = files::join(&home, "albero");
    let listed = files.list(&remote).await.unwrap();
    let names: Vec<&str> = listed.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["sotto", "grande.bin"], "no temporary files left");

    let out = local.path().join("scaricati");
    std::fs::create_dir(&out).unwrap();
    let down = files
        .download(&remote, &out, false, &progress)
        .await
        .unwrap();
    assert_eq!(down.files, 2);
    assert_eq!(std::fs::read(out.join("albero/grande.bin")).unwrap(), big);
    let note = out.join("albero/sotto/nota con spazi.txt");
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "nuovo");
    assert!(
        files
            .download(&remote, &out, false, &progress)
            .await
            .is_err()
    );
    files
        .download(&remote, &out, true, &progress)
        .await
        .unwrap();
    // A stopped upload leaves nothing on the server.
    let stop: files::Progress = Arc::new(|_, _, _| false);
    assert!(
        files
            .upload(&tree.join("grande.bin"), &home, false, &stop)
            .await
            .is_err()
    );
    let left = files.list(&home).await.unwrap();
    assert!(left.iter().all(|e| !e.name.starts_with("grande")));
    files.close().await;
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn ports_and_ping_from_a_server_without_a_shell() {
    use sshh_protocols::check::{self, State};
    let db = database();
    let ui = TestUi::new(true, None);
    let bastion = password_session(&db, "bastion", "test-password", None);
    let plan = Plan::prepare(&lock(&db), bastion, &[]).unwrap();
    let context = Context {
        db: db.clone(),
        ui: ui.clone(),
        cols: 80,
        rows: 24,
    };
    let checker = check::open(plan, context).await.unwrap();
    // "inner" exists only in the network of the server.
    let found = checker.ports("inner", &[22, 2]).await.unwrap();
    assert_eq!(found[0].state, State::Open, "{found:?}");
    assert_eq!(found[1].state, State::Closed, "{found:?}");
    let ping = checker.ping("127.0.0.1").await.unwrap();
    assert!(ping.output.contains("127.0.0.1"), "{ping:?}");
    assert!(checker.ping("a; id").await.is_err());
    checker.close().await;
}

#[tokio::test]
#[ignore = "needs scripts/test-ssh.sh"]
async fn a_saved_command_returns_only_its_output() {
    let db = database();
    let ui = TestUi::new(true, None);
    let id = password_session(&db, "server", "test-password", None);
    let plan = Plan::prepare(&lock(&db), id, &[]).unwrap();
    let context = Context {
        db: db.clone(),
        ui: ui.clone(),
        cols: 80,
        rows: 24,
    };
    let out = sshh_protocols::exec::run(plan, context, "echo uno; echo due >&2; exit 3")
        .await
        .unwrap();
    assert_eq!(out.text, "uno\ndue");
    assert_eq!(out.status, Some(3));
    assert!(!out.truncated && !out.timed_out);
}
