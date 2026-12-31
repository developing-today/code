//! Property-based tests for `id_sync::federation::slices::b07_conflict_report`:
//! `VersionHeader` canonical encode/decode round-trips, `conflict_key` permutation
//! invariance, `ConflictStore` divergence/supersession/resolution/expiry lifecycle,
//! and self-parent rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, ReportStatus, RetentionPolicy, VersionHeader, conflict_key,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_store(key_a: &SigningKey, key_b: &SigningKey, retain_for: u64) -> ConflictStore {
    let signers = vec![
        SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key_a.verifying_key().to_bytes(),
            scopes: ["notes".to_owned()].into_iter().collect(),
        },
        SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: key_b.verifying_key().to_bytes(),
            scopes: ["notes".to_owned()].into_iter().collect(),
        },
    ];
    ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 1_000_000,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for },
    )
}

proptest! {
    #[test]
    fn version_header_round_trips_with_canonical_parents_and_rejects_truncation(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("decode valid VersionHeader");

        let mut canonical_parents = parents;
        canonical_parents.sort();
        canonical_parents.dedup();

        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, canonical_parents);
        prop_assert_eq!(&decoded.body, &body);

        // The body is the unprefixed tail: truncating it shortens the body,
        // while truncating an empty-body header cuts a fixed field/parent.
        let truncated = VersionHeader::decode(&encoded[..encoded.len() - 1]);
        if body.is_empty() {
            prop_assert!(truncated.is_none());
        } else {
            let truncated = truncated.expect("truncated body still decodes");
            prop_assert_eq!(truncated.body.as_slice(), &body[..body.len() - 1]);
        }
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_invariant(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        c in any::<[u8; 32]>(),
    ) {
        let k1 = conflict_key(&[a, b, c]);
        let k2 = conflict_key(&[c, a, b]);
        let k3 = conflict_key(&[b, a, c, a, b]);
        prop_assert_eq!(k1, k2);
        prop_assert_eq!(k1, k3);
    }

    #[test]
    fn conflict_store_detects_supersedes_resolves_and_expires_reports(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        ev_c in any::<[u8; 32]>(),
        ev_res in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        retain_for in 100u64..10_000u64,
    ) {
        prop_assume!(
            ev_a != ev_b
                && ev_a != ev_c
                && ev_a != ev_res
                && ev_b != ev_c
                && ev_b != ev_res
                && ev_c != ev_res
        );

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut store = make_store(&key_a, &key_b, retain_for);

        let make_root = |key: &SigningKey, signer: &str, ev: [u8; 32], b: &[u8], t: u64| {
            let hdr = VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: b.to_vec(),
            };
            sign_envelope(key, signer, "notes", &hdr.encode(), ev, t)
        };

        // 1. Two concurrent roots create an open conflict report.
        let env_a = make_root(&key_a, "alice", ev_a, b"v1", now);
        let env_b = make_root(&key_b, "bob", ev_b, b"v2", now + 1);
        store.ingest(IngressPath::Internal, &env_a, "local", now).expect("ingest a");
        prop_assert!(!store.is_diverged(&object_id));

        store.ingest(IngressPath::Internal, &env_b, "peer-b", now + 1).expect("ingest b");
        prop_assert!(store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report_count(), 1);
        let first_report_id = store.open_report(&object_id).expect("first open report");

        // 2. Third concurrent root supersedes the first report with a wider open report.
        let env_c = make_root(&key_a, "alice", ev_c, b"v3", now + 2);
        store.ingest(IngressPath::Internal, &env_c, "local", now + 2).expect("ingest c");
        prop_assert_eq!(store.open_report_count(), 1);
        let second_report_id = store.open_report(&object_id).expect("second open report");
        prop_assert_ne!(first_report_id, second_report_id);
        let first_superseded = matches!(
            store.report(&first_report_id).expect("first report").status,
            ReportStatus::Superseded { by } if by == second_report_id
        );
        prop_assert!(first_superseded);

        // 3. Resolution version closes the open report and collapses heads to [ev_res].
        let second_report = store.report(&second_report_id).expect("second report").report.clone();
        let res_hdr = VersionHeader {
            object_id,
            resolves: Some(second_report.conflict_key()),
            parents: second_report.resolution_parents(),
            body: b"merged".to_vec(),
        };
        let env_res = sign_envelope(&key_a, "alice", "notes", &res_hdr.encode(), ev_res, now + 3);
        store.ingest(IngressPath::Internal, &env_res, "local", now + 3).expect("ingest resolution");

        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report(&object_id), None);
        prop_assert_eq!(store.heads(&object_id), vec![ev_res]);
        let second_resolved = matches!(
            store.report(&second_report_id).expect("resolved report").status,
            ReportStatus::Resolved { by, .. } if by == ev_res
        );
        prop_assert!(second_resolved);

        // 4. Expiry drops closed reports once `now >= expires_at`.
        prop_assert_eq!(store.expire(now + 3), 0);
        let expired = store.expire(now + 3 + retain_for + 10);
        prop_assert_eq!(expired, 2);
    }

    #[test]
    fn conflict_store_rejects_self_parent_version(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_id in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut store = make_store(&key_a, &key_b, 3_600);

        let hdr = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![ev_id],
            body: b"cycle".to_vec(),
        };
        let env = sign_envelope(&key_a, "alice", "notes", &hdr.encode(), ev_id, now);
        let err = store
            .ingest(IngressPath::Internal, &env, "local", now)
            .expect_err("self-parent must be rejected");
        prop_assert!(matches!(err, IngestError::MalformedVersion));
    }
}
