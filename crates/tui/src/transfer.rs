//! File transfer at a prompt, like `sftp`, while ratatui is suspended.

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Result;
use sshh_core::{Id, expand_home};
use sshh_protocols::{
    Context, Error,
    files::{self, Files, Progress, Transfer, join},
    lock,
};
use tokio::runtime::Runtime;

use crate::{
    app::App,
    term::{TerminalUi, clean, prepare, read_line},
};

const HELP: &str = "\
ls [folder]        list             cd <folder>     change remote folder
get [-f] <name>    download         lcd <folder>    change local folder
put [-f] <file>    upload           mkdir <name>    create remote folder
pwd                show the paths   q               back to the sessions
-f replaces without asking; Ctrl+C stops the copy in progress";

pub fn open(app: &mut App, id: Id, runtime: &Runtime) -> Result<()> {
    let plan = prepare(app, id)?;
    println!("Connecting to {}…", clean(&plan.name));
    let context = Context {
        db: app.database.clone(),
        ui: Arc::new(TerminalUi),
        cols: 80,
        rows: 24,
    };
    let files = runtime.block_on(async {
        tokio::select! {
            opened = files::open(plan, context) => opened,
            _ = tokio::signal::ctrl_c() => Err(Error::Cancelled),
        }
    })?;
    let mut remote = runtime.block_on(files.home())?;
    let mut local = std::env::current_dir()?;
    println!(
        "File transfer. \"help\" lists the commands.\nRemote: {}",
        clean(&remote)
    );
    loop {
        print!("sftp> ");
        io::stdout().flush()?;
        let Some(line) = read_line() else { break };
        lock(&app.database).touch();
        let (command, argument) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        let argument = argument.trim();
        if matches!(command, "q" | "quit" | "exit") {
            break;
        }
        let done = run(runtime, &files, &mut remote, &mut local, command, argument);
        if let Err(e) = done {
            println!("{}", clean(&e.to_string()));
        }
    }
    runtime.block_on(files.close());
    Ok(())
}

fn run(
    runtime: &Runtime,
    files: &Files,
    remote: &mut String,
    local: &mut PathBuf,
    command: &str,
    argument: &str,
) -> Result<()> {
    let (force, name) = match argument.strip_prefix("-f ") {
        Some(rest) => (true, rest.trim()),
        None => (false, argument),
    };
    let needs_name = matches!(command, "cd" | "lcd" | "get" | "put" | "mkdir");
    if needs_name && name.is_empty() {
        anyhow::bail!("name missing; \"help\" lists the commands");
    }
    match command {
        "" => {}
        "help" | "?" => println!("{HELP}"),
        "pwd" => println!("Remote: {}\nLocal: {}", clean(remote), local.display()),
        "ls" => {
            let path = join(remote, if name.is_empty() { "." } else { name });
            for entry in runtime.block_on(files.list(&path))? {
                let (size, mark) = if entry.dir {
                    (String::new(), "/")
                } else {
                    (entry.size.to_string(), "")
                };
                println!("{size:>12}  {}{mark}", clean(&entry.name));
            }
        }
        "cd" => {
            let path = runtime.block_on(files.resolve(&join(remote, name)))?;
            // Fails for anything that is not a folder.
            runtime.block_on(files.list(&path))?;
            *remote = path;
        }
        "lcd" => {
            let path = local.join(expand_home(Path::new(name)));
            if !path.is_dir() {
                anyhow::bail!("{} is not a folder", path.display());
            }
            *local = path.canonicalize()?;
        }
        "mkdir" => runtime.block_on(files.mkdir(&join(remote, name)))?,
        "get" => {
            let from = join(remote, name);
            let (from, into) = (from.as_str(), local.as_path());
            replacing(runtime, force, |overwrite, progress| async move {
                files.download(from, into, overwrite, &progress).await
            })?;
        }
        "put" => {
            let from = local.join(expand_home(Path::new(name)));
            let (from, into) = (&from, remote.as_str());
            replacing(runtime, force, |overwrite, progress| async move {
                files.upload(from, into, overwrite, &progress).await
            })?;
        }
        _ => anyhow::bail!("unknown command; \"help\" lists the commands"),
    }
    Ok(())
}

/// Copies, asking before replacing anything.
fn replacing<F>(runtime: &Runtime, force: bool, copy: impl Fn(bool, Progress) -> F) -> Result<()>
where
    F: Future<Output = sshh_protocols::Result<Transfer>>,
{
    let done = match watch(runtime, |progress| copy(force, progress)) {
        Err(Error::Exists(path)) => {
            print!(
                "{} already exists. Replace the existing files? [y/N] ",
                clean(&path)
            );
            io::stdout().flush()?;
            let answer = read_line().unwrap_or_default().to_lowercase();
            if !matches!(answer.as_str(), "y" | "yes") {
                return Ok(());
            }
            watch(runtime, |progress| copy(true, progress))?
        }
        other => other?,
    };
    println!("{} files, {} bytes", done.files, done.bytes);
    for path in done.skipped {
        println!("skipped: {}", clean(&path));
    }
    Ok(())
}

/// Runs a copy showing its progress; Ctrl+C stops it.
fn watch<F>(runtime: &Runtime, copy: impl FnOnce(Progress) -> F) -> sshh_protocols::Result<Transfer>
where
    F: Future<Output = sshh_protocols::Result<Transfer>>,
{
    let stop = Arc::new(AtomicBool::new(false));
    let progress: Progress = {
        let stop = stop.clone();
        Arc::new(move |name, done, size| {
            print!("\r{}: {done}/{size} byte\x1b[K", clean(name));
            let _ = io::stdout().flush();
            !stop.load(Ordering::SeqCst)
        })
    };
    let result = runtime.block_on(async {
        let copy = copy(progress);
        tokio::pin!(copy);
        loop {
            tokio::select! {
                result = &mut copy => break result,
                _ = tokio::signal::ctrl_c() => stop.store(true, Ordering::SeqCst),
            }
        }
    });
    print!("\r\x1b[K");
    result
}
