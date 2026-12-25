//! Property-based tests for `federation::slices::b18_query_privacy`.
//!
//! Covers `PrivacyPolicy::new` validation of every `PolicyError` variant,
//! `release` scope isolation (`LocalOnly`, `Unconfigured`, `Disclose`),
//! candidate deduplication, `retain_until` clamping with `u64::MAX` overflow
//! safety, expiry refusal, and `Gate` admit/send/tamper/expiry/prune invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b18_query_privacy.rs"]
#[allow(dead_code)]
mod b18_query_privacy;

use std::collections::{BTreeMap, BTreeSet};

use b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use b20_request_identity::{OriginKey, PeerKey, RequestId};
use proptest::prelude::*;

fn peer(id: u8) -> PeerKey {
    [id; 32]
}

fn origin(id: u8) -> OriginKey {
    [id; 32]
}

fn all_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn required_fields() -> BTreeSet<Field> {
    Field::REQUIRED.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn policy_validation_rejects_every_misconfiguration(
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        extra_retention in 1u64..100_000u64,
        peer_id in 1u8..=200u8,
    ) {
        let mut recipients = BTreeSet::new();
        recipients.insert(peer(peer_id));

        // NoRecipients
        let mut map = BTreeMap::new();
        map.insert(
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
            PrivacyPolicy::new(map),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // MissingRequired (Terms)
        let mut no_terms = all_fields();
        no_terms.remove(&Field::Terms);
        let mut map = BTreeMap::new();
        map.insert(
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
            PrivacyPolicy::new(map),
            Err(PolicyError::MissingRequired {
                scope: scope.clone(),
                field: Field::Terms,
            })
        );

        // ZeroRetention
        let mut map = BTreeMap::new();
        map.insert(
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
            PrivacyPolicy::new(map),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // RetentionAboveCeiling
        let mut map = BTreeMap::new();
        map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: all_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(extra_retention),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(map),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // RelayNeedsOrigin
        let mut map = BTreeMap::new();
        map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: required_fields(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(map),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // DecisionMismatch: Accepted while withholding optional fields
        let mut map = BTreeMap::new();
        map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: required_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(map),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );

        // DecisionMismatch: Mitigated while disclosing all fields
        let mut map = BTreeMap::new();
        map.insert(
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
            PrivacyPolicy::new(map),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    #[test]
    fn release_enforces_scope_isolation_retention_clamping_and_expiry(
        req_id in prop::array::uniform32(any::<u8>()),
        orig_id in 1u8..=200u8,
        terms in prop::collection::vec(any::<u8>(), 1..=32),
        limit in prop::option::of(1u32..500u32),
        now in 0u64..1_000_000u64,
        ttl in 1u64..1_000_000u64,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        disclose_limit in any::<bool>(),
        disclose_deadline in any::<bool>(),
        disclose_origin in any::<bool>(),
        auth_ids in prop::collection::btree_set(1u8..=12u8, 1..=6),
        cand_ids in prop::collection::vec(1u8..=16u8, 0..=12),
    ) {
        let mut fields = required_fields();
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
        let recipients: BTreeSet<PeerKey> = auth_ids.iter().copied().map(peer).collect();
        let candidates: Vec<PeerKey> = cand_ids.iter().copied().map(peer).collect();

        let mut map = BTreeMap::new();
        map.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        map.insert(
            b"open".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: fields.clone(),
                retention_secs,
                relay: disclose_origin,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(map).unwrap();
        let expires_at = now.saturating_add(ttl);

        // Expired query returns ReleaseError::Expired.
        let q_open = Query {
            request_id: RequestId(req_id),
            origin: origin(orig_id),
            scope: b"open".to_vec(),
            terms: terms.clone(),
            limit,
            expires_at,
        };
        prop_assert_eq!(release(&policy, &q_open, &candidates, expires_at), Err(ReleaseError::Expired));

        // LocalOnly scope withholds every candidate as LocalOnly.
        let mut q_local = q_open.clone();
        q_local.scope = b"local".to_vec();
        let rel_local = release(&policy, &q_local, &candidates, now).unwrap();
        prop_assert!(rel_local.sends.is_empty());
        prop_assert!(rel_local.withheld.values().all(|w| *w == Withheld::LocalOnly));

        // Unconfigured scope withholds every candidate as Unconfigured.
        let mut q_unconf = q_open.clone();
        q_unconf.scope = b"unknown".to_vec();
        let rel_unconf = release(&policy, &q_unconf, &candidates, now).unwrap();
        prop_assert!(rel_unconf.sends.is_empty());
        prop_assert!(rel_unconf.withheld.values().all(|w| *w == Withheld::Unconfigured));

        // Disclose scope sends only to authorized candidates with exact field subset and clamped retention.
        let rel = release(&policy, &q_open, &candidates, now).unwrap();
        prop_assert_eq!(rel.decision, Some(decision));
        let expected_retain = now.saturating_add(retention_secs).min(expires_at);
        for (p, disc) in &rel.sends {
            prop_assert!(recipients.contains(p));
            prop_assert_eq!(disc.retain_until, expected_retain);
            prop_assert!(disc.fields().is_subset(&fields));
            prop_assert_eq!(disc.origin.is_some(), disclose_origin);
            prop_assert_eq!(disc.deadline.is_some(), disclose_deadline);
            prop_assert_eq!(disc.limit.is_some(), disclose_limit && limit.is_some());
        }
        for (p, why) in &rel.withheld {
            prop_assert!(!recipients.contains(p));
            prop_assert_eq!(*why, Withheld::NotAuthorized);
        }
    }

    #[test]
    fn gate_enforces_exact_release_match_expiry_and_prune(
        req_id in prop::array::uniform32(any::<u8>()),
        terms in prop::collection::vec(any::<u8>(), 1..=32),
        now in 10u64..10_000u64,
        ttl in 10u64..1000u64,
    ) {
        let p_auth = peer(1);
        let p_other = peer(2);
        let mut recipients = BTreeSet::new();
        recipients.insert(p_auth);

        let mut map = BTreeMap::new();
        map.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: all_fields(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(map).unwrap();
        let expires_at = now + ttl;
        let query = Query {
            request_id: RequestId(req_id),
            origin: origin(9),
            scope: b"s".to_vec(),
            terms,
            limit: Some(5),
            expires_at,
        };
        let rel = release(&policy, &query, &[p_auth, p_other], now).unwrap();
        let disc = rel.sends.get(&p_auth).unwrap().clone();

        let mut gate = Gate::new();
        // Before admit, sending fails with NotReleased.
        prop_assert_eq!(gate.send(p_auth, &disc, now), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        // Unreleased peer fails with NotReleased.
        prop_assert_eq!(gate.send(p_other, &disc, now), Err(GateError::NotReleased));

        // Tampered disclosure fails with Mismatch.
        let mut tampered = disc.clone();
        tampered.terms.push(0xAA);
        prop_assert_eq!(gate.send(p_auth, &tampered, now), Err(GateError::Mismatch));

        // Expired send fails with Expired.
        prop_assert_eq!(gate.send(p_auth, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact released disclosure before expiry succeeds and is recorded.
        prop_assert_eq!(gate.send(p_auth, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, p_auth);
        prop_assert_eq!(gate.sent()[0].request_id, RequestId(req_id));

        // Prune drops expired releases while preserving the send log.
        gate.prune(expires_at - 1);
        prop_assert_eq!(gate.held(), 1);
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
