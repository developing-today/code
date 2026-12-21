//! turso_queue::admin — block and dependency/quarantine rechecks, cancel, fail, complete, list, health.
//!
//! Split from turso_queue.rs for #8589 (F11.10 production-line
//! guard): a sequential, behavior-preserving module split. The
//! parent module re-exports every item, so all crate paths are
//! unchanged.

use super::*;

mod health_lease_recovery;
pub(crate) use health_lease_recovery::*;

fn blocked_deps_snapshot(row: &Value) -> Arg {
    match row.get("blocked_deps") {
        None | Some(Value::Null) => Arg::Null,
        Some(Value::String(raw)) => Arg::Text(raw.clone()),
        Some(value) => Arg::Text(value.to_string()),
    }
}

pub(crate) fn verb_block(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker").unwrap_or("").to_string();
    let reason_class = req_str(req, "reason_class").unwrap_or("").to_string();
    let blocker = req_str(req, "blocker").unwrap_or("").to_string();
    let row = match claimed_by(t, task_id, &worker, "block_task", req) {
        Ok(r) => r,
        Err(v) => return v,
    };
    let progress = merge_obj(
        &merge_obj(
            &row.get("progress").cloned().unwrap_or(json!({})),
            &req.get("progress").cloned().unwrap_or(json!({})),
        ),
        &json!({"blocker": blocker, "reason_class": reason_class, "blocked_via": "lane"}),
    );
    let result = merge_obj(
        &row.get("result").cloned().unwrap_or(json!({})),
        &json!({"blocker": blocker, "reason_class": reason_class, "blocked_via": "lane"}),
    );
    // #8276: typed deps, when the request carries them — the block
    // becomes data the broker watches (see run_dep_rechecks). The
    // first recheck is due immediately, so a dep that is already
    // satisfied (an already-merged PR) clears within one sweep.
    // A dep-less block NULLs the dep columns: a stale record can
    // never outlive the block that owned it.
    let now_unix_v = now_unix();
    let deps = match parse_block_deps(req, &worker, &iso(now_unix_v)) {
        Ok(d) => d,
        Err(e) => return fail(2, e),
    };
    let (dep_json, dep_next, dep_until, dep_rs, dep_event) = match &deps {
        Some(ds) => {
            let rs = clamp_dep_recheck_seconds(req_i64(req, "dep_recheck_seconds"));
            let ttl = clamp_dep_ttl_seconds(req_i64(req, "dep_max_ttl_seconds"));
            let until = iso(now_unix_v + ttl);
            (
                Some(json!(ds).to_string()),
                Some(iso(now_unix_v)),
                Some(until.clone()),
                Some(rs),
                json!({
                    "deps": ds, "dep_blocked_until": until,
                    "dep_recheck_seconds": rs,
                }),
            )
        }
        None => (None, None, None, None, json!({})),
    };
    let (cache_deps, dep_writes) = if let Some(ds) = deps.as_ref() {
        super::links::prepare_task_deps(
            task_id,
            dep_until.as_deref().unwrap_or(""),
            ds,
            &iso(now_unix_v),
            "block",
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let work = (|| -> Result<Value, TErr> {
        // #10714: a lane block supersedes any stale last_error. The
        // quarantine rechecker (#10648) selects blocked rows by a
        // `last_error LIKE 'quarantined by claim path%'` prefix, so a
        // row that once carried a repaired #5444 quarantine error
        // would be requeued within one sweep minute after a lane
        // blocked it. Clearing the fossil here keeps the lane's block
        // authoritative; the rechecker's release branch also refuses
        // lane-blocked rows (defence in depth).
        let mut statements = vec![("BEGIN IMMEDIATE", Vec::new())];
        statements.push((
            "UPDATE tasks SET status = 'blocked', worker_id = NULL, lease_until = NULL, \
               progress = ?, result = ?, blocked_deps = ?, dep_next_recheck_at = ?, \
               dep_blocked_until = ?, dep_recheck_seconds = ?, last_error = NULL, updated_at = ? \
             WHERE id = ? AND status = 'claimed' AND worker_id = ?",
            vec![
                Arg::Text(progress.to_string()),
                Arg::Text(result.to_string()),
                arg_str(dep_json.as_deref()),
                arg_str(dep_next.as_deref()),
                arg_str(dep_until.as_deref()),
                dep_rs.map(Arg::Int).unwrap_or(Arg::Null),
                Arg::Text(now_iso()),
                Arg::Int(task_id),
                Arg::Text(worker.clone()),
            ],
        ));
        if deps.is_some() {
            statements.push((
                "UPDATE tasks SET blocked_deps = ? WHERE id = ?",
                vec![Arg::Text(json!(cache_deps).to_string()), Arg::Int(task_id)],
            ));
        }
        let expected_cache = deps.as_ref().map(|_| json!(cache_deps).to_string());
        statements.push(super::links::clear_task_deps_guarded_statement(
            task_id,
            None,
            &worker,
            "superseded_by_new_block",
            &iso(now_unix_v),
            "blocked",
            dep_until.as_deref(),
            expected_cache.as_deref(),
        ));
        statements.extend(super::links::guard_task_dep_writes(
            dep_writes,
            task_id,
            dep_until.as_deref(),
            &cache_deps,
        ));
        statements.push((
            "DELETE FROM leases WHERE task_id = ?",
            vec![Arg::Int(task_id)],
        ));
        statements.push(("COMMIT", Vec::new()));
        let results = t.exec_batch(&statements)?;
        if results.get(1).map(|r| r.affected).unwrap_or(0) == 0 {
            return Err("block_task: claim changed before the block committed".into());
        }
        event(
            t,
            Some(&worker),
            Some(task_id),
            "blocked",
            &merge_obj(
                &json!({"blocker": blocker, "reason_class": reason_class}),
                &dep_event,
            ),
        )?;
        get_task(t, task_id).map(|r| r.unwrap_or(Value::Null))
    })();
    match work {
        Ok(row) => ok(json!({"row": row})),
        Err(e) => terr(e),
    }
}

pub(crate) fn emit_dep_transitions(
    t: &TursoBackend,
    task_id: i64,
    row: &Value,
    transitions: &[Value],
) -> Result<(), TErr> {
    for tr in transitions {
        let kind = if tr.get("transition").and_then(|v| v.as_str()) == Some("broken") {
            "dep_broken"
        } else {
            "dep_cleared"
        };
        event(
            t,
            Some("dep-rechecker"),
            Some(task_id),
            kind,
            &with_marks(
                &json!({
                    "dep": tr.get("dep").cloned().unwrap_or(Value::Null),
                    "evidence": tr.get("evidence").cloned().unwrap_or(Value::Null),
                    "via": "dep_recheck",
                }),
                row,
            ),
        )?;
    }
    Ok(())
}

/// One dep-blocked task's recheck (#8276). The max-TTL deadline
/// is checked before any probing: an expired block releases
/// without consulting GitHub, so a dead checker cannot stretch a
/// block past its TTL. Otherwise each open dep gets one
/// observation (task deps from the store, GitHub deps through the
/// probe, refs shared across the pass via `cache`), transitions
/// are audited, and the task either unblocks (every dep resolved)
/// or reschedules at its recheck interval. Returns the outcome
/// tag ("unblocked" / "ttl_expired" / "still_blocked" /
/// "not_dep_blocked") and the number of failed checks seen.
pub(crate) fn dep_recheck_one(
    t: &TursoBackend,
    row: &Value,
    cache: &mut std::collections::HashMap<String, DepObs>,
    now_unix_v: i64,
) -> Result<(&'static str, i64), TErr> {
    let task_id = row.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let now = iso(now_unix_v);
    let deps = deps_of(row);
    if deps.is_empty() {
        return Ok(("not_dep_blocked", 0));
    }
    if let Some(until) = row.get("dep_blocked_until").and_then(|v| v.as_str()) {
        if until <= now.as_str() {
            let prior_cache = blocked_deps_snapshot(row);
            let mut statements = vec![("BEGIN IMMEDIATE", Vec::new())];
            statements.push((
                "UPDATE tasks SET status = 'queued', blocked_deps = NULL, \
                   dep_next_recheck_at = NULL, dep_blocked_until = NULL, \
                   dep_recheck_seconds = NULL, updated_at = ? \
                 WHERE id = ? AND status = 'blocked' AND dep_blocked_until IS ? AND COALESCE(json(blocked_deps), 'null') = COALESCE(json(?), 'null')",
                vec![
                    Arg::Text(now.clone()),
                    Arg::Int(task_id),
                    Arg::Text(until.to_owned()),
                    prior_cache,
                ],
            ));
            statements.push(super::links::clear_task_deps_guarded_statement(
                task_id,
                Some(until),
                "dep-rechecker",
                "ttl_expired",
                &now,
                "queued",
                None,
                None,
            ));
            statements.push(("COMMIT", Vec::new()));
            let results = t.exec_batch(&statements)?;
            if results.get(1).map(|r| r.affected).unwrap_or(0) > 0 {
                event(
                    t,
                    Some("dep-rechecker"),
                    Some(task_id),
                    "dep_ttl_expired",
                    &with_marks(
                        &json!({
                            "deps": deps, "dep_blocked_until": until,
                            "via": "dep_recheck",
                        }),
                        row,
                    ),
                )?;
                return Ok(("ttl_expired", 0));
            }
            return Ok(("still_blocked", 0));
        }
    }
    let recheck_seconds = row
        .get("dep_recheck_seconds")
        .and_then(|v| v.as_i64())
        .unwrap_or(DEP_RECHECK_DEFAULT_SECONDS);
    let mut new_deps = deps.clone();
    let mut failures = 0i64;
    let mut transitions: Vec<Value> = Vec::new();
    for dep in new_deps.iter_mut() {
        if dep.get("state").and_then(|v| v.as_str()).unwrap_or("open") != "open" {
            continue;
        }
        let kind = dep
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let obs = match kind.as_str() {
            "task" => {
                let dep_id = dep.get("task_id").and_then(|v| v.as_i64()).unwrap_or(0);
                let st = get_task(t, dep_id)?
                    .and_then(|r| r.get("status").and_then(|v| v.as_str()).map(str::to_string));
                task_dep_obs(st.as_deref(), dep_id)
            }
            "issue" | "pr" | "ci" => {
                let key = dep_key(dep);
                if let Some(o) = cache.get(&key) {
                    o.clone()
                } else {
                    let repo = dep.get("repo").and_then(|v| v.as_str()).unwrap_or("");
                    let num = |k: &str| dep.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
                    let o = match (t.gh_probe(), kind.as_str()) {
                        (Some(p), "issue") => p.probe_issue(repo, num("number")),
                        (Some(p), "pr") => p.probe_pr(repo, num("number")),
                        (Some(p), "ci") => p.probe_ci(repo, num("run_id")),
                        _ => {
                            DepObs::Failed("no github probe configured on this broker".to_string())
                        }
                    };
                    cache.insert(key, o.clone());
                    o
                }
            }
            _ => DepObs::Broken(format!("unknown dep kind '{kind}'")),
        };
        if matches!(obs, DepObs::Failed(_)) {
            failures += 1;
        }
        if let Some(tr) = apply_dep_obs(dep, &obs, &now) {
            transitions.push(json!({
                "dep": dep_key(dep), "transition": tr,
                "evidence": dep.get("last_observed").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    if deps_all_resolved(&new_deps) {
        let block_until = row.get("dep_blocked_until").and_then(Value::as_str);
        let storage_block_id = super::links::task_dep_block_id(row, &deps);
        let prior_cache = blocked_deps_snapshot(row);
        let mut statements = vec![("BEGIN IMMEDIATE", Vec::new())];
        statements.push((
            "UPDATE tasks SET status = 'queued', blocked_deps = NULL, \
               dep_next_recheck_at = NULL, dep_blocked_until = NULL, \
               dep_recheck_seconds = NULL, updated_at = ? \
             WHERE id = ? AND status = 'blocked' AND dep_blocked_until IS ? AND COALESCE(json(blocked_deps), 'null') = COALESCE(json(?), 'null')",
            vec![
                Arg::Text(now.clone()),
                Arg::Int(task_id),
                block_until
                    .map(|value| Arg::Text(value.to_owned()))
                    .unwrap_or(Arg::Null),
                prior_cache,
            ],
        ));
        statements.push(super::links::clear_task_deps_guarded_statement(
            task_id,
            Some(&storage_block_id),
            "dep-rechecker",
            "resolved",
            &now,
            "queued",
            None,
            None,
        ));
        statements.push(("COMMIT", Vec::new()));
        let results = t.exec_batch(&statements)?;
        if results.get(1).map(|r| r.affected).unwrap_or(0) == 0 {
            // Lost a race with a manual unblock or a re-block;
            // that transition owns the audit trail.
            return Ok(("still_blocked", failures));
        }
        emit_dep_transitions(t, task_id, row, &transitions)?;
        event(
            t,
            Some("dep-rechecker"),
            Some(task_id),
            "dep_unblocked",
            &with_marks(
                &json!({
                    "deps": new_deps, "transitions": transitions,
                    "via": "dep_recheck",
                }),
                row,
            ),
        )?;
        return Ok(("unblocked", failures));
    }
    let block_id = super::links::task_dep_block_id(row, &deps);
    let (cache_deps, dep_writes) =
        super::links::prepare_task_deps(task_id, &block_id, &new_deps, &now, "dep_recheck");
    let prior_cache = blocked_deps_snapshot(row);
    let block_until = row.get("dep_blocked_until").and_then(Value::as_str);
    let mut statements = vec![("BEGIN IMMEDIATE", Vec::new())];
    statements.push((
        "UPDATE tasks SET blocked_deps = ?, dep_next_recheck_at = ?, updated_at = ? \
         WHERE id = ? AND status = 'blocked' AND dep_blocked_until IS ? AND COALESCE(json(blocked_deps), 'null') = COALESCE(json(?), 'null')",
        vec![
            Arg::Text(json!(cache_deps).to_string()),
            // The max TTL is a hard deadline: never schedule
            // the next recheck past dep_blocked_until, or expiry
            // would only be noticed one recheck too late. (ISO
            // strings compare lexicographically in this store.)
            Arg::Text({
                let next = iso(now_unix_v + recheck_seconds);
                match row.get("dep_blocked_until").and_then(|v| v.as_str()) {
                    Some(until) if until < next.as_str() => until.to_string(),
                    _ => next,
                }
            }),
            Arg::Text(now.clone()),
            Arg::Int(task_id),
            block_until
                .map(|value| Arg::Text(value.to_owned()))
                .unwrap_or(Arg::Null),
            prior_cache,
        ],
    ));
    statements.extend(super::links::guard_task_dep_writes(
        dep_writes,
        task_id,
        block_until,
        &cache_deps,
    ));
    statements.push(("COMMIT", Vec::new()));
    let results = t.exec_batch(&statements)?;
    if results.get(1).map(|r| r.affected).unwrap_or(0) == 0 {
        return Ok(("still_blocked", failures));
    }
    emit_dep_transitions(t, task_id, row, &transitions)?;
    Ok(("still_blocked", failures))
}

/// The dep recheck pass (#8276): every dep-blocked task whose
/// recheck time has arrived, examined once, GitHub refs shared
/// across tasks through a per-pass cache. Driven by verb_sweep
/// (the fleet-queue-expire timer fires /sweep every minute, so
/// this runs with no lane awake), by /dep-recheck directly, and
/// per-task by wake.
pub fn run_dep_rechecks(t: &TursoBackend, limit: i64) -> Result<Value, TErr> {
    let now_unix_v = now_unix();
    let rows = t.query_objs(
        &format!(
            "SELECT {TASK_COLS} FROM tasks WHERE status = 'blocked' \
             AND blocked_deps IS NOT NULL \
             AND (dep_next_recheck_at IS NULL OR dep_next_recheck_at <= ?) \
             ORDER BY dep_next_recheck_at ASC LIMIT {limit}"
        ),
        &[Arg::Text(iso(now_unix_v))],
        &TASK_JSON_COLS,
    )?;
    let mut cache: std::collections::HashMap<String, DepObs> = std::collections::HashMap::new();
    let (mut checked, mut unblocked, mut ttl_expired, mut still_blocked, mut failures) =
        (0i64, 0i64, 0i64, 0i64, 0i64);
    for row in &rows {
        let (outcome, f) = dep_recheck_one(t, row, &mut cache, now_unix_v)?;
        checked += 1;
        failures += f;
        match outcome {
            "unblocked" => unblocked += 1,
            "ttl_expired" => ttl_expired += 1,
            _ => still_blocked += 1,
        }
    }
    Ok(json!({
        "checked": checked, "unblocked": unblocked,
        "ttl_expired": ttl_expired, "still_blocked": still_blocked,
        "check_failures": failures,
    }))
}

/// The #10648 quarantine recheck verdict for one row — the pure
/// decision the sweep driver and the /quarantine-recheck verb
/// share. A row is this pass's business only when it is blocked,
/// carries no dep record (dep-blocked rows belong to the dep
/// rechecker), and its recorded error is a claim-path quarantine:
/// exactly the fossil shape the 2026-11-16 blocked-pile audit
/// found — rows whose recorded validation error had stopped
/// reproducing (in 99 cases both max_attempts copies already
/// agreed again) yet sat blocked forever, because nothing ever
/// re-validated a blocked row.
#[derive(Debug, PartialEq)]
pub(crate) enum QuarantineRecheck {
    NotApplicable,
    /// The recorded quarantine error no longer reproduces: the row
    /// passes the claim guard today and must be requeued.
    Release,
    /// The row still fails the claim guard; carries the CURRENT
    /// reason, which may differ from the recorded one.
    StillQuarantined(String),
}

/// #10714: was this row blocked by a lane (verb_block) rather than by
/// the #5444 claim-path quarantine? verb_block records the blocker and
/// the `blocked_via: "lane"` marker in both progress and result;
/// quarantine_task records neither. Rows blocked by a lane before the
/// marker existed still carry `blocker`/`reason_class`, so the check
/// covers legacy rows too. The quarantine rechecker must never undo a
/// lane's block, even when a fossil quarantine last_error survives on
/// the row.
pub(crate) fn lane_blocked(row: &Value) -> bool {
    fn marks_lane(v: Option<&Value>) -> bool {
        let Some(o) = v.filter(|v| v.is_object()) else {
            return false;
        };
        o.get("blocked_via").and_then(|v| v.as_str()) == Some("lane")
            || o.get("blocker")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty())
            || o.get("reason_class")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty())
    }
    marks_lane(row.get("progress")) || marks_lane(row.get("result"))
}

pub(crate) fn quarantine_recheck_verdict(row: &Value) -> QuarantineRecheck {
    if row.get("status").and_then(|v| v.as_str()) != Some("blocked") {
        return QuarantineRecheck::NotApplicable;
    }
    if dep_block_active(row) {
        return QuarantineRecheck::NotApplicable;
    }
    // #10714 defence in depth: a lane block owns the row. Its
    // last_error may be a fossil of a repaired #5444 quarantine.
    if lane_blocked(row) {
        return QuarantineRecheck::NotApplicable;
    }
    let recorded = row.get("last_error").and_then(|v| v.as_str()).unwrap_or("");
    if !recorded.starts_with("quarantined by claim path") {
        return QuarantineRecheck::NotApplicable;
    }
    match claim_guard_reason(row) {
        None => QuarantineRecheck::Release,
        Some(reason) => QuarantineRecheck::StillQuarantined(reason),
    }
}

// Snapshot the raw stored columns before query_objs parses JSON. Comparing
// this opaque string avoids lossy malformed-JSON normalization and detects
// same-second replacements, not only updated_at changes. The event ID is
// selected in the same SQLite statement; unknown block provenance fails closed.
// Conservatively require the latest event, including non-transition events: an
// unrelated newer event or pruned provenance needs explicit reconciliation, not
// automatic release. This patch does not solve sweep fairness/history repair.
pub(crate) fn quarantine_select() -> String {
    format!(
        "SELECT {TASK_COLS}, json_array({TASK_COLS}) AS quarantine_snapshot, \
         (SELECT MAX(id) FROM events WHERE task_id = tasks.id) AS quarantine_event_id \
         FROM tasks"
    )
}

pub(crate) fn quarantine_transition_sql() -> String {
    include_str!("../quarantine_transition.sql")
        .replace("{snapshot}", &format!("json_array({TASK_COLS})"))
}

pub(crate) fn quarantine_transition(
    t: &TursoBackend,
    row: &Value,
    status: &str,
    error: Option<&str>,
) -> Result<bool, TErr> {
    let Some(snapshot) = row.get("quarantine_snapshot").and_then(Value::as_str) else {
        return Ok(false);
    };
    let Some(event_id) = row.get("quarantine_event_id").and_then(Value::as_i64) else {
        return Ok(false);
    };
    let Some(id) = row.get("id").and_then(Value::as_i64) else {
        return Ok(false);
    };
    let result = t.exec(
        &quarantine_transition_sql(),
        &[
            Arg::Text(status.to_string()),
            arg_str(error),
            Arg::Text(now_iso()),
            Arg::Int(id),
            Arg::Text(snapshot.to_string()),
            Arg::Int(event_id),
        ],
    )?;
    Ok(result.affected == 1)
}

/// Rotation touch for the quarantine recheck window (#9609): a
/// row the rechecker evaluated and left blocked without any
/// other write gets updated_at bumped — deliberately no event,
/// so the minutely sweep stays log-quiet — moving it to the back
/// of the recheck's ORDER BY updated_at ASC window. Without it,
/// any quarantine backlog larger than one pass's limit
/// fossilizes: the front rows are rechecked every pass and the
/// rows behind them are never reached.
pub(crate) fn touch_recheck_cursor(t: &TursoBackend, id: i64) -> Result<(), TErr> {
    t.exec(
        "UPDATE tasks SET updated_at = ? WHERE id = ? AND status = 'blocked'",
        &[Arg::Text(now_iso()), Arg::Int(id)],
    )?;
    Ok(())
}

/// Apply one row's quarantine recheck verdict. Returns the outcome
/// name ("released" / "still_quarantined" / "not_applicable" /
/// "release_raced"). Release mirrors verb_unblock's shape (queued,
/// lease-free) plus clearing the recorded error —
/// the rechecker's whole point is that the recorded error is
/// stale — and the event names the discarded error, like the dep
/// override names discarded deps. A still-quarantined row whose
/// CURRENT reason differs from the recorded one gets its
/// last_error refreshed (with an event); an unchanged reason
/// writes no event and no error refresh, so the minutely sweep
/// cannot spam the log — the only write is the rotation touch on
/// updated_at (#9609), which lets the sweep's window advance
/// past the row.
pub(crate) fn quarantine_recheck_one(t: &TursoBackend, row: &Value) -> Result<&'static str, TErr> {
    let id = row.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let recorded = row
        .get("last_error")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    match quarantine_recheck_verdict(row) {
        QuarantineRecheck::NotApplicable => {
            touch_recheck_cursor(t, id)?;
            Ok("not_applicable")
        }
        QuarantineRecheck::Release => {
            if !quarantine_transition(t, row, "queued", None)? {
                // #10671 fairness: a guarded write that did not apply
                // leaves the row as it is, so it rotates like the other
                // no-write outcomes. Without the touch, rows whose
                // provenance or lease keeps failing the guard pin the
                // front of the window every pass.
                touch_recheck_cursor(t, id)?;
                return Ok("release_raced");
            }
            // No lease deletion: a quarantined row must be lease-free at
            // the atomic write. A subsequent claimant owns its new lease.
            event(
                t,
                Some("quarantine-rechecker"),
                Some(id),
                "unblocked",
                &json!({
                    "reason": "recorded claim-path quarantine no longer reproduces; packet passes the claim guard (#10648 recheck)",
                    "via": "quarantine_recheck",
                    "discarded_error": recorded,
                }),
            )?;
            Ok("released")
        }
        QuarantineRecheck::StillQuarantined(reason) => {
            if reason != recorded {
                if !quarantine_transition(t, row, "blocked", Some(&reason))? {
                    touch_recheck_cursor(t, id)?;
                    return Ok("release_raced");
                }
                event(
                    t,
                    Some("quarantine-rechecker"),
                    Some(id),
                    "blocked",
                    &json!({"reason": reason, "via": "quarantine_recheck"}),
                )?;
            } else {
                touch_recheck_cursor(t, id)?;
            }
            Ok("still_quarantined")
        }
    }
}

/// The #10648 quarantine recheck pass: every blocked, dep-free
/// row whose recorded error is a claim-path quarantine is re-run
/// through the claim guard; a row whose error no longer
/// reproduces is requeued automatically. Lane-blocked rows are
/// excluded (#10714): a lane block owns the row, and a fossil
/// quarantine error under it must not undo that block. Rides the
/// sweep beside the dep rechecker (same timer, same opt-out shape), and
/// /quarantine-recheck runs it directly. This is the blocked-row
/// re-validation the dep rechecker never provided: it watches
/// dep-blocked rows only, and a quarantine block carries no deps.
/// Rows a pass evaluates and leaves blocked without any other
/// write get a bare updated_at touch (quarantine_recheck_one), so
/// the ORDER BY window below rotates: every quarantined row is
/// reached within ceil(population / limit) passes instead of the
/// front rows being rechecked forever (#9609 — at 1,687
/// quarantined rows against the sweep's 200-row window, the same
/// 197 rows were rechecked every minute while releasable rows
/// behind them fossilized).
pub fn run_quarantine_rechecks(t: &TursoBackend, limit: i64) -> Result<Value, TErr> {
    let rows = t.query_objs(
        &format!(
            "{} WHERE status = 'blocked' \
             AND last_error LIKE 'quarantined by claim path%' \
             ORDER BY updated_at ASC LIMIT {limit}",
            quarantine_select()
        ),
        &[],
        &TASK_JSON_COLS,
    )?;
    let (mut checked, mut released, mut still_quarantined, mut raced) = (0i64, 0i64, 0i64, 0i64);
    for row in &rows {
        match quarantine_recheck_one(t, row)? {
            "released" => {
                checked += 1;
                released += 1;
            }
            "still_quarantined" => {
                checked += 1;
                still_quarantined += 1;
            }
            "release_raced" => raced += 1,
            _ => {}
        }
    }
    Ok(json!({
        "checked": checked, "released": released,
        "still_quarantined": still_quarantined, "raced": raced,
    }))
}

/// /quarantine-recheck (#10648): run the recheck pass, or — with
/// a task_id — force one blocked task's recheck right now. The
/// manual trigger lanes and the monitor use to prove the
/// machinery; production cadence is the sweep's.
pub(crate) fn verb_quarantine_recheck(t: &TursoBackend, req: &Value) -> Value {
    let work = (|| -> Result<Value, TErr> {
        if let Some(task_id) = req_i64(req, "task_id") {
            let Some(row) = t
                .query_objs(
                    &format!("{} WHERE id = ?", quarantine_select()),
                    &[Arg::Int(task_id)],
                    &TASK_JSON_COLS,
                )?
                .into_iter()
                .next()
            else {
                return Ok(json!({"task_id": task_id, "outcome": "no_such_task"}));
            };
            if row.get("status").and_then(|v| v.as_str()) != Some("blocked") {
                return Ok(json!({"task_id": task_id, "outcome": "not_blocked"}));
            }
            let outcome = quarantine_recheck_one(t, &row)?;
            let after = get_task(t, task_id)?.unwrap_or(Value::Null);
            return Ok(json!({
                "task_id": task_id, "outcome": outcome, "row": after,
            }));
        }
        run_quarantine_rechecks(t, req_i64(req, "limit").unwrap_or(200))
    })();
    match work {
        Ok(v) => ok(json!({"row": v})),
        Err(e) => terr(e),
    }
}

/// /dep-recheck (#8276): run the due pass, or — with a task_id —
/// force one dep-blocked task's recheck right now, schedule or
/// no schedule. The manual trigger lanes and the monitor use to
/// prove the machinery; production cadence is the sweep's.
pub(crate) fn verb_dep_recheck(t: &TursoBackend, req: &Value) -> Value {
    let work = (|| -> Result<Value, TErr> {
        if let Some(task_id) = req_i64(req, "task_id") {
            let Some(row) = get_task(t, task_id)? else {
                return Ok(json!({"task_id": task_id, "outcome": "no_such_task"}));
            };
            if row.get("status").and_then(|v| v.as_str()) != Some("blocked")
                || !dep_block_active(&row)
            {
                return Ok(json!({"task_id": task_id, "outcome": "not_dep_blocked"}));
            }
            let mut cache = std::collections::HashMap::new();
            let (outcome, failures) = dep_recheck_one(t, &row, &mut cache, now_unix())?;
            let after = get_task(t, task_id)?.unwrap_or(Value::Null);
            return Ok(json!({
                "task_id": task_id, "outcome": outcome,
                "check_failures": failures, "row": after,
            }));
        }
        run_dep_rechecks(t, req_i64(req, "limit").unwrap_or(200))
    })();
    match work {
        Ok(v) => ok(json!({"row": v})),
        Err(e) => terr(e),
    }
}

/// /unblock (#8276): the manual override. A lane or the monitor
/// releases a blocked task now — dep-blocked or classic — and
/// the event names who overrode and what was discarded. The
/// rechecker's automatic paths never impersonate this: an
/// override is a human/agent decision, audited as one.
/// /unblock with drop specs (#12777): remove only the named
/// dep entries from a blocked task's record — the correction
/// path for a bogus entry (a self-loop, a mistyped ref) that
/// leaves the real deps watched. The drop is all-or-nothing:
/// a spec that matches nothing refuses the whole request and
/// writes nothing. When the last entry goes, the task releases
/// exactly like the full override; while entries remain it
/// stays blocked on them, recheck schedule untouched, and the
/// audit event names what was dropped and what remains.
fn unblock_drop(
    t: &TursoBackend,
    task_id: i64,
    worker: &str,
    reason: &str,
    row: &Value,
    drops: &[Value],
) -> Result<Value, String> {
    let current = deps_of(row);
    if current.is_empty() {
        return Err(format!(
            "unblock_task: task {task_id} carries no dep record; there is nothing to drop"
        ));
    }
    let (remaining, dropped) = remove_deps(&current, drops).map_err(|unmatched| {
        format!(
            "unblock_task: task {task_id} has no dep matching {}",
            dep_label(&unmatched[0])
        )
    })?;
    if remaining.is_empty() {
        let now = now_iso();
        let block_until = row.get("dep_blocked_until").and_then(Value::as_str);
        let storage_block_id = super::links::task_dep_block_id(row, &current);
        let current_cache = json!(current).to_string();
        let mut statements = vec![("BEGIN IMMEDIATE", Vec::new())];
        statements.push((
            "UPDATE tasks SET status = 'queued', blocked_deps = NULL, \
               dep_next_recheck_at = NULL, dep_blocked_until = NULL, \
               dep_recheck_seconds = NULL, updated_at = ? \
             WHERE id = ? AND status = 'blocked' AND dep_blocked_until IS ? AND COALESCE(json(blocked_deps), 'null') = COALESCE(json(?), 'null')",
            vec![
                Arg::Text(now.clone()),
                Arg::Int(task_id),
                block_until.map(|value| Arg::Text(value.to_owned())).unwrap_or(Arg::Null),
                Arg::Text(current_cache),
            ],
        ));
        statements.push(super::links::clear_task_deps_guarded_statement(
            task_id,
            Some(&storage_block_id),
            worker,
            "drop_all",
            &now,
            "queued",
            None,
            None,
        ));
        statements.push(("COMMIT", Vec::new()));
        let results = t.exec_batch(&statements)?;
        if results.get(1).map(|r| r.affected).unwrap_or(0) == 0 {
            return Err(format!(
                "unblock_task: task {task_id} changed while dropping deps"
            ));
        }
        event(
            t,
            Some(worker),
            Some(task_id),
            "dep_unblock_override",
            &with_marks(
                &json!({"reason": reason, "discarded_deps": dropped,
                        "via": "unblock_task_turso", "via_drop": true}),
                row,
            ),
        )?;
    } else {
        let now = now_iso();
        let block_id = super::links::task_dep_block_id(row, &current);
        let (cache_deps, dep_writes) =
            super::links::prepare_task_deps(task_id, &block_id, &remaining, &now, "unblock_drop");
        let block_until = row.get("dep_blocked_until").and_then(Value::as_str);
        let (missing_sql, missing_args) = super::links::clear_missing_task_deps_statement(
            task_id,
            &block_id,
            &cache_deps,
            worker,
            "removed_from_block",
            &now,
            block_until,
            &cache_deps,
        );
        let mut owned = vec![
            ("BEGIN IMMEDIATE".to_owned(), Vec::new()),
            (
                "UPDATE tasks SET blocked_deps = ?, updated_at = ? WHERE id = ? AND status = 'blocked' \
                 AND dep_blocked_until IS ? AND COALESCE(json(blocked_deps), 'null') = COALESCE(json(?), 'null')".to_owned(),
                vec![
                    Arg::Text(json!(cache_deps).to_string()),
                    Arg::Text(now),
                    Arg::Int(task_id),
                    block_until.map(|value| Arg::Text(value.to_owned())).unwrap_or(Arg::Null),
                    Arg::Text(json!(current).to_string()),
                ],
            ),
            (missing_sql, missing_args),
        ];
        owned.extend(
            super::links::guard_task_dep_writes(dep_writes, task_id, block_until, &cache_deps)
                .into_iter()
                .map(|(sql, args)| (sql.to_owned(), args)),
        );
        owned.push(("COMMIT".to_owned(), Vec::new()));
        let batch: Vec<(&str, Vec<Arg>)> = owned
            .iter()
            .map(|(sql, args)| (sql.as_str(), args.clone()))
            .collect();
        let results = t.exec_batch(&batch)?;
        if results.get(1).map(|r| r.affected).unwrap_or(0) == 0 {
            return Err(format!(
                "unblock_task: task {task_id} changed while dropping deps"
            ));
        }
        event(
            t,
            Some(worker),
            Some(task_id),
            "dep_entry_dropped",
            &with_marks(
                &json!({"reason": reason, "dropped_deps": dropped,
                        "remaining_deps": remaining,
                        "via": "unblock_task_turso"}),
                row,
            ),
        )?;
    }
    get_task(t, task_id).map(|r| r.unwrap_or(Value::Null))
}

pub(crate) fn verb_unblock(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker").unwrap_or("").to_string();
    let reason = req_str(req, "reason").unwrap_or("").to_string();
    // #12777: the surgical form — drop named dep entries only.
    let drops = match parse_drop_deps(req) {
        Ok(d) => d,
        Err(e) => return fail(2, e),
    };
    let work = (|| -> Result<Value, String> {
        let Some(row) = get_task(t, task_id).map_err(|e| e)? else {
            return Err(format!("unblock_task: task {task_id} does not exist"));
        };
        let status = row
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if status != "blocked" {
            return Err(format!(
                "unblock_task: task {task_id} is {status}, not blocked"
            ));
        }
        if let Some(drops) = &drops {
            return unblock_drop(t, task_id, &worker, &reason, &row, drops);
        }
        // #13191 audit: a claim-path-quarantined row whose packet
        // still fails the claim guard cannot be unblocked — the
        // override would report it queued and the next claim
        // would re-quarantine it. Refuse, name the quarantine,
        // and point at repair, which fixes the packet in place.
        // (The drop-dep form above stays available: it edits the
        // dep record and leaves the row blocked, so it never
        // misreports the row's state.)
        let recorded = row.get("last_error").and_then(|v| v.as_str()).unwrap_or("");
        if recorded.starts_with("quarantined by claim path") {
            if let Some(guard) = claim_guard_reason(&row) {
                return Err(format!(
                    "unblock_task: task {task_id} is quarantined ({guard}); \
                     unblock cannot clear a packet defect — repair the \
                     packet first with `fleet queue repair {task_id}`"
                ));
            }
        }
        let prev_deps = deps_of(&row);
        let now = now_iso();
        let block_until = row.get("dep_blocked_until").and_then(Value::as_str);
        let storage_block_id = super::links::task_dep_block_id(&row, &prev_deps);
        let prior_cache = blocked_deps_snapshot(&row);
        let mut statements = vec![("BEGIN IMMEDIATE", Vec::new())];
        statements.push((
            "UPDATE tasks SET status = 'queued', blocked_deps = NULL, \
               dep_next_recheck_at = NULL, dep_blocked_until = NULL, \
               dep_recheck_seconds = NULL, updated_at = ? \
             WHERE id = ? AND status = 'blocked' AND dep_blocked_until IS ? AND COALESCE(json(blocked_deps), 'null') = COALESCE(json(?), 'null')",
            vec![
                Arg::Text(now.clone()),
                Arg::Int(task_id),
                block_until.map(|value| Arg::Text(value.to_owned())).unwrap_or(Arg::Null),
                prior_cache,
            ],
        ));
        statements.push(super::links::clear_task_deps_guarded_statement(
            task_id,
            Some(&storage_block_id),
            &worker,
            "manual_unblock",
            &now,
            "queued",
            None,
            None,
        ));
        statements.push(("COMMIT", Vec::new()));
        let results = t.exec_batch(&statements).map_err(|e| e)?;
        if results.get(1).map(|r| r.affected).unwrap_or(0) == 0 {
            return Err(format!("unblock_task: task {task_id} is no longer blocked"));
        }
        let (kind, detail) = if prev_deps.is_empty() {
            (
                "unblocked",
                json!({"reason": reason, "via": "unblock_task_turso"}),
            )
        } else {
            (
                "dep_unblock_override",
                json!({
                    "reason": reason, "discarded_deps": prev_deps,
                    "via": "unblock_task_turso",
                }),
            )
        };
        event(
            t,
            Some(&worker),
            Some(task_id),
            kind,
            &with_marks(&detail, &row),
        )
        .map_err(|e| e)?;
        get_task(t, task_id)
            .map(|r| r.unwrap_or(Value::Null))
            .map_err(|e| e)
    })();
    match work {
        Ok(row) if !row.is_null() => ok(json!({"row": row})),
        Ok(_) => fail(5, format!("unblock_task: task {task_id} does not exist")),
        Err(e) if e.starts_with("unblock_task:") => fail(5, e),
        Err(e) => terr(e),
    }
}

/// #14170 Q2: infer only terminal resolutions that the old record
/// proves. The updates are idempotent and leave every ambiguous legacy
/// row NULL; the returned census is the baseline to record on #14170.
pub(crate) fn verb_resolution_backfill(t: &TursoBackend, _req: &Value) -> Value {
    let count = |sql: &str| -> Result<i64, TErr> {
        Ok(t.query_objs(sql, &[], &[])?
            .first()
            .and_then(|r| r.get("n"))
            .and_then(Value::as_i64)
            .unwrap_or(0))
    };
    let work = (|| -> Result<Value, TErr> {
        let census =
            count("SELECT count(*) AS n FROM tasks WHERE status IN ('done','cancelled','failed')")?;
        let verified = t.exec(
            "UPDATE tasks SET resolution = 'done', resolution_category = 'success', \
               resolution_substatus = 'verified', resolved_by = COALESCE(worker_id, 'resolution-backfill'), \
               resolved_at = COALESCE(completed_at, updated_at, created_at) \
             WHERE status = 'done' AND resolution IS NULL \
               AND json_extract(result, '$.disposition.verdict') IN ('closed_verified','merged_verified')",
            &[],
        )?.affected as i64;
        let already_solved = t.exec(
            "UPDATE tasks SET resolution = 'already_solved', resolution_category = 'success', \
               resolution_substatus = 'premise_already_met', resolved_by = COALESCE(worker_id, 'resolution-backfill'), \
               resolved_at = COALESCE(completed_at, updated_at, created_at) \
             WHERE status = 'done' AND resolution IS NULL \
               AND json_extract(result, '$.triage_outcome') = 'already_solved'",
            &[],
        )?.affected as i64;
        let duplicates = t.exec(
            "UPDATE tasks SET resolution = 'duplicate', resolution_category = 'redirection', \
               resolution_ref = 'task:' || (SELECT twin.id FROM tasks AS twin \
                   WHERE twin.queue = tasks.queue AND twin.dedupe_key = tasks.dedupe_key \
                     AND twin.id <> tasks.id AND twin.status IN ('queued','claimed','parked','blocked','done') \
                   LIMIT 1), \
               resolution_reason = 'Uniquely identified as a duplicate of the surviving task during Q2 backfill', \
               resolved_by = COALESCE(worker_id, 'resolution-backfill'), \
               resolved_at = COALESCE(completed_at, updated_at, created_at) \
             WHERE status = 'cancelled' AND resolution IS NULL AND dedupe_key IS NOT NULL \
               AND (lower(COALESCE(json_extract(result, '$.cancel_reason'), '')) LIKE '%dedupe%' \
                    OR lower(COALESCE(json_extract(result, '$.cancel_reason'), '')) LIKE '%duplicate%') \
               AND (SELECT count(*) FROM tasks AS twin \
                   WHERE twin.queue = tasks.queue AND twin.dedupe_key = tasks.dedupe_key \
                     AND twin.id <> tasks.id AND twin.status IN ('queued','claimed','parked','blocked','done')) = 1",
            &[],
        )?.affected as i64;
        let proved = verified + already_solved + duplicates;
        Ok(json!({
            "census": census,
            "proved": proved,
            "verified": verified,
            "already_solved": already_solved,
            "duplicates": duplicates,
            "unresolved": census - (count("SELECT count(*) AS n FROM tasks WHERE status IN ('done','cancelled','failed') AND resolution IS NOT NULL")?),
        }))
    })();
    match work {
        Ok(row) => ok(json!({"row": row})),
        Err(e) => terr(e),
    }
}

pub(crate) fn verb_cancel(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker")
        .unwrap_or("fleet-monitor")
        .to_string();
    let reason = req_str(req, "reason").unwrap_or("").to_string();
    let Some(row) = (match get_task(t, task_id) {
        Ok(row) => row,
        Err(e) => return terr(e),
    }) else {
        return fail(
            5,
            format!("cancel_repo_task: task {task_id} does not exist"),
        );
    };
    if ["done", "cancelled", "failed"]
        .contains(&row.get("status").and_then(|v| v.as_str()).unwrap_or(""))
    {
        return ok(json!({"row": row}));
    }
    let fields = match crate::validate::validate_resolution(
        "cancelled",
        req_str(req, "resolution"),
        req_str(req, "substatus"),
        req_str(req, "resolution_reason").or_else(|| req_str(req, "reason")),
        req_str(req, "resolution_ref"),
    ) {
        Ok(Some(fields)) => fields,
        Ok(None) => unreachable!("cancellation requires a resolution"),
        Err(e) => return fail(2, format!("cancel_repo_task: {e}")),
    };
    let resolved_at = now_iso();
    let work = (|| -> Result<Value, TErr> {
        let result = merge_obj(
            &row.get("result").cloned().unwrap_or(json!({})),
            &json!({"cancel_reason": reason}),
        );
        t.exec(
            "UPDATE tasks SET status = 'cancelled', worker_id = NULL, lease_until = NULL, \
               result = ?, resolution = ?, resolution_category = ?, resolution_substatus = ?, \
               resolution_reason = ?, resolution_ref = ?, resolved_by = ?, resolved_at = ?, \
               updated_at = ? WHERE id = ?",
            &[
                Arg::Text(result.to_string()),
                Arg::Text(fields.resolution.clone()),
                Arg::Text(fields.category.clone()),
                arg_str(fields.substatus.as_deref()),
                arg_str(fields.reason.as_deref()),
                arg_str(fields.reference.as_deref()),
                Arg::Text(worker.clone()),
                Arg::Text(resolved_at.clone()),
                Arg::Text(resolved_at.clone()),
                Arg::Int(task_id),
            ],
        )?;
        t.exec("DELETE FROM leases WHERE task_id = ?", &[Arg::Int(task_id)])?;
        event(
            t,
            Some(&worker),
            Some(task_id),
            "cancelled",
            &json!({
                "reason": reason, "via": "cancel_repo_task_turso",
                "resolution": fields.resolution, "resolution_category": fields.category,
                "resolution_substatus": fields.substatus, "resolution_reason": fields.reason,
                "resolution_ref": fields.reference,
            }),
        )?;
        // #9046: close the binding window on the timeline (the
        // binding stays on the row up to this transition; the
        // event ends the window the route_attempt join slices by).
        if let Some(sid) = row
            .get("progress")
            .and_then(|p| p.get("session_id"))
            .and_then(|v| v.as_str())
        {
            record_session_unbound(t, Some(&worker), task_id, &row, sid, "cancel")?;
        }
        get_task(t, task_id).map(|r| r.unwrap_or(Value::Null))
    })();
    match work {
        Ok(row) if !row.is_null() => ok(json!({"row": row})),
        Ok(_) => fail(
            5,
            format!("cancel_repo_task: task {task_id} does not exist"),
        ),
        Err(e) => terr(e),
    }
}

pub(crate) fn verb_fail(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker").unwrap_or("").to_string();
    let error = req_str(req, "error").unwrap_or("").to_string();
    let reason_class = req_str(req, "reason_class")
        .unwrap_or("transient")
        .to_string();
    let row = match claimed_by(t, task_id, &worker, "fail_repo_task", req) {
        Ok(r) => r,
        Err(v) => return v,
    };
    // Migration 0023 §2, faithfully: transient + attempts left
    // requeues with a backoff (900 s first, else 2700 s); 'blocked'
    // blocks; anything else fails terminally.
    let attempts = row.get("attempts").and_then(|v| v.as_i64()).unwrap_or(0);
    let max_attempts = row
        .get("max_attempts")
        .and_then(|v| v.as_i64())
        .unwrap_or(crate::validate::TASK_DEFAULT_MAX_ATTEMPTS as i64);
    let requeue = reason_class == "transient" && attempts < max_attempts;
    let new_status = if requeue {
        "queued"
    } else if reason_class == "blocked" {
        "blocked"
    } else {
        "failed"
    };
    let not_before = if requeue {
        after_iso(if attempts <= 1 { 900 } else { 2700 })
    } else {
        row.get("not_before")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let progress0 = row.get("progress").cloned().unwrap_or(json!({}));
    let (progress, cleared) = if requeue {
        clear_binding(&progress0, "fail_repo_task")
    } else {
        (progress0, None)
    };
    let result = merge_obj(
        &row.get("result").cloned().unwrap_or(json!({})),
        &json!({"reason_class": reason_class}),
    );
    let work = (|| -> Result<Value, TErr> {
        t.exec(
            "UPDATE tasks SET status = ?, worker_id = NULL, lease_until = NULL, \
               not_before = ?, last_error = ?, progress = ?, result = ?, updated_at = ? \
             WHERE id = ?",
            &[
                Arg::Text(new_status.to_string()),
                Arg::Text(not_before),
                Arg::Text(error.clone()),
                Arg::Text(progress.to_string()),
                Arg::Text(result.to_string()),
                Arg::Text(now_iso()),
                Arg::Int(task_id),
            ],
        )?;
        t.exec("DELETE FROM leases WHERE task_id = ?", &[Arg::Int(task_id)])?;
        if requeue {
            if let Some(old) = &cleared {
                on_binding_cleared(t, &worker, task_id, old, "fail_repo_task")?;
            }
        }
        event(
            t,
            Some(&worker),
            Some(task_id),
            "failed",
            &with_marks(
                &json!({
                    "error": error, "reason_class": reason_class, "requeued": requeue,
                    "via": "fail_repo_task_turso",
                }),
                &row,
            ),
        )?;
        let row = get_task(t, task_id).map(|r| r.unwrap_or(Value::Null))?;
        verb_with_execution(t, req, row)
    })();
    match work {
        Ok(v) => v,
        Err(e) => terr(e),
    }
}

/// Completion gating (Drew's triage doctrine, #7016; the
/// completion-without-evidence defect, 2026-11-07): what a task's
/// completion must carry depends on its class, derived from the
/// packet kind in its payload.
#[derive(Debug, PartialEq)]
pub(crate) enum CompletionClass {
    /// Work that produces an artifact: completion requires an
    /// evidence reference recorded on the task.
    Fix,
    /// A feature slice delivers one criterion of a larger issue
    /// (#12233 F2c): completion requires evidence of the delivered
    /// slice, but the parent issue stays open by design, so no
    /// verified-disposition readback — that would demand closure
    /// or a follow-up for work that is meant to continue.
    Slice,
    /// Triage annotates and validates; it never completes the
    /// issue. Completion re-enqueues the follow-on by default.
    Triage,
    /// No packet kind (hand-built rows, legacy tasks): ungated, so
    /// the gate never breaks non-packet work.
    Ungated,
}

pub(crate) fn completion_class(payload: &Value) -> CompletionClass {
    match payload.get("kind").and_then(|k| k.as_str()) {
        Some("small_fix") | Some("ci_investigation") | Some("pr_shepherd") => CompletionClass::Fix,
        Some("feature_slice") => CompletionClass::Slice,
        Some("triage") => CompletionClass::Triage,
        _ => CompletionClass::Ungated,
    }
}

/// The evidence reference on a completion result, if it carries
/// one: a merged PR, a commit, or a verified-closure note, under
/// any of the field names the fleet's completion notes use.
pub(crate) fn evidence_ref(result: &Value) -> Option<Value> {
    for key in [
        "evidence",
        "pr_url",
        "pr",
        "merged_pr",
        "commit",
        "commit_sha",
        "verified_closure",
    ] {
        match result.get(key) {
            Some(Value::String(s)) if !s.trim().is_empty() => {
                return Some(json!({key: s}));
            }
            Some(Value::Array(a)) if !a.is_empty() => {
                return Some(json!({key: a}));
            }
            Some(v @ Value::Object(_)) => return Some(json!({key: v})),
            _ => {}
        }
    }
    None
}

/// What a triage completion does with its issue (doctrine exits:
/// invalid is the only no-evidence-free exit, and both exits still
/// require the validation evidence on the record).
#[derive(Debug, PartialEq)]
pub(crate) enum TriageOutcome {
    FollowOn,
    ExitInvalid,
    ExitAlreadySolved,
}

/// What the completion gate knows about the row being completed.
pub(crate) struct GateContext<'a> {
    /// The completing task's id.
    pub(crate) task_id: i64,
    /// The issue the packet is for, when it names one (#10611).
    pub(crate) expected_issue: Option<i64>,
    /// Whether a triage follow-on has a fix-family key to land on,
    /// so the broker itself guarantees a live successor.
    pub(crate) fix_follow_on: bool,
    /// Looks up a follow-up task id in the queue.
    pub(crate) lookup:
        &'a mut dyn FnMut(i64) -> Result<Option<crate::disposition::SuccessorTask>, String>,
}

/// The broker-side completion gate. Err = the completion is
/// rejected and the task stays claimed.
///
/// #10611: a terminal exit that claims the issue is finished must
/// carry the verified disposition readback (`result.disposition`),
/// so a shape-only evidence string can no longer end an item while
/// the issue is open and a linked draft still carries work. A
/// recorded follow-up task is checked against the queue: it must
/// exist, be live and be for the same issue.
pub(crate) fn gate_completion(
    class: &CompletionClass,
    ctx: &mut GateContext<'_>,
    result: &Value,
) -> Result<Option<TriageOutcome>, String> {
    let verified = |result: &Value, ctx: &mut GateContext<'_>| {
        crate::disposition::require_verified(
            result,
            ctx.expected_issue,
            now_unix(),
            ctx.task_id,
            ctx.lookup,
        )
    };
    match class {
        CompletionClass::Ungated => Ok(None),
        CompletionClass::Fix => {
            if evidence_ref(result).is_none() {
                return Err("complete_task: fix-class completion requires an evidence \
                     reference on the result (merged PR, commit, or \
                     verified-closure note); the task remains claimed"
                    .to_string());
            }
            verified(result, ctx)?;
            Ok(None)
        }
        CompletionClass::Slice => {
            // #12233 F2c: a slice completes on evidence of the
            // delivered slice alone — no verified disposition, so
            // the parent issue may stay open while slices land.
            if evidence_ref(result).is_none() {
                return Err(
                    "complete_task: feature_slice completion requires an evidence \
                     reference on the result (merged PR, commit, or \
                     verified-closure note); the task remains claimed"
                        .to_string(),
                );
            }
            Ok(None)
        }
        CompletionClass::Triage => {
            let outcome = result
                .get("triage_outcome")
                .and_then(|v| v.as_str())
                .unwrap_or("follow_on");
            match outcome {
                // A follow-on whose key has a fix counterpart lands
                // on a live fix task the broker finds or creates.
                // One without (the 15345 shape: `done` with outcome
                // `triaged`, no fix follow-on enqueued) would end an
                // issue's queue item with no live successor, so it
                // must record a verified handoff instead.
                "follow_on" if ctx.fix_follow_on || ctx.expected_issue.is_none() => {
                    Ok(Some(TriageOutcome::FollowOn))
                }
                "follow_on" => {
                    let record = verified(result, ctx).map_err(|e| {
                        format!(
                            "{e} (this triage key has no fix follow-on, so the \
                             handoff must be on the record)"
                        )
                    })?;
                    if record.issue_state == "open" && record.follow_up.is_none() {
                        return Err(format!(
                            "complete_task: triage of open issue #{} enqueues no fix \
                             follow-on for its key and records no follow_up; name the \
                             live task or open issue that owns the work (`repo-queue \
                             verify-disposition --follow-up-task|--follow-up-issue`); \
                             the task remains claimed",
                            record.issue_number
                        ));
                    }
                    Ok(Some(TriageOutcome::FollowOn))
                }
                "invalid" => {
                    // The validation note is the evidence for this
                    // exit; a bare verdict is not enough.
                    let noted = evidence_ref(result).is_some()
                        || matches!(
                            result.get("triage_note"),
                            Some(Value::String(s)) if !s.trim().is_empty()
                        );
                    if !noted {
                        return Err("complete_task: triage exit 'invalid' requires the \
                             validation evidence on the result (evidence or \
                             triage_note); the task remains claimed"
                            .to_string());
                    }
                    Ok(Some(TriageOutcome::ExitInvalid))
                }
                "already_solved" => {
                    if evidence_ref(result).is_none() {
                        return Err("complete_task: triage exit 'already_solved' requires \
                             an evidence reference on the result (merged PR, \
                             commit, or verified-closure note); the task \
                             remains claimed"
                            .to_string());
                    }
                    verified(result, ctx)?;
                    Ok(Some(TriageOutcome::ExitAlreadySolved))
                }
                other => Err(format!(
                    "complete_task: unknown triage_outcome {other:?} \
                     (follow_on | invalid | already_solved)"
                )),
            }
        }
    }
}

/// #14268 ask 2: the suspect-completion shape — a task reaching
/// terminal `done` carrying no result, with no recorded worker
/// activity between its claim and its completion. That is the
/// visible signature of the false completions #14268 filed (zero
/// history events, no result, the packet's work never ran). The
/// completion is NOT refused: the intake risk note warns that
/// tightening completion validation could strand lanes that
/// complete through a legitimate low-event path. It is surfaced
/// instead — a `suspect_completion` stamp on the stored result
/// and a `suspect_completion` event beside the `completed` one,
/// so audits can count and list such completions directly rather
/// than trusting the terminal state.
pub(crate) fn suspect_completion_stamp(result: &Value, activity_events: i64) -> Option<Value> {
    let result_empty = match result {
        Value::Null => true,
        Value::Object(map) => map.is_empty(),
        _ => false,
    };
    if result_empty && activity_events == 0 {
        Some(json!({
            "reason": "done_with_no_result_and_no_activity_history",
            "activity_events": 0,
            "via": "complete_task_turso",
        }))
    } else {
        None
    }
}

/// #16904 item 2: the completion telemetry the broker records
/// for a completion — pool / model / effort / cost_usd, the
/// #1582 record shape the client fills at `complete` time
/// (client/support.rs `derive_completion_telemetry`). The
/// caller's own fields win; a field the caller left absent or
/// null is filled from the task's claim stamp, the claim-side
/// sources the client's derive also uses, so a completion that
/// reaches the broker with an empty result (a direct broker
/// caller, an older client) still attributes instead of
/// recording another null row in #4919's unmeasurable window.
/// A claim stamped through the route provider names the pool
/// (route id) in claim_model, never a serving leaf: it fills
/// pool, not model. `cost_usd` is never invented — no broker
/// source prices a completion, so it stays null unless the
/// caller supplied it. Caller values of the wrong shape (a
/// non-string pool, a negative cost) count as absent: telemetry
/// is attribution metadata, and a bad field must never strand
/// a completion.
pub(crate) fn completion_telemetry(result: &Value, row: &Value) -> Value {
    let clean_str = |v: Option<&Value>| -> Option<String> {
        v.and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let claim_str = |name: &str| clean_str(row.get(name));
    let route_alias = claim_str("claim_provider").as_deref() == Some("opencode-route");
    let claim_model = claim_str("claim_model");
    let model = clean_str(result.get("model")).or_else(|| {
        if route_alias {
            None
        } else {
            claim_model.clone()
        }
    });
    let effort = clean_str(result.get("effort"))
        .or_else(|| claim_str("claim_variant").filter(|v| v != "default"));
    let pool = clean_str(result.get("pool")).or_else(|| {
        if route_alias {
            claim_model.clone()
        } else {
            None
        }
    });
    let cost = match result.get("cost_usd") {
        Some(Value::Number(n)) if n.as_f64().is_some_and(|f| f >= 0.0) => Value::Number(n.clone()),
        _ => Value::Null,
    };
    json!({
        "pool": pool,
        "model": model,
        "effort": effort,
        "cost_usd": cost,
    })
}

/// A task's recorded activity beyond the claim ceremony itself:
/// the claim's own writes (`claimed`, the session binding, the
/// model stamp) are not work, so they never clear the suspect
/// shape on their own. Checkpoints, parks, releases and every
/// other recorded transition count.
pub(crate) fn activity_event_count(t: &TursoBackend, task_id: i64) -> Result<i64, TErr> {
    let rows = t.query_objs(
        "SELECT COUNT(*) AS n FROM events WHERE task_id = ? \
         AND kind NOT IN ('claimed', 'session_bound', 'lane_session_bound', 'model_stamp')",
        &[Arg::Int(task_id)],
        &[],
    )?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| r.get("n").cloned())
        .and_then(|v| v.as_i64())
        .unwrap_or(0))
}

/// The issue a task is for: its packet's `issue.number`, else the
/// issue its repo-health dedupe key names under the packet's repo.
pub(crate) fn task_issue(payload: &Value, dedupe_key: &str) -> Option<i64> {
    payload
        .get("issue")
        .and_then(|i| i.get("number"))
        .and_then(|n| n.as_i64())
        .or_else(|| {
            let repo = payload.get("repo").and_then(|r| r.as_str())?;
            issue_number_for_repo(dedupe_key, repo)
        })
}

/// The follow-on fix key for a triage key: same family shape with
/// the family swapped triage -> fix. None for keys with no fix
/// counterpart (maintenance, pr families).
pub(crate) fn follow_on_key(triage_key: &str) -> Option<String> {
    if triage_key.contains(":triage:") && triage_key.contains(":issue:") {
        Some(triage_key.replacen(":triage:", ":fix:", 1))
    } else {
        None
    }
}

pub(crate) fn verb_complete(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker").unwrap_or("").to_string();
    let row = match claimed_by(t, task_id, &worker, "complete_task", req) {
        Ok(r) => r,
        Err(v) => return v,
    };
    // The completion gate runs BEFORE any mutation: a rejected
    // completion leaves the task claimed by its worker.
    let payload = row.get("payload").cloned().unwrap_or(json!({}));
    let class = completion_class(&payload);
    let gate_result = req.get("result").cloned().unwrap_or(json!({}));
    let dedupe_key = row
        .get("dedupe_key")
        .and_then(|k| k.as_str())
        .unwrap_or("")
        .to_string();
    // The issue a completion must match: the packet's own `issue`
    // object, else the repo-health dedupe key the broker already
    // trusts for coverage (#10611).
    let expected_issue = task_issue(&payload, &dedupe_key);
    let mut lookup = |id: i64| -> Result<Option<crate::disposition::SuccessorTask>, String> {
        let found = get_task(t, id).map_err(|e| format!("{e:?}"))?;
        Ok(found.map(|r| {
            let status = r
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let key = r.get("dedupe_key").and_then(|k| k.as_str()).unwrap_or("");
            let p = r.get("payload").cloned().unwrap_or(json!({}));
            crate::disposition::SuccessorTask {
                id,
                live: LIVE_STATUSES.contains(&status.as_str()),
                status,
                issue: task_issue(&p, key),
            }
        }))
    };
    let triage_outcome = {
        let mut ctx = GateContext {
            task_id,
            expected_issue,
            fix_follow_on: follow_on_key(&dedupe_key).is_some(),
            lookup: &mut lookup,
        };
        match gate_completion(&class, &mut ctx, &gate_result) {
            Ok(o) => o,
            Err(e) => return fail(2, e),
        }
    };
    // Any supplied disposition must pass the same offline readback gate
    // before it can stamp a resolution, even for task kinds whose normal
    // completion does not require one.
    let disposition = if gate_result.get("disposition").is_some() {
        match crate::disposition::require_verified(
            &gate_result,
            expected_issue,
            now_unix(),
            task_id,
            &mut lookup,
        ) {
            Ok(record) => Some(record),
            Err(e) => return fail(2, format!("complete_task: {e}")),
        }
    } else {
        None
    };
    let disposition_resolution = disposition
        .as_ref()
        .and_then(crate::disposition::resolution_for_disposition);
    let mut resolution = req_str(req, "resolution").map(str::to_string);
    let mut substatus = req_str(req, "substatus").map(str::to_string);
    let mut resolution_reason = req_str(req, "resolution_reason").map(str::to_string);
    let resolution_ref = req_str(req, "resolution_ref").map(str::to_string);
    if let Some((mapped_resolution, mapped_substatus)) = disposition_resolution {
        if resolution
            .as_deref()
            .is_some_and(|v| v != mapped_resolution)
            || substatus.as_deref().is_some_and(|v| v != mapped_substatus)
        {
            return fail(
                2,
                "complete_task: explicit resolution conflicts with the verified disposition",
            );
        }
        resolution = Some(mapped_resolution.to_string());
        substatus = Some(mapped_substatus.to_string());
    } else if triage_outcome == Some(TriageOutcome::ExitAlreadySolved) && resolution.is_none() {
        resolution = Some("already_solved".into());
        substatus = Some("premise_already_met".into());
    }
    if disposition_resolution.is_none()
        && resolution.as_deref() == Some("done")
        && substatus.as_deref() == Some("verified")
    {
        return fail(
            2,
            "complete_task: substatus verified requires a verified disposition readback",
        );
    }
    let fields = match crate::validate::validate_resolution(
        "done",
        resolution.as_deref(),
        substatus.as_deref(),
        resolution_reason.as_deref(),
        resolution_ref.as_deref(),
    ) {
        Ok(Some(fields)) => fields,
        Ok(None) => unreachable!("done completion always has a resolution"),
        Err(e) => return fail(2, format!("complete_task: {e}")),
    };
    let resolved_at = now_iso();
    // Terminal transitions keep the session binding (migration 0023
    // header): on a done row it is the execution record.
    let result = merge_obj(
        &row.get("result").cloned().unwrap_or(json!({})),
        &req.get("result").cloned().unwrap_or(json!({})),
    );
    // #14268 ask 2: surface the suspect shape — no result on the
    // completion and no recorded activity since the claim. The
    // count read fails open: surfacing must never strand a
    // completion, so a store error stamps nothing.
    let suspect = match activity_event_count(t, task_id) {
        Ok(n) => suspect_completion_stamp(&result, n),
        Err(_) => None,
    };
    let result = match &suspect {
        Some(stamp) => {
            let stamped = json!({"suspect_completion": stamp});
            if result.is_object() {
                merge_obj(&result, &stamped)
            } else {
                stamped
            }
        }
        None => result,
    };
    // #16904 item 2: record the completion telemetry on the
    // stored result (fill-only — well-formed caller values win,
    // the claim stamp supplies the rest) and on the completed
    // event below, so the #4919 measurement reads done rows and
    // the events window without depending on which surface the
    // completion arrived through. The suspect check above ran
    // on the caller's result as supplied: the fill never clears
    // the #14268 shape retroactively.
    let telemetry = completion_telemetry(&result, &row);
    let result = if result.is_object() {
        let mut filled = result.clone();
        if let Some(obj) = filled.as_object_mut() {
            for field in ["pool", "model", "effort", "cost_usd"] {
                let well_formed = match obj.get(field) {
                    Some(Value::String(s)) if field != "cost_usd" => !s.is_empty(),
                    Some(Value::Number(n)) if field == "cost_usd" => {
                        n.as_f64().is_some_and(|f| f >= 0.0)
                    }
                    _ => false,
                };
                if !well_formed {
                    obj.insert(field.to_string(), telemetry[field].clone());
                }
            }
        }
        filled
    } else {
        result
    };
    let work = (|| -> Result<Value, TErr> {
        // #9487: the completion carries the holder guard; a claim
        // that changed after claimed_by read it completes nothing.
        let mut args = vec![
            Arg::Text(result.to_string()),
            Arg::Text(fields.resolution.clone()),
            Arg::Text(fields.category.clone()),
            arg_str(fields.substatus.as_deref()),
            arg_str(fields.reason.as_deref()),
            arg_str(fields.reference.as_deref()),
            Arg::Text(worker.clone()),
            Arg::Text(resolved_at.clone()),
            Arg::Text(resolved_at.clone()),
            Arg::Text(resolved_at.clone()),
            Arg::Int(task_id),
        ];
        args.extend(holder_guard_args(&worker, &row));
        let upd = t.exec(
            &format!(
                "UPDATE tasks SET status = 'done', lease_until = NULL, result = ?, \
                   resolution = ?, resolution_category = ?, resolution_substatus = ?, \
                   resolution_reason = ?, resolution_ref = ?, resolved_by = ?, resolved_at = ?, \
                   completed_at = ?, updated_at = ? WHERE id = ?{HOLDER_GUARD}"
            ),
            &args,
        )?;
        if upd.affected == 0 {
            return Ok(claim_changed("complete_task", task_id));
        }
        t.exec("DELETE FROM leases WHERE task_id = ?", &[Arg::Int(task_id)])?;
        touch_worker(t, &worker, None)?;
        event(
            t,
            Some(&worker),
            Some(task_id),
            "completed",
            &with_marks(
                &json!({
                    "via": "complete_task_turso",
                    "resolution": fields.resolution,
                    "resolution_category": fields.category,
                    "resolution_substatus": fields.substatus,
                    "resolution_reason": fields.reason,
                    "resolution_ref": fields.reference,
                    "suspect_completion": suspect.is_some(),
                    "telemetry": telemetry,
                }),
                &row,
            ),
        )?;
        // #14268 ask 2: the suspect shape gets its own event kind
        // so audits can count and list such completions directly
        // (events_seen / events_count), not only by reading the
        // stamped result back.
        if let Some(stamp) = &suspect {
            event(
                t,
                Some(&worker),
                Some(task_id),
                "suspect_completion",
                &with_marks(stamp, &row),
            )?;
        }
        // #9046: close the binding window on the timeline. The
        // binding itself stays on the row as the execution record
        // (migration 0023 header above); this event only ends the
        // window the route_attempt join slices by.
        if let Some(sid) = row
            .get("progress")
            .and_then(|p| p.get("session_id"))
            .and_then(|v| v.as_str())
        {
            record_session_unbound(t, Some(&worker), task_id, &row, sid, "complete")?;
        }
        // Triage doctrine (#7016): a triage completion is not the
        // issue being done — the issue goes back in the queue as a
        // fix follow-on unless triage exited it (invalid /
        // already_solved, gated above). The follow-on dedupes
        // against any live fix task for the same key; a terminal
        // predecessor links via progress like an enqueue revive.
        let mut follow_on_id: Option<i64> = None;
        let mut follow_on_collision: Option<Value> = None;
        if triage_outcome == Some(TriageOutcome::FollowOn) {
            let queue = row
                .get("queue")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let triage_key = row
                .get("dedupe_key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            // A triage completion that already recorded a verified
            // follow_up names the live successor, so no fix-family
            // clone may be made from the triage key: the clone
            // (fleet failures 28147/28159/28470/28479) carries the
            // triage packet's scope and can only fail "fix-class
            // completion requires merged PR evidence".
            let follow_up_recorded = disposition
                .as_ref()
                .map(|d| d.follow_up.is_some())
                .unwrap_or(false);
            match if follow_up_recorded {
                None
            } else {
                follow_on_key(&triage_key)
            } {
                Some(fix_key) => {
                    // #20632: a dispatch-suffixed key
                    // (`<fix key>:dispatch:<suffix>`) is the same
                    // (repo, issue, kind) work identity as its base
                    // key — the #13879 recurrence (tasks 27201 ->
                    // 27762 -> 27770) escaped this exact-key lookup
                    // because the live reconciliation task carried
                    // the suffixed form, so the follow-on looped.
                    // Match both key forms; dedupe_partition keeps
                    // the live/terminal semantics identical.
                    let dispatch_prefix = format!("{fix_key}:dispatch:");
                    let existing = t.query_objs(
                        &format!(
                            "SELECT {TASK_COLS} FROM tasks \
                             WHERE queue = ? AND (dedupe_key = ? \
                               OR substr(dedupe_key, 1, ?) = ?) ORDER BY id ASC"
                        ),
                        &[
                            Arg::Text(queue.clone()),
                            Arg::Text(fix_key.clone()),
                            Arg::Int(dispatch_prefix.len() as i64),
                            Arg::Text(dispatch_prefix),
                        ],
                        &TASK_JSON_COLS,
                    )?;
                    let (live, terminal) = dedupe_partition(&existing);
                    let fid = if let Some(live_row) = live {
                        live_row.get("id").and_then(|v| v.as_i64()).unwrap_or(0)
                    } else {
                        let mut fpayload = payload.clone();
                        if let Some(obj) = fpayload.as_object_mut() {
                            obj.insert("kind".to_string(), json!("small_fix"));
                            obj.insert(
                                "triage_follow_on".to_string(),
                                json!({"from_task": task_id, "at": now_iso()}),
                            );
                        }
                        // #12744: carry the issue's labels onto the
                        // follow-on from the GitHub mirror when the
                        // triage payload carries none of its own, so
                        // the band selection below sees them even
                        // for triage rows enqueued before label
                        // carriage landed. Best-effort by design:
                        // the mirror never gates work, and the
                        // inherited priority stands on any failure.
                        let _ = enrich_payload_labels(t, &mut fpayload, Some(&triage_key));
                        // #10627: share enqueue's cross-queue live
                        // work-identity check. Terminal predecessors
                        // still allow this follow-on path to file again.
                        let identity = super::work_identity::work_identity(&json!({
                            "queue": queue,
                            "payload": fpayload,
                        }));
                        let override_reason = super::work_identity::dedupe_override(&fpayload);
                        let collision = if let (Some(identity), None) =
                            (&identity, &override_reason)
                        {
                            super::work_identity::live_identity_holder(t, identity, "small_fix")?
                                .map(|holder| {
                                    super::work_identity::collision_detail(&holder, identity)
                                })
                        } else {
                            None
                        };
                        let fprogress = match &terminal {
                            Some(pred) => json!({
                                "triage_source_task": task_id,
                                "revived_from": {
                                    "task_id": pred.get("id").cloned().unwrap_or(Value::Null),
                                    "status": pred.get("status").cloned().unwrap_or(Value::Null),
                                    "via": "triage_completion_follow_on",
                                },
                            }),
                            None => json!({"triage_source_task": task_id}),
                        };
                        let new_id = if let Some(detail) = collision {
                            follow_on_collision = Some(detail.clone());
                            detail["task_id"].as_i64().unwrap_or(0)
                        } else {
                            let ins = t.exec(
                            "INSERT INTO tasks (queue, title, body, payload, dedupe_key, \
                               priority, status, max_attempts, required_budget_minutes, progress, result, \
                               created_at, updated_at) \
                             VALUES (?, ?, ?, ?, ?, ?, 'queued', ?, ?, ?, '{}', ?, ?)",
                            &[
                                Arg::Text(queue.clone()),
                                arg_str(row.get("title").and_then(|v| v.as_str())),
                                arg_str(row.get("body").and_then(|v| v.as_str())),
                                Arg::Text(fpayload.to_string()),
                                Arg::Text(fix_key.clone()),
                                // #12744: Drew's label band when the
                                // follow-on payload carries a band
                                // label, the triage row's stored
                                // priority otherwise — the same
                                // label-wins rule task_from_packet
                                // applies at enqueue.
                                band_or_inherited(
                                    &fpayload,
                                    row.get("priority").and_then(|v| v.as_i64()),
                                )
                                .map(Arg::Int)
                                .unwrap_or(Arg::Null),
                                Arg::Int(
                                    fpayload
                                        .get("max_attempts")
                                        .and_then(|v| v.as_i64())
                                        .unwrap_or(
                                            crate::validate::TASK_DEFAULT_MAX_ATTEMPTS as i64,
                                        ),
                                ),
                                // #3418: fpayload clones the triage
                                // source payload, so an explicit
                                // requirement rides along here.
                                fpayload
                                    .get("required_budget_minutes")
                                    .and_then(|v| v.as_i64())
                                    .map(Arg::Int)
                                    .unwrap_or(Arg::Null),
                                Arg::Text(fprogress.to_string()),
                                Arg::Text(now_iso()),
                                Arg::Text(now_iso()),
                            ],
                            )?;
                            let new_id = ins.last_insert_rowid.unwrap_or(0);
                            event(
                                t,
                                Some(&worker),
                                Some(new_id),
                                "enqueued",
                                &json!({
                                    "via": "triage_completion_follow_on",
                                    "source_task": task_id, "dedupe_key": fix_key,
                                }),
                            )?;
                            if let Some(reason) = &override_reason {
                                event(
                                    t,
                                    Some(&worker),
                                    Some(new_id),
                                    "dedupe_override",
                                    &json!({
                                        "reason": reason,
                                        "identity": identity.as_ref().map(|i| i.key()),
                                    }),
                                )?;
                            }
                            new_id
                        };
                        new_id
                    };
                    follow_on_id = Some(fid);
                    if let Some(detail) = &follow_on_collision {
                        event(
                            t,
                            Some(&worker),
                            Some(task_id),
                            "triage_follow_on_collision",
                            &json!({
                                "follow_on_task_id": fid,
                                "dedupe_key": fix_key,
                                "work_identity_collision": detail,
                            }),
                        )?;
                    } else {
                        event(
                            t,
                            Some(&worker),
                            Some(task_id),
                            "triage_follow_on_enqueued",
                            &json!({"follow_on_task_id": fid, "dedupe_key": fix_key}),
                        )?;
                    }
                }
                None => {
                    event(
                        t,
                        Some(&worker),
                        Some(task_id),
                        "triage_follow_on_skipped",
                        &json!({
                            "reason": if follow_up_recorded {
                                "disposition records a follow_up successor"
                            } else {
                                "dedupe key has no fix-family counterpart"
                            },
                            "dedupe_key": triage_key,
                        }),
                    )?;
                }
            }
        }
        let row = get_task(t, task_id).map(|r| r.unwrap_or(Value::Null))?;
        let mut envelope = verb_with_execution(t, req, row)?;
        if let (Some(obj), Some(fid)) = (envelope.as_object_mut(), follow_on_id) {
            obj.insert("follow_on_task_id".to_string(), json!(fid));
        }
        if let (Some(obj), Some(collision)) = (envelope.as_object_mut(), follow_on_collision) {
            obj.insert("work_identity_collision".to_string(), collision);
        }
        Ok(envelope)
    })();
    match work {
        Ok(v) => v,
        Err(e) => terr(e),
    }
}

pub(crate) fn verb_list(t: &TursoBackend, req: &Value) -> Value {
    let queue = req_str(req, "queue").unwrap_or("").to_string();
    let limit = match crate::client::list_limit_or_default(req_i64(req, "limit")) {
        Ok(l) => l,
        Err(e) => return fail(2, e),
    };
    let rich = req.get("rich").and_then(|r| r.as_bool()).unwrap_or(false);
    // #14317: the rich projection is the read-back behind `queue
    // show` and `list --json`, whose field list includes the park
    // wait fields (park_kind, wait_kind, ready_condition) and
    // last_error. Omitting them here dropped a parked task's
    // stored ready_condition from every rich read-back — the row
    // read `ready_condition: null` even though verb_park had
    // persisted the supplied condition — so the projection must
    // carry every column the show field list reads from the row.
    // #16939: the same omission dropped resume_session_id —
    // verb_enqueue persists the packet's hint on the row, but a
    // claimant reading the rich /list saw null and could never
    // see the session it was asked to resume.
    let select = if rich {
        "id, queue, title, priority, status, dedupe_key, created_at, not_before, \
         worker_id, claimed_at, lease_until, lane_id, platform, attempts, max_attempts, \
         claim_provider, claim_model, claim_variant, claim_session_id, resume_session_id, progress, payload, \
         park_kind, wait_kind, ready_condition, last_error, \
         blocked_deps, dep_next_recheck_at, dep_blocked_until, labels, labels_synced_at"
    } else {
        "id, queue, title, priority, status, dedupe_key, created_at, not_before, platform"
    };
    // #9420: the queue predicate applies only when a queue is named;
    // an unnamed queue must not become `queue = ''`, which by
    // construction returns zero rows and breaks exact-task readback
    // ({"task": id} / {"dedupe_key": key} with no queue).
    let mut conds = String::from(" WHERE 1 = 1");
    let mut args: Vec<Arg> = vec![];
    if !queue.is_empty() {
        conds += " AND queue = ?";
        args.push(Arg::Text(queue));
    }
    // #13068: dep-blocked tasks are not a stored status — they are
    // `blocked` rows carrying a `blocked_deps` record (#8276), which
    // health counts separately as `dep_blocked`. `--status dep_blocked`
    // selects exactly those rows, matching the health count;
    // `--status blocked` keeps its meaning and lists every blocked row,
    // dep-blocked ones included.
    if let Some(s) = req_str(req, "status") {
        if s == "dep_blocked" {
            conds += " AND status = 'blocked' AND blocked_deps IS NOT NULL";
        } else {
            conds += " AND status = ?";
            args.push(Arg::Text(s.to_string()));
        }
    }
    // #5444: recover a lane's or worker's live claims before lease
    // expiry — list filters end-to-end (client -> broker -> here).
    if let Some(l) = req_str(req, "lane") {
        conds += " AND lane_id = ?";
        args.push(Arg::Text(l.to_string()));
    }
    if let Some(w) = req_str(req, "worker") {
        conds += " AND worker_id = ?";
        args.push(Arg::Text(w.to_string()));
    }
    if let Some(nb) = req_str(req, "not_before") {
        conds += " AND (not_before IS NULL OR not_before <= ?)";
        args.push(Arg::Text(nb.to_string()));
    }
    // #7871: --task narrows to one task id (the PostgREST /list
    // path applies the same filter), and the client's paged fetch
    // advances OFFSET page by page.
    if let Some(id) = req_i64(req, "task") {
        conds += " AND id = ?";
        args.push(Arg::Int(id));
    }
    // #9420: dedupe_key narrows to the task carrying that key (the
    // delivery publisher's enqueue readback verifies by dedupe key).
    if let Some(d) = req_str(req, "dedupe_key") {
        conds += " AND dedupe_key = ?";
        args.push(Arg::Text(d.to_string()));
    }
    // #21696: exact by-session lookup for dispatch's repo gate.
    // Matches only the live progress.session_id binding or the
    // durable progress.session_cleared.session_id record; never a
    // substring. No index added: progress is JSON and this replaces
    // up to 320 paged list calls with one broker-side scan; add a
    // generated-column index only if broker measurement shows need.
    if let Some(sid) = req_str(req, "session_id").filter(|s| !s.is_empty()) {
        conds += " AND (json_extract(progress, '$.session_id') = ? \
                   OR json_extract(progress, '$.session_cleared.session_id') = ?)";
        args.push(Arg::Text(sid.to_string()));
        args.push(Arg::Text(sid.to_string()));
    }
    if let Some(filters) = req.get("meta").and_then(Value::as_object) {
        for (key, value) in filters {
            if crate::validate::validate_metadata_key(key).is_err() {
                return fail(2, format!("list --meta: invalid metadata key {key:?}"));
            }
            let Ok(encoded) = serde_json::to_string(value) else {
                return fail(
                    2,
                    format!("list --meta: cannot encode filter value for {key}"),
                );
            };
            // Bind a quoted JSON path so allowed dots and hyphens remain
            // literal key characters rather than path syntax.
            conds += " AND json_extract(metadata, ?) = json_extract(?, '$')";
            args.push(Arg::Text(format!("$.\"{key}\"")));
            args.push(Arg::Text(encoded));
        }
    }
    // #14170 Q5: --label narrows to tasks whose cached label set
    // holds that label; a trailing `*` matches a prefix (`user/*`).
    // The cache is refreshed at every transition and by the hourly
    // sweep; `labels_synced_at` on the rich row shows its age.
    if let Some(l) = req_str(req, "label").filter(|l| !l.is_empty()) {
        let (cond, arg) = label_filter_cond(l);
        conds += cond;
        args.push(arg);
    }
    let offset = crate::client::list_offset_or_default(req_i64(req, "offset"));
    let sql = format!(
        "SELECT {select} FROM tasks{conds} ORDER BY (priority IS NULL), priority ASC, created_at ASC, id ASC LIMIT {limit} OFFSET {offset}"
    );
    let json_cols: &[&str] = if rich {
        &[
            "progress",
            "payload",
            "blocked_deps",
            "ready_condition",
            "labels",
        ]
    } else {
        &[]
    };
    match t.query_objs(&sql, &args, json_cols) {
        Ok(rows) => {
            // #10376 parity with the PostgREST /list: name the
            // total matching count so a limited listing cannot
            // read as complete. A failed count leaves the total
            // unknown (null), never a fabricated number.
            let count_sql = format!("SELECT COUNT(*) AS n FROM tasks{conds}");
            let total = t
                .query_objs(&count_sql, &args, &[])
                .ok()
                .and_then(|rs| rs.first().and_then(|r| r.get("n")).and_then(|v| v.as_i64()));
            ok(crate::client::list_envelope(json!(rows), total, offset))
        }
        Err(e) => terr(e),
    }
}

/// One queue's health row with every counter zeroed. The client
/// renders the health table from these keys, so a field added here
/// surfaces in the health table output with no client change.
pub(crate) fn health_entry(queue: &str) -> Value {
    json!({
        "queue": queue, "queued": 0, "at_cap_queued": 0, "claimed": 0,
        "parked": 0, "malformed_parked": 0, "handed_off": 0, "blocked": 0, "dep_blocked": 0, "done": 0, "cancelled": 0,
        "failed": 0, "total": 0, "oldest_queued_at": Value::Null,
        "terminal_events_24h": 0, "terminal_events_7d": 0,
        "failed_events_24h": 0, "failed_events_7d": 0,
        "lease_recovered_24h": 0, "lease_recovered_7d": 0,
        "lease_recovered_previous_7d": 0,
    })
}

/// Fold per-queue at-cap queued counts (#6528) into health entries:
/// tasks with status='queued' AND attempts >= max_attempts can never
/// be claimed again (the claim query requires attempts <
/// max_attempts), so a queue whose queued tasks are all at cap reads
/// as dead-in-queue — health must name that instead of letting it
/// look like ordinary backlog. Queues with no at-cap rows keep the
/// zero default from health_entry.
pub(crate) fn apply_at_cap_queued(by_queue: &mut Map<String, Value>, rows: &[Value]) {
    for r in rows {
        let q = r.get("queue").and_then(|v| v.as_str()).unwrap_or("");
        let n = r.get("n").and_then(|v| v.as_i64()).unwrap_or(0);
        if let Some(obj) = by_queue.get_mut(q).and_then(|e| e.as_object_mut()) {
            obj.insert("at_cap_queued".to_string(), json!(n));
        }
    }
}

/// Fold per-queue dep-blocked counts (#8276) into health
/// entries: blocked tasks carrying a structured dep record are a
/// different operational animal from classic blocks (escalations
/// wait for a human; dep-blocks wait for the broker's rechecker),
/// so health names them separately.
pub(crate) fn apply_dep_blocked(by_queue: &mut Map<String, Value>, rows: &[Value]) {
    for r in rows {
        let q = r.get("queue").and_then(|v| v.as_str()).unwrap_or("");
        let n = r.get("n").and_then(|v| v.as_i64()).unwrap_or(0);
        if let Some(obj) = by_queue.get_mut(q).and_then(|e| e.as_object_mut()) {
            obj.insert("dep_blocked".to_string(), json!(n));
        }
    }
}

/// Fold per-queue terminal-event counts (#1233) into health entries:
/// the terminal-events query counts completed AND failed events
/// together, so a queue could show thousands of terminal events in
/// 7d with no way to tell whether any were failures — and the epic's
/// "zero dead-in-queue over a rolling 7 days" criterion stayed
/// unmeasured. The failed-only sums (f24/f7) name the dead-in-queue
/// count for each window; queues with no failed events keep the zero
/// default from health_entry. The failed sums count terminal
/// failures only: a requeued or blocked 'failed' event is a live
/// retry, not a death, and lease expiry at cap counts as a failure
/// (see the terminal predicate in verb_health's query). Rows arrive
/// as {queue, n24, n7, f24, f7}.
pub(crate) fn apply_terminal_events(by_queue: &mut Map<String, Value>, rows: &[Value]) {
    for r in rows {
        let q = r.get("queue").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(obj) = by_queue.get_mut(q).and_then(|e| e.as_object_mut()) {
            obj.insert(
                "terminal_events_24h".to_string(),
                r.get("n24").cloned().unwrap_or(json!(0)),
            );
            obj.insert(
                "terminal_events_7d".to_string(),
                r.get("n7").cloned().unwrap_or(json!(0)),
            );
            obj.insert(
                "failed_events_24h".to_string(),
                r.get("f24").cloned().unwrap_or(json!(0)),
            );
            obj.insert(
                "failed_events_7d".to_string(),
                r.get("f7").cloned().unwrap_or(json!(0)),
            );
        }
    }
}

/// The storage-layer not_before rule (#9179, closing the #6426
/// bypass): every value a verb stores in a row's not_before must
/// satisfy the same rule the client flag validator and the broker
/// dispatch gate apply — a non-empty RFC 3339 timestamp no more
/// than 366 days out. The dispatch gate covers requests that pass
/// through it; the verbs are the last line, because a stored
/// "3600" (delay-seconds semantics in the absolute field) sorts
/// after every real timestamp in the claim predicate's TEXT
/// comparison and the parked row can never lapse.
pub(crate) fn validate_stored_not_before(raw: &str) -> Result<(), String> {
    crate::validate::validate_not_before(&json!(raw), "not_before")
}

/// Fold per-queue malformed parked counts (#9179 hygiene) into
/// health entries: parked rows whose stored not_before fails the
/// rule above are invisible to the lapse path until woken by hand,
/// so health names them instead of letting them hide inside the
/// ordinary parked count. Rows arrive as {queue, not_before}.
pub(crate) fn apply_malformed_parked(by_queue: &mut Map<String, Value>, rows: &[Value]) {
    let mut counts: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    for r in rows {
        let nb = r.get("not_before").and_then(|v| v.as_str()).unwrap_or("");
        if validate_stored_not_before(nb).is_err() {
            let q = r.get("queue").and_then(|v| v.as_str()).unwrap_or("");
            *counts.entry(q.to_string()).or_insert(0) += 1;
        }
    }
    for (q, n) in counts {
        if let Some(obj) = by_queue.get_mut(&q).and_then(|e| e.as_object_mut()) {
            obj.insert("malformed_parked".to_string(), json!(n));
        }
    }
}

pub(crate) fn verb_health(t: &TursoBackend, req: &Value) -> Value {
    let queue_filter = req_str(req, "queue").map(str::to_string);
    let now = now_unix();
    let work = (|| -> Result<Value, TErr> {
        let mut sql = "SELECT queue, status, COUNT(*) AS n, \
               MIN(CASE WHEN status = 'queued' THEN created_at END) AS oldest_queued_at \
             FROM tasks"
            .to_string();
        let mut args: Vec<Arg> = Vec::new();
        if let Some(q) = &queue_filter {
            sql += " WHERE queue = ?";
            args.push(Arg::Text(q.clone()));
        }
        sql += " GROUP BY queue, status ORDER BY queue, status";
        let rows = t.query_objs(&sql, &args, &[])?;
        let mut by_queue: Map<String, Value> = Map::new();
        for r in &rows {
            let q = r
                .get("queue")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let entry = by_queue
                .entry(q.clone())
                .or_insert_with(|| health_entry(&q));
            let status = r
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let n = r.get("n").and_then(|v| v.as_i64()).unwrap_or(0);
            if let Some(obj) = entry.as_object_mut() {
                if let Some(slot) = obj.get_mut(&status) {
                    *slot = json!(n);
                }
                let total = obj.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
                obj.insert("total".to_string(), json!(total + n));
                if status == "queued" {
                    obj.insert(
                        "oldest_queued_at".to_string(),
                        r.get("oldest_queued_at").cloned().unwrap_or(Value::Null),
                    );
                }
            }
        }
        // At-cap queued counts (#6528): the dead-in-queue alert
        // class. Separate query because the status GROUP BY above
        // cannot express the attempts >= max_attempts predicate.
        let mut asql = "SELECT queue, COUNT(*) AS n FROM tasks \
             WHERE status = 'queued' AND attempts >= max_attempts"
            .to_string();
        let mut aargs: Vec<Arg> = Vec::new();
        if let Some(q) = &queue_filter {
            asql += " AND queue = ?";
            aargs.push(Arg::Text(q.clone()));
        }
        asql += " GROUP BY queue";
        let arows = t.query_objs(&asql, &aargs, &[])?;
        apply_at_cap_queued(&mut by_queue, &arows);
        // Dep-blocked counts (#8276): same separate-query shape as
        // at-cap — the status GROUP BY cannot express "carries a
        // dep record".
        let mut dsql = "SELECT queue, COUNT(*) AS n FROM tasks \
             WHERE status = 'blocked' AND blocked_deps IS NOT NULL"
            .to_string();
        let mut dargs: Vec<Arg> = Vec::new();
        if let Some(q) = &queue_filter {
            dsql += " AND queue = ?";
            dargs.push(Arg::Text(q.clone()));
        }
        dsql += " GROUP BY queue";
        let drows = t.query_objs(&dsql, &dargs, &[])?;
        apply_dep_blocked(&mut by_queue, &drows);
        // Malformed parked rows (#9179 hygiene): fetched as raw
        // values because the failure test is the shared validator,
        // not a SQL predicate; parked counts are small. NULL
        // not_before rows are fetched too (#9179 class (c)2): such a
        // park has no lapse term at all, so the claim predicate's
        // parked branch can never release it — the same hand-wake
        // bind as a malformed timestamp, and health must name it.
        let mut hsql = "SELECT queue, not_before FROM tasks \
             WHERE status = 'parked'"
            .to_string();
        let mut hargs: Vec<Arg> = Vec::new();
        if let Some(q) = &queue_filter {
            hsql += " AND queue = ?";
            hargs.push(Arg::Text(q.clone()));
        }
        let hrows = t.query_objs(&hsql, &hargs, &[])?;
        apply_malformed_parked(&mut by_queue, &hrows);
        // Terminal-event counters, the agent.repo_queue_health
        // view's terminal_events_24h/7d (#5690): events and tasks
        // share this database, so the JOIN the PG view did is a
        // local query here — no cross-database problem. The failed-
        // only sums (f24/f7, #1233) split dead-in-queue out of the
        // completed+failed totals, so the epic's "zero dead-in-
        // queue over a rolling 7 days" criterion reads off health.
        // A 'failed' event is terminal only when the task actually
        // died: verb_fail stamps detail.requeued=true on a transient
        // retry and detail.reason_class='blocked' on a block, and
        // both still emit kind='failed' — counting every 'failed'
        // event would count live retries as dead-in-queue (#12682
        // Codex review). Lease expiry at cap is the other terminal
        // failure, but it emits kind='lease_expired_at_cap', so it
        // belongs in the filter set and in the failed sums. A
        // 'failed' event with no disposition in its detail
        // (externally appended) counts as terminal: an explicit
        // failure with nothing recorded is a death, not a retry.
        // Placeholder order: n24's 24h cutoff, f24's 24h cutoff,
        // the 7d window floor, then the optional queue filter.
        let failed_terminal = "(e.kind = 'lease_expired_at_cap' OR \
             (e.kind = 'failed' \
              AND COALESCE(json_extract(e.detail, '$.requeued'), 0) = 0 \
              AND COALESCE(json_extract(e.detail, '$.reason_class'), '') <> 'blocked'))";
        let mut tsql = format!(
            "SELECT t.queue AS queue, COUNT(*) AS n7, \
               SUM(CASE WHEN e.created_at > ? THEN 1 ELSE 0 END) AS n24, \
               SUM(CASE WHEN {failed_terminal} THEN 1 ELSE 0 END) AS f7, \
               SUM(CASE WHEN {failed_terminal} AND e.created_at > ? THEN 1 ELSE 0 END) AS f24 \
             FROM events e JOIN tasks t ON t.id = e.task_id \
             WHERE e.kind IN ('completed', 'failed', 'lease_expired_at_cap') AND e.created_at > ?"
        );
        let mut targs: Vec<Arg> = vec![
            Arg::Text(iso(now - 86_400)),
            Arg::Text(iso(now - 86_400)),
            Arg::Text(iso(now - 7 * 86_400)),
        ];
        if let Some(q) = &queue_filter {
            tsql += " AND t.queue = ?";
            targs.push(Arg::Text(q.clone()));
        }
        tsql += " GROUP BY t.queue";
        let trows = t.query_objs(&tsql, &targs, &[])?;
        apply_terminal_events(&mut by_queue, &trows);
        let (rsql, rargs) = health_lease_recovery_query(now, queue_filter.as_deref());
        apply_lease_recoveries(&mut by_queue, &t.query_objs(&rsql, &rargs, &[])?);
        Ok(Value::Array(by_queue.into_iter().map(|(_, v)| v).collect()))
    })();
    match work {
        Ok(rows) => {
            let netloc = t
                .url()
                .split("://")
                .nth(1)
                .unwrap_or(t.url())
                .split('/')
                .next()
                .unwrap_or("")
                .to_string();
            ok(json!({
                "project_netloc": netloc,
                "project_source": "turso",
                "backend": "turso",
                "rows": rows,
            }))
        }
        Err(e) => terr(e),
    }
}

// ---------------------------------------------------------------------------
// Merge-intent stack storage (#8582 increment 2) — broker endpoints
// over the merge_intents table (DDL of record:
// crate::merge_intent::MERGE_INTENT_DDL, applied via SCHEMA above).
// Record/list came first; the transition verb (increment 4) moves
// intents through the core's lifecycle for the replay executor. The
// append rules themselves (position, base tip) are the pure core's
// (plan_append), so storage cannot drift from replay semantics, and
// a stack's full state — branches, order, owners — reads back from
// this database alone while GitHub is down.
// ---------------------------------------------------------------------------
