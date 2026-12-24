//! One command on a server, without a shell session: only its output comes back.

use std::time::Duration;

use russh::ChannelMsg;
use sshh_core::Protocol;
use tokio::time::Instant;

use crate::{
    Context, Error, Plan, Result,
    ssh::{self, Chain, RemoteTargets},
};

/// How long a saved command may run.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// Output kept; what comes after is thrown away.
const MAX_OUTPUT: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Exit status, if the command ended and the server reported one.
    pub status: Option<u32>,
    /// Standard output and error, without control characters.
    pub text: String,
    /// Some output was thrown away.
    pub truncated: bool,
    /// Stopped waiting: the command had not ended.
    pub timed_out: bool,
}

/// Keeps what a terminal would show as text: colour codes and other sequences are removed.
pub(crate) fn printable(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // "ESC [ parameters letter": skipped as a whole.
            if chars.next_if_eq(&'[').is_some() {
                for c in chars.by_ref() {
                    if ('\x40'..='\x7e').contains(&c) {
                        break;
                    }
                }
            }
        } else if c == '\n' || c == '\t' || !c.is_control() {
            clean.push(c);
        }
    }
    clean.trim_matches('\n').trim_end().to_owned()
}

pub(crate) async fn on_chain(chain: &Chain, command: &str, limit: Duration) -> Result<Output> {
    let deadline = Instant::now() + limit;
    let start = async {
        let channel = chain.target().channel_open_session().await?;
        channel.exec(true, command).await?;
        Ok::<_, Error>(channel)
    };
    let mut channel = tokio::time::timeout_at(deadline, start)
        .await
        .map_err(|_| Error::Other("the server did not start the command in time".into()))??;
    let mut output = Vec::new();
    let mut result = Output {
        status: None,
        text: String::new(),
        truncated: false,
        timed_out: false,
    };
    loop {
        let message = match tokio::time::timeout_at(deadline, channel.wait()).await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(_) => {
                result.timed_out = true;
                break;
            }
        };
        match message {
            ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                let room = MAX_OUTPUT.saturating_sub(output.len());
                result.truncated |= data.len() > room;
                output.extend_from_slice(&data[..data.len().min(room)]);
            }
            ChannelMsg::ExitStatus { exit_status } => result.status = Some(exit_status),
            ChannelMsg::Failure => {
                return Err(Error::Other(
                    "the server does not allow running commands".into(),
                ));
            }
            _ => {}
        }
    }
    result.text = printable(&output);
    Ok(result)
}

/// Logs in like any other connection, runs `command` and leaves.
pub async fn run(plan: Plan, context: Context, command: &str) -> Result<Output> {
    if plan.protocol != Protocol::Ssh {
        return Err(Error::Other("commands run only on SSH hosts".into()));
    }
    let chain = ssh::open_chain(
        &plan.hops,
        &context.db,
        &context.ui,
        RemoteTargets::default(),
    )
    .await?;
    let output = on_chain(&chain, command, TIMEOUT).await;
    chain.close().await;
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_and_control_characters_are_removed() {
        assert_eq!(
            printable(b"\n\x1b[1;32mUp\x1b[0m\t2h\r\n\x07fine\n\n"),
            "Up\t2h\nfine"
        );
    }
}
