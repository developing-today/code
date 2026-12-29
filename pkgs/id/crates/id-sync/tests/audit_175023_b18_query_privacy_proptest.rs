#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_from_byte(b: u8) -> PeerKey {
    [b; 32]
}

fn origin_from_byte(b: u8) -> OriginKey {
    [b; 32]
}

fn arb_optional_fields() -> impl Strategy<Value = (bool, bool, bool)> {
    (any::<bool>(), any::<bool>(), any::<bool>())
}

fn build_fields(limit: bool, deadline: bool, origin: bool) -> BTreeSet<Field> {
    let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
    if limit {
        fields.insert(Field::Limit);
    }
    if deadline {
        fields.insert(Field::Deadline);
    }
    if origin {
        fields.insert(Field::Origin);
    }
    fields
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_policy_validation_rejects_all_misconfigurations(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        peer_byte in any::<u8>(),
        (has_limit, has_deadline, has_origin) in arb_optional_fields(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay_req in any::<bool>(),
    ) {
        let recipients = BTreeSet::from([peer_from_byte(peer_byte)]);
        let fields = build_fields(has_limit, has_deadline, has_origin);
        let all_fields = has_limit && has_deadline && has_origin;
        let truthful_decision = if all_fields {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let wrong_decision = if all_fields {
            Decision::Mitigated
        } else {
            Decision::Accepted
        };

        // 1. Empty recipients -> NoRecipients.
        let mut s_no_recip = BTreeMap::new();
        s_no_recip.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: fields.clone(),
                retention_secs,
                relay: false,
                decision: truthful_decision,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s_no_recip),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. Missing required fields -> MissingRequired.
        for req in Field::REQUIRED {
            let mut missing = fields.clone();
            missing.remove(&req);
            let mut s_missing = BTreeMap::new();
            s_missing.insert(
                scope.clone(),
                ScopePolicy::Disclose(Disclose {
                    recipients: recipients.clone(),
                    fields: missing,
                    retention_secs,
                    relay: false,
                    decision: Decision::Mitigated,
                }),
            );
            prop_assert_eq!(
                PrivacyPolicy::new(s_missing),
                Err(PolicyError::MissingRequired {
                    scope: scope.clone(),
                    field: req,
                })
            );
        }

        // 3. Zero retention -> ZeroRetention.
        let mut s_zero = BTreeMap::new();
        s_zero.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs: 0,
                relay: false,
                decision: truthful_decision,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s_zero),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. Retention above ceiling -> RetentionAboveCeiling.
        let mut s_above = BTreeMap::new();
        s_above.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs: MAX_RETENTION_SECS + 1,
                relay: false,
                decision: truthful_decision,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s_above),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 5. Relay without Origin -> RelayNeedsOrigin.
        if !has_origin {
            let mut s_relay = BTreeMap::new();
            s_relay.insert(
                scope.clone(),
                ScopePolicy::Disclose(Disclose {
                    recipients: recipients.clone(),
                    fields: fields.clone(),
                    retention_secs,
                    relay: true,
                    decision: truthful_decision,
                }),
            );
            prop_assert_eq!(
                PrivacyPolicy::new(s_relay),
                Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
            );
        }

        // 6. Untruthful decision -> DecisionMismatch.
        let relay = relay_req && has_origin;
        let mut s_wrong_dec = BTreeMap::new();
        s_wrong_dec.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs,
                relay,
                decision: wrong_decision,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s_wrong_dec),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // 7. Valid policy succeeds and snapshot invariants hold.
        let mut valid = BTreeMap::new();
        let mut local_scope = scope.clone();
        local_scope.push(0xFF);
        valid.insert(local_scope, ScopePolicy::LocalOnly);
        valid.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs,
                relay,
                decision: truthful_decision,
            }),
        );
        let policy = PrivacyPolicy::new(valid).unwrap();
        prop_assert_eq!(policy.len(), 2);
        prop_assert!(!policy.is_empty());
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, policy.len());
        prop_assert_eq!(snap.local_only_scopes + snap.disclosing_scopes, snap.configured_scopes);
        prop_assert_eq!(snap.accepted_scopes + snap.mitigated_scopes, snap.disclosing_scopes);
        prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));
        prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
    }

    #[test]
    fn prop_release_partition_fields_and_retention(
        auth_bytes in prop::collection::btree_set(0u8..16, 1..6),
        cand_bytes in prop::collection::vec(0u8..20, 0..12),
        (has_limit, has_deadline, has_origin) in arb_optional_fields(),
        query_limit in prop::option::of(1u32..500),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay_req in any::<bool>(),
        now in 0u64..100_000,
        ttl in 1u64..100_000,
    ) {
        let recipients: BTreeSet<PeerKey> = auth_bytes.iter().copied().map(peer_from_byte).collect();
        let candidates: Vec<PeerKey> = cand_bytes.iter().copied().map(peer_from_byte).collect();
        let unique_cands: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        let fields = build_fields(has_limit, has_deadline, has_origin);
        let all_fields = has_limit && has_deadline && has_origin;
        let decision = if all_fields {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let relay = relay_req && has_origin;

        let mut scopes = BTreeMap::new();
        scopes.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        scopes.insert(
            b"disclose".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs,
                relay,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId([0xAB; 32]),
            origin: origin_from_byte(0x42),
            scope: b"disclose".to_vec(),
            terms: b"search-terms".to_vec(),
            limit: query_limit,
            expires_at,
        };

        // At or after expiry -> ReleaseError::Expired.
        prop_assert_eq!(
            release(&policy, &query, &candidates, expires_at),
            Err(ReleaseError::Expired)
        );

        // Unconfigured scope -> all candidates withheld as Unconfigured.
        let mut q_unconf = query.clone();
        q_unconf.scope = b"unknown".to_vec();
        let rel_unconf = release(&policy, &q_unconf, &candidates, now).unwrap();
        prop_assert!(rel_unconf.sends.is_empty());
        prop_assert_eq!(rel_unconf.decision, None);
        prop_assert_eq!(rel_unconf.withheld.len(), unique_cands.len());
        prop_assert!(rel_unconf.withheld.values().all(|w| *w == Withheld::Unconfigured));

        // LocalOnly scope -> all candidates withheld as LocalOnly.
        let mut q_local = query.clone();
        q_local.scope = b"local".to_vec();
        let rel_local = release(&policy, &q_local, &candidates, now).unwrap();
        prop_assert!(rel_local.sends.is_empty());
        prop_assert_eq!(rel_local.decision, None);
        prop_assert_eq!(rel_local.withheld.len(), unique_cands.len());
        prop_assert!(rel_local.withheld.values().all(|w| *w == Withheld::LocalOnly));

        // Disclose scope -> exact partition, exact fields, bounded retain_until.
        let rel = release(&policy, &query, &candidates, now).unwrap();
        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.sends.len() + rel.withheld.len(), unique_cands.len());
        prop_assert_eq!(rel.recipients(), rel.sends.keys().copied().collect());

        let expected_retain = now.saturating_add(retention_secs).min(expires_at);
        for (peer, disc) in &rel.sends {
            prop_assert!(recipients.contains(peer));
            prop_assert!(!rel.withheld.contains_key(peer));
            prop_assert_eq!(disc.retain_until, expected_retain);
            prop_assert!(disc.retain_until <= expires_at);
            prop_assert_eq!(disc.relay, relay);

            let actual_fields = disc.fields();
            prop_assert!(actual_fields.contains(&Field::Terms));
            prop_assert!(actual_fields.contains(&Field::Scope));
            prop_assert_eq!(
                actual_fields.contains(&Field::Limit),
                has_limit && query_limit.is_some()
            );
            prop_assert_eq!(actual_fields.contains(&Field::Deadline), has_deadline);
            prop_assert_eq!(actual_fields.contains(&Field::Origin), has_origin);
        }
        for (peer, reason) in &rel.withheld {
            prop_assert!(!recipients.contains(peer));
            prop_assert_eq!(*reason, Withheld::NotAuthorized);
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(
            summary.withheld_local_only + summary.withheld_unconfigured + summary.withheld_not_authorized,
            summary.withheld_count
        );
        prop_assert_eq!(summary.decision, Some(decision));
    }

    #[test]
    fn prop_gate_send_enforcement_prune_and_snapshot(
        now in 10u64..10_000,
        ttl in 10u64..10_000,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        check_offset in 0u64..20_000,
    ) {
        let peer_ok = peer_from_byte(1);
        let peer_bad = peer_from_byte(2);
        let expires_at = now + ttl;

        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"scope-g".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_ok]),
                fields: BTreeSet::from(Field::ALL),
                retention_secs,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: RequestId([0x55; 32]),
            origin: origin_from_byte(0x99),
            scope: b"scope-g".to_vec(),
            terms: b"hello".to_vec(),
            limit: Some(25),
            expires_at,
        };
        let rel = release(&policy, &query, &[peer_ok, peer_bad], now).unwrap();
        let disc = rel.sends.get(&peer_ok).unwrap().clone();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer -> NotReleased, nothing recorded.
        prop_assert_eq!(gate.send(peer_bad, &disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        // Expired send -> Expired, nothing recorded.
        prop_assert_eq!(gate.send(peer_ok, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Mutated disclosure -> Mismatch, nothing recorded.
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(peer_ok, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Exact released disclosure before expiry -> Ok and recorded.
        prop_assert_eq!(gate.send(peer_ok, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, peer_ok);
        prop_assert_eq!(gate.sent()[0].request_id, query.request_id);
        prop_assert_eq!(&gate.sent()[0].fields, &disc.fields());

        // Snapshot invariants at arbitrary instant.
        let check_now = now.saturating_add(check_offset);
        let snap = gate.snapshot_at(check_now);
        prop_assert_eq!(snap.held_releases, gate.held());
        prop_assert_eq!(snap.active_releases_at + snap.expired_releases_at, snap.held_releases);
        prop_assert_eq!(snap.total_sent, gate.sent().len());
        prop_assert_eq!(snap.distinct_recipients_sent, 1);

        // Prune at expires_at clears held releases while preserving send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
