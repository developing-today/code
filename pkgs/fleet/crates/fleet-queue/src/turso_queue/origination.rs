//! turso_queue::origination — the OpenClaw origination-mapping
//! record (#16909, #2072 req 5, piece R2a).
//!
//! When an OpenClaw context starts an OpenCode session, nothing
//! persistent tied the originating context to the session, so the
//! slice-1/4 attribution consumers could not tie that session's
//! usage back to its origin. This module is the record side: one
//! durable row per (openclaw_context_id, opencode_session_id) pair
//! in the queue DB's `origination_mappings` table, written through
//! the broker seam below at session-creation time.
//!
//! - `/origination-record`: record one mapping. Recording the
//!   same (context, session) pair twice is idempotent — the first
//!   write wins, the stored row is returned with `created: false`,
//!   and there is never a duplicate row or an error.
//! - `/origination-list`: the mappings for one OpenCode session
//!   (`opencode_session_id`) or one OpenClaw context
//!   (`openclaw_context_id`), oldest first, each with its
//!   projection into the existing `OperationMapping` shape.
//!
//! The projection is the reader contract (design spec on #16909,
//! comment 7259918258; routed by lane 0640-DX, comment
//! 7263235302): operation_id carries the originating context
//! identity (the OpenClaw context id), session_id the OpenCode
//! session id, outbox_id is None (no outbox entry carries a
//! session creation), and remote_ids carries the OpenClaw context
//! id — so the external-attribution classifier consumes these
//! records with no new shape and no reader change.
//!
//! Out of scope (sequenced follow-ons named on #16909): wiring
//! the live OpenClaw-side creators (home/openclaw acpx wrappers,
//! conductor dispatch) to call this seam (piece R2b), and the
//! ChatGPT/Codex weekly-export ID pull (R3).

use super::*;
use crate::work::activity::OperationMapping;

const ORIGINATION_COLS: &str =
    "openclaw_context_id, opencode_session_id, started_at, worker";

/// One required, non-empty request field, trimmed. Mirrors the
/// notes module's author contract: a blank identity is a typed
/// rejection, never a silently stored empty string.
fn required_field(req: &Value, key: &str, verb: &str) -> Result<String, String> {
    req_str(req, key)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{verb}: {key} is required and must not be empty"))
}

fn get_origination(
    t: &TursoBackend,
    openclaw_context_id: &str,
    opencode_session_id: &str,
) -> Result<Option<Value>, TErr> {
    Ok(t.query_objs(
        &format!(
            "SELECT {ORIGINATION_COLS} FROM origination_mappings \
             WHERE openclaw_context_id = ? AND opencode_session_id = ?"
        ),
        &[
            Arg::Text(openclaw_context_id.to_string()),
            Arg::Text(opencode_session_id.to_string()),
        ],
        &[],
    )?
    .into_iter()
    .next())
}

/// Project one stored origination row into the existing
/// `OperationMapping` shape — the classifier's contract, per the
/// module docs. A row with a blank identity cannot project:
/// `OperationMapping::new` rejects it, and that rejection is the
/// error surface here too.
pub(crate) fn origination_to_operation_mapping(
    row: &Value,
) -> Result<OperationMapping, String> {
    let context_id = row
        .get("openclaw_context_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let session_id = row
        .get("opencode_session_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    OperationMapping::new(
        context_id,
        session_id,
        None,
        vec![context_id.to_string()],
    )
    .map_err(|e| format!("origination mapping does not project: {e}"))
}

/// The `/origination-list` row shape: the stored record plus its
/// OperationMapping projection, so a reader never re-derives it.
fn row_with_projection(row: Value) -> Value {
    match origination_to_operation_mapping(&row) {
        Ok(m) => json!({
            "row": row,
            "operation_mapping": {
                "operation_id": m.operation_id,
                "session_id": m.session_id,
                "outbox_id": m.outbox_id,
                "remote_ids": m.remote_ids,
            },
        }),
        Err(e) => json!({"row": row, "operation_mapping": null, "projection_error": e}),
    }
}

/// Record one origination mapping. Returns the stored row and
/// whether this call created it: the PRIMARY KEY admits one row
/// per (context, session) pair, the insert is OR IGNORE, and the
/// readback is the record of truth — a duplicate call (or a
/// racing creator) returns the first write's row unchanged.
pub(crate) fn record_origination_mapping(
    t: &TursoBackend,
    openclaw_context_id: &str,
    opencode_session_id: &str,
    worker: &str,
    started_at: &str,
) -> Result<(Value, bool), TErr> {
    if let Some(row) = get_origination(t, openclaw_context_id, opencode_session_id)? {
        return Ok((row, false));
    }
    t.exec(
        "INSERT OR IGNORE INTO origination_mappings \
         (openclaw_context_id, opencode_session_id, started_at, worker) \
         VALUES (?, ?, ?, ?)",
        &[
            Arg::Text(openclaw_context_id.to_string()),
            Arg::Text(opencode_session_id.to_string()),
            Arg::Text(started_at.to_string()),
            Arg::Text(worker.to_string()),
        ],
    )?;
    let row = get_origination(t, openclaw_context_id, opencode_session_id)?.ok_or_else(|| {
        format!(
            "origination-record: mapping ({openclaw_context_id}, {opencode_session_id}) \
             is not readable after its write"
        )
    })?;
    // The row we read back is the first write's row. It is ours
    // only if every field matches what we tried to write; a
    // racing creator's row differs in started_at or worker.
    let created = row.get("started_at").and_then(Value::as_str) == Some(started_at)
        && row.get("worker").and_then(Value::as_str) == Some(worker);
    Ok((row, created))
}

/// `/origination-record`: record that one OpenClaw context
/// started one OpenCode session. Callable at session-creation
/// time by an OpenClaw-side creator (the creator wiring itself
/// is piece R2b, out of scope here). `started_at` is optional;
/// the broker's clock stamps it when the request names none.
pub(crate) fn verb_origination_record(t: &TursoBackend, req: &Value) -> Value {
    let context_id = match required_field(req, "openclaw_context_id", "origination-record") {
        Ok(v) => v,
        Err(e) => return fail(2, e),
    };
    let session_id = match required_field(req, "opencode_session_id", "origination-record") {
        Ok(v) => v,
        Err(e) => return fail(2, e),
    };
    let worker = match required_field(req, "worker", "origination-record") {
        Ok(v) => v,
        Err(e) => return fail(2, e),
    };
    let started_at = req_str(req, "started_at")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(now_iso);
    match record_origination_mapping(t, &context_id, &session_id, &worker, &started_at) {
        Ok((row, created)) => {
            let mut out = row_with_projection(row);
            if let Some(m) = out.as_object_mut() {
                m.insert("created".to_string(), json!(created));
            }
            ok(out)
        }
        Err(e) => terr(e),
    }
}

/// `/origination-list`: the mappings for one OpenCode session
/// (`opencode_session_id`) or one OpenClaw context
/// (`openclaw_context_id`) — exactly one of the two is required.
/// Oldest first (started_at, then insertion order). Each entry
/// carries its OperationMapping projection; `count` is the
/// number of mappings returned.
pub(crate) fn verb_origination_list(t: &TursoBackend, req: &Value) -> Value {
    let by_session = req_str(req, "opencode_session_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let by_context = req_str(req, "openclaw_context_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (column, value) = match (by_session, by_context) {
        (Some(s), None) => ("opencode_session_id", s.to_string()),
        (None, Some(c)) => ("openclaw_context_id", c.to_string()),
        _ => {
            return fail(
                2,
                "origination-list: exactly one of opencode_session_id or \
                 openclaw_context_id is required",
            )
        }
    };
    let work = t.query_objs(
        &format!(
            "SELECT {ORIGINATION_COLS} FROM origination_mappings \
             WHERE {column} = ? ORDER BY started_at, rowid"
        ),
        &[Arg::Text(value)],
        &[],
    );
    match work {
        Ok(rows) => {
            let entries: Vec<Value> = rows.into_iter().map(row_with_projection).collect();
            ok(json!({"rows": entries, "count": entries.len()}))
        }
        Err(e) => terr(e),
    }
}
