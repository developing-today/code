//! `id host` subcommand definitions: host mode over a data root of
//! world directories (#10693, packet P1 of the hosted-worlds v1 design
//! `doc/2026-11-16_design_id6283_hosted_worlds_v1.md`).

use std::path::PathBuf;

use clap::Subcommand;

/// Subcommands for `id host`.
///
/// A data root holds one directory per world (`journal.jsonl` +
/// `modules/`, the same layout a laptop host uses) and the host file
/// `host.json` recording each world's lifecycle state: live, asleep
/// or archived.
#[derive(Subcommand, Debug)]
pub enum HostCommand {
    /// Run host mode over a data root until Ctrl-C.
    ///
    /// Replays every world the host file records live, then starts
    /// each `--start` world. While it runs, `id host start`, `stop`,
    /// `archive` and `restore` reach it over `host.sock` in the data
    /// root, a socket only the operator who runs the host can use.
    /// Ctrl-C drains every live world and leaves the host file as it
    /// stands, so the next run replays the same worlds back to live. A
    /// data root without a host file gets one rebuilt from its
    /// directories, every world asleep. Exports are signed with
    /// `host.key` in the data root, created on first run.
    Run {
        /// The data root.
        root: PathBuf,
        /// An asleep world to start once the recorded-live worlds have
        /// replayed; repeat to start several.
        #[arg(long = "start", value_name = "WORLD")]
        start: Vec<String>,
        /// The actor recorded on the transitions this run makes.
        #[arg(long, default_value = "operator")]
        actor: String,
    },
    /// List every world under a data root with its lifecycle state,
    /// storage bytes and last state change, without opening any world
    /// and without writing the host file.
    List {
        /// The data root.
        root: PathBuf,
        /// Print the census as JSON instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// Propose which asleep worlds to archive to bring asleep storage
    /// within a budget, least recently changed first, never a pinned
    /// world. Proposes only: nothing is archived until you run
    /// `id host archive`.
    ProposeArchive {
        /// The data root.
        root: PathBuf,
        /// The asleep storage budget, in bytes.
        asleep_bytes: u64,
        /// Print the proposals as JSON instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// Start an asleep world on the running host: asleep to live, by
    /// replay. An archived world is refused until it is restored.
    Start {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The actor recorded on the transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the host's answer as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Stop a live world on the running host: drain it, then record it
    /// asleep.
    Stop {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The actor recorded on the transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the host's answer as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Archive an asleep world on the running host: it no longer wakes
    /// on its own, and an operator must restore it first.
    Archive {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The actor recorded on the transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the host's answer as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Adopt a world directory copied into the data root while the
    /// world was asleep: record it as an asleep world so it appears in
    /// `host list` and can be started. Reaches the host running on the
    /// data root when one answers; otherwise records it in the host
    /// file directly. The directory must hold a `journal.jsonl`, and a
    /// world the host already records is refused.
    Adopt {
        /// The data root.
        root: PathBuf,
        /// The world: the directory's name under the data root.
        world: String,
        /// The actor recorded on the adoption.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the host's answer as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Restore an archived world on the running host to asleep.
    Restore {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The actor recorded on the transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the host's answer as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Pin a world always-live, or unpin it with `--off`: a serving
    /// process never closes a pinned world for idleness or to make room
    /// for another. Acts on the running host when one answers on
    /// `host.sock`; otherwise edits the host file, which `id serve
    /// --world-host` picks up on its next look.
    Pin {
        /// The data root.
        root: PathBuf,
        /// The world.
        world: String,
        /// Unpin instead.
        #[arg(long)]
        off: bool,
        /// Print the world's settings as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Set how an asleep world wakes: `connect` (a client's connection
    /// wakes it, the default) or `operator` (only `id host start`).
    /// Reaches the host file as `pin` does.
    WakeMode {
        /// The data root.
        root: PathBuf,
        /// The world.
        world: String,
        /// `connect` or `operator`.
        #[arg(value_parser = ["connect", "operator"])]
        mode: String,
        /// Print the world's settings as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Set the most bytes a world's directory may hold for it to wake, or
    /// lift the limit with `off` (#13748). Over its limit a world wakes
    /// neither for a client nor for `id host start`; a live world is not
    /// paused, only refused at its next wake. Reaches the host file as
    /// `pin` does.
    DiskLimit {
        /// The data root.
        root: PathBuf,
        /// The world.
        world: String,
        /// The limit in bytes, or `off`.
        limit: String,
        /// Print the world's settings as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Bind a world to a jurisdiction (#3898), such as `eu`. The binding
    /// is permanent: repeating it changes nothing, and another label is
    /// refused. Reaches the host file as `pin` does.
    Jurisdiction {
        /// The data root.
        root: PathBuf,
        /// The world.
        world: String,
        /// The jurisdiction label: lowercase ASCII letters, digits or
        /// hyphens.
        jurisdiction: String,
        /// Print the world's settings as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Bind a region of a coordinator world to a shard world (#3898). The
    /// shard must be another world with the same jurisdiction. The binding
    /// is permanent: repeating it changes nothing, and another shard for
    /// the same region is refused. Reaches the host file as `pin` does.
    Region {
        /// The data root.
        root: PathBuf,
        /// The coordinator world.
        world: String,
        /// The region name.
        region: String,
        /// The shard world.
        shard: String,
        /// Print the world's settings as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Print the host's export signing key (64 hex digits), creating
    /// `host.key` in the data root, readable by its owner alone, when it
    /// is missing. Give this to whoever restores this host's exports.
    Key {
        /// The data root.
        root: PathBuf,
    },
    /// Export a live world on the running host to a new file: its journal,
    /// directory facts and active module as signed replication frames.
    /// The world keeps serving. Start an asleep world first.
    Export {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The file to write; it must not exist.
        file: PathBuf,
        /// Print the export manifest as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Hand a world on the running host to another host (#20627): stop
    /// it if live, fence it archived so nothing wakes or writes it, export
    /// it signed to a new file, and record the handoff head. Carry the file
    /// to the target and `id host import` it there with this host's key.
    /// Running it again re-exports the same head to a new file.
    MigrateOut {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The export file to write; it must not exist.
        file: PathBuf,
        /// The actor recorded on the transitions.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the handoff record as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Take back a migration on the running host (#20627): clear its
    /// record and restore the world asleep here. Only correct when the
    /// target host never imported the world.
    AbortMigration {
        /// The data root the host runs on.
        root: PathBuf,
        /// The world.
        world: String,
        /// The actor recorded on the transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the host's answer as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Restore an export file as a new asleep world in a data root,
    /// verifying every frame against the signing key you pin. Goes
    /// through the running host when one answers; otherwise writes the
    /// world directory and the host file itself. A tampered, cut or
    /// wrongly signed file restores nothing.
    Import {
        /// The data root.
        root: PathBuf,
        /// The export file.
        file: PathBuf,
        /// The exporting host's key, as its `id host key` prints it.
        #[arg(long)]
        source: String,
        /// The actor recorded on the adoption.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the export manifest as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Run a one-shot restore drill for a hosted world (#13744): replay
    /// the world, export its latest signed snapshot, restore the export
    /// into a fresh scratch world outside the data root, replay the
    /// scratch to the same journal head, and compare. The source world
    /// is never mutated and the scratch is never adopted; the attempt is
    /// appended to `.drills.jsonl` in the data root. Scheduling stays a
    /// follow-up; `drill-status` is the missing-success alarm.
    Drill {
        /// The data root.
        root: PathBuf,
        /// The world to drill.
        world: String,
        /// Print the drill record as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Run a restore drill for every world in a data root (#13744 slice
    /// 3): the single entrypoint a host timer invokes. Each world is
    /// drilled in turn and every attempt is appended to `.drills.jsonl`,
    /// exactly as `drill` records it; one world's failure never stops the
    /// later worlds, and the command fails at the end naming every world
    /// whose drill failed. Installing the timer itself stays a separate
    /// slice.
    DrillAll {
        /// The data root.
        root: PathBuf,
        /// Print the drill records as a JSON array instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// The missing-success alarm for restore drills (#13744): one line per
    /// world with its newest passing drill and newest attempt, read from
    /// `.drills.jsonl`. Fails when any checked world has no passing drill
    /// inside `--max-age`, so a timer or monitor can run it as-is. Reads
    /// only; it never runs a drill.
    DrillStatus {
        /// The data root.
        root: PathBuf,
        /// One world instead of every world the host file records.
        world: Option<String>,
        /// How old the newest passing drill may be, such as `36h` or `7d`.
        #[arg(long, default_value = "7d")]
        max_age: String,
        /// Print the statuses as JSON instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// Delete a world everywhere the host holds it (#18856,
    /// world-archive contract §3): remove its live state and every
    /// snapshot set under the host's snapshot root, drop it from the
    /// host file, and append the deletion tombstone to `.drills.jsonl`
    /// that a later restore is refused against. The tombstone is
    /// recorded first, bound from a fresh signed export of the live
    /// journal, so a deletion that cannot record it does not proceed.
    /// Acts on the data root directly, with no host running; stop the
    /// host first.
    DeleteWorld {
        /// The data root.
        root: PathBuf,
        /// The world to delete.
        world: String,
        /// Print the deletion report as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Show or set scheduled snapshots (#13739): how often a running
    /// host takes a signed export of each live world, and how many sets
    /// it keeps. With no `--world` this is the host-wide default; with
    /// one, that world's own policy and its sets on disk. Give `--every`
    /// and `--keep` to set a policy, `--off` to turn snapshots off,
    /// `--inherit` to drop a world's own policy. With none of these it
    /// only shows. Acts on the running host when one answers on
    /// `host.sock`; otherwise edits the host file.
    Snapshots {
        /// The data root.
        root: PathBuf,
        /// One world instead of the host-wide default.
        #[arg(long)]
        world: Option<String>,
        /// Time between sets, such as `90m`, `6h` or `1d` (at least 60s).
        #[arg(long, requires = "keep", conflicts_with_all = ["off", "inherit"])]
        every: Option<String>,
        /// Newest sets kept.
        #[arg(long, requires = "every")]
        keep: Option<u32>,
        /// Also prune sets older than this, such as `30d`; the newest set
        /// is always kept.
        #[arg(long, requires = "every")]
        max_age: Option<String>,
        /// Turn scheduled snapshots off (sets already taken stay).
        #[arg(long, conflicts_with = "inherit")]
        off: bool,
        /// Drop the world's own policy so it follows the host default.
        #[arg(long, requires = "world")]
        inherit: bool,
        /// Print the settings and sets as JSON instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// Show one world's record without opening it: lifecycle state and
    /// every recorded transition, journal entries, version and torn
    /// tail, module count, storage bytes, and what the last restart
    /// replay found. Writes nothing.
    Inspect {
        /// The data root.
        root: PathBuf,
        /// The world to inspect.
        world: String,
        /// Print the inspection as JSON instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// Migrate a hosted world atomically between data roots or across hosts
    /// (#20627, Q2 handoff atomicity): quiesce/drain source + signed export,
    /// verify + atomic import on target, then archive source on commit or
    /// roll back on failure.
    #[command(subcommand)]
    Migrate(HostMigrateCommand),
    /// Manage hosted read-only world replicas under `<root>/.replicas` (#20628):
    /// place or atomically refresh verified exports, inspect `ReplicaCursor`
    /// staleness/lag, list placements, or remove a replica. Replicas are
    /// structurally read-only and never promoted in place.
    #[command(subcommand)]
    Replica(HostReplicaCommand),
    /// Host, discover, and inspect LAN games with signed Shape 2 tickets and
    /// validated encrypted custom relays (#23029).
    Lan {
        /// LAN game hosting action.
        #[command(subcommand)]
        command: HostLanCommand,
    },
    /// Operate and scale a multi-instance game/utility pool across local and
    /// online spillover nodes (#6285).
    Pool {
        /// Instance pool action.
        #[command(subcommand)]
        command: HostPoolCommand,
    },
}


/// Subcommands for `id host migrate` (#20627).
#[derive(Subcommand, Debug)]
pub enum HostMigrateCommand {
    /// Run a complete 3-phase atomic migration between two data roots on
    /// this machine: prepare (quiesce/drain + signed export), apply on
    /// target (verify + atomic import + optional start), and commit
    /// (archive source) or automatic rollback on failure.
    Run {
        /// The source data root.
        from_root: PathBuf,
        /// The world to migrate.
        world: String,
        /// The destination data root.
        to_root: PathBuf,
        /// Custom export archive path (defaults to `<from_root>/.migrations/<world>-<id>.idexport`).
        #[arg(long)]
        bundle: Option<PathBuf>,
        /// Keep the signed export archive after successful commit.
        #[arg(long)]
        keep_bundle: bool,
        /// Start the migrated world on the running target host before
        /// committing the source archival.
        #[arg(long)]
        start_target: bool,
        /// Idempotently resume an interrupted migration recorded in
        /// `<from_root>/.migrations/<world>.json`.
        #[arg(long)]
        resume: bool,
        /// The actor recorded on source and target lifecycle transitions.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the migration outcome as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Phase 1 (source host): quiesce/drain a world, write its pinned
    /// signed export archive to `file`, and save the handoff receipt JSON.
    Prepare {
        /// The source data root.
        root: PathBuf,
        /// The world to migrate out.
        world: String,
        /// The export archive file to write; it must not exist.
        file: PathBuf,
        /// Path for the JSON handoff receipt (defaults to `<file>.receipt.json`).
        #[arg(long)]
        receipt: Option<PathBuf>,
        /// The actor recorded on the drain transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the migration receipt as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Phase 2 (target host): verify the signed export against `--receipt`,
    /// enforce collision=REJECT and tombstone refusal, atomically import
    /// and adopt as an unpinned world, and optionally start it.
    Apply {
        /// The destination data root.
        root: PathBuf,
        /// The signed export archive file.
        file: PathBuf,
        /// The Phase 1 JSON receipt file.
        #[arg(long)]
        receipt: PathBuf,
        /// Start the imported world on the running target host.
        #[arg(long)]
        start: bool,
        /// Succeed idempotently if this exact migration ID already landed
        /// on the target root.
        #[arg(long)]
        resume: bool,
        /// The actor recorded on the target adoption/start.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the apply result as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Phase 3a (source host): after verified target apply, archive the
    /// drained source world so it cannot restart into split-brain.
    Commit {
        /// The source data root.
        root: PathBuf,
        /// The world.
        world: String,
        /// The Phase 1 JSON receipt file.
        #[arg(long)]
        receipt: PathBuf,
        /// The actor recorded on the archive transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the commit result as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Phase 3b (source host): after target failure, restore the source
    /// world's prior wake mode and restart it live if it was live before
    /// Phase 1. Refused once committed/archived.
    Rollback {
        /// The source data root.
        root: PathBuf,
        /// The world.
        world: String,
        /// The Phase 1 JSON receipt file.
        #[arg(long)]
        receipt: PathBuf,
        /// The actor recorded on the rollback transition.
        #[arg(long, default_value = "operator")]
        actor: String,
        /// Print the rollback result as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
}

/// Subcommands for `id host replica` (#20628).
#[derive(Subcommand, Debug)]
pub enum HostReplicaCommand {
    /// Place or atomically refresh a hosted read-only replica from a signed
    /// `id-world-export/1` archive. Refuses collisions with writable,
    /// tombstoned, or migrating worlds in the same data root.
    Place {
        /// The host data root.
        root: PathBuf,
        /// The signed `id-world-export/1` snapshot archive.
        file: PathBuf,
        /// Hex-encoded Ed25519 verifying key that signed the export (64 hex digits).
        #[arg(long, alias = "source-key")]
        source: String,
        /// Optional local placement name (defaults to the export's verified world ID).
        #[arg(long)]
        name: Option<String>,
        /// Atomically refresh an existing placement (preserving prior valid state on error).
        #[arg(long)]
        refresh: bool,
        /// Print the placed replica status as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// Inspect a hosted read-only replica's verified `ReplicaCursor`,
    /// `is_replica: true`, `promotion_policy: "never_promote"`, and optional
    /// lag against a writer head.
    Status {
        /// The host data root.
        root: PathBuf,
        /// The replica placement name (or replicated world ID).
        name: String,
        /// Optional writer data root on this machine to compute lag against.
        #[arg(long)]
        writer_root: Option<PathBuf>,
        /// Optional writer journal entry count to compute lag against remotely.
        #[arg(long, conflicts_with = "writer_root")]
        writer_entries: Option<u64>,
        /// Optional writer committed sequence paired with `--writer-entries`.
        #[arg(long, requires = "writer_entries", conflicts_with = "writer_root")]
        writer_sequence: Option<u64>,
        /// Print the replica status as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
    /// List every hosted read-only replica placed in this data root.
    List {
        /// The host data root.
        root: PathBuf,
        /// Print the replica list as JSON instead of lines.
        #[arg(long)]
        json: bool,
    },
    /// Remove a hosted read-only replica from this data root.
    Remove {
        /// The host data root.
        root: PathBuf,
        /// The replica placement name to remove.
        name: String,
        /// Print the removal confirmation as JSON instead of a line.
        #[arg(long)]
        json: bool,
    },
}


/// Subcommands for `id host lan`.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum HostLanCommand {
    /// Start hosting a game or utility on LAN, minting a signed Shape 2 ticket.
    Start {
        /// Host data root directory.
        root: PathBuf,
        /// Packaged game or utility app ID (e.g. `chess`).
        app_id: String,
        /// Optional explicit world identifier (defaults to generated ID).
        #[arg(long)]
        world_id: Option<String>,
        /// Optional human-readable game title.
        #[arg(long)]
        title: Option<String>,
        /// Maximum concurrent players for this instance.
        #[arg(long, default_value_t = 4)]
        max_players: u32,
        /// Self-hosted or community encrypted relay URL (`https://` or loopback `http://`).
        #[arg(long = "relay-url")]
        relay_urls: Vec<String>,
        /// Direct LAN socket address hints (e.g. `192.168.1.50:4433`).
        #[arg(long = "lan-addr")]
        lan_addrs: Vec<String>,
        /// Hosting shape (`solo-lan`, `friend-ticket`, `community-hub`, `hosted-backstop`).
        #[arg(long, default_value = "solo-lan")]
        shape: String,
        /// Persistence class (`ephemeral`, `autosaved`, `pinned`).
        #[arg(long, default_value = "autosaved")]
        persistence: String,
        /// Ticket validity TTL in seconds.
        #[arg(long, default_value_t = 300)]
        ttl_secs: u64,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// List verified LAN game advertisements discovered in this host's directory.
    Discover {
        /// Host data root directory.
        root: PathBuf,
        /// Optional filter by app ID.
        #[arg(long)]
        app_id: Option<String>,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print or verify the signed `id-ticket://v2/...` URI for a hosted LAN instance.
    Ticket {
        /// Host data root directory.
        root: PathBuf,
        /// Instance identifier to fetch the ticket for.
        instance_id: String,
        /// Verify the ticket signature, relay URLs, and TTL against current time.
        #[arg(long)]
        verify: bool,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show LAN host controller status, hosted instances, and path telemetry.
    Status {
        /// Host data root directory.
        root: PathBuf,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
}

/// Subcommands for `id host pool`.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum HostPoolCommand {
    /// Show live instances, utilization, overload level, and spillover peers.
    Status {
        /// Host data root directory.
        root: PathBuf,
        /// Optional filter by app ID.
        #[arg(long)]
        app_id: Option<String>,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Spawn a new local instance in the pool.
    Spawn {
        /// Host data root directory.
        root: PathBuf,
        /// Packaged game or utility app ID.
        app_id: String,
        /// Optional explicit world identifier.
        #[arg(long)]
        world_id: Option<String>,
        /// Optional human-readable game title.
        #[arg(long)]
        title: Option<String>,
        /// Maximum concurrent players.
        #[arg(long, default_value_t = 4)]
        max_players: u32,
        /// Hosting shape (`solo-lan`, `friend-ticket`, `community-hub`, `hosted-backstop`).
        #[arg(long, default_value = "community-hub")]
        shape: String,
        /// Persistence class (`ephemeral`, `autosaved`, `pinned`).
        #[arg(long, default_value = "autosaved")]
        persistence: String,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Route a player or spectator onto a local instance, replica, or spill peer.
    Route {
        /// Host data root directory.
        root: PathBuf,
        /// Packaged game or utility app ID.
        app_id: String,
        /// Participant role (`player` or `spectator`).
        #[arg(long, default_value = "player")]
        role: String,
        /// Current authoritative journal tip used for spillover eligibility.
        #[arg(long, default_value_t = 0)]
        journal_tip: u64,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Evaluate deterministic scaling decisions for an app.
    Scale {
        /// Host data root directory.
        root: PathBuf,
        /// Packaged game or utility app ID.
        app_id: String,
        /// Current authoritative journal tip.
        #[arg(long, default_value_t = 0)]
        journal_tip: u64,
        /// Optional overload override (`healthy`, `warning`, `critical`, `refusing_new_work`).
        #[arg(long)]
        overload: Option<String>,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// List or register configured spillover peers.
    Peers {
        /// Host data root directory.
        root: PathBuf,
        /// Optional peer identity to register.
        #[arg(long)]
        add: Option<String>,
        /// 64-char hex Ed25519 verifying key for `--add`.
        #[arg(long)]
        key_hex: Option<String>,
        /// Current authoritative journal tip for eligibility checks.
        #[arg(long, default_value_t = 0)]
        journal_tip: u64,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Drain idle non-permanent instances (or one explicit non-permanent instance).
    Drain {
        /// Host data root directory.
        root: PathBuf,
        /// Optional specific instance ID to drain.
        #[arg(long)]
        instance_id: Option<String>,
        /// Optional simulated idle age override in milliseconds for idle sweep.
        #[arg(long)]
        idle_ms: Option<u64>,
        /// Print output as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::path::PathBuf;

    use super::{HostCommand, HostMigrateCommand, HostReplicaCommand};
    use crate::cli::Command;

    #[test]
    fn parse_host_migrate_run_flags() {
        let cli = super::super::parse_on_big_stack([
            "id",
            "host",
            "migrate",
            "run",
            "/src",
            "alpha",
            "/dst",
            "--bundle",
            "/tmp/alpha.idexport",
            "--keep-bundle",
            "--start-target",
            "--resume",
            "--actor",
            "alice",
            "--json",
        ]);
        match cli.command {
            Some(Command::Host(HostCommand::Migrate(HostMigrateCommand::Run {
                from_root,
                world,
                to_root,
                bundle,
                keep_bundle,
                start_target,
                resume,
                actor,
                json,
            }))) => {
                assert_eq!(from_root, PathBuf::from("/src"));
                assert_eq!(world, "alpha");
                assert_eq!(to_root, PathBuf::from("/dst"));
                assert_eq!(bundle, Some(PathBuf::from("/tmp/alpha.idexport")));
                assert!(keep_bundle);
                assert!(start_target);
                assert!(resume);
                assert_eq!(actor, "alice");
                assert!(json);
            }
            other => panic!("unexpected parsed command: {other:?}"),
        }
    }

    #[test]
    fn parse_host_migrate_staged_subcommands() {
        let prep = super::super::parse_on_big_stack([
            "id",
            "host",
            "migrate",
            "prepare",
            "/src",
            "alpha",
            "/tmp/a.idexport",
            "--receipt",
            "/tmp/a.receipt.json",
        ]);
        assert!(matches!(
            prep.command,
            Some(Command::Host(HostCommand::Migrate(
                HostMigrateCommand::Prepare { .. }
            )))
        ));

        let apply = super::super::parse_on_big_stack([
            "id",
            "host",
            "migrate",
            "apply",
            "/dst",
            "/tmp/a.idexport",
            "--receipt",
            "/tmp/a.receipt.json",
            "--start",
            "--resume",
        ]);
        assert!(matches!(
            apply.command,
            Some(Command::Host(HostCommand::Migrate(
                HostMigrateCommand::Apply {
                    start: true,
                    resume: true,
                    ..
                }
            )))
        ));

        let commit = super::super::parse_on_big_stack([
            "id",
            "host",
            "migrate",
            "commit",
            "/src",
            "alpha",
            "--receipt",
            "/tmp/a.receipt.json",
        ]);
        assert!(matches!(
            commit.command,
            Some(Command::Host(HostCommand::Migrate(
                HostMigrateCommand::Commit { .. }
            )))
        ));

        let rollback = super::super::parse_on_big_stack([
            "id",
            "host",
            "migrate",
            "rollback",
            "/src",
            "alpha",
            "--receipt",
            "/tmp/a.receipt.json",
        ]);
        assert!(matches!(
            rollback.command,
            Some(Command::Host(HostCommand::Migrate(
                HostMigrateCommand::Rollback { .. }
            )))
        ));
    }

    #[test]
    fn parse_host_replica_subcommands() {
        let key = "a".repeat(64);
        let place = super::super::parse_on_big_stack([
            "id",
            "host",
            "replica",
            "place",
            "/replicas-root",
            "/tmp/alpha.idexport",
            "--source-key",
            &key,
            "--name",
            "alpha-ro",
            "--refresh",
            "--json",
        ]);
        match place.command {
            Some(Command::Host(HostCommand::Replica(HostReplicaCommand::Place {
                root,
                file,
                source,
                name,
                refresh,
                json,
            }))) => {
                assert_eq!(root, PathBuf::from("/replicas-root"));
                assert_eq!(file, PathBuf::from("/tmp/alpha.idexport"));
                assert_eq!(source, key);
                assert_eq!(name.as_deref(), Some("alpha-ro"));
                assert!(refresh);
                assert!(json);
            }
            other => panic!("unexpected parse: {other:?}"),
        }

        let status_root = super::super::parse_on_big_stack([
            "id",
            "host",
            "replica",
            "status",
            "/replicas-root",
            "alpha-ro",
            "--writer-root",
            "/writer-root",
            "--json",
        ]);
        match status_root.command {
            Some(Command::Host(HostCommand::Replica(HostReplicaCommand::Status {
                root,
                name,
                writer_root,
                writer_entries,
                writer_sequence,
                json,
            }))) => {
                assert_eq!(root, PathBuf::from("/replicas-root"));
                assert_eq!(name, "alpha-ro");
                assert_eq!(writer_root, Some(PathBuf::from("/writer-root")));
                assert_eq!(writer_entries, None);
                assert_eq!(writer_sequence, None);
                assert!(json);
            }
            other => panic!("unexpected parse: {other:?}"),
        }

        let status_coords = super::super::parse_on_big_stack([
            "id",
            "host",
            "replica",
            "status",
            "/replicas-root",
            "alpha-ro",
            "--writer-entries",
            "12",
            "--writer-sequence",
            "5",
        ]);
        assert!(matches!(
            status_coords.command,
            Some(Command::Host(HostCommand::Replica(
                HostReplicaCommand::Status {
                    writer_root: None,
                    writer_entries: Some(12),
                    writer_sequence: Some(5),
                    json: false,
                    ..
                }
            )))
        ));

        let list = super::super::parse_on_big_stack([
            "id",
            "host",
            "replica",
            "list",
            "/replicas-root",
            "--json",
        ]);
        assert!(matches!(
            list.command,
            Some(Command::Host(HostCommand::Replica(
                HostReplicaCommand::List { json: true, .. }
            )))
        ));

        let remove = super::super::parse_on_big_stack([
            "id",
            "host",
            "replica",
            "remove",
            "/replicas-root",
            "alpha-ro",
            "--json",
        ]);
        assert!(matches!(
            remove.command,
            Some(Command::Host(HostCommand::Replica(
                HostReplicaCommand::Remove { json: true, .. }
            )))
        ));
    }
}
