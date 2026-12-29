//! Cross-module property-based tests for `wire_frame`, `thin_codec`, and `lan_ticket`.
//!
//! Run `20261223-020459` (`wire_frame_thin_codec_lan_ticket`, Rank 2).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use id_sync::profile_negotiation::{QosTier, SyncState};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR, carrier};
use iroh::EndpointAddr;
use iroh_base::SecretKey;
use proptest::prelude::*;

proptest! {
    #[test]
    fn wire_frame_and_all_carrier_classes_roundtrip(
        kind_idx in 0u8..7,
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let kind = match kind_idx {
            0 => FrameKind::CapabilityNegotiation,
            1 => FrameKind::Handshake,
            2 => FrameKind::Direct,
            3 => FrameKind::Relayed,
            4 => FrameKind::Control,
            5 => FrameKind::Error,
            _ => FrameKind::Diagnostic,
        };
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: kind.wire(),
            flags: 0,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(0x0100, b"ext-val".to_vec())],
            payload,
        };
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("FrameV1::encode failed"));
        };
        let Ok(decoded) = FrameV1::decode(&encoded) else {
            return Err(TestCaseError::fail("FrameV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind(), Ok(kind));

        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let Ok(wrapped) = carrier::wrap(class, &encoded) else {
                return Err(TestCaseError::fail("carrier::wrap failed"));
            };
            let Ok(unwrapped) = carrier::unwrap(class, &wrapped) else {
                return Err(TestCaseError::fail("carrier::unwrap failed"));
            };
            prop_assert_eq!(unwrapped, encoded.clone());
        }
    }

    #[test]
    fn thin_codec_roundtrip_and_qos_or_size_guardrails(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        room_id in "[a-z][a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        sync_idx in 0u8..3,
        qos_idx in 0u8..3,
    ) {
        let sync_state = match sync_idx {
            0 => SyncState::Live,
            1 => SyncState::Stale,
            _ => SyncState::OfflineAuthored,
        };
        let qos = match qos_idx {
            0 => QosTier::ControlCritical,
            1 => QosTier::StateReliable,
            _ => QosTier::PresenceBestEffort,
        };
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };

        // BulkBackfill is forbidden on the thin profile.
        prop_assert!(matches!(
            encode_thin_frame(sender, stream_id, sequence, timestamp_ms, QosTier::BulkBackfill, sync_state, &msg),
            Err(ThinCodecError::Invalid(_))
        ));

        let Ok(wire) = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg) else {
            return Err(TestCaseError::fail("encode_thin_frame failed"));
        };
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

        let Ok((frame, meta, decoded_msg)) = decode_thin_frame(&wire) else {
            return Err(TestCaseError::fail("decode_thin_frame failed"));
        };
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded_msg, msg);

        // Oversized input (> 1024 B) is rejected before parsing.
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
        prop_assert!(matches!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(_))
        ));

        // DisplayStrip exceeding THIN_MAX_DISPLAY_STRIP_BYTES fails validation.
        let bad_strip = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 20,
            height: 20,
            rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
        };
        prop_assert!(bad_strip.validate().is_err());
    }

    #[test]
    fn lan_ticket_sign_uri_roundtrip_expiry_and_tamper_rejection(
        ep_key_bytes in any::<[u8; 32]>(),
        sign_key_bytes in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        app_id in "[a-z][a-z0-9_-]{1,16}",
        instance_id in "[a-z][a-z0-9_-]{1,16}",
        issued_at_ms in 1_000u64..1_000_000,
        ttl_ms in 1_000u64..300_000,
        path_idx in 0u8..3,
    ) {
        let ep_id = SecretKey::from_bytes(&ep_key_bytes).public();
        let addr = EndpointAddr::new(ep_id);
        let ep_ticket = endpoint_ticket_for_addr(addr);
        let signing_key = SigningKey::from_bytes(&sign_key_bytes);

        let path_status = match path_idx {
            0 => ConnectionPathKind::LanDirect,
            1 => ConnectionPathKind::WanDirectHolePunched,
            _ => ConnectionPathKind::EncryptedRelay,
        };

        let payload = Shape2TicketPayload {
            endpoint_ticket: ep_ticket,
            world_id,
            app_id,
            instance_id,
            hosting_shape: String::from("shape2"),
            home_relay_urls: Vec::new(),
            lan_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)), 7777)],
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        };
        let Ok(ticket) = Shape2Ticket::sign(payload, &signing_key) else {
            return Err(TestCaseError::fail("Shape2Ticket::sign failed"));
        };
        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires));

        let Ok(uri) = ticket.to_uri() else {
            return Err(TestCaseError::fail("Shape2Ticket::to_uri failed"));
        };
        let Ok(parsed) = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)) else {
            return Err(TestCaseError::fail("Shape2Ticket::from_uri failed"));
        };
        prop_assert_eq!(&parsed, &ticket);
        prop_assert!(Shape2Ticket::from_uri(&uri, Some(expires)).is_err());

        let mut tampered = parsed;
        tampered.signature[0] ^= 0xff;
        prop_assert!(tampered.verify(Some(issued_at_ms)).is_err());

        let dir = LanGameDirectory::new(8);
        prop_assert!(dir.is_empty());
        prop_assert_eq!(dir.max_entries(), 8);
    }
}
