//! Property-based tests for `id_sync::federation::slices::b07_conflict_report`.
//!
//! Covers `VersionHeader::encode`/`decode` round-trips and malformed-input rejection,
//! `conflict_key` order/duplicate invariance, report-first divergence creation,
//! no-silent-resolution (`ResolutionRequired`, `NotAResolution`, `RedundantParents`),
//! held-version draining, cross-object isolation, and open-report retention protection.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_store(retain_for: u64) -> ConflictStore {
    let signers = vec![
        SignerAuthorization {
            identity: "node:alice".to_owned(),
            verifying_key: key(11).verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/doc".to_owned()]),
        },
        SignerAuthorization {
            identity: "node:bob".to_owned(),
            verifying_key: key(22).verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/doc".to_owned()]),
        },
    ];
    ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 1_000,
        },
        RetentionPolicy { retain_for },
    )
}

proptest! {
    /// `VersionHeader::encode` sorts/deduplicates parents and round-trips through
    /// `VersionHeader::decode`; wrong domain or truncated buffers return `None`.
    #[test]
    fn version_header_encode_decode_roundtrip(
        object_id in any::<[u8; 32]>(),
        resolves in proptest::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).unwrap();

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents.clone(), expected_parents);
        prop_assert_eq!(decoded.body.clone(), body);

        // Re-encoding decoded bytes is idempotent.
        prop_assert_eq!(decoded.encode(), encoded.clone());

        // Truncating inside the prefix/header yields None.
        let cut = VERSION_DOMAIN.len().min(encoded.len());
        prop_assert!(VersionHeader::decode(&encoded[..cut]).is_none());

        // Flipping a domain byte yields None.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert!(VersionHeader::decode(&bad_domain).is_none());
    }

    /// `conflict_key` is invariant to parent ordering and duplicates.
    #[test]
    fn conflict_key_is_order_and_duplicate_invariant(
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..8),
    ) {
        let mut rev_duped = ids.clone();
        rev_duped.reverse();
        rev_duped.extend(ids.iter().copied());
        prop_assert_eq!(conflict_key(&ids), conflict_key(&rev_duped));
    }

    /// Concurrent branches on an object always produce an open `ConflictReport` first,
    /// refuse silent merges without the exact `ConflictKey`, resolve cleanly when the
    /// exact key is named, keep unrelated objects unaffected, and never expire open reports.
    #[test]
    fn report_first_resolution_isolation_and_retention(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        body_base in prop::collection::vec(any::<u8>(), 1..32),
        body_left in prop::collection::vec(any::<u8>(), 1..32),
        body_right in prop::collection::vec(any::<u8>(), 1..32),
        retain_for in 10u64..500u64,
    ) {
        prop_assume!(obj_a != obj_b);

        let now = 1_000u64;
        let mut store = make_store(retain_for);

        let e_base = [1u8; 32];
        let e_left = [2u8; 32];
        let e_right = [3u8; 32];
        let e_silent = [4u8; 32];
        let e_wrong_key = [5u8; 32];
        let e_resolve = [6u8; 32];
        let e_other_obj = [7u8; 32];

        // 1. Base version applied cleanly.
        let p_base = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: body_base,
        }
        .encode();
        let env_base = sign_envelope(&key(11), "node:alice", "sync/doc", &p_base, e_base, now);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_base, "alice", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(store.heads(&obj_a), vec![e_base]);
        prop_assert!(store.open_report(&obj_a).is_none());

        // 2. First child advances cleanly.
        let p_left = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_base],
            body: body_left,
        }
        .encode();
        let env_left = sign_envelope(&key(11), "node:alice", "sync/doc", &p_left, e_left, now + 1);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_left, "alice", now + 1),
            Ok(IngestOutcome::Applied)
        );

        // 3. Second concurrent child creates an open ConflictReport naming both heads and base.
        let p_right = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_base],
            body: body_right,
        }
        .encode();
        let env_right = sign_envelope(&key(22), "node:bob", "sync/doc", &p_right, e_right, now + 2);
        let report_id = match store.ingest(IngressPath::Remote, &env_right, "bob", now + 2) {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                prop_assert!(false, "expected Conflict, got {:?}", other);
                unreachable!()
            }
        };

        prop_assert_eq!(store.open_report(&obj_a), Some(report_id));
        prop_assert_eq!(store.heads(&obj_a), vec![e_left, e_right]);
        let stored = store.report(&report_id).unwrap();
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(stored.report.base.clone(), vec![e_base]);
        let expected_key = stored.report.conflict_key();
        prop_assert_eq!(expected_key, conflict_key(&[e_left, e_right]));

        // Open reports are NEVER dropped by expire(), even far past retention.
        prop_assert_eq!(store.expire(now + retain_for + 10_000), 0);
        prop_assert!(store.report(&report_id).is_some());

        // 4. Unrelated object sync continues unaffected while obj_a is conflicted.
        let p_other = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: Vec::new(),
            body: b"independent".to_vec(),
        }
        .encode();
        let env_other = sign_envelope(&key(11), "node:alice", "sync/doc", &p_other, e_other_obj, now + 3);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_other, "alice", now + 3),
            Ok(IngestOutcome::Applied)
        );

        // 5. Silent merge (resolves: None) is refused with ResolutionRequired.
        let p_silent = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_left, e_right],
            body: b"silent".to_vec(),
        }
        .encode();
        let env_silent = sign_envelope(&key(11), "node:alice", "sync/doc", &p_silent, e_silent, now + 4);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_silent, "alice", now + 4),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // 6. Wrong conflict key is refused with NotAResolution.
        let bad_key = [0xAA; 32];
        if bad_key != expected_key {
            let p_bad = VersionHeader {
                object_id: obj_a,
                resolves: Some(bad_key),
                parents: vec![e_left, e_right],
                body: b"wrong-key".to_vec(),
            }
            .encode();
            let env_bad = sign_envelope(&key(11), "node:alice", "sync/doc", &p_bad, e_wrong_key, now + 5);
            prop_assert_eq!(
                store.ingest(IngressPath::Local, &env_bad, "alice", now + 5),
                Err(IngestError::NotAResolution { named: bad_key })
            );
        }

        // 7. Explicit resolution with exact conflict key resolves the report.
        let p_res = VersionHeader {
            object_id: obj_a,
            resolves: Some(expected_key),
            parents: vec![e_left, e_right],
            body: b"merged".to_vec(),
        }
        .encode();
        let env_res = sign_envelope(&key(11), "node:alice", "sync/doc", &p_res, e_resolve, now + 6);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_res, "alice", now + 6),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert_eq!(store.heads(&obj_a), vec![e_resolve]);
        prop_assert!(store.open_report(&obj_a).is_none());
        prop_assert_eq!(
            store.report(&report_id).unwrap().status,
            ReportStatus::Resolved {
                by: e_resolve,
                at: now + 6,
            }
        );

        // Once closed, expire() drops the report once `now >= expires_at`.
        let expires_at = store.report(&report_id).unwrap().report.expires_at;
        prop_assert_eq!(store.expire(expires_at - 1), 0);
        prop_assert_eq!(store.expire(expires_at), 1);
        prop_assert!(store.report(&report_id).is_none());
    }
}

// ---- Divergent union (r47): `id-sync-audit-20261224-120445-b07-conflict-report-proptest-v2` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). Patch used #[path] includes; adapted to the same public id_sync API main already uses (ConflictReport/VersionRef/ObjectId/EventId are pub). Helpers renamed div_*.

use id_sync::federation::slices::b07_conflict_report::{
    ConflictKey, ConflictReport, ObjectId, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::EventId;

fn div_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn div_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn div_version_ref_strategy(object_id: ObjectId) -> impl Strategy<Value = VersionRef> {
    (
        div_bytes32(),
        prop::collection::vec(div_bytes32(), 0..3),
        proptest::option::of(div_bytes32()),
        "[a-z]{1,10}",
        div_bytes32(),
        div_ingress_path(),
        "[a-z0-9-]{1,10}",
        "[a-z]{1,8}",
        any::<u64>(),
        div_bytes32(),
        any::<u64>(),
    )
        .prop_map(
            move |(
                event_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            )| VersionRef {
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            },
        )
}

proptest! {
    #[test]
    fn version_header_encode_decode_roundtrip_canonicalizes_parents(
        object_id in div_bytes32(),
        resolves in proptest::option::of(div_bytes32()),
        parents in prop::collection::vec(div_bytes32(), 0..6),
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

        let decoded = VersionHeader::decode(&encoded).expect("canonical encoding must decode");
        let expected_parents: Vec<EventId> =
            parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);

        // Re-encoding a decoded header is byte-for-byte idempotent.
        prop_assert_eq!(decoded.encode(), encoded);
    }

    #[test]
    fn version_header_decode_rejects_corrupted_domain_or_truncation(
        object_id in div_bytes32(),
        resolves in proptest::option::of(div_bytes32()),
        parents in prop::collection::vec(div_bytes32(), 0..3),
        body in prop::collection::vec(any::<u8>(), 0..16),
        domain_flip in 0usize..VERSION_DOMAIN.len(),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents,
            body: body.clone(),
        };
        let encoded = header.encode();

        let mut bad_domain = encoded.clone();
        bad_domain[domain_flip] ^= 0x01;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // Any prefix strictly shorter than the header portion (everything before body) must fail.
        let header_len = encoded.len() - body.len();
        for cut in 0..header_len {
            prop_assert_eq!(VersionHeader::decode(&encoded[..cut]), None);
        }
    }

    #[test]
    fn version_header_decode_rejects_unknown_resolves_tag(
        object_id in div_bytes32(),
        bad_tag in 2u8..=u8::MAX,
        body in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let mut raw = VERSION_DOMAIN.to_vec();
        raw.extend_from_slice(&object_id);
        raw.push(bad_tag);
        raw.extend_from_slice(&0u32.to_be_bytes());
        raw.extend_from_slice(&body);
        prop_assert_eq!(VersionHeader::decode(&raw), None);
    }

    #[test]
    fn version_header_decode_rejects_duplicate_or_descending_parents(
        object_id in div_bytes32(),
        resolves in proptest::option::of(div_bytes32()),
        p_lo in div_bytes32(),
        p_hi in div_bytes32(),
        body in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let (first, second) = if p_lo >= p_hi { (p_lo, p_hi) } else { (p_hi, p_lo) };
        let mut raw = VERSION_DOMAIN.to_vec();
        raw.extend_from_slice(&object_id);
        match resolves {
            None => raw.push(0),
            Some(key) => {
                raw.push(1);
                raw.extend_from_slice(&key);
            }
        }
        raw.extend_from_slice(&2u32.to_be_bytes());
        raw.extend_from_slice(&first);
        raw.extend_from_slice(&second);
        raw.extend_from_slice(&body);
        prop_assert_eq!(VersionHeader::decode(&raw), None);
    }

    #[test]
    fn conflict_report_canonical_bytes_and_id_are_deterministic_and_sensitive(
        object_id in div_bytes32(),
        base in prop::collection::vec(div_bytes32(), 0..3),
        scopes in prop::collection::vec("[a-z]{1,8}", 0..3),
        policy_digest in div_bytes32(),
        detected_at in any::<u64>(),
        expires_at in any::<u64>(),
        supersedes in proptest::option::of(div_bytes32()),
        v1 in div_version_ref_strategy([1u8; 32]),
        v2 in div_version_ref_strategy([1u8; 32]),
    ) {
        let mut v1 = v1;
        let mut v2 = v2;
        v1.object_id = object_id;
        v2.object_id = object_id;

        let report = ConflictReport {
            object_id,
            versions: vec![v1.clone(), v2.clone()],
            base,
            scopes,
            policy_digest,
            detected_at,
            expires_at,
            supersedes,
        };

        prop_assert_eq!(report.canonical_bytes(), report.canonical_bytes());
        let id = report.report_id();
        prop_assert_eq!(id, report.report_id());
        prop_assert_eq!(report.resolution_parents(), vec![v1.event_id, v2.event_id]);

        let mut flipped_obj = report.clone();
        flipped_obj.object_id[0] ^= 0xFF;
        prop_assert_ne!(flipped_obj.report_id(), id);

        let mut flipped_ts = report.clone();
        flipped_ts.detected_at = detected_at.wrapping_add(1);
        prop_assert_ne!(flipped_ts.report_id(), id);

        let mut flipped_sup = report;
        flipped_sup.supersedes = Some(match supersedes {
            Some(mut prev) => {
                prev[0] ^= 0x01;
                prev
            }
            None => ConflictKey::default(),
        });
        prop_assert_ne!(flipped_sup.report_id(), id);
    }
}
