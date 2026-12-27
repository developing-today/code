//! Property-based integration tests for `id_worlds::world::{EventPage, hex_encode, publish_records}`
//! (`pkgs/id/crates/id-worlds/src/world/util.rs`).
//!
//! Verifies public encoding contracts, watch-channel change suppression on
//! equal records, and `EventPage` structural value semantics.

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::world::{EventPage, Records, hex_encode, publish_records};
use proptest::prelude::*;
use tokio::sync::watch;

fn arb_records() -> impl Strategy<Value = Records> {
    prop::collection::btree_map("[a-z][a-z0-9_]{0,12}", any::<i64>(), 0..=8).prop_map(|map| {
        map.into_iter()
            .map(|(k, v)| (k, serde_json::Value::from(v)))
            .collect::<BTreeMap<String, serde_json::Value>>()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `hex_encode` produces exact 2x-length lowercase ASCII hex matching
    /// nibble-by-nibble byte formatting.
    #[test]
    fn hex_encode_length_alphabet_and_byte_oracle(bytes in prop::collection::vec(any::<u8>(), 0..=128)) {
        let encoded = hex_encode(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert!(
            encoded
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );

        let mut expected = String::with_capacity(bytes.len() * 2);
        for &byte in &bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut expected, "{byte:02x}");
        }
        prop_assert_eq!(encoded, expected);
    }

    /// `hex_encode` is injective: distinct byte slices never collide.
    #[test]
    fn hex_encode_is_injective(
        left in prop::collection::vec(any::<u8>(), 0..=64),
        right in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assert_eq!(left == right, hex_encode(&left) == hex_encode(&right));
    }

    /// `publish_records` suppresses watch notifications (and retains the prior
    /// sequence) when the new `Records` map equals the current one, and always
    /// notifies and updates `(sequence, records)` when the map differs.
    #[test]
    fn publish_records_notifies_iff_records_changed(
        init_seq in any::<u64>(),
        next_seq in any::<u64>(),
        init_records in arb_records(),
        next_records in arb_records(),
    ) {
        let (tx, mut rx) = watch::channel((init_seq, Arc::new(init_records.clone())));
        // Clear initial unseen state so `has_changed()` starts false.
        let _ = rx.borrow_and_update();
        let initial_changed = rx
            .has_changed()
            .map_err(|err| TestCaseError::fail(format!("has_changed before publish: {err}")))?;
        prop_assert!(!initial_changed);

        publish_records(&tx, next_seq, next_records.clone());

        let changed = rx
            .has_changed()
            .map_err(|err| TestCaseError::fail(format!("has_changed after publish: {err}")))?;
        let records_differ = init_records != next_records;
        prop_assert_eq!(changed, records_differ);

        let current = rx.borrow_and_update().clone();
        if records_differ {
            prop_assert_eq!(current.0, next_seq);
            prop_assert_eq!(&*current.1, &next_records);
        } else {
            prop_assert_eq!(current.0, init_seq);
            prop_assert_eq!(&*current.1, &init_records);
        }
    }

    /// Publishing an arbitrary sequence of `(sequence, Records)` updates yields
    /// the exact final distinct `Records` and the sequence of the first update
    /// that transitioned into that final map.
    #[test]
    fn publish_records_sequence_model(
        steps in prop::collection::vec((any::<u64>(), arb_records()), 1..=16),
    ) {
        let mut model_seq = 0_u64;
        let mut model_records = Records::new();
        let (tx, mut rx) = watch::channel((model_seq, Arc::new(model_records.clone())));
        let _ = rx.borrow_and_update();

        for (seq, rec) in steps {
            publish_records(&tx, seq, rec.clone());
            let expected_change = model_records != rec;
            if expected_change {
                model_seq = seq;
                model_records = rec;
            }
            let observed_change = rx
                .has_changed()
                .map_err(|err| TestCaseError::fail(format!("has_changed in loop: {err}")))?;
            prop_assert_eq!(observed_change, expected_change);
            let snapshot = rx.borrow_and_update().clone();
            prop_assert_eq!(snapshot.0, model_seq);
            prop_assert_eq!(&*snapshot.1, &model_records);
        }
    }

    /// `EventPage` preserves structural equality and clone fidelity across
    /// arbitrary cursor metadata.
    #[test]
    fn event_page_clone_and_equality_invariants(
        current_sequence in any::<u64>(),
        oldest_retained_sequence in any::<u64>(),
        needs_snapshot in any::<bool>(),
    ) {
        let page = EventPage {
            current_sequence,
            oldest_retained_sequence,
            needs_snapshot,
            events: Vec::new(),
        };
        let cloned = page.clone();
        prop_assert_eq!(&page, &cloned);
        prop_assert_eq!(cloned.current_sequence, current_sequence);
        prop_assert_eq!(cloned.oldest_retained_sequence, oldest_retained_sequence);
        prop_assert_eq!(cloned.needs_snapshot, needs_snapshot);

        let flipped = EventPage {
            needs_snapshot: !needs_snapshot,
            ..page.clone()
        };
        prop_assert_ne!(page, flipped);
    }
}
