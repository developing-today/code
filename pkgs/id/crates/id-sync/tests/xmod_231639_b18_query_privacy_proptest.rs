//! Property-based tests for B18 federated query privacy policy, release,
//! and transport gate (`id_sync::federation::slices::b18_query_privacy`,
//! Refs #10264).
//!
//! Covers `PrivacyPolicy::new` validation precedence and lexicographical
//! scope ordering, truthful `Decision` vs. field-set enforcement,
//! `PrivacyPolicySnapshot` accounting, `release` expiration, opt-in
//! `Unconfigured`/`LocalOnly` withholding, candidate partitioning and
//! deduplication, `Disclosure` field projection and saturating
//! `retain_until` clamping, `Gate::admit`/`send`/`prune` error precedence
//! and replacement semantics, and `GateSnapshot` invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Sent, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_from_tag(tag: u8) -> PeerKey {
    [tag; 32]
}

fn origin_from_tag(tag: u8) -> OriginKey {
    [tag; 32]
}

fn fields_from_mask(
    include_limit: bool,
    include_deadline: bool,
    include_origin: bool,
) -> BTreeSet<Field> {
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
    fields
}

fn valid_disclose(
    recipients: BTreeSet<PeerKey>,
    include_limit: bool,
    include_deadline: bool,
    include_origin: bool,
    retention_secs: u64,
    want_relay: bool,
) -> Disclose {
    let fields = fields_from_mask(include_limit, include_deadline, include_origin);
    let all_present = include_limit && include_deadline && include_origin;
    let decision = if all_present {
        Decision::Accepted
    } else {
        Decision::Mitigated
    };
    let relay = want_relay && include_origin;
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
    fn prop_policy_validation_precedence_and_scope_ordering(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        peer_tag in any::<u8>(),
        excess in 1u64..10_000u64,
    ) {
        let peer = peer_from_tag(peer_tag);
        let one_peer = BTreeSet::from([peer]);

        // 1. NoRecipients beats MissingRequired, ZeroRetention, RelayNeedsOrigin, DecisionMismatch.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: BTreeSet::new(),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. MissingRequired(Terms) beats MissingRequired(Scope) and later errors.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: BTreeSet::new(),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            })
        );

        // 3. MissingRequired(Scope) when Terms is present.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: BTreeSet::from([Field::Terms]),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Scope,
            })
        );

        // 4. ZeroRetention beats RelayNeedsOrigin and DecisionMismatch.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: Field::REQUIRED.into_iter().collect(),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 5. RetentionAboveCeiling beats RelayNeedsOrigin and DecisionMismatch.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: Field::REQUIRED.into_iter().collect(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(excess),
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 6. RelayNeedsOrigin beats DecisionMismatch.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer.clone(),
                fields: Field::REQUIRED.into_iter().collect(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 7. Lexicographically smallest invalid scope is reported first.
        let mut multi = BTreeMap::new();
        multi.insert(
            b"scope-b".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_peer,
                fields: Field::REQUIRED.into_iter().collect(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        multi.insert(
            b"scope-a".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: Field::ALL.into_iter().collect(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(multi),
            Err(PolicyError::NoRecipients {
                scope: b"scope-a".to_vec(),
            })
        );
    }

    #[test]
    fn prop_truthful_decision_matches_optional_field_completeness(
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        claim_accepted in any::<bool>(),
    ) {
        let fields = fields_from_mask(include_limit, include_deadline, include_origin);
        let all_present = include_limit && include_deadline && include_origin;
        let decision = if claim_accepted {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_from_tag(1)]),
                fields,
                retention_secs,
                relay: false,
                decision,
            }),
        );
        let res = PrivacyPolicy::new(scopes);
        if claim_accepted == all_present {
            prop_assert!(res.is_ok());
        } else {
            prop_assert_eq!(
                res,
                Err(PolicyError::DecisionMismatch {
                    scope: b"s".to_vec(),
                })
            );
        }
    }

    #[test]
    fn prop_policy_snapshot_accounts_for_all_scopes(
        specs in prop::collection::vec(
            (
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                1u64..=MAX_RETENTION_SECS,
                any::<bool>(),
            ),
            0..12,
        ),
    ) {
        let mut scopes = BTreeMap::new();
        let mut exp_local = 0usize;
        let mut exp_disclose = 0usize;
        let mut exp_accepted = 0usize;
        let mut exp_mitigated = 0usize;
        let mut exp_relay = 0usize;
        let mut exp_max_ret: Option<u64> = None;

        for (idx, &(is_local, lim, dl, orig, ret, want_relay)) in specs.iter().enumerate() {
            let key = format!("scope-{idx:02}").into_bytes();
            if is_local {
                scopes.insert(key, ScopePolicy::LocalOnly);
                exp_local += 1;
            } else {
                let d = valid_disclose(
                    BTreeSet::from([peer_from_tag(1)]),
                    lim,
                    dl,
                    orig,
                    ret,
                    want_relay,
                );
                exp_disclose += 1;
                match d.decision {
                    Decision::Accepted => exp_accepted += 1,
                    Decision::Mitigated => exp_mitigated += 1,
                }
                if d.relay {
                    exp_relay += 1;
                }
                exp_max_ret = Some(exp_max_ret.map_or(ret, |cur| cur.max(ret)));
                scopes.insert(key, ScopePolicy::Disclose(d));
            }
        }

        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "constructed policy must be valid");
            return Ok(());
        };
        let snap = policy.snapshot();
        prop_assert_eq!(policy.len(), specs.len());
        prop_assert_eq!(policy.is_empty(), specs.is_empty());
        prop_assert_eq!(snap.configured_scopes, specs.len());
        prop_assert_eq!(snap.local_only_scopes, exp_local);
        prop_assert_eq!(snap.disclosing_scopes, exp_disclose);
        prop_assert_eq!(snap.accepted_scopes, exp_accepted);
        prop_assert_eq!(snap.mitigated_scopes, exp_mitigated);
        prop_assert_eq!(snap.relay_enabled_scopes, exp_relay);
        prop_assert_eq!(snap.max_retention_secs, exp_max_ret);
    }

    #[test]
    fn prop_release_expired_query_always_fails_even_if_unconfigured_or_local_only(
        expires_at in any::<u64>(),
        extra in any::<u64>(),
        local_only in any::<bool>(),
        candidates in prop::collection::vec(0u8..8u8, 0..8),
    ) {
        let mut scopes = BTreeMap::new();
        if local_only {
            scopes.insert(b"s".to_vec(), ScopePolicy::LocalOnly);
        }
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "policy must be valid");
            return Ok(());
        };
        let query = Query {
            request_id: RequestId([1u8; 32]),
            origin: origin_from_tag(9),
            scope: b"s".to_vec(),
            terms: b"hello".to_vec(),
            limit: Some(5),
            expires_at,
        };
        let cands: Vec<PeerKey> = candidates.into_iter().map(peer_from_tag).collect();
        let now = expires_at.saturating_add(extra);
        prop_assert_eq!(release(&policy, &query, &cands, now), Err(ReleaseError::Expired));
    }

    #[test]
    fn prop_release_unconfigured_and_local_only_withhold_deduped_candidates(
        local_only in any::<bool>(),
        cand_tags in prop::collection::vec(0u8..12u8, 0..16),
        now in 0u64..100_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let mut scopes = BTreeMap::new();
        if local_only {
            scopes.insert(b"s".to_vec(), ScopePolicy::LocalOnly);
        }
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "policy must be valid");
            return Ok(());
        };
        let query = Query {
            request_id: RequestId([2u8; 32]),
            origin: origin_from_tag(3),
            scope: b"s".to_vec(),
            terms: b"terms".to_vec(),
            limit: Some(10),
            expires_at: now + ttl,
        };
        let cands: Vec<PeerKey> = cand_tags.iter().copied().map(peer_from_tag).collect();
        let unique: BTreeSet<PeerKey> = cands.iter().copied().collect();

        let Ok(rel) = release(&policy, &query, &cands, now) else {
            prop_assert!(false, "unexpired query must release");
            return Ok(());
        };
        prop_assert!(rel.sends.is_empty());
        prop_assert!(rel.recipients().is_empty());
        prop_assert_eq!(rel.decision, None);
        prop_assert_eq!(rel.withheld.len(), unique.len());

        let expected_reason = if local_only {
            Withheld::LocalOnly
        } else {
            Withheld::Unconfigured
        };
        for p in &unique {
            prop_assert_eq!(rel.withheld.get(p), Some(&expected_reason));
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, 0);
        prop_assert_eq!(summary.withheld_count, unique.len());
        prop_assert_eq!(summary.withheld_not_authorized, 0);
        if local_only {
            prop_assert_eq!(summary.withheld_local_only, unique.len());
            prop_assert_eq!(summary.withheld_unconfigured, 0);
        } else {
            prop_assert_eq!(summary.withheld_local_only, 0);
            prop_assert_eq!(summary.withheld_unconfigured, unique.len());
        }
    }

    #[test]
    fn prop_release_disclose_partitions_candidates_projects_fields_and_clamps_retention(
        auth_tags in prop::collection::btree_set(0u8..10u8, 1..6),
        cand_tags in prop::collection::vec(0u8..12u8, 0..16),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        want_relay in any::<bool>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        query_limit in prop::option::of(1u32..1000u32),
        now in prop_oneof![0u64..1_000_000u64, Just(u64::MAX - 5)],
        ttl in 1u64..50_000u64,
    ) {
        let recipients: BTreeSet<PeerKey> = auth_tags.iter().copied().map(peer_from_tag).collect();
        let d = valid_disclose(
            recipients.clone(),
            include_limit,
            include_deadline,
            include_origin,
            retention_secs,
            want_relay,
        );
        let expected_decision = d.decision;
        let expected_relay = d.relay;
        let allowed_fields = d.fields.clone();

        let mut scopes = BTreeMap::new();
        scopes.insert(b"shared".to_vec(), ScopePolicy::Disclose(d));
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "valid policy");
            return Ok(());
        };

        let expires_at = now.saturating_add(ttl);
        prop_assume!(now < expires_at);

        let query = Query {
            request_id: RequestId([7u8; 32]),
            origin: origin_from_tag(42),
            scope: b"shared".to_vec(),
            terms: b"query-terms".to_vec(),
            limit: query_limit,
            expires_at,
        };
        let cands: Vec<PeerKey> = cand_tags.iter().copied().map(peer_from_tag).collect();
        let unique_cands: BTreeSet<PeerKey> = cands.iter().copied().collect();

        let Ok(rel) = release(&policy, &query, &cands, now) else {
            prop_assert!(false, "unexpired release must succeed");
            return Ok(());
        };

        prop_assert_eq!(rel.decision, Some(expected_decision));
        let expected_sent: BTreeSet<PeerKey> = unique_cands.intersection(&recipients).copied().collect();
        let expected_withheld: BTreeSet<PeerKey> = unique_cands.difference(&recipients).copied().collect();
        prop_assert_eq!(rel.recipients(), expected_sent.clone());
        prop_assert_eq!(rel.withheld.len(), expected_withheld.len());

        for p in &expected_withheld {
            prop_assert_eq!(rel.withheld.get(p), Some(&Withheld::NotAuthorized));
            prop_assert!(!rel.sends.contains_key(p));
        }

        let expected_retain = now.saturating_add(retention_secs).min(expires_at);
        for p in &expected_sent {
            let Some(disc) = rel.sends.get(p) else {
                prop_assert!(false, "authorized candidate must be in sends");
                return Ok(());
            };
            prop_assert_eq!(disc.request_id, query.request_id);
            prop_assert_eq!(&disc.scope, &query.scope);
            prop_assert_eq!(&disc.terms, &query.terms);
            prop_assert_eq!(disc.relay, expected_relay);
            prop_assert_eq!(disc.retain_until, expected_retain);
            prop_assert!(disc.retain_until <= expires_at);
            prop_assert_eq!(disc.limit, if include_limit { query_limit } else { None });
            prop_assert_eq!(disc.deadline, if include_deadline { Some(expires_at) } else { None });
            prop_assert_eq!(disc.origin, if include_origin { Some(query.origin) } else { None });
            prop_assert!(disc.fields().is_subset(&allowed_fields));
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, expected_sent.len());
        prop_assert_eq!(summary.withheld_count, expected_withheld.len());
        prop_assert_eq!(summary.withheld_not_authorized, expected_withheld.len());
        prop_assert_eq!(summary.decision, Some(expected_decision));
    }

    #[test]
    fn prop_gate_send_enforces_release_expiry_and_exact_disclosure(
        peer_tag in 1u8..10u8,
        other_tag in 11u8..20u8,
        now in 10u64..100_000u64,
        ttl in 5u64..5_000u64,
    ) {
        let peer = peer_from_tag(peer_tag);
        let other = peer_from_tag(other_tag);
        let d = valid_disclose(BTreeSet::from([peer]), true, true, true, 120, false);
        let mut scopes = BTreeMap::new();
        scopes.insert(b"s".to_vec(), ScopePolicy::Disclose(d));
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "valid policy");
            return Ok(());
        };
        let query = Query {
            request_id: RequestId([5u8; 32]),
            origin: origin_from_tag(9),
            scope: b"s".to_vec(),
            terms: b"abc".to_vec(),
            limit: Some(25),
            expires_at: now + ttl,
        };
        let Ok(rel) = release(&policy, &query, &[peer, other], now) else {
            prop_assert!(false, "release must succeed");
            return Ok(());
        };
        let Some(disc) = rel.sends.get(&peer) else {
            prop_assert!(false, "peer must have disclosure");
            return Ok(());
        };

        let mut gate = Gate::new();
        // Before admit: NotReleased.
        prop_assert_eq!(gate.send(peer, disc, now), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        // Unreleased peer: NotReleased.
        prop_assert_eq!(gate.send(other, disc, now), Err(GateError::NotReleased));

        // Mutated disclosure at unexpired time: Mismatch (nothing recorded).
        let mut mutated = disc.clone();
        mutated.terms.push(b'!');
        prop_assert_eq!(gate.send(peer, &mutated, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Expired beats Mismatch at now >= expires_at.
        prop_assert_eq!(
            gate.send(peer, &mutated, query.expires_at),
            Err(GateError::Expired)
        );
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry succeeds and logs Sent.
        prop_assert_eq!(gate.send(peer, disc, now + 1), Ok(()));
        prop_assert_eq!(
            gate.sent(),
            &[Sent {
                peer,
                request_id: query.request_id,
                fields: disc.fields(),
            }]
        );
    }

    #[test]
    fn prop_gate_prune_and_snapshot_preserve_sent_log(
        t0 in 10u64..100_000u64,
        ttl1 in 10u64..500u64,
        extra_ttl in 10u64..500u64,
    ) {
        let peer_a = peer_from_tag(1);
        let peer_b = peer_from_tag(2);
        let d = valid_disclose(BTreeSet::from([peer_a, peer_b]), true, false, false, 60, false);
        let mut scopes = BTreeMap::new();
        scopes.insert(b"s".to_vec(), ScopePolicy::Disclose(d));
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "valid policy");
            return Ok(());
        };

        let e1 = t0 + ttl1;
        let e2 = e1 + extra_ttl;
        let q1 = Query {
            request_id: RequestId([1u8; 32]),
            origin: origin_from_tag(1),
            scope: b"s".to_vec(),
            terms: b"q1".to_vec(),
            limit: Some(1),
            expires_at: e1,
        };
        let q2 = Query {
            request_id: RequestId([2u8; 32]),
            origin: origin_from_tag(1),
            scope: b"s".to_vec(),
            terms: b"q2".to_vec(),
            limit: Some(2),
            expires_at: e2,
        };
        let Ok(rel1) = release(&policy, &q1, &[peer_a], t0) else {
            prop_assert!(false, "rel1");
            return Ok(());
        };
        let Ok(rel2) = release(&policy, &q2, &[peer_b], t0) else {
            prop_assert!(false, "rel2");
            return Ok(());
        };

        let mut gate = Gate::new();
        gate.admit(&rel1);
        gate.admit(&rel2);
        if let Some(d1) = rel1.sends.get(&peer_a) {
            prop_assert_eq!(gate.send(peer_a, d1, t0), Ok(()));
        }

        let snap_mid = gate.snapshot_at(e1);
        prop_assert_eq!(snap_mid.held_releases, 2);
        prop_assert_eq!(snap_mid.active_releases_at, 1);
        prop_assert_eq!(snap_mid.expired_releases_at, 1);
        prop_assert_eq!(snap_mid.total_sent, 1);
        prop_assert_eq!(snap_mid.distinct_recipients_sent, 1);

        gate.prune(e1);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.sent().len(), 1);

        gate.prune(e2);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }

    #[test]
    fn prop_gate_admit_replaces_earlier_release_for_same_request_and_peer(
        now in 10u64..100_000u64,
        ttl in 10u64..1_000u64,
    ) {
        let peer = peer_from_tag(1);
        let d = valid_disclose(BTreeSet::from([peer]), true, false, false, 60, false);
        let mut scopes = BTreeMap::new();
        scopes.insert(b"s".to_vec(), ScopePolicy::Disclose(d));
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            prop_assert!(false, "valid policy");
            return Ok(());
        };

        let q1 = Query {
            request_id: RequestId([9u8; 32]),
            origin: origin_from_tag(1),
            scope: b"s".to_vec(),
            terms: b"old".to_vec(),
            limit: Some(1),
            expires_at: now + ttl,
        };
        let q2 = Query {
            request_id: RequestId([9u8; 32]),
            origin: origin_from_tag(1),
            scope: b"s".to_vec(),
            terms: b"new".to_vec(),
            limit: Some(2),
            expires_at: now + ttl + 10,
        };
        let Ok(rel1) = release(&policy, &q1, &[peer], now) else {
            prop_assert!(false, "rel1");
            return Ok(());
        };
        let Ok(rel2) = release(&policy, &q2, &[peer], now) else {
            prop_assert!(false, "rel2");
            return Ok(());
        };
        let (Some(d1), Some(d2)) = (rel1.sends.get(&peer), rel2.sends.get(&peer)) else {
            prop_assert!(false, "disclosures present");
            return Ok(());
        };

        let mut gate = Gate::new();
        gate.admit(&rel1);
        gate.admit(&rel2);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(peer, d1, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.send(peer, d2, now), Ok(()));
    }
}
