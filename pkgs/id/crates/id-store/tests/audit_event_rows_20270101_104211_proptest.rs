//! Property-based audit suite for [`id_store::event_rows`].
//!
//! Validates `RowRead`, `RowWrite`, `EventWriteTransaction`, and
//! `with_write_transaction` across both real `redb` transactions
//! (`WriteTransaction`, `&WriteTransaction`, `ReadTransaction`) and
//! deterministic in-memory models:
//! - Single-value `put`/`get`/`remove` round-trips including empty keys/values
//! - Multimap `multi_put`/`multi_values`/`multi_remove` set semantics and byte order
//! - Paged `scan_page` (including `limit == 0`) and `scan_all` reconstruction
//! - `&WriteTransaction` compatibility adapter equivalence
//! - `with_write_transaction` commit, abort (`changed == false`), and error rollback
//! - `RowRead::scan_all` multi-page stitching across `PAGE_SIZE = 256` boundaries
//! - `&mut R` blanket delegation and lifecycle hook accounting
//!
//! Refs #4405, #9083

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::ops::Bound;

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::StoreError;
use proptest::prelude::*;
use redb::{Database, ReadableDatabase as _};
use tempfile::TempDir;

const KV_TABLE: &str = "audit_kv";
const MM_TABLE: &str = "audit_mm";

fn open_temp_db() -> Result<(TempDir, Database), TestCaseError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let path = dir.path().join("event_rows_audit.redb");
    let db = Database::create(&path)
        .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?;
    Ok((dir, db))
}

fn ensure_tables(db: &Database) -> Result<(), TestCaseError> {
    let mut txn = db
        .begin_write()
        .map_err(|err| TestCaseError::fail(format!("begin_write init failed: {err}")))?;
    txn.put(KV_TABLE, b"__init__", b"")
        .map_err(|err| TestCaseError::fail(format!("init kv put failed: {err}")))?;
    txn.remove(KV_TABLE, b"__init__")
        .map_err(|err| TestCaseError::fail(format!("init kv remove failed: {err}")))?;
    txn.multi_put(MM_TABLE, b"__init__", b"")
        .map_err(|err| TestCaseError::fail(format!("init mm put failed: {err}")))?;
    txn.multi_remove(MM_TABLE, b"__init__", b"")
        .map_err(|err| TestCaseError::fail(format!("init mm remove failed: {err}")))?;
    EventWriteTransaction::commit(txn)
        .map_err(|err| TestCaseError::fail(format!("init commit failed: {err}")))?;
    Ok(())
}

#[derive(Default)]
struct MemoryTable {
    kv: BTreeMap<Vec<u8>, Vec<u8>>,
    mm: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>,
}

impl RowRead for MemoryTable {
    fn get(&mut self, _table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.kv.get(key).cloned())
    }

    fn multi_values(
        &mut self,
        _table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .mm
            .get(key)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default())
    }

    fn scan_page(
        &mut self,
        _table: &'static str,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let start = after_key.map_or(Bound::Unbounded, |k| Bound::Excluded(k.to_vec()));
        Ok(self
            .kv
            .range((start, Bound::Unbounded))
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
}

impl RowWrite for MemoryTable {
    fn put(&mut self, _table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.kv.insert(key.to_vec(), value.to_vec());
        Ok(())
    }

    fn multi_put(
        &mut self,
        _table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.mm
            .entry(key.to_vec())
            .or_default()
            .insert(value.to_vec());
        Ok(())
    }

    fn remove(&mut self, _table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        self.kv.remove(key);
        Ok(())
    }

    fn multi_remove(
        &mut self,
        _table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        if let Some(set) = self.mm.get_mut(key) {
            set.remove(value);
            if set.is_empty() {
                self.mm.remove(key);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct HookRecorder {
    commits: usize,
    aborts: usize,
    committed_kv: BTreeMap<Vec<u8>, Vec<u8>>,
}

struct MockWriteTx<'a> {
    staged: MemoryTable,
    recorder: &'a mut HookRecorder,
}

impl RowRead for &mut MockWriteTx<'_> {
    fn get(&mut self, table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.staged.get(table, key)
    }

    fn multi_values(
        &mut self,
        table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        self.staged.multi_values(table, key)
    }

    fn scan_page(
        &mut self,
        table: &'static str,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        self.staged.scan_page(table, after_key, limit)
    }
}

impl RowWrite for &mut MockWriteTx<'_> {
    fn put(&mut self, table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.staged.put(table, key, value)
    }

    fn multi_put(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.staged.multi_put(table, key, value)
    }

    fn remove(&mut self, table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        self.staged.remove(table, key)
    }

    fn multi_remove(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.staged.multi_remove(table, key, value)
    }
}

impl EventWriteTransaction for MockWriteTx<'_> {
    fn commit(self) -> Result<(), StoreError> {
        self.recorder.commits += 1;
        self.recorder.committed_kv = self.staged.kv;
        Ok(())
    }

    fn abort(self) -> Result<(), StoreError> {
        self.recorder.aborts += 1;
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn redb_put_get_remove_roundtrip_and_isolation(
        inserts in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 0..=16), prop::collection::vec(any::<u8>(), 0..=24)),
            0..=20
        ),
        removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=10),
    ) {
        let (_dir, db) = open_temp_db()?;
        ensure_tables(&db)?;

        let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut wtx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        for (k, v) in &inserts {
            wtx.put(KV_TABLE, k, v)
                .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
            model.insert(k.clone(), v.clone());
        }
        for k in &removes {
            wtx.remove(KV_TABLE, k)
                .map_err(|err| TestCaseError::fail(format!("remove failed: {err}")))?;
            model.remove(k);
        }
        for (k, expected) in &model {
            let got = wtx
                .get(KV_TABLE, k)
                .map_err(|err| TestCaseError::fail(format!("wtx.get failed: {err}")))?;
            prop_assert_eq!(got.as_ref(), Some(expected));
        }
        EventWriteTransaction::commit(wtx)
            .map_err(|err| TestCaseError::fail(format!("commit failed: {err}")))?;

        let mut rtx = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        for (k, expected) in &model {
            let got = rtx
                .get(KV_TABLE, k)
                .map_err(|err| TestCaseError::fail(format!("rtx.get failed: {err}")))?;
            prop_assert_eq!(got.as_ref(), Some(expected));
        }
        for k in &removes {
            if !model.contains_key(k) {
                let got = rtx
                    .get(KV_TABLE, k)
                    .map_err(|err| TestCaseError::fail(format!("rtx.get removed failed: {err}")))?;
                prop_assert_eq!(got, None);
            }
        }
    }

    #[test]
    fn redb_multimap_put_values_remove_byte_order_and_idempotence(
        key in prop::collection::vec(any::<u8>(), 0..=12),
        puts in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=20),
        removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=10),
    ) {
        let (_dir, db) = open_temp_db()?;
        ensure_tables(&db)?;

        let mut expected: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut wtx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        for val in &puts {
            // Duplicate multi_put must be idempotent.
            wtx.multi_put(MM_TABLE, &key, val)
                .map_err(|err| TestCaseError::fail(format!("multi_put 1 failed: {err}")))?;
            wtx.multi_put(MM_TABLE, &key, val)
                .map_err(|err| TestCaseError::fail(format!("multi_put 2 failed: {err}")))?;
            expected.insert(val.clone());
        }
        for val in &removes {
            wtx.multi_remove(MM_TABLE, &key, val)
                .map_err(|err| TestCaseError::fail(format!("multi_remove failed: {err}")))?;
            expected.remove(val);
        }
        let in_tx = wtx
            .multi_values(MM_TABLE, &key)
            .map_err(|err| TestCaseError::fail(format!("wtx.multi_values failed: {err}")))?;
        let expected_vec: Vec<Vec<u8>> = expected.into_iter().collect();
        prop_assert_eq!(&in_tx, &expected_vec);
        EventWriteTransaction::commit(wtx)
            .map_err(|err| TestCaseError::fail(format!("commit failed: {err}")))?;

        let mut rtx = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        let persisted = rtx
            .multi_values(MM_TABLE, &key)
            .map_err(|err| TestCaseError::fail(format!("rtx.multi_values failed: {err}")))?;
        prop_assert_eq!(persisted, expected_vec);
    }

    #[test]
    fn redb_scan_page_and_scan_all_reconstruct_sorted_table(
        entries in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 0..=12), prop::collection::vec(any::<u8>(), 0..=16)),
            0..=24
        ),
        page_size in 1usize..=8usize,
    ) {
        let (_dir, db) = open_temp_db()?;
        ensure_tables(&db)?;

        let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut wtx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        for (k, v) in &entries {
            wtx.put(KV_TABLE, k, v)
                .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
            model.insert(k.clone(), v.clone());
        }
        let wtx_zero_page = wtx
            .scan_page(KV_TABLE, None, 0)
            .map_err(|err| TestCaseError::fail(format!("wtx scan_page(0) failed: {err}")))?;
        prop_assert!(wtx_zero_page.is_empty());
        let wtx_all = wtx
            .scan_all(KV_TABLE)
            .map_err(|err| TestCaseError::fail(format!("wtx.scan_all failed: {err}")))?;
        let expected: Vec<(Vec<u8>, Vec<u8>)> = model.into_iter().collect();
        prop_assert_eq!(&wtx_all, &expected);
        EventWriteTransaction::commit(wtx)
            .map_err(|err| TestCaseError::fail(format!("commit failed: {err}")))?;

        let mut rtx = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        let rtx_zero_page = rtx
            .scan_page(KV_TABLE, None, 0)
            .map_err(|err| TestCaseError::fail(format!("rtx scan_page(0) failed: {err}")))?;
        prop_assert!(rtx_zero_page.is_empty());
        let mut paged = Vec::new();
        let mut after: Option<Vec<u8>> = None;
        loop {
            let page = rtx
                .scan_page(KV_TABLE, after.as_deref(), page_size)
                .map_err(|err| TestCaseError::fail(format!("rtx scan_page failed: {err}")))?;
            prop_assert!(page.len() <= page_size);
            if let Some((last_k, _)) = page.last() {
                after = Some(last_k.clone());
            }
            let len = page.len();
            paged.extend(page);
            if len < page_size {
                break;
            }
        }
        prop_assert_eq!(&paged, &expected);
        let rtx_all = rtx
            .scan_all(KV_TABLE)
            .map_err(|err| TestCaseError::fail(format!("rtx.scan_all failed: {err}")))?;
        prop_assert_eq!(rtx_all, expected);
    }

    #[test]
    fn redb_shared_ref_write_transaction_adapter_equivalence(
        entries in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 1..=10), prop::collection::vec(any::<u8>(), 0..=12)),
            1..=12
        ),
        mm_vals in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=10), 1..=8),
    ) {
        let (_dir, db) = open_temp_db()?;
        ensure_tables(&db)?;

        let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut mm_model: BTreeSet<Vec<u8>> = BTreeSet::new();
        let wtx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        {
            let mut tx_ref: &redb::WriteTransaction = &wtx;
            for (k, v) in &entries {
                tx_ref
                    .put(KV_TABLE, k, v)
                    .map_err(|err| TestCaseError::fail(format!("ref put failed: {err}")))?;
                model.insert(k.clone(), v.clone());
            }
            for v in &mm_vals {
                tx_ref
                    .multi_put(MM_TABLE, b"shared", v)
                    .map_err(|err| TestCaseError::fail(format!("ref multi_put failed: {err}")))?;
                mm_model.insert(v.clone());
            }
            let ref_zero_page = tx_ref
                .scan_page(KV_TABLE, None, 0)
                .map_err(|err| TestCaseError::fail(format!("ref scan_page(0) failed: {err}")))?;
            prop_assert!(ref_zero_page.is_empty());
            let ref_all = tx_ref
                .scan_all(KV_TABLE)
                .map_err(|err| TestCaseError::fail(format!("ref scan_all failed: {err}")))?;
            let expected_kv: Vec<(Vec<u8>, Vec<u8>)> = model.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            prop_assert_eq!(ref_all, expected_kv);
        }
        EventWriteTransaction::commit(wtx)
            .map_err(|err| TestCaseError::fail(format!("commit failed: {err}")))?;

        let mut rtx = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        let persisted_kv = rtx
            .scan_all(KV_TABLE)
            .map_err(|err| TestCaseError::fail(format!("rtx scan_all failed: {err}")))?;
        let expected_kv: Vec<(Vec<u8>, Vec<u8>)> = model.into_iter().collect();
        prop_assert_eq!(persisted_kv, expected_kv);
        let persisted_mm = rtx
            .multi_values(MM_TABLE, b"shared")
            .map_err(|err| TestCaseError::fail(format!("rtx multi_values failed: {err}")))?;
        let expected_mm: Vec<Vec<u8>> = mm_model.into_iter().collect();
        prop_assert_eq!(persisted_mm, expected_mm);
    }

    #[test]
    fn redb_with_write_transaction_commit_abort_and_error_rollback(
        key in prop::collection::vec(any::<u8>(), 1..=12),
        initial_val in prop::collection::vec(any::<u8>(), 0..=16),
        next_val in prop::collection::vec(any::<u8>(), 0..=16),
        outcome_mode in 0u8..3u8,
        tag in any::<u32>(),
    ) {
        let (_dir, db) = open_temp_db()?;
        ensure_tables(&db)?;

        // Seed initial state.
        let seed_tx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("seed begin_write failed: {err}")))?;
        with_write_transaction(seed_tx, |rows| {
            rows.put(KV_TABLE, &key, &initial_val)?;
            Ok(((), true))
        })
        .map_err(|err| TestCaseError::fail(format!("seed with_write_transaction failed: {err}")))?;

        let txn = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        let res = with_write_transaction(txn, |rows| {
            rows.put(KV_TABLE, &key, &next_val)?;
            match outcome_mode {
                0 => Ok((tag, true)),
                1 => Ok((tag, false)),
                _ => Err(StoreError::Io(io::Error::other("injected rollback error"))),
            }
        });

        let mut rtx = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        let observed = rtx
            .get(KV_TABLE, &key)
            .map_err(|err| TestCaseError::fail(format!("rtx.get failed: {err}")))?;

        match outcome_mode {
            0 => {
                let (ret_tag, changed) = res
                    .map_err(|err| TestCaseError::fail(format!("expected Ok commit: {err}")))?;
                prop_assert_eq!(ret_tag, tag);
                prop_assert!(changed);
                prop_assert_eq!(observed, Some(next_val));
            }
            1 => {
                let (ret_tag, changed) = res
                    .map_err(|err| TestCaseError::fail(format!("expected Ok abort: {err}")))?;
                prop_assert_eq!(ret_tag, tag);
                prop_assert!(!changed);
                prop_assert_eq!(observed, Some(initial_val));
            }
            _ => {
                prop_assert!(matches!(res, Err(StoreError::Io(_))));
                prop_assert_eq!(observed, Some(initial_val));
            }
        }
    }

    #[test]
    fn scan_all_page_boundary_stitching_across_256_row_pages(
        row_count in prop_oneof![
            Just(0usize),
            Just(1usize),
            Just(255usize),
            Just(256usize),
            Just(257usize),
            Just(512usize),
            Just(513usize),
            0usize..=600usize,
        ],
    ) {
        let mut table = MemoryTable::default();
        let mut expected = Vec::with_capacity(row_count);
        for i in 0..row_count {
            let idx = u32::try_from(i)
                .map_err(|_| TestCaseError::fail("row index overflowed u32"))?;
            let k = idx.to_be_bytes().to_vec();
            let v = vec![u8::try_from(i % 251).unwrap_or(0)];
            table
                .put(KV_TABLE, &k, &v)
                .map_err(|err| TestCaseError::fail(format!("memory put failed: {err}")))?;
            expected.push((k, v));
        }

        let scanned = table
            .scan_all(KV_TABLE)
            .map_err(|err| TestCaseError::fail(format!("memory scan_all failed: {err}")))?;
        prop_assert_eq!(scanned, expected);
    }

    #[test]
    fn with_write_transaction_lifecycle_hooks_and_mut_ref_delegation(
        key in prop::collection::vec(any::<u8>(), 1..=10),
        val in prop::collection::vec(any::<u8>(), 0..=12),
        mode in 0u8..3u8,
    ) {
        let mut recorder = HookRecorder::default();
        let txn = MockWriteTx {
            staged: MemoryTable::default(),
            recorder: &mut recorder,
        };

        let res = with_write_transaction(txn, |rows| {
            rows.put(KV_TABLE, &key, &val)?;
            let roundtrip = rows.get(KV_TABLE, &key)?;
            if roundtrip.as_ref() != Some(&val) {
                return Err(StoreError::Io(io::Error::other("roundtrip mismatch")));
            }
            match mode {
                0 => Ok((42u8, true)),
                1 => Ok((42u8, false)),
                _ => Err(StoreError::Io(io::Error::other("synthetic failure"))),
            }
        });

        match mode {
            0 => {
                prop_assert!(matches!(res, Ok((42u8, true))));
                prop_assert_eq!(recorder.commits, 1);
                prop_assert_eq!(recorder.aborts, 0);
                prop_assert_eq!(recorder.committed_kv.get(&key), Some(&val));
            }
            1 => {
                prop_assert!(matches!(res, Ok((42u8, false))));
                prop_assert_eq!(recorder.commits, 0);
                prop_assert_eq!(recorder.aborts, 1);
                prop_assert!(recorder.committed_kv.is_empty());
            }
            _ => {
                prop_assert!(matches!(res, Err(StoreError::Io(_))));
                prop_assert_eq!(recorder.commits, 0);
                prop_assert!(recorder.committed_kv.is_empty());
            }
        }
    }
}
