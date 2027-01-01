#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b18_query_privacy` (#10264, #9144).
//!
//! Covers:
//! 1. `PrivacyPolicy::new` validation across all six `PolicyError` invariants.
//! 2. `PrivacyPolicy::snapshot` exact counts and `max_retention_secs` aggregation.
//! 3. `release` expiry, unconfigured scope, and `LocalOnly` withholding invariants.
//! 4. `release` `Disclose` partitioning, field subset, and `retain_until` saturation cap.
//! 5. `Gate::{admit, send}` enforcement of `NotReleased`, `Expired`, and `Mismatch`.
//! 6. `Gate::{prune, snapshot_at}` active/expired release accounting and send-log preservation.
//! 7. Duplicate candidate idempotence and `Release::recipients` consistency.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_key_strategy() -> impl Strategy<Value = PeerKey> {
    (0_u8..16).prop_map(|b| [b; 32])
}

fn valid_disclose_strategy() -> impl Strategy<Value = Disclose> {
    (
        prop::collection::btree_set(peer_key_strategy(), 1..=6),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        1_u64..=MAX_RETENTION_SECS,
        any::<bool>(),
    )
        .prop_map(
            |(recipients, want_limit, want_deadline, want_origin, retention_secs, want_relay)| {
                let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
                if want_limit {
                    fields.insert(Field::Limit);
                }
                if want_deadline {
                    fields.insert(Field::Deadline);
                }
                if want_origin || want_relay {
                    fields.insert(Field::Origin);
                }
                let withholds = Field::ALL.iter().any(|f| !fields.contains(f));
                let decision = if withholds {
                    Decision::Mitigated
                } else {
                    Decision::Accepted
                };
                Disclose {
                    recipients,
                    fields,
                    retention_secs,
                    relay: want_relay,
                    decision,
                }
            },
        )
}

fn valid_scope_policy_strategy() -> impl Strategy<Value = ScopePolicy> {
    prop_oneof![
        Just(ScopePolicy::LocalOnly),
        valid_disclose_strategy().prop_map(ScopePolicy::Disclose),
    ]
}

fn query_strategy(scope: Vec<u8>) -> impl Strategy<Value = Query> {
    (
        any::<[u8; 32]>(),
        any::<OriginKey>(),
        prop::collection::vec(any::<u8>(), 0..32),
        prop::option::of(any::<u32>()),
        1_u64..=u64::MAX,
    )
        .prop_map(move |(req_bytes, origin, terms, limit, expires_at)| Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: scope.clone(),
            terms,
            limit,
            expires_at,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn privacy_policy_validation_enforces_all_six_invariants(
        base in valid_disclose_strategy(),
        scope in prop::collection::vec(any::<u8>(), 1..12),
        over_delta in 1_u64..100_000,
    ) {
        // Valid policy succeeds.
        let ok = PrivacyPolicy::new(BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(base.clone()),
        )]));
        prop_assert!(ok.is_ok());

        // 1. NoRecipients
        let mut no_rec = base.clone();
        no_rec.recipients.clear();
        prop_assert_eq!(
            PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(no_rec))])),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. MissingRequired
        let mut no_terms = base.clone();
        no_terms.fields.remove(&Field::Terms);
        prop_assert_eq!(
            PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(no_terms))])),
            Err(PolicyError::MissingRequired { scope: scope.clone(), field: Field::Terms })
        );

        // 3. ZeroRetention
        let mut zero_ret = base.clone();
        zero_ret.retention_secs = 0;
        prop_assert_eq!(
            PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(zero_ret))])),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. RetentionAboveCeiling
        let mut over_ret = base.clone();
        over_ret.retention_secs = MAX_RETENTION_SECS.saturating_add(over_delta);
        prop_assert_eq!(
            PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(over_ret))])),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 5. RelayNeedsOrigin
        let mut bad_relay = base.clone();
        bad_relay.relay = true;
        bad_relay.fields.remove(&Field::Origin);
        prop_assert_eq!(
            PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(bad_relay))])),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 6. DecisionMismatch
        let mut bad_dec = base;
        bad_dec.decision = match bad_dec.decision {
            Decision::Accepted => Decision::Mitigated,
            Decision::Mitigated => Decision::Accepted,
        };
        prop_assert_eq!(
            PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(bad_dec))])),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    #[test]
    fn privacy_policy_snapshot_counts_exact(
        scopes in prop::collection::btree_map(
            prop::collection::vec(any::<u8>(), 1..8),
            valid_scope_policy_strategy(),
            0..=8,
        ),
    ) {
        let policy = PrivacyPolicy::new(scopes.clone()).expect("all generated scopes are valid");
        prop_assert_eq!(policy.len(), scopes.len());
        prop_assert_eq!(policy.is_empty(), scopes.is_empty());

        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, scopes.len());
        prop_assert_eq!(snap.local_only_scopes + snap.disclosing_scopes, snap.configured_scopes);
        prop_assert_eq!(snap.accepted_scopes + snap.mitigated_scopes, snap.disclosing_scopes);
        prop_assert!(snap.relay_enabled_scopes <= snap.disclosing_scopes);

        let expected_max = scopes.values().filter_map(|p| match p {
            ScopePolicy::LocalOnly => None,
            ScopePolicy::Disclose(d) => Some(d.retention_secs),
        }).max();
        prop_assert_eq!(snap.max_retention_secs, expected_max);
    }

    #[test]
    fn release_expired_unconfigured_and_local_only_invariants(
        query in query_strategy(b"scope-a".to_vec()),
        candidates in prop::collection::vec(peer_key_strategy(), 0..=10),
        extra_now in 0_u64..1000,
    ) {
        let empty_policy = PrivacyPolicy::default();
        let expired_now = query.expires_at.saturating_add(extra_now);
        prop_assert_eq!(
            release(&empty_policy, &query, &candidates, expired_now),
            Err(ReleaseError::Expired)
        );

        let now = query.expires_at - 1;
        let distinct: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        // Unconfigured scope
        let rel_unconf = release(&empty_policy, &query, &candidates, now).expect("unexpired");
        prop_assert!(rel_unconf.sends.is_empty());
        prop_assert_eq!(rel_unconf.decision, None);
        prop_assert_eq!(rel_unconf.withheld.len(), distinct.len());
        prop_assert!(rel_unconf.withheld.values().all(|w| *w == Withheld::Unconfigured));
        let sum_u = rel_unconf.summary();
        prop_assert_eq!(sum_u.released_count, 0);
        prop_assert_eq!(sum_u.withheld_unconfigured, distinct.len());
        prop_assert_eq!(sum_u.withheld_local_only, 0);

        // LocalOnly scope
        let local_policy = PrivacyPolicy::new(BTreeMap::from([(
            query.scope.clone(),
            ScopePolicy::LocalOnly,
        )]))
        .unwrap();
        let rel_local = release(&local_policy, &query, &candidates, now).expect("unexpired");
        prop_assert!(rel_local.sends.is_empty());
        prop_assert_eq!(rel_local.decision, None);
        prop_assert_eq!(rel_local.withheld.len(), distinct.len());
        prop_assert!(rel_local.withheld.values().all(|w| *w == Withheld::LocalOnly));
        let sum_l = rel_local.summary();
        prop_assert_eq!(sum_l.withheld_local_only, distinct.len());
        prop_assert_eq!(sum_l.withheld_unconfigured, 0);
    }

    #[test]
    fn release_disclose_partition_fields_and_retention_cap(
        disclose in valid_disclose_strategy(),
        query in query_strategy(b"shared".to_vec()),
        candidates in prop::collection::vec(peer_key_strategy(), 0..=10),
        now_seed in any::<u64>(),
    ) {
        let now = now_seed % query.expires_at;
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            query.scope.clone(),
            ScopePolicy::Disclose(disclose.clone()),
        )]))
        .unwrap();

        let rel = release(&policy, &query, &candidates, now).expect("unexpired release");
        let distinct: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        let send_keys: BTreeSet<PeerKey> = rel.sends.keys().copied().collect();
        let withheld_keys: BTreeSet<PeerKey> = rel.withheld.keys().copied().collect();

        prop_assert!(send_keys.is_disjoint(&withheld_keys));
        let union: BTreeSet<PeerKey> = send_keys.union(&withheld_keys).copied().collect();
        prop_assert_eq!(union, distinct);
        prop_assert_eq!(rel.recipients(), send_keys.clone());
        prop_assert_eq!(rel.decision, Some(disclose.decision));
        prop_assert!(rel.withheld.values().all(|w| *w == Withheld::NotAuthorized));

        let expected_retain = now.saturating_add(disclose.retention_secs).min(query.expires_at);
        for (peer, disc) in &rel.sends {
            prop_assert!(disclose.recipients.contains(peer));
            prop_assert_eq!(disc.retain_until, expected_retain);
            prop_assert!(disc.retain_until <= query.expires_at);
            prop_assert_eq!(disc.relay, disclose.relay);
            let carried = disc.fields();
            for req in Field::REQUIRED {
                prop_assert!(carried.contains(&req));
            }
            prop_assert!(carried.is_subset(&disclose.fields));
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(summary.withheld_not_authorized, rel.withheld.len());
        prop_assert_eq!(summary.decision, Some(disclose.decision));
    }

    #[test]
    fn gate_admit_send_expiry_mismatch_and_unreleased_rejection(
        disclose in valid_disclose_strategy(),
        query in query_strategy(b"gated".to_vec()),
        unreleased_peer in Just([255_u8; 32]),
    ) {
        let now = query.expires_at - 1;
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            query.scope.clone(),
            ScopePolicy::Disclose(disclose.clone()),
        )]))
        .unwrap();
        let candidates: Vec<PeerKey> = disclose.recipients.iter().copied().collect();
        let rel = release(&policy, &query, &candidates, now).unwrap();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), rel.sends.len());

        let (&peer, disc) = rel.sends.iter().next().unwrap();

        // Unreleased peer rejected without logging.
        prop_assert_eq!(gate.send(unreleased_peer, disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        // Expired timestamp rejected without logging.
        prop_assert_eq!(gate.send(peer, disc, query.expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Tampered disclosure rejected without logging.
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure succeeds and records Sent.
        prop_assert_eq!(gate.send(peer, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, peer);
        prop_assert_eq!(gate.sent()[0].request_id, query.request_id);
        prop_assert_eq!(&gate.sent()[0].fields, &disc.fields());
    }

    #[test]
    fn gate_prune_and_snapshot_at_accounting(
        disclose in valid_disclose_strategy(),
        expiries in prop::collection::vec(10_u64..1000, 1..=6),
        prune_now in 0_u64..1100,
    ) {
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            b"s".to_vec(),
            ScopePolicy::Disclose(disclose.clone()),
        )]))
        .unwrap();
        let candidates: Vec<PeerKey> = disclose.recipients.iter().copied().collect();
        let mut gate = Gate::new();

        for (idx, &exp) in expiries.iter().enumerate() {
            let mut req_id = [0_u8; 32];
            req_id[0] = u8::try_from(idx).unwrap();
            let q = Query {
                request_id: RequestId(req_id),
                origin: [1_u8; 32],
                scope: b"s".to_vec(),
                terms: b"q".to_vec(),
                limit: Some(5),
                expires_at: exp,
            };
            let rel = release(&policy, &q, &candidates, 0).unwrap();
            gate.admit(&rel);
            if let Some((&peer, disc)) = rel.sends.iter().next() {
                let _ = gate.send(peer, disc, 0);
            }
        }

        let before = gate.snapshot_at(prune_now);
        prop_assert_eq!(before.held_releases, gate.held());
        prop_assert_eq!(before.active_releases_at + before.expired_releases_at, before.held_releases);
        let sent_before = gate.sent().len();
        prop_assert_eq!(before.total_sent, sent_before);

        gate.prune(prune_now);
        let after = gate.snapshot_at(prune_now);
        prop_assert_eq!(gate.held(), before.active_releases_at);
        prop_assert_eq!(after.held_releases, before.active_releases_at);
        prop_assert_eq!(after.expired_releases_at, 0);
        prop_assert_eq!(gate.sent().len(), sent_before);
    }

    #[test]
    fn duplicate_candidate_idempotence(
        disclose in valid_disclose_strategy(),
        query in query_strategy(b"dup".to_vec()),
        candidates in prop::collection::vec(peer_key_strategy(), 0..=8),
    ) {
        let now = query.expires_at - 1;
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            query.scope.clone(),
            ScopePolicy::Disclose(disclose),
        )]))
        .unwrap();

        let mut doubled = candidates.clone();
        doubled.extend_from_slice(&candidates);

        let r1 = release(&policy, &query, &candidates, now).unwrap();
        let r2 = release(&policy, &query, &doubled, now).unwrap();
        prop_assert_eq!(r1, r2);
    }
}
