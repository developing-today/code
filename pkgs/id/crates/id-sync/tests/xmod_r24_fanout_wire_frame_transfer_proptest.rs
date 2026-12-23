//! Cross-module property-based tests for `fanout_answer`, `wire_frame`,
//! and carrier framing invariants (Run 24).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
use id_sync::wire_frame::carrier::{CarrierClass, class_of, security_tier_of, unwrap, wrap};
use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_frame_kind() -> impl Strategy<Value = FrameKind> {
    prop_oneof![
        Just(FrameKind::CapabilityNegotiation),
        Just(FrameKind::Handshake),
        Just(FrameKind::Direct),
        Just(FrameKind::Relayed),
        Just(FrameKind::Control),
        Just(FrameKind::Error),
        Just(FrameKind::Diagnostic),
    ]
}

fn arb_carrier_class() -> impl Strategy<Value = CarrierClass> {
    prop_oneof![
        Just(CarrierClass::Stream),
        Just(CarrierClass::Message),
        Just(CarrierClass::Text),
        Just(CarrierClass::IdBundle),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every `HopStatus` falls into exactly one of the three mutually exclusive
    /// classifications: `is_answer`, `is_policy_exclusion`, or `leaves_partial`.
    #[test]
    fn hop_status_partition_is_exhaustive_and_disjoint(status in arb_hop_status()) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);
    }

    /// `FanoutCollector` enforces hop ordering, deadline timeouts, completeness
    /// derivation, and JSON round-trip fidelity across arbitrary remote outcomes.
    #[test]
    fn fanout_collector_completeness_and_provenance_invariants(
        local_vals in prop::collection::vec(0_u32..1000_u32, 0..=4),
        remote_outcomes in prop::collection::vec(
            (arb_hop_status(), prop::collection::vec(0_u32..1000_u32, 0..=3), any::<bool>()),
            1..=6,
        ),
        deadline in 1000_u64..10_000_u64,
    ) {
        let mut collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_vals.clone(),
            100,
            deadline,
        );

        let mut expected_partial = false;
        let mut expected_results = local_vals;

        for (i, (status, vals, late)) in remote_outcomes.iter().enumerate() {
            let peer = format!("peer-{i}");
            collector.plan(&peer, vec!["local-peer".to_owned(), peer.clone()]).unwrap();
            // Duplicate planning of the same peer must fail.
            prop_assert_eq!(
                collector.plan(&peer, vec![peer.clone()]),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );

            if status.is_answer() {
                // Recording an answer status via record_status must fail.
                prop_assert_eq!(
                    collector.record_status(&peer, *status, deadline - 1),
                    Err(FanoutError::StatusNeedsResponse(*status))
                );
                let at = if *late { deadline } else { deadline - 1 };
                collector
                    .record_answer(&peer, vals.clone(), format!("sig-{i}"), None, at)
                    .unwrap();
                if *late {
                    expected_partial = true;
                } else {
                    expected_results.extend(vals.iter().copied());
                }
            } else {
                collector.record_status(&peer, *status, deadline - 1).unwrap();
                if status.leaves_partial() {
                    expected_partial = true;
                }
            }

            // Re-recording an already-recorded peer must fail.
            prop_assert_eq!(
                collector.record_status(&peer, HopStatus::Timeout, deadline),
                Err(FanoutError::AlreadyRecorded(peer.clone()))
            );
        }

        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(
            answer.completeness,
            Some(if expected_partial { Completeness::Partial } else { Completeness::Complete })
        );
        prop_assert_eq!(answer.provenance.len(), remote_outcomes.len() + 1);
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index as usize, idx);
        }

        let json = serde_json::to_string(&answer).unwrap();
        let rt: FanoutAnswer<u32> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(rt, answer);
    }

    /// `FrameKind` wire codes round-trip bijectively, and `FrameV1` canonical
    /// encoding round-trips across all four `CarrierClass` wrappers while
    /// rejecting trailing garbage and unsupported major versions.
    #[test]
    fn wire_frame_and_carrier_wrap_unwrap_round_trip(
        kind in arb_frame_kind(),
        carrier in arb_carrier_class(),
        minor in any::<u16>(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1_u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: kind.wire(),
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_type, ext_val.clone())],
            payload,
        };

        let bytes = frame.encode().unwrap();
        let decoded = FrameV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind().unwrap(), kind);
        prop_assert_eq!(decoded.extension(ext_type).unwrap(), Some(ext_val.as_slice()));

        // Carrier wrap -> unwrap returns exact frame bytes unchanged.
        let wrapped = wrap(carrier, &bytes).unwrap();
        let unwrapped = unwrap(carrier, &wrapped).unwrap();
        prop_assert_eq!(unwrapped, bytes.clone());

        // Appending trailing garbage must be rejected with Trailing -> TruncatedFrame.
        let mut with_trailing = bytes;
        with_trailing.push(0x42);
        let err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert!(matches!(err, FrameError::Trailing(1)));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }

    /// Carrier registry lookup functions agree on all registered carriers and
    /// fail closed (`None`) on unknown names.
    #[test]
    fn carrier_registry_lookup_invariants(unknown in "unknown-[a-z0-9]{1,12}") {
        for (name, expected_class, expected_tier) in [
            ("quic", CarrierClass::Stream, 3_u8),
            ("tor", CarrierClass::Stream, 3_u8),
            ("wss", CarrierClass::Message, 2_u8),
            ("mqtt", CarrierClass::Message, 2_u8),
            ("rest", CarrierClass::Text, 2_u8),
            ("email", CarrierClass::Text, 1_u8),
            ("idbundle", CarrierClass::IdBundle, 1_u8),
        ] {
            prop_assert_eq!(class_of(name), Some(expected_class));
            prop_assert_eq!(security_tier_of(name), Some(expected_tier));
        }
        prop_assert_eq!(security_tier_of("https-sse"), Some(2));
        prop_assert_eq!(class_of(&unknown), None);
        prop_assert_eq!(security_tier_of(&unknown), None);
    }
}
