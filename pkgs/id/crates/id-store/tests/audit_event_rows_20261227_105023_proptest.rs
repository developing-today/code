//! Complementary property-based tests for `id_store::event_rows`.
//!
//! Covers multi-page `RowRead::scan_all` traversal across the 256-row page
//! boundary, shared `&WriteTransaction` read/write adapters, blanket `&mut R`
//! forwarding through `?Sized` trait objects, `scan_page` cursor/zero-limit
//! semantics, and `with_write_transaction` commit/abort/error lifecycle counts.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::ops::Bound;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::StoreError;
use proptest::prelude::*;
use redb::{Database, MultimapTableDefinition, ReadableDatabase, TableDefinition};

const KV_TABLE: &str = "audit_20261227_105023_kv";
const MM_TABLE: &str = "audit_20261227_105023_mm";
const MISSING_TABLE: &str = "audit_20261227_105023_missing";

fn fail_case(err: impl Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn open_in_memory_db() -> Result<Database, TestCaseError> {
    let db = Database::builder()
        .create_with_backend(redb::backends::InMemoryBackend::new())
        .map_err(fail_case)?;
    let txn = db.begin_write().map_err(fail_case)?;
    drop(
        txn.open_table(TableDefinition::<&[u8], &[u8]>::new(KV_TABLE))
            .map_err(fail_case)?,
    );
    drop(
        txn.open_multimap_table(MultimapTableDefinition::<&[u8], &[u8]>::new(MM_TABLE))
            .map_err(fail_case)?,
    );
    txn.commit().map_err(fail_case)?;
    Ok(db)
}

fn write_via_dyn(
    mut rows: &mut dyn RowWrite,
    puts: &[(Vec<u8>, Vec<u8>)],
    removes: &[Vec<u8>],
    multi_key: &[u8],
    multi_adds: &[Vec<u8>],
    multi_removes: &[Vec<u8>],
) -> Result<(), StoreError> {
    for (k, v) in puts {
        rows.put(KV_TABLE, k, v)?;
    }
    for k in removes {
        rows.remove(KV_TABLE, k)?;
    }
    for v in multi_adds {
        rows.multi_put(MM_TABLE, multi_key, v)?;
    }
    for v in multi_removes {
        rows.multi_remove(MM_TABLE, multi_key, v)?;
    }
    Ok(())
}

fn read_all_via_dyn(
    mut rows: &mut dyn RowRead,
    multi_key: &[u8],
) -> Result<(Vec<(Vec<u8>, Vec<u8>)>, Vec<Vec<u8>>), StoreError> {
    let kv_rows = rows.scan_all(KV_TABLE)?;
    let mm_vals = rows.multi_values(MM_TABLE, multi_key)?;
    Ok((kv_rows, mm_vals))
}

#[derive(Debug)]
struct LifecycleCounters {
    commits: Arc<AtomicUsize>,
    aborts: Arc<AtomicUsize>,
    drops: Arc<AtomicUsize>,
}

impl LifecycleCounters {
    fn new() -> Self {
        Self {
            commits: Arc::new(AtomicUsize::new(0)),
            aborts: Arc::new(AtomicUsize::new(0)),
            drops: Arc::new(AtomicUsize::new(0)),
        }
    }
}

#[derive(Debug)]
struct MockTxn {
    commits: Arc<AtomicUsize>,
    aborts: Arc<AtomicUsize>,
    drops: Arc<AtomicUsize>,
    fail_commit: bool,
    fail_abort: bool,
    kv: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl MockTxn {
    fn new(counters: &LifecycleCounters, fail_commit: bool, fail_abort: bool) -> Self {
        Self {
            commits: Arc::clone(&counters.commits),
            aborts: Arc::clone(&counters.aborts),
            drops: Arc::clone(&counters.drops),
            fail_commit,
            fail_abort,
            kv: BTreeMap::new(),
        }
    }
}

impl Drop for MockTxn {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

impl RowRead for MockTxn {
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
        let rows = match after_key {
            Some(key) => self
                .kv
                .range::<[u8], _>((Bound::Excluded(key), Bound::Unbounded))
                .take(limit)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            None => self
                .kv
                .iter()
                .take(limit)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        };
        Ok(rows)
    }
}

impl RowWrite for MockTxn {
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

impl EventWriteTransaction for MockTxn {
    fn commit(self) -> Result<(), StoreError> {
        self.commits.fetch_add(1, Ordering::SeqCst);
        if self.fail_commit {
            Err(StoreError::NotMember)
        } else {
            Ok(())
        }
    }

    fn abort(self) -> Result<(), StoreError> {
        self.aborts.fetch_add(1, Ordering::SeqCst);
        if self.fail_abort {
            Err(StoreError::NotMember)
        } else {
            Ok(())
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn scan_all_crosses_256_row_page_boundaries_in_lexicographic_order(
        count in 255_usize..=520_usize,
        xor_mask in any::<u32>(),
    ) {
        let db = open_in_memory_db()?;
        let mut expected = BTreeMap::new();

        let mut wtxn = db.begin_write().map_err(fail_case)?;
        for idx in 0..count {
            let raw = u32::try_from(idx).map_err(fail_case)?;
            let scrambled = raw ^ xor_mask;
            let key = scrambled.to_be_bytes().to_vec();
            let val = raw.to_le_bytes().to_vec();
            wtxn.put(KV_TABLE, &key, &val).map_err(fail_case)?;
            expected.insert(key, val);
        }

        let expected_vec: Vec<(Vec<u8>, Vec<u8>)> = expected.into_iter().collect();

        // Direct WriteTransaction::scan_all sees all uncommitted rows across pages.
        let from_write_owned = wtxn.scan_all(KV_TABLE).map_err(fail_case)?;
        prop_assert_eq!(from_write_owned.len(), count);
        prop_assert_eq!(&from_write_owned, &expected_vec);

        // Shared &WriteTransaction::scan_all matches across page boundaries.
        let mut borrowed_write = &wtxn;
        let from_write_ref = borrowed_write.scan_all(KV_TABLE).map_err(fail_case)?;
        prop_assert_eq!(&from_write_ref, &expected_vec);

        wtxn.commit().map_err(fail_case)?;

        // Committed ReadTransaction::scan_all matches and is strictly ordered.
        let mut rtxn = db.begin_read().map_err(fail_case)?;
        let from_read = rtxn.scan_all(KV_TABLE).map_err(fail_case)?;
        prop_assert_eq!(&from_read, &expected_vec);
        for pair in from_read.windows(2) {
            if let [left, right] = pair {
                prop_assert!(left.0 < right.0);
            }
        }
    }

    #[test]
    fn shared_write_txn_borrow_sees_uncommitted_kv_and_multimap_mutations(
        entries in prop::collection::vec(
            (
                prop::collection::vec(any::<u8>(), 0..12),
                prop::collection::vec(any::<u8>(), 0..24),
            ),
            0..32,
        ),
        removals in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..12), 0..12),
        mm_key in prop::collection::vec(any::<u8>(), 1..12),
        mm_adds in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..20),
        mm_removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..10),
    ) {
        let db = open_in_memory_db()?;
        let mut kv_model = BTreeMap::new();
        let mut mm_model = BTreeSet::new();

        let wtxn = db.begin_write().map_err(fail_case)?;
        {
            let mut rows = &wtxn;
            for (k, v) in &entries {
                rows.put(KV_TABLE, k, v).map_err(fail_case)?;
                kv_model.insert(k.clone(), v.clone());
            }
            for k in &removals {
                rows.remove(KV_TABLE, k).map_err(fail_case)?;
                kv_model.remove(k);
            }
            for v in &mm_adds {
                rows.multi_put(MM_TABLE, &mm_key, v).map_err(fail_case)?;
                mm_model.insert(v.clone());
            }
            for v in &mm_removes {
                rows.multi_remove(MM_TABLE, &mm_key, v).map_err(fail_case)?;
                mm_model.remove(v);
            }

            prop_assert!(rows.scan_page(KV_TABLE, None, 0).map_err(fail_case)?.is_empty());

            let expected_kv: Vec<(Vec<u8>, Vec<u8>)> = kv_model.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let got_kv = rows.scan_all(KV_TABLE).map_err(fail_case)?;
            prop_assert_eq!(&got_kv, &expected_kv);

            for (k, v) in &expected_kv {
                let got = rows.get(KV_TABLE, k).map_err(fail_case)?;
                prop_assert_eq!(got.as_deref(), Some(v.as_slice()));
            }

            let expected_mm: Vec<Vec<u8>> = mm_model.iter().cloned().collect();
            let got_mm = rows.multi_values(MM_TABLE, &mm_key).map_err(fail_case)?;
            prop_assert_eq!(&got_mm, &expected_mm);
        }

        wtxn.commit().map_err(fail_case)?;

        let mut rtxn = db.begin_read().map_err(fail_case)?;
        let expected_kv: Vec<(Vec<u8>, Vec<u8>)> = kv_model.into_iter().collect();
        let expected_mm: Vec<Vec<u8>> = mm_model.into_iter().collect();
        prop_assert_eq!(rtxn.scan_all(KV_TABLE).map_err(fail_case)?, expected_kv);
        prop_assert_eq!(rtxn.multi_values(MM_TABLE, &mm_key).map_err(fail_case)?, expected_mm);
    }

    #[test]
    fn blanket_mut_ref_forwarding_matches_direct_row_ops_through_dyn_trait(
        puts in prop::collection::vec(
            (
                prop::collection::vec(any::<u8>(), 1..12),
                prop::collection::vec(any::<u8>(), 0..20),
            ),
            0..24,
        ),
        removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..12), 0..8),
        multi_key in prop::collection::vec(any::<u8>(), 1..12),
        multi_adds in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..12), 0..16),
        multi_removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..12), 0..8),
    ) {
        let db = open_in_memory_db()?;
        let mut kv_model = BTreeMap::new();
        let mut mm_model = BTreeSet::new();

        for (k, v) in &puts {
            kv_model.insert(k.clone(), v.clone());
        }
        for k in &removes {
            kv_model.remove(k);
        }
        for v in &multi_adds {
            mm_model.insert(v.clone());
        }
        for v in &multi_removes {
            mm_model.remove(v);
        }

        let mut wtxn = db.begin_write().map_err(fail_case)?;
        write_via_dyn(&mut wtxn, &puts, &removes, &multi_key, &multi_adds, &multi_removes)
            .map_err(fail_case)?;
        wtxn.commit().map_err(fail_case)?;

        let mut rtxn = db.begin_read().map_err(fail_case)?;
        let (got_kv, got_mm) = read_all_via_dyn(&mut rtxn, &multi_key).map_err(fail_case)?;

        let expected_kv: Vec<(Vec<u8>, Vec<u8>)> = kv_model.into_iter().collect();
        let expected_mm: Vec<Vec<u8>> = mm_model.into_iter().collect();
        prop_assert_eq!(got_kv, expected_kv);
        prop_assert_eq!(got_mm, expected_mm);
    }

    #[test]
    fn scan_page_boundary_cursors_and_zero_limit_short_circuit(
        entries in prop::collection::btree_map(
            prop::collection::vec(any::<u8>(), 0..10),
            prop::collection::vec(any::<u8>(), 0..16),
            0..32,
        ),
        probes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..10), 1..16),
        limit in 1_usize..=10_usize,
    ) {
        let db = open_in_memory_db()?;
        let mut wtxn = db.begin_write().map_err(fail_case)?;
        for (k, v) in &entries {
            wtxn.put(KV_TABLE, k, v).map_err(fail_case)?;
        }
        wtxn.commit().map_err(fail_case)?;

        let mut rtxn = db.begin_read().map_err(fail_case)?;

        // Zero limit short-circuits before opening even a nonexistent table.
        prop_assert!(
            rtxn.scan_page(MISSING_TABLE, None, 0)
                .map_err(fail_case)?
                .is_empty()
        );

        for probe in &probes {
            let got = rtxn
                .scan_page(KV_TABLE, Some(probe.as_slice()), limit)
                .map_err(fail_case)?;
            let expected: Vec<(Vec<u8>, Vec<u8>)> = entries
                .range::<[u8], _>((Bound::Excluded(probe.as_slice()), Bound::Unbounded))
                .take(limit)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            prop_assert_eq!(&got, &expected);
            for (k, _) in &got {
                prop_assert!(k.as_slice() > probe.as_slice());
            }
        }

        // A cursor strictly greater than the maximum key yields an empty page.
        if let Some((max_key, _)) = entries.last_key_value() {
            let mut beyond = max_key.clone();
            beyond.push(0);
            let tail = rtxn
                .scan_page(KV_TABLE, Some(beyond.as_slice()), limit)
                .map_err(fail_case)?;
            prop_assert!(tail.is_empty());
        }
    }

    #[test]
    fn with_write_transaction_lifecycle_counts_commit_abort_and_error_paths(
        changed in any::<bool>(),
        op_fails in any::<bool>(),
        fail_commit in any::<bool>(),
        fail_abort in any::<bool>(),
        payload in any::<u32>(),
        key in prop::collection::vec(any::<u8>(), 1..12),
        val in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let counters = LifecycleCounters::new();
        let txn = MockTxn::new(&counters, fail_commit, fail_abort);

        let outcome = with_write_transaction(txn, |rows| {
            rows.put(KV_TABLE, &key, &val)?;
            let seen = rows.get(KV_TABLE, &key)?;
            if seen.as_deref() != Some(val.as_slice()) {
                return Err(StoreError::NotMember);
            }
            if op_fails {
                Err(StoreError::NotMember)
            } else {
                Ok((payload, changed))
            }
        });

        let commits = counters.commits.load(Ordering::SeqCst);
        let aborts = counters.aborts.load(Ordering::SeqCst);
        let drops = counters.drops.load(Ordering::SeqCst);

        prop_assert_eq!(drops, 1);

        if op_fails {
            prop_assert!(matches!(outcome, Err(StoreError::NotMember)));
            prop_assert_eq!(commits, 0);
            prop_assert_eq!(aborts, 0);
        } else if changed {
            prop_assert_eq!(commits, 1);
            prop_assert_eq!(aborts, 0);
            if fail_commit {
                prop_assert!(matches!(outcome, Err(StoreError::NotMember)));
            } else {
                prop_assert_eq!(outcome.map_err(fail_case)?, (payload, true));
            }
        } else {
            prop_assert_eq!(commits, 0);
            prop_assert_eq!(aborts, 1);
            if fail_abort {
                prop_assert!(matches!(outcome, Err(StoreError::NotMember)));
            } else {
                prop_assert_eq!(outcome.map_err(fail_case)?, (payload, false));
            }
        }
    }
}
