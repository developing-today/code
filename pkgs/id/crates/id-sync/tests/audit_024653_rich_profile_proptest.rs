#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::rich_profile`] (Run 118).
//!
//! Covers `InterpolationCadence` boundary validation and `frame_interval_ms`
//! monotonicity; `AssetDescriptor` strict HTTPS URL hygiene (multi-level `%25`
//! encoded CR/LF/NUL rejection, bracketed IPv6 and port validation, userinfo
//! and dot-only host refusal, and MIME token checks); `RichReplicaEnvelope`
//! sequence, `SyncState`, BLAKE3 tamper, and `RICH_MAX_PAYLOAD_BYTES` bounds;
//! and negotiated `encode_rich_frame` / `decode_rich_frame` profile gating,
//! capability-bit enforcement, non-zero flag refusal, and trailing-byte checks.
//!
//! Refs #27689.

use id_sync::profile_negotiation::{
    CAP_ASSET_DESCRIPTORS, CAP_PREFETCH_HINTS, FrameMetadata, NegotiatedSession, NegotiationConfig,
    NegotiationError, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, PrefetchHint, RICH_MAX_HZ, RICH_MAX_PAYLOAD_BYTES, RICH_MIN_HZ,
    RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::wire_frame::FrameKind;
use proptest::prelude::*;

fn negotiate_with_config(
    client_cfg: NegotiationConfig,
    server_cfg: NegotiationConfig,
) -> Result<NegotiatedSession, TestCaseError> {
    let mut client = ProfileSession::new(SessionRole::Initiator, client_cfg, false)
        .map_err(|err| TestCaseError::fail(format!("client init failed: {err}")))?;
    let mut server = ProfileSession::new(SessionRole::Responder, server_cfg, false)
        .map_err(|err| TestCaseError::fail(format!("server init failed: {err}")))?;

    let hello = client
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, [9u8; 16])
        .map_err(|err| TestCaseError::fail(format!("start_hello failed: {err}")))?;
    let (session, _accept) = server
        .accept_hello_frame(&hello, [2u8; 32], Some([1u8; 32]), 1_001)
        .map_err(|err| TestCaseError::fail(format!("accept_hello_frame failed: {err}")))?;
    Ok(session)
}

fn valid_cadence() -> InterpolationCadence {
    InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 60,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 4,
    }
}

proptest! {
    #[test]
    fn cadence_boundary_and_frame_interval_invariants(
        target_hz in 0u16..=120,
        tick_rate_hz in 0u16..=240,
        max_extrapolation_ms in 0u16..=1000,
        jitter_buffer_frames in 0u8..=32,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let expected_ok = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrapolation_ms <= MAX_EXTRAPOLATION_MS
            && (1..=MAX_JITTER_BUFFER_FRAMES).contains(&jitter_buffer_frames);

        match cadence.validate() {
            Ok(()) => {
                prop_assert!(expected_ok);
                let interval = cadence.frame_interval_ms();
                prop_assert!(interval.is_finite());
                prop_assert!(interval >= 1000.0 / f64::from(RICH_MAX_HZ) - 1e-9);
                prop_assert!(interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-9);
            }
            Err(RichProfileError::InvalidCadence(_)) => {
                prop_assert!(!expected_ok);
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!("unexpected cadence error: {other}")));
            }
        }
    }

    #[test]
    fn asset_url_multi_level_percent_escape_ipv6_and_port_invariants(
        asset_id in "[a-z0-9_-]{1,24}",
        port in 1u16..=65535,
        byte_len in 1u64..=MAX_ASSET_BYTES,
        nest_levels in 0usize..=4,
        bad_code in prop_oneof![Just("00"), Just("0a"), Just("0A"), Just("0d"), Just("0D")],
        mime_ty in "[a-z0-9]{1,12}",
        mime_sub in "[a-z0-9.+-]{1,16}",
        digest in any::<[u8; 32]>(),
    ) {
        let valid_ipv6 = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://[2001:db8::1]:{port}/assets/{asset_id}.bin"),
            byte_len,
            content_type: format!("{mime_ty}/{mime_sub}"),
            immutable: true,
        };
        prop_assert_eq!(valid_ipv6.validate(), Ok(()));

        // Multi-level `%25`-encoded CR/LF/NUL must always be rejected.
        let nested_escape = format!("%{}{}", "25".repeat(nest_levels), bad_code);
        let mut injected = valid_ipv6.clone();
        injected.url = format!("https://cdn.example.com/a/{nested_escape}/b");
        prop_assert!(matches!(injected.validate(), Err(RichProfileError::InvalidAsset(_))));

        // Leading-zero port must be rejected.
        let mut leading_zero_port = valid_ipv6.clone();
        leading_zero_port.url = format!("https://cdn.example.com:0{port}/asset.bin");
        prop_assert!(matches!(leading_zero_port.validate(), Err(RichProfileError::InvalidAsset(_))));

        // Userinfo `@` in authority must be rejected.
        let mut userinfo = valid_ipv6.clone();
        userinfo.url = "https://user:pass@cdn.example.com/asset.bin".to_owned();
        prop_assert!(matches!(userinfo.validate(), Err(RichProfileError::InvalidAsset(_))));

        // Dot-only or empty-label host (`..`) must be rejected.
        let mut bad_host = valid_ipv6.clone();
        bad_host.url = "https://cdn..example.com/asset.bin".to_owned();
        prop_assert!(matches!(bad_host.validate(), Err(RichProfileError::InvalidAsset(_))));

        // MIME parameters (`; charset=...`) or extra `/` must be rejected.
        let mut bad_mime = valid_ipv6;
        bad_mime.content_type = format!("{mime_ty}/{mime_sub}; charset=utf-8");
        prop_assert!(matches!(bad_mime.validate(), Err(RichProfileError::InvalidAsset(_))));
    }

    #[test]
    fn rich_replica_tamper_sync_state_and_payload_bound_invariants(
        room_id in "room-[a-z0-9]{1,12}",
        epoch in any::<u64>(),
        base_seq in 0u64..100_000,
        delta_seq in 0u64..100_000,
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_byte in 0usize..32,
        bad_sync_byte in 3u8..=u8::MAX,
    ) {
        let head_seq = base_seq + delta_seq;
        let env = RichReplicaEnvelope::new(
            room_id.clone(),
            epoch,
            base_seq,
            head_seq,
            false,
            SyncState::Live,
            valid_cadence(),
            entity_count,
            payload.clone(),
        )
        .unwrap();
        prop_assert_eq!(env.sync_state_enum(), Some(SyncState::Live));
        prop_assert_eq!(env.validate(), Ok(()));

        // Corrupting a single bit of payload_blake3 must fail validation.
        let mut tampered = env.clone();
        tampered.payload_blake3[flip_byte] ^= 0x01;
        prop_assert!(matches!(tampered.validate(), Err(RichProfileError::InvalidReplica(_))));

        // Invalid sync_state wire byte must fail validation and decode as None.
        let mut bad_sync = env;
        bad_sync.sync_state = bad_sync_byte;
        prop_assert_eq!(bad_sync.sync_state_enum(), None);
        prop_assert!(matches!(bad_sync.validate(), Err(RichProfileError::InvalidReplica(_))));

        // head_seq < base_seq must be rejected by constructor.
        if base_seq > 0 {
            let rev = RichReplicaEnvelope::new(
                room_id,
                epoch,
                base_seq,
                base_seq - 1,
                false,
                SyncState::Stale,
                valid_cadence(),
                entity_count,
                payload,
            );
            prop_assert!(matches!(rev, Err(RichProfileError::InvalidReplica(_))));
        }
    }

    #[test]
    fn rich_frame_capability_gating_flags_and_trailing_bytes_invariants(
        room_id in "room-[a-z0-9]{1,10}",
        cab_id in "cab-[a-z0-9]{1,10}",
        priority in any::<u8>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        extra_tail in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let rich_session = negotiate_with_config(
            NegotiationConfig::for_profile(WireProfile::Rich),
            NegotiationConfig::for_profile(WireProfile::Rich),
        )?;
        let thin_session = negotiate_with_config(
            NegotiationConfig::for_profile(WireProfile::Thin),
            NegotiationConfig::for_profile(WireProfile::Thin),
        )?;

        let msg = RichMessage::Prefetch(PrefetchHint {
            room_ids: vec![room_id],
            cabinet_ids: vec![cab_id],
            priority,
        });

        // Thin profile cannot encode rich messages.
        let thin_err = encode_rich_frame(
            &thin_session,
            [1u8; 32],
            Some([2u8; 32]),
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        )
        .unwrap_err();
        prop_assert_eq!(thin_err, RichProfileError::ProfileDisallowed(WireProfile::Thin));

        // Rich session round-trips cleanly.
        let wire = encode_rich_frame(
            &rich_session,
            [1u8; 32],
            Some([2u8; 32]),
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::StateReliable,
            SyncState::OfflineAuthored,
            None,
            &msg,
        )
        .unwrap();
        let (frame, meta, decoded) = decode_rich_frame(&rich_session, &wire).unwrap();
        prop_assert_eq!(frame.flags, 0);
        prop_assert_eq!(meta.sync_state, SyncState::OfflineAuthored);
        prop_assert_eq!(decoded.clone(), msg);

        // Capability-stripped Rich session refuses Prefetch hints with FeatureDisallowed.
        let mut stripped_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
        stripped_cfg.capabilities &= !(CAP_PREFETCH_HINTS | CAP_ASSET_DESCRIPTORS);
        let stripped_session = negotiate_with_config(stripped_cfg.clone(), stripped_cfg)?;
        let cap_err = decode_rich_frame(&stripped_session, &wire).unwrap_err();
        prop_assert_eq!(
            cap_err,
            RichProfileError::Negotiation(NegotiationError::FeatureDisallowed {
                profile: WireProfile::Rich,
                feature: "prefetch_hints",
            })
        );

        // Non-zero flags in a rich frame must be rejected on decode.
        let meta_obj = FrameMetadata {
            profile: WireProfile::Rich,
            qos: QosTier::StateReliable,
            sync_state: SyncState::Live,
            interest: None,
        };
        let mut raw_payload = postcard::to_allocvec(&decoded).unwrap();
        let bad_flags_wire = rich_session
            .encode_frame(
                FrameKind::Direct,
                1,
                [1u8; 32],
                Some([2u8; 32]),
                stream_id,
                sequence,
                timestamp_ms,
                &meta_obj,
                Vec::new(),
                raw_payload.clone(),
            )
            .unwrap();
        prop_assert!(matches!(
            decode_rich_frame(&rich_session, &bad_flags_wire),
            Err(RichProfileError::InvalidReplica(_))
        ));

        // Trailing bytes after RichMessage payload must yield RichProfileError::Trailing.
        let tail_len = extra_tail.len();
        raw_payload.extend_from_slice(&extra_tail);
        let trailing_wire = rich_session
            .encode_frame(
                FrameKind::Direct,
                0,
                [1u8; 32],
                Some([2u8; 32]),
                stream_id,
                sequence,
                timestamp_ms,
                &meta_obj,
                Vec::new(),
                raw_payload,
            )
            .unwrap();
        prop_assert_eq!(
            decode_rich_frame(&rich_session, &trailing_wire),
            Err(RichProfileError::Trailing(tail_len))
        );
    }
}

#[test]
fn replica_payload_exceeding_rich_max_payload_bytes_is_rejected() {
    let oversized = vec![0u8; RICH_MAX_PAYLOAD_BYTES + 1];
    let err = RichReplicaEnvelope::new(
        "room-oversized".to_owned(),
        1,
        0,
        1,
        true,
        SyncState::Live,
        valid_cadence(),
        1,
        oversized,
    )
    .unwrap_err();
    assert!(matches!(err, RichProfileError::InvalidReplica(_)));
}
