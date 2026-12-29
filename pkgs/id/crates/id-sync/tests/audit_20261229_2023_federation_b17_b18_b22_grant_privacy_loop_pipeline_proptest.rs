//! Cross-module property-based tests for the `id-sync` federation B17/B18/B20/B22
//! query grant, privacy disclosure gate, and loop/duplicate informer pipeline
//! (`b17_query_grants` + `b18_query_privacy` + `b20_request_identity` +
//! `b22_loop_inform`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::OriginQuery;
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, PrivacyPolicy, Query, ReleaseError, ScopePolicy,
    release,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, verify_notice,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(101));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(41).wrapping_add(11);
    SigningKey::from_bytes(&bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_privacy_policy_release_gate_and_expiry_enforcement(
        origin_seed in 1u8..=30u8,
        allowed_seed in 31u8..=60u8,
        blocked_seed in 61u8..=90u8,
        req_id in any::<[u8; 32]>(),
        terms in prop::collection::vec(any::<u8>(), 1..=64),
        now in 1_000u64..=5_000u64,
        ttl in 10u64..=300u64,
    ) {
        let origin_pk = key_from_seed(origin_seed).verifying_key().to_bytes();
        let allowed_pk = key_from_seed(allowed_seed).verifying_key().to_bytes();
        let blocked_pk = key_from_seed(blocked_seed).verifying_key().to_bytes();

        let mut recipients = BTreeSet::new();
        recipients.insert(allowed_pk);

        let mut fields = BTreeSet::new();
        fields.insert(Field::Terms);
        fields.insert(Field::Scope);

        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"federated-scope".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        scopes.insert(b"local-only-scope".to_vec(), ScopePolicy::LocalOnly);

        let policy = PrivacyPolicy::new(scopes).expect("valid privacy policy");
        prop_assert_eq!(policy.len(), 2);

        let query = Query {
            request_id: RequestId(req_id),
            origin: origin_pk,
            scope: b"federated-scope".to_vec(),
            terms: terms.clone(),
            limit: Some(25),
            expires_at: now + ttl,
        };

        // Release discloses only to allowed_pk and withholds blocked_pk.
        let rel = release(&policy, &query, &[allowed_pk, blocked_pk], now).expect("release");
        prop_assert_eq!(rel.recipients().len(), 1);
        prop_assert!(rel.recipients().contains(&allowed_pk));
        prop_assert!(rel.withheld.contains_key(&blocked_pk));

        let disc = rel.sends.get(&allowed_pk).expect("disclosure for allowed_pk");
        prop_assert_eq!(disc.fields(), [Field::Terms, Field::Scope].into_iter().collect());

        // Gate allows sending the released disclosure to allowed_pk, refuses blocked_pk,
        // and fails closed at/after expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert!(gate.send(allowed_pk, disc, now).is_ok());
        prop_assert_eq!(gate.send(blocked_pk, disc, now), Err(GateError::NotReleased));
        prop_assert_eq!(gate.send(allowed_pk, disc, now + ttl), Err(GateError::Expired));

        gate.prune(now + ttl);
        prop_assert_eq!(gate.held(), 0);

        // LocalOnly scope withholds all remote candidates.
        let local_q = Query {
            scope: b"local-only-scope".to_vec(),
            ..query.clone()
        };
        let local_rel = release(&policy, &local_q, &[allowed_pk], now).expect("local release");
        prop_assert!(local_rel.recipients().is_empty());
        prop_assert!(local_rel.withheld.contains_key(&allowed_pk));

        // Expired query is rejected at release time.
        let expired_rel = release(&policy, &query, &[allowed_pk], now + ttl);
        prop_assert_eq!(expired_rel, Err(ReleaseError::Expired));
    }

    #[test]
    fn prop_origin_query_and_loop_informer_duplicate_notice_verification(
        origin_seed in 1u8..=40u8,
        local_seed in 41u8..=80u8,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome_id in any::<[u8; 32]>(),
        now in 1_000u64..=5_000u64,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let local_key = key_from_seed(local_seed);

        let binding = QueryBinding {
            query_digest,
            scope: b"federated-scope".to_vec(),
            issued_at: now,
            expires_at: now + 120,
            initial_max_hops: 4,
        };
        let origin_query = OriginQuery::sign(&origin_key, nonce, binding);
        prop_assert!(origin_query.verify(now + 1).is_ok());

        let mut informer = LoopInformer::new(local_key, 16, 30);
        informer.set_inform_duplicates(true);
        prop_assert!(informer.inform_duplicates());

        // First addressed arrival runs the query.
        let first = informer.arrive(&origin_query, &[], true, now + 1);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Mark completed, then re-deliver: must not re-run and must emit a verifiable Duplicate notice.
        informer
            .complete(&origin_query, outcome_id)
            .expect("complete query");
        let second = informer.arrive(&origin_query, &[], true, now + 2);
        prop_assert!(!second.should_run());
        if let Some(notice) = second.notice() {
            prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome: outcome_id });
            prop_assert!(!notice.kind.is_loop());
            prop_assert!(verify_notice(&origin_query, notice).is_ok());
        } else {
            return Err(TestCaseError::fail("expected Duplicate notice on re-delivery"));
        }

        // Unaddressed arrival without grants is refused.
        let unaddressed = informer.arrive(&origin_query, &[], false, now + 3);
        prop_assert!(matches!(unaddressed, Arrival::Refused(_)));
    }
}
