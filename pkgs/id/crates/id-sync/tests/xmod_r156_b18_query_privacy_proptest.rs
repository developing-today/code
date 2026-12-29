//! Property-based audit suite for `id-sync` slice B18 (`b18_query_privacy`).
//!
//! Covers `PrivacyPolicy::new` validation precedence and `PrivacyPolicySnapshot`
//! invariants, `release` candidate partitioning, field redaction, retention
//! capping, and expiry guards, plus `Gate` exact-match enforcement, expiry,
//! pruning, and `GateSnapshot` accounting (Refs #10264).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_key(n: u8) -> PeerKey {
    let mut k = [0_u8; 32];
    k[0] = n;
    k[31] = 0xB8;
    k
}

fn origin_key(n: u8) -> OriginKey {
    let mut k = [0_u8; 32];
    k[0] = n;
    k[31] = 0x01;
    k
}

fn req_id(n: u8) -> RequestId {
    let mut k = [0_u8; 32];
    k[0] = n;
    k[31] = 0x99;
    RequestId(k)
}

fn fields_from_mask(mask: u8) -> BTreeSet<Field> {
    let mut set = BTreeSet::new();
    for (idx, field) in Field::ALL.iter().enumerate() {
        if (mask & (1_u8 << idx)) != 0 {
            set.insert(*field);
        }
    }
    set
}

fn valid_disclose_from_opts(
    recipients: BTreeSet<PeerKey>,
    include_limit: bool,
    include_deadline: bool,
    include_origin: bool,
    retention_secs: u64,
    relay: bool,
) -> Disclose {
    let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
    if include_limit {
        fields.insert(Field::Limit);
    }
    if include_deadline {
        fields.insert(Field::Deadline);
    }
    let effective_origin = include_origin || relay;
    if effective_origin {
        fields.insert(Field::Origin);
    }
    let all_present = fields.len() == Field::ALL.len();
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
}

proptest! {
    #[test]
    fn prop_policy_validation_precedence_and_snapshot_accounting(
        has_recipient in any::<bool>(),
        field_mask in 0_u8..32,
        retention_kind in 0_u8..3,
        relay in any::<bool>(),
        accept_label in any::<bool>(),
    ) {
        let scope = b"audit-scope".to_vec();
        let recipients = if has_recipient {
            BTreeSet::from([peer_key(1)])
        } else {
            BTreeSet::new()
        };
        let fields = fields_from_mask(field_mask);
        let retention_secs = match retention_kind {
            0 => 0,
            1 => 300,
            _ => MAX_RETENTION_SECS + 1,
        };
        let decision = if accept_label {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let mut map = BTreeMap::new();
        map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: fields.clone(),
                retention_secs,
                relay,
                decision,
            }),
        );

        let res = PrivacyPolicy::new(map);
        let expected_err = if !has_recipient {
            Some(PolicyError::NoRecipients { scope: scope.clone() })
        } else if !fields.contains(&Field::Terms) {
            Some(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            })
        } else if !fields.contains(&Field::Scope) {
            Some(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Scope,
            })
        } else if retention_secs == 0 {
            Some(PolicyError::ZeroRetention { scope: scope.clone() })
        } else if retention_secs > MAX_RETENTION_SECS {
            Some(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        } else if relay && !fields.contains(&Field::Origin) {
            Some(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        } else {
            let withholds = Field::ALL.iter().any(|f| !fields.contains(f));
            let truthful = match decision {
                Decision::Accepted => !withholds,
                Decision::Mitigated => withholds,
            };
            if !truthful {
                Some(PolicyError::DecisionMismatch { scope: scope.clone() })
            } else {
                None
            }
        };

        match expected_err {
            Some(err) => prop_assert_eq!(res, Err(err)),
            None => {
                prop_assert!(res.is_ok());
                if let Ok(policy) = res {
                    let snap = policy.snapshot();
                    prop_assert_eq!(policy.len(), 1);
                    prop_assert!(!policy.is_empty());
                    prop_assert_eq!(snap.configured_scopes, 1);
                    prop_assert_eq!(snap.local_only_scopes + snap.disclosing_scopes, 1);
                    prop_assert_eq!(snap.accepted_scopes + snap.mitigated_scopes, snap.disclosing_scopes);
                    prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));
                    prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
                }
            }
        }
    }

    #[test]
    fn prop_release_partitions_candidates_and_caps_retention(
        allowed_raw in prop::collection::btree_set(1_u8..10, 1..6),
        cand_raw in prop::collection::vec(1_u8..12, 0..10),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        relay in any::<bool>(),
        retention_secs in 1_u64..10_000,
        limit in prop::option::of(1_u32..500),
        now in 100_u64..1_000,
        ttl in 0_u64..2_000,
        scope_mode in 0_u8..3,
    ) {
        let allowed: BTreeSet<PeerKey> = allowed_raw.into_iter().map(peer_key).collect();
        let candidates: Vec<PeerKey> = cand_raw.into_iter().map(peer_key).collect();
        let unique_cands: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        let disclose = valid_disclose_from_opts(
            allowed.clone(),
            include_limit,
            include_deadline,
            include_origin,
            retention_secs,
            relay,
        );
        let expected_fields = disclose.fields.clone();
        let expected_decision = disclose.decision;

        let mut scopes = BTreeMap::new();
        scopes.insert(b"shared".to_vec(), ScopePolicy::Disclose(disclose));
        scopes.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());

        if let Ok(policy) = policy_res {
            let query_scope = match scope_mode {
                0 => b"shared".to_vec(),
                1 => b"local".to_vec(),
                _ => b"unconfigured".to_vec(),
            };
            let query = Query {
                request_id: req_id(7),
                origin: origin_key(3),
                scope: query_scope,
                terms: b"search-terms".to_vec(),
                limit,
                expires_at: now.saturating_add(ttl),
            };

            let res = release(&policy, &query, &candidates, now);
            if ttl == 0 {
                prop_assert_eq!(res, Err(ReleaseError::Expired));
            } else {
                prop_assert!(res.is_ok());
                if let Ok(rel) = res {
                    let sent_keys = rel.recipients();
                    let withheld_keys: BTreeSet<PeerKey> = rel.withheld.keys().copied().collect();
                    prop_assert!(sent_keys.is_disjoint(&withheld_keys));
                    prop_assert_eq!(sent_keys.len() + withheld_keys.len(), unique_cands.len());

                    let summary = rel.summary();
                    prop_assert_eq!(summary.released_count, rel.sends.len());
                    prop_assert_eq!(summary.withheld_count, rel.withheld.len());
                    prop_assert_eq!(
                        summary.withheld_local_only
                            + summary.withheld_unconfigured
                            + summary.withheld_not_authorized,
                        summary.withheld_count
                    );

                    match scope_mode {
                        0 => {
                            prop_assert_eq!(rel.decision, Some(expected_decision));
                            for (peer, disc) in &rel.sends {
                                prop_assert!(allowed.contains(peer));
                                prop_assert_eq!(
                                    disc.retain_until,
                                    now.saturating_add(retention_secs).min(query.expires_at)
                                );
                                prop_assert!(disc.retain_until <= query.expires_at);
                                prop_assert_eq!(disc.relay, relay);
                                prop_assert_eq!(
                                    disc.deadline,
                                    include_deadline.then_some(query.expires_at)
                                );
                                prop_assert_eq!(
                                    disc.origin,
                                    (include_origin || relay).then_some(query.origin)
                                );
                                prop_assert_eq!(
                                    disc.limit,
                                    if include_limit { query.limit } else { None }
                                );
                                prop_assert!(disc.fields().is_subset(&expected_fields));
                            }
                            for reason in rel.withheld.values() {
                                prop_assert_eq!(*reason, Withheld::NotAuthorized);
                            }
                        }
                        1 => {
                            prop_assert!(rel.sends.is_empty());
                            prop_assert_eq!(summary.withheld_local_only, unique_cands.len());
                        }
                        _ => {
                            prop_assert!(rel.sends.is_empty());
                            prop_assert_eq!(summary.withheld_unconfigured, unique_cands.len());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_gate_enforces_exact_match_expiry_and_pruning(
        peer_a_id in 1_u8..5,
        peer_b_id in 6_u8..10,
        now in 100_u64..500,
        ttl in 10_u64..200,
        retention_secs in 1_u64..500,
    ) {
        let p_a = peer_key(peer_a_id);
        let p_b = peer_key(peer_b_id);
        let disclose = valid_disclose_from_opts(
            BTreeSet::from([p_a]),
            true,
            true,
            true,
            retention_secs,
            false,
        );
        let mut scopes = BTreeMap::new();
        scopes.insert(b"shared".to_vec(), ScopePolicy::Disclose(disclose));
        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());

        if let Ok(policy) = policy_res {
            let expires_at = now + ttl;
            let query = Query {
                request_id: req_id(42),
                origin: origin_key(5),
                scope: b"shared".to_vec(),
                terms: b"hello".to_vec(),
                limit: Some(25),
                expires_at,
            };
            let rel_res = release(&policy, &query, &[p_a, p_b], now);
            prop_assert!(rel_res.is_ok());

            if let Ok(rel) = rel_res {
                let mut gate = Gate::new();
                gate.admit(&rel);
                prop_assert_eq!(gate.held(), 1);

                if let Some(disc) = rel.sends.get(&p_a) {
                    // Unreleased peer is refused without recording.
                    prop_assert_eq!(gate.send(p_b, disc, now), Err(GateError::NotReleased));
                    prop_assert!(gate.sent().is_empty());

                    // Tampered disclosure is refused without recording.
                    let mut tampered = disc.clone();
                    tampered.terms.push(b'!');
                    prop_assert_eq!(gate.send(p_a, &tampered, now), Err(GateError::Mismatch));
                    prop_assert!(gate.sent().is_empty());

                    // Expired send is refused without recording.
                    prop_assert_eq!(gate.send(p_a, disc, expires_at), Err(GateError::Expired));
                    prop_assert!(gate.sent().is_empty());

                    // Exact disclosure before expiry succeeds and is recorded.
                    prop_assert_eq!(gate.send(p_a, disc, now), Ok(()));
                    prop_assert_eq!(gate.sent().len(), 1);
                    prop_assert_eq!(gate.sent()[0].peer, p_a);
                    prop_assert_eq!(gate.sent()[0].request_id, query.request_id);
                    prop_assert_eq!(&gate.sent()[0].fields, &disc.fields());

                    let snap_active = gate.snapshot_at(now);
                    prop_assert_eq!(snap_active.held_releases, 1);
                    prop_assert_eq!(snap_active.active_releases_at, 1);
                    prop_assert_eq!(snap_active.expired_releases_at, 0);
                    prop_assert_eq!(snap_active.total_sent, 1);
                    prop_assert_eq!(snap_active.distinct_recipients_sent, 1);

                    let snap_exp = gate.snapshot_at(expires_at);
                    prop_assert_eq!(snap_exp.active_releases_at, 0);
                    prop_assert_eq!(snap_exp.expired_releases_at, 1);

                    // Pruning drops expired releases but retains the send log.
                    gate.prune(expires_at);
                    prop_assert_eq!(gate.held(), 0);
                    prop_assert_eq!(gate.sent().len(), 1);
                }
            }
        }
    }
}
