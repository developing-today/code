//! Versioned recommendation objects and retention (slice C9140-01,
//! issue #10173; parent #9140).
//!
//! Oracle: **model** — parent and page envelopes remain distinct and
//! immutable; a page `EnvelopeId` never replaces or enters the parent
//! `SnapshotId`; a cursor binds parent `SnapshotId` plus position; the
//! retention/hold/deletion model preserves every required snapshot.
//! The first test reproduces the design's offline vector
//! (`doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/recommendation-page-fixture.json`)
//! through this module's paging function, independently of the
//! production envelope profile.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

use id_store::recommendation_object::{
    Candidate, Cursor, HistoryRecord, PAGE_PAYLOAD_TYPE, ParentSpec, RECOMMENDATION_PAGE_DOMAIN,
    RecommendationError, RecommendationObjects, RecommendationSnapshot, RetentionClass,
    RetentionPolicy, page_at, ranked,
};

fn candidate(id: &str, score_micros: u64, arrival_sequence: u64) -> Candidate {
    Candidate {
        id: id.to_owned(),
        score_micros,
        arrival_sequence,
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn spec(tenant: &str, created_at: u64, retention: RetentionClass) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: "user-1".to_owned(),
        input_ref: "history:q-1".to_owned(),
        algorithm: "score-desc-id-asc-v1".to_owned(),
        model_version: "ranker-3".to_owned(),
        created_at,
        cutoff_sequence: 7,
        page_size: 2,
        candidates: vec![
            candidate("rec-b", 900, 5),
            candidate("rec-c", 700, 7),
            candidate("rec-a", 900, 4),
            candidate("rec-aa", 999, 8),
        ],
        provenance: "ranker@node-1".to_owned(),
        retention,
    }
}

const fn policy() -> RetentionPolicy {
    RetentionPolicy {
        hot_intermediate_ttl: 60,
        comparison_ttl: 3_600,
        history_ttl: 600,
    }
}

fn parent(tenant: &str, created_at: u64, retention: RetentionClass) -> RecommendationSnapshot {
    RecommendationSnapshot::sign(spec(tenant, created_at, retention), "ranker", &key(1)).unwrap()
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect())
}

fn row(c: &Candidate) -> Value {
    map(vec![
        ("id", text(&c.id)),
        ("score_micros", Value::UInt(c.score_micros)),
        ("arrival_sequence", Value::UInt(c.arrival_sequence)),
    ])
}

fn fixture_id(value: &Value) -> String {
    format!(
        "sha256:{}",
        hex::encode(Sha256::digest(encode_canonical(value).unwrap()))
    )
}

#[test]
fn reproduces_the_design_page_fixture_vector() {
    // Fixture `synthetic-recommendation-page/v1`: its parent body, the
    // signature marker bytes, and the expected IDs, copied verbatim.
    let set = vec![
        candidate("rec-b", 900, 5),
        candidate("rec-c", 700, 7),
        candidate("rec-a", 900, 4),
    ];
    let parent_body = map(vec![
        ("type", text("recommendation-parent-v1")),
        ("tenant", text("tenant-a")),
        ("algorithm", text("score-desc-id-asc-v1")),
        ("cutoff_sequence", Value::UInt(7)),
        ("page_size", Value::UInt(2)),
        ("input_digest", text("sha256:synthetic-input-set-7")),
        ("candidate_set", Value::Array(set.iter().map(row).collect())),
    ]);
    let parent_envelope = map(vec![
        ("body", parent_body),
        ("signature", Value::Bytes(b"test-parent-signature".to_vec())),
    ]);
    let parent_id = fixture_id(&parent_envelope);
    assert_eq!(
        parent_id,
        "sha256:8797b6bd7f4821dfb8273ee23cad9dacd50e9361b06d8a4e686f2515b8cf5c91"
    );

    let late = candidate("rec-aa", 999, 8);
    let mut with_late = set;
    with_late.push(late.clone());
    assert!(
        !ranked(&with_late, 7).contains(&late),
        "post-cutoff candidate excluded"
    );

    let expected = [
        (
            0,
            b"test-page-0".as_slice(),
            "sha256:e67e1aa7ad2343411ec8019ec1bef037ee0c8e8d27d01f305df641a2d957fc7d",
            vec!["rec-a", "rec-b"],
            false,
        ),
        (
            2,
            b"test-page-2".as_slice(),
            "sha256:50edb5f8e6dfb49b16580b44dffd8932998f4f21bee6836a951698f01c2de0a2",
            vec!["rec-c"],
            true,
        ),
    ];
    for (position, signature, envelope_id, ids, done) in expected {
        let page = page_at(&with_late, 7, 2, position).unwrap();
        let got: Vec<&str> = page.entries.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(got, ids);
        assert_eq!(page.done, done);
        let body = map(vec![
            ("parent_snapshot_id", text(&parent_id)),
            ("position", Value::UInt(position)),
            (
                "entries",
                Value::Array(page.entries.iter().map(row).collect()),
            ),
            ("done", Value::Bool(page.done)),
        ]);
        let envelope = map(vec![
            ("body", body),
            ("signature", Value::Bytes(signature.to_vec())),
        ]);
        assert_eq!(fixture_id(&envelope), envelope_id);
    }
    assert_eq!(
        page_at(&with_late, 7, 2, 1),
        Err(RecommendationError::InvalidPagePosition)
    );
    assert_eq!(
        page_at(&with_late, 7, 2, 4),
        Err(RecommendationError::InvalidPagePosition)
    );
}

#[test]
fn parent_snapshot_id_is_its_signed_envelope_and_excludes_pages() {
    let snapshot = parent("tenant-a", 100, RetentionClass::Comparison);
    assert_eq!(
        snapshot.id,
        snapshot.envelope.id(HashProfile::RawBlake3_256).unwrap()
    );
    let Value::Map(fields) = decode_canonical(&snapshot.envelope.payload).unwrap() else {
        panic!("payload is a map");
    };
    let names: Vec<String> = fields
        .iter()
        .map(|(k, _)| match k {
            Value::Text(t) => t.clone(),
            _ => panic!("text key"),
        })
        .collect();
    let mut names = names;
    names.sort();
    let mut want = [
        "algorithm",
        "candidates",
        "created_at",
        "cutoff_sequence",
        "input_ref",
        "model_version",
        "page_size",
        "provenance",
        "retention",
        "subject",
        "tenant",
        "type",
    ];
    want.sort_unstable();
    assert_eq!(
        names, want,
        "parent payload carries no page or page-ID field"
    );

    // Signing every page leaves the parent and its ID untouched.
    let before = snapshot.clone();
    let first = snapshot
        .sign_page(snapshot.first_cursor(), "ranker", &key(1))
        .unwrap();
    let second = snapshot
        .sign_page(first.next_cursor().unwrap(), "ranker", &key(1))
        .unwrap();
    assert_eq!(snapshot, before);
    assert_ne!(first.envelope_id, snapshot.id);
    assert_ne!(second.envelope_id, snapshot.id);
    assert_ne!(first.envelope_id, second.envelope_id);
    assert_eq!(first.envelope.body.subject, Some(*snapshot.id.content_id()));
    assert!(first.envelope.body.subject.is_some() && snapshot.envelope.body.subject.is_none());

    // A different signature on the same page content is a different
    // page envelope, never a different parent.
    let resigned = snapshot
        .sign_page(snapshot.first_cursor(), "ranker-2", &key(2))
        .unwrap();
    assert_eq!(resigned.content, first.content);
    assert_ne!(resigned.envelope_id, first.envelope_id);
    assert_eq!(resigned.parent, snapshot.id);
}

#[test]
fn pages_order_by_score_then_id_and_exclude_post_cutoff() {
    let snapshot = parent("tenant-a", 100, RetentionClass::HotIntermediate);
    let first = snapshot
        .sign_page(snapshot.first_cursor(), "ranker", &key(1))
        .unwrap();
    let ids: Vec<&str> = first
        .content
        .entries
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(ids, ["rec-a", "rec-b"]);
    let next = first.next_cursor().unwrap();
    assert_eq!(
        next,
        Cursor {
            parent: snapshot.id,
            position: 2
        }
    );
    let last = snapshot.sign_page(next, "ranker", &key(1)).unwrap();
    assert_eq!(last.content.entries, vec![candidate("rec-c", 700, 7)]);
    assert!(last.content.done);
    assert_eq!(last.next_cursor(), None);
}

#[test]
fn cursor_binds_parent_and_position_and_restart_replays_the_same_page() {
    let snapshot = parent("tenant-a", 100, RetentionClass::HotIntermediate);
    let other = parent("tenant-a", 101, RetentionClass::HotIntermediate);
    assert_ne!(snapshot.id, other.id);
    let page = snapshot
        .sign_page(snapshot.first_cursor(), "ranker", &key(1))
        .unwrap();
    let replay = snapshot
        .sign_page(snapshot.first_cursor(), "ranker", &key(1))
        .unwrap();
    assert_eq!(replay, page);

    assert_eq!(
        snapshot.sign_page(other.first_cursor(), "ranker", &key(1)),
        Err(RecommendationError::WrongParentSnapshotId)
    );
    assert_eq!(
        snapshot.sign_page(
            Cursor {
                parent: snapshot.id,
                position: 1
            },
            "ranker",
            &key(1)
        ),
        Err(RecommendationError::InvalidPagePosition)
    );
    let dispatch = ProfileDispatch::default();
    assert_eq!(
        other.verify_page(page.envelope.clone(), &dispatch),
        Err(RecommendationError::WrongParentSnapshotId)
    );
    assert_eq!(
        snapshot.verify_page(page.envelope.clone(), &dispatch),
        Ok(page)
    );
}

fn forged_page(snapshot: &RecommendationSnapshot, entries: &[Candidate], done: bool) -> Envelope {
    let payload = encode_canonical(&map(vec![
        ("type", text(PAGE_PAYLOAD_TYPE)),
        (
            "parent",
            Value::Bytes(snapshot.id.content_id().digest().to_vec()),
        ),
        ("position", Value::UInt(0)),
        ("entries", Value::Array(entries.iter().map(row).collect())),
        ("done", Value::Bool(done)),
    ]))
    .unwrap();
    let signer = key(1);
    let body = Body {
        domain: RECOMMENDATION_PAGE_DOMAIN.to_owned(),
        context: snapshot.spec.tenant.clone(),
        subject: Some(*snapshot.id.content_id()),
        graph: None,
        predecessor: None,
        signer_id: "ranker".to_owned(),
        key: signer.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &signer).unwrap()
}

#[test]
fn verification_rejects_pages_that_disagree_with_their_parent() {
    let snapshot = parent("tenant-a", 100, RetentionClass::HotIntermediate);
    let dispatch = ProfileDispatch::default();
    // Post-cutoff candidate smuggled in at the top.
    let smuggled = forged_page(
        &snapshot,
        &[candidate("rec-aa", 999, 8), candidate("rec-a", 900, 4)],
        false,
    );
    assert_eq!(
        snapshot.verify_page(smuggled, &dispatch),
        Err(RecommendationError::PageMismatch)
    );
    // Tie order reversed.
    let reversed = forged_page(
        &snapshot,
        &[candidate("rec-b", 900, 5), candidate("rec-a", 900, 4)],
        false,
    );
    assert_eq!(
        snapshot.verify_page(reversed, &dispatch),
        Err(RecommendationError::PageMismatch)
    );
    // Right entries, wrong completion flag.
    let early_done = forged_page(
        &snapshot,
        &[candidate("rec-a", 900, 4), candidate("rec-b", 900, 5)],
        true,
    );
    assert_eq!(
        snapshot.verify_page(early_done, &dispatch),
        Err(RecommendationError::PageMismatch)
    );
    // Tampered signature fails the shared profile.
    let mut tampered = snapshot
        .sign_page(snapshot.first_cursor(), "ranker", &key(1))
        .unwrap()
        .envelope;
    tampered.signature[0] ^= 1;
    assert!(matches!(
        snapshot.verify_page(tampered, &dispatch),
        Err(RecommendationError::Envelope(_))
    ));
    // A parent envelope is not a page.
    assert_eq!(
        snapshot.verify_page(snapshot.envelope.clone(), &dispatch),
        Err(RecommendationError::WrongDomain)
    );
}

#[test]
fn parent_verification_round_trips_and_rejects_duplicates() {
    let snapshot = parent("tenant-a", 100, RetentionClass::Comparison);
    let read =
        RecommendationSnapshot::verify(snapshot.envelope.clone(), &ProfileDispatch::default())
            .unwrap();
    assert_eq!(read, snapshot);
    let mut duplicate = spec("tenant-a", 100, RetentionClass::Comparison);
    duplicate.candidates.push(candidate("rec-a", 1, 1));
    assert_eq!(
        RecommendationSnapshot::sign(duplicate, "ranker", &key(1)),
        Err(RecommendationError::DuplicateCandidate)
    );
    let mut empty_page = spec("tenant-a", 100, RetentionClass::Comparison);
    empty_page.page_size = 0;
    assert!(matches!(
        RecommendationSnapshot::sign(empty_page, "ranker", &key(1)),
        Err(RecommendationError::Malformed(_))
    ));
}

#[test]
fn store_pages_are_immutable_and_tenant_scoped() {
    let mut store = RecommendationObjects::new(policy());
    let snapshot = parent("tenant-a", 100, RetentionClass::Comparison);
    let page = snapshot
        .sign_page(snapshot.first_cursor(), "ranker", &key(1))
        .unwrap();
    assert_eq!(
        store.admit_page(page.envelope.clone()),
        Err(RecommendationError::NotFound)
    );
    let id = store.admit_parent(snapshot.envelope.clone()).unwrap();
    assert_eq!(id, snapshot.id);
    assert_eq!(store.admit_parent(snapshot.envelope.clone()), Ok(id));
    assert_eq!(store.snapshot_count(), 1);

    assert_eq!(store.page("tenant-a", snapshot.first_cursor()), Ok(None));
    assert_eq!(
        store.admit_page(page.envelope.clone()),
        Ok(page.envelope_id)
    );
    assert_eq!(
        store.admit_page(page.envelope.clone()),
        Ok(page.envelope_id)
    );
    let resigned = snapshot
        .sign_page(snapshot.first_cursor(), "ranker-2", &key(2))
        .unwrap();
    assert_eq!(
        store.admit_page(resigned.envelope),
        Err(RecommendationError::Conflict)
    );
    assert_eq!(
        store
            .page("tenant-a", snapshot.first_cursor())
            .unwrap()
            .map(|p| p.envelope_id),
        Some(page.envelope_id)
    );
    assert_eq!(store.snapshot("tenant-a", &id).unwrap().id, id);

    assert_eq!(
        store.page("tenant-b", snapshot.first_cursor()),
        Err(RecommendationError::Unauthorized)
    );
    assert_eq!(
        store.snapshot("tenant-b", &id),
        Err(RecommendationError::Unauthorized)
    );
    let unknown = parent("tenant-a", 999, RetentionClass::Comparison);
    assert_eq!(
        store.page("tenant-a", unknown.first_cursor()),
        Err(RecommendationError::WrongParentSnapshotId)
    );
    assert_eq!(
        store.page(
            "tenant-a",
            Cursor {
                parent: id,
                position: 3
            }
        ),
        Err(RecommendationError::InvalidPagePosition)
    );
}

#[test]
fn retention_expires_by_class_and_keeps_held_and_referenced_snapshots() {
    let mut store = RecommendationObjects::new(policy());
    let hot = parent("tenant-a", 0, RetentionClass::HotIntermediate);
    let kept = parent("tenant-a", 1, RetentionClass::Comparison);
    let held = parent("tenant-a", 2, RetentionClass::HotIntermediate);
    let before = parent("tenant-a", 3, RetentionClass::HotIntermediate);
    let after = parent("tenant-a", 4, RetentionClass::HotIntermediate);
    for snapshot in [&hot, &kept, &held, &before, &after] {
        store.admit_parent(snapshot.envelope.clone()).unwrap();
        let page = snapshot
            .sign_page(snapshot.first_cursor(), "ranker", &key(1))
            .unwrap();
        store.admit_page(page.envelope).unwrap();
    }
    store.set_legal_hold("tenant-a", &held.id, true).unwrap();
    let comparison = store.compare("tenant-a", &before.id, &after.id).unwrap();

    // Before any TTL runs out, nothing goes.
    assert_eq!(store.sweep(59).snapshots, vec![]);

    let sweep = store.sweep(1_000);
    assert_eq!(sweep.snapshots, vec![hot.id]);
    assert_eq!(sweep.pages, 1);
    assert_eq!(store.page_count(&hot.id), 0);
    assert_eq!(
        store.snapshot("tenant-a", &hot.id),
        Err(RecommendationError::NotFound)
    );
    for snapshot in [&kept, &held, &before, &after] {
        assert!(store.snapshot("tenant-a", &snapshot.id).is_ok());
        assert_eq!(store.page_count(&snapshot.id), 1);
    }

    assert_eq!(
        store.delete("tenant-a", &held.id),
        Err(RecommendationError::LegalHold)
    );
    assert_eq!(
        store.delete("tenant-a", &before.id),
        Err(RecommendationError::Referenced)
    );
    assert_eq!(
        store.delete("tenant-b", &kept.id),
        Err(RecommendationError::Unauthorized)
    );

    // The comparison snapshot outlives the hot TTL but not its own.
    assert_eq!(store.sweep(3_600).snapshots, vec![]);
    assert_eq!(store.sweep(3_601).snapshots, vec![kept.id]);

    // Lifting the hold and releasing the comparison lets them go.
    store.set_legal_hold("tenant-a", &held.id, false).unwrap();
    assert!(store.release_comparison(&comparison));
    let mut gone = store.sweep(3_601).snapshots;
    gone.sort_by_key(|id| *id.content_id().digest());
    let mut want = vec![held.id, before.id, after.id];
    want.sort_by_key(|id| *id.content_id().digest());
    assert_eq!(gone, want);
    assert_eq!(store.snapshot_count(), 0);
}

#[test]
fn search_history_is_separate_from_snapshots() {
    let mut store = RecommendationObjects::new(policy());
    let snapshot = parent("tenant-a", 0, RetentionClass::Comparison);
    store.admit_parent(snapshot.envelope.clone()).unwrap();
    store.record_history(
        "q-1",
        HistoryRecord {
            tenant: "tenant-a".to_owned(),
            input_ref: snapshot.spec.input_ref.clone(),
            created_at: 0,
        },
    );
    assert_eq!(
        store.history("tenant-b", "q-1"),
        Err(RecommendationError::Unauthorized)
    );

    // Deleting history leaves the snapshot that names its input.
    store.delete_history("tenant-a", "q-1").unwrap();
    assert!(store.snapshot("tenant-a", &snapshot.id).is_ok());

    // Deleting a snapshot leaves history; history expires on its own TTL.
    store.record_history(
        "q-2",
        HistoryRecord {
            tenant: "tenant-a".to_owned(),
            input_ref: snapshot.spec.input_ref.clone(),
            created_at: 0,
        },
    );
    assert_eq!(store.delete("tenant-a", &snapshot.id), Ok(0));
    assert!(store.history("tenant-a", "q-2").is_ok());
    let sweep = store.sweep(600);
    assert_eq!(sweep.history, 1);
    assert_eq!(sweep.snapshots, vec![]);
    assert_eq!(
        store.history("tenant-a", "q-2"),
        Err(RecommendationError::NotFound)
    );
}
