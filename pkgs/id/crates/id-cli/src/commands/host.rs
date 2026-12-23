//! `id host`: host mode over a data root of world directories (#10693).

use std::fmt::Write as _;

use anyhow::{Context, Result};
use id_worlds::host::{
    ArchiveProposal, Census, HostFile, Supervisor, WakeMode, WorldInspection, archive_proposals,
    census_of, inspect_world, settings_body, snapshot_settings_body,
};
use id_worlds::host_snapshots::{SnapshotPolicy, parse_duration_secs};

use crate::cli::HostCommand;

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
}
