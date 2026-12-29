//! Property-based audit suite for `id_sync::federation::slices::b18_query_privacy`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - Fail-closed `PrivacyPolicy::new()` validation for all six `PolicyError`
//!   variants (`NoRecipients`, `MissingRequired`, `ZeroRetention`,
//!   `RetentionAboveCeiling`, `RelayNeedsOrigin`, `DecisionMismatch`) and
//!   `PrivacyPolicy::snapshot()` accounting.
//! - `release()` expiry rejection (`ReleaseError::Expired`), `Unconfigured` and
//!   `LocalOnly` withholding, authorized vs `NotAuthorized` candidate split,
//!   candidate deduplication, `retain_until` clamping, and `Release::summary()`.
//! - Exact `Disclosure::fields()` correspondence with configured optional fields.
//! - `Gate::admit()` / `send()` / `prune()` / `snapshot_at()` invariants
//!   (`NotReleased`, `Mismatch`, `Expired`, and preserved send log after prune).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn tagged_key(tag: u8) -> [u8; 32] {
    let mut out = [0_u8; 32];
    out[0] = tag;
    out[31] = tag.wrapping_mul(37).wrapping_add(1);
    out
}

fn valid_disclose(
    recipients: BTreeSet<[u8; 32]>,
    fields: BTreeSet<Field>,
    retention_secs: u64,
    relay: bool,
) -> Disclose {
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn privacy_policy_rejects_every_misconfiguration_fail_closed(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        peer_tag in 1_u8..32_u8,
        retention in 1_u64..=MAX_RETENTION_SECS,
        over_delta in 1_u64..=10_000_u64,
    ) {
        let peer = tagged_key(peer_tag);
        let recipients = BTreeSet::from([peer]);
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

        // 1. NoRecipients
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields.clone(),
                retention_secs: retention,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. MissingRequired (Terms)
        let mut no_terms = all_fields.clone();
        no_terms.remove(&Field::Terms);
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: no_terms,
                retention_secs: retention,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            })
        );

        // 3. ZeroRetention
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: all_fields.clone(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. RetentionAboveCeiling
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: all_fields.clone(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(over_delta),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 5. RelayNeedsOrigin
        let mut no_origin = all_fields.clone();
        no_origin.remove(&Field::Origin);
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: no_origin.clone(),
                retention_secs: retention,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 6. DecisionMismatch (Accepted while withholding Origin)
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: no_origin,
                retention_secs: retention,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // 7. Valid mixed policy snapshot accounting
        let mut local_scope = scope.clone();
        local_scope.push(0xFF);
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: all_fields,
                retention_secs: retention,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        m.insert(local_scope, ScopePolicy::LocalOnly);

        let policy_res = PrivacyPolicy::new(m);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            prop_assert_eq!(policy.len(), 2);
            prop_assert!(!policy.is_empty());
            let snap = policy.snapshot();
            prop_assert_eq!(snap.configured_scopes, 2);
            prop_assert_eq!(snap.local_only_scopes, 1);
            prop_assert_eq!(snap.disclosing_scopes, 1);
            prop_assert_eq!(snap.accepted_scopes, 1);
            prop_assert_eq!(snap.mitigated_scopes, 0);
            prop_assert_eq!(snap.relay_enabled_scopes, 1);
            prop_assert_eq!(snap.max_retention_secs, Some(retention));
        }
    }

    #[test]
    fn release_enforces_expiry_unconfigured_local_only_and_recipient_split(
        req_bytes in prop::array::uniform32(any::<u8>()),
        origin_bytes in prop::array::uniform32(any::<u8>()),
        allowed_tags in prop::collection::btree_set(1_u8..8_u8, 1..4),
        cand_tags in prop::collection::vec(1_u8..12_u8, 0..10),
        now in 100_u64..10_000_u64,
        ttl in 1_u64..2_000_u64,
        retention in 1_u64..4_000_u64,
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        limit_val in prop::option::of(1_u32..500_u32),
    ) {
        let recipients: BTreeSet<[u8; 32]> = allowed_tags.iter().copied().map(tagged_key).collect();
        let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        if include_origin {
            fields.insert(Field::Origin);
        }

        let disclose = valid_disclose(recipients.clone(), fields.clone(), retention, false);
        let mut scopes = BTreeMap::new();
        scopes.insert(b"scope/open".to_vec(), ScopePolicy::Disclose(disclose));
        scopes.insert(b"scope/local".to_vec(), ScopePolicy::LocalOnly);

        let policy_res = PrivacyPolicy::new(scopes);
        prop_assert!(policy_res.is_ok());
        let Ok(policy) = policy_res else {
            return Ok(());
        };

        let expires_at = now.saturating_add(ttl);
        let candidates: Vec<[u8; 32]> = cand_tags.iter().copied().map(tagged_key).collect();
        let unique_cands: BTreeSet<[u8; 32]> = candidates.iter().copied().collect();

        let query = Query {
            request_id: RequestId(req_bytes),
            origin: origin_bytes,
            scope: b"scope/open".to_vec(),
            terms: b"term-query".to_vec(),
            limit: limit_val,
            expires_at,
        };

        // At or after expires_at -> ReleaseError::Expired.
        prop_assert_eq!(release(&policy, &query, &candidates, expires_at), Err(ReleaseError::Expired));
        prop_assert_eq!(
            release(&policy, &query, &candidates, expires_at.saturating_add(1)),
            Err(ReleaseError::Expired)
        );

        // Before expires_at -> exact partition of unique candidates.
        let rel_res = release(&policy, &query, &candidates, now);
        prop_assert!(rel_res.is_ok());
        if let Ok(rel) = rel_res {
            let summary = rel.summary();
            prop_assert_eq!(summary.released_count + summary.withheld_count, unique_cands.len());
            prop_assert_eq!(summary.withheld_local_only, 0);
            prop_assert_eq!(summary.withheld_unconfigured, 0);
            prop_assert_eq!(summary.withheld_not_authorized, rel.withheld.len());
            prop_assert_eq!(rel.recipients().len(), rel.sends.len());

            let expected_retain = now.saturating_add(retention).min(expires_at);
            for (peer, disc) in &rel.sends {
                prop_assert!(recipients.contains(peer));
                prop_assert_eq!(disc.retain_until, expected_retain);
                prop_assert_eq!(disc.limit.is_some(), include_limit && limit_val.is_some());
                prop_assert_eq!(disc.deadline.is_some(), include_deadline);
                prop_assert_eq!(disc.origin.is_some(), include_origin);
                let df = disc.fields();
                prop_assert!(df.contains(&Field::Terms));
                prop_assert!(df.contains(&Field::Scope));
                prop_assert_eq!(df.contains(&Field::Limit), disc.limit.is_some());
                prop_assert_eq!(df.contains(&Field::Deadline), include_deadline);
                prop_assert_eq!(df.contains(&Field::Origin), include_origin);
            }
            for (peer, reason) in &rel.withheld {
                prop_assert!(!recipients.contains(peer));
                prop_assert_eq!(*reason, Withheld::NotAuthorized);
            }
        }

        // LocalOnly scope withholds every candidate as Withheld::LocalOnly.
        let mut local_q = query.clone();
        local_q.scope = b"scope/local".to_vec();
        if let Ok(rel_local) = release(&policy, &local_q, &candidates, now) {
            prop_assert!(rel_local.sends.is_empty());
            prop_assert_eq!(rel_local.withheld.len(), unique_cands.len());
            prop_assert!(rel_local.withheld.values().all(|w| *w == Withheld::LocalOnly));
        }

        // Unconfigured scope withholds every candidate as Withheld::Unconfigured.
        let mut unconf_q = query;
        unconf_q.scope = b"scope/unlisted".to_vec();
        if let Ok(rel_unconf) = release(&policy, &unconf_q, &candidates, now) {
            prop_assert!(rel_unconf.sends.is_empty());
            prop_assert_eq!(rel_unconf.withheld.len(), unique_cands.len());
            prop_assert!(rel_unconf.withheld.values().all(|w| *w == Withheld::Unconfigured));
        }
    }

    #[test]
    fn gate_enforces_exact_match_expiry_pruning_and_snapshot_accounting(
        req_bytes in prop::array::uniform32(any::<u8>()),
        origin_bytes in prop::array::uniform32(any::<u8>()),
        now in 100_u64..10_000_u64,
        ttl in 2_u64..1_000_u64,
    ) {
        let allowed_peer = tagged_key(1);
        let denied_peer = tagged_key(2);
        let recipients = BTreeSet::from([allowed_peer]);
        let fields: BTreeSet<Field> = Field::ALL.into_iter().collect();
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"scope/gate".to_vec(),
            ScopePolicy::Disclose(valid_disclose(recipients, fields, 600, false)),
        );
        let Ok(policy) = PrivacyPolicy::new(scopes) else {
            return Ok(());
        };

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId(req_bytes),
            origin: origin_bytes,
            scope: b"scope/gate".to_vec(),
            terms: b"hello".to_vec(),
            limit: Some(10),
            expires_at,
        };
        let Ok(rel) = release(&policy, &query, &[allowed_peer, denied_peer], now) else {
            return Ok(());
        };
        let Some(disc) = rel.sends.get(&allowed_peer).cloned() else {
            return Ok(());
        };

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer -> NotReleased.
        prop_assert_eq!(gate.send(denied_peer, &disc, now), Err(GateError::NotReleased));

        // Tampered disclosure -> Mismatch.
        let mut tampered = disc.clone();
        tampered.terms.push(0x01);
        prop_assert_eq!(gate.send(allowed_peer, &tampered, now), Err(GateError::Mismatch));

        // Expired at expires_at -> Expired.
        prop_assert_eq!(gate.send(allowed_peer, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Valid send succeeds and records Sent entry.
        prop_assert_eq!(gate.send(allowed_peer, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        let snap_active = gate.snapshot_at(now);
        prop_assert_eq!(snap_active.held_releases, 1);
        prop_assert_eq!(snap_active.active_releases_at, 1);
        prop_assert_eq!(snap_active.expired_releases_at, 0);
        prop_assert_eq!(snap_active.total_sent, 1);
        prop_assert_eq!(snap_active.distinct_recipients_sent, 1);

        // Pruning at expires_at drops held release while preserving send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
