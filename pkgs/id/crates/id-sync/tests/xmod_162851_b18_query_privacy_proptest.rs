//! Property-based invariant tests for `id_sync::federation::slices::b18_query_privacy`.
//!
//! Strictly additive suite exercising:
//! - `PrivacyPolicy::new` validation error precedence across all six `PolicyError`
//!   variants and lexicographical scope-order reporting.
//! - `release` expiration guards, opt-in `Unconfigured`/`LocalOnly` withholding,
//!   candidate deduplication/partitioning, and saturating `retain_until` clamping.
//! - `Disclosure::fields` exact correspondence with configured optional fields and
//!   optional query limit presence.
//! - `Gate::admit`, `Gate::send` (`NotReleased`, `Expired`-before-`Mismatch` precedence,
//!   exact-match tamper rejection, repeated sends), `Gate::prune`, and replacement.
//! - Conservation laws for `PrivacyPolicy::snapshot`, `Release::summary`, and
//!   `Gate::snapshot_at`.
//!
//! Refs #10264, #9144, #9110.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer_from_tag(tag: u8) -> PeerKey {
    let mut key = [0_u8; 32];
    key[0] = tag;
    key[31] = tag.wrapping_mul(31).wrapping_add(7);
    key
}

fn origin_from_tag(tag: u8) -> OriginKey {
    let mut key = [0_u8; 32];
    key[0] = tag.wrapping_add(64);
    key[31] = tag.wrapping_mul(19).wrapping_add(3);
    key
}

fn request_id_from_tag(tag: u8) -> RequestId {
    let mut bytes = [0_u8; 32];
    bytes[0] = tag.wrapping_add(128);
    bytes[31] = tag.wrapping_mul(13).wrapping_add(5);
    RequestId(bytes)
}

fn fields_from_opts(limit: bool, deadline: bool, origin: bool) -> BTreeSet<Field> {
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

fn valid_disclose(
    recipients: BTreeSet<PeerKey>,
    limit: bool,
    deadline: bool,
    origin: bool,
    retention_secs: u64,
    relay_req: bool,
) -> Disclose {
    let fields = fields_from_opts(limit, deadline, origin);
    let decision = if limit && deadline && origin {
        Decision::Accepted
    } else {
        Decision::Mitigated
    };
    Disclose {
        recipients,
        fields,
        retention_secs,
        relay: relay_req && origin,
        decision,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn policy_validation_precedence_and_lexicographical_scope_order(
        scope_prefix in prop::collection::vec(any::<u8>(), 1..=8),
        peer_tag in any::<u8>(),
        retention in 1_u64..=MAX_RETENTION_SECS,
        extra_retention in 1_u64..=10_000_u64,
        omit_terms in any::<bool>(),
    ) {
        let mut scope_a = scope_prefix.clone();
        scope_a.push(0x01);
        let mut scope_b = scope_prefix;
        scope_b.push(0x02);

        let peer = peer_from_tag(peer_tag);
        let one_recipient = BTreeSet::from([peer]);
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

        // 1. NoRecipients beats every downstream violation on the same scope.
        let mut m = BTreeMap::new();
        m.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: BTreeSet::new(),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::NoRecipients { scope: scope_a.clone() })
        );

        // 2. MissingRequired checks Terms before Scope and beats retention/relay/decision.
        let mut missing_fields = all_fields.clone();
        let expected_missing = if omit_terms {
            missing_fields.remove(&Field::Terms);
            missing_fields.remove(&Field::Scope);
            Field::Terms
        } else {
            missing_fields.remove(&Field::Scope);
            Field::Scope
        };
        let mut m = BTreeMap::new();
        m.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient.clone(),
                fields: missing_fields,
                retention_secs: 0,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::MissingRequired {
                scope: scope_a.clone(),
                field: expected_missing,
            })
        );

        // 3. ZeroRetention beats RelayNeedsOrigin and DecisionMismatch.
        let mut m = BTreeMap::new();
        m.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient.clone(),
                fields: fields_from_opts(false, false, false),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::ZeroRetention { scope: scope_a.clone() })
        );

        // 4. RetentionAboveCeiling beats RelayNeedsOrigin and DecisionMismatch.
        let mut m = BTreeMap::new();
        m.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient.clone(),
                fields: fields_from_opts(false, false, false),
                retention_secs: MAX_RETENTION_SECS.saturating_add(extra_retention),
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RetentionAboveCeiling { scope: scope_a.clone() })
        );

        // 5. RelayNeedsOrigin beats DecisionMismatch.
        let mut m = BTreeMap::new();
        m.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient.clone(),
                fields: fields_from_opts(true, true, false),
                retention_secs: retention,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RelayNeedsOrigin { scope: scope_a.clone() })
        );

        // 6. DecisionMismatch catches both Accepted-while-withholding and Mitigated-with-all-fields.
        let mut m_false_accept = BTreeMap::new();
        m_false_accept.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient.clone(),
                fields: fields_from_opts(false, true, true),
                retention_secs: retention,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m_false_accept),
            Err(PolicyError::DecisionMismatch { scope: scope_a.clone() })
        );

        let mut m_false_mitigate = BTreeMap::new();
        m_false_mitigate.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient.clone(),
                fields: all_fields.clone(),
                retention_secs: retention,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m_false_mitigate),
            Err(PolicyError::DecisionMismatch { scope: scope_a.clone() })
        );

        // 7. Lexicographically smaller offending scope is reported first.
        let mut m_order = BTreeMap::new();
        m_order.insert(
            scope_b,
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields,
                retention_secs: retention,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        m_order.insert(
            scope_a.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: one_recipient,
                fields: fields_from_opts(true, true, true),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m_order),
            Err(PolicyError::ZeroRetention { scope: scope_a })
        );
    }

    #[test]
    fn release_partitions_candidates_deduplicates_and_clamps_retain_until(
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        terms in prop::collection::vec(any::<u8>(), 0..=16),
        allowed_tags in prop::collection::btree_set(0_u8..12_u8, 1..=5),
        candidate_tags in prop::collection::vec(0_u8..16_u8, 0..=12),
        opt_limit in any::<bool>(),
        opt_deadline in any::<bool>(),
        opt_origin in any::<bool>(),
        relay_req in any::<bool>(),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        now in prop_oneof![0_u64..100_000_u64, (u64::MAX - 10_000)..u64::MAX],
        ttl in 1_u64..=5_000_u64,
        query_limit in prop::option::of(1_u32..500_u32),
    ) {
        let expires_at = now.saturating_add(ttl);
        prop_assume!(now < expires_at);

        let recipients: BTreeSet<PeerKey> = allowed_tags.iter().copied().map(peer_from_tag).collect();
        let disclose = valid_disclose(
            recipients.clone(),
            opt_limit,
            opt_deadline,
            opt_origin,
            retention_secs,
            relay_req,
        );
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose.clone()));
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected policy error: {err:?}"))),
        };

        let query = Query {
            request_id: request_id_from_tag(1),
            origin: origin_from_tag(2),
            scope: scope.clone(),
            terms: terms.clone(),
            limit: query_limit,
            expires_at,
        };

        let mut candidates: Vec<PeerKey> = candidate_tags.iter().copied().map(peer_from_tag).collect();
        // Inject explicit duplicates to test deduplication.
        if let Some(first) = candidates.first().copied() {
            candidates.push(first);
        }

        // Expired at expires_at and u64::MAX.
        prop_assert_eq!(release(&policy, &query, &candidates, expires_at), Err(ReleaseError::Expired));
        prop_assert_eq!(release(&policy, &query, &candidates, u64::MAX), Err(ReleaseError::Expired));

        let rel = match release(&policy, &query, &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected release error: {err:?}"))),
        };

        let unique_candidates: BTreeSet<PeerKey> = candidates.iter().copied().collect();
        let expected_retain = now.saturating_add(retention_secs).min(expires_at);

        prop_assert_eq!(rel.decision, Some(disclose.decision));
        prop_assert_eq!(rel.sends.len() + rel.withheld.len(), unique_candidates.len());
        prop_assert_eq!(rel.recipients(), rel.sends.keys().copied().collect::<BTreeSet<_>>());

        for peer in &unique_candidates {
            if recipients.contains(peer) {
                let Some(disc) = rel.sends.get(peer) else {
                    return Err(TestCaseError::fail("authorized candidate missing from sends"));
                };
                prop_assert!(!rel.withheld.contains_key(peer));
                prop_assert_eq!(disc.request_id, query.request_id);
                prop_assert_eq!(&disc.scope, &scope);
                prop_assert_eq!(&disc.terms, &terms);
                prop_assert_eq!(disc.retain_until, expected_retain);
                prop_assert!(disc.retain_until <= query.expires_at);
                prop_assert_eq!(disc.relay, disclose.relay);
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        // LocalOnly and Unconfigured scopes withhold every unique candidate.
        let mut local_scopes = BTreeMap::new();
        local_scopes.insert(scope.clone(), ScopePolicy::LocalOnly);
        let local_policy = match PrivacyPolicy::new(local_scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected local policy error: {err:?}"))),
        };
        let local_rel = match release(&local_policy, &query, &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected local release error: {err:?}"))),
        };
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.decision, None);
        prop_assert_eq!(local_rel.withheld.len(), unique_candidates.len());
        prop_assert!(local_rel.withheld.values().all(|w| *w == Withheld::LocalOnly));

        let empty_policy = PrivacyPolicy::default();
        let unconf_rel = match release(&empty_policy, &query, &candidates, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected unconfigured release error: {err:?}"))),
        };
        prop_assert!(unconf_rel.sends.is_empty());
        prop_assert_eq!(unconf_rel.decision, None);
        prop_assert_eq!(unconf_rel.withheld.len(), unique_candidates.len());
        prop_assert!(unconf_rel.withheld.values().all(|w| *w == Withheld::Unconfigured));
    }

    #[test]
    fn disclosure_fields_reflects_configured_fields_and_optional_limit(
        opt_limit in any::<bool>(),
        opt_deadline in any::<bool>(),
        opt_origin in any::<bool>(),
        query_limit in prop::option::of(1_u32..1000_u32),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        now in 1_u64..100_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let peer = peer_from_tag(3);
        let scope = b"scope-fields".to_vec();
        let disclose = valid_disclose(
            BTreeSet::from([peer]),
            opt_limit,
            opt_deadline,
            opt_origin,
            retention_secs,
            false,
        );
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected policy error: {err:?}"))),
        };

        let query = Query {
            request_id: request_id_from_tag(7),
            origin: origin_from_tag(9),
            scope,
            terms: b"query-terms".to_vec(),
            limit: query_limit,
            expires_at: now + ttl,
        };
        let rel = match release(&policy, &query, &[peer], now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected release error: {err:?}"))),
        };
        let Some(disc) = rel.sends.get(&peer) else {
            return Err(TestCaseError::fail("expected disclosure for authorized peer"));
        };

        let reported = disc.fields();
        let mut expected: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if opt_limit && query_limit.is_some() {
            expected.insert(Field::Limit);
        }
        if opt_deadline {
            expected.insert(Field::Deadline);
        }
        if opt_origin {
            expected.insert(Field::Origin);
        }

        prop_assert_eq!(reported, expected);
        prop_assert_eq!(disc.limit, if opt_limit { query_limit } else { None });
        prop_assert_eq!(disc.deadline, if opt_deadline { Some(query.expires_at) } else { None });
        prop_assert_eq!(disc.origin, if opt_origin { Some(query.origin) } else { None });
    }

    #[test]
    fn gate_enforces_exact_match_expiry_precedence_and_send_log(
        peer_tag in 0_u8..10_u8,
        other_peer_tag in 10_u8..20_u8,
        req_tag in any::<u8>(),
        now in 10_u64..100_000_u64,
        ttl in 2_u64..5_000_u64,
        tamper_byte in 1_u8..=255_u8,
    ) {
        let peer = peer_from_tag(peer_tag);
        let other_peer = peer_from_tag(other_peer_tag);
        let scope = b"gate-scope".to_vec();
        let disclose = valid_disclose(
            BTreeSet::from([peer]),
            true,
            true,
            true,
            ttl,
            true,
        );
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected policy error: {err:?}"))),
        };

        let expires_at = now + ttl;
        let query = Query {
            request_id: request_id_from_tag(req_tag),
            origin: origin_from_tag(req_tag),
            scope,
            terms: b"original".to_vec(),
            limit: Some(10),
            expires_at,
        };
        let rel = match release(&policy, &query, &[peer, other_peer], now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected release error: {err:?}"))),
        };
        let Some(disc) = rel.sends.get(&peer).cloned() else {
            return Err(TestCaseError::fail("expected released disclosure"));
        };

        let mut gate = Gate::new();
        // Before admission: NotReleased.
        prop_assert_eq!(gate.send(peer, &disc, now), Err(GateError::NotReleased));
        prop_assert!(gate.sent().is_empty());

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unreleased peer -> NotReleased.
        prop_assert_eq!(gate.send(other_peer, &disc, now), Err(GateError::NotReleased));

        // Tampered disclosure while unexpired -> Mismatch.
        let mut tampered = disc.clone();
        tampered.terms.push(tamper_byte);
        prop_assert_eq!(gate.send(peer, &tampered, now), Err(GateError::Mismatch));

        // Tampered disclosure at or after expiry -> Expired takes precedence over Mismatch.
        prop_assert_eq!(gate.send(peer, &tampered, expires_at), Err(GateError::Expired));
        prop_assert_eq!(gate.send(peer, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry succeeds and appends to send log on each send.
        prop_assert_eq!(gate.send(peer, &disc, now), Ok(()));
        prop_assert_eq!(gate.send(peer, &disc, expires_at - 1), Ok(()));
        prop_assert_eq!(gate.sent().len(), 2);
        for entry in gate.sent() {
            prop_assert_eq!(entry.peer, peer);
            prop_assert_eq!(entry.request_id, query.request_id);
            prop_assert_eq!(&entry.fields, &disc.fields());
        }
    }

    #[test]
    fn gate_prune_and_replacement_preserve_send_log_and_snapshot_conservation(
        t1 in 100_u64..1_000_u64,
        t2 in 1_001_u64..2_000_u64,
        prune_at in 50_u64..2_500_u64,
        peer_a_tag in 0_u8..8_u8,
        peer_b_tag in 8_u8..16_u8,
    ) {
        let peer_a = peer_from_tag(peer_a_tag);
        let peer_b = peer_from_tag(peer_b_tag);
        let scope = b"prune-scope".to_vec();
        let disclose = valid_disclose(
            BTreeSet::from([peer_a, peer_b]),
            true,
            true,
            true,
            500,
            false,
        );
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected policy error: {err:?}"))),
        };

        let q1 = Query {
            request_id: request_id_from_tag(1),
            origin: origin_from_tag(1),
            scope: scope.clone(),
            terms: b"q1".to_vec(),
            limit: Some(5),
            expires_at: t1,
        };
        let q2 = Query {
            request_id: request_id_from_tag(2),
            origin: origin_from_tag(2),
            scope: scope.clone(),
            terms: b"q2".to_vec(),
            limit: Some(8),
            expires_at: t2,
        };
        // Replacement release for q1 with extended expiry t2.
        let q1_replaced = Query {
            request_id: request_id_from_tag(1),
            origin: origin_from_tag(1),
            scope,
            terms: b"q1-v2".to_vec(),
            limit: Some(6),
            expires_at: t2,
        };

        let rel1 = match release(&policy, &q1, &[peer_a], 10) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("rel1 err: {err:?}"))),
        };
        let rel2 = match release(&policy, &q2, &[peer_b], 10) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("rel2 err: {err:?}"))),
        };
        let rel1_v2 = match release(&policy, &q1_replaced, &[peer_a], 10) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("rel1_v2 err: {err:?}"))),
        };

        let mut gate = Gate::new();
        gate.admit(&rel1);
        gate.admit(&rel2);

        if let Some(d1) = rel1.sends.get(&peer_a) {
            prop_assert_eq!(gate.send(peer_a, d1, 10), Ok(()));
        }

        // Replace (q1, peer_a) with rel1_v2; old d1 must now Mismatch.
        gate.admit(&rel1_v2);
        prop_assert_eq!(gate.held(), 2);
        if let Some(d1_old) = rel1.sends.get(&peer_a) {
            prop_assert_eq!(gate.send(peer_a, d1_old, 10), Err(GateError::Mismatch));
        }
        if let Some(d2) = rel2.sends.get(&peer_b) {
            prop_assert_eq!(gate.send(peer_b, d2, 10), Ok(()));
        }

        let snap_before = gate.snapshot_at(prune_at);
        prop_assert_eq!(
            snap_before.active_releases_at + snap_before.expired_releases_at,
            snap_before.held_releases
        );
        prop_assert_eq!(snap_before.held_releases, gate.held());
        prop_assert_eq!(snap_before.total_sent, 2);
        prop_assert_eq!(snap_before.distinct_recipients_sent, 2);

        gate.prune(prune_at);
        let snap_after = gate.snapshot_at(prune_at);
        prop_assert_eq!(snap_after.held_releases, snap_before.active_releases_at);
        prop_assert_eq!(snap_after.expired_releases_at, 0);
        prop_assert_eq!(snap_after.total_sent, snap_before.total_sent);
        prop_assert_eq!(snap_after.distinct_recipients_sent, snap_before.distinct_recipients_sent);
    }

    #[test]
    fn policy_and_release_snapshot_conservation_laws(
        local_count in 0_usize..=4_usize,
        disclose_specs in prop::collection::vec(
            (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>(), 1_u64..=MAX_RETENTION_SECS),
            0..=5,
        ),
        cand_tags in prop::collection::vec(0_u8..10_u8, 0..=10),
    ) {
        let mut scopes = BTreeMap::new();
        for i in 0..local_count {
            scopes.insert(format!("local-{i}").into_bytes(), ScopePolicy::LocalOnly);
        }

        let mut expected_accepted = 0_usize;
        let mut expected_mitigated = 0_usize;
        let mut expected_relay = 0_usize;
        let mut expected_max_ret: Option<u64> = None;

        for (idx, (lim, ddl, orig, relay_req, ret)) in disclose_specs.iter().copied().enumerate() {
            let d = valid_disclose(
                BTreeSet::from([peer_from_tag(0), peer_from_tag(1)]),
                lim,
                ddl,
                orig,
                ret,
                relay_req,
            );
            match d.decision {
                Decision::Accepted => expected_accepted += 1,
                Decision::Mitigated => expected_mitigated += 1,
            }
            if d.relay {
                expected_relay += 1;
            }
            expected_max_ret = Some(expected_max_ret.map_or(ret, |cur| cur.max(ret)));
            scopes.insert(format!("disc-{idx}").into_bytes(), ScopePolicy::Disclose(d));
        }

        let policy = match PrivacyPolicy::new(scopes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected policy error: {err:?}"))),
        };
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, policy.len());
        prop_assert_eq!(policy.is_empty(), policy.len() == 0);
        prop_assert_eq!(snap.local_only_scopes, local_count);
        prop_assert_eq!(snap.disclosing_scopes, disclose_specs.len());
        prop_assert_eq!(snap.local_only_scopes + snap.disclosing_scopes, snap.configured_scopes);
        prop_assert_eq!(snap.accepted_scopes, expected_accepted);
        prop_assert_eq!(snap.mitigated_scopes, expected_mitigated);
        prop_assert_eq!(snap.accepted_scopes + snap.mitigated_scopes, snap.disclosing_scopes);
        prop_assert_eq!(snap.relay_enabled_scopes, expected_relay);
        prop_assert_eq!(snap.max_retention_secs, expected_max_ret);

        let candidates: Vec<PeerKey> = cand_tags.iter().copied().map(peer_from_tag).collect();
        let unique_len = candidates.iter().copied().collect::<BTreeSet<_>>().len();
        let target_scope = if !disclose_specs.is_empty() {
            b"disc-0".to_vec()
        } else if local_count > 0 {
            b"local-0".to_vec()
        } else {
            b"unconfigured".to_vec()
        };
        let query = Query {
            request_id: request_id_from_tag(42),
            origin: origin_from_tag(42),
            scope: target_scope,
            terms: b"conservation".to_vec(),
            limit: Some(12),
            expires_at: 1000,
        };
        let rel = match release(&policy, &query, &candidates, 100) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected release error: {err:?}"))),
        };
        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.recipients().len());
        prop_assert_eq!(
            summary.withheld_local_only
                + summary.withheld_unconfigured
                + summary.withheld_not_authorized,
            summary.withheld_count
        );
        prop_assert_eq!(summary.released_count + summary.withheld_count, unique_len);
        prop_assert_eq!(summary.decision, rel.decision);
    }
}
