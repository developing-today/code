//! Cross-module property-based tests for `b18_query_privacy` and `b22_loop_inform`
//! (`id-sync` audit batch `20261223-191340`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, OriginQuery, QueryError, RelayGrant,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OutcomeId, PeerKey, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn full_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `b18::release` and `Gate` admit only authorized recipients with exact field sets,
    /// and a released `OriginQuery` arriving at `LoopInformer` transitions cleanly from
    /// `Run` to `Duplicate { completed: Some(outcome), .. }`.
    #[test]
    fn privacy_release_and_gate_enforce_policy_before_loop_informer_arrival(
        origin_seed in any::<[u8; 32]>(),
        auth_peer_seed in any::<[u8; 32]>(),
        unauth_peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<OutcomeId>(),
        scope in proptest::collection::vec(any::<u8>(), 1..20),
        terms in proptest::collection::vec(any::<u8>(), 1..24),
        issued_at in 100u64..10_000u64,
        ttl in 20u64..2_000u64,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        limit_val in 1u32..500u32,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let auth_sk = SigningKey::from_bytes(&auth_peer_seed);
        let unauth_sk = SigningKey::from_bytes(&unauth_peer_seed);

        let auth_pk: PeerKey = auth_sk.verifying_key().to_bytes();
        let unauth_pk: PeerKey = unauth_sk.verifying_key().to_bytes();
        prop_assume!(auth_pk != unauth_pk);

        let expires_at = issued_at + ttl;
        let now = issued_at + 1;

        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: 3,
        };
        let origin_query = OriginQuery::sign(&origin_sk, nonce, binding);

        let mut recipients = BTreeSet::new();
        recipients.insert(auth_pk);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: full_fields(),
                retention_secs,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes)
            .map_err(|e| TestCaseError::fail(format!("PrivacyPolicy::new failed: {e:?}")))?;

        let privacy_query = Query {
            request_id: origin_query.request_id,
            origin: origin_query.origin,
            scope: scope.clone(),
            terms: terms.clone(),
            limit: Some(limit_val),
            expires_at,
        };

        let rel = release(&policy, &privacy_query, &[auth_pk, unauth_pk], now)
            .map_err(|e| TestCaseError::fail(format!("release failed: {e:?}")))?;
        prop_assert_eq!(rel.decision, Some(Decision::Accepted));
        prop_assert_eq!(rel.withheld.get(&unauth_pk), Some(&Withheld::NotAuthorized));
        let disc = rel
            .sends
            .get(&auth_pk)
            .ok_or_else(|| TestCaseError::fail("missing authorized disclosure"))?;
        prop_assert_eq!(disc.fields(), full_fields());

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(unauth_pk, disc, now), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.terms.push(0xAA);
        prop_assert_eq!(gate.send(auth_pk, &tampered, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.send(auth_pk, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        // Authorized peer receives the direct OriginQuery and records completion.
        let mut informer = LoopInformer::new(auth_sk, 16, 60);
        informer.set_inform_duplicates(true);
        let first = informer.arrive(&origin_query, &[], true, now);
        prop_assert!(matches!(first, Arrival::Run));
        informer
            .complete(&origin_query, outcome)
            .map_err(|e| TestCaseError::fail(format!("complete failed: {e:?}")))?;

        let dup = informer.arrive(&origin_query, &[], true, now + 1);
        match dup {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                let n = notice.ok_or_else(|| TestCaseError::fail("expected duplicate notice"))?;
                prop_assert!(verify_notice(&origin_query, &n).is_ok());
            }
            other => return Err(TestCaseError::fail(format!("expected Duplicate, got {other:?}"))),
        }
    }

    /// A 2-hop relay loop `A -> B -> A` triggers `Arrival::Loop { notice }` at `A`,
    /// passes `verify_notice`, targets `origin` and `B`, and rejects tampered fields.
    #[test]
    fn loop_informer_detects_revisited_relay_and_verifies_signed_notice(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..16),
        issued_at in 100u64..10_000u64,
        ttl in 20u64..2_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let a_sk = SigningKey::from_bytes(&peer_a_seed);
        let b_sk = SigningKey::from_bytes(&peer_b_seed);

        let origin_pk: PeerKey = origin_sk.verifying_key().to_bytes();
        let a_pk: PeerKey = a_sk.verifying_key().to_bytes();
        let b_pk: PeerKey = b_sk.verifying_key().to_bytes();
        prop_assume!(a_pk != b_pk && a_pk != origin_pk && b_pk != origin_pk);

        let expires_at = issued_at + ttl;
        let now = issued_at + 2;
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);

        let g1 = RelayGrant::issue(&a_sk, &query, None, b_pk, expires_at);
        let g2 = RelayGrant::issue(&b_sk, &query, Some(&g1), a_pk, expires_at);
        let grants = vec![g1, g2];

        let mut informer = LoopInformer::new(a_sk, 16, 60);
        match informer.arrive(&query, &grants, false, now) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.reporter, a_pk);
                prop_assert_eq!(notice.sender, Some(b_pk));
                let recips = notice.recipients();
                prop_assert!(recips.contains(&origin_pk));
                prop_assert!(recips.contains(&b_pk));
                prop_assert!(verify_notice(&query, &notice).is_ok());

                let mut bad_time = notice.clone();
                bad_time.observed_at = bad_time.observed_at.wrapping_add(1);
                prop_assert_eq!(verify_notice(&query, &bad_time), Err(NoticeError::BadSignature));

                let mut bad_req = notice;
                bad_req.request_id.0[0] ^= 0xFF;
                prop_assert_eq!(verify_notice(&query, &bad_req), Err(NoticeError::WrongRequest));
            }
            other => return Err(TestCaseError::fail(format!("expected Loop, got {other:?}"))),
        }
    }

    /// `PrivacyPolicy::new` rejects misconfigured disclosure rules and aligns `expires_at`
    /// refusal across `b18::release`, `Gate::send`, and `LoopInformer::arrive`.
    #[test]
    fn privacy_policy_validation_and_expiry_alignment(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..16),
        issued_at in 100u64..10_000u64,
        ttl in 10u64..2_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let peer_pk: PeerKey = peer_sk.verifying_key().to_bytes();

        // 1. NoRecipients rejected.
        let mut s = BTreeMap::new();
        s.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: full_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s).err(),
            Some(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. RelayNeedsOrigin rejected when Origin is withheld.
        let mut recipients = BTreeSet::new();
        recipients.insert(peer_pk);
        let mut fields_no_origin = full_fields();
        fields_no_origin.remove(&Field::Origin);
        let mut s2 = BTreeMap::new();
        s2.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields_no_origin.clone(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s2).err(),
            Some(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 3. DecisionMismatch rejected when all fields disclosed but marked Mitigated.
        let mut s3 = BTreeMap::new();
        s3.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: full_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s3).err(),
            Some(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // 4. Expiry alignment at now == expires_at across release, Gate::send, and LoopInformer.
        let expires_at = issued_at + ttl;
        let mut s_ok = BTreeMap::new();
        s_ok.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: fields_no_origin,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(s_ok)
            .map_err(|e| TestCaseError::fail(format!("valid policy failed: {e:?}")))?;

        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: 2,
        };
        let origin_query = OriginQuery::sign(&origin_sk, nonce, binding);
        let pq = Query {
            request_id: origin_query.request_id,
            origin: origin_query.origin,
            scope,
            terms: b"q".to_vec(),
            limit: Some(5),
            expires_at,
        };

        let rel = release(&policy, &pq, &[peer_pk], issued_at)
            .map_err(|e| TestCaseError::fail(format!("pre-expiry release failed: {e:?}")))?;
        let disc = rel
            .sends
            .get(&peer_pk)
            .ok_or_else(|| TestCaseError::fail("missing disclosure"))?;
        let mut gate = Gate::new();
        gate.admit(&rel);

        prop_assert_eq!(release(&policy, &pq, &[peer_pk], expires_at).err(), Some(ReleaseError::Expired));
        prop_assert_eq!(gate.send(peer_pk, disc, expires_at), Err(GateError::Expired));

        let mut informer = LoopInformer::new(peer_sk, 8, 30);
        let expired_arrival = informer.arrive(&origin_query, &[], true, expires_at);
        prop_assert!(matches!(
            expired_arrival,
            Arrival::Refused(Refusal::Chain(ChainError::Query(QueryError::Expired)))
        ));
    }
}
