//! Defensive offline-replay verification suite for `id_core::sync_history` (Refs #23010).
//!
//! Validates per-topic, per-peer sync history and divergence estimation:
//! fail-safe unknown-peer estimation (`u64::MAX`), EWMA rate initialization and
//! blending, backward-clock / zero-interval resilience, topic-scoped saturating
//! `note_local_writes` with reset on `complete`, `MAX_PEERS_PER_HISTORY` LRU
//! eviction, and strict postcard `from_bytes` rejection of trailing bytes,
//! truncation, and unsupported format versions.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_history::{
    CompletedSession, Id32, MAX_PEERS_PER_HISTORY, RATE_SCALE, RATE_WEIGHT_PER_THOUSAND,
    SyncHistory, SyncHistoryError,
};
use id_core::sync_method::SyncMethod;

const TOPIC_A: Id32 = [0x01; 32];
const TOPIC_B: Id32 = [0x02; 32];
const PEER_1: Id32 = [0x11; 32];
const PEER_2: Id32 = [0x22; 32];
const HOUR_MS: u64 = 3_600_000;

#[test]
fn unknown_peer_returns_none_and_defaults_estimate_to_max() {
    let history = SyncHistory::new();
    assert!(history.is_empty());
    assert_eq!(history.record(&TOPIC_A, &PEER_1), None);
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, 10_000),
        None
    );

    let est = history.estimate(&TOPIC_A, &PEER_1, 100, 10_000);
    assert_eq!(est.chains, 100);
    assert_eq!(est.difference, u64::MAX);
    assert_eq!(est.last_completed_sync_ms, None);
    assert_eq!(
        history.choose(&TOPIC_A, &PEER_1, 100, 10_000),
        SyncMethod::Log
    );
}

#[test]
fn first_and_second_sessions_establish_and_blend_ewma_divergence_rate() {
    let mut history = SyncHistory::new();
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 1_000_000,
            sent: 10,
            received: 15,
            method: SyncMethod::Log,
        },
    );
    let rec1 = history.record(&TOPIC_A, &PEER_1).unwrap();
    assert_eq!(rec1.last_exchanged, 25);
    assert_eq!(rec1.rate_per_hour_scaled, None);
    // Before a rate exists, estimated_difference falls back to last_exchanged.
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, 1_000_000 + HOUR_MS),
        Some(25)
    );

    // Second session 1 hour later with 100 exchanged establishes rate = 100 * RATE_SCALE.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 1_000_000 + HOUR_MS,
            sent: 40,
            received: 60,
            method: SyncMethod::Range,
        },
    );
    let rec2 = history.record(&TOPIC_A, &PEER_1).unwrap();
    assert_eq!(rec2.rate_per_hour_scaled, Some(100 * RATE_SCALE));
    assert_eq!(rec2.last_method, SyncMethod::Range);

    // Third session 1 hour later with 200 exchanged blends: 0.3 * 200 + 0.7 * 100 = 130.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 1_000_000 + 2 * HOUR_MS,
            sent: 200,
            received: 0,
            method: SyncMethod::Log,
        },
    );
    let expected_blended = (200 * RATE_SCALE * RATE_WEIGHT_PER_THOUSAND
        + 100 * RATE_SCALE * (1_000 - RATE_WEIGHT_PER_THOUSAND))
        / 1_000;
    assert_eq!(
        history
            .record(&TOPIC_A, &PEER_1)
            .unwrap()
            .rate_per_hour_scaled,
        Some(expected_blended)
    );
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, 1_000_000 + 3 * HOUR_MS),
        Some(130)
    );
}

#[test]
fn backward_clock_and_zero_interval_sessions_preserve_safe_rate_behavior() {
    let mut history = SyncHistory::new();
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 5_000_000,
            sent: 10,
            received: 0,
            method: SyncMethod::Log,
        },
    );
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 5_000_000 + HOUR_MS,
            sent: 50,
            received: 0,
            method: SyncMethod::Range,
        },
    );
    let rate_before = history
        .record(&TOPIC_A, &PEER_1)
        .unwrap()
        .rate_per_hour_scaled;
    assert_eq!(rate_before, Some(50 * RATE_SCALE));

    // Zero interval preserves prior rate without dividing by zero.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 5_000_000 + HOUR_MS,
            sent: 99,
            received: 0,
            method: SyncMethod::Range,
        },
    );
    assert_eq!(
        history
            .record(&TOPIC_A, &PEER_1)
            .unwrap()
            .rate_per_hour_scaled,
        rate_before
    );

    // Backward timestamp clears rate safely (checked_sub -> None) instead of underflowing.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 4_000_000,
            sent: 12,
            received: 8,
            method: SyncMethod::Log,
        },
    );
    let rec = history.record(&TOPIC_A, &PEER_1).unwrap();
    assert_eq!(rec.rate_per_hour_scaled, None);
    assert_eq!(rec.last_exchanged, 20);
    // Backward now_ms saturates elapsed to 0 cleanly.
    assert_eq!(history.estimated_difference(&TOPIC_A, &PEER_1, 0), Some(20));
}

#[test]
fn note_local_writes_scopes_by_topic_saturates_and_resets_on_complete() {
    let mut history = SyncHistory::new();
    for (topic, peer) in [(TOPIC_A, PEER_1), (TOPIC_A, PEER_2), (TOPIC_B, PEER_1)] {
        history.complete(
            &topic,
            &peer,
            CompletedSession {
                completed_ms: 10_000,
                sent: 5,
                received: 0,
                method: SyncMethod::Log,
            },
        );
    }

    history.note_local_writes(&TOPIC_A, 7);
    assert_eq!(history.record(&TOPIC_A, &PEER_1).unwrap().local_since, 7);
    assert_eq!(history.record(&TOPIC_A, &PEER_2).unwrap().local_since, 7);
    assert_eq!(history.record(&TOPIC_B, &PEER_1).unwrap().local_since, 0);

    // Saturating addition prevents u64 wrap-around.
    history.note_local_writes(&TOPIC_A, u64::MAX);
    assert_eq!(
        history.record(&TOPIC_A, &PEER_1).unwrap().local_since,
        u64::MAX
    );

    // Completing a session with PEER_1 resets only PEER_1's local_since.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 20_000,
            sent: 1,
            received: 0,
            method: SyncMethod::Range,
        },
    );
    assert_eq!(history.record(&TOPIC_A, &PEER_1).unwrap().local_since, 0);
    assert_eq!(
        history.record(&TOPIC_A, &PEER_2).unwrap().local_since,
        u64::MAX
    );
}

#[test]
fn lru_eviction_enforces_max_peers_cap_deterministically() {
    let mut history = SyncHistory::new();
    for i in 0..=MAX_PEERS_PER_HISTORY {
        let mut peer = [0u8; 32];
        peer[..8].copy_from_slice(&(i as u64).to_be_bytes());
        history.complete(
            &TOPIC_A,
            &peer,
            CompletedSession {
                completed_ms: 1_000 + i as u64,
                sent: 1,
                received: 0,
                method: SyncMethod::Log,
            },
        );
    }
    assert_eq!(history.len(), MAX_PEERS_PER_HISTORY);

    // Peer 0 had the oldest last_completed_ms and must be evicted; newest survives.
    let oldest_peer = [0u8; 32];
    let mut newest_peer = [0u8; 32];
    newest_peer[..8].copy_from_slice(&(MAX_PEERS_PER_HISTORY as u64).to_be_bytes());
    assert_eq!(history.record(&TOPIC_A, &oldest_peer), None);
    assert!(history.record(&TOPIC_A, &newest_peer).is_some());
}

#[test]
fn postcard_roundtrip_rejects_trailing_bytes_truncation_and_unknown_version() {
    let mut history = SyncHistory::new();
    history.complete(
        &TOPIC_A,
        &PEER_1,
        CompletedSession {
            completed_ms: 123_456,
            sent: 3,
            received: 4,
            method: SyncMethod::Range,
        },
    );
    history.note_local_writes(&TOPIC_A, 2);

    let encoded = history.to_bytes().unwrap();
    let decoded = SyncHistory::from_bytes(&encoded).unwrap();
    assert_eq!(decoded, history);

    // Trailing bytes fail closed as Malformed.
    let mut with_trailing = encoded.clone();
    with_trailing.push(0x00);
    assert_eq!(
        SyncHistory::from_bytes(&with_trailing),
        Err(SyncHistoryError::Malformed)
    );

    // Truncated buffer fails closed as Malformed.
    assert_eq!(
        SyncHistory::from_bytes(&encoded[..encoded.len() - 1]),
        Err(SyncHistoryError::Malformed)
    );

    // Unsupported format version (first byte is version=1 -> mutate to 9).
    let mut bad_ver = encoded;
    bad_ver[0] = 9;
    assert_eq!(
        SyncHistory::from_bytes(&bad_ver),
        Err(SyncHistoryError::UnsupportedVersion(9))
    );
}
