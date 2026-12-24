//! Desktop interface of SSH Happens. Commands only translate between the web
//! view and `sshh-core` / `sshh-protocols`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod check;
mod commands;
mod connections;
mod desktop;
mod exec;
mod files;
mod sync;
mod vpn;
mod web;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sshh_core::{Database, Location};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

use crate::commands::State;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("--update") => {
            // Printed as a sentence: returning it would show the error's structure.
            if let Err(e) = sshh_protocols::update::update(env!("CARGO_PKG_VERSION")) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        Some("--version" | "-V") => {
            println!("ssh-happens {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    // A database that cannot be opened (a share not mounted) is reported in the window, which
    // stays unusable until another one is opened; meanwhile an empty one stands in memory.
    let (db, unavailable) = match Location::current().and_then(|l| l.open()) {
        Ok(db) => (db, None),
        Err(e) => (Database::open_in_memory()?, Some(e.to_string())),
    };
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(State::new(Arc::new(Mutex::new(db)), unavailable))
        .manage(web::Pages::default())
        .setup(|app| {
            let handle = app.handle().clone();
            // Auto-lock and clipboard cleaning must not depend on the web view.
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let state = handle.state::<State>();
                    let now = Instant::now();
                    state.tick_clipboard(now);
                    if state.db().lock_if_idle(now).unwrap_or(false) {
                        state.forget_secrets();
                        let _ = handle.emit("locked", ());
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && (window.state::<State>().connections.any_open()
                    || window.state::<State>().files.any_open())
            {
                api.prevent_close();
                let _ = window.emit("close-requested", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::quit,
            commands::newer_version,
            commands::install_update,
            commands::open_download_page,
            commands::security_news,
            commands::open_cve,
            check::check_run,
            check::available,
            vpn::vpns,
            vpn::vpn_preview,
            vpn::save_vpn,
            vpn::delete_vpn,
            vpn::assign_vpn,
            vpn::vpn_reachable,
            vpn::vpn_start,
            vpn::vpn_approve,
            vpn::vpn_password,
            exec::saved_commands,
            exec::save_command,
            exec::delete_command,
            exec::run_command,
            exec::host_health,
            sync::sync_roots,
            sync::sync_save,
            sync::sync_stop,
            sync::sync_now,
            sync::mark_reviewed,
            desktop::desktop_open,
            desktop::desktop_input,
            desktop::desktop_clipboard,
            desktop::desktop_drawn,
            desktop::desktop_close,
            commands::backup,
            commands::database_info,
            commands::choose_database,
            commands::retry_database,
            web::web_open,
            web::web_place,
            web::web_reload,
            web::web_close,
            web::web_trust,
            commands::remote_file,
            commands::set_remote,
            commands::sync_remote,
            commands::import_rdm,
            commands::vault_state,
            commands::create_vault,
            commands::unlock,
            commands::lock_vault,
            commands::change_master,
            commands::activity,
            commands::tree,
            commands::search,
            commands::save_session,
            commands::update_sessions,
            commands::delete_session,
            commands::duplicate_session,
            commands::move_session,
            commands::save_folder,
            commands::set_folder_logo,
            commands::delete_folder,
            commands::duplicate_folder,
            commands::move_folder,
            commands::save_profile,
            commands::delete_profile,
            commands::forget_host,
            commands::generate,
            commands::copy_password,
            commands::login,
            commands::copy_text,
            commands::select_text,
            commands::selected_text,
            commands::clipboard_text,
            commands::import_csv,
            commands::import_ssh_config,
            commands::export_csv,
            commands::keepass_open,
            commands::keepass_files,
            commands::keepass_close,
            commands::keepass_copy,
            commands::keepass_link,
            commands::get_keepass_link,
            commands::get_settings,
            commands::set_settings,
            connections::connect,
            connections::send_input,
            connections::acknowledge,
            connections::cancel_connect,
            connections::resize,
            connections::disconnect,
            connections::answer,
            files::files_open,
            files::files_list,
            files::files_mkdir,
            files::files_download,
            files::files_upload,
            files::files_cancel,
            files::files_close,
        ])
        .build(tauri::generate_context!())?;
    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            handle.state::<State>().forget_secrets();
        }
    });
    Ok(())
}
