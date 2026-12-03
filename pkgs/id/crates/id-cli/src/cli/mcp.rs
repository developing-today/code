//! Command tree for ID's general MCP gateway.

use clap::Subcommand;

/// Commands for the general MCP gateway, separate from the agent-in-worlds bridge.
#[derive(Subcommand, Debug)]
pub enum McpCommand {
    /// Serve the general ID MCP gateway over newline-delimited stdio.
    ///
    /// This host currently has no graph-backed publication resolver. The built-in management
    /// tools are available, while attach requests are reported as unresolved until that slice
    /// lands.
    Serve,
}
