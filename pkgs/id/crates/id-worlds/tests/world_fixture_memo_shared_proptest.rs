//! Property-based tests for `world_fixture` and `world_memo_shared`
//! (`id-worlds` audit wave 49, Refs #20785).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::world_fixture::{
    FIXTURE_VERSION, FixtureHeader, MAX_FIXTURE_BYTES, RecordSnapshot, decode, encode,
    first_divergence,
};
use id_worlds::world_memo::MemoValue;
use id_worlds::world_memo_shared::{shared_key, sign_value, value_result};
use proptest::prelude::*;

fn arb_hex_64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

proptest! {
    #[test]
    fn fixture_encode_decode_roundtrips_header(
        world_id in arb_world_id(),
        module_hash in prop::option::of(arb_hex_64()),
        current_sequence in 0u64..100_000,
        complete in any::<bool>(),
    ) {
        prop_assert_eq!(FIXTURE_VERSION, 1);
        prop_assert!(MAX_FIXTURE_BYTES > 0);

        let header = FixtureHeader {
            world_id,
            module_hash,
            current_sequence,
            complete,
            records: None,
        };
        let encoded = encode(&header, &[]);
        // Current production contract (world_fixture::check_window): an empty
        // event list decodes only when the history is partial or the head is
        // sequence 0 — a complete history at sequence >= 1 with no sequenced
        // events is refused at decode.
        if complete && current_sequence > 0 {
            prop_assert!(decode(&encoded).is_err());
        } else {
            let decoded = decode(&encoded)
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
            prop_assert_eq!(decoded.header, header);
            prop_assert!(decoded.events.is_empty());
        }
    }

    #[test]
    fn fixture_first_divergence_is_reflexive_and_detects_single_key_mutation(
        seq in 1u64..10_000,
        key in "[a-z][a-z0-9_]{0,12}",
        val_a in 0i64..10_000,
        val_b in 0i64..10_000,
    ) {
        let mut map_a = BTreeMap::new();
        map_a.insert(key.clone(), serde_json::json!(val_a));
        let snap_a = vec![RecordSnapshot {
            sequence: seq,
            records: map_a,
        }];
        prop_assert_eq!(first_divergence(&snap_a, &snap_a), None);

        let mut map_b = BTreeMap::new();
        map_b.insert(key.clone(), serde_json::json!(val_b));
        let snap_b = vec![RecordSnapshot {
            sequence: seq,
            records: map_b,
        }];
        if val_a == val_b {
            prop_assert_eq!(first_divergence(&snap_a, &snap_b), None);
        } else {
            let div = first_divergence(&snap_a, &snap_b)
                .ok_or_else(|| TestCaseError::fail("different snapshots must diverge"))?;
            prop_assert_eq!(div.sequence, seq);
            prop_assert_eq!(div.key, key);
            prop_assert_eq!(div.first, Some(serde_json::json!(val_a)));
            prop_assert_eq!(div.second, Some(serde_json::json!(val_b)));
        }
    }

    #[test]
    fn shared_memo_key_partitioning_and_signing_invariants(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        builder_bytes in any::<[u8; 32]>(),
        scope in "[a-z][a-z0-9_-]{1,16}",
        memo_key in arb_hex_64(),
        output in prop::collection::vec(any::<u8>(), 0..32),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        // Non-hex memo key fails closed.
        prop_assert!(shared_key(&secret_a, &scope, "not-a-hex-key").is_none());

        let k1 = shared_key(&secret_a, &scope, &memo_key)
            .ok_or_else(|| TestCaseError::fail("generated hex memo key must be valid"))?;
        let k2 = shared_key(&secret_a, &scope, &memo_key)
            .ok_or_else(|| TestCaseError::fail("same valid memo key must derive consistently"))?;
        prop_assert_eq!(&k1, &k2);
        prop_assert_eq!(k1.len(), 64);

        if secret_a != secret_b {
            let k_other = shared_key(&secret_b, &scope, &memo_key)
                .ok_or_else(|| TestCaseError::fail("generated hex memo key must be valid"))?;
            prop_assert_ne!(k1, k_other);
        }

        let value = MemoValue {
            output,
            next_snapshot,
        };
        let expected_res = value_result(&memo_key, &value)
            .ok_or_else(|| TestCaseError::fail("valid memo value must produce a result"))?;
        let key = SigningKey::from_bytes(&builder_bytes);
        let receipt = sign_value(&key, &memo_key, &value)
            .ok_or_else(|| TestCaseError::fail("valid memo value must produce a signature"))?;
        prop_assert_eq!(receipt.result, expected_res);
    }
}
