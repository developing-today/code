//! Property-based tests for `id_sync::federation::slices::b18_query_privacy` (Refs #10264).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn peer(seed: u8) -> [u8; 32] {
    let mut k = [seed; 32];
    k[0] = seed;
    k[31] = seed ^ 0x3C;
    k
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn privacy_policy_validation_and_snapshot_conservation(
        retention in 1u64..=MAX_RETENTION_SECS,
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        relay in any::<bool>(),
    ) {
        let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        if include_origin {
            fields.insert(Field::Origin);
        }
        let all_disclosed = fields.len() == Field::ALL.len();
        let decision = if all_disclosed {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let effective_relay = relay && include_origin;

        let disclose = Disclose {
            recipients: [peer(1), peer(2)].into_iter().collect(),
            fields: fields.clone(),
            retention_secs: retention,
            relay: effective_relay,
            decision,
        };

        let mut map = BTreeMap::new();
        map.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        map.insert(b"shared".to_vec(), ScopePolicy::Disclose(disclose.clone()));

        let policy = PrivacyPolicy::new(map).unwrap();
        let snap = policy.snapshot();
        prop_assert_eq!(policy.len(), 2);
        prop_assert!(!policy.is_empty());
        prop_assert_eq!(snap.configured_scopes, snap.local_only_scopes + snap.disclosing_scopes);
        prop_assert_eq!(snap.disclosing_scopes, snap.accepted_scopes + snap.mitigated_scopes);
        prop_assert_eq!(snap.max_retention_secs, Some(retention));

        // Zero retention fails closed.
        let mut zero_ret = disclose.clone();
        zero_ret.retention_secs = 0;
        let mut m = BTreeMap::new();
        m.insert(b"s".to_vec(), ScopePolicy::Disclose(zero_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::ZeroRetention { scope: b"s".to_vec() })
        );

        // Above ceiling fails closed.
        let mut over_ret = disclose.clone();
        over_ret.retention_secs = MAX_RETENTION_SECS + 1;
        let mut m = BTreeMap::new();
        m.insert(b"s".to_vec(), ScopePolicy::Disclose(over_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RetentionAboveCeiling { scope: b"s".to_vec() })
        );

        // Empty recipients fails closed.
        let mut no_rec = disclose.clone();
        no_rec.recipients.clear();
        let mut m = BTreeMap::new();
        m.insert(b"s".to_vec(), ScopePolicy::Disclose(no_rec));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::NoRecipients { scope: b"s".to_vec() })
        );

        // Mismatched decision fails closed.
        let mut bad_dec = disclose.clone();
        bad_dec.decision = match decision {
            Decision::Accepted => Decision::Mitigated,
            Decision::Mitigated => Decision::Accepted,
        };
        let mut m = BTreeMap::new();
        m.insert(b"s".to_vec(), ScopePolicy::Disclose(bad_dec));
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::DecisionMismatch { scope: b"s".to_vec() })
        );

        // Relay without origin fails closed.
        if !include_origin {
            let mut bad_relay = disclose;
            bad_relay.relay = true;
            let mut m = BTreeMap::new();
            m.insert(b"s".to_vec(), ScopePolicy::Disclose(bad_relay));
            prop_assert_eq!(
                PrivacyPolicy::new(m),
                Err(PolicyError::RelayNeedsOrigin { scope: b"s".to_vec() })
            );
        }
    }

    #[test]
    fn release_partitions_candidates_and_enforces_field_and_retention_bounds(
        now in 10u64..10_000,
        ttl in 1u64..5_000,
        retention in 1u64..=10_000,
        cand_seeds in prop::collection::vec(0u8..8, 1..12),
    ) {
        let allowed: BTreeSet<[u8; 32]> = [peer(1), peer(2), peer(3)].into_iter().collect();
        let fields: BTreeSet<Field> = [Field::Terms, Field::Scope, Field::Limit].into_iter().collect();
        let mut map = BTreeMap::new();
        map.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        map.insert(
            b"mitigated".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: allowed.clone(),
                fields: fields.clone(),
                retention_secs: retention,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(map).unwrap();

        let expires_at = now.saturating_add(ttl);
        let candidates: Vec<[u8; 32]> = cand_seeds.into_iter().map(peer).collect();
        let unique_cands: BTreeSet<[u8; 32]> = candidates.iter().copied().collect();

        let q = Query {
            request_id: RequestId([0x44; 32]),
            origin: peer(99),
            scope: b"mitigated".to_vec(),
            terms: b"rust".to_vec(),
            limit: Some(25),
            expires_at,
        };

        // Expired query fails closed.
        prop_assert_eq!(release(&policy, &q, &candidates, expires_at), Err(ReleaseError::Expired));

        let rel = release(&policy, &q, &candidates, now).unwrap();
        let sum = rel.summary();
        prop_assert_eq!(sum.released_count + sum.withheld_count, unique_cands.len());
        prop_assert_eq!(rel.recipients().len(), sum.released_count);
        prop_assert_eq!(sum.decision, Some(Decision::Mitigated));

        for (p, disc) in &rel.sends {
            prop_assert!(allowed.contains(p));
            prop_assert_eq!(disc.fields(), fields.clone());
            prop_assert_eq!(disc.limit, Some(25));
            prop_assert_eq!(disc.deadline, None);
            prop_assert_eq!(disc.origin, None);
            prop_assert!(disc.retain_until <= expires_at);
            prop_assert!(!disc.relay);
        }
        for (p, reason) in &rel.withheld {
            prop_assert!(!allowed.contains(p));
            prop_assert_eq!(*reason, Withheld::NotAuthorized);
        }

        // LocalOnly scope withholds every candidate with Withheld::LocalOnly.
        let q_local = Query { scope: b"local".to_vec(), ..q.clone() };
        let rel_local = release(&policy, &q_local, &candidates, now).unwrap();
        prop_assert!(rel_local.sends.is_empty());
        prop_assert_eq!(rel_local.summary().withheld_local_only, unique_cands.len());

        // Unconfigured scope withholds every candidate with Withheld::Unconfigured.
        let q_unconf = Query { scope: b"unknown".to_vec(), ..q };
        let rel_unconf = release(&policy, &q_unconf, &candidates, now).unwrap();
        prop_assert!(rel_unconf.sends.is_empty());
        prop_assert_eq!(rel_unconf.summary().withheld_unconfigured, unique_cands.len());
    }

    #[test]
    fn gate_admit_send_prune_and_snapshot_invariants(
        now in 10u64..10_000,
        ttl in 1u64..5_000,
    ) {
        let p_ok = peer(1);
        let p_denied = peer(2);
        let mut map = BTreeMap::new();
        map.insert(
            b"pub".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: [p_ok].into_iter().collect(),
                fields: Field::ALL.into_iter().collect(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(map).unwrap();
        let expires_at = now.saturating_add(ttl);
        let q = Query {
            request_id: RequestId([0x77; 32]),
            origin: peer(9),
            scope: b"pub".to_vec(),
            terms: b"sync".to_vec(),
            limit: Some(10),
            expires_at,
        };
        let rel = release(&policy, &q, &[p_ok, p_denied], now).unwrap();
        let disc = rel.sends.get(&p_ok).unwrap().clone();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer fails NotReleased.
        prop_assert_eq!(gate.send(p_denied, &disc, now), Err(GateError::NotReleased));

        // Tampered disclosure fails Mismatch.
        let mut tampered = disc.clone();
        tampered.relay = false;
        prop_assert_eq!(gate.send(p_ok, &tampered, now), Err(GateError::Mismatch));

        // Valid send succeeds and is logged.
        prop_assert_eq!(gate.send(p_ok, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        // At/after expiry fails Expired.
        prop_assert_eq!(gate.send(p_ok, &disc, expires_at), Err(GateError::Expired));

        let snap_exp = gate.snapshot_at(expires_at);
        prop_assert_eq!(
            snap_exp.held_releases,
            snap_exp.active_releases_at + snap_exp.expired_releases_at
        );
        prop_assert_eq!(snap_exp.expired_releases_at, 1);

        // Pruning drops expired releases but keeps the sent log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
