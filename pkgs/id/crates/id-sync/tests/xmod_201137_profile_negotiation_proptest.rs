//! Cross-module property-based tests for `rich_profile`, `server_profile`, and
//! `profile_negotiation`.
//!
//! Producer batch `20261222-201137` (Rank 2).

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES,
    PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ, RichMessage, decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, FlowController, GpuCommitLedger, sign_gpu_commit, verify_gpu_commit,
};

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn profile_negotiation_wire_enums_and_handshake(
        raw in any::<u8>(),
        room in "[a-z0-9_-]{1,24}",
        sender in key_strategy(),
        responder in key_strategy(),
        nonce in prop::array::uniform16(any::<u8>()),
        ts in 1u64..1_000_000,
        profile_idx in 0usize..4,
    ) {
        // Wire enum round-trips and out-of-range rejection.
        let profiles = [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ];
        for p in profiles {
            prop_assert_eq!(WireProfile::from_wire(p.wire()), Some(p));
        }
        if raw > 3 {
            prop_assert_eq!(WireProfile::from_wire(raw), None);
            prop_assert_eq!(QosTier::from_wire(raw), None);
        }
        if raw > 2 {
            prop_assert_eq!(SyncState::from_wire(raw), None);
        }

        // InterestScope canonical round-trip and Thin-profile Global refusal.
        let single = InterestScope::SingleRoom(room);
        let encoded = single.encode_canonical().map_err(failed("encode scope"))?;
        prop_assert_eq!(InterestScope::decode_canonical(&encoded), Ok(single.clone()));
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());

        // Full initiator <-> responder handshake converges on identical session parameters.
        let chosen = profiles[profile_idx];
        let mut client = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(chosen),
            false,
        )
        .map_err(failed("client session"))?;
        let mut server = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        )
        .map_err(failed("server session"))?;

        let hello_frame = client
            .start_hello(sender, Some(responder), ts, nonce)
            .map_err(failed("start hello"))?;
        let hello_bytes = hello_frame.encode().map_err(failed("encode hello"))?;
        let (srv_sess, accept_frame) = server
            .accept_hello_bytes(&hello_bytes, responder, Some(sender), ts + 1)
            .map_err(failed("accept hello"))?;
        let accept_bytes = accept_frame.encode().map_err(failed("encode accept"))?;
        let cli_sess = client
            .handle_response_bytes(&accept_bytes)
            .map_err(failed("handle accept"))?;

        prop_assert_eq!(cli_sess.profile(), chosen);
        prop_assert_eq!(srv_sess.profile(), chosen);
        prop_assert_eq!(cli_sess.capabilities(), srv_sess.capabilities());
        prop_assert_eq!(cli_sess.max_frame_bytes(), srv_sess.max_frame_bytes());
        prop_assert_eq!(cli_sess.nonce(), nonce);
        prop_assert_eq!(srv_sess.nonce(), nonce);
    }

    #[test]
    fn rich_profile_validation_and_frame_roundtrip(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        extrap_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        asset_id in "[a-z0-9_-]{1,24}",
        digest in key_strategy(),
        byte_len in 1u64..1_000_000,
        sender in key_strategy(),
        responder in key_strategy(),
        nonce in prop::array::uniform16(any::<u8>()),
        room in "[a-z0-9_-]{1,20}",
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz: target_hz,
            max_extrapolation_ms: extrap_ms,
            jitter_buffer_frames: jitter,
        };
        prop_assert!(cadence.validate().is_ok());
        prop_assert!(cadence.frame_interval_ms() > 0.0);

        let mut bad_cadence = cadence.clone();
        bad_cadence.max_extrapolation_ms = MAX_EXTRAPOLATION_MS + 1;
        prop_assert!(bad_cadence.validate().is_err());

        let asset = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://cdn.example.com/assets/{asset_id}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(asset.validate().is_ok());

        let mut http_asset = asset.clone();
        http_asset.url = format!("http://cdn.example.com/assets/{asset_id}.bin");
        prop_assert!(http_asset.validate().is_err());

        let hint = PrefetchHint {
            room_ids: vec![room.clone()],
            cabinet_ids: vec!["cab-1".to_owned()],
            priority: 1,
        };
        prop_assert!(hint.validate().is_ok());

        // Negotiate a Rich session and round-trip a RichMessage::Asset frame.
        let mut client = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(WireProfile::Rich),
            false,
        )
        .map_err(failed("rich client"))?;
        let mut server = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        )
        .map_err(failed("server"))?;
        let hello = client
            .start_hello(sender, Some(responder), 100, nonce)
            .map_err(failed("hello"))?
            .encode()
            .map_err(failed("encode hello"))?;
        let (srv_sess, accept) = server
            .accept_hello_bytes(&hello, responder, Some(sender), 101)
            .map_err(failed("accept"))?;
        let cli_sess = client
            .handle_response_bytes(&accept.encode().map_err(failed("encode accept"))?)
            .map_err(failed("cli active"))?;

        let msg = RichMessage::Asset(asset);
        let frame = encode_rich_frame(
            &cli_sess,
            sender,
            Some(responder),
            1,
            1,
            102,
            QosTier::StateReliable,
            SyncState::Live,
            Some(InterestScope::SingleRoom(room)),
            &msg,
        )
        .map_err(failed("encode rich frame"))?;
        let (_frame, _meta, decoded) = decode_rich_frame(&srv_sess, &frame).map_err(failed("decode rich frame"))?;
        prop_assert_eq!(decoded, msg);
    }

    #[test]
    fn server_profile_flow_controller_and_gpu_commit_ledger(
        seed in key_strategy(),
        job_digest in key_strategy(),
        output_digest in key_strategy(),
        work_id in 1u64..100_000,
        base_epoch in 1u64..100,
        seq1 in 1u64..10_000,
        step in 1u64..1_000,
        stream_id in 1u64..10_000,
        initial in 100u64..10_000,
        grant in 1u64..5_000,
        consume in 1u64..100,
    ) {
        let max_window = initial.saturating_add(grant).saturating_add(1_000);
        let mut fc = FlowController::new(stream_id, initial, max_window).map_err(failed("flow controller"))?;
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert!(!fc.is_paused());

        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: grant,
            pause: false,
        })
        .map_err(failed("apply credit"))?;
        prop_assert_eq!(fc.available_credit(), initial + grant);
        prop_assert_eq!(fc.total_granted(), initial + grant);

        fc.try_consume(consume).map_err(failed("consume within credit"))?;
        prop_assert_eq!(fc.total_consumed(), consume);
        prop_assert_eq!(fc.available_credit(), initial + grant - consume);

        // Pause blocks consumption even when credit remains.
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: true,
        })
        .map_err(failed("pause"))?;
        prop_assert!(fc.is_paused());
        prop_assert!(fc.try_consume(1).is_err());

        // GPU commit signing, tamper rejection, and monotonic ledger admission.
        let signing = SigningKey::from_bytes(&seed);
        let c1 = sign_gpu_commit(&signing, work_id, job_digest, output_digest, base_epoch, seq1, 500)
            .map_err(failed("sign c1"))?;
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut tampered = c1.clone();
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Re-admitting same seq is rejected.
        prop_assert!(ledger.admit(&c1).is_err());

        let c2 = sign_gpu_commit(
            &signing,
            work_id.saturating_add(1),
            job_digest,
            output_digest,
            base_epoch,
            seq1.saturating_add(step),
            501,
        )
        .map_err(failed("sign c2"))?;
        prop_assert!(ledger.admit(&c2).is_ok());
    }
}
