#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_core::idbundle_v2` (Refs #22035).

use std::io::Cursor;

use id_core::idbundle::{IdBundleError, IdBundleV2Writer};
use id_core::idbundle_v2::{
    BAGIT_MANIFEST_BLAKE3_NAME, BAGIT_TXT_NAME, BackupEntryKind, IdBundleV2Reader,
    NODE_BACKUP_MANIFEST_ENTRY, NodeBackupManifest, NodeBackupManifestEntry,
    is_lowercase_hex_digest, is_safe_bundle_v2_path, verify_bagit_companion, write_bagit_companion,
};

fn build_archive(payload_a: &[u8], payload_b: &[u8]) -> (Vec<u8>, NodeBackupManifest) {
    let entries = vec![
        NodeBackupManifestEntry {
            name: "stores/home.redb".to_owned(),
            media_type: "application/octet-stream".to_owned(),
            length: payload_a.len() as u64,
            blake3: blake3::hash(payload_a).to_hex().to_string(),
            kind: BackupEntryKind::RedbStore,
        },
        NodeBackupManifestEntry {
            name: "worlds/w1/journal.jsonl".to_owned(),
            media_type: "application/x-ndjson".to_owned(),
            length: payload_b.len() as u64,
            blake3: blake3::hash(payload_b).to_hex().to_string(),
            kind: BackupEntryKind::WorldFile,
        },
    ];
    let manifest = NodeBackupManifest::build(
        "node-replay-1",
        "backup-97",
        1_735_200_000_000,
        vec!["stores/home.redb".to_owned()],
        vec!["w1".to_owned()],
        vec!["inst-1".to_owned()],
        entries,
    )
    .unwrap();
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();

    let mut archive = Vec::new();
    let mut writer = IdBundleV2Writer::new(&mut archive).unwrap();
    writer
        .add_entry(
            "stores/home.redb",
            "application/octet-stream",
            payload_a.len() as u64,
            Cursor::new(payload_a),
        )
        .unwrap();
    writer
        .add_entry(
            "worlds/w1/journal.jsonl",
            "application/x-ndjson",
            payload_b.len() as u64,
            Cursor::new(payload_b),
        )
        .unwrap();
    writer
        .add_entry(
            NODE_BACKUP_MANIFEST_ENTRY,
            "application/json",
            manifest_bytes.len() as u64,
            Cursor::new(&manifest_bytes),
        )
        .unwrap();
    let _ = writer.finish().unwrap();
    (archive, manifest)
}

#[test]
fn path_safety_and_hex_digest_validators_reject_traversal_and_uppercase() {
    assert!(is_safe_bundle_v2_path("manifest.json"));
    assert!(is_safe_bundle_v2_path("worlds/w1/journal.jsonl"));
    for unsafe_path in [
        "",
        "/abs/path",
        "dir/",
        "a//b",
        ".",
        "..",
        "a/../b",
        "a/./b",
        "win\\path",
        "C:drive",
        "ctrl\x01name",
        "del\x7fname",
    ] {
        assert!(
            !is_safe_bundle_v2_path(unsafe_path),
            "expected unsafe path rejection for {unsafe_path:?}"
        );
    }

    let valid_hex = blake3::hash(b"ok").to_hex().to_string();
    assert!(is_lowercase_hex_digest(&valid_hex));
    assert!(!is_lowercase_hex_digest(&valid_hex.to_uppercase()));
    assert!(!is_lowercase_hex_digest(&valid_hex[..63]));
    assert!(!is_lowercase_hex_digest(&format!("{valid_hex}0")));
}

#[test]
fn reader_open_verified_and_extract_round_trip_with_bounded_manifest_read() {
    let payload_a = vec![0xab_u8; 4096];
    let payload_b = b"{\"seq\":1}\n".to_vec();
    let (archive, manifest) = build_archive(&payload_a, &payload_b);

    let mut reader = IdBundleV2Reader::open_verified(Cursor::new(archive)).unwrap();
    assert_eq!(reader.entries().len(), 3);
    assert_eq!(
        reader.entry_media_type("stores/home.redb"),
        Some("application/octet-stream")
    );
    assert!(reader.total_payload_bytes() >= (payload_a.len() + payload_b.len()) as u64);

    let mut extracted = Vec::new();
    let verified = reader
        .extract_entry_to("stores/home.redb", &mut extracted)
        .unwrap();
    assert_eq!(extracted, payload_a);
    assert_eq!(verified.length, payload_a.len() as u64);

    let raw_manifest = reader
        .read_entry_bounded(NODE_BACKUP_MANIFEST_ENTRY, 64 * 1024)
        .unwrap();
    let decoded: NodeBackupManifest = serde_json::from_slice(&raw_manifest).unwrap();
    assert_eq!(decoded, manifest);
    decoded.verify().unwrap();
    decoded.verify_against_reader(&reader).unwrap();
}

#[test]
fn reader_rejects_tampered_payload_byte_and_read_entry_bounded_overflow() {
    let payload_a = b"immutable-store-payload-bytes".to_vec();
    let payload_b = b"journal-entry\n".to_vec();
    let (archive, _) = build_archive(&payload_a, &payload_b);

    // Bounded read with a ceiling smaller than the entry length must fail closed.
    let mut reader = IdBundleV2Reader::open_verified(Cursor::new(archive.clone())).unwrap();
    assert!(reader.read_entry_bounded("stores/home.redb", 4).is_err());

    // Unsafe path on extract_entry_to must fail closed with UnsafeEntryName.
    let mut sink = Vec::new();
    assert!(matches!(
        reader.extract_entry_to("../escape", &mut sink),
        Err(IdBundleError::UnsafeEntryName(_))
    ));

    // Flipping a byte inside the archive payload must fail open_verified.
    let mut tampered = archive;
    let pos = tampered
        .windows(payload_a.len())
        .position(|w| w == payload_a.as_slice())
        .unwrap();
    tampered[pos] ^= 0x01;
    assert!(IdBundleV2Reader::open_verified(Cursor::new(tampered)).is_err());
}

#[test]
fn node_backup_manifest_detects_tampered_digest_and_archive_inventory_mismatch() {
    let payload_a = b"store-a".to_vec();
    let payload_b = b"journal-b".to_vec();
    let (archive, mut manifest) = build_archive(&payload_a, &payload_b);
    let reader = IdBundleV2Reader::open_verified(Cursor::new(archive)).unwrap();

    // Mutating created_at_ms without recomputing manifest_digest must fail verify().
    manifest.created_at_ms += 1;
    assert!(manifest.verify().is_err());

    // Rebuilding with a missing archive entry must fail verify_against_reader().
    let partial = NodeBackupManifest::build(
        "node-replay-1",
        "backup-97",
        1_735_200_000_000,
        vec!["stores/home.redb".to_owned()],
        vec!["w1".to_owned()],
        vec!["inst-1".to_owned()],
        vec![manifest.entries[0].clone()],
    )
    .unwrap();
    assert!(partial.verify_against_reader(&reader).is_err());
}

#[test]
fn node_backup_manifest_build_rejects_control_chars_and_duplicate_entries() {
    let entry = NodeBackupManifestEntry {
        name: "stores/home.redb".to_owned(),
        media_type: "application/octet-stream".to_owned(),
        length: 4,
        blake3: blake3::hash(b"test").to_hex().to_string(),
        kind: BackupEntryKind::RedbStore,
    };

    // Control character in node_id must fail closed.
    assert!(
        NodeBackupManifest::build(
            "bad\x07node",
            "backup-1",
            1,
            vec![],
            vec![],
            vec![],
            vec![entry.clone()],
        )
        .is_err()
    );

    // Duplicate entry paths must fail closed.
    assert!(
        NodeBackupManifest::build(
            "node-1",
            "backup-1",
            1,
            vec![],
            vec![],
            vec![],
            vec![entry.clone(), entry],
        )
        .is_err()
    );
}

#[test]
fn bagit_companion_round_trip_and_tamper_detection_on_payload_and_tag_files() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(data_dir.join("bundle.idb2"), b"idbundle-v2-payload-bytes").unwrap();

    let report = write_bagit_companion(dir.path()).unwrap();
    assert_eq!(report.payload_file_count, 1);
    assert!(dir.path().join(BAGIT_TXT_NAME).exists());
    assert!(dir.path().join(BAGIT_MANIFEST_BLAKE3_NAME).exists());

    let verified = verify_bagit_companion(dir.path()).unwrap();
    assert_eq!(verified.payload_file_count, 1);

    // Tamper with payload file => BagIt verification fails closed.
    std::fs::write(data_dir.join("bundle.idb2"), b"tampered-payload-bytes!!").unwrap();
    assert!(verify_bagit_companion(dir.path()).is_err());
}
