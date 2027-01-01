//! Client-held local coordination replica (#8583): the seam that
//! lets the queue client hold the durable [`SqliteReplica`] the
//! routing contract (#8581) routes database-down verbs to.
//!
//! What exists here: where the replica file lives, how the client
//! opens it, and how the broker's coordination view (the rich
//! `/list` rows for queued and parked tasks) becomes the replica's
//! task snapshot — the population half of the interface, without
//! which `pick` has nothing to discover. Since #16874 this module
//! also carries the serving half: the store-down verb routing
//! that serves claim / heartbeat / checkpoint through the replica
//! when the broker call fails, and the broker adapter
//! reconciliation runs through on recovery. The design decisions
//! (which claim shapes the replica serves, the population
//! cadence, the adapter's reconciliation semantics) are recorded
//! on #16874 per FDR-0013. Only an output a verb actually served
//! through the replica reports the replica leg up — a route no
//! verb took is never reported (see `mode_report`'s leg-honesty
//! rules).
//!
//! Everything here is best-effort by design: the replica is a
//! resilience aid, never a new failure mode for verbs that work
//! today. A disabled replica, an unresolvable home, or a store
//! that will not open all degrade to "no replica held" — callers
//! get `None` / `false`, never an error.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::commands_lifecycle::NO_CLAIM_EXIT;
use super::mode_report::{attach_mode_line, legs_store_down_replica};
use super::support::parse_ts;
use super::{call_result, list_rows, now_micros};
use crate::work::routing::{
    CoordinationReplica, DEFAULT_REPLICA_MAX_AGE_SECONDS, DoubleClaim, ReconcileReport,
    ReplicaClaim, ReplicaError, ReplicaTask,
};
use crate::work::sqlite_replica::SqliteReplica;

/// Environment override for the replica file location; a non-empty
/// value wins over the default path. `FLEET_QUEUE_REPLICA=off`
/// disables the replica entirely (the client holds none).
pub(super) const REPLICA_PATH_ENV: &str = "FLEET_QUEUE_REPLICA_PATH";
pub(super) const REPLICA_ENV: &str = "FLEET_QUEUE_REPLICA";
/// Maximum permitted age, in seconds, for the replica snapshot to propose a
/// local claim. Invalid values fail closed with `status=stale`.
pub(super) const REPLICA_MAX_AGE_ENV: &str = "FLEET_QUEUE_REPLICA_MAX_AGE_SECONDS";

/// The default replica location under the resolved home: the
/// fleet state directory, beside the other per-seat state files.
/// Coordination only, per slice 1's classification — deleting the
/// file loses nothing the cloud does not re-derive (#8583).
fn default_replica_path(home: &str) -> PathBuf {
    PathBuf::from(home).join(".local/state/fleet/coordination-replica.sqlite3")
}

/// True when the operator has disabled the replica outright.
fn replica_disabled(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("off" | "0" | "false" | "no")
    )
}

fn replica_max_age_from(value: Option<&str>) -> Result<u64, String> {
    let Some(raw) = value else {
        return Ok(DEFAULT_REPLICA_MAX_AGE_SECONDS);
    };
    raw.parse::<u64>().map_err(|_| {
        format!("{REPLICA_MAX_AGE_ENV} must be a non-negative integer number of seconds")
    })
}

/// Resolve the replica path from its inputs (kept pure so the
/// resolution rules are testable without touching the process
/// environment): an explicit path wins, `off` disables, otherwise
/// the default under home; no home and no explicit path means the
/// client holds no replica.
fn replica_path_from(
    explicit: Option<&str>,
    disabled_value: Option<&str>,
    home: Option<&str>,
) -> Option<PathBuf> {
    if replica_disabled(disabled_value) {
        return None;
    }
    if let Some(path) = explicit.filter(|p| !p.trim().is_empty()) {
        return Some(PathBuf::from(path));
    }
    home.filter(|h| !h.is_empty()).map(default_replica_path)
}

/// The replica path for this process, from the environment.
pub(super) fn replica_path() -> Option<PathBuf> {
    replica_path_from(
        std::env::var(REPLICA_PATH_ENV).ok().as_deref(),
        std::env::var(REPLICA_ENV).ok().as_deref(),
        crate::home::from_env().ok().as_deref(),
    )
}

/// Open the client replica at `path`, creating its parent
/// directory. `None` on any failure — see the module docs.
fn open_replica_at(path: &std::path::Path, now_unix: i64) -> Option<SqliteReplica> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    SqliteReplica::open(path, now_unix).ok()
}

/// Open the client's replica (at the resolved path) with its
/// clock at `now_unix`. `None` when the replica is disabled, has
/// no resolvable path, or will not open.
pub(super) fn open_client_replica(now_unix: i64) -> Option<SqliteReplica> {
    open_replica_at(&replica_path()?, now_unix)
}

/// Epoch seconds from a broker timestamp value (ISO 8601, parsed
/// by the client's shared `parse_ts`, which yields microseconds).
fn row_unix_seconds(row: &Value, key: &str) -> Option<i64> {
    parse_ts(row.get(key)?).map(|micros| micros.div_euclid(1_000_000))
}

/// One broker rich row as a snapshot task, or `None` when the row
/// cannot honestly enter the snapshot: no numeric id, a status
/// that is neither queued nor parked (the snapshot is discovery
/// for claimable work only), or a `created_at` / `not_before`
/// that does not parse — an unorderable or mis-gated task must
/// not become discoverable on a guess.
pub(super) fn replica_task_from_row(row: &Value) -> Option<ReplicaTask> {
    let task_id = row.get("id")?.as_i64()?;
    if let Some(status) = row.get("status").and_then(Value::as_str) {
        if status != "queued" && status != "parked" {
            return None;
        }
    }
    let created_unix = row_unix_seconds(row, "created_at")?;
    let not_before_unix = match row.get("not_before") {
        None | Some(Value::Null) => None,
        Some(_) => Some(row_unix_seconds(row, "not_before")?),
    };
    Some(ReplicaTask {
        task_id,
        priority: row.get("priority").and_then(Value::as_i64),
        created_unix,
        not_before_unix,
    })
}

/// The snapshot a set of broker rows describes: every row that
/// honestly maps, in row order (discovery order is the replica's
/// own pick order, not the input's).
pub(super) fn snapshot_from_rows(rows: &[Value]) -> Vec<ReplicaTask> {
    rows.iter().filter_map(replica_task_from_row).collect()
}

/// Replace the client replica's snapshot with the broker's
/// current coordination view. Returns whether the refresh
/// landed; `false` (no replica held, or the store refused) is a
/// degraded aid, never a verb failure.
pub(super) fn refresh_client_snapshot(rows: &[Value], now_unix: i64) -> bool {
    let Some(mut replica) = open_client_replica(now_unix) else {
        return false;
    };
    replica.refresh_snapshot(&snapshot_from_rows(rows)).is_ok()
}

// ---------------------------------------------------------------------------
// Verb routing (#16874): when the broker call for claim,
// heartbeat, or checkpoint fails — the database leg is down —
// the verb gets its chance to serve through the local replica
// before the #6741 fallback switch. A serve returns the output
// to print and the exit code to return; `None` means the replica
// route was not taken (no replica held, the store refused, or
// the request shape is not replica-servable) and the caller
// proceeds to the fallback switch exactly as before.
// ---------------------------------------------------------------------------

/// The exit code a replica-served heartbeat / checkpoint reports
/// when the caller does not hold the task's local lease — the
/// same 5 `require_row` dies with when the broker has no
/// matching claimed row for the caller.
const NOT_HELD_EXIT: i32 = 5;

fn now_unix() -> i64 {
    now_micros().div_euclid(1_000_000)
}

fn body_str(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// The printed shape of a replica-served claim: the fields of
/// the broker's claimed row the replica can honestly fill (it
/// holds no payload), plus the `via` marker and the mode line
/// for the route actually taken.
fn replica_claim_json(claim: &ReplicaClaim, verb: &str) -> Value {
    let mut out = json!({
        "id": claim.task_id,
        "status": "claimed",
        "worker_id": claim.worker,
        "lane_id": claim.lane,
        "lease_seconds": claim.lease_seconds,
        "via": "local-replica",
    });
    attach_mode_line(&mut out, verb, legs_store_down_replica());
    out
}

/// The printed shape of a replica coordination refusal (the
/// caller does not hold the lease): an error envelope carrying
/// the mode line, in the fallback switch's machine-readable
/// style.
fn replica_error_json(verb: &str, msg: &str) -> Value {
    let mut out = json!({"ok": false, "error": msg, "via": "local-replica"});
    attach_mode_line(&mut out, verb, legs_store_down_replica());
    out
}

fn stale_snapshot_json(
    age_seconds: Option<u64>,
    max_age_seconds: Option<u64>,
    error: Option<&str>,
) -> Value {
    let mut out = json!({
        "status": "stale",
        "age_seconds": age_seconds,
        "max_age_seconds": max_age_seconds,
        "via": "local-replica",
    });
    if let Some(error) = error {
        out["error"] = json!(error);
    }
    attach_mode_line(&mut out, "claim", legs_store_down_replica());
    out
}

/// Claim request keys whose semantics the replica cannot honor
/// (#16874 Decision 1): batch shapes, the /claim-flow ledger
/// steps (the bind path never reaches the replica — it sets
/// `launched_by`), session transfers, handoff picks, manual
/// overrides, and the broker-side predicates (filter, pool,
/// budget). A body carrying any of them is not replica-servable.
const CLAIM_UNSERVABLE_KEYS: [&str; 9] = [
    "task_ids",
    "pick",
    "from_session",
    "manual_override",
    "filter",
    "pool",
    "remaining_budget_minutes",
    "count",
    "launched_by",
];

/// Whether a /claim request body names a shape the replica
/// serves (Decision 1): an unscoped pick, or a single by-id
/// claim. A queue-scoped pick is refused — `ReplicaTask` carries
/// no queue, so the snapshot cannot honor the scope — while a
/// by-id claim is exact under any scope because the id names
/// the task.
fn claim_shape_servable(body: &Value) -> bool {
    if CLAIM_UNSERVABLE_KEYS.iter().any(|k| body.get(*k).is_some()) {
        return false;
    }
    body.get("queue").is_none() || body.get("task_id").is_some()
}

fn serve_claim_with(replica: &mut SqliteReplica, body: &Value) -> Option<(Value, i32)> {
    if !claim_shape_servable(body) {
        return None;
    }
    let worker = body_str(body, "worker");
    let lease_seconds = body.get("lease_seconds").and_then(Value::as_i64)?;
    if worker.is_empty() || lease_seconds <= 0 {
        return None;
    }
    let lane = body_str(body, "lane");
    match body.get("task_id").and_then(Value::as_i64) {
        Some(task_id) => match replica.claim(task_id, &worker, &lane, lease_seconds) {
            Ok(claim) => Some((replica_claim_json(&claim, "claim"), 0)),
            Err(ReplicaError::NotClaimable(msg)) => {
                // A coordination answer, not a store failure: the
                // no-claim shape the broker path prints.
                let mut out = json!({"task": Value::Null, "note": msg, "via": "local-replica"});
                attach_mode_line(&mut out, "claim", legs_store_down_replica());
                Some((out, NO_CLAIM_EXIT))
            }
            Err(ReplicaError::StaleSnapshot {
                age_seconds,
                max_age_seconds,
            }) => Some((
                stale_snapshot_json(age_seconds, Some(max_age_seconds), None),
                NO_CLAIM_EXIT,
            )),
            Err(_) => None,
        },
        None => match replica.pick(&worker, &lane, lease_seconds) {
            Ok(Some(claim)) => Some((replica_claim_json(&claim, "claim"), 0)),
            Ok(None) => {
                let mut out = json!({"task": Value::Null, "via": "local-replica"});
                attach_mode_line(&mut out, "claim", legs_store_down_replica());
                Some((out, NO_CLAIM_EXIT))
            }
            Err(ReplicaError::StaleSnapshot {
                age_seconds,
                max_age_seconds,
            }) => Some((
                stale_snapshot_json(age_seconds, Some(max_age_seconds), None),
                NO_CLAIM_EXIT,
            )),
            Err(_) => None,
        },
    }
}

/// Serve a failed /claim through the client replica, when the
/// request shape is servable and the replica answers.
pub(super) fn serve_claim(body: &Value) -> Option<(Value, i32)> {
    if !claim_shape_servable(body) {
        return None;
    }
    let mut replica = open_client_replica(now_unix())?;
    let configured_max_age = std::env::var(REPLICA_MAX_AGE_ENV).ok();
    let max_age_seconds = match replica_max_age_from(configured_max_age.as_deref()) {
        Ok(value) => value,
        Err(error) => {
            return Some((stale_snapshot_json(None, None, Some(&error)), NO_CLAIM_EXIT));
        }
    };
    replica.set_max_snapshot_age_seconds(max_age_seconds);
    serve_claim_with(&mut replica, body)
}

fn serve_heartbeat_with(replica: &mut SqliteReplica, body: &Value) -> Option<(Value, i32)> {
    let task_id = body.get("task_id").and_then(Value::as_i64)?;
    let worker = body_str(body, "worker");
    let lane = body_str(body, "lane");
    let extend_seconds = body.get("extend_seconds").and_then(Value::as_i64)?;
    match replica.heartbeat(task_id, &worker, &lane, extend_seconds) {
        Ok(()) => {
            let mut out = json!({
                "id": task_id,
                "status": "claimed",
                "worker_id": worker,
                "lane_id": lane,
                "lease_seconds": extend_seconds,
                "via": "local-replica",
            });
            attach_mode_line(&mut out, "heartbeat", legs_store_down_replica());
            Some((out, 0))
        }
        Err(ReplicaError::NotHeld(msg)) => {
            Some((replica_error_json("heartbeat", &msg), NOT_HELD_EXIT))
        }
        Err(_) => None,
    }
}

/// Serve a failed /heartbeat against the local lease.
pub(super) fn serve_heartbeat(body: &Value) -> Option<(Value, i32)> {
    let mut replica = open_client_replica(now_unix())?;
    serve_heartbeat_with(&mut replica, body)
}

fn serve_checkpoint_with(replica: &mut SqliteReplica, body: &Value) -> Option<(Value, i32)> {
    let task_id = body.get("task_id").and_then(Value::as_i64)?;
    let worker = body_str(body, "worker");
    let lane = body_str(body, "lane");
    // The local checkpoint record carries the stage beside the
    // progress payload, as the broker's checkpoint row does.
    let record = json!({
        "stage": body_str(body, "stage"),
        "progress": body.get("progress").cloned().unwrap_or(Value::Null),
    })
    .to_string();
    match replica.checkpoint(task_id, &worker, &lane, &record) {
        Ok(()) => {
            let mut out = json!({
                "id": task_id,
                "status": "claimed",
                "worker_id": worker,
                "lane_id": lane,
                "stage": body_str(body, "stage"),
                "via": "local-replica",
            });
            attach_mode_line(&mut out, "checkpoint", legs_store_down_replica());
            Some((out, 0))
        }
        Err(ReplicaError::NotHeld(msg)) => {
            Some((replica_error_json("checkpoint", &msg), NOT_HELD_EXIT))
        }
        Err(_) => None,
    }
}

/// Serve a failed /checkpoint against the local lease.
pub(super) fn serve_checkpoint(body: &Value) -> Option<(Value, i32)> {
    let mut replica = open_client_replica(now_unix())?;
    serve_checkpoint_with(&mut replica, body)
}

// ---------------------------------------------------------------------------
// The sync_up broker adapter (#16874 Decision 3): reconcile the
// replica's local claims against the broker on recovery. The
// cloud view is built from the broker (one scoped rich read per
// locally held task), claims the broker does not hold are
// replayed through its claim-by-id, and the ReconcileReport is
// surfaced to the caller — double-claims reported, never
// silently merged; a claim that did not survive is reported
// lost, never hidden.
// ---------------------------------------------------------------------------

/// The broker seam the sync adapter reconciles through: the two
/// broker operations reconciliation needs, nothing more, so the
/// adapter is testable against a fake broker.
pub(super) trait BrokerClaims {
    /// The broker's current rich row for `task_id`, when it
    /// answers with one.
    fn broker_row(&self, task_id: i64) -> Option<Value>;
    /// Claim-by-id through the broker (`/claim` with a task id —
    /// the /claim-flow family): `Ok` when the broker honors the
    /// claim, `Err` with the refusal when it does not.
    fn claim_by_id(&self, claim: &ReplicaClaim) -> Result<(), String>;
}

/// The (worker, lane) a broker row currently honors, when the
/// row is a live claim; any other status honors nobody.
fn row_holder(row: &Value) -> Option<(String, String)> {
    if row.get("status").and_then(Value::as_str) != Some("claimed") {
        return None;
    }
    Some((
        row.get("worker_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        row.get("lane_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    ))
}

/// Reconcile every local claim in `replica` against the broker:
/// already honored by the same (worker, lane) is synced; held
/// by a different identity is a double-claim, reported and never
/// replayed over; terminal is reported lost without replay;
/// otherwise unheld is replayed through claim-by-id, and a
/// refusal is resolved by one re-read — a different holder raced
/// in (double-claim), we hold it after all (synced), or the
/// claim did not survive (lost).
pub(super) fn sync_up_via_broker(
    replica: &mut SqliteReplica,
    broker: &dyn BrokerClaims,
) -> Result<ReconcileReport, ReplicaError> {
    let mut report = ReconcileReport::default();
    for claim in replica.local_claims()? {
        let row = broker.broker_row(claim.task_id);
        // A terminal broker result is authoritative (#22556, task 26857).
        // Preserve the discrepancy for reconciliation, but never issue
        // another /claim for work we already know has ended.
        if matches!(
            row.as_ref()
                .and_then(|r| r.get("status"))
                .and_then(Value::as_str),
            Some("done" | "cancelled" | "failed")
        ) {
            report.lost_claims.push(claim.task_id);
            continue;
        }
        let holder = row.as_ref().and_then(row_holder);
        match holder {
            Some((w, l)) if w == claim.worker && l == claim.lane => {
                report.synced_claims.push(claim.task_id);
            }
            Some((cloud_worker, cloud_lane)) => {
                report.double_claims.push(DoubleClaim {
                    task_id: claim.task_id,
                    local_worker: claim.worker.clone(),
                    local_lane: claim.lane.clone(),
                    cloud_worker,
                    cloud_lane,
                });
            }
            None => match broker.claim_by_id(&claim) {
                Ok(()) => report.synced_claims.push(claim.task_id),
                Err(_) => {
                    match broker
                        .broker_row(claim.task_id)
                        .and_then(|row| row_holder(&row))
                    {
                        Some((w, l)) if w == claim.worker && l == claim.lane => {
                            report.synced_claims.push(claim.task_id);
                        }
                        Some((cloud_worker, cloud_lane)) => {
                            report.double_claims.push(DoubleClaim {
                                task_id: claim.task_id,
                                local_worker: claim.worker.clone(),
                                local_lane: claim.lane.clone(),
                                cloud_worker,
                                cloud_lane,
                            });
                        }
                        None => report.lost_claims.push(claim.task_id),
                    }
                }
            },
        }
    }
    Ok(report)
}

/// The production [`BrokerClaims`]: the client's plain transport
/// (no fallback switch inside a best-effort sync). The row read
/// is the scoped rich `/list` read `show` uses.
struct TransportBroker;

// A successful envelope alone is not proof of ownership. Unconfirmed
// receipts take the existing broker readback path, so a competing claim
// is reported as a conflict rather than silently counted as synced.
fn replay_confirmed(resp: &Value, claim: &ReplicaClaim) -> bool {
    let Some(row) = resp.get("row") else {
        return false;
    };
    resp.get("ok").and_then(Value::as_bool) == Some(true)
        && row.get("id").and_then(Value::as_i64) == Some(claim.task_id)
        && row.get("status").and_then(Value::as_str) == Some("claimed")
        && row.get("worker_id").and_then(Value::as_str) == Some(claim.worker.as_str())
        && match row.get("lane_id") {
            Some(Value::String(lane)) => lane == &claim.lane,
            Some(Value::Null) => claim.lane.is_empty(),
            _ => false,
        }
}

impl BrokerClaims for TransportBroker {
    fn broker_row(&self, task_id: i64) -> Option<Value> {
        let resp =
            call_result("/list", &json!({"rich": true, "task": task_id, "limit": 1})).ok()?;
        if resp.get("ok").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        list_rows(&resp)
            .ok()?
            .into_iter()
            .find(|r| r.get("id").and_then(Value::as_i64) == Some(task_id))
    }

    fn claim_by_id(&self, claim: &ReplicaClaim) -> Result<(), String> {
        let mut body = json!({
            "task_id": claim.task_id,
            "worker": claim.worker,
            "lease_seconds": claim.lease_seconds,
        });
        if !claim.lane.is_empty() {
            body["lane"] = json!(claim.lane);
        }
        let resp = call_result("/claim", &body).map_err(|(_, msg)| msg)?;
        if resp.get("ok").and_then(Value::as_bool) == Some(false) {
            return Err(resp
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("claim-by-id refused")
                .to_string());
        }
        if replay_confirmed(&resp, claim) {
            Ok(())
        } else {
            Err(format!(
                "claim-by-id did not confirm ownership for task {}",
                claim.task_id
            ))
        }
    }
}

/// The report's printed shape, for the `replica_sync` key.
pub(super) fn reconcile_report_json(report: &ReconcileReport) -> Value {
    json!({
        "synced_claims": report.synced_claims,
        "lost_claims": report.lost_claims,
        "double_claims": report.double_claims.iter().map(|d| json!({
            "task_id": d.task_id,
            "local_worker": d.local_worker,
            "local_lane": d.local_lane,
            "cloud_worker": d.cloud_worker,
            "cloud_lane": d.cloud_lane,
        })).collect::<Vec<_>>(),
        "zero_lost": report.zero_lost(),
    })
}

/// Recovery reconciliation (#16874 Decision 2): run the broker
/// sync adapter when the client replica holds local claims.
/// `None` when there is nothing to reconcile or the sync could
/// not run — best-effort in the module's standing sense.
fn sync_client_replica() -> Option<ReconcileReport> {
    let mut replica = open_client_replica(now_unix())?;
    if replica.local_claims().ok()?.is_empty() {
        return None;
    }
    let report = sync_up_via_broker(&mut replica, &TransportBroker).ok()?;
    if report.synced_claims.is_empty()
        && report.lost_claims.is_empty()
        && report.double_claims.is_empty()
    {
        return None;
    }
    Some(report)
}

/// Attach the recovery reconciliation report to a broker-served
/// verb's output as `replica_sync`, when a sync ran and
/// reconciled something. Never fails the verb: any failure
/// attaches nothing.
pub(super) fn attach_replica_sync(out: &mut Value) {
    let Some(report) = sync_client_replica() else {
        return;
    };
    if let Some(obj) = out.as_object_mut() {
        obj.insert("replica_sync".to_string(), reconcile_report_json(&report));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replica_path_resolution_rules() {
        // Explicit path wins, even with no home.
        assert_eq!(
            replica_path_from(Some("/tmp/r.sqlite3"), None, None),
            Some(PathBuf::from("/tmp/r.sqlite3"))
        );
        // An empty explicit path is no path at all.
        assert_eq!(
            replica_path_from(Some("  "), None, Some("/home/x")),
            Some(default_replica_path("/home/x"))
        );
        // Default lives under the fleet state directory.
        assert_eq!(
            replica_path_from(None, None, Some("/home/x")),
            Some(PathBuf::from(
                "/home/x/.local/state/fleet/coordination-replica.sqlite3"
            ))
        );
        // Disabled beats both an explicit path and a home.
        assert_eq!(
            replica_path_from(Some("/tmp/r.sqlite3"), Some("off"), Some("/home/x")),
            None
        );
        assert_eq!(
            replica_path_from(None, Some(" OFF "), Some("/home/x")),
            None
        );
        // No home and no explicit path: the client holds no replica.
        assert_eq!(replica_path_from(None, None, None), None);
        assert_eq!(replica_path_from(None, None, Some("")), None);
        // Other values do not disable.
        assert_eq!(
            replica_path_from(None, Some("on"), Some("/home/x")),
            Some(default_replica_path("/home/x"))
        );
    }

    #[test]
    fn replica_max_age_configuration_defaults_and_rejects_invalid_values() {
        assert_eq!(
            replica_max_age_from(None),
            Ok(DEFAULT_REPLICA_MAX_AGE_SECONDS)
        );
        assert_eq!(replica_max_age_from(Some("90")), Ok(90));
        assert!(replica_max_age_from(Some("six-hours")).is_err());
        assert!(replica_max_age_from(Some("-1")).is_err());
    }

    #[test]
    fn row_mapping_carries_the_coordination_fields() {
        let row = json!({
            "id": 42,
            "status": "queued",
            "priority": 5,
            "created_at": "2026-11-29T10:00:00Z",
            "not_before": null,
            "payload": {"title": "not coordination data"},
        });
        assert_eq!(
            replica_task_from_row(&row),
            Some(ReplicaTask {
                task_id: 42,
                priority: Some(5),
                created_unix: 1_795_946_400,
                not_before_unix: None,
            })
        );
    }

    #[test]
    fn row_mapping_parked_task_keeps_its_timer_and_null_priority() {
        let row = json!({
            "id": 7,
            "status": "parked",
            "priority": null,
            "created_at": "2026-11-29T10:00:00Z",
            "not_before": "2026-11-30T10:00:00Z",
        });
        let task = replica_task_from_row(&row).unwrap();
        assert_eq!(task.priority, None);
        assert_eq!(task.not_before_unix, Some(1_796_032_800));
    }

    #[test]
    fn row_mapping_rejects_rows_that_cannot_honestly_enter_the_snapshot() {
        // Not claimable work.
        assert_eq!(
            replica_task_from_row(&json!({
                "id": 1, "status": "claimed",
                "created_at": "2026-11-29T10:00:00Z",
            })),
            None
        );
        // No numeric id.
        assert_eq!(
            replica_task_from_row(&json!({
                "id": "42", "status": "queued",
                "created_at": "2026-11-29T10:00:00Z",
            })),
            None
        );
        // Unorderable: created_at does not parse.
        assert_eq!(
            replica_task_from_row(&json!({
                "id": 3, "status": "queued", "created_at": "not a timestamp",
            })),
            None
        );
        // Mis-gated: a parked task whose timer does not parse.
        assert_eq!(
            replica_task_from_row(&json!({
                "id": 4, "status": "parked",
                "created_at": "2026-11-29T10:00:00Z",
                "not_before": "eventually",
            })),
            None
        );
    }

    #[test]
    fn snapshot_skips_unmappable_rows_and_keeps_the_rest() {
        let rows = vec![
            json!({"id": 1, "status": "queued", "priority": 1, "created_at": "2026-11-29T10:00:00Z"}),
            json!({"id": 2, "status": "done", "created_at": "2026-11-29T10:00:00Z"}),
            json!({"id": 3, "status": "parked", "created_at": "2026-11-29T09:00:00Z", "not_before": null}),
        ];
        let snapshot = snapshot_from_rows(&rows);
        assert_eq!(
            snapshot.iter().map(|t| t.task_id).collect::<Vec<_>>(),
            vec![1, 3]
        );
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "fleet-queue-replica-test-{}-{tag}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn opened_replica_refreshes_from_rows_and_picks_in_production_order() {
        // The seam end to end at unit level: broker rows in, a
        // durable replica on disk, discovery out — task 3 wins on
        // priority, task 2 beats task 1 on creation time, and the
        // parked task stays undiscoverable until its timer passes.
        let tmp = TempDir::new("round-trip");
        let path = tmp.0.join("nested/coordination-replica.sqlite3");
        let rows = vec![
            json!({"id": 1, "status": "queued", "priority": 5, "created_at": "2026-11-29T10:01:40Z"}),
            json!({"id": 2, "status": "queued", "priority": 5, "created_at": "2026-11-29T10:00:50Z"}),
            json!({"id": 3, "status": "queued", "priority": 1, "created_at": "2026-11-29T10:15:00Z"}),
            json!({"id": 4, "status": "parked", "priority": 0, "created_at": "2026-11-29T09:00:00Z", "not_before": "2026-11-30T10:00:00Z"}),
        ];
        let now = 1_795_946_400; // 2026-11-29T10:00:00Z
        let mut replica = open_replica_at(&path, now).expect("replica opens");
        replica
            .refresh_snapshot(&snapshot_from_rows(&rows))
            .unwrap();
        let mut picked = Vec::new();
        while let Some(claim) = replica.pick("worker-a", "lane-x", 300).unwrap() {
            picked.push(claim.task_id);
        }
        assert_eq!(picked, vec![3, 2, 1]);
        // The store is durable: a fresh handle at a later clock
        // still holds the claims and now finds the parked task due. This
        // fixture advances a day to isolate the park-timer oracle from the
        // default six-hour freshness gate.
        let mut reopened = open_replica_at(&path, 1_796_032_800).expect("replica reopens");
        reopened.set_max_snapshot_age_seconds(24 * 60 * 60 + 1);
        let claim = reopened.pick("worker-a", "lane-x", 300).unwrap().unwrap();
        assert_eq!(claim.task_id, 4);
    }

    fn seeded_replica(tag: &str, tasks: &[ReplicaTask]) -> (TempDir, SqliteReplica) {
        let tmp = TempDir::new(tag);
        let path = tmp.0.join("coordination-replica.sqlite3");
        let mut replica = open_replica_at(&path, 1_000).expect("replica opens");
        replica.refresh_snapshot(tasks).unwrap();
        (tmp, replica)
    }

    fn task(task_id: i64, priority: Option<i64>, created_unix: i64) -> ReplicaTask {
        ReplicaTask {
            task_id,
            priority,
            created_unix,
            not_before_unix: None,
        }
    }

    #[test]
    fn serve_claim_picks_in_production_order_and_reports_the_replica_route() {
        // Oracle (#16874 items 1+3, routing contract): a store-down
        // unscoped claim serves the snapshot's production pick —
        // priority first, then creation time — and its mode line
        // honestly reports db-degraded / local-replica.
        let (_tmp, mut replica) = seeded_replica(
            "serve-pick",
            &[
                task(1, Some(5), 900),
                task(2, Some(5), 800),
                task(3, Some(1), 950),
            ],
        );
        let body = json!({"worker": "worker-a", "lane": "lane-x", "lease_seconds": 300});
        let (out, code) = serve_claim_with(&mut replica, &body).expect("replica serves");
        assert_eq!(code, 0);
        assert_eq!(out["id"], json!(3));
        assert_eq!(out["via"], json!("local-replica"));
        assert_eq!(out["mode_line"]["mode"], json!("db-degraded"));
        assert_eq!(out["mode_line"]["route"], json!("local-replica"));
        // The next pick follows the same order.
        let (out, code) = serve_claim_with(&mut replica, &body).expect("replica serves");
        assert_eq!((out["id"].as_i64(), code), (Some(2), 0));
    }

    #[test]
    fn stale_snapshot_refuses_claim_and_reports_its_age() {
        // Oracle (issue #36633, stale-mirror acceptance): after a
        // persisted snapshot exceeds the six-hour default, both an
        // unscoped pick and an exact by-id proposal return status=stale
        // without recording a local claim. A fresh snapshot then restores
        // the local claim path.
        let tmp = TempDir::new("stale-snapshot");
        let path = tmp.0.join("coordination-replica.sqlite3");
        let tasks = [task(7, Some(1), 900)];
        let mut seeded = SqliteReplica::open(&path, 1_000).unwrap();
        seeded.refresh_snapshot(&tasks).unwrap();
        drop(seeded);
        let mut replica = SqliteReplica::open(&path, 1_000 + 6 * 60 * 60 + 1).unwrap();

        let body = json!({"worker": "worker-a", "lane": "lane-x", "lease_seconds": 300});
        let (out, code) = serve_claim_with(&mut replica, &body)
            .expect("a stale snapshot is a handled refusal, not a fallback route");

        assert_eq!(code, NO_CLAIM_EXIT);
        assert_eq!(out["status"], json!("stale"));
        assert_eq!(out["age_seconds"], json!(6 * 60 * 60 + 1));
        assert_eq!(out["max_age_seconds"], json!(6 * 60 * 60));
        assert!(replica.local_claims().unwrap().is_empty());

        let by_id = json!({
            "worker": "worker-a",
            "lane": "lane-x",
            "lease_seconds": 300,
            "task_id": 7,
        });
        let (out, code) = serve_claim_with(&mut replica, &by_id).unwrap();
        assert_eq!(code, NO_CLAIM_EXIT);
        assert_eq!(out["status"], json!("stale"));
        assert!(replica.local_claims().unwrap().is_empty());

        replica.refresh_snapshot(&tasks).unwrap();
        let (fresh, fresh_code) = serve_claim_with(&mut replica, &body).unwrap();
        assert_eq!(fresh_code, 0);
        assert_eq!(fresh["status"], json!("claimed"));
        assert_eq!(fresh["id"], json!(7));

        replica.set_max_snapshot_age_seconds(60);
        replica.refresh_snapshot(&tasks).unwrap();
        replica.set_now(1_000 + 6 * 60 * 60 + 1 + 61);
        let (custom_stale, custom_code) = serve_claim_with(&mut replica, &body).unwrap();
        assert_eq!(custom_code, NO_CLAIM_EXIT);
        assert_eq!(custom_stale["status"], json!("stale"));
        assert_eq!(custom_stale["age_seconds"], json!(61));
        assert_eq!(custom_stale["max_age_seconds"], json!(60));
    }

    #[test]
    fn serve_claim_by_id_is_exact_and_a_held_task_is_a_no_claim() {
        // Oracle (#16874 Decision 1): the by-id (dispatch) shape
        // claims exactly the named task even when the pick order
        // would choose another; a second by-id claim on the held
        // task is the broker path's no-claim outcome, not a serve
        // of something else.
        let (_tmp, mut replica) = seeded_replica(
            "serve-by-id",
            &[task(1, Some(1), 100), task(2, Some(9), 900)],
        );
        let body =
            json!({"worker": "worker-a", "lane": "lane-x", "lease_seconds": 300, "task_id": 2});
        let (out, code) = serve_claim_with(&mut replica, &body).expect("replica serves");
        assert_eq!((out["id"].as_i64(), code), (Some(2), 0));
        let (out, code) = serve_claim_with(&mut replica, &body).expect("refusal is still a serve");
        assert_eq!(code, NO_CLAIM_EXIT);
        assert_eq!(out["task"], Value::Null);
        assert_eq!(out["mode_line"]["route"], json!("local-replica"));
    }

    #[test]
    fn serve_claim_passes_on_shapes_the_replica_cannot_honor() {
        // Oracle (#16874 Decision 1): broker-predicate and ledger
        // shapes, and queue-scoped picks, are not replica-servable
        // — the serve passes (None) so the caller reaches the
        // fallback switch, even with a warm snapshot.
        let (_tmp, mut replica) = seeded_replica("serve-pass", &[task(1, Some(1), 100)]);
        let base = json!({"worker": "worker-a", "lane": "lane-x", "lease_seconds": 300});
        for extra in [
            json!({"filter": "repo = 'developing-today/code'"}),
            json!({"count": 2}),
            json!({"task_ids": [1]}),
            json!({"from_session": "ses_1"}),
            json!({"manual_override": "operator call"}),
            json!({"pool": "code"}),
            json!({"remaining_budget_minutes": 30}),
            json!({"pick": "handed_off"}),
            json!({"queue": "repo-health-code-pilot"}),
        ] {
            let mut body = base.clone();
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert_eq!(
                serve_claim_with(&mut replica, &body),
                None,
                "shape {extra} must pass"
            );
        }
        // ...while the same body with a task id IS servable under
        // a queue scope (the id names the task exactly).
        let mut body = base.clone();
        body["queue"] = json!("repo-health-code-pilot");
        body["task_id"] = json!(1);
        assert!(serve_claim_with(&mut replica, &body).is_some());
    }

    #[test]
    fn serve_heartbeat_and_checkpoint_run_against_the_local_lease() {
        // Oracle (#16874 item 1): heartbeat and checkpoint serve
        // against the lease the replica granted; a foreign lane's
        // verb is the not-held refusal (exit 5, the require_row
        // code), never a silent serve.
        let (_tmp, mut replica) = seeded_replica("serve-hb", &[task(7, Some(1), 100)]);
        let claim_body =
            json!({"worker": "worker-a", "lane": "lane-x", "lease_seconds": 300, "task_id": 7});
        assert!(serve_claim_with(&mut replica, &claim_body).is_some());

        let hb =
            json!({"task_id": 7, "worker": "worker-a", "lane": "lane-x", "extend_seconds": 600});
        let (out, code) = serve_heartbeat_with(&mut replica, &hb).expect("heartbeat serves");
        assert_eq!(code, 0);
        assert_eq!(out["mode_line"]["route"], json!("local-replica"));

        let foreign =
            json!({"task_id": 7, "worker": "worker-a", "lane": "lane-y", "extend_seconds": 600});
        let (out, code) =
            serve_heartbeat_with(&mut replica, &foreign).expect("refusal is still a serve");
        assert_eq!(code, NOT_HELD_EXIT);
        assert_eq!(out["ok"], json!(false));

        let cp = json!({"task_id": 7, "worker": "worker-a", "lane": "lane-x", "stage": "build", "progress": {"pct": 40}});
        let (out, code) = serve_checkpoint_with(&mut replica, &cp).expect("checkpoint serves");
        assert_eq!(code, 0);
        assert_eq!(out["stage"], json!("build"));

        let cp_foreign = json!({"task_id": 7, "worker": "worker-b", "lane": "lane-x", "stage": "build", "progress": {}});
        let (_, code) =
            serve_checkpoint_with(&mut replica, &cp_foreign).expect("refusal is still a serve");
        assert_eq!(code, NOT_HELD_EXIT);
    }

    /// A fake broker for the sync adapter: rows it answers with,
    /// per-task claim-by-id refusals, holders that appear when a
    /// refused replay is re-read, and a log of replay attempts.
    struct FakeBroker {
        rows: std::cell::RefCell<std::collections::HashMap<i64, Value>>,
        refused: std::collections::HashSet<i64>,
        race_holders: std::collections::HashMap<i64, (String, String)>,
        claim_calls: std::cell::RefCell<Vec<i64>>,
    }

    impl FakeBroker {
        fn new() -> Self {
            Self {
                rows: std::cell::RefCell::new(std::collections::HashMap::new()),
                refused: std::collections::HashSet::new(),
                race_holders: std::collections::HashMap::new(),
                claim_calls: std::cell::RefCell::new(Vec::new()),
            }
        }

        fn hold(&self, task_id: i64, worker: &str, lane: &str) {
            self.rows.borrow_mut().insert(
                task_id,
                json!({"id": task_id, "status": "claimed", "worker_id": worker, "lane_id": lane}),
            );
        }
    }

    impl BrokerClaims for FakeBroker {
        fn broker_row(&self, task_id: i64) -> Option<Value> {
            self.rows.borrow().get(&task_id).cloned()
        }

        fn claim_by_id(&self, claim: &ReplicaClaim) -> Result<(), String> {
            self.claim_calls.borrow_mut().push(claim.task_id);
            if let Some((w, l)) = self.race_holders.get(&claim.task_id) {
                self.hold(claim.task_id, w, l);
                return Err("claimed by another during replay".to_string());
            }
            if self.refused.contains(&claim.task_id) {
                return Err("claim-by-id refused".to_string());
            }
            self.hold(claim.task_id, &claim.worker, &claim.lane);
            Ok(())
        }
    }

    #[test]
    fn replay_receipt_must_prove_the_exact_claim() {
        // #8583: a different holder must never count toward zero lost claims.
        let mut claim = ReplicaClaim {
            task_id: 11,
            worker: "worker-a".to_string(),
            lane: "lane-x".to_string(),
            lease_seconds: 300,
        };
        let receipt = json!({"ok": true, "row": {
            "id": 11, "status": "claimed", "worker_id": "worker-a", "lane_id": "lane-x"
        }});
        assert!(replay_confirmed(&receipt, &claim));
        for (key, wrong) in [
            ("id", json!(12)),
            ("status", json!("done")),
            ("worker_id", json!("worker-b")),
            ("lane_id", json!("lane-y")),
            ("lane_id", Value::Null),
        ] {
            let mut changed = receipt.clone();
            changed["row"][key] = wrong;
            assert!(!replay_confirmed(&changed, &claim), "{key}");
        }
        for wrong in [json!({}), json!({"ok": true, "row": null}), json!(false)] {
            assert!(!replay_confirmed(&wrong, &claim));
        }
        let mut failed = receipt.clone();
        failed["ok"] = json!(false);
        assert!(!replay_confirmed(&failed, &claim));
        claim.lane.clear();
        let mut unscoped = receipt;
        unscoped["row"]["lane_id"] = Value::Null;
        assert!(replay_confirmed(&unscoped, &claim));
    }

    #[test]
    fn sync_replays_unheld_claims_and_loses_none() {
        // Oracle (#8583 bar, #16874 item 3): local claims the
        // broker does not hold are replayed through claim-by-id
        // and reported synced; zero are lost.
        let (_tmp, mut replica) = seeded_replica("sync-replay", &[]);
        replica.claim(11, "worker-a", "lane-x", 300).unwrap();
        replica.claim(12, "worker-a", "lane-x", 300).unwrap();
        let broker = FakeBroker::new();
        let report = sync_up_via_broker(&mut replica, &broker).unwrap();
        assert_eq!(report.synced_claims, vec![11, 12]);
        assert!(report.zero_lost(), "{report:?}");
        assert!(report.double_claims.is_empty());
        assert_eq!(*broker.claim_calls.borrow(), vec![11, 12]);
    }

    #[test]
    fn sync_reports_double_claims_and_never_replays_over_them() {
        // Oracle (#16874 Decision 3): a task the broker holds for
        // a different (worker, lane) is a reported double-claim —
        // never silently merged, and claim-by-id is never even
        // attempted over the other holder.
        let (_tmp, mut replica) = seeded_replica("sync-double", &[]);
        replica.claim(21, "worker-a", "lane-x", 300).unwrap();
        replica.claim(22, "worker-a", "lane-x", 300).unwrap();
        let broker = FakeBroker::new();
        broker.hold(21, "worker-b", "lane-y");
        let report = sync_up_via_broker(&mut replica, &broker).unwrap();
        assert_eq!(report.synced_claims, vec![22]);
        assert_eq!(
            report.double_claims,
            vec![DoubleClaim {
                task_id: 21,
                local_worker: "worker-a".to_string(),
                local_lane: "lane-x".to_string(),
                cloud_worker: "worker-b".to_string(),
                cloud_lane: "lane-y".to_string(),
            }]
        );
        assert!(report.zero_lost(), "{report:?}");
        assert_eq!(*broker.claim_calls.borrow(), vec![22]);
    }

    #[test]
    fn sync_counts_the_already_honored_as_synced_without_replay() {
        // Oracle (#16874 Decision 3): the broker already honoring
        // the claim for the same (worker, lane) — e.g. an earlier
        // sync whose answer was lost — is synced, with no replay.
        let (_tmp, mut replica) = seeded_replica("sync-honored", &[]);
        replica.claim(31, "worker-a", "lane-x", 300).unwrap();
        let broker = FakeBroker::new();
        broker.hold(31, "worker-a", "lane-x");
        let report = sync_up_via_broker(&mut replica, &broker).unwrap();
        assert_eq!(report.synced_claims, vec![31]);
        assert!(report.zero_lost(), "{report:?}");
        assert!(broker.claim_calls.borrow().is_empty());
    }

    #[test]
    fn sync_reports_terminal_claims_without_attempting_replay() {
        // Oracle: the broker's terminal states (turso_queue::lane_share)
        // cannot be claimed again. Repeated sync must retain the warning.
        for status in ["done", "cancelled", "failed"] {
            let (_tmp, mut replica) = seeded_replica("sync-terminal", &[]);
            replica.claim(26857, "worker-a", "lane-x", 300).unwrap();
            let broker = FakeBroker::new();
            broker
                .rows
                .borrow_mut()
                .insert(26857, json!({"id":26857, "status":status}));
            for _ in 0..2 {
                let report = sync_up_via_broker(&mut replica, &broker).unwrap();
                assert_eq!(report.lost_claims, vec![26857], "{status}");
                assert!(report.synced_claims.is_empty());
                assert!(report.double_claims.is_empty());
                assert!(broker.claim_calls.borrow().is_empty());
            }
        }
    }

    #[test]
    fn sync_surfaces_refusals_as_lost_and_races_as_double_claims() {
        // Oracle (#16874 Decision 3): a refused replay is
        // resolved by one re-read — a holder who raced in is a
        // double-claim; no holder at all means the claim did not
        // survive, reported lost rather than hidden (the
        // zero-lost bar reads this list).
        let (_tmp, mut replica) = seeded_replica("sync-lost", &[]);
        replica.claim(41, "worker-a", "lane-x", 300).unwrap();
        replica.claim(42, "worker-a", "lane-x", 300).unwrap();
        let mut broker = FakeBroker::new();
        broker.refused.insert(41);
        broker
            .race_holders
            .insert(42, ("worker-c".to_string(), "lane-z".to_string()));
        let report = sync_up_via_broker(&mut replica, &broker).unwrap();
        assert_eq!(report.lost_claims, vec![41]);
        assert!(!report.zero_lost());
        assert_eq!(report.double_claims.len(), 1);
        assert_eq!(report.double_claims[0].task_id, 42);
        assert_eq!(report.double_claims[0].cloud_worker, "worker-c");
        assert!(report.synced_claims.is_empty());
    }

    #[test]
    fn drill_partition_cycle_zero_lost_and_every_double_claim_reported() {
        // The #8583 drill, rehearsed end to end at the client
        // seam (the deployed run is the runbook's subject —
        // book/operations/replica-drill.md): the broker's rich
        // rows populate two lanes' replicas; the database leg
        // drops mid-shift; both lanes keep claiming through
        // their replicas (pick, by-id, heartbeat, checkpoint —
        // and an honest refusal for a foreign verb); one lane's
        // replica cannot see the other's claim, so the partition
        // double-claim forms silently, and a broker-side racer
        // forms a second one; the replica file survives a client
        // restart; on restoration each lane reconciles and the
        // combined reports account for every local claim — zero
        // lost, and each double-claim reported with both holders
        // named, never silently merged.
        const T0: i64 = 1_795_946_400; // 2026-11-29T10:00:00Z
        let rows = vec![
            json!({"id": 101, "status": "queued", "priority": 5, "created_at": "2026-11-29T10:00:50Z"}),
            json!({"id": 102, "status": "queued", "priority": 5, "created_at": "2026-11-29T10:01:40Z"}),
            json!({"id": 103, "status": "queued", "priority": 1, "created_at": "2026-11-29T10:15:00Z"}),
            json!({"id": 104, "status": "parked", "priority": 0, "created_at": "2026-11-29T09:00:00Z", "not_before": "2026-11-30T10:00:00Z"}),
        ];
        let snapshot = snapshot_from_rows(&rows);
        assert_eq!(snapshot.len(), 4);

        // Two lanes, two replica files, one shared snapshot —
        // the production population shape (refresh from the
        // broker's rich /list rows, no per-verb round trip).
        let dir_a = TempDir::new("drill-a");
        let path_a = dir_a.0.join("coordination-replica.sqlite3");
        let mut alpha = open_replica_at(&path_a, T0).expect("alpha replica opens");
        alpha.refresh_snapshot(&snapshot).unwrap();
        let dir_b = TempDir::new("drill-b");
        let path_b = dir_b.0.join("coordination-replica.sqlite3");
        let mut beta = open_replica_at(&path_b, T0).expect("beta replica opens");
        beta.refresh_snapshot(&snapshot).unwrap();

        // --- The partition: the broker call fails, the verbs
        // serve through the replica, and the mode line says so.
        let pick = json!({"worker": "worker-alpha", "lane": "lane-alpha", "lease_seconds": 300});
        let (out, code) = serve_claim_with(&mut alpha, &pick).expect("alpha pick serves");
        assert_eq!(code, 0);
        assert_eq!(out["id"], json!(103)); // priority 1 wins the pick
        assert_eq!(out["via"], json!("local-replica"));
        assert_eq!(out["mode_line"]["mode"], json!("db-degraded"));
        assert_eq!(out["mode_line"]["route"], json!("local-replica"));

        let by_id = json!({"worker": "worker-beta", "lane": "lane-beta", "lease_seconds": 300, "task_id": 101});
        let (out, code) = serve_claim_with(&mut beta, &by_id).expect("beta by-id serves");
        assert_eq!((out["id"].as_i64(), code), (Some(101), 0));

        // Work continues against the local leases.
        let hb = json!({"task_id": 103, "worker": "worker-alpha", "lane": "lane-alpha", "extend_seconds": 600});
        let (_, code) = serve_heartbeat_with(&mut alpha, &hb).expect("alpha heartbeat serves");
        assert_eq!(code, 0);
        let cp = json!({"task_id": 103, "worker": "worker-alpha", "lane": "lane-alpha", "stage": "drill", "progress": {"pct": 50}});
        let (out, code) = serve_checkpoint_with(&mut alpha, &cp).expect("alpha checkpoint serves");
        assert_eq!((out["stage"].as_str(), code), (Some("drill"), 0));
        let cp = json!({"task_id": 101, "worker": "worker-beta", "lane": "lane-beta", "stage": "drill", "progress": {}});
        let (_, code) = serve_checkpoint_with(&mut beta, &cp).expect("beta checkpoint serves");
        assert_eq!(code, 0);

        // A foreign lane's verb on alpha's lease is the honest
        // not-held refusal, never a silent serve.
        let foreign = json!({"task_id": 103, "worker": "worker-beta", "lane": "lane-beta", "extend_seconds": 600});
        let (out, code) =
            serve_heartbeat_with(&mut alpha, &foreign).expect("refusal is still a serve");
        assert_eq!(code, NOT_HELD_EXIT);
        assert_eq!(out["ok"], json!(false));

        // Alpha's replica cannot see beta's claim: its next
        // picks take 101 and 102 as well — the partition
        // double-claim on 101 is created here, silently, exactly
        // as a real partition creates it.
        let (out, code) = serve_claim_with(&mut alpha, &pick).expect("alpha pick serves");
        assert_eq!((out["id"].as_i64(), code), (Some(101), 0));
        let (out, code) = serve_claim_with(&mut alpha, &pick).expect("alpha pick serves");
        assert_eq!((out["id"].as_i64(), code), (Some(102), 0));
        // Nothing claimable remains in the snapshot: the parked
        // task's timer has not passed, so the pick is the honest
        // no-claim, not a serve of gated work.
        let (out, code) = serve_claim_with(&mut alpha, &pick).expect("no-claim is still a serve");
        assert_eq!(code, NO_CLAIM_EXIT);
        assert_eq!(out["task"], Value::Null);

        // On the broker side of the partition, a racer takes 102
        // directly — the second double-claim shape.
        let broker = FakeBroker::new();
        broker.hold(102, "worker-racer", "lane-racer");

        // The replica is durable: alpha's client restarts
        // mid-partition and its local claims survive the reopen.
        drop(alpha);
        let mut alpha = open_replica_at(&path_a, T0 + 120).expect("alpha replica reopens");
        let held: Vec<i64> = alpha
            .local_claims()
            .unwrap()
            .iter()
            .map(|c| c.task_id)
            .collect();
        assert_eq!(held, vec![101, 102, 103]);

        // --- Restoration: each lane reconciles against the
        // broker. Alpha syncs first: its unheld claims replay
        // and land; 102 is the racer's, reported, never replayed
        // over.
        let report_a = sync_up_via_broker(&mut alpha, &broker).unwrap();
        assert_eq!(report_a.synced_claims, vec![101, 103]);
        assert_eq!(
            report_a.double_claims,
            vec![DoubleClaim {
                task_id: 102,
                local_worker: "worker-alpha".to_string(),
                local_lane: "lane-alpha".to_string(),
                cloud_worker: "worker-racer".to_string(),
                cloud_lane: "lane-racer".to_string(),
            }]
        );
        assert!(report_a.zero_lost(), "{report_a:?}");
        // Replays went only to the tasks the broker did not hold.
        assert_eq!(*broker.claim_calls.borrow(), vec![101, 103]);

        // Beta syncs second: its 101 is now honored broker-side
        // for alpha — a reported double-claim, never replayed
        // over, never lost.
        let report_b = sync_up_via_broker(&mut beta, &broker).unwrap();
        assert!(report_b.synced_claims.is_empty());
        assert_eq!(report_b.double_claims.len(), 1);
        assert_eq!(report_b.double_claims[0].task_id, 101);
        assert_eq!(report_b.double_claims[0].cloud_worker, "worker-alpha");
        assert!(report_b.zero_lost(), "{report_b:?}");
        assert_eq!(*broker.claim_calls.borrow(), vec![101, 103]);

        // The drill bar, in the printed report shape the client
        // surfaces as replica_sync: zero lost across both lanes,
        // the double-claim on the record with both holders
        // named, and every local claim accounted for.
        let printed = reconcile_report_json(&report_b);
        assert_eq!(printed["zero_lost"], json!(true));
        assert_eq!(printed["double_claims"][0]["task_id"], json!(101));
        assert_eq!(
            printed["double_claims"][0]["local_worker"],
            json!("worker-beta")
        );
        let accounted: std::collections::HashSet<i64> = report_a
            .synced_claims
            .iter()
            .copied()
            .chain(report_a.double_claims.iter().map(|d| d.task_id))
            .chain(report_b.double_claims.iter().map(|d| d.task_id))
            .collect();
        assert_eq!(accounted, [101, 102, 103].into_iter().collect());
    }
}
