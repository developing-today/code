//! Property-based tests for `id_sync::rich_profile`.
//!
//! Exercises `InterpolationCadence` bounds and frame intervals,
//! `RichReplicaEnvelope` construction, sequence ordering, sync-state decoding,
//! and BLAKE3 tamper rejection, `PrefetchHint` uniqueness/bounds/hygiene,
//! `AssetDescriptor` strict HTTPS URL/IPv6/port/percent-escape/MIME validation,
//! and `RichMessage::validate` delegation.

use id_sync::profile_negotiation::SyncState;
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ID_LEN, MAX_PREFETCH_ROOMS,
    PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, RichProfileError, RichReplicaEnvelope,
};
use proptest::prelude::*;

fn arb_valid_cadence() -> impl Strategy<Value = InterpolationCadence> {
    (
        RICH_MIN_HZ..=RICH_MAX_HZ,
        1_u16..=240_u16,
        0_u16..=MAX_EXTRAPOLATION_MS,
        1_u8..=MAX_JITTER_BUFFER_FRAMES,
    )
        .prop_map(
            |(target_hz, tick_rate_hz, max_extrapolation_ms, jitter_buffer_frames)| {
                InterpolationCadence {
                    target_hz,
                    tick_rate_hz,
                    max_extrapolation_ms,
                    jitter_buffer_frames,
                }
            },
        )
}

fn arb_valid_sync_state() -> impl Strategy<Value = SyncState> {
    any::<u8>().prop_filter_map("valid SyncState wire byte", SyncState::from_wire)
}

fn arb_invalid_sync_state_byte() -> impl Strategy<Value = u8> {
    any::<u8>().prop_filter("invalid SyncState wire byte", |&b| {
        SyncState::from_wire(b).is_none()
    })
}

fn arb_safe_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn arb_unique_ids(max_len: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(arb_safe_id(), 0..=max_len).prop_map(|ids| {
        let mut unique = Vec::new();
        for id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        unique
    })
}

fn arb_valid_mime() -> impl Strategy<Value = String> {
    ("[a-z][a-z0-9.+-]{0,12}", "[a-z][a-z0-9.+_\\-]{0,16}")
        .prop_map(|(ty, sub)| format!("{ty}/{sub}"))
}

fn arb_valid_https_url() -> impl Strategy<Value = String> {
    let dns = (
        "[a-z][a-z0-9-]{0,10}\\.example",
        prop::option::of(1_u16..=65535_u16),
        "[a-z0-9/_.-]{0,24}",
    )
        .prop_map(|(host, port, path)| match port {
            Some(p) => format!("https://{host}:{p}/{path}"),
            None => format!("https://{host}/{path}"),
        });
    let ipv6 =
        (prop::option::of(1_u16..=65535_u16), "[a-z0-9/_.-]{0,16}").prop_map(|(port, path)| {
            match port {
                Some(p) => format!("https://[2001:db8::1]:{p}/{path}"),
                None => format!("https://[2001:db8::1]/{path}"),
            }
        });
    prop_oneof![dns, ipv6]
}

fn arb_valid_asset() -> impl Strategy<Value = AssetDescriptor> {
    (
        arb_safe_id(),
        prop::array::uniform32(any::<u8>()),
        arb_valid_https_url(),
        1_u64..=MAX_ASSET_BYTES,
        arb_valid_mime(),
        any::<bool>(),
    )
        .prop_map(
            |(asset_id, blake3_digest, url, byte_len, content_type, immutable)| AssetDescriptor {
                asset_id,
                blake3_digest,
                url,
                byte_len,
                content_type,
                immutable,
            },
        )
}

proptest! {
    #[test]
    fn valid_interpolation_cadence_passes_and_interval_is_bounded(
        cadence in arb_valid_cadence(),
    ) {
        prop_assert_eq!(cadence.validate(), Ok(()));
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval.is_finite());
        prop_assert!(interval >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
        prop_assert!(interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);
    }

    #[test]
    fn out_of_range_interpolation_cadence_is_rejected(
        valid in arb_valid_cadence(),
        bad_hz in prop_oneof![0_u16..RICH_MIN_HZ, (RICH_MAX_HZ + 1)..=u16::MAX],
        bad_extrap in (MAX_EXTRAPOLATION_MS + 1)..=u16::MAX,
        bad_jitter in prop_oneof![Just(0_u8), (MAX_JITTER_BUFFER_FRAMES + 1)..=u8::MAX],
    ) {
        let mut c1 = valid;
        c1.target_hz = bad_hz;
        prop_assert!(matches!(c1.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c2 = valid;
        c2.tick_rate_hz = 0;
        prop_assert!(matches!(c2.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c3 = valid;
        c3.max_extrapolation_ms = bad_extrap;
        prop_assert!(matches!(c3.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c4 = valid;
        c4.jitter_buffer_frames = bad_jitter;
        prop_assert!(matches!(c4.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    #[test]
    fn replica_envelope_roundtrips_and_rejects_tamper_or_bad_sequence(
        room_id in arb_safe_id(),
        epoch in any::<u64>(),
        base_seq in 0_u64..=1_000_000_u64,
        delta_seq in 0_u64..=1_000_000_u64,
        is_snapshot in any::<bool>(),
        sync_state in arb_valid_sync_state(),
        bad_sync_byte in arb_invalid_sync_state_byte(),
        cadence in arb_valid_cadence(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        flip_idx in 0_usize..32_usize,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let head_seq = base_seq.saturating_add(delta_seq);
        let built = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload,
        );
        prop_assert!(built.is_ok());
        let Ok(env) = built else {
            return Ok(());
        };

        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        prop_assert_eq!(RichMessage::Replica(env.clone()).validate(), Ok(()));

        // Flipping any bit in payload_blake3 must fail validation.
        let mut tampered_digest = env.clone();
        if let Some(byte) = tampered_digest.payload_blake3.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        prop_assert!(matches!(
            tampered_digest.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // Invalid sync_state wire byte must fail validation.
        let mut bad_state = env.clone();
        bad_state.sync_state = bad_sync_byte;
        prop_assert!(matches!(
            bad_state.validate(),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // head_seq < base_seq must fail validation.
        if base_seq > 0 {
            let mut bad_seq = env;
            bad_seq.head_seq = base_seq.saturating_sub(1);
            prop_assert!(matches!(
                bad_seq.validate(),
                Err(RichProfileError::InvalidReplica(_))
            ));
        }
    }

    #[test]
    fn prefetch_hint_accepts_unique_bounded_ids_and_rejects_duplicates_or_overflow(
        room_ids in arb_unique_ids(MAX_PREFETCH_ROOMS),
        cabinet_ids in arb_unique_ids(16),
        priority in any::<u8>(),
        dup_id in arb_safe_id(),
    ) {
        let hint = PrefetchHint {
            room_ids: room_ids.clone(),
            cabinet_ids: cabinet_ids.clone(),
            priority,
        };
        prop_assert_eq!(hint.validate(), Ok(()));
        prop_assert_eq!(RichMessage::Prefetch(hint).validate(), Ok(()));

        // Duplicate room ID rejected.
        let dup_hint = PrefetchHint {
            room_ids: vec![dup_id.clone(), dup_id.clone()],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            dup_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Duplicate cabinet ID rejected.
        let dup_cab = PrefetchHint {
            room_ids: Vec::new(),
            cabinet_ids: vec![dup_id.clone(), dup_id],
            priority,
        };
        prop_assert!(matches!(
            dup_cab.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Empty or oversize ID rejected.
        let empty_hint = PrefetchHint {
            room_ids: vec![String::new()],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            empty_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        let oversize_hint = PrefetchHint {
            room_ids: vec!["a".repeat(MAX_PREFETCH_ID_LEN.saturating_add(1))],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            oversize_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Exceeding MAX_PREFETCH_ROOMS rejected.
        let too_many_rooms: Vec<String> = (0..=MAX_PREFETCH_ROOMS)
            .map(|i| format!("room-{i}"))
            .collect();
        let over_rooms = PrefetchHint {
            room_ids: too_many_rooms,
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            over_rooms.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Exceeding MAX_PREFETCH_CABINETS rejected.
        let too_many_cabs: Vec<String> = (0..=MAX_PREFETCH_CABINETS)
            .map(|i| format!("cab-{i}"))
            .collect();
        let over_cabs = PrefetchHint {
            room_ids: Vec::new(),
            cabinet_ids: too_many_cabs,
            priority,
        };
        prop_assert!(matches!(
            over_cabs.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));
    }

    #[test]
    fn asset_descriptor_accepts_valid_https_and_rejects_smuggling_and_bad_bounds(
        asset in arb_valid_asset(),
        escape_layers in 0_usize..=3_usize,
        bad_hex in prop_oneof![Just("00"), Just("0a"), Just("0A"), Just("0d"), Just("0D")],
        extra_bytes in 1_u64..=1024_u64,
    ) {
        prop_assert_eq!(asset.validate(), Ok(()));
        prop_assert_eq!(RichMessage::Asset(asset.clone()).validate(), Ok(()));

        // Downgraded http:// scheme rejected.
        let mut http_asset = asset.clone();
        http_asset.url = asset.url.replacen("https://", "http://", 1);
        prop_assert!(matches!(
            http_asset.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Multi-level percent-encoded CR/LF/NUL rejected.
        let mut smuggled = asset.clone();
        let encoded = format!("%{}{bad_hex}", "25".repeat(escape_layers));
        smuggled.url = format!("https://cdn.example/obj/{encoded}");
        prop_assert!(matches!(
            smuggled.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Userinfo in authority rejected.
        let mut userinfo = asset.clone();
        userinfo.url = "https://user@cdn.example/obj".to_owned();
        prop_assert!(matches!(
            userinfo.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Leading-zero port rejected.
        let mut zero_port = asset.clone();
        zero_port.url = "https://cdn.example:0443/obj".to_owned();
        prop_assert!(matches!(
            zero_port.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // Zero or oversize byte_len rejected.
        let mut zero_len = asset.clone();
        zero_len.byte_len = 0;
        prop_assert!(matches!(
            zero_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut over_len = asset.clone();
        over_len.byte_len = MAX_ASSET_BYTES.saturating_add(extra_bytes);
        prop_assert!(matches!(
            over_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        // MIME with parameters or extra slash rejected.
        let mut param_mime = asset.clone();
        param_mime.content_type = "application/octet-stream; charset=utf-8".to_owned();
        prop_assert!(matches!(
            param_mime.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut slash_mime = asset;
        slash_mime.content_type = "a/b/c".to_owned();
        prop_assert!(matches!(
            slash_mime.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }
}
