//! Property-based tests for `b18_query_privacy` policy validation, release
//! partitioning, expiry boundaries, and send-gate enforcement (`Refs #10264`).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn arb_key() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=32)
}

fn arb_terms() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=48)
}

fn make_query(
    req: [u8; 32],
    origin: OriginKey,
    scope: Vec<u8>,
    terms: Vec<u8>,
    limit: Option<u32>,
    expires_at: u64,
) -> Query {
    Query {
        request_id: RequestId(req),
        origin,
        scope,
        terms,
        limit,
        expires_at,
    }
}

proptest! {
    #[test]
    fn prop_policy_rejects_empty_recipients(
        scope in arb_scope(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay in any::<bool>(),
    ) {
        let mut fields = BTreeSet::from(Field::REQUIRED);
        if relay {
            fields.insert(Field::Origin);
        }
        let decision = if relay {
            Decision::Mitigated
        } else {
            Decision::Accepted
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields,
                retention_secs,
                relay,
                decision,
            }),
        );
        prop_assert_eq!(PrivacyPolicy::new(scopes), Err(PolicyError::NoRecipients { scope }));
    }

    #[test]
    fn prop_policy_rejects_missing_required_fields(
        scope in arb_scope(),
        peer in arb_key(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        omit_terms in any::<bool>(),
    ) {
        let mut fields = BTreeSet::from(Field::REQUIRED);
        if omit_terms {
            fields.remove(&Field::Terms);
        } else {
            fields.remove(&Field::Scope);
        }
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields,
                retention_secs,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(PrivacyPolicy::new(scopes), Err(PolicyError::MissingRequired { scope, field: if omit_terms { Field::Terms } else { Field::Scope } }));
    }

    #[test]
    fn prop_policy_enforces_retention_bounds(
        scope in arb_scope(),
        peer in arb_key(),
        above_delta in 1u64..=1_000_000u64,
    ) {
        let mut zero_scopes = BTreeMap::new();
        zero_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: BTreeSet::from(Field::REQUIRED),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(PrivacyPolicy::new(zero_scopes), Err(PolicyError::ZeroRetention { scope: scope.clone() }));

        let mut high_scopes = BTreeMap::new();
        high_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: BTreeSet::from(Field::REQUIRED),
                retention_secs: MAX_RETENTION_SECS.saturating_add(above_delta),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(high_scopes),
            Err(PolicyError::RetentionAboveCeiling { scope })
        );
    }

    #[test]
    fn prop_policy_relay_requires_origin_and_mitigated(
        scope in arb_scope(),
        peer in arb_key(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
    ) {
        let mut no_origin = BTreeMap::new();
        no_origin.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: BTreeSet::from(Field::REQUIRED),
                retention_secs,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(PrivacyPolicy::new(no_origin), Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() }));

        let mut fields = BTreeSet::from(Field::REQUIRED);
        fields.insert(Field::Origin);

        let mut wrong_decision = BTreeMap::new();
        wrong_decision.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: fields.clone(),
                retention_secs,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(wrong_decision),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        let mut valid_scopes = BTreeMap::new();
        valid_scopes.insert(
            scope,
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields,
                retention_secs,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        let Ok(policy) = PrivacyPolicy::new(valid_scopes) else {
            prop_assert!(false, "expected valid relay policy");
            unreachable!();
        };
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 1);
        prop_assert_eq!(snap.mitigated_scopes, 1);
        prop_assert_eq!(snap.relay_enabled_scopes, 1);
        prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
    }

    #[test]
    fn prop_release_partitions_candidates_and_respects_expiry(
        req in arb_key(),
        origin in arb_key(),
        scope in arb_scope(),
        terms in arb_terms(),
        limit in any::<Option<u32>>(),
        authorized in prop::collection::btree_set(arb_key(), 1..=6),
        candidates in prop::collection::vec(arb_key(), 0..=10),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 0u64..=10_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: authorized.clone(),
                fields: BTreeSet::from([Field::Terms, Field::Scope, Field::Limit, Field::Deadline]),
                retention_secs,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "expected valid policy");
            unreachable!();
        };

        let expires_at = now.saturating_add(ttl);
        let query = make_query(req, origin, scope.clone(), terms.clone(), limit, expires_at);

        // Expired at exact boundary and beyond.
        prop_assert_eq!(
            release(&policy, &query, &candidates, expires_at),
            Err(ReleaseError::Expired)
        );

        let Ok(rel) = release(&policy, &query, &candidates, now) else {
            prop_assert!(false, "expected release before expiry");
            unreachable!();
        };
        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        let summary = rel.summary();
        prop_assert_eq!(
            summary.released_count + summary.withheld_count,
            unique_candidates.len()
        );
        prop_assert_eq!(summary.withheld_local_only, 0);
        prop_assert_eq!(summary.withheld_unconfigured, 0);
        prop_assert_eq!(summary.decision, Some(Decision::Accepted));

        for peer in &unique_candidates {
            if authorized.contains(peer) {
                prop_assert!(rel.sends.contains_key(peer));
                prop_assert!(!rel.withheld.contains_key(peer));
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        // LocalOnly and unconfigured scopes withhold all candidates.
        let mut local_scopes = BTreeMap::new();
        local_scopes.insert(scope, ScopePolicy::LocalOnly);
        let Ok(local_policy) = PrivacyPolicy::new(local_scopes) else {
            prop_assert!(false, "expected valid local-only policy");
            unreachable!();
        };
        let Ok(local_rel) = release(&local_policy, &query, &candidates, now) else {
            prop_assert!(false, "expected local-only release");
            unreachable!();
        };
        prop_assert_eq!(local_rel.summary().released_count, 0);
        prop_assert_eq!(local_rel.summary().withheld_local_only, unique_candidates.len());

        let Ok(empty_policy) = PrivacyPolicy::new(BTreeMap::new()) else {
            prop_assert!(false, "expected valid empty policy");
            unreachable!();
        };
        let Ok(unconf_rel) = release(&empty_policy, &query, &candidates, now) else {
            prop_assert!(false, "expected unconfigured release");
            unreachable!();
        };
        prop_assert_eq!(unconf_rel.summary().released_count, 0);
        prop_assert_eq!(unconf_rel.summary().withheld_unconfigured, unique_candidates.len());
    }

    #[test]
    fn prop_gate_enforces_admit_mismatch_expiry_and_prune(
        req in arb_key(),
        origin in arb_key(),
        scope in arb_scope(),
        terms in arb_terms(),
        auth_peer in arb_key(),
        unauth_peer in arb_key(),
        now in 0u64..=10_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        prop_assume!(auth_peer != unauth_peer);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_peer]),
                fields: BTreeSet::from(Field::REQUIRED),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "expected valid policy");
            unreachable!();
        };
        let expires_at = now.saturating_add(ttl);
        let query = make_query(req, origin, scope, terms, None, expires_at);
        let Ok(rel) = release(&policy, &query, &[auth_peer, unauth_peer], now) else {
            prop_assert!(false, "expected release");
            unreachable!();
        };
        let Some(disc) = rel.sends.get(&auth_peer).cloned() else {
            prop_assert!(false, "expected disclosure for authorized peer");
            unreachable!();
        };

        let mut gate = Gate::new();
        // Before admit, send is rejected.
        prop_assert_eq!(gate.send(auth_peer, &disc, now), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        let snap_active = gate.snapshot_at(now);
        prop_assert_eq!(snap_active.active_releases_at + snap_active.expired_releases_at, snap_active.held_releases);
        prop_assert_eq!(snap_active.active_releases_at, 1);

        // Unauthorized peer rejected.
        prop_assert_eq!(gate.send(unauth_peer, &disc, now), Err(GateError::NotReleased));

        // Mismatched disclosure rejected.
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));

        // Expired send rejected at boundary.
        prop_assert_eq!(gate.send(auth_peer, &disc, expires_at), Err(GateError::Expired));

        // Valid send succeeds and is recorded.
        prop_assert_eq!(gate.send(auth_peer, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.snapshot_at(now).distinct_recipients_sent, 1);

        // Prune at expiry clears held entries.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
    }
}
