//! Additive property-based audit tests for `id_store::policy::History`.
//!
//! Covers cross-codec serialization (`serde_json`, `postcard`, `rmp_serde`),
//! algebraic `Eq`/`Copy`/`Default`/`Debug` laws, and malformed-wire
//! rejection beyond the inline unit tests in `src/policy.rs`.

use id_store::policy::History;
use proptest::prelude::*;

fn arb_history() -> impl Strategy<Value = History> {
    prop_oneof![
        Just(History::Full),
        any::<u32>().prop_map(History::Recent),
        Just(History::FromJoin),
        Just(History::Causal),
    ]
}

fn arb_non_recent_key() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{1,24}".prop_filter("exclude Recent", |key| key != "Recent")
}

#[test]
fn default_and_variant_distinctness_smoke() -> Result<(), String> {
    if History::default() != History::Full {
        return Err(String::from("History::default() must equal History::Full"));
    }

    let samples = [
        History::Full,
        History::Recent(0),
        History::Recent(1),
        History::Recent(u32::MAX),
        History::FromJoin,
        History::Causal,
    ];

    for (i, left) in samples.iter().enumerate() {
        for (j, right) in samples.iter().enumerate() {
            if (i == j) != (left == right) {
                return Err(format!(
                    "variant distinctness mismatch at ({i}, {j}): {left:?} vs {right:?}"
                ));
            }
        }
    }

    if format!("{:?}", History::Full) != "Full" {
        return Err(String::from("unexpected Debug output for History::Full"));
    }
    if format!("{:?}", History::FromJoin) != "FromJoin" {
        return Err(String::from(
            "unexpected Debug output for History::FromJoin",
        ));
    }
    if format!("{:?}", History::Causal) != "Causal" {
        return Err(String::from("unexpected Debug output for History::Causal"));
    }

    Ok(())
}

#[test]
fn recent_zero_roundtrips_across_all_codecs_under_current_u32_representation() -> Result<(), String>
{
    let zero = History::Recent(0);

    let json = serde_json::to_string(&zero).map_err(|err| format!("json encode: {err}"))?;
    let from_json: History =
        serde_json::from_str(&json).map_err(|err| format!("json decode: {err}"))?;
    if from_json != zero {
        return Err(format!("json mismatch: {from_json:?}"));
    }

    let pc = postcard::to_allocvec(&zero).map_err(|err| format!("postcard encode: {err}"))?;
    let from_pc: History =
        postcard::from_bytes(&pc).map_err(|err| format!("postcard decode: {err}"))?;
    if from_pc != zero {
        return Err(format!("postcard mismatch: {from_pc:?}"));
    }

    let mp = rmp_serde::to_vec(&zero).map_err(|err| format!("msgpack encode: {err}"))?;
    let from_mp: History =
        rmp_serde::from_slice(&mp).map_err(|err| format!("msgpack decode: {err}"))?;
    if from_mp != zero {
        return Err(format!("msgpack mismatch: {from_mp:?}"));
    }

    Ok(())
}

proptest! {
    #[test]
    fn prop_history_eq_equivalence_and_copy_debug_laws(
        a in arb_history(),
        b in arb_history(),
        c in arb_history(),
    ) {
        // Copy and reflexivity without triggering clippy::eq_op or clippy::clone_on_copy
        let copied_first = a;
        let copied_second = a;
        prop_assert_eq!(a, copied_first);
        prop_assert_eq!(copied_first, copied_second);

        // Symmetry
        prop_assert_eq!(a == b, b == a);

        // Transitivity
        if a == b && b == c {
            prop_assert_eq!(a, c);
        }

        // Debug determinism
        let dbg_a = format!("{a:?}");
        let dbg_copied = format!("{copied_first:?}");
        prop_assert!(!dbg_a.is_empty());
        prop_assert_eq!(dbg_a, dbg_copied);
    }

    #[test]
    fn prop_history_json_string_bytes_and_value_roundtrip(
        policy in arb_history(),
        pad_left in "[ \t\r\n]{0,4}",
        pad_right in "[ \t\r\n]{0,4}",
    ) {
        let json_str = match serde_json::to_string(&policy) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("json to_string failed: {err}"))),
        };
        let json_bytes = match serde_json::to_vec(&policy) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("json to_vec failed: {err}"))),
        };
        prop_assert_eq!(json_bytes.as_slice(), json_str.as_bytes());

        let decoded_str: History = match serde_json::from_str(&json_str) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json from_str failed: {err}"))),
        };
        let decoded_bytes: History = match serde_json::from_slice(&json_bytes) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json from_slice failed: {err}"))),
        };
        prop_assert_eq!(decoded_str, policy);
        prop_assert_eq!(decoded_bytes, policy);

        let padded = format!("{pad_left}{json_str}{pad_right}");
        let decoded_padded: History = match serde_json::from_str(&padded) {
            Ok(v) => v,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "json whitespace-padded decode failed: {err}"
                )));
            }
        };
        prop_assert_eq!(decoded_padded, policy);

        let val = match serde_json::to_value(policy) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json to_value failed: {err}"))),
        };
        let decoded_val: History = match serde_json::from_value(val) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json from_value failed: {err}"))),
        };
        prop_assert_eq!(decoded_val, policy);
    }

    #[test]
    fn prop_history_postcard_roundtrip_determinism_and_injectivity(
        a in arb_history(),
        b in arb_history(),
    ) {
        let bytes_a1 = match postcard::to_allocvec(&a) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("postcard encode a1: {err}"))),
        };
        let bytes_a2 = match postcard::to_allocvec(&a) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("postcard encode a2: {err}"))),
        };
        let bytes_b = match postcard::to_allocvec(&b) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("postcard encode b: {err}"))),
        };

        prop_assert!(!bytes_a1.is_empty());
        prop_assert_eq!(&bytes_a1, &bytes_a2);
        prop_assert_eq!(a == b, bytes_a1 == bytes_b);

        let decoded_a: History = match postcard::from_bytes(&bytes_a1) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("postcard decode a: {err}"))),
        };
        prop_assert_eq!(decoded_a, a);
    }

    #[test]
    fn prop_history_rmp_serde_compact_and_named_roundtrip(
        a in arb_history(),
        b in arb_history(),
    ) {
        let compact_a = match rmp_serde::to_vec(&a) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("rmp compact encode a: {err}"))),
        };
        let compact_b = match rmp_serde::to_vec(&b) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("rmp compact encode b: {err}"))),
        };
        prop_assert_eq!(a == b, compact_a == compact_b);

        let decoded_compact: History = match rmp_serde::from_slice(&compact_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("rmp compact decode a: {err}"))),
        };
        prop_assert_eq!(decoded_compact, a);

        let named_a = match rmp_serde::to_vec_named(&a) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("rmp named encode a: {err}"))),
        };
        let decoded_named: History = match rmp_serde::from_slice(&named_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("rmp named decode a: {err}"))),
        };
        prop_assert_eq!(decoded_named, a);
    }

    #[test]
    fn prop_history_json_rejects_malformed_recent_payloads(
        text in "[A-Za-z0-9_-]{0,16}",
        epochs in any::<u32>(),
        frac in 1_u32..1000_u32,
    ) {
        let str_payload = match serde_json::to_string(&text) {
            Ok(s) => format!("{{\"Recent\":{s}}}"),
            Err(err) => return Err(TestCaseError::fail(format!("string encode: {err}"))),
        };
        prop_assert!(serde_json::from_str::<History>(&str_payload).is_err());

        let float_payload = format!("{{\"Recent\":{epochs}.{frac}}}");
        prop_assert!(serde_json::from_str::<History>(&float_payload).is_err());

        let extra_field = format!("{{\"Recent\":{epochs},\"extra\":1}}");
        prop_assert!(serde_json::from_str::<History>(&extra_field).is_err());

        for bad in [
            "{\"Recent\":null}",
            "{\"Recent\":true}",
            "{\"Recent\":false}",
            "{\"Recent\":[]}",
            "{\"Recent\":{}}",
            "\"Recent\"",
        ] {
            prop_assert!(serde_json::from_str::<History>(bad).is_err());
        }
    }

    #[test]
    fn prop_history_json_rejects_unknown_object_keys_and_primitives(
        key in arb_non_recent_key(),
        num in any::<u64>(),
    ) {
        let encoded_key = match serde_json::to_string(&key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("key encode: {err}"))),
        };
        let unknown_obj = format!("{{{encoded_key}:{num}}}");
        prop_assert!(serde_json::from_str::<History>(&unknown_obj).is_err());

        let bare_num = format!("{num}");
        prop_assert!(serde_json::from_str::<History>(&bare_num).is_err());

        for bad in ["null", "true", "false", "{}", "[]", "[\"Full\"]"] {
            prop_assert!(serde_json::from_str::<History>(bad).is_err());
        }
    }

    #[test]
    fn prop_history_postcard_rejects_empty_and_out_of_range_discriminants(
        bad_discriminant in 4_u8..=127_u8,
    ) {
        prop_assert!(postcard::from_bytes::<History>(&[]).is_err());
        prop_assert!(postcard::from_bytes::<History>(&[bad_discriminant]).is_err());
        // Variant index 1 is `History::Recent(u32)`, which requires a trailing varint payload.
        prop_assert!(postcard::from_bytes::<History>(&[1_u8]).is_err());
    }
}
