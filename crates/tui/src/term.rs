//! A session in the current terminal, with ratatui suspended.

use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Result;
use ratatui::crossterm::terminal;
use sshh_core::{Id, KeePassFile, Protocol, Secret};
use sshh_protocols::{
    BoxFuture, Command, Connection, Context, Error, Event, HostQuestion, Plan, Prompt, SharedDb,
    Ui, connector, lock,
};
use tokio::sync::mpsc;

use crate::app::App;

/// Questions asked on the plain terminal, before the session takes it over.
pub(crate) struct TerminalUi;

pub(crate) fn read_line() -> Option<String> {
    let mut line = String::new();
    io::stdin().read_line(&mut line).ok()?;
    Some(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// Server-provided text must not drive the terminal.
pub(crate) fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub(crate) fn prompt_secret(message: &str) -> Option<Secret> {
    rpassword::prompt_password(format!("{}: ", clean(message)))
        .ok()
        .filter(|p| !p.is_empty())
        .map(Secret::new)
}

impl Ui for TerminalUi {
    fn confirm_host(&self, q: HostQuestion) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            println!(
                "\nFirst connection to {}:{}\n{}: {}",
                clean(&q.host),
                q.port,
                q.kind,
                q.fingerprint
            );
            print!("Compare the fingerprint. Accept and save? [y/N] ");
            let _ = io::stdout().flush();
            matches!(
                read_line().map(|l| l.to_lowercase()).as_deref(),
                Some("y" | "yes")
            )
        })
    }

    fn ask(&self, prompt: Prompt) -> BoxFuture<'_, Option<Secret>> {
        Box::pin(async move {
            if prompt.secret {
                prompt_secret(&prompt.message)
            } else {
                print!("{}: ", clean(&prompt.message));
                let _ = io::stdout().flush();
                read_line().filter(|l| !l.is_empty()).map(Secret::new)
            }
        })
    }
}

/// Reads the database, asking for whatever is still locked.
pub(crate) fn prepare(app: &mut App, id: Id) -> Result<Plan> {
    loop {
        let plan = {
            let keepass = app.secrets.keepass();
            Plan::prepare(&app.db(), id, &keepass)
        };
        match plan {
            Ok(plan) => return Ok(plan),
            Err(Error::Core(sshh_core::Error::Locked)) => {
                let password = prompt_secret("Master password").ok_or(Error::Cancelled)?;
                lock(&app.database).unlock(&password)?;
            }
            Err(Error::KeePassLocked { path, keyfile }) => {
                let password =
                    prompt_secret(&format!("Password of {} (empty: cancel)", path.display()))
                        .ok_or(Error::Cancelled)?;
                let file = KeePassFile::open(&path, Some(&password), keyfile.as_deref())?;
                app.remember_keepass(file);
            }
            Err(Error::NeedsReview { session, message }) => {
                println!("{}", clean(&message));
                print!("Continue? (y/N): ");
                io::stdout().flush()?;
                let mut answer = String::new();
                io::stdin().read_line(&mut answer)?;
                if !answer.trim().eq_ignore_ascii_case("y") {
                    return Err(Error::Cancelled.into());
                }
                app.db().reviewed(session)?;
            }
            Err(e) => return Err(e.into()),
        }
    }
}

pub fn open(app: &mut App, id: Id, runtime: &tokio::runtime::Runtime) -> Result<()> {
    let plan = prepare(app, id)?;
    let (protocol, name) = (plan.protocol, plan.name.clone());
    println!("Connecting to {}…", clean(&name));
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    let context = Context {
        db: app.database.clone(),
        ui: Arc::new(TerminalUi),
        cols,
        rows,
    };
    let connection = runtime.block_on(async {
        tokio::select! {
            connected = connector(protocol).connect(plan, context) => connected,
            _ = tokio::signal::ctrl_c() => Err(Error::Cancelled),
        }
    })?;
    if protocol == Protocol::Ssh {
        let status = runtime.block_on(attach(connection, (cols, rows), app.database.clone()))?;
        reset_terminal()?;
        let code = status.map_or_else(String::new, |c| format!(" (code {c})"));
        println!("\r\nSession closed{code}. Press Enter to go back.");
        let _ = read_line();
    } else {
        app.info(format!("{name}: starting the RDP client"));
        app.running.push((name, connection));
    }
    Ok(())
}

/// Undo modes the remote program may have left on.
fn reset_terminal() -> io::Result<()> {
    let mut out = io::stdout();
    out.write_all(
        b"\x1b[?1049l\x1b[?25h\x1b[0m\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b>\x1b[?1l",
    )?;
    out.flush()
}

async fn attach(
    mut connection: Connection,
    size: (u16, u16),
    database: SharedDb,
) -> Result<Option<u32>> {
    terminal::enable_raw_mode()?;
    let stop = Arc::new(AtomicBool::new(false));
    let input = {
        let stop = stop.clone();
        let commands = connection.commands.clone();
        std::thread::spawn(move || input::forward(&commands, &stop, size, &database))
    };
    let mut out = io::stdout();
    let mut status = None;
    while let Some(event) = connection.events.recv().await {
        let written = match event {
            Event::Output(data) => out.write_all(&data),
            Event::Notice(n) => write!(out, "\r\n[sshh] {}\r\n", clean(&n)),
            Event::Lost => write!(out, "\r\n[sshh] connection lost\r\n"),
            Event::Closed(code) => {
                status = code;
                break;
            }
        };
        if written.and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = input.join();
    terminal::disable_raw_mode()?;
    Ok(status)
}

fn resize(commands: &mpsc::Sender<Command>, size: &mut (u16, u16)) {
    if let Ok(now) = terminal::size()
        && now != *size
    {
        *size = now;
        let _ = commands.blocking_send(Command::Resize {
            cols: now.0,
            rows: now.1,
        });
    }
}

#[cfg(unix)]
mod input {
    //! Raw bytes from stdin: every key sequence reaches the server untouched.

    use super::*;
    use rustix::{
        event::{PollFd, PollFlags, Timespec, poll},
        io::Errno,
        stdio::stdin,
    };

    pub fn forward(
        commands: &mpsc::Sender<Command>,
        stop: &AtomicBool,
        mut size: (u16, u16),
        database: &SharedDb,
    ) {
        let timeout = Timespec {
            tv_sec: 0,
            tv_nsec: 50_000_000,
        };
        let mut buffer = [0u8; 4096];
        while !stop.load(Ordering::Relaxed) {
            resize(commands, &mut size);
            let fd = stdin();
            let mut fds = [PollFd::new(&fd, PollFlags::IN)];
            match poll(&mut fds, Some(&timeout)) {
                Ok(0) | Err(Errno::INTR) => continue,
                Ok(_) => {}
                Err(_) => break,
            }
            match rustix::io::read(fd, &mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    // Typing in a session counts as activity.
                    lock(database).touch();
                    if commands
                        .blocking_send(Command::Data(buffer[..n].to_vec()))
                        .is_err()
                    {
                        return;
                    }
                }
                Err(Errno::INTR | Errno::AGAIN) => {}
                Err(_) => break,
            }
        }
    }
}

#[cfg(windows)]
mod input {
    //! Windows delivers key events: encode them as an xterm would.

    use std::time::Duration;

    use super::*;
    use ratatui::crossterm::event::{self, Event as Input, KeyCode, KeyEventKind, KeyModifiers};

    pub fn forward(
        commands: &mpsc::Sender<Command>,
        stop: &AtomicBool,
        mut size: (u16, u16),
        database: &SharedDb,
    ) {
        while !stop.load(Ordering::Relaxed) {
            resize(commands, &mut size);
            if !event::poll(Duration::from_millis(50)).unwrap_or(false) {
                continue;
            }
            let Ok(Input::Key(key)) = event::read() else {
                continue;
            };
            if key.kind == KeyEventKind::Release {
                continue;
            }
            lock(database).touch();
            let bytes: Vec<u8> = match key.code {
                KeyCode::Char(c) if key.modifiers == KeyModifiers::CONTROL => {
                    vec![(c.to_ascii_lowercase() as u8) & 0x1f]
                }
                KeyCode::Char(c) => c.to_string().into_bytes(),
                KeyCode::Enter => b"\r".to_vec(),
                KeyCode::Backspace => vec![0x7f],
                KeyCode::Tab => b"\t".to_vec(),
                KeyCode::Esc => vec![0x1b],
                KeyCode::Up => b"\x1b[A".to_vec(),
                KeyCode::Down => b"\x1b[B".to_vec(),
                KeyCode::Right => b"\x1b[C".to_vec(),
                KeyCode::Left => b"\x1b[D".to_vec(),
                KeyCode::Home => b"\x1b[H".to_vec(),
                KeyCode::End => b"\x1b[F".to_vec(),
                KeyCode::Delete => b"\x1b[3~".to_vec(),
                KeyCode::PageUp => b"\x1b[5~".to_vec(),
                KeyCode::PageDown => b"\x1b[6~".to_vec(),
                _ => continue,
            };
            if commands.blocking_send(Command::Data(bytes)).is_err() {
                return;
            }
        }
    }
}
