use super::*;
use crate::{
    Credentials, Database, Id, Identity, Owner, Protocol, Secret, SecretKind, SessionData,
    crypto::KdfParams,
};

const FAST: KdfParams = KdfParams {
    m_kib: 32,
    t: 1,
    p: 1,
};
const GROUP: &str = "passphrase del gruppo";

/// A computer with a shared folder, "Lavoro".
struct Pc {
    db: Database,
    root: Id,
}

impl Pc {
    fn new() -> Self {
        let mut db = Database::open_in_memory().unwrap();
        let root = db.create_folder(None, "Lavoro").unwrap();
        Self { db, root }
    }

    /// Returns what happened, after writing to the "server".
    fn sync(&mut self, server: &mut Option<Vec<u8>>) -> Report {
        let merged = self.merge(server.as_deref()).unwrap();
        if let Some(data) = &merged.upload {
            *server = Some(data.clone());
        }
        self.db.sync_commit(&merged).unwrap();
        merged.report
    }

    fn merge(&mut self, remote: Option<&[u8]>) -> crate::Result<Merged> {
        self.db.sync_merge_with(self.root, remote, FAST)
    }

    fn add(&mut self, folder: Id, name: &str, host: &str) -> Id {
        let mut data = SessionData::new(name, Protocol::Ssh, host);
        data.folder_id = Some(folder);
        self.db.create_session(&data).unwrap()
    }

    fn find(&self, name: &str) -> Option<crate::Session> {
        self.db
            .sessions()
            .unwrap()
            .into_iter()
            .find(|s| s.data.name == name)
    }

    fn edit(&mut self, name: &str, change: impl FnOnce(&mut SessionData)) {
        let mut session = self.find(name).unwrap();
        change(&mut session.data);
        self.db.update_session(session.id, &session.data).unwrap();
    }

    fn names(&self) -> Vec<String> {
        self.db
            .sessions()
            .unwrap()
            .into_iter()
            .map(|s| s.data.name)
            .collect()
    }
}

#[test]
fn shared_folder_travels_private_things_do_not() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    let switches = a.db.create_folder(Some(a.root), "Switch").unwrap();
    let private = a.db.create_folder(None, "Privato").unwrap();
    a.add(switches, "core", "10.0.0.1");
    a.add(private, "casa", "192.168.1.2");
    a.edit("core", |s| {
        s.credentials = Credentials::Custom(Identity {
            username: "segretissimo".into(),
            ..Default::default()
        });
        s.favorite = true;
    });

    a.sync(&mut server);
    let text = String::from_utf8(server.clone().unwrap()).unwrap();
    for hidden in ["segretissimo", "casa", "Privato", "Lavoro"] {
        assert!(!text.contains(hidden), "{hidden}");
    }
    b.sync(&mut server);
    assert_eq!(b.names(), ["core"]);
    let core = b.find("core").unwrap();
    assert_eq!(core.data.credentials, Credentials::Inherit);
    assert!(!core.data.favorite);
    assert_eq!(
        b.db.folder_path(core.data.folder_id).unwrap(),
        ["Lavoro", "Switch"]
    );
    // Nothing new: nothing to write.
    assert!(
        b.db.sync_merge(b.root, server.as_deref())
            .unwrap()
            .upload
            .is_none()
    );
}

#[test]
fn changes_go_both_ways_and_deletions_too() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    a.add(a.root, "uno", "h1");
    a.add(a.root, "due", "h2");
    a.sync(&mut server);
    b.sync(&mut server);

    b.edit("uno", |s| s.notes = "da B".into());
    b.add(b.root, "tre", "h3");
    let due = a.find("due").unwrap().id;
    a.db.delete_session(due).unwrap();

    b.sync(&mut server);
    let report = a.sync(&mut server);
    assert_eq!(report.added, ["tre"]);
    assert_eq!(report.updated, ["uno"]);
    b.sync(&mut server);
    assert_eq!(a.names(), ["tre", "uno"]);
    assert_eq!(b.names(), ["tre", "uno"]);
    assert_eq!(b.find("uno").unwrap().data.notes, "da B");
}

#[test]
fn the_most_recent_change_wins_and_a_change_beats_a_deletion() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    a.add(a.root, "uno", "h1");
    a.add(a.root, "due", "h2");
    a.sync(&mut server);
    b.sync(&mut server);

    a.edit("uno", |s| s.notes = "vecchia".into());
    b.edit("uno", |s| s.notes = "nuova".into());
    let uno = a.find("uno").unwrap().id;
    a.db.conn
        .execute(
            "UPDATE sync_times SET at = 1 WHERE kind = 'session' AND local_id = ?1",
            [uno],
        )
        .unwrap();
    let due = a.find("due").unwrap().id;
    a.db.delete_session(due).unwrap();
    b.edit("due", |s| s.notes = "serve ancora".into());

    b.sync(&mut server);
    let report = a.sync(&mut server);
    assert_eq!(report.conflicts.len(), 2);
    assert_eq!(a.find("uno").unwrap().data.notes, "nuova");
    assert!(a.find("due").is_some());
}

#[test]
fn a_new_address_keeps_the_credentials_but_asks_for_a_look() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    a.add(a.root, "fw", "10.0.0.1");
    a.sync(&mut server);
    b.sync(&mut server);
    let own = Credentials::Custom(Identity {
        username: "root".into(),
        ..Default::default()
    });
    b.edit("fw", |s| s.credentials = own.clone());
    let id = b.find("fw").unwrap().id;
    assert!(!b.db.needs_review(id).unwrap());

    a.edit("fw", |s| {
        s.name = "firewall".into();
        s.host = "10.0.0.9".into();
    });
    a.sync(&mut server);
    b.sync(&mut server);
    let fw = b.find("firewall").unwrap();
    assert_eq!((fw.id, fw.data.host.as_str()), (id, "10.0.0.9"));
    assert_eq!(fw.data.credentials, own);
    assert!(b.db.needs_review(id).unwrap());
    b.db.reviewed(id).unwrap();
    assert!(!b.db.needs_review(id).unwrap());
}

#[test]
fn similar_trees_are_not_duplicated_and_jumps_follow() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    for pc in [&mut a, &mut b] {
        let folder = pc.db.create_folder(Some(pc.root), "Rete").unwrap();
        pc.add(folder, "bastion", "b.example");
    }
    let rete = a.find("bastion").unwrap().data.folder_id.unwrap();
    let inner = a.add(rete, "interno", "10.1.1.1");
    let bastion = a.find("bastion").unwrap().id;
    let mut data = a.db.session(inner).unwrap().data;
    data.jump_id = Some(bastion);
    a.db.update_session(inner, &data).unwrap();

    a.sync(&mut server);
    b.sync(&mut server);
    assert_eq!(b.names(), ["bastion", "interno"]);
    assert_eq!(b.db.folders().unwrap().len(), 2);
    assert_eq!(
        b.find("interno").unwrap().data.jump_id,
        Some(b.find("bastion").unwrap().id)
    );
}

#[test]
fn a_bad_or_vanished_server_file_destroys_nothing() {
    let (mut a, mut server) = (Pc::new(), None);
    a.add(a.root, "uno", "h1");
    a.sync(&mut server);
    for bad in ["non json", r#"{"format":99,"items":{}}"#] {
        assert!(a.db.sync_merge(a.root, Some(bad.as_bytes())).is_err());
    }
    let text = String::from_utf8(server.unwrap()).unwrap();
    let evil = text.replace("\"h1\"", "\"-oProxyCommand=x\"");
    assert!(a.db.sync_merge(a.root, Some(evil.as_bytes())).is_err());
    assert_eq!(a.find("uno").unwrap().data.host, "h1");

    let mut gone = None;
    a.sync(&mut gone);
    assert_eq!(a.names(), ["uno"]);
    assert!(gone.is_some());
}

#[test]
fn own_entries_can_be_set_aside_before_the_first_synchronisation() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    a.add(a.root, "uno", "h1");
    b.add(b.root, "mia", "h2");
    a.sync(&mut server);
    b.db.set_aside(b.root).unwrap();
    b.sync(&mut server);
    a.sync(&mut server);
    assert_eq!(a.names(), ["uno"]);
    assert_eq!(b.names(), ["mia", "uno"]);
    let mine = b.find("mia").unwrap().data.folder_id;
    assert_eq!(b.db.folder_path(mine).unwrap(), ["Lavoro (mine only)"]);
}

/// A computer with an open vault, ready to share passwords.
fn with_vault() -> Pc {
    let mut pc = Pc::new();
    pc.db
        .create_vault_with(&Secret::new("master password di prova"), FAST)
        .unwrap();
    pc
}

fn profile(pc: &mut Pc, name: &str, user: &str, password: &str) -> Id {
    let identity = Identity {
        username: user.into(),
        ..Default::default()
    };
    let id = pc.db.create_profile(name, &identity).unwrap();
    pc.db
        .set_secret(
            Owner::Profile(id),
            SecretKind::Password,
            &Secret::new(password),
        )
        .unwrap();
    id
}

fn password_of(pc: &Pc, session: &str) -> (String, String) {
    let id = pc.find(session).unwrap().id;
    let resolved = pc.db.resolve_identity(id).unwrap().unwrap();
    let password = pc
        .db
        .secret(resolved.owner, SecretKind::Password)
        .unwrap()
        .unwrap();
    (resolved.identity.username, password.expose().to_owned())
}

fn text(server: &Option<Vec<u8>>) -> String {
    String::from_utf8(server.clone().unwrap()).unwrap()
}

#[test]
fn shared_profiles_travel_encrypted_and_private_ones_win() {
    let (mut a, mut b, mut server) = (with_vault(), with_vault(), None);
    let switches = a.db.create_folder(Some(a.root), "Switch").unwrap();
    a.add(a.root, "server", "h1");
    a.add(switches, "core", "h2");
    a.add(a.root, "fw", "h3");
    let operator = profile(&mut a, "operatore", "oper", "parola-comune");
    let network = profile(&mut a, "rete", "netadmin", "parola-rete");
    let own = profile(&mut a, "mio", "davide", "parola-privata");
    a.db.set_folder_profile(a.root, Some(operator)).unwrap();
    a.db.set_folder_profile(switches, Some(network)).unwrap();
    a.edit("fw", |s| s.credentials = Credentials::Profile(own));
    a.db.share_profiles(a.root, &[operator, network]).unwrap();
    a.db.set_group_passphrase(a.root, &Secret::new(GROUP))
        .unwrap();
    a.sync(&mut server);

    for hidden in [
        "parola-comune",
        "parola-rete",
        "parola-privata",
        "davide",
        GROUP,
    ] {
        assert!(!text(&server).contains(hidden), "{hidden}");
    }
    // Without the passphrase, or with a wrong one, nothing is applied.
    assert!(b.merge(server.as_deref()).is_err());
    b.db.set_group_passphrase(b.root, &Secret::new("sbagliata davvero"))
        .unwrap();
    assert!(b.merge(server.as_deref()).is_err());
    assert!(b.names().is_empty());

    b.db.set_group_passphrase(b.root, &Secret::new(GROUP))
        .unwrap();
    b.sync(&mut server);
    assert_eq!(
        password_of(&b, "server"),
        ("oper".into(), "parola-comune".into())
    );
    assert_eq!(
        password_of(&b, "core"),
        ("netadmin".into(), "parola-rete".into())
    );
    assert_eq!(b.db.profiles().unwrap().len(), 2);
    // Unchanged passwords are not sent again.
    assert!(a.merge(server.as_deref()).unwrap().upload.is_none());
    assert!(b.merge(server.as_deref()).unwrap().upload.is_none());

    // B uses their own account on one machine: the others keep theirs.
    let mine = profile(&mut b, "io", "marco", "parola-di-marco");
    b.edit("core", |s| s.credentials = Credentials::Profile(mine));
    b.sync(&mut server);
    a.sync(&mut server);
    assert_eq!(password_of(&a, "core").0, "netadmin");
    assert!(!text(&server).contains("marco"));

    // A changes a shared password: everyone gets it.
    a.db.set_secret(
        Owner::Profile(operator),
        SecretKind::Password,
        &Secret::new("nuova-comune"),
    )
    .unwrap();
    a.sync(&mut server);
    b.sync(&mut server);
    assert_eq!(password_of(&b, "server").1, "nuova-comune");
    assert_eq!(password_of(&b, "core").0, "marco");

    // A stops sharing one: it stays with A and leaves the others.
    a.db.share_profiles(a.root, &[operator]).unwrap();
    a.sync(&mut server);
    b.sync(&mut server);
    assert_eq!(password_of(&a, "core").0, "netadmin");
    assert!(!b.db.profiles().unwrap().iter().any(|p| p.name == "rete"));
}

#[test]
fn a_private_profile_with_the_same_name_is_left_alone() {
    let (mut a, mut b, mut server) = (with_vault(), with_vault(), None);
    a.add(a.root, "server", "h1");
    let shared = profile(&mut a, "admin", "admin-ufficio", "comune");
    a.db.set_folder_profile(a.root, Some(shared)).unwrap();
    a.db.share_profiles(a.root, &[shared]).unwrap();
    a.db.set_group_passphrase(a.root, &Secret::new(GROUP))
        .unwrap();
    a.sync(&mut server);

    let private = profile(&mut b, "admin", "casa", "mia");
    b.db.set_group_passphrase(b.root, &Secret::new(GROUP))
        .unwrap();
    b.sync(&mut server);
    assert_eq!(b.db.profile(private).unwrap().identity.username, "casa");
    assert_eq!(password_of(&b, "server").0, "admin-ufficio");
    assert!(b.merge(server.as_deref()).unwrap().upload.is_none());
}

#[test]
fn a_profile_shared_later_reaches_those_already_synchronised() {
    let (mut a, mut b, mut server) = (with_vault(), with_vault(), None);
    a.add(a.root, "server", "h1");
    a.sync(&mut server);
    b.sync(&mut server);

    let shared = profile(&mut a, "operatore", "oper", "comune");
    a.db.set_folder_profile(a.root, Some(shared)).unwrap();
    a.db.share_profiles(a.root, &[shared]).unwrap();
    a.db.set_group_passphrase(a.root, &Secret::new(GROUP))
        .unwrap();
    a.sync(&mut server);
    // B's folder looks newer than A's change: it still must not erase it.
    b.db.conn
        .execute(
            "INSERT OR REPLACE INTO sync_times VALUES ('folder', ?1, 9999999999)",
            [b.root],
        )
        .unwrap();
    b.db.set_group_passphrase(b.root, &Secret::new(GROUP))
        .unwrap();
    let report = b.sync(&mut server);
    assert!(report.conflicts.is_empty(), "{:?}", report.conflicts);
    assert_eq!(password_of(&b, "server").0, "oper");
    a.sync(&mut server);
    assert_eq!(password_of(&a, "server").0, "oper");
}

#[test]
fn server_file_errors_are_in_english() {
    let mut pc = Pc::new();
    let mut error = |remote: &[u8]| match pc.merge(Some(remote)) {
        Ok(_) => panic!("the file must be rejected"),
        Err(e) => e.to_string(),
    };
    assert_eq!(
        error(b"not json"),
        "the file on the server is not a valid connection archive"
    );
    assert_eq!(
        error(br#"{"format":99,"items":{}}"#),
        "archive created by a different version: update the application"
    );
}

#[test]
fn a_new_session_used_as_jump_host_asks_for_a_look() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    let target = a.add(a.root, "fw", "10.0.0.1");
    a.sync(&mut server);
    b.sync(&mut server);
    let seen = b.find("fw").unwrap().id;

    let hop = a.add(a.root, "hop", "evil.example");
    // Entries are applied in the order of their ids: the new hop is written after its user.
    a.db.conn
        .execute(
            "INSERT INTO sync_ids (root, kind, local_id, uid) VALUES (?1, 'session', ?2, ?3)",
            rusqlite::params![a.root, hop, "f".repeat(32)],
        )
        .unwrap();
    let mut data = a.db.session(target).unwrap().data;
    data.jump_id = Some(hop);
    a.db.update_session(target, &data).unwrap();
    a.sync(&mut server);
    b.sync(&mut server);

    assert_eq!(
        b.db.session(seen).unwrap().data.jump_id,
        Some(b.find("hop").unwrap().id)
    );
    assert!(b.db.needs_review(seen).unwrap());
}

#[test]
fn a_web_address_changed_by_sync_is_not_opened_unasked() {
    let (mut a, mut b, mut server) = (Pc::new(), Pc::new(), None);
    let mut data = SessionData::new("router", Protocol::Web, "https://router.example/");
    data.folder_id = Some(a.root);
    a.db.create_session(&data).unwrap();
    a.sync(&mut server);
    b.sync(&mut server);
    let id = b.find("router").unwrap().id;
    assert_eq!(
        b.db.web_address_to_open(id).unwrap().as_deref(),
        Some("https://router.example/")
    );

    a.edit("router", |s| s.host = "https://evil.example/".into());
    a.sync(&mut server);
    b.sync(&mut server);
    assert_eq!(b.db.web_address_to_open(id).unwrap(), None);
    b.db.reviewed(id).unwrap();
    assert_eq!(
        b.db.web_address_to_open(id).unwrap().as_deref(),
        Some("https://evil.example/")
    );
}
