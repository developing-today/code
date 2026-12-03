//! `id mcp serve`: the stdio host for ID's general MCP gateway.

use std::io;
use std::sync::mpsc;

use anyhow::Context;
use id_caps::mcp_attach::{AttachOrigin, McpAttachRegistry, RemovabilityPolicy};
use id_caps::mcp_gateway::{GatewayInput, McpGateway, read_client_lines};

use crate::cli::McpCommand;

pub mod stdio;

use stdio::{ChangeSignal, StdioEndpointClient, StdioEndpoints};

/// Runs the general ID MCP gateway over newline-delimited JSON-RPC stdio.
///
/// Every `--stdio NAME=COMMAND` endpoint attaches at start as `stdio:NAME` with origin `flag`;
/// one that cannot be reached is reported in `id_mcp_status` and the rest still attach. The
/// built-in management tools are enabled, and a runtime attach resolves only configured stdio
/// names. Graph-backed publication resolution is not available yet.
///
/// The client is read on its own thread, so when an endpoint sends
/// `notifications/tools/list_changed` the gateway re-reads tool lists at
/// once and tells the client if the merged list changed.
///
/// # Errors
///
/// Returns an error for a malformed `--stdio` value or an I/O failure while serving the stdio
/// session.
pub fn cmd_mcp(command: McpCommand) -> anyhow::Result<()> {
    match command {
        McpCommand::Serve { stdio } => {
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
            std::thread::spawn(move || read_client_lines(io::stdin().lock(), &inputs));
            let stdout = io::stdout();
            gateway
                .serve_events(&events, stdout.lock())
                .context("serving ID MCP gateway over stdio")
        }
    }
}
