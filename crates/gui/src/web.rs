//! Web sessions: a page in its own webview, laid over the pane. The page has no access to the
//! application (no permission is given to it) and nothing of it is kept after closing.

use std::{collections::HashMap, sync::Mutex};

use serde::{Deserialize, Serialize};
use sshh_core::Id;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State as Managed, Url, Webview,
    WebviewUrl,
    webview::{PageLoadEvent, WebviewBuilder},
};

use crate::commands::{Failure, Reply, State};

/// Where the pane is, in the pixels of the main page.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// A certificate that needs the user before the page can be shown.
#[derive(Debug, Clone, Serialize)]
pub struct Certificate {
    key: u64,
    host: String,
    port: u16,
    fingerprint: String,
    /// Set when another one was accepted before: it is then not accepted.
    stored: Option<String>,
}

/// Certificates waiting for an answer, by pane.
#[derive(Default)]
pub struct Pending(Mutex<HashMap<u64, Certificate>>);

fn label(key: u64) -> String {
    format!("web-{key}")
}

fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::from(sshh_protocols::Error::Other(format!("web page: {error}")))
}

fn webview(app: &AppHandle, key: u64) -> Option<Webview> {
    app.get_webview(&label(key))
}

/// The address to open, unless a change brought by sync has to be accepted first.
fn address(state: &State, session: Id) -> Reply<Url> {
    let db = state.db();
    match db.web_address_to_open(session)? {
        Some(address) => address.parse().map_err(failed),
        None => Err(sshh_protocols::review(&db, session)?.into()),
    }
}

// Async: creating a webview from a synchronous command stops the application on Windows.
#[tauri::command]
pub async fn web_open(app: AppHandle, key: u64, session_id: Id, rect: Rect) -> Reply {
    let url = address(&app.state::<State>(), session_id)?;
    let window = app.get_window("main").ok_or_else(|| failed("no window"))?;
    let blank: Url = "about:blank".parse().map_err(failed)?;
    let events = app.clone();
    let builder = WebviewBuilder::new(label(key), WebviewUrl::External(blank))
        .incognito(true)
        .on_navigation(|url| {
            matches!(url.scheme(), "http" | "https") || url.as_str() == "about:blank"
        })
        .on_page_load(move |_, page| {
            if matches!(page.event(), PageLoadEvent::Finished) && page.url().scheme() != "about" {
                let _ = events.emit_to("main", "web-loaded", key);
            }
        });
    let child = window
        .add_child(
            builder,
            LogicalPosition::new(rect.x, rect.y),
            LogicalSize::new(rect.width, rect.height),
        )
        .map_err(failed)?;
    // Watched before the first real page is asked for.
    watch_certificates(&app, &child, key)?;
    child.navigate(url).map_err(failed)
}

/// `rect` is where to show the page, nothing hides it.
#[tauri::command]
pub fn web_place(app: AppHandle, key: u64, rect: Option<Rect>) -> Reply {
    let Some(child) = webview(&app, key) else {
        return Ok(());
    };
    match rect {
        Some(r) => {
            child
                .set_position(LogicalPosition::new(r.x, r.y))
                .map_err(failed)?;
            child
                .set_size(LogicalSize::new(r.width, r.height))
                .map_err(failed)?;
            child.show().map_err(failed)
        }
        None => child.hide().map_err(failed),
    }
}

#[tauri::command]
pub fn web_reload(app: AppHandle, state: Managed<'_, State>, key: u64, session_id: Id) -> Reply {
    let url = address(&state, session_id)?;
    match webview(&app, key) {
        Some(child) => child.navigate(url).map_err(failed),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn web_close(app: AppHandle, pending: Managed<'_, Pending>, key: u64) -> Reply {
    pending
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key);
    match webview(&app, key) {
        Some(child) => child.close().map_err(failed),
        None => Ok(()),
    }
}

/// The user has seen the fingerprint: remember it and load the page again.
#[tauri::command]
pub fn web_trust(
    app: AppHandle,
    state: Managed<'_, State>,
    pending: Managed<'_, Pending>,
    key: u64,
    session_id: Id,
) -> Reply {
    let waiting = pending
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key)
        .ok_or_else(|| failed("no certificate to accept"))?;
    state.db().trust_host(
        sshh_core::HostKind::Web,
        &waiting.host,
        waiting.port,
        &waiting.fingerprint,
    )?;
    web_reload(app, state, key, session_id)
}

/// WebKitGTK refuses a certificate it cannot verify. Here it is accepted only if the user
/// already did, and asked otherwise; a different one is blocked.
#[cfg(target_os = "linux")]
fn watch_certificates(app: &AppHandle, child: &Webview, key: u64) -> Reply {
    use sha2::{Digest, Sha256};
    use sshh_core::{HostKind, Trust};
    use webkit2gtk::{WebContextExt, WebViewExt, gio::prelude::TlsCertificateExt};

    let app = app.clone();
    child
        .with_webview(move |platform| {
            platform.inner().connect_load_failed_with_tls_errors(
                move |view, address, certificate, _| {
                    let Ok(url) = address.parse::<Url>() else {
                        return false;
                    };
                    let (Some(host), Some(port), Some(pem)) = (
                        url.host_str(),
                        url.port_or_known_default(),
                        certificate.certificate_pem(),
                    ) else {
                        return false;
                    };
                    let fingerprint: String = Sha256::digest(pem.as_bytes())
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect();
                    let trust = app.state::<State>().db().check_host(
                        HostKind::Web,
                        host,
                        port,
                        &fingerprint,
                    );
                    let stored = match trust {
                        Ok(Trust::Trusted) => {
                            let Some(context) = view.web_context() else {
                                return false;
                            };
                            context.allow_tls_certificate_for_host(certificate, host);
                            view.load_uri(address);
                            return true;
                        }
                        Ok(Trust::Unknown) => None,
                        Ok(Trust::Changed { stored }) => Some(stored),
                        Err(_) => return false,
                    };
                    let question = Certificate {
                        key,
                        host: host.to_owned(),
                        port,
                        fingerprint,
                        stored,
                    };
                    if question.stored.is_none() {
                        app.state::<Pending>()
                            .0
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(key, question.clone());
                    }
                    let _ = app.emit_to("main", "web-certificate", question);
                    true
                },
            );
        })
        .map_err(failed)
}

/// Elsewhere the system webview keeps its own rules.
#[cfg(not(target_os = "linux"))]
fn watch_certificates(_: &AppHandle, _: &Webview, _: u64) -> Reply {
    Ok(())
}
