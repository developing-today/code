//! Property-based tests for `abuse_terms`, `ceiling_audit`, and `storage_binding`.
//!
//! Covers rate-limit term boundary validation and default policy soundness,
//! default registry ceiling audit invariants and purity ceilings, and storage
//! backend/durability parsing round-trips plus fail-closed TOML binding checks.
//!
//! ABI.md drift audit (Run 20270101-081820, base e64b7e93899b):
//! Pure Rust `id-caps` property-based test suite for `abuse_terms`,
//! `ceiling_audit`, and `storage_binding`; no `extern "C"`, `#[no_mangle]`,
//! or Roc host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::ceiling_audit::{audit_default_registry, audit_default_registry_with_purity_ceiling};
use id_caps::storage_binding::{
    StoragePlane, StoreBackend, StoreDurability, bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::StorageNeeds;
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::UnscopedImpure),
    ]
}

proptest! {
    #[test]
    fn rate_terms_validation_matches_bounds(
        burst in 0u32..=(MAX_BURST + 100),
        window_secs in 0u32..=(MAX_WINDOW_SECS + 100),
    ) {
        let terms = RateTerms::new(burst, window_secs);
        // Production also requires burst >= window_secs (never refill).
        let valid = burst >= 1
            && burst <= MAX_BURST
            && window_secs >= 1
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;
        prop_assert_eq!(terms.validate().is_ok(), valid);

        let abuse = AbuseTerms { chat: terms };
        prop_assert_eq!(abuse.validate().is_ok(), valid);
    }

    #[test]
    fn ceiling_audit_default_registry_is_consistent_across_purity_ceilings(
        ceiling in arb_purity_level(),
    ) {
        let base = audit_default_registry();
        prop_assert!(!base.entries.is_empty());
        let with_ceiling = audit_default_registry_with_purity_ceiling(ceiling);
        prop_assert_eq!(base.entries.len(), with_ceiling.entries.len());

        for finding in &with_ceiling.findings {
            prop_assert!(!finding.provider_name().is_empty());
        }
        let default_count = base.in_default_ceiling().count();
        prop_assert!(default_count <= base.entries.len());
    }

    #[test]
    fn storage_binding_enums_roundtrip_and_empty_plane_binds_empty_needs(
        bad_token in "unknown_[a-z0-9]{1,12}",
        orphan_need in "[a-z][a-z0-9_]{0,12}",
    ) {
        for backend in StoreBackend::ALL {
            prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
            prop_assert_eq!(backend.to_string(), backend.as_str());
        }
        prop_assert_eq!(StoreBackend::parse(&bad_token), None);

        for dur in StoreDurability::ALL {
            prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
            prop_assert_eq!(dur.to_string(), dur.as_str());
        }
        prop_assert_eq!(StoreDurability::parse(&bad_token), None);

        // Empty needs with an orphan binding records the orphan cleanly.
        let mut bindings = BTreeMap::new();
        bindings.insert(orphan_need.clone(), "store_a".to_owned());
        let plane = StoragePlane {
            stores: BTreeMap::new(),
            bindings,
        };
        let needs = StorageNeeds::default();
        let report = bind_storage_needs(&needs, &plane);
        prop_assert!(report.is_launch_ready(&needs));
        prop_assert_eq!(report.shortfall_count(), 0);
        prop_assert_eq!(report.orphan_bindings, vec![orphan_need]);

        // TOML binding pointing to an undeclared store fails closed.
        let bad_toml = format!(
            "[storage.stores]\n[storage.bindings]\nneed_a = \"{bad_token}\"\n"
        );
        prop_assert!(storage_plane_from_toml(&bad_toml).is_err());
    }
}
