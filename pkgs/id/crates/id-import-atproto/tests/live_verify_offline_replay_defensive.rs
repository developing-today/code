//! Defensive offline-replay rejection tests for `live_verify` (#22341, #20785).
//!
//! Exercises `verify_firehose_commit` and `LiveFollow::apply_verified_frame`
//! against replay, `rev`/`seq` rollback, commit-version downgrade, key mismatch,
//! tampered CAR blocks, `tooBig` incomplete proofs, and forged delete ops using
//! only the crate's public API.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ecdsa::signature::hazmat::PrehashSigner;
use id_import_atproto::apply::{MemoryRecordStore, RecordStore};
use id_import_atproto::car::CarArchive;
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::did::AtprotoKey;
use id_import_atproto::error::Error;
use id_import_atproto::live::LiveFollow;
use id_import_atproto::live_verify::verify_firehose_commit;
use sha2::{Digest, Sha256};

const DID: &str = "did:plc:offlinereplayverify";
const COLLECTION: &str = "app.bsky.feed.post";

fn signing_key(seed: u8) -> (p256::ecdsa::SigningKey, AtprotoKey) {
    let sk = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut key_bytes = [0_u8; 33];
    key_bytes.copy_from_slice(compressed.as_bytes());
    (sk, AtprotoKey::P256(key_bytes))
}

fn encode_frame(body: &Value, frame_type: &str) -> Vec<u8> {
    let header = Value::Map(vec![
        ("op".to_owned(), Value::Int(1)),
        ("t".to_owned(), Value::Text(frame_type.to_owned())),
    ]);
    let mut out = header.encode_canonical().unwrap();
    out.extend(body.encode_canonical().unwrap());
    out
}

/// Build a single-node MST block holding sorted `(full_key, record_cid)` pairs.
fn single_node_mst(entries: &[(&str, Cid)]) -> (Cid, Vec<u8>) {
    let mut cbor_entries = Vec::with_capacity(entries.len());
    let mut prev_key: &[u8] = b"";
    for (key, cid) in entries {
        let key_bytes = key.as_bytes();
        let prefix_len = prev_key
            .iter()
            .zip(key_bytes.iter())
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = key_bytes[prefix_len..].to_vec();
        cbor_entries.push(Value::Map(vec![
            ("k".to_owned(), Value::Bytes(suffix)),
            ("p".to_owned(), Value::Int(prefix_len as i64)),
            ("t".to_owned(), Value::Null),
            ("v".to_owned(), Value::Link(*cid)),
        ]));
        prev_key = key_bytes;
    }
    let node = Value::Map(vec![
        ("e".to_owned(), Value::Array(cbor_entries)),
        ("l".to_owned(), Value::Null),
    ]);
    let bytes = node.encode_canonical().unwrap();
    (Cid::for_bytes(&bytes), bytes)
}

struct FrameOpts<'a> {
    sk: &'a p256::ecdsa::SigningKey,
    commit_did: &'a str,
    body_did: &'a str,
    commit_rev: &'a str,
    body_rev: &'a str,
    seq: i64,
    version: i64,
    too_big: bool,
    corrupt_last_block: bool,
    rkey: &'a str,
    text: Option<&'a str>,
    op_action: &'a str,
    include_in_tree: bool,
}

fn build_commit_frame(opts: &FrameOpts<'_>) -> Vec<u8> {
    let full_key = format!("{COLLECTION}/{}", opts.rkey);
    let mut extra_blocks: Vec<(Cid, Vec<u8>)> = Vec::new();
    let mut tree_entries: Vec<(&str, Cid)> = Vec::new();

    let op_cid = if let Some(text) = opts.text {
        let rec = Value::Map(vec![
            ("$type".to_owned(), Value::Text(COLLECTION.to_owned())),
            ("text".to_owned(), Value::Text(text.to_owned())),
        ]);
        let rec_bytes = rec.encode_canonical().unwrap();
        let rec_cid = Cid::for_bytes(&rec_bytes);
        extra_blocks.push((rec_cid, rec_bytes));
        if opts.include_in_tree {
            tree_entries.push((full_key.as_str(), rec_cid));
        }
        Value::Link(rec_cid)
    } else {
        if opts.include_in_tree {
            let ghost = Value::Map(vec![
                ("$type".to_owned(), Value::Text(COLLECTION.to_owned())),
                ("text".to_owned(), Value::Text("still-in-tree".to_owned())),
            ])
            .encode_canonical()
            .unwrap();
            let ghost_cid = Cid::for_bytes(&ghost);
            extra_blocks.push((ghost_cid, ghost));
            tree_entries.push((full_key.as_str(), ghost_cid));
        }
        Value::Null
    };

    let (root_cid, root_bytes) = single_node_mst(&tree_entries);
    let unsigned = Value::Map(vec![
        ("data".to_owned(), Value::Link(root_cid)),
        ("did".to_owned(), Value::Text(opts.commit_did.to_owned())),
        ("prev".to_owned(), Value::Null),
        ("rev".to_owned(), Value::Text(opts.commit_rev.to_owned())),
        ("version".to_owned(), Value::Int(opts.version)),
    ]);
    let digest: [u8; 32] = Sha256::digest(unsigned.encode_canonical().unwrap()).into();
    let raw_sig: p256::ecdsa::Signature = opts.sk.sign_prehash(&digest).unwrap();
    let sig = raw_sig.normalize_s();

    let mut commit_entries = unsigned.as_map().unwrap().clone();
    commit_entries.push(("sig".to_owned(), Value::Bytes(sig.to_bytes().to_vec())));
    let commit_bytes = Value::Map(commit_entries).encode_canonical().unwrap();
    let commit_cid = Cid::for_bytes(&commit_bytes);

    let mut blocks = vec![(commit_cid, commit_bytes), (root_cid, root_bytes)];
    blocks.extend(extra_blocks);
    if opts.corrupt_last_block {
        if let Some((_, bytes)) = blocks.last_mut() {
            bytes.push(0xFF);
        }
    }
    let car_bytes = CarArchive::write(&[commit_cid], &blocks).unwrap();

    let op = Value::Map(vec![
        ("action".to_owned(), Value::Text(opts.op_action.to_owned())),
        ("path".to_owned(), Value::Text(full_key)),
        ("cid".to_owned(), op_cid),
    ]);
    let body = Value::Map(vec![
        ("seq".to_owned(), Value::Int(opts.seq)),
        ("rebase".to_owned(), Value::Bool(false)),
        ("tooBig".to_owned(), Value::Bool(opts.too_big)),
        ("repo".to_owned(), Value::Text(opts.body_did.to_owned())),
        ("commit".to_owned(), Value::Link(commit_cid)),
        ("rev".to_owned(), Value::Text(opts.body_rev.to_owned())),
        ("since".to_owned(), Value::Null),
        ("blocks".to_owned(), Value::Bytes(car_bytes)),
        ("ops".to_owned(), Value::Array(vec![op])),
        (
            "time".to_owned(),
            Value::Text("2026-12-22T13:21:12.000Z".to_owned()),
        ),
    ]);
    encode_frame(&body, "#commit")
}

#[test]
fn verified_follow_rejects_replayed_and_rolled_back_revs() {
    let (sk, vk) = signing_key(31);
    let mut store = MemoryRecordStore::new();
    let mut follow = LiveFollow::new(DID, None, None);

    let frame2 = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa02",
        body_rev: "3kaaaaaaaaa02",
        seq: 10,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "post1",
        text: Some("hello"),
        op_action: "create",
        include_in_tree: true,
    });
    let report = follow
        .apply_verified_frame(&mut store, &frame2, &vk)
        .expect("initial verified commit applies");
    assert_eq!(report.put, 1);

    let snapshot = store.list_records(DID).unwrap();
    let progress = follow.progress();

    // Exact replay of the same commit rev must fail with RevRegression.
    assert!(matches!(
        follow.apply_verified_frame(&mut store, &frame2, &vk),
        Err(Error::RevRegression { .. })
    ));

    // Older rev with a higher seq must still fail with RevRegression.
    let older_rev = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa01",
        body_rev: "3kaaaaaaaaa01",
        seq: 11,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "post1",
        text: Some("rolled-back"),
        op_action: "update",
        include_in_tree: true,
    });
    assert!(matches!(
        follow.apply_verified_frame(&mut store, &older_rev, &vk),
        Err(Error::RevRegression { .. })
    ));

    assert_eq!(store.list_records(DID).unwrap(), snapshot);
    assert_eq!(follow.progress(), progress);
}

#[test]
fn verified_follow_rejects_seq_regression_on_newer_rev() {
    let (sk, vk) = signing_key(33);
    let mut store = MemoryRecordStore::new();
    let mut follow = LiveFollow::new(DID, None, None);

    let f1 = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa02",
        body_rev: "3kaaaaaaaaa02",
        seq: 20,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "a",
        text: Some("first"),
        op_action: "create",
        include_in_tree: true,
    });
    follow.apply_verified_frame(&mut store, &f1, &vk).unwrap();

    // Newer rev but replayed/regressed seq must be refused without mutating state.
    let f2 = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa03",
        body_rev: "3kaaaaaaaaa03",
        seq: 20,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "b",
        text: Some("second"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        follow.apply_verified_frame(&mut store, &f2, &vk),
        Err(Error::Live(_))
    ));
    assert_eq!(store.list_records(DID).unwrap().len(), 1);
}

#[test]
fn rejects_unsupported_commit_version_did_and_rev_mismatches() {
    let (sk, vk) = signing_key(35);

    let v2 = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa01",
        body_rev: "3kaaaaaaaaa01",
        seq: 1,
        version: 2,
        too_big: false,
        corrupt_last_block: false,
        rkey: "r1",
        text: Some("v2"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&v2, &vk),
        Err(Error::Commit(_))
    ));

    let bad_did = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: "did:plc:otheraccount",
        body_did: DID,
        commit_rev: "3kaaaaaaaaa01",
        body_rev: "3kaaaaaaaaa01",
        seq: 2,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "r1",
        text: Some("did-mismatch"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&bad_did, &vk),
        Err(Error::Commit(_))
    ));

    let bad_rev = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa01",
        body_rev: "3kaaaaaaaaa99",
        seq: 3,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "r1",
        text: Some("rev-mismatch"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&bad_rev, &vk),
        Err(Error::Commit(_))
    ));
}

#[test]
fn rejects_corrupt_car_block_wrong_key_too_big_and_forged_delete() {
    let (sk, vk) = signing_key(37);
    let (_, wrong_vk) = signing_key(39);

    let corrupt = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa01",
        body_rev: "3kaaaaaaaaa01",
        seq: 1,
        version: 3,
        too_big: false,
        corrupt_last_block: true,
        rkey: "r1",
        text: Some("corrupt"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&corrupt, &vk),
        Err(Error::Car(_))
    ));

    let honest = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa02",
        body_rev: "3kaaaaaaaaa02",
        seq: 2,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "r1",
        text: Some("honest"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&honest, &wrong_vk),
        Err(Error::Signature(_))
    ));

    let too_big = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa03",
        body_rev: "3kaaaaaaaaa03",
        seq: 3,
        version: 3,
        too_big: true,
        corrupt_last_block: false,
        rkey: "r1",
        text: Some("too-big"),
        op_action: "create",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&too_big, &vk),
        Err(Error::Live(_))
    ));

    let forged_delete = build_commit_frame(&FrameOpts {
        sk: &sk,
        commit_did: DID,
        body_did: DID,
        commit_rev: "3kaaaaaaaaa04",
        body_rev: "3kaaaaaaaaa04",
        seq: 4,
        version: 3,
        too_big: false,
        corrupt_last_block: false,
        rkey: "r1",
        text: None,
        op_action: "delete",
        include_in_tree: true,
    });
    assert!(matches!(
        verify_firehose_commit(&forged_delete, &vk),
        Err(Error::Mst(_))
    ));
}
