use super::*;

/// predicate mirrors default_pick_predicate minus the budget gate
/// (queued-due rows under the attempts cap; parked rows whose
/// timer passed, plus capacity parks, which the budget bypass can
/// take early). Scope (queue/filter/requirements) applies, so the
/// summary describes exactly the stream this claim searched.
/// #3418 (#4712): the impossible-fit summary query shape. Counts
/// otherwise-eligible rows skipped purely on budget and reports the
/// largest requirement seen. The liveness predicate mirrors
/// default_pick_predicate minus the budget gate; scope applies so
/// the summary describes exactly the stream the claim searched.
pub(crate) fn budget_skip_sql(scope_sql: &str) -> String {
    let req_expr = REQUIRED_BUDGET_EXPR;
    format!(
        "SELECT COUNT(*) AS n, MAX({req_expr}) AS m FROM tasks \
         WHERE payload IS NOT NULL AND payload <> '' AND payload <> '{{}}' \
         AND (((status = 'queued' AND attempts < max_attempts \
           AND (not_before IS NULL OR not_before <= ?)) \
         OR (status = 'parked' AND ((not_before IS NOT NULL AND not_before <= ?) \
           OR wait_kind = 'capacity') AND {PARKED_TERM_EXCLUSION})) \
         AND {req_expr} IS NOT NULL \
         AND {req_expr} > COALESCE(?, -1)){scope_sql}"
    )
}

pub(crate) fn budget_skip_summary(
    t: &TursoBackend,
    now: &str,
    scope: &ClaimScope,
    remaining_budget_minutes: Option<i64>,
) -> Value {
    let sql = budget_skip_sql(&scope.sql);
    let remaining_arg = match remaining_budget_minutes {
        Some(v) => Arg::Int(v),
        None => Arg::Null,
    };
    let mut args: Vec<Arg> = vec![
        Arg::Text(now.to_string()),
        Arg::Text(now.to_string()),
        remaining_arg,
    ];
    for a in &scope.args {
        args.push(a.clone());
    }
    let (n, m) = match t.query_objs(&sql, &args, &[]) {
        Ok(rows) => {
            let first = rows.into_iter().next();
            let n = first
                .as_ref()
                .and_then(|r| r.get("n"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let m = first.and_then(|mut r| r.get_mut("m").map(|v| v.take()));
            (n, m.unwrap_or(Value::Null))
        }
        Err(_) => return json!({}),
    };
    json!({
        "budget_skipped": n,
        "max_required_budget_minutes": m,
    })
}

/// #8154 (follow-on #2937 acceptance 4): the no-claim counts query
/// shape. One aggregate pass over the claim's own scope counts the
/// rows the claim searched but could not take, split by reason:
/// queued (all), at_cap_queued (attempts >= max_attempts — the
/// #6528 health definition), queued_not_yet_due (under cap, parked
/// behind a future not_before), parked_due (parked rows the pick
/// could have taken early: timer lapsed or a capacity park).
/// A top-level status filter lets D1 seek the live tasks_status_lease
/// index; terminal/active rows could only contribute zero to these sums.
/// Placeholders: the not-yet-due `now`, then the parked-due `now`,
/// then the scope args.
pub(crate) fn no_claim_counts_sql(scope_sql: &str) -> String {
    format!(
        "SELECT \
         COALESCE(SUM(CASE WHEN status = 'queued' THEN 1 ELSE 0 END), 0) AS queued, \
         COALESCE(SUM(CASE WHEN status = 'queued' AND attempts >= max_attempts THEN 1 ELSE 0 END), 0) AS at_cap_queued, \
         COALESCE(SUM(CASE WHEN status = 'queued' AND attempts < max_attempts \
           AND not_before IS NOT NULL AND not_before > ? THEN 1 ELSE 0 END), 0) AS queued_not_yet_due, \
         COALESCE(SUM(CASE WHEN status = 'parked' AND ((not_before IS NOT NULL AND not_before <= ?) \
           OR wait_kind = 'capacity') AND {PARKED_TERM_EXCLUSION} THEN 1 ELSE 0 END), 0) AS parked_due \
         FROM tasks \
         WHERE status IN ('queued', 'parked') \
         AND payload IS NOT NULL AND payload <> '' AND payload <> '{{}}'{scope_sql}"
    )
}

pub(crate) fn no_claim_counts(t: &TursoBackend, now: &str, scope: &ClaimScope) -> Value {
    let sql = no_claim_counts_sql(&scope.sql);
    let mut args: Vec<Arg> = vec![Arg::Text(now.to_string()), Arg::Text(now.to_string())];
    for a in &scope.args {
        args.push(a.clone());
    }
    match t.query_objs(&sql, &args, &[]) {
        Ok(rows) => {
            let first = rows.into_iter().next().unwrap_or_else(|| json!({}));
            let get = |k: &str| first.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
            json!({
                "queued": get("queued"),
                "at_cap_queued": get("at_cap_queued"),
                "queued_not_yet_due": get("queued_not_yet_due"),
                "parked_due": get("parked_due"),
            })
        }
        // A failed count leaves the envelope without counts (the
        // client then falls back to the bare diagnostic) — never a
        // fabricated number.
        Err(_) => json!({}),
    }
}
