#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b18_query_privacy`.
//!
//! Covers `PrivacyPolicy::new` validation invariants, `release` candidate
//! partitioning and retention capping, `Withheld` reason fidelity, and `Gate`
//! admission, exact-disclosure enforcement, expiry, and pruning.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, RequestId};
use proptest::prelude::*;

fn peer_strategy() -> impl Strategy<Value = PeerKey> {
    any::<u8>().prop_map(|b| [b; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn privacy_policy_validation_enforces_all_invariants(
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        recipients in prop::collection::btree_set(peer_strategy(), 1..=6),
        opt_limit in any::<bool>(),
        opt_deadline in any::<bool>(),
        opt_origin in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay_raw in any::<bool>(),
        over_retention in 1u64..=10_000u64,
    ) {
        let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if opt_limit {
            fields.insert(Field::Limit);
        }
        if opt_deadline {
            fields.insert(Field::Deadline);
        }
        if opt_origin {
            fields.insert(Field::Origin);
        }
        let all_present = opt_limit && opt_deadline && opt_origin;
        let decision = if all_present {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let relay = relay_raw && opt_origin;

        let valid_disclose = Disclose {
            recipients: recipients.clone(),
            fields: fields.clone(),
            retention_secs,
            relay,
            decision,
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(valid_disclose.clone()));
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 1);
        prop_assert_eq!(snap.local_only_scopes, 0);
        prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
        prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));

        // Wrong decision label is rejected.
        let mut bad_dec = valid_disclose.clone();
        bad_dec.decision = match decision {
            Decision::Accepted => Decision::Mitigated,
            Decision::Mitigated => Decision::Accepted,
        };
        let mut m = BTreeMap::new();
        m.insert(scope.clone(), ScopePolicy::Disclose(bad_dec));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // Empty recipients is rejected.
        let mut no_rec = valid_disclose.clone();
        no_rec.recipients.clear();
        let mut m = BTreeMap::new();
        m.insert(scope.clone(), ScopePolicy::Disclose(no_rec));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // Missing Terms or Scope is rejected.
        for req in Field::REQUIRED {
            let mut missing = valid_disclose.clone();
            missing.fields.remove(&req);
            let mut m = BTreeMap::new();
            m.insert(scope.clone(), ScopePolicy::Disclose(missing));
            prop_assert_eq!(
                PrivacyPolicy::new(m),
                Err(PolicyError::MissingRequired {
                    scope: scope.clone(),
                    field: req,
                })
            );
        }

        // Zero retention and retention above ceiling are rejected.
        let mut zero_ret = valid_disclose.clone();
        zero_ret.retention_secs = 0;
        let mut m = BTreeMap::new();
        m.insert(scope.clone(), ScopePolicy::Disclose(zero_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        let mut high_ret = valid_disclose.clone();
        high_ret.retention_secs = MAX_RETENTION_SECS.saturating_add(over_retention);
        let mut m = BTreeMap::new();
        m.insert(scope.clone(), ScopePolicy::Disclose(high_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without Origin is rejected.
        if !opt_origin {
            let mut bad_relay = valid_disclose;
            bad_relay.relay = true;
            let mut m = BTreeMap::new();
            m.insert(scope.clone(), ScopePolicy::Disclose(bad_relay));
            prop_assert_eq!(
                PrivacyPolicy::new(m),
                Err(PolicyError::RelayNeedsOrigin { scope })
            );
        }
    }

    #[test]
    fn release_partitions_candidates_caps_retention_and_respects_expiry(
        authorized in prop::collection::btree_set(peer_strategy(), 1..=5),
        candidates in prop::collection::vec(peer_strategy(), 0..=10),
        opt_limit in any::<bool>(),
        opt_deadline in any::<bool>(),
        opt_origin in any::<bool>(),
        query_limit in prop::option::of(1u32..=500u32),
        now in 0u64..10_000_000u64,
        ttl in 1u64..=100_000u64,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
    ) {
        let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if opt_limit {
            fields.insert(Field::Limit);
        }
        if opt_deadline {
            fields.insert(Field::Deadline);
        }
        if opt_origin {
            fields.insert(Field::Origin);
        }
        let decision = if opt_limit && opt_deadline && opt_origin {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let scope = b"world:shared".to_vec();
        let local_scope = b"world:private".to_vec();

        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: authorized.clone(),
                fields: fields.clone(),
                retention_secs,
                relay: opt_origin,
                decision,
            }),
        );
        scopes.insert(local_scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId([0x42u8; 32]),
            origin: [0x11u8; 32],
            scope,
            terms: b"search-terms".to_vec(),
            limit: query_limit,
            expires_at,
        };

        // Expired at exact expires_at boundary.
        prop_assert_eq!(
            release(&policy, &query, &candidates, expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &candidates, now).unwrap();
        let unique_cands: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        let expected_retain = now.saturating_add(retention_secs).min(expires_at);

        // Sends and withheld partition the deduplicated candidate set.
        prop_assert_eq!(rel.sends.len() + rel.withheld.len(), unique_cands.len());
        let sum = rel.summary();
        prop_assert_eq!(sum.released_count, rel.sends.len());
        prop_assert_eq!(sum.withheld_count, rel.withheld.len());
        prop_assert_eq!(sum.withheld_not_authorized, rel.withheld.len());
        prop_assert_eq!(sum.decision, Some(decision));

        for peer in &unique_cands {
            if authorized.contains(peer) {
                let disc = rel.sends.get(peer).unwrap();
                prop_assert!(!rel.withheld.contains_key(peer));
                prop_assert_eq!(disc.retain_until, expected_retain);
                prop_assert!(disc.retain_until <= query.expires_at);
                prop_assert!(disc.fields().is_subset(&fields));
                prop_assert_eq!(disc.limit, if opt_limit { query_limit } else { None });
                prop_assert_eq!(disc.deadline, opt_deadline.then_some(expires_at));
                prop_assert_eq!(disc.origin, opt_origin.then_some(query.origin));
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        // LocalOnly and Unconfigured scopes withhold every candidate.
        let mut local_q = query.clone();
        local_q.scope = local_scope;
        let local_rel = release(&policy, &local_q, &candidates, now).unwrap();
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.summary().withheld_local_only, unique_cands.len());

        let mut unconf_q = query;
        unconf_q.scope = b"world:unconfigured".to_vec();
        let unconf_rel = release(&policy, &unconf_q, &candidates, now).unwrap();
        prop_assert!(unconf_rel.sends.is_empty());
        prop_assert_eq!(unconf_rel.summary().withheld_unconfigured, unique_cands.len());
    }

    #[test]
    fn gate_enforces_exact_disclosure_expiry_and_pruning(
        peer_a in peer_strategy(),
        peer_b in peer_strategy(),
        now in 10u64..100_000u64,
        ttl in 10u64..10_000u64,
    ) {
        prop_assume!(peer_a != peer_b);
        let scope = b"world:gate".to_vec();
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_a]),
                fields: Field::ALL.into_iter().collect(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let expires_at = now + ttl;
        let query = Query {
            request_id: RequestId([0x77u8; 32]),
            origin: [0x22u8; 32],
            scope,
            terms: b"hello".to_vec(),
            limit: Some(5),
            expires_at,
        };
        let rel = release(&policy, &query, &[peer_a, peer_b], now).unwrap();
        let disc = rel.sends.get(&peer_a).unwrap().clone();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unreleased peer rejected.
        prop_assert_eq!(gate.send(peer_b, &disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        // Mismatched disclosure rejected.
        let mut tampered = disc.clone();
        tampered.terms.push(b'!');
        prop_assert_eq!(gate.send(peer_a, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Expired send rejected at expires_at.
        prop_assert_eq!(gate.send(peer_a, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact send succeeds before expiry.
        prop_assert_eq!(gate.send(peer_a, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        let snap_live = gate.snapshot_at(now);
        prop_assert_eq!(snap_live.active_releases_at + snap_live.expired_releases_at, snap_live.held_releases);
        prop_assert_eq!(snap_live.active_releases_at, 1);
        prop_assert_eq!(snap_live.distinct_recipients_sent, 1);

        // Pruning at expires_at clears held releases while preserving the send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
