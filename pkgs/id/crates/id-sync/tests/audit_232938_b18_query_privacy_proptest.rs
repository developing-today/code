#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, RequestId};
use proptest::prelude::*;

fn all_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn required_fields() -> BTreeSet<Field> {
    Field::REQUIRED.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn policy_validation_rejects_every_misconfiguration(
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        peer in any::<PeerKey>(),
        extra_retention in 1u64..=100_000u64,
    ) {
        // 1. NoRecipients
        let mut m = BTreeMap::new();
        m.insert(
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
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::NoRecipients { scope: scope.clone() }
        );

        // 2. MissingRequired (Terms)
        let mut no_terms = all_fields();
        no_terms.remove(&Field::Terms);
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: no_terms,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            }
        );

        // 3. ZeroRetention
        let mut m = BTreeMap::new();
        m.insert(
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
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::ZeroRetention { scope: scope.clone() }
        );

        // 4. RetentionAboveCeiling
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(extra_retention),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::RetentionAboveCeiling { scope: scope.clone() }
        );

        // 5. RelayNeedsOrigin
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: required_fields(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::RelayNeedsOrigin { scope: scope.clone() }
        );

        // 6. DecisionMismatch (Accepted while withholding; Mitigated while disclosing all)
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: required_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::DecisionMismatch { scope: scope.clone() }
        );

        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m).unwrap_err(),
            PolicyError::DecisionMismatch { scope }
        );
    }

    #[test]
    fn release_withholds_unconfigured_local_only_and_expired_queries(
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        local_scope in prop::collection::vec(any::<u8>(), 1..=12),
        other_scope in prop::collection::vec(any::<u8>(), 1..=12),
        candidates in prop::collection::vec(any::<PeerKey>(), 1..=6),
        now in 1u64..=1_000_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        prop_assume!(local_scope != other_scope);
        let mut scopes = BTreeMap::new();
        scopes.insert(local_scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let q_local = Query {
            request_id: RequestId(req_id),
            origin,
            scope: local_scope,
            terms: b"term".to_vec(),
            limit: Some(5),
            expires_at: now + ttl,
        };
        let rel_local = release(&policy, &q_local, &candidates, now).unwrap();
        prop_assert!(rel_local.sends.is_empty());
        prop_assert_eq!(rel_local.decision, None);
        let distinct_peers: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        prop_assert_eq!(rel_local.withheld.len(), distinct_peers.len());
        prop_assert!(rel_local.withheld.values().all(|w| *w == Withheld::LocalOnly));
        prop_assert_eq!(
            release(&policy, &q_local, &candidates, now + ttl).unwrap_err(),
            ReleaseError::Expired
        );

        let mut q_unconf = q_local;
        q_unconf.scope = other_scope;
        let rel_unconf = release(&policy, &q_unconf, &candidates, now).unwrap();
        prop_assert!(rel_unconf.sends.is_empty());
        prop_assert!(rel_unconf.withheld.values().all(|w| *w == Withheld::Unconfigured));
    }

    #[test]
    fn release_discloses_exact_fields_and_bounds_retention(
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        auth_peer in any::<PeerKey>(),
        unauth_peer in any::<PeerKey>(),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        query_limit in any::<Option<u32>>(),
        relay in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 100u64..=1_000_000u64,
        ttl in 1u64..=100_000u64,
    ) {
        prop_assume!(auth_peer != unauth_peer);
        let effective_origin = include_origin || relay;
        let mut fields = required_fields();
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        if effective_origin {
            fields.insert(Field::Origin);
        }
        let decision = if fields.len() == Field::ALL.len() {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"shared".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_peer]),
                fields: fields.clone(),
                retention_secs,
                relay,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: RequestId(req_id),
            origin,
            scope: b"shared".to_vec(),
            terms: b"hello".to_vec(),
            limit: query_limit,
            expires_at: now + ttl,
        };

        let rel = release(&policy, &query, &[auth_peer, unauth_peer, auth_peer], now).unwrap();
        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.recipients(), BTreeSet::from([auth_peer]));
        prop_assert_eq!(rel.withheld.get(&unauth_peer), Some(&Withheld::NotAuthorized));
        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, 1);
        prop_assert_eq!(summary.withheld_count, 1);
        prop_assert_eq!(summary.withheld_not_authorized, 1);

        let disc = rel.sends.get(&auth_peer).unwrap();
        prop_assert_eq!(disc.retain_until, now.saturating_add(retention_secs).min(query.expires_at));
        prop_assert_eq!(disc.relay, relay);
        prop_assert_eq!(disc.limit, if include_limit { query_limit } else { None });
        prop_assert_eq!(disc.deadline, if include_deadline { Some(query.expires_at) } else { None });
        prop_assert_eq!(disc.origin, if effective_origin { Some(origin) } else { None });
        prop_assert!(disc.fields().is_subset(&fields));
    }

    #[test]
    fn gate_enforces_exact_disclosure_expiry_and_pruning(
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        auth_peer in any::<PeerKey>(),
        other_peer in any::<PeerKey>(),
        now in 100u64..=1_000_000u64,
        ttl in 2u64..=10_000u64,
    ) {
        prop_assume!(auth_peer != other_peer);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_peer]),
                fields: all_fields(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: RequestId(req_id),
            origin,
            scope: b"s".to_vec(),
            terms: b"q".to_vec(),
            limit: Some(10),
            expires_at: now + ttl,
        };
        let rel = release(&policy, &query, &[auth_peer], now).unwrap();
        let disc = rel.sends.get(&auth_peer).unwrap().clone();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unreleased peer -> NotReleased
        prop_assert_eq!(gate.send(other_peer, &disc, now), Err(GateError::NotReleased));

        // Tampered disclosure -> Mismatch
        let mut tampered = disc.clone();
        tampered.terms.push(b'!');
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));

        // Expired send -> Expired (nothing recorded)
        prop_assert_eq!(gate.send(auth_peer, &disc, now + ttl), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Valid send -> Ok & recorded
        prop_assert_eq!(gate.send(auth_peer, &disc, now + 1), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        let snap = gate.snapshot_at(now + 1);
        prop_assert_eq!(snap.active_releases_at, 1);
        prop_assert_eq!(snap.expired_releases_at, 0);
        prop_assert_eq!(snap.total_sent, 1);
        prop_assert_eq!(snap.distinct_recipients_sent, 1);

        // Prune at expiry drops held release while preserving sent log
        gate.prune(now + ttl);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }

    #[test]
    fn privacy_policy_snapshot_aggregates_all_scopes(
        peer in any::<PeerKey>(),
        n_local in 0usize..=4,
        n_accepted in 0usize..=4,
        n_mitigated in 0usize..=4,
        r1 in 1u64..=10_000u64,
        r2 in 1u64..=10_000u64,
    ) {
        let mut scopes = BTreeMap::new();
        for i in 0..n_local {
            scopes.insert(format!("local-{i}").into_bytes(), ScopePolicy::LocalOnly);
        }
        for i in 0..n_accepted {
            scopes.insert(
                format!("acc-{i}").into_bytes(),
                ScopePolicy::Disclose(Disclose {
                    recipients: BTreeSet::from([peer]),
                    fields: all_fields(),
                    retention_secs: r1,
                    relay: true,
                    decision: Decision::Accepted,
                }),
            );
        }
        for i in 0..n_mitigated {
            scopes.insert(
                format!("mit-{i}").into_bytes(),
                ScopePolicy::Disclose(Disclose {
                    recipients: BTreeSet::from([peer]),
                    fields: required_fields(),
                    retention_secs: r2,
                    relay: false,
                    decision: Decision::Mitigated,
                }),
            );
        }
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, n_local + n_accepted + n_mitigated);
        prop_assert_eq!(snap.local_only_scopes, n_local);
        prop_assert_eq!(snap.disclosing_scopes, n_accepted + n_mitigated);
        prop_assert_eq!(snap.accepted_scopes, n_accepted);
        prop_assert_eq!(snap.mitigated_scopes, n_mitigated);
        prop_assert_eq!(snap.relay_enabled_scopes, n_accepted);
        prop_assert_eq!(policy.len(), snap.configured_scopes);
        prop_assert_eq!(policy.is_empty(), snap.configured_scopes == 0);
    }
}
