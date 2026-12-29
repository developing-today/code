//! Core framework parity and boundary-guard integration tests for `id-core`
//! (`hlc` hybrid logical clock + quarantine admission, and `diagnostic_envelope`
//! allowlist filtering, token rejection, and small-cell aggregation).
//!
//! Refs #3447.

use std::collections::BTreeMap;

use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};
use id_core::hlc::{Admitted, Held, Hlc, HlcClock, HlcError, Quarantine, admit};

#[test]
fn hlc_bytes_round_trip_preserves_lexicographic_order() {
    let samples = [
        Hlc {
            physical_ms: 0,
            logical: 0,
        },
        Hlc {
            physical_ms: 1,
            logical: 0,
        },
        Hlc {
            physical_ms: 1,
            logical: 42,
        },
        Hlc {
            physical_ms: 1_735_000_000_000,
            logical: 7,
        },
        Hlc {
            physical_ms: u64::MAX,
            logical: u32::MAX,
        },
    ];

    for (idx, hlc) in samples.iter().enumerate() {
        let encoded = hlc.to_bytes();
        assert_eq!(Hlc::from_bytes(encoded), *hlc);
        if idx > 0 {
            let prev = samples[idx - 1];
            assert!(prev < *hlc);
            assert!(prev.to_bytes() < encoded);
        }
    }
}

#[test]
fn hlc_clock_and_quarantine_admit_hold_refuse_and_release_in_order() -> Result<(), HlcError> {
    let mut clock = HlcClock::new(500);
    assert_eq!(clock.max_offset_ms(), 500);

    let t1 = clock.now(1_000)?;
    let t2 = clock.now(1_000)?;
    assert_eq!(t1.physical_ms, 1_000);
    assert_eq!(t1.logical, 0);
    assert_eq!(t2.physical_ms, 1_000);
    assert_eq!(t2.logical, 1);
    assert_eq!(clock.last(), t2);

    let within = Hlc {
        physical_ms: 1_400,
        logical: 3,
    };
    assert!(clock.check(within, 1_000).is_ok());

    let mut quarantine = Quarantine::new(2);
    assert!(quarantine.is_empty());

    let accepted = admit(&mut clock, &mut quarantine, within, "near", 1_000);
    assert!(
        matches!(accepted, Admitted::Accepted(ts, "near") if ts.physical_ms == 1_400 && ts.logical == 4)
    );

    let far_b = Hlc {
        physical_ms: 2_600,
        logical: 0,
    };
    let far_a = Hlc {
        physical_ms: 2_200,
        logical: 0,
    };
    let far_overflow = Hlc {
        physical_ms: 2_900,
        logical: 0,
    };

    assert!(matches!(
        admit(&mut clock, &mut quarantine, far_b, "second", 1_000),
        Admitted::Quarantined(drift) if drift.ahead_ms == 1_600 && drift.max_offset_ms == 500
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, far_a, "first", 1_000),
        Admitted::Quarantined(drift) if drift.ahead_ms == 1_200
    ));
    assert_eq!(quarantine.len(), 2);

    assert!(matches!(
        admit(&mut clock, &mut quarantine, far_overflow, "dropped", 1_000),
        Admitted::Refused(drift, "dropped") if drift.ahead_ms == 1_900
    ));
    assert_eq!(quarantine.hold(far_overflow, "full"), Held::Full("full"));

    let released_mid = quarantine.release(&mut clock, 1_800);
    assert_eq!(released_mid, vec![(far_a, "first")]);
    assert_eq!(quarantine.len(), 1);

    let released_final = quarantine.release(&mut clock, 2_200);
    assert_eq!(released_final, vec![(far_b, "second")]);
    assert!(quarantine.is_empty());
    Ok(())
}

fn valid_record() -> BTreeMap<String, String> {
    let mut rec = BTreeMap::new();
    rec.insert("operation_category".to_owned(), "sync".to_owned());
    rec.insert("capability_class".to_owned(), "store".to_owned());
    rec.insert("app_version".to_owned(), "0.4.2".to_owned());
    rec.insert("outcome".to_owned(), "ok".to_owned());
    rec.insert("evidence_source".to_owned(), "local".to_owned());
    rec
}

#[test]
fn diagnostic_envelope_filters_allowlist_buckets_time_and_rejects_tokens()
-> Result<(), EnvelopeError> {
    assert_eq!(
        ALLOWLIST,
        [
            "operation_category",
            "capability_class",
            "app_version",
            "outcome",
            "evidence_source",
        ]
    );
    assert_eq!(BUCKET_SECS, 3_600);
    assert_eq!(bucket(3_655), 3_600);
    assert_eq!(SMALL_CELL_FLOOR, 5);

    let mut rec = valid_record();
    rec.insert("timestamp".to_owned(), "7255".to_owned());
    rec.insert("user_email".to_owned(), "alice@example.com".to_owned());
    rec.insert("host_ip".to_owned(), "10.0.0.1".to_owned());

    let counts = DiagnosticCounts {
        attempts: 3,
        admitted: 2,
        fuel: 120,
        bytes_sent: 512,
        bytes_decoded: 256,
    };
    let built = DiagnosticEnvelope::from_record(&rec, counts)?;
    assert_eq!(
        built.dropped,
        vec!["host_ip".to_owned(), "user_email".to_owned()]
    );
    assert_eq!(built.envelope.category, Category::Sync);
    assert_eq!(built.envelope.outcome, Outcome::Ok);
    assert_eq!(built.envelope.evidence, EvidenceSource::Local);
    assert_eq!(built.envelope.app_version, (0, 4, 2));
    assert_eq!(built.envelope.time_bucket, Some(7_200));

    let json = built.envelope.to_json();
    assert!(json.get("user_email").is_none());
    assert!(json.get("host_ip").is_none());

    let mut missing = valid_record();
    missing.remove("outcome");
    assert_eq!(
        DiagnosticEnvelope::from_record(&missing, DiagnosticCounts::default()),
        Err(EnvelopeError::Missing("outcome"))
    );

    let mut bad_cat = valid_record();
    bad_cat.insert("operation_category".to_owned(), "unknown-op".to_owned());
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_cat, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("operation_category"))
    );

    let mut token_rec = valid_record();
    token_rec.insert(
        "capability_class".to_owned(),
        "0123456789abcdef0123456789abcdef".to_owned(),
    );
    assert_eq!(
        DiagnosticEnvelope::from_record(&token_rec, DiagnosticCounts::default()),
        Err(EnvelopeError::TokenLike("capability_class"))
    );
    Ok(())
}

#[test]
fn diagnostic_aggregate_suppresses_cells_below_small_cell_floor() -> Result<(), EnvelopeError> {
    let base =
        DiagnosticEnvelope::from_record(&valid_record(), DiagnosticCounts::default())?.envelope;
    let mut err_rec = valid_record();
    err_rec.insert("outcome".to_owned(), "timeout".to_owned());
    let timeout_env =
        DiagnosticEnvelope::from_record(&err_rec, DiagnosticCounts::default())?.envelope;

    let mut batch = vec![base.clone(); 5];
    batch.push(timeout_env.clone());
    batch.push(timeout_env);

    let agg = aggregate(&batch, SMALL_CELL_FLOOR);
    assert_eq!(agg.get(&(Category::Sync, Outcome::Ok)), Some(&5));
    assert_eq!(agg.get(&(Category::Sync, Outcome::Timeout)), None);
    Ok(())
}
