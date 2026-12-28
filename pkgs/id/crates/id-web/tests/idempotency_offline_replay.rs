//! Offline-replay verification tests for `id_web::idempotency`.
//!
//! Covers RFC visible-ASCII key validation, deterministic replay and body
//! fingerprint mismatch detection, cross-scope isolation, abort reclamation,
//! zero-capacity clamping, and FIFO eviction behavior under capacity pressure.

use axum::http::StatusCode;
use id_web::idempotency::{
    BeginOutcome, IdempotencyKey, IdempotencyStore, KeyError, MAX_KEY_LENGTH, RecordedResponse,
};

#[test]
fn idempotency_key_parse_enforces_visible_ascii_and_max_length_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    let min_key = IdempotencyKey::parse("!")?;
    assert_eq!(min_key.as_str(), "!");

    let max_raw = "k".repeat(MAX_KEY_LENGTH);
    let max_key = IdempotencyKey::parse(&max_raw)?;
    assert_eq!(max_key.as_str().len(), MAX_KEY_LENGTH);

    assert_eq!(IdempotencyKey::parse(""), Err(KeyError::Empty));

    let too_long = "k".repeat(MAX_KEY_LENGTH + 1);
    assert_eq!(
        IdempotencyKey::parse(&too_long),
        Err(KeyError::TooLong(MAX_KEY_LENGTH + 1))
    );

    assert_eq!(
        IdempotencyKey::parse("key with space"),
        Err(KeyError::InvalidCharacter)
    );
    assert_eq!(
        IdempotencyKey::parse("key\nnewline"),
        Err(KeyError::InvalidCharacter)
    );
    assert_eq!(
        IdempotencyKey::parse("key-\u{00E9}"),
        Err(KeyError::InvalidCharacter)
    );
    Ok(())
}

#[test]
fn idempotency_store_replay_and_fingerprint_mismatch_are_deterministic()
-> Result<(), Box<dyn std::error::Error>> {
    let mut store = IdempotencyStore::new(16);
    let key = IdempotencyKey::parse("req-2026-0001")?;
    let scope = "POST /api/v1/blobs";
    let body = br#"{"name":"doc.md","size":42}"#;
    let mutated_body = br#"{"name":"doc.md","size":43}"#;

    assert_eq!(store.begin(scope, &key, body), BeginOutcome::Started);
    assert_eq!(store.in_progress_count(), 1);
    assert_eq!(store.completed_count(), 0);

    // Concurrent retry with identical body observes InProgress; mutated body observes mismatch.
    assert_eq!(store.begin(scope, &key, body), BeginOutcome::InProgress);
    assert_eq!(
        store.begin(scope, &key, mutated_body),
        BeginOutcome::FingerprintMismatch
    );

    let completed = store.complete(scope, &key, StatusCode::CREATED, b"{\"id\":\"abc\"}".to_vec());
    assert!(completed);
    assert_eq!(store.in_progress_count(), 0);
    assert_eq!(store.completed_count(), 1);

    // Repeating complete on an already-completed key is a no-op and returns false.
    assert!(!store.complete(scope, &key, StatusCode::OK, b"overwrite".to_vec()));

    let expected = RecordedResponse {
        status: StatusCode::CREATED,
        body: b"{\"id\":\"abc\"}".to_vec(),
    };
    assert_eq!(expected.body_len(), 12);
    assert_eq!(
        store.begin(scope, &key, body),
        BeginOutcome::Replay(expected)
    );
    assert_eq!(
        store.begin(scope, &key, mutated_body),
        BeginOutcome::FingerprintMismatch
    );

    let stats = store.stats();
    assert_eq!(stats.started, 1);
    assert_eq!(stats.replays, 1);
    assert_eq!(stats.in_progress_rejections, 1);
    assert_eq!(stats.fingerprint_mismatches, 2);
    Ok(())
}

#[test]
fn idempotency_store_isolates_scopes_and_reclaims_aborted_keys()
-> Result<(), Box<dyn std::error::Error>> {
    let mut store = IdempotencyStore::new(8);
    let key = IdempotencyKey::parse("shared-client-key")?;
    let body = br#"{"op":"apply"}"#;

    assert_eq!(
        store.begin("POST /api/v1/a", &key, body),
        BeginOutcome::Started
    );
    assert_eq!(
        store.begin("POST /api/v1/b", &key, body),
        BeginOutcome::Started
    );
    assert_eq!(store.len(), 2);

    // Aborting scope A reclaims only scope A; scope B stays in progress.
    assert!(store.abort("POST /api/v1/a", &key));
    assert!(!store.contains("POST /api/v1/a", &key));
    assert!(store.contains("POST /api/v1/b", &key));
    assert_eq!(
        store.begin("POST /api/v1/a", &key, body),
        BeginOutcome::Started
    );

    // Completing scope B locks it against abort.
    assert!(store.complete("POST /api/v1/b", &key, StatusCode::NO_CONTENT, Vec::new()));
    assert!(!store.abort("POST /api/v1/b", &key));
    assert_eq!(
        store.begin("POST /api/v1/b", &key, body),
        BeginOutcome::Replay(RecordedResponse {
            status: StatusCode::NO_CONTENT,
            body: Vec::new(),
        })
    );
    Ok(())
}

#[test]
fn idempotency_store_clamps_zero_capacity_and_evicts_oldest_deterministically()
-> Result<(), Box<dyn std::error::Error>> {
    let mut store = IdempotencyStore::new(0);
    assert_eq!(store.capacity(), 1);
    assert!(store.is_empty());

    let k1 = IdempotencyKey::parse("k-1")?;
    let k2 = IdempotencyKey::parse("k-2")?;
    assert_eq!(store.begin("POST /x", &k1, b"1"), BeginOutcome::Started);
    assert!(store.complete("POST /x", &k1, StatusCode::OK, b"r1".to_vec()));
    assert_eq!(store.begin("POST /x", &k2, b"2"), BeginOutcome::Started);

    assert_eq!(store.len(), 1);
    assert!(!store.contains("POST /x", &k1));
    assert!(store.contains("POST /x", &k2));
    assert_eq!(store.stats().evictions, 1);
    Ok(())
}

#[test]
fn idempotency_store_fifo_eviction_can_displace_in_progress_entry_under_pressure()
-> Result<(), Box<dyn std::error::Error>> {
    let mut store = IdempotencyStore::new(2);
    let inflight = IdempotencyKey::parse("inflight-1")?;
    let noise_a = IdempotencyKey::parse("noise-a")?;
    let noise_b = IdempotencyKey::parse("noise-b")?;

    assert_eq!(
        store.begin("POST /mutate", &inflight, b"payload"),
        BeginOutcome::Started
    );
    assert_eq!(
        store.begin("POST /mutate", &noise_a, b"a"),
        BeginOutcome::Started
    );
    assert_eq!(
        store.begin("POST /mutate", &noise_b, b"b"),
        BeginOutcome::Started
    );

    // Current FIFO eviction displaces the oldest key even while InProgress.
    assert!(!store.contains("POST /mutate", &inflight));
    assert!(!store.complete("POST /mutate", &inflight, StatusCode::OK, b"done".to_vec()));
    assert_eq!(store.stats().evictions, 1);
    Ok(())
}
