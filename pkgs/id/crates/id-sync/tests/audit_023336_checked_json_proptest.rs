//! Property-based audit tests for `#8794` / `#6520` unique-key JSON gating
//! (`src/checked_json.rs`, Run 238, `2027-01-01T02:33:36Z`).
//!
//! `id_sync::checked_json::from_slice_unique` is a `pub(crate)` wrapper over
//! `id_core::json_unique::from_slice_without_duplicate_keys`, which validates
//! raw JSON via `id_core::json_unique::parse_json_without_duplicate_keys` and
//! then runs a lossless typed decode over the original bytes.
//!
//! This suite exercises that exact contract on `id_sync::envelope_net::Reply`
//! (a direct production caller of `checked_json::from_slice_unique`) as well
//! as nested array/object scoping, unicode-escaped duplicate keys, trailing
//! token rejection, full-width `u128`/`i128` boundary round-trips, and
//! panic-free rejection of invalid UTF-8 and truncated wire frames.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use id_sync::envelope_net::Reply;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WideIntegers {
    label: String,
    wide_u: u128,
    wide_i: i128,
}

fn reply_strategy() -> impl Strategy<Value = Reply> {
    prop_oneof![
        // `Reply` is not `Clone` (envelope_net.rs:40), so `Just(Reply::…)`
        // cannot satisfy proptest's `Just<T: Clone>` bound; map from `()`.
        Just(()).prop_map(|()| Reply::Applied),
        Just(()).prop_map(|()| Reply::Duplicate),
        ".{0,64}".prop_map(|message| Reply::Refused { message }),
        ".{0,64}".prop_map(|message| Reply::Retry { message }),
    ]
}

fn replies_equal(lhs: &Reply, rhs: &Reply) -> bool {
    match (lhs, rhs) {
        (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => true,
        (Reply::Refused { message: a }, Reply::Refused { message: b })
        | (Reply::Retry { message: a }, Reply::Retry { message: b }) => a == b,
        _ => false,
    }
}

fn duplicate_leading_field(json: &[u8], key: &str, value_json: &str) -> Vec<u8> {
    let mut out = format!("{{\"{key}\":{value_json},").into_bytes();
    out.extend_from_slice(&json[1..]);
    out
}

proptest! {
    /// Every `envelope_net::Reply` variant round-trips losslessly through
    /// `from_slice_without_duplicate_keys`, while duplicating the `"status"`
    /// tag or `"message"` field is always refused and names the repeated key.
    #[test]
    fn envelope_net_reply_round_trip_and_duplicate_key_refusal(reply in reply_strategy()) {
        let bytes = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert!(
            replies_equal(&decoded, &reply),
            "decoded reply {decoded:?} differed from original {reply:?}"
        );

        let dup_status = duplicate_leading_field(&bytes, "status", "\"applied\"");
        let status_err = from_slice_without_duplicate_keys::<Reply>(&dup_status).unwrap_err();
        let status_msg = status_err.to_string();
        prop_assert!(
            status_msg.contains("\"status\""),
            "duplicate status error did not name key: {status_msg}"
        );

        if matches!(reply, Reply::Refused { .. } | Reply::Retry { .. }) {
            let dup_message = duplicate_leading_field(&bytes, "message", "\"shadow\"");
            let msg_err = from_slice_without_duplicate_keys::<Reply>(&dup_message).unwrap_err();
            let msg_text = msg_err.to_string();
            prop_assert!(
                msg_text.contains("\"message\""),
                "duplicate message error did not name key: {msg_text}"
            );
        }
    }

    /// Duplicate-key tracking is strictly per-object: sibling objects sharing
    /// the same key name decode cleanly, while duplicate keys inside an object
    /// nested in an array are refused and named.
    #[test]
    fn sibling_object_scoping_and_array_nested_duplicates(
        outer_a in "[a-z][a-z0-9_]{0,10}",
        outer_b in "[a-z][a-z0-9_]{0,10}",
        inner_key in "[a-z][a-z0-9_]{0,10}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        prop_assume!(outer_a != outer_b);

        let sibling_json =
            format!(r#"{{"{outer_a}":{{"{inner_key}":{v1}}},"{outer_b}":{{"{inner_key}":{v2}}}}}"#);
        let parsed = parse_json_without_duplicate_keys(&sibling_json).unwrap();
        prop_assert_eq!(&parsed[&outer_a][&inner_key], &serde_json::json!(v1));
        prop_assert_eq!(&parsed[&outer_b][&inner_key], &serde_json::json!(v2));

        let array_dup_json =
            format!(r#"{{"{outer_a}":[{{"{inner_key}":{v1},"{inner_key}":{v2}}}]}}"#);
        let err = parse_json_without_duplicate_keys(&array_dup_json).unwrap_err();
        let rendered = err.to_string();
        prop_assert!(
            rendered.contains(&inner_key),
            "array-nested duplicate error did not name key {inner_key:?}: {rendered}"
        );
    }

    /// Leading/trailing RFC 8259 whitespace is accepted, while trailing
    /// non-whitespace tokens after a valid JSON value are always rejected.
    #[test]
    fn whitespace_tolerance_and_trailing_token_rejection(
        reply in reply_strategy(),
        lead_spaces in 0_usize..=4,
        trail_spaces in 0_usize..=4,
        trailer in prop_oneof![Just("{}"), Just("0"), Just("null"), Just("true")],
    ) {
        let base = serde_json::to_string(&reply).unwrap();
        let lead = " \t\n\r".chars().cycle().take(lead_spaces).collect::<String>();
        let trail = "\r\n\t ".chars().cycle().take(trail_spaces).collect::<String>();

        let padded = format!("{lead}{base}{trail}");
        let decoded: Reply = from_slice_without_duplicate_keys(padded.as_bytes()).unwrap();
        prop_assert!(replies_equal(&decoded, &reply));

        let with_trailer = format!("{base} {trailer}");
        prop_assert!(parse_json_without_duplicate_keys(&with_trailer).is_err());
        prop_assert!(from_slice_without_duplicate_keys::<Reply>(with_trailer.as_bytes()).is_err());
    }

    /// Full-width `u128` and `i128` boundary integers survive the two-pass
    /// lossless decode, while duplicating either integer field is refused.
    #[test]
    fn full_width_u128_i128_lossless_decode_and_duplicate_refusal(
        label in "[a-zA-Z0-9_-]{0,24}",
        wide_u in prop_oneof![Just(0_u128), Just(1_u128), Just(u128::MAX), any::<u128>()],
        wide_i in prop_oneof![
            Just(i128::MIN),
            Just(-1_i128),
            Just(0_i128),
            Just(i128::MAX),
            any::<i128>()
        ],
    ) {
        let payload = WideIntegers {
            label,
            wide_u,
            wide_i,
        };
        let bytes = serde_json::to_vec(&payload).unwrap();
        let decoded: WideIntegers = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(decoded, payload);

        let dup_u = duplicate_leading_field(&bytes, "wide_u", "0");
        let err_u = from_slice_without_duplicate_keys::<WideIntegers>(&dup_u).unwrap_err();
        prop_assert!(err_u.to_string().contains("\"wide_u\""));

        let dup_i = duplicate_leading_field(&bytes, "wide_i", "0");
        let err_i = from_slice_without_duplicate_keys::<WideIntegers>(&dup_i).unwrap_err();
        prop_assert!(err_i.to_string().contains("\"wide_i\""));
    }

    /// A JSON key repeated via `\u00XX` unicode escape is recognized as a
    /// duplicate of the literal key and refused by decoded key name.
    #[test]
    fn unicode_escaped_duplicate_key_is_refused(
        ch_byte in b'a'..=b'z',
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let ch = char::from(ch_byte);
        let json = format!(r#"{{"{ch}":{v1},"\u00{ch_byte:02x}":{v2}}}"#);
        let err = parse_json_without_duplicate_keys(&json).unwrap_err();
        let rendered = err.to_string();
        prop_assert!(
            rendered.contains(&format!("\"{ch}\"")),
            "unicode-escaped duplicate error did not name key {ch:?}: {rendered}"
        );
    }

    /// Arbitrary byte slices, invalid UTF-8 sequences, and truncated `Reply`
    /// frames never panic, and invalid UTF-8 or truncated frames are rejected.
    #[test]
    fn arbitrary_bytes_and_truncated_frames_never_panic(
        raw in proptest::collection::vec(any::<u8>(), 0..128),
        reply in reply_strategy(),
        bad_byte in 0x80_u8..=0xFF_u8,
    ) {
        let _ = from_slice_without_duplicate_keys::<Reply>(&raw);
        let _ = from_slice_without_duplicate_keys::<serde_json::Value>(&raw);

        let valid = serde_json::to_vec(&reply).unwrap();
        let cut = raw.len() % valid.len();
        prop_assert!(from_slice_without_duplicate_keys::<Reply>(&valid[..cut]).is_err());

        let mut bad_utf8 = br#"{"status":"refused","message":""#.to_vec();
        bad_utf8.push(bad_byte);
        bad_utf8.extend_from_slice(br#""}"#);
        prop_assert!(from_slice_without_duplicate_keys::<Reply>(&bad_utf8).is_err());
    }
}
