//! Property-based tests for `id_sync::federation::slices::b18_query_privacy` (Run 181, Refs #10264, #9110, #9144).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn all_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn minimal_fields() -> BTreeSet<Field> {
    Field::REQUIRED.into_iter().collect()
}

proptest! {
    #[test]
    fn privacy_policy_rejects_invalid_disclose_configurations(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        peer in any::<[u8; 32]>(),
        excess in 1_u64..=10_000_u64,
    ) {
        // 1. Empty recipients -> NoRecipients
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. Missing required field (Terms) -> MissingRequired
        let mut fields_no_terms = all_fields();
        fields_no_terms.remove(&Field::Terms);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: fields_no_terms,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            })
        );

        // 3. Zero retention -> ZeroRetention
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. Retention above MAX_RETENTION_SECS -> RetentionAboveCeiling
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(excess),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 5. Relay enabled without Origin -> RelayNeedsOrigin
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: minimal_fields(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 6. Decision mismatch (Accepted while withholding) -> DecisionMismatch
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: minimal_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    #[test]
    fn release_enforces_expiry_and_local_only_defaults(
        request_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        candidates in prop::collection::vec(any::<[u8; 32]>(), 1..6),
        now in 10_u64..=1_000_000_u64,
    ) {
        let query = Query {
            request_id: RequestId(request_id),
            origin,
            scope: scope.clone(),
            terms,
            limit: Some(10),
            expires_at: now + 100,
        };

        // Empty policy -> Unconfigured for all candidates.
        let empty = PrivacyPolicy::default();
        prop_assert_eq!(release(&empty, &query, &candidates, now + 100), Err(ReleaseError::Expired));
        let Ok(unconfigured) = release(&empty, &query, &candidates, now) else {
            return Err(TestCaseError::fail("release before expiry should succeed"));
        };
        prop_assert!(unconfigured.sends.is_empty());
        prop_assert_eq!(unconfigured.decision, None);
        for peer in &candidates {
            prop_assert_eq!(unconfigured.withheld.get(peer), Some(&Withheld::Unconfigured));
        }

        // LocalOnly policy -> LocalOnly for all candidates.
        let mut scopes = BTreeMap::new();
        scopes.insert(scope, ScopePolicy::LocalOnly);
        let Ok(local_policy) = PrivacyPolicy::new(scopes) else {
            return Err(TestCaseError::fail("LocalOnly policy should always be valid"));
        };
        let Ok(local_rel) = release(&local_policy, &query, &candidates, now) else {
            return Err(TestCaseError::fail("release for LocalOnly should succeed"));
        };
        prop_assert!(local_rel.sends.is_empty());
        for peer in &candidates {
            prop_assert_eq!(local_rel.withheld.get(peer), Some(&Withheld::LocalOnly));
        }
    }

    #[test]
    fn release_and_gate_enforce_recipients_retention_and_exact_disclosure(
        request_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        allowed_peer in any::<[u8; 32]>(),
        denied_peer in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        now in 100_u64..=1_000_000_u64,
        ttl in 10_u64..=10_000_u64,
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        include_origin in any::<bool>(),
    ) {
        prop_assume!(allowed_peer != denied_peer);

        let mut fields = minimal_fields();
        fields.insert(Field::Limit);
        fields.insert(Field::Deadline);
        let decision = if include_origin {
            fields.insert(Field::Origin);
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([allowed_peer]),
                fields: fields.clone(),
                retention_secs,
                relay: include_origin,
                decision,
            }),
        );
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            return Err(TestCaseError::fail("valid Disclose policy should build"));
        };

        let expires_at = now + ttl;
        let query = Query {
            request_id: RequestId(request_id),
            origin,
            scope,
            terms,
            limit: Some(25),
            expires_at,
        };
        let Ok(rel) = release(&policy, &query, &[allowed_peer, denied_peer], now) else {
            return Err(TestCaseError::fail("release should succeed before expiry"));
        };

        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.recipients(), BTreeSet::from([allowed_peer]));
        prop_assert_eq!(rel.withheld.get(&denied_peer), Some(&Withheld::NotAuthorized));

        let Some(disc) = rel.sends.get(&allowed_peer) else {
            return Err(TestCaseError::fail("allowed_peer must be in rel.sends"));
        };
        prop_assert_eq!(disc.retain_until, now.saturating_add(retention_secs).min(expires_at));
        prop_assert!(disc.fields().is_subset(&fields));
        prop_assert_eq!(disc.origin.is_some(), include_origin);

        // Gate enforcement
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        prop_assert_eq!(gate.send(denied_peer, disc, now), Err(GateError::NotReleased));
        prop_assert_eq!(gate.send(allowed_peer, disc, expires_at), Err(GateError::Expired));

        let mut mutated = disc.clone();
        mutated.relay = !mutated.relay;
        prop_assert_eq!(gate.send(allowed_peer, &mutated, now), Err(GateError::Mismatch));

        prop_assert_eq!(gate.send(allowed_peer, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
