//! Property-based invariant tests for `id_sync::federation::slices::b18_query_privacy`.
//!
//! Refs #10264, #9144, #9110.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Disclosure, Field, Gate, GateError, GateSnapshot, MAX_RETENTION_SECS,
    PolicyError, PrivacyPolicy, PrivacyPolicySnapshot, Query, ReleaseError, ReleaseSummary,
    ScopePolicy, Sent, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_from_tag(tag: u8) -> PeerKey {
    [tag; 32]
}

fn origin_from_tag(tag: u8) -> OriginKey {
    [tag.wrapping_add(100); 32]
}

fn request_id_from_tag(tag: u8) -> RequestId {
    RequestId([tag.wrapping_add(200); 32])
}

fn fields_from_mask(mask: u8) -> BTreeSet<Field> {
    let mut set = BTreeSet::new();
    for (idx, field) in Field::ALL.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            set.insert(*field);
        }
    }
    set
}

fn valid_disclose_strategy() -> impl Strategy<Value = Disclose> {
    (
        prop::collection::btree_set(1u8..=8u8, 1..=5),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        1u64..=MAX_RETENTION_SECS,
        any::<bool>(),
    )
        .prop_map(
            |(peer_tags, inc_limit, inc_deadline, inc_origin, retention_secs, want_relay)| {
                let recipients: BTreeSet<PeerKey> =
                    peer_tags.into_iter().map(peer_from_tag).collect();
                let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
                if inc_limit {
                    fields.insert(Field::Limit);
                }
                if inc_deadline {
                    fields.insert(Field::Deadline);
                }
                let origin_included = inc_origin || want_relay;
                if origin_included {
                    fields.insert(Field::Origin);
                }
                let decision = if fields.len() == Field::ALL.len() {
                    Decision::Accepted
                } else {
                    Decision::Mitigated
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

fn query_strategy(scope: Vec<u8>) -> impl Strategy<Value = Query> {
    (
        1u8..=16u8,
        1u8..=16u8,
        prop::collection::vec(any::<u8>(), 0..=24),
        prop::option::of(0u32..=10_000u32),
        1u64..=1_000_000u64,
    )
        .prop_map(move |(req_tag, orig_tag, terms, limit, expires_at)| Query {
            request_id: request_id_from_tag(req_tag),
            origin: origin_from_tag(orig_tag),
            scope: scope.clone(),
            terms,
            limit,
            expires_at,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_policy_validation_precedence_and_truthful_decision(
        scope in prop::collection::vec(any::<u8>(), 0..=16),
        recipient_tags in prop::collection::btree_set(1u8..=6u8, 0..=4),
        field_mask in 0u8..32u8,
        retention_case in 0u8..4u8,
        relay in any::<bool>(),
        decision_accepted in any::<bool>(),
    ) {
        let recipients: BTreeSet<PeerKey> =
            recipient_tags.into_iter().map(peer_from_tag).collect();
        let fields = fields_from_mask(field_mask);
        let retention_secs = match retention_case {
            0 => 0,
            1 => 1,
            2 => MAX_RETENTION_SECS,
            _ => MAX_RETENTION_SECS.saturating_add(1),
        };
        let decision = if decision_accepted {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let disclose = Disclose {
            recipients: recipients.clone(),
            fields: fields.clone(),
            retention_secs,
            relay,
            decision,
        };

        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        let res = PrivacyPolicy::new(scopes);

        if recipients.is_empty() {
            prop_assert_eq!(res, Err(PolicyError::NoRecipients { scope }));
        } else if !fields.contains(&Field::Terms) {
            prop_assert_eq!(
                res,
                Err(PolicyError::MissingRequired {
                    scope,
                    field: Field::Terms,
                })
            );
        } else if !fields.contains(&Field::Scope) {
            prop_assert_eq!(
                res,
                Err(PolicyError::MissingRequired {
                    scope,
                    field: Field::Scope,
                })
            );
        } else if retention_secs == 0 {
            prop_assert_eq!(res, Err(PolicyError::ZeroRetention { scope }));
        } else if retention_secs > MAX_RETENTION_SECS {
            prop_assert_eq!(res, Err(PolicyError::RetentionAboveCeiling { scope }));
        } else if relay && !fields.contains(&Field::Origin) {
            prop_assert_eq!(res, Err(PolicyError::RelayNeedsOrigin { scope }));
        } else {
            let withholds = Field::ALL.iter().any(|f| !fields.contains(f));
            let truthful = match decision {
                Decision::Accepted => !withholds,
                Decision::Mitigated => withholds,
            };
            if !truthful {
                prop_assert_eq!(res, Err(PolicyError::DecisionMismatch { scope }));
            } else {
                prop_assert!(res.is_ok());
            }
        }
    }

    #[test]
    fn prop_policy_snapshot_counts_and_max_retention(
        local_scopes in prop::collection::btree_set(prop::collection::vec(1u8..=4u8, 1..=4), 0..=4),
        disclose_entries in prop::collection::vec(
            (prop::collection::vec(5u8..=8u8, 1..=4), valid_disclose_strategy()),
            0..=5
        ),
    ) {
        let mut scopes = BTreeMap::new();
        for s in &local_scopes {
            scopes.insert(s.clone(), ScopePolicy::LocalOnly);
        }
        let mut dedup_disclose = BTreeMap::new();
        for (s, d) in disclose_entries {
            dedup_disclose.insert(s.clone(), d.clone());
            scopes.insert(s, ScopePolicy::Disclose(d));
        }

        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            let snap = policy.snapshot();
            let expected_local = local_scopes.len();
            let expected_disclosing = dedup_disclose.len();
            let expected_accepted = dedup_disclose
                .values()
                .filter(|d| d.decision == Decision::Accepted)
                .count();
            let expected_mitigated = dedup_disclose
                .values()
                .filter(|d| d.decision == Decision::Mitigated)
                .count();
            let expected_relay = dedup_disclose.values().filter(|d| d.relay).count();
            let expected_max = dedup_disclose.values().map(|d| d.retention_secs).max();

            prop_assert_eq!(policy.len(), expected_local + expected_disclosing);
            prop_assert_eq!(policy.is_empty(), policy.len() == 0);
            prop_assert_eq!(
                snap,
                PrivacyPolicySnapshot {
                    configured_scopes: expected_local + expected_disclosing,
                    local_only_scopes: expected_local,
                    disclosing_scopes: expected_disclosing,
                    accepted_scopes: expected_accepted,
                    mitigated_scopes: expected_mitigated,
                    relay_enabled_scopes: expected_relay,
                    max_retention_secs: expected_max,
                }
            );
            prop_assert_eq!(
                snap.local_only_scopes + snap.disclosing_scopes,
                snap.configured_scopes
            );
            prop_assert_eq!(
                snap.accepted_scopes + snap.mitigated_scopes,
                snap.disclosing_scopes
            );
        }
    }

    #[test]
    fn prop_release_partitions_candidates_dedups_and_clamps_retention(
        disclose in valid_disclose_strategy(),
        query in query_strategy(b"shared".to_vec()),
        candidate_tags in prop::collection::vec(1u8..=12u8, 0..=12),
        now_offset in 0u64..=10_000u64,
    ) {
        let mut scopes = BTreeMap::new();
        scopes.insert(b"shared".to_vec(), ScopePolicy::Disclose(disclose.clone()));
        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            let candidates: Vec<PeerKey> = candidate_tags.iter().copied().map(peer_from_tag).collect();
            let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();

            // At or after expiry -> Expired
            let expired_now = query.expires_at.saturating_add(now_offset);
            prop_assert_eq!(
                release(&policy, &query, &candidates, expired_now),
                Err(ReleaseError::Expired)
            );

            // Strictly before expiry -> succeeds
            let active_now = query.expires_at.saturating_sub(1).saturating_sub(now_offset);
            let rel_res = release(&policy, &query, &candidates, active_now);
            prop_assert!(rel_res.is_ok());
            if let Ok(rel) = rel_res {
                prop_assert_eq!(rel.request_id, query.request_id);
                prop_assert_eq!(rel.expires_at, query.expires_at);
                prop_assert_eq!(rel.decision, Some(disclose.decision));

                let sent_keys = rel.recipients();
                let withheld_keys: BTreeSet<PeerKey> = rel.withheld.keys().copied().collect();

                // Disjoint partition of deduplicated candidates
                prop_assert!(sent_keys.is_disjoint(&withheld_keys));
                prop_assert_eq!(sent_keys.len() + withheld_keys.len(), unique_candidates.len());

                let expected_retain = active_now
                    .saturating_add(disclose.retention_secs)
                    .min(query.expires_at);

                for peer in &unique_candidates {
                    if disclose.recipients.contains(peer) {
                        prop_assert!(rel.sends.contains_key(peer));
                        if let Some(disc) = rel.sends.get(peer) {
                            prop_assert_eq!(disc.request_id, query.request_id);
                            prop_assert_eq!(&disc.scope, &query.scope);
                            prop_assert_eq!(&disc.terms, &query.terms);
                            prop_assert_eq!(disc.relay, disclose.relay);
                            prop_assert_eq!(disc.retain_until, expected_retain);
                            prop_assert!(disc.retain_until <= query.expires_at);
                            prop_assert!(disc.fields().is_subset(&disclose.fields));
                            prop_assert_eq!(
                                disc.limit,
                                if disclose.fields.contains(&Field::Limit) {
                                    query.limit
                                } else {
                                    None
                                }
                            );
                            prop_assert_eq!(
                                disc.deadline,
                                if disclose.fields.contains(&Field::Deadline) {
                                    Some(query.expires_at)
                                } else {
                                    None
                                }
                            );
                            prop_assert_eq!(
                                disc.origin,
                                if disclose.fields.contains(&Field::Origin) {
                                    Some(query.origin)
                                } else {
                                    None
                                }
                            );
                        }
                    } else {
                        prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
                    }
                }

                let summary = rel.summary();
                prop_assert_eq!(
                    summary,
                    ReleaseSummary {
                        released_count: sent_keys.len(),
                        withheld_count: withheld_keys.len(),
                        withheld_local_only: 0,
                        withheld_unconfigured: 0,
                        withheld_not_authorized: withheld_keys.len(),
                        decision: Some(disclose.decision),
                    }
                );
            }
        }
    }

    #[test]
    fn prop_release_local_only_and_unconfigured_withhold_all_candidates(
        is_local_only in any::<bool>(),
        query in query_strategy(b"private".to_vec()),
        candidate_tags in prop::collection::vec(1u8..=10u8, 0..=10),
    ) {
        let mut scopes = BTreeMap::new();
        if is_local_only {
            scopes.insert(b"private".to_vec(), ScopePolicy::LocalOnly);
        }
        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            let candidates: Vec<PeerKey> = candidate_tags.iter().copied().map(peer_from_tag).collect();
            let unique_count = candidates.iter().copied().collect::<BTreeSet<_>>().len();
            let now = query.expires_at.saturating_sub(1);

            let rel_res = release(&policy, &query, &candidates, now);
            prop_assert!(rel_res.is_ok());
            if let Ok(rel) = rel_res {
                prop_assert!(rel.sends.is_empty());
                prop_assert!(rel.recipients().is_empty());
                prop_assert_eq!(rel.decision, None);
                prop_assert_eq!(rel.withheld.len(), unique_count);

                let expected_reason = if is_local_only {
                    Withheld::LocalOnly
                } else {
                    Withheld::Unconfigured
                };
                for reason in rel.withheld.values() {
                    prop_assert_eq!(*reason, expected_reason);
                }

                let summary = rel.summary();
                prop_assert_eq!(summary.released_count, 0);
                prop_assert_eq!(summary.withheld_count, unique_count);
                prop_assert_eq!(summary.withheld_not_authorized, 0);
                prop_assert_eq!(
                    summary.withheld_local_only,
                    if is_local_only { unique_count } else { 0 }
                );
                prop_assert_eq!(
                    summary.withheld_unconfigured,
                    if is_local_only { 0 } else { unique_count }
                );
            }
        }
    }

    #[test]
    fn prop_gate_enforces_exact_match_expiry_and_records_only_accepted_sends(
        disclose in valid_disclose_strategy(),
        query in query_strategy(b"gated".to_vec()),
        tamper_kind in 0u8..5u8,
    ) {
        let mut scopes = BTreeMap::new();
        scopes.insert(b"gated".to_vec(), ScopePolicy::Disclose(disclose.clone()));
        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            let auth_peers: Vec<PeerKey> = disclose.recipients.iter().copied().collect();
            let unauth_peer = peer_from_tag(99);
            let mut candidates = auth_peers.clone();
            candidates.push(unauth_peer);

            let now = query.expires_at.saturating_sub(1);
            let rel_res = release(&policy, &query, &candidates, now);
            prop_assert!(rel_res.is_ok());
            if let Ok(rel) = rel_res {
                let mut gate = Gate::new();
                gate.admit(&rel);
                prop_assert_eq!(gate.held(), auth_peers.len());

                if let Some((&peer, disc)) = rel.sends.iter().next() {
                    // Unreleased peer -> NotReleased, no log entry
                    prop_assert_eq!(
                        gate.send(unauth_peer, disc, now),
                        Err(GateError::NotReleased)
                    );
                    prop_assert!(gate.sent().is_empty());

                    // Expired -> Expired (even before mismatch check), no log entry
                    prop_assert_eq!(
                        gate.send(peer, disc, query.expires_at),
                        Err(GateError::Expired)
                    );
                    prop_assert!(gate.sent().is_empty());

                    // Tampered disclosure -> Mismatch, no log entry
                    let mut tampered: Disclosure = disc.clone();
                    match tamper_kind {
                        0 => tampered.terms.push(0xFF),
                        1 => tampered.scope.push(0xEE),
                        2 => tampered.retain_until = tampered.retain_until.wrapping_add(1),
                        3 => tampered.relay = !tampered.relay,
                        _ => tampered.deadline = Some(tampered.deadline.unwrap_or(0).wrapping_add(7)),
                    }
                    prop_assert_eq!(gate.send(peer, &tampered, now), Err(GateError::Mismatch));
                    prop_assert!(gate.sent().is_empty());

                    // Exact disclosure before expiry -> Ok and logged
                    prop_assert_eq!(gate.send(peer, disc, now), Ok(()));
                    prop_assert_eq!(
                        gate.sent(),
                        &[Sent {
                            peer,
                            request_id: disc.request_id,
                            fields: disc.fields(),
                        }]
                    );
                }
            }
        }
    }

    #[test]
    fn prop_gate_prune_and_snapshot_preserve_sent_log_and_partition_expiry(
        expiries in prop::collection::vec(10u64..=1000u64, 1..=8),
        cutoff in 0u64..=1100u64,
    ) {
        let peer = peer_from_tag(1);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: BTreeSet::from([Field::Terms, Field::Scope, Field::Limit]),
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            let mut gate = Gate::new();
            let mut expected_expiries = BTreeMap::new();
            let mut total_sent = 0usize;

            for (idx, exp) in expiries.iter().copied().enumerate() {
                let tag = u8::try_from(idx).unwrap_or(0);
                let query = Query {
                    request_id: request_id_from_tag(tag),
                    origin: origin_from_tag(tag),
                    scope: b"s".to_vec(),
                    terms: vec![tag],
                    limit: Some(5),
                    expires_at: exp,
                };
                if let Ok(rel) = release(&policy, &query, &[peer], 0) {
                    gate.admit(&rel);
                    expected_expiries.insert(query.request_id, exp);
                    if let Some(disc) = rel.sends.get(&peer) {
                        if gate.send(peer, disc, 0).is_ok() {
                            total_sent += 1;
                        }
                    }
                }
            }

            let snap_before = gate.snapshot_at(cutoff);
            let expected_active = expected_expiries.values().filter(|&&e| cutoff < e).count();
            let expected_expired = expected_expiries.values().filter(|&&e| cutoff >= e).count();

            prop_assert_eq!(
                snap_before,
                GateSnapshot {
                    held_releases: expected_expiries.len(),
                    active_releases_at: expected_active,
                    expired_releases_at: expected_expired,
                    total_sent,
                    distinct_recipients_sent: usize::from(total_sent > 0),
                }
            );
            prop_assert_eq!(
                snap_before.active_releases_at + snap_before.expired_releases_at,
                snap_before.held_releases
            );

            gate.prune(cutoff);
            prop_assert_eq!(gate.held(), expected_active);
            prop_assert_eq!(gate.sent().len(), total_sent);
            let snap_after = gate.snapshot_at(cutoff);
            prop_assert_eq!(snap_after.expired_releases_at, 0);
            prop_assert_eq!(snap_after.active_releases_at, expected_active);
            prop_assert_eq!(snap_after.total_sent, total_sent);
        }
    }

    #[test]
    fn prop_disclosure_fields_always_contains_required_and_reflects_options(
        limit in prop::option::of(any::<u32>()),
        deadline in prop::option::of(any::<u64>()),
        origin_tag in prop::option::of(any::<u8>()),
        retain_until in any::<u64>(),
        relay in any::<bool>(),
    ) {
        let disc = Disclosure {
            request_id: request_id_from_tag(1),
            scope: b"sc".to_vec(),
            terms: b"tm".to_vec(),
            limit,
            deadline,
            origin: origin_tag.map(origin_from_tag),
            retain_until,
            relay,
        };
        let fields = disc.fields();
        for req in Field::REQUIRED {
            prop_assert!(fields.contains(&req));
        }
        prop_assert_eq!(fields.contains(&Field::Limit), limit.is_some());
        prop_assert_eq!(fields.contains(&Field::Deadline), deadline.is_some());
        prop_assert_eq!(fields.contains(&Field::Origin), origin_tag.is_some());
        let expected_len = 2
            + usize::from(limit.is_some())
            + usize::from(deadline.is_some())
            + usize::from(origin_tag.is_some());
        prop_assert_eq!(fields.len(), expected_len);
    }
}
