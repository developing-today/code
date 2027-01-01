//! Property-based audit tests for `id_sync::federation::slices::b18_query_privacy` (slice B18).
//!
//! Produced by Run 202 (`Gemini 22:47:44 id-sync audit`, seed `8d6d3458dd1d2131`).
//! Refs #10264, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_key_strategy() -> impl Strategy<Value = PeerKey> {
    (1u8..9u8).prop_map(|b| [b; 32])
}

fn origin_key_strategy() -> impl Strategy<Value = OriginKey> {
    (10u8..18u8).prop_map(|b| [b; 32])
}

fn field_subset_strategy() -> impl Strategy<Value = BTreeSet<Field>> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(terms, scope, limit, deadline, origin)| {
            let mut set = BTreeSet::new();
            if terms {
                set.insert(Field::Terms);
            }
            if scope {
                set.insert(Field::Scope);
            }
            if limit {
                set.insert(Field::Limit);
            }
            if deadline {
                set.insert(Field::Deadline);
            }
            if origin {
                set.insert(Field::Origin);
            }
            set
        })
}

fn valid_disclose_strategy() -> impl Strategy<Value = Disclose> {
    (
        prop::collection::btree_set(peer_key_strategy(), 1..5),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        1u64..=MAX_RETENTION_SECS,
        any::<bool>(),
    )
        .prop_map(
            |(recipients, has_limit, has_deadline, has_origin, retention_secs, relay_req)| {
                let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
                if has_limit {
                    fields.insert(Field::Limit);
                }
                if has_deadline {
                    fields.insert(Field::Deadline);
                }
                let relay = relay_req && has_origin;
                if has_origin {
                    fields.insert(Field::Origin);
                }
                let all_present = Field::ALL.iter().all(|f| fields.contains(f));
                let decision = if all_present {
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
            },
        )
}

fn scope_bytes_strategy() -> impl Strategy<Value = Vec<u8>> {
    (0u8..6u8).prop_map(|i| format!("scope-{i}").into_bytes())
}

proptest! {
    #[test]
    fn prop_policy_validation_enforces_all_invariants(
        recipients in prop::collection::btree_set(peer_key_strategy(), 0..4),
        fields in field_subset_strategy(),
        retention_case in prop_oneof![
            Just(0u64),
            1u64..=MAX_RETENTION_SECS,
            (MAX_RETENTION_SECS + 1)..=(MAX_RETENTION_SECS + 1000),
        ],
        relay in any::<bool>(),
        decision in prop_oneof![Just(Decision::Accepted), Just(Decision::Mitigated)],
    ) {
        let scope = b"audit-scope".to_vec();
        let disclose = Disclose {
            recipients: recipients.clone(),
            fields: fields.clone(),
            retention_secs: retention_case,
            relay,
            decision,
        };
        let mut map = BTreeMap::new();
        map.insert(scope.clone(), ScopePolicy::Disclose(disclose));

        let res = PrivacyPolicy::new(map);
        let withholds = Field::ALL.iter().any(|f| !fields.contains(f));
        let truthful = match decision {
            Decision::Accepted => !withholds,
            Decision::Mitigated => withholds,
        };

        if recipients.is_empty() {
            prop_assert_eq!(res, Err(PolicyError::NoRecipients { scope }));
        } else if !fields.contains(&Field::Terms) {
            prop_assert_eq!(
                res,
                Err(PolicyError::MissingRequired {
                    scope,
                    field: Field::Terms
                })
            );
        } else if !fields.contains(&Field::Scope) {
            prop_assert_eq!(
                res,
                Err(PolicyError::MissingRequired {
                    scope,
                    field: Field::Scope
                })
            );
        } else if retention_case == 0 {
            prop_assert_eq!(res, Err(PolicyError::ZeroRetention { scope }));
        } else if retention_case > MAX_RETENTION_SECS {
            prop_assert_eq!(res, Err(PolicyError::RetentionAboveCeiling { scope }));
        } else if relay && !fields.contains(&Field::Origin) {
            prop_assert_eq!(res, Err(PolicyError::RelayNeedsOrigin { scope }));
        } else if !truthful {
            prop_assert_eq!(res, Err(PolicyError::DecisionMismatch { scope }));
        } else {
            let policy = res.unwrap();
            prop_assert_eq!(policy.len(), 1);
            prop_assert!(!policy.is_empty());
            prop_assert!(policy.get(b"audit-scope").is_some());
        }
    }

    #[test]
    fn prop_policy_snapshot_conservation(
        entries in prop::collection::vec(
            (
                scope_bytes_strategy(),
                prop_oneof![
                    Just(ScopePolicy::LocalOnly),
                    valid_disclose_strategy().prop_map(ScopePolicy::Disclose),
                ],
            ),
            0..8,
        )
    ) {
        let scopes: BTreeMap<Vec<u8>, ScopePolicy> = entries.into_iter().collect();
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let snap = policy.snapshot();

        prop_assert_eq!(snap.configured_scopes, policy.len());
        prop_assert_eq!(policy.is_empty(), policy.len() == 0);
        prop_assert_eq!(
            snap.local_only_scopes + snap.disclosing_scopes,
            snap.configured_scopes
        );
        prop_assert_eq!(
            snap.accepted_scopes + snap.mitigated_scopes,
            snap.disclosing_scopes
        );
        prop_assert!(snap.relay_enabled_scopes <= snap.disclosing_scopes);
        prop_assert_eq!(snap.max_retention_secs.is_some(), snap.disclosing_scopes > 0);
        if let Some(max_ret) = snap.max_retention_secs {
            prop_assert!(max_ret >= 1 && max_ret <= MAX_RETENTION_SECS);
        }
    }

    #[test]
    fn prop_release_expiry_and_local_only_fail_closed(
        origin in origin_key_strategy(),
        candidates in prop::collection::vec(peer_key_strategy(), 0..10),
        now in 0u64..1000u64,
        expires_at in 0u64..1000u64,
        explicit_local_only in any::<bool>(),
    ) {
        let mut scopes = BTreeMap::new();
        if explicit_local_only {
            scopes.insert(b"priv".to_vec(), ScopePolicy::LocalOnly);
        }
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: RequestId([4u8; 32]),
            origin,
            scope: b"priv".to_vec(),
            terms: b"secret".to_vec(),
            limit: Some(5),
            expires_at,
        };

        let res = release(&policy, &query, &candidates, now);
        if now >= expires_at {
            prop_assert_eq!(res, Err(ReleaseError::Expired));
        } else {
            let rel = res.unwrap();
            prop_assert!(rel.sends.is_empty());
            prop_assert!(rel.recipients().is_empty());
            prop_assert_eq!(rel.decision, None);

            let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();
            prop_assert_eq!(rel.withheld.len(), unique_candidates.len());
            let expected_reason = if explicit_local_only {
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
            if explicit_local_only {
                prop_assert_eq!(summary.withheld_local_only, unique_candidates.len());
                prop_assert_eq!(summary.withheld_unconfigured, 0);
            } else {
                prop_assert_eq!(summary.withheld_local_only, 0);
                prop_assert_eq!(summary.withheld_unconfigured, unique_candidates.len());
            }
            prop_assert_eq!(summary.withheld_not_authorized, 0);
        }
    }

    #[test]
    fn prop_release_disclose_field_filtering_retention_cap_and_summary(
        disclose in valid_disclose_strategy(),
        origin in origin_key_strategy(),
        limit in prop::option::of(1u32..500u32),
        candidates in prop::collection::vec(peer_key_strategy(), 0..12),
        now in 0u64..100_000u64,
        ttl in 1u64..10_000_000u64,
    ) {
        let expires_at = now.saturating_add(ttl);
        prop_assume!(now < expires_at);

        let mut scopes = BTreeMap::new();
        scopes.insert(b"shared".to_vec(), ScopePolicy::Disclose(disclose.clone()));
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let query = Query {
            request_id: RequestId([5u8; 32]),
            origin,
            scope: b"shared".to_vec(),
            terms: b"query-terms".to_vec(),
            limit,
            expires_at,
        };

        let rel = release(&policy, &query, &candidates, now).unwrap();
        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        prop_assert_eq!(rel.request_id, query.request_id);
        prop_assert_eq!(rel.expires_at, query.expires_at);
        prop_assert_eq!(rel.decision, Some(disclose.decision));
        prop_assert_eq!(rel.sends.len() + rel.withheld.len(), unique_candidates.len());
        prop_assert_eq!(rel.recipients(), rel.sends.keys().copied().collect());

        let expected_retain_until = now
            .saturating_add(disclose.retention_secs)
            .min(query.expires_at);

        for peer in &unique_candidates {
            if disclose.recipients.contains(peer) {
                prop_assert!(!rel.withheld.contains_key(peer));
                let disc = rel.sends.get(peer).unwrap();
                prop_assert_eq!(disc.request_id, query.request_id);
                prop_assert_eq!(&disc.scope, &query.scope);
                prop_assert_eq!(&disc.terms, &query.terms);
                prop_assert_eq!(disc.relay, disclose.relay);
                prop_assert_eq!(disc.retain_until, expected_retain_until);
                prop_assert!(disc.retain_until <= query.expires_at);
                prop_assert!(disc.retain_until <= now.saturating_add(MAX_RETENTION_SECS));

                let expected_limit = if disclose.fields.contains(&Field::Limit) {
                    query.limit
                } else {
                    None
                };
                let expected_deadline = if disclose.fields.contains(&Field::Deadline) {
                    Some(query.expires_at)
                } else {
                    None
                };
                let expected_origin = if disclose.fields.contains(&Field::Origin) {
                    Some(query.origin)
                } else {
                    None
                };
                prop_assert_eq!(disc.limit, expected_limit);
                prop_assert_eq!(disc.deadline, expected_deadline);
                prop_assert_eq!(disc.origin, expected_origin);

                let disc_fields = disc.fields();
                prop_assert!(disc_fields.contains(&Field::Terms));
                prop_assert!(disc_fields.contains(&Field::Scope));
                prop_assert!(disc_fields.is_subset(&disclose.fields));
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(summary.withheld_local_only, 0);
        prop_assert_eq!(summary.withheld_unconfigured, 0);
        prop_assert_eq!(summary.withheld_not_authorized, rel.withheld.len());
        prop_assert_eq!(summary.decision, Some(disclose.decision));
    }

    #[test]
    fn prop_gate_enforces_exact_disclosure_expiry_and_pruning(
        disclose in valid_disclose_strategy(),
        origin in origin_key_strategy(),
        now in 10u64..1000u64,
        ttl in 10u64..1000u64,
        extra_peer in peer_key_strategy(),
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut scopes = BTreeMap::new();
        scopes.insert(b"shared".to_vec(), ScopePolicy::Disclose(disclose.clone()));
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let candidates: Vec<PeerKey> = disclose.recipients.iter().copied().collect();
        let query = Query {
            request_id: RequestId([6u8; 32]),
            origin,
            scope: b"shared".to_vec(),
            terms: b"rust".to_vec(),
            limit: Some(10),
            expires_at,
        };
        let rel = release(&policy, &query, &candidates, now).unwrap();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), rel.sends.len());

        let first_peer = candidates[0];
        let disc = rel.sends.get(&first_peer).unwrap().clone();

        // Unreleased peer is rejected.
        if !disclose.recipients.contains(&extra_peer) {
            prop_assert_eq!(gate.send(extra_peer, &disc, now), Err(GateError::NotReleased));
        }

        // Tampered disclosure is rejected with Mismatch.
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(first_peer, &tampered, now), Err(GateError::Mismatch));

        // Expired send is rejected with Expired.
        prop_assert_eq!(gate.send(first_peer, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact unexpired disclosure succeeds and is logged.
        prop_assert_eq!(gate.send(first_peer, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(&gate.sent()[0].peer, &first_peer);
        prop_assert_eq!(&gate.sent()[0].request_id, &query.request_id);
        prop_assert_eq!(&gate.sent()[0].fields, &disc.fields());

        let snap_active = gate.snapshot_at(now);
        prop_assert_eq!(snap_active.held_releases, gate.held());
        prop_assert_eq!(snap_active.active_releases_at, gate.held());
        prop_assert_eq!(snap_active.expired_releases_at, 0);
        prop_assert_eq!(snap_active.total_sent, 1);
        prop_assert_eq!(snap_active.distinct_recipients_sent, 1);

        let snap_expired = gate.snapshot_at(expires_at);
        prop_assert_eq!(snap_expired.active_releases_at, 0);
        prop_assert_eq!(snap_expired.expired_releases_at, gate.held());

        // Prune at expiry clears all held releases while preserving the send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.snapshot_at(expires_at).expired_releases_at, 0);
    }
}
