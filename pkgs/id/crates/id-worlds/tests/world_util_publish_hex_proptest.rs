//! Property-based tests for `world::util` public exports (`hex_encode` and `publish_records`).

use std::sync::Arc;

use id_worlds::world::{Records, hex_encode, publish_records};
use proptest::prelude::*;
use tokio::sync::watch;

fn record_key() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_/-]{1,20}"
}

fn arb_records() -> impl Strategy<Value = Records> {
    prop::collection::btree_map(record_key(), any::<i64>(), 0..10).prop_map(|map| {
        map.into_iter()
            .map(|(k, v)| (k, serde_json::json!(v)))
            .collect()
    })
}

proptest! {
    #[test]
    fn hex_encode_produces_exact_lowercase_hex_and_is_injective(
        bytes_a in prop::collection::vec(any::<u8>(), 0..128),
        bytes_b in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let enc_a = hex_encode(&bytes_a);
        let enc_b = hex_encode(&bytes_b);

        prop_assert_eq!(enc_a.len(), bytes_a.len().saturating_mul(2));
        prop_assert!(enc_a
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(enc_a == enc_b, bytes_a == bytes_b);
    }

    #[test]
    fn publish_records_suppresses_identical_updates_and_emits_changes(
        initial in arb_records(),
        next in arb_records(),
        seq1 in 0_u64..100_000,
        seq2 in 0_u64..100_000,
        seq3 in 0_u64..100_000,
    ) {
        let (tx, mut rx) = watch::channel((seq1, Arc::new(initial.clone())));

        // Publishing identical records must not mark the watch channel as changed
        // and must preserve the original sequence number.
        publish_records(&tx, seq2, initial.clone());
        let changed_same = rx.has_changed();
        prop_assert!(changed_same.is_ok());
        if let Ok(is_changed) = changed_same {
            prop_assert!(!is_changed);
        }
        {
            let borrowed = rx.borrow();
            prop_assert_eq!(borrowed.0, seq1);
            prop_assert_eq!(&*borrowed.1, &initial);
        }

        // Publishing a distinct records map must notify the receiver and update
        // both sequence and value; publishing an equal map must stay quiet.
        publish_records(&tx, seq3, next.clone());
        let changed_next = rx.has_changed();
        prop_assert!(changed_next.is_ok());
        if let Ok(is_changed) = changed_next {
            prop_assert_eq!(is_changed, next != initial);
        }
        let borrowed = rx.borrow_and_update();
        if next != initial {
            prop_assert_eq!(borrowed.0, seq3);
            prop_assert_eq!(&*borrowed.1, &next);
        } else {
            prop_assert_eq!(borrowed.0, seq1);
            prop_assert_eq!(&*borrowed.1, &initial);
        }
    }
}
