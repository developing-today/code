//! Property-based tests for `id_sync::registry_view` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers `normalized_name` idempotence, ASCII case-folding, whitespace collapse,
//! and Unicode NFKC equivalence; `RegistryFilter` and `StandingView` JSON serde
//! round-trips and `From<&Standing>` conversion; `detail` `NotHex`/`NotFound`
//! guards; and `query`/`statements` empty-slice invariants.
//!
//! ABI.md drift audit (20261228-020454, base `e8fb7a73bdd0`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

use id_sync::announcement::Occupancy;
use id_sync::registry_query::Standing;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
    statements,
};
use proptest::prelude::*;

fn arb_ascii_word() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            b'a'..=b'z',
            b'A'..=b'Z',
            b'0'..=b'9',
            Just(b'-'),
            Just(b'_'),
        ],
        1..=12,
    )
    .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn arb_hex_prefix() -> impl Strategy<Value = String> {
    let hex_chars: Vec<u8> = b"0123456789abcdefABCDEF".to_vec();
    prop::collection::vec(proptest::sample::select(hex_chars), 1..=32)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_standing() -> impl Strategy<Value = Standing> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(|(seq, included_at, registry_seq)| {
            Standing::Listed {
                seq,
                included_at,
                registry_seq,
            }
        }),
        (any::<u64>(), arb_ascii_word(), any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| Standing::Delisted {
                removed_at,
                reason,
                registry_seq,
            }
        ),
        Just(Standing::Silent),
    ]
}

#[test]
fn short_id_chars_constant_and_nfkc_equivalence() {
    assert_eq!(SHORT_ID_CHARS, 12);
    // Fullwidth ASCII letters and ligature normalize to lowercase ASCII equivalents.
    assert_eq!(
        normalized_name("  \u{FF21}\u{FF22}\u{FF23}   \u{FB01}eld  "),
        "abc field"
    );
    assert_eq!(normalized_name("   \t\n  "), "");
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_and_collapses_whitespace(
        words in prop::collection::vec(arb_ascii_word(), 0..=6),
        leading_spaces in 0_usize..=4,
        trailing_spaces in 0_usize..=4,
    ) {
        let mut raw = " ".repeat(leading_spaces);
        for (idx, word) in words.iter().enumerate() {
            if idx > 0 {
                raw.push_str("  \t ");
            }
            raw.push_str(word);
        }
        raw.push_str(&" ".repeat(trailing_spaces));

        let norm = normalized_name(&raw);
        let norm_twice = normalized_name(&norm);
        prop_assert_eq!(&norm, &norm_twice);
        prop_assert_eq!(norm.trim(), norm.as_str());
        prop_assert!(!norm.contains("  "));

        let expected: String = words
            .iter()
            .map(|w| w.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(norm, expected);
    }

    #[test]
    fn normalized_name_arbitrary_unicode_is_idempotent(input in any::<String>()) {
        let once = normalized_name(&input);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(once.trim(), once.as_str());
        prop_assert!(!once.contains("  "));
    }

    #[test]
    fn registry_filter_json_roundtrip(
        q in arb_ascii_word(),
        tag in prop::option::of(arb_ascii_word()),
        occupancy in prop::option::of(arb_occupancy()),
    ) {
        let filter = RegistryFilter { q, tag, occupancy };
        let encoded = match serde_json::to_string(&filter) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: RegistryFilter = match serde_json::from_str(&encoded) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, filter);
    }

    #[test]
    fn standing_view_conversion_and_json_roundtrip(standing in arb_standing()) {
        let view = StandingView::from(&standing);
        match (&standing, &view) {
            (
                Standing::Listed {
                    seq,
                    included_at,
                    registry_seq,
                },
                StandingView::Listed {
                    seq: v_seq,
                    included_at: v_inc,
                    registry_seq: v_rseq,
                },
            ) => {
                prop_assert_eq!(seq, v_seq);
                prop_assert_eq!(included_at, v_inc);
                prop_assert_eq!(registry_seq, v_rseq);
            }
            (
                Standing::Delisted {
                    removed_at,
                    reason,
                    registry_seq,
                },
                StandingView::Delisted {
                    removed_at: v_rem,
                    reason: v_reason,
                    registry_seq: v_rseq,
                },
            ) => {
                prop_assert_eq!(removed_at, v_rem);
                prop_assert_eq!(reason, v_reason);
                prop_assert_eq!(registry_seq, v_rseq);
            }
            (Standing::Silent, StandingView::Silent) => {}
            _ => return Err(TestCaseError::fail("StandingView variant mismatch")),
        }

        let encoded = match serde_json::to_string(&view) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: StandingView = match serde_json::from_str(&encoded) {
            Ok(val) => val,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, view);
    }

    #[test]
    fn detail_rejects_non_hex_and_reports_not_found_on_empty_registries(
        hex in arb_hex_prefix(),
        non_hex_char in prop_oneof![b'g'..=b'z', b'G'..=b'Z', Just(b'!'), Just(b'/')],
        now in any::<u64>(),
    ) {
        let padded_hex = format!("  {hex}  ");
        let not_found = detail(&[], &padded_hex, now);
        prop_assert_eq!(
            not_found,
            Err(DetailError::NotFound(hex.to_ascii_lowercase()))
        );

        let bad = format!("{hex}{}", char::from(non_hex_char));
        let not_hex = detail(&[], &bad, now);
        prop_assert_eq!(not_hex, Err(DetailError::NotHex(bad.clone())));
        if let Err(err) = detail(&[], &bad, now) {
            prop_assert!(!err.to_string().is_empty());
        }

        let empty_res = detail(&[], "   ", now);
        prop_assert_eq!(empty_res, Err(DetailError::NotHex("   ".to_owned())));
    }

    #[test]
    fn query_and_statements_empty_registries_invariants(
        q in arb_ascii_word(),
        tag in prop::option::of(arb_ascii_word()),
        occupancy in prop::option::of(arb_occupancy()),
        now in any::<u64>(),
        lookup_key in arb_hex_prefix(),
    ) {
        let filter = RegistryFilter { q, tag, occupancy };
        let view = query(&[], &filter, now);
        prop_assert_eq!(view.now, now);
        prop_assert_eq!(&view.filter, &filter);
        prop_assert!(view.rows.is_empty());
        prop_assert!(view.lists.is_empty());
        prop_assert!(view.refused.is_empty());
        prop_assert!(view.list(&lookup_key).is_none());

        let (lists, refused) = statements(&[], now);
        prop_assert!(lists.is_empty());
        prop_assert!(refused.is_empty());
    }
}
