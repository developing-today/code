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
            crate::world::MAX_RECORDS,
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
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn zero_alloc_measure_matches_to_vec_length() {
        let sample = json!({"k": [1, 2, 3], "nested": {"ok": true, "msg": "hello"}});
        let expected = serde_json::to_vec(&sample).unwrap().len();
        let measured = measure_json_bytes(&sample).unwrap();
        assert_eq!(measured, expected);
    }

    #[test]
    fn rejects_out_of_order_without_mutating_record_count() {
        let mut budget = RecordsBudget::default();
        assert_eq!(budget.record_count(), 0);
        assert_eq!(budget.remaining(), crate::world::MAX_RECORDS);
        assert_eq!(budget.last_key(), None);

        budget.validate_record("b", &json!(1)).unwrap();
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
        budget.validate_record("c", &json!(4)).unwrap();
        assert_eq!(budget.record_count(), 2);
        assert_eq!(budget.remaining(), crate::world::MAX_RECORDS - 2);
        assert_eq!(budget.last_key(), Some("c"));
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
