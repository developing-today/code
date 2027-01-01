//! Defensive offline-replay verification tests for `id_import_atproto::manifest`
//! (`ProvenanceManifest::diff`, `ProvenanceRecord`, and JSON tamper rejection).
//!
//! Covers vanished tombstone non-amplification, permutation-invariant canonical
//! sorting, explicit deletion-mark CID updates, multi-step add/edit/delete/resurrect
//! cycles, JSON tamper and missing-field rejection, and pins current behavior for
//! stale-`rev` rollback, cross-DID diffing, and duplicate-key shadowing
//! (Refs #13787).

use id_import_atproto::cid::Cid;
use id_import_atproto::manifest::{ProvenanceManifest, ProvenanceRecord};
use serde_json::json;

fn rec(collection: &str, rkey: &str, seed: &[u8], deleted: bool) -> ProvenanceRecord {
    ProvenanceRecord {
        collection: String::from(collection),
        rkey: String::from(rkey),
        cid: Cid::for_bytes(seed),
        deleted,
    }
}

fn manifest(did: &str, rev: &str, records: Vec<ProvenanceRecord>) -> ProvenanceManifest {
    ProvenanceManifest {
        did: String::from(did),
        handle: Some(String::from("alice.example.com")),
        pds_endpoint: String::from("https://pds.example.com"),
        repo_key: String::from("did:key:ztest"),
        commit_cid: Cid::for_bytes(rev.as_bytes()),
        data_cid: Cid::for_bytes(did.as_bytes()),
        rev: String::from(rev),
        records,
    }
}

#[test]
fn offline_replay_vanished_tombstone_is_not_reamplified_on_next_ingest() {
    let prev = manifest(
        "did:plc:alice",
        "3k001",
        vec![
            rec("app.bsky.feed.post", "already-gone", b"old-cid", true),
            rec("app.bsky.feed.post", "live-now", b"live-cid", false),
        ],
    );
    let next = manifest("did:plc:alice", "3k002", vec![]);

    let changes = prev.diff(&next);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].rkey, "live-now");
    assert!(changes[0].deleted);
    assert_eq!(changes[0].cid, Cid::for_bytes(b"live-cid"));
}

#[test]
fn offline_replay_diff_output_is_canonically_sorted_independent_of_input_order() {
    let prev_a = manifest(
        "did:plc:alice",
        "3k001",
        vec![
            rec("app.bsky.feed.post", "z", b"z1", false),
            rec("app.bsky.actor.profile", "self", b"p1", false),
            rec("app.bsky.feed.post", "a", b"a1", false),
        ],
    );
    let next_a = manifest(
        "did:plc:alice",
        "3k002",
        vec![
            rec("app.bsky.feed.post", "m", b"m1", false),
            rec("app.bsky.actor.profile", "self", b"p2", false),
        ],
    );

    let prev_b = manifest(
        "did:plc:alice",
        "3k001",
        vec![
            rec("app.bsky.feed.post", "a", b"a1", false),
            rec("app.bsky.feed.post", "z", b"z1", false),
            rec("app.bsky.actor.profile", "self", b"p1", false),
        ],
    );
    let next_b = manifest(
        "did:plc:alice",
        "3k002",
        vec![
            rec("app.bsky.actor.profile", "self", b"p2", false),
            rec("app.bsky.feed.post", "m", b"m1", false),
        ],
    );

    let diff_a = prev_a.diff(&next_a);
    let diff_b = prev_b.diff(&next_b);
    assert_eq!(diff_a, diff_b);

    let keys: Vec<(&str, &str)> = diff_a
        .iter()
        .map(|r| (r.collection.as_str(), r.rkey.as_str()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("app.bsky.actor.profile", "self"),
            ("app.bsky.feed.post", "a"),
            ("app.bsky.feed.post", "m"),
            ("app.bsky.feed.post", "z"),
        ]
    );
}

#[test]
fn offline_replay_explicit_deletion_mark_with_changed_cid_is_emitted() {
    let prev = manifest(
        "did:plc:alice",
        "3k001",
        vec![rec("app.bsky.feed.post", "k1", b"cid-v1", true)],
    );
    let next = manifest(
        "did:plc:alice",
        "3k002",
        vec![rec("app.bsky.feed.post", "k1", b"cid-v2", true)],
    );

    let changes = prev.diff(&next);
    assert_eq!(changes.len(), 1);
    assert!(changes[0].deleted);
    assert_eq!(changes[0].cid, Cid::for_bytes(b"cid-v2"));
}

#[test]
fn offline_replay_multi_step_add_edit_delete_resurrect_cycle() {
    let m0 = manifest("did:plc:alice", "3k000", vec![]);
    let m1 = manifest(
        "did:plc:alice",
        "3k001",
        vec![
            rec("app.bsky.feed.post", "a", b"a1", false),
            rec("app.bsky.feed.post", "b", b"b1", false),
        ],
    );
    let m2 = manifest(
        "did:plc:alice",
        "3k002",
        vec![rec("app.bsky.feed.post", "a", b"a2", false)],
    );
    let m3 = manifest(
        "did:plc:alice",
        "3k003",
        vec![rec("app.bsky.feed.post", "b", b"b1", false)],
    );

    let d01 = m0.diff(&m1);
    assert_eq!(d01.len(), 2);
    assert!(d01.iter().all(|r| !r.deleted));

    let d12 = m1.diff(&m2);
    assert_eq!(d12.len(), 2);
    assert_eq!(d12[0].rkey, "a");
    assert!(!d12[0].deleted);
    assert_eq!(d12[0].cid, Cid::for_bytes(b"a2"));
    assert_eq!(d12[1].rkey, "b");
    assert!(d12[1].deleted);
    assert_eq!(d12[1].cid, Cid::for_bytes(b"b1"));

    let d23 = m2.diff(&m3);
    assert_eq!(d23.len(), 2);
    assert_eq!(d23[0].rkey, "a");
    assert!(d23[0].deleted);
    assert_eq!(d23[0].cid, Cid::for_bytes(b"a2"));
    assert_eq!(d23[1].rkey, "b");
    assert!(!d23[1].deleted);
    assert_eq!(d23[1].cid, Cid::for_bytes(b"b1"));
}

#[test]
fn offline_replay_json_tamper_rejects_missing_required_fields_and_invalid_types()
-> Result<(), serde_json::Error> {
    let sample = manifest(
        "did:plc:alice",
        "3k001",
        vec![rec("app.bsky.feed.post", "a", b"a1", false)],
    );
    let encoded = serde_json::to_string(&sample)?;
    let decoded: ProvenanceManifest = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, sample);

    let base_val = serde_json::to_value(&sample)?;
    for required_field in ["did", "commit_cid", "data_cid", "rev", "records"] {
        let mut mutated = base_val.clone();
        if let Some(obj) = mutated.as_object_mut() {
            obj.remove(required_field);
        }
        assert!(
            serde_json::from_value::<ProvenanceManifest>(mutated).is_err(),
            "missing required field {required_field} must fail deserialization"
        );
    }

    // Tamper boolean `deleted` into a string.
    let mut bad_type = base_val.clone();
    bad_type["records"][0]["deleted"] = json!("false");
    assert!(serde_json::from_value::<ProvenanceManifest>(bad_type).is_err());

    // Inject unknown top-level field.
    let mut extra_field = base_val;
    if let Some(obj) = extra_field.as_object_mut() {
        obj.insert(String::from("replay_override"), json!(true));
    }
    assert!(serde_json::from_value::<ProvenanceManifest>(extra_field).is_err());
    Ok(())
}

#[test]
fn offline_replay_documents_stale_rev_rollback_emits_destructive_deletions() {
    let newer = manifest(
        "did:plc:alice",
        "3k999",
        vec![
            rec("app.bsky.feed.post", "a", b"a2", false),
            rec("app.bsky.feed.post", "b", b"b1", false),
        ],
    );
    let older = manifest(
        "did:plc:alice",
        "3k111",
        vec![rec("app.bsky.feed.post", "a", b"a1", false)],
    );

    // Current behavior: diff() does not check rev monotonicity, so replaying an
    // older manifest against a newer one downgrades `a` and marks `b` deleted.
    let rollback = newer.diff(&older);
    assert_eq!(rollback.len(), 2);
    assert_eq!(rollback[0].rkey, "a");
    assert!(!rollback[0].deleted);
    assert_eq!(rollback[0].cid, Cid::for_bytes(b"a1"));
    assert_eq!(rollback[1].rkey, "b");
    assert!(rollback[1].deleted);
    assert_eq!(rollback[1].cid, Cid::for_bytes(b"b1"));
}

#[test]
fn offline_replay_documents_cross_did_diff_silently_crosses_account_boundary() {
    let alice = manifest(
        "did:plc:alice",
        "3k001",
        vec![rec("app.bsky.feed.post", "post-1", b"alice-1", false)],
    );
    let bob = manifest(
        "did:plc:bob",
        "3k002",
        vec![rec("app.bsky.feed.post", "post-2", b"bob-2", false)],
    );

    // Current behavior: diff() assumes same DID without asserting self.did == next.did.
    let cross = alice.diff(&bob);
    assert_eq!(cross.len(), 2);
    assert_eq!(cross[0].rkey, "post-1");
    assert!(cross[0].deleted);
    assert_eq!(cross[1].rkey, "post-2");
    assert!(!cross[1].deleted);
}

#[test]
fn offline_replay_documents_duplicate_key_shadowing_in_deserialized_manifest() {
    let prev = manifest(
        "did:plc:alice",
        "3k001",
        vec![
            rec("app.bsky.feed.post", "dup", b"cid1", false),
            rec("app.bsky.feed.post", "dup", b"cid1", true),
        ],
    );
    let next = manifest(
        "did:plc:alice",
        "3k002",
        vec![rec("app.bsky.feed.post", "dup", b"cid1", true)],
    );

    // Current behavior: linear `.find()` matches only the first occurrence in `prev`,
    // shadowing the second entry and emitting a change even though the second entry matches.
    let changes = prev.diff(&next);
    assert_eq!(changes.len(), 1);
    assert!(changes[0].deleted);
    assert_eq!(changes[0].cid, Cid::for_bytes(b"cid1"));
}
