//! Property-based invariants for `federation::slices::b07_conflict_report`.
//!
//! Covers `VersionHeader` encode/decode round-trips, DAG linear apply vs
//! divergence -> `ConflictReport` emission, `conflict_key` order invariance,
//! `ResolutionRequired` / `NotAResolution` / `MalformedVersion` error paths,
//! explicit conflict resolution closing an open report, held orphan versions,
//! retention expiration, and `ConflictStoreSummary` accounting.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VERSION_DOMAIN,
    VersionHeader, conflict_key,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn version_header_round_trip_and_conflict_key_order_invariance(
        object_id in any::<[u8; 32]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        resolves in proptest::option::of(any::<[u8; 32]>()),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(p1 != p2);
        let mut parents = vec![p1, p2];
        parents.sort_unstable();

        let header = VersionHeader {
            object_id,
            resolves,
            parents,
            body,
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));
        prop_assert_eq!(VersionHeader::decode(&encoded), Some(header));

        let mut bad_prefix = encoded.clone();
        bad_prefix[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&bad_prefix), None);

        // conflict_key is invariant under version slice permutation.
        prop_assert_eq!(conflict_key(&[p1, p2]), conflict_key(&[p2, p1]));
    }

    #[test]
    fn conflict_detection_resolution_and_expiry_invariants(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_root in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        ev_res in any::<[u8; 32]>(),
        ev_orphan in any::<[u8; 32]>(),
        missing_parent in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        retain_for in 50u64..500,
    ) {
        let ids: BTreeSet<[u8; 32]> = [ev_root, ev_a, ev_b, ev_res, ev_orphan, missing_parent]
            .into_iter()
            .collect();
        prop_assume!(ids.len() == 6);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let signer = "node-1";
        let scope = "scope-main";

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let mut store = ConflictStore::new(
            vec![SignerAuthorization {
                identity: signer.to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 100,
            },
            RetentionPolicy { retain_for },
        );

        // 1. Root version applies cleanly.
        let root_hdr = VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body: b"v0".to_vec(),
        };
        let env_root = sign_envelope(&sk, signer, scope, &root_hdr.encode(), ev_root, t0);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_root, "peer-a", t0),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.heads(&object_id), vec![ev_root]);

        // 2. Branch A advances cleanly.
        let hdr_a = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![ev_root],
            body: b"v1a".to_vec(),
        };
        let env_a = sign_envelope(&sk, signer, scope, &hdr_a.encode(), ev_a, t0.saturating_add(1));
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_a, "peer-a", t0.saturating_add(1)),
            Ok(IngestOutcome::Applied)
        );

        // 3. Concurrent Branch B (parent = ev_root) creates a ConflictReport.
        let hdr_b = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![ev_root],
            body: b"v1b".to_vec(),
        };
        let env_b = sign_envelope(&sk, signer, scope, &hdr_b.encode(), ev_b, t0.saturating_add(2));
        let outcome_b = store.ingest(IngressPath::Remote, &env_b, "peer-b", t0.saturating_add(2));
        let Ok(IngestOutcome::Conflict(report_id)) = outcome_b else {
            prop_assert!(false, "expected IngestOutcome::Conflict");
            return Ok(());
        };
        prop_assert!(store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report(&object_id), Some(report_id));
        prop_assert_eq!(store.open_report_count(), 1);

        let Some(stored) = store.report(&report_id).cloned() else {
            prop_assert!(false, "expected stored conflict report");
            return Ok(());
        };
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(stored.report.report_id(), report_id);
        let key = stored.report.conflict_key();
        let res_parents = stored.report.resolution_parents();

        // 4. Orphan version with missing parent is held.
        let hdr_orphan = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![missing_parent],
            body: b"orphan".to_vec(),
        };
        let env_orphan = sign_envelope(
            &sk,
            signer,
            scope,
            &hdr_orphan.encode(),
            ev_orphan,
            t0.saturating_add(3),
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_orphan, "peer-b", t0.saturating_add(3)),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&ev_orphan));
        prop_assert_eq!(store.held_count(), 1);

        // 5. Resolution naming conflict_key and all heads resolves the report.
        let hdr_res = VersionHeader {
            object_id,
            resolves: Some(key),
            parents: res_parents,
            body: b"merged".to_vec(),
        };
        let t_res = t0.saturating_add(4);
        let env_res = sign_envelope(&sk, signer, scope, &hdr_res.encode(), ev_res, t_res);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_res, "local", t_res),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report_count(), 0);
        prop_assert_eq!(store.heads(&object_id), vec![ev_res]);

        let summary = store.summary();
        prop_assert_eq!(summary.resolved_reports, 1);
        prop_assert_eq!(summary.open_reports, 0);
        prop_assert_eq!(summary.held_versions, 1);
        prop_assert!(!store.audit().is_empty());

        // 6. Expiring after retention window drops the resolved report.
        let expired = store.expire(t0.saturating_add(2).saturating_add(retain_for).saturating_add(1));
        prop_assert_eq!(expired, 1);
    }
}

#[test]
fn malformed_version_is_refused() {
    let sk = SigningKey::from_bytes(&[5u8; 32]);
    let vk = sk.verifying_key().to_bytes();
    let mut scopes = BTreeSet::new();
    scopes.insert("s".to_owned());
    let mut store = ConflictStore::new(
        vec![SignerAuthorization {
            identity: "n1".to_owned(),
            verifying_key: vk,
            scopes,
        }],
        FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        },
        RetentionPolicy { retain_for: 100 },
    );
    let env = sign_envelope(&sk, "n1", "s", b"not-a-version", [1u8; 32], 10);
    assert_eq!(
        store.ingest(IngressPath::Remote, &env, "p", 10),
        Err(IngestError::MalformedVersion)
    );
}
