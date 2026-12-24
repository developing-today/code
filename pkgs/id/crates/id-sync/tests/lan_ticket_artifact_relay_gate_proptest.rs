//! Property-based tests for `lan_ticket`, `artifact`, and `relay_gate`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::artifact::{
    ArtifactLog, Document, Kind, ProfileError, RecordProfile, SignedArtifact, Stored,
    record_profile,
};
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn make_endpoint_ticket(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port.max(1024));
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

proptest! {
    #[test]
    fn lan_ticket_uri_roundtrip_expiry_and_directory_protection(
        ep_seed in any::<[u8; 32]>(),
        signer_a_seed in any::<[u8; 32]>(),
        signer_b_seed in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        issued_at_ms in 10_000u64..1_000_000,
        ttl_ms in 1_000u64..600_000,
        port in 1024u16..65000,
    ) {
        let sk_a = SigningKey::from_bytes(&signer_a_seed);
        let sk_b = SigningKey::from_bytes(&signer_b_seed);
        prop_assume!(sk_a.verifying_key() != sk_b.verifying_key());

        let ep_ticket = make_endpoint_ticket(ep_seed, port);
        let payload = Shape2TicketPayload {
            endpoint_ticket: ep_ticket.clone(),
            world_id: "world-proptest".to_owned(),
            app_id: "app-proptest".to_owned(),
            instance_id: "inst-1".to_owned(),
            hosting_shape: "friend_ticket".to_owned(),
            home_relay_urls: vec!["https://relay.community.example:3340".to_owned()],
            lan_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port)],
            facts_hash,
            path_status: ConnectionPathKind::EncryptedRelay,
            issued_at_ms,
            ttl_ms,
        };

        // Zero TTL is rejected
        let mut zero_ttl = payload.clone();
        zero_ttl.ttl_ms = 0;
        prop_assert!(matches!(Shape2Ticket::sign(zero_ttl, &sk_a), Err(LanTicketError::InvalidTtl)));

        let ticket = Shape2Ticket::sign(payload.clone(), &sk_a).unwrap();
        prop_assert_eq!(ticket.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(ticket.expires_at_ms()));

        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms + 1)).unwrap();
        prop_assert_eq!(decoded, ticket);

        // Wrong URI prefix fails closed
        prop_assert!(matches!(
            Shape2Ticket::from_uri("https://wrong.prefix/abc", Some(issued_at_ms)),
            Err(LanTicketError::InvalidUriPrefix)
        ));

        // Directory rejects hijacking by a different signer while unexpired and rejects stale tickets
        let mut dir = LanGameDirectory::new(16);
        dir.upsert_ticket(ticket.clone(), "Chess", 1, 4, issued_at_ms + 1).unwrap();
        prop_assert_eq!(dir.len(), 1);

        let hijack = Shape2Ticket::sign(payload.clone(), &sk_b).unwrap();
        prop_assert!(matches!(
            dir.upsert_ticket(hijack, "Hijack", 1, 4, issued_at_ms + 2),
            Err(LanTicketError::SignerMismatch { .. })
        ), "expected Err(SignerMismatch)");

        let mut older_payload = payload;
        older_payload.issued_at_ms = issued_at_ms - 1;
        let stale = Shape2Ticket::sign(older_payload, &sk_a).unwrap();
        prop_assert!(matches!(
            dir.upsert_ticket(stale, "Stale", 1, 4, issued_at_ms + 2),
            Err(LanTicketError::StaleTicket { .. })
        ), "expected Err(StaleTicket)");

        // Eviction clears expired entries cleanly
        prop_assert_eq!(dir.evict_expired(ticket.expires_at_ms()), 1);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn artifact_sign_verify_log_idempotency_and_profile(
        seed in any::<[u8; 32]>(),
        msg in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let doc = Kind::Document(Document {
            media_type: "application/json".to_owned(),
            content: serde_json::json!({ "text": msg }),
        });

        let mut log = ArtifactLog::default();
        let a1 = log.sign(&sk, &doc).unwrap();
        prop_assert!(a1.verify().is_ok());
        prop_assert_eq!(a1.seq, 1);
        prop_assert_eq!(a1.parsed().unwrap(), Some(doc.clone()));

        let json_bytes = serde_json::to_vec(&a1).unwrap();
        prop_assert_eq!(record_profile(&json_bytes), Ok(RecordProfile::LegacyArtifactJson));
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        prop_assert_eq!(log.insert(a1.clone()).unwrap(), Stored::New);
        prop_assert_eq!(log.insert(a1.clone()).unwrap(), Stored::Duplicate);
        prop_assert_eq!(log.head_seq(&a1.author), 1);

        // Sequence gap is refused
        let gap = SignedArtifact::sign(
            &sk,
            3,
            &a1.hash,
            "document",
            serde_json::json!({ "media_type": "application/json", "content": {} }),
        ).unwrap();
        prop_assert!(log.insert(gap).is_err());
    }

    #[test]
    fn relay_gate_forwarding_dedupe_auth_and_hop_cap(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        seq in 1u64..10_000,
        at in 1_000u64..100_000,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);
        prop_assume!(relay1_sk.verifying_key() != relay2_sk.verifying_key());

        let env = ChainedEnvelope::signed(
            &origin_sk,
            "group-alpha",
            seq,
            vec![],
            "note",
            ChainedContent::Inline { bytes: payload },
            at,
        ).unwrap();
        let origin_hex = env.origin.clone();
        let msg_id = env.message_id().unwrap();
        let msg = RelayedMessage::new(env);

        // Unauthorized origin is refused
        let mut unauth_gate = RelayGate::new(&relay1_sk, AllowlistFrontier::new());
        prop_assert!(matches!(
            unauth_gate.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected at");

        // Authorized origin forwards once, preserves message_id, then dedupes
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-alpha", &origin_hex);
        let mut gate1 = RelayGate::with_max_hops(&relay1_sk, frontier.clone(), 1);

        let forwarded = match gate1.decide(&msg, at + 1) {
            GateDecision::Forward(m) => m,
            GateDecision::Refuse(r) => prop_assert!(false, "unexpected refusal: {r}"),
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), msg_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate1.forwarded(), 1);

        // Duplicate delivery on gate1 is refused
        prop_assert!(matches!(
            gate1.decide(&msg, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        ));

        // Forwarding the 1-hop message into a gate with max_hops = 1 refuses with CapReached
        let mut gate2 = RelayGate::with_max_hops(&relay2_sk, frontier, 1);
        prop_assert!(matches!(
            gate2.decide(&forwarded, at + 3),
            GateDecision::Refuse(GateRefusal::CapReached)
        ));
    }
}
