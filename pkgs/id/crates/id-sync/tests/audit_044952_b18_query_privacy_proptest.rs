//! Property-based tests for `federation::slices::b18_query_privacy`.
//!
//! Run 96 (`id-sync-audit-044952-b18-query-privacy-v1`) — strictly additive
//! invariants for `PrivacyPolicy`, `release`, `Disclosure`, `ReleaseSummary`,
//! and `Gate` enforcement/pruning.
//! Refs #10264, Refs #4406, Refs #25105.
//!
//! ## ABI.md Boundary Note
//! Federation B18 query-privacy property tests in `id-sync` validate pure-Rust disclosure/gate invariants and do not touch Roc platform FFI bindings.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `3e085b864d676c8e4fef87a3905f38c7b256ea49` (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn key_from_u8(v: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = v;
    out[31] = v.wrapping_mul(17).wrapping_add(3);
    out
}

fn arb_optional_fields() -> impl Strategy<Value = (bool, bool, bool)> {
    (any::<bool>(), any::<bool>(), any::<bool>())
}

fn build_valid_disclose(
    recipients: BTreeSet<PeerKey>,
    opt_limit: bool,
    opt_deadline: bool,
    opt_origin: bool,
    retention_secs: u64,
    relay_req: bool,
) -> Disclose {
    let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
    if opt_limit {
        fields.insert(Field::Limit);
    }
    if opt_deadline {
        fields.insert(Field::Deadline);
    }
    if opt_origin {
        fields.insert(Field::Origin);
    }
    let relay = relay_req && opt_origin;
    let decision = if fields.len() == Field::ALL.len() {
        Decision::Accepted
    } else {
        Decision::Mitigated
    };
    Disclose {
        recipients,
        fields,
        retention_secs,
        relay,
        decision,
    }
}

proptest! {
    #[test]
    fn policy_validation_rejects_every_misconfiguration(
        scope in prop::collection::vec(any::<u8>(), 1..=8),
        peer_id in 0u8..16u8,
        valid_retention in 1u64..=MAX_RETENTION_SECS,
        over_retention in (MAX_RETENTION_SECS + 1)..=(MAX_RETENTION_SECS + 100_000),
    ) {
        let peer = key_from_u8(peer_id);
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

        // 1. NoRecipients
        let no_recip = Disclose {
            recipients: BTreeSet::new(),
            fields: all_fields.clone(),
            retention_secs: valid_retention,
            relay: false,
            decision: Decision::Accepted,
        };
        let res = PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(no_recip))]));
        prop_assert_eq!(res.unwrap_err(), PolicyError::NoRecipients { scope: scope.clone() });

        // 2. MissingRequired (Terms)
        let mut no_terms_fields = all_fields.clone();
        no_terms_fields.remove(&Field::Terms);
        let no_terms = Disclose {
            recipients: BTreeSet::from([peer]),
            fields: no_terms_fields,
            retention_secs: valid_retention,
            relay: false,
            decision: Decision::Mitigated,
        };
        let res = PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(no_terms))]));
        prop_assert_eq!(
            res.unwrap_err(),
            PolicyError::MissingRequired { scope: scope.clone(), field: Field::Terms }
        );

        // 3. ZeroRetention
        let zero_ret = Disclose {
            recipients: BTreeSet::from([peer]),
            fields: all_fields.clone(),
            retention_secs: 0,
            relay: false,
            decision: Decision::Accepted,
        };
        let res = PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(zero_ret))]));
        prop_assert_eq!(res.unwrap_err(), PolicyError::ZeroRetention { scope: scope.clone() });

        // 4. RetentionAboveCeiling
        let over_ret = Disclose {
            recipients: BTreeSet::from([peer]),
            fields: all_fields.clone(),
            retention_secs: over_retention,
            relay: false,
            decision: Decision::Accepted,
        };
        let res = PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(over_ret))]));
        prop_assert_eq!(res.unwrap_err(), PolicyError::RetentionAboveCeiling { scope: scope.clone() });

        // 5. RelayNeedsOrigin
        let mut no_origin_fields = all_fields.clone();
        no_origin_fields.remove(&Field::Origin);
        let relay_no_origin = Disclose {
            recipients: BTreeSet::from([peer]),
            fields: no_origin_fields,
            retention_secs: valid_retention,
            relay: true,
            decision: Decision::Mitigated,
        };
        let res = PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(relay_no_origin))]));
        prop_assert_eq!(res.unwrap_err(), PolicyError::RelayNeedsOrigin { scope: scope.clone() });

        // 6. DecisionMismatch (all fields labeled Mitigated)
        let mismatch = Disclose {
            recipients: BTreeSet::from([peer]),
            fields: all_fields,
            retention_secs: valid_retention,
            relay: false,
            decision: Decision::Mitigated,
        };
        let res = PrivacyPolicy::new(BTreeMap::from([(scope.clone(), ScopePolicy::Disclose(mismatch))]));
        prop_assert_eq!(res.unwrap_err(), PolicyError::DecisionMismatch { scope });
    }

    #[test]
    fn privacy_policy_snapshot_counts_and_max_retention(
        entries in prop::collection::btree_map(
            prop::collection::vec(0u8..8u8, 1..=4),
            (
                any::<bool>(),
                prop::collection::btree_set((0u8..8u8).prop_map(key_from_u8), 1..=3),
                arb_optional_fields(),
                1u64..=MAX_RETENTION_SECS,
                any::<bool>(),
            ),
            0..=6,
        ),
    ) {
        let mut scopes = BTreeMap::new();
        let mut exp_local = 0usize;
        let mut exp_disclose = 0usize;
        let mut exp_accepted = 0usize;
        let mut exp_mitigated = 0usize;
        let mut exp_relay = 0usize;
        let mut exp_max_ret: Option<u64> = None;

        for (scope, (is_local, recipients, (ol, od, oo), ret, relay_req)) in entries {
            if is_local {
                scopes.insert(scope, ScopePolicy::LocalOnly);
                exp_local += 1;
            } else {
                let d = build_valid_disclose(recipients, ol, od, oo, ret, relay_req);
                exp_disclose += 1;
                match d.decision {
                    Decision::Accepted => exp_accepted += 1,
                    Decision::Mitigated => exp_mitigated += 1,
                }
                if d.relay {
                    exp_relay += 1;
                }
                exp_max_ret = Some(exp_max_ret.map_or(d.retention_secs, |m| m.max(d.retention_secs)));
                scopes.insert(scope, ScopePolicy::Disclose(d));
            }
        }

        let policy = PrivacyPolicy::new(scopes.clone()).unwrap();
        prop_assert_eq!(policy.len(), scopes.len());
        prop_assert_eq!(policy.is_empty(), scopes.is_empty());

        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, scopes.len());
        prop_assert_eq!(snap.local_only_scopes, exp_local);
        prop_assert_eq!(snap.disclosing_scopes, exp_disclose);
        prop_assert_eq!(snap.local_only_scopes + snap.disclosing_scopes, snap.configured_scopes);
        prop_assert_eq!(snap.accepted_scopes, exp_accepted);
        prop_assert_eq!(snap.mitigated_scopes, exp_mitigated);
        prop_assert_eq!(snap.accepted_scopes + snap.mitigated_scopes, snap.disclosing_scopes);
        prop_assert_eq!(snap.relay_enabled_scopes, exp_relay);
        prop_assert_eq!(snap.max_retention_secs, exp_max_ret);
    }

    #[test]
    fn release_expired_and_opt_in_withholding(
        scope in prop::collection::vec(0u8..8u8, 1..=6),
        terms in prop::collection::vec(any::<u8>(), 0..=8),
        candidates in prop::collection::vec((0u8..12u8).prop_map(key_from_u8), 0..=6),
        expires_at in 1u64..10_000u64,
        delta in 0u64..5_000u64,
        is_local_only in any::<bool>(),
    ) {
        let mut scopes = BTreeMap::new();
        if is_local_only {
            scopes.insert(scope.clone(), ScopePolicy::LocalOnly);
        }
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: RequestId(key_from_u8(1)),
            origin: key_from_u8(2),
            scope,
            terms,
            limit: Some(10),
            expires_at,
        };

        // Expired at or after expires_at
        let expired_now = expires_at.saturating_add(delta);
        prop_assert_eq!(release(&policy, &query, &candidates, expired_now), Err(ReleaseError::Expired));

        // Active before expires_at
        let active_now = expires_at - 1;
        let rel = release(&policy, &query, &candidates, active_now).unwrap();
        prop_assert!(rel.sends.is_empty());
        prop_assert!(rel.recipients().is_empty());
        prop_assert_eq!(rel.decision, None);

        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        prop_assert_eq!(rel.withheld.len(), unique_candidates.len());
        let expected_reason = if is_local_only {
            Withheld::LocalOnly
        } else {
            Withheld::Unconfigured
        };
        for peer in &unique_candidates {
            prop_assert_eq!(rel.withheld.get(peer), Some(&expected_reason));
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, 0);
        prop_assert_eq!(summary.withheld_count, unique_candidates.len());
        prop_assert_eq!(summary.decision, None);
    }

    #[test]
    fn release_disclose_partitions_candidates_and_bounds_retention(
        scope in prop::collection::vec(0u8..8u8, 1..=6),
        terms in prop::collection::vec(any::<u8>(), 0..=8),
        recipients in prop::collection::btree_set((0u8..10u8).prop_map(key_from_u8), 1..=5),
        candidates in prop::collection::vec((0u8..12u8).prop_map(key_from_u8), 0..=8),
        (opt_limit, opt_deadline, opt_origin) in arb_optional_fields(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay_req in any::<bool>(),
        limit in prop::option::of(0u32..1000u32),
        now in 0u64..100_000u64,
        ttl in 1u64..100_000u64,
    ) {
        let disclose = build_valid_disclose(
            recipients.clone(),
            opt_limit,
            opt_deadline,
            opt_origin,
            retention_secs,
            relay_req,
        );
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(disclose.clone()),
        )]))
        .unwrap();

        let expires_at = now.saturating_add(ttl);
        let origin: OriginKey = key_from_u8(99);
        let query = Query {
            request_id: RequestId(key_from_u8(42)),
            origin,
            scope,
            terms,
            limit,
            expires_at,
        };

        let rel = release(&policy, &query, &candidates, now).unwrap();
        prop_assert_eq!(rel.decision, Some(disclose.decision));
        prop_assert_eq!(rel.expires_at, expires_at);

        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        prop_assert_eq!(rel.sends.len() + rel.withheld.len(), unique_candidates.len());

        let expected_retain = now.saturating_add(disclose.retention_secs).min(expires_at);
        for peer in &unique_candidates {
            if recipients.contains(peer) {
                let d = rel.sends.get(peer).unwrap();
                prop_assert!(!rel.withheld.contains_key(peer));
                prop_assert_eq!(d.retain_until, expected_retain);
                prop_assert!(d.retain_until <= expires_at);
                prop_assert_eq!(d.relay, disclose.relay);
                prop_assert_eq!(d.origin, opt_origin.then_some(origin));
                prop_assert_eq!(d.deadline, opt_deadline.then_some(expires_at));
                prop_assert_eq!(d.limit, limit.filter(|_| opt_limit));
                let actual_fields = d.fields();
                prop_assert!(actual_fields.contains(&Field::Terms));
                prop_assert!(actual_fields.contains(&Field::Scope));
                prop_assert!(actual_fields.is_subset(&disclose.fields));
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(summary.withheld_not_authorized, rel.withheld.len());
        prop_assert_eq!(summary.withheld_local_only, 0);
        prop_assert_eq!(summary.withheld_unconfigured, 0);
        prop_assert_eq!(summary.decision, Some(disclose.decision));
    }

    #[test]
    fn gate_enforces_release_expiry_tamper_and_prune(
        scope in prop::collection::vec(0u8..8u8, 1..=6),
        terms in prop::collection::vec(any::<u8>(), 1..=8),
        auth_peer_id in 0u8..8u8,
        unauth_peer_id in 8u8..16u8,
        now in 0u64..10_000u64,
        ttl in 1u64..10_000u64,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
    ) {
        let auth_peer = key_from_u8(auth_peer_id);
        let unauth_peer = key_from_u8(unauth_peer_id);
        let disclose = build_valid_disclose(
            BTreeSet::from([auth_peer]),
            true,
            true,
            true,
            retention_secs,
            true,
        );
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(disclose),
        )]))
        .unwrap();

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId(key_from_u8(7)),
            origin: key_from_u8(8),
            scope,
            terms,
            limit: Some(5),
            expires_at,
        };
        let rel = release(&policy, &query, &[auth_peer, unauth_peer], now).unwrap();
        let released_disclosure = rel.sends.get(&auth_peer).unwrap().clone();

        let mut gate = Gate::new();
        // Before admit -> NotReleased
        prop_assert_eq!(
            gate.send(auth_peer, &released_disclosure, now),
            Err(GateError::NotReleased)
        );
        prop_assert!(gate.sent().is_empty());

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer -> NotReleased
        prop_assert_eq!(
            gate.send(unauth_peer, &released_disclosure, now),
            Err(GateError::NotReleased)
        );

        // Tampered disclosure -> Mismatch
        let mut tampered = released_disclosure.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Expired send -> Expired
        prop_assert_eq!(
            gate.send(auth_peer, &released_disclosure, expires_at),
            Err(GateError::Expired)
        );
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry -> Ok and recorded
        prop_assert_eq!(gate.send(auth_peer, &released_disclosure, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, auth_peer);
        prop_assert_eq!(gate.sent()[0].request_id, query.request_id);
        prop_assert_eq!(&gate.sent()[0].fields, &released_disclosure.fields());

        // Snapshot and prune invariants
        let snap_active = gate.snapshot_at(now);
        prop_assert_eq!(snap_active.held_releases, 1);
        prop_assert_eq!(snap_active.active_releases_at, 1);
        prop_assert_eq!(snap_active.expired_releases_at, 0);
        prop_assert_eq!(snap_active.total_sent, 1);
        prop_assert_eq!(snap_active.distinct_recipients_sent, 1);

        let snap_expired = gate.snapshot_at(expires_at);
        prop_assert_eq!(snap_expired.active_releases_at, 0);
        prop_assert_eq!(snap_expired.expired_releases_at, 1);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
