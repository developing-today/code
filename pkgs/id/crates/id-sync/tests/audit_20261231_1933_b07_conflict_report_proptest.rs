//! Property-based audit tests for `id_sync::federation::slices::b07_conflict_report`
//! (Crate Audit 1A `id-sync`, Run `20261231-1933`; `Refs #4406`, `Refs #25105`).
//!
//! Covers `VersionHeader` canonical encode/decode and malformed-wire refusal,
//! order/duplicate-invariant `conflict_key` and `policy_digest`, report-first
//! divergence with no-silent-merge enforcement and explicit resolution,
//! out-of-order parent holding/draining and foreign-parent refusal, and
//! retention expiry invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VERSION_DOMAIN,
    VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_auth(identity: &str, sk: &SigningKey, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes,
    }
}

fn nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("non-zero id", |id| *id != [0u8; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn version_header_encode_decode_canonical_parents_and_rejects_malformed(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=5),
        body in prop::collection::vec(any::<u8>(), 0..=96),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).unwrap();
        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Wrong domain fails decode.
        let mut wrong_domain = encoded.clone();
        wrong_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Unknown resolves tag (2) fails decode.
        let mut bad_tag = VERSION_DOMAIN.to_vec();
        bad_tag.extend_from_slice(&object_id);
        bad_tag.push(2);
        bad_tag.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&bad_tag), None);

        // Duplicate/unsorted parents fail strict ascending check.
        let mut dup_parents = VERSION_DOMAIN.to_vec();
        dup_parents.extend_from_slice(&object_id);
        dup_parents.push(0);
        dup_parents.extend_from_slice(&2u32.to_be_bytes());
        dup_parents.extend_from_slice(&[9u8; 32]);
        dup_parents.extend_from_slice(&[9u8; 32]);
        prop_assert_eq!(VersionHeader::decode(&dup_parents), None);
    }

    #[test]
    fn conflict_key_and_policy_digest_are_permutation_invariant(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        c in any::<[u8; 32]>(),
        seed_1 in any::<[u8; 32]>(),
        seed_2 in any::<[u8; 32]>(),
        max_age in 10u64..10_000,
        retain_for in 10u64..10_000,
    ) {
        prop_assume!(a != b && b != c && a != c);
        prop_assume!(seed_1 != seed_2);

        let k_abc = conflict_key(&[a, b, c]);
        let k_cba_dup = conflict_key(&[c, b, a, b, c]);
        prop_assert_eq!(k_abc, k_cba_dup);
        prop_assert_ne!(k_abc, conflict_key(&[a, b]));

        let sk1 = SigningKey::from_bytes(&seed_1);
        let sk2 = SigningKey::from_bytes(&seed_2);
        let s1 = make_auth("alice", &sk1, "sync");
        let s2 = make_auth("bob", &sk2, "sync");
        let fw = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        let ret = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[s1.clone(), s2.clone()], fw, ret);
        let d2 = policy_digest(&[s2.clone(), s1.clone()], fw, ret);
        prop_assert_eq!(d1, d2);

        let d_diff = policy_digest(
            &[s1, s2],
            fw,
            RetentionPolicy {
                retain_for: retain_for + 1,
            },
        );
        prop_assert_ne!(d1, d_diff);
    }

    #[test]
    fn divergence_report_first_no_silent_merge_and_explicit_resolution(
        seed in any::<[u8; 32]>(),
        obj in nonzero_id(),
        e_base in nonzero_id(),
        e_left in nonzero_id(),
        e_right in nonzero_id(),
        e_bad_silent in nonzero_id(),
        e_bad_wrong in nonzero_id(),
        e_bad_single in nonzero_id(),
        e_resolve in nonzero_id(),
        now in 1_000u64..50_000,
    ) {
        let mut uniq = BTreeSet::new();
        for id in [e_base, e_left, e_right, e_bad_silent, e_bad_wrong, e_bad_single, e_resolve] {
            uniq.insert(id);
        }
        prop_assume!(uniq.len() == 7);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = ConflictStore::new(
            vec![make_auth("alice", &sk, "sync")],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
            RetentionPolicy { retain_for: 100 },
        );

        // 1. Base version -> Applied.
        let p_base = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![],
            body: b"base".to_vec(),
        }
        .encode();
        let env_base = sign_envelope(&sk, "alice", "sync", &p_base, e_base, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_base, "local", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj));

        // 2. Two concurrent children of base -> second triggers Conflict(report_id).
        let p_left = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![e_base],
            body: b"left".to_vec(),
        }
        .encode();
        let env_left = sign_envelope(&sk, "alice", "sync", &p_left, e_left, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_left, "peer-l", now),
            Ok(IngestOutcome::Applied)
        );

        let p_right = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![e_base],
            body: b"right".to_vec(),
        }
        .encode();
        let env_right = sign_envelope(&sk, "alice", "sync", &p_right, e_right, now);
        let report_id = match store.ingest(IngressPath::Remote, &env_right, "peer-r", now) {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => return Err(TestCaseError::fail(format!("expected Conflict, got {other:?}"))),
        };
        prop_assert!(store.is_diverged(&obj));
        prop_assert_eq!(store.open_report(&obj), Some(report_id));
        prop_assert_eq!(store.open_report_count(), 1);

        let stored = store.report(&report_id).unwrap();
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(stored.report.base.as_slice(), &[e_base]);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(expected_key, conflict_key(&[e_left, e_right]));

        // 3. Silent merge (resolves: None) fails with ResolutionRequired.
        let p_silent = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![e_left, e_right],
            body: b"silent".to_vec(),
        }
        .encode();
        let env_silent = sign_envelope(&sk, "alice", "sync", &p_silent, e_bad_silent, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_silent, "local", now),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // 4. Wrong conflict key fails with NotAResolution.
        let mut wrong_key = expected_key;
        wrong_key[0] ^= 0x01;
        let p_wrong = VersionHeader {
            object_id: obj,
            resolves: Some(wrong_key),
            parents: vec![e_left, e_right],
            body: b"wrong".to_vec(),
        }
        .encode();
        let env_wrong = sign_envelope(&sk, "alice", "sync", &p_wrong, e_bad_wrong, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_wrong, "local", now),
            Err(IngestError::NotAResolution { named: wrong_key })
        );

        // 5. Single parent naming resolves fails with NotAResolution.
        let p_single = VersionHeader {
            object_id: obj,
            resolves: Some(expected_key),
            parents: vec![e_left],
            body: b"single".to_vec(),
        }
        .encode();
        let env_single = sign_envelope(&sk, "alice", "sync", &p_single, e_bad_single, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_single, "local", now),
            Err(IngestError::NotAResolution { named: expected_key })
        );

        // 6. Explicit resolution naming expected_key resolves the report and collapses heads.
        let p_res = VersionHeader {
            object_id: obj,
            resolves: Some(expected_key),
            parents: vec![e_left, e_right],
            body: b"resolved".to_vec(),
        }
        .encode();
        let env_res = sign_envelope(&sk, "alice", "sync", &p_res, e_resolve, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_res, "local", now),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj));
        prop_assert_eq!(store.heads(&obj), vec![e_resolve]);
        prop_assert_eq!(
            store.report(&report_id).unwrap().status,
            ReportStatus::Resolved {
                by: e_resolve,
                at: now,
            }
        );
    }

    #[test]
    fn held_version_drains_on_parent_arrival_and_foreign_parent_rejected(
        seed in any::<[u8; 32]>(),
        obj_a in nonzero_id(),
        obj_b in nonzero_id(),
        e_parent in nonzero_id(),
        e_child in nonzero_id(),
        e_foreign in nonzero_id(),
        now in 1_000u64..50_000,
    ) {
        prop_assume!(obj_a != obj_b);
        prop_assume!(e_parent != e_child && e_child != e_foreign && e_parent != e_foreign);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = ConflictStore::new(
            vec![make_auth("alice", &sk, "sync")],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
            RetentionPolicy { retain_for: 100 },
        );

        // Child arrives before parent -> Held.
        let p_child = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_parent],
            body: b"child".to_vec(),
        }
        .encode();
        let env_child = sign_envelope(&sk, "alice", "sync", &p_child, e_child, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_child, "peer", now),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 1);

        // Parent arrives -> drains held child automatically.
        let p_parent = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![],
            body: b"parent".to_vec(),
        }
        .encode();
        let env_parent = sign_envelope(&sk, "alice", "sync", &p_parent, e_parent, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_parent, "peer", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj_a), vec![e_child]);

        // Referencing e_parent from obj_b fails with ForeignParent.
        let p_foreign = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![e_parent],
            body: b"foreign".to_vec(),
        }
        .encode();
        let env_foreign = sign_envelope(&sk, "alice", "sync", &p_foreign, e_foreign, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_foreign, "local", now),
            Err(IngestError::ForeignParent(e_parent))
        );
    }

    #[test]
    fn expire_preserves_open_reports_and_drops_expired_closed_reports(
        seed in any::<[u8; 32]>(),
        obj in nonzero_id(),
        e1 in nonzero_id(),
        e2 in nonzero_id(),
        e_res in nonzero_id(),
        now in 1_000u64..50_000,
        retain_for in 10u64..500,
    ) {
        prop_assume!(e1 != e2 && e2 != e_res && e1 != e_res);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = ConflictStore::new(
            vec![make_auth("alice", &sk, "sync")],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
            RetentionPolicy { retain_for },
        );

        let p1 = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![],
            body: b"v1".to_vec(),
        }
        .encode();
        let p2 = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![],
            body: b"v2".to_vec(),
        }
        .encode();
        store
            .ingest(
                IngressPath::Local,
                &sign_envelope(&sk, "alice", "sync", &p1, e1, now),
                "a",
                now,
            )
            .unwrap();
        let rid = match store
            .ingest(
                IngressPath::Remote,
                &sign_envelope(&sk, "alice", "sync", &p2, e2, now),
                "b",
                now,
            )
            .unwrap()
        {
            IngestOutcome::Conflict(r) => r,
            other => return Err(TestCaseError::fail(format!("expected Conflict, got {other:?}"))),
        };

        // Open report is never dropped by expire even far past expires_at.
        prop_assert_eq!(store.expire(now + retain_for + 10_000), 0);
        prop_assert!(store.report(&rid).is_some());
        let sum_open = store.summary();
        prop_assert_eq!(sum_open.open_reports, 1);
        prop_assert_eq!(sum_open.diverged_objects, 1);
        prop_assert_eq!(sum_open.audit_entries, store.audit().len());

        // Resolve report, then verify expire drops it once now >= expires_at.
        let key = store.report(&rid).unwrap().report.conflict_key();
        let p_res = VersionHeader {
            object_id: obj,
            resolves: Some(key),
            parents: vec![e1, e2],
            body: b"merged".to_vec(),
        }
        .encode();
        store
            .ingest(
                IngressPath::Local,
                &sign_envelope(&sk, "alice", "sync", &p_res, e_res, now),
                "a",
                now,
            )
            .unwrap();
        prop_assert_eq!(store.expire(now + retain_for - 1), 0);
        prop_assert_eq!(store.expire(now + retain_for), 1);
        prop_assert!(store.report(&rid).is_none());
        prop_assert_eq!(store.summary().resolved_reports, 0);
    }
}
