//! Contract tests for `atlas_core::c8_first_observed`.

use std::collections::BTreeSet;

use atlas_core::c8_fingerprint::{ErrorFingerprint, ErrorOccurrence};
use atlas_core::c8_first_observed::{
    search_first_observed, FirstObservedQuery, TelemetryOccurrence,
    C8_FIRST_OBSERVED_SCHEMA_VERSION,
};

#[test]
fn schema_version_and_scope_isolation() {
    assert_eq!(C8_FIRST_OBSERVED_SCHEMA_VERSION, 1);

    let msg = "panic: index out of bounds";
    let fp = ErrorFingerprint::of(msg);
    let occurrences = vec![
        TelemetryOccurrence {
            occurrence: ErrorOccurrence::new(msg, "2026-10-01T00:00:00Z", "src-secret"),
            scope: "restricted".to_string(),
        },
        TelemetryOccurrence {
            occurrence: ErrorOccurrence::new(msg, "2026-10-02T00:00:00Z", "src-public"),
            scope: "public".to_string(),
        },
    ];

    let mut authorized = BTreeSet::new();
    authorized.insert("public".to_string());

    let query = FirstObservedQuery {
        fingerprint: fp.clone(),
        window_start: None,
        window_end: None,
        retention_floor: Some("2026-09-01T00:00:00Z".to_string()),
        authorized_scopes: authorized,
    };

    let result = search_first_observed(&occurrences, &query);
    assert_eq!(result.fingerprint_id, fp.id());
    let first = result
        .first_observation
        .expect("authorized occurrence must be found");
    assert_eq!(first.observed_at, "2026-10-02T00:00:00Z");
}
