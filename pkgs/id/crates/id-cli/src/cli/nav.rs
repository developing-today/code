//! `id nav` argument definitions: the CLI surface of the native graph
//! navigation API (#7612, record on #5831).
//!
//! The arguments map one-to-one onto
//! [`id_core::graph::navigation_wire::WireRequest`], so the CLI asks
//! exactly what the script/API and agent surfaces ask, and only the
//! printing differs.

use std::path::PathBuf;

use clap::{ArgGroup, Args, ValueEnum};

use id_core::graph::navigation_wire::{WireOp, WireRequest};

/// The five navigation operations.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavOp {
    /// The edges at a node and the node at each far end.
    Neighbors,
    /// The content that points at a node.
    Backlinks,
    /// The discussion threads a node takes part in.
    Threads,
    /// A node's edit states and forks.
    History,
    /// The shortest path to `--to`, within a depth bound.
    Path,
}

impl From<NavOp> for WireOp {
    fn from(op: NavOp) -> Self {
        match op {
            NavOp::Neighbors => Self::Neighbors,
            NavOp::Backlinks => Self::Backlinks,
            NavOp::Threads => Self::ThreadsForObject,
            NavOp::History => Self::HistoryForObject,
            NavOp::Path => Self::Path,
        }
    }
}

/// Arguments for `id nav`.
///
/// `--board-store` and `--board` are a pair: either both or neither.
/// The pair is enforced by the `board_view` group rather than by
/// mutual `requires` — a requires cycle between the two args makes
/// clap's requirement resolution recurse until the stack overflows
/// (#20645).
#[derive(Args, Debug, Clone, PartialEq, Eq)]
#[command(group(
    ArgGroup::new("board_view")
        .args(["board_store", "board"])
        .multiple(true)
        .requires_all(["board_store", "board"])
))]
pub struct NavArgs {
    /// The operation.
    #[arg(value_enum)]
    pub op: NavOp,
    /// The node to start from.
    pub target: String,
    /// A graph snapshot to walk: a JSON file of `nodes`, `edges` and the
    /// viewer's `hidden` ids. Without it, `id nav` walks the note graph of
    /// this node's event store (`--event-store`) as this node may see it:
    /// notes, their versions and authors, and the references between them.
    #[arg(long)]
    pub graph: Option<PathBuf>,
    /// A durable board receipt store to add to the event store's note
    /// graph: the composed view of `--board` joins it, with only the
    /// posts and replies that view shows and note links only to notes
    /// already in the note graph.
    #[arg(long, value_name = "PATH", conflicts_with = "graph")]
    pub board_store: Option<PathBuf>,
    /// The board, by root hash, whose view `--board-store` adds.
    #[arg(long, value_name = "HASH")]
    pub board: Option<String>,
    /// Hide this board object from your own view of `--board` (repeatable).
    #[arg(long = "hide", value_name = "HASH", requires = "board")]
    pub hide: Vec<String>,
    /// Mute this author on `--board`, by public key hex (repeatable).
    #[arg(long = "mute", value_name = "KEY", requires = "board")]
    pub mute: Vec<String>,
    /// Follow only this edge kind (repeatable), by record name such as
    /// `references` or `shared-as`.
    #[arg(long = "edge")]
    pub edges: Vec<String>,
    /// `out`, `in` or `both` (the default).
    #[arg(long)]
    pub direction: Option<String>,
    /// Resume after this cursor, from the `next:` line of an earlier page.
    #[arg(long)]
    pub cursor: Option<String>,
    /// Items per page.
    #[arg(long)]
    pub page_size: Option<usize>,
    /// For `path`: the node the path should reach.
    #[arg(long)]
    pub to: Option<String>,
    /// For `path`: the deepest walk to try.
    #[arg(long)]
    pub max_depth: Option<usize>,
    /// Print the answer as JSON, exactly as the API returns it.
    #[arg(long)]
    pub json: bool,
}

impl NavArgs {
    /// The wire request these arguments name.
    #[must_use]
    pub fn to_request(&self) -> WireRequest {
        let mut request = WireRequest::new(self.op.into(), self.target.clone());
        if !self.edges.is_empty() {
            request.edge_kinds = Some(self.edges.clone());
        }
        request.direction.clone_from(&self.direction);
        request.cursor.clone_from(&self.cursor);
        request.page_size = self.page_size;
        request.to.clone_from(&self.to);
        request.max_depth = self.max_depth;
        request
    }
}
