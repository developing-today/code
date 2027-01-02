//! Pass-5 property-based audit tests for `id_store::event_rows`
//! (Refs #4405).
//!
//! Covers:
//! - Real `redb` `InMemoryBackend` `RowWrite` / `RowRead` KV and multimap
//!   parity against a `BTreeMap` / `BTreeSet` reference model.
//! - `RowRead::scan_all` pagination across the 256-row internal page boundary
//!   (255, 256, 257, 300 rows) preserving strict sorted order with zero gaps.
//! - `with_write_transaction` dispatch: `changed == true` commits,
//!   `changed == false` aborts, and `Err` invokes neither (drop rollback).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::rc::Rc;

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::{StoreError, corrupt};
use proptest::prelude::*;
use redb::{Database, MultimapTableDefinition, ReadableDatabase, TableDefinition};

const KV_TABLE: &str = "audit_185929_kv";
const MM_TABLE: &str = "audit_185929_mm";

#[derive(Debug, Default)]
struct TxCounts {
    commits: usize,
    aborts: usize,
    unterminated_drops: usize,
}

#[derive(Debug)]
struct StubTx {
    kv: BTreeMap<Vec<u8>, Vec<u8>>,
    finished: bool,
    counts: Rc<RefCell<TxCounts>>,
}

impl StubTx {
    fn new(counts: Rc<RefCell<TxCounts>>) -> Self {
        Self {
            kv: BTreeMap::new(),
            finished: false,
            counts,
        }
    }
}

impl Drop for StubTx {
    fn drop(&mut self) {
        if !self.finished {
            self.counts.borrow_mut().unterminated_drops += 1;
        }
    }
}

impl RowRead for StubTx {
    fn get(&mut self, _table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.kv.get(key).cloned())
    }

    fn multi_values(
        &mut self,
        _table: &'static str,
        _key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(Vec::new())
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
        let range = match after_key {
            Some(k) => self
                .kv
                .range::<[u8], _>((Bound::Excluded(k), Bound::Unbounded)),
            None => self
                .kv
                .range::<[u8], _>((Bound::Unbounded, Bound::Unbounded)),
        };
        Ok(range
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
}

impl RowWrite for StubTx {
    fn put(&mut self, _table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.kv.insert(key.to_vec(), value.to_vec());
        Ok(())
    }

    fn multi_put(
        &mut self,
        _table: &'static str,
        _key: &[u8],
        _value: &[u8],
    ) -> Result<(), StoreError> {
        Ok(())
    }

    fn remove(&mut self, _table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        self.kv.remove(key);
        Ok(())
    }

    fn multi_remove(
        &mut self,
        _table: &'static str,
        _key: &[u8],
        _value: &[u8],
    ) -> Result<(), StoreError> {
        Ok(())
    }
}

impl EventWriteTransaction for StubTx {
    fn commit(mut self) -> Result<(), StoreError> {
        self.finished = true;
        self.counts.borrow_mut().commits += 1;
        Ok(())
    }

    fn abort(mut self) -> Result<(), StoreError> {
        self.finished = true;
        self.counts.borrow_mut().aborts += 1;
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Real `redb` `InMemoryBackend` `RowWrite` / `RowRead` operations match a
    /// `BTreeMap`/`BTreeSet` model across puts, removes, multimap inserts, and
    /// multimap removals.
    #[test]
    fn prop_redb_in_memory_kv_and_multimap_parity_with_reference_model(
        kv_ops in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(any::<u8>(), 1..=8), prop::collection::vec(any::<u8>(), 0..=16)),
            1..=24
        ),
        mm_ops in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(any::<u8>(), 1..=6), prop::collection::vec(any::<u8>(), 1..=6)),
            1..=24
        ),
    ) {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .map_err(|err| TestCaseError::fail(format!("create_with_backend failed: {err}")))?;

        let init_tx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("init begin_write failed: {err}")))?;
        init_tx
            .open_table(TableDefinition::<&[u8], &[u8]>::new(KV_TABLE))
            .map_err(|err| TestCaseError::fail(format!("open_table failed: {err}")))?;
        init_tx
            .open_multimap_table(MultimapTableDefinition::<&[u8], &[u8]>::new(MM_TABLE))
            .map_err(|err| TestCaseError::fail(format!("open_multimap_table failed: {err}")))?;
        init_tx
            .commit()
            .map_err(|err| TestCaseError::fail(format!("init commit failed: {err}")))?;

        let mut kv_model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut mm_model: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new();

        let mut wtx = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        for (is_put, k, v) in &kv_ops {
            if *is_put {
                wtx.put(KV_TABLE, k, v)
                    .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
                kv_model.insert(k.clone(), v.clone());
            } else {
                wtx.remove(KV_TABLE, k)
                    .map_err(|err| TestCaseError::fail(format!("remove failed: {err}")))?;
                kv_model.remove(k);
            }
        }
        for (is_put, k, v) in &mm_ops {
            if *is_put {
                wtx.multi_put(MM_TABLE, k, v)
                    .map_err(|err| TestCaseError::fail(format!("multi_put failed: {err}")))?;
                mm_model.entry(k.clone()).or_default().insert(v.clone());
            } else {
                wtx.multi_remove(MM_TABLE, k, v)
                    .map_err(|err| TestCaseError::fail(format!("multi_remove failed: {err}")))?;
                if let Some(set) = mm_model.get_mut(k) {
                    set.remove(v);
                }
            }
        }
        wtx.commit()
            .map_err(|err| TestCaseError::fail(format!("wtx commit failed: {err}")))?;

        let mut rtx = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        let scanned = rtx
            .scan_all(KV_TABLE)
            .map_err(|err| TestCaseError::fail(format!("scan_all failed: {err}")))?;
        let expected_kv: Vec<(Vec<u8>, Vec<u8>)> =
            kv_model.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        prop_assert_eq!(scanned, expected_kv);

        for (k, exp_set) in &mm_model {
            let got = rtx
                .multi_values(MM_TABLE, k)
                .map_err(|err| TestCaseError::fail(format!("multi_values failed: {err}")))?;
            let exp_vec: Vec<Vec<u8>> = exp_set.iter().cloned().collect();
            prop_assert_eq!(got, exp_vec);
        }
    }

    /// `with_write_transaction` commits strictly when `changed == true`,
    /// aborts strictly when `changed == false`, and drops without commit/abort
    /// when the closure returns `Err`.
    #[test]
    fn prop_with_write_transaction_commit_abort_and_error_dispatch(
        mode in 0u8..=2u8,
        payload in any::<u32>(),
    ) {
        let counts = Rc::new(RefCell::new(TxCounts::default()));
        let tx = StubTx::new(Rc::clone(&counts));

        let res: Result<(u32, bool), StoreError> = with_write_transaction(tx, |_t| match mode {
            0 => Ok((payload, true)),
            1 => Ok((payload, false)),
            _ => Err(corrupt("injected-failure")),
        });

        let c = counts.borrow();
        match mode {
            0 => {
                prop_assert_eq!(res.ok(), Some((payload, true)));
                prop_assert_eq!(c.commits, 1);
                prop_assert_eq!(c.aborts, 0);
                prop_assert_eq!(c.unterminated_drops, 0);
            }
            1 => {
                prop_assert_eq!(res.ok(), Some((payload, false)));
                prop_assert_eq!(c.commits, 0);
                prop_assert_eq!(c.aborts, 1);
                prop_assert_eq!(c.unterminated_drops, 0);
            }
            _ => {
                prop_assert!(res.is_err());
                prop_assert_eq!(c.commits, 0);
                prop_assert_eq!(c.aborts, 0);
                prop_assert_eq!(c.unterminated_drops, 1);
            }
        }
    }

    /// `RowRead::scan_all` crosses the internal 256-row `PAGE_SIZE` boundary
    /// with exact sorted key-value parity.
    #[test]
    fn prop_scan_all_crosses_256_row_page_boundary(
        row_count in prop_oneof![Just(255usize), Just(256usize), Just(257usize), Just(300usize)],
    ) {
        let counts = Rc::new(RefCell::new(TxCounts::default()));
        let mut tx = StubTx::new(counts);
        for i in 0..row_count {
            let idx = u32::try_from(i)
                .map_err(|_| TestCaseError::fail("row index overflow"))?;
            tx.kv.insert(idx.to_be_bytes().to_vec(), idx.to_le_bytes().to_vec());
        }
        let all = tx
            .scan_all(KV_TABLE)
            .map_err(|err| TestCaseError::fail(format!("scan_all failed: {err}")))?;
        prop_assert_eq!(all.len(), row_count);
        for (i, (k, v)) in all.iter().enumerate() {
            let idx = u32::try_from(i)
                .map_err(|_| TestCaseError::fail("row index overflow"))?;
            prop_assert_eq!(k.as_slice(), &idx.to_be_bytes());
            prop_assert_eq!(v.as_slice(), &idx.to_le_bytes());
        }
    }
}
