//! turso_queue::lifecycle_wake — release and wake verbs (#16255).
//!
//! Split from turso_queue::lifecycle as a behavior-preserving module
//! split; re-exported through turso_queue so call paths stay unchanged.

use super::*;

/// Whether a task row may be woken by the /wake verb (#8184):
/// only a parked (broker-held waiting) row. Claimed/queued rows
/// are already in the claim flow; terminal rows are done.
pub(crate) fn wake_eligible(status: &str) -> Result<(), String> {
    match status {
        "parked" => Ok(()),
        // #8234: a sink row is not a wait and cannot be woken —
        // it is already claimable; the refusal says so instead of
        // the generic not-a-wait message.
        "handed_off" => Err(
            "task status handed_off cannot be woken: a handed_off row is not \
             a wait — it is already claimable, claim it instead"
                .to_string(),
        ),
        other => Err(format!(
            "task status {other} cannot be woken (only parked waits)"
        )),
    }
}

/// The wake verb (#8184): release a broker-held wait NOW because
/// its condition was satisfied — the triage step waking an item
/// it just triaged is the canonical caller. The row returns to
/// queued with its wait fields cleared, due immediately; the
/// next claim is an ordinary execution claim. This replaces the
/// lanes' 25-minute re-check loop as the wake path for recorded
/// waits: the park TTL floor is only the backstop.
/// Release a claimed task straight back to queued (#8217): the
/// holder gives the item back to the pool NOW — no park timer, no
/// attempt change (the claim happened; the `released` event
/// carries the reason, and revive remains the cap-repair tool).
/// One exception (#12901): when the released claim consumed the
/// task's last attempt, a queued return would be a zombie — the
/// claim pick (attempts < max_attempts) can never select the row
/// again — so the release lands where an at-cap lease expiry
/// lands (#6463): failed, with the release reason in last_error,
/// and revive takes it from there.
/// Holder-only, through the same claimed_by guard as checkpoint.
/// This is the dispatch failure path: an item whose sub-task
/// session failed to launch/bind returns to the pool immediately
/// instead of sitting claimed-idle under the dispatcher.
/// A release may also carry a platform limitation (#14993): the
/// route-mismatch hand-back, recorded on the lane ledger so the
/// claim pick stops offering the task to the wrong family.
pub(crate) fn verb_release(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker").unwrap_or("").to_string();
    let reason = req_str(req, "reason").unwrap_or("").to_string();
    if reason.trim().is_empty() {
        return fail(
            2,
            "release_repo_task: a release requires a reason              (--reason): the audit event is the only record of why              the item went back"
                .to_string(),
        );
    }
    // #14993: a release may carry a platform limitation -- the
    // route-mismatch hand-back. A lane that draws a task routed to
    // a seat it is not (a laptop checkout, an opencode-only
    // packet) records the limitation as it hands the task back,
    // and the claim pick (PLATFORM_LIMIT_PICK_CLAUSE) then never
    // offers the task to another family again, instead of
    // re-offering it on every redraw. Validated exactly like the
    // lane verb's set (#8210): a real family, and a recorded
    // reason of its own.
    let limit_platform = req_str(req, "platform_limit").map(str::to_string);
    let limit_reason = req_str(req, "platform_limit_reason").map(str::to_string);
    if let Some(e) = platform_limit_error(limit_platform.as_deref(), limit_reason.as_deref()) {
        return fail(2, format!("release_repo_task: {e}"));
    }
    let limit_family = limit_platform
        .as_deref()
        .and_then(|l| parse_platform(Some(l)).ok().flatten());
    let row = match claimed_by(t, task_id, &worker, "release_repo_task", req) {
        Ok(r) => r,
        Err(v) => return v,
    };
    let work = (|| -> Result<Value, TErr> {
        // A released claim never leaves a binding behind
        // (migration 0023 §4's rule, mirrored from the claim path).
        let progress = row.get("progress").cloned().unwrap_or(json!({}));
        // #12901: where a released claim lands is the question
        // lease expiry already answers — expire_leases'
        // expiry_disposition oracle, computed on the same inputs
        // (the sink shape is read from the progress BEFORE the
        // binding is cleared, exactly as expire_leases reads it).
        // Below the cap the row returns to queued as before. At
        // the cap a queued return is the silent zombie of the
        // claim→release churn (task 21418: four sessionless
        // claim/release cycles in ~13 minutes left the row queued
        // at attempts == max_attempts, unclaimable, counted as
        // queued work, with nothing on the row recording why) —
        // so an at-cap release fails the row with the release
        // reason in last_error, and the audit event is the fail
        // event, whose history transition (claimed → failed) is
        // the true one. Sink rows are exempt, as in expire_leases:
        // the sink pick serves them under its own rule.
        let attempts = row.get("attempts").and_then(|v| v.as_i64()).unwrap_or(0);
        let max_attempts = row
            .get("max_attempts")
            .and_then(|v| v.as_i64())
            .unwrap_or(crate::validate::TASK_DEFAULT_MAX_ATTEMPTS as i64);
        let to_sink = expired_claim_returns_to_sink(&progress);
        let fail_at_cap =
            !to_sink && expiry_disposition(attempts, max_attempts) == ExpiryDisposition::FailAtCap;
        let (progress, cleared) = clear_binding(&progress, "release_repo_task");
        let cap_error = format!("released at attempt cap ({attempts}/{max_attempts}): {reason}");
        let mut args = vec![];
        let sql = if fail_at_cap {
            args.push(Arg::Text(cap_error.clone()));
            format!(
                "UPDATE tasks SET status = 'failed', worker_id = NULL, \
                   lease_until = NULL, not_before = NULL, park_kind = NULL, \
                   wait_kind = NULL, last_error = ?, progress = ?, updated_at = ? \
                 WHERE id = ?{HOLDER_GUARD}"
            )
        } else {
            format!(
                "UPDATE tasks SET status = 'queued', worker_id = NULL, \
                   lease_until = NULL, not_before = NULL, park_kind = NULL, \
                   wait_kind = NULL, progress = ?, updated_at = ? \
                 WHERE id = ?{HOLDER_GUARD}"
            )
        };
        args.push(Arg::Text(progress.to_string()));
        args.push(Arg::Text(now_iso()));
        args.push(Arg::Int(task_id));
        args.extend(holder_guard_args(&worker, &row));
        let upd = t.exec(&sql, &args)?;
        if upd.affected == 0 {
            return Ok(claim_changed("release_repo_task", task_id));
        }
        t.exec("DELETE FROM leases WHERE task_id = ?", &[Arg::Int(task_id)])?;
        // #14993: record the limitation on the task's lane ledger
        // (the row the claim pick reads). A claimed task may have
        // no ledger row yet -- assignment creates one, a bare claim
        // does not -- so the write upserts: update the row when one
        // exists, insert a minimal one carrying just the limit
        // when none does.
        if let Some(fam) = &limit_family {
            let upd = t.exec(
                "UPDATE repo_task_lane_ledger SET platform_limit = ?, \
                   platform_limit_reason = ?, updated_at = ? \
                 WHERE task_id = ?",
                &[
                    Arg::Text(fam.clone()),
                    arg_str(limit_reason.as_deref()),
                    Arg::Text(now_iso()),
                    Arg::Int(task_id),
                ],
            )?;
            if upd.affected == 0 {
                let queue = row
                    .get("queue")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let now = now_iso();
                t.exec(
                    "INSERT INTO repo_task_lane_ledger \
                     (queue, task_id, platform_limit, platform_limit_reason, assigned_by, assigned_at, updated_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                    &[
                        Arg::Text(queue),
                        Arg::Int(task_id),
                        Arg::Text(fam.clone()),
                        arg_str(limit_reason.as_deref()),
                        Arg::Text(worker.clone()),
                        Arg::Text(now.clone()),
                        Arg::Text(now),
                    ],
                )?;
            }
        }
        touch_worker(t, &worker, Some(task_id))?;
        if let Some(old) = &cleared {
            on_binding_cleared(t, &worker, task_id, old, "release_repo_task")?;
        }
        // #12901: an at-cap release records a `failed` event (the
        // verb_fail shape: the error text plus the release's own
        // marks), so the history transition written for the event
        // is the true claimed → failed; a below-cap release keeps
        // the `released` event.
        let (kind, detail) = if fail_at_cap {
            (
                "failed",
                json!({
                    "reason": reason, "error": cap_error,
                    "attempts": attempts, "max_attempts": max_attempts,
                    "released_at_cap": true,
                    "via": "release_repo_task_turso",
                    "cleared_session_id": cleared,
                    "platform_limit": limit_family,
                    "platform_limit_reason": limit_reason,
                }),
            )
        } else {
            (
                "released",
                json!({
                    "reason": reason, "via": "release_repo_task_turso",
                    "cleared_session_id": cleared,
                    "platform_limit": limit_family,
                    "platform_limit_reason": limit_reason,
                }),
            )
        };
        event(
            t,
            Some(&worker),
            Some(task_id),
            kind,
            &with_marks(&detail, &row),
        )?;
        let row = get_task(t, task_id).map(|r| r.unwrap_or(Value::Null))?;
        Ok(ok(json!({ "row": row })))
    })();
    match work {
        Ok(v) => v,
        Err(e) => terr(e),
    }
}

pub(crate) fn verb_wake(t: &TursoBackend, req: &Value) -> Value {
    let task_id = req_i64(req, "task_id").unwrap_or(0);
    let worker = req_str(req, "worker")
        .unwrap_or("fleet-queue-cli")
        .to_string();
    let reason = req_str(req, "reason").unwrap_or("").to_string();
    let work = (|| -> Result<Value, String> {
        let Some(row) = get_task(t, task_id).map_err(|e| e)? else {
            return Err(format!("wake_task: task {task_id} does not exist"));
        };
        let status = row
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let prev_wait_kind = row
            .get("wait_kind")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if status == "blocked" && dep_block_active(&row) {
            // #8276: wake on a dep-blocked task forces an immediate
            // recheck of that task — the only honest answer to
            // "is the gate clear yet?" is the broker's own check.
            // The recheck unblocks iff every dep has resolved; the
            // row returned is the post-recheck state either way.
            let mut cache = std::collections::HashMap::new();
            dep_recheck_one(t, &row, &mut cache, now_unix()).map_err(|e| e)?;
            return get_task(t, task_id)
                .map(|r| r.unwrap_or(Value::Null))
                .map_err(|e| e);
        }
        wake_eligible(&status).map_err(|e| format!("wake_task: task {task_id}: {e}"))?;
        t.exec(
            "UPDATE tasks SET status = 'queued', not_before = NULL, \
               park_kind = NULL, wait_kind = NULL, worker_id = NULL, \
               lease_until = NULL, updated_at = ? \
             WHERE id = ? AND status = 'parked'",
            &[Arg::Text(now_iso()), Arg::Int(task_id)],
        )
        .map_err(|e| e)?;
        event(
            t,
            Some(&worker),
            Some(task_id),
            "woken",
            &with_marks(
                &json!({
                    "reason": reason, "previous_status": status,
                    "previous_wait_kind": prev_wait_kind,
                    "via": "wake_task_turso",
                }),
                &row,
            ),
        )
        .map_err(|e| e)?;
        get_task(t, task_id)
            .map(|r| r.unwrap_or(Value::Null))
            .map_err(|e| e)
    })();
    match work {
        Ok(row) if !row.is_null() => ok(json!({"row": row})),
        Ok(_) => fail(5, format!("wake_task: task {task_id} does not exist")),
        Err(e) if e.starts_with("wake_task:") => fail(5, e),
        Err(e) => terr(e),
    }
}
