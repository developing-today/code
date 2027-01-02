//! Round-2 property-based audit tests for [`id_sync::federation::slices::b07_conflict_report`].
//!
//! Covers complementary invariants across encoding, policy digests, and DAG rules:
//! - Canonical parent sorting/deduplication and malformed-wire rejection in `VersionHeader`
//! - Order-invariance and parameter sensitivity of `policy_digest`
//! - 3-way divergence report supersession, common-base tracking, and open-report expiry immunity
//! - Structural DAG refusals: self-parent, `ForeignParent`, and `RedundantParents`
//! - Per-object isolation while another object carries an open conflict
//! - Out-of-order held resolution draining automatically with report-first audit ordering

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

fn make_store(sk: &SigningKey, signer: &str, scope: &str, retain_for: u64) -> ConflictStore {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    ConflictStore::new(
        vec![SignerAuthorization {
            identity: signer.to_owned(),
            verifying_key: sk.verifying_key().to_bytes(),
            scopes,
        }],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        },
        RetentionPolicy { retain_for },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `VersionHeader::encode` canonicalizes parents into strictly ascending
    /// distinct order, while `decode` rejects unknown `resolves` tags, unsorted
    /// or duplicate parents, truncated payloads, and `u32::MAX` parent counts.
    #[test]
    fn prop_version_header_canonical_encoding_and_malformed_rejection(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in proptest::collection::vec(any::<[u8; 32]>(), 0..=6),
        body in proptest::collection::vec(any::<u8>(), 0..=64),
        bad_tag in 2_u8..=u8::MAX,
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);
        prop_assert!(decoded.is_some());

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if let Some(d) = decoded {
            prop_assert_eq!(d.object_id, object_id);
            prop_assert_eq!(d.resolves, resolves);
            prop_assert_eq!(d.parents, expected_parents);
            prop_assert_eq!(d.body, body);
        }

        // Corrupting the resolves tag to >= 2 must fail decoding.
        let tag_offset = VERSION_DOMAIN.len() + 32;
        let mut with_bad_tag = encoded.clone();
        with_bad_tag[tag_offset] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&with_bad_tag), None);

        // Truncating before the header ends must fail decoding.
        let header_prefix_len = VERSION_DOMAIN.len() + 32 + 1 + if resolves.is_some() { 32 } else { 0 } + 4;
        if header_prefix_len > 0 {
            prop_assert_eq!(VersionHeader::decode(&encoded[..header_prefix_len - 1]), None);
        }

        // Constructing raw bytes with duplicate parents must be rejected.
        let mut dup_raw = VERSION_DOMAIN.to_vec();
        dup_raw.extend_from_slice(&object_id);
        dup_raw.push(0);
        dup_raw.extend_from_slice(&2_u32.to_be_bytes());
        dup_raw.extend_from_slice(&[0x42_u8; 32]);
        dup_raw.extend_from_slice(&[0x42_u8; 32]);
        prop_assert_eq!(VersionHeader::decode(&dup_raw), None);

        // Constructing raw bytes with u32::MAX parent_count against empty remainder must fail cleanly.
        let mut huge_count = VERSION_DOMAIN.to_vec();
        huge_count.extend_from_slice(&object_id);
        huge_count.push(0);
        huge_count.extend_from_slice(&u32::MAX.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&huge_count), None);
    }

    /// `policy_digest` is invariant under signer ordering and changes when
    /// freshness or retention parameters change.
    #[test]
    fn prop_policy_digest_order_invariance_and_sensitivity(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        max_age in 1_u64..100_000,
        max_skew in 0_u64..10_000,
        retain_for in 1_u64..100_000,
    ) {
        prop_assume!(k1 != k2);
        let mut s1 = BTreeSet::new();
        s1.insert("scope-a".to_owned());
        let mut s2 = BTreeSet::new();
        s2.insert("scope-b".to_owned());

        let auth1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: k1,
            scopes: s1,
        };
        let auth2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: k2,
            scopes: s2,
        };

        let fresh = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let ret = RetentionPolicy { retain_for };

        let d_ab = policy_digest(&[auth1.clone(), auth2.clone()], fresh, ret);
        let d_ba = policy_digest(&[auth2.clone(), auth1.clone()], fresh, ret);
        prop_assert_eq!(d_ab, d_ba);

        let d_diff_age = policy_digest(
            &[auth1.clone(), auth2.clone()],
            FreshnessWindow {
                max_age: max_age + 1,
                max_future_skew: max_skew,
            },
            ret,
        );
        prop_assert_ne!(d_ab, d_diff_age);

        let d_diff_ret = policy_digest(
            &[auth1, auth2],
            fresh,
            RetentionPolicy {
                retain_for: retain_for + 1,
            },
        );
        prop_assert_ne!(d_ab, d_diff_ret);
    }

    /// A 3-way divergence supersedes the initial 2-way report, records the
    /// shared `base`, allows expiring the superseded report, and never drops
    /// the open report even at `u64::MAX`.
    #[test]
    fn prop_three_way_supersession_common_base_and_open_expiry_immunity(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_root in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        ev_c in any::<[u8; 32]>(),
        t0 in 100_u64..10_000,
        retain_for in 10_u64..500,
    ) {
        let distinct: BTreeSet<[u8; 32]> = [ev_root, ev_a, ev_b, ev_c].into_iter().collect();
        prop_assume!(distinct.len() == 4);

        let sk = SigningKey::from_bytes(&seed);
        let signer = "node-1";
        let scope = "main";
        let mut store = make_store(&sk, signer, scope, retain_for);

        let env_root = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: b"root".to_vec(),
            }
            .encode(),
            ev_root,
            t0,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_root, "local", t0),
            Ok(IngestOutcome::Applied)
        );

        let env_a = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![ev_root],
                body: b"branch-a".to_vec(),
            }
            .encode(),
            ev_a,
            t0 + 1,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_a, "peer-a", t0 + 1),
            Ok(IngestOutcome::Applied)
        );

        let env_b = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![ev_root],
                body: b"branch-b".to_vec(),
            }
            .encode(),
            ev_b,
            t0 + 2,
        );
        let r1 = match store.ingest(IngressPath::Remote, &env_b, "peer-b", t0 + 2) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => {
                prop_assert!(false, "expected initial Conflict, got {other:?}");
                return Ok(());
            }
        };

        let env_c = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![ev_root],
                body: b"branch-c".to_vec(),
            }
            .encode(),
            ev_c,
            t0 + 3,
        );
        let r2 = match store.ingest(IngressPath::Remote, &env_c, "peer-c", t0 + 3) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => {
                prop_assert!(false, "expected superseded Conflict, got {other:?}");
                return Ok(());
            }
        };
        prop_assert_ne!(r1, r2);
        prop_assert_eq!(store.open_report(&object_id), Some(r2));

        if let Some(stored_r1) = store.report(&r1) {
            prop_assert_eq!(stored_r1.status, ReportStatus::Superseded { by: r2 });
            prop_assert_eq!(stored_r1.report.base.as_slice(), &[ev_root]);
        } else {
            prop_assert!(false, "r1 must be stored");
        }

        if let Some(stored_r2) = store.report(&r2) {
            prop_assert_eq!(stored_r2.status, ReportStatus::Open);
            prop_assert_eq!(stored_r2.report.supersedes, Some(r1));
            prop_assert_eq!(stored_r2.report.base.as_slice(), &[ev_root]);
            prop_assert_eq!(stored_r2.report.resolution_parents().len(), 3);
        } else {
            prop_assert!(false, "r2 must be stored");
        }

        let summary = store.summary();
        prop_assert_eq!(summary.open_reports, 1);
        prop_assert_eq!(summary.superseded_reports, 1);
        prop_assert_eq!(summary.diverged_objects, 1);

        // Expiring at u64::MAX drops only the superseded report; open report is immune.
        let dropped = store.expire(u64::MAX);
        prop_assert_eq!(dropped, 1);
        prop_assert!(store.report(&r1).is_none());
        prop_assert!(store.report(&r2).is_some());
        prop_assert_eq!(store.open_report_count(), 1);
    }

    /// Structural DAG errors are enforced: self-parent -> `MalformedVersion`,
    /// cross-object parent -> `ForeignParent`, and ancestor+descendant merge ->
    /// `RedundantParents`.
    #[test]
    fn prop_self_foreign_and_redundant_parent_refusals(
        seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        ev_root in any::<[u8; 32]>(),
        ev_child in any::<[u8; 32]>(),
        ev_self in any::<[u8; 32]>(),
        ev_foreign in any::<[u8; 32]>(),
        ev_redundant in any::<[u8; 32]>(),
        t0 in 100_u64..10_000,
    ) {
        prop_assume!(obj_a != obj_b);
        let distinct: BTreeSet<[u8; 32]> = [ev_root, ev_child, ev_self, ev_foreign, ev_redundant]
            .into_iter()
            .collect();
        prop_assume!(distinct.len() == 5);

        let sk = SigningKey::from_bytes(&seed);
        let signer = "node-1";
        let scope = "main";
        let mut store = make_store(&sk, signer, scope, 300);

        // Self-parent is malformed.
        let env_self = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: vec![ev_self],
                body: b"self".to_vec(),
            }
            .encode(),
            ev_self,
            t0,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_self, "local", t0),
            Err(IngestError::MalformedVersion)
        );

        // Apply root -> child on obj_a.
        let env_root = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"root".to_vec(),
            }
            .encode(),
            ev_root,
            t0,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_root, "local", t0),
            Ok(IngestOutcome::Applied)
        );

        let env_child = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: vec![ev_root],
                body: b"child".to_vec(),
            }
            .encode(),
            ev_child,
            t0 + 1,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_child, "local", t0 + 1),
            Ok(IngestOutcome::Applied)
        );

        // Referencing obj_a's root from obj_b fails with ForeignParent.
        let env_foreign = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_b,
                resolves: None,
                parents: vec![ev_root],
                body: b"foreign".to_vec(),
            }
            .encode(),
            ev_foreign,
            t0 + 2,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_foreign, "peer", t0 + 2),
            Err(IngestError::ForeignParent(ev_root))
        );

        // Merging [ev_root, ev_child] (where ev_child descends from ev_root) fails with RedundantParents.
        let key = conflict_key(&[ev_root, ev_child]);
        let env_redundant = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_a,
                resolves: Some(key),
                parents: vec![ev_root, ev_child],
                body: b"redundant".to_vec(),
            }
            .encode(),
            ev_redundant,
            t0 + 3,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_redundant, "peer", t0 + 3),
            Err(IngestError::RedundantParents)
        );
    }

    /// An open conflict on `obj_a` never blocks, holds, or disturbs linear
    /// sync on an unrelated object `obj_b`.
    #[test]
    fn prop_unrelated_object_sync_continues_during_conflict(
        seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        a1 in any::<[u8; 32]>(),
        a2 in any::<[u8; 32]>(),
        b1 in any::<[u8; 32]>(),
        b2 in any::<[u8; 32]>(),
        t0 in 100_u64..10_000,
    ) {
        prop_assume!(obj_a != obj_b);
        let distinct: BTreeSet<[u8; 32]> = [a1, a2, b1, b2].into_iter().collect();
        prop_assume!(distinct.len() == 4);

        let sk = SigningKey::from_bytes(&seed);
        let signer = "node-1";
        let scope = "main";
        let mut store = make_store(&sk, signer, scope, 300);

        let env_a1 = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"a1".to_vec(),
            }
            .encode(),
            a1,
            t0,
        );
        let env_a2 = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"a2".to_vec(),
            }
            .encode(),
            a2,
            t0 + 1,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_a1, "p1", t0),
            Ok(IngestOutcome::Applied)
        );
        let open_a = match store.ingest(IngressPath::Remote, &env_a2, "p2", t0 + 1) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => {
                prop_assert!(false, "expected conflict on obj_a, got {other:?}");
                return Ok(());
            }
        };

        // Unrelated obj_b advances cleanly.
        let env_b1 = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_b,
                resolves: None,
                parents: Vec::new(),
                body: b"b1".to_vec(),
            }
            .encode(),
            b1,
            t0 + 2,
        );
        let env_b2 = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id: obj_b,
                resolves: None,
                parents: vec![b1],
                body: b"b2".to_vec(),
            }
            .encode(),
            b2,
            t0 + 3,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_b1, "p1", t0 + 2),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_b2, "p2", t0 + 3),
            Ok(IngestOutcome::Applied)
        );

        prop_assert!(!store.is_diverged(&obj_b));
        prop_assert_eq!(store.heads(&obj_b), vec![b2]);
        prop_assert_eq!(store.open_report(&obj_a), Some(open_a));
        prop_assert_eq!(store.heads(&obj_a).len(), 2);
    }

    /// A resolution arriving before one of its parents is held, and once the
    /// missing parent arrives the store reports the conflict first and then
    /// automatically drains and applies the held resolution.
    #[test]
    fn prop_held_resolution_drains_after_report_first(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_root in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        ev_res in any::<[u8; 32]>(),
        t0 in 100_u64..10_000,
    ) {
        let distinct: BTreeSet<[u8; 32]> = [ev_root, ev_a, ev_b, ev_res].into_iter().collect();
        prop_assume!(distinct.len() == 4);

        let sk = SigningKey::from_bytes(&seed);
        let signer = "node-1";
        let scope = "main";
        let mut store = make_store(&sk, signer, scope, 300);

        let env_root = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: b"root".to_vec(),
            }
            .encode(),
            ev_root,
            t0,
        );
        let env_a = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![ev_root],
                body: b"a".to_vec(),
            }
            .encode(),
            ev_a,
            t0 + 1,
        );
        let env_res = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: Some(conflict_key(&[ev_a, ev_b])),
                parents: vec![ev_a, ev_b],
                body: b"merged".to_vec(),
            }
            .encode(),
            ev_res,
            t0 + 2,
        );
        let env_b = sign_envelope(
            &sk,
            signer,
            scope,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![ev_root],
                body: b"b".to_vec(),
            }
            .encode(),
            ev_b,
            t0 + 3,
        );

        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_root, "local", t0),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_a, "peer-a", t0 + 1),
            Ok(IngestOutcome::Applied)
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_res, "peer-res", t0 + 2),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&ev_res));
        prop_assert_eq!(store.held_count(), 1);

        // Arriving branch b creates the conflict report first, then drains ev_res.
        let report_id = match store.ingest(IngressPath::Remote, &env_b, "peer-b", t0 + 3) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => {
                prop_assert!(false, "expected Conflict outcome for branch b, got {other:?}");
                return Ok(());
            }
        };

        prop_assert!(!store.is_held(&ev_res));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.heads(&object_id), vec![ev_res]);
        prop_assert_eq!(store.summary().resolved_reports, 1);

        // Audit log must record ReportCreated strictly before Resolved for report_id.
        let created_pos = store.audit().iter().position(|e| {
            matches!(
                e,
                AuditEntry::ReportCreated { report_id: rid, .. } if *rid == report_id
            )
        });
        let resolved_pos = store.audit().iter().position(|e| {
            matches!(
                e,
                AuditEntry::Resolved { report_id: rid, by, .. } if *rid == report_id && *by == ev_res
            )
        });
        prop_assert!(created_pos.is_some());
        prop_assert!(resolved_pos.is_some());
        if let (Some(c), Some(r)) = (created_pos, resolved_pos) {
            prop_assert!(c < r);
        }
    }
}
