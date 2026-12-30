//! Property-based integration tests for the `rich_profile`, `thin_codec`, and
//! `old_bytes` wire-profile validation, frame round-trip, and legacy artifact
//! verification pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{OldBytesError, verify_record};
use id_sync::profile_negotiation::{QosTier, SyncState};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichReplicaEnvelope,
};
use id_sync::thin_codec::{
    THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn rich_profile_cadence_envelope_prefetch_and_asset_boundaries(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..=120,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 0u8..=MAX_JITTER_BUFFER_FRAMES,
        epoch in 0u64..1_000,
        base_seq in 0u64..1_000,
        seq_delta in 0u64..500,
        payload in prop::collection::vec(any::<u8>(), 0..256),
        asset_bytes in 1u64..=MAX_ASSET_BYTES,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval > 0.0 && interval <= 1000.0 / f64::from(RICH_MIN_HZ) + 1e-6);

        let bad_cadence = InterpolationCadence {
            target_hz: RICH_MIN_HZ - 1,
            ..cadence
        };
        prop_assert!(bad_cadence.validate().is_err());

        let env = RichReplicaEnvelope::new(
            "room-main".to_owned(),
            epoch,
            base_seq,
            base_seq + seq_delta,
            false,
            SyncState::Live,
            cadence,
            4,
            payload,
        )
        .unwrap();
        prop_assert_eq!(env.sync_state_enum(), Some(SyncState::Live));
        prop_assert!(RichMessage::Replica(env.clone()).validate().is_ok());

        // Corrupting payload_blake3 fails validation.
        let mut tampered = env;
        tampered.payload_blake3[0] ^= 0xFF;
        prop_assert!(tampered.validate().is_err());

        // PrefetchHint accepts bounded room/cabinet lists and rejects > MAX_PREFETCH_ROOMS.
        let ok_hint = PrefetchHint {
            room_ids: vec!["r1".to_owned(), "r2".to_owned()],
            cabinet_ids: vec!["c1".to_owned()],
            priority: 1,
        };
        prop_assert!(RichMessage::Prefetch(ok_hint).validate().is_ok());

        let too_many_rooms = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("r{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority: 0,
        };
        prop_assert!(too_many_rooms.validate().is_err());

        // AssetDescriptor accepts valid size and rejects > MAX_ASSET_BYTES.
        let ok_asset = AssetDescriptor {
            asset_id: "asset-1".to_owned(),
            blake3_digest: [0x11; 32],
            url: "https://cdn.example/a.bin".to_owned(),
            byte_len: asset_bytes,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(RichMessage::Asset(ok_asset.clone()).validate().is_ok());

        let huge_asset = AssetDescriptor {
            byte_len: MAX_ASSET_BYTES + 1,
            ..ok_asset
        };
        prop_assert!(huge_asset.validate().is_err());
    }

    #[test]
    fn thin_codec_roundtrips_subscribe_unsubscribe_and_forbids_bulk_backfill(
        sender in any::<[u8; 32]>(),
        stream_id in 0u64..10_000,
        sequence in 0u64..10_000,
        timestamp_ms in 0u64..1_000_000,
        token in prop::collection::vec(any::<u8>(), 0..=THIN_MAX_RESUME_TOKEN_BYTES),
    ) {
        let sub = ThinMessage::SubscribeRoom {
            room_id: "room-esp32".to_owned(),
            resume_token: Some(token),
        };
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::ControlCritical,
            SyncState::Live,
            &sub,
        )
        .unwrap();
        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(meta.qos, QosTier::ControlCritical);
        prop_assert_eq!(meta.sync_state, SyncState::Live);
        prop_assert_eq!(decoded, sub);

        // BulkBackfill QoS is forbidden on the thin profile.
        let unsub = ThinMessage::UnsubscribeRoom {
            room_id: "room-esp32".to_owned(),
        };
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            SyncState::Stale,
            &unsub,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));
    }

    #[test]
    fn old_bytes_verifies_legacy_artifact_and_tracks_derived_view_provenance(
        seed in any::<[u8; 32]>(),
        seq in 1u64..10_000,
        title in "[a-zA-Z0-9_-]{1,32}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let artifact = SignedArtifact::sign(
            &key,
            seq,
            "",
            "example.note",
            serde_json::json!({ "title": title }),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();

        let record = verify_record(&bytes, &ProfileDispatch::default()).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(record.digest(), blake3::hash(&bytes).as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        // The closure borrows the record's bytes (derive takes
        // FnOnce(RecordProfile, &[u8])), so the record must be bound
        // before deriving — a temporary record drops while borrowed.
        let record = record;
        let derived = record
            .derive::<usize, std::convert::Infallible>("byte-len", |_profile, raw| Ok(raw.len()))
            .unwrap();
        prop_assert!(derived.derived_from(&record));
        prop_assert_eq!(derived.view, bytes.len());
        prop_assert_eq!(derived.source_profile, RecordProfile::LegacyArtifactJson);

        // Empty input fails closed with an OldBytesError.
        let empty_err = verify_record(&[], &ProfileDispatch::default());
        prop_assert!(matches!(empty_err, Err(OldBytesError::Profile(_))));
    }
}
