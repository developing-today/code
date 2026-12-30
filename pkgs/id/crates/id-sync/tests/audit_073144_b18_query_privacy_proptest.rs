#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b18_query_privacy`] (Run 123).
//!
//! Covers `PrivacyPolicy::new` validation (recipients, required fields,
//! retention ceiling, relay-requires-origin, decision truthfulness, snapshot),
//! `release` opt-in disclosure/withholding/retention-capping/expiry, and
//! `Gate` admission, exact-match send enforcement, expiry, and pruning.
//!
//! Refs #10264, #9144.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn build_fields(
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

proptest! {
    #[test]
    fn privacy_policy_validation_enforces_invariants_and_snapshot_accuracy(
        recipient in any::<[u8; 32]>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        relay in any::<bool>(),
        scope in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        prop_assert_eq!(Field::ALL.len(), 5);
        prop_assert_eq!(Field::REQUIRED.len(), 2);

        let fields = build_fields(include_limit, include_deadline, include_origin);
        let all_optional = include_limit && include_deadline && include_origin;
        let expected_decision = if all_optional {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let wrong_decision = if all_optional {
            Decision::Mitigated
        } else {
            Decision::Accepted
        };

        let mut recipients = BTreeSet::new();
        recipients.insert(recipient);

        let valid_disclose = Disclose {
            recipients: recipients.clone(),
            fields: fields.clone(),
            retention_secs,
            relay,
            decision: expected_decision,
        };

        let mut map = BTreeMap::new();
        map.insert(scope.clone(), ScopePolicy::Disclose(valid_disclose.clone()));

        if relay && !include_origin {
            prop_assert_eq!(PrivacyPolicy::new(map), Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() }));
        } else {
            let policy = PrivacyPolicy::new(map).unwrap();
            prop_assert_eq!(policy.len(), 1);
            prop_assert!(!policy.is_empty());
            prop_assert!(policy.get(&scope).is_some());

            let snap = policy.snapshot();
            prop_assert_eq!(snap.configured_scopes, 1);
            prop_assert_eq!(snap.local_only_scopes, 0);
            prop_assert_eq!(snap.disclosing_scopes, 1);
            prop_assert_eq!(snap.accepted_scopes, usize::from(all_optional));
            prop_assert_eq!(snap.mitigated_scopes, usize::from(!all_optional));
            prop_assert_eq!(snap.relay_enabled_scopes, usize::from(relay));
            prop_assert_eq!(snap.max_retention_secs, Some(retention_secs));

            // Wrong decision label is refused as DecisionMismatch.
            let mut wrong_map = BTreeMap::new();
            let mut wrong = valid_disclose.clone();
            wrong.decision = wrong_decision;
            wrong_map.insert(scope.clone(), ScopePolicy::Disclose(wrong));
            prop_assert_eq!(PrivacyPolicy::new(wrong_map), Err(PolicyError::DecisionMismatch { scope: scope.clone() }));
        }

        // Empty recipients -> NoRecipients.
        let mut no_rec = valid_disclose.clone();
        no_rec.recipients.clear();
        let mut m_no_rec = BTreeMap::new();
        m_no_rec.insert(scope.clone(), ScopePolicy::Disclose(no_rec));
        prop_assert_eq!(PrivacyPolicy::new(m_no_rec), Err(PolicyError::NoRecipients { scope: scope.clone() }));

        // Missing required field -> MissingRequired.
        let mut no_terms = valid_disclose.clone();
        no_terms.fields.remove(&Field::Terms);
        let mut m_no_terms = BTreeMap::new();
        m_no_terms.insert(scope.clone(), ScopePolicy::Disclose(no_terms));
        prop_assert_eq!(PrivacyPolicy::new(m_no_terms), Err(PolicyError::MissingRequired { scope: scope.clone(), field: Field::Terms }));

        // Zero retention -> ZeroRetention.
        let mut zero_ret = valid_disclose.clone();
        zero_ret.retention_secs = 0;
        let mut m_zero_ret = BTreeMap::new();
        m_zero_ret.insert(scope.clone(), ScopePolicy::Disclose(zero_ret));
        prop_assert_eq!(PrivacyPolicy::new(m_zero_ret), Err(PolicyError::ZeroRetention { scope: scope.clone() }));

        // Retention above ceiling -> RetentionAboveCeiling.
        let mut over_ret = valid_disclose;
        over_ret.retention_secs = MAX_RETENTION_SECS + 1;
        let mut m_over_ret = BTreeMap::new();
        m_over_ret.insert(scope.clone(), ScopePolicy::Disclose(over_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m_over_ret),
            Err(PolicyError::RetentionAboveCeiling { scope })
        );
    }

    #[test]
    fn release_and_gate_enforce_opt_in_filtering_retention_cap_and_expiry(
        req_id_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        auth_peer in any::<[u8; 32]>(),
        unauth_peer in any::<[u8; 32]>(),
        terms in prop::collection::vec(any::<u8>(), 1..=24),
        limit in prop::option::of(1u32..1000u32),
        now in 1u64..1_000_000,
        ttl in 2u64..500_000,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
    ) {
        prop_assume!(auth_peer != unauth_peer);

        let scope = b"scope/open".to_vec();
        let local_scope = b"scope/local".to_vec();
        let unconf_scope = b"scope/unconfigured".to_vec();

        let fields = build_fields(include_limit, include_deadline, include_origin);
        let decision = if include_limit && include_deadline && include_origin {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let mut recipients = BTreeSet::new();
        recipients.insert(auth_peer);

        let mut policies = BTreeMap::new();
        policies.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs,
                relay: include_origin,
                decision,
            }),
        );
        policies.insert(local_scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(policies).unwrap();

        let expires_at = now + ttl;
        let query = Query {
            request_id: RequestId(req_id_bytes),
            origin,
            scope,
            terms,
            limit,
            expires_at,
        };

        // Expired at exact expires_at boundary.
        prop_assert_eq!(
            release(&policy, &query, &[auth_peer, unauth_peer], expires_at),
            Err(ReleaseError::Expired)
        );

        // Authorized peer gets filtered disclosure; unauthorized peer is withheld; duplicates deduped.
        let rel = release(&policy, &query, &[auth_peer, unauth_peer, auth_peer], now).unwrap();
        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.recipients().len(), 1);
        prop_assert!(rel.recipients().contains(&auth_peer));
        prop_assert_eq!(rel.withheld.get(&unauth_peer), Some(&Withheld::NotAuthorized));

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, 1);
        prop_assert_eq!(summary.withheld_count, 1);
        prop_assert_eq!(summary.withheld_not_authorized, 1);
        prop_assert_eq!(summary.decision, Some(decision));

        let disc = rel.sends.get(&auth_peer).unwrap().clone();
        prop_assert_eq!(
            disc.retain_until,
            now.saturating_add(retention_secs).min(expires_at)
        );
        prop_assert_eq!(disc.limit, query.limit.filter(|_| include_limit));
        prop_assert_eq!(disc.deadline, include_deadline.then_some(expires_at));
        prop_assert_eq!(disc.origin, include_origin.then_some(origin));
        prop_assert_eq!(disc.relay, include_origin);
        prop_assert!(disc.fields().contains(&Field::Terms));
        prop_assert!(disc.fields().contains(&Field::Scope));

        // Local-only scope withholds all candidates with Withheld::LocalOnly.
        let mut local_q = query.clone();
        local_q.scope = local_scope;
        let local_rel = release(&policy, &local_q, &[auth_peer, unauth_peer], now).unwrap();
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.summary().withheld_local_only, 2);

        // Unconfigured scope withholds all candidates with Withheld::Unconfigured.
        let mut unconf_q = query;
        unconf_q.scope = unconf_scope;
        let unconf_rel = release(&policy, &unconf_q, &[auth_peer], now).unwrap();
        prop_assert!(unconf_rel.sends.is_empty());
        prop_assert_eq!(unconf_rel.summary().withheld_unconfigured, 1);

        // Gate enforces admission, exact disclosure match, expiry, and pruning.
        let mut gate = Gate::new();
        prop_assert_eq!(gate.send(auth_peer, &disc, now), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(unauth_peer, &disc, now), Err(GateError::NotReleased));
        prop_assert_eq!(gate.send(auth_peer, &disc, expires_at), Err(GateError::Expired));

        let mut tampered = disc.clone();
        tampered.terms.push(0xFF);
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));

        prop_assert_eq!(gate.send(auth_peer, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        let snap = gate.snapshot_at(now);
        prop_assert_eq!(snap.held_releases, 1);
        prop_assert_eq!(snap.active_releases_at, 1);
        prop_assert_eq!(snap.expired_releases_at, 0);
        prop_assert_eq!(snap.total_sent, 1);
        prop_assert_eq!(snap.distinct_recipients_sent, 1);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
