//! Property-based tests for `federation::slices::b18_query_privacy` (B18, #10264).
//!
//! Covers privacy-policy validation and snapshot accounting, release
//! partitioning and saturating retention clamping, and transport-gate
//! admission, tamper rejection, expiry, and pruning invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, RequestId};
use proptest::prelude::*;

fn peer_key(byte: u8) -> PeerKey {
    [byte; 32]
}

fn fields_from_mask(mask: u8, include_required: bool) -> BTreeSet<Field> {
    let mut fields = BTreeSet::new();
    if include_required {
        fields.insert(Field::Terms);
        fields.insert(Field::Scope);
    } else if mask & 1 != 0 {
        fields.insert(Field::Terms);
    } else if mask & 2 != 0 {
        fields.insert(Field::Scope);
    }
    if mask & 4 != 0 {
        fields.insert(Field::Limit);
    }
    if mask & 8 != 0 {
        fields.insert(Field::Deadline);
    }
    if mask & 16 != 0 {
        fields.insert(Field::Origin);
    }
    fields
}

fn valid_disclose(
    recipients: BTreeSet<PeerKey>,
    opt_mask: u8,
    retention_secs: u64,
    relay_req: bool,
) -> Disclose {
    let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
    if opt_mask & 1 != 0 {
        fields.insert(Field::Limit);
    }
    if opt_mask & 2 != 0 {
        fields.insert(Field::Deadline);
    }
    if opt_mask & 4 != 0 || relay_req {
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
        relay: relay_req,
        decision,
    }
}

proptest! {
    #[test]
    fn policy_validation_and_snapshot_invariants(
        peer_bytes in prop::collection::vec(1u8..=16, 0..=4),
        field_mask in any::<u8>(),
        include_required in any::<bool>(),
        retention_choice in 0u8..=3,
        retention_val in 1u64..=MAX_RETENTION_SECS,
        relay in any::<bool>(),
        accept_decision in any::<bool>(),
        extra_local_count in 0usize..=3,
    ) {
        let recipients: BTreeSet<PeerKey> = peer_bytes.into_iter().map(peer_key).collect();
        let fields = fields_from_mask(field_mask, include_required);
        let retention_secs = match retention_choice {
            0 => 0,
            1 => MAX_RETENTION_SECS.saturating_add(1),
            _ => retention_val,
        };
        let decision = if accept_decision {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let scope = b"s1-scope".to_vec();
        let disclose = Disclose {
            recipients: recipients.clone(),
            fields: fields.clone(),
            retention_secs,
            relay,
            decision,
        };

        let mut scopes = BTreeMap::new();
        for idx in 0..extra_local_count {
            scopes.insert(format!("local-{idx}").into_bytes(), ScopePolicy::LocalOnly);
        }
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
                let policy = match res {
                    Ok(p) => p,
                    Err(e) => {
                        prop_assert!(false, "expected valid policy, got {:?}", e);
                        return Ok(());
                    }
                };
                let snap = policy.snapshot();
                prop_assert_eq!(snap.configured_scopes, policy.len());
                prop_assert_eq!(snap.local_only_scopes, extra_local_count);
                prop_assert_eq!(snap.disclosing_scopes, 1);
                prop_assert_eq!(
                    snap.accepted_scopes + snap.mitigated_scopes,
                    snap.disclosing_scopes
                );
                prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));
                prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
            }
        }
    }

    #[test]
    fn release_partition_retention_and_summary_invariants(
        auth_bytes in prop::collection::vec(1u8..=12, 1..=5),
        cand_bytes in prop::collection::vec(1u8..=16, 0..=10),
        opt_mask in 0u8..8,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay in any::<bool>(),
        mode in 0u8..3,
        now in any::<u64>(),
        expires_at in any::<u64>(),
        limit in prop::option::of(1u32..=1000),
    ) {
        let auth_set: BTreeSet<PeerKey> = auth_bytes.into_iter().map(peer_key).collect();
        let candidates: Vec<PeerKey> = cand_bytes.iter().copied().map(peer_key).collect();
        let unique_cands: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        let scope = b"fed-scope".to_vec();

        let mut scopes = BTreeMap::new();
        let expected_disclose = match mode {
            0 => None,
            1 => {
                scopes.insert(scope.clone(), ScopePolicy::LocalOnly);
                None
            }
            _ => {
                let d = valid_disclose(auth_set.clone(), opt_mask, retention_secs, relay);
                scopes.insert(scope.clone(), ScopePolicy::Disclose(d.clone()));
                Some(d)
            }
        };
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "valid policy construction failed: {:?}", e);
                return Ok(());
            }
        };

        let query = Query {
            request_id: RequestId([0x11; 32]),
            origin: [0x22; 32],
            scope: scope.clone(),
            terms: b"search-terms".to_vec(),
            limit,
            expires_at,
        };

        let res = release(&policy, &query, &candidates, now);
        if now >= expires_at {
            prop_assert_eq!(res, Err(ReleaseError::Expired));
            return Ok(());
        }

        let rel = match res {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "unexpired query failed release: {:?}", e);
                return Ok(());
            }
        };

        // Disjoint partition over deduplicated candidates.
        let sent_peers = rel.recipients();
        let withheld_peers: BTreeSet<PeerKey> = rel.withheld.keys().copied().collect();
        prop_assert!(sent_peers.is_disjoint(&withheld_peers));
        let union: BTreeSet<PeerKey> = sent_peers.union(&withheld_peers).copied().collect();
        prop_assert_eq!(union, unique_cands);

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(
            summary.withheld_local_only
                + summary.withheld_unconfigured
                + summary.withheld_not_authorized,
            summary.withheld_count
        );

        match expected_disclose {
            None => {
                prop_assert!(rel.sends.is_empty());
                prop_assert_eq!(rel.decision, None);
                let expected_reason = if mode == 0 {
                    Withheld::Unconfigured
                } else {
                    Withheld::LocalOnly
                };
                for reason in rel.withheld.values() {
                    prop_assert_eq!(*reason, expected_reason);
                }
            }
            Some(d) => {
                prop_assert_eq!(rel.decision, Some(d.decision));
                let expected_retain = now.saturating_add(d.retention_secs).min(expires_at);
                for (peer, disc) in &rel.sends {
                    prop_assert!(auth_set.contains(peer));
                    prop_assert_eq!(disc.retain_until, expected_retain);
                    prop_assert!(disc.retain_until <= expires_at);
                    prop_assert_eq!(disc.relay, d.relay);
                    prop_assert_eq!(disc.deadline.is_some(), d.fields.contains(&Field::Deadline));
                    prop_assert_eq!(disc.origin.is_some(), d.fields.contains(&Field::Origin));
                    prop_assert_eq!(
                        disc.limit.is_some(),
                        limit.is_some() && d.fields.contains(&Field::Limit)
                    );
                    let carried = disc.fields();
                    prop_assert!(carried.is_subset(&d.fields));
                    for req in Field::REQUIRED {
                        prop_assert!(carried.contains(&req));
                    }
                }
                for (peer, reason) in &rel.withheld {
                    prop_assert!(!auth_set.contains(peer));
                    prop_assert_eq!(*reason, Withheld::NotAuthorized);
                }
            }
        }
    }

    #[test]
    fn gate_admit_send_tamper_expiry_and_prune_invariants(
        auth_byte in 1u8..=10,
        other_byte in 11u8..=20,
        opt_mask in 0u8..8,
        retention_secs in 1u64..=3600,
        now in 0u64..=10_000,
        ttl in 1u64..=10_000,
    ) {
        let auth_peer = peer_key(auth_byte);
        let unauth_peer = peer_key(other_byte);
        let expires_at = now.saturating_add(ttl);
        let scope = b"gate-scope".to_vec();
        let disclose = valid_disclose(BTreeSet::from([auth_peer]), opt_mask, retention_secs, false);

        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "policy failed: {:?}", e);
                return Ok(());
            }
        };
        let query = Query {
            request_id: RequestId([0x33; 32]),
            origin: [0x44; 32],
            scope,
            terms: b"q".to_vec(),
            limit: Some(5),
            expires_at,
        };
        let rel = match release(&policy, &query, &[auth_peer, unauth_peer], now) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "release failed: {:?}", e);
                return Ok(());
            }
        };
        let disc = match rel.sends.get(&auth_peer) {
            Some(d) => d.clone(),
            None => {
                prop_assert!(false, "authorized peer missing from release");
                return Ok(());
            }
        };

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer is refused without recording a send.
        prop_assert_eq!(gate.send(unauth_peer, &disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        // Tampered disclosure is refused without recording a send.
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Expired send is refused without recording a send.
        prop_assert_eq!(gate.send(auth_peer, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact send before expiry succeeds and is logged.
        prop_assert_eq!(gate.send(auth_peer, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, auth_peer);
        prop_assert_eq!(&gate.sent()[0].fields, &disc.fields());

        let snap_before = gate.snapshot_at(now);
        prop_assert_eq!(
            snap_before.active_releases_at + snap_before.expired_releases_at,
            snap_before.held_releases
        );
        prop_assert_eq!(snap_before.active_releases_at, 1);
        prop_assert_eq!(snap_before.total_sent, 1);
        prop_assert_eq!(snap_before.distinct_recipients_sent, 1);

        // Pruning at expiry drops held release while preserving the send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
