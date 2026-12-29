use idp_provider::buffercache_lint::{
    BuffercacheRule, BuffercacheSource, TelemetryQuery, lint_queries, lint_query,
    summary_row_upper_bound,
};

fn q(
    name: &str,
    source: BuffercacheSource,
    periodic: bool,
    detail: bool,
    exc: Option<&str>,
) -> TelemetryQuery {
    TelemetryQuery {
        name: name.into(),
        source,
        periodic,
        needs_per_buffer_detail: detail,
        exception: exc.map(str::to_string),
    }
}

#[test]
fn summary_sources_have_constant_row_bounds() {
    assert_eq!(summary_row_upper_bound(BuffercacheSource::Summary), Some(1));
    assert_eq!(
        summary_row_upper_bound(BuffercacheSource::UsageCounts),
        Some(7)
    );
    assert_eq!(summary_row_upper_bound(BuffercacheSource::FullView), None);
}

#[test]
fn periodic_full_view_scan_is_flagged() {
    let f = lint_query(&q(
        "nightly",
        BuffercacheSource::FullView,
        true,
        false,
        None,
    ));
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule, BuffercacheRule::PeriodicFullViewScan);
}

#[test]
fn recorded_exception_excuses_a_full_view_scan() {
    assert!(
        lint_query(&q(
            "audit",
            BuffercacheSource::FullView,
            true,
            false,
            Some("regulator export")
        ))
        .is_empty()
    );
}

#[test]
fn per_buffer_need_excuses_and_requires_full_view() {
    assert!(lint_query(&q("debug", BuffercacheSource::FullView, true, true, None)).is_empty());
    let f = lint_query(&q("debug", BuffercacheSource::Summary, true, true, None));
    assert_eq!(f[0].rule, BuffercacheRule::DetailQueryOnSummarySource);
}

#[test]
fn migrated_periodic_queries_pass() {
    let estate = vec![
        q("a", BuffercacheSource::Summary, true, false, None),
        q("b", BuffercacheSource::UsageCounts, true, false, None),
        q("c", BuffercacheSource::FullView, false, false, None),
    ];
    assert!(lint_queries(&estate).is_empty());
}
