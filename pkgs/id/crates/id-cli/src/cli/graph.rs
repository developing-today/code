//! Portable graph arguments. The host alone selects a collection and paths.
use std::path::PathBuf;

use clap::{Args, Subcommand};

/// Pure evaluation requires no store. Other commands use the explicitly named directory.
#[derive(Args, Debug)]
pub struct GraphArgs {
    /// Private graph collection directory.
    #[arg(long)]
    pub store: Option<PathBuf>,
    /// Inline payload threshold in bytes. Zero stores nonempty files in the bucket.
    #[arg(long, default_value_t = 4096)]
    pub inline: u64,
    /// Native operation.
    #[command(subcommand)]
    pub command: GraphCommand,
}

/// Operations on a single portable collection.
#[derive(Subcommand, Debug)]
pub enum GraphCommand {
    /// Evaluate an explicit snapshot and app operations from JSON on stdin, without storage.
    Eval,
    /// Apply an app proposal from stdin as a single transaction.
    Apply,
    /// Print a JSON descriptor map for pure evaluation.
    Snapshot,
    /// Inspect a descriptor and its direct assertions.
    Show {
        /// Descriptor ID.
        id: String,
    },
    /// Add local bytes and a file descriptor.
    Add {
        /// Source file.
        path: PathBuf,
        /// Display name, defaulting to the file name.
        #[arg(long)]
        label: Option<String>,
        /// Inert locator to carry in the descriptor. Repeatable.
        #[arg(long)]
        source: Vec<String>,
        /// bytes, text, json or record.
        #[arg(long, default_value = "bytes")]
        format: String,
    },
    /// Register a known hash and source labels without the file.
    Ref {
        /// Content ID.
        hash: String,
        /// Display label.
        label: String,
        /// Exact payload length.
        #[arg(long)]
        size: u64,
        /// Source locator. Repeatable.
        #[arg(long)]
        source: Vec<String>,
        /// bytes, text, json or record.
        #[arg(long, default_value = "bytes")]
        format: String,
    },
    /// Verify bytes and fill all local descriptors referencing a hash.
    Hydrate {
        /// Content ID.
        hash: String,
        /// Local input file.
        path: PathBuf,
    },
    /// Copy verified file bytes to a new path.
    Get {
        /// Descriptor ID.
        id: String,
        /// Destination file.
        path: PathBuf,
    },
    /// Create a directed or symmetric link between descriptors, including other links.
    Link {
        /// Source ID.
        from: String,
        /// Exact relationship name.
        relation: String,
        /// Target ID.
        to: String,
        /// Explanatory text.
        #[arg(long, default_value = "")]
        note: String,
        /// Create a single symmetric fact.
        #[arg(long)]
        undirected: bool,
    },
    /// Annotate a descriptor with a typed assertion.
    Property {
        /// Descriptor to annotate.
        subject: String,
        /// Exact property name.
        key: String,
        /// JSON string, boolean or safe integer.
        #[arg(allow_negative_numbers = true)]
        value: String,
    },
    /// Run a bounded MATCH with ID projections.
    Match {
        /// Query text.
        pattern: String,
    },
    /// Read a structured JSON graph query from stdin.
    Query,
    /// Preview an explicit selection, or export its verified pack.
    Share(ShareArgs),
    /// Request missing or damaged content for one reference pack.
    Missing {
        /// Local reference pack.
        #[arg(long)]
        pack: PathBuf,
    },
    /// Merge a verified pack without removing existing local data.
    Unpack {
        /// Input pack.
        path: PathBuf,
        /// Verify a trusted reference pin.
        #[arg(long, conflicts_with = "requested")]
        expect_pin: Option<String>,
        /// Require a full reply to this saved request.
        #[arg(long)]
        requested: Option<PathBuf>,
    },
}

/// Select only requested IDs and dependencies. No implicit whole-store export.
#[derive(Args, Debug)]
pub struct ShareArgs {
    /// Select one descriptor. Repeat for multiple roots.
    #[arg(long, required_unless_present = "pattern", conflicts_with = "pattern")]
    pub root: Vec<String>,
    /// Select the IDs returned by this MATCH.
    #[arg(long = "match")]
    pub pattern: Option<String>,
    /// Include all other descriptors of the same bytes.
    #[arg(long)]
    pub aliases: bool,
    /// Include nested assertions on all selected descriptors.
    #[arg(long, conflicts_with = "key")]
    pub properties: bool,
    /// Include assertions with this exact key. Repeatable.
    #[arg(long)]
    pub key: Vec<String>,
    /// Write a new pack instead of printing the preview.
    #[arg(long)]
    pub pack: Option<PathBuf>,
    /// Include source bytes.
    #[arg(long, requires = "pack")]
    pub full: bool,
    /// Stop if the reference inventory changed.
    #[arg(long)]
    pub expect_pin: Option<String>,
    /// Satisfy this scoped request, limited to the selected file IDs.
    #[arg(long, requires_all = ["full", "pack"])]
    pub requested: Option<PathBuf>,
}
