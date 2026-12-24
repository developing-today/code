//! Property-based tests for `bridge`, `bridge_http`, and `host` batch codecs,
//! auth transcripts, B02 snapshot wire canonicalization, and host availability types.

use id_sync::bridge::{
    BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex, decode_batch,
    encode_batch,
};
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, HttpResponse, PullPosition, b02_snapshot_wire,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationSubject,
};
use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

fn arb_subject() -> impl Strategy<Value = RevocationSubject> {
    prop_oneof![
        prop::array::uniform32(any::<u8>()).prop_map(RevocationSubject::Key),
        "[a-z0-9_-]{3,16}".prop_map(RevocationSubject::Peer),
    ]
}

fn arb_valid_revocation() -> impl Strategy<Value = RevocationRecord> {
    (
        "[a-z0-9_-]{3,16}",
        arb_subject(),
        0_u64..100_000_u64,
        prop::option::of(1_u64..10_000_u64),
        arb_reason(),
        0_u64..100_000_u64,
    )
        .prop_map(
            |(record_id, subject, effective_from, delta, reason, recorded_at)| RevocationRecord {
                record_id,
                subject,
                effective_from,
                effective_until: delta.map(|d| effective_from.saturating_add(d)),
                reason,
                recorded_at,
            },
        )
}

proptest! {
    #[test]
    fn bridge_batch_encode_decode_roundtrips_and_enforces_bounds(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..128), 0..16),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);
        let decoded = match decode_batch(&encoded, &limits) {
            Ok(decoded) => decoded,
            Err(err) => return Err(TestCaseError::fail(format!("decode_batch failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &events);

        // Trailing bytes must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        // Truncating any non-empty wire batch must be rejected.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(decode_batch(truncated, &limits).is_err());

        // Tightening max_batch_events below len must fail.
        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());
        }

        // Tightening max_batch_bytes below encoded len must fail.
        let tight_bytes = BridgeLimits {
            max_batch_bytes: encoded.len() - 1,
            ..limits
        };
        prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
    }

    #[test]
    fn bridge_auth_transcript_and_body_hash_invariants(
        binding_id in "[a-z0-9_-]{3,20}",
        nonce_hex in "[a-f0-9]{16,32}",
        context in "[a-z0-9_-]{3,20}",
        body in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let hash = body_hash_hex(&body);
        prop_assert_eq!(hash.len(), 64);
        prop_assert!(hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        if body.is_empty() {
            prop_assert_eq!(
                hash.as_str(),
                "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
            );
        }

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &hash);
        let text = match String::from_utf8(transcript) {
            Ok(text) => text,
            Err(err) => return Err(TestCaseError::fail(format!("non-utf8 transcript: {err}"))),
        };
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_id.as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], hash.as_str());
    }

    #[test]
    fn bridge_wire_types_serde_and_pull_position_conversion(
        author in "[a-f0-9]{8,64}",
        next_seq in any::<u64>(),
        head in prop::option::of("[a-f0-9]{8,64}"),
        received in 0_u64..1000_u64,
        accepted in 0_u64..1000_u64,
        voided in 1_u64..100_u64,
    ) {
        let h = Head {
            author: author.clone(),
            next_seq,
            head,
        };
        let pos = PullPosition::from(&h);
        prop_assert_eq!(pos.author, author);
        prop_assert_eq!(pos.next_seq, next_seq);

        let withholding = Withholding {
            author: h.author.clone(),
            announced_next_seq: next_seq,
            announced_head: h.head.clone(),
            actual_next_seq: 0,
            undelivered: Vec::new(),
        };
        let w_json = match serde_json::to_vec(&withholding) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("serialize withholding: {err}"))),
        };
        let w_dec: Withholding = match serde_json::from_slice(&w_json) {
            Ok(dec) => dec,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize withholding: {err}"))),
        };
        prop_assert_eq!(w_dec, withholding);

        let summary = OutcomeSummary {
            received,
            accepted,
            voided,
            ..OutcomeSummary::default()
        };
        let s_json = match serde_json::to_vec(&summary) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("serialize summary: {err}"))),
        };
        let s_dec: OutcomeSummary = match serde_json::from_slice(&s_json) {
            Ok(dec) => dec,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize summary: {err}"))),
        };
        prop_assert_eq!(s_dec.received, received);
        prop_assert_eq!(s_dec.accepted, accepted);
        // `voided` is skip_serializing and defaults to 0 on wire decode.
        prop_assert_eq!(s_dec.voided, 0);
    }

    #[test]
    fn bridge_http_b02_snapshot_wire_and_publisher_bounds(
        binding_id in "[a-z0-9_-]{3,20}",
        records in prop::collection::vec(arb_valid_revocation(), 0..6),
        sequence in 1_u64..10_000_u64,
        issued_at_ms in 0_u64..1_000_000_000_u64,
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
        header_val in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let expires_at_ms = issued_at_ms.saturating_add(ttl_ms);
        let wire = match b02_snapshot_wire(
            &binding_id,
            &records,
            sequence,
            issued_at_ms,
            expires_at_ms,
        ) {
            Ok(wire) => wire,
            Err(err) => return Err(TestCaseError::fail(format!("b02_snapshot_wire failed: {err}"))),
        };

        let mut reversed = records.clone();
        reversed.reverse();
        let wire_rev = match b02_snapshot_wire(
            &binding_id,
            &reversed,
            sequence,
            issued_at_ms,
            expires_at_ms,
        ) {
            Ok(wire) => wire,
            Err(err) => return Err(TestCaseError::fail(format!("b02_snapshot_wire rev failed: {err}"))),
        };
        prop_assert_eq!(wire, wire_rev);

        // Sequence 0 and empty/over-bound TTL must be rejected.
        prop_assert!(b02_snapshot_wire(&binding_id, &records, 0, issued_at_ms, expires_at_ms).is_err());
        prop_assert!(b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, issued_at_ms).is_err());
        prop_assert!(
            b02_snapshot_wire(
                &binding_id,
                &records,
                sequence,
                issued_at_ms,
                issued_at_ms.saturating_add(B02_SNAPSHOT_MAX_TTL_MS).saturating_add(1),
            )
            .is_err()
        );

        // Publisher TTL bounds and pre-publish refresh_due invariant.
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS.saturating_add(1)).is_err());
        let publisher = match B02SnapshotPublisher::new(ttl_ms) {
            Ok(pub_) => pub_,
            Err(err) => return Err(TestCaseError::fail(format!("publisher new failed: {err}"))),
        };
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);
        prop_assert!(publisher.refresh_due(issued_at_ms));

        let resp = HttpResponse {
            status: 200,
            headers: vec![("X-Id-Bridge-Test".to_owned(), header_val.clone())],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("x-id-bridge-test"), Some(header_val.as_str()));
        prop_assert_eq!(resp.header("x-missing"), None);

        let avail = Availability::Available(EnvelopeReceived::Applied);
        prop_assert!(matches!(avail, Availability::Available(EnvelopeReceived::Applied)));
        let busy: Availability<EnvelopeReceived> = Availability::Busy;
        prop_assert!(matches!(busy, Availability::Busy));
    }
}
