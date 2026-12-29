//! Client-side validation of a plain records query.
//!
//! Split from [`super`] (#12671) to keep `world_net` under the
//! production line limit.

use std::io;

use anyhow::{Context, Result};

/// Zero-allocation [`io::Write`] sink that counts serialized bytes without
/// buffering the JSON payload on the heap.
struct CountingWriter {
    bytes: usize,
}

impl io::Write for CountingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(buf.len())
            .ok_or_else(|| io::Error::other("serialized record byte count overflow"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn measure_json_bytes(value: &serde_json::Value) -> Result<usize> {
    let mut counter = CountingWriter { bytes: 0 };
    serde_json::to_writer(&mut counter, value).context("measure record value")?;
    Ok(counter.bytes)
}

/// Budget for validating records returned by a plain records query.
/// Enforces the same caps as `parse_records` and `read_records`.
#[derive(Debug, Default)]
pub(super) struct RecordsBudget {
    record_count: usize,
    last_key: Option<String>,
}

impl RecordsBudget {
    /// Number of valid records accepted so far.
    #[must_use]
    pub(super) const fn record_count(&self) -> usize {
        self.record_count
    }

    /// Remaining record slots before hitting [`crate::world::MAX_RECORDS`].
    #[must_use]
    pub(super) const fn remaining(&self) -> usize {
        crate::world::MAX_RECORDS.saturating_sub(self.record_count)
    }

    /// Most recently accepted record key, if any.
    #[must_use]
    pub(super) fn last_key(&self) -> Option<&str> {
        self.last_key.as_deref()
    }

    pub(super) fn validate_record(&mut self, key: &str, value: &serde_json::Value) -> Result<()> {
        // Check key length and non-empty
        anyhow::ensure!(
            !key.is_empty() && key.len() <= crate::world::MAX_RECORD_KEY_BYTES,
            "record key must be 1..={} bytes",
            crate::world::MAX_RECORD_KEY_BYTES
        );

        // Check for control characters
        anyhow::ensure!(
            !key.chars().any(char::is_control),
            "record key {key:?} contains a control character"
        );

        // Check value size without allocating a temporary Vec<u8>
        let value_bytes = measure_json_bytes(value)?;
        anyhow::ensure!(
            value_bytes <= crate::world::MAX_RECORD_VALUE_BYTES,
            "record {key:?} is {value_bytes} bytes; the limit is {} bytes",
            crate::world::MAX_RECORD_VALUE_BYTES
        );

        // Check total count before mutating budget state
        let next_count = self
            .record_count
            .checked_add(1)
            .context("record count overflow")?;
        anyhow::ensure!(
            next_count <= crate::world::MAX_RECORDS,
            "records query contains more than {} records; the limit is {}",
            next_count,
            crate::world::MAX_RECORDS
        );

        // Check ordering: keys must be strictly ascending
        if let Some(last) = &self.last_key {
            anyhow::ensure!(
                key > last.as_str(),
                "records are out of order: key {key:?} <= last key {last:?}"
            );
        }

        self.record_count = next_count;
        self.last_key = Some(key.to_owned());
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    use super::*;

    fn valid_key() -> impl Strategy<Value = String> {
        "[a-z0-9_./-]{1,32}"
    }

    proptest! {
        #[test]
        fn strictly_ascending_valid_keys_advance_budget(
            keys in prop::collection::btree_set(valid_key(), 1..=24),
        ) {
            let mut budget = RecordsBudget::default();
            for (idx, key) in keys.iter().enumerate() {
                let value = serde_json::json!({ "idx": idx });
                prop_assert!(budget.validate_record(key, &value).is_ok());
            }
            prop_assert_eq!(budget.record_count, keys.len());
            prop_assert_eq!(
                budget.last_key.as_deref(),
                keys.iter().next_back().map(String::as_str)
            );
        }

        #[test]
        fn non_ascending_key_rejected_without_mutating_state(
            first in valid_key(),
            second in valid_key(),
        ) {
            let (hi, lo) = if first >= second {
                (first, second)
            } else {
                (second, first)
            };
            let mut budget = RecordsBudget::default();
            prop_assert!(budget.validate_record(&hi, &serde_json::Value::Null).is_ok());
            prop_assert!(budget.validate_record(&lo, &serde_json::Value::Null).is_err());
            prop_assert_eq!(budget.record_count, 1);
            prop_assert_eq!(budget.last_key.as_deref(), Some(hi.as_str()));
        }

        #[test]
        fn control_char_keys_rejected_atomically(
            prefix in "[a-z0-9]{0,8}",
            ctrl in prop_oneof![(0u8..0x20u8), Just(0x7fu8)],
            suffix in "[a-z0-9]{0,8}",
        ) {
            let bad_key = format!("{prefix}{}{suffix}", ctrl as char);
            let mut budget = RecordsBudget::default();
            prop_assert!(budget.validate_record(&bad_key, &serde_json::Value::Null).is_err());
            prop_assert_eq!(budget.record_count, 0);
            prop_assert!(budget.last_key.is_none());
        }

        #[test]
        fn key_length_and_value_size_bounds_enforced_atomically(
            extra in 1usize..=64usize,
        ) {
            let mut budget = RecordsBudget::default();
            prop_assert!(budget.validate_record("", &serde_json::Value::Null).is_err());
            let long_key = "k".repeat(crate::world::MAX_RECORD_KEY_BYTES.saturating_add(extra));
            prop_assert!(budget.validate_record(&long_key, &serde_json::Value::Null).is_err());
            let oversized_val = serde_json::Value::String(
                "v".repeat(crate::world::MAX_RECORD_VALUE_BYTES.saturating_add(extra)),
            );
            prop_assert!(budget.validate_record("ok", &oversized_val).is_err());
            prop_assert_eq!(budget.record_count, 0);
            prop_assert!(budget.last_key.is_none());
        }

        #[test]
        fn max_records_limit_rejected_atomically(
            suffix in "[b-z]{1,8}",
        ) {
            let mut budget = RecordsBudget {
                record_count: crate::world::MAX_RECORDS,
                last_key: Some("a".to_owned()),
            };
            prop_assert!(budget.validate_record(&suffix, &serde_json::Value::Null).is_err());
            prop_assert_eq!(budget.record_count, crate::world::MAX_RECORDS);
            prop_assert_eq!(budget.last_key.as_deref(), Some("a"));
        }
    }
}

mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn zero_alloc_measure_matches_to_vec_length() -> Result<()> {
        let sample = json!({"k": [1, 2, 3], "nested": {"ok": true, "msg": "hello"}});
        let expected = serde_json::to_vec(&sample)?.len();
        let measured = measure_json_bytes(&sample)?;
        assert_eq!(measured, expected);
        Ok(())
    }

    #[test]
    fn rejects_out_of_order_without_mutating_record_count() -> Result<()> {
        let mut budget = RecordsBudget::default();
        assert_eq!(budget.record_count(), 0);
        assert_eq!(budget.remaining(), crate::world::MAX_RECORDS);
        assert_eq!(budget.last_key(), None);

        budget.validate_record("b", &json!(1))?;
        assert_eq!(budget.record_count(), 1);
        assert_eq!(budget.last_key(), Some("b"));

        // Out-of-order key must fail without advancing record_count or last_key.
        assert!(budget.validate_record("a", &json!(2)).is_err());
        assert_eq!(budget.record_count(), 1);
        assert_eq!(budget.last_key(), Some("b"));

        // Duplicate key must also fail without advancing state.
        assert!(budget.validate_record("b", &json!(3)).is_err());
        assert_eq!(budget.record_count(), 1);

        // Strictly greater key succeeds.
        budget.validate_record("c", &json!(4))?;
        assert_eq!(budget.record_count(), 2);
        assert_eq!(budget.remaining(), crate::world::MAX_RECORDS - 2);
        assert_eq!(budget.last_key(), Some("c"));
        Ok(())
    }

    #[test]
    fn rejects_empty_control_and_oversized_records() {
        let mut budget = RecordsBudget::default();
        assert!(budget.validate_record("", &json!(1)).is_err());
        assert!(budget.validate_record("bad\nkey", &json!(1)).is_err());
        let huge = json!("x".repeat(crate::world::MAX_RECORD_VALUE_BYTES + 1));
        assert!(budget.validate_record("a", &huge).is_err());
        assert_eq!(budget.record_count(), 0);
    }
}
