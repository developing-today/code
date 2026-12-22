#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `chained_message`,
//! `wire_frame`, and `relay_ingest`.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, MAX_INLINE_CONTENT_BYTES, RelayRefusal,
    RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use id_sync::wire_frame::{
    FrameError, FrameKind, FrameV1, SCHEMA_MAJOR,
    carrier::{CarrierClass, unwrap, wrap},
};
use proptest::prelude::*;

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn prop_chained_message_wire_frame_carrier_roundtrip_and_hop_invariance(
        origin_seed in 1_u8..80,
        relay1_seed in 81_u8..150,
        relay2_seed in 151_u8..220,
        seq in 0_u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 0..128),
        carrier_idx in 0_u8..3,
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
        let relay1_key = SigningKey::from_bytes(&[relay1_seed; 32]);
        let relay2_key = SigningKey::from_bytes(&[relay2_seed; 32]);

        let env = ChainedEnvelope::signed(
            &origin_key,
            "group-audit",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            1_700_000_000,
        )
        .unwrap();
        let id_before = env.message_id().unwrap();
        prop_assert!(env.verify().is_ok());

        let mut relayed = RelayedMessage::new(env);
        let r1_hex = hex_of(&relay1_key.verifying_key().to_bytes());
        let r2_hex = hex_of(&relay2_key.verifying_key().to_bytes());

        relayed.append_hop(&relay1_key, 1_700_000_010).unwrap();
        relayed.append_hop(&relay2_key, 1_700_000_020).unwrap();

        // Appending hops must never alter the origin message_id.
        prop_assert_eq!(relayed.message_id().unwrap(), id_before.clone());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(chain_contains_relay(&relayed.hops, &r1_hex));
        prop_assert!(chain_contains_relay(&relayed.hops, &r2_hex));
        prop_assert!(check_hop_chain(&id_before, &relayed.hops, 4).is_ok());

        // Loop refusal if relay1 tries to re-relay; hop-cap refusal at max_hops == 2.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &r1_hex, 4),
            Some(RelayRefusal::LoopDetected)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "fresh-relay", 2),
            Some(RelayRefusal::MaxHopsExceeded)
        );

        // Wrap JSON-serialized RelayedMessage inside a canonical FrameV1 and carrier class.
        let json_bytes = serde_json::to_vec(&relayed).unwrap();
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Relayed.wire(),
            flags: 0,
            sender: relay2_key.verifying_key().to_bytes(),
            recipient: None,
            stream_id: 7,
            sequence: seq,
            timestamp_ms: 1_700_000_020,
            extensions: Vec::new(),
            payload: json_bytes,
        };
        let encoded_frame = frame.encode().unwrap();
        let class = match carrier_idx {
            0 => CarrierClass::Stream,
            1 => CarrierClass::Message,
            _ => CarrierClass::Text,
        };
        let unit = wrap(class, &encoded_frame).unwrap();
        let unwrapped = unwrap(class, &unit).unwrap();
        prop_assert_eq!(unwrapped.clone(), encoded_frame);

        let decoded_frame = FrameV1::decode(&unwrapped).unwrap();
        prop_assert_eq!(decoded_frame.endpoint_kind().unwrap(), FrameKind::Relayed);
        let decoded_relayed: RelayedMessage = serde_json::from_slice(&decoded_frame.payload).unwrap();
        prop_assert_eq!(decoded_relayed, relayed);
    }

    #[test]
    fn prop_dedupe_set_capacity_eviction_and_oversized_inline_refusal(
        cap in 1_usize..8,
        count in 1_usize..16,
    ) {
        let origin_key = SigningKey::from_bytes(&[55; 32]);
        let mut dedupe = DedupeSet::with_capacity(cap);

        let mut ids = Vec::new();
        for seq in 0..count {
            let env = ChainedEnvelope::signed(
                &origin_key,
                "grp",
                u64::try_from(seq).unwrap(),
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: vec![u8::try_from(seq % 250).unwrap_or(1)],
                },
                100 + u64::try_from(seq).unwrap(),
            )
            .unwrap();
            let mid = env.message_id().unwrap();
            prop_assert!(dedupe.observe(&env).unwrap());
            // Immediate duplicate returns false.
            prop_assert!(!dedupe.observe(&env).unwrap());
            ids.push(mid);
        }

        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert_eq!(dedupe.len(), count.min(cap));
        let expected_evicted = u64::try_from(count.saturating_sub(cap)).unwrap();
        prop_assert_eq!(dedupe.evicted(), expected_evicted);
        // Most recent ID must remain present.
        if let Some(last_id) = ids.last() {
            prop_assert!(dedupe.contains(last_id));
        }

        // Inline payload exceeding MAX_INLINE_CONTENT_BYTES must be rejected.
        let too_big = ChainedEnvelope::signed(
            &origin_key,
            "grp",
            999,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: vec![0_u8; MAX_INLINE_CONTENT_BYTES + 1],
            },
            200,
        );
        prop_assert!(too_big.is_err());

        // Reserved extension 0x0000 in FrameV1 must be rejected.
        let bad_frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Relayed.wire(),
            flags: 0,
            sender: [1; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![(0x0000, vec![1])],
            payload: Vec::new(),
        };
        prop_assert_eq!(bad_frame.encode(), Err(FrameError::ReservedExtension));
    }

    #[test]
    fn prop_relay_ingest_metrics_totals_conservation(
        forwarded in 0_u64..10_000,
        duplicates in 0_u64..10_000,
        decode_refused in 0_u64..10_000,
        boundary_refused in 0_u64..10_000,
        gate_refused in 0_u64..10_000,
    ) {
        let m = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        prop_assert_eq!(
            m.total_refused(),
            decode_refused + boundary_refused + gate_refused
        );
        prop_assert_eq!(
            m.total_received(),
            forwarded + duplicates + m.total_refused()
        );
    }
}
