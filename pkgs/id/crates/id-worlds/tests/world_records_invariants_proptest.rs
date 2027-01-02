//! Property-based invariants for `id_worlds::world_records` (Refs #20785).

use id_worlds::program_publish_state::RECORD_KEY_PREFIX;
use id_worlds::world::Records;
use id_worlds::world_records::program_publish_facts;
use proptest::prelude::*;
use serde_json::json;

const NON_PUBLISH_KEY_CHARS: &[u8; 39] = b"abcdefghijklmnopqrstuvwxyz0123456789_/-";

fn non_publish_key() -> impl Strategy<Value = String> {
    prop::collection::vec(0_u8..39, 1..25)
        .prop_map(|indices| {
            indices
                .into_iter()
                .map(|index| char::from(NON_PUBLISH_KEY_CHARS[usize::from(index)]))
                .collect::<String>()
        })
        .prop_filter("must not start with publish-state prefix", |k| {
            !k.starts_with(RECORD_KEY_PREFIX)
        })
}

proptest! {
    #[test]
    fn non_publish_records_yield_empty_facts(
        entries in prop::collection::btree_map(non_publish_key(), any::<i64>(), 0..16),
    ) {
        let mut records = Records::new();
        for (k, v) in entries {
            records.insert(k, json!(v));
        }
        let facts = program_publish_facts(&records);
        prop_assert!(facts.is_ok(), "non-publish keys must be ignored");
        if let Ok(facts) = facts {
            prop_assert!(facts.is_empty());
        }
    }

    #[test]
    fn malformed_publish_prefix_records_always_error(
        suffix in "[a-z0-9_-]{1,12}",
        bad_val in prop_oneof![
            Just(json!(null)),
            Just(json!(42)),
            Just(json!("not-a-fact")),
            Just(json!({})),
        ],
    ) {
        let mut records = Records::new();
        records.insert(format!("{RECORD_KEY_PREFIX}{suffix}"), bad_val);
        prop_assert!(program_publish_facts(&records).is_err());
    }
}
