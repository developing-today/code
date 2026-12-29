#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
    key: &SigningKey,
    scope: &str,
    retain_for: u64,
) -> ConflictStore {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    };
    ConflictStore::new(
        vec![auth],
        FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn version_header_encode_decode_canonical_dedup_and_sort(
        object_id in any::<[u8; 32]>(),
        resolves in any::<Option<[u8; 32]>>(),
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
    }

    #[test]
    fn version_header_decode_rejects_bad_domain_tag_truncation_and_unsorted(
        object_id in any::<[u8; 32]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        bad_tag in 2u8..=u8::MAX,
        body in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(p1 != p2);
        let (lo, hi) = if p1 < p2 { (p1, p2) } else { (p2, p1) };

        let valid = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![lo, hi],
            body: body.clone(),
        }
        .encode();

        // Corrupt domain prefix
        let mut bad_domain = valid.clone();
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // Invalid resolves tag
        let mut bad_resolves = valid.clone();
        bad_resolves[VERSION_DOMAIN.len() + 32] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&bad_resolves), None);

        // Truncated before parents complete
        let min_len = VERSION_DOMAIN.len() + 32 + 1 + 4 + 64;
        prop_assert_eq!(VersionHeader::decode(&valid[..min_len - 1]), None);

        // Unsorted (descending) parents
        let mut unsorted = VERSION_DOMAIN.to_vec();
        unsorted.extend_from_slice(&object_id);
        unsorted.push(0);
        unsorted.extend_from_slice(&2u32.to_be_bytes());
        unsorted.extend_from_slice(&hi);
        unsorted.extend_from_slice(&lo);
        unsorted.extend_from_slice(&body);
        prop_assert_eq!(VersionHeader::decode(&unsorted), None);
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_insensitive(
        ids in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
    ) {
        let mut rev = ids.clone();
        rev.reverse();
        let mut dup = ids.clone();
        dup.extend_from_slice(&ids);

        let k_orig = conflict_key(&ids);
        prop_assert_eq!(k_orig, conflict_key(&rev));
        prop_assert_eq!(k_orig, conflict_key(&dup));
    }

    #[test]
    fn policy_digest_is_signer_order_insensitive_and_sensitive_to_params(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in 1u64..=10_000u64,
        max_future_skew in 0u64..=1_000u64,
        retain_for in 1u64..=10_000u64,
    ) {
        let mut scopes = BTreeSet::new();
        scopes.insert("world".to_owned());
        let sa = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: SigningKey::from_bytes(&seed_a).verifying_key().to_bytes(),
            scopes: scopes.clone(),
        };
        let sb = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: SigningKey::from_bytes(&seed_b).verifying_key().to_bytes(),
            scopes,
        };
        let fw = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let rp = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[sa.clone(), sb.clone()], fw, rp);
        let d2 = policy_digest(&[sb, sa.clone()], fw, rp);
        prop_assert_eq!(d1, d2);

        let d_age = policy_digest(
            &[sa.clone()],
            FreshnessWindow {
                max_age: max_age + 1,
                max_future_skew,
            },
            rp,
        );
        let d_same = policy_digest(&[sa], fw, rp);
        prop_assert_ne!(d_age, d_same);
    }

    #[test]
    fn divergence_report_first_silent_merge_refused_and_explicit_resolution_converges(
        key_seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        e0 in any::<[u8; 32]>(),
        e1 in any::<[u8; 32]>(),
        e2 in any::<[u8; 32]>(),
        e_silent in any::<[u8; 32]>(),
        e_wrong in any::<[u8; 32]>(),
        e_merge in any::<[u8; 32]>(),
        wrong_key in any::<[u8; 32]>(),
        now in 1_000u64..=10_000_000u64,
    ) {
        let all_ids: BTreeSet<[u8; 32]> = [e0, e1, e2, e_silent, e_wrong, e_merge].into_iter().collect();
        prop_assume!(all_ids.len() == 6);

        let key = SigningKey::from_bytes(&key_seed);
        let mut store = make_store(&key, "world", 300);

        let h0 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"v0".to_vec(),
        }
        .encode();
        let env0 = sign_envelope(&key, "alice", "world", &h0, e0, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env0, "peer-a", now).unwrap(),
            IngestOutcome::Applied
        );
        prop_assert!(!store.is_diverged(&object_id));

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![e0],
            body: b"v1".to_vec(),
        }
        .encode();
        let env1 = sign_envelope(&key, "alice", "world", &h1, e1, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env1, "peer-a", now).unwrap(),
            IngestOutcome::Applied
        );

        let h2 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![e0],
            body: b"v2".to_vec(),
        }
        .encode();
        let env2 = sign_envelope(&key, "alice", "world", &h2, e2, now);
        let report_id = match store.ingest(IngressPath::Remote, &env2, "peer-b", now).unwrap() {
            IngestOutcome::Conflict(id) => id,
            other => {
                prop_assert!(false, "expected Conflict, got {other:?}");
                return Ok(());
            }
        };
        prop_assert!(store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report(&object_id), Some(report_id));
        let stored = store.report(&report_id).unwrap();
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(&stored.report.base, &vec![e0]);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(expected_key, conflict_key(&[e1, e2]));

        // Silent merge (resolves: None) must be refused
        let h_silent = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![e1, e2],
            body: b"silent".to_vec(),
        }
        .encode();
        let env_silent = sign_envelope(&key, "alice", "world", &h_silent, e_silent, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_silent, "peer-a", now).unwrap_err(),
            IngestError::ResolutionRequired { key: expected_key }
        );

        // Wrong conflict key must be refused
        if wrong_key != expected_key {
            let h_wrong = VersionHeader {
                object_id,
                resolves: Some(wrong_key),
                parents: vec![e1, e2],
                body: b"wrong".to_vec(),
            }
            .encode();
            let env_wrong = sign_envelope(&key, "alice", "world", &h_wrong, e_wrong, now);
            prop_assert_eq!(
                store.ingest(IngressPath::Local, &env_wrong, "peer-a", now).unwrap_err(),
                IngestError::NotAResolution { named: wrong_key }
            );
        }

        // Explicit resolution converges heads to [e_merge]
        let h_merge = VersionHeader {
            object_id,
            resolves: Some(expected_key),
            parents: vec![e1, e2],
            body: b"merged".to_vec(),
        }
        .encode();
        let env_merge = sign_envelope(&key, "alice", "world", &h_merge, e_merge, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_merge, "peer-a", now).unwrap(),
            IngestOutcome::Resolved(report_id)
        );
        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.heads(&object_id), vec![e_merge]);
        prop_assert_eq!(
            store.report(&report_id).unwrap().status,
            ReportStatus::Resolved {
                by: e_merge,
                at: now,
            }
        );
        prop_assert!(store.audit().contains(&AuditEntry::Resolved {
            object_id,
            report_id,
            by: e_merge,
        }), "expected the asserted condition to hold");
    }

    #[test]
    fn held_version_drains_when_parents_arrive_and_foreign_parent_refused(
        key_seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        e_parent in any::<[u8; 32]>(),
        e_child in any::<[u8; 32]>(),
        e_foreign in any::<[u8; 32]>(),
        now in 1_000u64..=10_000_000u64,
    ) {
        prop_assume!(obj_a != obj_b);
        let ids: BTreeSet<[u8; 32]> = [e_parent, e_child, e_foreign].into_iter().collect();
        prop_assume!(ids.len() == 3);

        let key = SigningKey::from_bytes(&key_seed);
        let mut store = make_store(&key, "world", 300);

        // Child arrives before parent -> Held
        let h_child = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_parent],
            body: b"child".to_vec(),
        }
        .encode();
        let env_child = sign_envelope(&key, "alice", "world", &h_child, e_child, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_child, "peer", now).unwrap(),
            IngestOutcome::Held
        );
        prop_assert!(store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 1);

        // Parent arrives -> drains held child
        let h_parent = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![],
            body: b"parent".to_vec(),
        }
        .encode();
        let env_parent = sign_envelope(&key, "alice", "world", &h_parent, e_parent, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_parent, "peer", now).unwrap(),
            IngestOutcome::Applied
        );
        prop_assert!(!store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj_a), vec![e_child]);

        // Foreign parent on obj_b referencing e_parent (owned by obj_a) must fail
        let h_foreign = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![e_parent],
            body: b"foreign".to_vec(),
        }
        .encode();
        let env_foreign = sign_envelope(&key, "alice", "world", &h_foreign, e_foreign, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_foreign, "peer", now).unwrap_err(),
            IngestError::ForeignParent(e_parent)
        );
    }

    #[test]
    fn expire_never_drops_open_reports_and_drops_expired_closed_reports(
        key_seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        e1 in any::<[u8; 32]>(),
        e2 in any::<[u8; 32]>(),
        e_merge in any::<[u8; 32]>(),
        retain_for in 10u64..=10_000u64,
        now in 1_000u64..=10_000_000u64,
    ) {
        let ids: BTreeSet<[u8; 32]> = [e1, e2, e_merge].into_iter().collect();
        prop_assume!(ids.len() == 3);

        let key = SigningKey::from_bytes(&key_seed);
        let mut store = make_store(&key, "world", retain_for);

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"a".to_vec(),
        }
        .encode();
        let h2 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"b".to_vec(),
        }
        .encode();
        store
            .ingest(
                IngressPath::Local,
                &sign_envelope(&key, "alice", "world", &h1, e1, now),
                "p1",
                now,
            )
            .unwrap();
        let report_id = match store
            .ingest(
                IngressPath::Remote,
                &sign_envelope(&key, "alice", "world", &h2, e2, now),
                "p2",
                now,
            )
            .unwrap()
        {
            IngestOutcome::Conflict(id) => id,
            _ => {
                prop_assert!(false, "expected conflict");
                return Ok(());
            }
        };

        // Open reports are never dropped by expire
        prop_assert_eq!(store.expire(u64::MAX), 0);
        prop_assert_eq!(store.open_report_count(), 1);

        // Resolve report
        let ckey = conflict_key(&[e1, e2]);
        let h_merge = VersionHeader {
            object_id,
            resolves: Some(ckey),
            parents: vec![e1, e2],
            body: b"ab".to_vec(),
        }
        .encode();
        store
            .ingest(
                IngressPath::Local,
                &sign_envelope(&key, "alice", "world", &h_merge, e_merge, now),
                "p1",
                now,
            )
            .unwrap();

        prop_assert_eq!(store.expire(now + retain_for - 1), 0);
        prop_assert!(store.report(&report_id).is_some());
        prop_assert_eq!(store.expire(now + retain_for), 1);
        prop_assert!(store.report(&report_id).is_none());
    }
}
