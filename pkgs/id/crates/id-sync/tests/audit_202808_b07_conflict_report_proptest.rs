//! Property-based audit suite for `id_sync::federation::slices::b07_conflict_report`
//! (Run 136, seed `50dc88761d3299ee`).
//!
//! Covers `VersionHeader` canonical encode/decode, `conflict_key` and `policy_digest`
//! order-invariance, report-first divergence detection, silent-merge refusal,
//! explicit resolution lifecycle, and per-object isolation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::{
    b07_conflict_report::{
        ConflictStore, IngestError, IngestOutcome, ObjectId, ReportStatus, RetentionPolicy,
        VERSION_DOMAIN, VersionHeader, conflict_key, policy_digest,
    },
    b32_ingest_gate::{
        EventId, FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
    },
};
use proptest::prelude::*;

const NOW: u64 = 10_000;
const FRESHNESS: FreshnessWindow = FreshnessWindow {
    max_age: 600,
    max_future_skew: 30,
};
const RETENTION: RetentionPolicy = RetentionPolicy { retain_for: 3_600 };

fn signer_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_signers(seed_a: u8, seed_b: u8) -> Vec<SignerAuthorization> {
    vec![
        SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: signer_key(seed_a).verifying_key().to_bytes(),
            scopes: std::iter::once("sync".to_owned()).collect(),
        },
        SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: signer_key(seed_b).verifying_key().to_bytes(),
            scopes: std::iter::once("sync".to_owned()).collect(),
        },
    ]
}

fn make_event_id(tag: u8, salt: [u8; 31]) -> EventId {
    let mut id = [0u8; 32];
    id[0] = tag;
    id[1..].copy_from_slice(&salt);
    id
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_version_header_encode_decode_canonical_and_rejects_bad_tags(
        object_id in any::<ObjectId>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<EventId>(), 0..=6),
        body in prop::collection::vec(any::<u8>(), 0..=64),
        bad_tag in 2u8..=u8::MAX,
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).expect("canonical header must decode");
        let expected_parents: Vec<EventId> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents.clone(), expected_parents);
        prop_assert_eq!(decoded.body.clone(), body);
        prop_assert_eq!(decoded.encode(), encoded.clone());

        let mut corrupted_tag = encoded.clone();
        let tag_idx = VERSION_DOMAIN.len() + 32;
        corrupted_tag[tag_idx] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&corrupted_tag), None);

        let truncated = &encoded[..tag_idx];
        prop_assert_eq!(VersionHeader::decode(truncated), None);
    }

    #[test]
    fn prop_conflict_key_order_and_duplicate_insensitive(
        ids in prop::collection::vec(any::<EventId>(), 1..=8),
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        let k_orig = conflict_key(&ids);
        prop_assert_eq!(k_orig, conflict_key(&reversed));
        prop_assert_eq!(k_orig, conflict_key(&duplicated));
    }

    #[test]
    fn prop_policy_digest_signer_order_insensitive(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        retain_a in 1u64..=10_000,
        retain_delta in 1u64..=10_000,
    ) {
        let signers_ab = make_signers(seed_a, seed_b);
        let mut signers_ba = signers_ab.clone();
        signers_ba.reverse();

        let d1 = policy_digest(&signers_ab, FRESHNESS, RetentionPolicy { retain_for: retain_a });
        let d2 = policy_digest(&signers_ba, FRESHNESS, RetentionPolicy { retain_for: retain_a });
        prop_assert_eq!(d1, d2);

        let d3 = policy_digest(
            &signers_ab,
            FRESHNESS,
            RetentionPolicy {
                retain_for: retain_a.saturating_add(retain_delta),
            },
        );
        prop_assert_ne!(d1, d3);
    }

    #[test]
    fn prop_divergence_creates_open_report_blocks_silent_merge_and_resolves(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        obj_id in any::<ObjectId>(),
        salt in any::<[u8; 31]>(),
        body0 in prop::collection::vec(any::<u8>(), 0..=32),
        body1 in prop::collection::vec(any::<u8>(), 0..=32),
        body2 in prop::collection::vec(any::<u8>(), 0..=32),
        body_res in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let signers = make_signers(seed_a, seed_b);
        let mut store = ConflictStore::new(signers, FRESHNESS, RETENTION);

        let ev0 = make_event_id(1, salt);
        let ev1 = make_event_id(2, salt);
        let ev2 = make_event_id(3, salt);
        let ev_silent = make_event_id(4, salt);
        let ev_spurious = make_event_id(5, salt);
        let ev_res = make_event_id(6, salt);

        let p0 = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body: body0,
        }
        .encode();
        let e0 = sign_envelope(&signer_key(seed_a), "alice", "sync", &p0, ev0, NOW);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e0, "local", NOW),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_id));
        prop_assert_eq!(store.heads(&obj_id), vec![ev0]);

        let p1 = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: vec![ev0],
            body: body1,
        }
        .encode();
        let e1 = sign_envelope(&signer_key(seed_a), "alice", "sync", &p1, ev1, NOW);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e1, "local", NOW),
            Ok(IngestOutcome::Applied)
        );

        let p2 = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: vec![ev0],
            body: body2,
        }
        .encode();
        let e2 = sign_envelope(&signer_key(seed_b), "bob", "sync", &p2, ev2, NOW);
        let Ok(IngestOutcome::Conflict(report_id)) =
            store.ingest(IngressPath::Remote, &e2, "peer-bob", NOW)
        else {
            prop_assert!(false, "concurrent child must produce Conflict");
            return Ok(());
        };

        prop_assert!(store.is_diverged(&obj_id));
        prop_assert_eq!(store.open_report(&obj_id), Some(report_id));
        prop_assert_eq!(store.open_report_count(), 1);
        let stored = store.report(&report_id).expect("report must be stored");
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(stored.report.base.clone(), vec![ev0]);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(expected_key, conflict_key(&[ev1, ev2]));

        // Silent merge without `resolves` must be refused.
        let p_silent = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: vec![ev1, ev2],
            body: Vec::new(),
        }
        .encode();
        let e_silent = sign_envelope(&signer_key(seed_a), "alice", "sync", &p_silent, ev_silent, NOW);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_silent, "local", NOW),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // Single-parent version claiming a resolution must be refused.
        let p_spurious = VersionHeader {
            object_id: obj_id,
            resolves: Some(expected_key),
            parents: vec![ev1],
            body: Vec::new(),
        }
        .encode();
        let e_spurious = sign_envelope(&signer_key(seed_a), "alice", "sync", &p_spurious, ev_spurious, NOW);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_spurious, "local", NOW),
            Err(IngestError::NotAResolution { named: expected_key })
        );

        // Explicit resolution collapses heads and resolves the report.
        let p_res = VersionHeader {
            object_id: obj_id,
            resolves: Some(expected_key),
            parents: vec![ev1, ev2],
            body: body_res,
        }
        .encode();
        let e_res = sign_envelope(&signer_key(seed_a), "alice", "sync", &p_res, ev_res, NOW);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_res, "local", NOW),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj_id));
        prop_assert_eq!(store.open_report_count(), 0);
        prop_assert_eq!(store.heads(&obj_id), vec![ev_res]);
        let resolved = store.report(&report_id).expect("resolved report retained");
        prop_assert_eq!(
            resolved.status,
            ReportStatus::Resolved {
                by: ev_res,
                at: NOW,
            }
        );
    }

    #[test]
    fn prop_unrelated_object_continues_sync_while_object_a_diverged(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        obj_a in any::<ObjectId>(),
        salt in any::<[u8; 31]>(),
    ) {
        let mut obj_b = obj_a;
        obj_b[0] ^= 0xFF;

        let mut store = ConflictStore::new(make_signers(seed_a, seed_b), FRESHNESS, RETENTION);

        let a1 = make_event_id(10, salt);
        let a2 = make_event_id(11, salt);
        let b1 = make_event_id(20, salt);
        let b2 = make_event_id(21, salt);

        let pa1 = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: b"a1".to_vec(),
        }
        .encode();
        let pa2 = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: b"a2".to_vec(),
        }
        .encode();
        let ea1 = sign_envelope(&signer_key(seed_a), "alice", "sync", &pa1, a1, NOW);
        let ea2 = sign_envelope(&signer_key(seed_b), "bob", "sync", &pa2, a2, NOW);

        prop_assert_eq!(
            store.ingest(IngressPath::Local, &ea1, "local", NOW),
            Ok(IngestOutcome::Applied)
        );
        let Ok(IngestOutcome::Conflict(report_a)) =
            store.ingest(IngressPath::Remote, &ea2, "peer-bob", NOW)
        else {
            prop_assert!(false, "object A must diverge");
            return Ok(());
        };

        // Object B must sync linearly without interference.
        let pb1 = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: Vec::new(),
            body: b"b1".to_vec(),
        }
        .encode();
        let pb2 = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![b1],
            body: b"b2".to_vec(),
        }
        .encode();
        let eb1 = sign_envelope(&signer_key(seed_a), "alice", "sync", &pb1, b1, NOW);
        let eb2 = sign_envelope(&signer_key(seed_b), "bob", "sync", &pb2, b2, NOW);

        prop_assert_eq!(
            store.ingest(IngressPath::Local, &eb1, "local", NOW),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &eb2, "peer-bob", NOW),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_b));
        prop_assert_eq!(store.heads(&obj_b), vec![b2]);
        prop_assert_eq!(store.open_report(&obj_a), Some(report_a));
    }
}
