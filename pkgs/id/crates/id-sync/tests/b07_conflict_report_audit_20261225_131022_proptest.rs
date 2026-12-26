//! Property-based invariants for `id_sync::federation::slices::b07_conflict_report` (Refs #10248, #4406, #20785).
//!
//! Covers `VersionHeader` canonical encode/decode round-trips and malformed-wire
//! rejection, set-invariant `conflict_key`, order-independent `policy_digest`,
//! divergence report creation/supersession/resolution, `ResolutionRequired` /
//! `NotAResolution` / `ForeignParent` / `RedundantParents` error paths, out-of-order
//! parent holding and draining, and retention expiry preserving open reports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VERSION_DOMAIN,
    VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

const NOW: u64 = 10_000;
const FRESHNESS: FreshnessWindow = FreshnessWindow {
    max_age: 600,
    max_future_skew: 30,
};
const RETENTION: RetentionPolicy = RetentionPolicy { retain_for: 1_000 };

fn make_store(seed: u8) -> (ConflictStore, SigningKey) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: std::iter::once("sync".to_owned()).collect(),
    };
    (ConflictStore::new(vec![auth], FRESHNESS, RETENTION), sk)
}

fn sign_version(
    sk: &SigningKey,
    event_id: EventId,
    header: &VersionHeader,
    issued_at: u64,
) -> id_sync::federation::slices::b32_ingest_gate::Envelope {
    let payload = header.encode();
    sign_envelope(sk, "alice", "sync", &payload, event_id, issued_at)
}

proptest! {
    #[test]
    fn version_header_encode_decode_canonicalizes_parents(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let raw = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = raw.encode();
        let decoded = VersionHeader::decode(&encoded).unwrap();
        let expected_parents: Vec<EventId> =
            parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();

        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);
        // Re-encoding the canonical decoded header is byte-identical.
        prop_assert_eq!(decoded.encode(), encoded);
    }

    #[test]
    fn version_header_decode_rejects_bad_tag_domain_and_unsorted_parents(
        object_id in any::<[u8; 32]>(),
        bad_tag in 2u8..=255,
        p_lo in any::<[u8; 32]>(),
        p_hi in any::<[u8; 32]>(),
    ) {
        // Unknown resolves tag >= 2.
        let mut bad = VERSION_DOMAIN.to_vec();
        bad.extend_from_slice(&object_id);
        bad.push(bad_tag);
        bad.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&bad), None);

        // Wrong domain prefix.
        let mut wrong_domain = b"id-sync/b07-version/v0".to_vec();
        wrong_domain.extend_from_slice(&object_id);
        wrong_domain.push(0);
        wrong_domain.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Non-strictly-ascending parents (equal or descending).
        let (first, second) = if p_lo >= p_hi { (p_lo, p_hi) } else { (p_hi, p_lo) };
        let mut unsorted = VERSION_DOMAIN.to_vec();
        unsorted.extend_from_slice(&object_id);
        unsorted.push(0);
        unsorted.extend_from_slice(&2u32.to_be_bytes());
        unsorted.extend_from_slice(&first);
        unsorted.extend_from_slice(&second);
        prop_assert_eq!(VersionHeader::decode(&unsorted), None);
    }

    #[test]
    fn conflict_key_is_set_invariant(
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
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
    fn policy_digest_is_signer_order_independent_and_retention_sensitive(
        seeds in prop::collection::vec(1u8..=250, 1..=5),
        retain_a in 1u64..=10_000,
        retain_b in 1u64..=10_000,
    ) {
        let auths: Vec<SignerAuthorization> = seeds
            .iter()
            .enumerate()
            .map(|(i, seed)| SignerAuthorization {
                identity: format!("signer-{i}"),
                verifying_key: SigningKey::from_bytes(&[*seed; 32]).verifying_key().to_bytes(),
                scopes: std::iter::once("sync".to_owned()).collect(),
            })
            .collect();
        let mut reversed = auths.clone();
        reversed.reverse();

        let d1 = policy_digest(&auths, FRESHNESS, RetentionPolicy { retain_for: retain_a });
        let d2 = policy_digest(&reversed, FRESHNESS, RetentionPolicy { retain_for: retain_a });
        prop_assert_eq!(d1, d2);

        if retain_a != retain_b {
            let d3 = policy_digest(&auths, FRESHNESS, RetentionPolicy { retain_for: retain_b });
            prop_assert_ne!(d1, d3);
        }
    }

    #[test]
    fn divergence_report_supersession_resolution_and_expiry_invariants(
        seed in 1u8..=200,
        object_id in any::<[u8; 32]>(),
        other_object_id in any::<[u8; 32]>(),
        body_root in prop::collection::vec(any::<u8>(), 1..=24),
        body_a in prop::collection::vec(any::<u8>(), 1..=24),
        body_b in prop::collection::vec(any::<u8>(), 1..=24),
        body_c in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        prop_assume!(object_id != other_object_id);
        let (mut store, sk) = make_store(seed);

        let e_root = [1u8; 32];
        let e_a = [2u8; 32];
        let e_b = [3u8; 32];
        let e_c = [4u8; 32];
        let e_merge_no_key = [5u8; 32];
        let e_merge_wrong_key = [6u8; 32];
        let e_merge_ok = [7u8; 32];
        let e_foreign = [8u8; 32];
        let e_redundant = [9u8; 32];

        // 1. Root version applies cleanly.
        let root_env = sign_version(
            &sk,
            e_root,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![],
                body: body_root,
            },
            NOW,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &root_env, "peer-1", NOW),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&object_id));

        // 2. First child advances single head without conflict.
        let env_a = sign_version(
            &sk,
            e_a,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_root],
                body: body_a,
            },
            NOW + 1,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_a, "peer-1", NOW + 1),
            Ok(IngestOutcome::Applied)
        );

        // 3. Second concurrent child triggers ConflictReport with common base = [e_root].
        let env_b = sign_version(
            &sk,
            e_b,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_root],
                body: body_b,
            },
            NOW + 2,
        );
        let r1 = match store.ingest(IngressPath::Remote, &env_b, "peer-2", NOW + 2) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => return Err(TestCaseError::fail(format!("expected Conflict, got {other:?}"))),
        };
        prop_assert!(store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report(&object_id), Some(r1));
        let stored_r1 = store.report(&r1).unwrap();
        prop_assert_eq!(stored_r1.status, ReportStatus::Open);
        prop_assert_eq!(stored_r1.report.base.as_slice(), &[e_root]);
        prop_assert_eq!(stored_r1.report.report_id(), r1);

        // 4. Open reports are never dropped by expire().
        prop_assert_eq!(store.expire(NOW + 100_000), 0);
        prop_assert!(store.report(&r1).is_some());

        // 5. Foreign parent on a different object is refused.
        let foreign_env = sign_version(
            &sk,
            e_foreign,
            &VersionHeader {
                object_id: other_object_id,
                resolves: None,
                parents: vec![e_a],
                body: b"foreign".to_vec(),
            },
            NOW + 3,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &foreign_env, "peer-1", NOW + 3),
            Err(IngestError::ForeignParent(e_a))
        );

        // 6. Third concurrent branch supersedes r1 with r2.
        let env_c = sign_version(
            &sk,
            e_c,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_root],
                body: body_c,
            },
            NOW + 4,
        );
        let r2 = match store.ingest(IngressPath::Hosted, &env_c, "peer-3", NOW + 4) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => return Err(TestCaseError::fail(format!("expected Conflict, got {other:?}"))),
        };
        prop_assert_ne!(r1, r2);
        prop_assert_eq!(
            store.report(&r1).unwrap().status,
            ReportStatus::Superseded { by: r2 }
        );
        prop_assert_eq!(store.report(&r2).unwrap().status, ReportStatus::Open);

        // 7. Merge without conflict key is refused with ResolutionRequired.
        let expected_key = store.report(&r2).unwrap().report.conflict_key();
        let no_key_env = sign_version(
            &sk,
            e_merge_no_key,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_a, e_b, e_c],
                body: b"silent".to_vec(),
            },
            NOW + 5,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &no_key_env, "peer-1", NOW + 5),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // 8. Merge naming wrong key is refused with NotAResolution.
        let wrong_key = [0xee; 32];
        let wrong_key_env = sign_version(
            &sk,
            e_merge_wrong_key,
            &VersionHeader {
                object_id,
                resolves: Some(wrong_key),
                parents: vec![e_a, e_b, e_c],
                body: b"wrong".to_vec(),
            },
            NOW + 6,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &wrong_key_env, "peer-1", NOW + 6),
            Err(IngestError::NotAResolution { named: wrong_key })
        );

        // 9. Redundant merge (e_a descends from e_root) is refused.
        let redundant_key = conflict_key(&[e_root, e_a]);
        let redundant_env = sign_version(
            &sk,
            e_redundant,
            &VersionHeader {
                object_id,
                resolves: Some(redundant_key),
                parents: vec![e_root, e_a],
                body: b"redundant".to_vec(),
            },
            NOW + 7,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &redundant_env, "peer-1", NOW + 7),
            Err(IngestError::RedundantParents)
        );

        // 10. Proper resolution collapses heads to 1 and closes r2.
        let ok_env = sign_version(
            &sk,
            e_merge_ok,
            &VersionHeader {
                object_id,
                resolves: Some(expected_key),
                parents: vec![e_a, e_b, e_c],
                body: b"resolved".to_vec(),
            },
            NOW + 8,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &ok_env, "peer-1", NOW + 8),
            Ok(IngestOutcome::Resolved(r2))
        );
        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.heads(&object_id), vec![e_merge_ok]);
        prop_assert_eq!(
            store.report(&r2).unwrap().status,
            ReportStatus::Resolved {
                by: e_merge_ok,
                at: NOW + 8,
            }
        );

        // 11. Both closed reports (r1 superseded, r2 resolved) expire after retention window.
        let dropped = store.expire(NOW + RETENTION.retain_for + 10);
        prop_assert_eq!(dropped, 2);
        prop_assert_eq!(store.open_report_count(), 0);
    }

    #[test]
    fn held_child_drains_automatically_when_parent_arrives(
        seed in 1u8..=200,
        object_id in any::<[u8; 32]>(),
    ) {
        let (mut store, sk) = make_store(seed);
        let e_parent = [10u8; 32];
        let e_child = [11u8; 32];

        let child_env = sign_version(
            &sk,
            e_child,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_parent],
                body: b"child".to_vec(),
            },
            NOW,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &child_env, "peer-1", NOW),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 1);

        let parent_env = sign_version(
            &sk,
            e_parent,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![],
                body: b"parent".to_vec(),
            },
            NOW + 1,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &parent_env, "peer-1", NOW + 1),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&object_id), vec![e_child]);
    }
}
