//! Property-based audit suite for `id_store::collab_graph::chunks`
//! (`pkgs/id/crates/id-store/src/collab_graph/chunks.rs`), exercised through
//! `DocumentLog` flat (`<= 256 KiB`) and FastCDC-chunked (`> 256 KiB`) snapshots.
//!
//! Refs #32483, #32506.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T14:30:46Z,
//! local=2026-12-29T08:30:46-06:00.

use anyhow::Result;
use id_store::collab_graph::{
    Descriptor, DocumentLog, Snapshot, snapshot_bytes, witness::NoteWitness,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use serde_json::{Value, json};
use tempfile::tempdir;

const OBJECTS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_snapshot_parts_v1");

fn graph(ch: char) -> String {
    let mut s = String::with_capacity(24 + 64);
    s.push_str("content/raw-blake3-256.");
    for _ in 0..64 {
        s.push(ch);
    }
    s
}

fn pm(text: &str) -> Value {
    json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})
}

fn deterministic_text(seed: u32, len: usize) -> String {
    let mut x = seed | 1;
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let b = b'a' + u8::try_from(x % 26).unwrap_or(0);
        out.push(char::from(b));
    }
    out
}

struct ChunkFixture {
    log: DocumentLog,
    key: SigningKey,
    owner: [u8; 32],
    doc: String,
    d: Descriptor,
}

impl ChunkFixture {
    fn new(path: &std::path::Path, key_seed: u8, text: &str) -> Result<(Self, Snapshot)> {
        let log = DocumentLog::open(path)?;
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let owner = *key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64),
            "namespace",
            &graph('d'),
            "rich",
            &graph('e'),
            "private",
        )?;
        let value = pm(text);
        let (d, w) = NoteWitness::create(&key, &template, &value, [key_seed; 32])?;
        let snap = log.save_verified(&d, &[], None, &value, &w, owner, |_, _, _| Ok(()))?;
        let doc = d.id()?;
        Ok((
            Self {
                log,
                key,
                owner,
                doc,
                d,
            },
            snap,
        ))
    }

    fn revise(&self, parent: &str, text: &str) -> Result<Snapshot> {
        let value = pm(text);
        let parents = vec![parent.to_owned()];
        let w = NoteWitness::revise(&self.key, &self.d, parents.clone(), None, &value)?;
        self.log.save_verified(
            &self.d,
            &parents,
            None,
            &value,
            &w,
            self.owner,
            |_, _, _| Ok(()),
        )
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_flat_snapshot_roundtrips_without_manifest(
        key_seed in 1u8..=250u8,
        text_seed in any::<u32>(),
        len in 1usize..=4096usize,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("flat.redb");
        let text = deterministic_text(text_seed, len);
        let expected_bytes = snapshot_bytes(&pm(&text))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (f, snap) = ChunkFixture::new(&path, key_seed, &text)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(snap.manifest.is_none());
        prop_assert_eq!(snap.bytes, u64::try_from(expected_bytes.len()).unwrap_or(0));
        let doc = f.doc.clone();
        drop(f.log);

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (loaded_snap, loaded_bytes) = cold
            .latest(&doc, "private")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(loaded_snap, snap);
        prop_assert_eq!(loaded_bytes, expected_bytes);
    }

    #[test]
    fn prop_chunked_snapshot_produces_manifest_and_roundtrips_on_cold_reopen(
        key_seed in 1u8..=250u8,
        text_seed in any::<u32>(),
        extra in 1024usize..=32768usize,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("chunked.redb");
        let len = (256usize << 10).saturating_add(extra);
        let text = deterministic_text(text_seed, len);
        let expected_bytes = snapshot_bytes(&pm(&text))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (f, snap) = ChunkFixture::new(&path, key_seed, &text)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(snap.manifest.is_some());
        prop_assert_eq!(snap.bytes, u64::try_from(expected_bytes.len()).unwrap_or(0));
        let doc = f.doc.clone();
        let owner = f.owner;
        drop(f.log);

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (loaded_snap, loaded_bytes) = cold
            .latest(&doc, "private")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(loaded_snap, snap.clone());
        prop_assert_eq!(loaded_bytes, expected_bytes.clone());

        let (verified_snap, verified_bytes) = cold
            .verified_snapshot(&doc, Some(&snap.head), owner, "private")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(verified_snap, snap);
        prop_assert_eq!(verified_bytes, expected_bytes);
    }

    #[test]
    fn prop_chunked_snapshot_deduplicates_identical_large_content(
        key_seed in 1u8..=250u8,
        text_seed in any::<u32>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("dedup.redb");
        let text = deterministic_text(text_seed, (256usize << 10).saturating_add(4096));
        let (f, first) = ChunkFixture::new(&path, key_seed, &text)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let second = f
            .revise(&first.head, &text)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(first.manifest.is_some());
        prop_assert_eq!(second.manifest, first.manifest);
        prop_assert_eq!(second.snapshot, first.snapshot);
        prop_assert_eq!(second.bytes, first.bytes);
    }

    #[test]
    fn prop_corrupted_chunk_manifest_row_fails_closed_on_cold_load(
        key_seed in 1u8..=250u8,
        text_seed in any::<u32>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("bad_manifest.redb");
        let text = deterministic_text(text_seed, (256usize << 10).saturating_add(2048));
        let (f, snap) = ChunkFixture::new(&path, key_seed, &text)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let manifest_id = snap
            .manifest
            .clone()
            .ok_or_else(|| TestCaseError::fail("expected chunked manifest"))?;
        let doc = f.doc.clone();
        let owner = f.owner;
        drop(f.log);

        {
            let db = Database::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut parts = tx
                    .open_table(OBJECTS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                parts
                    .insert(manifest_id.as_str(), &b"{}"[..])
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(cold.latest(&doc, "private").is_err());
        prop_assert!(
            cold.verified_snapshot(&doc, Some(&snap.head), owner, "private")
                .is_err()
        );
    }

    #[test]
    fn prop_corrupted_flat_snapshot_row_fails_closed_on_cold_load(
        key_seed in 1u8..=250u8,
        text_seed in any::<u32>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("bad_flat.redb");
        let text = deterministic_text(text_seed, 512);
        let (f, snap) = ChunkFixture::new(&path, key_seed, &text)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(snap.manifest.is_none());
        let doc = f.doc.clone();
        drop(f.log);

        {
            let db = Database::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut parts = tx
                    .open_table(OBJECTS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                parts
                    .insert(snap.snapshot.as_str(), &b"tampered"[..])
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(cold.latest(&doc, "private").is_err());
    }
}
