//! Command tree for ID's general MCP gateway.

use std::path::PathBuf;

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
    /// With `--board-store` and `--board`, the composed view of that board joins the graph, read
    /// from the store fresh for every call, as `id nav --board-store` walks it.
    Serve {
        /// A local MCP server, as `NAME=COMMAND`. Repeatable.
        #[arg(long = "stdio", value_name = "NAME=COMMAND")]
        stdio: Vec<String>,
        /// Serve the read-only `id_nav` tool over this node's event store.
        #[arg(long)]
        nav: bool,
        /// A durable board receipt store whose `--board` view joins the graph `id_nav` walks.
        #[arg(long, value_name = "PATH", requires_all = ["nav", "board"])]
        board_store: Option<PathBuf>,
        /// The board, by root hash, whose view `--board-store` adds.
        #[arg(long, value_name = "HASH", requires = "board_store")]
        board: Option<String>,
        /// Hide this board object from the served view of `--board` (repeatable).
        #[arg(long = "hide", value_name = "HASH", requires = "board")]
        hide: Vec<String>,
        /// Mute this author on `--board`, by public key hex (repeatable).
        #[arg(long = "mute", value_name = "KEY", requires = "board")]
        mute: Vec<String>,
    },
}
