//! Cloud HTTP idempotency cache scaling, concurrency guard, and observability
//! integration tests for `id_web::idempotency` covering ABNF key validation,
//! in-flight deduplication, fingerprint mismatch rejection, abort rollback,
//! and bounded FIFO eviction metrics.
//!
//! Refs #4410.

use id_web::idempotency::{
    BeginOutcome, IdempotencyKey, IdempotencyStore, KeyError, MAX_KEY_LENGTH, RecordedResponse,
};

#[test]
fn idempotency_key_parse_enforces_abnf_and_length_bounds() -> Result<(), KeyError> {
    assert_eq!(IdempotencyKey::parse(""), Err(KeyError::Empty));
    assert_eq!(
        IdempotencyKey::parse(&"k".repeat(MAX_KEY_LENGTH + 1)),
        Err(KeyError::TooLong)
    );
    assert_eq!(
        IdempotencyKey::parse("bad space"),
        Err(KeyError::InvalidCharacter)
    );
    assert_eq!(
        IdempotencyKey::parse("bad\nnewline"),
        Err(KeyError::InvalidCharacter)
    );

    let max_key = "a".repeat(MAX_KEY_LENGTH);
    let parsed = IdempotencyKey::parse(&max_key)?;
    assert_eq!(parsed.as_str(), max_key.as_str());
    Ok(())
}

#[test]
fn store_deduplicates_in_flight_replays_completed_and_rolls_back_aborts() -> Result<(), KeyError> {
    let mut store = IdempotencyStore::new(4);
    assert!(store.is_empty());
    assert_eq!(store.capacity(), 4);

    let k1 = IdempotencyKey::parse("req-001")?;
    let body_a = br#"{"op":"create","name":"alpha"}"#;
    let body_b = br#"{"op":"create","name":"beta"}"#;

    assert_eq!(
        store.begin("POST /worlds", &k1, body_a),
        BeginOutcome::Started
    );
    assert!(store.contains("POST /worlds", &k1));
    assert!(!store.contains("POST /blobs", &k1));
    assert_eq!(store.in_progress_count(), 1);
    assert_eq!(store.completed_count(), 0);

    // Concurrent duplicate while in-flight must not execute twice.
    assert_eq!(
        store.begin("POST /worlds", &k1, body_a),
        BeginOutcome::InProgress
    );

    // Different body under same key triggers fingerprint mismatch.
    assert_eq!(
        store.begin("POST /worlds", &k1, body_b),
        BeginOutcome::FingerprintMismatch
    );

    // Complete records response and replays on subsequent retries.
    assert!(store.complete("POST /worlds", &k1, 201, b"created".to_vec()));
    assert!(!store.complete("POST /worlds", &k1, 201, b"duplicate".to_vec()));
    assert_eq!(store.in_progress_count(), 0);
    assert_eq!(store.completed_count(), 1);

    let replay = store.begin("POST /worlds", &k1, body_a);
    assert_eq!(
        replay,
        BeginOutcome::Replay(RecordedResponse {
            status: 201,
            body: b"created".to_vec(),
        })
    );
    if let BeginOutcome::Replay(resp) = replay {
        assert_eq!(resp.body_len(), 7);
    }

    // Abort on completed key returns false; abort on in-flight key frees slot.
    assert!(!store.abort("POST /worlds", &k1));

    let k2 = IdempotencyKey::parse("req-002")?;
    assert_eq!(
        store.begin("POST /worlds", &k2, body_b),
        BeginOutcome::Started
    );
    assert!(store.abort("POST /worlds", &k2));
    assert!(!store.contains("POST /worlds", &k2));
    assert_eq!(
        store.begin("POST /worlds", &k2, body_b),
        BeginOutcome::Started
    );

    let stats = store.stats();
    assert_eq!(stats.replays, 1);
    assert_eq!(stats.fingerprint_mismatches, 1);
    assert_eq!(stats.aborts, 1);
    Ok(())
}

#[test]
fn bounded_capacity_evicts_oldest_entries_and_tracks_eviction_count() -> Result<(), KeyError> {
    let mut store = IdempotencyStore::new(2);
    let k1 = IdempotencyKey::parse("evict-1")?;
    let k2 = IdempotencyKey::parse("evict-2")?;
    let k3 = IdempotencyKey::parse("evict-3")?;

    assert_eq!(store.begin("POST /x", &k1, b"1"), BeginOutcome::Started);
    assert!(store.complete("POST /x", &k1, 200, b"ok1".to_vec()));

    assert_eq!(store.begin("POST /x", &k2, b"2"), BeginOutcome::Started);
    assert!(store.complete("POST /x", &k2, 200, b"ok2".to_vec()));

    assert_eq!(store.begin("POST /x", &k3, b"3"), BeginOutcome::Started);
    assert_eq!(store.len(), 2);
    assert!(!store.contains("POST /x", &k1));
    assert!(store.contains("POST /x", &k2));
    assert!(store.contains("POST /x", &k3));
    assert_eq!(store.stats().evictions, 1);
    Ok(())
}
