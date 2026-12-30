//! Pass 4 property-based audit suite for `id_store::event_rows` (run `123015`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T12:30:15Z
//! - Local timestamp: 2026-12-30T06:30:15-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T12:30:15Z|2026-12-30T06:30:15-06:00`
//!
//! Invariants covered:
//! 1. `RowRead::scan_all` pagination across the internal 256-row `PAGE_SIZE` boundary matches
//!    the exact sorted key order of a reference `BTreeMap` model (including exact multiples 256
//!    and 512).
//! 2. `RowRead::scan_page` zero-limit, strict `after_key` cursor advancement, and `&mut R`
//!    blanket delegation preserve single-table and multimap ordering invariants.
//! 3. `with_write_transaction` invokes `commit` strictly when `changed == true`, `abort` strictly
//!    when `changed == false`, and neither (relying on drop rollback) when the closure returns
//!    `Err`, while propagating commit/abort errors verbatim.
//! 4. Real `redb::backends::InMemoryBackend` `RowWrite` / `RowRead` parity with a reference model.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::rc::Rc;

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::{StoreError, corrupt};
use proptest::prelude::*;
use redb::{Database, MultimapTableDefinition, ReadableDatabase, TableDefinition};

const KV_TABLE: &str = "audit_123015_kv";
const MM_TABLE: &str = "audit_123015_mm";

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

#[derive(Debug, Default)]
struct TxMetrics {
    commits: usize,
    aborts: usize,
    dropped_unterminated: usize,
    scan_page_calls: usize,
}

#[derive(Debug)]
struct ModelTx {
    kv: BTreeMap<Vec<u8>, Vec<u8>>,
    multi: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>,
    fail_commit: bool,
    fail_abort: bool,
    finished: bool,
    metrics: Rc<RefCell<TxMetrics>>,
}

impl ModelTx {
    fn new(metrics: Rc<RefCell<TxMetrics>>, fail_commit: bool, fail_abort: bool) -> Self {
        Self {
            kv: BTreeMap::new(),
            multi: BTreeMap::new(),
            fail_commit,
            fail_abort,
            finished: false,
            metrics,
        }
    }
}

impl Drop for ModelTx {
    fn drop(&mut self) {
        if !self.finished {
            self.metrics.borrow_mut().dropped_unterminated += 1;
        }
    }
}

impl RowRead for ModelTx {
    fn get(&mut self, _table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.kv.get(key).cloned())
    }

    fn multi_values(
        &mut self,
        _table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .multi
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
        self.metrics.borrow_mut().scan_page_calls += 1;
        if limit == 0 {
            return Ok(Vec::new());
        }
        let start = match after_key {
            Some(k) => Bound::Excluded(k.to_vec()),
            None => Bound::Unbounded,
        };
        Ok(self
            .kv
            .range((start, Bound::Unbounded))
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
}

impl RowWrite for ModelTx {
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
        self.multi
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
        if let Some(set) = self.multi.get_mut(key) {
            set.remove(value);
            if set.is_empty() {
                self.multi.remove(key);
            }
        }
        Ok(())
    }
}

impl EventWriteTransaction for ModelTx {
    fn commit(mut self) -> Result<(), StoreError> {
        self.finished = true;
        self.metrics.borrow_mut().commits += 1;
        if self.fail_commit {
            return Err(corrupt("injected commit failure"));
        }
        Ok(())
    }

    fn abort(mut self) -> Result<(), StoreError> {
        self.finished = true;
        self.metrics.borrow_mut().aborts += 1;
        if self.fail_abort {
            return Err(corrupt("injected abort failure"));
        }
        Ok(())
    }
}

fn open_in_memory_redb() -> Result<Database, TestCaseError> {
    let db = Database::builder()
        .create_with_backend(redb::backends::InMemoryBackend::new())
        .map_err(err_case)?;
    let txn = db.begin_write().map_err(err_case)?;
    drop(
        txn.open_table(TableDefinition::<&[u8], &[u8]>::new(KV_TABLE))
            .map_err(err_case)?,
    );
    drop(
        txn.open_multimap_table(MultimapTableDefinition::<&[u8], &[u8]>::new(MM_TABLE))
            .map_err(err_case)?,
    );
    txn.commit().map_err(err_case)?;
    Ok(db)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_scan_all_crosses_256_row_page_boundary_losslessly(
        row_count in prop_oneof![
            Just(0usize),
            Just(1usize),
            Just(255usize),
            Just(256usize),
            Just(257usize),
            Just(512usize),
            258usize..=540usize,
        ],
        salt in any::<u8>(),
    ) {
        let metrics = Rc::new(RefCell::new(TxMetrics::default()));
        let mut tx = ModelTx::new(Rc::clone(&metrics), false, false);
        let mut expected = BTreeMap::new();

        for idx in 0..row_count {
            let key = (idx as u32).to_be_bytes().to_vec();
            let val = vec![salt, (idx & 0xff) as u8];
            tx.put(KV_TABLE, &key, &val).map_err(err_case)?;
            expected.insert(key, val);
        }

        // Zero-limit scan_page must always return empty without advancing.
        let empty_page = tx.scan_page(KV_TABLE, None, 0).map_err(err_case)?;
        prop_assert!(empty_page.is_empty());

        let mut tx_ref: &mut ModelTx = &mut tx;
        let scanned = RowRead::scan_all(&mut tx_ref, KV_TABLE).map_err(err_case)?;
        let expected_vec: Vec<(Vec<u8>, Vec<u8>)> = expected.into_iter().collect();
        prop_assert_eq!(scanned, expected_vec);

        // Exact multiples of 256 trigger a trailing empty page fetch.
        let expected_pages = (row_count / 256) + 1;
        // +1 accounts for the explicit zero-limit scan_page call above.
        prop_assert_eq!(metrics.borrow().scan_page_calls, expected_pages + 1);

        tx.abort().map_err(err_case)?;
    }

    #[test]
    fn prop_with_write_transaction_lifecycle_semantics(
        changed in any::<bool>(),
        op_fails in any::<bool>(),
        fail_commit in any::<bool>(),
        fail_abort in any::<bool>(),
        key in prop::collection::vec(any::<u8>(), 1..=8),
        val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let metrics = Rc::new(RefCell::new(TxMetrics::default()));
        let tx = ModelTx::new(Rc::clone(&metrics), fail_commit, fail_abort);

        let res = with_write_transaction(tx, |rows| {
            rows.put(KV_TABLE, &key, &val)?;
            if op_fails {
                return Err(corrupt("injected op failure"));
            }
            Ok((val.len(), changed))
        });

        let m = metrics.borrow();
        if op_fails {
            prop_assert!(res.is_err());
            prop_assert_eq!(m.commits, 0);
            prop_assert_eq!(m.aborts, 0);
            prop_assert_eq!(m.dropped_unterminated, 1);
        } else if changed {
            prop_assert_eq!(m.commits, 1);
            prop_assert_eq!(m.aborts, 0);
            prop_assert_eq!(m.dropped_unterminated, 0);
            prop_assert_eq!(res.is_err(), fail_commit);
        } else {
            prop_assert_eq!(m.commits, 0);
            prop_assert_eq!(m.aborts, 1);
            prop_assert_eq!(m.dropped_unterminated, 0);
            prop_assert_eq!(res.is_err(), fail_abort);
        }
    }

    #[test]
    fn prop_redb_row_write_and_multimap_match_reference_model(
        kv_ops in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(any::<u8>(), 1..=6), prop::collection::vec(any::<u8>(), 0..=12)),
            0..=40,
        ),
        mm_ops in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(any::<u8>(), 1..=4), prop::collection::vec(any::<u8>(), 0..=8)),
            0..=40,
        ),
        commit_flag in any::<bool>(),
    ) {
        let db = open_in_memory_redb()?;
        let mut kv_model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut mm_model: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new();

        let write_txn = db.begin_write().map_err(err_case)?;
        let ((), committed) = with_write_transaction(write_txn, |rows| {
            for (is_put, k, v) in &kv_ops {
                if *is_put {
                    rows.put(KV_TABLE, k, v)?;
                    kv_model.insert(k.clone(), v.clone());
                } else {
                    rows.remove(KV_TABLE, k)?;
                    kv_model.remove(k);
                }
            }
            for (is_put, k, v) in &mm_ops {
                if *is_put {
                    rows.multi_put(MM_TABLE, k, v)?;
                    mm_model.entry(k.clone()).or_default().insert(v.clone());
                } else {
                    rows.multi_remove(MM_TABLE, k, v)?;
                    if let Some(set) = mm_model.get_mut(k) {
                        set.remove(v);
                        if set.is_empty() {
                            mm_model.remove(k);
                        }
                    }
                }
            }
            Ok(((), commit_flag))
        })
        .map_err(err_case)?;

        prop_assert_eq!(committed, commit_flag);

        let mut read_txn = db.begin_read().map_err(err_case)?;
        let actual_kv = read_txn.scan_all(KV_TABLE).map_err(err_case)?;
        if commit_flag {
            let expected_kv: Vec<(Vec<u8>, Vec<u8>)> = kv_model.into_iter().collect();
            prop_assert_eq!(actual_kv, expected_kv);
            for (k, vals) in mm_model {
                let actual_mm = read_txn.multi_values(MM_TABLE, &k).map_err(err_case)?;
                let expected_mm: Vec<Vec<u8>> = vals.into_iter().collect();
                prop_assert_eq!(actual_mm, expected_mm);
            }
        } else {
            prop_assert!(actual_kv.is_empty());
        }
    }
}
