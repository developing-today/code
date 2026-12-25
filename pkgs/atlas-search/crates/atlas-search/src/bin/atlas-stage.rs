//! atlas-stage — provision Atlas staging units and read the staging
//! registry (developing-today/code#5669, slice 1: the staging tier's
//! versioned schema, provisioning tool and registry; design
//! `doc/2026-11-04T21-27-34Z_design_atlas_scaler_revision` section 4.1).
//!
//! Available verbs:
//! * `atlas-stage provision --db <path> --unit <id> --owner <o>
//!   [--sensitivity internal] --registry <path>` — create the unit's
//!   staging DB, apply the v1 schema, and register the unit as `open`.
//! * `atlas-stage lookup --unit <id> --registry <path>` — print the
//!   registry record as JSON.
//! * `atlas-stage units --state open --registry <path>` — list units
//!   in a lifecycle state (what the aggregator's poll reads).
//! * `atlas-stage ingest --db <path> --unit <id> --repo <r>
//!   --path <p> --file <f> --commit <sha> [--kind config]
//!   [--language yaml] [--sensitivity internal]
//!   [--segments <segments.json>]` — stage one
//!   code/config artifact as an embedding entry (#1518): one
//!   `items` row plus its `chunks_raw` in the unit's staging DB.
//!   With `--segments`, the artifact is staged classified (#12628):
//!   boundary-safe chunks from the declared classification segments,
//!   with one persisted classification record per chunk.
//! * `atlas-stage provision-corpora --registry <path> --dir <dir>`
//!   — register the five Atlas memory-integration corpora (#8622
//!   slice 1a) as staging units, provisioning each unit's staging
//!   DB under <dir>. Idempotent: a corpus already registered is
//!   reported as recorded.
//! * `atlas-stage ingest-memory --db <path> --unit <id>
//!   --export <memories.json>` — stage a read-only JSON export of
//!   OpenClaw's memory-lancedb store into the agent-memory unit
//!   (#8622 slice 1a): one `items` row plus its `chunks_raw` per
//!   memory, carrying the design's provenance set. The export's
//!   vectors are ignored; promotion re-embeds with the mandated
//!   model.
//! * `atlas-stage ingest-memory-lancedb --db <path> --unit <id>
//!   --store <memories.lance>` — natively read OpenClaw's LanceDB
//!   dataset and idempotently sync changed rows into Atlas staging.
//! * `atlas-stage ingest-memory-files --db <path> --unit <id>
//!   --dir <memory-tree>` — scan a Muse memory tree and stage
//!   its markdown files into the fleet-memory unit (#8626 slice
//!   4): one `items` row plus its `chunks_raw` per file, carrying
//!   the design's provenance set with the file's mtime as
//!   `updated_at`. Re-scanning an unchanged tree stages zero;
//!   an edited file re-stages exactly its chunks.
//! * `atlas-stage items --db <path> [--unit <id>]` — list the
//!   raw items staged in a unit's DB, with chunk counts. This is a
//!   local operator view; reader-facing output goes through the
//!   authenticated `GET /v1/staged/summary?unit_id=<id>` service route,
//!   which applies the client's configured ceiling and disclosure
//!   context before deriving summary text, count, and digest.
//! * `atlas-stage ingest-notes --db <path> --unit <id>
//!   --dir <vault>` — scan a Zettelkasten/Emanote notes vault and
//!   stage its markdown notes into the zettelkasten unit (#8626
//!   slice 4): one `items` row plus its `chunks_raw` per note,
//!   carrying the design's provenance set with the file's mtime as
//!   `updated_at`. Re-scanning an unchanged vault stages zero;
//!   an edited note re-stages exactly its chunks.
//!
//! * `atlas-stage promote --registry <path> --unit <id>
//!   --shard-dir <dir> [--topic codeconfig]` — the aggregator's
//!   embed-at-promotion step (#5669 aggregator slice, #1518): embed
//!   the unit's staged chunks with the mandated model, write a new
//!   core scan shard in the shard dir, stamp the unit DB's
//!   embedding-model provenance, and promote the unit to `merged`
//!   through the registry's M6 gate. Needs the embedding model +
//!   ONNX runtime (ATLAS_MODEL_DIR / ATLAS_ORT_LIB, the same
//!   resolution the atlas-search binary uses).
//! * `atlas-stage rebuild-memory --export <memories.json>
//!   --registry <path> --dir <dir> --shard-dir <dir>` — rebuild
//!   the agent-memory Atlas index from its sources (#14039): the
//!   provision-corpora + ingest-memory + promote steps in one
//!   command, into a fresh registry/dir (the staging area is
//!   disposable and promotion closes it). Prints the rebuild
//!   report: shard, items, chunks, staged-changed count, and
//!   fingerprint count. Needs the embedding model + ONNX runtime,
//!   like `promote`.
//!
//! Most commands are offline: a staging DB is a local libSQL/SQLite
//! file today; hosted Turso creation is the aggregator slice's
//! deployment surface, not this foundation. `promote`, `rebuild-memory`
//! and `reembed` need the embedding model + ONNX runtime, as their
//! entries above state.

use std::path::PathBuf;
use std::process::ExitCode;

use atlas_core::shards::Tier;
use atlas_core::stage::{Registry, UnitState};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "atlas-stage",
    about = "Provision Atlas staging units and read the staging registry (#5669)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Stage changed Markdown documents from explicit fleet checkouts (#8626).
    IngestRepoDocs {
        /// Already-provisioned repo-docs staging database.
        #[arg(long)]
        db: PathBuf,
        /// JSON array of {"repo": <fleet repo ID>, "root": <absolute local directory>}.
        #[arg(long)]
        roots: PathBuf,
        /// Agent attribution, if known.
        #[arg(long)]
        agent: Option<String>,
        #[arg(long, default_value = "internal")]
        sensitivity: String,
    },
    /// Create a staging DB, apply the v1 schema, and register the unit.
    Provision {
        /// The staging database file to create.
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id (queue task id, session id, epic id, ...).
        #[arg(long)]
        unit: String,
        /// The unit's owner (the writer whose token may write here).
        #[arg(long)]
        owner: String,
        /// Physical sensitivity level (public|internal|secret; default internal).
        #[arg(long, default_value = "internal")]
        sensitivity: String,
        /// The registry store file (created if missing).
        #[arg(long)]
        registry: PathBuf,
    },
    /// Print one unit's registry record as JSON.
    Lookup {
        #[arg(long)]
        unit: String,
        #[arg(long)]
        registry: PathBuf,
    },
    /// Stage one code/config artifact file as an embedding entry (#1518).
    Ingest {
        /// The unit's staging database file (already provisioned).
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id the entry belongs to.
        #[arg(long)]
        unit: String,
        /// The repository the artifact came from.
        #[arg(long)]
        repo: String,
        /// The artifact's path inside the repo.
        #[arg(long)]
        path: String,
        /// The local file whose bytes are staged.
        #[arg(long)]
        file: PathBuf,
        /// The commit SHA the bytes were read at.
        #[arg(long)]
        commit: String,
        /// The entry kind (prose|code|config).
        #[arg(long, default_value = "config")]
        kind: String,
        /// The artifact language (yaml, toml, rust, ...); when empty,
        /// the staged file's extension is used.
        #[arg(long, default_value = "")]
        language: String,
        /// Physical sensitivity level (public|internal|secret; default internal).
        #[arg(long, default_value = "internal")]
        sensitivity: String,
        /// Optional JSON file declaring the artifact's source-native
        /// classification segments (#12628): an array of
        /// {"start": <byte>, "end": <byte>, "sensitivity":
        /// shareable|personal|local-only|secret-bearing,
        /// "certain": <bool, default true>}. When given, the
        /// artifact is staged classified: boundary-safe chunks plus
        /// one persisted classification record per chunk.
        #[arg(long)]
        segments: Option<PathBuf>,
    },
    /// Register the five memory-integration corpora (#8622 slice 1a)
    /// as staging units in the registry.
    ProvisionCorpora {
        /// The registry store file (created if missing).
        #[arg(long)]
        registry: PathBuf,
        /// Directory each corpus unit's staging DB is provisioned in.
        #[arg(long)]
        dir: PathBuf,
    },
    /// Stage a memory-lancedb JSON export into the agent-memory unit
    /// (#8622 slice 1a).
    IngestMemory {
        /// The unit's staging database file (already provisioned).
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id the entries belong to.
        #[arg(long)]
        unit: String,
        /// The read-only JSON export of the memory-lancedb store.
        #[arg(long)]
        export: PathBuf,
    },
    /// Natively read and idempotently sync an OpenClaw LanceDB store.
    IngestMemoryLancedb {
        /// The unit's staging database file (already provisioned).
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id the entries belong to.
        #[arg(long)]
        unit: String,
        /// The native memory-lancedb dataset path (typically memories.lance).
        #[arg(long)]
        store: PathBuf,
    },
    /// Scan a Muse memory tree and stage its markdown files
    /// into the fleet-memory unit (#8626 slice 4).
    IngestMemoryFiles {
        /// The unit's staging database file (already provisioned).
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id the files belong to.
        #[arg(long)]
        unit: String,
        /// The memory tree root to scan (`MEMORY.md`, topic files,
        /// daily logs — every `*.md` file under this directory).
        #[arg(long)]
        dir: PathBuf,
    },
    /// List raw staged items locally (operator view; no reader profile is applied).
    Items {
        /// The staging database file to read.
        #[arg(long)]
        db: PathBuf,
        /// Only this unit's items (default: all units in the DB).
        #[arg(long)]
        unit: Option<String>,
    },
    /// Embed a unit's staged chunks into a new core scan shard and
    /// promote the unit to merged (aggregator embed-at-promotion).
    Promote {
        /// The registry store file.
        #[arg(long)]
        registry: PathBuf,
        /// The staging-unit id to promote.
        #[arg(long)]
        unit: String,
        /// Directory the new core scan shard is written into
        /// (created if missing).
        #[arg(long)]
        shard_dir: PathBuf,
        /// Shard topic for the promoted entries.
        #[arg(long, default_value = "codeconfig")]
        topic: String,
    },
    /// Rewrite the published sensitivity labels in a corpus database
    /// between the legacy spellings and the canonical ladder names
    /// (#13506 stage 3). Explicit and reversible: --rollback applies
    /// the inverse map, --dry-run only reports. Refuses a database
    /// whose label columns carry values from neither spelling set.
    MigrateLabels {
        /// The published corpus database file (chunks / session_labels).
        #[arg(long)]
        db: PathBuf,
        /// Rewrite canonical spellings back to the legacy ones.
        #[arg(long)]
        rollback: bool,
        /// Report the rewrites without writing anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Rebuild the agent-memory Atlas index from its sources
    /// (#14039): provision-corpora + ingest-memory + promote in one
    /// command, into a fresh registry/dir. Needs the embedding
    /// model + ONNX runtime, like `promote`.
    RebuildMemory {
        /// The read-only JSON export of the memory-lancedb store.
        #[arg(long)]
        export: PathBuf,
        /// The registry store file (created if missing).
        #[arg(long)]
        registry: PathBuf,
        /// Directory each corpus unit's staging DB is provisioned in.
        #[arg(long)]
        dir: PathBuf,
        /// Directory the new core scan shard is written into
        /// (created if missing).
        #[arg(long)]
        shard_dir: PathBuf,
    },
    /// Rebuild an already-promoted corpus end-to-end under the
    /// mandated embedding model (#8623 slice 2: the re-embed job).
    /// Reads the unit's promotion archive, embeds with the mandated
    /// model, writes one new core scan shard part, and closes out the
    /// registry's per-corpus identity record. The unit stays merged.
    Reembed {
        /// The registry store file.
        #[arg(long)]
        registry: PathBuf,
        /// The staging-unit id to rebuild (must be merged).
        #[arg(long)]
        unit: String,
        /// Directory the new core scan shard is written into
        /// (created if missing).
        #[arg(long)]
        shard_dir: PathBuf,
        /// Shard topic for the rebuilt entries.
        #[arg(long, default_value = "codeconfig")]
        topic: String,
    },
    /// List units in a lifecycle state (open|closing|merged).
    Units {
        #[arg(long, default_value = "open")]
        state: String,
        #[arg(long)]
        registry: PathBuf,
    },
    /// Stage a tree of research reports (goal files, briefs) into
    /// the research-reports unit (#8626 slice 4). Re-running over an
    /// unchanged tree stages nothing; an edited report re-stages
    /// exactly its own chunks.
    IngestReports {
        /// The unit's staging database file (already provisioned).
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id the reports belong to.
        #[arg(long)]
        unit: String,
        /// The root of the research-output tree to collect `.md`
        /// reports from, recursively.
        #[arg(long)]
        root: PathBuf,
    },
    /// Scan a Zettelkasten/Emanote notes vault and stage its markdown
    /// notes into the zettelkasten unit (#8626 slice 4).
    IngestNotes {
        /// The unit's staging database file (already provisioned).
        #[arg(long)]
        db: PathBuf,
        /// The staging-unit id the notes belong to.
        #[arg(long)]
        unit: String,
        /// The notes vault root to scan (every `*.md` file under this
        /// directory).
        #[arg(long)]
        dir: PathBuf,
    },
}

fn now_utc() -> String {
    // RFC 3339, second precision: the registry records when, not
    // sub-second detail. Derived from the system clock without pulling
    // a datetime crate into atlas-core.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // civil-from-days (Howard Hinnant's algorithm), days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

fn parse_tier(s: &str) -> Result<Tier, String> {
    Tier::parse(s).ok_or_else(|| format!("unknown sensitivity {s:?} (want public|internal|secret)"))
}

fn parse_state(s: &str) -> Result<UnitState, String> {
    UnitState::parse(s).ok_or_else(|| format!("unknown state {s:?} (want open|closing|merged)"))
}

/// Load the declared classification segments for `ingest
/// --segments`: a JSON array of {"start", "end", "sensitivity",
/// "certain"?} objects over the artifact's byte offsets. Parsed
/// strictly — a missing or mistyped field, or an unknown sensitivity
/// name, is a usage error, never a silent default.
fn load_segments(
    path: &PathBuf,
) -> Result<Vec<atlas_core::boundary::ClassificationSegment>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("reading segments {}: {e}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("parsing segments {}: {e}", path.display()))?;
    let array = value
        .as_array()
        .ok_or("segments file must be a JSON array of segment objects")?;
    let mut out = Vec::with_capacity(array.len());
    for (i, entry) in array.iter().enumerate() {
        let field = |name: &str| {
            entry
                .get(name)
                .ok_or_else(|| format!("segments[{i}]: missing field {name:?}"))
        };
        let start = field("start")?
            .as_u64()
            .ok_or_else(|| format!("segments[{i}]: \"start\" must be an unsigned integer"))?
            as usize;
        let end = field("end")?
            .as_u64()
            .ok_or_else(|| format!("segments[{i}]: \"end\" must be an unsigned integer"))?
            as usize;
        let sensitivity_name = field("sensitivity")?
            .as_str()
            .ok_or_else(|| format!("segments[{i}]: \"sensitivity\" must be a string"))?;
        let sensitivity = atlas_core::filters::Sensitivity::from_name(sensitivity_name)
            .ok_or_else(|| {
                format!(
                    "segments[{i}]: unknown sensitivity {sensitivity_name:?} \
                     (want shareable|personal|local-only|secret-bearing)"
                )
            })?;
        let certain = match entry.get("certain") {
            None => true,
            Some(v) => v
                .as_bool()
                .ok_or_else(|| format!("segments[{i}]: \"certain\" must be a boolean"))?,
        };
        out.push(atlas_core::boundary::ClassificationSegment {
            start,
            end,
            sensitivity,
            certain,
        });
    }
    Ok(out)
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::IngestRepoDocs {
            db,
            roots,
            agent,
            sensitivity,
        } => {
            let sensitivity = parse_tier(&sensitivity)?;
            let raw = std::fs::read_to_string(&roots)
                .map_err(|e| format!("reading {}: {e}", roots.display()))?;
            let roots: Vec<atlas_core::repo_docs::RepoRoot> =
                serde_json::from_str(&raw).map_err(|e| format!("invalid repo-docs roots: {e}"))?;
            // Open an existing DB only: a bad path must not silently create a new store.
            let conn = atlas_core::repo_docs::open_repo_docs_db(&db).map_err(|e| e.to_string())?;
            let ids = atlas_core::repo_docs::ingest_repo_docs(
                &conn,
                &roots,
                agent.as_deref(),
                sensitivity,
                &now_utc(),
            )
            .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::json!({"unit": "repo-docs", "items_staged": ids.len(), "item_ids": ids})
            );
            Ok(())
        }
        Command::MigrateLabels {
            db,
            rollback,
            dry_run,
        } => {
            let direction = if rollback {
                atlas_core::label_migration::MigrationDirection::Rollback
            } else {
                atlas_core::label_migration::MigrationDirection::Forward
            };
            let report = atlas_core::label_migration::migrate_published_labels_at_path(
                &db, direction, dry_run,
            )
            .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string(&report).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        Command::Provision {
            db,
            unit,
            owner,
            sensitivity,
            registry,
        } => {
            let sensitivity = parse_tier(&sensitivity)?;
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            let record = registry
                .provision(&db, &unit, &owner, sensitivity, &now_utc())
                .map_err(|e| e.to_string())?;
            println!("{}", unit_json(&record));
            Ok(())
        }
        Command::Lookup { unit, registry } => {
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            match registry.lookup(&unit).map_err(|e| e.to_string())? {
                Some(record) => {
                    println!("{}", unit_json(&record));
                    Ok(())
                }
                None => Err(format!("no staging unit {unit:?} in the registry")),
            }
        }
        Command::Ingest {
            db,
            unit,
            repo,
            path,
            file,
            commit,
            kind,
            language,
            sensitivity,
            segments,
        } => {
            let sensitivity = parse_tier(&sensitivity)?;
            let text = std::fs::read_to_string(&file)
                .map_err(|e| format!("reading {}: {e}", file.display()))?;
            let language = if language.is_empty() {
                file.extension()
                    .and_then(|x| x.to_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                language
            };
            let entry = atlas_core::stage::ArtifactEntry {
                kind,
                repo,
                path,
                commit_sha: commit,
                language,
                sensitivity,
                text,
            };
            let item_id = match &segments {
                Some(segments_path) => {
                    let declared = load_segments(segments_path)?;
                    atlas_core::stage::stage_classified_artifact_in_db(
                        &db,
                        &unit,
                        &entry,
                        &declared,
                        &now_utc(),
                    )
                    .map_err(|e| e.to_string())?
                }
                None => atlas_core::stage::stage_artifact_in_db(&db, &unit, &entry, &now_utc())
                    .map_err(|e| e.to_string())?,
            };
            println!(
                "{{\"item_id\":{item_id},\"unit\":{},\"source\":{}}}",
                json_str(&unit),
                json_str(&format!(
                    "{}:{}@{}",
                    entry.repo, entry.path, entry.commit_sha
                )),
            );
            Ok(())
        }
        Command::ProvisionCorpora { registry, dir } => {
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            let units = atlas_core::memory::register_memory_corpora(&registry, &dir, &now_utc())
                .map_err(|e| e.to_string())?;
            for u in &units {
                println!("{}", unit_json(u));
            }
            Ok(())
        }
        Command::IngestMemory { db, unit, export } => {
            let raw = std::fs::read_to_string(&export)
                .map_err(|e| format!("reading {}: {e}", export.display()))?;
            let entries =
                atlas_core::memory::parse_memory_export(&raw).map_err(|e| e.to_string())?;
            let item_ids =
                atlas_core::memory::stage_memory_export_in_db(&db, &unit, &entries, &now_utc())
                    .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"items_staged\":{},\"item_ids\":{}}}",
                json_str(&unit),
                item_ids.len(),
                serde_json::to_string(&item_ids).unwrap_or_else(|_| "[]".to_string()),
            );
            Ok(())
        }
        #[cfg(feature = "lancedb")]
        Command::IngestMemoryLancedb { db, unit, store } => {
            let report =
                atlas_core::memory::sync_lancedb_store_in_db(&store, &db, &unit, &now_utc())
                    .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"added\":{},\"restaged\":{},\"unchanged\":{}}}",
                json_str(&unit),
                report.added,
                report.restaged,
                report.unchanged,
            );
            Ok(())
        }
        #[cfg(not(feature = "lancedb"))]
        Command::IngestMemoryLancedb { .. } => Err(
            "ingest-memory-lancedb needs atlas-stage built with the `lancedb` feature \
             (cargo build -p atlas-search --features lancedb); \
             `ingest-memory --export` reads the JSON export without it"
                .to_string(),
        ),
        Command::IngestMemoryFiles { db, unit, dir } => {
            let item_ids =
                atlas_core::memory::scan_and_stage_memory_files_in_db(&db, &unit, &dir, &now_utc())
                    .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"items_staged\":{},\"item_ids\":{}}}",
                json_str(&unit),
                item_ids.len(),
                serde_json::to_string(&item_ids).unwrap_or_else(|_| "[]".to_string()),
            );
            Ok(())
        }
        Command::Items { db, unit } => {
            let items = atlas_core::stage::list_staged_items_in_db(&db, unit.as_deref())
                .map_err(|e| e.to_string())?;
            for item in &items {
                println!(
                    "{{\"id\":{},\"unit_id\":{},\"kind\":{},\"source\":{},\"sensitivity\":{},\"chunks\":{},\"meta\":{}}}",
                    item.id,
                    json_str(&item.unit_id),
                    json_str(&item.kind),
                    item.source
                        .as_deref()
                        .map(json_str)
                        .unwrap_or_else(|| "null".to_string()),
                    json_str(&item.sensitivity),
                    item.chunk_count,
                    item.meta.as_deref().unwrap_or("null"),
                );
            }
            Ok(())
        }
        Command::Promote {
            registry,
            unit,
            shard_dir,
            topic,
        } => {
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            let embedder = load_doc_embedder()?;
            let report = atlas_core::aggregate::embed_unit_into_shard(
                &registry,
                &unit,
                &shard_dir,
                &topic,
                &embedder,
                &now_utc(),
            )
            .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"shard\":{},\"shard_path\":{},\"items\":{},\"chunks\":{},\"dims\":{}}}",
                json_str(&report.unit_id),
                json_str(&report.shard_name),
                json_str(&report.shard_path.display().to_string()),
                report.items,
                report.chunks,
                report.dims,
            );
            Ok(())
        }
        Command::Reembed {
            registry,
            unit,
            shard_dir,
            topic,
        } => {
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            let embedder = load_doc_embedder()?;
            let report = atlas_core::aggregate::reembed_unit_into_shard(
                &registry,
                &unit,
                &shard_dir,
                &topic,
                &embedder,
                &now_utc(),
            )
            .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"shard\":{},\"shard_path\":{},\"items\":{},\"prior_chunks\":{},\"chunks\":{},\"dims\":{},\"embedding_model\":{}}}",
                json_str(&report.unit_id),
                json_str(&report.shard_name),
                json_str(&report.shard_path.display().to_string()),
                report.items,
                report.prior_chunks,
                report.chunks,
                report.dims,
                json_str(&report.embedding_model),
            );
            Ok(())
        }
        Command::Units { state, registry } => {
            let state = parse_state(&state)?;
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            let units = registry.units_in_state(state).map_err(|e| e.to_string())?;
            for u in &units {
                println!("{}", unit_json(u));
            }
            Ok(())
        }
        Command::RebuildMemory {
            export,
            registry,
            dir,
            shard_dir,
        } => {
            let raw = std::fs::read_to_string(&export)
                .map_err(|e| format!("reading {}: {e}", export.display()))?;
            let entries =
                atlas_core::memory::parse_memory_export(&raw).map_err(|e| e.to_string())?;
            let registry = Registry::open(&registry).map_err(|e| e.to_string())?;
            let embedder = load_doc_embedder()?;
            let report = atlas_core::memory::rebuild_agent_memory_index(
                &registry,
                &dir,
                &entries,
                &shard_dir,
                &embedder,
                &now_utc(),
            )
            .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"shard\":{},\"shard_path\":{},\"items\":{},\"chunks\":{},\"dims\":{},\"staged_changed\":{},\"fingerprints\":{}}}",
                json_str(&report.unit_id),
                json_str(&report.shard_name),
                json_str(&report.shard_path.display().to_string()),
                report.items,
                report.chunks,
                report.dims,
                report.staged_changed.len(),
                report.fingerprints.len(),
            );
            Ok(())
        }
        Command::IngestReports { db, unit, root } => {
            let reports =
                atlas_core::reports::collect_research_reports(&root).map_err(|e| e.to_string())?;
            let item_ids =
                atlas_core::reports::stage_research_reports_in_db(&db, &unit, &reports, &now_utc())
                    .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"reports_collected\":{},\"items_staged\":{},\"item_ids\":{}}}",
                json_str(&unit),
                reports.len(),
                item_ids.len(),
                serde_json::to_string(&item_ids).unwrap_or_else(|_| "[]".to_string()),
            );
            Ok(())
        }
        Command::IngestNotes { db, unit, dir } => {
            let item_ids =
                atlas_core::notes::scan_and_stage_note_files_in_db(&db, &unit, &dir, &now_utc())
                    .map_err(|e| e.to_string())?;
            println!(
                "{{\"unit\":{},\"items_staged\":{},\"item_ids\":{}}}",
                json_str(&unit),
                item_ids.len(),
                serde_json::to_string(&item_ids).unwrap_or_else(|_| "[]".to_string()),
            );
            Ok(())
        }
    }
}

/// Build the production document embedder for `promote`: the
/// pinned Snowflake model via atlas-embed, resolved exactly as the
/// atlas-search binary resolves it (ATLAS_MODEL_DIR, then the
/// state-dir / HF-cache snapshots; ATLAS_ORT_LIB, then the state-dir
/// runtime). A missing model or runtime is a loud error, never a
/// silent downgrade.
fn load_doc_embedder() -> Result<atlas_core::AtlasEmbedder, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_string())?;
    let model_dir = std::env::var("ATLAS_MODEL_DIR")
        .ok()
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| {
            let state = home.join(".local/state/atlas-search/model/95c2741480856aa9666782eb4afe11959938017f");
            if state.is_dir() {
                return Some(state);
            }
            let hf = home.join(".cache/huggingface/hub/models--Snowflake--snowflake-arctic-embed-m-v2.0/snapshots/95c2741480856aa9666782eb4afe11959938017f");
            if hf.is_dir() { Some(hf) } else { None }
        })
        .ok_or_else(|| {
            "Snowflake model not found (looked in ATLAS_MODEL_DIR, ~/.local/state/atlas-search/model/<rev>, and the HF cache snapshot)".to_string()
        })?;
    let ort_lib = std::env::var("ATLAS_ORT_LIB")
        .ok()
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let cand = home.join(".local/state/atlas-search/ort/libonnxruntime.so");
            if cand.is_file() {
                return Some(cand);
            }
            let venv = home.join("atlas/v3-venv/lib/python3.14/site-packages/onnxruntime/capi/libonnxruntime.so.1.31.1");
            if venv.is_file() { Some(venv) } else { None }
        })
        .ok_or_else(|| {
            "ONNX Runtime library not found: set ATLAS_ORT_LIB".to_string()
        })?;
    let emb = atlas_embed::Embedder::load(&model_dir, &ort_lib)
        .map_err(|e| format!("embedder load failed: {e}"))?;
    Ok(atlas_core::AtlasEmbedder::new(emb))
}

fn unit_json(unit: &atlas_core::stage::StagingUnit) -> String {
    format!(
        "{{\"unit_id\":{},\"db_uri\":{},\"owner\":{},\"sensitivity\":{},\"state\":{},\"schema_version\":{},\"created_at\":{},\"updated_at\":{},\"embedding_model\":{}}}",
        json_str(&unit.unit_id),
        json_str(&unit.db_uri),
        json_str(&unit.owner),
        json_str(unit.sensitivity.name()),
        json_str(unit.state.name()),
        unit.schema_version,
        json_str(&unit.created_at),
        json_str(&unit.updated_at),
        json_str(&unit.embedding_model),
    )
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn main() -> ExitCode {
    // --version is answered before clap, like the hand-rolled Atlas
    // binaries: the family reports `<version>+g<source revision>`
    // (#13279 part 2), which clap's CARGO_PKG_VERSION magic cannot.
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!(
            "atlas-stage {}",
            atlas_core::version::version_string(env!("CARGO_PKG_VERSION"))
        );
        return ExitCode::SUCCESS;
    }
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("atlas-stage: {e}");
            ExitCode::FAILURE
        }
    }
}
