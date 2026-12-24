//! Cross-module property-based tests for `profile_negotiation` and `rich_profile`
//! (Run 44, `20261224-021404`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiationError, QosTier, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, RICH_MAX_HZ, RICH_MIN_HZ, RichProfileError, RichReplicaEnvelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn qos_tier_and_sync_state_wire_bijection(raw in any::<u8>()) {
        match QosTier::from_wire(raw) {
            Some(tier) => {
                prop_assert_eq!(tier.wire(), raw);
                prop_assert_eq!(tier.priority_rank(), raw);
                prop_assert!(raw <= 3);
            }
            None => prop_assert!(raw > 3),
        }

        match SyncState::from_wire(raw) {
            Some(state) => {
                prop_assert_eq!(state.wire(), raw);
                prop_assert!(raw <= 2);
                let expected_badge = match state {
                    SyncState::Live => "",
                    SyncState::Stale => "~",
                    SyncState::OfflineAuthored => "*",
                };
                prop_assert_eq!(state.badge_suffix(), expected_badge);
            }
            None => prop_assert!(raw > 2),
        }
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_thin_profile_guards(
        room_a in "[a-z][a-z0-9_-]{1,16}",
        room_b in "[a-z][a-z0-9_-]{1,16}",
        extra_byte in any::<u8>(),
    ) {
        prop_assume!(room_a != room_b);

        let single = InterestScope::SingleRoom(room_a.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        let bytes = single.encode_canonical().unwrap();
        prop_assert_eq!(InterestScope::decode_canonical(&bytes).unwrap(), single);

        let mut trailing = bytes.clone();
        trailing.push(extra_byte);
        prop_assert_eq!(
            InterestScope::decode_canonical(&trailing),
            Err(NegotiationError::TrailingBytes(1))
        );

        let multi = InterestScope::Rooms(vec![room_a.clone(), room_b]);
        prop_assert!(matches!(
            multi.validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));
        prop_assert!(multi.validate_for_profile(WireProfile::Rich).is_ok());

        let dup = InterestScope::Rooms(vec![room_a.clone(), room_a]);
        prop_assert!(matches!(
            dup.validate_for_profile(WireProfile::Rich),
            Err(NegotiationError::InterestViolation(_))
        ));

        prop_assert!(matches!(
            InterestScope::Global.validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Server).is_ok());
    }

    #[test]
    fn interpolation_cadence_and_rich_replica_envelope_invariants(
        target_hz in 0_u16..120,
        tick_rate_hz in 0_u16..120,
        max_extrapolation_ms in 0_u16..1_000,
        jitter_buffer_frames in 0_u8..32,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let valid = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrapolation_ms <= MAX_EXTRAPOLATION_MS
            && (1..=MAX_JITTER_BUFFER_FRAMES).contains(&jitter_buffer_frames);

        prop_assert_eq!(cadence.validate().is_ok(), valid);
        if valid {
            let interval = cadence.frame_interval_ms();
            prop_assert!(interval > 0.0 && interval.is_finite());
        }
    }

    #[test]
    fn rich_replica_envelope_binds_blake3_and_rejects_tampering(
        room_id in "[a-z][a-z0-9_-]{1,16}",
        epoch in 0_u64..100,
        base_seq in 0_u64..1_000,
        delta_seq in 1_u64..100,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 30,
            max_extrapolation_ms: 150,
            jitter_buffer_frames: 3,
        };
        let mut env = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            base_seq + delta_seq,
            false,
            SyncState::Live,
            cadence,
            4,
            payload,
        )
        .unwrap();
        prop_assert!(env.validate().is_ok());

        // Flipping a payload byte breaks the BLAKE3 digest binding.
        env.payload[0] ^= 0xFF;
        prop_assert!(matches!(env.validate(), Err(RichProfileError::InvalidReplica(_))));
    }

    #[test]
    fn asset_descriptor_enforces_strict_https_and_mime_bounds(
        asset_id in "[a-z][a-z0-9_-]{1,20}",
        host in "[a-z]{3,10}\\.[a-z]{2,6}",
        path in "[a-z0-9/_-]{1,24}",
        digest in prop::array::uniform32(any::<u8>()),
        byte_len in 1_u64..1_000_000,
    ) {
        let good = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://{host}/{path}"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(good.validate().is_ok());

        let mut http_bad = good.clone();
        http_bad.url = format!("http://{host}/{path}");
        prop_assert!(matches!(http_bad.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut userinfo_bad = good.clone();
        userinfo_bad.url = format!("https://user@{host}/{path}");
        prop_assert!(matches!(userinfo_bad.validate(), Err(RichProfileError::InvalidAsset(_))));

        let mut oversized = good;
        oversized.byte_len = MAX_ASSET_BYTES + 1;
        prop_assert!(matches!(oversized.validate(), Err(RichProfileError::InvalidAsset(_))));
    }
}
