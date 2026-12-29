//! Checked JSON decode for peer input (#8794, contract in
//! `id_core::json_unique`).
//!
//! Every frame or body this crate receives from a peer and then checks,
//! stores, forwards or acts on is a gate, so a duplicated object key is a
//! parse error rather than a last-wins collapse. The lossless form the
//! contract prescribes, through
//! [`id_core::json_unique::from_slice_without_duplicate_keys`]: validate the
//! original bytes, discard the validated value, and run the typed decode over
//! the same bytes, so nothing the typed decode used to accept (full-width
//! integers included) is lost.

use anyhow::Result;
use serde::de::DeserializeOwned;

use id_core::json_unique::from_slice_without_duplicate_keys;

/// Decodes peer-supplied JSON into `T`, refusing any duplicated object key at
/// any depth. The error names the repeated key.
pub(crate) fn from_slice_unique<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(from_slice_without_duplicate_keys(bytes)?)
}

/// Test support: `json` (an object) with its first key written twice, and
/// that key, so each gate's regression test can feed a real body of its own
/// type with one duplicated key.
#[cfg(test)]
#[allow(clippy::expect_used)]
pub(crate) fn with_duplicated_first_key(json: &[u8]) -> (Vec<u8>, String) {
    let value: serde_json::Value = serde_json::from_slice(json).expect("test JSON parses");
    let (key, first) = value
        .as_object()
        .and_then(|object| object.iter().next())
        .expect("test JSON is a non-empty object");
    let mut out = format!("{{{}:{},", serde_json::Value::from(key.as_str()), first).into_bytes();
    out.extend_from_slice(&json[1..]);
    (out, key.clone())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::from_slice_unique;

    #[derive(Debug, PartialEq, Eq, serde::Deserialize)]
    struct Wide {
        id: String,
        amount: u128,
    }

    #[test]
    fn a_duplicated_key_is_refused_by_name_at_any_depth() {
        let top = from_slice_unique::<serde_json::Value>(br#"{"a":1,"a":2}"#).unwrap_err();
        assert!(format!("{top:#}").contains(r#""a""#), "{top:#}");
        let nested =
            from_slice_unique::<serde_json::Value>(br#"{"outer":{"b":1,"b":2}}"#).unwrap_err();
        assert!(format!("{nested:#}").contains(r#""b""#), "{nested:#}");
    }

    #[test]
    fn full_width_integers_still_decode() {
        let wide: Wide =
            from_slice_unique(br#"{"id":"x","amount":340282366920938463463374607431768211455}"#)
                .unwrap();
        assert_eq!(wide.amount, u128::MAX);
    }

    #[test]
    fn invalid_utf8_is_refused() {
        assert!(from_slice_unique::<serde_json::Value>(b"\"\xff\"").is_err());
    }

    mod proptests {
        use super::super::{from_slice_unique, with_duplicated_first_key};
        use proptest::prelude::*;

        #[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct BoundaryPayload {
            label: String,
            u64_val: u64,
            i64_val: i64,
            u128_val: u128,
        }

        proptest! {
            /// Unique-key JSON objects round-trip losslessly through
            /// `from_slice_unique`, including full-width integer boundaries.
            #[test]
            fn unique_keys_and_boundary_integers_round_trip(
                label in "[a-zA-Z0-9_-]{0,32}",
                u64_val in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
                i64_val in prop_oneof![Just(i64::MIN), Just(0_i64), Just(i64::MAX), any::<i64>()],
                u128_val in prop_oneof![Just(0_u128), Just(u128::MAX), any::<u128>()],
            ) {
                let original = BoundaryPayload {
                    label,
                    u64_val,
                    i64_val,
                    u128_val,
                };
                let bytes = serde_json::to_vec(&original).unwrap();
                let decoded: BoundaryPayload = from_slice_unique(&bytes).unwrap();
                prop_assert_eq!(decoded, original);

                // Duplicating the first key must always be refused and name that key.
                let (dup_bytes, key) = with_duplicated_first_key(&bytes);
                let err = from_slice_unique::<BoundaryPayload>(&dup_bytes).unwrap_err();
                let rendered = format!("{err:#}");
                prop_assert!(rendered.contains(&key), "error did not name key {key:?}: {rendered}");
            }

            /// Any duplicated key at top-level or nested object depth is refused
            /// by name, while distinct keys decode cleanly.
            #[test]
            fn duplicate_keys_rejected_at_top_and_nested_depth(
                key in "[a-z][a-z0-9_]{0,15}",
                outer in "[a-z][a-z0-9_]{0,15}",
                v1 in any::<i64>(),
                v2 in any::<i64>(),
            ) {
                let top_json = format!(r#"{{"{key}":{v1},"{key}":{v2}}}"#);
                let top_err = from_slice_unique::<serde_json::Value>(top_json.as_bytes()).unwrap_err();
                let top_rendered = format!("{top_err:#}");
                prop_assert!(top_rendered.contains(&key), "top-level duplicate key was not named in the error");

                let nested_json = format!(r#"{{"{outer}":{{"{key}":{v1},"{key}":{v2}}}}}"#);
                let nested_err =
                    from_slice_unique::<serde_json::Value>(nested_json.as_bytes()).unwrap_err();
                let nested_rendered = format!("{nested_err:#}");
                prop_assert!(nested_rendered.contains(&key), "nested duplicate key was not named in the error");
            }

            /// Invalid UTF-8 sequences inside JSON byte slices are always refused.
            #[test]
            fn invalid_utf8_bytes_are_always_rejected(
                prefix in "[a-z]{0,8}",
                bad_byte in 0x80_u8..=0xFF_u8,
            ) {
                let mut raw = format!(r#"{{"k":"{prefix}"#).into_bytes();
                raw.push(bad_byte);
                raw.extend_from_slice(br#""}"#);
                prop_assert!(from_slice_unique::<serde_json::Value>(&raw).is_err());
            }
        }
    }
}
