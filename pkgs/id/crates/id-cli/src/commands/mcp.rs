//! `id mcp serve`: the stdio host for ID's general MCP gateway.

use std::io;

use anyhow::Context;
use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{McpEndpointClient, McpGateway, McpUpstreamError};
use serde_json::Value;

use crate::cli::McpCommand;

struct UnconfiguredPublicationResolver;

impl McpPublicationResolver for UnconfiguredPublicationResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        McpResolution::Unresolved {
            reason: format!("graph publication resolution is not configured for {target}"),
        }
    }
}

struct UnavailableEndpointClient;

impl McpEndpointClient for UnavailableEndpointClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        Err(format!(
            "MCP endpoint transport is not configured for {endpoint}"
        ))
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Err(McpUpstreamError::Transport(format!(
            "MCP endpoint transport is not configured for {endpoint} (tool {tool})"
        )))
    }
}

/// Runs the general ID MCP gateway over newline-delimited JSON-RPC stdio.
///
/// The current host enables the gateway's built-in management tools. Graph-backed publication
/// resolution and endpoint forwarding remain unavailable until their host adapters land.
///
/// # Errors
///
/// Returns an error for an I/O failure while serving the stdio session.
pub fn cmd_mcp(command: McpCommand) -> anyhow::Result<()> {
    match command {
        McpCommand::Serve => {
            let registry = McpAttachRegistry::new(RemovabilityPolicy::default());
            let mut gateway = McpGateway::new(
                registry,
                Box::new(UnconfiguredPublicationResolver),
                Box::new(UnavailableEndpointClient),
                true,
            );
            let stdin = io::stdin();
            let stdout = io::stdout();
            gateway
                .serve_stdio(stdin.lock(), stdout.lock())
                .context("serving ID MCP gateway over stdio")
        }
    }
}
