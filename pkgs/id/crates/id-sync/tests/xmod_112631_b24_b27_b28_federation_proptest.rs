//! Cross-module property-based tests for federation slices B24 (`b24_topology_probe`),
//! B27 (`b27_claim_log`), and B28 (`b28_takeover_response`)
//! (Run 20261224-112631, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use proptest::prelude::*;

use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};

proptest! {
    #[test]
    fn b24_prober_nonce_bound_roundtrip_and_tamper_rejection(
        prober_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 1_000_u64..100_000_u64,
        timeout in 5_u64..500_u64,
        ttl in 10_u64..1_000_u64,
        jitter in prop_oneof![0_u64..100_u64, Just(u64::MAX)],
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let target_key = SigningKey::from_bytes(&target_seed);

        let cfg = ProbeConfig {
            interval: 60,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe and zero duration must be refused.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), prober_key.verifying_key());
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), prober_key.clone(), "scope-1".to_owned(), cfg, self_peers, now)
                .unwrap_err(),
            ConfigError::SelfProbe,
        );

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), target_key.verifying_key());
        let bad_cfg = ProbeConfig { timeout: 0, ..cfg };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), prober_key.clone(), "scope-1".to_owned(), bad_cfg, peers.clone(), now)
                .unwrap_err(),
            ConfigError::ZeroDuration,
        );

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        let req = prober.start("node-b", nonce, now).unwrap();
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::InFlight));

        // Responder checks target and expiry.
        prop_assert_eq!(
            respond(&target_key, "node-other", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe),
        );
        prop_assert_eq!(
            respond(&target_key, "node-b", &req, &prober_key.verifying_key(), now.saturating_add(timeout)),
            Err(RespondError::Expired),
        );

        let resp = respond(&target_key, "node-b", &req, &prober_key.verifying_key(), now + 1).unwrap();

        // Tampering with nonce or scope must fail without consuming in-flight state.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_nonce, now + 2), Err(ProbeError::WrongNonce));
        prop_assert!(prober.in_flight("node-b"));

        let mut bad_scope = resp.clone();
        bad_scope.scope = "wrong-scope".to_owned();
        prop_assert_eq!(prober.receive(&bad_scope, now + 2), Err(ProbeError::WrongScope));
        prop_assert!(prober.in_flight("node-b"));

        // Valid response marks reachable and populates observation.
        prober.receive(&resp, now + 2).unwrap();
        prop_assert!(!prober.in_flight("node-b"));
        let ev = prober.evidence("node-b", now + 2).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(now + 2));

        let obs = prober.observation(now + 2).unwrap();
        prop_assert_eq!(obs.links.get("node-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(obs.expires_at, ev.expires_at);

        // Disable clears all probe-derived state.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.fresh_evidence_count(now + 2), 0);
        prop_assert!(prober.observation(now + 2).is_none());
    }

    #[test]
    fn b27_claim_log_roundtrip_reply_rules_and_zero_reputation_delta(
        author_seed in any::<[u8; 32]>(),
        subject_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(claim_id != reply_id);
        let author_key = SigningKey::from_bytes(&author_seed);
        let subject_key = SigningKey::from_bytes(&subject_seed);
        prop_assume!(author_key.verifying_key().to_bytes() != subject_key.verifying_key().to_bytes());

        let mut registry = BindingRegistry::new();
        registry.bind("srv-a", author_key.verifying_key().to_bytes()).unwrap();
        registry.bind("srv-b", subject_key.verifying_key().to_bytes()).unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "srv-a".to_owned(),
            author_key: author_key.verifying_key().to_bytes(),
            subject: "srv-b".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest: [7; 32],
            expires_at,
        };
        let signed_claim = sign_event(&claim_body, &author_key);
        let wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&wire).unwrap(), signed_claim);

        // Trailing bytes must be rejected.
        let mut with_extra = wire.clone();
        with_extra.push(0x42);
        prop_assert_eq!(SignedEvent::decode(&with_extra), Err(ClaimError::Malformed));

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &wire).unwrap(), claim_id);
        prop_assert_eq!(log.append(&registry, &wire), Err(ClaimError::DuplicateId(claim_id)));

        // Oversized statement is rejected.
        let mut huge_body = claim_body.clone();
        huge_body.event_id = reply_id;
        huge_body.statement = vec![0xAA; MAX_STATEMENT_BYTES + 1];
        let huge_wire = sign_event(&huge_body, &author_key).encode();
        prop_assert_eq!(
            log.append(&registry, &huge_wire),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            }),
        );

        // Reply with wrong subject is rejected.
        let wrong_subj_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "srv-b".to_owned(),
            author_key: subject_key.verifying_key().to_bytes(),
            subject: "srv-other".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at,
            policy_digest: [7; 32],
            expires_at,
        };
        let wrong_wire = sign_event(&wrong_subj_reply, &subject_key).encode();
        prop_assert!(matches!(
            log.append(&registry, &wrong_wire),
            Err(ClaimError::SubjectMismatch { .. }),
        ), "expected Err");

        // Valid reply appends cleanly; all evidence has zero reputation delta.
        let valid_reply = EventBody {
            subject: "srv-b".to_owned(),
            ..wrong_subj_reply
        };
        let reply_wire = sign_event(&valid_reply, &subject_key).encode();
        prop_assert_eq!(log.append(&registry, &reply_wire).unwrap(), reply_id);
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b28_takeover_blast_radius_ignores_claimed_time_and_blocks_hostile_attestation(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        ext_seed in any::<[u8; 32]>(),
        suspected_from in 100_u64..500_u64,
        prior_offset in 1_u64..50_u64,
        suspect_offset in 0_u64..50_u64,
        undetermined in any::<bool>(),
    ) {
        let k1 = SigningKey::from_bytes(&k1_seed);
        let k2 = SigningKey::from_bytes(&k2_seed);
        let ext = SigningKey::from_bytes(&ext_seed);
        let k1_pub = k1.verifying_key().to_bytes();
        let k2_pub = k2.verifying_key().to_bytes();
        let ext_pub = ext.verifying_key().to_bytes();
        prop_assume!(k1_pub != k2_pub && k1_pub != ext_pub && k2_pub != ext_pub);

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-x", k1_pub, 10).unwrap();

        let prior_at = suspected_from - prior_offset;
        let suspect_at = suspected_from + suspect_offset;
        let now = suspect_at + 10;

        // Backdated issuer_claimed_at (1) on the suspect record must never classify it as Prior.
        responder
            .admit("rec-prior", [1; 32], k1_pub, "srv-x", prior_at, Some(now), b"p".to_vec())
            .unwrap();
        responder
            .admit("rec-suspect", [2; 32], k1_pub, "srv-x", suspect_at, Some(1), b"s".to_vec())
            .unwrap();

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let radius = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-x".to_owned(),
                    kind,
                    suspected_from,
                },
                now,
            )
            .unwrap();

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(radius.cause, expected_cause);
        prop_assert_eq!(radius.in_window(Window::Prior), BTreeSet::from(["rec-prior".to_owned()]));
        prop_assert_eq!(radius.in_window(Window::Suspect), BTreeSet::from(["rec-suspect".to_owned()]));
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate),
        );

        // Rotating to a new key on the hostile server must still be refused by HostileLineage.
        responder.rotate("srv-x", k2_pub, now + 1, 10).unwrap();
        prop_assert_eq!(
            responder.decision(&k2_pub, "other-peer", now + 2),
            Err(Refusal::HostileLineage),
        );

        // Hostile lineage key cannot attest; independent external key can.
        let hostile_sig = k2.sign(b"s").to_bytes();
        prop_assert_eq!(
            responder.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: k2_pub,
                    signature: hostile_sig,
                },
                now + 3,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage),
        );

        let ext_sig = ext.sign(b"s").to_bytes();
        let method = responder
            .revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: ext_pub,
                    signature: ext_sig,
                },
                now + 4,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Valid),
        );
    }
}
