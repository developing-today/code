//! Defensive offline-replay adversarial tests for `id_sync::federation::slices::b07_conflict_report`
//! (`Refs #10248`, `Refs #12279`).
//!
//! Verifies fail-closed DAG divergence reporting, merge validation, report immutability,
//! out-of-order parent holding, retention boundaries, and replay gating:
//! - `VersionHeader::decode` rejects wrong domains, unknown `resolves` tags, truncated
//!   parent lists, unsorted parents, and duplicate parents
//! - concurrent heads create an immutable `ConflictReport` before any resolution is allowed
//! - merges without `resolves`, with a mismatched `ConflictKey`, on fewer than two parents,
//!   or with redundant ancestor/descendant parents fail closed
//! - expanding a conflict supersedes the prior report while `expire()` never drops open reports
//! - out-of-order children are held until parents arrive, foreign-object and self-parent links
//!   fail closed, unrelated objects stay unaffected, and replayed event IDs are refused

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ObjectId, ReportStatus, RetentionPolicy,
    VERSION_DOMAIN, VersionHeader, conflict_key,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, IngressPath, LogicalTime, RejectReason,
    SignerAuthorization, payload_digest,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_store(signers: &[(&str, &SigningKey, &[&str])], retain_for: LogicalTime) -> ConflictStore {
    let auths = signers
        .iter()
        .map(|(identity, key, scopes)| SignerAuthorization {
            identity: (*identity).to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        })
        .collect();
    let freshness = FreshnessWindow {
        max_age: 600,
        max_future_skew: 60,
    };
    ConflictStore::new(auths, freshness, RetentionPolicy { retain_for })
}

fn signed_version(
    identity: &str,
    key: &SigningKey,
    scope: &str,
    event_id: EventId,
    issued_at: LogicalTime,
    header: &VersionHeader,
) -> Envelope {
    let payload = header.encode();
    let mut env = Envelope {
        signer: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = key.sign(&env.preimage());
    env.signature = Some(sig.to_bytes());
    env
}

#[test]
fn version_header_decode_rejects_bad_domain_tags_unsorted_and_duplicate_parents() {
    let obj: ObjectId = [0x11; 32];
    let p1: EventId = [0x01; 32];
    let p2: EventId = [0x02; 32];

    // Wrong domain prefix
    assert!(VersionHeader::decode(b"wrong-domain/v1").is_none());

    // Unknown resolves tag (2 instead of 0 or 1)
    let mut bad_tag = VERSION_DOMAIN.to_vec();
    bad_tag.extend_from_slice(&obj);
    bad_tag.push(2);
    bad_tag.extend_from_slice(&0u32.to_be_bytes());
    assert!(VersionHeader::decode(&bad_tag).is_none());

    // Truncated parent list (claims 2 parents, supplies 1)
    let mut truncated = VERSION_DOMAIN.to_vec();
    truncated.extend_from_slice(&obj);
    truncated.push(0);
    truncated.extend_from_slice(&2u32.to_be_bytes());
    truncated.extend_from_slice(&p1);
    assert!(VersionHeader::decode(&truncated).is_none());

    // Unsorted parents (p2 before p1)
    let mut unsorted = VERSION_DOMAIN.to_vec();
    unsorted.extend_from_slice(&obj);
    unsorted.push(0);
    unsorted.extend_from_slice(&2u32.to_be_bytes());
    unsorted.extend_from_slice(&p2);
    unsorted.extend_from_slice(&p1);
    assert!(VersionHeader::decode(&unsorted).is_none());

    // Duplicate parents (p1, p1)
    let mut duplicate = VERSION_DOMAIN.to_vec();
    duplicate.extend_from_slice(&obj);
    duplicate.push(0);
    duplicate.extend_from_slice(&2u32.to_be_bytes());
    duplicate.extend_from_slice(&p1);
    duplicate.extend_from_slice(&p1);
    assert!(VersionHeader::decode(&duplicate).is_none());

    // Canonical encode sorts and deduplicates into a decodable header
    let canonical = VersionHeader {
        object_id: obj,
        resolves: None,
        parents: vec![p2, p1, p1],
        body: b"ok".to_vec(),
    };
    let decoded = VersionHeader::decode(&canonical.encode()).unwrap();
    assert_eq!(decoded.parents, vec![p1, p2]);
    assert_eq!(decoded.body, b"ok");
}

#[test]
fn divergence_creates_report_and_blocks_silent_wrong_key_and_redundant_merges() {
    let k_alice = signing_key(1);
    let k_bob = signing_key(2);
    let mut store = make_store(
        &[("alice", &k_alice, &["docs"]), ("bob", &k_bob, &["docs"])],
        300,
    );
    let obj: ObjectId = [0xAA; 32];
    let e_base: EventId = [0x10; 32];
    let e_a: EventId = [0x20; 32];
    let e_b: EventId = [0x30; 32];

    let base_env = signed_version(
        "alice",
        &k_alice,
        "docs",
        e_base,
        100,
        &VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![],
            body: b"v0".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &base_env, "alice", 100),
        Ok(IngestOutcome::Applied)
    );

    let a_env = signed_version(
        "alice",
        &k_alice,
        "docs",
        e_a,
        105,
        &VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![e_base],
            body: b"branch-a".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &a_env, "alice", 105),
        Ok(IngestOutcome::Applied)
    );

    // Concurrent branch creates a conflict report immediately.
    let b_env = signed_version(
        "bob",
        &k_bob,
        "docs",
        e_b,
        106,
        &VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![e_base],
            body: b"branch-b".to_vec(),
        },
    );
    let report_id = match store
        .ingest(IngressPath::Remote, &b_env, "bob", 106)
        .unwrap()
    {
        IngestOutcome::Conflict(id) => id,
        other => panic!("expected Conflict, got {other:?}"),
    };
    assert!(store.is_diverged(&obj));
    assert_eq!(store.open_report(&obj), Some(report_id));
    let expected_key = conflict_key(&[e_a, e_b]);
    assert_eq!(
        store.report(&report_id).unwrap().report.conflict_key(),
        expected_key
    );

    // Silent merge (resolves: None) is refused with ResolutionRequired.
    let silent_merge = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x40; 32],
        110,
        &VersionHeader {
            object_id: obj,
            resolves: None,
            parents: vec![e_a, e_b],
            body: b"silent".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &silent_merge, "alice", 110),
        Err(IngestError::ResolutionRequired { key: expected_key })
    );

    // Merge naming wrong ConflictKey is refused with NotAResolution.
    let wrong_key = [0xFF; 32];
    let bad_key_merge = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x41; 32],
        111,
        &VersionHeader {
            object_id: obj,
            resolves: Some(wrong_key),
            parents: vec![e_a, e_b],
            body: b"wrong-key".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &bad_key_merge, "alice", 111),
        Err(IngestError::NotAResolution { named: wrong_key })
    );

    // Single-parent version claiming a resolution is refused with NotAResolution.
    let single_parent_res = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x42; 32],
        112,
        &VersionHeader {
            object_id: obj,
            resolves: Some(expected_key),
            parents: vec![e_a],
            body: b"fake-res".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &single_parent_res, "alice", 112),
        Err(IngestError::NotAResolution {
            named: expected_key
        })
    );

    // Redundant-parent merge (base + descendant a) is refused with RedundantParents.
    let redundant_key = conflict_key(&[e_base, e_a]);
    let redundant_merge = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x43; 32],
        113,
        &VersionHeader {
            object_id: obj,
            resolves: Some(redundant_key),
            parents: vec![e_base, e_a],
            body: b"redundant".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &redundant_merge, "alice", 113),
        Err(IngestError::RedundantParents)
    );

    // Valid resolution collapses heads to one and marks the report Resolved.
    let e_res: EventId = [0x44; 32];
    let valid_merge = signed_version(
        "alice",
        &k_alice,
        "docs",
        e_res,
        115,
        &VersionHeader {
            object_id: obj,
            resolves: Some(expected_key),
            parents: vec![e_a, e_b],
            body: b"merged".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &valid_merge, "alice", 115),
        Ok(IngestOutcome::Resolved(report_id))
    );
    assert!(!store.is_diverged(&obj));
    assert_eq!(store.heads(&obj), vec![e_res]);
    assert_eq!(
        store.report(&report_id).unwrap().status,
        ReportStatus::Resolved { by: e_res, at: 115 }
    );
}

#[test]
fn three_way_divergence_supersedes_prior_report_and_expire_never_drops_open_reports() {
    let k_alice = signing_key(3);
    let mut store = make_store(&[("alice", &k_alice, &["docs"])], 50);
    let obj: ObjectId = [0xBB; 32];
    let e1: EventId = [0x01; 32];
    let e2: EventId = [0x02; 32];
    let e3: EventId = [0x03; 32];

    for (eid, body) in [(e1, b"r1"), (e2, b"r2"), (e3, b"r3")] {
        let env = signed_version(
            "alice",
            &k_alice,
            "docs",
            eid,
            200,
            &VersionHeader {
                object_id: obj,
                resolves: None,
                parents: vec![],
                body: body.to_vec(),
            },
        );
        let _ = store
            .ingest(IngressPath::Local, &env, "alice", 200)
            .unwrap();
    }

    let open_id = store.open_report(&obj).unwrap();
    let open_stored = store.report(&open_id).unwrap();
    assert_eq!(open_stored.status, ReportStatus::Open);
    let superseded_id = open_stored.report.supersedes.unwrap();
    assert_eq!(
        store.report(&superseded_id).unwrap().status,
        ReportStatus::Superseded { by: open_id }
    );

    // Far past retention window: superseded report expires, open report is preserved.
    let dropped = store.expire(10_000);
    assert_eq!(dropped, 1);
    assert!(store.report(&superseded_id).is_none());
    assert!(store.report(&open_id).is_some());
    assert_eq!(store.open_report_count(), 1);
}

#[test]
fn out_of_order_child_holds_then_drains_while_foreign_and_self_parents_fail() {
    let k_alice = signing_key(4);
    let mut store = make_store(&[("alice", &k_alice, &["docs"])], 100);
    let obj_a: ObjectId = [0xC1; 32];
    let obj_b: ObjectId = [0xC2; 32];
    let e_parent: EventId = [0x51; 32];
    let e_child: EventId = [0x52; 32];

    // Child arrives before parent -> Held.
    let child_env = signed_version(
        "alice",
        &k_alice,
        "docs",
        e_child,
        300,
        &VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_parent],
            body: b"child".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Remote, &child_env, "peer", 300),
        Ok(IngestOutcome::Held)
    );
    assert!(store.is_held(&e_child));
    assert_eq!(store.held_count(), 1);

    // Self-parent version is refused as MalformedVersion.
    let e_self: EventId = [0x53; 32];
    let self_env = signed_version(
        "alice",
        &k_alice,
        "docs",
        e_self,
        301,
        &VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![e_self],
            body: b"loop".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &self_env, "alice", 301),
        Err(IngestError::MalformedVersion)
    );

    // Parent arrives -> drains held child automatically.
    let parent_env = signed_version(
        "alice",
        &k_alice,
        "docs",
        e_parent,
        302,
        &VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![],
            body: b"parent".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &parent_env, "alice", 302),
        Ok(IngestOutcome::Applied)
    );
    assert!(!store.is_held(&e_child));
    assert_eq!(store.held_count(), 0);
    assert_eq!(store.heads(&obj_a), vec![e_child]);

    // Version on obj_b referencing obj_a's event as parent is refused with ForeignParent.
    let foreign_env = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x54; 32],
        303,
        &VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: vec![e_parent],
            body: b"cross-obj".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &foreign_env, "alice", 303),
        Err(IngestError::ForeignParent(e_parent))
    );
}

#[test]
fn conflict_is_isolated_per_object_and_duplicate_event_replay_is_rejected() {
    let k_alice = signing_key(5);
    let mut store = make_store(&[("alice", &k_alice, &["docs"])], 100);
    let obj_diverged: ObjectId = [0xD1; 32];
    let obj_healthy: ObjectId = [0xD2; 32];

    let d1 = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x61; 32],
        400,
        &VersionHeader {
            object_id: obj_diverged,
            resolves: None,
            parents: vec![],
            body: b"d1".to_vec(),
        },
    );
    let d2 = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x62; 32],
        401,
        &VersionHeader {
            object_id: obj_diverged,
            resolves: None,
            parents: vec![],
            body: b"d2".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &d1, "alice", 400),
        Ok(IngestOutcome::Applied)
    );
    assert!(matches!(
        store.ingest(IngressPath::Remote, &d2, "peer", 401),
        Ok(IngestOutcome::Conflict(_))
    ));
    assert!(store.is_diverged(&obj_diverged));

    // Unrelated object continues applying cleanly.
    let healthy = signed_version(
        "alice",
        &k_alice,
        "docs",
        [0x63; 32],
        402,
        &VersionHeader {
            object_id: obj_healthy,
            resolves: None,
            parents: vec![],
            body: b"ok".to_vec(),
        },
    );
    assert_eq!(
        store.ingest(IngressPath::Local, &healthy, "alice", 402),
        Ok(IngestOutcome::Applied)
    );
    assert!(!store.is_diverged(&obj_healthy));

    // Replaying an already-admitted envelope fails closed with Replay.
    assert_eq!(
        store.ingest(IngressPath::Remote, &healthy, "peer", 403),
        Err(IngestError::Rejected(RejectReason::Replay))
    );
}
