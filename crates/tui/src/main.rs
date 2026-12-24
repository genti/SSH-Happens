//! `sshh`: the terminal interface of SSH Happens.

mod app;
mod dialogs;
mod form;
mod term;
#[cfg(test)]
mod tests;
mod transfer;
mod ui;

use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result};
use ratatui::crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyEventKind,
    },
    execute,
};
use sshh_core::{Location, Source};
use std::path::Path;

use crate::app::App;

fn modes(on: bool) -> io::Result<()> {
    if on {
        execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)
    } else {
        execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste)
    }
}

const USAGE: &str = "\
Usage: sshh                      SSH Happens text interface
       sshh --db <folder|file>    use the database there (a share too), remembering it;
                                 if there is none, the one in use is copied there
       sshh --db-default          go back to the local database
       sshh --db-info             show which database is in use
       sshh --update              download and install the latest published version
       sshh --version
SSHH_DB=<file> picks a database for a single run.";

/// Changes the database of this computer, for GUI and TUI.
fn choose_database(target: Option<&Path>) -> Result<()> {
    // Nothing to copy from if the current one cannot be opened.
    let current = Location::current()?.open().ok();
    Location::choose(current.as_ref(), target)?;
    drop(current);
    show_database()
}

fn show_database() -> Result<()> {
    let location = Location::current()?;
    let how = match location.source {
        Source::Default => "local default",
        Source::Chosen => "chosen",
        Source::Environment => "from SSHH_DB",
    };
    println!("Database ({how}): {}", location.path.display());
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().map(|a| a.to_str()) {
        None => {}
        Some(Some("--version" | "-V")) => {
            println!("sshh {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(Some("--update")) => {
            return Ok(sshh_protocols::update::update(env!("CARGO_PKG_VERSION"))?);
        }
        Some(Some("--db")) => {
            let target = args.next().context("give the folder or file")?;
            // A relative path is meant from where the command is typed.
            let target = sshh_core::expand_home(Path::new(&target));
            return choose_database(Some(&std::path::absolute(target)?));
        }
        Some(Some("--db-default")) => return choose_database(None),
        Some(Some("--db-info")) => return show_database(),
        _ => {
            println!("{USAGE}");
            return Ok(());
        }
    }
    let location = Location::current()?;
    let db = location.open().with_context(|| {
        format!(
            "cannot open {}\nMount the share, or use: sshh --db-default",
            location.path.display()
        )
    })?;
    let runtime = tokio::runtime::Runtime::new()?;
    let mut app = App::new(Arc::new(Mutex::new(db)))?;
    app.ask_master_password()?;
    // Its own thread: a session or a prompt blocks the main loop.
    let secrets = app.secrets.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            secrets.housekeep();
        }
    });

    let mut terminal = ratatui::try_init()?;
    modes(true)?;
    let result = run(&mut terminal, &mut app, &runtime);
    app.flush_clipboard();
    let _ = modes(false);
    ratatui::restore();
    result
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    runtime: &tokio::runtime::Runtime,
) -> Result<()> {
    let mut redraw = true;
    while !app.quit {
        if redraw {
            terminal.draw(|frame| ui::draw(frame, app))?;
        }
        redraw = false;
        if event::poll(Duration::from_millis(200))? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => app.key(key),
                Event::Mouse(mouse) => app.mouse(mouse),
                Event::Paste(text) => app.paste(&text),
                _ => {}
            }
            redraw = true;
        }
        redraw |= app.tick();
        let shell = app.connect.take().map(|id| (id, false));
        if let Some((id, files)) = shell.or_else(|| app.transfer.take().map(|id| (id, true))) {
            modes(false)?;
            ratatui::restore();
            println!();
            let done = if files {
                transfer::open(app, id, runtime)
            } else {
                term::open(app, id, runtime)
            };
            if let Err(e) = done {
                println!("\r\n{e}\r\n\r\nPress Enter to go back.");
                let _ = io::stdin().read_line(&mut String::new());
            }
            *terminal = ratatui::try_init()?;
            modes(true)?;
            terminal.clear()?;
            app.refresh()?;
            redraw = true;
        }
    }
    Ok(())
}
