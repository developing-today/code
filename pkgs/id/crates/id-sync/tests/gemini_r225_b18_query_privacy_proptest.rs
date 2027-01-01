//! Property-based audit suite for `id_sync::federation::slices::b18_query_privacy`
//! (Run 225, `gemini-id-sync-audit-r225`, Refs #10264).
//!
//! Covers:
//! - `PrivacyPolicy::new` validation across all six `PolicyError` variants
//!   (`NoRecipients`, `MissingRequired`, `ZeroRetention`, `RetentionAboveCeiling`,
//!   `RelayNeedsOrigin`, `DecisionMismatch`) and `PrivacyPolicy::snapshot` conservation.
//! - `release` fail-closed invariants: `ReleaseError::Expired` at `now >= expires_at`,
//!   opt-in `Withheld::Unconfigured` and `Withheld::LocalOnly` withholding, candidate
//!   deduplication and authorized/unauthorized partitioning, and `Release::summary`
//!   conservation.
//! - `Disclosure` optional field projection (`Limit`, `Deadline`, `Origin`), exact
//!   `Disclosure::fields()` correspondence, and saturating `retain_until` clamping.
//! - `Gate::{admit, send, prune, snapshot_at}` enforcement (`NotReleased`, `Expired`
//!   precedence over `Mismatch`, exact-match tamper rejection, send-log preservation
//!   across `prune`, and `GateSnapshot` accounting conservation).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_from_tag(tag: u8) -> PeerKey {
    let mut out = [0_u8; 32];
    out[0] = tag;
    out[31] = tag.wrapping_mul(37).wrapping_add(11);
    out
}

fn origin_from_tag(tag: u8) -> OriginKey {
    let mut out = [0xA5_u8; 32];
    out[0] = tag;
    out
}

fn req_id_from_tag(tag: u8) -> RequestId {
    let mut out = [0x5A_u8; 32];
    out[0] = tag;
    RequestId(out)
}

fn fields_from_flags(limit: bool, deadline: bool, origin: bool) -> BTreeSet<Field> {
    let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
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

fn truthful_decision(fields: &BTreeSet<Field>) -> Decision {
    if Field::ALL.iter().all(|f| fields.contains(f)) {
        Decision::Accepted
    } else {
        Decision::Mitigated
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `PrivacyPolicy::new` refuses every misconfiguration class with the exact
    /// `PolicyError` variant, and `PrivacyPolicy::snapshot` conserves scope counts
    /// and computes the exact `max_retention_secs`.
    #[test]
    fn policy_validation_error_variants_and_snapshot_conservation(
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        peer_tag in any::<u8>(),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        over_delta in 1_u64..=10_000_u64,
        relay_req in any::<bool>(),
    ) {
        let peer = peer_from_tag(peer_tag);
        let recipients: BTreeSet<PeerKey> = [peer].into_iter().collect();
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

        // 1. Empty recipients -> NoRecipients
        let mut s = BTreeMap::new();
        s.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields.clone(),
                retention_secs,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. Missing required fields -> MissingRequired
        for required in Field::REQUIRED {
            let mut missing = all_fields.clone();
            missing.remove(&required);
            let mut s = BTreeMap::new();
            s.insert(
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
                PrivacyPolicy::new(s),
                Err(PolicyError::MissingRequired {
                    scope: scope.clone(),
                    field: required,
                })
            );
        }

        // 3. Zero retention -> ZeroRetention
        let mut s = BTreeMap::new();
        s.insert(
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
            PrivacyPolicy::new(s),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. Retention above ceiling -> RetentionAboveCeiling
        let mut s = BTreeMap::new();
        s.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: all_fields,
                retention_secs: MAX_RETENTION_SECS.saturating_add(over_delta),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 5. Relay without Origin -> RelayNeedsOrigin
        let no_origin = fields_from_flags(include_limit, include_deadline, false);
        let mut s = BTreeMap::new();
        s.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: no_origin,
                retention_secs,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(s),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 6. DecisionMismatch for inverted decision label
        let fields = fields_from_flags(include_limit, include_deadline, include_origin);
        let truth = truthful_decision(&fields);
        let wrong_decision = match truth {
            Decision::Accepted => Decision::Mitigated,
            Decision::Mitigated => Decision::Accepted,
        };
        let relay = relay_req && include_origin;
        let mut s = BTreeMap::new();
        s.insert(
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
            PrivacyPolicy::new(s),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // 7. Valid multi-scope policy snapshot accounting
        let mut local_scope = scope.clone();
        local_scope.push(0xFF);
        let mut valid_scopes = BTreeMap::new();
        valid_scopes.insert(local_scope, ScopePolicy::LocalOnly);
        valid_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs,
                relay,
                decision: truth,
            }),
        );
        let policy = match PrivacyPolicy::new(valid_scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("expected valid policy, got {err:?}"))),
        };
        prop_assert!(!policy.is_empty());
        prop_assert_eq!(policy.len(), 2);
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, 2);
        prop_assert_eq!(snap.local_only_scopes + snap.disclosing_scopes, snap.configured_scopes);
        prop_assert_eq!(snap.accepted_scopes + snap.mitigated_scopes, snap.disclosing_scopes);
        prop_assert_eq!(snap.local_only_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 1);
        prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));
        prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));
    }

    /// `release` rejects expired queries, withholds all candidates for unconfigured and
    /// `LocalOnly` scopes, deduplicates and partitions candidates cleanly for disclosing
    /// scopes, projects exact optional fields, and clamps `retain_until` safely.
    #[test]
    fn release_partitioning_field_projection_and_retention_clamping(
        req_tag in any::<u8>(),
        origin_tag in any::<u8>(),
        auth_tags in prop::collection::btree_set(0_u8..12_u8, 1..=5),
        cand_tags in prop::collection::vec(0_u8..16_u8, 0..=12),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        query_limit in prop::option::of(1_u32..=500_u32),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        now in 0_u64..=1_000_000_u64,
        ttl in 1_u64..=500_000_u64,
        terms in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let expires_at = now.saturating_add(ttl);
        let auth_peers: BTreeSet<PeerKey> = auth_tags.iter().copied().map(peer_from_tag).collect();
        let candidates: Vec<PeerKey> = cand_tags.iter().copied().map(peer_from_tag).collect();
        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();

        let fields = fields_from_flags(include_limit, include_deadline, include_origin);
        let decision = truthful_decision(&fields);

        let mut scopes = BTreeMap::new();
        scopes.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        scopes.insert(
            b"shared".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: auth_peers.clone(),
                fields: fields.clone(),
                retention_secs,
                relay: include_origin,
                decision,
            }),
        );
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("policy build failed: {err:?}"))),
        };

        let make_query = |scope: &[u8], exp: u64| Query {
            request_id: req_id_from_tag(req_tag),
            origin: origin_from_tag(origin_tag),
            scope: scope.to_vec(),
            terms: terms.clone(),
            limit: query_limit,
            expires_at: exp,
        };

        // 1. Expired query returns ReleaseError::Expired regardless of scope.
        let expired_q = make_query(b"shared", now);
        prop_assert_eq!(release(&policy, &expired_q, &candidates, now), Err(ReleaseError::Expired));

        // 2. Unconfigured scope withholds every unique candidate as Unconfigured.
        let unconf_rel = match release(&policy, &make_query(b"unknown", expires_at), &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected error: {err:?}"))),
        };
        prop_assert!(unconf_rel.sends.is_empty());
        prop_assert_eq!(unconf_rel.decision, None);
        prop_assert_eq!(unconf_rel.withheld.len(), unique_candidates.len());
        prop_assert!(unconf_rel.withheld.values().all(|w| *w == Withheld::Unconfigured));
        let unconf_sum = unconf_rel.summary();
        prop_assert_eq!(unconf_sum.withheld_unconfigured, unique_candidates.len());
        prop_assert_eq!(unconf_sum.withheld_count, unique_candidates.len());

        // 3. LocalOnly scope withholds every unique candidate as LocalOnly.
        let local_rel = match release(&policy, &make_query(b"local", expires_at), &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected error: {err:?}"))),
        };
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.decision, None);
        prop_assert_eq!(local_rel.withheld.len(), unique_candidates.len());
        prop_assert!(local_rel.withheld.values().all(|w| *w == Withheld::LocalOnly));
        prop_assert_eq!(local_rel.summary().withheld_local_only, unique_candidates.len());

        // 4. Disclosing scope partitions unique candidates cleanly and projects exact fields.
        let rel = match release(&policy, &make_query(b"shared", expires_at), &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected error: {err:?}"))),
        };
        prop_assert_eq!(rel.decision, Some(decision));
        let expected_allowed: BTreeSet<PeerKey> = unique_candidates
            .intersection(&auth_peers)
            .copied()
            .collect();
        let expected_denied: BTreeSet<PeerKey> = unique_candidates
            .difference(&auth_peers)
            .copied()
            .collect();
        prop_assert_eq!(rel.recipients(), expected_allowed.clone());
        prop_assert_eq!(
            rel.withheld.keys().copied().collect::<BTreeSet<_>>(),
            expected_denied.clone()
        );
        prop_assert!(rel.withheld.values().all(|w| *w == Withheld::NotAuthorized));

        let expected_retain = now.saturating_add(retention_secs).min(expires_at);
        for disclosure in rel.sends.values() {
            prop_assert_eq!(disclosure.retain_until, expected_retain);
            prop_assert!(disclosure.retain_until <= expires_at);
            prop_assert_eq!(disclosure.relay, include_origin);
            prop_assert_eq!(
                disclosure.limit,
                if include_limit { query_limit } else { None }
            );
            prop_assert_eq!(
                disclosure.deadline,
                if include_deadline { Some(expires_at) } else { None }
            );
            prop_assert_eq!(
                disclosure.origin,
                if include_origin {
                    Some(origin_from_tag(origin_tag))
                } else {
                    None
                }
            );
            let mut expected_fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
            if include_limit && query_limit.is_some() {
                expected_fields.insert(Field::Limit);
            }
            if include_deadline {
                expected_fields.insert(Field::Deadline);
            }
            if include_origin {
                expected_fields.insert(Field::Origin);
            }
            prop_assert_eq!(disclosure.fields(), expected_fields);
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, expected_allowed.len());
        prop_assert_eq!(summary.withheld_count, expected_denied.len());
        prop_assert_eq!(summary.withheld_not_authorized, expected_denied.len());
        prop_assert_eq!(
            summary.released_count + summary.withheld_count,
            unique_candidates.len()
        );
        prop_assert_eq!(summary.decision, Some(decision));
    }

    /// `Gate` enforces exact-disclosure matching, `NotReleased` for unauthorized peers,
    /// `Expired` precedence over `Mismatch` at `now >= expires_at`, zero send-log mutation
    /// on refusal, and send-log preservation across `prune`.
    #[test]
    fn gate_exact_match_expiry_precedence_and_prune_invariants(
        req_tag in any::<u8>(),
        origin_tag in any::<u8>(),
        auth_tag in 0_u8..100_u8,
        unauth_tag in 100_u8..200_u8,
        now in 10_u64..=100_000_u64,
        ttl in 2_u64..=50_000_u64,
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        terms in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let auth_peer = peer_from_tag(auth_tag);
        let unauth_peer = peer_from_tag(unauth_tag);
        let expires_at = now.saturating_add(ttl);

        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: [auth_peer].into_iter().collect(),
                fields: Field::ALL.into_iter().collect(),
                retention_secs,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("policy build failed: {err:?}"))),
        };
        let query = Query {
            request_id: req_id_from_tag(req_tag),
            origin: origin_from_tag(origin_tag),
            scope: b"s".to_vec(),
            terms,
            limit: Some(10),
            expires_at,
        };
        let rel = match release(&policy, &query, &[auth_peer, unauth_peer], now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("release failed: {err:?}"))),
        };
        let disclosure = match rel.sends.get(&auth_peer) {
            Some(d) => d.clone(),
            None => return Err(TestCaseError::fail("authorized peer missing from release")),
        };

        let mut gate = Gate::new();
        prop_assert_eq!(gate.held(), 0);
        prop_assert!(gate.sent().is_empty());

        // Sending before admission fails with NotReleased.
        prop_assert_eq!(gate.send(auth_peer, &disclosure, now), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unauthorized peer is NotReleased.
        prop_assert_eq!(gate.send(unauth_peer, &disclosure, now), Err(GateError::NotReleased));

        // Tampered disclosure fails with Mismatch while unexpired, with zero log mutation.
        let mut tampered = disclosure.clone();
        tampered.terms.push(0xEE);
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert!(gate.sent().is_empty());

        // At expiry, Expired takes precedence over Mismatch.
        prop_assert_eq!(gate.send(auth_peer, &tampered, expires_at), Err(GateError::Expired));
        prop_assert_eq!(gate.send(auth_peer, &disclosure, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Honest send before expiry succeeds and is recorded.
        prop_assert_eq!(gate.send(auth_peer, &disclosure, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, auth_peer);
        prop_assert_eq!(gate.sent()[0].request_id, disclosure.request_id);
        prop_assert_eq!(&gate.sent()[0].fields, &disclosure.fields());

        // Snapshot before and at expiry conserves active + expired == held.
        let snap_live = gate.snapshot_at(now);
        prop_assert_eq!(snap_live.held_releases, 1);
        prop_assert_eq!(snap_live.active_releases_at, 1);
        prop_assert_eq!(snap_live.expired_releases_at, 0);
        prop_assert_eq!(snap_live.total_sent, 1);
        prop_assert_eq!(snap_live.distinct_recipients_sent, 1);

        let snap_exp = gate.snapshot_at(expires_at);
        prop_assert_eq!(snap_exp.active_releases_at, 0);
        prop_assert_eq!(snap_exp.expired_releases_at, 1);
        prop_assert_eq!(snap_exp.active_releases_at + snap_exp.expired_releases_at, snap_exp.held_releases);

        // Pruning at expiry forgets the release while preserving the send audit log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.send(auth_peer, &disclosure, now), Err(GateError::NotReleased));
    }
}
