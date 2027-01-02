#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::checked_json` primitives, Unicode keys,
//! and trailing-garbage rejection.
//!
//! Exercises the `id_core::json_unique::from_slice_without_duplicate_keys`
//! contract on top-level primitives, unique vs duplicated Unicode object keys,
//! and concatenated/trailing-token payloads.
//! Refs #8794.

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;

proptest! {
    #[test]
    fn top_level_primitives_and_arrays_round_trip_losslessly(
        b in any::<bool>(),
        i in any::<i64>(),
        u in any::<u64>(),
        s in ".*",
        nums in prop::collection::vec(any::<i64>(), 0..24),
    ) {
        let null_val: serde_json::Value = from_slice_without_duplicate_keys(b"null").unwrap();
        prop_assert!(null_val.is_null());

        let b_bytes = serde_json::to_vec(&b).unwrap();
        let b_out: bool = from_slice_without_duplicate_keys(&b_bytes).unwrap();
        prop_assert_eq!(b_out, b);

        let i_bytes = serde_json::to_vec(&i).unwrap();
        let i_out: i64 = from_slice_without_duplicate_keys(&i_bytes).unwrap();
        prop_assert_eq!(i_out, i);

        let u_bytes = serde_json::to_vec(&u).unwrap();
        let u_out: u64 = from_slice_without_duplicate_keys(&u_bytes).unwrap();
        prop_assert_eq!(u_out, u);

        let s_bytes = serde_json::to_vec(&s).unwrap();
        let s_out: String = from_slice_without_duplicate_keys(&s_bytes).unwrap();
        prop_assert_eq!(s_out, s);

        let arr_bytes = serde_json::to_vec(&nums).unwrap();
        let arr_out: Vec<i64> = from_slice_without_duplicate_keys(&arr_bytes).unwrap();
        prop_assert_eq!(arr_out, nums);
    }

    #[test]
    fn unicode_keys_accept_when_unique_and_reject_when_duplicated(
        key_a in prop_oneof![
            Just("café".to_owned()),
            Just("日本語".to_owned()),
            Just("ключ".to_owned()),
            Just("rocket_🚀".to_owned()),
            "[a-z]{1,8}",
        ],
        suffix in "[0-9]{1,4}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let key_b = format!("{key_a}_{suffix}");
        let k_a_json = serde_json::to_string(&key_a).unwrap();
        let k_b_json = serde_json::to_string(&key_b).unwrap();

        let unique_raw = format!("{{{k_a_json}:{v1},{k_b_json}:{v2}}}");
        let parsed: serde_json::Value =
            from_slice_without_duplicate_keys(unique_raw.as_bytes())
                .expect("distinct Unicode keys must decode");
        prop_assert_eq!(parsed.as_object().unwrap().len(), 2);

        let dup_raw = format!("{{{k_a_json}:{v1},{k_a_json}:{v2}}}");
        let err = from_slice_without_duplicate_keys::<serde_json::Value>(dup_raw.as_bytes())
            .expect_err("duplicated Unicode key must be rejected");
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&key_a),
            "error did not name duplicated Unicode key {key_a:?}: {rendered}"
        );
    }

    #[test]
    fn trailing_garbage_and_concatenated_objects_are_always_rejected(
        key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        trailer in "[a-zA-Z0-9]{1,8}",
    ) {
        let trailing_raw = format!(r#"{{"{key}":{v1}}} {trailer}"#);
        prop_assert!(
            from_slice_without_duplicate_keys::<serde_json::Value>(trailing_raw.as_bytes())
                .is_err()
        );

        let concat_raw = format!(r#"{{"{key}":{v1}}}{{"{key}_other":{v2}}}"#);
        prop_assert!(
            from_slice_without_duplicate_keys::<serde_json::Value>(concat_raw.as_bytes()).is_err()
        );
    }
}
