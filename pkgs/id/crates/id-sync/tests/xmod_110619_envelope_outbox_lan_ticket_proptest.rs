//! Cross-module property-based tests for `envelope_outbox` and `lan_ticket`
//! (audit batch `20261223-110619`, slice `envelope_outbox_lan_ticket`).
//!
//! ABI.md drift audit (Run 84): pure Rust cross-module proptest suite for
//! `envelope_outbox` and `lan_ticket`; exposes no FFI/ABI symbols or host
//! shims and introduces no drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_core::hex::hex_encode;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload};
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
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

fn sample_endpoint_ticket(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)), port.max(1024));
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_ticket(
    signer: &SigningKey,
    ep_seed: [u8; 32],
    world_id: &str,
    instance_id: &str,
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
    facts_hash: [u8; 32],
) -> Result<Shape2Ticket, LanTicketError> {
    let payload = Shape2TicketPayload {
        endpoint_ticket: sample_endpoint_ticket(ep_seed, 4433),
        world_id: world_id.to_owned(),
        app_id: "chess".to_owned(),
        instance_id: instance_id.to_owned(),
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec!["https://relay.community.example:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
            4433,
        )],
        facts_hash,
        path_status,
        issued_at_ms,
        ttl_ms,
    };
    Shape2Ticket::sign(payload, signer)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_shape2_ticket_sign_verify_and_uri_roundtrip(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9-]{2,16}",
        instance_id in "[a-z0-9-]{2,16}",
        path_status in arb_path_kind(),
        issued_at_ms in 1_000_u64..1_000_000_000_u64,
        ttl_ms in 1_u64..86_400_000_u64,
        facts_hash in any::<[u8; 32]>(),
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let ticket = make_ticket(
            &signer,
            ep_seed,
            &world_id,
            &instance_id,
            path_status,
            issued_at_ms,
            ttl_ms,
            facts_hash,
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;

        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires));

        let parsed_ep = ticket.verify(Some(issued_at_ms)).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(parsed_ep.to_string(), ticket.endpoint_ticket.clone());
        prop_assert!(matches!(
            ticket.verify(Some(expires)),
            Err(LanTicketError::Expired { .. })
        ), "expected Expired");

        let uri = ticket.to_uri().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&decoded, &ticket);

        // Wrong prefix must fail closed with InvalidUriPrefix.
        let bad_prefix = uri.replacen(SHAPE2_TICKET_URI_PREFIX, "https://invalid/", 1);
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&bad_prefix, None),
            Err(LanTicketError::InvalidUriPrefix)
        ));
    }

    #[test]
    fn prop_lan_directory_enforces_capacity_signer_pinning_and_expiry(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        cap in 0_usize..=4,
        issued_at_ms in 10_000_u64..500_000_u64,
        ttl_ms in 5_000_u64..60_000_u64,
    ) {
        prop_assume!(key_seed_a != key_seed_b);
        let signer_a = SigningKey::from_bytes(&key_seed_a);
        let signer_b = SigningKey::from_bytes(&key_seed_b);
        prop_assume!(signer_a.verifying_key().to_bytes() != signer_b.verifying_key().to_bytes());

        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap.max(1));

        let t0 = make_ticket(
            &signer_a,
            [1; 32],
            "world-1",
            "inst-0",
            ConnectionPathKind::EncryptedRelay,
            issued_at_ms,
            ttl_ms,
            [0xAA; 32],
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;
        dir.upsert_ticket(t0.clone(), "Match 0", 1, 4, issued_at_ms).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(dir.len(), 1);

        // Different signer for same unexpired (world_id, instance_id) must fail closed.
        let spoof = make_ticket(
            &signer_b,
            [2; 32],
            "world-1",
            "inst-0",
            ConnectionPathKind::LanDirect,
            issued_at_ms + 1,
            ttl_ms,
            [0xBB; 32],
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(
            dir.upsert_ticket(spoof, "Spoof", 1, 4, issued_at_ms + 1),
            Err(LanTicketError::SignerMismatch { .. })
        ), "expected SignerMismatch");

        // Strictly older issued_at_ms from same signer must fail closed with StaleTicket.
        let stale = make_ticket(
            &signer_a,
            [1; 32],
            "world-1",
            "inst-0",
            ConnectionPathKind::LanDirect,
            issued_at_ms - 1,
            ttl_ms + 10,
            [0xCC; 32],
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(
            dir.upsert_ticket(stale, "Stale", 1, 4, issued_at_ms + 1),
            Err(LanTicketError::StaleTicket { .. })
        ), "expected StaleTicket");

        // Capacity bound holds under additional distinct instances.
        for idx in 1..=(cap.max(1) + 2) {
            let t = make_ticket(
                &signer_a,
                [idx as u8; 32],
                "world-1",
                &format!("inst-{idx}"),
                ConnectionPathKind::LanDirect,
                issued_at_ms + idx as u64,
                ttl_ms,
                [idx as u8; 32],
            ).map_err(|e| TestCaseError::fail(e.to_string()))?;
            dir.upsert_ticket(t, format!("Match {idx}"), 1, 4, issued_at_ms + idx as u64).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(dir.len() <= dir.max_entries());
        }

        // Expiry eviction removes all expired entries cleanly.
        let after_expiry = issued_at_ms + ttl_ms + 100;
        let evicted = dir.evict_expired(after_expiry);
        prop_assert!(evicted >= 1);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn prop_outbox_enqueue_retry_finish_withdraw_and_replay(
        key_seed in any::<[u8; 32]>(),
        at_ms in 1_000_u64..10_000_000_u64,
        finish_refused in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("outbox.jsonl");
        let signer = SigningKey::from_bytes(&key_seed);
        let from = hex_encode(&signer.verifying_key().to_bytes());
        let to = hex_encode(&[0x22; 32]);

        let env_a = Envelope::signed(
            &signer,
            EnvelopeKind::FriendRequest,
            &from,
            &to,
            "world-a",
            None,
            at_ms,
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let env_b = Envelope::signed(
            &signer,
            EnvelopeKind::FriendAccept,
            &from,
            &to,
            "world-a",
            Some(&env_a.id),
            at_ms + 1,
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;

        let id_a = Payload::Envelope(env_a.clone()).key(&to);
        prop_assert_eq!(&id_a, &env_a.id);

        {
            let mut outbox = Outbox::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            outbox.enqueue(&to, env_a.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
            outbox.enqueue(&to, env_b.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(outbox.due(at_ms).contains(&env_a.id));
            prop_assert!(outbox.due(at_ms).contains(&env_b.id));

            outbox.record(&env_a.id, at_ms, Outcome::Retry("transient".to_owned())).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let e_retry = outbox.entry(&env_a.id).unwrap();
            prop_assert_eq!(e_retry.attempts, 1);
            prop_assert!(e_retry.next_at > at_ms);
            prop_assert!(e_retry.finish.is_none());

            let final_outcome = if finish_refused {
                Outcome::Refused("rejected".to_owned())
            } else {
                Outcome::Delivered
            };
            outbox.record(&env_a.id, e_retry.next_at, final_outcome).map_err(|e| TestCaseError::fail(e.to_string()))?;
            outbox.withdraw(&env_b.id).map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        // Reopen journal and verify exact state reconstruction.
        let reopened = Outbox::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let expected_finish = if finish_refused {
            Finish::Refused
        } else {
            Finish::Delivered
        };
        let e_a = reopened.entry(&env_a.id).unwrap();
        prop_assert_eq!(e_a.finish, Some(expected_finish));
        prop_assert!(reopened.entry(&env_b.id).is_none());
        prop_assert!(reopened.due(u64::MAX).is_empty());
    }

    #[test]
    fn prop_outbox_gives_up_after_max_attempts(
        key_seed in any::<[u8; 32]>(),
        start_ms in 1_000_u64..1_000_000_u64,
    ) {
        let dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("outbox-max.jsonl");
        let signer = SigningKey::from_bytes(&key_seed);
        let from = hex_encode(&signer.verifying_key().to_bytes());
        let to = hex_encode(&[0x33; 32]);
        let env = Envelope::signed(
            &signer,
            EnvelopeKind::FriendRequest,
            &from,
            &to,
            "world-b",
            None,
            start_ms,
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut outbox = Outbox::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
        outbox.enqueue(&to, env.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut now = start_ms;
        for attempt in 1..=MAX_ATTEMPTS {
            outbox.record(&env.id, now, Outcome::Retry(format!("err-{attempt}"))).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let entry = outbox.entry(&env.id).unwrap();
            now = entry.next_at;
        }
        let finished = outbox.entry(&env.id).unwrap();
        prop_assert_eq!(finished.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(finished.finish, Some(Finish::GaveUp));
        prop_assert!(outbox.due(u64::MAX).is_empty());

        let reopened = Outbox::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(reopened.entry(&env.id).unwrap().finish, Some(Finish::GaveUp));
    }
}
