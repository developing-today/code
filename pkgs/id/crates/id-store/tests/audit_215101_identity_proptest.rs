//! Property-based tests for `id_store::identity` pseudonyms, display names, and age bounds.
//!
//! Producer audit batch: 2026-12-25T21:51:01Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pseudonym_is_deterministic_15_chars_with_lowercase_hex_prefix(author in any::<[u8; 32]>()) {
        let p1 = pseudonym(&author);
        let p2 = pseudonym(&author);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.len(), 15);
        prop_assert!(p1.starts_with("user-"));
        let expected = format!("user-{}", hex::encode(&author[..5]));
        prop_assert_eq!(p1, expected);
    }

    #[test]
    fn display_identity_prefers_non_empty_name_and_falls_back_to_pseudonym(
        author in any::<[u8; 32]>(),
        name in prop::option::of("[a-zA-Z0-9 _-]{0,24}"),
    ) {
        let displayed = display_identity(&author, name.as_deref());
        match name.as_deref() {
            Some(s) if !s.is_empty() => prop_assert_eq!(displayed, s),
            _ => prop_assert_eq!(displayed, pseudonym(&author)),
        }
    }

    #[test]
    fn age_lower_bound_ms_matches_checked_sub_without_underflow(
        first_seen_ms in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let got = age_lower_bound_ms(first_seen_ms, now_ms);
        let expected = first_seen_ms.and_then(|seen| now_ms.checked_sub(seen));
        prop_assert_eq!(got, expected);

        if let Some(seen) = first_seen_ms {
            if seen > now_ms {
                prop_assert!(got.is_none());
            } else {
                prop_assert_eq!(got, Some(now_ms - seen));
            }
        }
    }

    #[test]
    fn is_identity_kind_matches_exact_constant_only(kind in "\\p{C}{0,32}") {
        prop_assert_eq!(is_identity_kind(&kind), kind == IDENTITY_KIND);
    }
}
