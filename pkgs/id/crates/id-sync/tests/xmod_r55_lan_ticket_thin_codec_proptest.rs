#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `lan_ticket` and `thin_codec`
//! (Run 55, Refs #4406).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX,
    Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::OfflineAuthored),
        Just(SyncState::Stale),
    ]
}

fn make_endpoint_ticket(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 55)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_lan_ticket_sign_uri_roundtrip_and_directory_lifecycle(
        key_seed in any::<[u8; 32]>(),
        other_key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        port in 1024u16..=65535u16,
        world_id in "[a-z0-9_-]{1,20}",
        app_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        facts_hash in any::<[u8; 32]>(),
        path_status in arb_path_kind(),
        issued_at_ms in 1_000u64..100_000,
        ttl_ms in 10u64..10_000,
        occupancy in 0u32..8,
        max_players in 1u32..16,
    ) {
        prop_assume!(key_seed != other_key_seed);
        let sk = SigningKey::from_bytes(&key_seed);
        let other_sk = SigningKey::from_bytes(&other_key_seed);
        let payload = Shape2TicketPayload {
            endpoint_ticket: make_endpoint_ticket(ep_seed, port),
            world_id: world_id.clone(),
            app_id: app_id.clone(),
            instance_id: instance_id.clone(),
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: vec!["https://relay.example.test:3340".to_owned()],
            lan_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)), port)],
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        };

        let ticket = Shape2Ticket::sign(payload.clone(), &sk).expect("ticket signs");
        let expires_at = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), expires_at);
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires_at));

        let uri = ticket.to_uri().expect("to_uri succeeds");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let parsed = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).expect("from_uri verifies");
        prop_assert_eq!(parsed.clone(), ticket.clone());

        // Expired timestamp rejects on verify.
        prop_assert!(ticket.verify(Some(expires_at)).is_err());

        // Directory clamps 0 capacity to 1 and default capacity matches constant.
        prop_assert_eq!(LanGameDirectory::new(0).max_entries(), 1);
        prop_assert_eq!(LanGameDirectory::default().max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);

        let mut dir = LanGameDirectory::new(8);
        dir.upsert_ticket(ticket.clone(), "LAN Room", occupancy, max_players, issued_at_ms)
            .expect("upsert succeeds");
        prop_assert_eq!(dir.len(), 1);
        prop_assert_eq!(dir.find_by_world(&world_id).len(), 1);
        prop_assert_eq!(dir.find_by_app(&app_id).len(), 1);
        prop_assert!(dir.get(&world_id, &instance_id).is_some());

        // Conflicting signer for same (world_id, instance_id) is rejected.
        let other_ticket = Shape2Ticket::sign(payload, &other_sk).expect("other signs");
        let err = dir
            .upsert_ticket(other_ticket, "Hijack", occupancy, max_players, issued_at_ms)
            .unwrap_err();
        prop_assert!(matches!(err, LanTicketError::SignerMismatch { .. }), "expected SignerMismatch");

        // Eviction at expires_at removes the expired entry.
        prop_assert_eq!(dir.evict_expired(expires_at), 1);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn prop_thin_codec_roundtrip_and_qos_size_rejection(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,20}",
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        extra_byte in any::<u8>(),
    ) {
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };

        let wire = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg)
            .expect("thin frame encodes");
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&wire).expect("thin frame decodes");
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg);

        // BulkBackfill QoS is forbidden on thin profile.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &ThinMessage::UnsubscribeRoom { room_id },
        )
        .unwrap_err();
        prop_assert!(matches!(bulk_err, ThinCodecError::Invalid(_)));

        // Trailing bytes are rejected.
        let mut with_trailing = wire;
        with_trailing.push(extra_byte);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());

        // Oversized buffer > THIN_MAX_FRAME_BYTES is rejected before parsing.
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + 1))
        );
    }
}
