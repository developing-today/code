//! Cross-module property-based tests for `admission`, `checked_json`, and `hex` contracts
//! (Refs #2517, #4406, #8794, #10192, #17179, #17198).

#![expect(clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::artifact::is_friend_request_id;
use id_sync::bridge::body_hash_hex;
use proptest::prelude::*;

proptest! {
    #[test]
    fn admission_domain_constants_are_distinct_and_canonical(_unit in any::<u8>()) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    }

    #[test]
    fn checked_json_contract_rejects_duplicate_object_keys(
        key in "[a-z][a-z0-9_]{0,16}",
        val_a in any::<i64>(),
        val_b in any::<i64>(),
    ) {
        let valid_json = format!(r#"{{"{key}":{val_a}}}"#);
        let parsed: BTreeMap<String, i64> =
            from_slice_without_duplicate_keys(valid_json.as_bytes())
                .expect("unique-key JSON parses cleanly");
        prop_assert_eq!(parsed.get(&key).copied(), Some(val_a));

        let dup_json = format!(r#"{{"{key}":{val_a},"{key}":{val_b}}}"#);
        let dup_res: Result<BTreeMap<String, i64>, _> =
            from_slice_without_duplicate_keys(dup_json.as_bytes());
        prop_assert!(dup_res.is_err());
    }

    #[test]
    fn hex_encoding_via_body_hash_hex_is_canonical_lowercase_64(
        payload in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let encoded = body_hash_hex(&payload);
        prop_assert_eq!(encoded.len(), 64);
        prop_assert!(encoded.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(encoded, body_hash_hex(&payload));
    }

    #[test]
    fn friend_request_id_hex_gate_rejects_uppercase_signs_and_bad_lengths(
        raw in any::<[u8; 16]>(),
        bad_len in 0usize..31,
    ) {
        let mut lower = String::with_capacity(32);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(lower, "{b:02x}");
        }
        prop_assert!(is_friend_request_id(&lower));

        // Any uppercase hex letter must be rejected.
        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(!is_friend_request_id(&upper));
        }

        // Replacing first char with '+' (the #2517 from_str_radix pitfall) must be rejected.
        let mut plus_prefixed = String::with_capacity(32);
        plus_prefixed.push('+');
        plus_prefixed.push_str(&lower[1..]);
        prop_assert!(!is_friend_request_id(&plus_prefixed));

        // Truncated strings must be rejected.
        prop_assert!(!is_friend_request_id(&lower[..bad_len]));
    }
}
