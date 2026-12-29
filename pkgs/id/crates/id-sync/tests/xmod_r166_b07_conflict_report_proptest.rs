//! Property-based tests for `id_sync::federation::slices::b07_conflict_report` (Refs #10248).
//!
//! Covers `VersionHeader` canonical encode/decode and malformed rejection,
//! `conflict_key` and `policy_digest` order invariance, divergence detection
//! and immutable report lifecycle (`Open` -> `Superseded` / `Resolved`),
//! merge/resolution enforcement, held-version draining, foreign/self-parent
//! rejection, per-object isolation, and closed-report expiry.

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

fn make_store(sk: &SigningKey, signer: &str, scope: &str, retain_for: u64) -> ConflictStore {
    let auth = SignerAuthorization {
        identity: signer.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: [scope.to_owned()].into_iter().collect(),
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

fn sign_version(
    sk: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: EventId,
    header: &VersionHeader,
    issued_at: u64,
) -> id_sync::federation::slices::b32_ingest_gate::Envelope {
    let payload = header.encode();
    sign_envelope(sk, signer, scope, &payload, event_id, issued_at)
}

proptest! {
    #[test]
    fn prop_version_header_encode_decode_roundtrip(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<EventId>(), 0..8),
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

        let expected_parents: Vec<EventId> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let expected = VersionHeader {
            object_id,
            resolves,
            parents: expected_parents,
            body,
        };
        let decoded = VersionHeader::decode(&encoded);
        prop_assert_eq!(decoded.as_ref(), Some(&expected));
        if let Some(ref d) = decoded {
            prop_assert_eq!(d.encode(), encoded);
        }
    }

    #[test]
    fn prop_version_header_decode_rejects_malformed(
        object_id in any::<[u8; 32]>(),
        p1 in any::<EventId>(),
        p2 in any::<EventId>(),
        bad_tag in 2u8..=255u8,
    ) {
        // Wrong domain prefix.
        prop_assert_eq!(VersionHeader::decode(b"wrong-domain"), None);

        // Unknown resolves tag.
        let mut bad_resolves = VERSION_DOMAIN.to_vec();
        bad_resolves.extend_from_slice(&object_id);
        bad_resolves.push(bad_tag);
        bad_resolves.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&bad_resolves), None);

        // Unsorted or duplicate parents rejected.
        let (hi, lo) = if p1 >= p2 { (p1, p2) } else { (p2, p1) };
        let mut unsorted = VERSION_DOMAIN.to_vec();
        unsorted.extend_from_slice(&object_id);
        unsorted.push(0u8);
        unsorted.extend_from_slice(&2u32.to_be_bytes());
        unsorted.extend_from_slice(&hi);
        unsorted.extend_from_slice(&lo);
        prop_assert_eq!(VersionHeader::decode(&unsorted), None);
    }

    #[test]
    fn prop_conflict_key_order_and_duplication_invariant(
        ids in prop::collection::vec(any::<EventId>(), 1..8),
    ) {
        let k1 = conflict_key(&ids);
        let mut rev = ids.clone();
        rev.reverse();
        prop_assert_eq!(k1, conflict_key(&rev));

        let mut dup = ids.clone();
        dup.extend_from_slice(&ids);
        prop_assert_eq!(k1, conflict_key(&dup));
    }

    #[test]
    fn prop_policy_digest_order_invariant_and_sensitive(
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        max_age in 1u64..10_000u64,
        max_future_skew in 0u64..1_000u64,
        retain_for in 1u64..10_000u64,
    ) {
        let a1 = SignerAuthorization {
            identity: String::from("alice"),
            verifying_key: s1,
            scopes: [String::from("s1")].into_iter().collect(),
        };
        let a2 = SignerAuthorization {
            identity: String::from("bob"),
            verifying_key: s2,
            scopes: [String::from("s2")].into_iter().collect(),
        };
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let ret = RetentionPolicy { retain_for };

        let d_ab = policy_digest(&[a1.clone(), a2.clone()], win, ret);
        let d_ba = policy_digest(&[a2.clone(), a1.clone()], win, ret);
        prop_assert_eq!(d_ab, d_ba);

        let ret_other = RetentionPolicy {
            retain_for: retain_for.wrapping_add(1),
        };
        prop_assert_ne!(d_ab, policy_digest(&[a1, a2], win, ret_other));
    }

    #[test]
    fn prop_divergence_creates_report_and_resolution_closes_it(
        seed in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        v0 in any::<EventId>(),
        v1 in any::<EventId>(),
        v2 in any::<EventId>(),
        v3 in any::<EventId>(),
        t0 in 1_000u64..50_000u64,
    ) {
        let unique: BTreeSet<EventId> = [v0, v1, v2, v3].into_iter().collect();
        prop_assume!(unique.len() == 4);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = make_store(&sk, "alice", "sync", 300);

        let h0 = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: Vec::new(),
            body: b"root".to_vec(),
        };
        let e0 = sign_version(&sk, "alice", "sync", v0, &h0, t0);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e0, "local", t0),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj));

        let h1 = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![v0],
            body: b"branch-a".to_vec(),
        };
        let e1 = sign_version(&sk, "alice", "sync", v1, &h1, t0 + 1);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e1, "peer-a", t0 + 1),
            Ok(IngestOutcome::Applied)
        );

        let h2 = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![v0],
            body: b"branch-b".to_vec(),
        };
        let e2 = sign_version(&sk, "alice", "sync", v2, &h2, t0 + 2);
        let res2 = store.ingest(IngressPath::Remote, &e2, "peer-b", t0 + 2);
        let Ok(IngestOutcome::Conflict(report_id)) = res2 else {
            prop_assert!(false, "expected Conflict, got {res2:?}");
            return Ok(());
        };
        prop_assert!(store.is_diverged(&obj));
        prop_assert_eq!(store.open_report(&obj), Some(report_id));
        prop_assert_eq!(store.open_report_count(), 1);

        let Some(stored) = store.report(&report_id) else {
            prop_assert!(false, "missing conflict report");
            return Ok(());
        };
        prop_assert_eq!(stored.status, ReportStatus::Open);
        prop_assert_eq!(stored.report.base.as_slice(), &[v0]);
        let key = stored.report.conflict_key();
        prop_assert_eq!(key, conflict_key(&[v1, v2]));

        let h3 = VersionHeader {
            object_id: obj,
            resolves: Some(key),
            parents: vec![v1, v2],
            body: b"merged".to_vec(),
        };
        let e3 = sign_version(&sk, "alice", "sync", v3, &h3, t0 + 3);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e3, "local", t0 + 3),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&obj));
        prop_assert_eq!(store.open_report_count(), 0);
        prop_assert_eq!(store.heads(&obj), vec![v3]);
        if let Some(closed) = store.report(&report_id) {
            prop_assert_eq!(
                closed.status,
                ReportStatus::Resolved {
                    by: v3,
                    at: t0 + 3,
                }
            );
        }
    }

    #[test]
    fn prop_silent_merge_and_spurious_resolution_refused(
        seed in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        v1 in any::<EventId>(),
        v2 in any::<EventId>(),
        v_bad_merge in any::<EventId>(),
        v_spurious in any::<EventId>(),
        fake_key in any::<[u8; 32]>(),
    ) {
        let unique: BTreeSet<EventId> = [v1, v2, v_bad_merge, v_spurious].into_iter().collect();
        prop_assume!(unique.len() == 4);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = make_store(&sk, "alice", "sync", 300);

        let h_silent = VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![v1, v2],
            body: b"silent".to_vec(),
        };
        let e_silent = sign_version(&sk, "alice", "sync", v_bad_merge, &h_silent, 1_000);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_silent, "p", 1_000),
            Err(IngestError::ResolutionRequired {
                key: conflict_key(&[v1, v2]),
            })
        );

        let h_spurious = VersionHeader {
            object_id: obj,
            resolves: Some(fake_key),
            parents: vec![v1],
            body: b"spurious".to_vec(),
        };
        let e_spurious = sign_version(&sk, "alice", "sync", v_spurious, &h_spurious, 1_000);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_spurious, "p", 1_000),
            Err(IngestError::NotAResolution { named: fake_key })
        );
    }

    #[test]
    fn prop_superseded_report_expires_while_open_report_persists(
        seed in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        v0 in any::<EventId>(),
        v1 in any::<EventId>(),
        v2 in any::<EventId>(),
        v3 in any::<EventId>(),
        retain_for in 10u64..500u64,
    ) {
        let unique: BTreeSet<EventId> = [v0, v1, v2, v3].into_iter().collect();
        prop_assume!(unique.len() == 4);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = make_store(&sk, "alice", "sync", retain_for);

        let e0 = sign_version(
            &sk,
            "alice",
            "sync",
            v0,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: Vec::new(),
                body: b"r".to_vec(),
            },
            1_000,
        );
        let e1 = sign_version(
            &sk,
            "alice",
            "sync",
            v1,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: vec![v0],
                body: b"a".to_vec(),
            },
            1_001,
        );
        let e2 = sign_version(
            &sk,
            "alice",
            "sync",
            v2,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: vec![v0],
                body: b"b".to_vec(),
            },
            1_002,
        );
        let e3 = sign_version(
            &sk,
            "alice",
            "sync",
            v3,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: vec![v0],
                body: b"c".to_vec(),
            },
            1_003,
        );

        prop_assert!(store.ingest(IngressPath::Local, &e0, "p", 1_000).is_ok());
        prop_assert!(store.ingest(IngressPath::Local, &e1, "p", 1_001).is_ok());
        let Ok(IngestOutcome::Conflict(r1)) = store.ingest(IngressPath::Local, &e2, "p", 1_002) else {
            prop_assert!(false, "expected first conflict report");
            return Ok(());
        };
        let Ok(IngestOutcome::Conflict(r2)) = store.ingest(IngressPath::Local, &e3, "p", 1_003) else {
            prop_assert!(false, "expected superseding conflict report");
            return Ok(());
        };
        prop_assert_ne!(r1, r2);
        if let Some(old) = store.report(&r1) {
            prop_assert_eq!(old.status, ReportStatus::Superseded { by: r2 });
        }

        // Expiring past retention drops closed superseded r1, never open r2.
        let dropped = store.expire(1_003 + retain_for + 1);
        prop_assert_eq!(dropped, 1);
        prop_assert!(store.report(&r1).is_none());
        prop_assert!(store.report(&r2).is_some());
        prop_assert_eq!(store.open_report_count(), 1);
    }

    #[test]
    fn prop_held_version_drains_on_parent_arrival(
        seed in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        v0 in any::<EventId>(),
        v1 in any::<EventId>(),
    ) {
        prop_assume!(v0 != v1);
        let sk = SigningKey::from_bytes(&seed);
        let mut store = make_store(&sk, "alice", "sync", 300);

        let e_child = sign_version(
            &sk,
            "alice",
            "sync",
            v1,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: vec![v0],
                body: b"child".to_vec(),
            },
            1_001,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_child, "p", 1_001),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&v1));
        prop_assert_eq!(store.held_count(), 1);

        let e_parent = sign_version(
            &sk,
            "alice",
            "sync",
            v0,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: Vec::new(),
                body: b"parent".to_vec(),
            },
            1_000,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &e_parent, "p", 1_002),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&v1));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&obj), vec![v1]);
        prop_assert_eq!(store.summary().versions, 2);
    }

    #[test]
    fn prop_self_parent_and_foreign_parent_refused(
        seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        v_self in any::<EventId>(),
        v_a in any::<EventId>(),
        v_b in any::<EventId>(),
    ) {
        prop_assume!(obj_a != obj_b);
        let unique: BTreeSet<EventId> = [v_self, v_a, v_b].into_iter().collect();
        prop_assume!(unique.len() == 3);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = make_store(&sk, "alice", "sync", 300);

        let e_self = sign_version(
            &sk,
            "alice",
            "sync",
            v_self,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: vec![v_self],
                body: b"loop".to_vec(),
            },
            1_000,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_self, "p", 1_000),
            Err(IngestError::MalformedVersion)
        );

        let e_a = sign_version(
            &sk,
            "alice",
            "sync",
            v_a,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"a".to_vec(),
            },
            1_001,
        );
        prop_assert!(store.ingest(IngressPath::Local, &e_a, "p", 1_001).is_ok());

        let e_b = sign_version(
            &sk,
            "alice",
            "sync",
            v_b,
            &VersionHeader {
                object_id: obj_b,
                resolves: None,
                parents: vec![v_a],
                body: b"b".to_vec(),
            },
            1_002,
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &e_b, "p", 1_002),
            Err(IngestError::ForeignParent(v_a))
        );
    }

    #[test]
    fn prop_unrelated_object_unaffected_by_conflict_and_drop_reports(
        seed in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        v1 in any::<EventId>(),
        v2 in any::<EventId>(),
        vb in any::<EventId>(),
    ) {
        prop_assume!(obj_a != obj_b);
        let unique: BTreeSet<EventId> = [v1, v2, vb].into_iter().collect();
        prop_assume!(unique.len() == 3);

        let sk = SigningKey::from_bytes(&seed);
        let mut store = make_store(&sk, "alice", "sync", 300);

        let e1 = sign_version(
            &sk,
            "alice",
            "sync",
            v1,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"a1".to_vec(),
            },
            1_000,
        );
        let e2 = sign_version(
            &sk,
            "alice",
            "sync",
            v2,
            &VersionHeader {
                object_id: obj_a,
                resolves: None,
                parents: Vec::new(),
                body: b"a2".to_vec(),
            },
            1_001,
        );
        let eb = sign_version(
            &sk,
            "alice",
            "sync",
            vb,
            &VersionHeader {
                object_id: obj_b,
                resolves: None,
                parents: Vec::new(),
                body: b"b1".to_vec(),
            },
            1_002,
        );

        prop_assert!(store.ingest(IngressPath::Local, &e1, "p", 1_000).is_ok());
        let Ok(IngestOutcome::Conflict(r1)) = store.ingest(IngressPath::Local, &e2, "p", 1_001) else {
            prop_assert!(false, "expected conflict on obj_a");
            return Ok(());
        };
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &eb, "p", 1_002),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_diverged(&obj_b));
        prop_assert!(store.is_diverged(&obj_a));

        let ids: BTreeSet<_> = [r1].into_iter().collect();
        prop_assert_eq!(store.drop_reports(&ids), 1);
        prop_assert_eq!(store.drop_reports(&ids), 0);
    }
}
