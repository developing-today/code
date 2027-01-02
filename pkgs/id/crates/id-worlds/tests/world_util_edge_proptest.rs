//! Edge property-based tests for `id_worlds::world::util`.

use std::sync::Arc;

use id_worlds::world::{EventPage, Records, hex_encode, publish_records};
use id_worlds::world_session::{decode_hex, encode_hex};
use proptest::prelude::*;
use serde_json::json;
use tokio::sync::watch;

fn record_key_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_.-]{1,20}"
}

proptest! {
    #[test]
    fn hex_encode_matches_session_hex_and_concatenates_homomorphically(
        left in proptest::collection::vec(any::<u8>(), 0..=256),
        right in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        let enc_left = hex_encode(&left);
        let enc_right = hex_encode(&right);

        prop_assert_eq!(enc_left.len(), left.len().saturating_mul(2));
        prop_assert!(
            enc_left
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        let session_enc_left = encode_hex(&left);
        prop_assert_eq!(enc_left.as_str(), session_enc_left.as_str());
        prop_assert_eq!(decode_hex(&enc_left), Some(left.clone()));

        let mut combined = Vec::with_capacity(left.len().saturating_add(right.len()));
        combined.extend_from_slice(&left);
        combined.extend_from_slice(&right);

        let expected = format!("{enc_left}{enc_right}");
        prop_assert_eq!(hex_encode(&combined), expected);
    }

    #[test]
    fn publish_records_deduplicates_identical_snapshots_and_notifies_on_change(
        key_a in record_key_strategy(),
        key_b in record_key_strategy(),
        val_a in any::<i64>(),
        val_b in any::<i64>(),
        seq_1 in 1_u64..1000_u64,
        seq_2 in 1000_u64..2000_u64,
        seq_3 in 2000_u64..3000_u64,
    ) {
        prop_assume!(key_a != key_b || val_a != val_b);

        let mut initial = Records::new();
        initial.insert(key_a.clone(), json!(val_a));

        let (tx, mut rx) = watch::channel((seq_1, Arc::new(initial.clone())));

        // Publishing identical records with a newer sequence must NOT notify.
        publish_records(&tx, seq_2, initial.clone());
        prop_assert_eq!(rx.has_changed().ok(), Some(false));
        {
            let borrowed = rx.borrow();
            prop_assert_eq!(borrowed.0, seq_1);
            prop_assert_eq!(&*borrowed.1, &initial);
        }

        // Publishing modified records must notify and advance sequence + payload.
        let mut updated = Records::new();
        updated.insert(key_b, json!(val_b));
        publish_records(&tx, seq_3, updated.clone());
        prop_assert_eq!(rx.has_changed().ok(), Some(true));
        {
            let borrowed = rx.borrow_and_update();
            prop_assert_eq!(borrowed.0, seq_3);
            prop_assert_eq!(&*borrowed.1, &updated);
        }

        // Re-publishing the same updated snapshot again does not re-trigger.
        publish_records(&tx, seq_3.saturating_add(1), updated);
        prop_assert_eq!(rx.has_changed().ok(), Some(false));
    }

    #[test]
    fn event_page_clone_equality_and_debug_invariants(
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
        prop_assert_eq!(page.clone(), cloned);
        prop_assert_eq!(page.current_sequence, current_sequence);
        prop_assert_eq!(page.oldest_retained_sequence, oldest_retained_sequence);
        prop_assert_eq!(page.needs_snapshot, needs_snapshot);
        prop_assert!(page.events.is_empty());
        let page_debug = format!("{page:?}");
        prop_assert!(!page_debug.is_empty());
    }
}
