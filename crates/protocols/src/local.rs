//! A program of this computer in a pseudo-terminal, seen as a [`Connection`]: VPN clients
//! ask for passwords and one-time codes there, as they would in any terminal.

use std::{
    io::{Read, Write},
    thread,
    time::Duration,
};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::mpsc;

use crate::{Command, Connection, Error, Event, Result};

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols,
        rows,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn failed(what: impl std::fmt::Display) -> Error {
    Error::Other(what.to_string())
}

/// Starts `words[0]` with the other words as arguments. No shell is involved.
pub fn spawn(words: &[String], cols: u16, rows: u16) -> Result<Connection> {
    let (program, arguments) = words
        .split_first()
        .ok_or_else(|| Error::Other("empty command".into()))?;
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(failed)?;
    let mut command = CommandBuilder::new(program);
    command.args(arguments);
    command.env("TERM", "xterm-256color");
    if let Some(home) = std::env::var_os("HOME") {
        command.cwd(home);
    }
    let mut child = pair
        .slave
        .spawn_command(command)
        .map_err(|e| Error::Other(format!("cannot start {program}: {e}")))?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(failed)?;
    let mut writer = pair.master.take_writer().map_err(failed)?;
    let master = pair.master;

    let (command_tx, mut commands) = mpsc::channel::<Command>(64);
    let (events, event_rx) = mpsc::channel(64);
    let output = events.clone();
    let reading = thread::spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(read @ 1..) = reader.read(&mut buffer) {
            if output
                .blocking_send(Event::Output(buffer[..read].to_vec()))
                .is_err()
            {
                break;
            }
        }
    });
    let mut killer = child.clone_killer();
    let (ended_tx, ended) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let status = child.wait().ok().map(|s| s.exit_code());
        let _ = ended_tx.send(());
        // What was printed comes before the end. A child left in the background may keep the
        // terminal open, so the wait is bounded.
        for _ in 0..20 {
            if reading.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = events.blocking_send(Event::Closed(status));
    });
    thread::spawn(move || {
        while let Some(command) = commands.blocking_recv() {
            match command {
                Command::Data(data) => {
                    if writer
                        .write_all(&data)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
                Command::Resize { cols, rows } => {
                    let _ = master.resize(size(cols, rows));
                }
                Command::Close => break,
            }
        }
        // Ctrl+C first: it reaches a client run through sudo, which lets it clean up routes.
        let _ = writer.write_all(b"\x03").and_then(|()| writer.flush());
        if ended.recv_timeout(Duration::from_secs(5)).is_err() {
            let _ = killer.kill();
        }
    });
    Ok(Connection {
        commands: command_tx,
        events: event_rx,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn words(script: &str) -> Vec<String> {
        ["sh", "-c", script].map(String::from).to_vec()
    }

    async fn until(connection: &mut Connection, marker: &str, seen: &mut String) {
        while !seen.contains(marker) {
            match connection.events.recv().await.expect("events") {
                Event::Output(bytes) => seen.push_str(&String::from_utf8_lossy(&bytes)),
                other => panic!("{other:?} prima di {marker}: {seen}"),
            }
        }
    }

    #[tokio::test]
    async fn a_program_asks_and_reads_the_answer() {
        let mut connection = spawn(
            &words("printf 'codice? '; read x; echo ricevuto-$x; exit 3"),
            80,
            24,
        )
        .unwrap();
        let mut seen = String::new();
        until(&mut connection, "codice?", &mut seen).await;
        let typed = Command::Data(b"123456\r".to_vec());
        connection.commands.send(typed).await.unwrap();
        until(&mut connection, "ricevuto-123456", &mut seen).await;
        loop {
            match connection.events.recv().await.unwrap() {
                Event::Closed(code) => break assert_eq!(code, Some(3)),
                _ => continue,
            }
        }
    }

    #[tokio::test]
    async fn closing_interrupts_the_program() {
        let script = "trap 'echo pulito; exit 0' INT; echo pronto; while :; do sleep 1; done";
        let mut connection = spawn(&words(script), 80, 24).unwrap();
        let mut seen = String::new();
        until(&mut connection, "pronto", &mut seen).await;
        connection.commands.send(Command::Close).await.unwrap();
        until(&mut connection, "pulito", &mut seen).await;
    }

    #[test]
    fn a_missing_program_is_reported() {
        assert!(spawn(&["/nonexistent-client".into()], 80, 24).is_err());
    }
}
