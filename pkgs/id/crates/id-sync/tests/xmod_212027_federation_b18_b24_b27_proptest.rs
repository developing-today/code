//! Property-based invariants for federation slices B18 (`b18_query_privacy`),
//! B24 (`b24_topology_probe`), and B27 (`b27_claim_log`)
//! (`#10264`, `#10265`, `#10231`, `#9106`, `#4406`, `#20785`).
//!
//! Slice modules are included by path following the federation registry
//! convention (`9110-02`) used by `tests/federation_b18.rs`,
//! `tests/federation_b24.rs`, and `tests/federation_b27.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b23_routing_state.rs"]
#[allow(dead_code)]
mod b23_routing_state;

#[path = "../src/federation/slices/b18_query_privacy.rs"]
#[allow(dead_code)]
mod b18_query_privacy;

#[path = "../src/federation/slices/b24_topology_probe.rs"]
#[allow(dead_code)]
mod b24_topology_probe;

#[path = "../src/federation/slices/b27_claim_log.rs"]
#[allow(dead_code)]
mod b27_claim_log;

use std::collections::{BTreeMap, BTreeSet};

use b05_signer_binding::BindingRegistry;
use b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use b20_request_identity::RequestId;
use b23_routing_state::LinkStatus;
use b24_topology_probe::{ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond};
use b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn peer_key(tag: u8) -> [u8; 32] {
    [tag; 32]
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // -----------------------------------------------------------------------
    // B18: Query privacy policy, release, and gate invariants
    // -----------------------------------------------------------------------

    #[test]
    fn b18_release_and_gate_invariants(
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        relay_req in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 1_000u64..500_000u64,
        ttl in 1u64..100_000u64,
    ) {
        let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        let relay = relay_req && include_origin;
        if include_origin {
            fields.insert(Field::Origin);
        }
        let decision = if fields.len() == Field::ALL.len() {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let p_auth = peer_key(1);
        let p_unauth = peer_key(2);
        let scope = b"world/alpha".to_vec();

        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([p_auth]),
                fields: fields.clone(),
                retention_secs,
                relay,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId([0x11; 32]),
            origin: [0x22; 32],
            scope: scope.clone(),
            terms: b"tag:rust".to_vec(),
            limit: Some(25),
            expires_at,
        };

        // Expired queries release nothing.
        prop_assert_eq!(
            release(&policy, &query, &[p_auth, p_unauth], expires_at),
            Err(ReleaseError::Expired)
        );

        // Duplicate candidates are deduplicated; only authorized peer is released.
        let rel = release(&policy, &query, &[p_auth, p_auth, p_unauth], now).unwrap();
        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.recipients(), BTreeSet::from([p_auth]));
        prop_assert_eq!(rel.withheld.get(&p_unauth), Some(&Withheld::NotAuthorized));

        let disc = rel.sends.get(&p_auth).unwrap();
        prop_assert_eq!(disc.fields(), fields);
        prop_assert!(disc.retain_until <= expires_at);
        prop_assert_eq!(disc.relay, relay);

        // Gate enforces exact disclosure, peer authorization, and expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(p_unauth, disc, now), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.terms.push(b'!');
        prop_assert_eq!(gate.send(p_auth, &tampered, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.send(p_auth, disc, expires_at), Err(GateError::Expired));
        prop_assert_eq!(gate.sent().len(), 0);

        prop_assert!(gate.send(p_auth, disc, now).is_ok());
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, p_auth);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }

    #[test]
    fn b18_policy_rejects_invalid_configurations(
        excess in 1u64..10_000u64,
    ) {
        let scope = b"world/beta".to_vec();
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();
        let one_peer = BTreeSet::from([peer_key(7)]);

        // Zero retention rejected.
        let mut zero_ret = BTreeMap::new();
        zero_ret.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: all_fields.clone(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(zero_ret),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // Above ceiling rejected.
        let mut high_ret = BTreeMap::new();
        high_ret.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: all_fields.clone(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(excess),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(high_ret),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without Origin rejected.
        let mut relay_no_origin = BTreeMap::new();
        relay_no_origin.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: BTreeSet::from([Field::Terms, Field::Scope]),
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(relay_no_origin),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // Decision mismatch rejected (Accepted when withholding optional fields).
        let mut mismatch = BTreeMap::new();
        mismatch.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer,
                fields: BTreeSet::from([Field::Terms, Field::Scope]),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(mismatch),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    // -----------------------------------------------------------------------
    // B24: Nonce-bound topology probe invariants
    // -----------------------------------------------------------------------

    #[test]
    fn b24_probe_roundtrip_tamper_expiry_and_disable_invariants(
        prober_seed in 1u8..=50u8,
        peer_seed in 51u8..=100u8,
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        interval in 10u64..500u64,
        jitter in 0u64..50u64,
        timeout in 5u64..200u64,
        ttl in 10u64..500u64,
    ) {
        let prober_key = signing_key(prober_seed);
        let peer_key = signing_key(peer_seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe rejected.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), prober_key.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key.clone(),
                "scope-1".to_owned(),
                cfg,
                self_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::SelfProbe
        );

        // Zero timeout rejected.
        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key.clone(),
                "scope-1".to_owned(),
                ProbeConfig { timeout: 0, ..cfg },
                peers.clone(),
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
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
        prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);

        let req = prober.start("node-b", nonce, now).unwrap();
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::InFlight));

        // Responder refuses wrong target and expired request.
        prop_assert_eq!(
            respond(&peer_key, "node-c", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(
                &peer_key,
                "node-b",
                &req,
                &prober_key.verifying_key(),
                req.expires_at,
            ),
            Err(RespondError::Expired)
        );

        let resp_time = now.saturating_add(1);
        let resp = respond(
            &peer_key,
            "node-b",
            &req,
            &prober_key.verifying_key(),
            resp_time,
        )
        .unwrap();

        // Tampered nonce is refused without clearing in_flight.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(
            prober.receive(&bad_nonce, resp_time),
            Err(ProbeError::WrongNonce)
        );
        prop_assert!(prober.in_flight("node-b"));

        // Valid response clears in_flight and records Reachable evidence for ttl.
        prop_assert!(prober.receive(&resp, resp_time).is_ok());
        prop_assert!(!prober.in_flight("node-b"));

        let ev = prober.evidence("node-b", resp_time).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.expires_at, resp_time.saturating_add(ttl));

        let obs = prober.observation(resp_time).unwrap();
        prop_assert_eq!(obs.observer, "node-a");
        prop_assert_eq!(obs.links.get("node-b"), Some(&LinkStatus::Reachable));
        prop_assert!(prober.evidence("node-b", ev.expires_at).is_none());

        // Disable drops state and blocks starts; enable makes peer due again.
        prober.disable();
        prop_assert!(prober.evidence("node-b", resp_time).is_none());
        prop_assert_eq!(
            prober.start("node-b", nonce, resp_time),
            Err(ProbeError::Disabled)
        );

        let resume_at = resp_time.saturating_add(5);
        prober.enable(resume_at);
        prop_assert_eq!(prober.due(resume_at), vec!["node-b".to_owned()]);
        let req2 = prober.start("node-b", nonce, resume_at).unwrap();
        let expired = prober.expire(req2.expires_at);
        prop_assert_eq!(expired, vec!["node-b".to_owned()]);
        let unreach = prober.evidence("node-b", req2.expires_at).unwrap();
        prop_assert_eq!(unreach.status, LinkStatus::Unreachable);
    }

    // -----------------------------------------------------------------------
    // B27: Signed append-only claim log invariants
    // -----------------------------------------------------------------------

    #[test]
    fn b27_claim_reply_roundtrip_and_zero_reputation_delta(
        accuser_seed in 1u8..=50u8,
        accused_seed in 51u8..=100u8,
        claim_id in any::<[u8; 32]>(),
        reply_byte in 1u8..=255u8,
        statement in prop::collection::vec(any::<u8>(), 1..=128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in 1_000u64..100_000u64,
    ) {
        let accuser_key = signing_key(accuser_seed);
        let accused_key = signing_key(accused_seed);
        let mut reply_id = claim_id;
        reply_id[0] = reply_id[0].wrapping_add(reply_byte);

        let mut registry = BindingRegistry::new();
        registry
            .bind("server-x", accuser_key.verifying_key().to_bytes())
            .unwrap();
        registry
            .bind("server-y", accused_key.verifying_key().to_bytes())
            .unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "server-x".to_owned(),
            author_key: accuser_key.verifying_key().to_bytes(),
            subject: "server-y".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest: [0x33; 32],
            expires_at: issued_at.saturating_add(3_600),
        };
        let signed_claim = sign_event(&claim_body, &accuser_key);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire).unwrap(), signed_claim);

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.append(&registry, &claim_wire).unwrap(), claim_id);
        prop_assert_eq!(log.len(), 1);

        // Duplicate id is refused.
        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        // Reply naming a different subject is refused.
        let wrong_subject_reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: "server-y".to_owned(),
                author_key: accused_key.verifying_key().to_bytes(),
                subject: "server-z".to_owned(),
                in_reply_to: Some(claim_id),
                statement: reply_stmt.clone(),
                issued_at: issued_at.saturating_add(10),
                policy_digest: [0x33; 32],
                expires_at: issued_at.saturating_add(3_600),
            },
            &accused_key,
        );
        prop_assert!(matches!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected Err(SubjectMismatch)");

        // Reply naming the same subject is admitted; all evidence has zero reputation delta.
        let valid_reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: "server-y".to_owned(),
                author_key: accused_key.verifying_key().to_bytes(),
                subject: "server-y".to_owned(),
                in_reply_to: Some(claim_id),
                statement: reply_stmt,
                issued_at: issued_at.saturating_add(10),
                policy_digest: [0x33; 32],
                expires_at: issued_at.saturating_add(3_600),
            },
            &accused_key,
        );
        let reply_wire = valid_reply.encode();
        prop_assert_eq!(SignedEvent::decode(&reply_wire).unwrap(), valid_reply);
        prop_assert_eq!(log.append(&registry, &reply_wire).unwrap(), reply_id);
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b27_rejects_empty_oversized_and_unbound_entries(
        seed in 101u8..=200u8,
        event_id in any::<[u8; 32]>(),
    ) {
        let key = signing_key(seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("server-a", key.verifying_key().to_bytes())
            .unwrap();
        let mut log = ClaimLog::new();

        // Empty statement rejected.
        let empty_stmt = sign_event(
            &EventBody {
                event_id,
                kind: EventKind::Claim,
                author: "server-a".to_owned(),
                author_key: key.verifying_key().to_bytes(),
                subject: "server-b".to_owned(),
                in_reply_to: None,
                statement: Vec::new(),
                issued_at: 100,
                policy_digest: [0x44; 32],
                expires_at: 200,
            },
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_stmt.encode()),
            Err(ClaimError::EmptyStatement)
        );

        // Oversized statement rejected.
        let big_stmt = sign_event(
            &EventBody {
                event_id,
                kind: EventKind::Claim,
                author: "server-a".to_owned(),
                author_key: key.verifying_key().to_bytes(),
                subject: "server-b".to_owned(),
                in_reply_to: None,
                statement: vec![b'x'; MAX_STATEMENT_BYTES + 1],
                issued_at: 100,
                policy_digest: [0x44; 32],
                expires_at: 200,
            },
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &big_stmt.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound identity rejected before crypto acceptance.
        let unbound = sign_event(
            &EventBody {
                event_id,
                kind: EventKind::Claim,
                author: "server-unbound".to_owned(),
                author_key: key.verifying_key().to_bytes(),
                subject: "server-b".to_owned(),
                in_reply_to: None,
                statement: b"allegation".to_vec(),
                issued_at: 100,
                policy_digest: [0x44; 32],
                expires_at: 200,
            },
            &key,
        );
        prop_assert!(matches!(
            log.append(&registry, &unbound.encode()),
            Err(ClaimError::Binding(_))
        ));
    }
}
