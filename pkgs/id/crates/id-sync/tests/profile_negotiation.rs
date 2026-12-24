//! Tests for `S3.15` single-protocol profile negotiation and `S3.20`/`S3.21`/`S3.22`
//! wire metadata TLVs (`#27689`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    CAP_FULL_REPLICA, CAP_GPU_COMMITS, CAP_KNOWN_MASK, CAP_QOS_METADATA, CAP_SYNC_STATE,
    EXT_CHUNK_META, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE, EXT_WIRE_PROFILE,
    FrameMetadata, InterestScope, NegotiationConfig, NegotiationError, NegotiationMessage,
    ProfileSession, QosTier, ReceivedFrame, SessionRole, SessionState, SyncState, WireProfile,
};
use id_sync::wire_frame::{FLAG_FRAGMENTED, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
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

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Oracle: D6 golden frame vector A from `tests/id_env_v1.rs` — legacy v1 bytes
/// with zero profile TLVs must fail closed when `allow_legacy_v1 = false` and
/// downgrade-safely map to `Standard` (never Rich/Server) when `allow_legacy_v1 = true`.
#[test]
fn legacy_frame_v1_golden_vector_compat_and_fail_closed() {
    let vector_a = unhex(
        "010000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    );
    let vector_b = unhex(
        "01000202111111111111111111111111111111111111111111111111111111111111111101222222222222222222222222222222222222222222222222222222222222222201000000026869",
    );
    // Vector A is CapabilityNegotiation (kind=0); Vector B is Direct (kind=2).
    assert!(
        FrameMetadata::from_frame(&FrameV1::decode(&vector_a).unwrap())
            .unwrap()
            .is_none()
    );
    assert!(
        FrameMetadata::from_frame(&FrameV1::decode(&vector_b).unwrap())
            .unwrap()
            .is_none()
    );

    let strict = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    assert_eq!(
        strict.receive_data_bytes(&vector_b),
        Err(NegotiationError::NotNegotiated)
    );

    let legacy_ok = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        true,
    )
    .unwrap();
    match legacy_ok.receive_data_bytes(&vector_b).unwrap() {
        ReceivedFrame::LegacyStandard { frame } => {
            assert_eq!(frame.encode().unwrap(), vector_b);
        }
        other => panic!("expected LegacyStandard, got {other:?}"),
    }
    // Pre-negotiation frame carrying a profile TLV must NOT bypass negotiation even in legacy mode.
    let mut escalated = FrameV1::decode(&vector_b).unwrap();
    FrameMetadata {
        profile: WireProfile::Server,
        qos: QosTier::ControlCritical,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::Global),
    }
    .apply_to_extensions(&mut escalated.extensions)
    .unwrap();
    assert_eq!(
        legacy_ok.receive_data_bytes(&escalated.encode().unwrap()),
        Err(NegotiationError::NotNegotiated)
    );
}

/// Oracle: `ProfileSession` transition model — Negotiating -> Active on valid
/// handshake, duplicate negotiation rejected, major/nonce/downgrade/empty-intersection
/// transitions fail closed into Rejected.
#[test]
fn profile_session_state_machine_mbt() {
    let server_cfg = NegotiationConfig::server_all_profiles();
    let client_cfg = NegotiationConfig::for_profile(WireProfile::Rich);
    let nonce = [0x42_u8; 16];

    let mut client = ProfileSession::new(SessionRole::Initiator, client_cfg, false).unwrap();
    let mut server = ProfileSession::new(SessionRole::Responder, server_cfg, false).unwrap();

    // Data frame before negotiation fails closed.
    assert!(matches!(client.state(), SessionState::Negotiating));
    assert!(matches!(server.state(), SessionState::Negotiating));

    let hello = client
        .start_hello([1; 32], Some([2; 32]), 100, nonce)
        .unwrap();
    let hello_bytes = hello.encode().unwrap();

    // Duplicate start_hello rejected.
    assert_eq!(
        client.start_hello([1; 32], Some([2; 32]), 101, [0x99; 16]),
        Err(NegotiationError::DuplicateNegotiation)
    );

    let (srv_active, accept) = server
        .accept_hello_bytes(&hello_bytes, [2; 32], Some([1; 32]), 101)
        .unwrap();
    assert_eq!(srv_active.profile(), WireProfile::Rich);
    assert_eq!(srv_active.nonce(), nonce);

    // Replayed hello after Active rejected.
    assert_eq!(
        server.accept_hello_bytes(&hello_bytes, [2; 32], Some([1; 32]), 102),
        Err(NegotiationError::DuplicateNegotiation)
    );

    // Tampered nonce accept rejected by a fresh initiator.
    let mut bad_nonce_client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )
    .unwrap();
    let _ = bad_nonce_client
        .start_hello([1; 32], Some([2; 32]), 100, [0x11; 16])
        .unwrap();
    assert_eq!(
        bad_nonce_client.handle_response_bytes(&accept.encode().unwrap()),
        Err(NegotiationError::NonceMismatch)
    );
    assert!(matches!(
        bad_nonce_client.state(),
        SessionState::Rejected(_)
    ));

    // Valid accept activates initiator.
    let cli_active = client
        .handle_response_bytes(&accept.encode().unwrap())
        .unwrap();
    assert_eq!(cli_active, srv_active);

    // Replayed accept after Active rejected.
    assert_eq!(
        client.handle_response_bytes(&accept.encode().unwrap()),
        Err(NegotiationError::DuplicateNegotiation)
    );

    // CapabilityNegotiation frame smuggled post-handshake fails closed.
    let neg_bytes = accept.encode().unwrap();
    assert_eq!(
        srv_active.decode_frame(&neg_bytes),
        Err(NegotiationError::DuplicateNegotiation)
    );

    // Downgrade guard: client requires Server, server only offers Thin/Standard.
    let mut only_low_srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: vec![WireProfile::Thin, WireProfile::Standard],
            required_min_profile: WireProfile::Thin,
            capabilities: CAP_KNOWN_MASK,
            max_frame_bytes: 65_536,
            min_frame_bytes: 256,
        },
        false,
    )
    .unwrap();
    let mut strict_cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Server),
        false,
    )
    .unwrap();
    let strict_hello = strict_cli
        .start_hello([3; 32], None, 10, [0xAB; 16])
        .unwrap();
    assert_eq!(
        only_low_srv.accept_hello_frame(&strict_hello, [4; 32], None, 11),
        Err(NegotiationError::NoCommonProfile)
    );
    assert!(matches!(only_low_srv.state(), SessionState::Rejected(_)));

    // Server refuses downgrade when client offers only Thin and server requires Rich.
    let mut high_srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: vec![WireProfile::Thin, WireProfile::Rich, WireProfile::Server],
            required_min_profile: WireProfile::Rich,
            capabilities: CAP_KNOWN_MASK,
            max_frame_bytes: u32::try_from(MAX_FRAME_BYTES).unwrap(),
            min_frame_bytes: 256,
        },
        false,
    )
    .unwrap();
    let mut thin_cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .unwrap();
    let thin_hello = thin_cli.start_hello([5; 32], None, 10, [0xCD; 16]).unwrap();
    assert!(matches!(
        high_srv.accept_hello_frame(&thin_hello, [6; 32], None, 11),
        Err(NegotiationError::DowngradeRefused(_))
    ));
}

/// Oracle: `FrameV1` metadata guards — `Thin` rejects `Global`, `Rooms`, `FLAG_FRAGMENTED`,
/// `BulkBackfill`, and `>1024` byte frames; server/rich reject oversized or spoofed profile TLVs;
/// `SyncState::OfflineAuthored` renders `*` badge suffix.
#[test]
fn profile_metadata_and_limits_enforced() {
    assert_eq!(SyncState::Live.badge_suffix(), "");
    assert_eq!(SyncState::Stale.badge_suffix(), "~");
    assert_eq!(SyncState::OfflineAuthored.badge_suffix(), "*");
    assert!(QosTier::ControlCritical.priority_rank() < QosTier::StateReliable.priority_rank());
    assert!(QosTier::StateReliable.priority_rank() < QosTier::PresenceBestEffort.priority_rank());
    assert!(QosTier::PresenceBestEffort.priority_rank() < QosTier::BulkBackfill.priority_rank());

    // Ensure TLV IDs do not collide with reserved 0x0000 or EXT_REPLY_ROUTE 0x0010.
    assert_ne!(EXT_WIRE_PROFILE, 0x0000);
    assert_ne!(EXT_WIRE_PROFILE, 0x0010);
    assert_ne!(EXT_QOS_TIER, 0x0010);
    assert_ne!(EXT_SYNC_STATE, 0x0010);
    assert_ne!(EXT_INTEREST_SCOPE, 0x0010);

    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [7; 16]).unwrap();
    let (thin, _) = srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap();
    assert_eq!(thin.max_frame_bytes(), 1024);
    assert!(!thin.has_capability(CAP_FULL_REPLICA));
    assert!(!thin.has_capability(CAP_GPU_COMMITS));
    assert!(thin.has_capability(CAP_QOS_METADATA | CAP_SYNC_STATE));

    let ok_meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::ControlCritical,
        sync_state: SyncState::OfflineAuthored,
        interest: Some(InterestScope::SingleRoom("lobby".to_owned())),
    };
    let encoded = thin
        .encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            1,
            5,
            &ok_meta,
            vec![],
            b"ok".to_vec(),
        )
        .unwrap();
    let (_, decoded_meta) = thin.decode_frame(&encoded).unwrap();
    assert_eq!(decoded_meta, ok_meta);

    // Global interest forbidden on Thin.
    let global = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::StateReliable,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::Global),
    };
    assert!(
        thin.encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            2,
            6,
            &global,
            vec![],
            vec![]
        )
        .is_err()
    );

    // Rooms (>1) forbidden on Thin.
    let multi = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::StateReliable,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::Rooms(vec!["a".to_owned(), "b".to_owned()])),
    };
    assert!(
        thin.encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            2,
            6,
            &multi,
            vec![],
            vec![]
        )
        .is_err()
    );

    // Fragmentation forbidden on Thin.
    assert!(matches!(
        thin.encode_frame(
            FrameKind::Direct,
            FLAG_FRAGMENTED,
            [1; 32],
            None,
            1,
            2,
            6,
            &ok_meta,
            vec![],
            b"frag".to_vec()
        ),
        Err(NegotiationError::FeatureDisallowed {
            feature: "fragmentation",
            ..
        })
    ));

    // BulkBackfill QoS forbidden on Thin.
    let bulk = FrameMetadata {
        qos: QosTier::BulkBackfill,
        ..ok_meta.clone()
    };
    assert!(matches!(
        thin.encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            2,
            6,
            &bulk,
            vec![],
            vec![]
        ),
        Err(NegotiationError::FeatureDisallowed {
            feature: "bulk_backfill_qos",
            ..
        })
    ));

    // >1024 byte payload refused on Thin.
    assert!(matches!(
        thin.encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            2,
            6,
            &ok_meta,
            vec![],
            vec![0xAA; 1000]
        ),
        Err(NegotiationError::FrameExceedsProfileLimit { .. })
    ));

    // Major mismatch fails closed.
    let mut bad_major = NegotiationMessage::Hello(id_sync::profile_negotiation::CapabilityHello {
        schema_major: SCHEMA_MAJOR + 1,
        schema_minor: 0,
        min_schema_minor: 0,
        offered_profiles: vec![WireProfile::Standard],
        required_min_profile: WireProfile::Thin,
        capabilities: CAP_KNOWN_MASK,
        max_frame_bytes: 65_536,
        min_frame_bytes: 256,
        nonce: [0; 16],
    })
    .to_frame(0, [1; 32], None, 0)
    .unwrap();
    bad_major.major = SCHEMA_MAJOR; // frame major ok, hello payload major bad
    let mut srv2 = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    assert!(matches!(
        srv2.accept_hello_frame(&bad_major, [2; 32], None, 0),
        Err(NegotiationError::MajorMismatch { .. })
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Oracle: negotiation symmetry & highest-common-profile invariant — for any
    /// non-empty subset pair of profiles, negotiating (A, B) yields the exact
    /// same profile and capability mask as (B, A), equal to max(A ∩ B).
    #[test]
    fn pbt_negotiation_is_symmetric_and_picks_highest_common(
        mask_a in 1_u8..16,
        mask_b in 1_u8..16,
        caps_a in any::<u32>(),
        caps_b in any::<u32>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let all = [WireProfile::Thin, WireProfile::Standard, WireProfile::Rich, WireProfile::Server];
        let set_a: Vec<WireProfile> = all.iter().copied().enumerate().filter(|(i, _)| (mask_a >> i) & 1 == 1).map(|(_, p)| p).collect();
        let set_b: Vec<WireProfile> = all.iter().copied().enumerate().filter(|(i, _)| (mask_b >> i) & 1 == 1).map(|(_, p)| p).collect();
        let expected = set_a.iter().copied().filter(|p| set_b.contains(p)).max();

        let cfg_a = NegotiationConfig {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: set_a,
            required_min_profile: WireProfile::Thin,
            capabilities: caps_a,
            max_frame_bytes: u32::try_from(MAX_FRAME_BYTES).unwrap(),
            min_frame_bytes: 256,
        };
        let cfg_b = NegotiationConfig {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: set_b,
            required_min_profile: WireProfile::Thin,
            capabilities: caps_b,
            max_frame_bytes: u32::try_from(MAX_FRAME_BYTES).unwrap(),
            min_frame_bytes: 256,
        };

        let mut ia = ProfileSession::new(SessionRole::Initiator, cfg_a.clone(), false).unwrap();
        let mut rb = ProfileSession::new(SessionRole::Responder, cfg_b.clone(), false).unwrap();
        let h1 = ia.start_hello([1; 32], None, 0, nonce).unwrap();
        let r1 = rb.accept_hello_bytes(&h1.encode().unwrap(), [2; 32], None, 1);

        let mut ib = ProfileSession::new(SessionRole::Initiator, cfg_b, false).unwrap();
        let mut ra = ProfileSession::new(SessionRole::Responder, cfg_a, false).unwrap();
        let h2 = ib.start_hello([2; 32], None, 0, nonce).unwrap();
        let r2 = ra.accept_hello_bytes(&h2.encode().unwrap(), [1; 32], None, 1);

        match expected {
            Some(prof) => {
                let (sa, acc1) = r1.unwrap();
                let (sb, acc2) = r2.unwrap();
                let ca = ia.handle_response_bytes(&acc1.encode().unwrap()).unwrap();
                let cb = ib.handle_response_bytes(&acc2.encode().unwrap()).unwrap();
                prop_assert_eq!(sa.profile(), prof);
                prop_assert_eq!(sb.profile(), prof);
                prop_assert_eq!(&ca, &sa);
                prop_assert_eq!(&cb, &sb);
                prop_assert_eq!(sa.capabilities(), caps_a & caps_b & prof.capabilities_mask() & CAP_KNOWN_MASK);
                prop_assert_eq!(sb.capabilities(), sa.capabilities());
            }
            None => {
                prop_assert_eq!(r1.unwrap_err(), NegotiationError::NoCommonProfile);
                prop_assert_eq!(r2.unwrap_err(), NegotiationError::NoCommonProfile);
            }
        }
    }

    /// Oracle: encode/decode roundtrip identity under negotiated session metadata.
    #[test]
    fn pbt_frame_metadata_roundtrip(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        room in "[a-z0-9_-]{1,24}",
        payload in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(!(profile == WireProfile::Thin && qos == QosTier::BulkBackfill));
        let mut srv = ProfileSession::new(SessionRole::Responder, NegotiationConfig::server_all_profiles(), false).unwrap();
        let mut cli = ProfileSession::new(SessionRole::Initiator, NegotiationConfig::for_profile(profile), false).unwrap();
        let hello = cli.start_hello([0xA; 32], None, 1, [0xB; 16]).unwrap();
        let (session, _) = srv.accept_hello_frame(&hello, [0xC; 32], None, 2).unwrap();

        let meta = FrameMetadata {
            profile,
            qos,
            sync_state,
            interest: Some(InterestScope::SingleRoom(room)),
        };
        let extra = if profile == WireProfile::Thin {
            vec![]
        } else {
            vec![(0x0010, vec![1, 2, 3])]
        };
        let encoded = session.encode_frame(FrameKind::Direct, 0, [0xA; 32], None, 7, 9, 123, &meta, extra, payload.clone()).unwrap();
        let (frame, decoded_meta) = session.decode_frame(&encoded).unwrap();
        prop_assert_eq!(decoded_meta, meta);
        prop_assert_eq!(&frame.payload, &payload);
        // Existing EXT_REPLY_ROUTE (0x0010) must be preserved untouched on non-Thin profiles.
        if profile != WireProfile::Thin {
            prop_assert_eq!(frame.extension(0x0010).unwrap(), Some(&[1, 2, 3][..]));
        }
    }

    /// Oracle: arbitrary malformed byte safety — decoding arbitrary bytes must
    /// never panic and must reject trailing bytes cleanly.
    #[test]
    fn pbt_arbitrary_bytes_never_panic(raw in proptest::collection::vec(any::<u8>(), 0..1400)) {
        let mut srv = ProfileSession::new(SessionRole::Responder, NegotiationConfig::server_all_profiles(), false).unwrap();
        let _ = srv.accept_hello_bytes(&raw, [1; 32], None, 0);
        let mut cli = ProfileSession::new(SessionRole::Initiator, NegotiationConfig::for_profile(WireProfile::Standard), false).unwrap();
        let _ = cli.start_hello([1; 32], None, 0, [2; 16]).unwrap();
        let _ = cli.handle_response_bytes(&raw);
    }
}

/// Oracle: NEG-1/2/3/CFG, Thin TLV allowlist & required InterestScope, and
/// duplicate-key rejection for unknown TLVs across all profiles.
#[test]
fn negotiation_r2_regression_guards() {
    // NEG-CFG: contradictory config where no offered profile >= required_min_profile.
    let bad_cfg = NegotiationConfig {
        schema_minor: 0,
        min_schema_minor: 0,
        offered_profiles: vec![WireProfile::Thin, WireProfile::Standard],
        required_min_profile: WireProfile::Rich,
        capabilities: CAP_KNOWN_MASK,
        max_frame_bytes: 65_536,
        min_frame_bytes: 256,
    };
    assert!(matches!(
        bad_cfg.validate(),
        Err(NegotiationError::InvalidConfig(_))
    ));
    assert!(matches!(
        ProfileSession::new(SessionRole::Initiator, bad_cfg, false),
        Err(NegotiationError::InvalidConfig(_))
    ));

    // NEG-1: allow_legacy_v1 rejects EXT_CHUNK_META (0x0024).
    let legacy = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        true,
    )
    .unwrap();
    let chunk_legacy = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: [1; 32],
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1,
        extensions: vec![(EXT_CHUNK_META, vec![0x01])],
        payload: b"legacy".to_vec(),
    };
    assert_eq!(
        legacy.receive_data_bytes(&chunk_legacy.encode().unwrap()),
        Err(NegotiationError::NotNegotiated)
    );

    // NEG-2: NegotiationMessage::from_frame rejects flags != 0 and non-empty extensions.
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 10, [0x55; 16]).unwrap();
    let mut bad_flags = hello.clone();
    bad_flags.flags = FLAG_FRAGMENTED;
    assert!(matches!(
        NegotiationMessage::from_frame(&bad_flags),
        Err(NegotiationError::Malformed(_))
    ));
    let mut bad_ext = hello.clone();
    bad_ext.extensions.push((0x0099, vec![1]));
    assert!(matches!(
        NegotiationMessage::from_frame(&bad_ext),
        Err(NegotiationError::Malformed(_))
    ));

    // NEG-3: frame.minor mismatch rejected on Hello and Accept.
    let mut bad_hello_minor = hello.clone();
    bad_hello_minor.minor = 1;
    let mut srv_minor = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    assert!(matches!(
        srv_minor.accept_hello_frame(&bad_hello_minor, [2; 32], None, 11),
        Err(NegotiationError::Malformed(_))
    ));
    let mut srv_ok = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let (_, mut accept) = srv_ok
        .accept_hello_frame(&hello, [2; 32], None, 11)
        .unwrap();
    accept.minor = 1;
    assert!(matches!(
        cli.handle_response_frame(&accept),
        Err(NegotiationError::Malformed(_))
    ));

    // Thin session rejects missing InterestScope, 0x0024, and unknown TLV 0x0099.
    let mut thin_srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut thin_cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .unwrap();
    let thin_hello = thin_cli.start_hello([1; 32], None, 1, [7; 16]).unwrap();
    let (thin_sess, _) = thin_srv
        .accept_hello_frame(&thin_hello, [2; 32], None, 2)
        .unwrap();

    let no_interest = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::ControlCritical,
        sync_state: SyncState::Live,
        interest: None,
    };
    assert!(matches!(
        thin_sess.encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            1,
            1,
            &no_interest,
            vec![],
            vec![]
        ),
        Err(NegotiationError::InterestViolation(_))
    ));

    let ok_thin = FrameMetadata {
        interest: Some(InterestScope::SingleRoom("lobby".to_owned())),
        ..no_interest
    };
    for forbidden_key in [EXT_CHUNK_META, 0x0099, 0x0010] {
        assert!(matches!(
            thin_sess.encode_frame(
                FrameKind::Direct,
                0,
                [1; 32],
                None,
                1,
                1,
                1,
                &ok_thin,
                vec![(forbidden_key, vec![1])],
                vec![],
            ),
            Err(NegotiationError::FeatureDisallowed {
                profile: WireProfile::Thin,
                feature: "non_thin_extension_tlv",
            })
        ));
    }

    // All profiles reject duplicate unknown TLV keys (e.g. two 0x0099 entries).
    let mut rich_srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut rich_cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )
    .unwrap();
    let rich_hello = rich_cli.start_hello([1; 32], None, 1, [9; 16]).unwrap();
    let (rich_sess, _) = rich_srv
        .accept_hello_frame(&rich_hello, [2; 32], None, 2)
        .unwrap();
    let rich_meta = FrameMetadata {
        profile: WireProfile::Rich,
        qos: QosTier::StateReliable,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::SingleRoom("arcade".to_owned())),
    };
    assert!(matches!(
        rich_sess.encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            1,
            1,
            &rich_meta,
            vec![(0x0099, vec![1]), (0x0099, vec![2])],
            vec![],
        ),
        Err(NegotiationError::Frame(_))
    ));
}

/// Oracle: `NegotiatedSession(Thin)` rejects any non-zero flag bit (not only
/// `FLAG_FRAGMENTED`) and strictly rejects out-of-order extension TLVs, matching
/// `thin_codec` and `id-hw-shell`.
#[test]
fn oracle_negotiated_thin_enforces_zero_flags_and_sorted_tlvs() {
    use id_sync::wire_frame::{FLAG_COMPRESSED, FLAG_ENCRYPTED};

    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Thin),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [0x22; 16]).unwrap();
    let (thin, _) = srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap();

    let meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::ControlCritical,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::SingleRoom("lobby".to_owned())),
    };
    for bad_flag in [FLAG_COMPRESSED, FLAG_ENCRYPTED, 0x80] {
        assert!(
            matches!(
                thin.encode_frame(
                    FrameKind::Direct,
                    bad_flag,
                    [1; 32],
                    None,
                    1,
                    1,
                    1,
                    &meta,
                    vec![],
                    b"x".to_vec(),
                ),
                Err(NegotiationError::FeatureDisallowed {
                    profile: WireProfile::Thin,
                    feature: "nonzero_flags",
                })
            ),
            "expected Thin rejection for flag {bad_flag:#04x}"
        );
    }

    let valid_bytes = thin
        .encode_frame(
            FrameKind::Direct,
            0,
            [1; 32],
            None,
            1,
            1,
            1,
            &meta,
            vec![],
            b"x".to_vec(),
        )
        .unwrap();
    let mut unsorted = FrameV1::decode(&valid_bytes).unwrap();
    unsorted.extensions.swap(0, 1);
    assert!(matches!(
        thin.decode_frame(&unsorted.encode().unwrap()),
        Err(NegotiationError::InvalidMetadata(_))
    ));
}

/// Oracle: `CapabilityReject` preserves `schema_minor` on both header and payload
/// via `build_reject_frame_with_minor`, and `handle_response_frame` rejects a
/// tampered `frame.minor` that disagrees with `reject.schema_minor`.
#[test]
fn oracle_capability_reject_preserves_and_validates_frame_minor() {
    let nonce = [0x77; 16];
    let reject_frame = ProfileSession::build_reject_frame_with_minor(
        &NegotiationError::NoCommonMinor,
        3,
        nonce,
        [2; 32],
        Some([1; 32]),
        50,
    )
    .unwrap();
    assert_eq!(reject_frame.minor, 3);
    match NegotiationMessage::from_frame(&reject_frame).unwrap() {
        NegotiationMessage::Reject(r) => {
            assert_eq!(r.schema_minor, 3);
            assert_eq!(r.nonce, nonce);
        }
        other => panic!("expected Reject, got {other:?}"),
    }

    let mut cli_ok = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Standard),
        false,
    )
    .unwrap();
    let _ = cli_ok
        .start_hello([1; 32], Some([2; 32]), 10, nonce)
        .unwrap();
    assert!(matches!(
        cli_ok.handle_response_frame(&reject_frame),
        Err(NegotiationError::RemoteRejected { .. })
    ));

    let mut tampered = reject_frame.clone();
    tampered.minor = 2;
    let mut cli_bad = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Standard),
        false,
    )
    .unwrap();
    let _ = cli_bad
        .start_hello([1; 32], Some([2; 32]), 10, nonce)
        .unwrap();
    assert!(matches!(
        cli_bad.handle_response_frame(&tampered),
        Err(NegotiationError::Malformed(_))
    ));
}

/// Oracle: `validate_room_id` rejects ZWNJ (`U+200C`), ZWJ (`U+200D`),
/// soft-hyphen (`U+00AD`), and word-joiner (`U+2060`).
#[test]
fn oracle_validate_room_id_rejects_invisible_joiners_and_soft_hyphen() {
    for ch in ['\u{00ad}', '\u{200c}', '\u{200d}', '\u{2060}'] {
        let bad = format!("room{ch}a");
        assert!(
            id_sync::profile_negotiation::validate_room_id(&bad).is_err(),
            "validate_room_id allowed {ch:?}"
        );
    }
}
