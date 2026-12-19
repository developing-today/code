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

    // Mutant: uppercase CID hex MUST fail canonical lowercase check
    let upper_cid = format!(
        "content/raw-blake3-256.{}",
        blake3::hash(payload).to_hex().as_str().to_ascii_uppercase()
    );
    let upper_res = catch_unwind(AssertUnwindSafe(|| {
        let mut bad_tracker = OracleTracker::new("SELFTEST-CID-UPPER", OracleId::OraBaoStream);
        bad_tracker.assert_content_id(payload, &upper_cid);
        bad_tracker.finish();
    }));
    assert!(upper_res.is_err(), "uppercase CID hex MUST fail assert_content_id");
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
    // Mutant 4: wrong Content-Range header
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-RANGE-BADCR", OracleId::OraBaoStream);
            m.assert_http_range_206(
                206,
                Some("bytes"),
                Some("bytes 0-7/32"),
                &full[4..=11],
                &full,
                4,
                11,
            );
            m.finish();
        }))
        .is_err()
    );

    // 416 contract check: passes exact headers, rejects missing headers / non-empty body
    let mut ok416 = OracleTracker::new("SELFTEST-416-OK", OracleId::OraBaoStream);
    ok416.assert_http_range_416(
        416,
        Some("bytes"),
        Some("bytes */32"),
        Some("0"),
        Some("nosniff"),
        Some("default-src 'none'; sandbox"),
        b"",
        32,
    );
    ok416.finish();
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut bad416 = OracleTracker::new("SELFTEST-416-BAD", OracleId::OraBaoStream);
            bad416.assert_http_range_416(416, None, None, None, None, None, b"garbage", 32);
            bad416.finish();
        }))
        .is_err()
    );
}

#[test]
fn selftest_latency_sla_oracle_enforces_sub10ms_and_100ms_issue_requirement() {
    let mut ok = OracleTracker::new("SELFTEST-LAT-OK", OracleId::OraScaleLat);
    ok.assert_latency_sla(&[400, 500, 800, 2_500], 10_000, None);
    ok.finish();

    // Nearest-rank p99 check: for n=100 [1..=100], index 98 (value 99) must pass ceiling 99.
    let samples_100: Vec<u64> = (1..=100).collect();
    let mut rank_ok = OracleTracker::new("SELFTEST-LAT-RANK", OracleId::OraScaleLat);
    rank_ok.assert_latency_sla(&samples_100, 99, None);
    rank_ok.finish();

    // Mutant: p99 > ceiling without issue
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-LAT-SLOW", OracleId::OraScaleLat);
            m.assert_latency_sla(&[15_000, 25_000], 10_000, None);
            m.finish();
        }))
        .is_err()
    );

    // Mutant: 99_999us with real issue URL STILL fails 10_000us ceiling (no 99.999ms cliff!)
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-LAT-CLIFF", OracleId::OraScaleLat);
            m.assert_latency_sla(
                &[99_999],
                10_000,
                Some("https://github.com/developing-today/code/issues/27667"),
            );
            m.finish();
        }))
        .is_err()
    );

    // Mutant: >= 100ms with bogus issue string fails even when ceiling allows it
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-LAT-BOGUS-ISSUE", OracleId::OraScaleLat);
            m.assert_latency_sla(&[120_000], 200_000, Some("not-an-issue"));
            m.finish();
        }))
        .is_err()
    );

    // Mutant: >= 100ms without open GitHub issue reference fails even when ceiling allows it
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut m = OracleTracker::new("SELFTEST-LAT-100MS", OracleId::OraScaleLat);
            m.assert_latency_sla(&[120_000], 200_000, Some("   "));
            m.finish();
        }))
        .is_err()
    );

    // >= 100ms WITH explicit ceiling AND valid GitHub issue URL / #digits passes
    let mut doc = OracleTracker::new("SELFTEST-LAT-100MS-DOC", OracleId::OraScaleLat);
    doc.assert_latency_sla(
        &[120_000],
        200_000,
        Some("https://github.com/developing-today/code/issues/27657"),
    );
    doc.assert_latency_sla(&[120_000], 200_000, Some("#27667"));
    doc.finish();
}

#[test]
fn selftest_cursor_rejection_requires_matching_error_substring() {
    let mut ok = OracleTracker::new("SELFTEST-CUR-OK", OracleId::OraGraphQuery);
    let err: Result<(), &str> = Err("CursorMismatch");
    ok.assert_cursor_rejected(&err, "CursorMismatch", "epoch bump");
    ok.finish();

    let wrong = catch_unwind(AssertUnwindSafe(|| {
        let mut m = OracleTracker::new("SELFTEST-CUR-WRONG", OracleId::OraGraphQuery);
        let io_err: Result<(), &str> = Err("unrelated io failure");
        m.assert_cursor_rejected(&io_err, "CursorMismatch", "epoch bump");
        m.finish();
    }));
    assert!(wrong.is_err(), "unrelated error MUST fail assert_cursor_rejected");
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

    let unfin_res = catch_unwind(AssertUnwindSafe(|| {
        let mut tracker = OracleTracker::new("SELFTEST-UNFINISHED-DROP", OracleId::OraPortCap);
        tracker.record_assertion();
    }));
    assert!(
        unfin_res.is_err(),
        "OracleTracker dropped without finish() MUST panic even when assertions > 0"
    );
}
