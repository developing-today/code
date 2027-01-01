//! Property-based and boundary integration tests for the public API
//! re-exported by `world::util` (`EventPage`, `hex_encode`, `publish_records`).
//!
//! Run `082849` (`Refs #20785`). Produced statically without a local Rust
//! toolchain (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::world::{EventPage, Records, hex_encode, publish_records};
use proptest::prelude::*;
use serde_json::json;
use tokio::sync::watch;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `hex_encode` returns strictly lowercase ASCII hex of length `2 * bytes.len()`
    /// and is injective across distinct byte slices.
    #[test]
    fn prop_hex_encode_lowercase_length_and_injective(
        a in prop::collection::vec(any::<u8>(), 0..=128),
        b in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let enc_a = hex_encode(&a);
        let enc_b = hex_encode(&b);
        prop_assert_eq!(enc_a.len(), a.len().saturating_mul(2));
        prop_assert!(
            enc_a
                .bytes()
                .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch)),
            "hex_encode must emit only lowercase ASCII hex digits: {enc_a}"
        );
        prop_assert_eq!(enc_a == enc_b, a == b);
    }

    /// `publish_records` suppresses watch notifications when the `Records` map
    /// is equal to the current snapshot, and notifies with the updated sequence
    /// when it differs.
    #[test]
    fn prop_publish_records_notifies_only_on_change(
        seq1 in any::<u64>(),
        seq2 in any::<u64>(),
        key in "[a-z][a-z0-9_]{0,16}",
        val1 in any::<i64>(),
        val2 in any::<i64>(),
    ) {
        let mut r1: Records = BTreeMap::new();
        r1.insert(key.clone(), json!(val1));
        let (tx, rx) = watch::channel((seq1, Arc::new(r1.clone())));

        // Identical map must never mark the watch channel changed, even if seq differs.
        publish_records(&tx, seq2, r1.clone());
        prop_assert!(!rx.has_changed().unwrap());
        prop_assert_eq!(rx.borrow().0, seq1);

        let mut r2: Records = BTreeMap::new();
        r2.insert(key, json!(val2));
        publish_records(&tx, seq2, r2.clone());
        if val1 == val2 {
            prop_assert!(!rx.has_changed().unwrap());
            prop_assert_eq!(rx.borrow().0, seq1);
        } else {
            prop_assert!(rx.has_changed().unwrap());
            let borrowed = rx.borrow();
            prop_assert_eq!(borrowed.0, seq2);
            prop_assert_eq!(&*borrowed.1, &r2);
        }
    }

    /// `EventPage` preserves field values across `Clone`, satisfies `Eq`, and
    /// formats cleanly via `Debug`.
    #[test]
    fn prop_event_page_clone_eq_and_debug(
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
        let dbg = format!("{page:?}");
        prop_assert!(dbg.contains("EventPage"), "unexpected Debug output: {dbg}");
        prop_assert!(
            dbg.contains(&format!("needs_snapshot: {needs_snapshot}")),
            "Debug output missing needs_snapshot: {dbg}"
        );
    }
}

#[test]
fn boundary_hex_encode_empty_and_all_bytes() {
    assert_eq!(hex_encode(&[]), "");
    let all_bytes: Vec<u8> = (0_u8..=255_u8).collect();
    let encoded = hex_encode(&all_bytes);
    assert_eq!(encoded.len(), 512);
    assert!(encoded.starts_with("00010203"));
    assert!(encoded.ends_with("fcfdfeff"));
    assert!(
        encoded
            .bytes()
            .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
    );
}

#[test]
fn boundary_publish_records_repeated_equal_then_distinct() {
    let mut initial: Records = BTreeMap::new();
    initial.insert("counter".to_owned(), json!(0));
    let (tx, mut rx) = watch::channel((1_u64, Arc::new(initial.clone())));

    for seq in 2_u64..=5_u64 {
        publish_records(&tx, seq, initial.clone());
        assert!(!rx.has_changed().unwrap());
    }

    let mut updated = initial;
    updated.insert("added".to_owned(), json!(true));
    publish_records(&tx, 6, updated.clone());
    assert!(rx.has_changed().unwrap());
    let (seq, recs) = rx.borrow_and_update().clone();
    assert_eq!(seq, 6);
    assert_eq!(&*recs, &updated);
}
