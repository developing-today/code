//! turso_queue::lifecycle_flow — post-claim lifecycle flow:
//! envelope check, claim-flow verb, holder guards, heartbeat
//! (envelope_is_ok, verb_claim_flow, claimed_by,
//! not_claimed_reason, foreign_lane_claim, holder_guard_args,
//! claim_changed, verb_heartbeat).
//!
//! Split from turso_queue::lifecycle for #16255
//! (production-line guard): a sequential, behavior-preserving
//! module split. The parent module re-exports every item, so
//! all crate paths are unchanged.

use super::*;

/// Whether a broker envelope reports success.
pub(crate) fn envelope_is_ok(v: &Value) -> bool {
    v.get("ok").and_then(|o| o.as_bool()) == Some(true)
}

/// #5757-A: claim + lane-assign + session-bind in one broker
/// round trip — the composition of the three verbs, in order,
/// with the same semantics as calling them in sequence: the
/// claim step's error envelope, or an empty claim, returns
/// verbatim and later steps are not attempted. A LANE/BIND
/// failure is different: the claim has already committed, so it
/// answers as a partial success (ok envelope + claimed row +
/// `claim_flow_partial` naming the failed step), never as an
/// error envelope — a retryable error there would make the
/// client's call_result replay the WHOLE flow and claim a
/// second task, leaking this one (Codex P1 on PR #8493).
/// The caller finishes the failed step with the single-verb
/// /lane or /bind call for this task id. The answer carries
/// every step's row: `row` is the claimed task row (the shape
/// /claim answers and the client's claim_output consumes);
/// `lane_row` and `bind_row` are exactly what /lane and /bind
/// answer in the three-verb flow.
pub(crate) fn verb_claim_flow(t: &TursoBackend, req: &Value) -> Value {
    if let Err(e) = crate::client::claim_flow_precheck(req) {
        return fail(2, e);
    }
    let claim = verb_claim(t, req);
    if !envelope_is_ok(&claim) {
        return claim;
    }
    let row = claim.get("row").cloned().unwrap_or(Value::Null);
    if row.is_null() {
        return claim;
    }
    let task_id = row.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let mut lane_req = req.clone();
    if let Some(obj) = lane_req.as_object_mut() {
        obj.insert("task_id".to_string(), json!(task_id));
    }
    let lane = verb_lane(t, &lane_req);
    if !envelope_is_ok(&lane) {
        return ok(json!({
            "row": row,
            "claim_flow_partial": {
                "step": "lane",
                "exit": lane.get("exit").cloned().unwrap_or(Value::Null),
                "error": lane.get("error").cloned().unwrap_or(Value::Null),
            },
        }));
    }
    let bind_req = json!({
        "task_id": task_id,
        "worker": req.get("worker"),
        "session_id": req.get("session_id"),
        "launched_by": req.get("launched_by"),
    });
    let bind = verb_bind(t, &bind_req);
    if !envelope_is_ok(&bind) {
        return ok(json!({
            "row": row,
            "lane_row": lane.get("row").cloned().unwrap_or(Value::Null),
            "claim_flow_partial": {
                "step": "bind",
                "exit": bind.get("exit").cloned().unwrap_or(Value::Null),
                "error": bind.get("error").cloned().unwrap_or(Value::Null),
            },
        }));
    }
    ok(json!({
        "row": row,
        "lane_row": lane.get("row").cloned().unwrap_or(Value::Null),
        "bind_row": bind.get("row").cloned().unwrap_or(Value::Null),
    }))
}

/// Shared guard for the claimed-by verbs: returns the task row or
/// the PG-shaped refusal.
///
/// #6985: every scheduled lane claims as the same worker
/// (repo-worker-code), so a worker match alone let one lane
/// heartbeat, checkpoint, park or complete another lane's live
/// claim — the second lane's verbs all succeeded and the overlap
/// showed only on GitHub as two agent notes. When the request
/// names the caller's lane (`lane`, a registry lane id) and the
/// row records the claiming lane, the two must agree. Either side
/// missing keeps the worker-only check (older callers, claims made
/// with no --lane).
pub(crate) fn claimed_by(
    t: &TursoBackend,
    task_id: i64,
    worker: &str,
    verb: &str,
    req: &Value,
) -> Result<Value, Value> {
    match get_task(t, task_id) {
        Ok(Some(row))
            if row.get("status").and_then(|v| v.as_str()) == Some("claimed")
                && row.get("worker_id").and_then(|v| v.as_str()) == Some(worker) =>
        {
            if let Some((holder, caller)) = foreign_lane_claim(&row, req) {
                let _ = event(
                    t,
                    Some(worker),
                    Some(task_id),
                    "claim_refused",
                    &json!({
                        "via": verb,
                        "reason": "claimed_by_another_lane",
                        "holder_lane_id": holder,
                        "caller_lane_id": caller,
                    }),
                );
                return Err(fail(
                    5,
                    format!(
                        "{verb}: task {task_id} is not claimed by {worker} on lane {caller}: lane {holder} holds it"
                    ),
                ));
            }
            Ok(row)
        }
        Ok(row) => {
            // #12618: say what the task is now, so a worker whose
            // claim lapsed can tell that from a claim held under
            // another name. The latest claim or lease expiry is read
            // fail-soft: a miss only drops the lease detail.
            let last_event = row.as_ref().and_then(|_| {
                t.query_objs(
                    "SELECT worker_id, kind, created_at FROM events WHERE task_id = ? \
                     AND kind IN ('claimed', 'lease_expired') ORDER BY id DESC LIMIT 1",
                    &[Arg::Int(task_id)],
                    &[],
                )
                .ok()
                .and_then(|rows| rows.into_iter().next())
            });
            Err(fail(
                5,
                format!(
                    "{verb}: task {task_id} is not claimed by {worker}: {}",
                    not_claimed_reason(row.as_ref(), last_event.as_ref(), worker)
                ),
            ))
        }
        Err(e) => Err(terr(e)),
    }
}

/// Why a task is not claimed by `worker`, for the claimed-by
/// refusal (#12618): the task's status and holder, and, when the
/// task's latest claim or lease expiry (`last_event`) is this
/// worker's own lease expiring, that the claim
/// lapsed and the task went back to the queue, so it must be claimed
/// again before it can be completed.
pub(crate) fn not_claimed_reason(
    row: Option<&Value>,
    last_event: Option<&Value>,
    worker: &str,
) -> String {
    let Some(row) = row else {
        return "no such task".to_string();
    };
    let status = row
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let holder = row
        .get("worker_id")
        .and_then(|v| v.as_str())
        .filter(|w| !w.is_empty());
    let mut reason = match (status, holder) {
        ("claimed", Some(h)) => format!("it is claimed by {h}"),
        (s, _) => format!("it is {s}"),
    };
    let field = |key: &str| last_event.and_then(|e| e.get(key)).and_then(|v| v.as_str());
    if status != "claimed"
        && field("kind") == Some("lease_expired")
        && field("worker_id") == Some(worker)
    {
        reason.push_str(&format!(
            "; {worker}'s lease expired{} and the task went back to the queue, so claim it \
             again before completing it (heartbeat to keep a lease; checkpoint saves \
             progress but does not renew it)",
            field("created_at")
                .map(|at| format!(" at {at}"))
                .unwrap_or_default()
        ));
    }
    reason
}

/// The (holder lane, caller lane) pair when a claimed row's lane
/// and the request's lane are both registry lane ids and differ
/// (#6985). An execution mode ("direct", "opencode") or a missing
/// lane on either side is no lane identity and never refuses.
pub(crate) fn foreign_lane_claim(row: &Value, req: &Value) -> Option<(String, String)> {
    let caller = req_str(req, "lane")
        .map(str::trim)
        .filter(|l| !l.is_empty())?;
    let holder = row
        .get("lane_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|l| !l.is_empty())?;
    if matches!(caller, "direct" | "opencode") || matches!(holder, "direct" | "opencode") {
        return None;
    }
    (caller != holder).then(|| (holder.to_string(), caller.to_string()))
}

/// #9487 (REL-02 design record §10): the holder guard every
/// holder write carries. `claimed_by` reads the claim, then the
/// write commits later; an unconditional `WHERE id = ?` let a
/// writer whose claim lapsed and was re-taken in that window
/// overwrite the new holder's row. The guard is the heartbeat's
/// claim tuple (heartbeat.sql), so a write lands only while the
/// claim it read is still the claim on the row. Lanes share one
/// worker id, so worker_id alone would not tell two claims apart;
/// claimed_at, lane_id and attempts do.
pub(crate) const HOLDER_GUARD: &str = " AND status = 'claimed' AND worker_id = ? AND claimed_at IS ? AND lane_id IS ? AND attempts = ?";

/// The four arguments that bind HOLDER_GUARD, taken from the row
/// `claimed_by` returned.
pub(crate) fn holder_guard_args(worker: &str, row: &Value) -> [Arg; 4] {
    [
        Arg::Text(worker.to_string()),
        arg_str(row["claimed_at"].as_str()),
        arg_str(row["lane_id"].as_str()),
        Arg::Int(row["attempts"].as_i64().unwrap_or(0)),
    ]
}

/// The refusal a guarded holder write returns when it matched no
/// row: the claim changed between the read and the write, and
/// nothing was written.
pub(crate) fn claim_changed(verb: &str, task_id: i64) -> Value {
    fail(
        5,
        format!("{verb}: claim for task {task_id} changed before the write committed"),
    )
}

pub(crate) fn verb_heartbeat(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker").unwrap_or("").to_string();
    let extend = req_i64(req, "extend_seconds").unwrap_or(HEARTBEAT_DEFAULT_EXTEND_SECONDS);
    let row = match claimed_by(t, task_id, &worker, "heartbeat_task", req) {
        Ok(r) => r,
        Err(v) => return v,
    };
    let progress = merge_obj(
        &row.get("progress").cloned().unwrap_or(json!({})),
        &req.get("progress").cloned().unwrap_or(json!({})),
    );
    // Compare against the deadline in the row at write time. The trigger
    // installed with the schema mirrors the effective deadline in this same
    // statement, including on an early heartbeat that only updates progress.
    let sql = format!("{} RETURNING {TASK_COLS}", include_str!("heartbeat.sql"));
    let result = t.query_objs(
        &sql,
        &[
            Arg::Text(after_iso(extend)),
            Arg::Text(progress.to_string()),
            Arg::Text(now_iso()),
            Arg::Int(task_id),
            Arg::Text(worker.clone()),
            arg_str(row["claimed_at"].as_str()),
            arg_str(row["lane_id"].as_str()),
            Arg::Int(row["attempts"].as_i64().unwrap_or(0)),
        ],
        &TASK_JSON_COLS,
    );
    let mut rows = match result {
        Ok(rows) => rows,
        Err(e) => return terr(e),
    };
    let Some(updated) = rows.pop() else {
        return fail(
            5,
            format!("heartbeat_task: claim for task {task_id} changed"),
        );
    };
    match touch_worker(t, &worker, Some(task_id)) {
        Ok(()) => ok(json!({"row": updated})),
        Err(e) => terr(e),
    }
}
