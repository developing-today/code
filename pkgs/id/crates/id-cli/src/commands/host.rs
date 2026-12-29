//! `id host`: host mode over a data root of world directories (#10693).

use std::fmt::Write as _;

use anyhow::{Context, Result};
use id_worlds::host::{
    ArchiveProposal, Census, HostFile, LifecycleState, Supervisor, WakeMode, WorldInspection,
    archive_proposals, census_of, inspect_world, settings_body, snapshot_settings_body,
};
use id_worlds::host_migration::{
    self, CommitResult, MigrationOutcome, MigrationPhase, MigrationReceipt, RollbackResult,
};
use id_worlds::host_replica::{self, HostReplicaRegistry, HostedReplicaStatus, RemovedReplica};
use id_worlds::host_snapshots::{SnapshotPolicy, parse_duration_secs};

use crate::cli::HostCommand;
use crate::cli::host::{HostMigrateCommand, HostReplicaCommand};

/// Run one `id host` subcommand.
///
/// # Errors
///
/// `run` fails when another host already runs on the data root, the
/// data root cannot be opened, a recorded-live world fails replay, a
/// `--start` world cannot start (every world already live is drained
/// first), or a world fails to drain on Ctrl-C. `start`, `stop`,
/// `archive` and `restore` fail when no host runs on the data root or
/// the host refuses the act. `adopt` fails when the directory is
/// missing, holds no journal, or is already recorded. `list` and `inspect` fail when the host
/// file is unreadable or names another data root; `inspect` also fails
/// for a world the host file does not record.
pub async fn cmd_host(command: HostCommand) -> Result<()> {
    match command {
        HostCommand::Run { root, start, actor } => {
            // Bind first: a second host on the same root must be refused
            // before it replays any world the first one holds.
            #[cfg(unix)]
            let listener = id_worlds::host_control::bind(&root)?;
            let mut supervisor = Supervisor::open(&root)
                .await
                .with_context(|| format!("opening data root {}", root.display()))?;
            match host_key(&root).await {
                Ok(key) => supervisor.set_signing_key(key),
                Err(error) => eprintln!("exports are off: no host key ({error:#})"),
            }
            for name in &start {
                if let Err(error) = supervisor.start(name, &actor).await {
                    supervisor.shutdown().await?;
                    return Err(error);
                }
            }
            print!("{}", census_lines(&supervisor.census(), supervisor.file()));
            println!(
                "hosting {} live world(s) from {}; Ctrl-C to stop",
                supervisor.live_names().len(),
                root.display()
            );
            #[cfg(unix)]
            {
                let served = id_worlds::host_control::serve(&mut supervisor, &listener, async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await;
                drop(listener);
                let _ = std::fs::remove_file(id_worlds::host_control::socket_path(&root));
                if let Err(error) = served {
                    supervisor.shutdown().await?;
                    return Err(error);
                }
            }
            #[cfg(not(unix))]
            tokio::signal::ctrl_c()
                .await
                .context("waiting for Ctrl-C")?;
            supervisor.shutdown().await
        }
        HostCommand::Start {
            root,
            world,
            actor,
            json,
        } => operator_act(&root, ControlAct::Start, world, actor, json).await,
        HostCommand::Stop {
            root,
            world,
            actor,
            json,
        } => operator_act(&root, ControlAct::Stop, world, actor, json).await,
        HostCommand::Archive {
            root,
            world,
            actor,
            json,
        } => operator_act(&root, ControlAct::Archive, world, actor, json).await,
        HostCommand::Restore {
            root,
            world,
            actor,
            json,
        } => operator_act(&root, ControlAct::Restore, world, actor, json).await,
        HostCommand::Adopt {
            root,
            world,
            actor,
            json,
        } => adopt_act(&root, world, actor, json).await,
        HostCommand::Pin {
            root,
            world,
            off,
            json,
        } => settings_act(&root, Setting::Pinned(!off), world, json).await,
        HostCommand::WakeMode {
            root,
            world,
            mode,
            json,
        } => settings_act(&root, Setting::Wake(mode.parse()?), world, json).await,
        HostCommand::DiskLimit {
            root,
            world,
            limit,
            json,
        } => {
            settings_act(
                &root,
                Setting::DiskLimit(parse_disk_limit(&limit)?),
                world,
                json,
            )
            .await
        }
        HostCommand::Jurisdiction {
            root,
            world,
            jurisdiction,
            json,
        } => settings_act(&root, Setting::Jurisdiction(jurisdiction), world, json).await,
        HostCommand::Region {
            root,
            world,
            region,
            shard,
            json,
        } => settings_act(&root, Setting::Region { region, shard }, world, json).await,
        HostCommand::Key { root } => {
            let key = host_key(&root).await?;
            println!("{}", hex_of(key.verifying_key().as_bytes()));
            Ok(())
        }
        HostCommand::Export {
            root,
            world,
            file,
            json,
        } => export_act(&root, world, &file, json).await,
        HostCommand::Import {
            root,
            file,
            source,
            actor,
            json,
        } => import_act(&root, &file, &source, actor, json).await,
        HostCommand::MigrateOut {
            root,
            world,
            file,
            actor,
            json,
        } => migrate_out_act(&root, world, &file, actor, json).await,
        HostCommand::AbortMigration {
            root,
            world,
            actor,
            json,
        } => operator_act(&root, ControlAct::AbortMigration, world, actor, json).await,
        HostCommand::Drill { root, world, json } => drill_act(&root, &world, json).await,
        HostCommand::DrillAll { root, json } => drill_all_act(&root, json).await,
        HostCommand::DrillStatus {
            root,
            world,
            max_age,
            json,
        } => drill_status_act(&root, world.as_deref(), &max_age, json),
        HostCommand::DeleteWorld { root, world, json } => {
            delete_world_act(&root, &world, json).await
        }
        HostCommand::Snapshots {
            root,
            world,
            every,
            keep,
            max_age,
            off,
            inherit,
            json,
        } => {
            let change = snapshot_change(every.as_deref(), keep, max_age.as_deref(), off, inherit)?;
            snapshots_act(&root, world, change, json).await
        }
        HostCommand::List { root, json } => {
            let file = HostFile::read_or_rebuild(&root)
                .with_context(|| format!("reading data root {}", root.display()))?;
            let census = census_of(&root, &file);
            if json {
                println!("{}", serde_json::to_string_pretty(&census)?);
            } else {
                print!("{}", census_lines(&census, &file));
            }
            Ok(())
        }
        HostCommand::ProposeArchive {
            root,
            asleep_bytes,
            json,
        } => {
            let file = HostFile::read_or_rebuild(&root)
                .with_context(|| format!("reading data root {}", root.display()))?;
            let proposals = archive_proposals(&census_of(&root, &file), &file, asleep_bytes);
            if json {
                println!("{}", serde_json::to_string_pretty(&proposals)?);
            } else {
                print!("{}", proposal_lines(&proposals, asleep_bytes));
            }
            Ok(())
        }
        HostCommand::Inspect { root, world, json } => {
            let file = HostFile::read_or_rebuild(&root)
                .with_context(|| format!("reading data root {}", root.display()))?;
            let inspection = inspect_world(&root, &file, &world)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&inspection)?);
            } else {
                print!("{}", inspection_lines(&inspection));
            }
            Ok(())
        }
        HostCommand::Migrate(subcommand) => migrate_act(subcommand).await,
        HostCommand::Replica(subcommand) => replica_act(subcommand).await,
        HostCommand::Lan { command } => crate::commands::host_lan::cmd_host_lan(command),
        HostCommand::Pool { command } => crate::commands::host_pool::cmd_host_pool(command),
    }
}

/// The operator acts that need a running host.
#[derive(Clone, Copy, Debug)]
enum ControlAct {
    Start,
    Stop,
    Archive,
    Restore,
    AbortMigration,
}

/// Send one operator act to the host running on `root` and print its
/// answer: `<world> <state>` (and the replay result after a start), or
/// the host's JSON with `--json`.
#[cfg(unix)]
async fn operator_act(
    root: &std::path::Path,
    act: ControlAct,
    world: String,
    actor: String,
    json: bool,
) -> Result<()> {
    use id_worlds::host_control::{ControlRequest, request};
    let message = match act {
        ControlAct::Start => ControlRequest::Start { world, actor },
        ControlAct::Stop => ControlRequest::Stop { world, actor },
        ControlAct::Archive => ControlRequest::Archive { world, actor },
        ControlAct::Restore => ControlRequest::Restore { world, actor },
        ControlAct::AbortMigration => ControlRequest::AbortMigration { world, actor },
    };
    let answer = request(root, &message).await?;
    if !answer.ok {
        anyhow::bail!(
            "{}",
            answer
                .error
                .unwrap_or_else(|| "the host refused without a reason".to_owned())
        );
    }
    let body = answer.body.unwrap_or_default();
    if json {
        println!("{}", serde_json::to_string_pretty(&body)?);
    } else {
        print!("{}", act_line(&body));
    }
    Ok(())
}

#[cfg(not(unix))]
async fn operator_act(
    _root: &std::path::Path,
    _act: ControlAct,
    _world: String,
    _actor: String,
    _json: bool,
) -> Result<()> {
    anyhow::bail!("reaching a running host needs its Unix control socket")
}

/// The host's export signing key: `host.key` in the data root, created
/// owner-only when missing.
pub(crate) async fn host_key(root: &std::path::Path) -> Result<ed25519_dalek::SigningKey> {
    let path = root.join(id_worlds::host::HOST_KEY_NAME);
    let path = path
        .to_str()
        .with_context(|| format!("{} is not a UTF-8 path", path.display()))?;
    let key = id_store::store::load_or_create_keypair(path).await?;
    Ok(ed25519_dalek::SigningKey::from_bytes(&key.to_bytes()))
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// `exported|restored <world> entries=<n> source=<key> <file>`.
fn export_line(verb: &str, body: &serde_json::Value) -> String {
    format!(
        "{verb} {} entries={} source={} {}\n",
        body["world"].as_str().unwrap_or("?"),
        body["entries"].as_u64().unwrap_or(0),
        body["source"].as_str().unwrap_or("?"),
        body["path"].as_str().unwrap_or("?"),
    )
}

fn print_body(verb: &str, body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(body)?);
    } else {
        print!("{}", export_line(verb, body));
    }
    Ok(())
}

/// Export a live world through the host running on `root`.
#[cfg(unix)]
async fn export_act(
    root: &std::path::Path,
    world: String,
    file: &std::path::Path,
    json: bool,
) -> Result<()> {
    use id_worlds::host_control::{ControlRequest, request};
    let path =
        std::path::absolute(file).with_context(|| format!("resolving {}", file.display()))?;
    let answer = request(root, &ControlRequest::Export { world, path }).await?;
    if !answer.ok {
        anyhow::bail!(
            "{}",
            answer
                .error
                .unwrap_or_else(|| "the host refused without a reason".to_owned())
        );
    }
    print_body("exported", &answer.body.unwrap_or_default(), json)
}

#[cfg(not(unix))]
async fn export_act(
    _root: &std::path::Path,
    _world: String,
    _file: &std::path::Path,
    _json: bool,
) -> Result<()> {
    anyhow::bail!("reaching a running host needs its Unix control socket")
}

/// Migrate a world out of the host running on `root` (#20627).
#[cfg(unix)]
async fn migrate_out_act(
    root: &std::path::Path,
    world: String,
    file: &std::path::Path,
    actor: String,
    json: bool,
) -> Result<()> {
    use id_worlds::host_control::{ControlRequest, request};
    let path =
        std::path::absolute(file).with_context(|| format!("resolving {}", file.display()))?;
    let answer = request(root, &ControlRequest::MigrateOut { world, path, actor }).await?;
    if !answer.ok {
        anyhow::bail!(
            "{}",
            answer
                .error
                .unwrap_or_else(|| "the host refused without a reason".to_owned())
        );
    }
    let body = answer.body.unwrap_or_default();
    if json {
        println!("{}", serde_json::to_string_pretty(&body)?);
    } else {
        print!("{}", migration_line(&body));
    }
    Ok(())
}

#[cfg(not(unix))]
async fn migrate_out_act(
    _root: &std::path::Path,
    _world: String,
    _file: &std::path::Path,
    _actor: String,
    _json: bool,
) -> Result<()> {
    anyhow::bail!("reaching a running host needs its Unix control socket")
}

/// `migrated-out <world> entries=<n> source=<key> <file>`, then the
/// import line to run on the target host.
fn migration_line(body: &serde_json::Value) -> String {
    let text = |key: &str| body[key].as_str().unwrap_or("?").to_owned();
    format!(
        "migrated-out {} entries={} source={} {}\n\
         on the target: id host import <root> {} --source {}\n",
        text("world"),
        body["journal_entries"].as_u64().unwrap_or(0),
        text("source"),
        text("file"),
        text("file"),
        text("source"),
    )
}

/// Restore an export through the host running on `root`, or into the data
/// root directly when no host answers.
async fn import_act(
    root: &std::path::Path,
    file: &std::path::Path,
    source: &str,
    actor: String,
    json: bool,
) -> Result<()> {
    let path =
        std::path::absolute(file).with_context(|| format!("resolving {}", file.display()))?;
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, parse_source, try_request};
        parse_source(source)?;
        let message = ControlRequest::Import {
            path: path.clone(),
            source: source.to_owned(),
            actor: actor.clone(),
        };
        if let Some(answer) = try_request(root, &message).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the host refused without a reason".to_owned())
                );
            }
            return print_body("restored", &answer.body.unwrap_or_default(), json);
        }
    }
    let pinned: [u8; 32] = id_worlds::world_session::decode_hex(source)
        .and_then(|bytes| bytes.try_into().ok())
        .with_context(|| format!("source {source:?} is not 64 hex digits"))?;
    let manifest = id_worlds::host::import_into_root(root, &path, pinned, &actor).await?;
    let mut body = serde_json::to_value(&manifest)?;
    body["path"] = serde_json::json!(path);
    print_body("restored", &body, json)
}

/// Adopt a world directory copied into `root` as an asleep world:
/// through the host running on `root` when one answers, or into the
/// host file directly when none does (#10697 copy-in). Prints
/// `<world> asleep`, or the answer as JSON with `--json`.
async fn adopt_act(root: &std::path::Path, world: String, actor: String, json: bool) -> Result<()> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let message = ControlRequest::Adopt {
            world: world.clone(),
            actor: actor.clone(),
        };
        if let Some(answer) = try_request(root, &message).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the host refused without a reason".to_owned())
                );
            }
            let body = answer.body.unwrap_or_default();
            if json {
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                print!("{}", act_line(&body));
            }
            return Ok(());
        }
    }
    let mut file = HostFile::read_or_rebuild(root)
        .with_context(|| format!("reading data root {}", root.display()))?;
    file.adopt(root, &world, &actor)?;
    file.save(root)?;
    let body = serde_json::json!({ "world": world, "state": "asleep" });
    if json {
        println!("{}", serde_json::to_string_pretty(&body)?);
    } else {
        print!("{}", act_line(&body));
    }
    Ok(())
}

/// Run a one-shot restore drill for `world` in the data root `root` and
/// print its record: `drilled <world> <pass|fail> ...` (or the record as
/// JSON with `--json`). A failed drill still records the attempt, then
/// fails the command so scripts can see it.
async fn drill_act(root: &std::path::Path, world: &str, json: bool) -> Result<()> {
    let key = host_key(root).await?;
    let report = id_worlds::host_drill::run_restore_drill(
        root,
        world,
        &key,
        id_worlds::host_drill::now_secs(),
    )
    .await?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::to_value(&report.record)?)?
        );
    } else {
        print!("{}", drill_line(&report));
    }
    if report.pass() {
        Ok(())
    } else {
        let why = report
            .record
            .error
            .clone()
            .unwrap_or_else(|| format!("mismatches: {}", report.record.mismatches.join(",")));
        anyhow::bail!("restore drill for world {world:?} failed: {why}")
    }
}

/// Delete `world` everywhere the host holds it (#18856, contract §3)
/// and print the report: `deleted <world> head=<n> sets-removed=<k>
/// live-removed=<bool>` (or the report as JSON with `--json`). The
/// deletion itself records the tombstone in `.drills.jsonl` before
/// removing anything, so a printed report means the tombstone stands.
async fn delete_world_act(root: &std::path::Path, world: &str, json: bool) -> Result<()> {
    let key = host_key(root).await?;
    let deletion =
        id_worlds::host_drill::delete_world(root, world, &key, id_worlds::host_drill::now_secs())
            .await?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "world": deletion.world,
                "journal_head": deletion.tombstone.journal_head,
                "journal_digest": deletion.tombstone.journal_digest,
                "tombstone_at_secs": deletion.tombstone.at_secs,
                "snapshot_sets_removed": deletion.snapshot_sets_removed,
                "live_state_removed": deletion.live_state_removed,
            }))?
        );
    } else {
        println!(
            "deleted {} head={} sets-removed={} live-removed={}",
            deletion.world,
            deletion.tombstone.journal_head,
            deletion.snapshot_sets_removed,
            deletion.live_state_removed
        );
    }
    Ok(())
}

/// Run a restore drill for every world the host file records in `root`
/// (#13744 slice 3), printing one `drilled ...` line per world (or the
/// records as a JSON array with `--json`). Every attempt is recorded by
/// the drill itself in `.drills.jsonl`; a world whose drill fails —
/// including one whose round trip errors after recording the attempt —
/// never stops the later worlds, and the command fails at the end
/// naming every failed world, so a host timer can invoke this one
/// entrypoint and alert on its exit code.
async fn drill_all_act(root: &std::path::Path, json: bool) -> Result<()> {
    let file = HostFile::read_or_rebuild(root)
        .with_context(|| format!("reading data root {}", root.display()))?;
    let mut worlds: Vec<String> = file.worlds.keys().cloned().collect();
    worlds.sort();
    let key = host_key(root).await?;
    let mut records: Vec<serde_json::Value> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    for world in &worlds {
        let report = id_worlds::host_drill::run_restore_drill(
            root,
            world,
            &key,
            id_worlds::host_drill::now_secs(),
        )
        .await;
        match report {
            Ok(report) => {
                if !report.pass() {
                    failed.push(world.clone());
                }
                if json {
                    records.push(serde_json::to_value(&report.record)?);
                } else {
                    print!("{}", drill_line(&report));
                }
            }
            Err(error) => {
                failed.push(world.clone());
                // A round trip that fails records the attempt before
                // returning the error; read that record back so the
                // world still gets its line. A failure before any
                // record exists is reported on stderr instead.
                let record = id_worlds::host_drill::read_drill_records(root)
                    .ok()
                    .and_then(|all| all.into_iter().rev().find(|record| &record.world == world));
                match record {
                    Some(record) => {
                        if json {
                            records.push(serde_json::to_value(&record)?);
                        } else {
                            print!(
                                "{}",
                                drill_record_line(
                                    &record,
                                    &root.join(id_worlds::host_drill::DRILL_RECORD_FILE_NAME),
                                )
                            );
                        }
                    }
                    None => eprintln!("drilled {world} fail error={error:#}"),
                }
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&records)?);
    }
    if failed.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("restore drill failed for: {}", failed.join(", "))
    }
}

/// `drilled <world> <pass|fail> source-entries=<n> restored-entries=<m>
/// journal-identical=<bool> <record-path>`.
fn drill_line(report: &id_worlds::host_drill::DrillReport) -> String {
    drill_record_line(&report.record, &report.record_path)
}

/// [`drill_line`] over a bare record and its record file path, for a
/// drill whose report was lost to the error it returned.
fn drill_record_line(
    record: &id_worlds::host_drill::DrillRecord,
    record_path: &std::path::Path,
) -> String {
    let outcome = match record.outcome {
        id_worlds::host_drill::DrillOutcome::Pass => "pass",
        id_worlds::host_drill::DrillOutcome::Fail => "fail",
    };
    let source_entries = record
        .source
        .as_ref()
        .map_or(0, |fingerprint| fingerprint.journal_entries);
    let restored_entries = record
        .restored
        .as_ref()
        .map_or(0, |fingerprint| fingerprint.journal_entries);
    format!(
        "drilled {} {outcome} source-entries={source_entries} \
         restored-entries={restored_entries} journal-identical={} {}\n",
        record.world,
        record.journal_identical,
        record_path.display(),
    )
}

/// Print the missing-success alarm for `root` (one world, or every world
/// the host file records) and fail when any of them is stale, naming the
/// stale worlds. Reads only; never runs a drill.
fn drill_status_act(
    root: &std::path::Path,
    world: Option<&str>,
    max_age: &str,
    json: bool,
) -> Result<()> {
    let max_age_secs = parse_duration_secs(max_age).context("--max-age")?;
    let now = id_worlds::host_drill::now_secs();
    let statuses = id_worlds::host_drill::drill_status(root, world, now, max_age_secs)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&statuses)?);
    } else {
        for status in &statuses {
            print!("{}", drill_status_line(status, now));
        }
    }
    let stale: Vec<&str> = statuses
        .iter()
        .filter(|status| !status.fresh && !status.deleted)
        .map(|status| status.world.as_str())
        .collect();
    if stale.is_empty() {
        Ok(())
    } else {
        anyhow::bail!(
            "no passing restore drill within {max_age} for: {}",
            stale.join(", ")
        )
    }
}

/// `drill-status <world> <fresh|stale|deleted> last-pass=<age|never>
/// last-attempt=<age|never>[ <pass|fail>]`, ages as whole seconds before
/// `now` (`0s` for a record stamped after `now`). A deleted world
/// (#18856 contract §3.5) reads `deleted`, never `stale`.
fn drill_status_line(status: &id_worlds::host_drill::DrillFreshness, now: u64) -> String {
    let age = |at: Option<u64>| {
        at.map_or_else(
            || "never".to_owned(),
            |at| format!("{}s", now.saturating_sub(at)),
        )
    };
    let verdict = if status.deleted {
        "deleted"
    } else if status.fresh {
        "fresh"
    } else {
        "stale"
    };
    let outcome = match status.last_attempt_outcome {
        Some(id_worlds::host_drill::DrillOutcome::Pass) => " pass",
        Some(id_worlds::host_drill::DrillOutcome::Fail) => " fail",
        None => "",
    };
    format!(
        "drill-status {} {verdict} last-pass={} last-attempt={}{outcome}\n",
        status.world,
        age(status.last_pass_at_secs),
        age(status.last_attempt_at_secs),
    )
}

/// A per-world setting an operator changes (#10694).
#[derive(Clone, Debug)]
enum Setting {
    Pinned(bool),
    Wake(WakeMode),
    DiskLimit(Option<u64>),
    /// A permanent jurisdiction binding (#3898).
    Jurisdiction(String),
    /// A permanent region-to-shard binding (#3898).
    Region {
        region: String,
        shard: String,
    },
}

/// The CPU and memory bounds the world runs under, marked as its own
/// request when its journal asked for any (#13748).
fn run_limits_line(seen: &WorldInspection) -> String {
    let Some(limits) = seen.run_limits else {
        return "run-limits unknown".to_owned();
    };
    let shown = |value: Option<u64>| value.map_or_else(|| "none".to_owned(), |n| n.to_string());
    let requested = seen
        .journal
        .is_some_and(|journal| journal.execution_profile.is_some());
    format!(
        "run-limits{} wasm-fuel={} wasm-memory-bytes={} native-cpu-seconds={} \
         native-memory-bytes={} memory-bytes={}",
        if requested { " (world request)" } else { "" },
        shown(limits.wasm_fuel),
        shown(limits.wasm_memory_bytes),
        limits.native_cpu_seconds,
        limits.native_memory_bytes,
        limits.total_memory_bytes
    )
}

/// What the world may send off the host (#13748): `egress none` when
/// no fetch host is listed, as on a host-mode data root.
fn egress_line(egress: &id_worlds::host::WorldEgress) -> String {
    if egress.http_fetch_hosts.is_empty() {
        return "egress none: no outbound fetch host".to_owned();
    }
    format!(
        "egress hosts={} fetches-per-window={} window-ms={} request-url-bytes={} \
         response-bytes={}",
        egress.http_fetch_hosts.join(","),
        egress.fetches_per_window,
        egress.window_ms,
        egress.request_url_bytes,
        egress.response_bytes
    )
}

/// One line per proposed archive, then what to do about them.
fn proposal_lines(proposals: &[ArchiveProposal], budget: u64) -> String {
    if proposals.is_empty() {
        return format!("asleep storage is within {budget} bytes: nothing to propose\n");
    }
    let mut out = String::new();
    for proposal in proposals {
        let changed = proposal
            .changed_at_secs
            .map_or_else(|| "never".to_owned(), |at| at.to_string());
        let _ = writeln!(
            out,
            "propose archive {} bytes={} changed={changed}",
            proposal.name, proposal.bytes
        );
    }
    let _ = writeln!(
        out,
        "nothing is archived until you run `id host archive` for each"
    );
    out
}

/// `off`, or a whole number of bytes.
fn parse_disk_limit(text: &str) -> Result<Option<u64>> {
    if text == "off" {
        return Ok(None);
    }
    text.parse::<u64>().map(Some).map_err(|error| {
        anyhow::anyhow!("disk limit {text:?} is not a number of bytes or `off`: {error}")
    })
}

/// Change one world's setting on the host running on `root`, or in its
/// host file when no host answers, and print the world's settings.
async fn settings_act(
    root: &std::path::Path,
    setting: Setting,
    world: String,
    json: bool,
) -> Result<()> {
    // The host's answer, when a host answers: its body, or why it refused.
    #[cfg(unix)]
    let answered: Option<std::result::Result<serde_json::Value, String>> = {
        use id_worlds::host_control::{ControlRequest, try_request};
        let message = match &setting {
            Setting::Pinned(pinned) => ControlRequest::SetPinned {
                world: world.clone(),
                pinned: *pinned,
            },
            Setting::Wake(wake) => ControlRequest::SetWake {
                world: world.clone(),
                wake: *wake,
            },
            Setting::DiskLimit(bytes) => ControlRequest::SetDiskLimit {
                world: world.clone(),
                bytes: *bytes,
            },
            Setting::Jurisdiction(jurisdiction) => ControlRequest::BindJurisdiction {
                world: world.clone(),
                jurisdiction: jurisdiction.clone(),
            },
            Setting::Region { region, shard } => ControlRequest::BindRegion {
                world: world.clone(),
                region: region.clone(),
                shard: shard.clone(),
            },
        };
        try_request(root, &message).await?.map(|answer| {
            if answer.ok {
                Ok(answer.body.unwrap_or_default())
            } else {
                Err(answer
                    .error
                    .unwrap_or_else(|| "the host refused without a reason".to_owned()))
            }
        })
    };
    #[cfg(not(unix))]
    let answered: Option<std::result::Result<serde_json::Value, String>> = None;
    let body = match answered {
        Some(Ok(body)) => body,
        Some(Err(error)) => anyhow::bail!("{error}"),
        None => {
            let mut file = HostFile::read_or_rebuild(root)
                .with_context(|| format!("reading data root {}", root.display()))?;
            match &setting {
                Setting::Pinned(pinned) => file.set_pinned(&world, *pinned)?,
                Setting::Wake(wake) => file.set_wake(&world, *wake)?,
                Setting::DiskLimit(limit) => file.set_disk_limit(&world, *limit)?,
                Setting::Jurisdiction(jurisdiction) => {
                    file.bind_jurisdiction(&world, jurisdiction)?;
                }
                Setting::Region { region, shard } => file.bind_region(&world, region, shard)?,
            }
            file.save(root)?;
            settings_body(&file, &world)?
        }
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&body)?);
    } else {
        print!("{}", settings_line(&body));
    }
    Ok(())
}

/// A snapshot-policy change asked for on the command line: `None` only
/// shows, `Some(None)` clears a world's own policy, `Some(Some(_))` sets.
type SnapshotChange = Option<Option<SnapshotPolicy>>;

fn snapshot_change(
    every: Option<&str>,
    keep: Option<u32>,
    max_age: Option<&str>,
    off: bool,
    inherit: bool,
) -> Result<SnapshotChange> {
    if inherit {
        return Ok(Some(None));
    }
    if off {
        return Ok(Some(Some(SnapshotPolicy::OFF)));
    }
    let Some(every) = every else {
        return Ok(None);
    };
    let policy = SnapshotPolicy {
        every_secs: parse_duration_secs(every)?,
        keep: keep.context("--every needs --keep")?,
        max_age_secs: max_age.map(parse_duration_secs).transpose()?,
    };
    anyhow::ensure!(
        policy.is_on(),
        "--every must be more than 0; use --off to stop"
    );
    policy.validate()?;
    Ok(Some(Some(policy)))
}

/// Show or change the snapshot policy on the host running on `root`, or
/// in its host file when no host answers, and print the settings.
async fn snapshots_act(
    root: &std::path::Path,
    world: Option<String>,
    change: SnapshotChange,
    json: bool,
) -> Result<()> {
    #[cfg(unix)]
    let answered: Option<std::result::Result<serde_json::Value, String>> = {
        use id_worlds::host_control::{ControlRequest, try_request};
        let message = match change {
            Some(policy) => ControlRequest::SetSnapshots {
                world: world.clone(),
                policy,
            },
            None => ControlRequest::Snapshots {
                world: world.clone(),
            },
        };
        try_request(root, &message).await?.map(|answer| {
            if answer.ok {
                Ok(answer.body.unwrap_or_default())
            } else {
                Err(answer
                    .error
                    .unwrap_or_else(|| "the host refused without a reason".to_owned()))
            }
        })
    };
    #[cfg(not(unix))]
    let answered: Option<std::result::Result<serde_json::Value, String>> = None;
    let body = match answered {
        Some(Ok(body)) => body,
        Some(Err(error)) => anyhow::bail!("{error}"),
        None => {
            let mut file = HostFile::read_or_rebuild(root)
                .with_context(|| format!("reading data root {}", root.display()))?;
            if let Some(policy) = change {
                file.set_snapshot_policy(world.as_deref(), policy)?;
                file.save(root)?;
            }
            snapshot_settings_body(root, &file, world.as_deref())?
        }
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&body)?);
    } else {
        print!("{}", snapshot_lines(&body));
    }
    Ok(())
}

/// `snapshots <world|host> every=<secs> keep=<n> [max-age=<secs>] dir=<path>`
/// (or `off`), then one `set <time> entries=<n> bytes=<n> <path>` line per
/// set.
fn snapshot_lines(body: &serde_json::Value) -> String {
    let who = body["world"].as_str().unwrap_or("host").to_owned();
    let policy = &body["policy"];
    let every = policy["every_secs"].as_u64().unwrap_or(0);
    let mut out = if every == 0 {
        format!("snapshots {who} off")
    } else {
        let mut line = format!(
            "snapshots {who} every={every}s keep={}",
            policy["keep"].as_u64().unwrap_or(0)
        );
        if let Some(age) = policy["max_age_secs"].as_u64() {
            let _ = write!(line, " max-age={age}s");
        }
        line
    };
    if body["own_policy"] == serde_json::Value::Bool(false) {
        out.push_str(" (host default)");
    }
    let _ = writeln!(out, " dir={}", body["dir"].as_str().unwrap_or("?"));
    for set in body["sets"].as_array().map_or(&[][..], Vec::as_slice) {
        let _ = writeln!(
            out,
            "set {} entries={} bytes={} {}",
            set["at_secs"].as_u64().unwrap_or(0),
            set["entries"].as_u64().unwrap_or(0),
            set["bytes"].as_u64().unwrap_or(0),
            set["path"].as_str().unwrap_or("?")
        );
    }
    out
}

/// `<world> <state> pinned=<bool> wake=<mode>`, then
/// ` disk-limit=<bytes>` when the world has one.
fn settings_line(body: &serde_json::Value) -> String {
    let text = |key: &str| body[key].as_str().unwrap_or("?").to_owned();
    let mut line = format!(
        "{} {} pinned={} wake={}",
        text("world"),
        text("state"),
        body["pinned"].as_bool().unwrap_or(false),
        text("wake")
    );
    if let Some(limit) = body["disk_limit_bytes"].as_u64() {
        let _ = write!(line, " disk-limit={limit}");
    }
    if let Some(jurisdiction) = body["jurisdiction"].as_str() {
        let _ = write!(line, " jurisdiction={jurisdiction}");
    }
    if let Some(regions) = body["regions"].as_object() {
        for (region, shard) in regions {
            let _ = write!(line, " region={region}:{}", shard.as_str().unwrap_or("?"));
        }
    }
    line.push('\n');
    line
}

/// `<world> <state>`, plus the replay result when the act was a start.
fn act_line(body: &serde_json::Value) -> String {
    let text = |key: &str| body[key].as_str().unwrap_or("?").to_owned();
    let mut line = format!("{} {}", text("world"), text("state"));
    if let Some(entries) = body["journal_entries"].as_u64() {
        let _ = write!(
            line,
            " journal-entries={entries} replayed-inputs={}",
            body["replayed_inputs"].as_u64().unwrap_or(0)
        );
    }
    if let Some(error) = body["program_error"].as_str() {
        let _ = write!(line, " program-unavailable: {error}");
    }
    line.push('\n');
    line
}

/// `id host inspect` as lines: one fact per line, then one line per
/// recorded transition.
fn inspection_lines(seen: &WorldInspection) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "world {}", seen.name);
    let _ = writeln!(out, "state {}", seen.state);
    let _ = writeln!(out, "pinned {}", seen.pinned);
    let _ = writeln!(out, "wake {}", seen.wake);
    if let Some(limit) = seen.disk_limit_bytes {
        let over = if seen.over_disk_limit {
            " over: may not wake"
        } else {
            ""
        };
        let _ = writeln!(out, "disk-limit {limit}{over}");
    }
    let _ = writeln!(out, "data-root {}", seen.data_root.display());
    let _ = writeln!(out, "dir {}", seen.dir.display());
    match (&seen.journal, &seen.journal_error) {
        (Some(journal), _) => {
            let _ = writeln!(
                out,
                "journal entries={} version={} torn-tail={}",
                journal.entries, journal.version, journal.torn_tail
            );
        }
        (None, Some(error)) => {
            let _ = writeln!(out, "journal unreadable: {error}");
        }
        (None, None) => {
            let _ = writeln!(out, "journal unreadable");
        }
    }
    let _ = writeln!(out, "modules {}", seen.module_count);
    let ceilings = &seen.ceilings;
    let _ = writeln!(
        out,
        "ceilings participants={} chat-bytes={} input-bytes={} presentation-bytes={} \
         snapshot-bytes={} retained-events={} checkpoint-every={} memory-bytes={}",
        ceilings.participants,
        ceilings.chat_bytes,
        ceilings.input_bytes,
        ceilings.presentation_bytes,
        ceilings.snapshot_bytes,
        ceilings.retained_events,
        ceilings.checkpoint_every,
        ceilings.total_memory_bytes
    );
    let _ = writeln!(out, "{}", run_limits_line(seen));
    let _ = writeln!(out, "{}", egress_line(&seen.egress));
    let missing = if seen.storage.missing {
        " (directory missing)"
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "bytes journal={} modules={} other={}{missing}",
        seen.storage.journal_bytes, seen.storage.modules_bytes, seen.storage.other_bytes
    );
    match &seen.last_recovery {
        None => {
            let _ = writeln!(out, "recovery none");
        }
        Some(recovery) => {
            let _ = match &recovery.error {
                Some(error) => writeln!(
                    out,
                    "recovery {} failed torn-tail={}: {error}",
                    recovery.at_secs, recovery.torn_tail
                ),
                None => writeln!(
                    out,
                    "recovery {} replayed sequence={} entries={} inputs={} torn-tail={}",
                    recovery.at_secs,
                    recovery.sequence,
                    recovery.journal_entries,
                    recovery.replayed_inputs,
                    recovery.torn_tail
                ),
            };
            if let Some(error) = &recovery.program_error {
                let _ = writeln!(out, "recovery program unavailable: {error}");
            }
        }
    }
    if seen.history.is_empty() {
        let _ = writeln!(out, "history none");
    }
    for change in &seen.history {
        let _ = writeln!(
            out,
            "history {} {} from {}",
            change.at_secs, change.actor, change.prior
        );
    }
    out
}

/// One line per world (name, state, bytes, last state change), then one
/// total line per lifecycle state.
fn census_lines(census: &Census, file: &HostFile) -> String {
    let mut out = String::new();
    for row in &census.worlds {
        let last = file
            .worlds
            .get(&row.name)
            .and_then(|record| record.history.last())
            .map_or_else(
                || "never".to_owned(),
                |change| format!("{} by {}", change.at_secs, change.actor),
            );
        let missing = if row.missing {
            " (directory missing)"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{} {} journal={} modules={} other={} snapshots={}:{} changed={last}{missing}",
            row.name,
            row.state,
            row.journal_bytes,
            row.modules_bytes,
            row.other_bytes,
            row.snapshot_sets,
            row.snapshot_bytes
        );
    }
    for (state, totals) in [
        ("live", &census.live),
        ("asleep", &census.asleep),
        ("archived", &census.archived),
    ] {
        let _ = writeln!(
            out,
            "total {state}: worlds={} journal={} modules={} other={} snapshots={}",
            totals.worlds,
            totals.journal_bytes,
            totals.modules_bytes,
            totals.other_bytes,
            totals.snapshot_bytes
        );
    }
    out
}

fn default_receipt_path(bundle: &std::path::Path) -> std::path::PathBuf {
    let mut os = bundle.as_os_str().to_os_string();
    os.push(".receipt.json");
    std::path::PathBuf::from(os)
}

fn check_distinct_migration_roots(
    from_root: &std::path::Path,
    to_root: &std::path::Path,
) -> Result<()> {
    let left = std::fs::canonicalize(from_root)
        .or_else(|_| std::path::absolute(from_root))
        .unwrap_or_else(|_| from_root.to_path_buf());
    let right = std::fs::canonicalize(to_root)
        .or_else(|_| std::path::absolute(to_root))
        .unwrap_or_else(|_| to_root.to_path_buf());
    if left == right {
        anyhow::bail!(
            "source and target data roots must differ (both resolve to {})",
            left.display()
        );
    }
    Ok(())
}

#[cfg(unix)]
async fn require_target_host_running(to_root: &std::path::Path) -> Result<()> {
    use id_worlds::host_control::{ControlRequest, try_request};
    let Some(answer) = try_request(to_root, &ControlRequest::List).await? else {
        anyhow::bail!(
            "--start-target/--start requires a running host on {} (start one with `id host run {}`, or omit the flag)",
            to_root.display(),
            to_root.display()
        );
    };
    if !answer.ok {
        anyhow::bail!(
            "{}",
            answer
                .error
                .unwrap_or_else(|| "target host refused preflight list".to_owned())
        );
    }
    Ok(())
}

#[cfg(not(unix))]
async fn require_target_host_running(_to_root: &std::path::Path) -> Result<()> {
    anyhow::bail!("--start-target/--start requires a running host on a Unix control socket")
}

async fn prepare_source_live_or_offline(
    root: &std::path::Path,
    world: &str,
    bundle: Option<&std::path::Path>,
    actor: &str,
) -> Result<MigrationReceipt> {
    let resolved_bundle = match bundle {
        Some(path) => Some(
            std::path::absolute(path).with_context(|| format!("resolving {}", path.display()))?,
        ),
        None => None,
    };
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::MigratePrepare {
            world: world.to_owned(),
            path: resolved_bundle.clone(),
            actor: actor.to_owned(),
        };
        if let Some(answer) = try_request(root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the source host refused migrate_prepare".to_owned())
                );
            }
            let receipt: MigrationReceipt = serde_json::from_value(answer.body.unwrap_or_default())
                .context("decoding migration receipt from source host")?;
            return Ok(receipt);
        }
    }
    let key = host_key(root).await?;
    host_migration::prepare_offline(root, world, &key, resolved_bundle.as_deref(), actor)
        .await
        .map_err(anyhow::Error::from)
}

async fn commit_source_live_or_offline(
    root: &std::path::Path,
    world: &str,
    journal_digest: &str,
    head_entries: u64,
    actor: &str,
) -> Result<CommitResult> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::MigrateCommit {
            world: world.to_owned(),
            journal_digest: journal_digest.to_owned(),
            head_entries,
            actor: actor.to_owned(),
        };
        if let Some(answer) = try_request(root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the source host refused migrate_commit".to_owned())
                );
            }
            let result: CommitResult = serde_json::from_value(answer.body.unwrap_or_default())
                .context("decoding commit result from source host")?;
            return Ok(result);
        }
    }
    host_migration::commit_offline(root, world, journal_digest, head_entries, actor)
        .map_err(anyhow::Error::from)
}

async fn rollback_source_live_or_offline(
    root: &std::path::Path,
    world: &str,
    journal_digest: &str,
    restart_live: bool,
    actor: &str,
) -> Result<RollbackResult> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::MigrateRollback {
            world: world.to_owned(),
            journal_digest: journal_digest.to_owned(),
            restart_live,
            actor: actor.to_owned(),
        };
        if let Some(answer) = try_request(root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the source host refused migrate_rollback".to_owned())
                );
            }
            let result: RollbackResult = serde_json::from_value(answer.body.unwrap_or_default())
                .context("decoding rollback result from source host")?;
            return Ok(result);
        }
    }
    #[cfg(not(unix))]
    let _ = restart_live;
    host_migration::rollback_offline(root, world, journal_digest, actor)
        .map_err(anyhow::Error::from)
}

async fn apply_target_live_or_offline(
    to_root: &std::path::Path,
    receipt: &MigrationReceipt,
    start_target: bool,
    resume: bool,
    actor: &str,
) -> Result<(LifecycleState, bool)> {
    if start_target {
        require_target_host_running(to_root).await?;
    }
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        if try_request(to_root, &ControlRequest::List).await?.is_some() {
            return apply_target_over_socket(to_root, receipt, start_target, resume, actor).await;
        }
    }
    if resume {
        host_migration::apply_offline_resumable(to_root, receipt, actor)
            .await
            .map_err(anyhow::Error::from)
    } else {
        let state = host_migration::apply_offline(to_root, receipt, actor).await?;
        Ok((state, false))
    }
}

#[cfg(unix)]
async fn apply_target_over_socket(
    to_root: &std::path::Path,
    receipt: &MigrationReceipt,
    start_target: bool,
    resume: bool,
    actor: &str,
) -> Result<(LifecycleState, bool)> {
    use id_worlds::host_control::{ControlRequest, request};
    use id_worlds::host_migration::ApplyOutcome;

    let mut normalized = receipt.clone();
    normalized.export_path = std::path::absolute(&receipt.export_path)
        .with_context(|| format!("resolving {}", receipt.export_path.display()))?;
    let answer = request(
        to_root,
        &ControlRequest::MigrateApply {
            receipt: normalized,
            start: start_target,
            resume,
            actor: actor.to_owned(),
        },
    )
    .await?;
    if !answer.ok {
        anyhow::bail!(
            "{}",
            answer
                .error
                .unwrap_or_else(|| "target host refused migrate_apply".to_owned())
        );
    }
    let outcome: ApplyOutcome = serde_json::from_value(answer.body.unwrap_or_default())
        .context("decoding migrate_apply outcome from target host")?;
    Ok((outcome.state, outcome.already_landed))
}

async fn inspect_source_state_live_or_offline(
    from_root: &std::path::Path,
    world: &str,
) -> Result<LifecycleState> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::Inspect {
            world: world.to_owned(),
        };
        if let Some(answer) = try_request(from_root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "source host refused inspect".to_owned())
                );
            }
            let state_val = answer
                .body
                .as_ref()
                .and_then(|body| body.get("state"))
                .cloned()
                .context("missing state in source host inspect response")?;
            let state: LifecycleState =
                serde_json::from_value(state_val).context("decoding source world state")?;
            return Ok(state);
        }
    }
    let file = HostFile::read_or_rebuild(from_root)?;
    let record = file
        .worlds
        .get(world)
        .with_context(|| format!("unknown world {world:?} in {}", from_root.display()))?;
    Ok(record.state)
}

fn migrate_outcome_line(outcome: &MigrationOutcome) -> String {
    let verb = if outcome.resumed {
        "migrated (resumed)"
    } else {
        "migrated"
    };
    format!(
        "{verb} {} id={} entries={} digest={} source={} target={}\n",
        outcome.receipt.world,
        outcome.receipt.migration_id,
        outcome.receipt.head_entries,
        outcome.receipt.journal_digest,
        outcome.source_state,
        outcome.target_state
    )
}

fn migrate_prepare_line(receipt: &MigrationReceipt, receipt_path: &std::path::Path) -> String {
    format!(
        "prepared {} id={} entries={} digest={} bundle={} receipt={}\n",
        receipt.world,
        receipt.migration_id,
        receipt.head_entries,
        receipt.journal_digest,
        receipt.export_path.display(),
        receipt_path.display()
    )
}

fn migrate_commit_line(result: &CommitResult) -> String {
    format!(
        "committed {} state={} entries={} digest={} already_committed={}\n",
        result.world,
        result.state,
        result.head_entries,
        result.journal_digest,
        result.already_committed
    )
}

fn migrate_rollback_line(result: &RollbackResult) -> String {
    format!(
        "rolled-back {} state={} rolled_back={}\n",
        result.world, result.state, result.rolled_back
    )
}

async fn migrate_act(command: HostMigrateCommand) -> Result<()> {
    match command {
        HostMigrateCommand::Run {
            from_root,
            world,
            to_root,
            bundle,
            keep_bundle,
            start_target,
            resume,
            actor,
            json,
        } => {
            check_distinct_migration_roots(&from_root, &to_root)?;
            if start_target {
                require_target_host_running(&to_root).await?;
            }
            let (receipt, was_resumed, preverified_target_state) = if resume {
                let record = host_migration::read_migration_record(&from_root, &world)?
                    .with_context(|| {
                        format!(
                            "no pending migration record for {world:?} under {}",
                            from_root.display()
                        )
                    })?;
                if record.phase == MigrationPhase::Committed {
                    let target_state = HostFile::read_or_rebuild(&to_root)?
                        .worlds
                        .get(&world)
                        .map_or(LifecycleState::Asleep, |r| r.state);
                    let outcome = MigrationOutcome {
                        receipt: record.receipt,
                        phase: MigrationPhase::Committed,
                        source_state: LifecycleState::Archived,
                        target_state,
                        resumed: true,
                    };
                    if json {
                        println!("{}", serde_json::to_string_pretty(&outcome)?);
                    } else {
                        print!("{}", migrate_outcome_line(&outcome));
                    }
                    return Ok(());
                }
                if record.phase == MigrationPhase::RolledBack {
                    anyhow::bail!(
                        "migration {} for world {world:?} was already rolled back: run without --resume",
                        record.receipt.migration_id
                    );
                }
                // Guard BEFORE touching target: refuse if source was restarted
                // Live or its journal diverged from the Phase 1 cutover head.
                let source_state = inspect_source_state_live_or_offline(&from_root, &world).await?;
                if source_state == LifecycleState::Live {
                    anyhow::bail!(
                        "source world {world:?} is live: it was restarted after prepare and may have diverged"
                    );
                }
                let (actual_entries, actual_digest) =
                    host_migration::read_journal_head(&from_root.join(&world))?;
                if actual_entries != record.receipt.head_entries
                    || actual_digest != record.receipt.journal_digest
                {
                    anyhow::bail!(
                        "source journal for world {world:?} diverged from migration {}: expected ({}, {}), found ({actual_entries}, {actual_digest})",
                        record.receipt.migration_id,
                        record.receipt.head_entries,
                        record.receipt.journal_digest
                    );
                }
                host_migration::check_bound_target_root(&record, &to_root)?;
                let preverified = if record.phase == MigrationPhase::TargetCommitted {
                    let target_file = HostFile::read_or_rebuild(&to_root)?;
                    let verified_state = host_migration::verify_target_committed_destination(
                        &to_root,
                        &target_file,
                        &record,
                    )?;
                    if start_target && verified_state == LifecycleState::Asleep {
                        None
                    } else {
                        Some(verified_state)
                    }
                } else {
                    None
                };
                (record.receipt, true, preverified)
            } else {
                let receipt =
                    prepare_source_live_or_offline(&from_root, &world, bundle.as_deref(), &actor)
                        .await?;
                (receipt, false, None)
            };

            let target_result = if let Some(verified_state) = preverified_target_state {
                Ok((verified_state, true))
            } else {
                apply_target_live_or_offline(&to_root, &receipt, start_target, resume, &actor).await
            };
            match target_result {
                Ok((target_state, _already_landed)) => {
                    host_migration::record_target_committed(&from_root, &world, &to_root)?;
                    let _ = commit_source_live_or_offline(
                        &from_root,
                        &world,
                        &receipt.journal_digest,
                        receipt.head_entries,
                        &actor,
                    )
                    .await?;
                    if !keep_bundle {
                        let _ = std::fs::remove_file(&receipt.export_path);
                    }
                    let outcome = MigrationOutcome {
                        receipt,
                        phase: MigrationPhase::Committed,
                        source_state: LifecycleState::Archived,
                        target_state,
                        resumed: was_resumed,
                    };
                    if json {
                        println!("{}", serde_json::to_string_pretty(&outcome)?);
                    } else {
                        print!("{}", migrate_outcome_line(&outcome));
                    }
                    Ok(())
                }
                Err(target_error) => {
                    if !was_resumed {
                        let restart_live = receipt.source_prior_state == LifecycleState::Live;
                        if let Err(rollback_error) = rollback_source_live_or_offline(
                            &from_root,
                            &world,
                            &receipt.journal_digest,
                            restart_live,
                            &actor,
                        )
                        .await
                        {
                            anyhow::bail!(
                                "target migration failed ({target_error:#}) AND source rollback failed ({rollback_error:#}); bundle kept at {}",
                                receipt.export_path.display()
                            );
                        }
                    }
                    let source_status = if was_resumed {
                        "source left unchanged for resume/rollback"
                    } else {
                        "source rolled back"
                    };
                    Err(target_error).with_context(|| {
                        format!(
                            "migrating world {world:?} to {} failed ({source_status}; bundle at {})",
                            to_root.display(),
                            receipt.export_path.display()
                        )
                    })
                }
            }
        }
        HostMigrateCommand::Prepare {
            root,
            world,
            file,
            receipt,
            actor,
            json,
        } => {
            let bundle = std::path::absolute(&file)
                .with_context(|| format!("resolving {}", file.display()))?;
            let receipt_path = match receipt {
                Some(path) => std::path::absolute(&path)
                    .with_context(|| format!("resolving {}", path.display()))?,
                None => default_receipt_path(&bundle),
            };
            let created =
                prepare_source_live_or_offline(&root, &world, Some(&bundle), &actor).await?;
            host_migration::write_receipt_file(&receipt_path, &created)?;
            if json {
                let mut body = serde_json::to_value(&created)?;
                body["receipt_path"] = serde_json::json!(receipt_path);
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                print!("{}", migrate_prepare_line(&created, &receipt_path));
            }
            Ok(())
        }
        HostMigrateCommand::Apply {
            root,
            file,
            receipt,
            start,
            resume,
            actor,
            json,
        } => {
            let mut loaded = host_migration::read_receipt_file(&receipt)?;
            loaded.export_path = std::path::absolute(&file)
                .with_context(|| format!("resolving {}", file.display()))?;
            let (state, already_landed) =
                apply_target_live_or_offline(&root, &loaded, start, resume, &actor).await?;
            let body = serde_json::json!({
                "world": loaded.world,
                "migration_id": loaded.migration_id,
                "state": state,
                "entries": loaded.head_entries,
                "journal_digest": loaded.journal_digest,
                "already_landed": already_landed,
            });
            if json {
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                println!(
                    "applied {} id={} state={} entries={} digest={} already_landed={}",
                    loaded.world,
                    loaded.migration_id,
                    state,
                    loaded.head_entries,
                    loaded.journal_digest,
                    already_landed
                );
            }
            Ok(())
        }
        HostMigrateCommand::Commit {
            root,
            world,
            receipt,
            actor,
            json,
        } => {
            let loaded = host_migration::read_receipt_file(&receipt)?;
            if loaded.world != world {
                anyhow::bail!("receipt is for world {:?}, not {world:?}", loaded.world);
            }
            let result = commit_source_live_or_offline(
                &root,
                &world,
                &loaded.journal_digest,
                loaded.head_entries,
                &actor,
            )
            .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print!("{}", migrate_commit_line(&result));
            }
            Ok(())
        }
        HostMigrateCommand::Rollback {
            root,
            world,
            receipt,
            actor,
            json,
        } => {
            let loaded = host_migration::read_receipt_file(&receipt)?;
            if loaded.world != world {
                anyhow::bail!("receipt is for world {:?}, not {world:?}", loaded.world);
            }
            let restart_live = loaded.source_prior_state == LifecycleState::Live;
            let result = rollback_source_live_or_offline(
                &root,
                &world,
                &loaded.journal_digest,
                restart_live,
                &actor,
            )
            .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print!("{}", migrate_rollback_line(&result));
            }
            Ok(())
        }
    }
}

async fn replica_place_live_or_offline(
    root: &std::path::Path,
    name: Option<&str>,
    file: &std::path::Path,
    source: &str,
    refresh: bool,
) -> Result<HostedReplicaStatus> {
    let resolved =
        std::path::absolute(file).with_context(|| format!("resolving {}", file.display()))?;
    let pinned = host_replica::parse_source_key_hex(source)?;
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::ReplicaPlace {
            name: name.map(str::to_owned),
            path: resolved.clone(),
            source: source.to_owned(),
            refresh,
        };
        if let Some(answer) = try_request(root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the host refused replica_place".to_owned())
                );
            }
            let status: HostedReplicaStatus =
                serde_json::from_value(answer.body.unwrap_or_default())
                    .context("decoding hosted replica status from host")?;
            return Ok(status);
        }
    }
    let mut registry = HostReplicaRegistry::open(root)?;
    registry
        .place_from_export(name, &resolved, pinned, refresh)
        .await
        .map_err(anyhow::Error::from)
}

async fn replica_status_raw_live_or_offline(
    root: &std::path::Path,
    name: &str,
    writer_entries: Option<u64>,
    writer_sequence: Option<u64>,
) -> Result<HostedReplicaStatus> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::ReplicaStatus {
            name: name.to_owned(),
            writer_entries,
            writer_sequence,
        };
        if let Some(answer) = try_request(root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the host refused replica_status".to_owned())
                );
            }
            let decoded: HostedReplicaStatus =
                serde_json::from_value(answer.body.unwrap_or_default())
                    .context("decoding hosted replica status from host")?;
            return Ok(decoded);
        }
    }
    HostReplicaRegistry::open(root)?
        .status_with_writer_coords(name, writer_entries, writer_sequence)
        .map_err(anyhow::Error::from)
}

async fn replica_status_live_or_offline(
    root: &std::path::Path,
    name: &str,
    writer_root: Option<&std::path::Path>,
    writer_entries: Option<u64>,
    writer_sequence: Option<u64>,
) -> Result<HostedReplicaStatus> {
    let mut status =
        replica_status_raw_live_or_offline(root, name, writer_entries, writer_sequence).await?;
    if let Some(wroot) = writer_root {
        let head = host_replica::read_writer_head(wroot, status.world_id())?;
        status = status.with_writer_head(head);
    }
    Ok(status)
}

async fn replica_list_live_or_offline(root: &std::path::Path) -> Result<Vec<HostedReplicaStatus>> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        if let Some(answer) = try_request(root, &ControlRequest::ReplicaList).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the host refused replica_list".to_owned())
                );
            }
            let list: Vec<HostedReplicaStatus> =
                serde_json::from_value(answer.body.unwrap_or_default())
                    .context("decoding hosted replica list from host")?;
            return Ok(list);
        }
    }
    HostReplicaRegistry::open(root)?
        .list()
        .map_err(anyhow::Error::from)
}

async fn replica_remove_live_or_offline(
    root: &std::path::Path,
    name: &str,
) -> Result<RemovedReplica> {
    #[cfg(unix)]
    {
        use id_worlds::host_control::{ControlRequest, try_request};
        let req = ControlRequest::ReplicaRemove {
            name: name.to_owned(),
        };
        if let Some(answer) = try_request(root, &req).await? {
            if !answer.ok {
                anyhow::bail!(
                    "{}",
                    answer
                        .error
                        .unwrap_or_else(|| "the host refused replica_remove".to_owned())
                );
            }
            let removed: RemovedReplica = serde_json::from_value(answer.body.unwrap_or_default())
                .context("decoding hosted replica removal from host")?;
            return Ok(removed);
        }
    }
    HostReplicaRegistry::open(root)?
        .remove(name)
        .map_err(anyhow::Error::from)
}

fn replica_status_line(status: &HostedReplicaStatus) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "replica {} world={} gen={} is_replica={} policy={} entries={} sequence={} header={}",
        status.name,
        status.status.world_id,
        status.generation,
        status.status.is_replica,
        status.status.promotion_policy,
        status.status.cursor.entries,
        status.status.cursor.sequence,
        status.status.cursor.header_version
    );
    if let Some(source) = status.status.source_key_hex.as_deref() {
        let _ = write!(out, " source={source}");
    }
    if let Some(lag) = status.lag.as_ref() {
        let _ = write!(
            out,
            " lag_state={} writer_entries={} lag_entries={} ahead_entries={}",
            lag.state, lag.writer_entries, lag.lag_entries, lag.ahead_entries
        );
        if let Some(behind_seq) = lag.behind_sequence {
            let _ = write!(out, " behind_sequence={behind_seq}");
        }
    }
    out.push('\n');
    out
}

fn replica_list_lines(list: &[HostedReplicaStatus]) -> String {
    if list.is_empty() {
        return "no hosted replicas\n".to_owned();
    }
    let mut out = String::new();
    for item in list {
        out.push_str(&replica_status_line(item));
    }
    out
}

fn replica_remove_line(removed: &RemovedReplica) -> String {
    format!(
        "removed replica {} world={} entries={} sequence={}\n",
        removed.name, removed.world_id, removed.cursor.entries, removed.cursor.sequence
    )
}

async fn replica_act(command: HostReplicaCommand) -> Result<()> {
    match command {
        HostReplicaCommand::Place {
            root,
            file,
            source,
            name,
            refresh,
            json,
        } => {
            let status =
                replica_place_live_or_offline(&root, name.as_deref(), &file, &source, refresh)
                    .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                print!("{}", replica_status_line(&status));
            }
        }
        HostReplicaCommand::Status {
            root,
            name,
            writer_root,
            writer_entries,
            writer_sequence,
            json,
        } => {
            let status = replica_status_live_or_offline(
                &root,
                &name,
                writer_root.as_deref(),
                writer_entries,
                writer_sequence,
            )
            .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                print!("{}", replica_status_line(&status));
            }
        }
        HostReplicaCommand::List { root, json } => {
            let list = replica_list_live_or_offline(&root).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                print!("{}", replica_list_lines(&list));
            }
        }
        HostReplicaCommand::Remove { root, name, json } => {
            let removed = replica_remove_live_or_offline(&root, &name).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&removed)?);
            } else {
                print!("{}", replica_remove_line(&removed));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_worlds::host::LifecycleState;

    #[tokio::test]
    async fn census_lines_name_every_world_and_every_state_total() {
        let root = tempfile::TempDir::new().unwrap();
        for name in ["alpha", "beta"] {
            let dir = root.path().join(name);
            std::fs::create_dir_all(dir.join("modules")).unwrap();
            std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        }
        let mut supervisor = Supervisor::open(root.path()).await.unwrap();
        supervisor.archive("beta", "ops").unwrap();
        let file = HostFile::load(root.path()).unwrap();
        assert_eq!(file.worlds["beta"].state, LifecycleState::Archived);
        let text = census_lines(&census_of(root.path(), &file), &file);
        assert!(
            text.contains("alpha asleep journal=0 modules=0 other=0 snapshots=0:0 changed="),
            "{text}"
        );
        assert!(
            text.contains("beta archived journal=0 modules=0 other=0 snapshots=0:0 changed="),
            "{text}"
        );
        assert!(text.contains(" by ops\n"), "{text}");
        assert!(text.contains("total live: worlds=0"), "{text}");
        assert!(text.contains("total asleep: worlds=1"), "{text}");
        assert!(text.contains("total archived: worlds=1"), "{text}");

        let seen = inspect_world(root.path(), &file, "beta").unwrap();
        let text = inspection_lines(&seen);
        assert!(text.starts_with("world beta\nstate archived\n"), "{text}");
        assert!(text.contains("journal unreadable: "), "{text}");
        assert!(text.contains("modules 0\n"), "{text}");
        assert!(
            text.contains("\nceilings participants=256 chat-bytes=2048 input-bytes=16384 "),
            "{text}"
        );
        assert!(text.contains(" ops from asleep\n"), "{text}");
        assert!(text.contains("\nrun-limits unknown\n"), "{text}");
        assert!(
            text.contains("\negress none: no outbound fetch host\n"),
            "{text}"
        );
        assert_eq!(
            proposal_lines(&[], 10),
            "asleep storage is within 10 bytes: nothing to propose\n"
        );
        let proposed = proposal_lines(
            &[ArchiveProposal {
                name: "old".to_owned(),
                bytes: 40,
                changed_at_secs: None,
            }],
            10,
        );
        assert_eq!(
            proposed,
            "propose archive old bytes=40 changed=never\n\
             nothing is archived until you run `id host archive` for each\n"
        );
        let mut listed = seen.egress.clone();
        listed.http_fetch_hosts = vec!["api.example".to_owned()];
        assert_eq!(
            egress_line(&listed),
            "egress hosts=api.example fetches-per-window=10 window-ms=60000 \
             request-url-bytes=2048 response-bytes=32768"
        );
        let alpha = inspection_lines(&inspect_world(root.path(), &file, "alpha").unwrap());
        assert!(alpha.contains("history none\n"), "{alpha}");
        assert!(alpha.contains("\nrecovery none\n"), "{alpha}");
        let mut recovered = seen.clone();
        recovered.last_recovery = Some(id_worlds::host::RecoveryRecord {
            at_secs: 7,
            torn_tail: true,
            sequence: 3,
            journal_entries: 4,
            replayed_inputs: 2,
            program_error: Some("no module".to_owned()),
            error: None,
        });
        let text = inspection_lines(&recovered);
        assert!(
            text.contains(
                "\nrecovery 7 replayed sequence=3 entries=4 inputs=2 torn-tail=true\n\
                 recovery program unavailable: no module\n"
            ),
            "{text}"
        );
        recovered.last_recovery = Some(id_worlds::host::RecoveryRecord {
            at_secs: 9,
            error: Some("version 99".to_owned()),
            ..id_worlds::host::RecoveryRecord::default()
        });
        let text = inspection_lines(&recovered);
        assert!(
            text.contains("\nrecovery 9 failed torn-tail=false: version 99\n"),
            "{text}"
        );
        assert!(inspect_world(root.path(), &file, "gamma").is_err());
    }

    #[tokio::test]
    async fn snapshot_policy_edits_the_host_file_when_no_host_answers() {
        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        std::fs::create_dir_all(dir.join("modules")).unwrap();
        std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        let hourly = snapshot_change(Some("1h"), Some(3), Some("2d"), false, false).unwrap();
        snapshots_act(root.path(), None, hourly, false)
            .await
            .unwrap();
        let file = HostFile::load(root.path()).unwrap();
        let policy = SnapshotPolicy {
            every_secs: 3_600,
            keep: 3,
            max_age_secs: Some(172_800),
        };
        assert_eq!(file.snapshots, Some(policy));
        assert_eq!(file.snapshot_policy("w"), policy);

        let off = snapshot_change(None, None, None, true, false).unwrap();
        snapshots_act(root.path(), Some("w".to_owned()), off, false)
            .await
            .unwrap();
        let file = HostFile::load(root.path()).unwrap();
        assert_eq!(file.snapshot_policy("w"), SnapshotPolicy::OFF);
        let body = snapshot_settings_body(root.path(), &file, Some("w")).unwrap();
        let text = snapshot_lines(&body);
        assert!(text.starts_with("snapshots w off dir="), "{text}");
        let text = snapshot_lines(&snapshot_settings_body(root.path(), &file, None).unwrap());
        assert!(
            text.starts_with("snapshots host every=3600s keep=3 max-age=172800s dir="),
            "{text}"
        );

        let inherit = snapshot_change(None, None, None, false, true).unwrap();
        snapshots_act(root.path(), Some("w".to_owned()), inherit, true)
            .await
            .unwrap();
        let file = HostFile::load(root.path()).unwrap();
        assert_eq!(file.snapshot_policy("w"), policy);
        let text = snapshot_lines(&snapshot_settings_body(root.path(), &file, Some("w")).unwrap());
        assert!(text.contains(" (host default) dir="), "{text}");

        // Bad cadences are refused before anything is written.
        assert!(snapshot_change(Some("30s"), Some(1), None, false, false).is_err());
        assert!(snapshot_change(Some("0"), Some(1), None, false, false).is_err());
        assert!(snapshot_change(Some("6w"), Some(1), None, false, false).is_err());
        assert!(snapshot_change(Some("1h"), Some(0), None, false, false).is_err());
        assert_eq!(
            snapshot_change(None, None, None, false, false).unwrap(),
            None
        );
        // Only shows: the file stays as it was.
        snapshots_act(root.path(), None, None, false).await.unwrap();
        assert_eq!(HostFile::load(root.path()).unwrap(), file);
        assert!(
            snapshots_act(root.path(), Some("nobody".to_owned()), None, false)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn pin_and_wake_mode_edit_the_host_file_when_no_host_answers() {
        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        std::fs::create_dir_all(dir.join("modules")).unwrap();
        std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        // No host file yet: the first setting writes one.
        settings_act(root.path(), Setting::Pinned(true), "w".to_owned(), false)
            .await
            .unwrap();
        settings_act(
            root.path(),
            Setting::Wake(WakeMode::Operator),
            "w".to_owned(),
            true,
        )
        .await
        .unwrap();
        let file = HostFile::load(root.path()).unwrap();
        assert!(file.worlds["w"].pinned);
        assert_eq!(file.worlds["w"].wake, WakeMode::Operator);
        let text = inspection_lines(&inspect_world(root.path(), &file, "w").unwrap());
        assert!(text.contains("\npinned true\nwake operator\n"), "{text}");

        settings_act(root.path(), Setting::Pinned(false), "w".to_owned(), false)
            .await
            .unwrap();
        assert!(!HostFile::load(root.path()).unwrap().worlds["w"].pinned);
        assert!(
            settings_act(
                root.path(),
                Setting::Pinned(true),
                "nobody".to_owned(),
                false
            )
            .await
            .is_err()
        );
        assert_eq!(
            settings_line(&settings_body(&file, "w").unwrap()),
            "w asleep pinned=true wake=operator\n"
        );

        // A disk limit (#13748) is set, shown, and lifted the same way.
        std::fs::write(dir.join("blob.bin"), [7u8; 10]).unwrap();
        settings_act(
            root.path(),
            Setting::DiskLimit(parse_disk_limit("4").unwrap()),
            "w".to_owned(),
            false,
        )
        .await
        .unwrap();
        let file = HostFile::load(root.path()).unwrap();
        assert_eq!(file.worlds["w"].disk_limit_bytes, Some(4));
        assert_eq!(
            settings_line(&settings_body(&file, "w").unwrap()),
            "w asleep pinned=false wake=operator disk-limit=4\n"
        );
        let text = inspection_lines(&inspect_world(root.path(), &file, "w").unwrap());
        assert!(
            text.contains("\ndisk-limit 4 over: may not wake\n"),
            "{text}"
        );
        settings_act(
            root.path(),
            Setting::DiskLimit(parse_disk_limit("off").unwrap()),
            "w".to_owned(),
            false,
        )
        .await
        .unwrap();
        assert_eq!(
            HostFile::load(root.path()).unwrap().worlds["w"].disk_limit_bytes,
            None
        );
        assert!(parse_disk_limit("lots").is_err());
    }

    #[tokio::test]
    async fn jurisdiction_and_region_bind_in_the_host_file_when_no_host_answers() {
        let root = tempfile::TempDir::new().unwrap();
        for name in ["arena", "shard-eu", "shard-us"] {
            let dir = root.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        }
        let bind = |world: &str, label: &str| {
            settings_act(
                root.path(),
                Setting::Jurisdiction(label.to_owned()),
                world.to_owned(),
                false,
            )
        };
        let region = |region: &str, shard: &str| {
            settings_act(
                root.path(),
                Setting::Region {
                    region: region.to_owned(),
                    shard: shard.to_owned(),
                },
                "arena".to_owned(),
                false,
            )
        };
        bind("arena", "eu").await.unwrap();
        bind("arena", "eu").await.unwrap();
        bind("shard-eu", "eu").await.unwrap();
        bind("shard-us", "us").await.unwrap();
        region("north", "shard-eu").await.unwrap();
        region("north", "shard-eu").await.unwrap();

        // Refusals leave the saved host file byte for byte as it was.
        let before = std::fs::read(HostFile::path_for(root.path())).unwrap();
        assert!(bind("arena", "us").await.is_err());
        assert!(bind("nobody", "eu").await.is_err());
        assert!(bind("shard-eu", "EU").await.is_err());
        assert!(region("north", "shard-us").await.is_err());
        assert!(region("south", "shard-us").await.is_err());
        assert!(region("south", "nobody").await.is_err());
        assert!(region("south", "arena").await.is_err());
        assert_eq!(
            std::fs::read(HostFile::path_for(root.path())).unwrap(),
            before
        );

        let file = HostFile::load(root.path()).unwrap();
        assert_eq!(file.owner_jurisdiction("arena", "north").unwrap(), "eu");
        let body = settings_body(&file, "arena").unwrap();
        assert_eq!(body["jurisdiction"], "eu");
        assert_eq!(body["regions"]["north"], "shard-eu");
        assert_eq!(
            settings_line(&body),
            "arena asleep pinned=false wake=connect jurisdiction=eu region=north:shard-eu\n"
        );
        // An unbound world's settings read as they did before #3898.
        let unbound = settings_body(&file, "shard-us").unwrap();
        assert!(unbound.get("regions").is_none());
        assert_eq!(
            settings_line(&unbound),
            "shard-us asleep pinned=false wake=connect jurisdiction=us\n"
        );
    }

    #[tokio::test]
    async fn adopt_records_a_copied_in_world_in_the_host_file() {
        let root = tempfile::TempDir::new().unwrap();
        // A resident world first, so the host file exists and does not
        // record the world copied in below.
        let resident = root.path().join("resident");
        std::fs::create_dir_all(resident.join("modules")).unwrap();
        std::fs::write(resident.join("journal.jsonl"), "").unwrap();
        HostFile::rebuild(root.path())
            .unwrap()
            .save(root.path())
            .unwrap();

        let dir = root.path().join("arrived");
        std::fs::create_dir_all(dir.join("modules")).unwrap();
        std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        adopt_act(
            root.path(),
            "arrived".to_owned(),
            "operator".to_owned(),
            false,
        )
        .await
        .unwrap();
        let file = HostFile::load(root.path()).unwrap();
        assert_eq!(file.worlds.len(), 2);
        assert_eq!(
            file.worlds["arrived"].state,
            id_worlds::host::LifecycleState::Asleep
        );
        assert_eq!(file.worlds["arrived"].history[0].actor, "operator");

        // Already recorded, missing, and journal-less are all refused.
        assert!(
            adopt_act(
                root.path(),
                "arrived".to_owned(),
                "operator".to_owned(),
                false
            )
            .await
            .is_err()
        );
        assert!(
            adopt_act(
                root.path(),
                "missing".to_owned(),
                "operator".to_owned(),
                false
            )
            .await
            .is_err()
        );
        std::fs::create_dir_all(root.path().join("notaworld")).unwrap();
        assert!(
            adopt_act(
                root.path(),
                "notaworld".to_owned(),
                "operator".to_owned(),
                false
            )
            .await
            .is_err()
        );
        assert_eq!(HostFile::load(root.path()).unwrap().worlds.len(), 2);
    }

    #[tokio::test]
    async fn host_key_is_stable_and_import_refuses_a_bad_source() {
        let root = tempfile::TempDir::new().unwrap();
        let first = host_key(root.path()).await.unwrap();
        let again = host_key(root.path()).await.unwrap();
        assert_eq!(first.verifying_key(), again.verifying_key());
        assert_eq!(hex_of(first.verifying_key().as_bytes()).len(), 64);
        let refused = import_act(
            root.path(),
            &root.path().join("missing.export"),
            "not-hex",
            "ops".to_owned(),
            false,
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(refused.contains("64 hex digits"), "{refused}");
        let body = serde_json::json!({
            "world": "w",
            "entries": 4,
            "source": "ab",
            "path": "/x/w.export",
        });
        assert_eq!(
            export_line("exported", &body),
            "exported w entries=4 source=ab /x/w.export\n"
        );
    }

    #[tokio::test]
    async fn restore_drill_round_trips_a_world_and_records_the_result() {
        use id_worlds::host_drill::{self, DrillOutcome};
        use id_worlds::world::{WorldLimits, WorldScopes};
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::WorldService;
        use id_worlds::world_store::open_world;

        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "hello").await.unwrap();
        service.world().shutdown().await.unwrap();
        let journal_before = std::fs::read(dir.join("journal.jsonl")).unwrap();
        assert!(!journal_before.is_empty());

        // The oracle is the P6 replay-equality check: the restored journal
        // must be byte-identical and the replay fingerprints must agree.
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let report = host_drill::run_restore_drill(root.path(), "w", &key, 1_700_000_001)
            .await
            .unwrap();
        assert!(report.pass(), "drill failed: {:?}", report.record);
        assert_eq!(report.record.outcome, DrillOutcome::Pass);
        assert_eq!(report.record.at_secs, 1_700_000_001);
        assert_eq!(report.record.world, "w");
        assert!(report.record.journal_identical);
        assert!(report.record.mismatches.is_empty());
        assert!(report.record.export_entries.unwrap_or(0) >= 2);

        let records = host_drill::read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0], report.record);

        // A drill mutates nothing but the record file.
        assert_eq!(
            std::fs::read(dir.join("journal.jsonl")).unwrap(),
            journal_before
        );
        let mut names: Vec<String> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec![".drills.jsonl".to_owned(), "w".to_owned()]);

        // The missing-success alarm (#13744 slice 2) reads that record:
        // fresh inside the window, stale past it, and an unknown world is
        // refused rather than reported.
        let drilled_at = 1_700_000_001;
        let fresh = host_drill::drill_status(root.path(), None, drilled_at + 60, 3_600).unwrap();
        assert_eq!(fresh.len(), 1);
        assert!(fresh[0].fresh);
        assert_eq!(fresh[0].last_pass_at_secs, Some(drilled_at));
        let stale =
            host_drill::drill_status(root.path(), Some("w"), drilled_at + 3_601, 3_600).unwrap();
        assert!(!stale[0].fresh);
        assert_eq!(
            drill_status_line(&stale[0], drilled_at + 3_601),
            "drill-status w stale last-pass=3601s last-attempt=3601s pass\n"
        );
        assert!(host_drill::drill_status(root.path(), Some("nope"), drilled_at, 60).is_err());

        // The command fails on a stale world, naming it, and passes when
        // the window covers the pass. It never adds a file.
        let error = drill_status_act(root.path(), None, "7d", false).unwrap_err();
        assert!(format!("{error:#}").contains(": w"), "got {error:#}");
        drill_status_act(root.path(), Some("w"), "100000d", true).unwrap();
        assert!(drill_status_act(root.path(), None, "soon", false).is_err());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 2);
    }

    #[tokio::test]
    async fn host_drill_all_attempts_every_world_and_aggregates_failures() {
        use id_worlds::host_drill::{self, DrillOutcome};
        use id_worlds::world::{WorldLimits, WorldScopes};
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::WorldService;
        use id_worlds::world_store::open_world;

        async fn make_world(root: &std::path::Path, name: &str) {
            let dir = root.join(name);
            let (service, _) = open_world(
                &dir,
                name,
                WorldLimits::default(),
                RuntimeLimits::default(),
                |world| WorldService::new(world, None),
            )
            .await
            .unwrap();
            let (_, ann) = service
                .world()
                .issue("ann", WorldScopes::GUEST)
                .await
                .unwrap();
            service.world().chat(ann, "hello").await.unwrap();
            service.world().shutdown().await.unwrap();
        }

        // A root of only good worlds: every world is drilled, every
        // attempt is recorded, and the aggregate command succeeds. The
        // oracle is the same replay-equality check as the one-shot
        // drill: each record is a pass with an identical journal.
        let root = tempfile::TempDir::new().unwrap();
        make_world(root.path(), "a").await;
        make_world(root.path(), "z").await;
        drill_all_act(root.path(), true).await.unwrap();
        let records = host_drill::read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].world, "a");
        assert_eq!(records[1].world, "z");
        assert!(
            records
                .iter()
                .all(|record| record.outcome == DrillOutcome::Pass && record.journal_identical)
        );

        // A broken world between two good ones (sorted order a, bad,
        // z): the failure is recorded, the later world is still
        // attempted, and the aggregate command fails naming only the
        // broken world.
        let root = tempfile::TempDir::new().unwrap();
        make_world(root.path(), "a").await;
        let bad = root.path().join("bad");
        std::fs::create_dir(&bad).unwrap();
        std::fs::write(bad.join("journal.jsonl"), b"not a journal\n").unwrap();
        make_world(root.path(), "z").await;
        let error = drill_all_act(root.path(), false).await.unwrap_err();
        assert!(
            format!("{error:#}").contains("failed for: bad"),
            "got {error:#}"
        );
        let records = host_drill::read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].world, "a");
        assert_eq!(records[0].outcome, DrillOutcome::Pass);
        assert_eq!(records[1].world, "bad");
        assert_eq!(records[1].outcome, DrillOutcome::Fail);
        assert_eq!(records[2].world, "z");
        assert_eq!(records[2].outcome, DrillOutcome::Pass);
    }

    #[test]
    fn migration_line_names_the_head_and_the_target_import() {
        let body = serde_json::json!({
            "world": "w",
            "journal_entries": 4,
            "source": "ab",
            "file": "/t/w.idexport",
        });
        assert_eq!(
            migration_line(&body),
            "migrated-out w entries=4 source=ab /t/w.idexport\n\
             on the target: id host import <root> /t/w.idexport --source ab\n"
        );
    }

    #[test]
    fn act_lines_name_the_world_its_state_and_any_replay_result() {
        let stopped = serde_json::json!({ "world": "w", "state": "asleep" });
        assert_eq!(act_line(&stopped), "w asleep\n");
        let started = serde_json::json!({
            "world": "w",
            "state": "live",
            "journal_entries": 3,
            "replayed_inputs": 2,
            "program_error": "no module",
        });
        assert_eq!(
            act_line(&started),
            "w live journal-entries=3 replayed-inputs=2 program-unavailable: no module\n"
        );
    }

    #[tokio::test]
    async fn migrate_cli_staged_and_run_round_trip_offline() {
        use id_worlds::world::{WorldLimits, WorldScopes};
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::WorldService;
        use id_worlds::world_store::open_world;

        async fn seed_world(root: &std::path::Path, name: &str) {
            let dir = root.join(name);
            let (service, _) = open_world(
                &dir,
                name,
                WorldLimits::default(),
                RuntimeLimits::default(),
                |world| WorldService::new(world, None),
            )
            .await
            .unwrap();
            let (_, ann) = service
                .world()
                .issue("ann", WorldScopes::GUEST)
                .await
                .unwrap();
            service.world().chat(ann, "hello migrate").await.unwrap();
            service.world().shutdown().await.unwrap();
        }

        let src = tempfile::TempDir::new().unwrap();
        let dst = tempfile::TempDir::new().unwrap();
        seed_world(src.path(), "alpha").await;

        // Same-root run is refused immediately before Phase 1.
        let same_err = migrate_act(HostMigrateCommand::Run {
            from_root: src.path().to_path_buf(),
            world: "alpha".to_owned(),
            to_root: src.path().to_path_buf(),
            bundle: None,
            keep_bundle: false,
            start_target: false,
            resume: false,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap_err();
        assert!(
            format!("{same_err:#}").contains("must differ"),
            "unexpected error: {same_err:#}"
        );

        // Full offline `migrate run` moves alpha to dst and archives source.
        migrate_act(HostMigrateCommand::Run {
            from_root: src.path().to_path_buf(),
            world: "alpha".to_owned(),
            to_root: dst.path().to_path_buf(),
            bundle: None,
            keep_bundle: false,
            start_target: false,
            resume: false,
            actor: "ops".to_owned(),
            json: true,
        })
        .await
        .unwrap();

        let src_file = HostFile::read_or_rebuild(src.path()).unwrap();
        let dst_file = HostFile::read_or_rebuild(dst.path()).unwrap();
        assert_eq!(src_file.worlds["alpha"].state, LifecycleState::Archived);
        assert_eq!(dst_file.worlds["alpha"].state, LifecycleState::Asleep);
        assert!(!dst_file.worlds["alpha"].pinned);
        assert_eq!(
            std::fs::read(src.path().join("alpha/journal.jsonl")).unwrap(),
            std::fs::read(dst.path().join("alpha/journal.jsonl")).unwrap()
        );

        // Staged prepare -> apply -> commit round-trip across two fresh roots.
        let src2 = tempfile::TempDir::new().unwrap();
        let dst2 = tempfile::TempDir::new().unwrap();
        let staging = tempfile::TempDir::new().unwrap();
        seed_world(src2.path(), "beta").await;
        let bundle = staging.path().join("beta.idexport");
        let receipt = staging.path().join("beta.receipt.json");

        migrate_act(HostMigrateCommand::Prepare {
            root: src2.path().to_path_buf(),
            world: "beta".to_owned(),
            file: bundle.clone(),
            receipt: Some(receipt.clone()),
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap();
        migrate_act(HostMigrateCommand::Apply {
            root: dst2.path().to_path_buf(),
            file: bundle,
            receipt: receipt.clone(),
            start: false,
            resume: false,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap();
        migrate_act(HostMigrateCommand::Commit {
            root: src2.path().to_path_buf(),
            world: "beta".to_owned(),
            receipt,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap();

        assert_eq!(
            HostFile::read_or_rebuild(src2.path()).unwrap().worlds["beta"].state,
            LifecycleState::Archived
        );
        assert_eq!(
            HostFile::read_or_rebuild(dst2.path()).unwrap().worlds["beta"].state,
            LifecycleState::Asleep
        );
    }

    #[tokio::test]
    async fn migrate_cli_resume_rejects_conflicting_bound_target_root_before_touching_target() {
        use id_worlds::world::{WorldLimits, WorldScopes};
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::WorldService;
        use id_worlds::world_store::open_world;

        let src = tempfile::TempDir::new().unwrap();
        let real_dst = tempfile::TempDir::new().unwrap();
        let wrong_dst = tempfile::TempDir::new().unwrap();
        let staging = tempfile::TempDir::new().unwrap();

        let dir = src.path().join("bound_cli");
        let (service, _) = open_world(
            &dir,
            "bound_cli",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "bound cli seed").await.unwrap();
        service.world().shutdown().await.unwrap();

        let bundle = staging.path().join("bound_cli.idexport");
        migrate_act(HostMigrateCommand::Prepare {
            root: src.path().to_path_buf(),
            world: "bound_cli".to_owned(),
            file: bundle,
            receipt: None,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap();

        // Simulate a crash after Phase 1 persisted `target_root = Some(real_dst)` while
        // still in `MigrationPhase::Prepared`.
        let mut rec = host_migration::read_migration_record(src.path(), "bound_cli")
            .unwrap()
            .unwrap();
        assert_eq!(rec.phase, MigrationPhase::Prepared);
        rec.target_root = Some(real_dst.path().to_path_buf());
        std::fs::write(
            host_migration::source_record_path(src.path(), "bound_cli"),
            serde_json::to_vec_pretty(&rec).unwrap(),
        )
        .unwrap();

        // Resuming with `--to wrong_dst` MUST fail BEFORE touching `wrong_dst`.
        let err = migrate_act(HostMigrateCommand::Run {
            from_root: src.path().to_path_buf(),
            world: "bound_cli".to_owned(),
            to_root: wrong_dst.path().to_path_buf(),
            bundle: None,
            keep_bundle: true,
            start_target: false,
            resume: true,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("already bound to target root"),
            "expected bound target root refusal, got: {msg}"
        );
        assert!(
            !wrong_dst.path().join("bound_cli").exists(),
            "wrong_dst world directory must not be created"
        );
        assert!(
            !wrong_dst.path().join(".migrations").exists(),
            "wrong_dst .migrations directory must not be created"
        );
        assert!(
            !wrong_dst.path().join("host.json").exists(),
            "wrong_dst host.json must not be created"
        );
        let rec_after_reject = host_migration::read_migration_record(src.path(), "bound_cli")
            .unwrap()
            .unwrap();
        assert_eq!(rec_after_reject.phase, MigrationPhase::Prepared);
        assert_eq!(
            rec_after_reject.target_root,
            Some(real_dst.path().to_path_buf())
        );

        // Resuming against the originally bound `real_dst` succeeds cleanly.
        migrate_act(HostMigrateCommand::Run {
            from_root: src.path().to_path_buf(),
            world: "bound_cli".to_owned(),
            to_root: real_dst.path().to_path_buf(),
            bundle: None,
            keep_bundle: false,
            start_target: false,
            resume: true,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap();
        assert_eq!(
            HostFile::read_or_rebuild(src.path()).unwrap().worlds["bound_cli"].state,
            LifecycleState::Archived
        );
        assert_eq!(
            HostFile::read_or_rebuild(real_dst.path()).unwrap().worlds["bound_cli"].state,
            LifecycleState::Asleep
        );
        assert!(!wrong_dst.path().join("bound_cli").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn migrate_cli_live_regressions_resume_guard_node_control_and_same_second_retry() {
        use std::sync::Arc;

        use id_worlds::host::{HostLifecycle, open_in_root};
        use id_worlds::host_control::{ControlRequest, bind, serve};
        use id_worlds::host_opener::HostedOpener;
        use id_worlds::node_control::NodeControl;
        use id_worlds::world::{WorldLimits, WorldScopes};
        use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::WorldService;
        use id_worlds::world_store::open_world;

        struct RootOpener(std::path::PathBuf);

        impl WorldOpener for RootOpener {
            fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
                Box::pin(async move {
                    if !self.exists(name) {
                        if !create {
                            return Ok(None);
                        }
                        std::fs::create_dir_all(self.0.join(name))?;
                    }
                    let (service, _) = open_in_root(&self.0, name).await?;
                    Ok(Some(service))
                })
            }

            fn exists(&self, name: &str) -> bool {
                self.0.join(name).join("journal.jsonl").is_file()
            }

            fn list(&self) -> Vec<String> {
                Vec::new()
            }

            fn durable(&self) -> bool {
                true
            }
        }

        async fn seed_world(root: &std::path::Path, name: &str) {
            let dir = root.join(name);
            let (service, _) = open_world(
                &dir,
                name,
                WorldLimits::default(),
                RuntimeLimits::default(),
                |world| WorldService::new(world, None),
            )
            .await
            .unwrap();
            let (_, ann) = service
                .world()
                .issue("ann", WorldScopes::GUEST)
                .await
                .unwrap();
            service.world().chat(ann, "seed").await.unwrap();
            service.world().shutdown().await.unwrap();
        }

        // 1. B4: `run --resume` MUST refuse a restarted/diverged source BEFORE touching target,
        //    and a failed `--resume` on target collision must say "source left unchanged", not "rolled back".
        let src_div = tempfile::TempDir::new().unwrap();
        let dst_div = tempfile::TempDir::new().unwrap();
        let staging = tempfile::TempDir::new().unwrap();
        seed_world(src_div.path(), "diverge_w").await;
        let bundle = staging.path().join("diverge_w.idexport");
        migrate_act(HostMigrateCommand::Prepare {
            root: src_div.path().to_path_buf(),
            world: "diverge_w".to_owned(),
            file: bundle,
            receipt: None,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap();

        // First test `--resume` failure error string on a target collision (source still Asleep).
        seed_world(dst_div.path(), "diverge_w").await;
        let resume_collide_err = migrate_act(HostMigrateCommand::Run {
            from_root: src_div.path().to_path_buf(),
            world: "diverge_w".to_owned(),
            to_root: dst_div.path().to_path_buf(),
            bundle: None,
            keep_bundle: true,
            start_target: false,
            resume: true,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap_err();
        let msg = format!("{resume_collide_err:#}");
        assert!(
            msg.contains("source left unchanged for resume/rollback"),
            "unexpected resume failure text: {msg}"
        );
        assert!(
            !msg.contains("source rolled back"),
            "resume failure must not claim source was rolled back: {msg}"
        );

        // Clear target, then restart source Live with 0 extra journal writes (M6b):
        // `run --resume` MUST refuse the unchanged Live source BEFORE touching target!
        std::fs::remove_dir_all(dst_div.path().join("diverge_w")).unwrap();
        let _ = std::fs::remove_file(dst_div.path().join("host.json"));
        let expected_rec = host_migration::read_migration_record(src_div.path(), "diverge_w")
            .unwrap()
            .unwrap();
        let mut live_src_sup = Supervisor::open(src_div.path()).await.unwrap();
        live_src_sup.start("diverge_w", "ops").await.unwrap();
        assert_eq!(
            host_migration::read_journal_head(&src_div.path().join("diverge_w")).unwrap(),
            (
                expected_rec.receipt.head_entries,
                expected_rec.receipt.journal_digest.clone()
            ),
            "restarting source Live must not add journal writes"
        );
        let live_src_listener = bind(src_div.path()).unwrap();
        let (live_stop_tx, live_stop_rx) = tokio::sync::oneshot::channel::<()>();
        let ls_path = src_div.path().to_path_buf();
        let ld_path = dst_div.path().to_path_buf();
        let client_live_resume = async move {
            let live_err = migrate_act(HostMigrateCommand::Run {
                from_root: ls_path,
                world: "diverge_w".to_owned(),
                to_root: ld_path,
                bundle: None,
                keep_bundle: true,
                start_target: false,
                resume: true,
                actor: "ops".to_owned(),
                json: false,
            })
            .await
            .unwrap_err();
            assert!(
                format!("{live_err:#}").contains("is live"),
                "expected unchanged-Live source refusal, got: {live_err:#}"
            );
            let _ = live_stop_tx.send(());
        };
        let (ls_res, ()) = tokio::join!(
            serve(&mut live_src_sup, &live_src_listener, async {
                let _ = live_stop_rx.await;
            }),
            client_live_resume
        );
        ls_res.unwrap();
        drop(live_src_listener);
        let _ = std::fs::remove_file(src_div.path().join("host.sock"));
        assert!(
            !dst_div.path().join("diverge_w").exists(),
            "target must not be touched when source is Live (even with 0 extra writes)"
        );
        live_src_sup.stop("diverge_w", "ops").await.unwrap();
        live_src_sup.shutdown().await.unwrap();

        // Now append a live write on source and stop -> `--resume` must fail on journal
        // divergence BEFORE touching target (target remains completely empty!).
        let (svc, _) = open_world(
            &src_div.path().join("diverge_w"),
            "diverge_w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, bob) = svc.world().issue("bob", WorldScopes::GUEST).await.unwrap();
        svc.world().chat(bob, "diverged live write").await.unwrap();
        svc.world().shutdown().await.unwrap();

        let div_err = migrate_act(HostMigrateCommand::Run {
            from_root: src_div.path().to_path_buf(),
            world: "diverge_w".to_owned(),
            to_root: dst_div.path().to_path_buf(),
            bundle: None,
            keep_bundle: true,
            start_target: false,
            resume: true,
            actor: "ops".to_owned(),
            json: false,
        })
        .await
        .unwrap_err();
        assert!(
            format!("{div_err:#}").contains("diverged"),
            "expected source divergence refusal, got: {div_err:#}"
        );
        assert!(
            !dst_div.path().join("diverge_w").exists(),
            "target must not be touched when source diverged before resume"
        );

        // 2. B2 (Chal2 Probe 7): Live source Supervisor + live target NodeControl saturated at
        //    max_open_worlds = 1 -> `migrate run --start-target` fails, rolls source back Live,
        //    and leaves ZERO debris on target (no record, no dir, no inbound.json).
        let src_node = tempfile::TempDir::new().unwrap();
        let dst_node = tempfile::TempDir::new().unwrap();
        seed_world(src_node.path(), "victim").await;
        seed_world(dst_node.path(), "blocker").await;

        let mut src_sup = Supervisor::open(src_node.path()).await.unwrap();
        src_sup.set_signing_key(ed25519_dalek::SigningKey::from_bytes(&[121; 32]));
        src_sup.start("victim", "ops").await.unwrap();
        let src_listener = bind(src_node.path()).unwrap();

        let dst_host = Arc::new(HostLifecycle::open(dst_node.path()).unwrap());
        dst_host.set_pinned("blocker", true).unwrap();
        let dst_opener = Arc::new(HostedOpener::new(
            RootOpener(dst_node.path().to_path_buf()),
            Arc::clone(&dst_host),
        ));
        let dst_hub = WorldHub::new(
            dst_opener,
            None,
            "blocker",
            HubLimits {
                max_open_worlds: 1,
                ..HubLimits::default()
            },
        );
        let dst_control = NodeControl::new(
            dst_hub.clone(),
            Arc::clone(&dst_host),
            Some(ed25519_dalek::SigningKey::from_bytes(&[122; 32])),
        );
        assert!(
            dst_control
                .handle(ControlRequest::Start {
                    world: "blocker".to_owned(),
                    actor: "ops".to_owned(),
                })
                .await
                .ok
        );
        let dst_listener = bind(dst_node.path()).unwrap();

        let (src_stop_tx, src_stop_rx) = tokio::sync::oneshot::channel::<()>();
        let (dst_stop_tx, dst_stop_rx) = tokio::sync::oneshot::channel::<()>();
        let s_path = src_node.path().to_path_buf();
        let d_path = dst_node.path().to_path_buf();
        let client_p7 = async move {
            let err = migrate_act(HostMigrateCommand::Run {
                from_root: s_path,
                world: "victim".to_owned(),
                to_root: d_path,
                bundle: None,
                keep_bundle: false,
                start_target: true,
                resume: false,
                actor: "ops".to_owned(),
                json: false,
            })
            .await
            .unwrap_err();
            assert!(
                format!("{err:#}").contains("source rolled back"),
                "unexpected error: {err:#}"
            );
            let _ = src_stop_tx.send(());
            let _ = dst_stop_tx.send(());
        };
        let (r1, r2, ()) = tokio::join!(
            serve(&mut src_sup, &src_listener, async {
                let _ = src_stop_rx.await;
            }),
            dst_control.serve(&dst_listener, async {
                let _ = dst_stop_rx.await;
            }),
            client_p7
        );
        r1.unwrap();
        r2.unwrap();
        assert_eq!(src_sup.file().worlds["victim"].state, LifecycleState::Live);
        assert!(!dst_node.path().join("victim").exists());
        assert!(!dst_host.snapshot().worlds.contains_key("victim"));
        assert!(
            host_migration::read_inbound_marker(dst_node.path(), "victim")
                .unwrap()
                .is_none()
        );
        let _ = dst_hub.close("blocker").await;
        src_sup.shutdown().await.unwrap();

        // 3. M5 (Chal2 Probe 8): Two back-to-back live `migrate run` calls with `bundle: None`
        //    within the same second (first rolls back on collision, target cleared, immediate retry succeeds).
        let retry_src = tempfile::TempDir::new().unwrap();
        let retry_dst = tempfile::TempDir::new().unwrap();
        seed_world(retry_src.path(), "retry_w").await;
        seed_world(retry_dst.path(), "retry_w").await;

        let mut r_src = Supervisor::open(retry_src.path()).await.unwrap();
        r_src.set_signing_key(ed25519_dalek::SigningKey::from_bytes(&[123; 32]));
        r_src.start("retry_w", "ops").await.unwrap();
        let r_src_listener = bind(retry_src.path()).unwrap();

        let (stop1_tx, stop1_rx) = tokio::sync::oneshot::channel::<()>();
        let rs_path = retry_src.path().to_path_buf();
        let rd_path = retry_dst.path().to_path_buf();
        let client_p8 = async move {
            // Attempt 1 collides on target and rolls source back to Live.
            assert!(
                migrate_act(HostMigrateCommand::Run {
                    from_root: rs_path.clone(),
                    world: "retry_w".to_owned(),
                    to_root: rd_path.clone(),
                    bundle: None,
                    keep_bundle: false,
                    start_target: false,
                    resume: false,
                    actor: "ops".to_owned(),
                    json: false,
                })
                .await
                .is_err()
            );
            // Clear target and retry immediately within the exact same second with bundle: None.
            std::fs::remove_dir_all(rd_path.join("retry_w")).unwrap();
            let _ = std::fs::remove_file(rd_path.join("host.json"));
            migrate_act(HostMigrateCommand::Run {
                from_root: rs_path,
                world: "retry_w".to_owned(),
                to_root: rd_path,
                bundle: None,
                keep_bundle: false,
                start_target: false,
                resume: false,
                actor: "ops".to_owned(),
                json: false,
            })
            .await
            .unwrap();
            let _ = stop1_tx.send(());
        };
        let (rs_res, ()) = tokio::join!(
            serve(&mut r_src, &r_src_listener, async {
                let _ = stop1_rx.await;
            }),
            client_p8
        );
        rs_res.unwrap();
        assert_eq!(
            r_src.file().worlds["retry_w"].state,
            LifecycleState::Archived
        );
        assert_eq!(
            HostFile::read_or_rebuild(retry_dst.path()).unwrap().worlds["retry_w"].state,
            LifecycleState::Asleep
        );
        r_src.shutdown().await.unwrap();

        // 4. N1: `HostMigrateCommand::Run` MUST persist `TargetCommitted` + `target_root`
        //    immediately after Phase 2 succeeds and BEFORE Phase 3 `commit`, so a Phase 3
        //    failure blocks manual `rollback` (preventing split-brain) while `--resume` finishes.
        {
            use id_worlds::host_control::ControlResponse;
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

            let n1_src = tempfile::TempDir::new().unwrap();
            let n1_dst = tempfile::TempDir::new().unwrap();
            seed_world(n1_src.path(), "n1_w").await;

            let mut n1_sup = Supervisor::open(n1_src.path()).await.unwrap();
            n1_sup.set_signing_key(ed25519_dalek::SigningKey::from_bytes(&[124; 32]));
            n1_sup.start("n1_w", "ops").await.unwrap();
            let n1_listener = bind(n1_src.path()).unwrap();

            let n1_src_path = n1_src.path().to_path_buf();
            let n1_dst_path = n1_dst.path().to_path_buf();
            let phase3_outage_server = async move {
                // Request 1: real MigratePrepare on source supervisor.
                let (stream1, _) = n1_listener.accept().await.unwrap();
                let (read1, mut write1) = stream1.into_split();
                let mut line1 = String::new();
                BufReader::new(read1).read_line(&mut line1).await.unwrap();
                let req1: ControlRequest = serde_json::from_str(&line1).unwrap();
                let resp1 = match req1 {
                    ControlRequest::MigratePrepare { world, path, actor } => {
                        let receipt = host_migration::prepare_source(
                            &mut n1_sup,
                            &world,
                            path.as_deref(),
                            &actor,
                        )
                        .await
                        .unwrap();
                        ControlResponse {
                            ok: true,
                            error: None,
                            body: Some(serde_json::to_value(receipt).unwrap()),
                        }
                    }
                    other => panic!("expected MigratePrepare first, got {other:?}"),
                };
                let mut out1 = serde_json::to_string(&resp1).unwrap();
                out1.push('\n');
                write1.write_all(out1.as_bytes()).await.unwrap();
                write1.shutdown().await.unwrap();

                // Request 2: simulate Phase 3 outage on MigrateCommit.
                let (stream2, _) = n1_listener.accept().await.unwrap();
                let (read2, mut write2) = stream2.into_split();
                let mut line2 = String::new();
                BufReader::new(read2).read_line(&mut line2).await.unwrap();
                let req2: ControlRequest = serde_json::from_str(&line2).unwrap();
                assert!(
                    matches!(req2, ControlRequest::MigrateCommit { .. }),
                    "expected MigrateCommit second, got {req2:?}"
                );
                let resp2 = ControlResponse {
                    ok: false,
                    error: Some("simulated Phase 3 outage".to_owned()),
                    body: None,
                };
                let mut out2 = serde_json::to_string(&resp2).unwrap();
                out2.push('\n');
                write2.write_all(out2.as_bytes()).await.unwrap();
                write2.shutdown().await.unwrap();
                drop(n1_listener);
                let _ = std::fs::remove_file(n1_sup.root().join("host.sock"));
                n1_sup.shutdown().await.unwrap();
            };

            let phase3_outage_client = async move {
                let err = migrate_act(HostMigrateCommand::Run {
                    from_root: n1_src_path,
                    world: "n1_w".to_owned(),
                    to_root: n1_dst_path,
                    bundle: None,
                    keep_bundle: true,
                    start_target: false,
                    resume: false,
                    actor: "ops".to_owned(),
                    json: false,
                })
                .await
                .unwrap_err();
                assert!(
                    format!("{err:#}").contains("simulated Phase 3 outage"),
                    "unexpected Phase 3 error: {err:#}"
                );
            };
            tokio::join!(phase3_outage_server, phase3_outage_client);

            let rec = host_migration::read_migration_record(n1_src.path(), "n1_w")
                .unwrap()
                .unwrap();
            assert_eq!(rec.phase, MigrationPhase::TargetCommitted);
            assert_eq!(rec.target_root, Some(n1_dst.path().to_path_buf()));

            // Manual rollback MUST be refused now that target has committed.
            let n1_receipt_path = n1_src.path().join("n1_w.receipt.json");
            host_migration::write_receipt_file(&n1_receipt_path, &rec.receipt).unwrap();
            let rb_err = migrate_act(HostMigrateCommand::Rollback {
                root: n1_src.path().to_path_buf(),
                world: "n1_w".to_owned(),
                receipt: n1_receipt_path,
                actor: "ops".to_owned(),
                json: false,
            })
            .await
            .unwrap_err();
            assert!(
                format!("{rb_err:#}").contains("already committed"),
                "expected AlreadyCommitted refusal on rollback after Phase 2, got: {rb_err:#}"
            );
            assert_eq!(
                HostFile::read_or_rebuild(n1_src.path()).unwrap().worlds["n1_w"].state,
                LifecycleState::Asleep
            );

            // Resuming completes Phase 3 cleanly and archives source.
            migrate_act(HostMigrateCommand::Run {
                from_root: n1_src.path().to_path_buf(),
                world: "n1_w".to_owned(),
                to_root: n1_dst.path().to_path_buf(),
                bundle: None,
                keep_bundle: false,
                start_target: false,
                resume: true,
                actor: "ops".to_owned(),
                json: false,
            })
            .await
            .unwrap();
            assert_eq!(
                HostFile::read_or_rebuild(n1_src.path()).unwrap().worlds["n1_w"].state,
                LifecycleState::Archived
            );
            assert_eq!(
                HostFile::read_or_rebuild(n1_dst.path()).unwrap().worlds["n1_w"].state,
                LifecycleState::Asleep
            );
        }
    }

    #[tokio::test]
    async fn replica_cli_offline_place_status_lag_refresh_list_remove_and_tamper() {
        use ed25519_dalek::SigningKey;
        use id_worlds::world::{ReplicaLagState, WorldLimits, WorldScopes};
        use id_worlds::world_export::export_world_to_file;
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::{WorldService, encode_hex};
        use id_worlds::world_store::open_world;

        let writer_root = tempfile::TempDir::new().unwrap();
        let replica_root = tempfile::TempDir::new().unwrap();
        let exports_dir = tempfile::TempDir::new().unwrap();

        let key = SigningKey::from_bytes(&[0x42; 32]);
        let source_hex = encode_hex(key.verifying_key().as_bytes());

        // Seed writer world "alpha" with 1 chat message and export snapshot 1.
        let alpha_dir = writer_root.path().join("alpha");
        let (service, _) = open_world(
            &alpha_dir,
            "alpha",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann.clone(), "msg-1").await.unwrap();
        let export_v1 = exports_dir.path().join("alpha-v1.idexport");
        let manifest_v1 = export_world_to_file(&service, &key, &export_v1)
            .await
            .unwrap();

        // Advance writer with 2 more chat messages and export snapshot 2.
        service.world().chat(ann.clone(), "msg-2").await.unwrap();
        service.world().chat(ann, "msg-3").await.unwrap();
        let export_v2 = exports_dir.path().join("alpha-v2.idexport");
        let manifest_v2 = export_world_to_file(&service, &key, &export_v2)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();
        assert!(manifest_v2.entries > manifest_v1.entries);

        // Seed second world "beta" for sorted list check.
        let beta_dir = writer_root.path().join("beta");
        let (beta_svc, _) = open_world(
            &beta_dir,
            "beta",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let export_beta = exports_dir.path().join("beta.idexport");
        export_world_to_file(&beta_svc, &key, &export_beta)
            .await
            .unwrap();
        beta_svc.world().shutdown().await.unwrap();

        // Empty list output.
        let empty = replica_list_live_or_offline(replica_root.path())
            .await
            .unwrap();
        assert_eq!(empty.len(), 0);
        assert_eq!(replica_list_lines(&empty), "no hosted replicas\n");

        // Place v1 under custom alias "alpha-ro".
        let placed = replica_place_live_or_offline(
            replica_root.path(),
            Some("alpha-ro"),
            &export_v1,
            &source_hex,
            false,
        )
        .await
        .unwrap();
        assert_eq!(placed.name, "alpha-ro");
        assert_eq!(placed.world_id(), "alpha");
        assert_eq!(placed.generation, 1);
        assert_eq!(placed.cursor().entries, manifest_v1.entries);
        assert_eq!(placed.cursor().sequence, 1);
        let placed_json = serde_json::to_value(&placed).unwrap();
        assert_eq!(placed_json["is_replica"], true);
        assert_eq!(placed_json["promotion_policy"], "never_promote");
        assert_eq!(placed_json["source_key_hex"], source_hex);

        // Duplicate place without --refresh refuses cleanly.
        let dup_err = replica_place_live_or_offline(
            replica_root.path(),
            Some("alpha-ro"),
            &export_v1,
            &source_hex,
            false,
        )
        .await
        .unwrap_err();
        assert!(
            format!("{dup_err:#}").contains("already exists"),
            "unexpected duplicate error: {dup_err:#}"
        );

        // Status with --writer-root reports Behind with exact lag.
        let behind = replica_status_live_or_offline(
            replica_root.path(),
            "alpha-ro",
            Some(writer_root.path()),
            None,
            None,
        )
        .await
        .unwrap();
        let behind_lag = behind.lag.as_ref().unwrap();
        assert_eq!(behind_lag.state, ReplicaLagState::Behind);
        assert_eq!(
            behind_lag.lag_entries,
            manifest_v2.entries - manifest_v1.entries
        );
        assert_eq!(behind_lag.behind_sequence, Some(2));
        let text = replica_status_line(&behind);
        assert!(text.contains("is_replica=true"), "{text}");
        assert!(text.contains("policy=never_promote"), "{text}");
        assert!(text.contains("lag_state=behind"), "{text}");

        // Status with explicit --writer-entries 0 reports AheadOrDiverged (zero underflow).
        let ahead =
            replica_status_live_or_offline(replica_root.path(), "alpha-ro", None, Some(0), Some(0))
                .await
                .unwrap();
        assert_eq!(
            ahead.lag.as_ref().unwrap().state,
            ReplicaLagState::AheadOrDiverged
        );

        // Tampered export refresh fails and preserves v1 intact.
        let tampered_path = exports_dir.path().join("alpha-tampered.idexport");
        let mut tampered_bytes = std::fs::read(&export_v2).unwrap();
        let mid = tampered_bytes.len() / 2;
        tampered_bytes[mid] ^= 0xff;
        std::fs::write(&tampered_path, &tampered_bytes).unwrap();
        assert!(
            replica_place_live_or_offline(
                replica_root.path(),
                Some("alpha-ro"),
                &tampered_path,
                &source_hex,
                true,
            )
            .await
            .is_err()
        );
        let still_v1 =
            replica_status_live_or_offline(replica_root.path(), "alpha-ro", None, None, None)
                .await
                .unwrap();
        assert_eq!(still_v1.cursor(), placed.cursor());
        assert_eq!(still_v1.generation, 1);

        // Valid v2 refresh advances generation 1 -> 2 and catches up to writer_root.
        let refreshed = replica_place_live_or_offline(
            replica_root.path(),
            Some("alpha-ro"),
            &export_v2,
            &source_hex,
            true,
        )
        .await
        .unwrap();
        assert_eq!(refreshed.generation, 2);
        assert_eq!(refreshed.cursor().entries, manifest_v2.entries);
        assert_eq!(refreshed.cursor().sequence, 3);
        let caught_up = replica_status_live_or_offline(
            replica_root.path(),
            "alpha-ro",
            Some(writer_root.path()),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            caught_up.lag.as_ref().unwrap().state,
            ReplicaLagState::CaughtUp
        );
        assert_eq!(caught_up.lag.as_ref().unwrap().lag_entries, 0);
        assert_eq!(caught_up.lag.as_ref().unwrap().behind_sequence, Some(0));

        // Place beta via cmd_host(HostCommand::Replica(...)) and verify sorted list.
        cmd_host(HostCommand::Replica(HostReplicaCommand::Place {
            root: replica_root.path().to_path_buf(),
            file: export_beta,
            source: source_hex.clone(),
            name: None,
            refresh: false,
            json: true,
        }))
        .await
        .unwrap();
        let list = replica_list_live_or_offline(replica_root.path())
            .await
            .unwrap();
        let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["alpha-ro", "beta"]);

        // Remove alpha-ro; removing missing replica returns error.
        let removed = replica_remove_live_or_offline(replica_root.path(), "alpha-ro")
            .await
            .unwrap();
        assert!(removed.removed);
        assert_eq!(removed.world_id, "alpha");
        assert!(replica_remove_line(&removed).contains("removed replica alpha-ro"));
        assert!(
            replica_remove_live_or_offline(replica_root.path(), "alpha-ro")
                .await
                .is_err()
        );

        // Full cmd_host(HostCommand::Replica(...)) / replica_act round-trip covering
        // duplicate Place { refresh: false } refusal, Place { refresh: true } advance,
        // Status, List, Remove, and duplicate Remove refusal.
        let act_root = tempfile::TempDir::new().unwrap();
        cmd_host(HostCommand::Replica(HostReplicaCommand::Place {
            root: act_root.path().to_path_buf(),
            file: export_v1.clone(),
            source: source_hex.clone(),
            name: Some("act-ro".to_owned()),
            refresh: false,
            json: true,
        }))
        .await
        .unwrap();
        assert!(
            cmd_host(HostCommand::Replica(HostReplicaCommand::Place {
                root: act_root.path().to_path_buf(),
                file: export_v1,
                source: source_hex.clone(),
                name: Some("act-ro".to_owned()),
                refresh: false,
                json: true,
            }))
            .await
            .is_err(),
            "duplicate replica_act Place with refresh=false must fail"
        );
        cmd_host(HostCommand::Replica(HostReplicaCommand::Place {
            root: act_root.path().to_path_buf(),
            file: export_v2,
            source: source_hex,
            name: Some("act-ro".to_owned()),
            refresh: true,
            json: false,
        }))
        .await
        .unwrap();
        let act_status = HostReplicaRegistry::open(act_root.path())
            .unwrap()
            .status("act-ro")
            .unwrap();
        assert_eq!(act_status.generation, 2);
        assert_eq!(act_status.cursor().entries, manifest_v2.entries);
        assert_eq!(act_status.cursor().sequence, 3);
        cmd_host(HostCommand::Replica(HostReplicaCommand::Status {
            root: act_root.path().to_path_buf(),
            name: "act-ro".to_owned(),
            writer_root: Some(writer_root.path().to_path_buf()),
            writer_entries: None,
            writer_sequence: None,
            json: true,
        }))
        .await
        .unwrap();
        cmd_host(HostCommand::Replica(HostReplicaCommand::List {
            root: act_root.path().to_path_buf(),
            json: false,
        }))
        .await
        .unwrap();
        cmd_host(HostCommand::Replica(HostReplicaCommand::Remove {
            root: act_root.path().to_path_buf(),
            name: "act-ro".to_owned(),
            json: true,
        }))
        .await
        .unwrap();
        assert!(
            cmd_host(HostCommand::Replica(HostReplicaCommand::Remove {
                root: act_root.path().to_path_buf(),
                name: "act-ro".to_owned(),
                json: false,
            }))
            .await
            .is_err(),
            "second replica_act Remove must fail"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn replica_cli_live_socket_supervisor_and_node_control() {
        use std::sync::Arc;

        use ed25519_dalek::SigningKey;
        use id_worlds::host::{HostLifecycle, open_in_root};
        use id_worlds::host_control::{bind, serve};
        use id_worlds::host_opener::HostedOpener;
        use id_worlds::node_control::NodeControl;
        use id_worlds::world::{ReplicaLagState, WorldLimits, WorldScopes};
        use id_worlds::world_export::export_world_to_file;
        use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
        use id_worlds::world_limits::RuntimeLimits;
        use id_worlds::world_session::{WorldService, encode_hex};
        use id_worlds::world_store::open_world;

        struct SimpleOpener(std::path::PathBuf);
        impl WorldOpener for SimpleOpener {
            fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
                Box::pin(async move {
                    if !self.exists(name) {
                        if !create {
                            return Ok(None);
                        }
                        std::fs::create_dir_all(self.0.join(name))?;
                    }
                    let (service, _) = open_in_root(&self.0, name).await?;
                    Ok(Some(service))
                })
            }
            fn exists(&self, name: &str) -> bool {
                self.0.join(name).join("journal.jsonl").is_file()
            }
            fn list(&self) -> Vec<String> {
                Vec::new()
            }
            fn durable(&self) -> bool {
                true
            }
        }

        let writer_root = tempfile::TempDir::new().unwrap();
        let exports_dir = tempfile::TempDir::new().unwrap();
        let key = SigningKey::from_bytes(&[0x55; 32]);
        let source_hex = encode_hex(key.verifying_key().as_bytes());

        let (service, _) = open_world(
            &writer_root.path().join("gamma"),
            "gamma",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, bob) = service
            .world()
            .issue("bob", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(bob, "live-hello").await.unwrap();
        let export_path = exports_dir.path().join("gamma.idexport");
        let manifest = export_world_to_file(&service, &key, &export_path)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();

        // 1. Live Supervisor over host.sock
        let sup_root = tempfile::TempDir::new().unwrap();
        let mut supervisor = Supervisor::open(sup_root.path()).await.unwrap();
        let listener = bind(sup_root.path()).unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let server = async {
            serve(&mut supervisor, &listener, async {
                let _ = rx.await;
            })
            .await
            .unwrap();
        };
        let client = async {
            let placed = replica_place_live_or_offline(
                sup_root.path(),
                Some("gamma-sup"),
                &export_path,
                &source_hex,
                false,
            )
            .await
            .unwrap();
            assert_eq!(placed.name, "gamma-sup");
            assert_eq!(placed.cursor().entries, manifest.entries);

            let status = replica_status_live_or_offline(
                sup_root.path(),
                "gamma-sup",
                None,
                Some(manifest.entries + 2),
                Some(2),
            )
            .await
            .unwrap();
            assert_eq!(status.lag.as_ref().unwrap().state, ReplicaLagState::Behind);
            assert_eq!(status.lag.as_ref().unwrap().lag_entries, 2);

            let list = replica_list_live_or_offline(sup_root.path()).await.unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].name, "gamma-sup");

            let removed = replica_remove_live_or_offline(sup_root.path(), "gamma-sup")
                .await
                .unwrap();
            assert!(removed.removed);
            let _ = tx.send(());
        };
        tokio::join!(server, client);
        supervisor.shutdown().await.unwrap();

        // 2. Live NodeControl over host.sock (including same-root writer collision refusal)
        let nc_root = tempfile::TempDir::new().unwrap();
        let (local_svc, _) = open_world(
            &nc_root.path().join("local_w"),
            "local_w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        local_svc.world().shutdown().await.unwrap();
        let host = Arc::new(HostLifecycle::open(nc_root.path()).unwrap());
        let opener = Arc::new(HostedOpener::new(
            SimpleOpener(nc_root.path().to_path_buf()),
            Arc::clone(&host),
        ));
        let hub = WorldHub::new(opener, None, "local_w", HubLimits::default());
        let control = NodeControl::new(hub, Arc::clone(&host), None);
        let listener = bind(nc_root.path()).unwrap();
        let (tx2, rx2) = tokio::sync::oneshot::channel::<()>();
        let nc_server = async {
            control
                .serve(&listener, async {
                    let _ = rx2.await;
                })
                .await
                .unwrap();
        };
        let nc_client = async {
            // Attempting to place replica with name colliding with writable "local_w" MUST fail.
            let col_err = replica_place_live_or_offline(
                nc_root.path(),
                Some("local_w"),
                &export_path,
                &source_hex,
                false,
            )
            .await
            .unwrap_err();
            assert!(
                format!("{col_err:#}").contains("writable world collision"),
                "expected collision error, got: {col_err:#}"
            );

            // Distinct world "gamma" succeeds via NodeControl.
            let placed = replica_place_live_or_offline(
                nc_root.path(),
                None,
                &export_path,
                &source_hex,
                false,
            )
            .await
            .unwrap();
            assert_eq!(placed.name, "gamma");
            let list = replica_list_live_or_offline(nc_root.path()).await.unwrap();
            assert_eq!(list.len(), 1);
            let _ = replica_remove_live_or_offline(nc_root.path(), "gamma")
                .await
                .unwrap();
            let _ = tx2.send(());
        };
        tokio::join!(nc_server, nc_client);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn replica_cli_helpers_dispatch_over_host_sock_not_offline_fallback() {
        use std::sync::{Arc, Mutex};

        use id_worlds::host_control::{ControlResponse, bind};
        use id_worlds::host_replica::{HostedReplicaStatus, REPLICA_DIR_NAME, RemovedReplica};
        use id_worlds::world::{ReplicaCursor, ReplicaStatus};
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let root = tempfile::TempDir::new().unwrap();
        let dummy_export = root.path().join("dummy.idexport");
        std::fs::write(&dummy_export, b"not-a-real-export").unwrap();
        let source_hex = "ab".repeat(32);
        let cursor = ReplicaCursor {
            entries: 9,
            sequence: 4,
            header_version: 19,
        };
        let sock_status = HostedReplicaStatus {
            name: "sock-ro".to_owned(),
            generation: 77,
            status: ReplicaStatus::new("sock_world", cursor)
                .with_source_key_hex(&source_hex)
                .with_journal_digest("cd".repeat(32)),
            lag: None,
        };
        let sock_removed = RemovedReplica {
            name: "sock-ro".to_owned(),
            world_id: "sock_world".to_owned(),
            cursor,
            removed: true,
        };

        let listener = bind(root.path()).unwrap();
        let seen_ops: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_ops_srv = Arc::clone(&seen_ops);
        let status_srv = sock_status.clone();
        let removed_srv = sock_removed.clone();

        let server = async move {
            for _ in 0..4 {
                let (stream, _) = listener.accept().await.unwrap();
                let (read_half, mut write_half) = stream.into_split();
                let mut reader = BufReader::new(read_half);
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                let op = req["op"].as_str().unwrap().to_owned();
                seen_ops_srv.lock().unwrap().push(op.clone());

                let body = match op.as_str() {
                    "replica_place" | "replica_status" => {
                        serde_json::to_value(&status_srv).unwrap()
                    }
                    "replica_list" => serde_json::to_value(vec![status_srv.clone()]).unwrap(),
                    "replica_remove" => serde_json::to_value(&removed_srv).unwrap(),
                    other => panic!("unexpected control op: {other}"),
                };
                let resp = ControlResponse {
                    ok: true,
                    error: None,
                    body: Some(body),
                };
                let mut encoded = serde_json::to_string(&resp).unwrap();
                encoded.push('\n');
                write_half.write_all(encoded.as_bytes()).await.unwrap();
                write_half.shutdown().await.unwrap();
            }
        };

        let client = async {
            let placed = replica_place_live_or_offline(
                root.path(),
                Some("sock-ro"),
                &dummy_export,
                &source_hex,
                false,
            )
            .await
            .unwrap();
            assert_eq!(placed.generation, 77);
            assert_eq!(placed.name, "sock-ro");

            let status =
                replica_status_live_or_offline(root.path(), "sock-ro", None, Some(10), Some(4))
                    .await
                    .unwrap();
            assert_eq!(status.generation, 77);

            let list = replica_list_live_or_offline(root.path()).await.unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].generation, 77);

            let removed = replica_remove_live_or_offline(root.path(), "sock-ro")
                .await
                .unwrap();
            assert!(removed.removed);
            assert_eq!(removed.name, "sock-ro");
        };

        tokio::join!(server, client);
        assert_eq!(
            *seen_ops.lock().unwrap(),
            vec![
                "replica_place",
                "replica_status",
                "replica_list",
                "replica_remove"
            ]
        );
        // Proves none of the 4 calls fell back to offline disk mutation.
        assert!(!root.path().join(REPLICA_DIR_NAME).exists());
    }
}
