//! Offline-replay verification and deduplication-boundary integration tests for
//! [`id_web::idempotency`] (Refs #21544, #4409).
//!
//! Covers RFC-draft `%x21-7E` boundary validation, abort-then-retry fingerprint
//! reset and stale-generation immunity, non-mutating `FingerprintMismatch` probes
//! against both `InProgress` and `Completed` entries, binary/empty response replay
//! fidelity, cross-step `IdempotencyStats` invariants, and pinning the global
//! FIFO cross-scope eviction, in-progress eviction, and caller-scope isolation
//! boundaries documented in `EXPOSITION.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_web::idempotency::{
    BeginOutcome, IdempotencyKey, IdempotencyStore, KeyError, MAX_KEY_LENGTH, RecordedResponse,
};

fn key(raw: &str) -> IdempotencyKey {
    IdempotencyKey::parse(raw).unwrap()
}

fn assert_stats_consistent(store: &IdempotencyStore) {
    let stats = store.stats();
    assert_eq!(stats.entries, store.len());
    assert_eq!(stats.capacity, store.capacity());
    assert_eq!(stats.in_progress, store.in_progress_count());
    assert_eq!(stats.completed, store.completed_count());
    assert_eq!(stats.in_progress + stats.completed, stats.entries);
    assert!(stats.entries <= stats.capacity);
}

/// Validates exact `%x21..=%x7E` visible ASCII boundaries and `MAX_KEY_LENGTH`
/// enforcement, rejecting space (`0x20`), DEL (`0x7F`), NUL, and CRLF.
#[test]
fn key_parse_rejects_control_del_whitespace_and_accepts_full_vchar_boundary() {
    let full_vchar: String = (0x21_u8..=0x7E_u8).map(char::from).collect();
    let parsed = IdempotencyKey::parse(&full_vchar).unwrap();
    assert_eq!(parsed.as_str(), full_vchar);

    let max_ok = "k".repeat(MAX_KEY_LENGTH);
    assert!(IdempotencyKey::parse(&max_ok).is_ok());
    let too_long = "k".repeat(MAX_KEY_LENGTH + 1);
    assert_eq!(IdempotencyKey::parse(&too_long), Err(KeyError::TooLong));

    for bad in [" ", "a b", "a\tb", "a\nb", "a\rb", "a\0b", "a\x7fb", "\x1f"] {
        assert_eq!(
            IdempotencyKey::parse(bad),
            Err(KeyError::InvalidCharacter),
            "expected InvalidCharacter for {bad:?}"
        );
    }
}

/// Aborting an in-progress key clears its recorded body fingerprint so a retry
/// with a corrected payload starts cleanly and is immune to the stale FIFO entry.
#[test]
fn replay_after_abort_and_rebegin_with_different_body_succeeds_without_stale_eviction() {
    let mut store = IdempotencyStore::new(2);
    let k1 = key("retry-body-reset");
    let k2 = key("neighbor-entry");

    assert_eq!(
        store.begin("POST /v1/orders", &k1, b"bad-payload"),
        BeginOutcome::Started
    );
    assert!(store.abort("POST /v1/orders", &k1));
    assert!(!store.contains("POST /v1/orders", &k1));

    // Re-begin with a DIFFERENT body must start cleanly (no FingerprintMismatch).
    assert_eq!(
        store.begin("POST /v1/orders", &k1, b"fixed-payload"),
        BeginOutcome::Started
    );
    assert!(store.complete("POST /v1/orders", &k1, 201, b"ok-v2".to_vec()));

    // Filling capacity to 2 must not evict k1 via its stale pre-abort queue entry.
    assert_eq!(
        store.begin("POST /v1/orders", &k2, b"other"),
        BeginOutcome::Started
    );
    assert!(store.contains("POST /v1/orders", &k1));
    assert_eq!(
        store.begin("POST /v1/orders", &k1, b"fixed-payload"),
        BeginOutcome::Replay(RecordedResponse {
            status: 201,
            body: b"ok-v2".to_vec(),
        })
    );
    assert_stats_consistent(&store);
}

/// `FingerprintMismatch` probes against either an `InProgress` or `Completed`
/// entry must increment `fingerprint_mismatches` without mutating stored state.
#[test]
fn fingerprint_mismatch_against_both_in_progress_and_completed_never_mutates_state() {
    let mut store = IdempotencyStore::new(4);
    let k = key("tamper-probe-1");

    assert_eq!(
        store.begin("POST /v1/transfers", &k, b"amount=10"),
        BeginOutcome::Started
    );
    assert_eq!(
        store.begin("POST /v1/transfers", &k, b"amount=9999"),
        BeginOutcome::FingerprintMismatch
    );
    assert_eq!(store.in_progress_count(), 1);
    assert_eq!(store.completed_count(), 0);
    assert_eq!(store.stats().fingerprint_mismatches, 1);

    assert!(store.complete("POST /v1/transfers", &k, 200, b"tx-10".to_vec()));
    assert_eq!(
        store.begin("POST /v1/transfers", &k, b"amount=9999"),
        BeginOutcome::FingerprintMismatch
    );
    assert_eq!(store.stats().fingerprint_mismatches, 2);
    assert_eq!(
        store.begin("POST /v1/transfers", &k, b"amount=10"),
        BeginOutcome::Replay(RecordedResponse {
            status: 200,
            body: b"tx-10".to_vec(),
        })
    );
    assert_eq!(store.stats().replays, 1);
    assert_stats_consistent(&store);
}

/// Repeated offline replays must preserve exact HTTP status codes and empty or
/// arbitrary binary response bodies while monotonically counting replays.
#[test]
fn repeated_replays_preserve_exact_status_empty_and_binary_bodies_and_telemetry() {
    let mut store = IdempotencyStore::new(4);
    let k_empty = key("empty-204");
    let k_bin = key("bin-422");
    let binary_body = vec![0x00, 0xFF, 0x80, 0x01, 0x7F];

    assert_eq!(
        store.begin("DELETE /v1/items", &k_empty, b""),
        BeginOutcome::Started
    );
    assert!(store.complete("DELETE /v1/items", &k_empty, 204, Vec::new()));

    assert_eq!(
        store.begin("POST /v1/blobs", &k_bin, &binary_body),
        BeginOutcome::Started
    );
    assert!(store.complete("POST /v1/blobs", &k_bin, 422, binary_body.clone()));

    for expected_replays in 1_u64..=3 {
        let BeginOutcome::Replay(rec) = store.begin("DELETE /v1/items", &k_empty, b"") else {
            panic!("expected Replay for empty 204");
        };
        assert_eq!(rec.status, 204);
        assert_eq!(rec.body_len(), 0);
        assert_eq!(store.stats().replays, expected_replays);
    }

    let BeginOutcome::Replay(rec_bin) = store.begin("POST /v1/blobs", &k_bin, &binary_body) else {
        panic!("expected Replay for binary 422");
    };
    assert_eq!(rec_bin.status, 422);
    assert_eq!(rec_bin.body, binary_body);
    assert_eq!(rec_bin.body_len(), 5);
    assert_eq!(store.stats().replays, 4);
    assert_stats_consistent(&store);
}

/// Pins the current global-FIFO cross-scope eviction behavior: a burst of keys
/// on an unrelated low-value route evicts completed records for a high-value
/// route, causing an offline retry of the high-value key to re-execute.
#[test]
fn cross_scope_burst_evicts_high_value_route_completed_record_pinning_fairness_gap() {
    let mut store = IdempotencyStore::new(2);
    let order_key = key("order-important");
    assert_eq!(
        store.begin("POST /v1/orders", &order_key, b"charge=50"),
        BeginOutcome::Started
    );
    assert!(store.complete("POST /v1/orders", &order_key, 201, b"charged".to_vec()));

    // Burst on unrelated scope fills and overflows the global capacity=2 queue.
    for i in 0..2 {
        let noise = key(&format!("ping-{i}"));
        assert_eq!(
            store.begin("POST /v1/pings", &noise, b""),
            BeginOutcome::Started
        );
        assert!(store.complete("POST /v1/pings", &noise, 200, b"pong".to_vec()));
    }

    assert!(!store.contains("POST /v1/orders", &order_key));
    assert_eq!(store.stats().evictions, 1);
    assert_eq!(
        store.begin("POST /v1/orders", &order_key, b"charge=50"),
        BeginOutcome::Started
    );
    assert_stats_consistent(&store);
}

/// Pins the in-progress eviction behavior under capacity pressure: evicting an
/// in-flight request decrements `in_progress`, causes the original caller's
/// late `complete()` to return `false`, and allows a retry to start in parallel.
#[test]
fn in_progress_eviction_causes_late_complete_to_return_false_and_allows_parallel_start() {
    let mut store = IdempotencyStore::new(1);
    let slow = key("slow-flight");
    let burst = key("burst-evictor");

    assert_eq!(
        store.begin("POST /v1/payouts", &slow, b"payout-1"),
        BeginOutcome::Started
    );
    assert_eq!(store.in_progress_count(), 1);

    // Inserting burst into capacity=1 store evicts the still-in-progress `slow`.
    assert_eq!(
        store.begin("POST /v1/payouts", &burst, b"payout-2"),
        BeginOutcome::Started
    );
    assert_eq!(store.stats().evictions, 1);
    assert!(!store.contains("POST /v1/payouts", &slow));

    // Late completion from the first execution is rejected (`false`).
    assert!(!store.complete("POST /v1/payouts", &slow, 200, b"paid".to_vec()));
    // A retry of `slow` now receives `Started` (parallel execution risk).
    assert_eq!(
        store.begin("POST /v1/payouts", &slow, b"payout-1"),
        BeginOutcome::Started
    );
    assert_stats_consistent(&store);
}

/// Verifies that occupancy and counter invariants hold after every transition
/// across interleaved `begin`, `abort`, `complete`, replay, mismatch, and
/// eviction operations spanning multiple scopes.
#[test]
fn stats_invariants_hold_across_interleaved_begin_abort_complete_and_eviction_cycles() {
    let mut store = IdempotencyStore::new(3);
    for round in 0_u32..12 {
        let scope = if round % 2 == 0 {
            "POST /v1/docs"
        } else {
            "POST /v1/links"
        };
        let k = key(&format!("round-{round}"));
        let body = format!("payload-{round}");
        assert_eq!(
            store.begin(scope, &k, body.as_bytes()),
            BeginOutcome::Started
        );
        assert_stats_consistent(&store);

        if round % 3 == 0 {
            assert!(store.abort(scope, &k));
        } else {
            assert_eq!(
                store.begin(scope, &k, b"wrong-payload"),
                BeginOutcome::FingerprintMismatch
            );
            assert!(store.complete(scope, &k, 200, b"ok".to_vec()));
            assert!(matches!(
                store.begin(scope, &k, body.as_bytes()),
                BeginOutcome::Replay(_)
            ));
        }
        assert_stats_consistent(&store);
    }
    assert_eq!(store.stats().aborts, 4);
    assert_eq!(store.stats().replays, 8);
    assert_eq!(store.stats().fingerprint_mismatches, 8);
}

/// Pins the caller-scope isolation contract: two different actors sharing the
/// same unscoped route string and key will collide (receiving `Replay` or
/// `FingerprintMismatch`), so callers must encode tenant/actor identity in `scope`.
#[test]
fn shared_scope_without_tenant_prefix_replays_across_callers_pinning_scope_contract() {
    let mut store = IdempotencyStore::new(4);
    let shared_key = key("client-seq-1");

    // Unscoped route collides if two actors reuse the same key.
    assert_eq!(
        store.begin("POST /v1/profile", &shared_key, b"name=alice"),
        BeginOutcome::Started
    );
    assert!(store.complete(
        "POST /v1/profile",
        &shared_key,
        200,
        b"alice-token".to_vec()
    ));
    assert_eq!(
        store.begin("POST /v1/profile", &shared_key, b"name=bob"),
        BeginOutcome::FingerprintMismatch
    );

    // Encoding actor identity into `scope` cleanly isolates both callers.
    assert_eq!(
        store.begin("actor:alice|POST /v1/profile", &shared_key, b"name=alice"),
        BeginOutcome::Started
    );
    assert_eq!(
        store.begin("actor:bob|POST /v1/profile", &shared_key, b"name=bob"),
        BeginOutcome::Started
    );
    assert_stats_consistent(&store);
}
