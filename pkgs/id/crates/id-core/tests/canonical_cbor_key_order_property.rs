//! Property coverage for canonical CBOR map-key ordering.
//!
//! Oracle: accepted maps re-encode to the exact canonical input, and every
//! decoded map key's canonical bytes are strictly increasing.

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use proptest::prelude::*;
use std::collections::BTreeSet;

proptest! {
    #[test]
    fn decoded_integer_map_keys_remain_strictly_canonical(
        generated_keys in proptest::collection::vec(any::<u8>(), 0..64)
    ) {
        let mut seen = BTreeSet::new();
        let unique_keys: Vec<u8> = generated_keys
            .into_iter()
            .filter(|key| seen.insert(*key))
            .collect();
        let value = Value::Map(
            unique_keys
                .into_iter()
                .map(|key| (Value::UInt(u64::from(key)), Value::UInt(u64::from(key))))
                .collect(),
        );

        let encoded = encode_canonical(&value).unwrap();
        let decoded = decode_canonical(&encoded).unwrap();
        prop_assert_eq!(encode_canonical(&decoded).unwrap(), encoded);

        let Value::Map(entries) = decoded else {
            prop_assert!(false, "map encoding decoded to a non-map value");
            return Ok(());
        };
        let mut previous: Option<Vec<u8>> = None;
        for (key, _) in entries {
            let key_bytes = encode_canonical(&key).unwrap();
            if let Some(previous) = &previous {
                prop_assert!(previous < &key_bytes, "decoded map keys are not strictly ordered");
            }
            previous = Some(key_bytes);
        }
    }
}
