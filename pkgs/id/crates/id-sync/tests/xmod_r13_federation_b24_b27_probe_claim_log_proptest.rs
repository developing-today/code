//! Cross-module property-based invariants across federation slices
//! `b24_topology_probe`, `b27_claim_log`, and `b05_signer_binding` (Run 13).
//!
//! Verifies:
//! 1. `b24_topology_probe::Prober` configuration validation (`SelfProbe`,
//!    `ZeroDuration`), request/response signed lifecycle, tamper and nonce
//!    mismatch rejection, and disable/enable state transitions.
//! 2. `b27_claim_log::ClaimLog` wire encode/decode roundtrip, `BindingRegistry`
//!    fail-closed signature binding, claim/reply subject linkage, and
//!    statement size enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_b24_topology_probe_lifecycle_and_tamper_rejection(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
        interval in 10u64..300,
        jitter in 0u64..30,
        timeout in 5u64..60,
        ttl in 10u64..300,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let prober_vk = prober_key.verifying_key();
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let peer_vk = peer_key.verifying_key();

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe and zero durations fail closed.
        let self_peers = BTreeMap::from([("node-a".to_owned(), prober_vk)]);
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), prober_key.clone(), "s".to_owned(), cfg, self_peers, now).unwrap_err(),
            ConfigError::SelfProbe
        );
        let zero_cfg = ProbeConfig { timeout: 0, ..cfg };
        let peers = BTreeMap::from([("node-b".to_owned(), peer_vk)]);
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), prober_key.clone(), "s".to_owned(), zero_cfg, peers.clone(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_key,
            "scope-r13".to_owned(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);
        let req = prober.start("node-b", nonce, now).unwrap();
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::InFlight));

        // Wrong target or expired request is refused by responder.
        prop_assert_eq!(
            respond(&peer_key, "node-other", &req, &prober_vk, now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "node-b", &req, &prober_vk, req.expires_at),
            Err(RespondError::Expired)
        );

        // Valid response succeeds, while tampered signature or wrong nonce fails closed.
        let resp_time = now + 1;
        let resp = respond(&peer_key, "node-b", &req, &prober_vk, resp_time).unwrap();

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, resp_time), Err(ProbeError::BadSignature));

        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_nonce, resp_time), Err(ProbeError::WrongNonce));

        // Accepting valid response clears in_flight and populates evidence.
        prop_assert_eq!(prober.receive(&resp, resp_time), Ok(()));
        prop_assert!(!prober.in_flight("node-b"));
        prop_assert!(prober.evidence("node-b", resp_time).is_some());
        prop_assert!(prober.observation(resp_time).is_some());

        // Disabling prevents new probes.
        prober.disable();
        prop_assert_eq!(
            prober.start("node-b", nonce, resp_time + interval + jitter + 1),
            Err(ProbeError::Disabled)
        );
    }

    #[test]
    fn prop_b27_claim_log_roundtrip_binding_and_reply_linkage(
        author_seed in any::<[u8; 32]>(),
        replier_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        mut reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..64),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..100_000,
    ) {
        if reply_id == claim_id {
            reply_id[0] ^= 0x01;
        }
        let author_key = SigningKey::from_bytes(&author_seed);
        let author_vk = author_key.verifying_key().to_bytes();
        let replier_key = SigningKey::from_bytes(&replier_seed);
        let replier_vk = replier_key.verifying_key().to_bytes();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "server-x".to_owned(),
            author_key: author_vk,
            subject: "server-y".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at + 3_600,
        };
        let signed_claim = sign_event(&claim_body, &author_key);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire).unwrap(), signed_claim);

        let mut registry = BindingRegistry::new();
        let mut log = ClaimLog::new();

        // Unbound author fails closed.
        prop_assert!(log.append(&registry, &claim_wire).is_err());
        prop_assert!(log.is_empty());

        // Bind author and append claim.
        registry.bind("server-x", author_vk).unwrap();
        let appended_id = log.append(&registry, &claim_wire).unwrap();
        prop_assert_eq!(appended_id, claim_id);
        prop_assert_eq!(log.len(), 1);

        // Oversized statement fails closed with StatementTooLarge.
        let mut huge_body = claim_body.clone();
        huge_body.event_id[0] ^= 0xff;
        huge_body.statement = vec![b'a'; MAX_STATEMENT_BYTES + 1];
        let huge_wire = sign_event(&huge_body, &author_key).encode();
        prop_assert!(matches!(
            log.append(&registry, &huge_wire),
            Err(ClaimError::StatementTooLarge { .. })
        ), "expected Err(StatementTooLarge)");

        // Bind replier (if distinct key) and test reply subject linkage.
        let (reply_author, reply_signing_key, reply_vk) = if replier_vk != author_vk {
            registry.bind("server-y", replier_vk).unwrap();
            ("server-y", &replier_key, replier_vk)
        } else {
            ("server-x", &author_key, author_vk)
        };

        // Reply naming a different subject must fail with SubjectMismatch.
        let bad_subj_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: reply_author.to_owned(),
            author_key: reply_vk,
            subject: "server-z".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at: issued_at + 1,
            policy_digest,
            expires_at: issued_at + 3_600,
        };
        prop_assert!(matches!(
            log.append(&registry, &sign_event(&bad_subj_reply, reply_signing_key).encode()),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected Err(SubjectMismatch)");

        // Reply naming the same subject succeeds.
        let good_reply = EventBody {
            subject: "server-y".to_owned(),
            ..bad_subj_reply
        };
        let appended_reply = log
            .append(&registry, &sign_event(&good_reply, reply_signing_key).encode())
            .unwrap();
        prop_assert_eq!(appended_reply, reply_id);
        prop_assert_eq!(log.len(), 2);
    }
}
