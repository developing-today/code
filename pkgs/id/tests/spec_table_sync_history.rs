//! Spec-derived test table: Sync History & Divergence Estimator (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/sync_history.rs` (#23010).
//!
//! - Unknown `(topic, peer)` pairs have no record, no estimated difference,
//!   `Estimate.difference == u64::MAX`, `last_completed_sync_ms == None`, and
//!   `choose` returns `SyncMethod::Log`.
//! - After one completed sync, `rate_per_hour_scaled` is `None` and
//!   `estimated_difference` returns `last_exchanged + local_since`.
//! - Subsequent completed syncs with positive intervals update
//!   `rate_per_hour_scaled` using an EWMA weighted by
//!   `RATE_WEIGHT_PER_THOUSAND` (300/1000) scaled by `RATE_SCALE` (1000), and
//!   `estimated_difference` computes `ceil(rate * elapsed / (HOUR_MS * RATE_SCALE))
//!   + local_since`.
//! - `note_local_writes` increments `local_since` only for peers on the given
//!   topic and resets to `0` on that peer's next `complete`.
//! - `SyncHistory` caps rows at `MAX_PEERS_PER_HISTORY` (4096), evicting the
//!   least recently synced row first, and round-trips via `to_bytes` /
//!   `from_bytes`, rejecting trailing bytes and unsupported versions.
//!
//! Coverage statement: covers `RATE_SCALE`, `RATE_WEIGHT_PER_THOUSAND`,
//! `MAX_PEERS_PER_HISTORY`, `CompletedSession`, `PeerSyncRecord`,
//! `SyncHistory::{new, record, len, is_empty, note_local_writes, complete,
//! estimated_difference, estimate, choose, to_bytes, from_bytes}`, and
//! `SyncHistoryError`. Does not cover network transport or on-disk storage.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::sync_history::{
    CompletedSession, Id32, MAX_PEERS_PER_HISTORY, RATE_SCALE, RATE_WEIGHT_PER_THOUSAND,
    SyncHistory, SyncHistoryError,
};
use id_core::sync_method::SyncMethod;

const HOUR_MS: u64 = 3_600_000;
const TOPIC_A: Id32 = [0x11; 32];
const TOPIC_B: Id32 = [0x22; 32];
const PEER_1: Id32 = [0x01; 32];
const PEER_2: Id32 = [0x02; 32];

const fn make_session(
    completed_ms: u64,
    sent: u64,
    received: u64,
    method: SyncMethod,
) -> CompletedSession {
    CompletedSession {
        completed_ms,
        sent,
        received,
        method,
    }
}

#[test]
fn unknown_peer_defaults_to_log_sync_and_no_difference() {
    assert_eq!(RATE_SCALE, 1_000);
    assert_eq!(RATE_WEIGHT_PER_THOUSAND, 300);
    assert_eq!(MAX_PEERS_PER_HISTORY, 4_096);

    let history = SyncHistory::new();
    assert!(history.is_empty());
    assert_eq!(history.len(), 0);
    assert!(history.record(&TOPIC_A, &PEER_1).is_none());
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, 10_000),
        None
    );

    let est = history.estimate(&TOPIC_A, &PEER_1, 1_000, 10_000);
    assert_eq!(est.chains, 1_000);
    assert_eq!(est.difference, u64::MAX);
    assert_eq!(est.last_completed_sync_ms, None);
    assert_eq!(
        history.choose(&TOPIC_A, &PEER_1, 1_000, 10_000),
        SyncMethod::Log
    );
}

#[test]
fn ewma_rate_and_ceiling_estimation_table() {
    let mut history = SyncHistory::new();

    // First session: no rate yet; estimated_difference falls back to last_exchanged.
    history.complete(&TOPIC_A, &PEER_1, make_session(0, 15, 25, SyncMethod::Log));
    assert_eq!(history.len(), 1);
    let rec1 = history.record(&TOPIC_A, &PEER_1).unwrap();
    assert_eq!(rec1.last_exchanged, 40);
    assert_eq!(rec1.rate_per_hour_scaled, None);
    assert_eq!(rec1.local_since, 0);
    assert_eq!(rec1.last_method, SyncMethod::Log);
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, 500),
        Some(40)
    );

    // Second session after 1 hour with 20 exchanged -> exact rate = 20 * RATE_SCALE.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS, 12, 8, SyncMethod::Range),
    );
    let rec2 = history.record(&TOPIC_A, &PEER_1).unwrap();
    assert_eq!(rec2.rate_per_hour_scaled, Some(20 * RATE_SCALE));
    assert_eq!(rec2.last_method, SyncMethod::Range);
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, HOUR_MS),
        Some(0)
    );
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, HOUR_MS + 1),
        Some(1)
    );
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, HOUR_MS * 4),
        Some(60)
    );

    // Zero-interval completion preserves the existing rate.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS, 5, 5, SyncMethod::Range),
    );
    assert_eq!(
        history
            .record(&TOPIC_A, &PEER_1)
            .unwrap()
            .rate_per_hour_scaled,
        Some(20 * RATE_SCALE)
    );

    // Third session after another hour with 0 exchanged blends with 300/1000 weight.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS * 2, 0, 0, SyncMethod::Range),
    );
    let expected_blended = (20 * RATE_SCALE * (1_000 - RATE_WEIGHT_PER_THOUSAND)) / 1_000;
    assert_eq!(
        history
            .record(&TOPIC_A, &PEER_1)
            .unwrap()
            .rate_per_hour_scaled,
        Some(expected_blended)
    );

    // Backwards timestamp yields None rate without panicking.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS, 3, 2, SyncMethod::Log),
    );
    assert_eq!(
        history
            .record(&TOPIC_A, &PEER_1)
            .unwrap()
            .rate_per_hour_scaled,
        None
    );
}

#[test]
fn local_writes_isolate_by_topic_and_reset_on_completion() {
    let mut history = SyncHistory::new();
    history.complete(&TOPIC_A, &PEER_1, make_session(0, 0, 0, SyncMethod::Log));
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS, 0, 0, SyncMethod::Range),
    );
    history.complete(&TOPIC_A, &PEER_2, make_session(0, 0, 0, SyncMethod::Log));
    history.complete(
        &TOPIC_A,
        &PEER_2,
        make_session(HOUR_MS, 0, 0, SyncMethod::Range),
    );
    history.complete(&TOPIC_B, &PEER_1, make_session(0, 0, 0, SyncMethod::Log));
    history.complete(
        &TOPIC_B,
        &PEER_1,
        make_session(HOUR_MS, 0, 0, SyncMethod::Range),
    );

    history.note_local_writes(&TOPIC_A, 9);
    history.note_local_writes(&TOPIC_B, 3);

    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_1, HOUR_MS * 3),
        Some(9)
    );
    assert_eq!(
        history.estimated_difference(&TOPIC_A, &PEER_2, HOUR_MS * 3),
        Some(9)
    );
    assert_eq!(
        history.estimated_difference(&TOPIC_B, &PEER_1, HOUR_MS * 3),
        Some(3)
    );

    // Completing sync with PEER_1 on TOPIC_A resets only that peer's local_since.
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS * 2, 9, 0, SyncMethod::Range),
    );
    assert_eq!(history.record(&TOPIC_A, &PEER_1).unwrap().local_since, 0);
    assert_eq!(history.record(&TOPIC_A, &PEER_2).unwrap().local_since, 9);
    assert_eq!(history.record(&TOPIC_B, &PEER_1).unwrap().local_since, 3);
}

#[test]
fn choose_switches_between_range_and_log_across_crossover() {
    let mut history = SyncHistory::new();
    history.complete(&TOPIC_A, &PEER_1, make_session(0, 0, 0, SyncMethod::Log));
    history.complete(
        &TOPIC_A,
        &PEER_1,
        make_session(HOUR_MS, 5, 5, SyncMethod::Log),
    );

    // 10 events/hour over 1,000 chains: 1 hour -> diff 10 (Range), 5 hours -> diff 50 (Log).
    assert_eq!(
        history.choose(&TOPIC_A, &PEER_1, 1_000, HOUR_MS * 2),
        SyncMethod::Range
    );
    assert_eq!(
        history.choose(&TOPIC_A, &PEER_1, 1_000, HOUR_MS * 6),
        SyncMethod::Log
    );
}

#[test]
fn eviction_bound_and_postcard_persistence_round_trip() {
    let mut history = SyncHistory::new();
    for idx in 0..(MAX_PEERS_PER_HISTORY + 2) {
        let mut peer = [0u8; 32];
        let idx_u64 = u64::try_from(idx).unwrap();
        peer[..8].copy_from_slice(&idx_u64.to_le_bytes());
        history.complete(
            &TOPIC_A,
            &peer,
            make_session(idx_u64 + 100, 1, 1, SyncMethod::Range),
        );
    }

    assert_eq!(history.len(), MAX_PEERS_PER_HISTORY);
    let mut oldest_0 = [0u8; 32];
    oldest_0[..8].copy_from_slice(&0u64.to_le_bytes());
    let mut oldest_1 = [0u8; 32];
    oldest_1[..8].copy_from_slice(&1u64.to_le_bytes());
    let mut kept_2 = [0u8; 32];
    kept_2[..8].copy_from_slice(&2u64.to_le_bytes());

    assert!(history.record(&TOPIC_A, &oldest_0).is_none());
    assert!(history.record(&TOPIC_A, &oldest_1).is_none());
    assert!(history.record(&TOPIC_A, &kept_2).is_some());

    // Postcard persistence round-trip.
    let bytes = history.to_bytes().unwrap();
    let restored = SyncHistory::from_bytes(&bytes).unwrap();
    assert_eq!(restored, history);

    // Empty bytes and trailing bytes -> Malformed.
    assert_eq!(
        SyncHistory::from_bytes(&[]),
        Err(SyncHistoryError::Malformed)
    );
    let mut trailing = bytes.clone();
    trailing.push(0x00);
    assert_eq!(
        SyncHistory::from_bytes(&trailing),
        Err(SyncHistoryError::Malformed)
    );

    // Unsupported version byte -> UnsupportedVersion.
    let mut future = bytes;
    future[0] = 2;
    assert_eq!(
        SyncHistory::from_bytes(&future),
        Err(SyncHistoryError::UnsupportedVersion(2))
    );
}
