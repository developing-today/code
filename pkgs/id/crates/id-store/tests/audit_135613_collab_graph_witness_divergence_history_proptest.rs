//! Property-based audit suite for `id_store::collab_graph::witness::divergence::history`
//! (`pkgs/id/crates/id-store/src/collab_graph/witness/divergence/history.rs`).
//!
//! Refs #32506, #32508, #32509.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T13:56:13Z,
//! local=2026-12-29T07:56:13-06:00.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use id_store::collab_graph::{
    Descriptor, DocumentLog, Session, Snapshot, Through, witness::NoteWitness,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use serde_json::{Value, json};
use tempfile::tempdir;

const RECORDS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_records_v1");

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

struct HistoryFixture {
    log: DocumentLog,
    key: SigningKey,
    owner: [u8; 32],
    doc: String,
    d: Descriptor,
}

impl HistoryFixture {
    fn new(path: &std::path::Path, key_seed: u8, text: &str) -> Result<Self> {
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
        let (d, w) = NoteWitness::create(&key, &template, &pm(text), [key_seed; 32])?;
        log.save_verified(&d, &[], None, &pm(text), &w, owner, |_, _, _| Ok(()))?;
        Ok(Self {
            log,
            key,
            owner,
            doc: d.id()?,
            d,
        })
    }

    fn session(&self, id: &str, parent: &str) -> Session {
        Session {
            doc: self.doc.clone(),
            session: id.into(),
            host: hex::encode(self.owner),
            initial_head: parent.into(),
            initial_version: 0,
        }
    }

    fn seal(&self, parents: &[String], through: Option<Through>, text: &str) -> Result<Snapshot> {
        let w = NoteWitness::revise(
            &self.key,
            &self.d,
            parents.to_vec(),
            through.clone(),
            &pm(text),
        )?;
        self.log.save_verified(
            &self.d,
            parents,
            through,
            &pm(text),
            &w,
            self.owner,
            |_, _, _| Ok(()),
        )
    }

    fn insert(
        &self,
        session: &Session,
        parent: &str,
        base: u64,
        pos: usize,
        ch: &str,
        expected: &str,
    ) -> Result<Snapshot> {
        let step = json!({"stepType":"replace","from":pos,"to":pos,
            "slice":{"content":[{"type":"text","text":ch}]}});
        let frame = rmp_serde::to_vec(&(1_u8, base, [step.clone()], 7_u8))?;
        let signed = self.log.sign(session, &self.key, &graph('c'), &frame)?;
        let batch = self.log.accept(
            session,
            &signed,
            |b| b.authority == graph('c'),
            |steps| {
                ensure!(steps == [step], "step mismatch");
                Ok(())
            },
        )?;
        self.seal(&[parent.into()], Some(batch.through()), expected)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn prop_verified_history_accounts_for_all_signed_fork_siblings(
        key_seed in 1u8..=250u8,
        sibling_count in 2usize..=4,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("siblings.redb");
        let f = HistoryFixture::new(&path, key_seed, "base")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut expected_heads = BTreeSet::new();
        for idx in 0..sibling_count {
            let sess = f.session(&format!("branch-{idx}"), &f.d.origin);
            let ch = format!("{idx}");
            let snap = f
                .insert(&sess, &f.d.origin, 0, 1, &ch, &format!("{ch}base"))
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            expected_heads.insert(snap.head);
        }
        let doc = f.doc.clone();
        let owner = f.owner;
        drop(f.log);

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let history = cold
            .verified_history(&doc, owner, "private", &graph('e'), |b| {
                b.authority == graph('c')
            })
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(history.heads, expected_heads);
        prop_assert_eq!(history.revisions.len(), sibling_count.saturating_add(1));
        for rev in history.revisions.values() {
            prop_assert!(rev.merge.is_none());
        }
    }

    #[test]
    fn prop_verified_history_rejects_wrong_owner_build_ceiling_or_predicate(
        key_seed in 1u8..=250u8,
        wrong_owner_xor in 1u8..=255u8,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("auth.redb");
        let f = HistoryFixture::new(&path, key_seed, "hello")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let sess = f.session("s0", &f.d.origin);
        let _ = f
            .insert(&sess, &f.d.origin, 0, 1, "A", "Ahello")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut wrong_owner = f.owner;
        wrong_owner[0] ^= wrong_owner_xor;
        prop_assert!(
            f.log
                .verified_history(&f.doc, wrong_owner, "private", &graph('e'), |_| true)
                .is_err()
        );
        prop_assert!(
            f.log
                .verified_history(&f.doc, f.owner, "public", &graph('e'), |_| true)
                .is_err()
        );
        prop_assert!(
            f.log
                .verified_history(&f.doc, f.owner, "private", &graph('f'), |_| true)
                .is_err()
        );
        prop_assert!(
            f.log
                .verified_history(&f.doc, f.owner, "private", &graph('e'), |_| false)
                .is_err()
        );
    }

    #[test]
    fn prop_verified_history_rejects_trimmed_heads_hiding_a_sibling(
        key_seed in 1u8..=250u8,
        hide_first in any::<bool>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("trimmed.redb");
        let f = HistoryFixture::new(&path, key_seed, "root")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let s1 = f.session("left", &f.d.origin);
        let s2 = f.session("right", &f.d.origin);
        let left = f
            .insert(&s1, &f.d.origin, 0, 1, "L", "Lroot")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let right = f
            .insert(&s2, &f.d.origin, 0, 1, "R", "Rroot")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let doc = f.doc.clone();
        let owner = f.owner;
        drop(f.log);

        let kept = if hide_first {
            vec![right.head]
        } else {
            vec![left.head]
        };
        {
            let db = Database::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut rows = tx
                    .open_table(RECORDS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let key = format!("{doc}/heads");
                let bytes = serde_json::to_vec(&kept)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                rows.insert(key.as_str(), bytes.as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(
            cold.verified_history(&doc, owner, "private", &graph('e'), |_| true)
                .is_err()
        );
    }

    #[test]
    fn prop_verified_history_rejects_deleted_admitted_index_row(
        key_seed in 1u8..=250u8,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("missing_admitted.redb");
        let f = HistoryFixture::new(&path, key_seed, "doc")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let s1 = f.session("s1", &f.d.origin);
        let tip = f
            .insert(&s1, &f.d.origin, 0, 1, "X", "Xdoc")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let doc = f.doc.clone();
        let owner = f.owner;
        drop(f.log);

        {
            let db = Database::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut rows = tx
                    .open_table(RECORDS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let key = format!("{doc}/admitted/{}", tip.head);
                rows.remove(key.as_str())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let cold = DocumentLog::open_existing(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(
            cold.verified_history(&doc, owner, "private", &graph('e'), |_| true)
                .is_err()
        );
    }

    #[test]
    fn prop_verified_history_rejects_unsigned_checkpoint_injection(
        key_seed in 1u8..=250u8,
        hex_nibble in prop_oneof![Just('a'), Just('b'), Just('c'), Just('f')],
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("unsigned.redb");
        let f = HistoryFixture::new(&path, key_seed, "init")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let fake_id: String = std::iter::repeat_n(hex_nibble, 64).collect();
        f.log
            .checkpoint(
                &f.doc,
                &fake_id,
                std::slice::from_ref(&f.d.origin),
                None,
                &pm("unsigned"),
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(
            f.log
                .verified_history(&f.doc, f.owner, "private", &graph('e'), |_| true)
                .is_err()
        );
    }
}
