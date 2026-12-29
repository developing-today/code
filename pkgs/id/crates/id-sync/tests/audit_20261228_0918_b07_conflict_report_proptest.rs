//! Property-based tests for `id_sync::federation::slices::b07_conflict_report`
//! (Crate Audit 1A, 2026-12-28 09:18 UTC; Refs #4406, Refs #25105).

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

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_store(sk: &SigningKey, retain_for: u64) -> ConflictStore {
    let mut scopes = BTreeSet::new();
    scopes.insert("scope:sync".to_owned());
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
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
    #[test]
    fn version_header_roundtrip_dedup_and_malformed_rejection(
        object_id in arb_bytes32(),
        resolves in prop::option::of(arb_bytes32()),
        parents in prop::collection::vec(arb_bytes32(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let decoded = VersionHeader::decode(&encoded);
        prop_assert_eq!(
            decoded,
            Some(VersionHeader {
                object_id,
                resolves,
                parents: expected_parents,
                body,
            })
        );

        // Wrong domain prefix fails decode.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // Invalid resolves tag fails decode.
        let mut bad_tag = encoded.clone();
        bad_tag[VERSION_DOMAIN.len() + 32] = 2;
        prop_assert_eq!(VersionHeader::decode(&bad_tag), None);

        // Truncated header fails decode.
        prop_assert_eq!(VersionHeader::decode(&encoded[..VERSION_DOMAIN.len()]), None);
    }

    #[test]
    fn conflict_key_and_policy_digest_are_order_invariant(
        ids in prop::collection::vec(arb_bytes32(), 1..6),
        k1 in arb_bytes32(),
        k2 in arb_bytes32(),
        max_age in 1u64..10_000,
        max_future_skew in 0u64..1_000,
        retain_for in 1u64..100_000,
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        prop_assert_eq!(conflict_key(&ids), conflict_key(&reversed));
        prop_assert_eq!(conflict_key(&ids), conflict_key(&duplicated));

        let mut s1 = BTreeSet::new();
        s1.insert("a".to_owned());
        let mut s2 = BTreeSet::new();
        s2.insert("b".to_owned());
        let a1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: k1,
            scopes: s1,
        };
        let a2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: k2,
            scopes: s2,
        };
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let ret = RetentionPolicy { retain_for };
        prop_assert_eq!(
            policy_digest(&[a1.clone(), a2.clone()], win, ret),
            policy_digest(&[a2, a1], win, ret)
        );
    }

    #[test]
    fn report_first_no_silent_resolution_explicit_merge_and_isolation(
        signer_seed in arb_bytes32(),
        obj_a in arb_bytes32(),
        obj_b in arb_bytes32(),
        v0 in arb_bytes32(),
        v1 in arb_bytes32(),
        v2 in arb_bytes32(),
        v_silent in arb_bytes32(),
        v_merge in arb_bytes32(),
        v_other in arb_bytes32(),
        retain_for in 10u64..1_000,
    ) {
        prop_assume!(obj_a != obj_b);
        let all_ids: BTreeSet<[u8; 32]> = [v0, v1, v2, v_silent, v_merge, v_other].into_iter().collect();
        prop_assume!(all_ids.len() == 6);

        let sk = SigningKey::from_bytes(&signer_seed);
        let mut store = make_store(&sk, retain_for);
        let now = 1_000u64;

        // 1. Root version v0 on obj_a applies cleanly.
        let h0 = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: b"root".to_vec(),
        };
        let e0 = sign_envelope(&sk, "alice", "scope:sync", &h0.encode(), v0, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e0, "local", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_a));

        // 2. First child v1 applies cleanly; concurrent child v2 produces ConflictReport.
        let h1 = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![v0],
            body: b"branch-1".to_vec(),
        };
        let e1 = sign_envelope(&sk, "alice", "scope:sync", &h1.encode(), v1, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e1, "peer-1", now),
            Ok(IngestOutcome::Applied)
        );

        let h2 = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![v0],
            body: b"branch-2".to_vec(),
        };
        let e2 = sign_envelope(&sk, "alice", "scope:sync", &h2.encode(), v2, now);
        let conflict_out = store.ingest(IngressPath::Remote, &e2, "peer-2", now);
        prop_assert!(matches!(conflict_out, Ok(IngestOutcome::Conflict(_))));
        let Ok(IngestOutcome::Conflict(report_id)) = conflict_out else {
            return Ok(());
        };

        prop_assert!(store.is_diverged(&obj_a));
        prop_assert_eq!(store.open_report(&obj_a), Some(report_id));
        prop_assert_eq!(store.open_report_count(), 1);
        let mut expected_heads = vec![v1, v2];
        expected_heads.sort();
        prop_assert_eq!(store.heads(&obj_a), expected_heads);

        if let Some(stored) = store.report(&report_id) {
            prop_assert_eq!(stored.status, ReportStatus::Open);
            prop_assert_eq!(stored.report.base.as_slice(), &[v0]);
            prop_assert_eq!(stored.report.conflict_key(), conflict_key(&[v1, v2]));
        }

        // Open report is never dropped by expire(), even far in the future.
        prop_assert_eq!(store.expire(now.saturating_add(retain_for).saturating_add(100)), 0);

        // 3. Unrelated obj_b continues syncing normally while obj_a is diverged.
        let hb = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: Vec::new(),
            body: b"unrelated".to_vec(),
        };
        let eb = sign_envelope(&sk, "alice", "scope:sync", &hb.encode(), v_other, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &eb, "local", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_b));

        // 4. Silent merge without resolves key is refused with ResolutionRequired.
        let h_silent = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![v1, v2],
            body: b"silent-merge".to_vec(),
        };
        let e_silent = sign_envelope(&sk, "alice", "scope:sync", &h_silent.encode(), v_silent, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_silent, "local", now),
            Err(IngestError::ResolutionRequired {
                key: conflict_key(&[v1, v2]),
            })
        );

        // 5. Explicit merge naming conflict_key resolves the report.
        let h_merge = VersionHeader {
            object_id: obj_a,
            resolves: Some(conflict_key(&[v1, v2])),
            parents: vec![v1, v2],
            body: b"resolved".to_vec(),
        };
        let e_merge = sign_envelope(&sk, "alice", "scope:sync", &h_merge.encode(), v_merge, now + 1);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_merge, "local", now + 1),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.heads(&obj_a), vec![v_merge]);
        prop_assert_eq!(store.summary().resolved_reports, 1);

        // Once closed and past retention, expire() drops the closed report.
        prop_assert_eq!(store.expire(now.saturating_add(retain_for)), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn out_of_order_child_is_held_and_drained_when_parent_arrives(
        signer_seed in arb_bytes32(),
        obj in arb_bytes32(),
        parent_id in arb_bytes32(),
        child_id in arb_bytes32(),
    ) {
        prop_assume!(parent_id != child_id);

        let sk = SigningKey::from_bytes(&signer_seed);
        let mut store = make_store(&sk, 300);
        let now = 2_000u64;

        let h_child = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![parent_id],
            body: b"child".to_vec(),
        };
        let e_child = sign_envelope(&sk, "alice", "scope:sync", &h_child.encode(), child_id, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_child, "peer", now),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&child_id));
        prop_assert_eq!(store.held_count(), 1);
        prop_assert!(store.audit().contains(&AuditEntry::Held {
            object_id: obj,
            event_id: child_id,
        }), "expected the asserted condition to hold");

        let h_parent = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: Vec::new(),
            body: b"parent".to_vec(),
        };
        let e_parent = sign_envelope(&sk, "alice", "scope:sync", &h_parent.encode(), parent_id, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_parent, "peer", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&child_id));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj), vec![child_id]);
        prop_assert_eq!(store.summary().versions, 2);
    }
}
