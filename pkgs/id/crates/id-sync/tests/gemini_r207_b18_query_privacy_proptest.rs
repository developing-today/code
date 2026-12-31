//! Property-based audit suite for `id_sync::federation::slices::b18_query_privacy`
//! (Run 207, Refs #10264, Refs #9110, Refs #9144).
//!
//! Covers:
//! - `PrivacyPolicy::new` validation precedence (`NoRecipients`, `MissingRequired`,
//!   `ZeroRetention`, `RetentionAboveCeiling`, `RelayNeedsOrigin`, `DecisionMismatch`)
//!   and `PrivacyPolicy::snapshot` accounting.
//! - `release` opt-in disclosure (unconfigured and `LocalOnly` scopes withhold all
//!   candidates), retention clamping to `min(now + retention_secs, expires_at)`,
//!   exact optional field filtering, and `ReleaseError::Expired` at `now >= expires_at`.
//! - `Gate::admit`, `Gate::send`, `Gate::prune`, and `Gate::snapshot_at` fail-closed
//!   enforcement (`NotReleased`, `Mismatch`, `Expired`) with zero send-log mutation
//!   on refusal.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn full_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn minimal_fields() -> BTreeSet<Field> {
    Field::REQUIRED.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn privacy_policy_rejects_every_misconfiguration_and_tracks_snapshot(
        peer in any::<PeerKey>(),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        extra_retention in 1_u64..=10_000_u64,
        scope in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        // Empty recipients -> NoRecipients.
        let bad_empty = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: full_fields(),
                retention_secs,
                relay: false,
                decision: Decision::Accepted,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_empty),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // Missing required field -> MissingRequired.
        let bad_missing = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: BTreeSet::from([Field::Terms]),
                retention_secs,
                relay: false,
                decision: Decision::Mitigated,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_missing),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Scope,
            })
        );

        // Zero retention -> ZeroRetention.
        let bad_zero = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: full_fields(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_zero),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // Above ceiling -> RetentionAboveCeiling.
        let bad_ceil = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: full_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(extra_retention),
                relay: false,
                decision: Decision::Accepted,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_ceil),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without Origin -> RelayNeedsOrigin.
        let bad_relay = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: minimal_fields(),
                retention_secs,
                relay: true,
                decision: Decision::Mitigated,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_relay),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // Decision mismatch (Accepted while withholding / Mitigated while disclosing all).
        let bad_accepted = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: minimal_fields(),
                retention_secs,
                relay: false,
                decision: Decision::Accepted,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_accepted),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        let bad_mitigated = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: full_fields(),
                retention_secs,
                relay: true,
                decision: Decision::Mitigated,
            }),
        )]);
        prop_assert_eq!(
            PrivacyPolicy::new(bad_mitigated),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // Valid mixed policy snapshot invariants.
        let mut local_scope = scope.clone();
        local_scope.push(0xAA);
        let valid_map = BTreeMap::from([
            (local_scope, ScopePolicy::LocalOnly),
            (
                scope,
                ScopePolicy::Disclose(Disclose {
                    recipients: BTreeSet::from([peer]),
                    fields: full_fields(),
                    retention_secs,
                    relay: true,
                    decision: Decision::Accepted,
                }),
            ),
        ]);
        let policy = PrivacyPolicy::new(valid_map)
            .map_err(|err| TestCaseError::fail(format!("expected valid policy: {err:?}")))?;
        let snap = policy.snapshot();
        prop_assert_eq!(policy.len(), 2);
        prop_assert!(!policy.is_empty());
        prop_assert_eq!(snap.configured_scopes, 2);
        prop_assert_eq!(snap.local_only_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 1);
        prop_assert_eq!(snap.accepted_scopes, 1);
        prop_assert_eq!(snap.mitigated_scopes, 0);
        prop_assert_eq!(snap.relay_enabled_scopes, 1);
        prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
    }

    #[test]
    fn release_enforces_opt_in_retention_clamping_and_field_filtering(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<OriginKey>(),
        allowed_peer in any::<PeerKey>(),
        denied_peer in any::<PeerKey>(),
        now in 100_u64..=100_000_u64,
        ttl in 1_u64..=50_000_u64,
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        limit in any::<Option<u32>>(),
        disclose_limit in any::<bool>(),
        disclose_deadline in any::<bool>(),
        disclose_origin in any::<bool>(),
    ) {
        prop_assume!(allowed_peer != denied_peer);
        let expires_at = now.saturating_add(ttl);
        let req_id = RequestId::from_bytes(req_bytes);

        let mut fields = minimal_fields();
        if disclose_limit {
            fields.insert(Field::Limit);
        }
        if disclose_deadline {
            fields.insert(Field::Deadline);
        }
        if disclose_origin {
            fields.insert(Field::Origin);
        }
        let decision = if fields.len() == Field::ALL.len() {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let policy = PrivacyPolicy::new(BTreeMap::from([
            (b"local".to_vec(), ScopePolicy::LocalOnly),
            (
                b"shared".to_vec(),
                ScopePolicy::Disclose(Disclose {
                    recipients: BTreeSet::from([allowed_peer]),
                    fields: fields.clone(),
                    retention_secs,
                    relay: disclose_origin,
                    decision,
                }),
            ),
        ]))
        .map_err(|err| TestCaseError::fail(format!("policy build failed: {err:?}")))?;

        let query = Query {
            request_id: req_id,
            origin,
            scope: b"shared".to_vec(),
            terms: b"hello".to_vec(),
            limit,
            expires_at,
        };

        // Expired at expires_at.
        prop_assert_eq!(
            release(&policy, &query, &[allowed_peer], expires_at),
            Err(ReleaseError::Expired)
        );

        // Authorized vs withheld partition.
        let rel = release(&policy, &query, &[allowed_peer, denied_peer, allowed_peer], now)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err:?}")))?;
        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.recipients(), BTreeSet::from([allowed_peer]));
        prop_assert_eq!(rel.withheld.get(&denied_peer), Some(&Withheld::NotAuthorized));
        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, 1);
        prop_assert_eq!(summary.withheld_not_authorized, 1);

        let Some(disc) = rel.sends.get(&allowed_peer) else {
            return Err(TestCaseError::fail("expected disclosure for allowed_peer"));
        };
        prop_assert_eq!(disc.retain_until, now.saturating_add(retention_secs).min(expires_at));
        prop_assert_eq!(disc.limit, if disclose_limit { limit } else { None });
        prop_assert_eq!(disc.deadline, if disclose_deadline { Some(expires_at) } else { None });
        prop_assert_eq!(disc.origin, if disclose_origin { Some(origin) } else { None });
        prop_assert!(disc.fields().is_subset(&fields));

        // LocalOnly and Unconfigured scopes release to nobody.
        let mut local_q = query.clone();
        local_q.scope = b"local".to_vec();
        let local_rel = release(&policy, &local_q, &[allowed_peer], now)
            .map_err(|err| TestCaseError::fail(format!("local release failed: {err:?}")))?;
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.summary().withheld_local_only, 1);

        let mut unconf_q = query;
        unconf_q.scope = b"unconfigured".to_vec();
        let unconf_rel = release(&policy, &unconf_q, &[allowed_peer], now)
            .map_err(|err| TestCaseError::fail(format!("unconf release failed: {err:?}")))?;
        prop_assert!(unconf_rel.sends.is_empty());
        prop_assert_eq!(unconf_rel.summary().withheld_unconfigured, 1);
    }

    #[test]
    fn gate_enforces_exact_disclosure_expiry_and_pruning(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<OriginKey>(),
        peer_ok in any::<PeerKey>(),
        peer_other in any::<PeerKey>(),
        now in 100_u64..=10_000_u64,
        ttl in 2_u64..=1_000_u64,
    ) {
        prop_assume!(peer_ok != peer_other);
        let expires_at = now + ttl;
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            b"scope".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_ok]),
                fields: full_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        )]))
        .map_err(|err| TestCaseError::fail(format!("policy failed: {err:?}")))?;

        let query = Query {
            request_id: RequestId::from_bytes(req_bytes),
            origin,
            scope: b"scope".to_vec(),
            terms: b"terms".to_vec(),
            limit: Some(10),
            expires_at,
        };
        let rel = release(&policy, &query, &[peer_ok], now)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err:?}")))?;
        let Some(disc) = rel.sends.get(&peer_ok).cloned() else {
            return Err(TestCaseError::fail("missing disclosure"));
        };

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unreleased peer rejected without mutating send log.
        prop_assert_eq!(gate.send(peer_other, &disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        // Tampered disclosure rejected with Mismatch.
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(peer_ok, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Expired send rejected with Expired.
        prop_assert_eq!(gate.send(peer_ok, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry succeeds and updates snapshot.
        gate.send(peer_ok, &disc, now)
            .map_err(|err| TestCaseError::fail(format!("expected send ok: {err:?}")))?;
        let snap_live = gate.snapshot_at(now);
        prop_assert_eq!(snap_live.active_releases_at, 1);
        prop_assert_eq!(snap_live.expired_releases_at, 0);
        prop_assert_eq!(snap_live.total_sent, 1);
        prop_assert_eq!(snap_live.distinct_recipients_sent, 1);

        // Prune at expiry drops held release while preserving send log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
