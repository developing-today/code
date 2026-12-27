//! ABI.md drift audit (2026-12-26T18:03:57Z, base 1f874806f30f): pure safe Rust
//! federation property tests (B03/B04/B17/B18); zero FFI exports, host shims,
//! or Roc platform bindings. No drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`
//! (Refs #20792, Refs #20785).
//!
//! Cross-module property-based tests for federation slices B03 (replay
//! guard), B04 (signature suites), B17 (query grants), and B18 (query
//! privacy) (`Refs #10206`, `Refs #10207`, `Refs #10264`, `Refs #9106`,
//! `Refs #4406`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b03_replay_guard.rs"]
#[allow(dead_code)]
mod b03_replay_guard;

#[path = "../src/federation/slices/b04_signature_suites.rs"]
#[allow(dead_code)]
mod b04_signature_suites;

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b17_query_grants.rs"]
#[allow(dead_code)]
mod b17_query_grants;

#[path = "../src/federation/slices/b18_query_privacy.rs"]
#[allow(dead_code)]
mod b18_query_privacy;

use std::collections::{BTreeMap, BTreeSet};

use b03_replay_guard::{FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard};
use b04_signature_suites::{
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite,
    signing_preimage,
};
use b17_query_grants::{OriginQuery, QueryError};
use b18_query_privacy::{
    Decision, Disclose, Field, Gate, PrivacyPolicy, Query, ReleaseError, ScopePolicy, release,
};
use b20_request_identity::{OriginKey, PeerKey, QueryBinding, RequestId};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b03_replay_guard_enforces_at_most_once_conflict_and_clock_monotonicity(
        id_byte in 1u8..=255u8,
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        max_age in 10u64..1_000u64,
        max_future_skew in 0u64..100u64,
        now in 2_000u64..10_000u64,
    ) {
        prop_assume!(payload_a != payload_b);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 16);

        // Zero event_id is always rejected as MalformedEnvelope.
        let zero_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(zero_ev.clone(), now),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected MalformedEnvelope");

        // Fresh non-zero event is admitted once.
        let mut event_id = [0u8; 32];
        event_id[0] = id_byte;
        let ev = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at: now,
        };
        let accepted = guard.admit(ev.clone(), now).unwrap();
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(now));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Re-presenting identical event fails with Replay.
        prop_assert!(matches!(
            guard.admit(ev.clone(), now),
            Err(ReplayError::Replay { .. })
        ), "expected Replay");

        // Same event_id with different payload fails with BindingConflict.
        let conflict = PresentedEvent {
            event_id,
            payload_digest: payload_b,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(conflict.clone(), now),
            Err(ReplayError::BindingConflict { .. })
        ), "expected BindingConflict");

        // Regressing logical clock fails closed with ClockRegressed.
        prop_assert!(matches!(
            guard.admit(ev.clone(), now - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected ClockRegressed");

        // Event older than max_age fails with Expired.
        let mut old_id = [1u8; 32];
        old_id[1] = id_byte;
        let expired = PresentedEvent {
            event_id: old_id,
            payload_digest: payload_a,
            issued_at: now - max_age - 1,
        };
        prop_assert!(matches!(
            guard.admit(expired.clone(), now),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");
    }

    #[test]
    fn b04_signature_suite_registry_and_preimage_invariants(
        body in prop::collection::vec(any::<u8>(), 0..128),
        unknown_id in 2u16..=u16::MAX,
    ) {
        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(!reg.allows(unknown_id));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(known_suite(unknown_id).is_none());

        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(!empty_reg.allows(SUITE_ED25519_DET_CBOR_V1));

        // signing_preimage is deterministic and prefixed with SIGNATURE_DOMAIN_PREFIX.
        let p1 = signing_preimage(&body);
        let p2 = signing_preimage(&body);
        prop_assert_eq!(&p1, &p2);
        prop_assert!(p1.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert!(p1.ends_with(&body));

        // Arbitrary raw bytes fail closed in SuiteRegistry::verify without panicking.
        let vk = key_from_seed(7).verifying_key().to_bytes();
        prop_assert!(reg.verify(&body, &vk).is_err());
    }

    #[test]
    fn b17_origin_query_sign_verify_and_expiry_invariants(
        seed in 1u8..=200u8,
        nonce in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        now in 1_000u64..50_000u64,
        ttl in 1u64..1_000u64,
    ) {
        let sk = key_from_seed(seed);
        let mut query_digest = [0u8; 32];
        for (i, b) in terms.iter().enumerate() {
            query_digest[i % 32] ^= b;
        }
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at: now,
            expires_at: now + ttl,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&sk, nonce, binding);
        prop_assert!(query.verify(now).is_ok());
        prop_assert!(matches!(
            query.verify(now + ttl),
            Err(QueryError::Expired { .. })
        ), "expected Expired");

        // Tampering any signature byte fails closed.
        let mut tampered = query.clone();
        tampered.signature[0] ^= 0x01;
        prop_assert!(tampered.verify(now).is_err());
    }

    #[test]
    fn b18_privacy_policy_release_and_gate_isolation(
        req_id in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        allowed_peer in any::<[u8; 32]>(),
        blocked_peer in any::<[u8; 32]>(),
        terms in prop::collection::vec(any::<u8>(), 1..32),
        now in 1_000u64..50_000u64,
        ttl in 10u64..1_000u64,
        include_origin in any::<bool>(),
    ) {
        prop_assume!(allowed_peer != blocked_peer);
        let allowed_key = allowed_peer;
        let blocked_key = blocked_peer;

        let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if include_origin {
            fields.insert(Field::Origin);
        }
        let decision = if fields.len() == Field::ALL.len() {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let mut recipients = BTreeSet::new();
        recipients.insert(allowed_key);

        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"shared".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: fields.clone(),
                retention_secs: 60,
                relay: false,
                decision,
            }),
        );
        scopes.insert(b"private".to_vec(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let shared_query = Query {
            request_id: RequestId(req_id),
            origin: origin_bytes,
            scope: b"shared".to_vec(),
            terms: terms.clone(),
            limit: Some(5),
            expires_at: now + ttl,
        };
        let rel = release(&policy, &shared_query, &[allowed_key, blocked_key], now).unwrap();
        prop_assert!(rel.sends.contains_key(&allowed_key));
        prop_assert!(!rel.sends.contains_key(&blocked_key));
        prop_assert!(rel.withheld.contains_key(&blocked_key));
        let disc = &rel.sends[&allowed_key];
        prop_assert_eq!(disc.fields(), fields);

        // LocalOnly scope withholds from every candidate.
        let priv_query = Query {
            scope: b"private".to_vec(),
            ..shared_query.clone()
        };
        let priv_rel = release(&policy, &priv_query, &[allowed_key, blocked_key], now).unwrap();
        prop_assert!(priv_rel.sends.is_empty());
        prop_assert_eq!(priv_rel.withheld.len(), 2);

        // Expired query is refused.
        prop_assert!(matches!(
            release(&policy, &shared_query, &[allowed_key], now + ttl),
            Err(ReleaseError::Expired)
        ));

        // Gate admits release, sends to allowed_key, refuses blocked_key, and prunes after expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert!(gate.send(allowed_key, disc, now).is_ok());
        prop_assert!(gate.send(blocked_key, disc, now).is_err());
        gate.prune(now + ttl);
        prop_assert_eq!(gate.held(), 0);
    }
}
