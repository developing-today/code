//! Spec-derived table tests for `id_core::idbundle_v2`.
//!
//! Covers constants, `is_safe_bundle_v2_path`, `is_lowercase_hex_digest`,
//! `BackupEntryKind::as_str`, `IdBundleV2Reader`, and `NodeBackupManifest`
//! deterministic build and verification against archive entries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Cursor;

use id_core::idbundle::IdBundleV2Writer;
use id_core::idbundle_v2::{
    BAGIT_MANIFEST_BLAKE3_NAME, BAGIT_TAGMANIFEST_BLAKE3_NAME, BAGIT_TXT_NAME, BackupEntryKind,
    IDBUNDLE_V2_MEDIA_TYPE, IdBundleV2Reader, NODE_BACKUP_MANIFEST_ENTRY, NODE_BACKUP_SCHEMA_V2,
    NodeBackupManifest, NodeBackupManifestEntry, is_lowercase_hex_digest, is_safe_bundle_v2_path,
};

#[test]
fn constants_and_backup_entry_kind_wire_tags_table() {
    assert_eq!(NODE_BACKUP_MANIFEST_ENTRY, "manifest.json");
    assert_eq!(NODE_BACKUP_SCHEMA_V2, "id.backup/v2");
    assert_eq!(IDBUNDLE_V2_MEDIA_TYPE, "application/vnd.id.bundle.v2");
    assert_eq!(BAGIT_TXT_NAME, "bagit.txt");
    assert_eq!(BAGIT_MANIFEST_BLAKE3_NAME, "manifest-blake3.txt");
    assert_eq!(BAGIT_TAGMANIFEST_BLAKE3_NAME, "tagmanifest-blake3.txt");

    let kinds = [
        (BackupEntryKind::RedbStore, "redb_store"),
        (BackupEntryKind::WorldFile, "world_file"),
        (BackupEntryKind::NodeMetadata, "node_metadata"),
        (BackupEntryKind::InstanceArtifact, "instance_artifact"),
        (BackupEntryKind::Other, "other"),
    ];
    for (kind, wire) in kinds {
        assert_eq!(kind.as_str(), wire);
    }
}

#[test]
fn path_safety_and_lowercase_hex_digest_tables() {
    let path_cases = [
        ("manifest.json", true),
        ("worlds/main/journal.jsonl", true),
        ("", false),
        ("/etc/passwd", false),
        ("../secret", false),
        ("a/../b", false),
        ("a\\b", false),
    ];
    for (path, expected) in path_cases {
        assert_eq!(is_safe_bundle_v2_path(path), expected, "path={path:?}");
    }

    let valid_hex = "0123456789abcdef".repeat(4);
    let upper_hex = "0123456789ABCDEF".repeat(4);
    let hex_cases = [
        (valid_hex.as_str(), true),
        (upper_hex.as_str(), false),
        ("deadbeef", false),
        ("", false),
    ];
    for (digest, expected) in hex_cases {
        assert_eq!(
            is_lowercase_hex_digest(digest),
            expected,
            "digest={digest:?}"
        );
    }
}

#[test]
fn reader_and_node_backup_manifest_verify_against_archive() {
    let world_bytes = b"{\"event\":\"created\"}\n";
    let meta_bytes = b"{\"node\":\"alpha\"}\n";

    let mut writer = IdBundleV2Writer::new(Vec::<u8>::new()).expect("init writer");
    writer
        .add_entry(
            "worlds/main/journal.jsonl",
            "application/x-ndjson",
            world_bytes.len() as u64,
            Cursor::new(world_bytes),
        )
        .expect("add world");
    writer
        .add_entry(
            "node/meta.json",
            "application/json",
            meta_bytes.len() as u64,
            Cursor::new(meta_bytes),
        )
        .expect("add meta");
    let archive = writer.finish().expect("finish archive");

    let mut reader =
        IdBundleV2Reader::open_verified(Cursor::new(archive)).expect("open verified reader");
    assert_eq!(reader.entries().len(), 2);
    assert_eq!(
        reader.total_payload_bytes(),
        (world_bytes.len() + meta_bytes.len()) as u64
    );
    assert_eq!(
        reader.entry_media_type("node/meta.json"),
        Some("application/json")
    );
    assert_eq!(
        reader
            .read_entry_bounded("node/meta.json", 1024)
            .expect("read bounded"),
        meta_bytes
    );

    // On main the manifest is built from the payloads and embedded in
    // the archive as the "manifest.json" entry; verify_against_reader
    // requires that framed entry (idbundle_v2.rs build_sample_archive).
    let payloads: [(&str, &str, &[u8]); 2] = [
        (
            "worlds/main/journal.jsonl",
            "application/x-ndjson",
            world_bytes,
        ),
        ("node/meta.json", "application/json", meta_bytes),
    ];
    let manifest_entries: Vec<NodeBackupManifestEntry> = payloads
        .iter()
        .map(|(name, media_type, bytes)| NodeBackupManifestEntry {
            name: (*name).to_owned(),
            media_type: (*media_type).to_owned(),
            length: bytes.len() as u64,
            blake3: blake3::hash(bytes).to_hex().to_string(),
            kind: if name.starts_with("worlds/") {
                BackupEntryKind::WorldFile
            } else {
                BackupEntryKind::NodeMetadata
            },
        })
        .collect();

    let manifest = NodeBackupManifest::build(
        "node-alpha",
        "backup-2026-12-28",
        1_798_450_000_000,
        vec![
            "store-b".to_owned(),
            "store-a".to_owned(),
            "store-a".to_owned(),
        ],
        vec!["main".to_owned()],
        Vec::new(),
        manifest_entries,
    )
    .expect("build manifest");

    assert_eq!(manifest.schema, NODE_BACKUP_SCHEMA_V2);
    assert_eq!(manifest.stores, vec!["store-a", "store-b"]);
    assert!(is_lowercase_hex_digest(&manifest.manifest_digest));
    assert!(manifest.verify().is_ok());

    let manifest_bytes = serde_json::to_vec(&manifest).expect("manifest json");
    let mut writer2 = IdBundleV2Writer::new(Vec::<u8>::new()).expect("init writer 2");
    for (name, media_type, bytes) in payloads {
        writer2
            .add_entry(name, media_type, bytes.len() as u64, Cursor::new(bytes))
            .expect("add payload");
    }
    writer2
        .add_entry(
            NODE_BACKUP_MANIFEST_ENTRY,
            "application/json",
            manifest_bytes.len() as u64,
            Cursor::new(manifest_bytes),
        )
        .expect("add manifest entry");
    let archive2 = writer2.finish().expect("finish archive 2");
    let reader2 =
        IdBundleV2Reader::open_verified(Cursor::new(archive2)).expect("open verified reader 2");
    assert!(manifest.verify_against_reader(&reader2).is_ok());
    assert_eq!(
        manifest
            .manifest_digest_bytes()
            .expect("digest bytes")
            .len(),
        32
    );
}
