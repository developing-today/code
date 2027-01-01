#![forbid(unsafe_code)]

//! Cross-module integration property tests for the checked-JSON contract used
//! by `id_sync::checked_json::from_slice_unique`
//! (`id_core::json_unique::from_slice_without_duplicate_keys`, Refs #8794).
//!
//! Verifies lossless round-trips and duplicate-key refusal over real `id-sync`
//! wire types (`ListEntry`, `FindMatch`), sibling objects sharing key names
//! inside arrays and nested objects, full-width `u128`/`i128` boundary
//! preservation, and rejection of truncated or trailing-garbage frames.

use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::protocol::{FindMatch, ListEntry, MatchKind};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn match_kind_strategy() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn match_kind_eq(a: MatchKind, b: MatchKind) -> bool {
    matches!(
        (a, b),
        (MatchKind::Exact, MatchKind::Exact)
            | (MatchKind::Prefix, MatchKind::Prefix)
            | (MatchKind::Contains, MatchKind::Contains)
    )
}

fn list_entry_strategy() -> impl Strategy<Value = ListEntry> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9_./-]{0,40}",
        prop::option::of("[a-zA-Z0-9_-]{0,24}"),
        prop::option::of(any::<u64>()),
    )
        .prop_map(|(bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(bytes),
            name,
            origin,
            uploaded_at,
        })
}

fn find_match_strategy() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9_./-]{0,40}",
        match_kind_strategy(),
        any::<bool>(),
    )
        .prop_map(|(bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(bytes),
            name,
            kind,
            is_hash_match,
        })
}

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WideCounters {
    u64_val: u64,
    i64_val: i64,
    u128_val: u128,
    i128_val: i128,
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `ListEntry` values round-trip cleanly through
    /// `from_slice_without_duplicate_keys`, while prepending a duplicate
    /// `"name"` field is always refused and names `"name"`.
    #[test]
    fn list_entry_roundtrip_and_duplicate_key_rejection(entry in list_entry_strategy()) {
        let bytes = match serde_json::to_vec(&entry) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "serde_json::to_vec failed: {err}");
                return Ok(());
            }
        };

        let decoded: ListEntry = match from_slice_without_duplicate_keys(&bytes) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "checked JSON decode failed for valid ListEntry: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded, &entry);

        if bytes.starts_with(b"{") {
            let mut dup = br#"{"name":"duplicate","#.to_vec();
            dup.extend_from_slice(&bytes[1..]);
            match from_slice_without_duplicate_keys::<ListEntry>(&dup) {
                Err(err) => {
                    let rendered = format!("{err:#}");
                    prop_assert!(
                        rendered.contains("name"),
                        "duplicate-key error did not name 'name': {rendered}"
                    );
                }
                Ok(val) => {
                    prop_assert!(false, "expected duplicate-key refusal, got {val:?}");
                }
            }
        }
    }

    /// Arrays of `FindMatch` objects share identical key names across sibling
    /// elements and decode cleanly, while an intra-element duplicate key inside
    /// an array is always refused by name.
    #[test]
    fn find_match_array_allows_siblings_and_rejects_intra_element_duplicates(
        matches in prop::collection::vec(find_match_strategy(), 0..=10),
        dup_key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let bytes = match serde_json::to_vec(&matches) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "serde_json::to_vec failed: {err}");
                return Ok(());
            }
        };

        let decoded: Vec<FindMatch> = match from_slice_without_duplicate_keys(&bytes) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "checked JSON decode failed for valid FindMatch vec: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded.len(), matches.len());
        for (actual, expected) in decoded.iter().zip(matches.iter()) {
            prop_assert_eq!(actual.hash, expected.hash);
            prop_assert_eq!(&actual.name, &expected.name);
            prop_assert!(match_kind_eq(actual.kind, expected.kind));
            prop_assert_eq!(actual.is_hash_match, expected.is_hash_match);
        }

        let bad_array = format!(r#"[{{"ok":1}},{{"{dup_key}":{v1},"{dup_key}":{v2}}}]"#);
        match from_slice_without_duplicate_keys::<serde_json::Value>(bad_array.as_bytes()) {
            Err(err) => {
                let rendered = format!("{err:#}");
                prop_assert!(
                    rendered.contains(&dup_key),
                    "array-element duplicate error did not name {dup_key:?}: {rendered}"
                );
            }
            Ok(val) => {
                prop_assert!(false, "expected refusal for duplicate key in array element, got {val:?}");
            }
        }
    }

    /// Sibling nested objects that reuse the same inner key name must not
    /// trigger false-positive duplicate-key refusals.
    #[test]
    fn sibling_nested_objects_sharing_key_names_succeed(
        inner_key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let json = format!(r#"{{"left":{{"{inner_key}":{v1}}},"right":{{"{inner_key}":{v2}}}}}"#);
        let parsed: Result<serde_json::Value, _> =
            from_slice_without_duplicate_keys(json.as_bytes());
        prop_assert!(parsed.is_ok(), "sibling objects sharing {inner_key:?} must be accepted");
    }

    /// Full-width 64-bit and 128-bit integer boundaries round-trip losslessly
    /// through the validate-then-redecode contract.
    #[test]
    fn wide_integer_boundaries_survive_checked_json_roundtrip(
        u64_val in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        i64_val in prop_oneof![Just(i64::MIN), Just(0_i64), Just(i64::MAX), any::<i64>()],
        u128_val in prop_oneof![Just(0_u128), Just(u128::MAX), any::<u128>()],
        i128_val in prop_oneof![Just(i128::MIN), Just(0_i128), Just(i128::MAX), any::<i128>()],
    ) {
        let original = WideCounters {
            u64_val,
            i64_val,
            u128_val,
            i128_val,
        };
        let bytes = match serde_json::to_vec(&original) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "serde_json::to_vec failed: {err}");
                return Ok(());
            }
        };
        let decoded: WideCounters = match from_slice_without_duplicate_keys(&bytes) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "wide integer decode failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded, original);
    }

    /// Truncated JSON slices and slices with trailing non-whitespace tokens
    /// are always rejected.
    #[test]
    fn truncated_or_trailing_garbage_json_is_rejected(
        entry in list_entry_strategy(),
        cut_ratio in 1_usize..99_usize,
        garbage in "[a-zA-Z0-9]{1,8}",
    ) {
        let bytes = match serde_json::to_vec(&entry) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "serde_json::to_vec failed: {err}");
                return Ok(());
            }
        };

        let cut = ((bytes.len() * cut_ratio) / 100).max(1).min(bytes.len() - 1);
        prop_assert!(from_slice_without_duplicate_keys::<ListEntry>(&bytes[..cut]).is_err());

        let mut with_trailing = bytes;
        with_trailing.extend_from_slice(garbage.as_bytes());
        prop_assert!(from_slice_without_duplicate_keys::<ListEntry>(&with_trailing).is_err());
    }
}
