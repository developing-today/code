//! Cross-module property-based tests for `bridge`, `bridge_http`, and `host`
//! (Refs #3818, #4406, #6520, #14644, #16360, #19800, #20206).

#![expect(clippy::expect_used)]

use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, HttpResponse, b02_snapshot_wire,
};
use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

proptest! {
    #[test]
    fn bridge_batch_encode_decode_roundtrip_and_limits(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..256), 0..16),
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);
        let decoded = decode_batch(&encoded, &limits).expect("decode_batch round-trips valid batch");
        prop_assert_eq!(decoded, events.clone());

        if !events.is_empty() {
            // Tighter max_batch_events must fail closed.
            let tight_events = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_events).is_err());

            // Truncating encoded batch must fail closed.
            if encoded.len() > 1 {
                prop_assert!(decode_batch(&encoded[..encoded.len() - 1], &limits).is_err());
            }
        }

        // Tighter max_batch_bytes must fail closed whenever encoded exceeds it.
        if encoded.len() > 4 {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: encoded.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
        }
    }

    #[test]
    fn bridge_auth_transcript_and_body_hash_determinism(
        binding_id in "[a-zA-Z0-9_-]{1,32}",
        nonce_hex in "[0-9a-f]{16,64}",
        context in "[a-zA-Z0-9/._-]{1,32}",
        body in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let digest = body_hash_hex(&body);
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(digest.clone(), body_hash_hex(&body));

        let empty_digest = body_hash_hex(&[]);
        prop_assert!(empty_digest.starts_with("af1349b9"));

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &digest);
        let text = String::from_utf8(transcript).expect("transcript is valid UTF-8");
        let lines: Vec<&str> = text.lines().collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_id.as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], digest.as_str());
    }

    #[test]
    fn bridge_http_response_header_lookup_is_case_insensitive(
        status in 100u16..600,
        key in "[a-z][a-z0-9-]{0,20}",
        val in "[a-zA-Z0-9._:/ -]{0,40}",
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let resp = HttpResponse {
            status,
            headers: vec![(key.clone(), val.clone())],
            body,
        };
        prop_assert_eq!(resp.header(&key), Some(val.as_str()));
        prop_assert_eq!(resp.header(&key.to_ascii_uppercase()), Some(val.as_str()));
        prop_assert_eq!(resp.header("x-definitely-absent-header-r19"), None);
    }

    #[test]
    fn b02_snapshot_wire_and_publisher_enforce_ttl_and_sequence_bounds(
        binding_id in "[a-z0-9_-]{1,32}",
        sequence in 1u64..100_000,
        issued_at_ms in 0u64..1_000_000_000_000,
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        now_ms in any::<u64>(),
    ) {
        let expires_at_ms = issued_at_ms + ttl_ms;
        let wire = b02_snapshot_wire(&binding_id, &[], sequence, issued_at_ms, expires_at_ms)
            .expect("valid empty b02 snapshot encodes");
        prop_assert!(!wire.is_empty());

        // sequence == 0 must be rejected.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, expires_at_ms).is_err());

        // expires_at_ms <= issued_at_ms must be rejected.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], sequence, issued_at_ms, issued_at_ms).is_err());

        // ttl > B02_SNAPSHOT_MAX_TTL_MS must be rejected.
        prop_assert!(
            b02_snapshot_wire(
                &binding_id,
                &[],
                sequence,
                issued_at_ms,
                issued_at_ms + B02_SNAPSHOT_MAX_TTL_MS + 1,
            )
            .is_err()
        );

        let publisher = B02SnapshotPublisher::new(ttl_ms).expect("valid publisher ttl");
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);
        prop_assert!(publisher.refresh_due(now_ms));

        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + 1).is_err());
    }

    #[test]
    fn host_availability_and_envelope_received_semantics(applied in any::<bool>()) {
        let recv = if applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        let avail = Availability::Available(recv);
        let busy: Availability<EnvelopeReceived> = Availability::Busy;

        // Availability<T> has no Clone/PartialEq: assert by pattern instead.
        prop_assert!(matches!(avail, Availability::Available(r) if r == recv), "expected Available");
        prop_assert!(matches!(busy, Availability::Busy), "expected Busy");
        prop_assert!(!format!("{busy:?}").is_empty(), "condition must hold");
        prop_assert!(!format!("{recv:?}").is_empty(), "condition must hold");
    }
}
