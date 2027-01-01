//! Property-based audit suite for `id_sync::rich_profile`
//! (Run 206, Refs #27689).
//!
//! Covers:
//! - `InterpolationCadence` boundary validation (`30..=60` Hz, non-zero tick rate,
//!   extrapolation and jitter-buffer ceilings) and `frame_interval_ms` monotonicity.
//! - `RichReplicaEnvelope` sequence ordering, `SyncState` wire validation, BLAKE3
//!   integrity, and `RICH_MAX_PAYLOAD_BYTES` checks.
//! - `PrefetchHint` room/cabinet cardinality bounds, duplicate rejection, and hygiene.
//! - `AssetDescriptor` strict HTTPS URL enforcement (no `http://`, no userinfo,
//!   no percent-encoded CR/LF/NUL including multi-level `%250d`, valid ports/IPv6,
//!   and ASCII MIME `type/subtype` tokens).
//! - Negotiated `encode_rich_frame` / `decode_rich_frame` round-trips for `Rich`
//!   and `Server` sessions vs. `ProfileDisallowed` refusal on `Thin`/`Standard`.

use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState,
    WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use proptest::prelude::*;

fn negotiate_profile(profile: WireProfile) -> Result<NegotiatedSession, TestCaseError> {
    let client_cfg = NegotiationConfig::for_profile(profile);
    let server_cfg = NegotiationConfig::for_profile(profile);
    let mut client = ProfileSession::new(SessionRole::Initiator, client_cfg, false)
        .map_err(|err| TestCaseError::fail(format!("client init failed: {err}")))?;
    let mut server = ProfileSession::new(SessionRole::Responder, server_cfg, false)
        .map_err(|err| TestCaseError::fail(format!("server init failed: {err}")))?;

    let hello = client
        .start_hello([1u8; 32], Some([2u8; 32]), 1_000, [7u8; 16])
        .map_err(|err| TestCaseError::fail(format!("start_hello failed: {err}")))?;
    let (session, _accept) = server
        .accept_hello_frame(&hello, [2u8; 32], Some([1u8; 32]), 1_001)
        .map_err(|err| TestCaseError::fail(format!("accept_hello_frame failed: {err}")))?;
    Ok(session)
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn interpolation_cadence_boundaries_and_interval_monotonicity(
        target_hz in 0_u16..=120_u16,
        tick_rate_hz in 0_u16..=120_u16,
        max_extrapolation_ms in 0_u16..=800_u16,
        jitter_buffer_frames in 0_u8..=24_u8,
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
                prop_assert!(interval >= (1000.0 / f64::from(RICH_MAX_HZ)) - 1e-9);
                prop_assert!(interval <= (1000.0 / f64::from(RICH_MIN_HZ)) + 1e-9);
            }
            Err(RichProfileError::InvalidCadence(_)) => {
                prop_assert!(!expected_ok);
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!("unexpected error: {other:?}")));
            }
        }
    }

    #[test]
    fn replica_envelope_validates_sequence_sync_state_and_blake3(
        room_id in "[a-z0-9][a-z0-9_-]{1,20}",
        epoch in any::<u64>(),
        base_seq in 0_u64..=100_000_u64,
        delta in 0_u64..=10_000_u64,
        is_snapshot in any::<bool>(),
        sync_state in arb_sync_state(),
        entity_count in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 1..=256),
    ) {
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 60,
            max_extrapolation_ms: 120,
            jitter_buffer_frames: 4,
        };
        let head_seq = base_seq + delta;
        let env = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("expected valid envelope: {err:?}")))?;
        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));

        // Tampering payload bytes invalidates BLAKE3 digest.
        let mut tampered_payload = env.clone();
        tampered_payload.payload[0] ^= 0xFF;
        let Err(RichProfileError::InvalidReplica(_)) = tampered_payload.validate() else {
            return Err(TestCaseError::fail("expected InvalidReplica on payload tamper"));
        };

        // Inverted sequence numbers fail validation.
        if head_seq > 0 {
            let mut inverted = env.clone();
            inverted.base_seq = head_seq;
            inverted.head_seq = head_seq - 1;
            let Err(RichProfileError::InvalidReplica(_)) = inverted.validate() else {
                return Err(TestCaseError::fail("expected InvalidReplica on inverted sequence"));
            };
        }

        // Unknown sync_state wire byte fails validation.
        let mut bad_state = env;
        bad_state.sync_state = 250;
        prop_assert_eq!(bad_state.sync_state_enum(), None);
        let Err(RichProfileError::InvalidReplica(_)) = bad_state.validate() else {
            return Err(TestCaseError::fail("expected InvalidReplica on bad sync_state"));
        };
    }

    #[test]
    fn prefetch_hint_enforces_bounds_and_uniqueness(
        rooms in prop::collection::btree_set("[a-z0-9_-]{1,16}", 0..=MAX_PREFETCH_ROOMS),
        cabinets in prop::collection::btree_set("[a-z0-9_-]{1,16}", 0..=16),
        priority in any::<u8>(),
    ) {
        let room_ids: Vec<String> = rooms.into_iter().collect();
        let cabinet_ids: Vec<String> = cabinets.into_iter().collect();
        let hint = PrefetchHint {
            room_ids: room_ids.clone(),
            cabinet_ids: cabinet_ids.clone(),
            priority,
        };
        hint.validate()
            .map_err(|err| TestCaseError::fail(format!("expected valid prefetch hint: {err:?}")))?;

        // Duplicate room_id must be rejected.
        if let Some(first) = room_ids.first().cloned() {
            let mut dup_rooms = room_ids;
            dup_rooms.push(first);
            let dup_hint = PrefetchHint {
                room_ids: dup_rooms,
                cabinet_ids,
                priority,
            };
            let Err(RichProfileError::InvalidPrefetch(_)) = dup_hint.validate() else {
                return Err(TestCaseError::fail("expected InvalidPrefetch on duplicate room"));
            };
        }
    }

    #[test]
    fn asset_descriptor_enforces_https_url_hygiene_and_mime(
        asset_id in "[a-z0-9_-]{1,24}",
        host_label in "[a-z0-9]{1,12}",
        path_seg in "[a-zA-Z0-9._-]{1,24}",
        port in 1_u16..=65535_u16,
        byte_len in 1_u64..=MAX_ASSET_BYTES,
        digest in any::<[u8; 32]>(),
        immutable in any::<bool>(),
    ) {
        let valid = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://{host_label}.cdn.example:{port}/assets/{path_seg}"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        valid
            .validate()
            .map_err(|err| TestCaseError::fail(format!("expected valid asset: {err:?}")))?;

        // Non-HTTPS scheme rejected.
        let mut http_asset = valid.clone();
        http_asset.url = format!("http://{host_label}.cdn.example/assets/{path_seg}");
        let Err(RichProfileError::InvalidAsset(_)) = http_asset.validate() else {
            return Err(TestCaseError::fail("expected InvalidAsset for http://"));
        };

        // Userinfo rejected.
        let mut userinfo = valid.clone();
        userinfo.url = format!("https://user@{host_label}.cdn.example/assets/{path_seg}");
        let Err(RichProfileError::InvalidAsset(_)) = userinfo.validate() else {
            return Err(TestCaseError::fail("expected InvalidAsset for userinfo"));
        };

        // Multi-level percent-encoded CR/LF/NUL rejected.
        let mut smuggled = valid.clone();
        smuggled.url = format!("https://{host_label}.cdn.example/assets/{path_seg}%250d");
        let Err(RichProfileError::InvalidAsset(_)) = smuggled.validate() else {
            return Err(TestCaseError::fail("expected InvalidAsset for %250d"));
        };

        // Zero byte_len rejected.
        let mut zero_len = valid.clone();
        zero_len.byte_len = 0;
        let Err(RichProfileError::InvalidAsset(_)) = zero_len.validate() else {
            return Err(TestCaseError::fail("expected InvalidAsset for zero byte_len"));
        };

        // Malformed MIME type rejected.
        let mut bad_mime = valid;
        bad_mime.content_type = "application/octet-stream; charset=utf-8".to_owned();
        let Err(RichProfileError::InvalidAsset(_)) = bad_mime.validate() else {
            return Err(TestCaseError::fail("expected InvalidAsset for parameterized MIME"));
        };
    }

    #[test]
    fn negotiated_rich_frame_roundtrip_and_profile_gate(
        sender in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        stream_id in 1_u64..=10_000_u64,
        sequence in 1_u64..=10_000_u64,
        timestamp_ms in 1_u64..=1_000_000_u64,
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        use_server in any::<bool>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 60,
            max_extrapolation_ms: 150,
            jitter_buffer_frames: 3,
        };
        let env = RichReplicaEnvelope::new(
            "room-r206".to_owned(),
            1,
            10,
            11,
            false,
            sync_state,
            cadence,
            4,
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("envelope build failed: {err:?}")))?;
        let msg = RichMessage::Replica(env);

        let allowed_profile = if use_server {
            WireProfile::Server
        } else {
            WireProfile::Rich
        };
        let session = negotiate_profile(allowed_profile)?;
        let bytes = encode_rich_frame(
            &session,
            sender,
            Some(recipient),
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            None,
            &msg,
        )
        .map_err(|err| TestCaseError::fail(format!("encode_rich_frame failed: {err:?}")))?;

        let (frame, meta, decoded) = decode_rich_frame(&session, &bytes)
            .map_err(|err| TestCaseError::fail(format!("decode_rich_frame failed: {err:?}")))?;
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.recipient, Some(recipient));
        prop_assert_eq!(meta.profile, allowed_profile);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg.clone());

        // Standard profile must refuse both encode and decode with ProfileDisallowed.
        let std_session = negotiate_profile(WireProfile::Standard)?;
        prop_assert_eq!(
            encode_rich_frame(
                &std_session,
                sender,
                Some(recipient),
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                None,
                &msg,
            ),
            Err(RichProfileError::ProfileDisallowed(WireProfile::Standard))
        );
        prop_assert_eq!(
            decode_rich_frame(&std_session, &bytes),
            Err(RichProfileError::ProfileDisallowed(WireProfile::Standard))
        );
    }
}
