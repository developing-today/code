#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b07_conflict_report`.
//!
//! Covers `VersionHeader::encode`/`decode` canonicalization and rejection paths,
//! `conflict_key` and `policy_digest` permutation invariance, `ConflictStore`
//! report-first divergence detection, explicit resolution enforcement, retention
//! expiry preserving open reports, out-of-order parent holding/draining, and
//! per-object isolation.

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

fn make_auth(key: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    }
}

proptest! {
    #[test]
    fn version_header_roundtrip_canonicalizes_parents_and_rejects_malformed(
        object_id in any::<[u8; 32]>(),
        resolves in proptest::option::of(any::<[u8; 32]>()),
        parents in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
        body in proptest::collection::vec(any::<u8>(), 0..64),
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
        prop_assert_eq!(&decoded.object_id, &object_id);
        prop_assert_eq!(&decoded.resolves, &resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);
        prop_assert_eq!(&decoded.encode(), &encoded);

        // Wrong domain fails decode.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xff;
        prop_assert!(VersionHeader::decode(&bad_domain).is_none());

        // Invalid resolves tag (2) fails decode.
        let tag_pos = VERSION_DOMAIN.len() + 32;
        let mut bad_tag = encoded.clone();
        bad_tag[tag_pos] = 2;
        prop_assert!(VersionHeader::decode(&bad_tag).is_none());

        // Truncated before parent count fails decode.
        prop_assert!(VersionHeader::decode(&encoded[..VERSION_DOMAIN.len() + 10]).is_none());
    }

    #[test]
    fn conflict_key_and_policy_digest_are_order_insensitive(
        ids in proptest::collection::vec(any::<[u8; 32]>(), 1..6),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        max_age in 1u64..10_000,
        max_skew in 0u64..1_000,
        retain_for in 1u64..100_000,
    ) {
        prop_assume!(k1 != k2);
        let mut rev = ids.clone();
        rev.reverse();
        let mut doubled = ids.clone();
        doubled.extend_from_slice(&ids);

        let key_fwd = conflict_key(&ids);
        prop_assert_eq!(key_fwd, conflict_key(&rev));
        prop_assert_eq!(key_fwd, conflict_key(&doubled));

        let a1 = make_auth(&SigningKey::from_bytes(&k1), "alice", "scope-a");
        let a2 = make_auth(&SigningKey::from_bytes(&k2), "bob", "scope-a");
        let fresh = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let ret = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[a1.clone(), a2.clone()], fresh, ret);
        let d2 = policy_digest(&[a2, a1], fresh, ret);
        prop_assert_eq!(d1, d2);

        let d_other_ret = policy_digest(
            &[],
            fresh,
            RetentionPolicy {
                retain_for: retain_for.saturating_add(1),
            },
        );
        prop_assert_ne!(d1, d_other_ret);
    }

    #[test]
    fn conflict_store_reports_divergence_enforces_explicit_resolution_and_retention(
        signer_seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        ev_root in any::<[u8; 32]>(),
        ev_left in any::<[u8; 32]>(),
        ev_right in any::<[u8; 32]>(),
        ev_merge in any::<[u8; 32]>(),
        ev_other in any::<[u8; 32]>(),
        t0 in 1_000u64..1_000_000,
        retain_for in 10u64..500,
    ) {
        prop_assume!(obj_a != obj_b);
        let distinct_events: BTreeSet<[u8; 32]> =
            [ev_root, ev_left, ev_right, ev_merge, ev_other].into_iter().collect();
        prop_assume!(distinct_events.len() == 5);

        let key = SigningKey::from_bytes(&signer_seed);
        let auth = make_auth(&key, "writer-1", "sync");
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for };
        let mut store = ConflictStore::new(vec![auth], freshness, retention);

        // 1. Ingest root version on obj_a.
        let p_root = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![],
            body: b"root".to_vec(),
        }
        .encode();
        let env_root = sign_envelope(&key, "writer-1", "sync", &p_root, ev_root, t0);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_root, "local", t0).unwrap(),
            IngestOutcome::Applied
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.heads(&obj_a), vec![ev_root]);

        // 2. First child advances head cleanly.
        let p_left = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![ev_root],
            body: b"left".to_vec(),
        }
        .encode();
        let env_left = sign_envelope(&key, "writer-1", "sync", &p_left, ev_left, t0 + 1);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_left, "peer-1", t0 + 1).unwrap(),
            IngestOutcome::Applied
        );
        prop_assert!(!store.is_diverged(&obj_a));

        // 3. Concurrent sibling creates an open ConflictReport immediately.
        let p_right = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![ev_root],
            body: b"right".to_vec(),
        }
        .encode();
        let env_right = sign_envelope(&key, "writer-1", "sync", &p_right, ev_right, t0 + 2);
        let report_id = match store.ingest(IngressPath::Remote, &env_right, "peer-2", t0 + 2).unwrap() {
            IngestOutcome::Conflict(rid) => rid,
            other => {
                prop_assert!(false, "expected Conflict, got {:?}", other);
                unreachable!()
            }
        };
        prop_assert!(store.is_diverged(&obj_a));
        prop_assert_eq!(store.open_report(&obj_a), Some(report_id));
        prop_assert_eq!(store.open_report_count(), 1);

        let stored = store.report(&report_id).unwrap();
        prop_assert_eq!(stored.status, ReportStatus::Open);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(stored.report.resolution_parents(), store.heads(&obj_a));

        // Open reports are never dropped by expire(), even far in the future.
        prop_assert_eq!(store.expire(t0 + retain_for + 10_000), 0);
        prop_assert!(store.report(&report_id).is_some());

        // 4. Unrelated object obj_b still ingests cleanly while obj_a is diverged.
        let p_other = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![],
            body: b"other".to_vec(),
        }
        .encode();
        let env_other = sign_envelope(&key, "writer-1", "sync", &p_other, ev_other, t0 + 3);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_other, "local", t0 + 3).unwrap(),
            IngestOutcome::Applied
        );
        prop_assert!(!store.is_diverged(&obj_b));

        // 5. Silent merge (resolves: None) is refused with ResolutionRequired.
        let p_silent = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![ev_left, ev_right],
            body: b"silent".to_vec(),
        }
        .encode();
        let mut silent_id = ev_merge;
        silent_id[0] ^= 0x55;
        prop_assume!(!distinct_events.contains(&silent_id));
        let env_silent = sign_envelope(&key, "writer-1", "sync", &p_silent, silent_id, t0 + 4);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_silent, "local", t0 + 4).unwrap_err(),
            IngestError::ResolutionRequired { key: expected_key }
        );

        // 6. Explicit resolution closes the report, after which expire() can drop it.
        let p_merge = VersionHeader {
            object_id: obj_a,
            resolves: Some(expected_key),
            parents: vec![ev_left, ev_right],
            body: b"merged".to_vec(),
        }
        .encode();
        let env_merge = sign_envelope(&key, "writer-1", "sync", &p_merge, ev_merge, t0 + 5);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_merge, "local", t0 + 5).unwrap(),
            IngestOutcome::Resolved(report_id)
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.open_report_count(), 0);
        prop_assert_eq!(store.heads(&obj_a), vec![ev_merge]);

        let closed = store.report(&report_id).unwrap();
        prop_assert_eq!(
            closed.status,
            ReportStatus::Resolved {
                by: ev_merge,
                at: t0 + 5,
            }
        );
        let exp = closed.report.expires_at;
        prop_assert_eq!(store.expire(exp), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn out_of_order_child_is_held_and_drained_when_parent_arrives(
        signer_seed in any::<[u8; 32]>(),
        obj_id in any::<[u8; 32]>(),
        ev_parent in any::<[u8; 32]>(),
        ev_child in any::<[u8; 32]>(),
        t0 in 1_000u64..1_000_000,
    ) {
        prop_assume!(ev_parent != ev_child);
        let key = SigningKey::from_bytes(&signer_seed);
        let auth = make_auth(&key, "writer-1", "sync");
        let mut store = ConflictStore::new(
            vec![auth],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
            RetentionPolicy { retain_for: 100 },
        );

        let p_child = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: vec![ev_parent],
            body: b"child".to_vec(),
        }
        .encode();
        let env_child = sign_envelope(&key, "writer-1", "sync", &p_child, ev_child, t0);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_child, "peer", t0).unwrap(),
            IngestOutcome::Held
        );
        prop_assert!(store.is_held(&ev_child));
        prop_assert_eq!(store.held_count(), 1);

        let p_parent = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: vec![],
            body: b"parent".to_vec(),
        }
        .encode();
        let env_parent = sign_envelope(&key, "writer-1", "sync", &p_parent, ev_parent, t0 + 1);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_parent, "peer", t0 + 1).unwrap(),
            IngestOutcome::Applied
        );
        prop_assert!(!store.is_held(&ev_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj_id), vec![ev_child]);
        let summary = store.summary();
        prop_assert_eq!(summary.versions, 2);
        prop_assert_eq!(summary.held_versions, 0);
    }
}
