//! Property-based audit tests for `id_store::ordered_cache`.
//!
//! Covers:
//! - Persistence round-trips (`put` / `get` / reopen) and `Debug` formatting of `OrderedCache`.
//! - Key-length (`1..=4096`), entry-size (`<= 128 KiB`), empty-selection `keep(&[])`, and
//!   byte-budget boundary enforcement without corrupting existing rows.
//! - FIFO eviction ordering and returned eviction counts under tight byte budgets.
//! - Overwrite-order refresh semantics for unkept keys.
//! - Atomic `keep()` rollback on missing keys, protection of kept rows against eviction,
//!   divergent overwrites, non-explicit `remove()`, and reopen with a smaller budget.
//! - Stateful model equivalence across randomized `Put` / `Get` / `Keep` / `Remove` / `Reopen`
//!   sequences.

use std::collections::BTreeMap;

use id_store::ordered_cache::OrderedCache;
use proptest::prelude::*;
use tempfile::tempdir;

const MAX_KEY_BYTES: usize = 4096;
const MAX_ENTRY_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug)]
struct ModelEntry {
    order: u64,
    value: Vec<u8>,
    kept: bool,
}

#[derive(Clone, Debug)]
struct ReferenceModel {
    budget: u64,
    entries: BTreeMap<String, ModelEntry>,
}

impl ReferenceModel {
    const fn new(budget: u64) -> Self {
        Self {
            budget,
            entries: BTreeMap::new(),
        }
    }

    fn get(&self, key: &str) -> Option<&[u8]> {
        self.entries.get(key).map(|entry| entry.value.as_slice())
    }

    fn put(&mut self, key: &str, value: &[u8]) -> Result<usize, ()> {
        if key.is_empty() || key.len() > MAX_KEY_BYTES || value.len() > MAX_ENTRY_BYTES {
            return Err(());
        }
        let Ok(cost) = u64::try_from(key.len() + value.len()) else {
            return Err(());
        };
        if let Some(existing) = self.entries.get(key)
            && existing.kept
        {
            if existing.value.as_slice() == value {
                return Ok(0);
            }
            return Err(());
        }
        if cost > self.budget {
            return Err(());
        }
        let mut total = cost;
        let mut newest = 0_u64;
        let mut candidates: Vec<(u64, String, u64)> = Vec::new();
        for (existing_key, entry) in &self.entries {
            newest = newest.max(entry.order);
            if existing_key.as_str() == key {
                continue;
            }
            let Ok(size) = u64::try_from(existing_key.len() + entry.value.len()) else {
                return Err(());
            };
            let Some(sum) = total.checked_add(size) else {
                return Err(());
            };
            total = sum;
            if !entry.kept {
                candidates.push((entry.order, existing_key.clone(), size));
            }
        }
        let mut evicted_keys: Vec<String> = Vec::new();
        if total > self.budget {
            candidates.sort_unstable();
            for (_, old_key, size) in candidates {
                evicted_keys.push(old_key);
                total = total.saturating_sub(size);
                if total <= self.budget {
                    break;
                }
            }
        }
        if total > self.budget {
            return Err(());
        }
        let evicted = evicted_keys.len();
        for old_key in evicted_keys {
            self.entries.remove(&old_key);
        }
        let Some(next) = newest.checked_add(1) else {
            return Err(());
        };
        self.entries.insert(
            key.to_owned(),
            ModelEntry {
                order: next,
                value: value.to_vec(),
                kept: false,
            },
        );
        Ok(evicted)
    }

    fn keep(&mut self, keys: &[String]) -> Result<(), ()> {
        if keys.is_empty() {
            return Err(());
        }
        for key in keys {
            if key.is_empty() || key.len() > MAX_KEY_BYTES || !self.entries.contains_key(key) {
                return Err(());
            }
        }
        for key in keys {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.kept = true;
            }
        }
        Ok(())
    }

    fn remove(&mut self, key: &str, explicit: bool) -> Result<(), ()> {
        if key.is_empty() || key.len() > MAX_KEY_BYTES {
            return Err(());
        }
        if !explicit
            && self
                .entries
                .get(key)
                .is_some_and(|entry| entry.kept)
        {
            return Err(());
        }
        self.entries.remove(key);
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum Op {
    Put { key_idx: usize, value: Vec<u8> },
    Get { key_idx: usize },
    Keep { key_indices: Vec<usize> },
    Remove { key_idx: usize, explicit: bool },
    Reopen { new_budget: u64 },
}

fn arb_key() -> impl Strategy<Value = String> {
    "[a-z0-9_/-]{1,24}"
}

fn arb_small_value() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=48)
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0_usize..6, prop::collection::vec(any::<u8>(), 0..=20))
            .prop_map(|(key_idx, value)| Op::Put { key_idx, value }),
        (0_usize..6).prop_map(|key_idx| Op::Get { key_idx }),
        prop::collection::vec(0_usize..7, 0..=3)
            .prop_map(|key_indices| Op::Keep { key_indices }),
        (0_usize..6, any::<bool>())
            .prop_map(|(key_idx, explicit)| Op::Remove { key_idx, explicit }),
        (16_u64..=96).prop_map(|new_budget| Op::Reopen { new_budget }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn put_get_reopen_roundtrip_and_debug_format(
        entries in prop::collection::btree_map(arb_key(), arb_small_value(), 1..=8),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join("roundtrip.redb");
        let budget = 8_192_u64;
        let Ok(store) = OrderedCache::open(&path, budget) else {
            return Err(TestCaseError::fail("open failed"));
        };
        let dbg_text = format!("{store:?}");
        prop_assert!(dbg_text.contains("OrderedCache"));
        prop_assert!(dbg_text.contains("8192"));

        for (key, value) in &entries {
            let Ok(evicted) = store.put(key, value) else {
                return Err(TestCaseError::fail("put within generous budget failed"));
            };
            prop_assert_eq!(evicted, 0);
        }
        drop(store);

        let Ok(reopened) = OrderedCache::open(&path, budget) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        for (key, value) in &entries {
            let Ok(got) = reopened.get(key) else {
                return Err(TestCaseError::fail("get after reopen failed"));
            };
            prop_assert_eq!(got.as_deref(), Some(value.as_slice()));
        }
    }

    #[test]
    fn key_and_value_boundary_limits_are_enforced(
        fill_byte in any::<u8>(),
        seed_value in arb_small_value(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join("bounds.redb");
        let Ok(store) = OrderedCache::open(&path, 256 * 1024) else {
            return Err(TestCaseError::fail("open failed"));
        };

        // Empty key and oversize key (> 4096 bytes) are refused across all key-taking methods.
        prop_assert!(store.get("").is_err());
        prop_assert!(store.put("", b"x").is_err());
        prop_assert!(store.remove("", true).is_err());
        prop_assert!(store.keep(&[]).is_err());

        let exact_max_key = "k".repeat(MAX_KEY_BYTES);
        let over_max_key = "k".repeat(MAX_KEY_BYTES + 1);
        prop_assert!(store.put(&exact_max_key, &seed_value).is_ok());
        prop_assert!(store.put(&over_max_key, b"x").is_err());
        prop_assert!(store.get(&over_max_key).is_err());
        prop_assert!(store.remove(&over_max_key, true).is_err());

        // Exact 128 KiB value is admitted; 128 KiB + 1 byte is rejected without disturbing prior rows.
        let max_val = vec![fill_byte; MAX_ENTRY_BYTES];
        let over_val = vec![fill_byte; MAX_ENTRY_BYTES + 1];
        prop_assert!(store.put("max-entry", &max_val).is_ok());
        prop_assert!(store.put("over-entry", &over_val).is_err());

        let Ok(preserved) = store.get(&exact_max_key) else {
            return Err(TestCaseError::fail("get preserved key failed"));
        };
        prop_assert_eq!(preserved.as_deref(), Some(seed_value.as_slice()));
        let Ok(missing) = store.get("over-entry") else {
            return Err(TestCaseError::fail("get over-entry failed"));
        };
        prop_assert!(missing.is_none());
    }

    #[test]
    fn fifo_eviction_respects_budget_and_insertion_order(
        slot_count in 2_usize..=5,
        extra_inserts in 1_usize..=6,
        payload_byte in any::<u8>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join("fifo.redb");
        // Each key is 4 bytes ("k000"), each value is 6 bytes -> 10 bytes per row.
        let row_cost = 10_u64;
        let Ok(budget) = u64::try_from(slot_count).map(|n| n * row_cost) else {
            return Err(TestCaseError::fail("budget conversion failed"));
        };
        let Ok(store) = OrderedCache::open(&path, budget) else {
            return Err(TestCaseError::fail("open failed"));
        };

        let total_inserts = slot_count + extra_inserts;
        for idx in 0..total_inserts {
            let key = format!("k{idx:03}");
            let value = vec![payload_byte.wrapping_add(u8::try_from(idx).unwrap_or(0)); 6];
            let Ok(evicted) = store.put(&key, &value) else {
                return Err(TestCaseError::fail("put failed"));
            };
            let expected_evicted = usize::from(idx >= slot_count);
            prop_assert_eq!(evicted, expected_evicted);
        }

        // Oldest `extra_inserts` keys must be evicted; newest `slot_count` keys must remain.
        for idx in 0..extra_inserts {
            let key = format!("k{idx:03}");
            let Ok(got) = store.get(&key) else {
                return Err(TestCaseError::fail("get evicted key failed"));
            };
            prop_assert!(got.is_none());
        }
        for idx in extra_inserts..total_inserts {
            let key = format!("k{idx:03}");
            let Ok(got) = store.get(&key) else {
                return Err(TestCaseError::fail("get retained key failed"));
            };
            prop_assert!(got.is_some());
        }
    }

    #[test]
    fn overwrite_unkept_key_refreshes_fifo_order(
        v1 in prop::collection::vec(any::<u8>(), 6..=6),
        v2 in prop::collection::vec(any::<u8>(), 6..=6),
        v1_updated in prop::collection::vec(any::<u8>(), 6..=6),
        v3 in prop::collection::vec(any::<u8>(), 6..=6),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join("overwrite.redb");
        // Budget fits exactly 2 entries of 4-byte key + 6-byte value = 20 bytes.
        let Ok(store) = OrderedCache::open(&path, 20) else {
            return Err(TestCaseError::fail("open failed"));
        };
        let Ok(ev0) = store.put("k001", &v1) else {
            return Err(TestCaseError::fail("put k001 failed"));
        };
        let Ok(ev1) = store.put("k002", &v2) else {
            return Err(TestCaseError::fail("put k002 failed"));
        };
        prop_assert_eq!(ev0, 0);
        prop_assert_eq!(ev1, 0);

        // Overwriting k001 refreshes its FIFO order so k002 is now oldest.
        let Ok(ev_ow) = store.put("k001", &v1_updated) else {
            return Err(TestCaseError::fail("overwrite k001 failed"));
        };
        prop_assert_eq!(ev_ow, 0);

        let Ok(ev2) = store.put("k003", &v3) else {
            return Err(TestCaseError::fail("put k003 failed"));
        };
        prop_assert_eq!(ev2, 1);

        let Ok(got1) = store.get("k001") else {
            return Err(TestCaseError::fail("get k001 failed"));
        };
        let Ok(got2) = store.get("k002") else {
            return Err(TestCaseError::fail("get k002 failed"));
        };
        let Ok(got3) = store.get("k003") else {
            return Err(TestCaseError::fail("get k003 failed"));
        };
        prop_assert_eq!(got1.as_deref(), Some(v1_updated.as_slice()));
        prop_assert!(got2.is_none());
        prop_assert_eq!(got3.as_deref(), Some(v3.as_slice()));
    }

    #[test]
    fn keep_atomicity_immutability_and_smaller_budget_reopen(
        val_a in prop::collection::vec(any::<u8>(), 6..=6),
        val_b in prop::collection::vec(any::<u8>(), 6..=6),
        alt_byte in any::<u8>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join("keep.redb");
        let Ok(store) = OrderedCache::open(&path, 20) else {
            return Err(TestCaseError::fail("open failed"));
        };
        prop_assert!(store.put("k001", &val_a).is_ok());
        prop_assert!(store.put("k002", &val_b).is_ok());

        // Atomic rollback: keep with a missing key must not retain k001.
        prop_assert!(store.keep(&["k001".to_owned(), "absent".to_owned()]).is_err());

        // Keep k001 properly, then reopen with a smaller budget (5 bytes < 10 bytes cost).
        prop_assert!(store.keep(&["k001".to_owned()]).is_ok());
        drop(store);

        let Ok(smaller) = OrderedCache::open(&path, 5) else {
            return Err(TestCaseError::fail("reopen smaller failed"));
        };
        let Ok(kept_val) = smaller.get("k001") else {
            return Err(TestCaseError::fail("get kept k001 failed"));
        };
        prop_assert_eq!(kept_val.as_deref(), Some(val_a.as_slice()));

        // Identical re-put of kept key returns Ok(0) even under smaller budget;
        // divergent overwrite and non-explicit remove are rejected.
        let Ok(reput) = smaller.put("k001", &val_a) else {
            return Err(TestCaseError::fail("identical re-put of kept key failed"));
        };
        prop_assert_eq!(reput, 0);

        let mut different = val_a.clone();
        different[0] = different[0].wrapping_add(if alt_byte == 0 { 1 } else { alt_byte });
        prop_assert!(smaller.put("k001", &different).is_err());
        prop_assert!(smaller.remove("k001", false).is_err());

        // Explicit remove releases the kept row.
        prop_assert!(smaller.remove("k001", true).is_ok());
        let Ok(after_remove) = smaller.get("k001") else {
            return Err(TestCaseError::fail("get after explicit remove failed"));
        };
        prop_assert!(after_remove.is_none());
    }

    #[test]
    fn state_machine_model_matches_ordered_cache(
        initial_budget in 24_u64..=80,
        ops in prop::collection::vec(arb_op(), 1..=24),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join("model.redb");
        let keys = ["a1", "b2", "c3", "d4", "e5", "f6", "missing7"];

        let Ok(mut store) = OrderedCache::open(&path, initial_budget) else {
            return Err(TestCaseError::fail("open failed"));
        };
        let mut model = ReferenceModel::new(initial_budget);

        for op in ops {
            match op {
                Op::Put { key_idx, value } => {
                    let key = keys[key_idx];
                    let actual = store.put(key, &value);
                    let expected = model.put(key, &value);
                    match (actual, expected) {
                        (Ok(a_ev), Ok(e_ev)) => prop_assert_eq!(a_ev, e_ev),
                        (Err(_), Err(_)) => {}
                        (actual_res, expected_res) => {
                            return Err(TestCaseError::fail(format!(
                                "put({key}) mismatch: actual={actual_res:?} expected={expected_res:?}"
                            )));
                        }
                    }
                }
                Op::Get { key_idx } => {
                    let key = keys[key_idx];
                    let Ok(actual) = store.get(key) else {
                        return Err(TestCaseError::fail("valid-key get failed"));
                    };
                    prop_assert_eq!(actual.as_deref(), model.get(key));
                }
                Op::Keep { key_indices } => {
                    let selection: Vec<String> = key_indices
                        .into_iter()
                        .map(|idx| keys[idx].to_owned())
                        .collect();
                    let actual = store.keep(&selection).is_ok();
                    let expected = model.keep(&selection).is_ok();
                    prop_assert_eq!(actual, expected);
                }
                Op::Remove { key_idx, explicit } => {
                    let key = keys[key_idx];
                    let actual = store.remove(key, explicit).is_ok();
                    let expected = model.remove(key, explicit).is_ok();
                    prop_assert_eq!(actual, expected);
                }
                Op::Reopen { new_budget } => {
                    drop(store);
                    let Ok(reopened) = OrderedCache::open(&path, new_budget) else {
                        return Err(TestCaseError::fail("reopen failed"));
                    };
                    store = reopened;
                    model.budget = new_budget;
                }
            }
        }

        // Final full-state verification across every key in the universe.
        for key in keys {
            let Ok(actual) = store.get(key) else {
                return Err(TestCaseError::fail("final get failed"));
            };
            prop_assert_eq!(actual.as_deref(), model.get(key));
        }
    }
}
