//! Offline-replay defensive verification tests for `id_core::idbundle_v2`.
//!
//! Exercises path and lowercase-hex validators, `IdBundleV2Reader` streaming
//! verification and bounded reads, payload bit-flip and truncation rejection,
//! `NodeBackupManifest` deterministic domain-separated digests and 1:1 archive
//! parity, schema/unknown-field rejection, and `BagIt` v1.0 companion emit and
//! fail-closed verification (Refs #22035, Refs #3447).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::Cursor;

use id_core::idbundle::{IdBundleError, IdBundleV2Writer};
use id_core::idbundle_v2::{
    BAGIT_MANIFEST_BLAKE3_NAME, BAGIT_TAGMANIFEST_BLAKE3_NAME, BAGIT_TXT_NAME, BackupEntryKind,
    BagItError, IdBundleV2Reader, NODE_BACKUP_MANIFEST_ENTRY, NODE_BACKUP_SCHEMA_V2,
    NodeBackupManifest, NodeBackupManifestEntry, is_lowercase_hex_digest, is_safe_bundle_v2_path,
    verify_bagit_companion, write_bagit_companion,
};
use tempfile::tempdir;

fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn build_archive_with_manifest(
    payload_entries: &[(&str, &str, BackupEntryKind, &[u8])],
) -> (Vec<u8>, NodeBackupManifest) {
    let manifest_entries: Vec<NodeBackupManifestEntry> = payload_entries
        .iter()
        .map(|(name, media_type, kind, bytes)| NodeBackupManifestEntry {
            name: (*name).to_owned(),
            media_type: (*media_type).to_owned(),
            length: u64::try_from(bytes.len()).expect("len fits u64"),
            blake3: blake3_hex(bytes),
            kind: *kind,
        })
        .collect();

    let manifest = NodeBackupManifest::build(
        "node-offline-replay-01",
        "backup-20261230-r204",
        1_735_591_144_000,
        vec![String::from("stores/home.redb")],
        vec![String::from("world-alpha")],
        vec![String::from("inst-001")],
        manifest_entries,
    )
    .expect("build canonical manifest");

    let manifest_json = serde_json::to_vec(&manifest).expect("serialize manifest");
    let mut writer = IdBundleV2Writer::new(Vec::new()).expect("new v2 writer");
    writer
        .add_entry(
            NODE_BACKUP_MANIFEST_ENTRY,
            "application/json",
            u64::try_from(manifest_json.len()).expect("manifest len fits u64"),
            Cursor::new(&manifest_json),
        )
        .expect("add manifest entry");
    for (name, media_type, _kind, bytes) in payload_entries {
        writer
            .add_entry(
                name,
                media_type,
                u64::try_from(bytes.len()).expect("payload len fits u64"),
                Cursor::new(*bytes),
            )
            .expect("add payload entry");
    }
    let archive_bytes = writer.finish().expect("finish v2 archive");
    (archive_bytes, manifest)
}

#[test]
fn offline_replay_path_and_hex_digest_validators_fail_closed() {
    assert!(is_safe_bundle_v2_path("manifest.json"));
    assert!(is_safe_bundle_v2_path("worlds/alpha/journal.jsonl"));

    for unsafe_path in [
        "",
        "/etc/passwd",
        "worlds/",
        "worlds//journal.jsonl",
        "worlds/../escape",
        "./manifest.json",
        "worlds\\journal.jsonl",
        "C:evil.txt",
        "bad\0name",
        "bad\nname",
        "bad\x7fname",
    ] {
        assert!(
            !is_safe_bundle_v2_path(unsafe_path),
            "path must be rejected: {unsafe_path:?}"
        );
    }

    let valid_hex = blake3_hex(b"canonical");
    assert!(is_lowercase_hex_digest(&valid_hex));
    assert!(!is_lowercase_hex_digest(&valid_hex.to_ascii_uppercase()));
    assert!(!is_lowercase_hex_digest(&valid_hex[..63]));
    assert!(!is_lowercase_hex_digest(&format!("{valid_hex}0")));
    assert!(!is_lowercase_hex_digest(&"g".repeat(64)));
}

#[test]
fn offline_replay_reader_verifies_and_extracts_entries_and_enforces_bounds() {
    let payload = b"journal-line-1\njournal-line-2\n";
    let (archive_bytes, manifest) = build_archive_with_manifest(&[(
        "worlds/alpha/journal.jsonl",
        "application/x-ndjson",
        BackupEntryKind::WorldFile,
        payload,
    )]);

    let mut reader =
        IdBundleV2Reader::open_verified(Cursor::new(archive_bytes)).expect("open verified archive");
    assert_eq!(reader.entries().len(), 2);
    assert_eq!(
        reader.entry_media_type("worlds/alpha/journal.jsonl"),
        Some("application/x-ndjson")
    );
    assert_eq!(
        reader.entry_media_type(NODE_BACKUP_MANIFEST_ENTRY),
        Some("application/json")
    );

    // Streaming extraction reproduces exact payload bytes.
    let mut extracted = Vec::new();
    let verified = reader
        .extract_entry_to("worlds/alpha/journal.jsonl", &mut extracted)
        .expect("extract payload");
    assert_eq!(extracted, payload);
    assert_eq!(verified.blake3, blake3_hex(payload));

    // Unsafe path rejected by extract_entry_to.
    let mut sink = Vec::new();
    assert!(matches!(
        reader.extract_entry_to("../escape", &mut sink),
        Err(IdBundleError::UnsafeEntryName(_))
    ));

    // Bounded metadata read enforces max_bytes ceiling.
    let raw_manifest = reader
        .read_entry_bounded(NODE_BACKUP_MANIFEST_ENTRY, 65_536)
        .expect("bounded manifest read");
    let decoded: NodeBackupManifest =
        serde_json::from_slice(&raw_manifest).expect("decode manifest");
    assert_eq!(decoded, manifest);

    assert!(
        reader
            .read_entry_bounded(NODE_BACKUP_MANIFEST_ENTRY, 4)
            .is_err()
    );
}

#[test]
fn offline_replay_reader_rejects_payload_bitflip_and_truncation() {
    let payload = b"immutable offline replay snapshot payload bytes";
    let (archive_bytes, _manifest) = build_archive_with_manifest(&[(
        "stores/home.redb",
        "application/octet-stream",
        BackupEntryKind::RedbStore,
        payload,
    )]);

    // Flip a byte inside the payload region of the archive.
    let mut flipped = archive_bytes.clone();
    let needle = b"immutable offline";
    let pos = flipped
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("payload bytes present in archive");
    flipped[pos] ^= 0x01;
    assert!(IdBundleV2Reader::open_verified(Cursor::new(flipped)).is_err());

    // Truncating the archive trailer or body fails closed.
    let truncated = archive_bytes[..archive_bytes.len().saturating_sub(8)].to_vec();
    assert!(IdBundleV2Reader::open_verified(Cursor::new(truncated)).is_err());
}

#[test]
fn offline_replay_manifest_build_canonical_digest_and_tamper_rejection() {
    let entry_b = NodeBackupManifestEntry {
        name: String::from("worlds/b/journal.jsonl"),
        media_type: String::from("application/x-ndjson"),
        length: 12,
        blake3: blake3_hex(b"world-b-data"),
        kind: BackupEntryKind::WorldFile,
    };
    let entry_a = NodeBackupManifestEntry {
        name: String::from("stores/a.redb"),
        media_type: String::from("application/octet-stream"),
        length: 12,
        blake3: blake3_hex(b"store-a-data"),
        kind: BackupEntryKind::RedbStore,
    };

    // Unsorted / duplicate inputs canonicalize to the exact same manifest_digest.
    let m1 = NodeBackupManifest::build(
        "node-1",
        "bk-1",
        42,
        vec![
            String::from("b.redb"),
            String::from("a.redb"),
            String::from("a.redb"),
        ],
        vec![String::from("w2"), String::from("w1")],
        vec![String::from("i2"), String::from("i1")],
        vec![entry_b.clone(), entry_a.clone()],
    )
    .expect("m1 builds");
    let m2 = NodeBackupManifest::build(
        "node-1",
        "bk-1",
        42,
        vec![String::from("a.redb"), String::from("b.redb")],
        vec![String::from("w1"), String::from("w2")],
        vec![String::from("i1"), String::from("i2")],
        vec![entry_a, entry_b],
    )
    .expect("m2 builds");
    assert_eq!(m1, m2);
    assert_eq!(m1.manifest_digest, m2.manifest_digest);
    m1.verify().expect("m1 verifies");
    assert_eq!(
        m1.manifest_digest_bytes().expect("32-byte digest").len(),
        32
    );

    // Tampering created_at_ms or node_id breaks manifest_digest verification.
    let mut bad_ts = m1.clone();
    bad_ts.created_at_ms = 43;
    assert!(matches!(
        bad_ts.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));

    let mut bad_node = m1;
    bad_node.node_id = String::from("node-2");
    assert!(matches!(
        bad_node.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));
}

#[test]
fn offline_replay_manifest_rejects_unknown_fields_bad_schema_and_reserved_name() {
    let valid = NodeBackupManifest::build(
        "node-1",
        "bk-1",
        100,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .expect("empty manifest builds");

    // Unknown JSON field rejected via deny_unknown_fields.
    let mut val = serde_json::to_value(&valid).expect("to json value");
    val.as_object_mut()
        .expect("json object")
        .insert(String::from("extra"), serde_json::json!(true));
    assert!(serde_json::from_value::<NodeBackupManifest>(val).is_err());

    // Wrong schema rejected.
    let mut bad_schema = valid.clone();
    bad_schema.schema = String::from("id.backup/v99");
    assert!(matches!(
        bad_schema.verify(),
        Err(IdBundleError::InvalidHeader(_))
    ));
    assert_eq!(valid.schema, NODE_BACKUP_SCHEMA_V2);

    // Reserved manifest.json inside entries rejected as DuplicateEntry.
    let reserved_entry = NodeBackupManifestEntry {
        name: String::from(NODE_BACKUP_MANIFEST_ENTRY),
        media_type: String::from("application/json"),
        length: 2,
        blake3: blake3_hex(b"{}"),
        kind: BackupEntryKind::NodeMetadata,
    };
    assert!(matches!(
        NodeBackupManifest::build(
            "node-1",
            "bk-2",
            100,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![reserved_entry],
        ),
        Err(IdBundleError::DuplicateEntry(_))
    ));

    // Uppercase hex digest inside entry rejected.
    let upper_entry = NodeBackupManifestEntry {
        name: String::from("meta/config.json"),
        media_type: String::from("application/json"),
        length: 2,
        blake3: blake3_hex(b"{}").to_ascii_uppercase(),
        kind: BackupEntryKind::NodeMetadata,
    };
    assert!(
        NodeBackupManifest::build(
            "node-1",
            "bk-3",
            100,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![upper_entry],
        )
        .is_err()
    );
}

#[test]
fn offline_replay_manifest_verify_against_reader_enforces_exact_parity() {
    let payload = b"world-state-bytes";
    let (archive_bytes, manifest) = build_archive_with_manifest(&[(
        "worlds/alpha/state.bin",
        "application/octet-stream",
        BackupEntryKind::WorldFile,
        payload,
    )]);

    let reader =
        IdBundleV2Reader::open_verified(Cursor::new(archive_bytes)).expect("open verified archive");
    manifest
        .verify_against_reader(&reader)
        .expect("exact 1:1 parity passes");

    // Archive containing an extra undeclared entry fails verify_against_reader.
    let manifest_json = serde_json::to_vec(&manifest).expect("manifest json");
    let mut writer = IdBundleV2Writer::new(Vec::new()).expect("writer");
    writer
        .add_entry(
            NODE_BACKUP_MANIFEST_ENTRY,
            "application/json",
            u64::try_from(manifest_json.len()).expect("len"),
            Cursor::new(&manifest_json),
        )
        .expect("add manifest");
    writer
        .add_entry(
            "worlds/alpha/state.bin",
            "application/octet-stream",
            u64::try_from(payload.len()).expect("len"),
            Cursor::new(payload),
        )
        .expect("add declared");
    let extra = b"undeclared";
    writer
        .add_entry(
            "worlds/alpha/smuggled.bin",
            "application/octet-stream",
            u64::try_from(extra.len()).expect("len"),
            Cursor::new(extra),
        )
        .expect("add smuggled");
    let smuggled_archive = writer.finish().expect("finish smuggled");
    let smuggled_reader =
        IdBundleV2Reader::open_verified(Cursor::new(smuggled_archive)).expect("open smuggled");
    assert!(manifest.verify_against_reader(&smuggled_reader).is_err());

    // Framed media_type mismatch fails verify_against_reader.
    let mut wrong_mt_writer = IdBundleV2Writer::new(Vec::new()).expect("writer");
    wrong_mt_writer
        .add_entry(
            NODE_BACKUP_MANIFEST_ENTRY,
            "application/json",
            u64::try_from(manifest_json.len()).expect("len"),
            Cursor::new(&manifest_json),
        )
        .expect("add manifest");
    wrong_mt_writer
        .add_entry(
            "worlds/alpha/state.bin",
            "text/plain",
            u64::try_from(payload.len()).expect("len"),
            Cursor::new(payload),
        )
        .expect("add wrong media_type");
    let wrong_mt_archive = wrong_mt_writer.finish().expect("finish wrong mt");
    let wrong_mt_reader =
        IdBundleV2Reader::open_verified(Cursor::new(wrong_mt_archive)).expect("open wrong mt");
    assert!(manifest.verify_against_reader(&wrong_mt_reader).is_err());
}

#[test]
fn offline_replay_bagit_companion_roundtrip_and_digest_tamper_rejection() {
    let dir = tempdir().expect("tempdir");
    let data_dir = dir.path().join("data");
    fs::create_dir_all(data_dir.join("worlds")).expect("create data/worlds");
    fs::write(data_dir.join("worlds/journal.jsonl"), b"{\"seq\":1}\n").expect("write journal");
    fs::write(data_dir.join("backup.idbundle"), b"IDBUNDLE-PAYLOAD").expect("write bundle");

    let emit_report = write_bagit_companion(dir.path()).expect("emit bagit companion");
    assert_eq!(emit_report.payload_file_count, 2);
    assert_eq!(emit_report.total_payload_bytes, 26);

    let verify_report = verify_bagit_companion(dir.path()).expect("verify bagit companion");
    assert_eq!(verify_report, emit_report);

    // Tampering a payload file triggers BagItError::DigestMismatch.
    fs::write(data_dir.join("worlds/journal.jsonl"), b"{\"seq\":2}\n").expect("tamper payload");
    assert!(matches!(
        verify_bagit_companion(dir.path()),
        Err(BagItError::DigestMismatch { .. })
    ));
}

#[test]
fn offline_replay_bagit_companion_rejects_extra_missing_and_malformed_manifests() {
    let dir = tempdir().expect("tempdir");
    let data_dir = dir.path().join("data");
    fs::create_dir_all(&data_dir).expect("create data dir");
    let file_a = data_dir.join("a.bin");
    fs::write(&file_a, b"alpha").expect("write a.bin");

    let _ = write_bagit_companion(dir.path()).expect("emit bagit");

    // Unlisted extra file under data/ rejected as ExtraPayloadFile.
    let extra = data_dir.join("unlisted.bin");
    fs::write(&extra, b"sneaky").expect("write unlisted");
    assert!(matches!(
        verify_bagit_companion(dir.path()),
        Err(BagItError::ExtraPayloadFile(_))
    ));
    fs::remove_file(&extra).expect("remove extra");

    // Missing listed payload file rejected as MissingFile.
    fs::remove_file(&file_a).expect("remove a.bin");
    assert!(matches!(
        verify_bagit_companion(dir.path()),
        Err(BagItError::MissingFile(_))
    ));
    fs::write(&file_a, b"alpha").expect("restore a.bin");

    // Corrupting bagit.txt declaration rejected as InvalidDeclaration.
    let bagit_txt = dir.path().join(BAGIT_TXT_NAME);
    fs::write(&bagit_txt, "BagIt-Version: 0.97\n").expect("corrupt bagit.txt");
    assert!(matches!(
        verify_bagit_companion(dir.path()),
        Err(BagItError::InvalidDeclaration(_))
    ));
    let _ = write_bagit_companion(dir.path()).expect("re-emit bagit");

    // Tampering manifest-blake3.txt without updating tagmanifest fails tag digest check.
    let manifest_txt = dir.path().join(BAGIT_MANIFEST_BLAKE3_NAME);
    fs::write(&manifest_txt, "not-a-valid-line\n").expect("corrupt manifest");
    assert!(matches!(
        verify_bagit_companion(dir.path()),
        Err(BagItError::DigestMismatch { .. })
    ));

    // Corrupting tagmanifest-blake3.txt fails MalformedManifest.
    let tagmanifest_txt = dir.path().join(BAGIT_TAGMANIFEST_BLAKE3_NAME);
    fs::write(&tagmanifest_txt, "bad-tag-line\n").expect("corrupt tagmanifest");
    assert!(matches!(
        verify_bagit_companion(dir.path()),
        Err(BagItError::MalformedManifest { .. })
    ));
}
