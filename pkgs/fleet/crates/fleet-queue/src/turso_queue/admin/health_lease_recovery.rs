//! Broker lease-recovery health aggregation (#1233), separate from terminal failures.

use std::collections::HashSet;

use super::*;

/// Validated non-negative lease-recovery counts for a single queue across the
/// `(now - 24h, now]`, `(now - 7d, now]`, and `(now - 14d, now - 7d]` windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LeaseRecoveryCounts {
    /// Recoveries in the trailing 24-hour window.
    pub(crate) recovered_24h: u64,
    /// Recoveries in the trailing 7-day window.
    pub(crate) recovered_7d: u64,
    /// Recoveries in the preceding 7-day window (`(now - 14d, now - 7d]`).
    pub(crate) recovered_previous_7d: u64,
}

/// Durable broker recoveries only, not monitor repairs. Windows are (floor, ceiling].
/// Keep the SQL shared with fixed-clock SQLite tests; repeated events count separately.
/// Saturating subtraction prevents clock-skew underflow from inverting window bounds.
pub(crate) fn health_lease_recovery_query(now: i64, queue: Option<&str>) -> (String, Vec<Arg>) {
    let floor_24h = now.saturating_sub(86_400);
    let floor_7d = now.saturating_sub(7 * 86_400);
    let floor_14d = now.saturating_sub(14 * 86_400);
    let mut sql = "SELECT t.queue AS queue, \
        SUM(CASE WHEN e.created_at > ? THEN 1 ELSE 0 END) AS lease_recovered_24h, \
        SUM(CASE WHEN e.created_at > ? THEN 1 ELSE 0 END) AS lease_recovered_7d, \
        SUM(CASE WHEN e.created_at <= ? THEN 1 ELSE 0 END) AS lease_recovered_previous_7d \
        FROM events e JOIN tasks t ON t.id = e.task_id \
        WHERE e.kind = 'lease_expired' AND e.created_at > ? AND e.created_at <= ?"
        .to_string();
    let mut args = vec![
        Arg::Text(iso(floor_24h)),
        Arg::Text(iso(floor_7d)),
        Arg::Text(iso(floor_7d)),
        Arg::Text(iso(floor_14d)),
        Arg::Text(iso(now)),
    ];
    if let Some(q) = queue {
        sql += " AND t.queue = ?";
        args.push(Arg::Text(q.to_string()));
    }
    sql += " GROUP BY t.queue";
    (sql, args)
}

/// Validate a single lease-recovery aggregation row from storage or replay.
/// Rejects missing/empty queue names, non-integer or negative counts, and
/// inconsistent window totals where `lease_recovered_24h > lease_recovered_7d`.
pub(crate) fn validate_lease_recovery_row(
    row: &Value,
) -> Result<(&str, LeaseRecoveryCounts), &'static str> {
    let queue = row
        .get("queue")
        .and_then(Value::as_str)
        .filter(|q| !q.is_empty())
        .ok_or("lease recovery row missing non-empty queue")?;
    let parse_count = |key: &str| -> Result<u64, &'static str> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(0),
            Some(v) => v
                .as_u64()
                .ok_or("lease recovery metric must be a non-negative integer"),
        }
    };
    let recovered_24h = parse_count("lease_recovered_24h")?;
    let recovered_7d = parse_count("lease_recovered_7d")?;
    let recovered_previous_7d = parse_count("lease_recovered_previous_7d")?;
    if recovered_24h > recovered_7d {
        return Err("lease_recovered_24h exceeds lease_recovered_7d");
    }
    Ok((
        queue,
        LeaseRecoveryCounts {
            recovered_24h,
            recovered_7d,
            recovered_previous_7d,
        },
    ))
}

pub(crate) fn apply_lease_recoveries(by_queue: &mut Map<String, Value>, rows: &[Value]) {
    let mut seen_queues: HashSet<&str> = HashSet::new();
    for row in rows {
        let Some(queue) = row.get("queue").and_then(Value::as_str) else {
            continue;
        };
        if queue.is_empty() || !seen_queues.insert(queue) {
            continue;
        }
        if let Some(entry) = by_queue.get_mut(queue).and_then(Value::as_object_mut) {
            let count_24h = row
                .get("lease_recovered_24h")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let count_7d = row
                .get("lease_recovered_7d")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .max(count_24h);
            let count_prev_7d = row
                .get("lease_recovered_previous_7d")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            entry.insert("lease_recovered_24h".to_string(), json!(count_24h));
            entry.insert("lease_recovered_7d".to_string(), json!(count_7d));
            entry.insert(
                "lease_recovered_previous_7d".to_string(),
                json!(count_prev_7d),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_saturates_under_extreme_negative_clock_skew() {
        let (sql, args) = health_lease_recovery_query(i64::MIN, Some("default"));
        assert!(sql.contains("AND t.queue = ?"));
        assert_eq!(args.len(), 6);
        let (_, args_all) = health_lease_recovery_query(1_700_000_000, None);
        assert_eq!(args_all.len(), 5);
    }

    #[test]
    fn validate_row_rejects_negative_type_tamper_and_window_inversion() {
        assert!(
            validate_lease_recovery_row(&json!({
                "queue": "",
                "lease_recovered_24h": 1,
                "lease_recovered_7d": 1,
                "lease_recovered_previous_7d": 0
            }))
            .is_err()
        );

        assert!(
            validate_lease_recovery_row(&json!({
                "queue": "default",
                "lease_recovered_24h": -1,
                "lease_recovered_7d": 2,
                "lease_recovered_previous_7d": 0
            }))
            .is_err()
        );

        assert!(
            validate_lease_recovery_row(&json!({
                "queue": "default",
                "lease_recovered_24h": "3",
                "lease_recovered_7d": 3,
                "lease_recovered_previous_7d": 0
            }))
            .is_err()
        );

        assert!(
            validate_lease_recovery_row(&json!({
                "queue": "default",
                "lease_recovered_24h": 5,
                "lease_recovered_7d": 2,
                "lease_recovered_previous_7d": 0
            }))
            .is_err()
        );

        let row = json!({
            "queue": "default",
            "lease_recovered_24h": 2,
            "lease_recovered_7d": 5,
            "lease_recovered_previous_7d": null
        });
        let (q, counts) = validate_lease_recovery_row(&row)
            .expect("valid row with null previous window should normalize to 0");
        assert_eq!(q, "default");
        assert_eq!(
            counts,
            LeaseRecoveryCounts {
                recovered_24h: 2,
                recovered_7d: 5,
                recovered_previous_7d: 0,
            }
        );
    }

    #[test]
    fn apply_lease_recoveries_sanitizes_tampered_values_and_blocks_duplicate_overwrite() {
        let mut by_queue = Map::new();
        by_queue.insert("default".to_string(), json!({}));
        by_queue.insert("".to_string(), json!({}));

        let rows = vec![
            json!({
                "queue": "",
                "lease_recovered_24h": 9,
                "lease_recovered_7d": 9,
                "lease_recovered_previous_7d": 9
            }),
            json!({
                "queue": "default",
                "lease_recovered_24h": 4,
                "lease_recovered_7d": 2,
                "lease_recovered_previous_7d": -7
            }),
            // Duplicate queue row attempting to overwrite first record in batch.
            json!({
                "queue": "default",
                "lease_recovered_24h": 99,
                "lease_recovered_7d": 99,
                "lease_recovered_previous_7d": 99
            }),
        ];

        apply_lease_recoveries(&mut by_queue, &rows);

        assert_eq!(by_queue.get("").unwrap(), &json!({}));
        let entry = by_queue.get("default").unwrap();
        assert_eq!(entry.get("lease_recovered_24h"), Some(&json!(4)));
        assert_eq!(entry.get("lease_recovered_7d"), Some(&json!(4)));
        assert_eq!(entry.get("lease_recovered_previous_7d"), Some(&json!(0)));
    }
}
