//! Cross-carrier property-based tests for #5808 `FrameV1` canonical encoding
//! and all four Layer-1 carrier classes (`Stream`, `Message`, `Text`,
//! `IdBundle`) in `wire_frame` (Refs #5808, #21548, #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn frame_strategy() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        0u16..=6,
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=16)),
            0..=4,
        ),
        prop::collection::vec(any::<u8>(), 0..=64),
    )
        .prop_map(
            |(
                minor,
                kind,
                flags,
                sender,
                recipient,
                stream_id,
                sequence,
                timestamp_ms,
                extensions,
                payload,
            )| {
                FrameV1 {
                    major: SCHEMA_MAJOR,
                    minor,
                    kind,
                    flags,
                    sender,
                    recipient,
                    stream_id,
                    sequence,
                    timestamp_ms,
                    extensions,
                    payload,
                }
            },
        )
}

#[test]
fn carrier_registry_class_and_security_tier_invariants() {
    for name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
        assert!(
            carrier::class_of(name).is_some(),
            "registered carrier {name} must map to a CarrierClass"
        );
        let tier = carrier::security_tier_of(name).expect("registered carrier must have a tier");
        assert!(
            (1..=3).contains(&tier),
            "tier out of range for {name}: {tier}"
        );
    }
    assert_eq!(carrier::class_of("unknown-carrier"), None);
    assert_eq!(carrier::security_tier_of("unknown-carrier"), None);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// All four carrier classes (`Stream`, `Message`, `Text`, `IdBundle`) wrap
    /// and unwrap any valid `FrameV1` back to the exact canonical byte sequence
    /// without re-encoding or mutating a single bit.
    #[test]
    fn all_four_carrier_classes_preserve_exact_canonical_frame_bytes(frame in frame_strategy()) {
        let canonical = frame.encode().unwrap();
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &canonical).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &canonical);
            let decoded = FrameV1::decode(&unwrapped).unwrap();
            prop_assert_eq!(&decoded, &frame);
        }
    }

    /// `CarrierClass::Stream` rejects any truncation with `FrameError::Truncated`
    /// and any trailing bytes with `FrameError::Trailing(k)`.
    #[test]
    fn stream_carrier_rejects_truncation_and_trailing_bytes(
        frame in frame_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..=16),
        cut in 1usize..=8,
    ) {
        let canonical = frame.encode().unwrap();
        let wrapped = carrier::wrap(CarrierClass::Stream, &canonical).unwrap();

        let trunc_len = wrapped.len().saturating_sub(cut);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &wrapped[..trunc_len]),
            Err(FrameError::Truncated)
        );

        let mut extended = wrapped;
        extended.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &extended),
            Err(FrameError::Trailing(extra.len()))
        );
    }

    /// `FrameV1::endpoint_kind`, `FrameKind::from_wire`, and `FrameError::code`
    /// maintain exact bijective wire mappings and fail closed on unknown kinds
    /// and reserved extension `0x0000`.
    #[test]
    fn endpoint_kind_and_error_code_invariants(
        mut frame in frame_strategy(),
        raw_kind in any::<u16>(),
    ) {
        frame.kind = raw_kind;
        match FrameKind::from_wire(raw_kind) {
            Some(kind) => {
                prop_assert_eq!(kind.wire(), raw_kind);
                prop_assert_eq!(frame.endpoint_kind(), Ok(kind));
            }
            None => {
                let err = frame.endpoint_kind().unwrap_err();
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(raw_kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }

        frame.extensions.push((0x0000, vec![1, 2, 3]));
        let err = frame.encode().unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }
}
