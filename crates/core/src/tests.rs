use std::time::{Duration, Instant};

use crate::{
    transfer::{CsvTable, DuplicatePolicy, ExportPasswords, Field, Mapping},
    *,
};

const MASTER: &str = "correct horse battery";

fn secret(s: &str) -> Secret {
    Secret::new(s)
}

fn db() -> Database {
    let mut db = Database::open_in_memory().unwrap();
    db.create_vault_with(
        &secret(MASTER),
        crate::crypto::KdfParams {
            m_kib: 32,
            t: 1,
            p: 1,
        },
    )
    .unwrap();
    db
}

fn custom(username: &str) -> Credentials {
    Credentials::Custom(Identity {
        username: username.into(),
        ..Default::default()
    })
}

fn session(db: &mut Database, folder: Option<Id>, name: &str) -> Id {
    let mut data = SessionData::new(name, Protocol::Ssh, "host.example");
    data.folder_id = folder;
    db.create_session(&data).unwrap()
}

fn import(db: &mut Database, csv: &str, policy: DuplicatePolicy) -> transfer::ImportReport {
    let table = CsvTable::parse(csv.as_bytes()).unwrap();
    let mapping = Mapping::guess(&table.headers);
    db.import_csv(&table, &mapping, policy, false).unwrap()
}

fn export(db: &Database, passwords: ExportPasswords<'_>) -> String {
    let mut out = Vec::new();
    db.export_csv(&mut out, passwords).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn vault_lock_unlock_and_password_change() {
    let mut db = db();
    let id = session(&mut db, None, "a");
    let owner = Owner::Session(id);
    db.set_secret(owner, SecretKind::Password, &secret("s3cret"))
        .unwrap();
    db.lock();
    assert!(matches!(
        db.secret(owner, SecretKind::Password),
        Err(Error::Locked)
    ));
    assert!(db.has_secret(owner, SecretKind::Password).unwrap());
    assert!(matches!(
        db.unlock(&secret("wrong password!")),
        Err(Error::WrongPassword)
    ));
    assert!(matches!(
        db.create_vault(&secret(MASTER)),
        Err(Error::AlreadyInitialized)
    ));
    assert!(
        db.change_master_password(&secret(MASTER), &secret("corta"))
            .is_err()
    );
    db.change_master_password(&secret(MASTER), &secret("another long one"))
        .unwrap();
    assert!(db.unlock(&secret(MASTER)).is_err());
    db.unlock(&secret("another long one")).unwrap();
    let value = db.secret(owner, SecretKind::Password).unwrap().unwrap();
    assert_eq!(value.expose(), "s3cret");
    assert_eq!(format!("{value:?}"), "Secret(***)");
}

#[test]
fn duplicating_secrets_needs_unlock_and_leaves_nothing_behind() {
    let mut db = db();
    let id = session(&mut db, None, "a");
    db.set_secret(Owner::Session(id), SecretKind::Password, &secret("x"))
        .unwrap();
    db.lock();
    assert!(matches!(db.duplicate_session(id), Err(Error::Locked)));
    assert_eq!(db.sessions().unwrap().len(), 1);
}

#[test]
fn ciphertext_cannot_be_moved_to_another_record() {
    let mut db = db();
    let a = session(&mut db, None, "a");
    let b = session(&mut db, None, "b");
    db.set_secret(Owner::Session(a), SecretKind::Password, &secret("x"))
        .unwrap();
    db.conn
        .execute("UPDATE secrets SET owner_id = ?1", [b])
        .unwrap();
    assert!(matches!(
        db.secret(Owner::Session(b), SecretKind::Password),
        Err(Error::Corrupted)
    ));
}

#[test]
fn auto_lock_after_inactivity() {
    let mut db = db();
    db.set_settings(Settings {
        auto_lock_secs: 60,
        ..Default::default()
    })
    .unwrap();
    assert!(!db.lock_if_idle(Instant::now()).unwrap());
    assert!(
        db.lock_if_idle(Instant::now() + Duration::from_secs(61))
            .unwrap()
    );
    assert!(!db.is_unlocked());
}

#[test]
fn file_database_is_private_and_holds_no_clear_secret() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rsm.sqlite");
    let mut db = Database::open(&path).unwrap();
    db.create_vault(&secret(MASTER)).unwrap();
    let id = session(&mut db, None, "a");
    db.set_secret(
        Owner::Session(id),
        SecretKind::Password,
        &secret("needle-4711"),
    )
    .unwrap();
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let entry = entry.unwrap();
        let bytes = std::fs::read(entry.path()).unwrap();
        for needle in ["needle-4711", MASTER] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle.as_bytes()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(entry.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
    }
    drop(db);
    let mut db = Database::open(&path).unwrap();
    db.unlock(&secret(MASTER)).unwrap();
    assert_eq!(db.sessions().unwrap().len(), 1);
}

#[test]
fn profile_inheritance_and_override() {
    let mut db = db();
    let identity = |u: &str| Identity {
        username: u.into(),
        ..Default::default()
    };
    let top = db.create_profile("top", &identity("root")).unwrap();
    let low = db.create_profile("low", &identity("deploy")).unwrap();
    let a = db.create_folder(None, "a").unwrap();
    let b = db.create_folder(Some(a), "b").unwrap();
    let c = db.create_folder(Some(b), "c").unwrap();
    let id = session(&mut db, Some(c), "s");
    let user = |db: &Database| {
        db.resolve_identity(id)
            .unwrap()
            .map(|r| (r.identity.username, r.owner))
    };
    assert_eq!(user(&db), None);
    db.set_folder_profile(a, Some(top)).unwrap();
    assert_eq!(user(&db), Some(("root".into(), Owner::Profile(top))));
    db.set_folder_profile(b, Some(low)).unwrap();
    assert_eq!(user(&db), Some(("deploy".into(), Owner::Profile(low))));
    let mut data = db.session(id).unwrap().data;
    data.credentials = custom("me");
    db.update_session(id, &data).unwrap();
    assert_eq!(user(&db), Some(("me".into(), Owner::Session(id))));
    data.credentials = Credentials::None;
    db.update_session(id, &data).unwrap();
    assert_eq!(user(&db), None);
    assert!(matches!(db.delete_profile(low), Err(Error::InUse(_))));
    db.set_folder_profile(b, None).unwrap();
    db.delete_profile(low).unwrap();
}

#[test]
fn folders_move_duplicate_delete() {
    let mut db = db();
    let a = db.create_folder(None, "a").unwrap();
    let mut deep = a;
    for level in 0..200 {
        deep = db.create_folder(Some(deep), &format!("l{level}")).unwrap();
    }
    assert_eq!(db.folder_path(Some(deep)).unwrap().len(), 201);
    assert!(
        db.create_folder(None, "A").is_err(),
        "sibling names are unique"
    );
    assert!(db.move_folder(a, Some(deep)).is_err(), "no cycles");

    let jump = session(&mut db, Some(a), "jump");
    let mut data = SessionData::new("target", Protocol::Ssh, "inner");
    data.folder_id = Some(deep);
    data.jump_id = Some(jump);
    data.credentials = custom("u");
    let target = db.create_session(&data).unwrap();
    db.set_secret(Owner::Session(target), SecretKind::Password, &secret("p"))
        .unwrap();
    assert!(matches!(db.delete_session(jump), Err(Error::InUse(_))));

    let copy = db.duplicate_folder(a, None).unwrap();
    assert_eq!(db.folder(copy).unwrap().name, "a (copia)");
    assert_eq!(db.folders().unwrap().len(), 402);
    let copied: Vec<_> = db
        .sessions()
        .unwrap()
        .into_iter()
        .filter(|s| s.data.name == "target" && s.id != target)
        .collect();
    let new_jump = copied[0].data.jump_id.unwrap();
    assert_ne!(new_jump, jump, "jump points at the copy");
    let value = db
        .secret(Owner::Session(copied[0].id), SecretKind::Password)
        .unwrap();
    assert_eq!(value.unwrap().expose(), "p");

    db.delete_folder(a).unwrap();
    assert_eq!(db.sessions().unwrap().len(), 2);
    assert!(
        !db.has_secret(Owner::Session(target), SecretKind::Password)
            .unwrap()
    );
    db.delete_folder(copy).unwrap();
    assert!(db.folders().unwrap().is_empty());
}

#[test]
fn delete_refuses_to_break_external_jump() {
    let mut db = db();
    let a = db.create_folder(None, "a").unwrap();
    let jump = session(&mut db, Some(a), "jump");
    let mut data = SessionData::new("out", Protocol::Ssh, "h");
    data.jump_id = Some(jump);
    let out = db.create_session(&data).unwrap();
    assert!(matches!(db.delete_folder(a), Err(Error::InUse(_))));
    let mut jump_data = db.session(jump).unwrap().data;
    jump_data.jump_id = Some(out);
    assert!(db.update_session(jump, &jump_data).is_err(), "jump cycle");
}

#[test]
fn rejects_hosts_that_could_be_options() {
    let mut db = db();
    for host in ["", "-oProxyCommand=x", "/v:other", "a b", "a\nb"] {
        let data = SessionData::new("n", Protocol::Ssh, host);
        assert!(db.create_session(&data).is_err(), "{host:?}");
    }
}

#[test]
fn csv_export_import_roundtrip() {
    let mut source = db();
    source.create_profile("ops", &Identity::default()).unwrap();
    let a = source.create_folder(None, "uno/due").unwrap();
    let b = source.create_folder(Some(a), "=formula").unwrap();
    let jump = session(&mut source, Some(a), "jump");
    let mut data = SessionData::new("@srv, \"x\"", Protocol::Rdp, "10.0.0.1");
    data.folder_id = Some(b);
    data.port = 3390;
    data.credentials = custom("admin");
    data.tags = vec!["prod".into(), "db".into()];
    data.notes = "riga 1\nriga 2".into();
    data.favorite = true;
    let id = source.create_session(&data).unwrap();
    source
        .set_secret(Owner::Session(id), SecretKind::Password, &secret("=p;w "))
        .unwrap();
    let mut data = SessionData::new("inner", Protocol::Ssh, "inner");
    data.jump_id = Some(jump);
    data.credentials = Credentials::Profile(source.profiles().unwrap()[0].id);
    source.create_session(&data).unwrap();

    let without = export(&source, ExportPasswords::Exclude);
    assert!(!without.lines().next().unwrap().contains("password"));
    assert!(!without.contains("=p;w"));
    assert!(without.contains("'@srv"), "formula guard");
    let wrong = secret("not the master");
    assert!(matches!(
        source.export_csv(
            Vec::new(),
            ExportPasswords::Include {
                master_password: &wrong
            }
        ),
        Err(Error::WrongPassword)
    ));
    let master = secret(MASTER);
    let with = export(
        &source,
        ExportPasswords::Include {
            master_password: &master,
        },
    );

    let mut target = db();
    target.create_profile("ops", &Identity::default()).unwrap();
    let report = import(&mut target, &with, DuplicatePolicy::Skip);
    assert_eq!((report.created, report.errors.len()), (3, 0), "{report:?}");
    assert_eq!(
        export(
            &target,
            ExportPasswords::Include {
                master_password: &master
            }
        ),
        with
    );

    let again = import(&mut target, &with, DuplicatePolicy::Skip);
    assert_eq!((again.created, again.skipped), (0, 3));
    let over = import(&mut target, &without, DuplicatePolicy::Overwrite);
    assert_eq!((over.updated, over.errors.len()), (3, 0), "{over:?}");
    assert_eq!(
        export(
            &target,
            ExportPasswords::Include {
                master_password: &master
            }
        ),
        with,
        "overwriting without the password column keeps stored passwords"
    );
}

#[test]
fn csv_row_errors_dry_run_and_mapping() {
    let mut db = db();
    let csv = "\u{feff}Titolo;Server;Porta;Extra\nok;h1;;x\nbad-port;h2;99999;x\nno-host;;22;x\nshort;h3\njolly;h4;2222;x\n";
    let table = CsvTable::parse(csv.as_bytes()).unwrap();
    assert_eq!(table.delimiter, ';');
    let mut mapping = Mapping::guess(&table.headers);
    assert!(
        db.import_csv(&table, &Mapping::default(), DuplicatePolicy::Skip, false)
            .is_err()
    );
    mapping.set(Field::Name, Some(0));
    mapping.set(Field::Host, Some(1));
    let forecast = db
        .import_csv(&table, &mapping, DuplicatePolicy::Skip, true)
        .unwrap();
    assert!(db.sessions().unwrap().is_empty(), "dry run saves nothing");
    let report = db
        .import_csv(&table, &mapping, DuplicatePolicy::Skip, false)
        .unwrap();
    assert_eq!(forecast, report);
    assert_eq!(report.created, 2);
    let lines: Vec<u64> = report.errors.iter().map(|e| e.line).collect();
    assert_eq!(lines, [3, 4, 5]);
}

#[test]
fn csv_with_passwords_needs_unlocked_vault_and_masks_preview() {
    let mut db = db();
    let table = CsvTable::parse(b"name,host,username,password\na,h,u,topsecret\n").unwrap();
    let mapping = Mapping::guess(&table.headers);
    assert_eq!(table.preview(&mapping, 5)[0][3], "••••••");
    db.lock();
    assert!(matches!(
        db.import_csv(&table, &mapping, DuplicatePolicy::Skip, false),
        Err(Error::Locked)
    ));
}

#[test]
fn csv_export_file_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.csv");
    std::fs::write(&path, "vecchio").unwrap();
    let mut db = db();
    session(&mut db, None, "a");
    db.export_csv_file(&path, ExportPasswords::Exclude).unwrap();
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .starts_with("folder,name")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no temp left"
    );
}

#[test]
fn thousand_sessions_import() {
    let mut db = db();
    let mut csv = String::from("folder,name,host\n");
    for i in 0..2000 {
        csv.push_str(&format!("f{}/g{},s{i},h{i}\n", i % 10, i % 37));
    }
    let start = Instant::now();
    assert_eq!(import(&mut db, &csv, DuplicatePolicy::Skip).created, 2000);
    assert_eq!(db.sessions().unwrap().len(), 2000);
    assert!(start.elapsed() < Duration::from_secs(30));
}

#[test]
fn known_hosts_confirm_then_block_changes() {
    let mut db = db();
    let check = |db: &Database, k: &str| db.check_host(HostKind::Ssh, "Srv", 22, k).unwrap();
    assert_eq!(check(&db, "k1"), Trust::Unknown);
    db.trust_host(HostKind::Ssh, "Srv", 22, "k1").unwrap();
    assert_eq!(check(&db, "k1"), Trust::Trusted);
    db.trust_host(HostKind::Ssh, "srv", 22, "k2").unwrap();
    assert_eq!(
        check(&db, "k2"),
        Trust::Changed {
            stored: "k1".into()
        }
    );
    assert!(db.forget_host(HostKind::Ssh, "SRV", 22).unwrap());
    assert_eq!(check(&db, "k2"), Trust::Unknown);
}

#[test]
fn fuzzy_search_uses_folder_path_and_favorites() {
    let mut db = db();
    let folder = db.create_folder(None, "produzione").unwrap();
    session(&mut db, Some(folder), "web01");
    let mut fav = SessionData::new("zeta", Protocol::Ssh, "z");
    fav.favorite = true;
    db.create_session(&fav).unwrap();
    assert_eq!(db.search("").unwrap()[0].data.name, "zeta");
    let found = db.search("prod web").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].data.name, "web01");
}

#[test]
fn ssh_config_import() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config");
    std::fs::write(
        &path,
        "Host bastion\n  HostName b.example\n  User ops\n  Port 2200\n\nHost db web\n  ProxyJump bastion\n  IdentityFile /k\n  LocalForward 5432 localhost:5432\n  DynamicForward 1080\n\nHost *\n  ServerAliveInterval 30\n",
    )
    .unwrap();
    let mut db = db();
    let report = db.import_ssh_config(&path).unwrap();
    assert_eq!(
        (report.created, report.warnings.len()),
        (3, 0),
        "{report:?}"
    );
    let sessions = db.sessions().unwrap();
    let by = |n: &str| sessions.iter().find(|s| s.data.name == n).unwrap();
    assert_eq!(by("bastion").data.port, 2200);
    assert_eq!(by("db").data.jump_id, Some(by("bastion").id));
    assert_eq!(by("web").data.forwards.len(), 2);
    assert_eq!(db.import_ssh_config(&path).unwrap().skipped, 3);
}

#[test]
fn keepass_open_read_and_link() {
    use keepass::db::fields;
    let dir = tempfile::tempdir().unwrap();
    let keyfile = dir.path().join("k.key");
    std::fs::write(&keyfile, [7u8; 64]).unwrap();
    let path = dir.path().join("t.kdbx");
    let mut kp = keepass::Database::new();
    kp.root_mut().add_group().edit(|g| {
        g.name = "Server".into();
        g.add_entry().edit(|e| {
            e.set_unprotected(fields::TITLE, "web");
            e.set_unprotected(fields::USERNAME, "root");
            e.set_protected(fields::PASSWORD, "kp-secret");
        });
    });
    let key = keepass::DatabaseKey::new()
        .with_password("pw")
        .with_keyfile(&mut std::fs::File::open(&keyfile).unwrap())
        .unwrap();
    kp.save(&mut std::fs::File::create(&path).unwrap(), key)
        .unwrap();
    let before = std::fs::read(&path).unwrap();

    assert!(KeePassFile::open(&path, Some(&secret("pw")), None).is_err());
    assert!(KeePassFile::open(&path, Some(&secret("no")), Some(&keyfile)).is_err());
    let file = KeePassFile::open(&path, Some(&secret("pw")), Some(&keyfile)).unwrap();
    let entry = &file.entries[0];
    assert_eq!(
        (entry.group.as_str(), entry.title.as_str()),
        ("Server", "web")
    );
    assert_eq!(entry.password.expose(), "kp-secret");

    let mut db = db();
    let id = session(&mut db, None, "a");
    let link = KeePassLink {
        path: path.clone(),
        keyfile: Some(keyfile),
        uuid: entry.uuid.clone(),
    };
    db.set_keepass_link(Owner::Session(id), Some(&link))
        .unwrap();
    assert_eq!(db.keepass_link(Owner::Session(id)).unwrap(), Some(link));
    db.delete_session(id).unwrap();
    assert_eq!(db.keepass_link(Owner::Session(id)).unwrap(), None);
    assert_eq!(before, std::fs::read(&path).unwrap(), "file untouched");
}

#[test]
fn forwards_text_roundtrip() {
    let text = "L:8080:web:80, R:0.0.0.0:9000:localhost:3000, D:1080";
    assert_eq!(format_forwards(&parse_forwards(text).unwrap()), text);
    for bad in ["X:1", "L:1:h", "L:0:h:2", "D:abc", "L:1::2"] {
        assert!(parse_forwards(bad).is_err(), "{bad}");
    }
}

#[test]
fn save_session_is_all_or_nothing() {
    let mut db = db();
    let mut data = SessionData::new("a", Protocol::Ssh, "h");
    data.credentials = custom("u");
    let secrets = SecretChanges {
        password: Some(secret("p")),
        import_key: Some("/nonexistent".into()),
        ..Default::default()
    };
    assert!(db.save_session(None, &data, &secrets).is_err());
    assert!(db.sessions().unwrap().is_empty());
}

#[test]
fn redirecting_secrets_needs_the_vault_and_keeps_keepass_links() {
    let mut db = Database::open_in_memory().unwrap();
    db.create_vault(&Secret::new("master password")).unwrap();
    let mut data = SessionData::new("a", Protocol::Ssh, "server");
    data.credentials = Credentials::Custom(Identity::default());
    let id = db.create_session(&data).unwrap();
    db.set_secret(Owner::Session(id), SecretKind::Password, &Secret::new("pw"))
        .unwrap();
    db.lock();
    let mut moved = data.clone();
    moved.host = "elsewhere".into();
    assert!(matches!(db.update_session(id, &moved), Err(Error::Locked)));
    let mut renamed = data.clone();
    renamed.name = "b".into();
    db.update_session(id, &renamed).unwrap();

    db.unlock(&Secret::new("master password")).unwrap();
    let link = KeePassLink {
        path: "/x.kdbx".into(),
        keyfile: None,
        uuid: "1".into(),
    };
    db.set_keepass_link(Owner::Session(id), Some(&link))
        .unwrap();
    renamed.credentials = Credentials::Inherit;
    db.update_session(id, &renamed).unwrap();
    assert_eq!(db.keepass_link(Owner::Session(id)).unwrap(), Some(link));
}

#[test]
fn overwriting_with_empty_cells_keeps_protocol_and_port() {
    let mut db = Database::open_in_memory().unwrap();
    let mut data = SessionData::new("win", Protocol::Rdp, "h");
    data.port = 3390;
    let id = db.create_session(&data).unwrap();
    let table = CsvTable::parse(b"name,host,protocol,port\nwin,h,,\n").unwrap();
    let mapping = Mapping::guess(&table.headers);
    db.import_csv(&table, &mapping, DuplicatePolicy::Overwrite, false)
        .unwrap();
    let after = db.session(id).unwrap().data;
    assert_eq!((after.protocol, after.port), (Protocol::Rdp, 3390));
}

#[test]
fn backup_is_complete_private_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db")).unwrap();
    db.create_vault(&Secret::new("master password")).unwrap();
    let mut data = SessionData::new("a", Protocol::Ssh, "server");
    data.credentials = Credentials::Custom(Identity::default());
    let id = db.create_session(&data).unwrap();
    db.set_secret(Owner::Session(id), SecretKind::Password, &Secret::new("pw"))
        .unwrap();
    let copy = dir.path().join("copy");
    db.backup(&copy).unwrap();
    assert!(db.backup(&copy).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&copy).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let mut restored = Database::open(&copy).unwrap();
    restored.unlock(&Secret::new("master password")).unwrap();
    let secret = restored
        .secret(Owner::Session(id), SecretKind::Password)
        .unwrap();
    assert_eq!(secret.unwrap().expose(), "pw");
}

#[test]
fn a_remote_desktop_manager_csv_keeps_its_folders() {
    let mut db = Database::open_in_memory().unwrap();
    db.create_vault(&Secret::new("master password")).unwrap();
    let table = CsvTable::parse(
        b"ConnectionType,Name,Group,Host,Port,CredentialUserName,CredentialPassword\n\
          Group,Acme,Clienti\\Acme,,,,\n\
          RDP (Microsoft Remote Desktop),dc,Clienti\\Acme,h1,,admin,pw\n\
          SSH terminal,web,Clienti\\Acme,h2,2222,,\n",
    )
    .unwrap();
    let mapping = Mapping::guess(&table.headers);
    let report = db
        .import_csv(&table, &mapping, DuplicatePolicy::Skip, false)
        .unwrap();
    assert_eq!((report.created, report.errors.len()), (2, 0));
    assert_eq!(db.folders().unwrap().len(), 2);
    for session in db.sessions().unwrap() {
        let path = db.folder_path(session.data.folder_id).unwrap();
        assert_eq!(path, ["Clienti", "Acme"]);
        let expected = match session.data.name.as_str() {
            "dc" => (Protocol::Rdp, 3389),
            _ => (Protocol::Ssh, 2222),
        };
        assert_eq!((session.data.protocol, session.data.port), expected);
    }
}

#[test]
fn a_folder_logo_is_shrunk_copied_and_removed_with_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("logo.png");
    image::RgbaImage::from_pixel(300, 150, image::Rgba([200, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let mut db = crate::Database::open_in_memory().unwrap();
    let folder = db.create_folder(None, "Porto").unwrap();
    db.set_folder_logo(folder, &path).unwrap();

    let logo = db.folder_logos().unwrap().remove(&folder).unwrap();
    let picture = image::load_from_memory(&logo).unwrap();
    assert_eq!((picture.width(), picture.height()), (64, 32));

    let copy = db.duplicate_folder(folder, None).unwrap();
    assert_eq!(db.folder_logos().unwrap().get(&copy), Some(&logo));
    db.delete_folder(folder).unwrap();
    db.remove_folder_logo(copy).unwrap();
    assert!(db.folder_logos().unwrap().is_empty());

    std::fs::write(&path, b"GIF89a not a png").unwrap();
    let other = db.create_folder(None, "Altro").unwrap();
    assert!(db.set_folder_logo(other, &path).is_err());
    assert!(db.folder_logos().unwrap().is_empty());
}

#[test]
fn many_sessions_change_together_or_not_at_all() {
    use crate::{BulkCredentials, BulkEdit, IdentityChange, SecretChanges};
    let mut db = db();
    let folder = db.create_folder(None, "Porto").unwrap();
    let a = session(&mut db, Some(folder), "a");
    let b = session(&mut db, None, "b");
    let edit = BulkEdit {
        credentials: Some(BulkCredentials::Custom(
            IdentityChange {
                username: Some("root".into()),
                ..IdentityChange::default()
            },
            SecretChanges {
                password: Some(secret("nuova")),
                ..SecretChanges::default()
            },
        )),
        port: Some(2222),
        add_tags: vec!["porto".into()],
        ..BulkEdit::default()
    };
    db.update_sessions(&[a, b], &edit).unwrap();
    for id in [a, b] {
        let data = db.session(id).unwrap().data;
        assert_eq!(data.port, 2222);
        assert_eq!(data.tags, ["porto"]);
        assert_eq!(data.folder_id, (id == a).then_some(folder));
        assert_eq!(data.credentials, custom("root"));
        let password = db.secret(crate::Owner::Session(id), crate::SecretKind::Password);
        assert_eq!(password.unwrap().unwrap().expose(), "nuova");
    }

    // A missing session undoes the change already made to the first.
    let port = BulkEdit {
        port: Some(22),
        ..BulkEdit::default()
    };
    assert!(db.update_sessions(&[a, 9999], &port).is_err());
    assert_eq!(db.session(a).unwrap().data.port, 2222);
}

#[test]
fn csv_write_error_is_in_english() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut db = db();
    let mut data = SessionData::new("big", Protocol::Ssh, "h1");
    // Larger than the CSV buffer, so the failure surfaces while writing the row.
    data.notes = "x".repeat(20_000);
    db.create_session(&data).unwrap();
    let error = db.export_csv(Broken, ExportPasswords::Exclude).unwrap_err();
    assert_eq!(error.to_string(), "I/O error: cannot write the CSV");
}

#[test]
fn a_web_session_keeps_its_address_and_older_versions_still_read_the_database() {
    let mut db = db();
    let mut data = SessionData::new(
        "panel",
        Protocol::Web,
        " https://nas.example.lan:8443/admin ",
    );
    data.port = 0;
    let id = db.create_session(&data).unwrap();
    let saved = db.session(id).unwrap().data;
    assert_eq!(saved.protocol, Protocol::Web);
    assert_eq!(saved.host, "https://nas.example.lan:8443/admin");
    assert_eq!(saved.port, 8443);
    assert_eq!(saved.endpoint(), ("nas.example.lan".to_owned(), 8443));
    // Versions before this one know only "ssh" and "rdp": anything else stops them.
    let stored: String = db
        .conn
        .query_row("SELECT protocol FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored, "ssh");

    let mut data = saved;
    data.protocol = Protocol::Ssh;
    data.host = "nas.example.lan".into();
    data.port = 22;
    db.update_session(id, &data).unwrap();
    assert_eq!(db.session(id).unwrap().data.protocol, Protocol::Ssh);
}

#[test]
fn addresses_that_are_not_web_pages_are_refused() {
    let mut db = db();
    for address in [
        "nas.example.lan",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://user:secret@nas.example.lan/",
        "http://tauri.localhost/",
        "http://ipc.localhost/",
    ] {
        let data = SessionData::new("bad", Protocol::Web, address);
        assert!(db.create_session(&data).is_err(), "{address}");
    }
    let data = SessionData::new("router", Protocol::Web, "http://192.168.1.1");
    db.create_session(&data).unwrap();
    assert_eq!(db.sessions().unwrap()[0].data.port, 80);
}
