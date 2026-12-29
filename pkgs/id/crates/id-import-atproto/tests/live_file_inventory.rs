//! Oracle: a signed snapshot transformed by accepted normalized operations is
//! the exact current record map; a later signed snapshot replaces that map.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use ecdsa::signature::hazmat::PrehashSigner;
use id_import_atproto::apply::RecordStore;
use id_import_atproto::car::CarArchive;
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::did::{AtprotoKey, DidDocument};
use id_import_atproto::live::{LiveFollow, parse_jetstream_event};
use id_import_atproto::mst::key_depth;
use id_import_atproto::resolve::ResolvedIdentity;
use id_import_atproto::store_file::FileRecordStore;
use proptest::prelude::*;
use sha2::{Digest, Sha256};

const DID: &str = "did:plc:inventorysubject";
const COLLECTION: &str = "app.bsky.feed.post";
const REV1: &str = "3jzfcijpj2z2a";
const REV2: &str = "3jzfcijpj2z2b";
const REV3: &str = "3jzfcijpj2z2c";

fn importer_bin() -> PathBuf {
    // When the compiled tests are bundled, the caller specifies the moved
    // importer. An explicit but invalid path must not use the old checkout.
    std::env::var_os("CARGO_BIN_EXE_id-import-atproto")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_id-import-atproto")))
}

fn record(text: &str) -> Value {
    Value::Map(vec![
        ("$type".into(), Value::Text(COLLECTION.into())),
        ("text".into(), Value::Text(text.into())),
    ])
}

// Same signed layer-zero MST fixture pattern as apply.rs, kept independent of
// the production inventory/diff implementation that the model checks.
fn snapshot(rev: &str) -> (ResolvedIdentity, Vec<u8>, BTreeMap<String, Cid>) {
    snapshot_with_count(rev, 2)
}

fn snapshot_with_count(
    rev: &str,
    count: usize,
) -> (ResolvedIdentity, Vec<u8>, BTreeMap<String, Cid>) {
    let sk = p256::ecdsa::SigningKey::from_slice(&[11u8; 32]).unwrap();
    let mut key_bytes = [0; 33];
    key_bytes.copy_from_slice(sk.verifying_key().to_sec1_point(true).as_bytes());
    let identity = ResolvedIdentity {
        did: DID.into(),
        document: DidDocument {
            id: DID.into(),
            also_known_as: vec![],
            verification_methods: vec![],
            services: vec![],
        },
        repo_key: AtprotoKey::P256(key_bytes),
        pds_endpoint: "https://pds.example.com".into(),
    };
    let keys: Vec<_> = (0..100)
        .map(|i| format!("{COLLECTION}/rec{i}"))
        .filter(|key| key_depth(key) == 0)
        .take(count)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(keys.len(), count);
    let mut blocks = Vec::new();
    let mut records = BTreeMap::new();
    let mut entries = Vec::new();
    for key in &keys {
        let bytes = record(key).encode_canonical().unwrap();
        let cid = Cid::for_bytes(&bytes);
        records.insert(key.clone(), cid);
        blocks.push((cid, bytes));
        entries.push(Value::Map(vec![
            ("p".into(), Value::Int(0)),
            ("k".into(), Value::Bytes(key.as_bytes().to_vec())),
            ("v".into(), Value::Link(cid)),
            ("t".into(), Value::Null),
        ]));
    }
    let node = Value::Map(vec![
        ("l".into(), Value::Null),
        ("e".into(), Value::Array(entries)),
    ]);
    let bytes = node.encode_canonical().unwrap();
    let data = Cid::for_bytes(&bytes);
    blocks.push((data, bytes));
    let mut fields = vec![
        ("data".into(), Value::Link(data)),
        ("did".into(), Value::Text(DID.into())),
        ("prev".into(), Value::Null),
        ("rev".into(), Value::Text(rev.into())),
        ("version".into(), Value::Int(3)),
    ];
    let digest: [u8; 32] =
        Sha256::digest(Value::Map(fields.clone()).encode_canonical().unwrap()).into();
    let signature: p256::ecdsa::Signature = sk.sign_prehash(&digest).unwrap();
    fields.push((
        "sig".into(),
        Value::Bytes(signature.normalize_s().to_bytes().to_vec()),
    ));
    let bytes = Value::Map(fields).encode_canonical().unwrap();
    let commit = Cid::for_bytes(&bytes);
    blocks.push((commit, bytes));
    (
        identity,
        CarArchive::write(&[commit], &blocks).unwrap(),
        records,
    )
}

fn event(action: &str, rkey: &str, text: &str) -> Vec<u8> {
    let cid = Cid::for_bytes(&record(text).encode_canonical().unwrap());
    serde_json::to_vec(&serde_json::json!({
        "did": DID, "kind": "commit", "commit": {
            "rev": REV2, "operation": action, "collection": COLLECTION,
            "rkey": rkey, "cid": cid.to_string(),
            "record": {"$type": COLLECTION, "text": text}
        }
    }))
    .unwrap()
}

fn current(store: &FileRecordStore) -> BTreeMap<String, Cid> {
    store
        .list_records(DID)
        .unwrap()
        .into_iter()
        .map(|r| (format!("{}/{}", r.collection, r.rkey), r.cid))
        .collect()
}

/// Oracle: a verified CAR must repair the original signed map even if an
/// earlier live file mutation failed before publishing its inventory.
#[test]
fn full_car_repairs_failed_inventory_publication() {
    for action in ["update", "delete"] {
        let dir = std::env::temp_dir().join(format!(
            "atproto-publication-{}-{action}",
            std::process::id()
        ));
        let (identity, car, initial) = snapshot(REV1);
        let mut store = FileRecordStore::open(&dir).unwrap();
        let manifest = store.apply_car(&identity, &car).unwrap().manifest;
        let key = initial.keys().next().unwrap();
        let tmp = dir.join("did_plc_inventorysubject/inventory.json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        let frame = parse_jetstream_event(&event(
            action,
            key.split_once('/').unwrap().1,
            "failed mutation",
        ))
        .unwrap();
        let mut follow = LiveFollow::new(DID, Some(REV1.into()), None);
        assert!(follow.apply_event(&mut store, &frame).is_err());
        assert_eq!(store.load_manifest(DID).unwrap(), Some(manifest));
        assert!(store.list_records(DID).is_err());
        std::fs::remove_dir(&tmp).unwrap();
        let (_, next, _) = snapshot(REV3);
        store.apply_car(&identity, &next).unwrap();
        assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), initial);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Oracle: inventory publication failure occurs only after all CAR file puts;
/// retry restores the verified map and provenance without per-record JSON I/O.
#[test]
fn full_car_batches_inventory_publication() {
    let dir = std::env::temp_dir().join(format!("atproto-batch-{}", std::process::id()));
    let (identity, empty, _) = snapshot_with_count(REV1, 0);
    let mut store = FileRecordStore::open(&dir).unwrap();
    let before = store.apply_car(&identity, &empty).unwrap().manifest;
    let tmp = dir.join("did_plc_inventorysubject/inventory.json.tmp");
    std::fs::create_dir(&tmp).unwrap();
    let (_, next, expected) = snapshot(REV3);
    assert!(store.apply_car(&identity, &next).is_err());
    for (key, cid) in &expected {
        let (collection, rkey) = key.split_once('/').unwrap();
        assert_eq!(
            store
                .get_record(DID, collection, rkey)
                .unwrap()
                .unwrap()
                .cid,
            *cid
        );
    }
    assert!(current(&store).is_empty());
    assert_eq!(store.load_manifest(DID).unwrap(), Some(before));
    std::fs::remove_dir(tmp).unwrap();
    store.apply_car(&identity, &next).unwrap();
    assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), expected);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Oracle: damage repair never changes the deletion mark's last-known CID.
#[test]
fn full_car_deletion_reports_original_cid_for_missing_file() {
    let dir = std::env::temp_dir().join(format!("atproto-delete-report-{}", std::process::id()));
    let (identity, car, initial) = snapshot(REV1);
    let mut store = FileRecordStore::open(&dir).unwrap();
    store.apply_car(&identity, &car).unwrap();
    let key = initial.keys().next().unwrap();
    let path = dir
        .join("did_plc_inventorysubject")
        .join(format!("{key}.cbor"));
    std::fs::remove_file(path).unwrap();
    let (_, empty, _) = snapshot_with_count(REV3, 0);
    let outcome = store.apply_car(&identity, &empty).unwrap();
    for change in &outcome.report.changes {
        assert!(change.deleted);
        assert_eq!(
            change.cid,
            initial[&format!("{}/{}", change.collection, change.rkey)]
        );
    }
    assert_eq!(outcome.report.deleted, initial.len());
    assert!(current(&FileRecordStore::open(&dir).unwrap()).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    /// Oracle: a BTreeMap model applies generated normalized puts/deletes;
    /// every reopen must equal that map, and provenance must stay immutable.
    #[test]
    fn generated_live_sequences_match_model(
        operations in prop::collection::vec((0usize..3, any::<bool>(), "[a-z]{0,12}"), 1..20)
    ) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("atproto-model-{}-{serial}", std::process::id()));
        let (identity, car, mut model) = snapshot(REV1);
        let mut store = FileRecordStore::open(&dir).unwrap();
        let manifest = store.apply_car(&identity, &car).unwrap().manifest;
        let mut keys: Vec<_> = model.keys().cloned().collect();
        keys.push(format!("{COLLECTION}/live-only"));
        let mut follow = LiveFollow::new(DID, Some(REV1.into()), None);
        for (step, (key_index, delete, text)) in operations.into_iter().enumerate() {
            let key = &keys[key_index];
            let action = if delete { "delete" } else { "update" };
            let mut normalized = parse_jetstream_event(&event(action, key.split_once('/').unwrap().1, &text)).unwrap();
            normalized.rev = Some(format!("3jzfcijpj2z2{}", char::from(b'c' + u8::try_from(step).unwrap())));
            follow.apply_event(&mut store, &normalized).unwrap();
            if delete { model.remove(key); } else {
                model.insert(key.clone(), Cid::for_bytes(&record(&text).encode_canonical().unwrap()));
            }
            store = FileRecordStore::open(&dir).unwrap();
            prop_assert_eq!(current(&store), model.clone());
            prop_assert_eq!(store.load_manifest(DID).unwrap(), Some(manifest.clone()));
        }
        let (_, next_car, expected) = snapshot("3jzfcijpj2z3a");
        store.apply_car(&identity, &next_car).unwrap();
        prop_assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Oracle: signed initial map + one accepted operation, checked through both
/// library and real CLI after reopen; provenance remains exactly the snapshot.
#[test]
fn snapshot_live_operations_reopen_show_and_reconcile() {
    for action in ["create", "update", "delete"] {
        let dir =
            std::env::temp_dir().join(format!("atproto-inventory-{}-{action}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (identity, car, initial) = snapshot(REV1);
        let mut store = FileRecordStore::open(&dir).unwrap();
        let manifest = store.apply_car(&identity, &car).unwrap().manifest;
        // A legacy snapshot-only store has no current inventory yet.
        let inventory_path = dir.join("did_plc_inventorysubject/inventory.json");
        if inventory_path.exists() {
            std::fs::remove_file(inventory_path).unwrap();
        }
        assert_eq!(current(&store), initial);
        let key = if action == "create" {
            format!("{COLLECTION}/live-only")
        } else {
            initial.keys().next().unwrap().clone()
        };
        let rkey = key.split_once('/').unwrap().1;
        let frame = event(action, rkey, "live replacement");
        // Exercise CLI follow for every action as well as normalized application.
        let frame_path = dir.join("frames.jsonl");
        std::fs::write(&frame_path, &frame).unwrap();
        let output = Command::new(importer_bin())
            .args([
                "follow",
                "--store",
                dir.to_str().unwrap(),
                "--did",
                DID,
                "--format",
                "jetstream",
                "--frames",
                frame_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut model = initial.clone();
        if action == "delete" {
            model.remove(&key);
        } else {
            model.insert(
                key.clone(),
                Cid::for_bytes(&record("live replacement").encode_canonical().unwrap()),
            );
        }
        let mut reopened = FileRecordStore::open(&dir).unwrap();
        assert_eq!(current(&reopened), model, "{action}");
        assert_eq!(reopened.load_manifest(DID).unwrap(), Some(manifest.clone()));
        let shown = Command::new(importer_bin())
            .args(["show", "--store", dir.to_str().unwrap(), "--did", DID])
            .output()
            .unwrap();
        assert!(
            shown.status.success(),
            "{}",
            String::from_utf8_lossy(&shown.stderr)
        );
        let shown: serde_json::Value = serde_json::from_slice(&shown.stdout).unwrap();
        let shown_records: BTreeMap<String, Cid> = shown["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    format!(
                        "{}/{}",
                        r["collection"].as_str().unwrap(),
                        r["rkey"].as_str().unwrap()
                    ),
                    Cid::parse(r["cid"].as_str().unwrap()).unwrap(),
                )
            })
            .collect();
        assert_eq!(shown_records, model);
        assert_eq!(shown["manifest"], serde_json::to_value(&manifest).unwrap());

        // Same contents as the original, newer verified revision: restore live
        // updates/deletes and remove live-only creations (not an old-manifest diff).
        let (_, next_car, _) = snapshot(REV3);
        reopened.apply_car(&identity, &next_car).unwrap();
        assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), initial);
        assert!(
            reopened
                .get_record(DID, COLLECTION, "live-only")
                .unwrap()
                .is_none()
        );

        // Independently exercise normalized operations into this same backend.
        let mut follow = LiveFollow::new(DID, Some(REV1.into()), None);
        follow
            .apply_event(&mut reopened, &parse_jetstream_event(&frame).unwrap())
            .unwrap();
        assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), model);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

fn timed_event(action: &str, rkey: &str, text: &str, rev: &str, time_us: i64) -> Vec<u8> {
    let mut frame: serde_json::Value = serde_json::from_slice(&event(action, rkey, text)).unwrap();
    frame["commit"]["rev"] = rev.into();
    frame["time_us"] = time_us.into();
    serde_json::to_vec(&frame).unwrap()
}

/// Oracle (#20379): captured Jetstream follow applies every operation of a
/// commit that shares one rev, skips a redelivered event, and carries on
/// to the next commit; the store equals the snapshot plus every accepted
/// operation.
#[test]
fn cli_follow_applies_every_operation_of_a_jetstream_commit() {
    let dir = std::env::temp_dir().join(format!("atproto-same-rev-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (identity, car, initial) = snapshot(REV1);
    FileRecordStore::open(&dir)
        .unwrap()
        .apply_car(&identity, &car)
        .unwrap();
    let keys: Vec<String> = initial.keys().cloned().collect();
    let rkey = |key: &String| key.split_once('/').unwrap().1.to_string();
    let frames = [
        timed_event("delete", &rkey(&keys[0]), "gone", REV2, 1_000),
        timed_event("delete", &rkey(&keys[1]), "gone", REV2, 1_001),
        timed_event("create", "live-only", "same commit", REV2, 1_002),
        // A reconnect redelivers the second delete.
        timed_event("delete", &rkey(&keys[1]), "gone", REV2, 1_001),
        timed_event("create", "later", "next commit", REV3, 1_003),
    ];
    let mut lines = Vec::new();
    for frame in &frames {
        lines.extend_from_slice(frame);
        lines.push(b'\n');
    }
    let frame_path = dir.join("frames.jsonl");
    std::fs::write(&frame_path, &lines).unwrap();
    let output = Command::new(importer_bin())
        .args([
            "follow",
            "--store",
            dir.to_str().unwrap(),
            "--did",
            DID,
            "--format",
            "jetstream",
            "--frames",
            frame_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["events"], 5);
    assert_eq!(report["duplicates"], 1);
    assert_eq!(report["put"], 2);
    assert_eq!(report["deleted"], 2);
    assert_eq!(report["lastRev"], REV3);
    assert_eq!(report["resumeCursor"], 1_003);

    let expected: BTreeMap<String, Cid> = [("live-only", "same commit"), ("later", "next commit")]
        .into_iter()
        .map(|(rkey, text)| {
            (
                format!("{COLLECTION}/{rkey}"),
                Cid::for_bytes(&record(text).encode_canonical().unwrap()),
            )
        })
        .collect();
    assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), expected);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn run_follow(dir: &std::path::Path, frames: &[Vec<u8>]) -> std::process::Output {
    let mut lines = Vec::new();
    for frame in frames {
        lines.extend_from_slice(frame);
        lines.push(b'\n');
    }
    let frame_path = dir.join("frames.jsonl");
    std::fs::write(&frame_path, &lines).unwrap();
    Command::new(importer_bin())
        .args([
            "follow",
            "--store",
            dir.to_str().unwrap(),
            "--did",
            DID,
            "--format",
            "jetstream",
            "--frames",
            frame_path.to_str().unwrap(),
        ])
        .output()
        .unwrap()
}

/// Oracle (#22077, the issue's recipe through the real CLI): one
/// invocation deletes a snapshot record at REV2 and recreates it at
/// REV3; a second invocation re-presenting the earlier REV2 delete
/// reports it as a duplicate and leaves the recreated record in
/// place, and the same delete re-stamped with a fresh `time_us`
/// fails as a rev regression — reopened records equal the snapshot
/// plus the accepted ordered operations, and the verified snapshot
/// manifest is never relabelled by live progress.
#[test]
fn cli_follow_progress_survives_restart_and_rejects_stale_replay() {
    let dir = std::env::temp_dir().join(format!("atproto-restart-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (identity, car, initial) = snapshot(REV1);
    let mut store = FileRecordStore::open(&dir).unwrap();
    let manifest = store.apply_car(&identity, &car).unwrap().manifest;
    drop(store);
    let key = initial.keys().next().unwrap().clone();
    let rkey = key.split_once('/').unwrap().1;

    // Invocation one: delete the record, then recreate it, in order.
    let output = run_follow(
        &dir,
        &[
            timed_event("delete", rkey, "gone", REV2, 2_000),
            timed_event("create", rkey, "recreated", REV3, 2_001),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["deleted"], 1);
    assert_eq!(report["put"], 1);
    assert_eq!(report["lastRev"], REV3);
    assert_eq!(report["resumeCursor"], 2_001);
    let recreated = Cid::for_bytes(&record("recreated").encode_canonical().unwrap());
    let mut expected = initial.clone();
    expected.insert(key.clone(), recreated);
    let reopened = FileRecordStore::open(&dir).unwrap();
    assert_eq!(current(&reopened), expected);
    assert_eq!(reopened.load_manifest(DID).unwrap(), Some(manifest.clone()));
    let progress = reopened.load_follow_progress(DID).unwrap().unwrap();
    assert_eq!(progress.last_rev.as_deref(), Some(REV3));
    assert_eq!(progress.last_time_us, Some(2_001));
    drop(reopened);

    // Invocation two: the earlier delete is re-delivered. It is a
    // duplicate, not a rollback.
    let output = run_follow(&dir, &[timed_event("delete", rkey, "gone", REV2, 2_000)]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["duplicates"], 1);
    assert_eq!(report["deleted"], 0);
    assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), expected);

    // Invocation three: the same delete re-stamped with a fresh
    // time_us is an older rev and is rejected; the mirror is
    // untouched.
    let output = run_follow(&dir, &[timed_event("delete", rkey, "gone", REV2, 3_000)]);
    assert!(!output.status.success());
    assert_eq!(current(&FileRecordStore::open(&dir).unwrap()), expected);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Oracle (#22341): `--key` verifies firehose commits, and Jetstream
/// events carry no signature to verify, so the CLI refuses `--key`
/// with `--format jetstream` before touching the store or the frames.
#[test]
fn cli_follow_refuses_a_key_for_jetstream() {
    let dir = std::env::temp_dir().join(format!("atproto-follow-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sk = p256::ecdsa::SigningKey::from_slice(&[31u8; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut key_bytes = [0u8; 33];
    key_bytes.copy_from_slice(compressed.as_bytes());
    let did_key = AtprotoKey::P256(key_bytes).did_key();
    let output = Command::new(importer_bin())
        .args([
            "follow",
            "--store",
            dir.to_str().unwrap(),
            "--did",
            DID,
            "--format",
            "jetstream",
            "--frames",
            dir.join("absent.jsonl").to_str().unwrap(),
            "--key",
            &did_key,
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Jetstream"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}
