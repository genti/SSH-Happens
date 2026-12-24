//! Synchronisation through a real OpenSSH server: run with `scripts/test-ssh.sh`.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use sshh_core::{AuthMethod, Database, Id, Identity, Protocol, SessionData, sync::SyncRoot};
use sshh_protocols::{sync::synchronise, *};

struct Accept;

impl Ui for Accept {
    fn confirm_host(&self, _: HostQuestion) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }
    fn ask(&self, _: Prompt) -> BoxFuture<'_, Option<sshh_core::Secret>> {
        Box::pin(async { None })
    }
}

/// A computer sharing a folder through `file`, logging in with a key: no vault needed.
fn computer(file: &str) -> (SharedDb, Id) {
    let mut db = Database::open_in_memory().unwrap();
    let folder = db.create_folder(None, "Lavoro").unwrap();
    let keys: PathBuf = std::env::var("SSHH_TEST_KEYS").unwrap().into();
    let profile = db
        .create_profile(
            "sync",
            &Identity {
                username: "tester".into(),
                auth: AuthMethod::KeyFile,
                key_path: Some(keys.join("id_plain")),
                ..Default::default()
            },
        )
        .unwrap();
    db.set_sync_root(&SyncRoot {
        folder_id: folder,
        host: "127.0.0.1".into(),
        port: std::env::var("SSHH_TEST_SSH_PORT")
            .expect("usa scripts/test-ssh.sh")
            .parse()
            .unwrap(),
        path: file.into(),
        profile_id: profile,
    })
    .unwrap();
    (Arc::new(Mutex::new(db)), folder)
}

fn context(db: &SharedDb) -> Context {
    Context {
        db: db.clone(),
        ui: Arc::new(Accept),
        cols: 80,
        rows: 24,
    }
}

fn add(db: &SharedDb, folder: Id, name: &str) {
    let mut data = SessionData::new(name, Protocol::Ssh, "10.0.0.1");
    data.folder_id = Some(folder);
    lock(db).create_session(&data).unwrap();
}

fn names(db: &SharedDb) -> Vec<String> {
    lock(db)
        .sessions()
        .unwrap()
        .into_iter()
        .map(|s| s.data.name)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn two_computers_meet_on_the_server() {
    let ((a, fa), (b, fb)) = (computer("shared.json"), computer("shared.json"));
    add(&a, fa, "uno");
    add(&b, fb, "due");
    synchronise(fa, context(&a), None).await.unwrap();
    assert_eq!(
        synchronise(fb, context(&b), None).await.unwrap().added,
        ["uno"]
    );
    assert_eq!(
        synchronise(fa, context(&a), None).await.unwrap().added,
        ["due"]
    );
    assert_eq!(names(&a), ["due", "uno"]);
    assert_eq!(names(&b), ["due", "uno"]);

    let id = lock(&a).sessions().unwrap()[0].id;
    lock(&a).delete_session(id).unwrap();
    synchronise(fa, context(&a), None).await.unwrap();
    assert_eq!(
        synchronise(fb, context(&b), None).await.unwrap().removed,
        ["due"]
    );
    assert_eq!(names(&b), ["uno"]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn simultaneous_writers_do_not_lose_entries() {
    let ((a, fa), (b, fb)) = (computer("busy.json"), computer("busy.json"));
    add(&a, fa, "uno");
    add(&b, fb, "due");
    let (first, second) = tokio::join!(
        synchronise(fa, context(&a), None),
        synchronise(fb, context(&b), None)
    );
    // One may be told to retry; after that both entries are there.
    assert!(first.is_ok() || second.is_ok(), "{first:?} {second:?}");
    for (db, folder) in [(&a, fa), (&b, fb), (&a, fa)] {
        synchronise(folder, context(db), None).await.unwrap();
    }
    assert_eq!(names(&a), ["due", "uno"]);
    assert_eq!(names(&b), ["due", "uno"]);
}

/// Runs a shell command on the test server, as another user of the folder could.
fn on_server(command: &str) -> String {
    let keys: PathBuf = std::env::var("SSHH_TEST_KEYS").unwrap().into();
    let port = std::env::var("SSHH_TEST_SSH_PORT").unwrap();
    let out = std::process::Command::new("ssh")
        .args(["-F", "/dev/null", "-p", &port, "-i"])
        .arg(keys.join("id_plain"))
        .args(["-o", "StrictHostKeyChecking=no"])
        .args(["-o", "UserKnownHostsFile=/dev/null"])
        .args(["tester@127.0.0.1", command])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn a_link_planted_beside_the_shared_file_is_not_written_through() {
    let (a, folder) = computer("linked.json");
    on_server("echo keep > victim && ln -s victim linked.json.tmp");
    add(&a, folder, "uno");
    synchronise(folder, context(&a), None).await.unwrap();
    assert_eq!(on_server("cat victim"), "keep\n");
}
