//! Real FreeRDP against an xrdp server: run with `scripts/test-rdp.sh`.
//! This is not a Windows server: see the roadmap.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use sshh_core::{
    AuthMethod, Credentials, Database, HostKind, Id, Identity, Owner, Protocol, Secret, SecretKind,
    SessionData,
};
use sshh_protocols::*;

struct Accept;

impl Ui for Accept {
    fn confirm_host(&self, _: HostQuestion) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }
    fn ask(&self, _: Prompt) -> BoxFuture<'_, Option<Secret>> {
        Box::pin(async { None })
    }
}

fn port() -> u16 {
    std::env::var("SSHH_TEST_RDP_PORT")
        .expect("usa scripts/test-rdp.sh")
        .parse()
        .unwrap()
}

fn setup(password: &str) -> (SharedDb, Id) {
    let mut db = Database::open_in_memory().unwrap();
    db.create_vault(&Secret::new("integration test vault"))
        .unwrap();
    let mut data = SessionData::new("rdp", Protocol::Rdp, "127.0.0.1");
    data.port = port();
    data.credentials = Credentials::Custom(Identity {
        username: "tester".into(),
        auth: AuthMethod::Password,
        ..Default::default()
    });
    let id = db.create_session(&data).unwrap();
    db.set_secret(
        Owner::Session(id),
        SecretKind::Password,
        &Secret::new(password),
    )
    .unwrap();
    (Arc::new(Mutex::new(db)), id)
}

async fn connect(db: &SharedDb, id: Id) -> Result<Connection> {
    let plan = Plan::prepare(&lock(db), id, &[])?;
    let context = Context {
        db: db.clone(),
        ui: Arc::new(Accept),
        cols: 80,
        rows: 24,
    };
    connector(plan.protocol).connect(plan, context).await
}

/// The client arguments as other users of the machine see them.
fn command_lines() -> String {
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|p| std::fs::read(p.path().join("cmdline")).ok())
        .map(|c| String::from_utf8_lossy(&c).replace('\0', " "))
        // Only the client itself: match on the program name.
        .filter(|c| {
            c.split(' ').next().is_some_and(|program| {
                program.ends_with("freerdp3") || program.ends_with("freerdp")
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn client_starts_with_password_on_stdin_and_closes_on_request() {
    let (db, id) = setup("test-password");
    let mut connection = connect(&db, id).await.unwrap();
    assert!(matches!(
        connection.events.recv().await,
        Some(Event::Notice(_))
    ));
    // Still running after a while: certificate and login were accepted.
    let early = tokio::time::timeout(Duration::from_secs(6), connection.events.recv()).await;
    assert!(early.is_err(), "client ended: {early:?}");
    let lines = command_lines();
    assert!(lines.contains("/args-from:stdin"), "{lines}");
    assert!(!lines.contains("test-password"), "{lines}");
    connection.commands.send(Command::Close).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(10), connection.events.recv()).await;
    assert!(matches!(closed, Ok(Some(Event::Closed(_)))), "{closed:?}");
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn changed_certificate_blocks_before_starting_the_client() {
    let (db, id) = setup("test-password");
    lock(&db)
        .trust_host(HostKind::Rdp, "127.0.0.1", port(), "00:11:22")
        .unwrap();
    assert!(matches!(
        connect(&db, id).await,
        Err(Error::HostKeyChanged { .. })
    ));
}
