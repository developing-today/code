use super::*;

/// Daily lane-share measurement (#1657): read the broker's
/// `/lane-share-rows` terminal-task rows for an inclusive date
/// range, tally them with the pure lane-share core, and print the
/// `lane-share.json` document (per-day tallies, rolling 7-day
/// executed share, below-floor alert dates with their miss breakdowns).
/// `--from` and
/// `--through` name the range; without them, `--days <n>` (default
/// 8 — a full 7-day window plus the day it closes on) ending today
/// (UTC) is used. `--out <path>` also writes the document to a
/// file, which is how the daily producer publishes it. `--summary`
/// prints a single current-window line for the morning readout/log.
pub(in crate::client) fn cmd_lane_share(rest: &[String]) -> i32 {
    let args = parse_verb_args(
        "lane-share",
        rest,
        &["from", "through", "days", "out"],
        &["summary"],
    );
    reject_extra_pos("lane-share", &args, 0);
    let (from, through) = match (args.get("from"), args.get("through")) {
        (Some(from), Some(through)) => (from, through),
        (None, None) => {
            let days: i64 = match args.get("days") {
                Some(raw) => raw
                    .parse()
                    .unwrap_or_else(|_| die(2, "lane-share: --days must be a positive integer")),
                None => 8,
            };
            if days < 1 {
                die(2, "lane-share: --days must be at least 1");
            }
            let today = utcnow_iso();
            let mut parts = today[..10].split('-');
            let (Ok(y), Ok(m), Ok(d)) = (
                parts.next().unwrap_or("").parse::<i64>(),
                parts.next().unwrap_or("").parse::<i64>(),
                parts.next().unwrap_or("").parse::<i64>(),
            ) else {
                die(3, "lane-share: could not determine today's date");
            };
            let end = days_from_civil(y, m, d);
            let (fy, fm, fd) = civil_from_days(end - (days - 1));
            (
                format!("{fy:04}-{fm:02}-{fd:02}"),
                format!("{y:04}-{m:02}-{d:02}"),
            )
        }
        _ => die(
            2,
            "lane-share: pass --from and --through together, or --days",
        ),
    };
    let resp = unwrap_ok(call(
        "/lane-share-rows",
        &json!({"from": from, "through": through}),
    ));
    let raw_rows = resp
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rows: Vec<crate::lane_share::LedgerRow> = raw_rows
        .iter()
        .map(crate::lane_share::ledger_row_from_broker)
        .collect();
    let report = crate::lane_share::report_json(&rows, &from, &through);
    if let Some(out) = args.get("out") {
        let text = serde_json::to_string_pretty(&report)
            .unwrap_or_else(|e| die(1, &format!("lane-share: serialize report: {e}")));
        if let Err(e) = std::fs::write(&out, format!("{text}\n")) {
            die(1, &format!("lane-share: write {out}: {e}"));
        }
    }
    if args.has("summary") {
        println!("{}", crate::lane_share::summary_line(&rows, &through));
    } else {
        print_json(&report);
    }
    0
}
