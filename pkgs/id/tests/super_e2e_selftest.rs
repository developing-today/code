//! Isolated self-tests for the Rust Super E2E oracle validators and anti-vacuity guards.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod super_e2e_support;

use std::panic::{AssertUnwindSafe, catch_unwind};

use super_e2e_support::{OracleId, OracleTracker};

#[test]
fn selftest_content_id_oracle_passes_truth_and_rejects_1bit_tamper() {
    let payload = b"super-e2e-bao-payload-v1";
    let valid_cid = format!("content/raw-blake3-256.{}", blake3::hash(payload).to_hex());

    let mut ok_tracker = OracleTracker::new("SELFTEST-CID-OK", OracleId::OraBaoStream);
    ok_tracker.assert_content_id(payload, &valid_cid);
    ok_tracker.finish();

    let mut tampered = payload.to_vec();
    tampered[0] ^= 0x01;
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut bad_tracker = OracleTracker::new("SELFTEST-CID-BAD", OracleId::OraBaoStream);
        bad_tracker.assert_content_id(&tampered, &valid_cid);
        bad_tracker.finish();
    }));
    assert!(res.is_err(), "1-bit tampered payload MUST fail assert_content_id");
}

#[test]
fn selftest_http_206_range_oracle_rejects_missing_headers_and_wrong_status() {
    let full = b"0123456789abcdef0123456789abcdef".to_vec();

    let mut ok = OracleTracker::new("SELFTEST-RANGE-OK", OracleId::OraBaoStream);
    ok.assert_http_range_206(
        206,
        Some("bytes"),
        Some("bytes 4-11/32"),
        &full[4..=11],
        &full,
        4,
        11,
    );
    ok.finish();

    // Mutant 1: server returns 200 instead of 206 Partial Content
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-RANGE-200", OracleId::OraBaoStream);
            m.assert_http_range_206(
                200,
                Some("bytes"),
                Some("bytes 4-11/32"),
                &full[4..=11],
                &full,
                4,
                11,
            );
            m.finish();
        }))
        .is_err()
    );

    // Mutant 2: missing Accept-Ranges: bytes
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-RANGE-NOHDR", OracleId::OraBaoStream);
            m.assert_http_range_206(
                206,
                None,
                Some("bytes 4-11/32"),
                &full[4..=11],
                &full,
                4,
                11,
            );
            m.finish();
        }))
        .is_err()
    );

    // Mutant 3: corrupted slice bytes
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-RANGE-BADSLICE", OracleId::OraBaoStream);
            m.assert_http_range_206(
                206,
                Some("bytes"),
                Some("bytes 4-11/32"),
                b"XXXXXXXX",
                &full,
                4,
                11,
            );
            m.finish();
        }))
        .is_err()
    );
}

#[test]
fn selftest_latency_sla_oracle_enforces_sub10ms_and_100ms_issue_requirement() {
    let mut ok = OracleTracker::new("SELFTEST-LAT-OK", OracleId::OraScaleLat);
    ok.assert_latency_sla(&[400, 500, 800, 2_500], 10_000, None);
    ok.finish();

    // Mutant: p99 >= 10ms without issue
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-LAT-SLOW", OracleId::OraScaleLat);
            m.assert_latency_sla(&[15_000, 25_000], 10_000, None);
            m.finish();
        }))
        .is_err()
    );

    // Mutant: >= 100ms without open GitHub issue reference
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-LAT-100MS", OracleId::OraScaleLat);
            m.assert_latency_sla(&[120_000], 10_000, Some("   "));
            m.finish();
        }))
        .is_err()
    );

    // >= 100ms WITH documented issue passes
    let mut doc = OracleTracker::new("SELFTEST-LAT-100MS-DOC", OracleId::OraScaleLat);
    doc.assert_latency_sla(&[120_000], 10_000, Some("https://github.com/developing-today/code/issues/27657"));
    doc.finish();
}

#[test]
fn selftest_vacuous_zero_assertion_tracker_fails_loudly() {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let tracker = OracleTracker::new("SELFTEST-VACUOUS", OracleId::OraPortCap);
        tracker.finish();
    }));
    assert!(res.is_err(), "0-assertion OracleTracker::finish() MUST panic");

    let drop_res = catch_unwind(AssertUnwindSafe(|| {
        let _tracker = OracleTracker::new("SELFTEST-VACUOUS-DROP", OracleId::OraPortCap);
    }));
    assert!(drop_res.is_err(), "0-assertion OracleTracker Drop MUST panic");
}
