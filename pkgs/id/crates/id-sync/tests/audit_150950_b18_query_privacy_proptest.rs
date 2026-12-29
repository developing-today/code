//! Property-based tests for `federation::slices::b18_query_privacy` (#10264).
//!
//! Covers privacy policy validation (recipients, required fields, retention
//! bounds, relay-origin coupling, truthful Accepted/Mitigated labeling),
//! release partitioning and retention clamping, Gate exact-disclosure/expiry
//! enforcement, and policy/release/gate observability snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=24)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn policy_validation_enforces_recipients_required_retention_relay_and_decision(
        scope in arb_scope(),
        peer in arb_bytes32(),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay in any::<bool>(),
    ) {
        let mut fields = BTreeSet::from(Field::REQUIRED);
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        if include_origin {
            fields.insert(Field::Origin);
        }
        let all_disclosed = include_limit && include_deadline && include_origin;
        let truthful = if all_disclosed {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let untruthful = if all_disclosed {
            Decision::Mitigated
        } else {
            Decision::Accepted
        };

        // Empty recipients always fails.
        let mut empty_rec = BTreeMap::new();
        empty_rec.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: fields.clone(),
                retention_secs,
                relay: false,
                decision: truthful,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(empty_rec),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // Zero retention and above-ceiling retention always fail.
        let mut zero_ret = BTreeMap::new();
        zero_ret.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: fields.clone(),
                retention_secs: 0,
                relay: false,
                decision: truthful,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(zero_ret),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        let mut high_ret = BTreeMap::new();
        high_ret.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: fields.clone(),
                retention_secs: MAX_RETENTION_SECS + 1,
                relay: false,
                decision: truthful,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(high_ret),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without origin fails; otherwise truthful succeeds and untruthful fails.
        let mut main_map = BTreeMap::new();
        main_map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: fields.clone(),
                retention_secs,
                relay,
                decision: truthful,
            }),
        );
        if relay && !include_origin {
            prop_assert_eq!(
                PrivacyPolicy::new(main_map),
                Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
            );
        } else {
            let policy = PrivacyPolicy::new(main_map).expect("valid policy must build");
            let snap = policy.snapshot();
            prop_assert_eq!(snap.configured_scopes, 1);
            prop_assert_eq!(snap.disclosing_scopes, 1);
            prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
            prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));

            let mut bad_dec = BTreeMap::new();
            bad_dec.insert(
                scope.clone(),
                ScopePolicy::Disclose(Disclose {
                    recipients: BTreeSet::from([peer]),
                    fields,
                    retention_secs,
                    relay,
                    decision: untruthful,
                }),
            );
            prop_assert_eq!(
                PrivacyPolicy::new(bad_dec),
                Err(PolicyError::DecisionMismatch { scope })
            );
        }
    }

    #[test]
    fn release_partitions_candidates_and_clamps_retention_to_expiry(
        req_bytes in arb_bytes32(),
        origin in arb_bytes32(),
        scope in arb_scope(),
        terms in prop::collection::vec(any::<u8>(), 0..=24),
        limit in prop::option::of(1u32..=100),
        allowed_peers in prop::collection::btree_set(arb_bytes32(), 1..=4),
        extra_peers in prop::collection::vec(arb_bytes32(), 0..=4),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 0u64..=10_000,
        ttl in 1u64..=10_000,
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut fields = BTreeSet::from(Field::REQUIRED);
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        if include_origin {
            fields.insert(Field::Origin);
        }
        let decision = if include_limit && include_deadline && include_origin {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: allowed_peers.clone(),
                fields: fields.clone(),
                retention_secs,
                relay: false,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).expect("valid policy");

        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: scope.clone(),
            terms: terms.clone(),
            limit,
            expires_at,
        };

        let mut candidates: Vec<[u8; 32]> = allowed_peers.iter().copied().collect();
        candidates.extend(extra_peers.iter().copied());
        let unique_candidates: BTreeSet<[u8; 32]> = candidates.iter().copied().collect();

        // At expiry, release returns Expired.
        prop_assert_eq!(
            release(&policy, &query, &candidates, expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &candidates, now).expect("unexpired release");
        let expected_retain = now.saturating_add(retention_secs).min(expires_at);
        let sum = rel.summary();

        prop_assert_eq!(sum.released_count + sum.withheld_count, unique_candidates.len());
        prop_assert_eq!(sum.decision, Some(decision));
        prop_assert_eq!(sum.withheld_local_only, 0);
        prop_assert_eq!(sum.withheld_unconfigured, 0);
        prop_assert_eq!(sum.withheld_not_authorized, sum.withheld_count);

        for peer in &unique_candidates {
            if allowed_peers.contains(peer) {
                let disc = rel.sends.get(peer).expect("authorized peer must be in sends");
                prop_assert_eq!(disc.retain_until, expected_retain);
                prop_assert!(disc.retain_until <= expires_at);
                prop_assert_eq!(disc.limit.is_some(), include_limit && limit.is_some());
                prop_assert_eq!(disc.deadline.is_some(), include_deadline);
                prop_assert_eq!(disc.origin.is_some(), include_origin);
                prop_assert!(disc.fields().is_subset(&fields));
            } else {
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }
    }

    #[test]
    fn release_withholds_all_for_local_only_and_unconfigured_scopes(
        req_bytes in arb_bytes32(),
        origin in arb_bytes32(),
        local_scope in arb_scope(),
        unconfigured_scope in arb_scope(),
        candidates in prop::collection::vec(arb_bytes32(), 0..=5),
    ) {
        prop_assume!(local_scope != unconfigured_scope);
        let mut scopes = BTreeMap::new();
        scopes.insert(local_scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).expect("valid local-only policy");

        let unique_count = candidates.iter().copied().collect::<BTreeSet<_>>().len();

        let q_local = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: local_scope,
            terms: b"q".to_vec(),
            limit: None,
            expires_at: 500,
        };
        let r_local = release(&policy, &q_local, &candidates, 100).expect("local release");
        prop_assert!(r_local.sends.is_empty());
        prop_assert_eq!(r_local.summary().withheld_local_only, unique_count);

        let q_unconf = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: unconfigured_scope,
            terms: b"q".to_vec(),
            limit: None,
            expires_at: 500,
        };
        let r_unconf = release(&policy, &q_unconf, &candidates, 100).expect("unconfigured release");
        prop_assert!(r_unconf.sends.is_empty());
        prop_assert_eq!(r_unconf.summary().withheld_unconfigured, unique_count);
    }

    #[test]
    fn gate_enforces_exact_disclosure_expiry_and_prune_preserves_send_log(
        req_bytes in arb_bytes32(),
        origin in arb_bytes32(),
        peer_a in arb_bytes32(),
        peer_b in arb_bytes32(),
        expires_at in 200u64..=2_000,
    ) {
        prop_assume!(peer_a != peer_b);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_a]),
                fields: BTreeSet::from(Field::ALL),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).expect("valid policy");
        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: b"s".to_vec(),
            terms: b"terms".to_vec(),
            limit: Some(5),
            expires_at,
        };
        let rel = release(&policy, &query, &[peer_a, peer_b], 100).expect("release");
        let disc = rel.sends.get(&peer_a).expect("peer_a disclosure").clone();

        let mut gate = Gate::new();
        prop_assert_eq!(gate.send(peer_a, &disc, 150), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(peer_b, &disc, 150), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.terms.push(0xFF);
        prop_assert_eq!(gate.send(peer_a, &tampered, 150), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        prop_assert_eq!(gate.send(peer_a, &disc, 150), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.send(peer_a, &disc, expires_at), Err(GateError::Expired));

        let snap_exp = gate.snapshot_at(expires_at);
        prop_assert_eq!(snap_exp.held_releases, 1);
        prop_assert_eq!(snap_exp.expired_releases_at, 1);
        prop_assert_eq!(snap_exp.total_sent, 1);
        prop_assert_eq!(snap_exp.distinct_recipients_sent, 1);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
