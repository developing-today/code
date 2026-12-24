//! Cross-module property-based tests for `wire_frame` and `serving_limits`
//! (Run 46, `20261224-041702`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    FetchCap, LimitsError, RATE_WINDOW_MS, RateLimiter, ServingRefusal, ShareServingLimits,
    plan_fetch,
};
use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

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

proptest! {
    #[test]
    fn frame_kind_wire_bijection_and_unassigned_rejection(
        kind in arb_frame_kind(),
        unassigned in 7_u16..=u16::MAX,
    ) {
        let wire = kind.wire();
        prop_assert_eq!(FrameKind::from_wire(wire), Some(kind));
        prop_assert_eq!(FrameKind::from_wire(unassigned), None);
    }

    #[test]
    fn frame_v1_encode_decode_carrier_roundtrip_and_error_guards(
        kind in arb_frame_kind(),
        minor in any::<u16>(),
        flags in any::<u8>(),
        sender in prop::array::uniform32(any::<u8>()),
        recipient in prop::option::of(prop::array::uniform32(any::<u8>())),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1_u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        extra_byte in any::<u8>(),
    ) {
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

        // Trailing bytes are rejected deterministically.
        let mut with_trailing = bytes.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(FrameV1::decode(&with_trailing), Err(FrameError::Trailing(1)));

        // Carrier wrap/unwrap round-trips across Stream, Message, and Text.
        for class in [CarrierClass::Stream, CarrierClass::Message, CarrierClass::Text] {
            let wrapped = carrier::wrap(class, &bytes).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &bytes);
        }

        // Reserved extension type 0x0000 is refused at encode time.
        let mut reserved_ext = frame.clone();
        reserved_ext.extensions = vec![(0, vec![1, 2, 3])];
        prop_assert_eq!(reserved_ext.encode(), Err(FrameError::ReservedExtension));

        // Unsupported major fails decode.
        let mut bad_major = frame;
        bad_major.major = SCHEMA_MAJOR + 1;
        let bad_bytes = bad_major.encode().unwrap();
        prop_assert_eq!(
            FrameV1::decode(&bad_bytes),
            Err(FrameError::UnsupportedMajor(SCHEMA_MAJOR + 1))
        );
    }

    #[test]
    fn carrier_registry_unknown_names_fail_closed(
        unknown in "[a-z]{9,18}",
    ) {
        prop_assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));
        prop_assert_eq!(carrier::security_tier_of("quic"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("wss"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("email"), Some(1));

        prop_assert_eq!(carrier::class_of(&unknown), None);
        prop_assert_eq!(carrier::security_tier_of(&unknown), None);
    }

    #[test]
    fn serving_limits_effective_clamps_and_validate_rejects_zeros(
        owner_objs in 1_u64..100_000,
        owner_bytes in 1_u64..500_000_000,
        owner_rpm in 1_u32..500,
        plat_objs in 1_u64..50_000,
        plat_bytes in 1_u64..200_000_000,
        plat_rpm in 1_u32..200,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let plat = ShareServingLimits {
            max_objects_per_fetch: plat_objs,
            max_bytes_per_fetch: plat_bytes,
            max_requests_per_minute: plat_rpm,
        };
        prop_assert!(owner.validate().is_ok());
        prop_assert!(plat.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&owner), &plat);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_objs.min(plat_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(plat_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(plat_rpm));

        let zero_objs = ShareServingLimits {
            max_objects_per_fetch: 0,
            ..plat
        };
        prop_assert_eq!(zero_objs.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));
    }

    #[test]
    fn plan_fetch_and_rate_limiter_enforce_caps_and_windows(
        sizes in prop::collection::vec(10_u64..500, 1..25),
        max_objs in 1_u64..10,
        max_bytes in 100_u64..2_000,
        max_rpm in 1_u32..8,
        start_ms in 100_000_u64..1_000_000_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: max_rpm,
        };

        let page = plan_fetch(&sizes, 0, &limits);
        prop_assert_eq!(page.start, 0);
        prop_assert!(page.objects >= 1);
        prop_assert!(page.objects <= max_objs);
        if page.objects > 1 {
            prop_assert!(page.bytes <= max_bytes);
        }
        if let Some(resume) = page.resume_from {
            prop_assert_eq!(resume, page.objects);
            prop_assert!(matches!(page.capped_by, Some(FetchCap::Objects | FetchCap::Bytes)));
        }

        // RateLimiter admits exactly max_rpm requests in one window, refuses next, resets after RATE_WINDOW_MS.
        let mut limiter = RateLimiter::new();
        for _ in 0..max_rpm {
            prop_assert!(limiter.check("share-a", "reader-1", &limits, start_ms).is_ok());
        }
        let refused = limiter.check("share-a", "reader-1", &limits, start_ms + 1);
        prop_assert!(matches!(refused, Err(ServingRefusal::RateLimited { .. })), "expected Err");

        // After window elapses, request succeeds again.
        prop_assert!(
            limiter
                .check("share-a", "reader-1", &limits, start_ms + RATE_WINDOW_MS)
                .is_ok()
        );
    }
}
