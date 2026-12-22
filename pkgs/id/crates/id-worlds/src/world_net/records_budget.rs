//! Client-side validation of a plain records query.
//!
//! Split from [`super`] (#12671) to keep `world_net` under the
//! production line limit.

use anyhow::{Context, Result};

/// Budget for validating records returned by a plain records query.
/// Enforces the same caps as `parse_records` and `read_records`.
#[derive(Debug, Default)]
pub(super) struct RecordsBudget {
    record_count: usize,
    last_key: Option<String>,
}

impl RecordsBudget {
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

        // Check value size
        let value_bytes = serde_json::to_vec(value)
            .context("measure record value")?
            .len();
        anyhow::ensure!(
            value_bytes <= crate::world::MAX_RECORD_VALUE_BYTES,
            "record {key:?} is {value_bytes} bytes; the limit is {} bytes",
            crate::world::MAX_RECORD_VALUE_BYTES
        );

        // Check total count (commit state only after all checks pass)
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
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    #[test]
    fn out_of_order_error_does_not_mutate_record_count() {
        let mut budget = RecordsBudget::default();
        budget.validate_record("b", &json!(1)).unwrap();
        assert_eq!(budget.record_count, 1);
        assert_eq!(budget.last_key.as_deref(), Some("b"));

        assert!(budget.validate_record("a", &json!(2)).is_err());
        assert!(budget.validate_record("b", &json!(3)).is_err());
        assert_eq!(budget.record_count, 1);
        assert_eq!(budget.last_key.as_deref(), Some("b"));

        budget.validate_record("c", &json!(4)).unwrap();
        assert_eq!(budget.record_count, 2);
        assert_eq!(budget.last_key.as_deref(), Some("c"));
    }

    #[test]
    fn count_cap_error_does_not_mutate_record_count() {
        let mut budget = RecordsBudget {
            record_count: crate::world::MAX_RECORDS,
            last_key: Some("a".to_owned()),
        };
        assert!(budget.validate_record("b", &json!(1)).is_err());
        assert_eq!(budget.record_count, crate::world::MAX_RECORDS);
        assert_eq!(budget.last_key.as_deref(), Some("a"));
    }

    fn valid_key_strategy() -> impl Strategy<Value = String> {
        "[ -~]{1,32}"
    }

    proptest! {
        #[test]
        fn prop_valid_ascending_records_accepted(
            keys in proptest::collection::btree_set(valid_key_strategy(), 0..32),
            val in any::<i64>(),
        ) {
            let mut budget = RecordsBudget::default();
            let v = json!(val);
            for k in &keys {
                prop_assert!(budget.validate_record(k, &v).is_ok());
            }
            prop_assert_eq!(budget.record_count, keys.len());
            prop_assert_eq!(budget.last_key.as_deref(), keys.iter().next_back().map(String::as_str));
        }

        #[test]
        fn prop_empty_or_oversized_key_rejected_atomically(
            extra in 1_usize..=32,
        ) {
            let mut budget = RecordsBudget::default();
            prop_assert!(budget.validate_record("", &json!(null)).is_err());
            prop_assert_eq!(budget.record_count, 0);
            prop_assert!(budget.last_key.is_none());

            let long_key = "a".repeat(crate::world::MAX_RECORD_KEY_BYTES + extra);
            prop_assert!(budget.validate_record(&long_key, &json!(null)).is_err());
            prop_assert_eq!(budget.record_count, 0);
            prop_assert!(budget.last_key.is_none());
        }

        #[test]
        fn prop_control_char_key_rejected_atomically(
            prefix in "[a-z]{0,8}",
            ctrl in prop_oneof![0_u8..=0x1f_u8, Just(0x7f_u8)],
            suffix in "[a-z]{0,8}",
        ) {
            let key = format!("{prefix}{}{suffix}", ctrl as char);
            let mut budget = RecordsBudget::default();
            prop_assert!(budget.validate_record(&key, &json!(true)).is_err());
            prop_assert_eq!(budget.record_count, 0);
            prop_assert!(budget.last_key.is_none());
        }

        #[test]
        fn prop_oversized_value_rejected_atomically(extra in 1_usize..=64) {
            let mut budget = RecordsBudget::default();
            let big = serde_json::Value::String("x".repeat(crate::world::MAX_RECORD_VALUE_BYTES + extra));
            prop_assert!(budget.validate_record("k", &big).is_err());
            prop_assert_eq!(budget.record_count, 0);
            prop_assert!(budget.last_key.is_none());
        }

        #[test]
        fn prop_non_ascending_key_rejected_atomically(
            a in valid_key_strategy(),
            b in valid_key_strategy(),
        ) {
            let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
            let mut budget = RecordsBudget::default();
            budget.validate_record(&hi, &json!(1)).unwrap();
            prop_assert!(budget.validate_record(&lo, &json!(2)).is_err());
            prop_assert_eq!(budget.record_count, 1);
            prop_assert_eq!(budget.last_key.as_deref(), Some(hi.as_str()));
        }

        #[test]
        fn prop_valid_keys_at_max_length_accepted(
            ch in b'a'..=b'z',
        ) {
            let mut seen = BTreeSet::new();
            let key = (ch as char).to_string().repeat(crate::world::MAX_RECORD_KEY_BYTES);
            seen.insert(key.clone());
            let mut budget = RecordsBudget::default();
            prop_assert!(budget.validate_record(&key, &json!({})).is_ok());
            prop_assert_eq!(budget.record_count, seen.len());
            prop_assert_eq!(budget.last_key.as_deref(), Some(key.as_str()));
        }
    }
}
