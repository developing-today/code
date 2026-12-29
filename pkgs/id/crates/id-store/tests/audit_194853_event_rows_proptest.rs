#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::event_rows` covering `RowRead`/`RowWrite`
//! single-value and multimap operations on `redb`, `scan_page`/`scan_all`
//! lexicographic paging equivalence, and `with_write_transaction` commit/abort
//! lifecycle invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_store::event_rows::{RowRead, RowWrite, with_write_transaction};
use id_store::event_types::StoreError;
use proptest::prelude::*;
use redb::{Database, MultimapTableDefinition, ReadableDatabase, TableDefinition};

const KV_TABLE: &str = "audit_194853_kv";
const MM_TABLE: &str = "audit_194853_mm";

fn in_memory_db() -> Database {
    let db = Database::builder()
        .create_with_backend(redb::backends::InMemoryBackend::new())
        .unwrap();
    let txn = db.begin_write().unwrap();
    txn.open_table(TableDefinition::<&[u8], &[u8]>::new(KV_TABLE))
        .unwrap();
    txn.open_multimap_table(MultimapTableDefinition::<&[u8], &[u8]>::new(MM_TABLE))
        .unwrap();
    txn.commit().unwrap();
    db
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn redb_row_write_and_paged_scan_match_btreemap_model(
        entries in prop::collection::btree_map(
            prop::collection::vec(any::<u8>(), 1..16),
            prop::collection::vec(any::<u8>(), 0..32),
            0..40,
        ),
        removals in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..16), 0..10),
        page_size in 1usize..12,
    ) {
        let db = in_memory_db();
        let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();

        let txn = db.begin_write().unwrap();
        let ((), changed) = with_write_transaction(txn, |rows| {
            for (k, v) in &entries {
                rows.put(KV_TABLE, k, v)?;
                model.insert(k.clone(), v.clone());
            }
            for k in &removals {
                rows.remove(KV_TABLE, k)?;
                model.remove(k);
            }
            Ok(((), true))
        })
        .unwrap();
        prop_assert!(changed);

        let mut rtxn = db.begin_read().unwrap();
        // Zero-limit page is always empty.
        prop_assert!(rtxn.scan_page(KV_TABLE, None, 0).unwrap().is_empty());

        // Paginated scan must equal scan_all and the BTreeMap model in byte order.
        let mut paged = Vec::new();
        let mut after: Option<Vec<u8>> = None;
        loop {
            let page = rtxn.scan_page(KV_TABLE, after.as_deref(), page_size).unwrap();
            prop_assert!(page.len() <= page_size);
            if page.is_empty() {
                break;
            }
            after = page.last().map(|(k, _)| k.clone());
            paged.extend(page);
        }

        let all = rtxn.scan_all(KV_TABLE).unwrap();
        let expected: Vec<(Vec<u8>, Vec<u8>)> = model.into_iter().collect();
        prop_assert_eq!(&paged, &expected);
        prop_assert_eq!(&all, &expected);

        for (k, v) in &expected {
            let got_v = rtxn.get(KV_TABLE, k).unwrap();
            prop_assert_eq!(got_v.as_deref(), Some(v.as_slice()));
        }
    }

    #[test]
    fn with_write_transaction_aborts_on_false_change_bit_or_error(
        key in prop::collection::vec(any::<u8>(), 1..16),
        val_initial in prop::collection::vec(any::<u8>(), 1..24),
        val_aborted in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        prop_assume!(val_initial != val_aborted);
        let db = in_memory_db();

        // Commit initial value.
        let txn = db.begin_write().unwrap();
        with_write_transaction(txn, |rows| {
            rows.put(KV_TABLE, &key, &val_initial)?;
            Ok(((), true))
        })
        .unwrap();

        // Write new value but return changed=false -> must abort and preserve initial value.
        let txn2 = db.begin_write().unwrap();
        let (_, changed) = with_write_transaction(txn2, |rows| {
            rows.put(KV_TABLE, &key, &val_aborted)?;
            Ok(((), false))
        })
        .unwrap();
        prop_assert!(!changed);

        let mut rtxn = db.begin_read().unwrap();
        prop_assert_eq!(rtxn.get(KV_TABLE, &key).unwrap(), Some(val_initial.clone()));
        drop(rtxn);

        // Write new value then return Err -> must drop/rollback and preserve initial value.
        let txn3 = db.begin_write().unwrap();
        let res: Result<((), bool), StoreError> = with_write_transaction(txn3, |rows| {
            rows.put(KV_TABLE, &key, &val_aborted)?;
            Err(StoreError::NotMember)
        });
        prop_assert!(matches!(res, Err(StoreError::NotMember)));

        let mut rtxn2 = db.begin_read().unwrap();
        prop_assert_eq!(rtxn2.get(KV_TABLE, &key).unwrap(), Some(val_initial));
    }

    #[test]
    fn multimap_put_and_remove_preserve_sorted_unique_value_sets(
        key in prop::collection::vec(any::<u8>(), 1..16),
        adds in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 1..20),
        removes in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..10),
    ) {
        let db = in_memory_db();
        let mut expected = BTreeSet::new();

        let txn = db.begin_write().unwrap();
        with_write_transaction(txn, |rows| {
            for v in &adds {
                rows.multi_put(MM_TABLE, &key, v)?;
                expected.insert(v.clone());
            }
            for v in &removes {
                rows.multi_remove(MM_TABLE, &key, v)?;
                expected.remove(v);
            }
            Ok(((), true))
        })
        .unwrap();

        let mut rtxn = db.begin_read().unwrap();
        let got = rtxn.multi_values(MM_TABLE, &key).unwrap();
        let expected_vec: Vec<Vec<u8>> = expected.into_iter().collect();
        prop_assert_eq!(got, expected_vec);
    }
}
