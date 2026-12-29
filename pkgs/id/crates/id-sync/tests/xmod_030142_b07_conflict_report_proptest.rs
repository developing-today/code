//! Property-based invariant tests for `id_sync::federation::slices::b07_conflict_report`.
//!
//! Refs #10248, #9110, #12279.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    AuditEntry, ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy,
    VERSION_DOMAIN, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_store(
    seed: [u8; 32],
    retain_for: u64,
) -> (ConflictStore, SigningKey) {
    let sk = SigningKey::from_bytes(&seed);
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: BTreeSet::from(["main".to_owned()]),
    };
    let store = ConflictStore::new(
        vec![auth],
        FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for },
    );
    (store, sk)
}

fn id_from_u8(tag: u8) -> [u8; 32] {
    [tag; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_version_header_encode_decode_canonical_roundtrip(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded);
        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let canonical = VersionHeader {
            object_id,
            resolves,
            parents: expected_parents,
            body,
        };
        prop_assert_eq!(decoded.as_ref(), Some(&canonical));
        if let Some(d) = decoded {
            prop_assert_eq!(d.encode(), encoded);
        }
    }

    #[test]
    fn prop_version_header_decode_rejects_bad_tag_truncation_and_unsorted_parents(
        object_id in any::<[u8; 32]>(),
        bad_tag in 2u8..=255u8,
        p_a in any::<[u8; 32]>(),
        p_b in any::<[u8; 32]>(),
    ) {
        // Wrong domain prefix
        let mut wrong_domain = b"id-sync/wrong/v1".to_vec();
        wrong_domain.extend_from_slice(&object_id);
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Unknown resolves tag
        let mut bad_tag_buf = VERSION_DOMAIN.to_vec();
        bad_tag_buf.extend_from_slice(&object_id);
        bad_tag_buf.push(bad_tag);
        bad_tag_buf.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&bad_tag_buf), None);

        // Truncated parent list (claims 2 parents, supplies 1)
        let mut trunc = VERSION_DOMAIN.to_vec();
        trunc.extend_from_slice(&object_id);
        trunc.push(0);
        trunc.extend_from_slice(&2u32.to_be_bytes());
        trunc.extend_from_slice(&p_a);
        prop_assert_eq!(VersionHeader::decode(&trunc), None);

        // Duplicate or descending parents rejected
        let (hi, lo) = if p_a >= p_b { (p_a, p_b) } else { (p_b, p_a) };
        let mut non_asc = VERSION_DOMAIN.to_vec();
        non_asc.extend_from_slice(&object_id);
        non_asc.push(0);
        non_asc.extend_from_slice(&2u32.to_be_bytes());
        non_asc.extend_from_slice(&hi);
        non_asc.extend_from_slice(&lo);
        prop_assert_eq!(VersionHeader::decode(&non_asc), None);
    }

    #[test]
    fn prop_conflict_key_is_order_and_duplicate_invariant(
        mut ids in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    ) {
        let k1 = conflict_key(&ids);
        ids.reverse();
        let k2 = conflict_key(&ids);
        prop_assert_eq!(k1, k2);

        if let Some(&first) = ids.first() {
            ids.push(first);
            let k3 = conflict_key(&ids);
            prop_assert_eq!(k1, k3);
        }
    }

    #[test]
    fn prop_policy_digest_is_signer_order_invariant(
        signer_specs in prop::collection::vec(
            (
                "[a-z]{1,8}",
                any::<[u8; 32]>(),
                prop::collection::btree_set("[a-z]{1,6}", 1..=3),
            ),
            0..=5
        ),
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=1_000u64,
        retain_for in 0u64..=100_000u64,
    ) {
        let mut signers: Vec<SignerAuthorization> = signer_specs
            .into_iter()
            .map(|(identity, verifying_key, scopes)| SignerAuthorization {
                identity,
                verifying_key,
                scopes,
            })
            .collect();
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&signers, freshness, retention);
        signers.reverse();
        let d2 = policy_digest(&signers, freshness, retention);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn prop_divergence_report_first_and_explicit_resolution_lifecycle(
        seed in any::<[u8; 32]>(),
        obj_tag in 1u8..=50u8,
        body_base in prop::collection::vec(any::<u8>(), 0..=16),
        body_left in prop::collection::vec(any::<u8>(), 0..=16),
        body_right in prop::collection::vec(any::<u8>(), 0..=16),
        body_merge in prop::collection::vec(any::<u8>(), 0..=16),
        retain_for in 10u64..=500u64,
    ) {
        let (mut store, sk) = make_store(seed, retain_for);
        let obj = id_from_u8(obj_tag);
        let ev_base = id_from_u8(101);
        let ev_left = id_from_u8(102);
        let ev_right = id_from_u8(103);
        let ev_bad_merge = id_from_u8(104);
        let ev_merge = id_from_u8(105);

        // 1. Base version -> Applied, 1 head, not diverged
        let p_base = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![],
            body: body_base,
        }
        .encode();
        let e_base = sign_envelope(&sk, "alice", "main", &p_base, ev_base, 100);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_base, "local", 100),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(store.heads(&obj), vec![ev_base]);
        prop_assert!(!store.is_diverged(&obj));

        // 2. Left branch -> Applied, 1 head
        let p_left = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![ev_base],
            body: body_left,
        }
        .encode();
        let e_left = sign_envelope(&sk, "alice", "main", &p_left, ev_left, 101);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_left, "peer-a", 101),
            Ok(IngestOutcome::Applied)
        );

        // 3. Concurrent right branch -> Conflict report created
        let p_right = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![ev_base],
            body: body_right,
        }
        .encode();
        let e_right = sign_envelope(&sk, "alice", "main", &p_right, ev_right, 102);
        let conflict_res = store.ingest(IngressPath::Remote, &e_right, "peer-b", 102);
        let report_id = match conflict_res {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                prop_assert!(false, "expected Conflict, got {:?}", other);
                return Ok(());
            }
        };

        prop_assert!(store.is_diverged(&obj));
        prop_assert_eq!(store.open_report(&obj), Some(report_id));
        prop_assert_eq!(store.heads(&obj), vec![ev_left, ev_right]);
        prop_assert_eq!(store.open_report_count(), 1);

        let ckey = conflict_key(&[ev_left, ev_right]);
        if let Some(stored) = store.report(&report_id) {
            prop_assert_eq!(stored.status, ReportStatus::Open);
            prop_assert_eq!(&stored.report.base, &vec![ev_base]);
            prop_assert_eq!(stored.report.conflict_key(), ckey);
            prop_assert_eq!(stored.report.resolution_parents(), vec![ev_left, ev_right]);
            prop_assert_eq!(stored.report.report_id(), report_id);
        } else {
            prop_assert!(false, "missing stored conflict report");
        }

        // Open reports are never dropped by expire() even far in the future
        prop_assert_eq!(store.expire(102u64.saturating_add(retain_for).saturating_add(1)), 0);
        prop_assert!(store.report(&report_id).is_some());

        // 4. Silent merge without resolves key -> ResolutionRequired
        let p_bad_merge = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![ev_left, ev_right],
            body: body_merge.clone(),
        }
        .encode();
        let e_bad_merge = sign_envelope(&sk, "alice", "main", &p_bad_merge, ev_bad_merge, 103);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_bad_merge, "local", 103),
            Err(IngestError::ResolutionRequired { key: ckey })
        );

        // 5. Explicit merge naming ckey -> Resolved
        let p_merge = VersionHeader {
            object_id: obj,
            resolves: Some(ckey),
            parents: vec![ev_left, ev_right],
            body: body_merge,
        }
        .encode();
        let e_merge = sign_envelope(&sk, "alice", "main", &p_merge, ev_merge, 104);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_merge, "local", 104),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj));
        prop_assert_eq!(store.heads(&obj), vec![ev_merge]);
        prop_assert_eq!(store.open_report_count(), 0);

        if let Some(stored) = store.report(&report_id) {
            prop_assert_eq!(
                stored.status,
                ReportStatus::Resolved {
                    by: ev_merge,
                    at: 104,
                }
            );
        }

        // Closed report expires at or after detected_at + retain_for
        let expiry_time = 102u64.saturating_add(retain_for);
        prop_assert_eq!(store.expire(expiry_time.saturating_sub(1)), 0);
        prop_assert_eq!(store.expire(expiry_time), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn prop_out_of_order_child_is_held_and_drained_on_parent_arrival(
        seed in any::<[u8; 32]>(),
        obj_tag in 1u8..=50u8,
        other_obj_tag in 51u8..=100u8,
    ) {
        let (mut store, sk) = make_store(seed, 300);
        let obj = id_from_u8(obj_tag);
        let other_obj = id_from_u8(other_obj_tag);
        let ev_parent = id_from_u8(201);
        let ev_child = id_from_u8(202);
        let ev_other = id_from_u8(203);

        // Child arrives before parent -> Held
        let p_child = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![ev_parent],
            body: b"child".to_vec(),
        }
        .encode();
        let e_child = sign_envelope(&sk, "alice", "main", &p_child, ev_child, 100);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_child, "peer", 100),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&ev_child));
        prop_assert_eq!(store.held_count(), 1);
        prop_assert!(store.heads(&obj).is_empty());

        // Unrelated object applies independently while ev_child is held
        let p_other = VersionHeader {
            object_id: other_obj,
            resolves: None,
            parents: vec![],
            body: b"other".to_vec(),
        }
        .encode();
        let e_other = sign_envelope(&sk, "alice", "main", &p_other, ev_other, 101);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_other, "local", 101),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(store.heads(&other_obj), vec![ev_other]);

        // Parent arrives -> parent applied AND held child automatically drained
        let p_parent = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![],
            body: b"parent".to_vec(),
        }
        .encode();
        let e_parent = sign_envelope(&sk, "alice", "main", &p_parent, ev_parent, 102);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_parent, "peer", 102),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&ev_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj), vec![ev_child]);
        prop_assert!(store.audit().contains(&AuditEntry::Held {
            object_id: obj,
            event_id: ev_child,
        }), "expected the asserted condition to hold");
        prop_assert!(store.audit().contains(&AuditEntry::Recorded {
            object_id: obj,
            event_id: ev_child,
        }), "expected the asserted condition to hold");
    }

    #[test]
    fn prop_foreign_parent_self_parent_and_not_a_resolution_are_refused(
        seed in any::<[u8; 32]>(),
        fake_key in any::<[u8; 32]>(),
    ) {
        let (mut store, sk) = make_store(seed, 300);
        let obj_a = id_from_u8(1);
        let obj_b = id_from_u8(2);
        let ev_a = id_from_u8(10);
        let ev_self = id_from_u8(11);
        let ev_foreign = id_from_u8(12);
        let ev_bad_res = id_from_u8(13);

        // Seed obj_a with ev_a
        let p_a = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![],
            body: b"a".to_vec(),
        }
        .encode();
        let e_a = sign_envelope(&sk, "alice", "main", &p_a, ev_a, 100);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_a, "local", 100),
            Ok(IngestOutcome::Applied)
        );

        // Self-parent -> MalformedVersion
        let p_self = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![ev_self],
            body: b"self".to_vec(),
        }
        .encode();
        let e_self = sign_envelope(&sk, "alice", "main", &p_self, ev_self, 101);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_self, "local", 101),
            Err(IngestError::MalformedVersion)
        );

        // Foreign parent (obj_b referencing ev_a from obj_a) -> ForeignParent
        let p_foreign = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![ev_a],
            body: b"foreign".to_vec(),
        }
        .encode();
        let e_foreign = sign_envelope(&sk, "alice", "main", &p_foreign, ev_foreign, 102);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_foreign, "local", 102),
            Err(IngestError::ForeignParent(ev_a))
        );

        // Single-parent version naming a conflict key -> NotAResolution
        let p_bad_res = VersionHeader {
            object_id: obj_a,
            resolves: Some(fake_key),
            parents: vec![ev_a],
            body: b"bad-res".to_vec(),
        }
        .encode();
        let e_bad_res = sign_envelope(&sk, "alice", "main", &p_bad_res, ev_bad_res, 103);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_bad_res, "local", 103),
            Err(IngestError::NotAResolution { named: fake_key })
        );
    }
}
