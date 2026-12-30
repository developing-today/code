//! Property-based tests for `id_sync::federation::slices::b18_query_privacy`.
//!
//! Covers `PrivacyPolicy` validation invariants, `release` filtering and
//! retention clamping, and `Gate` admission/send/prune behavior.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_key(tag: u8) -> PeerKey {
    [tag; 32]
}

fn origin_key(tag: u8) -> OriginKey {
    [tag.wrapping_add(100); 32]
}

fn request_id(tag: u8) -> RequestId {
    RequestId([tag.wrapping_add(200); 32])
}

fn arb_optional_fields() -> impl Strategy<Value = BTreeSet<Field>> {
    (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(limit, deadline, origin)| {
        let mut fields = BTreeSet::from(Field::REQUIRED);
        if limit {
            fields.insert(Field::Limit);
        }
        if deadline {
            fields.insert(Field::Deadline);
        }
        if origin {
            fields.insert(Field::Origin);
        }
        fields
    })
}

fn arb_decision() -> impl Strategy<Value = Decision> {
    prop_oneof![Just(Decision::Accepted), Just(Decision::Mitigated)]
}

fn arb_nonempty_peers() -> impl Strategy<Value = BTreeSet<PeerKey>> {
    prop::collection::btree_set(0u8..16u8, 1..=6)
        .prop_map(|tags| tags.into_iter().map(peer_key).collect())
}

proptest! {
    #[test]
    fn privacy_policy_validates_decision_and_relay_invariants(
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        recipients in arb_nonempty_peers(),
        fields in arb_optional_fields(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay in any::<bool>(),
        decision in arb_decision(),
    ) {
        let all_fields_present = fields.len() == Field::ALL.len();
        let expected_decision = if all_fields_present {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let disclose = Disclose {
            recipients,
            fields: fields.clone(),
            retention_secs,
            relay,
            decision,
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));

        let res = PrivacyPolicy::new(scopes);
        if relay && !fields.contains(&Field::Origin) {
            prop_assert_eq!(res, Err(PolicyError::RelayNeedsOrigin { scope }));
        } else if decision != expected_decision {
            prop_assert_eq!(res, Err(PolicyError::DecisionMismatch { scope }));
        } else {
            let policy = match res {
                Ok(p) => p,
                Err(err) => return Err(TestCaseError::fail(format!("unexpected policy error: {err:?}"))),
            };
            prop_assert!(matches!(policy.get(&scope), Some(ScopePolicy::Disclose(_))));
        }
    }

    #[test]
    fn privacy_policy_rejects_invalid_boundaries(
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        recipients in arb_nonempty_peers(),
        extra_retention in 1u64..=10_000u64,
        drop_terms in any::<bool>(),
    ) {
        // 1. NoRecipients
        let mut scopes_empty = BTreeMap::new();
        scopes_empty.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: BTreeSet::from(Field::ALL),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes_empty),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. MissingRequired
        let missing_field = if drop_terms { Field::Terms } else { Field::Scope };
        let mut fields_missing: BTreeSet<Field> = BTreeSet::from(Field::ALL);
        fields_missing.remove(&missing_field);
        let mut scopes_missing = BTreeMap::new();
        scopes_missing.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields_missing,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes_missing),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: missing_field,
            })
        );

        // 3. ZeroRetention
        let mut scopes_zero = BTreeMap::new();
        scopes_zero.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: BTreeSet::from(Field::ALL),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes_zero),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. RetentionAboveCeiling
        let mut scopes_high = BTreeMap::new();
        scopes_high.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: BTreeSet::from(Field::ALL),
                retention_secs: MAX_RETENTION_SECS.saturating_add(extra_retention),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes_high),
            Err(PolicyError::RetentionAboveCeiling { scope })
        );
    }

    #[test]
    fn release_partitions_candidates_and_clamps_retention(
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        terms in prop::collection::vec(any::<u8>(), 0..=16),
        recipients in arb_nonempty_peers(),
        candidate_tags in prop::collection::vec(0u8..16u8, 0..=10),
        fields in arb_optional_fields(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        limit in prop::option::of(0u32..=1000u32),
        now in 0u64..=10_000_000u64,
        ttl in 0u64..=10_000_000u64,
        req_tag in any::<u8>(),
        origin_tag in any::<u8>(),
    ) {
        let relay = fields.contains(&Field::Origin);
        let decision = if fields.len() == Field::ALL.len() {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs,
                relay,
                decision,
            }),
        );
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("valid policy failed: {err:?}"))),
        };

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: request_id(req_tag),
            origin: origin_key(origin_tag),
            scope: scope.clone(),
            terms: terms.clone(),
            limit,
            expires_at,
        };
        let candidates: Vec<PeerKey> = candidate_tags.into_iter().map(peer_key).collect();
        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        let res = release(&policy, &query, &candidates, now);
        if now >= expires_at {
            prop_assert_eq!(res, Err(ReleaseError::Expired));
        } else {
            let rel = match res {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("unexpected release error: {err:?}"))),
            };
            prop_assert_eq!(rel.request_id, query.request_id);
            prop_assert_eq!(rel.expires_at, expires_at);
            prop_assert_eq!(rel.decision, Some(decision));

            let sent_keys = rel.recipients();
            let withheld_keys: BTreeSet<PeerKey> = rel.withheld.keys().copied().collect();
            prop_assert!(sent_keys.is_disjoint(&withheld_keys));
            let union: BTreeSet<PeerKey> = sent_keys.union(&withheld_keys).copied().collect();
            prop_assert_eq!(union, unique_candidates);

            let expected_retain = now.saturating_add(retention_secs).min(expires_at);
            for (peer, disclosure) in &rel.sends {
                prop_assert!(recipients.contains(peer));
                prop_assert_eq!(disclosure.request_id, query.request_id);
                prop_assert_eq!(&disclosure.scope, &scope);
                prop_assert_eq!(&disclosure.terms, &terms);
                prop_assert_eq!(disclosure.retain_until, expected_retain);
                prop_assert!(disclosure.retain_until <= expires_at);
                prop_assert_eq!(disclosure.relay, relay);

                let disc_fields = disclosure.fields();
                prop_assert!(disc_fields.contains(&Field::Terms));
                prop_assert!(disc_fields.contains(&Field::Scope));
                prop_assert_eq!(
                    disc_fields.contains(&Field::Limit),
                    fields.contains(&Field::Limit) && limit.is_some()
                );
                prop_assert_eq!(
                    disc_fields.contains(&Field::Deadline),
                    fields.contains(&Field::Deadline)
                );
                prop_assert_eq!(
                    disc_fields.contains(&Field::Origin),
                    fields.contains(&Field::Origin)
                );
            }
            for (peer, reason) in &rel.withheld {
                prop_assert!(!recipients.contains(peer));
                prop_assert_eq!(*reason, Withheld::NotAuthorized);
            }
        }
    }

    #[test]
    fn release_local_only_and_unconfigured_withhold_all(
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        other_scope in prop::collection::vec(any::<u8>(), 1..=12),
        candidate_tags in prop::collection::vec(0u8..16u8, 0..=8),
        now in 0u64..=1_000_000u64,
        ttl in 1u64..=100_000u64,
    ) {
        prop_assume!(scope != other_scope);
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::LocalOnly);
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("local-only policy failed: {err:?}"))),
        };
        let candidates: Vec<PeerKey> = candidate_tags.into_iter().map(peer_key).collect();
        let unique: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        let local_query = Query {
            request_id: request_id(1),
            origin: origin_key(1),
            scope,
            terms: b"query".to_vec(),
            limit: Some(10),
            expires_at: now + ttl,
        };
        let local_rel = match release(&policy, &local_query, &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("local release failed: {err:?}"))),
        };
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.decision, None);
        prop_assert_eq!(local_rel.withheld.len(), unique.len());
        for reason in local_rel.withheld.values() {
            prop_assert_eq!(*reason, Withheld::LocalOnly);
        }

        let uncfg_query = Query {
            request_id: request_id(2),
            origin: origin_key(2),
            scope: other_scope,
            terms: b"query".to_vec(),
            limit: None,
            expires_at: now + ttl,
        };
        let uncfg_rel = match release(&policy, &uncfg_query, &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unconfigured release failed: {err:?}"))),
        };
        prop_assert!(uncfg_rel.sends.is_empty());
        prop_assert_eq!(uncfg_rel.decision, None);
        prop_assert_eq!(uncfg_rel.withheld.len(), unique.len());
        for reason in uncfg_rel.withheld.values() {
            prop_assert_eq!(*reason, Withheld::Unconfigured);
        }
    }

    #[test]
    fn gate_enforces_exact_disclosure_expiry_and_prune(
        scope in prop::collection::vec(any::<u8>(), 1..=10),
        terms in prop::collection::vec(any::<u8>(), 1..=10),
        auth_tag in 0u8..8u8,
        unauth_tag in 8u8..16u8,
        now in 0u64..=1_000_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        let auth_peer = peer_key(auth_tag);
        let unauth_peer = peer_key(unauth_tag);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_peer]),
                fields: BTreeSet::from(Field::ALL),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("policy failed: {err:?}"))),
        };
        let expires_at = now + ttl;
        let query = Query {
            request_id: request_id(7),
            origin: origin_key(3),
            scope,
            terms,
            limit: Some(5),
            expires_at,
        };
        let rel = match release(&policy, &query, &[auth_peer, unauth_peer], now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("release failed: {err:?}"))),
        };
        let disclosure = match rel.sends.get(&auth_peer) {
            Some(d) => d.clone(),
            None => return Err(TestCaseError::fail("authorized peer missing from release".to_string())),
        };

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer is refused without recording a send.
        prop_assert_eq!(gate.send(unauth_peer, &disclosure, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        // Tampered disclosure is refused without recording a send.
        let mut tampered = disclosure.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry succeeds and is recorded.
        prop_assert_eq!(gate.send(auth_peer, &disclosure, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, auth_peer);
        prop_assert_eq!(gate.sent()[0].request_id, query.request_id);
        prop_assert_eq!(&gate.sent()[0].fields, &disclosure.fields());

        // At or after expiry, send is refused without appending to sent log.
        prop_assert_eq!(gate.send(auth_peer, &disclosure, expires_at), Err(GateError::Expired));
        prop_assert_eq!(gate.sent().len(), 1);

        // Pruning at expiry clears held releases while preserving the send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
