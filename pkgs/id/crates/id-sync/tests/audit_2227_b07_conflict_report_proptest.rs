//! Property-based and boundary tests for `federation::slices::b07_conflict_report`.
//!
//! Verifies `VersionHeader` canonical encode/decode round-trips, order-insensitive
//! `conflict_key` and `policy_digest`, report-first divergence detection, explicit
//! signed resolution vs. silent-merge refusal, open-report retention protection,
//! out-of-order parent holding/draining, and DAG error paths.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictKey, ConflictStore, IngestError, IngestOutcome, ObjectId, ReportStatus,
    RetentionPolicy, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngressPath, LogicalTime, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_auth(sk: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes,
    }
}

fn path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn version_header_encode_decode_roundtrip_and_canonical_parents(
        object_id in any::<ObjectId>(),
        resolves in proptest::option::of(any::<ConflictKey>()),
        parents in prop::collection::vec(any::<EventId>(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);

        let expected_parents: Vec<EventId> = parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        let expected = VersionHeader {
            object_id,
            resolves,
            parents: expected_parents,
            body,
        };
        prop_assert_eq!(decoded, Some(expected));

        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        prop_assert_eq!(VersionHeader::decode(&encoded[..10]), None);
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_insensitive(
        a in any::<EventId>(),
        b in any::<EventId>(),
        c in any::<EventId>(),
    ) {
        let k1 = conflict_key(&[a, b, c]);
        let k2 = conflict_key(&[c, a, b, a, c]);
        prop_assert_eq!(k1, k2);
    }

    #[test]
    fn policy_digest_is_signer_order_insensitive(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in any::<LogicalTime>(),
        max_future_skew in any::<LogicalTime>(),
        retain_for in any::<LogicalTime>(),
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let auth_a = make_auth(&sk_a, "alice", "sync:write");
        let auth_b = make_auth(&sk_b, "bob", "sync:write");
        let freshness = FreshnessWindow { max_age, max_future_skew };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness, retention);
        let d2 = policy_digest(&[auth_b, auth_a], freshness, retention);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn report_first_divergence_resolution_and_retention(
        seed in any::<[u8; 32]>(),
        obj_a in any::<ObjectId>(),
        obj_b in any::<ObjectId>(),
        path in path_strategy(),
        retain_for in 10u64..10_000u64,
    ) {
        prop_assume!(obj_a != obj_b);
        let sk = SigningKey::from_bytes(&seed);
        let auth = make_auth(&sk, "peer-a", "sync:write");
        let freshness = FreshnessWindow { max_age: 1_000, max_future_skew: 100 };
        let retention = RetentionPolicy { retain_for };
        let mut store = ConflictStore::new(vec![auth], freshness, retention);

        let v0_id = [1u8; 32];
        let v1_id = [2u8; 32];
        let v2_id = [3u8; 32];
        let v_silent_id = [4u8; 32];
        let v_wrong_id = [5u8; 32];
        let v_resolve_id = [6u8; 32];
        let vb_id = [7u8; 32];

        let h0 = VersionHeader { object_id: obj_a, resolves: None, parents: vec![], body: b"base".to_vec() };
        let e0 = sign_envelope(&sk, "peer-a", "sync:write", &h0.encode(), v0_id, 100);
        prop_assert_eq!(store.ingest(path, &e0, "src-a", 100), Ok(IngestOutcome::Applied));
        prop_assert_eq!(store.heads(&obj_a), vec![v0_id]);
        prop_assert!(!store.is_diverged(&obj_a));

        let h1 = VersionHeader { object_id: obj_a, resolves: None, parents: vec![v0_id], body: b"left".to_vec() };
        let e1 = sign_envelope(&sk, "peer-a", "sync:write", &h1.encode(), v1_id, 101);
        prop_assert_eq!(store.ingest(path, &e1, "src-a", 101), Ok(IngestOutcome::Applied));

        let h2 = VersionHeader { object_id: obj_a, resolves: None, parents: vec![v0_id], body: b"right".to_vec() };
        let e2 = sign_envelope(&sk, "peer-a", "sync:write", &h2.encode(), v2_id, 102);
        let conflict_out = store.ingest(path, &e2, "src-b", 102);
        let report_id = match conflict_out {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                prop_assert!(false, "expected Conflict, got {:?}", other);
                [0u8; 32]
            }
        };

        prop_assert!(store.is_diverged(&obj_a));
        prop_assert_eq!(store.open_report(&obj_a), Some(report_id));
        prop_assert_eq!(store.heads(&obj_a), vec![v1_id, v2_id]);
        prop_assert_eq!(store.open_report_count(), 1);

        if let Some(stored) = store.report(&report_id) {
            prop_assert_eq!(stored.status, ReportStatus::Open);
            prop_assert_eq!(stored.report.report_id(), report_id);
            prop_assert_eq!(&stored.report.base, &vec![v0_id]);
            prop_assert_eq!(&stored.report.policy_digest, &store.policy_digest());
            prop_assert_eq!(stored.report.resolution_parents(), vec![v1_id, v2_id]);
        } else {
            prop_assert!(false);
        }

        // Unrelated object continues unaffected while obj_a is diverged.
        let hb = VersionHeader { object_id: obj_b, resolves: None, parents: vec![], body: b"other".to_vec() };
        let eb = sign_envelope(&sk, "peer-a", "sync:write", &hb.encode(), vb_id, 102);
        prop_assert_eq!(store.ingest(path, &eb, "src-a", 102), Ok(IngestOutcome::Applied));

        // Open reports are never dropped by expire().
        prop_assert_eq!(store.expire(u64::MAX), 0);
        prop_assert_eq!(store.open_report_count(), 1);

        let expected_key = conflict_key(&[v1_id, v2_id]);
        let h_silent = VersionHeader { object_id: obj_a, resolves: None, parents: vec![v1_id, v2_id], body: b"silent".to_vec() };
        let e_silent = sign_envelope(&sk, "peer-a", "sync:write", &h_silent.encode(), v_silent_id, 103);
        prop_assert_eq!(
            store.ingest(path, &e_silent, "src-a", 103),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        let wrong_key = [0xAAu8; 32];
        let h_wrong = VersionHeader { object_id: obj_a, resolves: Some(wrong_key), parents: vec![v1_id, v2_id], body: b"wrong".to_vec() };
        let e_wrong = sign_envelope(&sk, "peer-a", "sync:write", &h_wrong.encode(), v_wrong_id, 103);
        prop_assert_eq!(
            store.ingest(path, &e_wrong, "src-a", 103),
            Err(IngestError::NotAResolution { named: wrong_key })
        );

        let h_res = VersionHeader { object_id: obj_a, resolves: Some(expected_key), parents: vec![v1_id, v2_id], body: b"merged".to_vec() };
        let e_res = sign_envelope(&sk, "peer-a", "sync:write", &h_res.encode(), v_resolve_id, 104);
        prop_assert_eq!(
            store.ingest(path, &e_res, "src-a", 104),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.heads(&obj_a), vec![v_resolve_id]);
        if let Some(stored) = store.report(&report_id) {
            prop_assert_eq!(stored.status, ReportStatus::Resolved { by: v_resolve_id, at: 104 });
        } else {
            prop_assert!(false);
        }

        let summary = store.summary();
        prop_assert_eq!(summary.open_reports, 0);
        prop_assert_eq!(summary.resolved_reports, 1);

        let expire_at = 102u64.saturating_add(retain_for);
        prop_assert_eq!(store.expire(expire_at), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn out_of_order_child_is_held_and_drained_on_parent_arrival(
        seed in any::<[u8; 32]>(),
        obj_id in any::<ObjectId>(),
        path in path_strategy(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let auth = make_auth(&sk, "peer-a", "sync:write");
        let mut store = ConflictStore::new(
            vec![auth],
            FreshnessWindow { max_age: 1_000, max_future_skew: 100 },
            RetentionPolicy { retain_for: 500 },
        );

        let v0_id = [10u8; 32];
        let v1_id = [11u8; 32];

        let h1 = VersionHeader { object_id: obj_id, resolves: None, parents: vec![v0_id], body: b"child".to_vec() };
        let e1 = sign_envelope(&sk, "peer-a", "sync:write", &h1.encode(), v1_id, 200);
        prop_assert_eq!(store.ingest(path, &e1, "src-a", 200), Ok(IngestOutcome::Held));
        prop_assert!(store.is_held(&v1_id));
        prop_assert_eq!(store.held_count(), 1);

        let h0 = VersionHeader { object_id: obj_id, resolves: None, parents: vec![], body: b"parent".to_vec() };
        let e0 = sign_envelope(&sk, "peer-a", "sync:write", &h0.encode(), v0_id, 201);
        prop_assert_eq!(store.ingest(path, &e0, "src-a", 201), Ok(IngestOutcome::Applied));
        prop_assert!(!store.is_held(&v1_id));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj_id), vec![v1_id]);
    }
}

#[test]
fn self_parent_foreign_parent_and_redundant_parents_rejected() {
    let sk = SigningKey::from_bytes(&[42u8; 32]);
    let auth = make_auth(&sk, "peer-a", "sync:write");
    let mut store = ConflictStore::new(
        vec![auth],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        },
        RetentionPolicy { retain_for: 500 },
    );
    let obj_a = [1u8; 32];
    let obj_b = [2u8; 32];

    let self_id = [20u8; 32];
    let h_self = VersionHeader {
        object_id: obj_a,
        resolves: None,
        parents: vec![self_id],
        body: b"self".to_vec(),
    };
    let e_self = sign_envelope(&sk, "peer-a", "sync:write", &h_self.encode(), self_id, 100);
    assert_eq!(
        store.ingest(IngressPath::Local, &e_self, "src", 100),
        Err(IngestError::MalformedVersion)
    );

    let v0_id = [21u8; 32];
    let h0 = VersionHeader {
        object_id: obj_a,
        resolves: None,
        parents: vec![],
        body: b"v0".to_vec(),
    };
    let e0 = sign_envelope(&sk, "peer-a", "sync:write", &h0.encode(), v0_id, 100);
    assert_eq!(
        store.ingest(IngressPath::Local, &e0, "src", 100),
        Ok(IngestOutcome::Applied)
    );

    let v_foreign_id = [22u8; 32];
    let h_foreign = VersionHeader {
        object_id: obj_b,
        resolves: None,
        parents: vec![v0_id],
        body: b"f".to_vec(),
    };
    let e_foreign = sign_envelope(
        &sk,
        "peer-a",
        "sync:write",
        &h_foreign.encode(),
        v_foreign_id,
        101,
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &e_foreign, "src", 101),
        Err(IngestError::ForeignParent(v0_id))
    );

    let v1_id = [23u8; 32];
    let h1 = VersionHeader {
        object_id: obj_a,
        resolves: None,
        parents: vec![v0_id],
        body: b"v1".to_vec(),
    };
    let e1 = sign_envelope(&sk, "peer-a", "sync:write", &h1.encode(), v1_id, 102);
    assert_eq!(
        store.ingest(IngressPath::Local, &e1, "src", 102),
        Ok(IngestOutcome::Applied)
    );

    let v_red_id = [24u8; 32];
    let red_key = conflict_key(&[v0_id, v1_id]);
    let h_red = VersionHeader {
        object_id: obj_a,
        resolves: Some(red_key),
        parents: vec![v0_id, v1_id],
        body: b"red".to_vec(),
    };
    let e_red = sign_envelope(&sk, "peer-a", "sync:write", &h_red.encode(), v_red_id, 103);
    assert_eq!(
        store.ingest(IngressPath::Local, &e_red, "src", 103),
        Err(IngestError::RedundantParents)
    );
}
