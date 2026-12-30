//! Property-based audit suite for `id_sync::federation::slices::b18_query_privacy`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers `PrivacyPolicy` validation and error variants, `release` field
//! filtering, retention clamping, candidate deduplication and partitioning,
//! `LocalOnly` / unconfigured / expired fail-closed paths, `Gate` admit /
//! exact-match send / tamper / expiry / prune invariants, and observability
//! snapshots (`PrivacyPolicySnapshot`, `ReleaseSummary`, `GateSnapshot`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn arb_peer() -> impl Strategy<Value = [u8; 32]> {
    prop::sample::select((0u8..12u8).collect::<Vec<_>>()).prop_map(|tag| {
        let mut out = [0u8; 32];
        out[0] = tag;
        out[31] = tag.wrapping_mul(29);
        out
    })
}

fn arb_valid_disclose() -> impl Strategy<Value = Disclose> {
    (
        prop::collection::btree_set(arb_peer(), 1..=6),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        1u64..=MAX_RETENTION_SECS,
        any::<bool>(),
    )
        .prop_map(
            |(recipients, inc_limit, inc_deadline, inc_origin, retention_secs, want_relay)| {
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
                let relay = want_relay && inc_origin;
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
            },
        )
}

proptest! {
    #[test]
    fn release_partitions_candidates_filters_fields_and_clamps_retention(
        disclose in arb_valid_disclose(),
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        terms in prop::collection::vec(any::<u8>(), 1..=32),
        candidates in prop::collection::vec(arb_peer(), 0..=10),
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        limit in prop::option::of(1u32..=1000u32),
        now in 0u64..=1_000_000u64,
        ttl in 1u64..=1_000_000u64,
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose.clone()));
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let snap = policy.snapshot();
        prop_assert_eq!(snap.configured_scopes, 1);
        prop_assert_eq!(snap.disclosing_scopes, 1);
        prop_assert_eq!(snap.local_only_scopes, 0);
        prop_assert_eq!(snap.max_retention_secs, Some(disclose.retention_secs));

        let query = Query {
            request_id: RequestId(req_id),
            origin,
            scope: scope.clone(),
            terms: terms.clone(),
            limit,
            expires_at,
        };

        let rel = release(&policy, &query, &candidates, now).unwrap();
        let unique_candidates: BTreeSet<[u8; 32]> = candidates.iter().copied().collect();

        // Sends and withheld form an exact disjoint partition of unique candidates.
        let send_keys: BTreeSet<[u8; 32]> = rel.sends.keys().copied().collect();
        let withheld_keys: BTreeSet<[u8; 32]> = rel.withheld.keys().copied().collect();
        prop_assert!(send_keys.is_disjoint(&withheld_keys));
        prop_assert_eq!(send_keys.len() + withheld_keys.len(), unique_candidates.len());
        prop_assert_eq!(rel.recipients(), send_keys);
        prop_assert_eq!(rel.decision, Some(disclose.decision));

        let expected_retain = now
            .saturating_add(disclose.retention_secs)
            .min(query.expires_at);

        for (peer, disc) in &rel.sends {
            prop_assert!(disclose.recipients.contains(peer));
            prop_assert_eq!(disc.request_id, query.request_id);
            prop_assert_eq!(&disc.scope, &scope);
            prop_assert_eq!(&disc.terms, &terms);
            prop_assert_eq!(disc.retain_until, expected_retain);
            prop_assert_eq!(disc.relay, disclose.relay);

            // Disclosed fields are always a subset of policy fields and contain REQUIRED.
            let df = disc.fields();
            prop_assert!(df.is_subset(&disclose.fields));
            for req in Field::REQUIRED {
                prop_assert!(df.contains(&req));
            }
            if !disclose.fields.contains(&Field::Limit) {
                prop_assert_eq!(disc.limit, None);
            }
            if !disclose.fields.contains(&Field::Deadline) {
                prop_assert_eq!(disc.deadline, None);
            }
            if !disclose.fields.contains(&Field::Origin) {
                prop_assert_eq!(disc.origin, None);
            }
        }

        for (peer, reason) in &rel.withheld {
            prop_assert!(!disclose.recipients.contains(peer));
            prop_assert_eq!(*reason, Withheld::NotAuthorized);
        }

        let summary = rel.summary();
        prop_assert_eq!(summary.released_count, rel.sends.len());
        prop_assert_eq!(summary.withheld_count, rel.withheld.len());
        prop_assert_eq!(summary.withheld_not_authorized, rel.withheld.len());
        prop_assert_eq!(summary.withheld_local_only, 0);
        prop_assert_eq!(summary.withheld_unconfigured, 0);
        prop_assert_eq!(summary.decision, Some(disclose.decision));

        // At or after expires_at, release fails closed with Expired.
        prop_assert_eq!(
            release(&policy, &query, &candidates, expires_at),
            Err(ReleaseError::Expired)
        );
    }

    #[test]
    fn gate_enforces_exact_match_expiry_and_prune_preserves_sent_log(
        disclose in arb_valid_disclose(),
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        terms in prop::collection::vec(any::<u8>(), 1..=16),
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        now in 1u64..=100_000u64,
        ttl in 1u64..=10_000u64,
        unauthorized_peer in arb_peer(),
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose.clone()));
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let query = Query {
            request_id: RequestId(req_id),
            origin,
            scope,
            terms,
            limit: Some(10),
            expires_at,
        };

        let candidates: Vec<[u8; 32]> = disclose.recipients.iter().copied().collect();
        let rel = release(&policy, &query, &candidates, now).unwrap();

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), rel.sends.len());

        let (&first_peer, first_disc) = rel.sends.iter().next().unwrap();

        // Exact released disclosure sends cleanly while unexpired.
        prop_assert_eq!(gate.send(first_peer, first_disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(gate.sent()[0].peer, first_peer);
        prop_assert_eq!(&gate.sent()[0].fields, &first_disc.fields());

        // Tampering with the disclosure is rejected with Mismatch without recording a send.
        let mut tampered = first_disc.clone();
        tampered.terms.push(0xFF);
        prop_assert_eq!(gate.send(first_peer, &tampered, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.sent().len(), 1);

        // Unauthorized peer is rejected with NotReleased.
        if !rel.sends.contains_key(&unauthorized_peer) {
            prop_assert_eq!(
                gate.send(unauthorized_peer, first_disc, now),
                Err(GateError::NotReleased)
            );
        }

        // At expiry, send fails with Expired and snapshot classifies all held as expired.
        prop_assert_eq!(gate.send(first_peer, first_disc, expires_at), Err(GateError::Expired));
        let snap_exp = gate.snapshot_at(expires_at);
        prop_assert_eq!(snap_exp.held_releases, rel.sends.len());
        prop_assert_eq!(snap_exp.active_releases_at, 0);
        prop_assert_eq!(snap_exp.expired_releases_at, rel.sends.len());
        prop_assert_eq!(snap_exp.total_sent, 1);
        prop_assert_eq!(snap_exp.distinct_recipients_sent, 1);

        // Pruning at expiry clears held releases while retaining sent audit log.
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
        prop_assert_eq!(gate.sent().len(), 1);
    }
}

#[test]
fn policy_validation_error_paths_and_local_only_unconfigured_defaults() {
    let scope = b"sensitive".to_vec();
    let peer = [1u8; 32];
    let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

    // 1. NoRecipients
    let mut m = BTreeMap::new();
    m.insert(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::new(),
            fields: all_fields.clone(),
            retention_secs: 60,
            relay: false,
            decision: Decision::Accepted,
        }),
    );
    assert_eq!(
        PrivacyPolicy::new(m),
        Err(PolicyError::NoRecipients {
            scope: scope.clone()
        })
    );

    // 2. MissingRequired (Terms)
    let mut no_terms = all_fields.clone();
    no_terms.remove(&Field::Terms);
    let mut m = BTreeMap::new();
    m.insert(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: [peer].into(),
            fields: no_terms,
            retention_secs: 60,
            relay: false,
            decision: Decision::Mitigated,
        }),
    );
    assert_eq!(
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
            recipients: [peer].into(),
            fields: all_fields.clone(),
            retention_secs: 0,
            relay: false,
            decision: Decision::Accepted,
        }),
    );
    assert_eq!(
        PrivacyPolicy::new(m),
        Err(PolicyError::ZeroRetention {
            scope: scope.clone()
        })
    );

    // 4. RetentionAboveCeiling
    let mut m = BTreeMap::new();
    m.insert(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: [peer].into(),
            fields: all_fields.clone(),
            retention_secs: MAX_RETENTION_SECS + 1,
            relay: false,
            decision: Decision::Accepted,
        }),
    );
    assert_eq!(
        PrivacyPolicy::new(m),
        Err(PolicyError::RetentionAboveCeiling {
            scope: scope.clone()
        })
    );

    // 5. RelayNeedsOrigin
    let mut no_origin = all_fields.clone();
    no_origin.remove(&Field::Origin);
    let mut m = BTreeMap::new();
    m.insert(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: [peer].into(),
            fields: no_origin.clone(),
            retention_secs: 60,
            relay: true,
            decision: Decision::Mitigated,
        }),
    );
    assert_eq!(
        PrivacyPolicy::new(m),
        Err(PolicyError::RelayNeedsOrigin {
            scope: scope.clone()
        })
    );

    // 6. DecisionMismatch (Accepted while withholding; Mitigated while disclosing all)
    let mut m = BTreeMap::new();
    m.insert(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: [peer].into(),
            fields: no_origin,
            retention_secs: 60,
            relay: false,
            decision: Decision::Accepted,
        }),
    );
    assert_eq!(
        PrivacyPolicy::new(m),
        Err(PolicyError::DecisionMismatch {
            scope: scope.clone()
        })
    );

    let mut m = BTreeMap::new();
    m.insert(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: [peer].into(),
            fields: all_fields,
            retention_secs: 60,
            relay: false,
            decision: Decision::Mitigated,
        }),
    );
    assert_eq!(
        PrivacyPolicy::new(m),
        Err(PolicyError::DecisionMismatch {
            scope: scope.clone()
        })
    );

    // 7. LocalOnly and Unconfigured fail closed with zero sends.
    let mut m = BTreeMap::new();
    m.insert(scope.clone(), ScopePolicy::LocalOnly);
    let policy = PrivacyPolicy::new(m).unwrap();
    let q_local = Query {
        request_id: RequestId([2u8; 32]),
        origin: [3u8; 32],
        scope,
        terms: b"hello".to_vec(),
        limit: None,
        expires_at: 100,
    };
    let rel_local = release(&policy, &q_local, &[peer], 10).unwrap();
    assert!(rel_local.sends.is_empty());
    assert_eq!(rel_local.withheld.get(&peer), Some(&Withheld::LocalOnly));
    assert_eq!(rel_local.summary().withheld_local_only, 1);

    let q_unconf = Query {
        scope: b"unlisted".to_vec(),
        ..q_local
    };
    let rel_unconf = release(&policy, &q_unconf, &[peer], 10).unwrap();
    assert!(rel_unconf.sends.is_empty());
    assert_eq!(
        rel_unconf.withheld.get(&peer),
        Some(&Withheld::Unconfigured)
    );
    assert_eq!(rel_unconf.summary().withheld_unconfigured, 1);
}
