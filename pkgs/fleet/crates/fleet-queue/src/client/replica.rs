//! Client-held local coordination replica (#8583): the seam that
//! lets the queue client hold the durable [`SqliteReplica`] the
//! routing contract (#8581) routes database-down verbs to.
//!
//! What exists here: where the replica file lives, how the client
//! opens it, and how the broker's coordination view (the rich
//! `/list` rows for queued and parked tasks) becomes the replica's
//! task snapshot — the population half of the interface, without
//! which `pick` has nothing to discover. What does NOT exist yet:
//! a verb that serves through the replica when the broker is down,
//! and the broker adapter `sync_up` reconciles through on recovery.
//! Until a verb actually takes the replica route, `mode_report`
//! keeps reporting the replica leg as down — a route no verb took
//! is never reported (see that module's leg-honesty rules). The
//! verb routing and the sync adapter are the follow-on slice.
//!
//! Everything here is best-effort by design: the replica is a
//! resilience aid, never a new failure mode for verbs that work
//! today. A disabled replica, an unresolvable home, or a store
//! that will not open all degrade to "no replica held" — callers
//! get `None` / `false`, never an error.

use std::path::PathBuf;

use serde_json::Value;

use super::support::parse_ts;
use crate::work::routing::{CoordinationReplica, ReplicaTask};
use crate::work::sqlite_replica::SqliteReplica;

/// Environment override for the replica file location; a non-empty
/// value wins over the default path. `FLEET_QUEUE_REPLICA=off`
/// disables the replica entirely (the client holds none).
pub(super) const REPLICA_PATH_ENV: &str = "FLEET_QUEUE_REPLICA_PATH";
pub(super) const REPLICA_ENV: &str = "FLEET_QUEUE_REPLICA";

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
        assert_eq!(replica_path_from(None, Some(" OFF "), Some("/home/x")), None);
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
        // still holds the claims and now finds the parked task due.
        let mut reopened = open_replica_at(&path, 1_796_032_800).expect("replica reopens");
        let claim = reopened.pick("worker-a", "lane-x", 300).unwrap().unwrap();
        assert_eq!(claim.task_id, 4);
    }
}
