//! Complementary property-based audit tests for `#8794` unique-key JSON gating
//! (`id_sync::checked_json::from_slice_unique`, backed by
//! [`id_core::json_unique::from_slice_without_duplicate_keys`]).
//!
//! Covers:
//! - [`Envelope`] unique-key JSON round-trip and duplicate-key refusal by name
//!   (including with leading whitespace).
//! - Unicode-escaped duplicate key detection (`"k"` vs `"\u006b"`).
//! - Array-of-objects duplicate-key refusal inside any element vs. allowed
//!   shared keys across distinct array elements.
//! - Trailing garbage and arbitrary prefix truncation rejection without panics.
//! - Lossless double-pass decoding of `u64`/`i64`/`u128` boundary integers and
//!   rejection of invalid UTF-8 bytes.
//!
//! Refs #8794, #4406.

use ed25519_dalek::SigningKey;
use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

fn lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BoundaryIntegers {
    u64_val: u64,
    i64_val: i64,
    u128_val: u128,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_envelope_unique_json_roundtrips_and_duplicated_field_is_refused_by_name(
        seed in any::<[u8; 32]>(),
        to in "[a-z0-9_-]{1,24}",
        audience in "[a-z0-9._-]{1,24}",
        at in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from_hex = lower_hex(&key.verifying_key().to_bytes());
        let env_res = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to,
            &audience,
            None,
            at,
        );
        prop_assert!(env_res.is_ok());

        if let Ok(env) = env_res {
            let encoded = serde_json::to_string(&env);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let decoded = from_slice_without_duplicate_keys::<Envelope>(json_str.as_bytes());
                prop_assert!(decoded.is_ok());
                if let Ok(parsed) = decoded {
                    prop_assert_eq!(parsed.id.as_str(), env.id.as_str());
                    prop_assert_eq!(parsed.at, at);
                    prop_assert!(parsed.verify().is_ok());
                }

                // Inject a duplicate `"at"` key with leading whitespace.
                if let Some(rest) = json_str.strip_prefix('{') {
                    let dup = format!("  {{\"at\":{at},{rest}");
                    let err_res = from_slice_without_duplicate_keys::<Envelope>(dup.as_bytes());
                    prop_assert!(err_res.is_err());
                    if let Err(err) = err_res {
                        let rendered = format!("{err:#}");
                        prop_assert!(rendered.contains("at"), "missing key name in error: {rendered}");
                    }
                }
            }
        }
    }

    #[test]
    fn prop_escaped_and_unescaped_equivalent_keys_are_refused_as_duplicates(
        first_byte in b'a'..=b'z',
        tail in "[a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let first_char = char::from(first_byte);
        let plain_key = format!("{first_char}{tail}");
        let escaped_key = format!("\\u{:04x}{tail}", first_byte);
        let payload = format!(r#"{{"{plain_key}":{v1},"{escaped_key}":{v2}}}"#);

        let err_res = from_slice_without_duplicate_keys::<serde_json::Value>(payload.as_bytes());
        prop_assert!(err_res.is_err());
        if let Err(err) = err_res {
            let rendered = format!("{err:#}");
            prop_assert!(
                rendered.contains(&plain_key),
                "escaped duplicate error did not name {plain_key:?}: {rendered}"
            );
        }
    }

    #[test]
    fn prop_array_of_objects_rejects_duplicate_key_inside_any_element(
        key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        v3 in any::<i64>(),
    ) {
        // Distinct objects in an array may share the same key name.
        let valid_array = format!(r#"[{{"{key}":{v1}}},{{"{key}":{v2}}}]"#);
        let ok_res = from_slice_without_duplicate_keys::<serde_json::Value>(valid_array.as_bytes());
        prop_assert!(ok_res.is_ok());

        // A duplicated key inside the second array element must be refused by name.
        let invalid_array = format!(r#"[{{"{key}":{v1}}},{{"{key}":{v2},"{key}":{v3}}}]"#);
        let err_res =
            from_slice_without_duplicate_keys::<serde_json::Value>(invalid_array.as_bytes());
        prop_assert!(err_res.is_err());
        if let Err(err) = err_res {
            let rendered = format!("{err:#}");
            prop_assert!(
                rendered.contains(&key),
                "array element duplicate error did not name {key:?}: {rendered}"
            );
        }
    }

    #[test]
    fn prop_trailing_garbage_and_truncated_json_are_always_rejected(
        key in "[a-z]{1,10}",
        val in any::<i64>(),
        trailing in "[a-zA-Z0-9{}]{1,8}",
    ) {
        let valid = format!(r#"{{"{key}":{val}}}"#);
        let bytes = valid.as_bytes();
        prop_assert!(from_slice_without_duplicate_keys::<serde_json::Value>(bytes).is_ok());

        let with_trailing = format!("{valid}{trailing}");
        prop_assert!(
            from_slice_without_duplicate_keys::<serde_json::Value>(with_trailing.as_bytes())
                .is_err()
        );

        for cut in 0..bytes.len() {
            if let Some(prefix) = bytes.get(..cut) {
                prop_assert!(
                    from_slice_without_duplicate_keys::<serde_json::Value>(prefix).is_err()
                );
            }
        }
    }

    #[test]
    fn prop_full_width_u64_and_i64_boundaries_survive_double_pass_decode(
        u64_val in prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX), any::<u64>()],
        i64_val in prop_oneof![Just(i64::MIN), Just(-1_i64), Just(0_i64), Just(i64::MAX), any::<i64>()],
        u128_val in prop_oneof![Just(0_u128), Just(u128::MAX), any::<u128>()],
        bad_utf8 in 0x80_u8..=0xFF_u8,
    ) {
        let original = BoundaryIntegers {
            u64_val,
            i64_val,
            u128_val,
        };
        let encoded = serde_json::to_vec(&original);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded = from_slice_without_duplicate_keys::<BoundaryIntegers>(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed, original);
            }
        }

        let mut bad = br#"{"k":""#.to_vec();
        bad.push(bad_utf8);
        bad.extend_from_slice(br#""}"#);
        prop_assert!(from_slice_without_duplicate_keys::<serde_json::Value>(&bad).is_err());
    }
}
