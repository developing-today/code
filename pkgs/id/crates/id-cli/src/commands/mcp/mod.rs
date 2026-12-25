//! `id mcp serve`: the stdio host for ID's general MCP gateway.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc;

use anyhow::{Context, bail};
use id_caps::mcp_attach::{AttachOrigin, McpAttachRegistry, RemovabilityPolicy};
use id_caps::mcp_gateway::{GatewayInput, McpGateway, read_client_lines};

use crate::cli::McpCommand;
use crate::commands::doc::open_events;
use crate::commands::nav::{EventStoreNav, NavExtend};

pub mod stdio;

use stdio::{ChangeSignal, StdioEndpointClient, StdioEndpoints};

/// Runs the general ID MCP gateway over newline-delimited JSON-RPC stdio.
///
/// Every `--stdio NAME=COMMAND` endpoint attaches at start as `stdio:NAME` with origin `flag`;
/// one that cannot be reached is reported in `id_mcp_status` and the rest still attach. The
/// built-in management tools are enabled, and a runtime attach resolves only configured stdio
/// names. Graph-backed publication resolution is not available yet. With `--nav`, the
/// read-only `id_nav` tool walks this node's note graph in `event_store` through the same
/// executor `id nav` uses (#7612).
///
/// The client is read on its own thread, so when an endpoint sends
/// `notifications/tools/list_changed` the gateway re-reads tool lists at
/// once and tells the client if the merged list changed.
///
/// # Errors
///
/// Returns an error for a malformed `--stdio` value, an event store that cannot be opened
/// for `--nav`, `--board-store` (this crate has no board store; the `id` binary serves it
/// through [`cmd_mcp_with`]), or an I/O failure while serving the stdio session.
pub async fn cmd_mcp(event_store: Option<PathBuf>, command: McpCommand) -> anyhow::Result<()> {
    if let McpCommand::Serve {
        board_store: Some(_),
        ..
    } = &command
    {
        bail!("--board-store needs the board adapter of the id binary");
    }
    cmd_mcp_with(event_store, command, None).await
}

/// Runs the gateway as [`cmd_mcp`] does, with `extend` added to the graph `id_nav` walks on
/// every call. The `id` binary passes its board adapter for `--board-store`.
///
/// # Errors
///
/// As [`cmd_mcp`], except that `--board-store` is accepted.
pub async fn cmd_mcp_with(
    event_store: Option<PathBuf>,
    command: McpCommand,
    extend: Option<NavExtend>,
) -> anyhow::Result<()> {
    match command {
        McpCommand::Serve { stdio, nav, .. } => {
            let nav = if nav {
                let events = open_events(event_store).await?;
                Some(match extend {
                    Some(extend) => EventStoreNav::with_extend(events, extend),
                    None => EventStoreNav::new(events),
                })
            } else {
                None
            };
            let endpoints = StdioEndpoints::parse(&stdio).map_err(anyhow::Error::msg)?;
            let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
            // Every target is a configured name, so each one stages.
            let _ = registry.attach(endpoints.targets(), AttachOrigin::Flag, &endpoints);
            let (inputs, events) = mpsc::channel();
            let changes = inputs.clone();
            let client = StdioEndpointClient::with_change_signal(
                endpoints.clone(),
                ChangeSignal::new(move || {
                    let _ = changes.send(GatewayInput::UpstreamChanged);
                }),
            );
            let mut gateway =
                McpGateway::new(registry, Box::new(endpoints), Box::new(client), true);
            if let Some(nav) = nav {
                gateway = gateway.with_navigation(Box::new(nav));
            }
            std::thread::spawn(move || read_client_lines(io::stdin().lock(), &inputs));
            let stdout = io::stdout();
            gateway
                .serve_events(&events, stdout.lock())
                .context("serving ID MCP gateway over stdio")
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[tokio::test]
    async fn the_crate_alone_refuses_a_board_store() {
        let dir = tempfile::tempdir().unwrap();
        let command = McpCommand::Serve {
            stdio: Vec::new(),
            nav: true,
            board_store: Some(dir.path().join("boards.sqlite")),
            board: Some("a".repeat(64)),
            hide: Vec::new(),
            mute: Vec::new(),
        };
        let err = cmd_mcp(Some(dir.path().join("events")), command)
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("--board-store"), "{err:#}");
        assert!(
            !dir.path().join("events").exists(),
            "refused before opening the store"
        );
    }
}
