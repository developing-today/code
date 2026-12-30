//! Property-based audit tests for `id_sync::federation::slices::b07_conflict_report` (Run 194).
//!
//! Covers `VersionHeader` canonical encode/decode round-trips and negative decode
//! paths, `conflict_key` and `policy_digest` permutation invariance, and
//! `ConflictStore` report-first, resolution, held-drain, retention, and object
//! isolation invariants (Refs #10248, #12279, #4406, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    AuditEntry, ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy,
    VERSION_DOMAIN, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn make_signer(seed: [u8; 32], identity: &str, scope: &str) -> (SigningKey, SignerAuthorization) {
    let sk = SigningKey::from_bytes(&seed);
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes,
    };
    (sk, auth)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn prop_version_header_canonical_encode_decode_roundtrip(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        body in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).expect("canonical encode must decode");
        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        prop_assert_eq!(&decoded.object_id, &object_id);
        prop_assert_eq!(&decoded.resolves, &resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);
        prop_assert_eq!(&decoded.encode(), &encoded);
    }

    #[test]
    fn prop_version_header_decode_rejects_malformed_inputs(
        object_id in any::<[u8; 32]>(),
        parent_a in any::<[u8; 32]>(),
        parent_b in any::<[u8; 32]>(),
        bad_tag in 2u8..=u8::MAX,
        body in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        // 1. Unknown resolves tag is rejected.
        let mut bad_tag_buf = VERSION_DOMAIN.to_vec();
        bad_tag_buf.extend_from_slice(&object_id);
        bad_tag_buf.push(bad_tag);
        bad_tag_buf.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&bad_tag_buf), None);

        // 2. Wrong domain prefix is rejected.
        let valid = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![parent_a],
            body: body.clone(),
        }
        .encode();
        let mut wrong_domain = valid.clone();
        wrong_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // 3. Truncated header (before body) is rejected.
        let header_only_len = valid.len() - body.len();
        if header_only_len > 0 {
            prop_assert_eq!(VersionHeader::decode(&valid[..header_only_len - 1]), None);
        }

        // 4. Non-strictly-ascending (duplicate or descending) parents are rejected.
        let (hi, lo) = if parent_a >= parent_b {
            (parent_a, parent_b)
        } else {
            (parent_b, parent_a)
        };
        let mut bad_order = VERSION_DOMAIN.to_vec();
        bad_order.extend_from_slice(&object_id);
        bad_order.push(0u8);
        bad_order.extend_from_slice(&2u32.to_be_bytes());
        bad_order.extend_from_slice(&hi);
        bad_order.extend_from_slice(&lo);
        bad_order.extend_from_slice(&body);
        prop_assert_eq!(VersionHeader::decode(&bad_order), None);
    }

    #[test]
    fn prop_conflict_key_and_policy_digest_permutation_invariance(
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in 0u64..=10_000,
        max_future_skew in 0u64..=1_000,
        retain_for in 0u64..=10_000,
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        let key_fwd = conflict_key(&ids);
        prop_assert_eq!(key_fwd, conflict_key(&reversed));
        prop_assert_eq!(key_fwd, conflict_key(&duplicated));

        let (_, auth_a) = make_signer(seed_a, "alice", "scope-main");
        let (_, auth_b) = make_signer(seed_b, "bob", "scope-main");
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness, retention);
        let d2 = policy_digest(&[auth_b, auth_a], freshness, retention);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn prop_conflict_store_report_first_resolution_expiry_and_isolation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        obj_a_byte in 0u8..128,
        obj_b_byte in 128u8..=255,
        path_a in ingress_path_strategy(),
        path_b in ingress_path_strategy(),
        now in 1_000u64..=100_000,
        retain_for in 1u64..=5_000,
        body_a in prop::collection::vec(any::<u8>(), 1..=32),
        body_b in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(seed_a != seed_b);
        let scope = "world/main";
        let (sk_a, auth_a) = make_signer(seed_a, "alice", scope);
        let (sk_b, auth_b) = make_signer(seed_b, "bob", scope);

        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for };
        let mut store = ConflictStore::new(vec![auth_a, auth_b], freshness, retention);

        let obj_a = [obj_a_byte; 32];
        let obj_b = [obj_b_byte; 32];
        let e_root = [1u8; 32];
        let e_left = [2u8; 32];
        let e_right = [3u8; 32];
        let e_other = [4u8; 32];
        let e_bad_merge = [5u8; 32];
        let e_wrong_key = [6u8; 32];
        let e_resolve = [7u8; 32];
        let e_unsigned = [8u8; 32];

        // Unsigned envelope is refused at the ingest gate.
        let p_root = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: b"root".to_vec(),
        }
        .encode();
        let mut unsigned_env = sign_envelope(&sk_a, "alice", scope, &p_root, e_unsigned, now);
        unsigned_env.signature = None;
        prop_assert_eq!(
            store.ingest(path_a, &unsigned_env, "peer-a", now),
            Err(IngestError::Rejected(RejectReason::Unsigned))
        );

        // Apply root on obj_a.
        let env_root = sign_envelope(&sk_a, "alice", scope, &p_root, e_root, now);
        prop_assert_eq!(
            store.ingest(path_a, &env_root, "peer-a", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.heads(&obj_a), vec![e_root]);

        // Two concurrent children of e_root produce a ConflictReport (Report First).
        let p_left = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_root],
            body: body_a,
        }
        .encode();
        let env_left = sign_envelope(&sk_a, "alice", scope, &p_left, e_left, now);
        prop_assert_eq!(
            store.ingest(path_a, &env_left, "peer-a", now),
            Ok(IngestOutcome::Applied)
        );

        let p_right = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_root],
            body: body_b,
        }
        .encode();
        let env_right = sign_envelope(&sk_b, "bob", scope, &p_right, e_right, now);
        let outcome = store.ingest(path_b, &env_right, "peer-b", now);
        let report_id = match outcome {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Conflict, got {other:?}"
                )));
            }
        };

        prop_assert!(store.is_diverged(&obj_a));
        prop_assert_eq!(store.open_report(&obj_a), Some(report_id));
        prop_assert_eq!(store.heads(&obj_a), vec![e_left, e_right]);
        prop_assert_eq!(store.open_report_count(), 1);

        let stored = store.report(&report_id).expect("open report must exist");
        prop_assert_eq!(&stored.status, &ReportStatus::Open);
        prop_assert_eq!(stored.report.report_id(), report_id);
        prop_assert_eq!(&stored.report.base, &vec![e_root]);
        let expected_key = conflict_key(&[e_left, e_right]);
        prop_assert_eq!(stored.report.conflict_key(), expected_key);
        let report_expires_at = stored.report.expires_at;
        prop_assert_eq!(report_expires_at, now.saturating_add(retain_for));

        // Open report must never be expired regardless of clock.
        prop_assert_eq!(store.expire(u64::MAX), 0);
        prop_assert!(store.report(&report_id).is_some());

        // Rule 2: silent merge without conflict key is refused.
        let p_bad_merge = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_left, e_right],
            body: b"silent-merge".to_vec(),
        }
        .encode();
        let env_bad_merge = sign_envelope(&sk_a, "alice", scope, &p_bad_merge, e_bad_merge, now);
        prop_assert_eq!(
            store.ingest(path_a, &env_bad_merge, "peer-a", now),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // Rule 2: merge naming wrong conflict key is refused.
        let wrong_key = [0xAA; 32];
        prop_assume!(wrong_key != expected_key);
        let p_wrong_key = VersionHeader {
            object_id: obj_a,
            resolves: Some(wrong_key),
            parents: vec![e_left, e_right],
            body: b"wrong-key".to_vec(),
        }
        .encode();
        let env_wrong_key = sign_envelope(&sk_a, "alice", scope, &p_wrong_key, e_wrong_key, now);
        prop_assert_eq!(
            store.ingest(path_a, &env_wrong_key, "peer-a", now),
            Err(IngestError::NotAResolution { named: wrong_key })
        );

        // Rule 4: unrelated object sync continues unimpeded.
        let p_other = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: Vec::new(),
            body: b"unrelated".to_vec(),
        }
        .encode();
        let env_other = sign_envelope(&sk_b, "bob", scope, &p_other, e_other, now);
        prop_assert_eq!(
            store.ingest(path_b, &env_other, "peer-b", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_b));
        prop_assert!(store.is_diverged(&obj_a));

        // Explicit resolution collapses heads and marks report Resolved.
        let p_resolve = VersionHeader {
            object_id: obj_a,
            resolves: Some(expected_key),
            parents: vec![e_left, e_right],
            body: b"resolved".to_vec(),
        }
        .encode();
        let env_resolve = sign_envelope(&sk_a, "alice", scope, &p_resolve, e_resolve, now);
        prop_assert_eq!(
            store.ingest(path_a, &env_resolve, "peer-a", now),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.heads(&obj_a), vec![e_resolve]);
        prop_assert_eq!(store.open_report_count(), 0);
        prop_assert_eq!(
            store.report(&report_id).expect("resolved report retained").status,
            ReportStatus::Resolved {
                by: e_resolve,
                at: now,
            }
        );

        let summary = store.summary();
        prop_assert_eq!(summary.versions, 5);
        prop_assert_eq!(summary.tracked_objects, 2);
        prop_assert_eq!(summary.diverged_objects, 0);
        prop_assert_eq!(summary.open_reports, 0);
        prop_assert_eq!(summary.resolved_reports, 1);
        let expected_entry_0 = &AuditEntry::ReportCreated {
            object_id: obj_a,
            report_id,
            supersedes: None,
        };
        prop_assert!(store.audit().contains(&expected_entry_0));
        let expected_entry_1 = &AuditEntry::Resolved {
            object_id: obj_a,
            report_id,
            by: e_resolve,
        };
        prop_assert!(store.audit().contains(&expected_entry_1));

        // Once closed, expire at report_expires_at drops the report.
        prop_assert_eq!(store.expire(report_expires_at), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn prop_conflict_store_held_drain_and_parent_validation(
        seed in any::<[u8; 32]>(),
        obj_a_byte in 0u8..128,
        obj_b_byte in 128u8..=255,
        now in 1_000u64..=100_000,
    ) {
        let scope = "world/main";
        let (sk, auth) = make_signer(seed, "alice", scope);
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for: 300 };
        let mut store = ConflictStore::new(vec![auth], freshness, retention);

        let obj_a = [obj_a_byte; 32];
        let obj_b = [obj_b_byte; 32];
        let e_parent = [10u8; 32];
        let e_child = [11u8; 32];
        let e_self = [12u8; 32];
        let e_foreign = [13u8; 32];

        // Child arriving before parent is held.
        let p_child = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_parent],
            body: b"child".to_vec(),
        }
        .encode();
        let env_child = sign_envelope(&sk, "alice", scope, &p_child, e_child, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_child, "peer-r", now),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 1);
        let expected_entry_2 = &AuditEntry::Held {
            object_id: obj_a,
            event_id: e_child,
        };
        prop_assert!(store.audit().contains(&expected_entry_2));

        // Parent arrival drains held child cleanly.
        let p_parent = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: b"parent".to_vec(),
        }
        .encode();
        let env_parent = sign_envelope(&sk, "alice", scope, &p_parent, e_parent, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_parent, "local", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj_a), vec![e_child]);

        // Self-parent is rejected as MalformedVersion.
        let p_self = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_self],
            body: b"self".to_vec(),
        }
        .encode();
        let env_self = sign_envelope(&sk, "alice", scope, &p_self, e_self, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_self, "local", now),
            Err(IngestError::MalformedVersion)
        );

        // Parent owned by obj_a referenced by obj_b is rejected as ForeignParent.
        let p_foreign = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![e_parent],
            body: b"foreign".to_vec(),
        }
        .encode();
        let env_foreign = sign_envelope(&sk, "alice", scope, &p_foreign, e_foreign, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Hosted, &env_foreign, "hosted", now),
            Err(IngestError::ForeignParent(e_parent))
        );
    }
}
