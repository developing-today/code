//! Property-based tests for `id_store::recommendation_store` (audit run 235326).

use std::collections::BTreeMap;

use id_store::recommendation_store::{MemoryBackend, RecordBackend, StoreError};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum BackendOp {
    Put {
        key: String,
        bytes: Vec<u8>,
    },
    Delete {
        key: String,
    },
    BadCasPut {
        key: String,
        wrong_gen: Option<u64>,
        bytes: Vec<u8>,
    },
}

fn key_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("rec/v1/t1/s/01".to_owned()),
        Just("rec/v1/t1/s/02".to_owned()),
        Just("rec/v1/t1/p/01/0".to_owned()),
        Just("hist/v1/t1/01".to_owned()),
        Just("hist/v1/t1/02".to_owned()),
    ]
}

fn op_strategy() -> impl Strategy<Value = BackendOp> {
    prop_oneof![
        (key_strategy(), prop::collection::vec(any::<u8>(), 0..16))
            .prop_map(|(key, bytes)| BackendOp::Put { key, bytes }),
        key_strategy().prop_map(|key| BackendOp::Delete { key }),
        (
            key_strategy(),
            proptest::option::of(9_000u64..9_050u64),
            prop::collection::vec(any::<u8>(), 0..8),
        )
            .prop_map(|(key, wrong_gen, bytes)| BackendOp::BadCasPut {
                key,
                wrong_gen,
                bytes,
            }),
    ]
}

proptest! {
    #[test]
    fn prop_memory_backend_cas_put_delete_and_monotonic_generation(
        ops in prop::collection::vec(op_strategy(), 1..48),
        max_records in 1usize..=5usize,
    ) {
        let mut backend = MemoryBackend::with_max_records(max_records);
        let mut model: BTreeMap<String, (u64, Vec<u8>)> = BTreeMap::new();
        let mut last_gen = 0u64;

        for op in ops {
            match op {
                BackendOp::Put { key, bytes } => {
                    let expected = model.get(&key).map(|(g, _)| *g);
                    let res = backend.put(&key, expected, bytes.clone());
                    if expected.is_none() && model.len() >= max_records {
                        prop_assert_eq!(res, Err(StoreError::QuotaExceeded));
                    } else {
                        let Ok(new_gen) = res else {
                            return Err(TestCaseError::fail("expected CAS put to succeed"));
                        };
                        prop_assert!(new_gen > last_gen);
                        last_gen = new_gen;
                        model.insert(key, (new_gen, bytes));
                    }
                }
                BackendOp::Delete { key } => {
                    if let Some((expected, _)) = model.get(&key).cloned() {
                        prop_assert_eq!(backend.delete(&key, expected), Ok(()));
                        model.remove(&key);
                    } else {
                        prop_assert_eq!(backend.delete(&key, 1), Err(StoreError::Stale));
                    }
                }
                BackendOp::BadCasPut { key, wrong_gen, bytes } => {
                    let actual = model.get(&key).map(|(g, _)| *g);
                    if wrong_gen != actual {
                        prop_assert_eq!(
                            backend.put(&key, wrong_gen, bytes),
                            Err(StoreError::Stale)
                        );
                    }
                }
            }

            prop_assert_eq!(backend.len(), model.len());
            prop_assert_eq!(backend.is_empty(), model.is_empty());
            for (k, (g, b)) in &model {
                let Ok(Some(v)) = backend.get(k) else {
                    return Err(TestCaseError::fail("missing key present in model"));
                };
                prop_assert_eq!(v.generation, *g);
                prop_assert_eq!(&v.bytes, b);
            }
        }
    }

    #[test]
    fn prop_memory_backend_transaction_atomicity_and_rollback(
        initial_bytes in prop::collection::vec(any::<u8>(), 1..16),
        tx_bytes in prop::collection::vec(any::<u8>(), 1..16),
        should_abort in any::<bool>(),
    ) {
        let mut backend = MemoryBackend::new();
        let Ok(gen0) = backend.put("rec/v1/t1/s/init", None, initial_bytes.clone()) else {
            return Err(TestCaseError::fail("initial put failed"));
        };
        let keys_before = backend.keys();

        let tx_res = backend.transaction(|tx| {
            let _ = tx.put("rec/v1/t1/s/new", None, tx_bytes.clone())?;
            tx.delete("rec/v1/t1/s/init", gen0)?;
            if should_abort {
                Err(StoreError::Conflict)
            } else {
                Ok(())
            }
        });

        if should_abort {
            prop_assert_eq!(tx_res, Err(StoreError::Conflict));
            prop_assert_eq!(backend.keys(), keys_before);
            let Ok(Some(v)) = backend.get("rec/v1/t1/s/init") else {
                return Err(TestCaseError::fail("rolled-back key disappeared"));
            };
            prop_assert_eq!(v.generation, gen0);
            prop_assert_eq!(v.bytes, initial_bytes);
            prop_assert_eq!(backend.get("rec/v1/t1/s/new"), Ok(None));
        } else {
            prop_assert_eq!(tx_res, Ok(()));
            prop_assert_eq!(backend.get("rec/v1/t1/s/init"), Ok(None));
            let Ok(Some(v)) = backend.get("rec/v1/t1/s/new") else {
                return Err(TestCaseError::fail("committed key missing"));
            };
            prop_assert_eq!(v.bytes, tx_bytes);
        }
    }

    #[test]
    fn prop_memory_backend_unavailable_and_retention_window_filtering(
        snapshot_count in 1usize..=8usize,
        page_count in 1usize..=6usize,
    ) {
        let mut backend = MemoryBackend::new();
        let mut expected_parents = Vec::new();
        for i in 0..snapshot_count {
            let k = format!("rec/v1/tenant/s/{i:04}");
            if backend.put(&k, None, vec![1]).is_err() {
                return Err(TestCaseError::fail("parent put failed"));
            }
            expected_parents.push(k);
        }
        for i in 0..page_count {
            let k = format!("rec/v1/tenant/p/{i:04}/0");
            if backend.put(&k, None, vec![2]).is_err() {
                return Err(TestCaseError::fail("page put failed"));
            }
        }
        expected_parents.sort();

        // retention_window over "rec/v1/" must return only parent `s/` keys in sorted order.
        let Ok(win) = backend.retention_window("rec/v1/", None) else {
            return Err(TestCaseError::fail("retention_window failed"));
        };
        let got_keys: Vec<String> = win.into_iter().map(|(k, _)| k).collect();
        prop_assert_eq!(got_keys, expected_parents);

        // Cursor outside prefix is rejected as Corrupt("retention cursor").
        prop_assert_eq!(
            backend.retention_window("rec/v1/", Some("hist/v1/tenant/01")),
            Err(StoreError::Corrupt("retention cursor"))
        );

        // Unavailable mode fails every operation cleanly.
        backend.set_unavailable(true);
        prop_assert_eq!(backend.get("rec/v1/tenant/s/0000"), Err(StoreError::Unavailable));
        prop_assert_eq!(
            backend.put("rec/v1/tenant/s/x", None, vec![]),
            Err(StoreError::Unavailable)
        );
        prop_assert_eq!(backend.delete("rec/v1/tenant/s/0000", 1), Err(StoreError::Unavailable));
        prop_assert_eq!(backend.scan("rec/v1/"), Err(StoreError::Unavailable));
        prop_assert_eq!(
            backend.retention_window("rec/v1/", None),
            Err(StoreError::Unavailable)
        );
        prop_assert_eq!(
            backend.transaction(|_| Ok(())),
            Err(StoreError::Unavailable)
        );
    }
}
