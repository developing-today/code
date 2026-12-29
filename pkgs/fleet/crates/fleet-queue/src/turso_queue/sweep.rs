//! turso_queue::sweep — parked-task revalidation sweeper and
//! coverage verb: revalidate_outcome, revalidate_parked,
//! sweep_observe_only, verb_sweep, verb_coverage.
//!
//! Split from turso_queue::core for #16255 (production-line
//! guard): a sequential, behavior-preserving module split. The
//! parent module re-exports every item, so all crate paths are
//! unchanged.

use super::*;

/// The revalidate_parked_tasks outcome for one parked task, as a
/// pure function of what the sweeper could observe (migration 0023
/// §revalidate): the DB-verifiable kinds release, time parks are
/// only ever confirmed (elapsed time is never evidence — they
/// release through claim at not_before), and anything the database
/// cannot verify goes stale so the park surfaces for an agent with
/// external access instead of sitting silently.
pub(crate) fn revalidate_outcome(
    kind: Option<&str>,
    target_status: Option<&str>,
    want_status: Option<&str>,
    event_seen: bool,
) -> &'static str {
    match kind {
        Some("time") => "confirmed",
        Some("task_terminal") => match target_status {
            None => "stale",
            Some("done") | Some("cancelled") => "released",
            Some(_) => "confirmed",
        },
        Some("task_status") => match (
            target_status,
            want_status.map(str::trim).filter(|w| !w.is_empty()),
        ) {
            (None, _) | (_, None) => "stale",
            (Some(s), Some(want)) if s == want => "released",
            (Some(_), Some(_)) => "confirmed",
        },
        Some("event_seen") => {
            if event_seen {
                "released"
            } else {
                "confirmed"
            }
        }
        _ => "stale",
    }
}

/// revalidate_parked_tasks port (migration 0023, as fixed by 0024),
/// replacing the retired pg_cron job park-revalidation-daily
/// (#6803). Checks parked tasks whose last check (or last update)
/// is older than min_age_seconds, oldest first, up to limit, and
/// stamps last_checked_at / check_outcome on each. Satisfied
/// DB-verifiable conditions release the task to queued with the
/// binding cleared and a park_released event; every check leaves a
/// park_revalidated event, worker 'park-revalidation-sweeper'.
///
/// observe_only (the C3 landing mode, agent-events-turso.md):
/// outcomes are computed and logged (releases as would_release)
/// but no task row is mutated, so an enabled run re-checks the
/// same population. Since the #16006 activation the scheduled
/// sweep runs live by default (see sweep_observe_only);
/// observe_only is now an explicit opt-in for a dry cycle.
pub(crate) fn revalidate_parked(
    t: &TursoBackend,
    min_age_seconds: i64,
    limit: i64,
    observe_only: bool,
) -> Result<Value, TErr> {
    let cutoff = iso(now_unix().saturating_sub(min_age_seconds.max(0)));
    let rows = t.query_objs(
        &format!(
            "SELECT {TASK_COLS} FROM tasks WHERE status = 'parked' \
             AND COALESCE(last_checked_at, updated_at) < ? \
             ORDER BY COALESCE(last_checked_at, updated_at) ASC LIMIT ?"
        ),
        &[Arg::Text(cutoff), Arg::Int(limit.clamp(1, 5000))],
        &TASK_JSON_COLS,
    )?;
    let mut results: Vec<Value> = Vec::new();
    let (mut released, mut confirmed, mut stale, mut would_release) = (0i64, 0i64, 0i64, 0i64);
    for row in &rows {
        let id = row.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
        let condition = row.get("ready_condition").cloned().unwrap_or(Value::Null);
        let kind = condition.get("kind").and_then(|v| v.as_str());
        let mut target_status: Option<String> = None;
        let mut event_seen = false;
        let mut effective_kind = kind;
        match kind {
            Some("task_terminal") | Some("task_status") => {
                if let Some(tid) = condition.get("task_id").and_then(|v| v.as_i64()) {
                    if tid > 0 && !(kind == Some("task_terminal") && tid == id) {
                        let trow = t.query_objs(
                            "SELECT status FROM tasks WHERE id = ?",
                            &[Arg::Int(tid)],
                            &[],
                        )?;
                        target_status = trow.into_iter().next().and_then(|r| {
                            r.get("status").and_then(|v| v.as_str()).map(str::to_string)
                        });
                    }
                }
            }
            Some("event_seen") => {
                let tid = condition
                    .get("task_id")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(id);
                let ek = condition
                    .get("event_kind")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if tid > 0 {
                    if let Some(ek) = ek {
                        let nrow = t.query_objs(
                            "SELECT COUNT(*) AS n FROM events WHERE task_id = ? AND kind = ?",
                            &[Arg::Int(tid), Arg::Text(ek.to_string())],
                            &[],
                        )?;
                        let n = nrow
                            .into_iter()
                            .next()
                            .and_then(|r| r.get("n").and_then(|v| v.as_i64()))
                            .unwrap_or(0);
                        event_seen = n > 0;
                    } else {
                        effective_kind = None;
                    }
                } else {
                    effective_kind = None;
                }
            }
            _ => {}
        }
        let outcome = revalidate_outcome(
            effective_kind,
            target_status.as_deref(),
            condition.get("status").and_then(|v| v.as_str()),
            event_seen,
        );
        if observe_only {
            let logged = if outcome == "released" {
                would_release += 1;
                "would_release"
            } else {
                match outcome {
                    "confirmed" => confirmed += 1,
                    _ => stale += 1,
                }
                outcome
            };
            event(
                t,
                Some("park-revalidation-sweeper"),
                Some(id),
                "park_revalidated",
                &json!({"outcome": logged, "condition_kind": kind, "observe_only": true, "via": "revalidate_parked_tasks"}),
            )?;
            results.push(json!({"task_id": id, "outcome": logged}));
            continue;
        }
        match outcome {
            "released" => {
                released += 1;
                let progress = row.get("progress").cloned().unwrap_or(json!({}));
                let (progress, cleared) = clear_binding(&progress, "revalidate_parked_tasks");
                let mut stamp = json!({
                    "outcome": "released", "at": now_iso(), "condition": condition,
                });
                if let Some(note) = condition.get("note") {
                    stamp["note"] = note.clone();
                }
                let progress = merge_obj(&progress, &json!({"park_revalidation": stamp}));
                t.exec(
                    "UPDATE tasks SET status = 'queued', not_before = NULL, \
                       last_checked_at = ?, check_outcome = 'released', \
                       progress = ?, updated_at = ? \
                     WHERE id = ? AND status = 'parked'",
                    &[
                        Arg::Text(now_iso()),
                        Arg::Text(progress.to_string()),
                        Arg::Text(now_iso()),
                        Arg::Int(id),
                    ],
                )?;
                if let Some(old) = cleared {
                    on_binding_cleared(
                        t,
                        "park-revalidation-sweeper",
                        id,
                        &old,
                        "revalidate_parked_tasks",
                    )?;
                }
                event(
                    t,
                    Some("park-revalidation-sweeper"),
                    Some(id),
                    "park_released",
                    &json!({"condition": condition, "via": "revalidate_parked_tasks"}),
                )?;
            }
            _ => {
                if outcome == "confirmed" {
                    confirmed += 1;
                } else {
                    stale += 1;
                }
                t.exec(
                    "UPDATE tasks SET last_checked_at = ?, check_outcome = ?, \
                       updated_at = ? WHERE id = ? AND status = 'parked'",
                    &[
                        Arg::Text(now_iso()),
                        Arg::Text(outcome.to_string()),
                        Arg::Text(now_iso()),
                        Arg::Int(id),
                    ],
                )?;
                event(
                    t,
                    Some("park-revalidation-sweeper"),
                    Some(id),
                    "park_revalidated",
                    &json!({"outcome": outcome, "condition_kind": kind, "via": "revalidate_parked_tasks"}),
                )?;
            }
        }
        results.push(json!({"task_id": id, "outcome": outcome}));
    }
    Ok(json!({
        "checked": rows.len(), "released": released, "confirmed": confirmed,
        "stale": stale, "would_release": would_release,
        "observe_only": observe_only, "results": results,
    }))
}

/// #16006: whether a /sweep request runs its park revalidation
/// in observe-only mode. Absent the field, the sweep is LIVE:
/// the C3 observe-only landing (#6803, agent-events-turso.md)
/// was the gated rollout, and the default scheduled path now
/// releases satisfied broker-condition parks (task_terminal,
/// task_status, event_seen) to queued. Observe-only must be
/// asked for explicitly (observe_only=true). person_answer
/// parks are unaffected either way: revalidate_outcome never
/// releases them, so they still wait for the person's /wake.
pub(crate) fn sweep_observe_only(req: &Value) -> bool {
    req_bool(req, "observe_only").unwrap_or(false)
}

/// One sweeper cycle (#6803): the Turso replacement for the retired
/// pg_cron trio — expire_leases (was every minute), prune_events
/// (daily 04:17) and revalidate_parked_tasks (daily 05:17) — driven
/// by systemd timers POSTing here. Parts are opt-in per call except
/// expire, which defaults on: the minutely timer sends
/// {"expire": true} alone, the daily timer adds prune + revalidate.
/// observe_only defaults false since the #16006 activation (see
/// sweep_observe_only): the default cycle releases satisfied
/// broker-condition parks; passing observe_only=true still runs a
/// non-mutating observe cycle. A summary event is appended only
/// when the cycle changed something or ran the daily parts, so the
/// minutely expire stays silent while it has nothing to expire.
pub(crate) fn verb_sweep(t: &TursoBackend, req: &Value) -> Value {
    let do_expire = req_bool(req, "expire").unwrap_or(true);
    let do_revalidate = req_bool(req, "revalidate").unwrap_or(false);
    let do_prune = req_bool(req, "prune").unwrap_or(false);
    let observe_only = sweep_observe_only(req);
    let work = (|| -> Result<Value, TErr> {
        let mut out = json!({"observe_only": observe_only});
        let mut expired = 0i64;
        if do_expire {
            expired = expire_leases(t)?;
            out["expired_leases"] = json!(expired);
        }
        if do_revalidate {
            out["revalidation"] = revalidate_parked(
                t,
                req_i64(req, "min_age_seconds").unwrap_or(86_400),
                req_i64(req, "limit").unwrap_or(500),
                observe_only,
            )?;
        }
        if do_prune {
            let (deleted, cutoff) = prune_events(t, req_i64(req, "keep_days").unwrap_or(30))?;
            out["prune"] = json!({"deleted": deleted, "cutoff": cutoff});
        }
        // #8276: the dep rechecker rides the sweep — the
        // fleet-queue-expire timer already POSTs /sweep every
        // minute, so dep-blocked tasks are re-examined on their
        // own dep_next_recheck_at schedule with no new service
        // and no lane awake. Opt out per call: dep_recheck=false.
        let dep_summary = if req_bool(req, "dep_recheck").unwrap_or(true) {
            Some(run_dep_rechecks(
                t,
                req_i64(req, "dep_limit").unwrap_or(200),
            )?)
        } else {
            None
        };
        let dep_checked = dep_summary
            .as_ref()
            .and_then(|s| s.get("checked"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if let Some(s) = dep_summary {
            out["dep_recheck"] = s;
        }
        // #10648: the quarantine rechecker rides the sweep beside
        // the dep rechecker, on the same expire timer — a blocked
        // row whose recorded claim-path quarantine no longer
        // reproduces is requeued automatically, so a repaired
        // packet can never fossilize in blocked again. Opt out
        // per call: quarantine_recheck=false.
        let quarantine_summary = if req_bool(req, "quarantine_recheck").unwrap_or(true) {
            Some(run_quarantine_rechecks(
                t,
                req_i64(req, "quarantine_limit").unwrap_or(200),
            )?)
        } else {
            None
        };
        let quarantine_checked = quarantine_summary
            .as_ref()
            .and_then(|s| s.get("checked"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if let Some(s) = quarantine_summary {
            out["quarantine_recheck"] = s;
        }
        // #14212: the time rechecker rides the sweep beside the
        // dep and quarantine recheckers, on the same expire
        // timer — a blocked row whose time ready_condition has
        // lapsed is requeued within one sweep minute, so a
        // wait-until-time block can never fossilize in blocked
        // again. Opt out per call: time_recheck=false.
        let time_summary = if req_bool(req, "time_recheck").unwrap_or(true) {
            Some(run_time_rechecks(
                t,
                req_i64(req, "time_limit").unwrap_or(200),
            )?)
        } else {
            None
        };
        let time_checked = time_summary
            .as_ref()
            .and_then(|s| s.get("checked"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if let Some(s) = time_summary {
            out["time_recheck"] = s;
        }
        // #9177: the closed-bound detective rides the sweep too —
        // the same minutely timer already POSTs /sweep, so every
        // bound (session-stamped claimed|parked) task gets its
        // issue read on GitHub once per cycle and crossed with the
        // closure log; a closed issue without the bound task's
        // completion record raises one throat alert. Opt out per
        // call: closed_bound=false. The detective never fails the
        // sweep: its errors (store, unreadable log) are reported
        // inside its own summary and the cycle continues.
        let closed_bound_summary = if req_bool(req, "closed_bound").unwrap_or(true) {
            match run_closed_bound_checks(t, req_i64(req, "closed_bound_limit").unwrap_or(200)) {
                Ok(s) => Some(s),
                Err(e) => Some(json!({"error": e})),
            }
        } else {
            None
        };
        let closed_bound_missing = closed_bound_summary
            .as_ref()
            .and_then(|s| s.get("missing_record"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if let Some(s) = closed_bound_summary {
            out["closed_bound"] = s;
        }
        // #14170 Q5: the label cache sweep rides the sweep, at most
        // hourly (a checkpoint records the last pass), over
        // actionable statuses only. It never fails the sweep. Opt
        // out per call: labels_sync=false; labels_sync_force=true
        // runs it regardless of the interval.
        if req_bool(req, "labels_sync").unwrap_or(true) {
            if let Some(s) =
                sweep_task_labels(t, req_bool(req, "labels_sync_force").unwrap_or(false))
            {
                out["labels_sync"] = s;
            }
        }
        if expired > 0
            || do_revalidate
            || do_prune
            || dep_checked > 0
            || quarantine_checked > 0
            || time_checked > 0
            || closed_bound_missing > 0
        {
            event(t, Some("fleet-sweeper"), None, "sweep", &out)?;
        }
        Ok(out)
    })();
    match work {
        Ok(v) => ok(json!({"row": v})),
        Err(e) => terr(e),
    }
}

/// `/coverage` — read-only reconciliation of an issue set against queue
/// coverage (#7016).
///
/// The caller supplies the open-issue set it just enumerated from GitHub
/// (`issues`: `[{"number": 7016, "title": "…"}]`); this verb answers, for
/// each one, whether its repo-health dedupe key is covered by a LIVE task
/// in the named queue. A done/cancelled/failed task is NOT coverage
/// (Drew's doctrine, 2026-11-07: a done task means triage or a slice, not
/// a resolved issue), and neither is a task in another queue.
///
/// The caller may also supply `pulls` (`[{"number": 123}]`, #12280): the
/// answer then carries `covered_pulls` / `uncovered_pulls` under the same
/// live-task rule, matched on the PR dedupe-key classes (the warden's
/// `pr` key and the reconciliation's `merge-watch` key). Callers that do
/// not send `pulls` get the issue-only answer, unchanged.
///
/// Read-only by construction: it never writes tasks or events, so it is
/// safe to run on a schedule and safe to run in observe mode. The caller
/// decides what to enqueue; the dedupe key makes that idempotent.
pub(crate) fn verb_coverage(t: &TursoBackend, req: &Value) -> Value {
    let queue = req_str(req, "queue").unwrap_or("").trim().to_string();
    if queue.is_empty() {
        return fail(2, "coverage: queue is required".to_string());
    }
    let repo = req_str(req, "repo").unwrap_or("").trim().to_string();
    let valid_repo = {
        let mut parts = repo.split('/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(owner), Some(name), None) => {
                !owner.is_empty()
                    && !name.is_empty()
                    && !repo.contains("..")
                    && !repo.chars().any(|c| c.is_whitespace() || c.is_control())
            }
            _ => false,
        }
    };
    if !valid_repo {
        return fail(2, "coverage: repo must be in owner/name form".to_string());
    }
    let issues = match req.get("issues").and_then(|v| v.as_array()) {
        Some(a) => a.clone(),
        None => return fail(2, "coverage: issues must be an array".to_string()),
    };
    let pulls: Option<Vec<Value>> = match req.get("pulls") {
        None => None,
        Some(v) => match v.as_array() {
            Some(a) => Some(a.clone()),
            None => return fail(2, "coverage: pulls must be an array".to_string()),
        },
    };
    let work = (|| -> Result<Value, TErr> {
        // One query for every live task in the queue that carries an
        // issue dedupe key; the match is done in Rust so both the
        // `triage` and `fix` classes count as coverage for the issue.
        let rows = t.query_objs(
            "SELECT id, status, dedupe_key FROM tasks \
             WHERE queue = ? AND dedupe_key IS NOT NULL \
               AND status IN ('queued','claimed','parked','handed_off','blocked')",
            &[Arg::Text(queue.clone())],
            &[],
        )?;
        let mut live: std::collections::HashMap<i64, (i64, String)> =
            std::collections::HashMap::new();
        let mut live_prs: std::collections::HashMap<i64, (i64, String)> =
            std::collections::HashMap::new();
        for r in &rows {
            let id = r.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let status = r
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let Some(key) = r.get("dedupe_key").and_then(|v| v.as_str()) else {
                continue;
            };
            if let Some(n) = issue_number_for_repo(key, &repo) {
                live.entry(n).or_insert((id, status.clone()));
            }
            if let Some(n) = pr_number_for_repo(key, &repo) {
                live_prs.entry(n).or_insert((id, status));
            }
        }
        let mut uncovered: Vec<Value> = Vec::new();
        let mut covered: Vec<Value> = Vec::new();
        let mut seen_issues: std::collections::HashSet<i64> = std::collections::HashSet::new();
        for iss in &issues {
            let Some(n) = iss
                .get("number")
                .and_then(|v| v.as_i64())
                .filter(|n| *n > 0)
            else {
                continue;
            };
            if !seen_issues.insert(n) {
                continue;
            }
            match live.get(&n) {
                Some((id, status)) => covered.push(json!({
                    "number": n,
                    "task": id,
                    "status": status,
                    "title": iss.get("title").cloned().unwrap_or(Value::Null),
                })),
                None => uncovered.push(json!({
                    "number": n,
                    "title": iss.get("title").cloned().unwrap_or(Value::Null),
                    "url": format!("https://github.com/{repo}/issues/{n}"),
                })),
            }
        }
        let mut out = json!({
            "queue": queue,
            "repo": repo,
            "open_issues": seen_issues.len(),
            "covered": covered.len(),
            "uncovered": uncovered.len(),
            "uncovered_issues": uncovered,
            "covered_issues": covered,
        });
        if let Some(pulls) = &pulls {
            let mut covered_pulls: Vec<Value> = Vec::new();
            let mut uncovered_pulls: Vec<Value> = Vec::new();
            let mut seen_pulls: std::collections::HashSet<i64> = std::collections::HashSet::new();
            for pr in pulls {
                let Some(n) = pr.get("number").and_then(|v| v.as_i64()).filter(|n| *n > 0) else {
                    continue;
                };
                if !seen_pulls.insert(n) {
                    continue;
                }
                match live_prs.get(&n) {
                    Some((id, status)) => covered_pulls.push(json!({
                        "number": n,
                        "task": id,
                        "status": status,
                    })),
                    None => uncovered_pulls.push(json!({ "number": n })),
                }
            }
            out["covered_pulls"] = json!(covered_pulls);
            out["uncovered_pulls"] = json!(uncovered_pulls);
        }
        Ok(out)
    })();
    match work {
        Ok(v) => ok(v),
        Err(e) => terr(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revalidate_outcome_marks_blank_or_missing_want_status_stale() {
        assert_eq!(
            revalidate_outcome(Some("task_status"), Some("queued"), None, false),
            "stale"
        );
        assert_eq!(
            revalidate_outcome(Some("task_status"), Some("queued"), Some("   "), false),
            "stale"
        );
    }

    #[test]
    fn revalidate_outcome_releases_and_confirms_valid_conditions() {
        assert_eq!(
            revalidate_outcome(Some("task_status"), Some("done"), Some("done"), false),
            "released"
        );
        assert_eq!(
            revalidate_outcome(Some("task_status"), Some("queued"), Some("done"), false),
            "confirmed"
        );
        assert_eq!(
            revalidate_outcome(Some("task_terminal"), None, None, false),
            "stale"
        );
        assert_eq!(
            revalidate_outcome(Some("time"), None, None, false),
            "confirmed"
        );
    }

    #[test]
    fn sweep_observe_only_defaults_false_and_honors_true() {
        assert!(!sweep_observe_only(&json!({})));
        assert!(sweep_observe_only(&json!({"observe_only": true})));
        assert!(!sweep_observe_only(&json!({"observe_only": false})));
    }
}
