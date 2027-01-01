//! Disposable Hrana double for D1 queue semantics. It serves
//! /v2/pipeline from a real SQLite file (rusqlite), keeps one
//! connection per open baton, and can refuse a statement or lose a
//! COMMIT response so transaction and claim/lease fault rows run
//! against real statement state.

use super::claim::{claim_by_id, verb_enqueue};
use super::core::{Arg, TursoBackend};
use super::dispatch;
use super::lifecycle::{verb_bind, verb_claim};
use super::lifecycle_flow::verb_heartbeat;
use super::origination::{
    origination_to_operation_mapping, verb_origination_list, verb_origination_record,
};
use super::repair::verb_repair;
use rusqlite::{
    Connection, OptionalExtension, params_from_iter, types::Value as SqlValue, types::ValueRef,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read as _;
use std::sync::{Arc, Mutex};

const KEY: &str = "repo-health:v1:fix:developing-today/code:issue:7709";
const QUARANTINE: &str = "quarantined by claim path: packet failed validation (#5444): payload.dedupe: must have checked_at and basis as non-empty strings";

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Fault {
    None,
    /// Refuse the first `UPDATE tasks` with HTTP 503 before it runs.
    RejectUpdate,
    /// Run the first COMMIT, then drop the stream and answer HTTP 500.
    LoseCommit,
    /// Drop the stream and answer HTTP 500 before the first COMMIT.
    RefuseCommit,
    /// Reassign the claim after the heartbeat's read and before its guarded UPDATE.
    ReclaimBeforeHeartbeat,
}

pub(crate) struct Double {
    pub(crate) url: String,
    pub(crate) path: std::path::PathBuf,
    log: Arc<Mutex<Vec<String>>>,
}

pub(crate) fn start(name: &str, fault: Fault) -> Double {
    let path = std::env::temp_dir().join(format!("hrana-double-{}-{name}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let server = tiny_http::Server::http("127.0.0.1:0").expect("bind double");
    let port = server.server_addr().to_ip().expect("ip listener").port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let (db, sink) = (path.clone(), log.clone());
    std::thread::spawn(move || {
        let mut streams: HashMap<String, Connection> = HashMap::new();
        let mut next = 0u64;
        let mut fault = fault;
        while let Ok(mut req) = server.recv() {
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let (status, reply) = handle(&db, &mut streams, &mut next, &mut fault, &sink, &body);
            let _ = req.respond(
                tiny_http::Response::from_string(reply.to_string()).with_status_code(status),
            );
        }
    });
    Double {
        url: format!("http://127.0.0.1:{port}"),
        path,
        log,
    }
}

fn handle(
    db: &std::path::Path,
    streams: &mut HashMap<String, Connection>,
    next: &mut u64,
    fault: &mut Fault,
    log: &Arc<Mutex<Vec<String>>>,
    body: &str,
) -> (u16, Value) {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) => return (400, json!({"error": e.to_string()})),
    };
    let (key, conn) = match parsed.get("baton").and_then(|b| b.as_str()) {
        Some(b) => match streams.remove(b) {
            Some(c) => (b.to_string(), c),
            None => return (400, json!({"error": "unknown baton"})),
        },
        None => {
            *next += 1;
            match Connection::open(db) {
                Ok(c) => (format!("baton-{next}"), c),
                Err(e) => return (500, json!({"error": e.to_string()})),
            }
        }
    };
    let conn = conn;
    let mut results = Vec::new();
    let mut closed = false;
    for item in parsed["requests"].as_array().cloned().unwrap_or_default() {
        if item["type"] == "close" {
            closed = true;
            results.push(json!({"type": "ok", "response": {"type": "close"}}));
            break;
        }
        let sql = item["stmt"]["sql"].as_str().unwrap_or("").to_string();
        log.lock().unwrap().push(sql.clone());
        if sql.starts_with("UPDATE tasks")
            && sql.contains("SET lease_until = CASE")
            && *fault == Fault::ReclaimBeforeHeartbeat
        {
            *fault = Fault::None;
            let id = item["stmt"]["args"]
                .as_array()
                .and_then(|args| args.get(3))
                .and_then(|arg| arg["value"].as_str())
                .and_then(|value| value.parse::<i64>().ok())
                .expect("heartbeat task id argument");
            let reclaim = Connection::open(db).expect("reclaim connection");
            reclaim
                .execute(
                    "UPDATE tasks SET claimed_at = '2099-01-01T00:00:00Z', lease_until = '2099-01-01T00:00:00Z', updated_at = '2099-01-01T00:00:00Z', lane_id = 'any-b', attempts = attempts + 1, progress = '{\"holder\":\"lane-b\"}' WHERE id = ?1",
                    [id],
                )
                .expect("reclaim the task inside the heartbeat race window");
            reclaim
                .execute(
                    "INSERT INTO leases (task_id, worker_id, lease_until, heartbeat_at) VALUES (?1, 'repo-worker-code', '2099-01-01T00:00:00Z', '2099-01-01T00:00:00Z') ON CONFLICT(task_id) DO UPDATE SET worker_id = excluded.worker_id, lease_until = excluded.lease_until, heartbeat_at = excluded.heartbeat_at",
                    [id],
                )
                .expect("write the new holder's lease in the race window");
        }
        if sql.starts_with("COMMIT") && *fault == Fault::RefuseCommit {
            *fault = Fault::None;
            return (500, json!({"error": "commit refused"}));
        }
        if sql.contains("UPDATE tasks") && *fault == Fault::RejectUpdate {
            *fault = Fault::None;
            streams.insert(key, conn);
            return (503, json!({"error": "refused before execution"}));
        }
        match run(&conn, &sql, &item["stmt"]["args"]) {
            Ok(res) => {
                results.push(json!({"type": "ok", "response": {"type": "execute", "result": res}}))
            }
            Err(msg) => {
                results.push(json!({"type": "error", "error": {"message": msg}}));
                break;
            }
        }
        if sql.starts_with("COMMIT") && *fault == Fault::LoseCommit {
            *fault = Fault::None;
            return (500, json!({"error": "commit response lost"}));
        }
    }
    let baton = if !closed && !conn.is_autocommit() {
        streams.insert(key.clone(), conn);
        json!(key)
    } else {
        Value::Null
    };
    (200, json!({"baton": baton, "results": results}))
}

fn run(conn: &Connection, sql: &str, args: &Value) -> Result<Value, String> {
    let params: Vec<SqlValue> = args
        .as_array()
        .map(|list| {
            list.iter()
                .map(|a| {
                    let v = a["value"].as_str().unwrap_or("");
                    match a["type"].as_str() {
                        Some("integer") => SqlValue::Integer(v.parse().unwrap_or(0)),
                        Some("null") => SqlValue::Null,
                        _ => SqlValue::Text(v.to_string()),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let cols: Vec<String> = stmt
        .column_names()
        .into_iter()
        .map(|c| c.to_string())
        .collect();
    let mut rows_out = Vec::new();
    let mut affected = 0usize;
    if cols.is_empty() {
        affected = stmt
            .execute(params_from_iter(params.iter()))
            .map_err(|e| e.to_string())?;
    } else {
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let mut cells = Vec::new();
            for i in 0..cols.len() {
                cells.push(cell(row.get_ref(i).map_err(|e| e.to_string())?));
            }
            rows_out.push(Value::Array(cells));
        }
    }
    Ok(json!({
        "cols": cols.iter().map(|c| json!({"name": c, "decltype": null})).collect::<Vec<_>>(),
        "rows": rows_out,
        "affected_row_count": affected,
        "last_insert_rowid": conn.last_insert_rowid().to_string(),
    }))
}

fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null | ValueRef::Blob(_) => json!({"type": "null"}),
        ValueRef::Integer(i) => json!({"type": "integer", "value": i.to_string()}),
        ValueRef::Real(f) => json!({"type": "float", "value": f.to_string()}),
        ValueRef::Text(t) => json!({"type": "text", "value": String::from_utf8_lossy(t)}),
    }
}

fn backend(d: &Double) -> TursoBackend {
    TursoBackend::new(d.url.clone(), "test".to_string(), ureq::agent())
}

pub(crate) fn direct(d: &Double) -> Connection {
    Connection::open(&d.path).expect("direct connection")
}

fn schema(d: &Double) {
    backend(d).ensure_schema().expect("schema on the double");
}

fn defect_payload() -> Value {
    json!({
        "schema": "repo-task/v1",
        "kind": "small_fix",
        "repo": "developing-today/code",
        "problem": "p",
        "priority_reason": "r",
        "evidence": ["e"],
        "acceptance": ["a"],
        "tests": ["t"],
        "context_refs": [],
        "scope": {"include": ["x"], "exclude": ["y"]},
        "risk": {"level": "low", "flags": []},
        "timebox_minutes": 45,
        "issue": {"number": 7709},
    })
}

fn seed(d: &Double, status: &str, last_error: Option<&str>) -> i64 {
    schema(d);
    let c = direct(d);
    c.execute(
        "INSERT INTO tasks (queue, title, payload, dedupe_key, priority, status, last_error, created_at, updated_at) \
         VALUES ('repo', 'seeded', ?1, ?2, 10, ?3, ?4, '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
        rusqlite::params![defect_payload().to_string(), KEY, status, last_error],
    )
    .expect("seed task");
    c.last_insert_rowid()
}

type Snapshot = (String, String, Option<String>, i64, i64);

fn snapshot(d: &Double, id: i64) -> Snapshot {
    let c = direct(d);
    let (p, s, e): (String, String, Option<String>) = c
        .query_row(
            "SELECT payload, status, last_error FROM tasks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("task row");
    let events: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM events WHERE task_id = ?1",
            [id],
            |r| r.get(0),
        )
        .expect("event count");
    let repaired: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM events WHERE task_id = ?1 AND kind = 'repaired'",
            [id],
            |r| r.get(0),
        )
        .expect("repaired count");
    (p, s, e, events, repaired)
}

fn writer_free(d: &Double) -> bool {
    direct(d)
        .execute_batch("BEGIN IMMEDIATE; ROLLBACK;")
        .is_ok()
}

fn logged(d: &Double, needle: &str) -> usize {
    d.log
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.contains(needle))
        .count()
}

fn repair_req(id: i64, dry_run: bool) -> Value {
    json!({"task_id": id, "worker": "operator", "reason": "13579 test", "dry_run": dry_run})
}

#[test]
fn lane_share_rows_include_terminal_tasks_without_ledger_records() {
    // Oracle: the task table is authoritative for terminal membership;
    // the ledger is optional enrichment and cannot hide unrecorded rows.
    // Assignment rows are a separate ledger view and include tasks that
    // have not reached a terminal state yet.
    let d = start("lane-share-rows", Fault::None);
    schema(&d);
    let conn = direct(&d);
    conn.execute_batch(
        "INSERT INTO tasks (id, queue, status, created_at, updated_at, completed_at) VALUES
             (1, 'code', 'done', '2026-11-27T00:00:00Z', '2026-11-28T12:00:00Z', '2026-11-28T12:00:00Z'),
             (2, 'code', 'done', '2026-11-27T00:00:00Z', '2026-11-28T13:00:00Z', '2026-11-28T13:00:00Z'),
             (3, 'code', 'failed', '2026-11-27T00:00:00Z', '2026-11-28T14:00:00Z', NULL),
             (4, 'code', 'queued', '2026-11-27T00:00:00Z', '2026-11-28T14:00:00Z', NULL),
             (5, 'code', 'queued', '2026-11-28T00:00:00Z', '2026-11-28T15:00:00Z', NULL);
         INSERT INTO repo_task_lane_ledger
             (queue, task_id, assigned_lane, executed_lane, assigned_at, executed_at, updated_at)
             VALUES ('code', 1, 'opencode', 'opencode', '2026-11-28T11:00:00Z', '2026-11-28T12:00:00Z', '2026-11-28T12:00:00Z'),
                    ('code', 3, 'direct', 'opencode', '2026-11-28T13:00:00Z', '2026-11-28T14:00:00Z', '2026-11-28T14:00:00Z'),
                    ('code', 5, 'direct', NULL, '2026-11-28T15:00:00Z', NULL, '2026-11-28T15:00:00Z');",
    )
    .expect("seed terminal tasks and partial lane ledger");

    let response = dispatch(
        &backend(&d),
        "/lane-share-rows",
        &json!({"from": "2026-11-28", "through": "2026-11-28"}),
    );
    assert_eq!(response["ok"], true);
    let rows = response["rows"].as_array().expect("rows array");
    assert_eq!(rows.len(), 3, "all and only terminal tasks in range");
    assert_eq!(rows[0]["completed_at"], "2026-11-28T12:00:00Z");
    assert_eq!(rows[0]["executed_lane"], "opencode");
    assert_eq!(rows[1]["exclusion_reason"], "unrecorded");
    assert_eq!(rows[2]["executed_lane"], Value::Null);
    assert_eq!(rows[2]["exclusion_reason"], "terminal-failed");

    let assignments = response["assignments"]
        .as_array()
        .expect("assignments array");
    assert_eq!(
        assignments.len(),
        3,
        "all ledger assignments in range, including queued work"
    );
    assert_eq!(assignments[0]["task_id"], 1);
    assert_eq!(assignments[0]["assigned_lane"], "opencode");
    assert_eq!(assignments[1]["task_id"], 3);
    assert_eq!(assignments[1]["assigned_lane"], "direct");
    assert_eq!(assignments[2]["task_id"], 5);
    assert_eq!(assignments[2]["assigned_lane"], "direct");
}

#[test]
fn lane_share_rows_reject_invalid_or_reversed_date_ranges() {
    // Oracle: malformed or reversed ranges are usage errors, not silent empty data.
    let d = start("lane-share-dates", Fault::None);
    schema(&d);
    let backend = backend(&d);
    for request in [
        json!({"from": "2026-02-29", "through": "2026-03-01"}),
        json!({"from": "2026-11-29", "through": "2026-11-28"}),
    ] {
        let response = dispatch(&backend, "/lane-share-rows", &request);
        assert_eq!(response["ok"], false);
        assert_eq!(response["exit"], 2);
    }
}

#[test]
fn event_rejection_rolls_back_13579() {
    // Fault row 6: the repaired-event insert is rejected after the
    // payload UPDATE ran; the whole repair rolls back.
    let d = start("event", Fault::None);
    let id = seed(&d, "blocked", Some(QUARANTINE));
    direct(&d)
        .execute_batch(
            "CREATE TRIGGER reject_repaired BEFORE INSERT ON events \
             WHEN NEW.kind = 'repaired' \
             BEGIN SELECT RAISE(ABORT, 'event rejected'); END;",
        )
        .unwrap();
    let before = snapshot(&d, id);
    let out = verb_repair(&backend(&d), &repair_req(id, false));
    assert_eq!(out["ok"], false, "{out}");
    assert!(
        out["error"]
            .as_str()
            .unwrap_or("")
            .contains("event rejected"),
        "{out}"
    );
    assert_eq!(snapshot(&d, id), before);
    assert!(writer_free(&d));
}

#[test]
fn pre_commit_transport_failure_rolls_back_13579() {
    // Fault row 7: the store refuses the UPDATE before it runs; the
    // stream is rolled back and nothing is left half-written.
    let d = start("transport", Fault::RejectUpdate);
    let id = seed(&d, "blocked", Some(QUARANTINE));
    let before = snapshot(&d, id);
    let out = verb_repair(&backend(&d), &repair_req(id, false));
    assert_eq!(out["ok"], false, "{out}");
    assert_eq!(logged(&d, "UPDATE tasks"), 1, "one refused UPDATE");
    assert_eq!(snapshot(&d, id), before);
    assert!(writer_free(&d));
}

#[test]
fn lost_commit_reconciles_by_operation_id_13579() {
    // Fault row 8: COMMIT lands but its response is lost. The repair
    // is found by its operation id, reported once, never re-applied.
    let d = start("lost", Fault::LoseCommit);
    let id = seed(&d, "blocked", Some(QUARANTINE));
    let out = verb_repair(&backend(&d), &repair_req(id, false));
    assert_eq!(out["ok"], true, "{out}");
    let (_, status, _, _, repaired) = snapshot(&d, id);
    assert_eq!(status, "queued");
    assert_eq!(repaired, 1, "one repaired event");
    assert_eq!(logged(&d, "UPDATE tasks"), 1, "no second mutation");
    assert!(writer_free(&d));
}

#[test]
fn refused_commit_reports_unknown_and_writes_nothing_13579() {
    // Fault row 8 negative: COMMIT never lands. The repair reports
    // the outcome as unknown and the store keeps its prior state.
    let d = start("refuse", Fault::RefuseCommit);
    let id = seed(&d, "blocked", Some(QUARANTINE));
    let before = snapshot(&d, id);
    let out = verb_repair(&backend(&d), &repair_req(id, false));
    assert_eq!(out["ok"], false, "{out}");
    assert!(
        out["error"]
            .as_str()
            .unwrap_or("")
            .contains("commit outcome unknown"),
        "{out}"
    );
    assert_eq!(snapshot(&d, id), before);
    assert!(writer_free(&d));
}

#[test]
fn dry_run_and_refusals_write_nothing_13579() {
    // Rows 1-2 and the no-audit rule: a dry run, a claimed row and a
    // clean row all leave the task and the event log untouched.
    let d = start("dry", Fault::None);
    let id = seed(&d, "blocked", Some(QUARANTINE));
    let before = snapshot(&d, id);
    let out = verb_repair(&backend(&d), &repair_req(id, true));
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(snapshot(&d, id), before);
    assert_eq!(logged(&d, "UPDATE tasks"), 0);
    assert_eq!(logged(&d, "INSERT INTO events"), 0);
}

#[test]
fn claimed_row_is_refused_without_mutation_13579() {
    // Row 3: a row a worker holds is never mutated, and no audit
    // event is written for the refusal.
    let d = start("claimed", Fault::None);
    let id = seed(&d, "claimed", None);
    let before = snapshot(&d, id);
    let out = verb_repair(&backend(&d), &repair_req(id, false));
    assert_eq!(out["ok"], false, "{out}");
    assert_eq!(snapshot(&d, id), before);
    assert_eq!(logged(&d, "UPDATE tasks"), 0);
    assert_eq!(logged(&d, "INSERT INTO events"), 0);
}

pub(crate) fn seed_claimable(d: &Double, key: &str) -> i64 {
    schema(d);
    // A guard-valid packet: defect_payload() plus the dedupe block
    // the claim guard requires (its absence is the #7709 defect the
    // repair fixtures exercise). The dedupe KEY must likewise pass
    // validate_packet's cross-checks, which the claim guard reruns
    // on the stored row: a repo-health:v1 design pattern whose
    // family is allowed for the payload kind (small_fix -> fix),
    // whose repo matches payload.repo, and whose issue number
    // matches payload.issue.number (7709) — distinct rows differ
    // only by the :dispatch:<hex> suffix. A free-form key is
    // quarantined before any claim lands: the original
    // asg:16909:* seed keys failed the pattern check and left the
    // #16909 oracle tests red without exercising the assignment
    // code at all (lane 0640-DG, run 46311934644).
    let mut payload = defect_payload();
    payload["dedupe"] = json!({"checked_at": "2026-11-29T00:00:00Z", "basis": "16909 broker test"});
    let c = direct(d);
    c.execute(
        "INSERT INTO tasks (queue, title, payload, dedupe_key, priority, status, created_at, updated_at) \
         VALUES ('repo', 'claimable', ?1, ?2, 10, 'queued', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
        rusqlite::params![payload.to_string(), key],
    )
    .expect("seed claimable task");
    c.last_insert_rowid()
}

fn task_progress(d: &Double, id: i64) -> Value {
    let c = direct(d);
    let raw: String = c
        .query_row("SELECT progress FROM tasks WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .expect("task progress");
    serde_json::from_str(&raw).expect("progress is JSON")
}

fn ledger_session(d: &Double, id: i64) -> Option<String> {
    let c = direct(d);
    c.query_row(
        "SELECT session_id FROM repo_task_lane_ledger WHERE task_id = ?1",
        [id],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

fn assignment(d: &Double, worker: &str) -> Option<String> {
    let c = direct(d);
    c.query_row(
        "SELECT session_id FROM worker_session_assignments WHERE worker_id = ?1",
        [worker],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

fn assignment_count(d: &Double) -> i64 {
    direct(d)
        .query_row("SELECT COUNT(*) FROM worker_session_assignments", [], |r| {
            r.get(0)
        })
        .expect("assignment count")
}

fn lease_row(d: &Double, id: i64) -> Option<(String, String, String)> {
    direct(d)
        .query_row(
            "SELECT worker_id, lease_until, heartbeat_at FROM leases WHERE task_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .expect("lease row read")
}

fn task_event_count(d: &Double, id: i64) -> i64 {
    direct(d)
        .query_row(
            "SELECT COUNT(*) FROM events WHERE task_id = ?1",
            [id],
            |r| r.get(0),
        )
        .expect("task event count")
}

fn claimed_event_count(d: &Double, id: i64) -> i64 {
    direct(d)
        .query_row(
            "SELECT COUNT(*) FROM events WHERE task_id = ?1 AND kind = 'claimed'",
            [id],
            |r| r.get(0),
        )
        .expect("claimed event count")
}

#[test]
fn session_less_pick_binds_one_reused_assigned_session_per_worker_16909() {
    // Oracle (#16909, #2072 req 5 R1): a claim that binds no
    // native session mints one durable assigned identity per
    // worker (reserved asg_ namespace), reuses it across the
    // worker's later claims, and writes it where the
    // session-keyed readers already look — progress (with its
    // provenance mark) and repo_task_lane_ledger.session_id.
    let d = start("asg-pick", Fault::None);
    let ids: Vec<i64> = (0..3)
        .map(|i| {
            seed_claimable(
                &d,
                &format!(
                    "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:1690900{}",
                    i + 1
                ),
            )
        })
        .collect();
    let b = backend(&d);
    for _ in 0..2 {
        let out = verb_claim(
            &b,
            &json!({"worker": "codex-worker", "queue": "repo", "lease_seconds": 3600}),
        );
        assert_eq!(out["ok"], true, "{out}");
    }
    let asg = assignment(&d, "codex-worker").expect("an assignment was minted");
    assert!(
        asg.starts_with("asg_"),
        "assigned id lives in the asg_ namespace: {asg}"
    );
    let mut bound = 0;
    for id in &ids {
        let p = task_progress(&d, *id);
        match p["session_id"].as_str() {
            Some(s) if s == asg => {
                bound += 1;
                assert_eq!(
                    p["session_id_source"], "assigned",
                    "provenance is marked: {p}"
                );
                assert_eq!(
                    ledger_session(&d, *id).as_deref(),
                    Some(asg.as_str()),
                    "the ledger column carries the assigned id (the readers' surface)"
                );
            }
            Some(other) => panic!("unexpected session on task {id}: {other}"),
            None => {}
        }
    }
    assert_eq!(
        bound, 2,
        "both of the worker's claims reuse the one assignment"
    );
    // A different session-less worker gets a different identity.
    let out = verb_claim(
        &b,
        &json!({"worker": "main-agent", "queue": "repo", "lease_seconds": 3600}),
    );
    assert_eq!(out["ok"], true, "{out}");
    let other = assignment(&d, "main-agent").expect("second worker assignment");
    assert!(other.starts_with("asg_"));
    assert_ne!(other, asg, "distinct workers hold distinct assignments");
    assert_eq!(assignment_count(&d), 2, "one assignment row per worker");
}

#[test]
fn native_session_claim_mints_no_assignment_16909() {
    // Oracle: the assignment exists only for session-less claims.
    // A claim naming its native session binds exactly that, with
    // no assigned provenance and no assignment row.
    let d = start("asg-native", Fault::None);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:16909004",
    );
    let b = backend(&d);
    let out = verb_claim(
        &b,
        &json!({"worker": "oc-worker", "queue": "repo", "session_id": "ses_native16909", "lease_seconds": 3600}),
    );
    assert_eq!(out["ok"], true, "{out}");
    let p = task_progress(&d, id);
    assert_eq!(p["session_id"], "ses_native16909");
    assert!(
        p.get("session_id_source").is_none(),
        "a native bind carries no assigned provenance: {p}"
    );
    assert_eq!(
        assignment_count(&d),
        0,
        "no assignment is minted for a native claim"
    );
}

#[test]
fn assigned_pickup_yields_to_the_claimants_native_bind_16909() {
    // Oracle: the pickup assignment is a placeholder identity.
    // A session-less by-id claim binds it; when the claimant's
    // real session binds later (verb_bind), the native session
    // replaces the assigned ID in progress and the ledger and
    // the provenance mark goes with it — while a second,
    // different native session still refuses, as before.
    let d = start("asg-bind", Fault::None);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:16909005",
    );
    let b = backend(&d);
    let claimed = claim_by_id(
        &b,
        id,
        Some("repo"),
        "fallback-worker",
        &None,
        3600,
        None,
        &None,
        None,
        None,
        &None,
        None,
    )
    .expect("by-id claim runs")
    .expect("the seeded task is claimable by id");
    assert_eq!(claimed["status"], "claimed", "{claimed}");
    let p = task_progress(&d, id);
    let asg = p["session_id"]
        .as_str()
        .expect("a session-less by-id claim binds the assigned session")
        .to_string();
    assert!(asg.starts_with("asg_"), "{asg}");
    assert_eq!(p["session_id_source"], "assigned");
    assert_eq!(ledger_session(&d, id).as_deref(), Some(asg.as_str()));
    let bound = verb_bind(
        &b,
        &json!({"task_id": id, "worker": "fallback-worker", "session_id": "ses_real16909"}),
    );
    assert_eq!(bound["ok"], true, "{bound}");
    let p = task_progress(&d, id);
    assert_eq!(p["session_id"], "ses_real16909");
    assert!(
        p.get("session_id_source").is_none(),
        "the assigned provenance mark is gone with the assigned id: {p}"
    );
    assert_eq!(ledger_session(&d, id).as_deref(), Some("ses_real16909"));
    let refused = verb_bind(
        &b,
        &json!({"task_id": id, "worker": "fallback-worker", "session_id": "ses_other16909"}),
    );
    assert_eq!(
        refused["ok"], false,
        "a native-vs-native conflict still refuses: {refused}"
    );
}

fn origination_count(d: &Double) -> i64 {
    let c = direct(d);
    c.query_row("SELECT COUNT(*) FROM origination_mappings", [], |r| {
        r.get(0)
    })
    .expect("origination count")
}

#[test]
fn d1_claim_and_lease_mirror_land_together_22556() {
    // Oracle: a successful Hrana claim must leave the task row, D1
    // leases mirror, and claimed event describing the same lease.
    let d = start("claim-lease-22556", Fault::None);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:16909501",
    );
    let b = backend(&d);
    let out = verb_claim(
        &b,
        &json!({
            "worker": "repo-worker-code",
            "queue": "repo",
            "lane": "any-a",
            "lease_seconds": 2700,
            "session_id": "ses_claim_lease_22556",
        }),
    );
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["row"]["id"], id);
    assert_eq!(out["row"]["status"], "claimed");
    let lease = lease_row(&d, id).expect("claim installs its lease mirror");
    assert_eq!(lease.0, "repo-worker-code");
    assert_eq!(out["row"]["worker_id"], lease.0);
    assert_eq!(out["row"]["lease_until"], lease.1);
    assert_eq!(claimed_event_count(&d, id), 1, "one claimed event");
}

#[test]
fn d1_claim_lease_mirror_failure_leaves_task_unclaimed_22556() {
    // Oracle: SQLite/D1 statement atomicity includes the lease-mirror
    // trigger; if its insert fails, the conditional task UPDATE itself
    // rolls back and no claim event or standalone lease is left behind.
    let d = start("claim-lease-reject-22556", Fault::None);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:16909502",
    );
    direct(&d)
        .execute_batch(
            "CREATE TRIGGER reject_claim_lease BEFORE INSERT ON leases BEGIN SELECT RAISE(ABORT, 'claim lease insert refused'); END;",
        )
        .expect("install lease-write fault on the disposable D1 double");
    let b = backend(&d);
    let out = verb_claim(
        &b,
        &json!({
            "worker": "repo-worker-code",
            "queue": "repo",
            "lane": "any-a",
            "lease_seconds": 2700,
            "session_id": "ses_claim_lease_22556",
        }),
    );
    assert_eq!(out["ok"], false, "{out}");
    assert!(
        out["error"]
            .as_str()
            .unwrap_or("")
            .contains("claim lease insert refused"),
        "{out}"
    );
    let rows = b
        .query_objs(
            "SELECT status, worker_id, claimed_at, lease_until, attempts FROM tasks WHERE id = ?",
            &[Arg::Int(id)],
            &[],
        )
        .expect("read task after refused claim");
    assert_eq!(rows[0]["status"], "queued");
    assert!(rows[0]["worker_id"].is_null());
    assert!(rows[0]["claimed_at"].is_null());
    assert!(rows[0]["lease_until"].is_null());
    assert_eq!(rows[0]["attempts"], 0);
    assert_eq!(lease_row(&d, id), None);
    assert_eq!(task_event_count(&d, id), 0);
}

#[test]
fn d1_heartbeat_cannot_extend_a_reclaimed_lease_22556() {
    // Oracle: the double reclaims the same row after claimed_by reads
    // it but before the heartbeat UPDATE. The holder tuple guard must
    // refuse the stale heartbeat, preserving the new task and lease.
    let d = start("heartbeat-reclaim-22556", Fault::ReclaimBeforeHeartbeat);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:16909503",
    );
    let b = backend(&d);
    let claimed = verb_claim(
        &b,
        &json!({
            "worker": "repo-worker-code",
            "queue": "repo",
            "lane": "any-a",
            "lease_seconds": 2700,
            "session_id": "ses_claim_lease_22556",
        }),
    );
    assert_eq!(claimed["ok"], true, "{claimed}");
    let events_before = task_event_count(&d, id);

    let heartbeat = verb_heartbeat(
        &b,
        &json!({
            "task_id": id,
            "worker": "repo-worker-code",
            "lane": "any-a",
            "extend_seconds": 7200,
            "progress": {"heartbeat": "must-not-land"},
        }),
    );
    assert_eq!(heartbeat["ok"], false, "{heartbeat}");
    assert_eq!(heartbeat["exit"], 5, "{heartbeat}");
    assert!(
        heartbeat["error"]
            .as_str()
            .unwrap_or("")
            .contains(&format!("heartbeat_task: claim for task {id} changed")),
        "{heartbeat}"
    );

    let rows = b
        .query_objs(
            "SELECT status, worker_id, claimed_at, lease_until, lane_id, attempts, progress FROM tasks WHERE id = ?",
            &[Arg::Int(id)],
            &["progress"],
        )
        .expect("read new holder after stale heartbeat");
    assert_eq!(rows[0]["status"], "claimed");
    assert_eq!(rows[0]["worker_id"], "repo-worker-code");
    assert_eq!(rows[0]["claimed_at"], "2099-01-01T00:00:00Z");
    assert_eq!(rows[0]["lease_until"], "2099-01-01T00:00:00Z");
    assert_eq!(rows[0]["lane_id"], "any-b");
    assert_eq!(rows[0]["attempts"], 2);
    assert_eq!(rows[0]["progress"], json!({"holder": "lane-b"}));
    assert_eq!(
        lease_row(&d, id),
        Some((
            "repo-worker-code".to_string(),
            "2099-01-01T00:00:00Z".to_string(),
            "2099-01-01T00:00:00Z".to_string(),
        ))
    );
    assert_eq!(task_event_count(&d, id), events_before);
}

#[test]
fn origination_record_readback_16909() {
    // Oracle (#16909, #2072 req 5 R2a): recording that one
    // OpenClaw context started one OpenCode session persists
    // every field of the mapping in the queue DB, readable back
    // through the broker seam — the record the slice-1/4
    // attribution consumers were missing.
    let d = start("orig-record", Fault::None);
    schema(&d);
    let b = backend(&d);
    // Blank identities are typed rejections, never stored rows.
    let no_worker = verb_origination_record(
        &b,
        &json!({"openclaw_context_id": "ocx_ctx_16909", "opencode_session_id": "ses_orig16909"}),
    );
    assert_eq!(no_worker["ok"], false, "{no_worker}");
    let blank_ctx = verb_origination_record(
        &b,
        &json!({"openclaw_context_id": "  ", "opencode_session_id": "ses_orig16909", "worker": "openclaw-host"}),
    );
    assert_eq!(blank_ctx["ok"], false, "{blank_ctx}");
    assert_eq!(origination_count(&d), 0, "refusals write nothing");

    let out = verb_origination_record(
        &b,
        &json!({
            "openclaw_context_id": "ocx_ctx_16909",
            "opencode_session_id": "ses_orig16909",
            "worker": "openclaw-host",
            "started_at": "2026-11-29T21:00:00Z",
        }),
    );
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["created"], true, "{out}");
    let row = &out["row"];
    assert_eq!(row["openclaw_context_id"], "ocx_ctx_16909");
    assert_eq!(row["opencode_session_id"], "ses_orig16909");
    assert_eq!(row["started_at"], "2026-11-29T21:00:00Z");
    assert_eq!(row["worker"], "openclaw-host");

    // The stored row itself, read directly, carries the same
    // fields — the verb's readback is not a request echo.
    let c = direct(&d);
    let (ctx, ses, started, worker): (String, String, String, String) = c
        .query_row(
            "SELECT openclaw_context_id, opencode_session_id, started_at, worker \
             FROM origination_mappings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .expect("stored origination row");
    assert_eq!(
        (
            ctx.as_str(),
            ses.as_str(),
            started.as_str(),
            worker.as_str()
        ),
        (
            "ocx_ctx_16909",
            "ses_orig16909",
            "2026-11-29T21:00:00Z",
            "openclaw-host"
        )
    );

    // Readback through the list seam, by session and by context.
    let by_session = verb_origination_list(&b, &json!({"opencode_session_id": "ses_orig16909"}));
    assert_eq!(by_session["ok"], true, "{by_session}");
    assert_eq!(by_session["count"], 1);
    assert_eq!(
        by_session["rows"][0]["row"]["openclaw_context_id"],
        "ocx_ctx_16909"
    );
    let by_context = verb_origination_list(&b, &json!({"openclaw_context_id": "ocx_ctx_16909"}));
    assert_eq!(by_context["count"], 1);
    // Neither key (or both) is a usage error, not an empty list.
    let neither = verb_origination_list(&b, &json!({}));
    assert_eq!(neither["ok"], false, "{neither}");
}

#[test]
fn origination_projection_shape_16909() {
    // Oracle (#16909, #2072 req 5 R2a): the stored record
    // projects into the existing OperationMapping shape with no
    // new shape and no reader change — operation_id carries the
    // originating context identity, session_id the OpenCode
    // session id, remote_ids carries the OpenClaw context id.
    let d = start("orig-projection", Fault::None);
    schema(&d);
    let b = backend(&d);
    let out = verb_origination_record(
        &b,
        &json!({
            "openclaw_context_id": "ocx_ctx_proj",
            "opencode_session_id": "ses_proj16909",
            "worker": "openclaw-host",
            "started_at": "2026-11-29T21:05:00Z",
        }),
    );
    assert_eq!(out["ok"], true, "{out}");

    // The verb's own projection payload.
    let m = &out["operation_mapping"];
    assert_eq!(m["operation_id"], "ocx_ctx_proj");
    assert_eq!(m["session_id"], "ses_proj16909");
    assert_eq!(m["outbox_id"], Value::Null);
    assert_eq!(m["remote_ids"], json!(["ocx_ctx_proj"]));

    // The typed projection the classifier consumes.
    let typed = origination_to_operation_mapping(&out["row"]).expect("the stored row projects");
    assert_eq!(typed.operation_id, "ocx_ctx_proj");
    assert_eq!(typed.session_id, "ses_proj16909");
    assert_eq!(typed.outbox_id, None);
    assert_eq!(typed.remote_ids, vec!["ocx_ctx_proj".to_string()]);

    // The list seam carries the same projection per entry.
    let listed = verb_origination_list(&b, &json!({"opencode_session_id": "ses_proj16909"}));
    assert_eq!(
        listed["rows"][0]["operation_mapping"]["operation_id"],
        "ocx_ctx_proj"
    );
    assert_eq!(
        listed["rows"][0]["operation_mapping"]["remote_ids"],
        json!(["ocx_ctx_proj"])
    );
}

#[test]
fn origination_record_duplicate_is_idempotent_16909() {
    // Oracle (#16909, #2072 req 5 R2a): recording the same
    // (context, session) pair twice is idempotent — one record,
    // no error, no duplicate; the first write wins, so a
    // re-creation attempt with different marks changes nothing.
    let d = start("orig-idempotent", Fault::None);
    schema(&d);
    let b = backend(&d);
    let first = verb_origination_record(
        &b,
        &json!({
            "openclaw_context_id": "ocx_ctx_dup",
            "opencode_session_id": "ses_dup16909",
            "worker": "openclaw-host",
            "started_at": "2026-11-29T21:10:00Z",
        }),
    );
    assert_eq!(first["created"], true, "{first}");
    let again = verb_origination_record(
        &b,
        &json!({
            "openclaw_context_id": "ocx_ctx_dup",
            "opencode_session_id": "ses_dup16909",
            "worker": "another-host",
            "started_at": "2026-11-29T21:11:00Z",
        }),
    );
    assert_eq!(
        again["ok"], true,
        "a duplicate record is not an error: {again}"
    );
    assert_eq!(again["created"], false, "{again}");
    assert_eq!(
        again["row"]["worker"], "openclaw-host",
        "the first write wins"
    );
    assert_eq!(again["row"]["started_at"], "2026-11-29T21:10:00Z");
    assert_eq!(origination_count(&d), 1, "one record for the pair");

    // A different session under the same context is a different
    // pair and does record.
    let other = verb_origination_record(
        &b,
        &json!({
            "openclaw_context_id": "ocx_ctx_dup",
            "opencode_session_id": "ses_dup_other",
            "worker": "openclaw-host",
            "started_at": "2026-11-29T21:12:00Z",
        }),
    );
    assert_eq!(other["created"], true, "{other}");
    assert_eq!(origination_count(&d), 2);
}

#[test]
fn open_stream_holds_the_writer_until_ended_13579() {
    // Rows 4-5: while a repair stream is open, a concurrent writer
    // on another connection is refused; ending the stream frees it.
    let d = start("lock", Fault::None);
    schema(&d);
    let tx = backend(&d).begin_stream().expect("open stream");
    assert!(!writer_free(&d), "a second writer must wait");
    tx.end_stream(false).expect("rollback");
    assert!(writer_free(&d));
}

#[test]
fn immediate_enqueue_admission_serializes_same_key_and_keeps_historical_duplicates_35326() {
    // Oracle: both overlapping admissions observe the same live task,
    // while a legacy duplicate-key history remains loadable. The first
    // writer deliberately pauses after its empty lookup; the second
    // cannot perform its lookup until the first commits BEGIN IMMEDIATE.
    let d = start("enqueue-dedupe-race", Fault::None);
    schema(&d);
    let setup = direct(&d);
    setup
        .execute(
            "INSERT INTO tasks (queue, dedupe_key, status, created_at, updated_at) VALUES
             ('legacy', 'old-key', 'done', '2026-01-01', '2026-01-01'),
             ('legacy', 'old-key', 'done', '2026-01-02', '2026-01-02')",
            [],
        )
        .expect("historical duplicate keys remain valid");

    let after_first_read = Arc::new(std::sync::Barrier::new(2));
    let allow_first_commit = Arc::new(std::sync::Barrier::new(2));
    let db_a = d.path.clone();
    let read_a = Arc::clone(&after_first_read);
    let commit_a = Arc::clone(&allow_first_commit);
    let first = std::thread::spawn(move || {
        let conn = Connection::open(db_a).expect("first connection");
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .expect("first lock wait");
        conn.execute_batch("BEGIN IMMEDIATE").expect("first begin");
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM tasks WHERE queue='race' AND dedupe_key='same' \
                 AND status IN ('queued','claimed','parked','blocked') ORDER BY id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .expect("first live-key lookup");
        read_a.wait();
        commit_a.wait();
        let id = match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO tasks (queue, dedupe_key, status, created_at, updated_at) \
                     VALUES ('race', 'same', 'queued', '2026-01-01', '2026-01-01')",
                    [],
                )
                .expect("first insert");
                conn.last_insert_rowid()
            }
        };
        conn.execute_batch("COMMIT").expect("first commit");
        id
    });

    after_first_read.wait();
    let db_b = d.path.clone();
    let (second_started, second_ready) = std::sync::mpsc::channel();
    let second = std::thread::spawn(move || {
        let conn = Connection::open(db_b).expect("second connection");
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .expect("second lock wait");
        second_started
            .send(())
            .expect("signal second admission start");
        conn.execute_batch("BEGIN IMMEDIATE")
            .expect("second waits then begins");
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM tasks WHERE queue='race' AND dedupe_key='same' \
                 AND status IN ('queued','claimed','parked','blocked') ORDER BY id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .expect("second live-key lookup");
        let id = match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO tasks (queue, dedupe_key, status, created_at, updated_at) \
                     VALUES ('race', 'same', 'queued', '2026-01-01', '2026-01-01')",
                    [],
                )
                .expect("second insert");
                conn.last_insert_rowid()
            }
        };
        conn.execute_batch("COMMIT").expect("second commit");
        id
    });
    second_ready
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("second admission starts while first holds the transaction");
    std::thread::sleep(std::time::Duration::from_millis(25));
    allow_first_commit.wait();

    let first_id = first.join().expect("first admission completes");
    let second_id = second.join().expect("second admission completes");
    assert_eq!(first_id, second_id, "both admissions resolve to one task");
    let count: i64 = direct(&d)
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE queue='race' AND dedupe_key='same' \
             AND status IN ('queued','claimed','parked','blocked')",
            [],
            |r| r.get(0),
        )
        .expect("count live rows");
    assert_eq!(count, 1, "exactly one live row exists for the key");
}

#[test]
fn enqueue_dedupe_override_still_files_deliberate_parallel_work_35326() {
    // Oracle: transaction serialization preserves both sides of #10627:
    // a second live filing for the same issue work identity without
    // `dedupe_override` is absorbed, while declaring `dedupe_override`
    // with a distinct dispatch-suffixed key files deliberate parallel work.
    let d = start("enqueue-dedupe-override", Fault::None);
    schema(&d);
    let t = backend(&d);
    let base_key = "repo-health:v1:fix:developing-today/code:issue:35326";
    let packet = |dedupe_key: &str, override_reason: Option<&str>| {
        let mut payload = json!({
            "schema": "repo-task/v1", "kind": "small_fix",
            "repo": "developing-today/code", "problem": "p",
            "priority_reason": "r", "evidence": ["e"],
            "acceptance": ["a"], "tests": ["t"], "context_refs": [],
            "scope": {"include": ["x"], "exclude": ["y"]},
            "risk": {"level": "low", "flags": []},
            "timebox_minutes": 45, "issue": {"number": 35326},
            "dedupe": {"checked_at": "2026-11-14T00:00:00Z", "basis": "test"}
        });
        if let Some(reason) = override_reason {
            payload["dedupe_override"] = json!(reason);
        }
        json!({
            "title": format!("parallel enqueue {dedupe_key}"),
            "priority": 30,
            "dedupe_key": dedupe_key,
            "payload": payload,
        })
    };
    let first = verb_enqueue(
        &t,
        &json!({"queue": "repo-health-code-pilot", "packet": packet(base_key, None)}),
    );
    assert_eq!(first["ok"], true, "{first}");

    let parallel_key = format!("{base_key}:dispatch:0123abcd");
    let absorbed = verb_enqueue(
        &t,
        &json!({"queue": "repo-health-code-pilot", "packet": packet(&parallel_key, None)}),
    );
    assert_eq!(absorbed["ok"], true, "{absorbed}");
    assert_eq!(absorbed["row"]["id"], first["row"]["id"], "{absorbed}");
    assert!(
        absorbed["work_identity_collision"].is_object(),
        "without override, same work identity must absorb: {absorbed}"
    );

    let second = verb_enqueue(
        &t,
        &json!({
            "queue": "repo-health-code-pilot",
            "packet": packet(&parallel_key, Some("parallel regression fixture"))
        }),
    );
    assert_eq!(second["ok"], true, "{second}");
    assert_ne!(first["row"]["id"], second["row"]["id"], "{second}");
    let count: i64 = direct(&d)
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE queue='repo-health-code-pilot' \
             AND dedupe_key LIKE 'repo-health:v1:fix:developing-today/code:issue:35326%'",
            [],
            |r| r.get(0),
        )
        .expect("count parallel tasks");
    assert_eq!(count, 2);
}

#[test]
fn enqueue_atomically_rolls_back_task_when_event_write_fails_in_stream() {
    // Oracle (reference SQLite transaction atomicity): because `event()`
    // runs inside `verb_enqueue()`'s open `BEGIN IMMEDIATE` stream without
    // nested BEGIN/COMMIT, an `events` insert failure aborts and rolls back
    // the entire enqueue transaction (leaving zero tasks/events/history/links)
    // and surfaces the trigger's exact error message.
    let d = start("enqueue-event-rollback", Fault::None);
    schema(&d);
    direct(&d)
        .execute_batch(
            "CREATE TRIGGER reject_enqueued_event BEFORE INSERT ON events \
             WHEN NEW.kind = 'enqueued' \
             BEGIN SELECT RAISE(ABORT, 'injected enqueue event error'); END;",
        )
        .expect("install event rejection trigger");
    let t = backend(&d);
    let packet = json!({
        "title": "rollback atomicity test",
        "priority": 30,
        "dedupe_key": "repo-health:v1:fix:developing-today/code:issue:35399",
        "payload": {
            "schema": "repo-task/v1", "kind": "small_fix",
            "repo": "developing-today/code", "problem": "p",
            "priority_reason": "r", "evidence": ["e"],
            "acceptance": ["a"], "tests": ["t"], "context_refs": [],
            "scope": {"include": ["x"], "exclude": ["y"]},
            "risk": {"level": "low", "flags": []},
            "timebox_minutes": 45, "issue": {"number": 35399},
            "dedupe": {"checked_at": "2026-11-14T00:00:00Z", "basis": "test"}
        }
    });
    let out = verb_enqueue(
        &t,
        &json!({"queue": "repo-health-code-pilot", "packet": packet}),
    );
    assert_eq!(out["ok"], false, "{out}");
    assert_eq!(out["exit"], 4, "{out}");
    assert!(
        out["error"]
            .as_str()
            .unwrap_or("")
            .contains("injected enqueue event error"),
        "expected trigger error without rollback masking: {out}"
    );
    let conn = direct(&d);
    let tasks: i64 = conn
        .query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))
        .expect("count tasks");
    let events: i64 = conn
        .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
        .expect("count events");
    let history: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_history", [], |r| r.get(0))
        .expect("count task_history");
    let links: i64 = conn
        .query_row("SELECT COUNT(*) FROM queue_links", [], |r| r.get(0))
        .expect("count queue_links");
    assert_eq!(
        (tasks, events, history, links),
        (0, 0, 0, 0),
        "failed enqueue stream must roll back every write atomically"
    );
}

/// #26841: make the next `n` claim UPDATEs on `tasks` match no row,
/// exactly as a competing claimer taking the picked row first does
/// (RAISE(IGNORE) skips the row, so the statement reports 0 rows).
fn lose_claim_races(d: &Double, n: i64) {
    direct(d)
        .execute_batch(&format!(
            "CREATE TABLE lose_n (n INTEGER NOT NULL); INSERT INTO lose_n VALUES ({n}); \
             CREATE TRIGGER lose_claim_race BEFORE UPDATE ON tasks \
             WHEN NEW.status = 'claimed' AND (SELECT n FROM lose_n) > 0 \
             BEGIN UPDATE lose_n SET n = n - 1; SELECT RAISE(IGNORE); END;"
        ))
        .expect("install race-loss fault on the disposable D1 double");
}

fn claim_req_26841() -> Value {
    json!({
        "worker": "repo-worker-code",
        "queue": "repo",
        "lane": "any-a",
        "lease_seconds": 2700,
        "session_id": "ses_contention_26841",
    })
}

#[test]
fn claim_reports_race_losses_before_a_win_26841() {
    // Oracle: one lost race, then the re-pick wins. The response
    // carries race_losses = 1 and no contention outcome.
    let d = start("race-loss-26841", Fault::None);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:2684100a",
    );
    lose_claim_races(&d, 1);
    let out = verb_claim(&backend(&d), &claim_req_26841());
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["row"]["id"], id, "{out}");
    assert_eq!(out["row"]["status"], "claimed");
    assert_eq!(out["race_losses"], 1, "{out}");
    assert!(out.get("outcome").is_none(), "{out}");
}

#[test]
fn claim_reports_contention_exhaustion_26841() {
    // Oracle: every re-pick loses until the 32-race budget runs out.
    // The null row says contention_exhausted with race_losses = 32,
    // while the row stays queued and claimable.
    let d = start("race-exhausted-26841", Fault::None);
    let id = seed_claimable(
        &d,
        "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:2684100b",
    );
    lose_claim_races(&d, 100);
    let out = verb_claim(&backend(&d), &claim_req_26841());
    assert_eq!(out["ok"], true, "{out}");
    assert!(out["row"].is_null(), "{out}");
    assert_eq!(out["race_losses"], 32, "{out}");
    assert_eq!(out["outcome"], "contention_exhausted", "{out}");
    let status: String = direct(&d)
        .query_row("SELECT status FROM tasks WHERE id = ?1", [id], |r| r.get(0))
        .expect("task status");
    assert_eq!(status, "queued");
}

#[test]
fn quiet_claim_reports_zero_race_losses_26841() {
    // Oracle: an uncontended empty pick reports race_losses = 0 and
    // no contention outcome, so clients keep the count-based line.
    let d = start("race-quiet-26841", Fault::None);
    schema(&d);
    let out = verb_claim(&backend(&d), &claim_req_26841());
    assert_eq!(out["ok"], true, "{out}");
    assert!(out["row"].is_null(), "{out}");
    assert_eq!(out["race_losses"], 0, "{out}");
    assert!(out.get("outcome").is_none(), "{out}");
}
