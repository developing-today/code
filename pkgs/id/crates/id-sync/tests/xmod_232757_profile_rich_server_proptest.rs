//! ABI.md drift audit (Run 117, 2026-12-27T02:03:55Z, base_sha 0be9176594cd): pure safe Rust
//! property-based test suite (`profile_negotiation`, `rich_profile`, `server_profile`)
//! with zero `unsafe` blocks, FFI exports, or Roc host shims; zero drift against
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-web-wasm/ABI.md`.
//! Refs #20792, Refs #20785
//! Cross-module property-based tests for `id-sync` wire profile modules:
//! `profile_negotiation`, `rich_profile`, and `server_profile`.
//!
//! Run `20261222-232757` (Rank 2 seeded slice).

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, NegotiationError, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, RichMessage, RichProfileError, RichReplicaEnvelope,
    decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkReassembler, FlowController,
    GpuCommitLedger, ReassemblerLimits, ServerProfileError, chunk_payload, sign_gpu_commit,
    verify_gpu_commit,
};
use proptest::prelude::*;

fn negotiate_pair(
    client_cfg: NegotiationConfig,
    server_cfg: NegotiationConfig,
    nonce: [u8; 16],
) -> Result<
    (
        id_sync::profile_negotiation::NegotiatedSession,
        id_sync::profile_negotiation::NegotiatedSession,
    ),
    NegotiationError,
> {
    let mut client = ProfileSession::new(SessionRole::Initiator, client_cfg, false)?;
    let mut server = ProfileSession::new(SessionRole::Responder, server_cfg, false)?;
    let hello = client.start_hello([0x01; 32], Some([0x02; 32]), 1_000, nonce)?;
    let hello_bytes = hello.encode()?;
    let (srv_sess, accept) =
        server.accept_hello_bytes(&hello_bytes, [0x02; 32], Some([0x01; 32]), 1_001)?;
    let accept_bytes = accept.encode()?;
    let cli_sess = client.handle_response_bytes(&accept_bytes)?;
    Ok((cli_sess, srv_sess))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `profile_negotiation`: Handshake selects the highest common profile,
    /// caps capabilities to `selected_profile.capabilities_mask()`, and
    /// rejects any tampered echoed nonce with `NonceMismatch`.
    #[test]
    fn prop_profile_negotiation_highest_common_and_nonce_guard(
        profile_idx in 0usize..4,
        nonce in any::<[u8; 16]>(),
        flip_byte in 0usize..16,
    ) {
        let all = [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ];
        let target = all[profile_idx];
        let client_cfg = NegotiationConfig::for_profile(target);
        let server_cfg = NegotiationConfig::server_all_profiles();

        let (cli_sess, srv_sess) = match negotiate_pair(client_cfg.clone(), server_cfg.clone(), nonce) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("negotiate failed: {err:?}"))),
        };
        prop_assert_eq!(cli_sess.profile(), target);
        prop_assert_eq!(srv_sess.profile(), target);
        prop_assert_eq!(cli_sess.nonce(), nonce);
        prop_assert_eq!(
            cli_sess.capabilities() & !target.capabilities_mask(),
            0
        );

        // Tampering with the echoed nonce in Accept must fail closed with NonceMismatch.
        let mut client2 = match ProfileSession::new(SessionRole::Initiator, client_cfg, false) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("client2 init failed: {err:?}"))),
        };
        let mut server2 = match ProfileSession::new(SessionRole::Responder, server_cfg, false) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("server2 init failed: {err:?}"))),
        };
        let hello = match client2.start_hello([0x01; 32], None, 1_000, nonce) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("start_hello failed: {err:?}"))),
        };
        let hello_bytes = match hello.encode() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("hello encode failed: {err:?}"))),
        };
        let (_s2, mut accept) = match server2.accept_hello_bytes(&hello_bytes, [0x02; 32], None, 1_001) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("accept_hello failed: {err:?}"))),
        };
        // Mutate the last 16 bytes of the postcard Accept payload (where nonce sits).
        let payload_len = accept.payload.len();
        if payload_len >= 16 {
            let idx = payload_len - 16 + flip_byte;
            accept.payload[idx] ^= 0xFF;
            let res = client2.handle_response_frame(&accept);
            prop_assert!(matches!(res, Err(NegotiationError::NonceMismatch)));
        }
    }

    /// `profile_negotiation`: `InterestScope` canonical round-trip preserves
    /// semantics and `WireProfile::Thin` rejects `Global` and multi-room sets.
    #[test]
    fn prop_interest_scope_canonical_roundtrip_and_thin_bounds(
        id_a in "[a-z0-9_-]{1,24}",
        id_b in "[a-z0-9_-]{1,24}",
    ) {
        let single = InterestScope::SingleRoom(id_a.clone());
        let enc = match single.encode_canonical() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err:?}"))),
        };
        let dec = match InterestScope::decode_canonical(&enc) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err:?}"))),
        };
        prop_assert_eq!(dec, single.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());

        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Thin).is_err());
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Rich).is_ok());

        if id_a != id_b {
            let multi = InterestScope::Rooms(vec![id_a, id_b]);
            prop_assert!(multi.validate_for_profile(WireProfile::Thin).is_err());
            prop_assert!(multi.validate_for_profile(WireProfile::Standard).is_ok());
        }
    }

    /// `rich_profile`: Valid `RichReplicaEnvelope` frames round-trip under a
    /// `Rich` negotiated session, out-of-range cadences fail `validate()`, and
    /// `Standard` sessions refuse `encode_rich_frame`.
    #[test]
    fn prop_rich_replica_roundtrip_and_cadence_enforcement(
        target_hz in 30u16..=60,
        tick_rate_hz in 1u16..=240,
        max_extrap_ms in 0u16..=500,
        jitter_frames in 1u8..=16,
        epoch in 1u64..100,
        head_seq in 1u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..256),
        nonce in any::<[u8; 16]>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms: max_extrap_ms,
            jitter_buffer_frames: jitter_frames,
        };
        prop_assert!(cadence.validate().is_ok());

        let mut bad_cadence = cadence;
        bad_cadence.target_hz = 29;
        prop_assert!(matches!(
            bad_cadence.validate(),
            Err(RichProfileError::InvalidCadence(_))
        ));

        let env = match RichReplicaEnvelope::new(
            "room-arcade".to_owned(),
            epoch,
            0,
            head_seq,
            true,
            SyncState::Live,
            cadence,
            4,
            payload,
        ) {
            Ok(e) => e,
            Err(err) => return Err(TestCaseError::fail(format!("envelope new failed: {err:?}"))),
        };
        let msg = RichMessage::Replica(env);

        let (rich_sess, _) = match negotiate_pair(
            NegotiationConfig::for_profile(WireProfile::Rich),
            NegotiationConfig::server_all_profiles(),
            nonce,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("rich negotiate failed: {err:?}"))),
        };
        let bytes = match encode_rich_frame(
            &rich_sess,
            [0xAA; 32],
            None,
            1,
            1,
            5_000,
            QosTier::StateReliable,
            SyncState::Live,
            Some(InterestScope::SingleRoom("room-arcade".to_owned())),
            &msg,
        ) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode_rich_frame failed: {err:?}"))),
        };
        let (_frame, _meta, decoded) = match decode_rich_frame(&rich_sess, &bytes) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode_rich_frame failed: {err:?}"))),
        };
        prop_assert_eq!(decoded, msg.clone());

        // Standard session must refuse rich payloads.
        let (std_sess, _) = match negotiate_pair(
            NegotiationConfig::for_profile(WireProfile::Standard),
            NegotiationConfig::server_all_profiles(),
            nonce,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("std negotiate failed: {err:?}"))),
        };
        let disallowed = encode_rich_frame(
            &std_sess,
            [0xAA; 32],
            None,
            1,
            1,
            5_000,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        );
        prop_assert!(matches!(
            disallowed,
            Err(RichProfileError::ProfileDisallowed(WireProfile::Standard))
        ));
    }

    /// `rich_profile`: `AssetDescriptor` enforces `https://` scheme and non-zero
    /// bounded `byte_len`.
    #[test]
    fn prop_rich_asset_descriptor_https_and_size_bounds(
        asset_id in "[a-z0-9_-]{1,24}",
        digest in any::<[u8; 32]>(),
        byte_len in 1u64..10_000_000,
    ) {
        let valid = AssetDescriptor {
            asset_id: asset_id.clone(),
            blake3_digest: digest,
            url: format!("https://cdn.example.com/assets/{asset_id}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        };
        prop_assert!(valid.validate().is_ok());

        let mut http_only = valid.clone();
        http_only.url = format!("http://cdn.example.com/assets/{asset_id}.bin");
        prop_assert!(matches!(
            http_only.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));

        let mut zero_len = valid;
        zero_len.byte_len = 0;
        prop_assert!(matches!(
            zero_len.validate(),
            Err(RichProfileError::InvalidAsset(_))
        ));
    }

    /// `server_profile`: `chunk_payload` + `ChunkReassembler` reassemble arbitrary
    /// payloads delivered in reverse order with exact byte and BLAKE3 equality
    /// and zero residual buffered bytes.
    #[test]
    fn prop_server_chunk_reassembly_reverse_order_exact(
        payload in prop::collection::vec(any::<u8>(), 1..1_500),
        chunk_size in 32usize..256,
        stream_id in 1u64..10_000,
        nonce in any::<[u8; 16]>(),
    ) {
        let (srv_sess, _) = match negotiate_pair(
            NegotiationConfig::for_profile(WireProfile::Server),
            NegotiationConfig::server_all_profiles(),
            nonce,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("server negotiate failed: {err:?}"))),
        };

        let frames = match chunk_payload(
            &srv_sess,
            [0x10; 32],
            None,
            stream_id,
            1,
            2_000,
            &payload,
            chunk_size,
        ) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("chunk_payload failed: {err:?}"))),
        };
        prop_assert!(!frames.is_empty());

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for frame in frames.iter().rev() {
            match reassembler.ingest_frame(frame, 2_001) {
                Ok(Some(done)) => completed = Some(done),
                Ok(None) => {}
                Err(err) => return Err(TestCaseError::fail(format!("ingest_frame failed: {err:?}"))),
            }
        }
        let Some(done) = completed else {
            return Err(TestCaseError::fail("expected completed reassembled stream"));
        };
        prop_assert_eq!(done.stream_id, stream_id);
        prop_assert_eq!(done.data, payload.clone());
        prop_assert_eq!(done.blake3_digest, *blake3::hash(&payload).as_bytes());
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
        prop_assert_eq!(reassembler.active_streams(), 0);
    }

    /// `server_profile`: `FlowController` preserves credit conservation, honors
    /// pause flags, and fails with `WindowExhausted` when over-consuming.
    #[test]
    fn prop_server_flow_controller_conservation_and_pause(
        stream_id in 1u64..1_000,
        initial in 0u64..1_000,
        grant in 1u64..1_000,
        consume in 1u64..1_500,
    ) {
        let max_window = 10_000u64;
        let mut fc = match FlowController::new(stream_id, initial, max_window) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("FlowController::new failed: {err:?}"))),
        };

        // Grant additional credit while paused.
        let pause_credit = BackpressureCredit {
            stream_id,
            grant_bytes: grant,
            pause: true,
        };
        prop_assert!(fc.apply_credit(&pause_credit).is_ok());
        prop_assert!(fc.is_paused());
        prop_assert!(matches!(
            fc.try_consume(1),
            Err(ServerProfileError::Paused { .. })
        ), "expected Err(Paused)");

        // Unpause without adding credit.
        let resume_credit = BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: false,
        };
        prop_assert!(fc.apply_credit(&resume_credit).is_ok());
        prop_assert!(!fc.is_paused());

        let before_avail = fc.available_credit();
        let res = fc.try_consume(consume);
        if consume <= before_avail {
            prop_assert!(res.is_ok());
            prop_assert_eq!(fc.available_credit(), before_avail - consume);
            prop_assert_eq!(fc.total_consumed(), consume);
        } else {
            prop_assert!(matches!(
                res,
                Err(ServerProfileError::WindowExhausted { .. })
            ), "expected Err(WindowExhausted)");
            prop_assert_eq!(fc.available_credit(), before_avail);
        }
        prop_assert!(fc.total_consumed() <= fc.total_granted());
    }

    /// `server_profile`: `BulkSyncSession` enforces snapshot-before-delta and
    /// contiguous sequence progression; `GpuCommitLedger` enforces monotonic
    /// `result_seq` and valid Ed25519 signatures.
    #[test]
    fn prop_server_bulk_sync_and_gpu_commit_ledger_monotonicity(
        worker_seed in any::<[u8; 32]>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        epoch in 1u64..100,
        snap_seq in 1u64..500,
        delta_span in 1u64..50,
    ) {
        let mut session = BulkSyncSession::new(64);
        prop_assert_eq!(session.state(), BulkSyncState::AwaitingSnapshot);
        prop_assert!(session.apply_delta(epoch, 0, 1).is_err());

        prop_assert!(session.apply_snapshot(epoch, snap_seq).is_ok());
        prop_assert_eq!(
            session.state(),
            BulkSyncState::Synced {
                epoch,
                head_seq: snap_seq,
            }
        );
        // Contiguous delta succeeds; gapped delta fails.
        prop_assert!(session.apply_delta(epoch, snap_seq, snap_seq + delta_span).is_ok());
        prop_assert!(
            session
                .apply_delta(epoch, snap_seq + delta_span + 5, snap_seq + delta_span + 6)
                .is_err()
        );

        let sk = SigningKey::from_bytes(&worker_seed);
        let c1 = match sign_gpu_commit(&sk, 1, job_digest, output_digest, epoch, 1, 10_000) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign_gpu_commit 1 failed: {err:?}"))),
        };
        let c2 = match sign_gpu_commit(&sk, 2, job_digest, output_digest, epoch, 2, 10_001) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign_gpu_commit 2 failed: {err:?}"))),
        };
        prop_assert!(verify_gpu_commit(&c1).is_ok());

        let mut ledger = GpuCommitLedger::new();
        prop_assert!(ledger.admit(&c1).is_ok());
        // Duplicate / non-increasing result_seq is rejected.
        prop_assert!(ledger.admit(&c1).is_err());
        // Strictly higher result_seq is admitted.
        prop_assert!(ledger.admit(&c2).is_ok());

        // Tampered output digest fails verification.
        let mut tampered = c2;
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());
    }
}
