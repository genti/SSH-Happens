//! The built-in RDP client against xrdp: run with `scripts/test-rdp.sh`.
//! This is not a Windows server: see the roadmap.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use sshh_core::{
    AuthMethod, Credentials, Database, HostKind, Id, Identity, Owner, Protocol, Secret, SecretKind,
    SessionData,
};
use sshh_protocols::{
    clipboard::Content,
    desktop::{self, Desktop, Input, Update},
    *,
};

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

async fn open(db: &SharedDb, id: Id) -> Result<Desktop> {
    let plan = Plan::prepare(&lock(db), id, &[])?;
    let context = Context {
        db: db.clone(),
        ui: Arc::new(Accept),
        cols: 0,
        rows: 0,
    };
    desktop::open(plan, context, 1024, 768).await
}

/// The screen as received so far, until it stops changing for `quiet`.
async fn watch(desktop: &mut Desktop, screen: &mut Vec<u8>, width: &mut usize, quiet: Duration) {
    while let Ok(Some(update)) = tokio::time::timeout(quiet, desktop.updates.recv()).await {
        match update {
            Update::Size { width: w, height } => {
                *width = usize::from(w);
                *screen = vec![0; *width * usize::from(height) * 4];
            }
            Update::Pixels {
                x,
                y,
                width: w,
                height,
                rgba,
            } => {
                let row = usize::from(w) * 4;
                for line in 0..usize::from(height) {
                    let at = ((usize::from(y) + line) * *width + usize::from(x)) * 4;
                    screen[at..at + row].copy_from_slice(&rgba[line * row..(line + 1) * row]);
                }
            }
            Update::Clipboard(_) => {}
            Update::Closed(reason) => panic!("chiusa: {reason:?}"),
        }
    }
}

fn key(code: u8, down: bool) -> Input {
    Input::Key {
        code,
        extended: false,
        down,
    }
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn shows_the_desktop_and_typing_changes_it() {
    let (db, id) = setup("test-password");
    let mut desktop = open(&db, id).await.unwrap();
    let (mut screen, mut width) = (Vec::new(), 0);
    watch(
        &mut desktop,
        &mut screen,
        &mut width,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!((width, screen.len()), (1024, 1024 * 768 * 4));
    assert!(
        screen.chunks(4).any(|p| p[..3] != screen[..3]),
        "schermo vuoto"
    );
    save(&screen, "prima");

    // Over the terminal window, then "asdf" (scan codes of the home row).
    desktop
        .input
        .send(Input::Move { x: 300, y: 200 })
        .await
        .unwrap();
    for code in [0x1e, 0x1f, 0x20, 0x21] {
        desktop.input.send(key(code, true)).await.unwrap();
        desktop.input.send(key(code, false)).await.unwrap();
    }
    let before = screen.clone();
    watch(
        &mut desktop,
        &mut screen,
        &mut width,
        Duration::from_secs(3),
    )
    .await;
    assert!(
        screen != before,
        "la digitazione non ha cambiato lo schermo"
    );
    save(&screen, "dopo");
}

/// The next thing copied on the remote desktop.
async fn copied(desktop: &mut Desktop) -> Content {
    let wait = async {
        loop {
            match desktop.updates.recv().await.expect("chiusa") {
                Update::Clipboard(content) => return content,
                Update::Closed(reason) => panic!("chiusa: {reason:?}"),
                _ => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(15), wait)
        .await
        .expect("nulla dagli appunti remoti")
}

async fn type_line(desktop: &Desktop, codes: &[u8]) {
    // The remote session outlives a test: first whatever was left on the line is run.
    for &code in [0x1c].iter().chain(codes).chain(&[0x1c]) {
        desktop.input.send(key(code, true)).await.unwrap();
        desktop.input.send(key(code, false)).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn text_goes_there_and_comes_back() {
    let (db, id) = setup("test-password");
    let mut desktop = open(&db, id).await.unwrap();
    let (mut screen, mut width) = (Vec::new(), 0);
    let quiet = Duration::from_secs(5);
    watch(&mut desktop, &mut screen, &mut width, quiet).await;
    let text = Content::Text(Secret::new("ciao dagli appunti"));
    desktop.input.send(Input::Clipboard(text)).await.unwrap();
    desktop
        .input
        .send(Input::Move { x: 300, y: 200 })
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    // "up": reads the remote clipboard and copies it back in capitals.
    type_line(&desktop, &[0x16, 0x19]).await;
    assert_eq!(
        copied(&mut desktop).await,
        Content::Text(Secret::new("CIAO DAGLI APPUNTI"))
    );
}

/// A desktop ready for typing in its terminal.
async fn terminal() -> Desktop {
    let (db, id) = setup("test-password");
    let mut desktop = open(&db, id).await.unwrap();
    let (mut screen, mut width) = (Vec::new(), 0);
    watch(
        &mut desktop,
        &mut screen,
        &mut width,
        Duration::from_secs(5),
    )
    .await;
    desktop
        .input
        .send(Input::Move { x: 300, y: 200 })
        .await
        .unwrap();
    desktop
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn a_picture_goes_there_and_comes_back() {
    let mut desktop = terminal().await;
    let picture = Content::Image {
        width: 2,
        height: 2,
        rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 255],
    };
    desktop
        .input
        .send(Input::Clipboard(picture.clone()))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    // "img"
    type_line(&desktop, &[0x17, 0x32, 0x22]).await;
    assert_eq!(copied(&mut desktop).await, picture);
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn a_file_copied_there_arrives_here() {
    let mut desktop = terminal().await;
    // "fil"
    type_line(&desktop, &[0x21, 0x17, 0x26]).await;
    let Content::Files(files) = copied(&mut desktop).await else {
        panic!("non sono file");
    };
    assert_eq!(files[0].file_name().unwrap(), "dal-server.txt");
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), "ciao");
}

/// Raw picture, to look at when `SSHH_TEST_SHOTS` names a folder.
fn save(screen: &[u8], name: &str) {
    if let Some(dir) = std::env::var_os("SSHH_TEST_SHOTS") {
        std::fs::write(std::path::Path::new(&dir).join(name), screen).unwrap();
    }
}

#[tokio::test]
#[ignore = "needs scripts/test-rdp.sh"]
async fn changed_certificate_blocks_before_sending_the_password() {
    let (db, id) = setup("test-password");
    lock(&db)
        .trust_host(HostKind::Rdp, "127.0.0.1", port(), "00:11:22")
        .unwrap();
    assert!(matches!(
        open(&db, id).await,
        Err(Error::HostKeyChanged { .. })
    ));
}
