#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b07_conflict_report`.
//!
//! Covers `VersionHeader` canonical encode/decode round-trips and malformed-wire
//! rejections, order/duplicate invariance of `conflict_key` and `policy_digest`,
//! report-first divergence and explicit resolution in `ConflictStore`,
//! per-object isolation, out-of-order parent holding/draining, and retention
//! expiry semantics.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VERSION_DOMAIN,
    VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn make_signed_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: EventId,
    issued_at: u64,
    header: &VersionHeader,
) -> Envelope {
    let payload = header.encode();
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = key.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn version_header_encode_decode_canonical_roundtrip_and_rejections(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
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
        let decoded = VersionHeader::decode(&encoded).unwrap();

        let expected_parents: Vec<EventId> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);
        // Canonical re-encoding is idempotent.
        prop_assert_eq!(decoded.encode(), encoded.clone());

        // Wrong domain prefix fails.
        let mut wrong_domain = encoded.clone();
        wrong_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Unknown resolves tag fails.
        let mut unknown_tag = VERSION_DOMAIN.to_vec();
        unknown_tag.extend_from_slice(&object_id);
        unknown_tag.push(bad_tag);
        unknown_tag.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&unknown_tag), None);

        // Non-ascending (duplicate) parents in raw wire bytes fail.
        let mut dup_parents = VERSION_DOMAIN.to_vec();
        dup_parents.extend_from_slice(&object_id);
        dup_parents.push(0);
        dup_parents.extend_from_slice(&2u32.to_be_bytes());
        dup_parents.extend_from_slice(&[5u8; 32]);
        dup_parents.extend_from_slice(&[5u8; 32]);
        prop_assert_eq!(VersionHeader::decode(&dup_parents), None);

        // Truncated header fails.
        if encoded.len() > VERSION_DOMAIN.len() + 32 {
            prop_assert_eq!(VersionHeader::decode(&encoded[..VERSION_DOMAIN.len() + 10]), None);
        }
    }

    #[test]
    fn conflict_key_and_policy_digest_are_order_and_duplicate_insensitive(
        ids in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        max_age in 1u64..10_000u64,
        max_skew in 0u64..1_000u64,
        retain_for in 1u64..100_000u64,
    ) {
        let k1 = conflict_key(&ids);
        let mut rev = ids.clone();
        rev.reverse();
        prop_assert_eq!(k1, conflict_key(&rev));

        let mut dup = ids.clone();
        dup.extend_from_slice(&ids);
        prop_assert_eq!(k1, conflict_key(&dup));

        let s1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: [1u8; 32],
            scopes: BTreeSet::from(["world:a".to_owned()]),
        };
        let s2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: [2u8; 32],
            scopes: BTreeSet::from(["world:a".to_owned(), "world:b".to_owned()]),
        };
        let fw = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let ret = RetentionPolicy { retain_for };
        let d_ab = policy_digest(&[s1.clone(), s2.clone()], fw, ret);
        let d_ba = policy_digest(&[s2.clone(), s1.clone()], fw, ret);
        prop_assert_eq!(d_ab, d_ba);

        let d_other_ret = policy_digest(
            &[s1, s2],
            fw,
            RetentionPolicy {
                retain_for: retain_for.wrapping_add(1),
            },
        );
        prop_assert_ne!(d_ab, d_other_ret);
    }

    #[test]
    fn conflict_store_report_first_resolution_isolation_and_expiry(
        key_seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        retain_for in 10u64..1_000u64,
    ) {
        prop_assume!(obj_a != obj_b);
        let key = SigningKey::from_bytes(&key_seed);
        let signer = SignerAuthorization {
            identity: "node-a".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["world:sync".to_owned()]),
        };
        let mut store = ConflictStore::new(
            vec![signer],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
            RetentionPolicy { retain_for },
        );

        let v0: EventId = [0x10u8; 32];
        let v1: EventId = [0x20u8; 32];
        let v2: EventId = [0x30u8; 32];
        let v_silent: EventId = [0x40u8; 32];
        let v_wrong_key: EventId = [0x41u8; 32];
        let v_merge: EventId = [0x50u8; 32];
        let vb0: EventId = [0x60u8; 32];

        // 1. Base version applied cleanly.
        let e0 = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v0,
            100,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"v:base".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e0, "local", 100),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_a));

        // 2. Concurrent children v1 and v2 create an open ConflictReport.
        let e1 = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v1,
            101,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: vec![v0],
                body: b"v:branch-1".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e1, "peer-1", 101),
            Ok(IngestOutcome::Applied)
        );

        let e2 = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v2,
            102,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: vec![v0],
                body: b"v:branch-2".to_vec(),
            },
        );
        let outcome = store.ingest(IngressPath::Remote, &e2, "peer-2", 102).unwrap();
        let IngestOutcome::Conflict(report_id) = outcome else {
            prop_assert!(false, "expected Conflict outcome");
            return Ok(());
        };
        prop_assert!(store.is_diverged(&obj_a));
        prop_assert_eq!(store.open_report(&obj_a), Some(report_id));
        prop_assert_eq!(store.heads(&obj_a), vec![v1, v2]);
        let stored = store.report(&report_id).unwrap();
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(&stored.report.base, &vec![v0]);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(expected_key, conflict_key(&[v1, v2]));

        // Open report is never dropped by expire(u64::MAX).
        prop_assert_eq!(store.expire(u64::MAX), 0);
        prop_assert!(store.report(&report_id).is_some());

        // 3. Unrelated object continues unaffected.
        let eb = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            vb0,
            103,
            &VersionHeader {
                object_id: obj_b,
                resolves: None,
                parents: Vec::new(),
                body: b"v:other".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Internal, &eb, "peer-b", 103),
            Ok(IngestOutcome::Applied)
        );

        // 4. Silent merge without resolves key is refused.
        let e_silent = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v_silent,
            104,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: vec![v1, v2],
                body: b"v:silent".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_silent, "local", 104),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // 5. Merge naming wrong conflict key is refused.
        let mut wrong_key = expected_key;
        wrong_key[0] ^= 0xFF;
        let e_wrong = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v_wrong_key,
            105,
            &VersionHeader {
                object_id: obj_a,
                resolves: Some(wrong_key),
                parents: vec![v1, v2],
                body: b"v:wrong".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_wrong, "local", 105),
            Err(IngestError::NotAResolution { named: wrong_key })
        );

        // 6. Explicit resolution closes the open report and converges heads.
        let e_merge = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v_merge,
            106,
            &VersionHeader {
                object_id: obj_a,
                resolves: Some(expected_key),
                parents: vec![v1, v2],
                body: b"v:resolved".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_merge, "local", 106),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj_a));
        prop_assert_eq!(store.heads(&obj_a), vec![v_merge]);
        prop_assert_eq!(
            store.report(&report_id).unwrap().status,
            ReportStatus::Resolved {
                by: v_merge,
                at: 106,
            }
        );

        // 7. Closed report expires at detected_at + retain_for.
        prop_assert_eq!(store.expire(102 + retain_for - 1), 0);
        prop_assert_eq!(store.expire(102 + retain_for), 1);
        prop_assert!(store.report(&report_id).is_none());
    }

    #[test]
    fn conflict_store_holds_out_of_order_child_and_drains_on_parent_arrival(
        key_seed in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let signer = SignerAuthorization {
            identity: "node-a".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["world:sync".to_owned()]),
        };
        let mut store = ConflictStore::new(
            vec![signer],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
            RetentionPolicy { retain_for: 100 },
        );

        let v0: EventId = [0x01u8; 32];
        let v1: EventId = [0x02u8; 32];

        let child = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v1,
            201,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: vec![v0],
                body: b"v:child".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &child, "peer", 201),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&v1));
        prop_assert_eq!(store.held_count(), 1);

        let parent = make_signed_envelope(
            &key,
            "node-a",
            "world:sync",
            v0,
            200,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: Vec::new(),
                body: b"v:parent".to_vec(),
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &parent, "peer", 202),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&v1));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj), vec![v1]);
    }
}
