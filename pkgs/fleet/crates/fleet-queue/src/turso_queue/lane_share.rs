//! Broker read surface for daily lane-share measurement (#1657).
//!
//! Keep the terminal task set authoritative: start from `tasks`, then
//! LEFT JOIN the lane ledger so missing assignment records remain visible
//! to the tally as explicit `unrecorded` exclusions.

use super::core::{Arg, TErr, TursoBackend, fail, ok};
use serde_json::{Value, json};

fn valid_day(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes.iter().enumerate().all(|(i, byte)| {
            matches!(i, 4 | 7) && *byte == b'-' || !matches!(i, 4 | 7) && byte.is_ascii_digit()
        })
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days_in_month).contains(&day)
}

/// Read the lane-share source rows for an inclusive UTC date range.
/// `rows` is the authoritative terminal-task set, retaining tasks without
/// a lane-ledger record. `assignments` contains ledger rows whose assignment
/// or execution timestamp falls in range, including work that has not yet
/// reached a terminal state. Keeping these arrays distinct lets the report
/// count assignments without allowing an in-progress task into the terminal
/// execution denominator.
pub(crate) fn verb_lane_share_rows(t: &TursoBackend, req: &Value) -> Value {
    let from = req.get("from").and_then(Value::as_str).unwrap_or("");
    let through = req.get("through").and_then(Value::as_str).unwrap_or("");
    if !valid_day(from) || !valid_day(through) || from > through {
        return fail(
            2,
            "lane-share-rows: from and through must be ordered YYYY-MM-DD dates",
        );
    }

    let sql = "SELECT t.id AS task_id, t.queue, t.status, \
        COALESCE(NULLIF(t.completed_at, ''), NULLIF(t.resolved_at, ''), t.updated_at) AS completed_at, \
        substr(COALESCE(NULLIF(t.completed_at, ''), NULLIF(t.resolved_at, ''), t.updated_at), 1, 10) AS completed_on, \
        CASE WHEN t.status = 'done' THEN l.executed_lane ELSE NULL END AS executed_lane, \
        CASE WHEN t.status IN ('cancelled', 'failed') THEN 'terminal-' || t.status \
             WHEN l.task_id IS NULL THEN 'unrecorded' \
             WHEN l.exclusion_reason IS NOT NULL THEN l.exclusion_reason \
             WHEN l.executed_lane IS NULL THEN 'unrecorded' \
             WHEN l.executed_lane NOT IN ('opencode', 'direct') THEN 'unknown-lane:' || l.executed_lane \
             ELSE NULL END AS exclusion_reason, \
        l.fallback_reason \
        FROM tasks AS t LEFT JOIN repo_task_lane_ledger AS l ON l.task_id = t.id \
        WHERE t.status IN ('done', 'cancelled', 'failed') \
          AND substr(COALESCE(NULLIF(t.completed_at, ''), NULLIF(t.resolved_at, ''), t.updated_at), 1, 10) >= ? \
          AND substr(COALESCE(NULLIF(t.completed_at, ''), NULLIF(t.resolved_at, ''), t.updated_at), 1, 10) <= ? \
        ORDER BY completed_on, t.queue, t.id";
    let rows = match t.query_objs(
        sql,
        &[Arg::Text(from.into()), Arg::Text(through.into())],
        &[],
    ) {
        Ok(rows) => rows,
        Err(error) => return queue_error(error),
    };

    let assignment_sql = "SELECT l.task_id, l.queue, l.assigned_lane, l.assigned_at, \
        l.executed_lane, l.executed_at, l.exclusion_reason, l.fallback_reason \
        FROM repo_task_lane_ledger AS l \
        WHERE (substr(COALESCE(l.assigned_at, ''), 1, 10) >= ? \
               AND substr(COALESCE(l.assigned_at, ''), 1, 10) <= ?) \
           OR (substr(COALESCE(l.executed_at, ''), 1, 10) >= ? \
               AND substr(COALESCE(l.executed_at, ''), 1, 10) <= ?) \
        ORDER BY COALESCE(l.assigned_at, l.executed_at), l.queue, l.task_id";
    let assignments = match t.query_objs(
        assignment_sql,
        &[
            Arg::Text(from.into()),
            Arg::Text(through.into()),
            Arg::Text(from.into()),
            Arg::Text(through.into()),
        ],
        &[],
    ) {
        Ok(rows) => rows,
        Err(error) => return queue_error(error),
    };

    ok(json!({
        "rows": rows,
        "assignments": assignments,
        "from": from,
        "through": through,
    }))
}

fn queue_error(error: TErr) -> Value {
    super::core::terr(error)
}

#[cfg(test)]
mod tests {
    use super::valid_day;

    #[test]
    fn lane_share_date_range_uses_calendar_dates() {
        // Oracle: Gregorian calendar validity, including leap-year boundaries.
        assert!(valid_day("2024-02-29"));
        assert!(valid_day("2000-02-29"));
        assert!(!valid_day("1900-02-29"));
        assert!(!valid_day("2026-02-29"));
        assert!(!valid_day("2026-13-01"));
        assert!(!valid_day("2026-11-1"));
    }
}
