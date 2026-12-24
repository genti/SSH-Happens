use std::sync::{Arc, Mutex};

use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
};
use sshh_core::{Credentials, Database, Secret};

use crate::{
    app::{App, Modal, Row, View},
    ui,
};

fn app() -> App {
    let mut db = Database::open_in_memory().unwrap();
    db.create_vault(&Secret::new("master password for test"))
        .unwrap();
    App::new(Arc::new(Mutex::new(db))).unwrap()
}

fn press(app: &mut App, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| ui::draw(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

/// Fills the open form, field by field with Tab, then submits.
fn fill(app: &mut App, values: &[(&str, &str)]) {
    let Some(Modal::Form { form, .. }) = &mut app.modal else {
        panic!("no form open");
    };
    for (key, value) in values {
        form.set(key, value);
    }
    press(app, KeyCode::Enter);
}

#[test]
fn create_folder_and_session_then_search() {
    let mut app = app();
    press(&mut app, KeyCode::Char('A'));
    fill(&mut app, &[("name", "produzione")]);
    assert!(screen(&mut app).contains("▸ produzione"));
    // New items go into the selected folder.
    press(&mut app, KeyCode::Char('a'));
    fill(&mut app, &[("name", "web01"), ("host", "10.0.0.1")]);
    assert!(app.modal.is_none(), "saved");
    let session = app.db().sessions().unwrap().remove(0);
    assert_eq!(
        session.data.folder_id,
        Some(app.db().folders().unwrap()[0].id)
    );
    assert_eq!(session.data.credentials, Credentials::Inherit);
    press(&mut app, KeyCode::Char('l'));
    assert!(screen(&mut app).contains("web01  ssh 10.0.0.1:22"));
    keys(&mut app, "/web");
    assert_eq!(app.rows.len(), 1);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.connect, Some(session.id));
}

#[test]
fn invalid_input_keeps_the_form_open_with_an_error() {
    let mut app = app();
    press(&mut app, KeyCode::Char('a'));
    fill(&mut app, &[("name", "x"), ("host", "-bad")]);
    assert!(screen(&mut app).contains("invalid host"));
    press(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none() && app.rows.is_empty());
}

#[test]
fn profiles_delete_with_confirmation_and_generator() {
    let mut app = app();
    press(&mut app, KeyCode::Char('p'));
    assert_eq!(app.view, View::Profiles);
    press(&mut app, KeyCode::Char('a'));
    fill(
        &mut app,
        &[("name", "ops"), ("username", "root"), ("password", "pw")],
    );
    assert!(matches!(app.current(), Some(Row::Profile { .. })));
    press(&mut app, KeyCode::Char('d'));
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(app.rows.len(), 1);
    press(&mut app, KeyCode::Char('d'));
    press(&mut app, KeyCode::Char('s'));
    assert!(app.rows.is_empty());
    press(&mut app, KeyCode::Char('P'));
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut app).contains("entropy"));
}

#[test]
fn vim_motions_and_locked_vault_is_shown() {
    let mut app = app();
    for name in ["a", "b", "c"] {
        press(&mut app, KeyCode::Char('a'));
        fill(&mut app, &[("name", name), ("host", "h")]);
    }
    keys(&mut app, "G");
    assert_eq!(app.selected, 2);
    keys(&mut app, "gg");
    assert_eq!(app.selected, 0);
    keys(&mut app, "jjk");
    assert_eq!(app.selected, 1);
    keys(&mut app, "L");
    assert!(screen(&mut app).contains("LOCKED"));
}

#[test]
fn auto_lock_does_not_need_the_main_loop() {
    let app = app();
    app.db()
        .set_settings(sshh_core::Settings {
            auto_lock_secs: 1,
            clipboard_clear_secs: 30,
        })
        .unwrap();
    // As while a session owns the terminal: only the background thread runs.
    let secrets = app.secrets.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        secrets.housekeep();
    })
    .join()
    .unwrap();
    assert!(!app.db().is_unlocked());
}
