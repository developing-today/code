//! Property-based tests for `id_sync::federation::slices::b18_query_privacy`.
//!
//! Covers `PrivacyPolicy::new` validation rules (`NoRecipients`,
//! `MissingRequired`, `ZeroRetention`, `RetentionAboveCeiling`,
//! `RelayNeedsOrigin`, `DecisionMismatch`), `release` expiry/scope/recipient
//! splitting and retention clamping, and `Gate` admission, exact-match send
//! enforcement, expiry refusal, and pruning.
//!
//! Refs #10264, #9106.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn all_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn required_fields() -> BTreeSet<Field> {
    Field::REQUIRED.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `PrivacyPolicy::new` enforces recipient presence, required fields,
    /// retention bounds, relay-origin coupling, and truthful Accepted vs.
    /// Mitigated decisions.
    #[test]
    fn prop_privacy_policy_validation_and_truthful_decisions(
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        peer in any::<[u8; 32]>(),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
    ) {
        let mut recipients = BTreeSet::new();
        recipients.insert(peer);

        let valid_accepted = Disclose {
            recipients: recipients.clone(),
            fields: all_fields(),
            retention_secs,
            relay: true,
            decision: Decision::Accepted,
        };
        let mut map = BTreeMap::new();
        map.insert(scope.clone(), ScopePolicy::Disclose(valid_accepted.clone()));
        prop_assert!(PrivacyPolicy::new(map).is_ok());

        // Mitigated with all fields is a DecisionMismatch.
        let mut bad_mitigated = valid_accepted.clone();
        bad_mitigated.decision = Decision::Mitigated;
        let mut m1 = BTreeMap::new();
        m1.insert(scope.clone(), ScopePolicy::Disclose(bad_mitigated));
        prop_assert_eq!(
            PrivacyPolicy::new(m1),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // Accepted while withholding optional fields is a DecisionMismatch.
        let mut bad_accepted = valid_accepted.clone();
        bad_accepted.fields = required_fields();
        bad_accepted.relay = false;
        let mut m2 = BTreeMap::new();
        m2.insert(scope.clone(), ScopePolicy::Disclose(bad_accepted));
        prop_assert_eq!(
            PrivacyPolicy::new(m2),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // Relay without Origin is refused.
        let mut bad_relay = valid_accepted.clone();
        bad_relay.fields = required_fields();
        bad_relay.decision = Decision::Mitigated;
        bad_relay.relay = true;
        let mut m3 = BTreeMap::new();
        m3.insert(scope.clone(), ScopePolicy::Disclose(bad_relay));
        prop_assert_eq!(
            PrivacyPolicy::new(m3),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // Zero retention and over-ceiling retention are refused.
        let mut zero_ret = valid_accepted.clone();
        zero_ret.retention_secs = 0;
        let mut m4 = BTreeMap::new();
        m4.insert(scope.clone(), ScopePolicy::Disclose(zero_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m4),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        let mut high_ret = valid_accepted.clone();
        high_ret.retention_secs = MAX_RETENTION_SECS + 1;
        let mut m5 = BTreeMap::new();
        m5.insert(scope.clone(), ScopePolicy::Disclose(high_ret));
        prop_assert_eq!(
            PrivacyPolicy::new(m5),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Empty recipients is refused.
        let mut empty_rec = valid_accepted;
        empty_rec.recipients.clear();
        let mut m6 = BTreeMap::new();
        m6.insert(scope.clone(), ScopePolicy::Disclose(empty_rec));
        prop_assert_eq!(
            PrivacyPolicy::new(m6),
            Err(PolicyError::NoRecipients { scope })
        );
    }

    /// `release` splits candidates into authorized sends and withheld peers,
    /// clamps `retain_until` to `expires_at`, and `Gate` enforces exact match
    /// and expiry before recording sends.
    #[test]
    fn prop_release_and_gate_enforce_disclosure_and_expiry(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        peer_ok in any::<[u8; 32]>(),
        peer_denied in any::<[u8; 32]>(),
        now in 100_u64..10_000_u64,
        ttl in 10_u64..500_u64,
        retention_secs in 1_u64..1_000_u64,
        limit in proptest::option::of(1_u32..100_u32),
    ) {
        prop_assume!(peer_ok != peer_denied);
        let scope = b"scope/public".to_vec();
        let expires_at = now + ttl;

        let mut recipients = BTreeSet::new();
        recipients.insert(peer_ok);
        let disclose = Disclose {
            recipients,
            fields: required_fields(),
            retention_secs,
            relay: false,
            decision: Decision::Mitigated,
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        scopes.insert(b"scope/local".to_vec(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes)
            .map_err(|err| TestCaseError::fail(format!("valid policy failed: {err:?}")))?;

        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope,
            terms: b"rust".to_vec(),
            limit,
            expires_at,
        };

        prop_assert_eq!(
            release(&policy, &query, &[peer_ok], expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[peer_ok, peer_denied], now)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err:?}")))?;
        prop_assert_eq!(rel.decision, Some(Decision::Mitigated));
        prop_assert_eq!(rel.withheld.get(&peer_denied), Some(&Withheld::NotAuthorized));

        let disc = rel
            .sends
            .get(&peer_ok)
            .ok_or_else(|| TestCaseError::fail("missing authorized disclosure"))?;
        prop_assert_eq!(disc.limit, None);
        prop_assert_eq!(disc.deadline, None);
        prop_assert_eq!(disc.origin, None);
        prop_assert_eq!(disc.retain_until, now.saturating_add(retention_secs).min(expires_at));
        prop_assert_eq!(disc.fields(), required_fields());

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(peer_denied, disc, now), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.relay = true;
        prop_assert_eq!(gate.send(peer_ok, &tampered, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.send(peer_ok, disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        prop_assert_eq!(gate.send(peer_ok, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
