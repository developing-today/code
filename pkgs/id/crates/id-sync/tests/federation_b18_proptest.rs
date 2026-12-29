//! Property-based tests for federation slice B18 (`b18_query_privacy`).
//!
//! Covers `PrivacyPolicy::new` validation across all `PolicyError` variants,
//! opt-in `release()` disclosure and `retain_until` clamping/saturation, and
//! `Gate` admit/send/mismatch/expiry/prune invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b18_query_privacy.rs"]
mod b18_query_privacy;

use std::collections::{BTreeMap, BTreeSet};

use b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use proptest::prelude::*;

fn all_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn valid_disclose(
    recipients: BTreeSet<[u8; 32]>,
    retention_secs: u64,
    include_limit: bool,
    include_deadline: bool,
    include_origin: bool,
    relay: bool,
) -> Disclose {
    let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
    if include_limit {
        fields.insert(Field::Limit);
    }
    if include_deadline {
        fields.insert(Field::Deadline);
    }
    if include_origin || relay {
        fields.insert(Field::Origin);
    }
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
    #[test]
    fn policy_validation_rejects_misconfigured_scopes(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        peer in any::<[u8; 32]>(),
        excess in 1u64..10_000,
    ) {
        let mut recipients = BTreeSet::new();
        recipients.insert(peer);

        // NoRecipients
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

        // MissingRequired (Terms)
        let mut no_terms = all_fields();
        no_terms.remove(&Field::Terms);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: no_terms,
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

        // ZeroRetention
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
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

        // RetentionAboveCeiling
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: all_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(excess),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // RelayNeedsOrigin
        let mut no_origin = all_fields();
        no_origin.remove(&Field::Origin);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: no_origin,
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // DecisionMismatch (Mitigated while disclosing all fields)
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: all_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(scopes),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    #[test]
    fn release_and_gate_enforce_recipients_fields_retention_and_expiry(
        allowed_peer in any::<[u8; 32]>(),
        denied_peer in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        request_id in any::<[u8; 32]>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 0u64..1_000_000,
        ttl in 1u64..1_000_000,
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        relay in any::<bool>(),
    ) {
        prop_assume!(allowed_peer != denied_peer);
        let scope = b"world/search".to_vec();
        let mut recipients = BTreeSet::new();
        recipients.insert(allowed_peer);
        let disclose = valid_disclose(
            recipients,
            retention_secs,
            include_limit,
            include_deadline,
            include_origin,
            relay,
        );
        let expected_fields = disclose.fields.clone();
        let expected_decision = disclose.decision;

        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        scopes.insert(b"private".to_vec(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: b20_request_identity::RequestId(request_id),
            origin,
            scope,
            terms: b"needle".to_vec(),
            limit: Some(25),
            expires_at,
        };

        // Expired at or after expires_at.
        prop_assert_eq!(
            release(&policy, &query, &[allowed_peer], expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[allowed_peer, denied_peer, allowed_peer], now).unwrap();
        prop_assert_eq!(rel.decision, Some(expected_decision));
        prop_assert_eq!(rel.recipients().len(), 1);
        prop_assert!(rel.recipients().contains(&allowed_peer));
        prop_assert_eq!(rel.withheld.get(&denied_peer), Some(&Withheld::NotAuthorized));

        let disc = rel.sends.get(&allowed_peer).unwrap();
        prop_assert_eq!(disc.fields(), expected_fields);
        prop_assert!(disc.retain_until <= expires_at);
        prop_assert!(disc.retain_until <= now.saturating_add(retention_secs));

        // Gate enforces exact disclosure, recipient, and expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(denied_peer, disc, now), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.terms.push(b'!');
        prop_assert_eq!(gate.send(allowed_peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.send(allowed_peer, disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        prop_assert!(gate.send(allowed_peer, disc, now).is_ok());
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, allowed_peer);
        prop_assert_eq!(&gate.sent()[0].fields, &disc.fields());

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);

        // LocalOnly and unconfigured scopes release nothing.
        let mut local_q = query.clone();
        local_q.scope = b"private".to_vec();
        let local_rel = release(&policy, &local_q, &[allowed_peer], now).unwrap();
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.withheld.get(&allowed_peer), Some(&Withheld::LocalOnly));

        let mut unconf_q = query;
        unconf_q.scope = b"unconfigured".to_vec();
        let unconf_rel = release(&policy, &unconf_q, &[allowed_peer], now).unwrap();
        prop_assert!(unconf_rel.sends.is_empty());
        prop_assert_eq!(unconf_rel.withheld.get(&allowed_peer), Some(&Withheld::Unconfigured));
    }
}
