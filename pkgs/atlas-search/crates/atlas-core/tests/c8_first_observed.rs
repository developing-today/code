//! C8-E first-observed-search tests (developing-today/code#9576,
//! follow-on #16674).
//!
//! Oracle: the merged C8 design,
//! `doc/2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation`,
//! §4 (hard filters and authorization first; error-investigation
//! mode groups exact normalized occurrences only), §5 step 2
//! (find the first observed occurrence within retained,
//! authorized telemetry; state the search window and retention
//! floor; label "earliest retained observation", never "first
//! ever", when the first occurrence may predate retention), and
//! §6 (missing telemetry is a visible gap, never a negative fact;
//! an excluded record is not represented by a placeholder or a
//! count).
//!
//! This is the first-observed slice of the design's
//! investigation model test (verification contract): a fixture
//! of retained telemetry records with first/earliest-retained
//! distinctions, an unauthorized record, a merely similar error,
//! and window boundaries. The search is pure over gathered
//! records, so the fixture stands in for the retained telemetry
//! stores exactly as a gatherer's reads would arrive.

use std::collections::BTreeSet;

use atlas_core::c8_fingerprint::{ErrorFingerprint, ErrorOccurrence, FirstObservationKind};
use atlas_core::c8_first_observed::{
    FirstObservedQuery, TelemetryOccurrence, search_first_observed,
};

const ERROR: &str = "fleet queue: bind failed: address in use";
const FLOOR: &str = "2026-11-01T00:00:00Z";

fn record(error: &str, source: &str, at: &str, scope: &str) -> TelemetryOccurrence {
    TelemetryOccurrence {
        occurrence: ErrorOccurrence::new(error, source, at),
        scope: scope.to_string(),
    }
}

fn query(scopes: &[&str]) -> FirstObservedQuery {
    FirstObservedQuery {
        fingerprint: ErrorFingerprint::of(ERROR),
        window_start: None,
        window_end: None,
        retention_floor: Some(FLOOR.to_string()),
        authorized_scopes: scopes
            .iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<_>>(),
    }
}

#[test]
fn first_observed_when_the_floor_predates_the_earliest_match() {
    let records = [
        record(ERROR, "trace:b", "2026-11-10T09:00:00Z", "ops"),
        record(ERROR, "trace:a", "2026-11-05T09:00:00Z", "ops"),
        record("unrelated error", "trace:c", "2026-11-03T09:00:00Z", "ops"),
    ];
    let result = search_first_observed(&records, &query(&["ops"]));
    let first = result.first.expect("an exact occurrence exists");
    assert_eq!(first.kind, FirstObservationKind::FirstObserved);
    assert_eq!(first.kind.label(), "first observed");
    assert_eq!(first.occurrence.source_id, "trace:a");
    assert_eq!(first.exact_occurrences, 2);
    assert_eq!(result.exact_occurrences, 2);
    assert_eq!(result.searched_records, 3);
    assert_eq!(result.retention_floor.as_deref(), Some(FLOOR));
    assert!(result.gaps.is_empty());
}

#[test]
fn earliest_retained_when_the_match_sits_at_or_before_the_floor() {
    let records = [record(ERROR, "trace:a", FLOOR, "ops")];
    let result = search_first_observed(&records, &query(&["ops"]));
    let first = result.first.expect("an exact occurrence exists");
    assert_eq!(
        first.kind,
        FirstObservationKind::EarliestRetainedObservation
    );
    assert_eq!(first.kind.label(), "earliest retained observation");
    assert_eq!(result.retention_floor.as_deref(), Some(FLOOR));
}

#[test]
fn unknown_floor_labels_earliest_retained_and_reports_the_gap() {
    let records = [record(ERROR, "trace:a", "2026-11-05T09:00:00Z", "ops")];
    let mut q = query(&["ops"]);
    q.retention_floor = None;
    let result = search_first_observed(&records, &q);
    let first = result.first.expect("an exact occurrence exists");
    assert_eq!(
        first.kind,
        FirstObservationKind::EarliestRetainedObservation
    );
    assert_eq!(result.retention_floor, None);
    assert!(
        result
            .gaps
            .iter()
            .any(|g| g.contains("retention floor unknown"))
    );
}

#[test]
fn unauthorized_records_are_invisible_not_counted() {
    let records = [
        // The earliest occurrence overall, under a scope the
        // investigation is not authorized to search (§6).
        record(ERROR, "trace:secret", "2026-11-02T09:00:00Z", "restricted"),
        record(ERROR, "trace:a", "2026-11-05T09:00:00Z", "ops"),
    ];
    let result = search_first_observed(&records, &query(&["ops"]));
    let first = result.first.expect("an authorized occurrence exists");
    assert_eq!(first.occurrence.source_id, "trace:a");
    assert_eq!(result.searched_records, 1);
    assert_eq!(result.exact_occurrences, 1);
    assert!(result.gaps.iter().all(|g| !g.contains("restricted")));
}

#[test]
fn window_bounds_the_search_start_inclusive_end_exclusive() {
    let records = [
        record(ERROR, "trace:before", "2026-11-04T09:00:00Z", "ops"),
        record(ERROR, "trace:start", "2026-11-05T00:00:00Z", "ops"),
        record(ERROR, "trace:end", "2026-11-06T00:00:00Z", "ops"),
    ];
    let mut q = query(&["ops"]);
    q.window_start = Some("2026-11-05T00:00:00Z".to_string());
    q.window_end = Some("2026-11-06T00:00:00Z".to_string());
    let result = search_first_observed(&records, &q);
    let first = result.first.expect("the window-start occurrence exists");
    assert_eq!(first.occurrence.source_id, "trace:start");
    assert_eq!(result.searched_records, 1);
    assert_eq!(result.window_start.as_deref(), Some("2026-11-05T00:00:00Z"));
    assert_eq!(result.window_end.as_deref(), Some("2026-11-06T00:00:00Z"));
}

#[test]
fn merely_similar_errors_never_match() {
    let records = [
        record(
            "fleet queue: bind failed: address in use!",
            "trace:a",
            "2026-11-05T09:00:00Z",
            "ops",
        ),
        record(
            "fleet queue: bind failed: address in use (errno 98)",
            "trace:b",
            "2026-11-05T10:00:00Z",
            "ops",
        ),
    ];
    let result = search_first_observed(&records, &query(&["ops"]));
    assert!(result.first.is_none());
    assert_eq!(result.exact_occurrences, 0);
    assert_eq!(result.searched_records, 2);
}

#[test]
fn whitespace_variants_of_the_same_error_do_match() {
    let records = [record(
        "fleet  queue:\nbind failed: address in use",
        "trace:a",
        "2026-11-05T09:00:00Z",
        "ops",
    )];
    let result = search_first_observed(&records, &query(&["ops"]));
    assert!(result.first.is_some());
    assert_eq!(result.exact_occurrences, 1);
}

#[test]
fn no_exact_occurrence_is_a_gap_with_the_floor_still_stated() {
    let records = [record(
        "unrelated error",
        "trace:a",
        "2026-11-05T09:00:00Z",
        "ops",
    )];
    let result = search_first_observed(&records, &query(&["ops"]));
    assert!(result.first.is_none());
    assert_eq!(result.retention_floor.as_deref(), Some(FLOOR));
    assert!(
        result
            .gaps
            .iter()
            .any(|g| g.contains("no exact occurrence"))
    );
    assert!(result.gaps.iter().all(|g| !g.contains("never")));
}

#[test]
fn search_is_deterministic_over_the_same_records() {
    let records = [
        record(ERROR, "trace:b", "2026-11-10T09:00:00Z", "ops"),
        record(ERROR, "trace:a", "2026-11-05T09:00:00Z", "ops"),
    ];
    let q = query(&["ops"]);
    assert_eq!(
        search_first_observed(&records, &q),
        search_first_observed(&records, &q)
    );
}
