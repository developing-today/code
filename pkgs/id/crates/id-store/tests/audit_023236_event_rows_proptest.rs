//! Property-based audit tests for `id_store::event_rows`.
//!
//! Run tag: `023236` (model: `Gemini`, generic runtime name).
//! Validates `RowRead::scan_all` pagination across the 256-row `PAGE_SIZE`
//! boundary, `RowRead`/`RowWrite` blanket `&mut R` delegation, single-table and
//! multimap ordering invariants, and `with_write_transaction` commit/abort/error
//! lifecycle semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::rc::Rc;

use id_store::event_rows::{
    EventWriteTransaction, RowRead, RowWrite, with_write_transaction,
};
use id_store::event_types::{StoreError, corrupt};
use proptest::prelude::*;

#[derive(Default, Debug, Clone)]
struct SharedState {
    tables: BTreeMap<String, BTreeMap<Vec<u8>, Vec<u8>>>,
    multimaps: BTreeMap<String, BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>,
    commits: usize,
    aborts: usize,
    drops_without_finish: usize,
}

#[derive(Debug)]
struct MockTx {
    shared: Rc<RefCell<SharedState>>,
    tables: BTreeMap<String, BTreeMap<Vec<u8>, Vec<u8>>>,
    multimaps: BTreeMap<String, BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>,
    finished: bool,
    fail_commit: bool,
    fail_abort: bool,
}

impl MockTx {
    fn new(shared: Rc<RefCell<SharedState>>, fail_commit: bool, fail_abort: bool) -> Self {
        let (tables, multimaps) = {
            let s = shared.borrow();
            (s.tables.clone(), s.multimaps.clone())
        };
        Self {
            shared,
            tables,
            multimaps,
            finished: false,
            fail_commit,
            fail_abort,
        }
    }
}

impl Drop for MockTx {
    fn drop(&mut self) {
        if !self.finished {
            self.shared.borrow_mut().drops_without_finish += 1;
        }
    }
}

impl EventWriteTransaction for MockTx {
    fn commit(mut self) -> Result<(), StoreError> {
        if self.fail_commit {
            return Err(corrupt("injected commit failure"));
        }
        self.finished = true;
        let mut s = self.shared.borrow_mut();
        s.tables = std::mem::take(&mut self.tables);
        s.multimaps = std::mem::take(&mut self.multimaps);
        s.commits += 1;
        Ok(())
    }

    fn abort(mut self) -> Result<(), StoreError> {
        if self.fail_abort {
            return Err(corrupt("injected abort failure"));
        }
        self.finished = true;
        self.shared.borrow_mut().aborts += 1;
        Ok(())
    }
}

impl RowRead for &mut MockTx {
    fn get(&mut self, table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.tables.get(table).and_then(|t| t.get(key).cloned()))
    }

    fn multi_values(
        &mut self,
        table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .multimaps
            .get(table)
            .and_then(|t| t.get(key))
            .map(|vals| vals.iter().cloned().collect())
            .unwrap_or_default())
    }

    fn scan_page(
        &mut self,
        table: &'static str,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(map) = self.tables.get(table) else {
            return Ok(Vec::new());
        };
        let range = match after_key {
            Some(k) => map.range::<[u8], _>((Bound::Excluded(k), Bound::Unbounded)),
            None => map.range::<[u8], _>((Bound::Unbounded, Bound::Unbounded)),
        };
        Ok(range
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
}

impl RowWrite for &mut MockTx {
    fn put(&mut self, table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.tables
            .entry(table.to_owned())
            .or_default()
            .insert(key.to_vec(), value.to_vec());
        Ok(())
    }

    fn multi_put(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.multimaps
            .entry(table.to_owned())
            .or_default()
            .entry(key.to_vec())
            .or_default()
            .insert(value.to_vec());
        Ok(())
    }

    fn remove(&mut self, table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        if let Some(t) = self.tables.get_mut(table) {
            t.remove(key);
        }
        Ok(())
    }

    fn multi_remove(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        if let Some(t) = self.multimaps.get_mut(table)
            && let Some(vals) = t.get_mut(key)
        {
            vals.remove(value);
        }
        Ok(())
    }
}

proptest! {
    #[test]
    fn prop_with_write_transaction_commit_vs_abort_semantics(
        entries in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 0..16), prop::collection::vec(any::<u8>(), 0..32)),
            0..40,
        ),
        changed in any::<bool>(),
    ) {
        let shared = Rc::new(RefCell::new(SharedState::default()));
        let tx = MockTx::new(Rc::clone(&shared), false, false);

        let (count, did_change) = with_write_transaction(tx, |rows| {
            for (k, v) in &entries {
                rows.put("events", k, v)?;
            }
            let all = rows.scan_all("events")?;
            Ok((all.len(), changed))
        })
        .unwrap();

        let expected: BTreeMap<Vec<u8>, Vec<u8>> = entries.into_iter().collect();
        prop_assert_eq!(count, expected.len());
        prop_assert_eq!(did_change, changed);

        let state = shared.borrow();
        if changed {
            prop_assert_eq!(state.commits, 1);
            prop_assert_eq!(state.aborts, 0);
            prop_assert_eq!(state.drops_without_finish, 0);
            if expected.is_empty() {
                prop_assert!(state.tables.get("events").map_or(true, BTreeMap::is_empty));
            } else {
                prop_assert_eq!(state.tables.get("events"), Some(&expected));
            }
        } else {
            prop_assert_eq!(state.commits, 0);
            prop_assert_eq!(state.aborts, 1);
            prop_assert_eq!(state.drops_without_finish, 0);
            prop_assert!(state.tables.is_empty());
        }
    }

    #[test]
    fn prop_with_write_transaction_error_drops_without_commit_or_abort(
        key in prop::collection::vec(any::<u8>(), 1..16),
        val in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let shared = Rc::new(RefCell::new(SharedState::default()));
        let tx = MockTx::new(Rc::clone(&shared), false, false);

        let res: Result<((), bool), StoreError> = with_write_transaction(tx, |rows| {
            rows.put("events", &key, &val)?;
            Err(corrupt("simulated op error"))
        });

        prop_assert!(res.is_err());
        let state = shared.borrow();
        prop_assert_eq!(state.commits, 0);
        prop_assert_eq!(state.aborts, 0);
        prop_assert_eq!(state.drops_without_finish, 1);
        prop_assert!(state.tables.is_empty());
    }

    #[test]
    fn prop_scan_all_matches_sorted_map_across_page_boundaries(
        n in prop_oneof![
            Just(0usize),
            Just(1usize),
            Just(255usize),
            Just(256usize),
            Just(257usize),
            Just(512usize),
            Just(513usize),
            0usize..600usize,
        ],
        salt in any::<u8>(),
    ) {
        let shared = Rc::new(RefCell::new(SharedState::default()));
        let mut tx = MockTx::new(Rc::clone(&shared), false, false);
        let mut rows = &mut tx;

        let mut expected = Vec::with_capacity(n);
        for i in 0..n {
            let k = (i as u32).to_be_bytes().to_vec();
            let v = vec![salt, (i & 0xFF) as u8];
            rows.put("paged", &k, &v).unwrap();
            expected.push((k, v));
        }

        let scanned = rows.scan_all("paged").unwrap();
        prop_assert_eq!(scanned, expected);
        prop_assert_eq!(rows.scan_page("paged", None, 0).unwrap().len(), 0);
    }

    #[test]
    fn prop_multimap_put_remove_preserves_sorted_unique_values(
        key in prop::collection::vec(any::<u8>(), 0..16),
        puts in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..32),
        removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..16),
    ) {
        let shared = Rc::new(RefCell::new(SharedState::default()));
        let mut tx = MockTx::new(Rc::clone(&shared), false, false);
        let mut rows = &mut tx;

        let mut model = BTreeSet::new();
        for v in &puts {
            rows.multi_put("idx", &key, v).unwrap();
            model.insert(v.clone());
        }
        for v in &removes {
            rows.multi_remove("idx", &key, v).unwrap();
            model.remove(v);
        }

        let got = rows.multi_values("idx", &key).unwrap();
        let expected: Vec<Vec<u8>> = model.into_iter().collect();
        prop_assert_eq!(got, expected);
    }
}
