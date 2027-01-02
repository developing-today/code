//! Property-based tests for `id_sync::checked_json` (`id_core::json_unique`)
//! covering JSON whitespace invariance, special/empty object keys, and
//! truncated-input rejection (Refs #8794).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;
use serde_json::Value;

fn ws_pad(code: u8) -> &'static str {
    match code % 4 {
        0 => " ",
        1 => "\t",
        2 => "\n",
        _ => "\r\n",
    }
}

proptest! {
    #[test]
    fn json_whitespace_padding_preserves_decode_and_still_rejects_duplicates(
        key_a in "[a-z][a-z0-9_]{0,12}",
        key_b in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        w0 in any::<u8>(),
        w1 in any::<u8>(),
        w2 in any::<u8>(),
    ) {
        prop_assume!(key_a != key_b);
        let p0 = ws_pad(w0);
        let p1 = ws_pad(w1);
        let p2 = ws_pad(w2);

        let compact = format!(r#"{{"{key_a}":{v1},"{key_b}":{v2}}}"#);
        let padded = format!(r#"{p0}{{{p1}"{key_a}"{p2}:{p0}{v1}{p1},{p2}"{key_b}"{p0}:{p1}{v2}{p2}}}{p0}"#);

        let v_compact: Value = from_slice_without_duplicate_keys(compact.as_bytes()).unwrap();
        let v_padded: Value = from_slice_without_duplicate_keys(padded.as_bytes()).unwrap();
        prop_assert_eq!(v_compact, v_padded);

        let dup_padded = format!(r#"{p0}{{{p1}"{key_a}"{p2}:{p0}{v1}{p1},{p2}"{key_a}"{p0}:{p1}{v2}{p2}}}{p0}"#);
        let err = from_slice_without_duplicate_keys::<Value>(dup_padded.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(rendered.contains(&key_a));
    }

    #[test]
    fn special_and_empty_keys_round_trip_and_reject_duplicates(
        key in prop_oneof![
            Just("".to_owned()),
            Just("a.b".to_owned()),
            Just("a/b".to_owned()),
            Just("a:b".to_owned()),
            Just("a b".to_owned()),
            "[a-z0-9 .:/_-]{0,16}",
        ],
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let encoded_key = serde_json::to_string(&key).unwrap();
        let single = format!("{{{encoded_key}:{v1}}}");
        let parsed: Value = from_slice_without_duplicate_keys(single.as_bytes()).unwrap();
        prop_assert_eq!(parsed.get(&key).and_then(Value::as_i64), Some(v1));

        let dup = format!("{{{encoded_key}:{v1},{encoded_key}:{v2}}}");
        prop_assert!(from_slice_without_duplicate_keys::<Value>(dup.as_bytes()).is_err());
    }

    #[test]
    fn truncated_json_objects_are_always_rejected(
        key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        cut in 1_usize..=16_usize,
    ) {
        let valid = format!(r#"{{"{key}":{v1}}}"#);
        let bytes = valid.as_bytes();
        let len = bytes.len().saturating_sub(cut);
        prop_assert!(from_slice_without_duplicate_keys::<Value>(&bytes[..len]).is_err());
    }
}
