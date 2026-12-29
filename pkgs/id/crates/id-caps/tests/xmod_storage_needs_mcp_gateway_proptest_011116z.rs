//! Property-based tests for `storage_needs` and `mcp_gateway` invariants.
//!
//! Covers:
//! - `NeedKind` and `JournalOrdering` string-encoding round-trips and durability partitioning.
//! - `storage_needs_from_app_toml` parsing invariants, required/ephemeral queries, and
//!   rejection of malformed TOML, invalid need names, and unknown kinds.
//! - `mcp_gateway::alias_for` boundedness, character-set hygiene, idempotency, trailing-slash
//!   invariance, and `"mcp"` fallback on punctuation-only or empty inputs.
//! - Cross-module stability when valid storage-need names are projected through `alias_for`.

use id_caps::mcp_gateway::alias_for;
use id_caps::storage_needs::{
    JournalOrdering, NeedKind, StorageNeedsError, storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn arb_need_kind() -> impl Strategy<Value = NeedKind> {
    prop_oneof![
        Just(NeedKind::DurableJournal),
        Just(NeedKind::BlobQuota),
        Just(NeedKind::KvScoped),
        Just(NeedKind::EphemeralSessionScratch),
    ]
}

fn arb_journal_ordering() -> impl Strategy<Value = JournalOrdering> {
    prop_oneof![
        Just(JournalOrdering::StrictChain),
        Just(JournalOrdering::CausalDag),
    ]
}

fn arb_valid_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,20}"
}

proptest! {
    #[test]
    fn need_kind_str_roundtrip_and_durability_partition(kind in arb_need_kind()) {
        let s = kind.as_str();
        prop_assert_eq!(NeedKind::parse(s), Some(kind));
        let expected_durable = !matches!(kind, NeedKind::EphemeralSessionScratch);
        prop_assert_eq!(kind.is_durable(), expected_durable);
    }

    #[test]
    fn journal_ordering_str_roundtrip_and_unknown_rejection(
        ord in arb_journal_ordering(),
        bogus in "[A-Z0-9]{1,12}",
    ) {
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        prop_assert_eq!(JournalOrdering::parse(&bogus), None);
    }

    #[test]
    fn ephemeral_scratch_toml_parses_as_ephemeral_only(
        name in arb_valid_need_name(),
        max_bytes in 1_u64..=10_000_000_u64,
        required in any::<bool>(),
    ) {
        let toml = format!(
            "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\nrequired = {required}\n"
        );
        let parsed = match storage_needs_from_app_toml(&toml) {
            Ok(v) => v,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected parse error: {e}"))),
        };
        prop_assert!(!parsed.is_empty());
        prop_assert!(parsed.is_ephemeral_only());
        let req_list: Vec<&str> = parsed.required().collect();
        if required {
            prop_assert_eq!(req_list, vec![name.as_str()]);
        } else {
            prop_assert!(req_list.is_empty());
        }
        // Cross-module: valid storage need name is already a clean MCP gateway alias.
        prop_assert_eq!(alias_for(&name), name);
    }

    #[test]
    fn durable_journal_toml_is_not_ephemeral_only(
        name in arb_valid_need_name(),
        max_entry_bytes in 1_u64..=1_048_576_u64,
        ordering in arb_journal_ordering(),
    ) {
        let ord_str = ordering.as_str();
        let toml = format!(
            "[storage.needs.{name}]\nkind = \"durable_journal\"\nscope = \"world_run\"\nordering = \"{ord_str}\"\nmax_entry_bytes = {max_entry_bytes}\nretention = \"forever\"\n"
        );
        let parsed = match storage_needs_from_app_toml(&toml) {
            Ok(v) => v,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected parse error: {e}"))),
        };
        prop_assert!(!parsed.is_empty());
        prop_assert!(!parsed.is_ephemeral_only());
        let need = match parsed.needs.get(&name) {
            Some(n) => n,
            None => return Err(TestCaseError::fail("missing parsed need entry")),
        };
        prop_assert_eq!(need.spec.kind(), NeedKind::DurableJournal);
        prop_assert!(need.required);
    }

    #[test]
    fn unknown_need_kind_is_rejected(
        name in arb_valid_need_name(),
        bad_kind in "[a-z]{3,10}_invalid",
    ) {
        let toml = format!("[storage.needs.{name}]\nkind = \"{bad_kind}\"\n");
        let res = storage_needs_from_app_toml(&toml);
        let is_unknown = matches!(
            res,
            Err(StorageNeedsError::UnknownKind { ref need, ref kind })
                if need == &name && kind == &bad_kind
        );
        prop_assert!(is_unknown, "expected UnknownKind, got {:?}", res);
    }

    #[test]
    fn invalid_need_name_starting_with_digit_is_rejected(
        digit in 0_u8..=9_u8,
        tail in "[a-z0-9_]{0,10}",
    ) {
        let bad_name = format!("{digit}{tail}");
        let toml = format!(
            "[storage.needs.\"{bad_name}\"]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        let res = storage_needs_from_app_toml(&toml);
        prop_assert!(
            matches!(res, Err(StorageNeedsError::InvalidName(ref n)) if n == &bad_name),
            "expected InvalidName, got {:?}",
            res
        );
    }

    #[test]
    fn mcp_gateway_alias_for_hygiene_idempotency_and_slash_invariance(raw in ".*") {
        let a = alias_for(&raw);
        prop_assert!(!a.is_empty());
        prop_assert!(a.len() <= 32);
        prop_assert!(a.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!a.trim_matches('_').is_empty());
        prop_assert_eq!(alias_for(&a), a.clone());

        // Slash invariance holds for the trimmed target (alias_for trims
        // first): a trailing whitespace char is trimmed from the bare
        // target but shielded by the appended slash, where it maps to '_'.
        let trimmed_raw = raw.trim();
        let with_slash = format!("{trimmed_raw}/");
        prop_assert_eq!(alias_for(&with_slash), a);
    }

    #[test]
    fn mcp_gateway_alias_for_punctuation_only_falls_back_to_mcp(
        punct in "[_/:\\.\\-\\s]{0,24}",
    ) {
        prop_assert_eq!(alias_for(&punct), "mcp");
    }
}
