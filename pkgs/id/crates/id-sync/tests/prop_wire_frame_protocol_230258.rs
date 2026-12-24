//! Property-based tests for `wire_frame`, `wire_frame::carrier`, and `protocol`
//! (`id-sync` audit batch 20261222-230258, Rank 1).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use id_sync::protocol::{MatchKind, WireTag, decode_meta_exact, match_kind};
use id_sync::wire_frame::carrier::{CarrierClass, class_of, security_tier_of, unwrap, wrap};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    proptest::collection::vec(
        (
            1u16..=u16::MAX,
            proptest::collection::vec(any::<u8>(), 0..32),
        ),
        0..6,
    )
}

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        proptest::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_extensions(),
        proptest::collection::vec(any::<u8>(), 0..256),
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
            )| FrameV1 {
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
            },
        )
}

proptest! {
    #[test]
    fn frame_v1_canonical_roundtrip_and_trailing_rejection(
        frame in arb_frame(),
        extra in proptest::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = frame.encode().expect("valid frame encodes");
        let decoded = FrameV1::decode(&encoded).expect("canonical frame decodes");
        prop_assert_eq!(decoded, frame);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        let err = FrameV1::decode(&with_trailing).expect_err("trailing bytes rejected");
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(err, FrameError::Trailing(extra.len()));

        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            let trunc_err = FrameV1::decode(truncated).expect_err("truncated frame rejected");
            prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_zero_and_unsupported_major(
        mut frame in arb_frame(),
        ext_val in proptest::collection::vec(any::<u8>(), 0..16),
        bad_major in (0u16..=u16::MAX).prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
    ) {
        let mut with_reserved = frame.clone();
        with_reserved.extensions.push((0, ext_val));
        let res_err = with_reserved.encode().expect_err("extension 0x0000 rejected");
        prop_assert_eq!(res_err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(res_err, FrameError::ReservedExtension);

        frame.major = bad_major;
        let bytes = frame.encode().expect("non-v1 major still encodes");
        let dec_err = FrameV1::decode(&bytes).expect_err("unsupported major rejected on decode");
        prop_assert_eq!(dec_err.code(), ErrorCode::UnsupportedVersion);
        prop_assert_eq!(dec_err, FrameError::UnsupportedMajor(bad_major));
    }

    #[test]
    fn frame_kind_wire_table_is_bijective_over_v1_range(raw in any::<u16>()) {
        match FrameKind::from_wire(raw) {
            Some(kind) => {
                prop_assert!(raw <= 6);
                prop_assert_eq!(kind.wire(), raw);
            }
            None => {
                prop_assert!(raw > 6);
            }
        }
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_canonical_frame_bytes(frame in arb_frame()) {
        let bytes = frame.encode().expect("frame encodes");
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap(class, &bytes).expect("carrier wrap succeeds");
            let unwrapped = unwrap(class, &wrapped).expect("carrier unwrap succeeds");
            prop_assert_eq!(unwrapped, bytes.as_slice());
        }
    }

    #[test]
    fn carrier_unknown_names_fail_closed(name in "[a-z0-9_-]{1,24}") {
        let known_class = matches!(
            name.as_str(),
            "quic" | "tor" | "wss" | "mqtt" | "rest" | "email" | "idbundle"
        );
        prop_assert_eq!(class_of(&name).is_some(), known_class);

        let known_tier = matches!(
            name.as_str(),
            "quic" | "tor" | "wss" | "mqtt" | "rest" | "https-sse" | "email" | "idbundle"
        );
        prop_assert_eq!(security_tier_of(&name).is_some(), known_tier);
    }

    #[test]
    fn protocol_match_kind_respects_priority_and_total_order(
        prefix in "[a-z]{0,8}",
        needle in "[a-z]{1,8}",
        suffix in "[a-z]{0,8}",
    ) {
        prop_assert_eq!(match_kind(&needle, &needle), Some(MatchKind::Exact));

        let with_suffix = format!("{needle}{suffix}");
        if suffix.is_empty() {
            prop_assert_eq!(match_kind(&with_suffix, &needle), Some(MatchKind::Exact));
        } else {
            prop_assert_eq!(match_kind(&with_suffix, &needle), Some(MatchKind::Prefix));
        }

        let wrapped = format!("{prefix}{needle}{suffix}");
        let kind = match_kind(&wrapped, &needle);
        prop_assert!(kind.is_some());
        if !prefix.is_empty() && !wrapped.starts_with(&needle) {
            prop_assert_eq!(kind, Some(MatchKind::Contains));
        }
        prop_assert!(MatchKind::Exact < MatchKind::Prefix);
        prop_assert!(MatchKind::Prefix < MatchKind::Contains);
    }

    #[test]
    fn protocol_decode_meta_exact_rejects_trailing_bytes_and_preserves_wire_tag(
        variant_idx in 0u8..=2u8,
        trailing in proptest::collection::vec(any::<u8>(), 1..16),
        subject in ".*",
        key in ".*",
        value in proptest::option::of(".*"),
    ) {
        let ok: MatchKind = decode_meta_exact(&[variant_idx]).expect("exact postcard enum decodes");
        let expected = match variant_idx {
            0 => MatchKind::Exact,
            1 => MatchKind::Prefix,
            _ => MatchKind::Contains,
        };
        prop_assert_eq!(ok, expected);

        let mut padded = vec![variant_idx];
        padded.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MatchKind>(&padded).is_err());

        let tag = WireTag::from_strs(&subject, &key, value.as_deref());
        prop_assert_eq!(tag.subject, subject.as_bytes());
        prop_assert_eq!(tag.key, key.as_bytes());
        prop_assert_eq!(tag.value.as_deref(), value.as_deref().map(str::as_bytes));
    }
}

#[test]
fn frame_decode_rejects_oversized_before_parsing() {
    let oversized = vec![0u8; MAX_FRAME_BYTES + 1];
    let err = FrameV1::decode(&oversized).expect_err("oversized buffer rejected");
    assert_eq!(err, FrameError::Oversized(MAX_FRAME_BYTES + 1));
    assert_eq!(err.code(), ErrorCode::OversizedFrame);
}
