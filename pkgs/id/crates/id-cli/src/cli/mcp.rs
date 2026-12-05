//! Command tree for ID's general MCP gateway.

use clap::Subcommand;

/// Commands for the general MCP gateway, separate from the agent-in-worlds bridge.
#[derive(Subcommand, Debug)]
pub enum McpCommand {
    /// Serve the general ID MCP gateway over newline-delimited stdio.
    ///
    /// Each `--stdio NAME=COMMAND` names a local MCP server that `id` starts with `sh -c` and
    /// speaks to over its stdin and stdout. It attaches at start as `stdio:NAME`, and its tools
    /// are listed as `<name>_<tool>`. A runtime `id_mcp_attach` can attach only names configured
    /// here. Graph-backed publication resolution is not available yet, so other targets are
    /// reported as unresolved.
    ///
    /// `--nav` adds the read-only `id_nav` tool: one call of the native navigation API
    /// (neighbors, backlinks, threads-for-object, history-for-object, bounded path) over this
    /// node's note graph in `--event-store`, answered exactly as `id nav --json` answers it.
    Serve {
        /// A local MCP server, as `NAME=COMMAND`. Repeatable.
        #[arg(long = "stdio", value_name = "NAME=COMMAND")]
        stdio: Vec<String>,
        /// Serve the read-only `id_nav` tool over this node's event store.
        #[arg(long)]
        nav: bool,
    },
}
