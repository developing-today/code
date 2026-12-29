#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based audit tests for `id_store::event_rows`.
//!
//! Producer batch: `id-store-audit-event-rows-20261229-105418-v1` (Refs #4405).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::rc::Rc;

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::StoreError;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct TxLog {
    committed: usize,
    aborted: usize,
    dropped_unfinished: usize,
    scan_page_calls: usize,
}

#[derive(Debug)]
struct MockTx {
    kv: BTreeMap<(&'static str, Vec<u8>), Vec<u8>>,
    multi: BTreeMap<(&'static str, Vec<u8>), BTreeSet<Vec<u8>>>,
    fail_commit: bool,
    fail_abort: bool,
    fail_scan_on_call: Option<usize>,
    finished: bool,
    log: Rc<RefCell<TxLog>>,
}

impl MockTx {
    fn new(log: Rc<RefCell<TxLog>>) -> Self {
        Self {
            kv: BTreeMap::new(),
            multi: BTreeMap::new(),
            fail_commit: false,
            fail_abort: false,
            fail_scan_on_call: None,
            finished: false,
            log,
        }
    }
}

impl Drop for MockTx {
    fn drop(&mut self) {
        if !self.finished {
            self.log.borrow_mut().dropped_unfinished += 1;
        }
    }
}

impl EventWriteTransaction for MockTx {
    fn commit(mut self) -> Result<(), StoreError> {
        self.log.borrow_mut().committed += 1;
        self.finished = true;
        if self.fail_commit {
            return Err(StoreError::Corrupt(String::from("injected commit failure")));
        }
        Ok(())
    }

    fn abort(mut self) -> Result<(), StoreError> {
        self.log.borrow_mut().aborted += 1;
        self.finished = true;
        if self.fail_abort {
            return Err(StoreError::Corrupt(String::from("injected abort failure")));
        }
        Ok(())
    }
}

impl RowRead for &mut MockTx {
    fn get(&mut self, table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.kv.get(&(table, key.to_vec())).cloned())
    }

    fn multi_values(
        &mut self,
        table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .multi
            .get(&(table, key.to_vec()))
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default())
    }

    fn scan_page(
        &mut self,
        table: &'static str,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        let call_idx = {
            let mut guard = self.log.borrow_mut();
            let current = guard.scan_page_calls;
            guard.scan_page_calls += 1;
            current
        };
        if self.fail_scan_on_call == Some(call_idx) {
            return Err(StoreError::Corrupt(String::from("injected scan failure")));
        }
        if limit == 0 {
            return Ok(Vec::new());
        }
        let table_rows: BTreeMap<Vec<u8>, Vec<u8>> = self
            .kv
            .iter()
            .filter(|((t, _), _)| *t == table)
            .map(|((_, k), v)| (k.clone(), v.clone()))
            .collect();
        let start = match after_key {
            Some(k) => Bound::Excluded(k.to_vec()),
            None => Bound::Unbounded,
        };
        Ok(table_rows
            .range((start, Bound::Unbounded))
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
}

impl RowWrite for &mut MockTx {
    fn put(&mut self, table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.kv.insert((table, key.to_vec()), value.to_vec());
        Ok(())
    }

    fn multi_put(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.multi
            .entry((table, key.to_vec()))
            .or_default()
            .insert(value.to_vec());
        Ok(())
    }

    fn remove(&mut self, table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        self.kv.remove(&(table, key.to_vec()));
        Ok(())
    }

    fn multi_remove(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        if let Some(set) = self.multi.get_mut(&(table, key.to_vec())) {
            set.remove(value);
            if set.is_empty() {
                self.multi.remove(&(table, key.to_vec()));
            }
        }
        Ok(())
    }
}

fn count_strategy() -> impl Strategy<Value = usize> {
    prop_oneof![
        Just(0usize),
        Just(1usize),
        Just(255usize),
        Just(256usize),
        Just(257usize),
        Just(512usize),
        Just(513usize),
        0usize..=600usize,
    ]
}

proptest! {
    #[test]
    fn scan_all_reads_exact_sorted_rows_across_page_boundaries(row_count in count_strategy()) {
        let log = Rc::new(RefCell::new(TxLog::default()));
        let mut tx = MockTx::new(Rc::clone(&log));

        let mut expected = Vec::with_capacity(row_count);
        for idx in 0..row_count {
            let key = u32::try_from(idx).unwrap_or(u32::MAX).to_be_bytes().to_vec();
            let val = format!("val-{idx}").into_bytes();
            tx.kv.insert(("events", key.clone()), val.clone());
            expected.push((key, val));
        }
        // Unrelated table rows must not leak into "events" scan.
        tx.kv.insert(("other", vec![0u8]), vec![9u8]);

        let mut handle = &mut tx;
        let scanned = handle.scan_all("events");
        prop_assert!(scanned.is_ok());
        if let Ok(rows) = scanned {
            prop_assert_eq!(rows, expected);
        }
        let expected_calls = (row_count / 256) + 1;
        prop_assert_eq!(log.borrow().scan_page_calls, expected_calls);
    }

    #[test]
    fn scan_all_propagates_page_errors_cleanly(
        row_count in 0usize..=520usize,
        fail_page in 0usize..=2usize,
    ) {
        let log = Rc::new(RefCell::new(TxLog::default()));
        let mut tx = MockTx::new(Rc::clone(&log));
        tx.fail_scan_on_call = Some(fail_page);
        for idx in 0..row_count {
            let key = u32::try_from(idx).unwrap_or(u32::MAX).to_be_bytes().to_vec();
            tx.kv.insert(("events", key), vec![1u8]);
        }

        let total_pages = (row_count / 256) + 1;
        let mut handle = &mut tx;
        let res = handle.scan_all("events");
        if fail_page < total_pages {
            prop_assert!(matches!(res, Err(StoreError::Corrupt(_))));
            prop_assert_eq!(log.borrow().scan_page_calls, fail_page + 1);
        } else {
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn with_write_transaction_selects_commit_or_abort_by_change_bit(
        payload in any::<u64>(),
        changed in any::<bool>(),
        fail_finish in any::<bool>(),
    ) {
        let log = Rc::new(RefCell::new(TxLog::default()));
        let mut tx = MockTx::new(Rc::clone(&log));
        if changed {
            tx.fail_commit = fail_finish;
        } else {
            tx.fail_abort = fail_finish;
        }

        let res = with_write_transaction(tx, |rows| {
            rows.put("events", b"k", &payload.to_be_bytes())?;
            Ok((payload, changed))
        });

        if fail_finish {
            prop_assert!(matches!(res, Err(StoreError::Corrupt(_))));
        } else {
            prop_assert!(matches!(res, Ok((v, c)) if v == payload && c == changed));
        }

        let snapshot = log.borrow();
        if changed {
            prop_assert_eq!(snapshot.committed, 1);
            prop_assert_eq!(snapshot.aborted, 0);
        } else {
            prop_assert_eq!(snapshot.committed, 0);
            prop_assert_eq!(snapshot.aborted, 1);
        }
        prop_assert_eq!(snapshot.dropped_unfinished, 0);
    }

    #[test]
    fn with_write_transaction_drops_uncommitted_on_op_error(val in any::<u32>()) {
        let log = Rc::new(RefCell::new(TxLog::default()));
        let tx = MockTx::new(Rc::clone(&log));

        let res: Result<(u32, bool), StoreError> = with_write_transaction(tx, |rows| {
            rows.put("events", b"k", &val.to_be_bytes())?;
            Err(StoreError::InUse)
        });

        prop_assert!(matches!(res, Err(StoreError::InUse)));
        let snapshot = log.borrow();
        prop_assert_eq!(snapshot.committed, 0);
        prop_assert_eq!(snapshot.aborted, 0);
        prop_assert_eq!(snapshot.dropped_unfinished, 1);
    }

    #[test]
    fn blanket_mut_ref_forwarding_matches_kv_and_multimap_models(
        ops in prop::collection::vec((0u8..4u8, 0u8..8u8, 0u8..8u8), 0..=40),
    ) {
        let log = Rc::new(RefCell::new(TxLog::default()));
        let mut tx = MockTx::new(Rc::clone(&log));
        let mut model_kv: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut model_multi: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new();

        {
            let mut tx_ref = &mut tx;
            let mut forwarded: &mut &mut MockTx = &mut tx_ref;
            for (kind, k, v) in ops {
                let key = vec![k];
                let val = vec![v];
                match kind {
                    0 => {
                        prop_assert!(forwarded.put("kv", &key, &val).is_ok());
                        model_kv.insert(key, val);
                    }
                    1 => {
                        prop_assert!(forwarded.remove("kv", &key).is_ok());
                        model_kv.remove(&key);
                    }
                    2 => {
                        prop_assert!(forwarded.multi_put("mm", &key, &val).is_ok());
                        model_multi.entry(key).or_default().insert(val);
                    }
                    _ => {
                        prop_assert!(forwarded.multi_remove("mm", &key, &val).is_ok());
                        if let Some(set) = model_multi.get_mut(&key) {
                            set.remove(&val);
                            if set.is_empty() {
                                model_multi.remove(&key);
                            }
                        }
                    }
                }
            }

            // Zero-limit scan_page must always return empty.
            let zero_page = forwarded.scan_page("kv", None, 0);
            prop_assert!(matches!(zero_page, Ok(ref v) if v.is_empty()));

            for k in 0u8..8u8 {
                let key = vec![k];
                let got = forwarded.get("kv", &key);
                prop_assert!(matches!(got, Ok(ref opt) if opt == &model_kv.get(&key).cloned()));

                let got_multi = forwarded.multi_values("mm", &key);
                let expected_multi: Vec<Vec<u8>> = model_multi
                    .get(&key)
                    .map(|s| s.iter().cloned().collect())
                    .unwrap_or_default();
                prop_assert!(matches!(got_multi, Ok(ref vals) if vals == &expected_multi));
            }
        }
    }
}
