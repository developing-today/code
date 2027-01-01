//! Property-based tests for `id_store::event_rows` (`RowRead`, `RowWrite`,
//! `EventWriteTransaction`, `with_write_transaction`, and `redb` adapters).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::StoreError;
use proptest::prelude::*;
use redb::{Database, MultimapTableDefinition, ReadableDatabase, TableDefinition};
use tempfile::NamedTempFile;

const TEST_SINGLE_TABLE: &str = "audit_025636_single";
const TEST_MULTI_TABLE: &str = "audit_025636_multi";

#[derive(Debug, Default)]
struct MemRowStore {
    single: BTreeMap<Vec<u8>, Vec<u8>>,
    multi: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>,
}

impl RowRead for MemRowStore {
    fn get(&mut self, _table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.single.get(key).cloned())
    }

    fn multi_values(
        &mut self,
        _table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .multi
            .get(key)
            .map(|vals| vals.iter().cloned().collect())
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
        let rows = self
            .single
            .iter()
            .filter(|(k, _)| match after_key {
                Some(after) => k.as_slice() > after,
                None => true,
            })
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Ok(rows)
    }
}

impl RowWrite for MemRowStore {
    fn put(&mut self, _table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.single.insert(key.to_vec(), value.to_vec());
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
        self.single.remove(key);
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
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
struct LifecycleLog {
    commits: usize,
    aborts: usize,
    writes: usize,
}

#[derive(Debug)]
struct MockTxn {
    log: Arc<Mutex<LifecycleLog>>,
    fail_commit: bool,
    fail_abort: bool,
}

impl RowRead for &mut MockTxn {
    fn get(&mut self, _table: &'static str, _key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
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
        _after_key: Option<&[u8]>,
        _limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        Ok(Vec::new())
    }
}

impl RowWrite for &mut MockTxn {
    fn put(&mut self, _table: &'static str, _key: &[u8], _value: &[u8]) -> Result<(), StoreError> {
        if let Ok(mut guard) = self.log.lock() {
            guard.writes += 1;
        }
        Ok(())
    }

    fn multi_put(
        &mut self,
        _table: &'static str,
        _key: &[u8],
        _value: &[u8],
    ) -> Result<(), StoreError> {
        if let Ok(mut guard) = self.log.lock() {
            guard.writes += 1;
        }
        Ok(())
    }

    fn remove(&mut self, _table: &'static str, _key: &[u8]) -> Result<(), StoreError> {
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

impl EventWriteTransaction for MockTxn {
    fn commit(self) -> Result<(), StoreError> {
        if let Ok(mut guard) = self.log.lock() {
            guard.commits += 1;
        }
        if self.fail_commit {
            return Err(StoreError::Storage(redb::StorageError::Corrupted(
                "injected commit failure".to_owned(),
            )));
        }
        Ok(())
    }

    fn abort(self) -> Result<(), StoreError> {
        if let Ok(mut guard) = self.log.lock() {
            guard.aborts += 1;
        }
        if self.fail_abort {
            return Err(StoreError::Storage(redb::StorageError::Corrupted(
                "injected abort failure".to_owned(),
            )));
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `RowRead::scan_all` must paginate seamlessly across the internal 256-row
    /// `PAGE_SIZE` boundary without duplicating or dropping keys, and `scan_page`
    /// with `limit == 0` must always return an empty page.
    #[test]
    fn prop_scan_all_matches_sorted_entries_across_page_boundaries(
        row_count in 0_usize..=310,
        seed_byte in any::<u8>(),
    ) {
        let mut store = MemRowStore::default();
        let mut expected = BTreeMap::new();
        for i in 0..row_count {
            let key = format!("k-{i:04}-{}", seed_byte.wrapping_add(i as u8)).into_bytes();
            let val = vec![seed_byte, (i & 0xff) as u8];
            let Ok(()) = store.put(TEST_SINGLE_TABLE, &key, &val) else {
                return Err(TestCaseError::fail("mem put should not fail"));
            };
            expected.insert(key, val);
        }

        let Ok(zero_page) = store.scan_page(TEST_SINGLE_TABLE, None, 0) else {
            return Err(TestCaseError::fail("zero-limit scan_page failed"));
        };
        prop_assert!(zero_page.is_empty());

        let Ok(actual) = store.scan_all(TEST_SINGLE_TABLE) else {
            return Err(TestCaseError::fail("scan_all failed"));
        };
        let expected_vec: Vec<(Vec<u8>, Vec<u8>)> = expected.into_iter().collect();
        prop_assert_eq!(actual, expected_vec);
    }

    /// `with_write_transaction` must commit iff `changed == true`, abort iff
    /// `changed == false`, invoke neither on operation error, and propagate
    /// commit/abort errors faithfully.
    #[test]
    fn prop_with_write_transaction_lifecycle(
        val in any::<u32>(),
        changed in any::<bool>(),
        op_err in any::<bool>(),
        fail_commit in any::<bool>(),
        fail_abort in any::<bool>(),
    ) {
        let log = Arc::new(Mutex::new(LifecycleLog::default()));
        let txn = MockTxn {
            log: Arc::clone(&log),
            fail_commit,
            fail_abort,
        };

        let outcome = with_write_transaction(txn, |rows| {
            rows.put(TEST_SINGLE_TABLE, b"k", b"v")?;
            if op_err {
                return Err(StoreError::Storage(redb::StorageError::Corrupted("op failed".to_owned())));
            }
            Ok((val, changed))
        });

        let Ok(guard) = log.lock() else {
            return Err(TestCaseError::fail("mutex poisoned"));
        };
        prop_assert_eq!(guard.writes, 1);

        if op_err {
            prop_assert!(outcome.is_err());
            prop_assert_eq!(guard.commits, 0);
            prop_assert_eq!(guard.aborts, 0);
        } else if changed {
            prop_assert_eq!(guard.commits, 1);
            prop_assert_eq!(guard.aborts, 0);
            if fail_commit {
                prop_assert!(outcome.is_err());
            } else {
                prop_assert!(matches!(outcome, Ok((v, true)) if v == val));
            }
        } else {
            prop_assert_eq!(guard.commits, 0);
            prop_assert_eq!(guard.aborts, 1);
            if fail_abort {
                prop_assert!(outcome.is_err());
            } else {
                prop_assert!(matches!(outcome, Ok((v, false)) if v == val));
            }
        }
    }

    /// The native `redb` `WriteTransaction` / `ReadTransaction` adapters must
    /// preserve single-value CRUD, lexicographic `scan_page` pagination,
    /// multimap deduplication/sorting, and commit vs. abort isolation.
    #[test]
    fn prop_redb_adapters_roundtrip_and_isolation(
        single_ops in proptest::collection::vec(
            (proptest::collection::vec(any::<u8>(), 1..=8), proptest::collection::vec(any::<u8>(), 0..=8), any::<bool>()),
            1..=20
        ),
        multi_vals in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=6), 1..=12),
        page_size in 1_usize..=7,
        commit_batch in any::<bool>(),
    ) {
        let Ok(tmp) = NamedTempFile::new() else {
            return Err(TestCaseError::fail("failed to create tempfile"));
        };
        let Ok(db) = Database::create(tmp.path()) else {
            return Err(TestCaseError::fail("failed to create redb database"));
        };

        // Initialize tables so ReadTransaction can always open them.
        {
            let Ok(init_txn) = db.begin_write() else {
                return Err(TestCaseError::fail("failed to begin init write"));
            };
            {
                let Ok(_) = init_txn.open_table(TableDefinition::<&[u8], &[u8]>::new(TEST_SINGLE_TABLE)) else {
                    return Err(TestCaseError::fail("failed to init single table"));
                };
                let Ok(_) = init_txn.open_multimap_table(MultimapTableDefinition::<&[u8], &[u8]>::new(TEST_MULTI_TABLE)) else {
                    return Err(TestCaseError::fail("failed to init multi table"));
                };
            }
            let Ok(()) = init_txn.commit() else {
                return Err(TestCaseError::fail("failed to commit init write"));
            };
        }

        let mut expected_single = BTreeMap::new();
        let mut expected_multi = BTreeSet::new();

        let Ok(write_txn) = db.begin_write() else {
            return Err(TestCaseError::fail("failed to begin write txn"));
        };
        let tx_res = with_write_transaction(write_txn, |rows| {
            for (k, v, is_put) in &single_ops {
                if *is_put {
                    rows.put(TEST_SINGLE_TABLE, k, v)?;
                    expected_single.insert(k.clone(), v.clone());
                } else {
                    rows.remove(TEST_SINGLE_TABLE, k)?;
                    expected_single.remove(k);
                }
            }
            for v in &multi_vals {
                rows.multi_put(TEST_MULTI_TABLE, b"mk", v)?;
                expected_multi.insert(v.clone());
            }
            Ok(((), commit_batch))
        });
        prop_assert!(tx_res.is_ok());

        let Ok(mut read_txn) = db.begin_read() else {
            return Err(TestCaseError::fail("failed to begin read txn"));
        };
        let mut paged = Vec::new();
        let mut after: Option<Vec<u8>> = None;
        loop {
            let Ok(page) = read_txn.scan_page(TEST_SINGLE_TABLE, after.as_deref(), page_size) else {
                return Err(TestCaseError::fail("read scan_page failed"));
            };
            let len = page.len();
            if let Some((last_k, _)) = page.last() {
                after = Some(last_k.clone());
            }
            paged.extend(page);
            if len < page_size {
                break;
            }
        }
        let Ok(multi_out) = read_txn.multi_values(TEST_MULTI_TABLE, b"mk") else {
            return Err(TestCaseError::fail("read multi_values failed"));
        };

        if commit_batch {
            let expected_rows: Vec<(Vec<u8>, Vec<u8>)> = expected_single.into_iter().collect();
            let expected_m: Vec<Vec<u8>> = expected_multi.into_iter().collect();
            prop_assert_eq!(paged, expected_rows);
            prop_assert_eq!(multi_out, expected_m);
        } else {
            prop_assert!(paged.is_empty());
            prop_assert!(multi_out.is_empty());
        }
    }
}
