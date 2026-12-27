//! Broker lease-recovery health aggregation (#1233), separate from terminal failures.

use super::*;

/// Durable broker recoveries only, not monitor repairs. Windows are (floor, ceiling].
/// Keep the SQL shared with fixed-clock SQLite tests; repeated events count separately.
pub(crate) fn health_lease_recovery_query(now: i64, queue: Option<&str>) -> (String, Vec<Arg>) {
    let mut sql = "SELECT t.queue AS queue, \
        SUM(CASE WHEN e.created_at > ? THEN 1 ELSE 0 END) AS lease_recovered_24h, \
        SUM(CASE WHEN e.created_at > ? THEN 1 ELSE 0 END) AS lease_recovered_7d, \
        SUM(CASE WHEN e.created_at <= ? THEN 1 ELSE 0 END) AS lease_recovered_previous_7d \
        FROM events e JOIN tasks t ON t.id = e.task_id \
        WHERE e.kind = 'lease_expired' AND e.created_at > ? AND e.created_at <= ?"
        .to_string();
    let mut args = vec![
        Arg::Text(iso(now - 86_400)),
        Arg::Text(iso(now - 7 * 86_400)),
        Arg::Text(iso(now - 7 * 86_400)),
        Arg::Text(iso(now - 14 * 86_400)),
        Arg::Text(iso(now)),
    ];
    if let Some(q) = queue {
        sql += " AND t.queue = ?";
        args.push(Arg::Text(q.to_string()));
    }
    sql += " GROUP BY t.queue";
    (sql, args)
}

pub(crate) fn apply_lease_recoveries(by_queue: &mut Map<String, Value>, rows: &[Value]) {
    for row in rows {
        let queue = row.get("queue").and_then(Value::as_str).unwrap_or("");
        if let Some(entry) = by_queue.get_mut(queue).and_then(Value::as_object_mut) {
            for key in [
                "lease_recovered_24h",
                "lease_recovered_7d",
                "lease_recovered_previous_7d",
            ] {
                entry.insert(key.to_string(), row.get(key).cloned().unwrap_or(json!(0)));
            }
        }
    }
}
