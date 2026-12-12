//! turso_queue::work_identity — open-collision suppression at enqueue
//! (#10627).
//!
//! The 2026-11-16 outcome-taxonomy measurement found 630 issues
//! carrying two or more non-triage tasks, 155 sibling_done
//! completions in a week (the work landed under another task while
//! this one ran) and 86 same-issue pairs with overlapping claim
//! windows. The per-queue `dedupe_key` check did not catch them:
//! generators key the same work differently, and the one-queue
//! model files the same issue into more than one stream.
//!
//! Enqueue now also computes the packet's work identity —
//! (repo, issue, kind family, and for a PR shepherd the PRs it
//! shepherds) — and when a live task already holds that identity
//! in any queue, files no new row: the reply carries the existing
//! task (like a dedupe_key hit) plus a `work_identity_collision`
//! naming its id, state and identity, so a generator can route its
//! follow-up onto it. Failed and cancelled tasks never block a new
//! filing (re-queue after failure is unaffected). A COMPLETED task
//! does block (#13091): the claim-time staleness check (#10626)
//! fails open by standing rule, so during a probe degradation
//! completed work was served again and completed a second time;
//! the broker knows its own verified completions locally and
//! absorbs the re-filing itself, no probe involved.
//!
//! One completed kind is not completed issue work (#16007,
//! widened #16349): a triage task completes by filing its fix
//! follow-on, so a completed triage row must NOT absorb a triage
//! re-filing in either the dedupe-key check or the
//! completed-identity check below — the fresh triage task is the
//! reassessment an open labelled issue asks for, and `/coverage`
//! (live rows only) must be able to see it afterwards. A re-triage
//! re-serves no fix work: the follow-on it files carries the
//! deterministic fix key, still absorbed by the #13091 done-fix
//! rule, and a closed issue retires the revival at claim time
//! (#10626).
//!
//! Only kinds that work one issue one way take part: small_fix,
//! triage, and pr_shepherd (per PR set). ci_investigation,
//! second_pass and feature_slice are recurring by design and file
//! as before — a feature_slice parent issue carries many slices in
//! parallel, one dedupe key per slice ordinal (#12233 F2c). A packet
//! may declare `dedupe_exempt: true` (a recurring kind) or
//! `dedupe_override: "<reason>"` (a deliberate parallel, recorded
//! as a `dedupe_override` event on the new task). A quarantined
//! (invalid, blocked) row never absorbs a new filing: the repaired
//! packet files.

use super::*;

/// One packet's work identity (#10627).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkIdentity {
    pub repo: String,
    pub issue: i64,
    pub family: String,
    /// Canonical prompt-store ID; set only for prompt tasks.
    pub prompt_id: Option<String>,
    /// The shepherded PRs, sorted; empty for other families.
    pub prs: Vec<i64>,
}

impl WorkIdentity {
    pub fn key(&self) -> String {
        if let Some(prompt_id) = &self.prompt_id {
            return format!("{}#{}", self.repo, prompt_id);
        }
        let mut key = format!("{}#{}:{}", self.repo, self.issue, self.family);
        if !self.prs.is_empty() {
            let prs: Vec<String> = self.prs.iter().map(i64::to_string).collect();
            key.push_str(&format!(":pr{}", prs.join(",")));
        }
        key
    }
}

/// The kind family a packet kind files under, or None for kinds
/// that recur on one issue by design.
pub fn kind_family(kind: &str) -> Option<&'static str> {
    match kind {
        "small_fix" => Some("fix"),
        "triage" => Some("triage"),
        "pr_shepherd" => Some("pr_shepherd"),
        "prompt" => Some("prompt"),
        _ => None,
    }
}

/// The work identity of a task row or packet (its `payload`, plus
/// the queue for a payload with no repo). None when the packet has
/// no issue, its kind takes no part, or it declares an exemption.
pub fn work_identity(row: &Value) -> Option<WorkIdentity> {
    let payload = task_payload(row);
    if payload.get("dedupe_exempt").and_then(|v| v.as_bool()) == Some(true) {
        return None;
    }
    let kind = payload.get("kind").and_then(|v| v.as_str())?;
    let family = kind_family(kind)?;
    let prompt_id = if kind == "prompt" {
        Some(
            payload
                .pointer("/prompt/id")
                .and_then(Value::as_str)?
                .to_string(),
        )
    } else {
        None
    };
    let issue = if kind == "prompt" {
        0
    } else {
        payload
            .get("issue")
            .and_then(|i| i.get("number"))
            .and_then(|n| n.as_i64())
            .filter(|n| *n > 0)?
    };
    let repo = task_repo_identity(row);
    if !repo.contains('/') {
        return None;
    }
    let mut prs: Vec<i64> = Vec::new();
    if family == "pr_shepherd" {
        let mut push = |v: &Value| {
            let n = match v {
                Value::Number(n) => n.as_i64(),
                Value::String(s) => crate::disposition::pr_number_in(s),
                Value::Object(o) => o.get("number").and_then(|n| n.as_i64()).or_else(|| {
                    o.get("url")
                        .and_then(|u| u.as_str())
                        .and_then(crate::disposition::pr_number_in)
                }),
                _ => None,
            };
            if let Some(n) = n.filter(|n| *n > 0) {
                if !prs.contains(&n) {
                    prs.push(n);
                }
            }
        };
        if let Some(pr) = payload.get("pr") {
            push(pr);
        }
        if let Some(list) = payload.get("prs").and_then(|v| v.as_array()) {
            list.iter().for_each(&mut push);
        }
        prs.sort_unstable();
    }
    Some(WorkIdentity {
        repo,
        issue,
        family: family.to_string(),
        prompt_id,
        prs,
    })
}

/// The base form of a dedupe key (#20632): a dispatch filing
/// suffixes its key with `:dispatch:<token>` to file a distinct
/// row for the same work, so the base key and any dispatch-suffixed
/// variant of it name ONE (repo, issue, kind) work identity. Filing-
/// time suppression must compare keys in this base form, or a live
/// dispatch-suffixed task is invisible to a base-key filing (and a
/// base-key holder is invisible to a dispatch-suffixed filing).
pub fn dedupe_key_base(key: &str) -> &str {
    match key.find(":dispatch:") {
        Some(idx) => &key[..idx],
        None => key,
    }
}

/// The live task, in any queue, whose dedupe key is `base_key` or a
/// dispatch-suffixed variant of it (#20632), oldest first. The
/// holder's payload need not yield a work identity — a dispatch
/// row's packet shape is the dispatcher's, not the repo-task
/// family's — so this match is on the key alone. Quarantined
/// (invalid) rows never absorb a filing, mirroring holds_identity.
pub(crate) fn live_dedupe_key_holder(
    t: &TursoBackend,
    base_key: &str,
) -> Result<Option<Value>, TErr> {
    let rows = t.query_objs(
        &format!(
            "SELECT {TASK_COLS} FROM tasks \
             WHERE status IN ('queued', 'claimed', 'parked', 'handed_off', 'blocked') \
               AND (dedupe_key = ? \
                    OR substr(dedupe_key, 1, length(?) + 10) = ? || ':dispatch:') \
             ORDER BY id ASC"
        ),
        &[
            Arg::Text(base_key.to_string()),
            Arg::Text(base_key.to_string()),
            Arg::Text(base_key.to_string()),
        ],
        &TASK_JSON_COLS,
    )?;
    Ok(rows.into_iter().find(|row| {
        // Re-check the live/key conditions in Rust as well as in
        // SQL: the SQL is the production filter, but the row is
        // only a holder when it is genuinely live, unquarantined,
        // and its key really is the base key or a dispatch variant
        // of it.
        let status = row.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let key = row.get("dedupe_key").and_then(|v| v.as_str()).unwrap_or("");
        claim_guard_reason(row).is_none()
            && matches!(
                status,
                "queued" | "claimed" | "parked" | "handed_off" | "blocked"
            )
            && dedupe_key_base(key) == base_key
            && !key.is_empty()
    }))
}

/// The machine-readable collision a dedupe-key-variant hit reports
/// (#20632): same shape family as dedupe_match_detail, with its own
/// rule so a filer can tell a key-form match from an exact hit.
pub fn dedupe_key_variant_detail(row: &Value) -> Value {
    json!({
        "rule": "dedupe_key_dispatch_variant",
        "task_id": row.get("id").cloned().unwrap_or(Value::Null),
        "status": row.get("status").cloned().unwrap_or(Value::Null),
        "queue": row.get("queue").cloned().unwrap_or(Value::Null),
        "dedupe_key": row.get("dedupe_key").cloned().unwrap_or(Value::Null),
        "hint": "a live task already holds this work under a dispatch-suffixed \
                 dedupe key (the base key and its :dispatch: variants are one \
                 work identity, #20632); attach follow-ups to the existing \
                 task instead of filing a duplicate",
    })
}

/// The packet's `dedupe_override` reason, when it names one.
pub fn dedupe_override(packet: &Value) -> Option<String> {
    let payload = packet.get("payload").unwrap_or(packet);
    payload
        .get("dedupe_override")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string)
}

/// Whether a row in one of `statuses` holds `identity` and may
/// absorb a new filing: same identity, and not a quarantined
/// (invalid) row.
fn holds_identity_in(row: &Value, identity: &WorkIdentity, statuses: &[&str]) -> bool {
    let status = row.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if !statuses.contains(&status) {
        return false;
    }
    if work_identity(row).as_ref() != Some(identity) {
        return false;
    }
    claim_guard_reason(row).is_none()
}

/// Whether a live row holds `identity` and may absorb a new filing:
/// same identity, and not a quarantined (invalid) row.
pub fn holds_identity(row: &Value, identity: &WorkIdentity) -> bool {
    holds_identity_in(row, identity, &LIVE_STATUSES)
}

/// Whether a completed row holds `identity` (#13091).
fn holds_completed_identity(row: &Value, identity: &WorkIdentity) -> bool {
    holds_identity_in(row, identity, &["done"])
}

/// The live task already holding `identity`, oldest first, in any
/// queue.
pub(crate) fn live_identity_holder(
    t: &TursoBackend,
    identity: &WorkIdentity,
    kind: &str,
) -> Result<Option<Value>, TErr> {
    let rows = if kind == "prompt" {
        // #22062: constrain prompt candidates by submission ID in SQL
        // BEFORE materialization — the unfiltered form loaded every
        // live prompt row's payload/progress/result to find one
        // identity. The Rust re-check (holds_identity: canonical repo
        // identity + quarantine) still runs on the bounded result.
        // No LIMIT: an unrelated or invalid candidate must never hide
        // the actual holder.
        t.query_objs(
            &format!(
                "SELECT {TASK_COLS} FROM tasks \
                 WHERE status IN ('queued', 'claimed', 'parked', 'handed_off', 'blocked') \
                   AND json_extract(payload, '$.kind') = ? \
                   AND json_extract(payload, '$.prompt.id') = ? \
                 ORDER BY id ASC"
            ),
            &[
                Arg::Text(kind.to_string()),
                Arg::Text(identity.prompt_id.clone().unwrap_or_default()),
            ],
            &TASK_JSON_COLS,
        )?
    } else {
        t.query_objs(
            &format!(
                "SELECT {TASK_COLS} FROM tasks \
                 WHERE status IN ('queued', 'claimed', 'parked', 'handed_off', 'blocked') \
                   AND json_extract(payload, '$.kind') = ? \
                   AND CAST(json_extract(payload, '$.issue.number') AS INTEGER) = ? \
                 ORDER BY id ASC"
            ),
            &[Arg::Text(kind.to_string()), Arg::Int(identity.issue)],
            &TASK_JSON_COLS,
        )?
    };
    Ok(rows.into_iter().find(|row| holds_identity(row, identity)))
}

/// The completed task already holding `identity`, oldest first, in
/// any queue (#13091): the same match as live_identity_holder over
/// done rows. Only completion absorbs — failed and cancelled rows
/// are re-queueable by design (#10627).
pub(crate) fn done_identity_holder(
    t: &TursoBackend,
    identity: &WorkIdentity,
    kind: &str,
) -> Result<Option<Value>, TErr> {
    let rows = if kind == "prompt" {
        // #22062: same SQL-side prompt-ID constraint as the live
        // lookup above; completed prompt history grows unboundedly,
        // so this was the quadratic half of the defect.
        t.query_objs(
            &format!(
                "SELECT {TASK_COLS} FROM tasks \
                 WHERE status = 'done' \
                   AND json_extract(payload, '$.kind') = ? \
                   AND json_extract(payload, '$.prompt.id') = ? \
                 ORDER BY id ASC"
            ),
            &[
                Arg::Text(kind.to_string()),
                Arg::Text(identity.prompt_id.clone().unwrap_or_default()),
            ],
            &TASK_JSON_COLS,
        )?
    } else {
        t.query_objs(
            &format!(
                "SELECT {TASK_COLS} FROM tasks \
                 WHERE status = 'done' \
                   AND json_extract(payload, '$.kind') = ? \
                   AND CAST(json_extract(payload, '$.issue.number') AS INTEGER) = ? \
                 ORDER BY id ASC"
            ),
            &[Arg::Text(kind.to_string()), Arg::Int(identity.issue)],
            &TASK_JSON_COLS,
        )?
    };
    Ok(rows
        .into_iter()
        .find(|row| holds_completed_identity(row, identity)))
}

/// The machine-readable report when an enqueue's dedupe key already
/// names the returned row (#10627, fleet-monitor ask 2026-11-25): the
/// filing was absorbed and nothing was created, and the reply must
/// say so in a field of its own — a bare row reads as a successful
/// filing, and a completed row returned this way left `queue/queued`
/// issues holding no live task and no signal (the monitor sampled
/// tasks 18037, 22316, 22051, 23610 returned for fresh filings).
/// `terminal` separates the completed predecessor (the caller
/// suffixes the key and re-files in the same pass) from a live hit
/// (the caller attaches follow-ups to the holder).
pub fn dedupe_match_detail(row: &Value, terminal: bool) -> Value {
    let (rule, hint) = if terminal {
        (
            "dedupe_key_terminal",
            "the dedupe key already belongs to a completed task; no new task was \
             filed — suffix the dedupe key to file this work again, or file with \
             payload.dedupe_override=\"<reason>\" for a deliberate parallel",
        )
    } else {
        (
            "dedupe_key_live",
            "the dedupe key already has a live task; no new task was filed — \
             attach follow-ups to the existing task, or file with \
             payload.dedupe_override=\"<reason>\" for a deliberate parallel",
        )
    };
    json!({
        "rule": rule,
        "task_id": row.get("id").cloned().unwrap_or(Value::Null),
        "status": row.get("status").cloned().unwrap_or(Value::Null),
        "queue": row.get("queue").cloned().unwrap_or(Value::Null),
        "dedupe_key": row.get("dedupe_key").cloned().unwrap_or(Value::Null),
        "hint": hint,
    })
}

/// The machine-readable collision a deduped enqueue reports.
pub fn collision_detail(holder: &Value, identity: &WorkIdentity) -> Value {
    json!({
        "rule": "open_work_identity",
        "identity": identity.key(),
        "task_id": holder.get("id").cloned().unwrap_or(Value::Null),
        "status": holder.get("status").cloned().unwrap_or(Value::Null),
        "queue": holder.get("queue").cloned().unwrap_or(Value::Null),
        "dedupe_key": holder.get("dedupe_key").cloned().unwrap_or(Value::Null),
        "hint": "this work already has a live task; attach follow-ups to it, \
                 or file with payload.dedupe_override=\"<reason>\" for a deliberate parallel",
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn task(status: &str, payload: Value) -> Value {
        json!({"id": 3, "queue": "repo-health-code-pilot", "status": status, "payload": payload})
    }

    fn fix(n: i64) -> Value {
        json!({"kind": "small_fix", "repo": "developing-today/code", "issue": {"number": n}})
    }

    #[test]
    fn identity_is_repo_issue_and_family() {
        let id = work_identity(&task("queued", fix(5))).unwrap();
        assert_eq!(id.key(), "developing-today/code#5:fix");
        // A payload with no repo resolves through the queue name; a
        // queue that names no owner/repo gives no identity (fail open).
        let bare = json!({"kind": "triage", "issue": {"number": 5}});
        assert!(work_identity(&task("queued", bare)).is_none());
    }

    #[test]
    fn prompt_identity_uses_submission_id_not_source_issue() {
        let prompt = |id: &str| {
            json!({
                "kind": "prompt", "repo": "developing-today/code",
                "issue": {"number": 10032}, "prompt": {"id": id}
            })
        };
        let first = work_identity(&task(
            "queued",
            prompt("prompt:00000000-0000-4000-8000-000000000001"),
        ))
        .unwrap();
        let repeated = work_identity(&task(
            "queued",
            prompt("prompt:00000000-0000-4000-8000-000000000001"),
        ))
        .unwrap();
        let distinct = work_identity(&task(
            "queued",
            prompt("prompt:00000000-0000-4000-8000-000000000002"),
        ))
        .unwrap();
        assert_eq!(
            first.key(),
            "developing-today/code#prompt:00000000-0000-4000-8000-000000000001"
        );
        assert_eq!(first, repeated, "same submission ID must dedupe");
        assert_ne!(
            first, distinct,
            "different submission IDs remain distinct on the same issue"
        );
    }

    #[test]
    fn recurring_kinds_exempt_and_issueless_take_no_part() {
        for kind in ["ci_investigation", "second_pass", "feature_slice"] {
            let p = json!({"kind": kind, "repo": "developing-today/code", "issue": {"number": 5}});
            assert!(work_identity(&task("queued", p)).is_none(), "{kind}");
        }
        let mut p = fix(5);
        p["dedupe_exempt"] = json!(true);
        assert!(work_identity(&task("queued", p)).is_none());
        let p = json!({"kind": "small_fix", "repo": "developing-today/code"});
        assert!(work_identity(&task("queued", p)).is_none());
    }

    #[test]
    fn shepherds_differ_per_pr_set() {
        let a = json!({"kind": "pr_shepherd", "repo": "developing-today/code",
                       "issue": {"number": 7297}, "pr": {"number": 12}});
        let b = json!({"kind": "pr_shepherd", "repo": "developing-today/code",
                       "issue": {"number": 7297}, "prs": ["https://github.com/developing-today/code/pull/12"]});
        let c = json!({"kind": "pr_shepherd", "repo": "developing-today/code",
                       "issue": {"number": 7297}, "pr": {"number": 13}});
        let ia = work_identity(&task("queued", a)).unwrap();
        assert_eq!(ia.key(), "developing-today/code#7297:pr_shepherd:pr12");
        assert_eq!(Some(ia.clone()), work_identity(&task("queued", b)));
        assert_ne!(Some(ia), work_identity(&task("queued", c)));
    }

    #[test]
    fn only_live_valid_rows_hold_an_identity() {
        let id = work_identity(&task("queued", fix(5))).unwrap();
        // A full, valid packet on a live row holds it.
        let valid = json!({
            "id": 9, "queue": "repo-health-code-pilot", "status": "parked",
            "title": "t", "priority": 30,
            "dedupe_key": "repo-health:v1:fix:developing-today/code:issue:5",
            "payload": {
                "schema": "repo-task/v1", "kind": "small_fix", "repo": "developing-today/code",
                "problem": "p", "priority_reason": "r", "evidence": ["e"], "acceptance": ["a"],
                "tests": ["t"], "context_refs": [], "scope": {"include": ["x"], "exclude": ["y"]},
                "risk": {"level": "low", "flags": []}, "timebox_minutes": 45,
                "issue": {"number": 5},
                "dedupe": {"checked_at": "2026-11-14T00:00:00Z", "basis": "test"}
            }
        });
        assert!(
            holds_identity(&valid, &id),
            "{:?}",
            claim_guard_reason(&valid)
        );
        for status in ["done", "failed", "cancelled"] {
            let mut r = valid.clone();
            r["status"] = json!(status);
            assert!(!holds_identity(&r, &id), "{status}");
        }
        // A quarantined (invalid) blocked row never absorbs a filing.
        let quarantined = task("blocked", fix(5));
        assert!(!holds_identity(&quarantined, &id));
        // Another issue or family does not collide.
        let mut other = valid.clone();
        other["payload"]["issue"]["number"] = json!(6);
        assert!(!holds_identity(&other, &id));
        let mut triage = valid.clone();
        triage["payload"]["kind"] = json!("triage");
        assert!(!holds_identity(&triage, &id));
    }

    #[test]
    fn dedupe_key_base_strips_only_the_dispatch_suffix_20632() {
        assert_eq!(
            dedupe_key_base("repo-health:v1:fix:developing-today/code:issue:13879"),
            "repo-health:v1:fix:developing-today/code:issue:13879"
        );
        assert_eq!(
            dedupe_key_base(
                "repo-health:v1:fix:developing-today/code:issue:13879:dispatch:13879c01"
            ),
            "repo-health:v1:fix:developing-today/code:issue:13879"
        );
        // A key that merely contains the word is untouched unless the
        // colon-delimited segment is present.
        assert_eq!(dedupe_key_base("k:dispatchx:1"), "k:dispatchx:1");
        assert_eq!(dedupe_key_base(""), "");
    }

    #[test]
    fn override_needs_a_reason() {
        assert_eq!(
            dedupe_override(&json!({"payload": {"dedupe_override": " parallel spike "}})),
            Some("parallel spike".to_string())
        );
        assert_eq!(
            dedupe_override(&json!({"payload": {"dedupe_override": ""}})),
            None
        );
        assert_eq!(
            dedupe_override(&json!({"payload": {"dedupe_override": true}})),
            None
        );
        assert_eq!(dedupe_override(&json!({"payload": {}})), None);
    }

    #[test]
    fn collision_is_machine_readable() {
        let id = work_identity(&task("queued", fix(5))).unwrap();
        let holder = json!({"id": 41, "status": "claimed", "queue": "q", "dedupe_key": "k"});
        let c = collision_detail(&holder, &id);
        assert_eq!(c["task_id"], 41);
        assert_eq!(c["status"], "claimed");
        assert_eq!(c["identity"], "developing-today/code#5:fix");
        assert_eq!(c["rule"], "open_work_identity");
    }

    #[test]
    fn dedupe_match_is_machine_readable() {
        let done = json!({"id": 7, "status": "done", "queue": "q", "dedupe_key": "k"});
        let m = dedupe_match_detail(&done, true);
        assert_eq!(m["rule"], "dedupe_key_terminal");
        assert_eq!(m["task_id"], 7);
        assert_eq!(m["status"], "done");
        assert_eq!(m["dedupe_key"], "k");
        let live = json!({"id": 8, "status": "claimed", "queue": "q", "dedupe_key": "k"});
        let m = dedupe_match_detail(&live, false);
        assert_eq!(m["rule"], "dedupe_key_live");
        assert_eq!(m["task_id"], 8);
        assert_eq!(m["status"], "claimed");
    }

    #[test]
    fn triage_refiling_is_never_absorbed_by_done_rows_16349() {
        // #16349 oracle: a triage re-file is a reassessment, never
        // re-served work, so NEITHER completed-work absorption in
        // verb_enqueue consults anything before reviving it — no
        // follow-on status check, no holder lookup. The same-key
        // terminal hit and the done work-identity holder both skip
        // kind triage unconditionally; every other kind keeps the
        // #13091 absorption (both terminal reports remain in the
        // enqueue body).
        let src = include_str!("claim.rs");
        let start = src.find("fn verb_enqueue(").unwrap();
        let body = &src[start..];
        assert!(
            !body.contains("triage_recovery_filing("),
            "triage revive is unconditional; the follow-on check is gone"
        );
        // Completed non-triage work still absorbs: both terminal
        // reports remain in the enqueue body, each behind its own
        // triage gate.
        let key_branch = body.find("dedupe_match_detail(row, true)").unwrap();
        let ident_branch = body.find("done_work_identity").unwrap();
        assert_eq!(body.matches("kind != \"triage\"").count(), 2);
        assert!(body[..key_branch].rfind("kind != \"triage\"").is_some());
        assert!(body[..ident_branch].rfind("kind != \"triage\"").is_some());
    }

    #[test]
    fn prompt_holder_lookups_constrain_candidates_by_prompt_id_in_sql_22062() {
        // #22062 oracle: BOTH prompt holder lookups (live + done)
        // filter candidates by payload.prompt.id in SQL, so enqueue
        // never materializes unrelated prompt history to find one
        // identity. The Rust-side holds_identity re-check stays.
        let src = include_str!("work_identity.rs");
        // Assemble the needle so the source-text oracle cannot count itself.
        let predicate = ["json_extract(payload, '$.prompt.id')", " = ?"].join("");
        assert_eq!(
            src.matches(&predicate).count(),
            2,
            "live and done prompt lookups must both constrain by prompt.id in SQL"
        );
    }

    #[test]
    fn enqueue_checks_identity_after_the_dedupe_key_and_before_insert() {
        let src = include_str!("claim.rs");
        let start = src.find("fn verb_enqueue(").unwrap();
        let body = &src[start..];
        let key = body.find("dedupe_partition(&existing)").unwrap();
        let ident = body.find("live_identity_holder(").unwrap();
        let insert = body.find("INSERT INTO tasks").unwrap();
        assert!(key < ident && ident < insert);
    }
}
