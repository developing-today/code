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

/// Owner-authorized local admission of a signed Explorer decision.
#[derive(Args, Debug)]
pub struct DocumentMergeArgs {
    /// Exact authorized descriptor.
    pub doc: String,
    /// Signed note heads in reviewed order, left first.
    pub left: String,
    /// Signed head on the right.
    pub right: String,
    /// Trusted public note owner key, lowercase hex.
    #[arg(long)]
    pub note_owner: String,
    /// Editor build graph ID for the signed batches.
    #[arg(long)]
    pub editor_build: String,
    /// Historical grant ID for every included edit.
    #[arg(long)]
    pub authority: String,
    /// Independently approved catalog home public key.
    #[arg(long)]
    pub home: String,
    /// Authorized namespace owner account.
    #[arg(long)]
    pub actor: String,
    /// Authorized namespace era.
    #[arg(long)]
    pub era: String,
    /// Authorized actor public key, lowercase hex.
    #[arg(long)]
    pub signer: String,
    /// Catalog authorization ID for this merge.
    #[arg(long)]
    pub authorization: String,
    /// Expected signed decision ID from Explorer.
    #[arg(long)]
    pub catalog: String,
    /// Absolute trusted Node 24 executable path.
    #[arg(long)]
    pub node: PathBuf,
    /// Local, approved editor replay bundle.
    #[arg(long)]
    pub editor: PathBuf,
    /// Expected content ID of the exact editor bundle bytes.
    #[arg(long)]
    pub editor_pin: String,
    /// Confirm this preview ID with the existing local note key.
    #[arg(long, conflicts_with = "verify")]
    pub review: Option<String>,
    /// Verify a previously recorded merge head without signing.
    #[arg(long)]
    pub verify: Option<String>,
}

/// Operations on a single portable collection.
#[derive(Subcommand, Debug)]
pub enum GraphCommand {
    /// Manage signed branches of one exact owner binding in this collection.
    Fork(ForkArgs),
    /// Discover all signed heads, parent links and Explorer object IDs without reading PM bodies.
    DocumentHistory {
        /// Exact graph document descriptor ID.
        doc: String,
        /// Expected note owner's public key in lowercase hex.
        #[arg(long)]
        note_owner: String,
        /// Trusted editor build graph ID.
        #[arg(long)]
        editor_build: String,
        /// Expected historical grant ID for every included step batch.
        #[arg(long)]
        authority: String,
    },
    /// Read two locally authorized signed document branches for private editor review.
    DocumentFork {
        /// Exact graph document descriptor ID.
        doc: String,
        /// Signed head on the left.
        left: String,
        /// Signed head on the right.
        right: String,
        /// Expected note owner's public key in lowercase hex.
        #[arg(long)]
        note_owner: String,
        /// Independently trusted editor build graph ID.
        #[arg(long)]
        editor_build: String,
        /// Expected historical grant ID for every included step batch.
        #[arg(long)]
        authority: String,
    },
    /// Preview, explicitly confirm or verify a signed private document decision on stdin.
    DocumentMerge(Box<DocumentMergeArgs>),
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
    /// Create or recover the stable ID of a named graph node.
    Node {
        /// Application namespace, independent of signed name authority.
        namespace: String,
        /// Stable name within the namespace.
        name: String,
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
    /// Match nodes, links and cycles with filters, projections, ordering and aggregates.
    Match {
        /// Query text.
        pattern: String,
        /// Join another existing local collection, read-only. Repeat up to seven times.
        #[arg(long)]
        also: Vec<PathBuf>,
    },
    /// Find a shortest path. Set both IDs equal to find a non-empty cycle.
    Path {
        /// Starting descriptor ID, including a link or property.
        from: String,
        /// Destination descriptor ID.
        to: String,
        /// Traverse only these relations. Repeat up to sixteen times.
        #[arg(long = "relation")]
        relations: Vec<String>,
        /// Match the same directions as MATCH.
        #[arg(long,default_value="out",value_parser=["out","in","either","undirected"])]
        direction: String,
        /// Upper bound on path length (1..64).
        #[arg(long, default_value_t = 16)]
        max_hops: usize,
        /// Join another existing local collection, read-only. Repeat up to seven times.
        #[arg(long)]
        also: Vec<PathBuf>,
    },
    /// Read a structured JSON graph query from stdin.
    Query {
        /// Join another existing local collection, read-only. Repeat up to seven times.
        #[arg(long)]
        also: Vec<PathBuf>,
    },
    /// Execute a `GraphQueryIR` or `GraphJoinIR` JSON spec directly against a `GraphIndex`.
    QueryIr(GraphQueryIrArgs),
    /// Run a signed query across local and explicitly trusted remote collections.
    Federate(FederateArgs),
    /// Serve a bounded number of signed graph queries or act as a forwarding peer.
    QueryHost(QueryHostArgs),
    /// Sign a name with this device's Iroh identity, advancing its generation.
    Bind {
        /// Exact name or slash-separated path.
        path: String,
        /// Existing descriptor ID.
        target: String,
        /// Confirm all the local heads to replace (required for conflicts).
        #[arg(long)]
        replace: Vec<String>,
    },
    /// Resolve an exact name with explicitly ordered owner fallback.
    Resolve {
        /// Exact, case-sensitive path.
        path: String,
        /// Iroh owner ID. Repeat in fallback order.
        #[arg(long, required = true)]
        owner: Vec<String>,
    },
    /// List current signed heads in one owner's Willow area.
    Names(AreaArgs),
    /// Offer one pinned graph selection to an authenticated Iroh recipient.
    Offer(OfferArgs),
    /// Fetch a pinned selection and optionally repair missing content.
    Fetch(FetchArgs),
    /// Preview an explicit selection, or export its verified pack.
    Share(ShareArgs),
    /// Request missing or damaged content for one reference pack.
    Missing {
        /// Local reference pack.
        #[arg(long)]
        pack: PathBuf,
    },
    /// Maintain a persistent `id.journal/v1` store: status, witness
    /// handovers, prefix prunes, retention pins and fork resolution.
    Journal {
        /// Journal maintenance operation.
        #[command(subcommand)]
        action: crate::commands::graph_journal::GraphJournalAction,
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
    /// Scope of the transfer.
    #[command(flatten)]
    pub selection: Selection,
    /// Write a new pack instead of printing the preview.
    #[arg(long)]
    pub pack: Option<PathBuf>,
    /// Include source bytes.
    #[arg(long, requires = "pack")]
    pub full: bool,
    /// Satisfy this scoped request, limited to the selected file IDs.
    #[arg(long, requires_all = ["full", "pack"])]
    pub requested: Option<PathBuf>,
}

/// One owner and an optional prefix or exact path.
#[derive(Args, Debug)]
pub struct AreaArgs {
    /// Iroh namespace owner.
    #[arg(long, required = true)]
    pub owner: String,
    /// Exact signed name.
    #[arg(long, conflicts_with = "prefix")]
    pub name: Option<String>,
    /// Component prefix such as apps/public.
    #[arg(long)]
    pub prefix: Option<String>,
    /// Earliest signed Unix second (inclusive).
    #[arg(long)]
    pub since: Option<i64>,
    /// End of signed time range (exclusive).
    #[arg(long)]
    pub before: Option<i64>,
    /// Return a page of 1..1000 paths with bindings and a next cursor.
    #[arg(long, conflicts_with = "name")]
    pub limit: Option<usize>,
    /// Continue strictly after this path from the previous page.
    #[arg(long, requires = "limit", conflicts_with = "name")]
    pub after: Option<String>,
}

/// Scope shared by file packs and peer offers.
#[derive(Args, Debug)]
pub struct Selection {
    /// Select one descriptor. Repeat for multiple roots.
    #[arg(long, required_unless_present_any = ["pattern","owner"], conflicts_with_all = ["pattern","owner"])]
    pub root: Vec<String>,
    /// Select bare IDs returned by a link pattern, without property projections.
    #[arg(long = "match")]
    pub pattern: Option<String>,
    /// Select signed heads from this owner, with --name or --prefix.
    #[arg(long, conflicts_with = "pattern")]
    pub owner: Option<String>,
    /// Select an exact signed name.
    #[arg(long, requires = "owner", conflicts_with = "prefix")]
    pub name: Option<String>,
    /// Select heads under this component prefix.
    #[arg(long, requires = "owner")]
    pub prefix: Option<String>,
    /// Earliest signed Unix second (inclusive).
    #[arg(long, requires = "owner")]
    pub since: Option<i64>,
    /// End of signed time range (exclusive).
    #[arg(long, requires = "owner")]
    pub before: Option<i64>,
    /// Include all other descriptors of the same bytes.
    #[arg(long)]
    pub aliases: bool,
    /// Include nested assertions on all selected descriptors.
    #[arg(long, conflicts_with = "key")]
    pub properties: bool,
    /// Include assertions with this exact key. Repeatable.
    #[arg(long)]
    pub key: Vec<String>,
    /// Stop if the reference inventory changed.
    #[arg(long)]
    pub expect_pin: Option<String>,
}

/// Peer transfer parameters.
#[derive(Args, Debug)]
pub struct Transfer {
    /// Permit source bytes in addition to the reference inventory.
    #[arg(long)]
    pub content: bool,
    /// Enable public N0 relay and discovery for remote devices.
    #[arg(long)]
    pub relay: bool,
    /// Use only the ID operator relay. Disable direct IP and public discovery.
    #[arg(long, conflicts_with = "relay")]
    pub operator_relay: bool,
    /// Time budget for the exchange in seconds.
    #[arg(long, default_value_t=120, value_parser=clap::value_parser!(u64).range(1..=3600))]
    pub timeout: u64,
}

/// Sender policy is local and is never taken from the ticket.
#[derive(Args, Debug)]
pub struct OfferArgs {
    /// Selection to offer.
    #[command(flatten)]
    pub selection: Selection,
    /// Recipient Iroh ID. If combined with --group, require both.
    #[arg(long, required_unless_present = "group")]
    pub peer: Option<String>,
    /// Restrict to a direct reader of this signed p2panda group.
    #[arg(long, requires = "events")]
    pub group: Option<String>,
    /// Existing local signed event store directory for --group.
    #[arg(long, requires = "group")]
    pub events: Option<PathBuf>,
    /// Write a new ticket here before waiting for the recipient.
    #[arg(long)]
    pub ticket: PathBuf,
    /// Connection and content settings.
    #[command(flatten)]
    pub transfer: Transfer,
}

/// Import from a single trusted ticket and sender.
#[derive(Args, Debug)]
pub struct FetchArgs {
    /// Ticket received from the sender.
    pub ticket: PathBuf,
    /// Expected Iroh ID of the sender.
    #[arg(long)]
    pub from: String,
    /// Require an independently selected reference inventory before connecting.
    #[arg(long)]
    pub expect_pin: Option<String>,
    /// Cap requested source bytes (default 64 MiB).
    #[arg(long, default_value_t = 67108864)]
    pub max_bytes: u64,
    /// Connection and content settings.
    #[command(flatten)]
    pub transfer: Transfer,
}

/// Bounded graph search using a local route policy.
#[derive(Args, Debug)]
pub struct FederateArgs {
    /// Trusted local JSON route policy.
    #[arg(long)]
    pub policy: PathBuf,
    /// MATCH expression. Omit to read a structured query on stdin.
    #[arg(long = "match")]
    pub pattern: Option<String>,
    /// Join single-hop fragments by descriptor ID at the requester.
    #[arg(long, conflicts_with = "replicate")]
    pub split: bool,
    /// Receive responses directly from the destination, bypassing relays.
    #[arg(long)]
    pub direct: bool,
    /// Also import the projected rows' dependencies, optionally with source bytes.
    #[arg(long,value_parser=["refs","content"])]
    pub replicate: Option<String>,
    /// Maximum number of selected remote routes.
    #[arg(long, default_value_t=4, value_parser=clap::value_parser!(u8).range(1..=8))]
    pub fanout: u8,
    /// End-to-end network deadline in seconds.
    #[arg(long, default_value_t=30,value_parser=clap::value_parser!(u64).range(1..=120))]
    pub timeout: u64,
    /// Allow N0 public relay and discovery.
    #[arg(long)]
    pub relay: bool,
    /// Show local ranking and eligible fragments without sending the query.
    #[arg(long)]
    pub explain: bool,
}

/// A local graph endpoint with explicit read or forwarding policy.
#[derive(Args, Debug)]
pub struct QueryHostArgs {
    /// Trusted local JSON policy.
    #[arg(long)]
    pub policy: PathBuf,
    /// New file to receive this listener's address ticket.
    #[arg(long)]
    pub ticket: PathBuf,
    /// Maximum incoming connections including refused attempts.
    #[arg(long, default_value_t=32,value_parser=clap::value_parser!(u64).range(1..=4096))]
    pub requests: u64,
    /// Overall host lifetime in seconds.
    #[arg(long, default_value_t=300,value_parser=clap::value_parser!(u64).range(1..=86400))]
    pub timeout: u64,
    /// Allow N0 public relay and discovery.
    #[arg(long)]
    pub relay: bool,
}

/// Sort direction flag for `id graph query-ir --sort-dir`.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphSortDir {
    /// Ascending order over canonical CBOR term bytes.
    Asc,
    /// Descending order over canonical CBOR term bytes.
    Desc,
}

/// Execute a `GraphQueryIR` or `GraphJoinIR` JSON spec directly against a `GraphIndex`.
#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct GraphQueryIrArgs {
    /// Path to the persistent `redb` `GraphIndex` file.
    #[arg(long)]
    pub index: PathBuf,
    /// Optional path to a JSON query spec file (reads stdin when omitted).
    #[arg(long)]
    pub query: Option<PathBuf>,
    /// 64-hex-char readable logical graph ID (repeatable). Required unless `--allow-all-graphs`.
    #[arg(long = "allow-graph")]
    pub allow_graphs: Vec<String>,
    /// Explicitly permit reading every logical graph in the index.
    #[arg(long, conflicts_with = "allow_graphs")]
    pub allow_all_graphs: bool,
    /// Authority generation bound into continuation cursors.
    #[arg(long, default_value_t = 0)]
    pub policy_epoch: u64,
    /// Optional page size override (`1..=1000`).
    #[arg(long)]
    pub limit: Option<u32>,
    /// Optional base64-encoded continuation cursor from the previous page.
    #[arg(long)]
    pub cursor: Option<String>,
    /// Optional bound variable name for deterministic sorting (`kind="join"` only).
    #[arg(long)]
    pub sort_by: Option<String>,
    /// Sort direction when `--sort-by` is set (defaults to JSON direction or `asc`).
    #[arg(long, value_enum, requires = "sort_by")]
    pub sort_dir: Option<GraphSortDir>,
    /// Optional bounded intermediate-row cap (`kind="join"` only).
    #[arg(long)]
    pub max_intermediate_rows: Option<usize>,
    /// Maximum index steps one page evaluation may scan.
    #[arg(long, default_value_t = id_core::graph::query::Profile::INITIAL.max_steps)]
    pub max_steps: u64,
    /// Treat unauthorized named graphs as empty instead of returning `unauthorized_graph`.
    #[arg(long)]
    pub low_disclosure: bool,
}

/// Native forks stay inside the caller-authorized portable graph collection.
#[derive(Args, Debug)]
pub struct ForkArgs {
    /// Signed name assertion ID returned by graph bind, never a bare name.
    #[arg(long)]
    pub binding: String,
    /// Branch operation.
    #[command(subcommand)]
    pub action: ForkAction,
}

/// A personal edit may be publicly readable without being nominated.
#[derive(Args, Debug, Default)]
pub struct ForkIntent {
    /// Mark new content as public. All inputs must already be public.
    #[arg(long)]
    pub public: bool,
    /// Nominate a public edit as a candidate for ranking.
    #[arg(long, requires = "public")]
    pub nominate: bool,
}

/// A new portable file revision under one parent.
#[derive(Args, Debug)]
pub struct ForkEdit {
    /// Exact parent descriptor ID.
    pub parent: String,
    /// New bytes in the parent's format.
    pub source: PathBuf,
    /// Publication intent.
    #[command(flatten)]
    pub intent: ForkIntent,
}

/// Operations on a signed lineage. No operation rebinds a name.
#[derive(Subcommand, Debug)]
pub enum ForkAction {
    /// Authorize the signed binding target as the root of this lineage.
    Start {
        /// The owner explicitly attests that this root is publicly readable.
        #[arg(long)]
        public: bool,
    },
    /// Show the parents, children, provenance and binding history of a revision.
    Inspect {
        /// Exact revision descriptor ID.
        target: String,
    },
    /// Compare verified revisions by ID, retaining exact line endings and positions.
    /// Similarity measures shared lines only and never establishes ancestry.
    Compare {
        /// Left revision.
        left: String,
        /// Right revision.
        right: String,
    },
    /// Branch from an exact revision, including an older head.
    Create(ForkEdit),
    /// Add a new revision with an explicit parent.
    Update(ForkEdit),
    /// Preview a three-way merge. Commit only with its exact review ID.
    Merge {
        /// Common ancestor.
        base: String,
        /// Left revision.
        left: String,
        /// Right revision.
        right: String,
        /// Confirm the immutable preview ID.
        #[arg(long)]
        review: Option<String>,
        /// JSON array of explicit conflict resolutions from this preview.
        #[arg(long, requires = "review")]
        resolutions: Option<PathBuf>,
        /// Publication intent.
        #[command(flatten)]
        intent: ForkIntent,
    },
    /// Record an immutable choice of one exact child.
    Pin {
        /// Parent descriptor.
        parent: String,
        /// Direct child descriptor.
        child: String,
        /// Why this child is pinned.
        #[arg(long)]
        reason: String,
    },
    /// Record the nominated child selected by a trusted ranking snapshot.
    Follow {
        /// Parent descriptor.
        parent: String,
        /// Private captured ranking JSON from the authorized resolver.
        ranking: PathBuf,
        /// Expected raw content ID of the ranking bytes, from trusted policy.
        #[arg(long)]
        expect: String,
        /// Trusted policy ID required in the ranking trace.
        #[arg(long)]
        policy: String,
        /// Why this selection follows the resolver.
        #[arg(long)]
        reason: String,
    },
    /// Read the original pin or ranked result without consulting live ranking.
    Replay {
        /// Signed choice property ID.
        choice: String,
    },
}
