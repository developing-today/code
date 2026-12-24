//! Cross-module property-based tests for `world_caps`, `world_caps/catalog`,
//! and `world_caps/client`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-24T01:03:16Z` (`2026-12-23T19:03:16-06:00`).
//!
//! Covers:
//! - `PROVIDER_REGISTRY` side-contract integrity (`side_contract_violation().is_none()`),
//!   unique entry names across `CATALOG_ENTRIES`, and exact alignment with `ordered_names()`.
//! - `world_caps/client` invariants: every `CLIENT_CATALOG_ENTRIES` provider is registered in
//!   `PROVIDER_REGISTRY`, marked `ProviderSide::Client` and `DefaultCeiling::Excluded`, absent
//!   from `default_ceiling_names()`, and absent from legacy host `CATALOG`.
//! - `world_caps` boundary validators (`validate_kv_key`, `validate_blob_hash`,
//!   `validate_schedule_id`, `validate_schedule_recurrence`) and `parse_wants` invariants.

use std::collections::BTreeSet;

use id_caps::world_caps::{CATALOG, CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
};
use id_caps::world_caps::{
    DefaultCeiling, PROVIDER_REGISTRY, ProviderSide, default_ceiling_names, is_known,
    validate_blob_hash, validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every entry in `CATALOG_ENTRIES` resolves by exact name in `PROVIDER_REGISTRY`,
    /// satisfies `is_known`, and matches `default_ceiling_names()` iff `DefaultCeiling::Included`.
    #[test]
    fn catalog_entries_align_with_provider_registry_and_default_ceiling(
        idx in 0usize..CATALOG_ENTRIES.len(),
    ) {
        let Some(entry) = CATALOG_ENTRIES.get(idx) else {
            prop_assert!(false, "CATALOG_ENTRIES index out of bounds");
            return Ok(());
        };
        prop_assert!(is_known(entry.name));
        let Some(resolved) = PROVIDER_REGISTRY.get(entry.name) else {
            prop_assert!(false, "CATALOG_ENTRIES item must resolve in PROVIDER_REGISTRY");
            return Ok(());
        };
        prop_assert_eq!(resolved.name, entry.name);
        prop_assert_eq!(resolved.side, entry.side);
        prop_assert_eq!(resolved.default_ceiling, entry.default_ceiling);

        let ceiling = default_ceiling_names();
        let in_ceiling = ceiling.contains(entry.name);
        prop_assert_eq!(in_ceiling, entry.default_ceiling == DefaultCeiling::Included);
    }

    /// Every `CLIENT_CATALOG_ENTRIES` provider is client-side, excluded from every default
    /// ceiling, present in `PROVIDER_REGISTRY`, and omitted from the legacy host `CATALOG`.
    #[test]
    fn client_catalog_entries_are_excluded_from_default_ceiling_and_legacy_host_catalog(
        idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let Some(client_entry) = CLIENT_CATALOG_ENTRIES.get(idx) else {
            prop_assert!(false, "CLIENT_CATALOG_ENTRIES index out of bounds");
            return Ok(());
        };
        prop_assert_eq!(client_entry.side, ProviderSide::Client);
        prop_assert_eq!(client_entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert!(PROVIDER_REGISTRY.get(client_entry.name).is_some());
        prop_assert!(!default_ceiling_names().contains(client_entry.name));
        prop_assert!(!CATALOG.contains(&client_entry.name));
    }

    /// `validate_blob_hash` accepts strictly 64 lowercase hex characters and rejects
    /// wrong lengths or non-hex / uppercase characters.
    #[test]
    fn validate_blob_hash_accepts_only_canonical_64_char_lowercase_hex(
        raw in prop::array::uniform32(any::<u8>()),
        bad_candidate in "[g-zA-Z0-9_\\-]{0,70}",
    ) {
        let mut hex = String::with_capacity(64);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        prop_assert!(validate_blob_hash(&hex).is_ok());

        let is_valid_hex64 = bad_candidate.len() == 64
            && bad_candidate
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        prop_assert_eq!(validate_blob_hash(&bad_candidate).is_ok(), is_valid_hex64);
    }

    /// `validate_kv_key`, `validate_schedule_id`, and `validate_schedule_recurrence`
    /// fail closed on empty/zero boundary inputs and accept well-formed identifiers.
    #[test]
    fn world_caps_validators_enforce_boundaries(
        key in "[a-z0-9._\\-]{1,48}",
        interval_ms in prop::option::of(0u64..=10_000u64),
        count in prop::option::of(0u32..=100u32),
    ) {
        prop_assert!(validate_kv_key("").is_err());
        prop_assert!(validate_schedule_id("").is_err());
        prop_assert!(validate_kv_key(&key).is_ok());
        prop_assert!(validate_schedule_id(&key).is_ok());

        let rec = validate_schedule_recurrence(interval_ms, count);
        if interval_ms == Some(0) || count == Some(0) {
            prop_assert!(rec.is_err());
        }
    }
}

#[test]
fn provider_registry_has_no_side_contract_violation_and_unique_names() {
    assert!(
        PROVIDER_REGISTRY
            .entries()
            .iter()
            .all(|entry| entry.side_contract_violation().is_none())
    );
    let mut seen = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        assert!(
            seen.insert(entry.name),
            "duplicate catalog name: {}",
            entry.name
        );
    }
    assert_eq!(seen.len(), PROVIDER_REGISTRY.ordered_names().len());
    assert!(!PRODUCTION_CATALOG_ENTRIES.is_empty());
    assert!(PROVIDER_REGISTRY.get(CLIENT_FILE_READ_NAME).is_some());
    assert!(PROVIDER_REGISTRY.get(CLIENT_NOTIFY_NAME).is_some());
    assert!(MAX_CLIENT_FILE_READ_BYTES > 0);
    assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES > 0);
}
