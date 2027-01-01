//! Property-based invariant tests for `id_worlds::creator_endpoint`.
//!
//! Exercises `OptOutList` construction validation, idempotent sorted opt-out/
//! opt-in state transitions, JSON round-trip and schema-version gating, and
//! `CallerAuth` / `EndpointRole` strict `deny_unknown_fields` serialization.

use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointRole, OPT_OUT_SCHEMA_VERSION, OptOutList,
};
use proptest::prelude::*;

fn arb_hex_32() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OptOutList::new` accepts any 64-char lower-case hex author key and
    /// rejects malformed keys (wrong length, uppercase hex, or non-hex).
    #[test]
    fn opt_out_list_new_validates_author_hex_key(
        valid_author in arb_hex_32(),
        short_author in "[0-9a-f]{0,63}",
        bad_suffix in "[g-zG-Z]{1,4}",
    ) {
        prop_assert_eq!(ENDPOINT_SCHEMA_VERSION, 1);
        prop_assert_eq!(OPT_OUT_SCHEMA_VERSION, 1);

        let created = OptOutList::new(&valid_author);
        prop_assert!(created.is_ok());
        if let Ok(list) = created {
            prop_assert_eq!(list.schema_version, OPT_OUT_SCHEMA_VERSION);
            prop_assert_eq!(&list.author, &valid_author);
            prop_assert!(list.worlds.is_empty());
        }

        prop_assert!(OptOutList::new(&short_author).is_err());
        let upper = valid_author.to_ascii_uppercase();
        if upper != valid_author {
            prop_assert!(OptOutList::new(&upper).is_err());
        }
        let non_hex = format!("{}{bad_suffix}", &valid_author[..60]);
        prop_assert!(OptOutList::new(&non_hex).is_err());
    }

    /// `OptOutList::opt_out` and `opt_in` maintain a sorted, deduplicated list
    /// of world IDs that round-trips cleanly through `to_json` / `from_json`,
    /// while `from_json` rejects wrong schema versions or unknown fields.
    #[test]
    fn opt_out_list_transitions_and_json_roundtrip_preserve_sorted_set(
        author in arb_hex_32(),
        to_add in prop::collection::vec(arb_world_id(), 0..=16),
        to_remove in prop::collection::vec(arb_world_id(), 0..=8),
    ) {
        let Ok(mut list) = OptOutList::new(&author) else {
            prop_assert!(false, "valid hex author must construct OptOutList");
            return Ok(());
        };

        for w in &to_add {
            list.opt_out(w);
            list.opt_out(w); // idempotent duplicate
            prop_assert!(list.is_opted_out(w));
        }

        // Verify strictly sorted and unique after additions
        for pair in list.worlds.windows(2) {
            prop_assert!(pair[0] < pair[1], "worlds must stay strictly sorted");
        }

        for w in &to_remove {
            list.opt_in(w);
            prop_assert!(!list.is_opted_out(w));
        }

        let encoded = list.to_json();
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded = OptOutList::from_json(&json_str);
            prop_assert_eq!(decoded, Some(list));

            // Wrong schema_version must return None
            let wrong_ver = json_str.replacen(
                "\"schema_version\":1",
                "\"schema_version\":99",
                1,
            );
            prop_assert!(OptOutList::from_json(&wrong_ver).is_none());
        }
    }

    /// `CallerAuth` and `EndpointRole` round-trip through `serde_json` with
    /// snake_case roles and reject unknown fields via `deny_unknown_fields`.
    #[test]
    fn caller_auth_serde_roundtrip_and_deny_unknown_fields(
        author in arb_hex_32(),
        role_idx in 0u8..3u8,
    ) {
        let (role, expected_tag) = match role_idx {
            0 => (EndpointRole::Author, "author"),
            1 => (EndpointRole::Moderator, "moderator"),
            _ => (EndpointRole::Visitor, "visitor"),
        };
        let auth = CallerAuth {
            author: author.clone(),
            role,
        };
        let encoded = serde_json::to_string(&auth);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            prop_assert!(json_str.contains(expected_tag));
            let decoded: Result<CallerAuth, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed, auth);
            }
        }

        let with_extra = format!(
            r#"{{"author":"{author}","role":"{expected_tag}","extra":true}}"#
        );
        let rejected: Result<CallerAuth, _> = serde_json::from_str(&with_extra);
        prop_assert!(rejected.is_err());
    }
}
