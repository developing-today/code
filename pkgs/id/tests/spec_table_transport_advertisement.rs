//! Spec-derived test table for `id_core::transport_advertisement` (Refs #20793, #20785).
//!
//! Covers:
//! - Deterministic `canonical_bytes` sorted-key JSON layout and `AD_DOMAIN`
//!   prefix on `signing_bytes`.
//! - `ordered_transports` ascending priority order with stable tie handling.
//! - `SignedAdvertisement::verify` fail-closed error table (`SubjectMismatch`,
//!   `BadSubjectKey`, `BadSignatureEncoding`, `SignatureInvalid`, `TtlInvalid`).
//! - `select_freshest` freshness vs. degraded last-known-good, clock-skew
//!   boundary (`CLOCK_SKEW_SECONDS`), highest-sequence preference, and
//!   first-seen tie retention.
//! - `SequenceFile` monotonic persistence across restarts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    AD_DOMAIN, AdError, CLOCK_SKEW_SECONDS, MAX_TTL_SECONDS, SequenceFile, TransportAdvertisement,
    TransportEntry, TransportKind, select_freshest,
};

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn sample_entry(
    kind: TransportKind,
    endpoint: &str,
    priority: u32,
    broker: Option<&str>,
) -> TransportEntry {
    TransportEntry {
        kind,
        endpoint: endpoint.to_owned(),
        priority,
        broker: broker.map(str::to_owned),
    }
}

fn build_ad(
    key: &SigningKey,
    issued_at: u64,
    expires_at: u64,
    sequence: u64,
) -> TransportAdvertisement {
    TransportAdvertisement {
        subject: TransportAdvertisement::subject_for(&key.verifying_key()),
        transports: vec![
            sample_entry(TransportKind::Websocket, "https://ws.example/id", 30, None),
            sample_entry(TransportKind::Udp, "198.51.100.10:4433", 10, None),
            sample_entry(
                TransportKind::RelayUdp,
                "198.51.100.20:4433",
                10,
                Some("broker-fp-1"),
            ),
        ],
        issued_at,
        expires_at,
        sequence,
    }
}

#[test]
fn canonical_bytes_signing_prefix_and_ordered_transports() {
    let key = signing_key(0x71);
    let ad = build_ad(&key, 1000, 4600, 7);

    let canonical = ad.canonical_bytes();
    let Ok(canonical_str) = std::str::from_utf8(&canonical) else {
        panic!("canonical bytes must be valid UTF-8");
    };
    assert!(canonical_str.starts_with("{\"expires_at\":4600,\"issued_at\":1000,\"sequence\":7,"));
    assert!(canonical_str.contains("\"broker\":\"broker-fp-1\""));

    let signing = ad.signing_bytes();
    assert!(signing.starts_with(AD_DOMAIN));
    assert_eq!(&signing[AD_DOMAIN.len()..], canonical.as_slice());

    // Priority ascending, preserving input order on equal priority (10, 10, 30).
    let ordered = ad.ordered_transports();
    assert_eq!(ordered.len(), 3);
    assert_eq!(ordered[0].kind, TransportKind::Udp);
    assert_eq!(ordered[1].kind, TransportKind::RelayUdp);
    assert_eq!(ordered[2].kind, TransportKind::Websocket);
}

#[test]
fn verify_fail_closed_error_table() {
    let key = signing_key(0x72);
    let other_key = signing_key(0x73);
    let pinned = TransportAdvertisement::subject_for(&key.verifying_key());
    let other_pinned = TransportAdvertisement::subject_for(&other_key.verifying_key());

    // Valid at exact MAX_TTL_SECONDS boundary.
    let valid_max_ttl = build_ad(&key, 1000, 1000 + MAX_TTL_SECONDS, 1).sign(&key);
    assert_eq!(
        valid_max_ttl.verify(&pinned),
        Ok(&valid_max_ttl.advertisement)
    );

    // 1. SubjectMismatch.
    assert_eq!(
        valid_max_ttl.verify(&other_pinned),
        Err(AdError::SubjectMismatch)
    );

    // 2. BadSubjectKey (non-hex subject matched to pinned).
    let mut bad_subject = valid_max_ttl.clone();
    bad_subject.advertisement.subject = "not-a-hex-key".to_owned();
    assert_eq!(
        bad_subject.verify("not-a-hex-key"),
        Err(AdError::BadSubjectKey)
    );

    // 3. BadSignatureEncoding.
    let mut bad_sig_enc = valid_max_ttl.clone();
    bad_sig_enc.signature = "zz".to_owned();
    assert_eq!(
        bad_sig_enc.verify(&pinned),
        Err(AdError::BadSignatureEncoding)
    );

    // 4. SignatureInvalid (tampered sequence after signing).
    let mut tampered = valid_max_ttl.clone();
    tampered.advertisement.sequence = 999;
    assert_eq!(tampered.verify(&pinned), Err(AdError::SignatureInvalid));

    // 5. TtlInvalid (zero TTL and > MAX_TTL_SECONDS).
    let zero_ttl = build_ad(&key, 1000, 1000, 2).sign(&key);
    assert_eq!(zero_ttl.verify(&pinned), Err(AdError::TtlInvalid));

    let over_ttl = build_ad(&key, 1000, 1000 + MAX_TTL_SECONDS + 1, 3).sign(&key);
    assert_eq!(over_ttl.verify(&pinned), Err(AdError::TtlInvalid));
}

#[test]
fn select_freshest_priority_clock_skew_and_degraded_fallback_table() {
    let key = signing_key(0x74);
    let other_key = signing_key(0x75);
    let pinned = TransportAdvertisement::subject_for(&key.verifying_key());
    let now = 10_000;

    // Invalid ad (wrong key) with huge sequence is ignored completely.
    let forged = build_ad(&other_key, now, now + 3600, 999).sign(&other_key);
    // Expired ad with higher sequence than fresh ad.
    let expired_high = build_ad(&key, now - 4000, now - 100, 50).sign(&key);
    // Fresh ad within clock skew (+CLOCK_SKEW_SECONDS) with seq 10.
    let fresh_skew_ok = build_ad(&key, now + CLOCK_SKEW_SECONDS, now + 4000, 10).sign(&key);
    // Future ad past clock skew (+CLOCK_SKEW_SECONDS + 1) is NOT fresh (treated as stale).
    let future_past_skew = build_ad(&key, now + CLOCK_SKEW_SECONDS + 1, now + 4000, 99).sign(&key);

    // Fresh ad beats both expired high-seq and future-past-skew ads.
    let candidates1 = [
        forged.clone(),
        expired_high.clone(),
        future_past_skew,
        fresh_skew_ok.clone(),
    ];
    let Some(sel1) = select_freshest(&candidates1, &pinned, now) else {
        panic!("expected fresh selection");
    };
    assert!(!sel1.degraded);
    assert_eq!(sel1.advertisement.sequence, 10);

    // When only expired valid ads exist, highest sequence wins with degraded = true.
    let expired_low = build_ad(&key, now - 5000, now - 500, 20).sign(&key);
    let candidates2 = [forged.clone(), expired_low, expired_high];
    let Some(sel2) = select_freshest(&candidates2, &pinned, now) else {
        panic!("expected degraded fallback selection");
    };
    assert!(sel2.degraded);
    assert_eq!(sel2.advertisement.sequence, 50);

    // Same-sequence tie keeps the first seen advertisement.
    let mut rival = build_ad(&key, now, now + 3600, 10);
    rival.transports = vec![sample_entry(TransportKind::Tcp, "203.0.113.9:443", 1, None)];
    let rival_signed = rival.sign(&key);
    let candidates3 = [fresh_skew_ok, rival_signed];
    let Some(sel3) = select_freshest(&candidates3, &pinned, now) else {
        panic!("expected tie selection");
    };
    assert!(!sel3.degraded);
    assert_eq!(sel3.advertisement.transports.len(), 3);

    // Only invalid ads -> None.
    assert_eq!(select_freshest(&[forged], &pinned, now), None);
}

#[test]
fn sequence_file_monotonic_persistence_across_reopens() {
    let Ok(dir) = tempfile::tempdir() else {
        panic!("tempdir");
    };
    let path = dir.path().join("ad-seq.txt");

    let seq_a = SequenceFile::new(&path);
    assert_eq!(seq_a.last_issued().ok(), Some(0));
    assert_eq!(seq_a.next_sequence().ok(), Some(1));
    assert_eq!(seq_a.next_sequence().ok(), Some(2));
    assert_eq!(seq_a.last_issued().ok(), Some(2));

    // Re-opening the same path continues strictly monotonically.
    let seq_b = SequenceFile::new(&path);
    assert_eq!(seq_b.last_issued().ok(), Some(2));
    assert_eq!(seq_b.next_sequence().ok(), Some(3));
}
