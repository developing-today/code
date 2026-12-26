//! Property-based audit tests for `id_sync::wire_frame` (#5808, #21548).
//!
//! Covers canonical encode/decode invariants, non-minimal LEB128 varint
//! rejection (`FrameError::NonCanonical`), exact `MAX_FRAME_BYTES` cap
//! enforcement, reserved extension `0x0000` refusal at arbitrary positions,
//! duplicate-vs-unique extension lookup, relay pass-through vs. endpoint
//! `FrameKind` discrimination, byte-exact parity across all four
//! `CarrierClass` framings (`Stream`, `Message`, `Text`, `IdBundle`),
//! single-byte tamper rejection on `IdBundle` archives, and carrier registry
//! fail-closed behavior.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::carrier::{
    self, CarrierClass, IDBUNDLE_FRAME_ENTRY, IDBUNDLE_FRAME_MEDIA_TYPE,
};
use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=24)),
        0..=5,
    )
}

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_extensions(),
        prop::collection::vec(any::<u8>(), 0..=256),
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
    /// Any valid v1 frame round-trips through canonical encode/decode with
    /// identical bytes on re-encode, and relay decode accepts unassigned kinds
    /// while `endpoint_kind()` strictly partitions `0..=6` vs `7..=u16::MAX`.
    #[test]
    fn canonical_roundtrip_and_endpoint_kind_partition(frame in arb_frame()) {
        let encoded = frame.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&decoded, &frame);

        let reencoded = decoded.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(reencoded, encoded);

        match decoded.endpoint_kind() {
            Ok(known) => {
                prop_assert!(decoded.kind <= 6);
                prop_assert_eq!(known.wire(), decoded.kind);
                prop_assert_eq!(FrameKind::from_wire(decoded.kind), Some(known));
            }
            Err(err) => {
                prop_assert!(decoded.kind > 6);
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(decoded.kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
                prop_assert_eq!(FrameKind::from_wire(decoded.kind), None);
            }
        }
    }

    /// Replacing the canonical 1-byte LEB128 varint for `major == 1` (`0x01`)
    /// or `minor < 128` with a 2-byte non-minimal LEB128 spelling (`val | 0x80, 0x00`)
    /// must be rejected with `FrameError::NonCanonical`.
    #[test]
    fn non_minimal_varint_spellings_are_rejected(
        mut frame in arb_frame(),
        minor_low in 0_u8..128_u8,
        corrupt_minor in any::<bool>(),
    ) {
        frame.minor = u16::from(minor_low);
        let canonical = frame.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(canonical.len() >= 2);
        prop_assert_eq!(canonical[0], 0x01);
        prop_assert_eq!(canonical[1], minor_low);

        let mut non_canonical = Vec::with_capacity(canonical.len() + 1);
        if corrupt_minor {
            non_canonical.push(canonical[0]);
            non_canonical.push(minor_low | 0x80);
            non_canonical.push(0x00);
            non_canonical.extend_from_slice(&canonical[2..]);
        } else {
            non_canonical.push(0x01 | 0x80);
            non_canonical.push(0x00);
            non_canonical.extend_from_slice(&canonical[1..]);
        }

        let err = FrameV1::decode(&non_canonical)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected NonCanonical error"))?;
        prop_assert_eq!(err.clone(), FrameError::NonCanonical);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }

    /// Unsupported schema majors (`major != 1`), trailing bytes, and truncated
    /// prefixes each fail with their exact `FrameError` and `ErrorCode`.
    #[test]
    fn unsupported_major_trailing_and_truncation(
        mut frame in arb_frame(),
        bad_major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        trailing in prop::collection::vec(any::<u8>(), 1..=32),
        cut_ratio in 1_usize..=100_usize,
    ) {
        let valid = frame.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;

        // Trailing bytes
        let mut with_trailing = valid.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected Trailing error"))?;
        prop_assert_eq!(trailing_err.clone(), FrameError::Trailing(trailing.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);

        // Truncated prefix (strictly shorter than valid)
        let cut_len = (valid.len() - 1) * (cut_ratio - 1) / 100;
        let trunc_err = FrameV1::decode(&valid[..cut_len])
            .err()
            .ok_or_else(|| TestCaseError::fail("expected Truncated error"))?;
        prop_assert_eq!(trunc_err.clone(), FrameError::Truncated);
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);

        // Unsupported major
        frame.major = bad_major;
        let bad_major_bytes = frame.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;
        let major_err = FrameV1::decode(&bad_major_bytes)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected UnsupportedMajor error"))?;
        prop_assert_eq!(major_err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(major_err.code(), ErrorCode::UnsupportedVersion);
    }

    /// Extension type `0x0000` is reserved and rejected at any position in
    /// `extensions` during encode, while unique vs. duplicate non-zero extension
    /// lookups behave deterministically.
    #[test]
    fn extension_reserved_and_uniqueness_invariants(
        mut frame in arb_frame(),
        reserved_val in prop::collection::vec(any::<u8>(), 0..=16),
        insert_pos in 0_usize..=8_usize,
        dup_kind in 1_u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..=16),
        v2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        // Test duplicate lookup isolation on non-zero kind
        frame.extensions.retain(|(k, _)| *k != dup_kind);
        prop_assert_eq!(
            frame.extension(dup_kind).map_err(|err| TestCaseError::fail(err.to_string()))?,
            None
        );

        frame.extensions.push((dup_kind, v1.clone()));
        prop_assert_eq!(
            frame.extension(dup_kind).map_err(|err| TestCaseError::fail(err.to_string()))?,
            Some(v1.as_slice())
        );

        frame.extensions.push((dup_kind, v2));
        let dup_err = frame
            .extension(dup_kind)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected Malformed error on duplicate extension"))?;
        prop_assert!(matches!(dup_err, FrameError::Malformed(_)));
        prop_assert_eq!(dup_err.code(), ErrorCode::TruncatedFrame);

        // Reserved extension 0x0000 at any index must fail encode
        let idx = insert_pos.min(frame.extensions.len());
        frame.extensions.insert(idx, (0_u16, reserved_val));
        let res_err = frame
            .encode()
            .err()
            .ok_or_else(|| TestCaseError::fail("expected ReservedExtension error"))?;
        prop_assert_eq!(res_err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(res_err.code(), ErrorCode::TruncatedFrame);
    }

    /// All four `CarrierClass` framings (`Stream`, `Message`, `Text`, `IdBundle`)
    /// preserve canonical frame bytes identically, and single-byte mutation of an
    /// `IdBundle` unit fails closed on unwrap.
    #[test]
    fn all_carriers_preserve_exact_bytes_and_idbundle_rejects_tamper(
        frame in arb_frame(),
        tamper_idx in any::<usize>(),
        tamper_xor in 1_u8..=u8::MAX,
    ) {
        let bytes = frame.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &bytes)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            let unwrapped = carrier::unwrap(class, &wrapped)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            prop_assert_eq!(&unwrapped, &bytes);
        }

        // Single-byte tamper anywhere in the IDBUNDLE/1 archive must fail closed
        let mut bundle = carrier::wrap(CarrierClass::IdBundle, &bytes)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(!bundle.is_empty());
        let pos = tamper_idx % bundle.len();
        bundle[pos] ^= tamper_xor;
        prop_assert!(carrier::unwrap(CarrierClass::IdBundle, &bundle).is_err());
    }

    /// Stream and Text carrier boundary checks enforce exact framing:
    /// Stream rejects `< 4` bytes, over-cap length prefixes, short bodies, and
    /// trailing bytes; Text rejects padding `=` and non-URL-safe characters.
    #[test]
    fn stream_and_text_carrier_boundary_rejections(
        frame in arb_frame(),
        short_len in 0_usize..4_usize,
        extra in prop::collection::vec(any::<u8>(), 1..=16),
        over_delta in 1_u32..=1024_u32,
        bad_char in prop_oneof![Just(b'='), Just(b'+'), Just(b'/'), Just(b' '), Just(b'\n')],
    ) {
        let bytes = frame.encode().map_err(|err| TestCaseError::fail(err.to_string()))?;

        // Stream: < 4 bytes -> Truncated
        let stream_wrapped = carrier::wrap(CarrierClass::Stream, &bytes)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_wrapped[..short_len]),
            Err(FrameError::Truncated)
        );

        // Stream: trailing bytes -> Trailing(extra.len())
        let mut stream_trailing = stream_wrapped.clone();
        stream_trailing.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_trailing),
            Err(FrameError::Trailing(extra.len()))
        );

        // Stream: body shorter than declared length -> Truncated
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_wrapped[..stream_wrapped.len() - 1]),
            Err(FrameError::Truncated)
        );

        // Stream: declared length > MAX_FRAME_BYTES -> Oversized
        let over_cap = u32::try_from(MAX_FRAME_BYTES)
            .map_err(|err| TestCaseError::fail(err.to_string()))?
            .saturating_add(over_delta);
        let mut over_prefix = Vec::with_capacity(4);
        over_prefix.extend_from_slice(&over_cap.to_be_bytes());
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &over_prefix),
            Err(FrameError::Oversized(usize::try_from(over_cap).map_err(|err| TestCaseError::fail(err.to_string()))?))
        );

        // Text: appending padding or non-base64url char -> Malformed
        let mut text_bad = carrier::wrap(CarrierClass::Text, &bytes)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        text_bad.push(bad_char);
        let text_err = carrier::unwrap(CarrierClass::Text, &text_bad)
            .err()
            .ok_or_else(|| TestCaseError::fail("expected Malformed text error"))?;
        prop_assert!(matches!(text_err, FrameError::Malformed(_)));
        prop_assert_eq!(text_err.code(), ErrorCode::TruncatedFrame);
    }

    /// Unknown carrier names fail closed (`None`) in both `class_of` and
    /// `security_tier_of`.
    #[test]
    fn unknown_carrier_names_fail_closed(name in "[a-z0-9_-]{1,24}") {
        let known_classes = ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"];
        let known_tiers = [
            "quic",
            "tor",
            "wss",
            "mqtt",
            "rest",
            "https-sse",
            "email",
            "idbundle",
        ];

        if !known_classes.contains(&name.as_str()) {
            prop_assert_eq!(carrier::class_of(&name), None);
        }
        if !known_tiers.contains(&name.as_str()) {
            prop_assert_eq!(carrier::security_tier_of(&name), None);
        }
    }
}

#[test]
fn registry_flag_and_cap_invariants() {
    // Flag bits are distinct powers of two
    assert_eq!(FLAG_COMPRESSED & FLAG_ENCRYPTED, 0);
    assert_eq!(FLAG_COMPRESSED & FLAG_FRAGMENTED, 0);
    assert_eq!(FLAG_ENCRYPTED & FLAG_FRAGMENTED, 0);

    // IDBUNDLE constants are non-empty and match ID-ENV/1 contract
    assert_eq!(IDBUNDLE_FRAME_ENTRY, "id-env/1/frame.bin");
    assert_eq!(IDBUNDLE_FRAME_MEDIA_TYPE, "application/vnd.id-env.v1-frame");

    // Every carrier with a CarrierClass also has a registered security tier in 1..=3
    for name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
        assert!(carrier::class_of(name).is_some());
        let tier = carrier::security_tier_of(name);
        assert!(matches!(tier, Some(1..=3)));
    }
    assert_eq!(carrier::class_of("https-sse"), None);
    assert_eq!(carrier::security_tier_of("https-sse"), Some(2));

    // Exact over-cap rejection on decode and Message/Text/Stream wrap
    let oversized = vec![0_u8; MAX_FRAME_BYTES + 1];
    assert_eq!(
        FrameV1::decode(&oversized),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );
    assert_eq!(
        carrier::wrap(CarrierClass::Message, &oversized),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );
    assert_eq!(
        carrier::unwrap(CarrierClass::Message, &oversized),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );
    let oversized_text = vec![b'A'; MAX_FRAME_BYTES.div_ceil(3) * 4 + 1];
    assert_eq!(
        carrier::unwrap(CarrierClass::Text, &oversized_text),
        Err(FrameError::Oversized(oversized_text.len()))
    );
    assert_eq!(
        FrameError::OversizedCarrier {
            length: 10,
            limit: 5,
        }
        .code(),
        ErrorCode::OversizedFrame
    );
}
