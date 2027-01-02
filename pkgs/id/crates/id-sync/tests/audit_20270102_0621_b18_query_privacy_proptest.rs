//! Property-based tests for `id_sync::federation::slices::b18_query_privacy`.
//!
//! Covers privacy policy validation, scope snapshots, release expiry and retention
//! clamping, candidate deduplication/partitioning, and gate admit/send/prune invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn all_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn required_fields() -> BTreeSet<Field> {
    Field::REQUIRED.into_iter().collect()
}

fn peer_set(peers: &[PeerKey]) -> BTreeSet<PeerKey> {
    peers.iter().copied().collect()
}

proptest! {
    #[test]
    fn privacy_policy_rejects_invalid_disclose_configs(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        peer in any::<PeerKey>(),
        extra_retention in 1u64..10_000,
    ) {
        let valid_recipients = peer_set(&[peer]);

        // Empty recipients -> NoRecipients
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // Missing required Field::Terms -> MissingRequired
        let mut fields_no_terms = all_fields();
        fields_no_terms.remove(&Field::Terms);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: valid_recipients.clone(),
                fields: fields_no_terms,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            })
        );

        // Zero retention -> ZeroRetention
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: valid_recipients.clone(),
                fields: all_fields(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // Retention above ceiling -> RetentionAboveCeiling
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: valid_recipients.clone(),
                fields: all_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(extra_retention),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without Origin -> RelayNeedsOrigin
        let mut fields_no_origin = all_fields();
        fields_no_origin.remove(&Field::Origin);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: valid_recipients.clone(),
                fields: fields_no_origin,
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // DecisionMismatch: Mitigated while disclosing all fields
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: valid_recipients.clone(),
                fields: all_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // DecisionMismatch: Accepted while withholding optional fields
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: valid_recipients,
                fields: required_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    #[test]
    fn release_enforces_expiry_and_clamps_retention_to_expiry(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<OriginKey>(),
        peer in any::<PeerKey>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        limit in prop::option::of(1u32..500),
        now in 0u64..1_000_000,
        ttl in 1u64..1_000_000,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        relay in any::<bool>(),
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: peer_set(&[peer]),
                fields: all_fields(),
                retention_secs,
                relay,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes)
            .map_err(|err| TestCaseError::fail(format!("valid policy failed: {err:?}")))?;
        prop_assert_eq!(policy.len(), 1);
        prop_assert!(!policy.is_empty());
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 1);
        prop_assert_eq!(snap.accepted_scopes, 1);
        prop_assert_eq!(snap.mitigated_scopes, 0);
        prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));

        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope,
            terms,
            limit,
            expires_at,
        };

        // At or after expiry -> Expired
        prop_assert_eq!(
            release(&policy, &query, &[peer], expires_at),
            Err(ReleaseError::Expired)
        );
        prop_assert_eq!(
            release(&policy, &query, &[peer], expires_at.saturating_add(1)),
            Err(ReleaseError::Expired)
        );

        // Before expiry -> disclosure with clamped retain_until
        let rel = release(&policy, &query, &[peer], now)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err:?}")))?;
        prop_assert_eq!(rel.decision, Some(Decision::Accepted));
        prop_assert_eq!(rel.recipients(), peer_set(&[peer]));
        let disc = rel
            .sends
            .get(&peer)
            .ok_or_else(|| TestCaseError::fail("authorized peer missing from sends"))?;
        let expected_retain = now.saturating_add(retention_secs).min(expires_at);
        prop_assert_eq!(disc.retain_until, expected_retain);
        prop_assert!(disc.retain_until <= expires_at);
        prop_assert_eq!(disc.relay, relay);
        prop_assert_eq!(disc.limit, limit);
        prop_assert_eq!(disc.deadline, Some(expires_at));
        prop_assert_eq!(disc.origin, Some(origin));
    }

    #[test]
    fn release_partitions_candidates_and_handles_local_only_or_unconfigured(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<OriginKey>(),
        authorized in prop::collection::vec(any::<PeerKey>(), 1..5),
        candidates in prop::collection::vec(any::<PeerKey>(), 0..10),
        scope in prop::collection::vec(any::<u8>(), 1..12),
        terms in prop::collection::vec(any::<u8>(), 1..12),
    ) {
        let auth_set = peer_set(&authorized);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: auth_set.clone(),
                fields: required_fields(),
                retention_secs: 120,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(scopes)
            .map_err(|err| TestCaseError::fail(format!("valid policy failed: {err:?}")))?;

        // Duplicate candidates to verify deduplication.
        let mut dup_candidates = candidates.clone();
        dup_candidates.extend(candidates.iter().copied());
        let unique_candidates = peer_set(&candidates);

        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: scope.clone(),
            terms: terms.clone(),
            limit: Some(10),
            expires_at: 5_000,
        };

        let rel = release(&policy, &query, &dup_candidates, 1_000)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err:?}")))?;
        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(summary.released_count + summary.withheld_count, unique_candidates.len());
        prop_assert_eq!(summary.withheld_not_authorized, rel.withheld.len());
        prop_assert_eq!(summary.decision, Some(Decision::Mitigated));

        for peer in &unique_candidates {
            if auth_set.contains(peer) {
                prop_assert!(rel.sends.contains_key(peer));
                prop_assert!(!rel.withheld.contains_key(peer));
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        // Unconfigured scope -> all candidates withheld as Unconfigured.
        let empty_policy = PrivacyPolicy::default();
        let unconf = release(&empty_policy, &query, &dup_candidates, 1_000)
            .map_err(|err| TestCaseError::fail(format!("unconfigured release failed: {err:?}")))?;
        prop_assert!(unconf.sends.is_empty());
        prop_assert_eq!(unconf.summary().withheld_unconfigured, unique_candidates.len());

        // LocalOnly scope -> all candidates withheld as LocalOnly.
        let mut local_scopes = BTreeMap::new();
        local_scopes.insert(scope, ScopePolicy::LocalOnly);
        let local_policy = PrivacyPolicy::new(local_scopes)
            .map_err(|err| TestCaseError::fail(format!("local policy failed: {err:?}")))?;
        let local_rel = release(&local_policy, &query, &dup_candidates, 1_000)
            .map_err(|err| TestCaseError::fail(format!("local release failed: {err:?}")))?;
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.summary().withheld_local_only, unique_candidates.len());
    }

    #[test]
    fn gate_enforces_admit_mismatch_expiry_and_prune(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<OriginKey>(),
        peer in any::<PeerKey>(),
        scope in prop::collection::vec(any::<u8>(), 1..12),
        terms in prop::collection::vec(any::<u8>(), 1..12),
        now in 10u64..10_000,
        ttl in 2u64..10_000,
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: peer_set(&[peer]),
                fields: all_fields(),
                retention_secs: 600,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes)
            .map_err(|err| TestCaseError::fail(format!("valid policy failed: {err:?}")))?;
        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope,
            terms,
            limit: Some(25),
            expires_at,
        };
        let rel = release(&policy, &query, &[peer], now)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err:?}")))?;
        let disc = rel
            .sends
            .get(&peer)
            .cloned()
            .ok_or_else(|| TestCaseError::fail("authorized peer missing"))?;

        let mut gate = Gate::new();
        prop_assert_eq!(gate.send(peer, &disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Mutated disclosure -> Mismatch, nothing recorded
        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // Expired timestamp -> Expired, nothing recorded
        prop_assert_eq!(gate.send(peer, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry -> Ok and recorded
        gate.send(peer, &disc, now)
            .map_err(|err| TestCaseError::fail(format!("gate send failed: {err:?}")))?;
        let snap = gate.snapshot_at(now);
        prop_assert_eq!(snap.held_releases, 1);
        prop_assert_eq!(snap.active_releases_at, 1);
        prop_assert_eq!(snap.expired_releases_at, 0);
        prop_assert_eq!(snap.total_sent, 1);
        prop_assert_eq!(snap.distinct_recipients_sent, 1);

        // Prune at expiry drops held release but preserves send log
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
