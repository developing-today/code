//! Property-based tests for `b18_query_privacy` policy validation,
//! opt-in release & field filtering, retention clamping, transport `Gate`
//! enforcement/pruning, and observability snapshots.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `PrivacyPolicy::new` refuses every misconfiguration class: empty recipients,
    /// missing required fields, zero or excessive retention, relay without origin,
    /// and untruthful `Decision` labels.
    #[test]
    fn privacy_policy_new_rejects_every_misconfiguration(
        peer in any::<[u8; 32]>(),
        retention in 1u64..=MAX_RETENTION_SECS,
        over_retention in 1u64..10_000,
    ) {
        let scope = b"s1".to_vec();
        let make = |d: Disclose| {
            let mut m = BTreeMap::new();
            m.insert(scope.clone(), ScopePolicy::Disclose(d));
            PrivacyPolicy::new(m)
        };

        // 1. NoRecipients
        prop_assert_eq!(
            make(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields(),
                retention_secs: retention,
                relay: false,
                decision: Decision::Accepted,
            }),
            Err(PolicyError::NoRecipients { scope: scope.clone() })
        );

        // 2. MissingRequired(Terms) and MissingRequired(Scope)
        for missing in Field::REQUIRED {
            let mut fields = all_fields();
            fields.remove(&missing);
            prop_assert_eq!(
                make(Disclose {
                    recipients: BTreeSet::from([peer]),
                    fields,
                    retention_secs: retention,
                    relay: false,
                    decision: Decision::Mitigated,
                }),
                Err(PolicyError::MissingRequired { scope: scope.clone(), field: missing })
            );
        }

        // 3. ZeroRetention
        prop_assert_eq!(
            make(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // 4. RetentionAboveCeiling
        prop_assert_eq!(
            make(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: MAX_RETENTION_SECS + over_retention,
                relay: false,
                decision: Decision::Accepted,
            }),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // 5. RelayNeedsOrigin
        let mut no_origin = all_fields();
        no_origin.remove(&Field::Origin);
        prop_assert_eq!(
            make(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: no_origin.clone(),
                retention_secs: retention,
                relay: true,
                decision: Decision::Mitigated,
            }),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // 6. DecisionMismatch: Accepted while withholding, and Mitigated while disclosing all.
        prop_assert_eq!(
            make(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: no_origin,
                retention_secs: retention,
                relay: false,
                decision: Decision::Accepted,
            }),
            Err(PolicyError::DecisionMismatch { scope: scope.clone() })
        );
        prop_assert_eq!(
            make(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: retention,
                relay: true,
                decision: Decision::Mitigated,
            }),
            Err(PolicyError::DecisionMismatch { scope })
        );
    }

    /// `release` defaults unconfigured scopes to `Unconfigured`, enforces
    /// `LocalOnly`, authorizes only listed recipients (`NotAuthorized` otherwise),
    /// and refuses expired queries with `ReleaseError::Expired`.
    #[test]
    fn release_enforces_opt_in_local_only_unconfigured_and_authorization(
        peer_ok in any::<[u8; 32]>(),
        peer_denied in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 10u64..1_000,
    ) {
        prop_assume!(peer_ok != peer_denied);
        let mut scopes = BTreeMap::new();
        scopes.insert(b"local".to_vec(), ScopePolicy::LocalOnly);
        scopes.insert(
            b"open".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_ok]),
                fields: all_fields(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let expires_at = now + ttl;
        let candidates = [peer_ok, peer_denied, peer_ok];

        let mk_query = |scope: &[u8]| Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: scope.to_vec(),
            terms: b"q".to_vec(),
            limit: Some(5),
            expires_at,
        };

        // Expired query is refused.
        prop_assert_eq!(
            release(&policy, &mk_query(b"open"), &candidates, expires_at),
            Err(ReleaseError::Expired)
        );

        // Unconfigured scope -> all candidates withheld as Unconfigured.
        let r_unconf = release(&policy, &mk_query(b"unknown"), &candidates, now).unwrap();
        prop_assert!(r_unconf.sends.is_empty());
        prop_assert_eq!(r_unconf.summary().withheld_unconfigured, 2);

        // LocalOnly scope -> all candidates withheld as LocalOnly.
        let r_local = release(&policy, &mk_query(b"local"), &candidates, now).unwrap();
        prop_assert!(r_local.sends.is_empty());
        prop_assert_eq!(r_local.summary().withheld_local_only, 2);

        // Disclosing scope -> peer_ok released, peer_denied withheld as NotAuthorized.
        let r_open = release(&policy, &mk_query(b"open"), &candidates, now).unwrap();
        prop_assert_eq!(r_open.recipients(), BTreeSet::from([peer_ok]));
        prop_assert_eq!(r_open.withheld.get(&peer_denied), Some(&Withheld::NotAuthorized));
        let sum = r_open.summary();
        prop_assert_eq!(sum.released_count, 1);
        prop_assert_eq!(sum.withheld_not_authorized, 1);
        prop_assert_eq!(sum.decision, Some(Decision::Accepted));
    }

    /// `release` clamps `retain_until` to `min(now + retention_secs, query.expires_at)`
    /// and includes optional fields (`Limit`, `Deadline`, `Origin`) strictly when configured.
    #[test]
    fn release_clamps_retain_until_and_filters_optional_fields(
        peer in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 10u64..500,
        retention_secs in 1u64..1_000,
        inc_limit in any::<bool>(),
        inc_deadline in any::<bool>(),
        inc_origin in any::<bool>(),
        query_limit in prop::option::of(1u32..100),
    ) {
        let mut fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        if inc_limit {
            fields.insert(Field::Limit);
        }
        if inc_deadline {
            fields.insert(Field::Deadline);
        }
        if inc_origin {
            fields.insert(Field::Origin);
        }
        let decision = if inc_limit && inc_deadline && inc_origin {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: fields.clone(),
                retention_secs,
                relay: false,
                decision,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let expires_at = now + ttl;
        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: b"s".to_vec(),
            terms: b"terms".to_vec(),
            limit: query_limit,
            expires_at,
        };

        let rel = release(&policy, &query, &[peer], now).unwrap();
        let disc = rel.sends.get(&peer).unwrap();
        prop_assert_eq!(disc.retain_until, now.saturating_add(retention_secs).min(expires_at));
        prop_assert_eq!(disc.limit, if inc_limit { query_limit } else { None });
        prop_assert_eq!(disc.deadline, if inc_deadline { Some(expires_at) } else { None });
        prop_assert_eq!(disc.origin, if inc_origin { Some(origin) } else { None });
        prop_assert!(disc.fields().is_subset(&fields));
    }

    /// `Gate` only sends exact released disclosures before expiry, rejects
    /// unreleased peers and tampered disclosures, and prunes expired releases
    /// while preserving the send log.
    #[test]
    fn gate_send_enforces_exact_release_expiry_and_pruning(
        peer_ok in any::<[u8; 32]>(),
        peer_other in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 10u64..500,
    ) {
        prop_assume!(peer_ok != peer_other);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"s".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_ok]),
                fields: all_fields(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let expires_at = now + ttl;
        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: b"s".to_vec(),
            terms: b"hello".to_vec(),
            limit: Some(10),
            expires_at,
        };
        let rel = release(&policy, &query, &[peer_ok], now).unwrap();
        let disc = rel.sends.get(&peer_ok).unwrap().clone();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        // Unreleased peer -> NotReleased.
        prop_assert_eq!(gate.send(peer_other, &disc, now), Err(GateError::NotReleased));

        // Mutated disclosure -> Mismatch.
        let mut tampered = disc.clone();
        tampered.terms.push(b'!');
        prop_assert_eq!(gate.send(peer_ok, &tampered, now), Err(GateError::Mismatch));

        // Expired send -> Expired.
        prop_assert_eq!(gate.send(peer_ok, &disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.sent().is_empty());

        // Exact disclosure before expiry succeeds and records send.
        prop_assert_eq!(gate.send(peer_ok, &disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        let snap = gate.snapshot_at(expires_at);
        prop_assert_eq!(snap.active_releases_at, 0);
        prop_assert_eq!(snap.expired_releases_at, 1);
        prop_assert_eq!(snap.total_sent, 1);
        prop_assert_eq!(snap.distinct_recipients_sent, 1);

        // Prune removes expired held release but keeps send audit log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }

    /// `PrivacyPolicy::snapshot` accurately counts local-only, accepted, mitigated,
    /// and relay-enabled scopes along with the maximum configured retention.
    #[test]
    fn privacy_policy_snapshot_aggregates_scope_counts_and_max_retention(
        peer in any::<[u8; 32]>(),
        ret_a in 1u64..10_000,
        ret_b in 1u64..10_000,
    ) {
        let mut scopes = BTreeMap::new();
        scopes.insert(b"s-local".to_vec(), ScopePolicy::LocalOnly);
        scopes.insert(
            b"s-acc".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: all_fields(),
                retention_secs: ret_a,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        scopes.insert(
            b"s-mit".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer]),
                fields: BTreeSet::from([Field::Terms, Field::Scope]),
                retention_secs: ret_b,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, 3);
        prop_assert_eq!(snap.local_only_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 2);
        prop_assert_eq!(snap.accepted_scopes, 1);
        prop_assert_eq!(snap.mitigated_scopes, 1);
        prop_assert_eq!(snap.relay_enabled_scopes, 1);
        prop_assert_eq!(snap.max_retention_secs, Some(ret_a.max(ret_b)));
    }
}
