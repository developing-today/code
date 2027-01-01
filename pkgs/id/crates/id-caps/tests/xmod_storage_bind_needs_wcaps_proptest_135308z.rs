//! Cross-module property-based tests for `storage_binding`, `storage_needs`,
//! and `world_caps` (run `20261224-135308z`).
//!
//! Refs #4403, Refs #25105.
//!
//! ABI.md drift audit (Run 20270101-101352, base 7955e3f3a606):
//! Pure Rust `id-caps` cross-module property-based test suite for
//! `storage_binding`, `storage_needs`, and `world_caps`; no `extern "C"`,
//! `#[no_mangle]`, or Roc host/WASM linear-memory FFI surface is used here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use std::collections::BTreeSet;

use id_caps::storage_binding::{StoreBackend, StoreDurability};
use id_caps::storage_needs::{JournalOrdering, NeedKind, storage_needs_from_app_toml};
use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationSource, MAX_KV_KEY_BYTES, MAX_SCHEDULE_ID_BYTES,
    PROVIDER_REGISTRY, ProviderRegistry, validate_kv_key, validate_schedule_id,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `storage_binding` & `storage_needs`: enum string round-trips are bijective
    /// for `StoreBackend`, `StoreDurability`, `NeedKind`, and `JournalOrdering`,
    /// and unknown names parse to `None`.
    #[test]
    fn prop_storage_enums_bijection_and_scratch_parse(
        backend_idx in 0usize..StoreBackend::ALL.len(),
        dur_idx in 0usize..StoreDurability::ALL.len(),
        kind_idx in 0usize..NeedKind::ALL.len(),
        ord_idx in 0usize..JournalOrdering::ALL.len(),
        unknown_str in "invalid_[a-z]{3,10}",
    ) {
        let backend = StoreBackend::ALL[backend_idx];
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreBackend::parse(&unknown_str), None);

        let dur = StoreDurability::ALL[dur_idx];
        prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
        prop_assert_eq!(StoreDurability::parse(&unknown_str), None);

        let kind = NeedKind::ALL[kind_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(NeedKind::parse(&unknown_str), None);

        let ord = JournalOrdering::ALL[ord_idx];
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        prop_assert_eq!(JournalOrdering::parse(&unknown_str), None);

        // Minimal app.toml with no storage needs parses as empty and ephemeral-only.
        let parsed = match storage_needs_from_app_toml("[app]\nname = \"demo\"\n") {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("empty needs parse failed: {err:?}"))),
        };
        prop_assert!(parsed.is_empty());
        prop_assert!(parsed.is_ephemeral_only());
    }

    /// `world_caps`: `CapLedger` enforces intersection of granted and allowed ceiling,
    /// `validate_kv_key` / `validate_schedule_id` enforce non-empty and max-byte bounds,
    /// and `LocationSource` round-trips cleanly.
    #[test]
    fn prop_world_caps_ledger_and_validators(
        granted_read in any::<bool>(),
        allowed_read in any::<bool>(),
        grant_on_use in any::<bool>(),
        key_len in 0usize..=(MAX_KV_KEY_BYTES + 16),
        sched_len in 0usize..=(MAX_SCHEDULE_ID_BYTES + 16),
    ) {
        let mut granted = BTreeSet::new();
        if granted_read {
            granted.insert("records.read".to_owned());
        }
        let mut allowed = BTreeSet::new();
        if allowed_read {
            allowed.insert("records.read".to_owned());
        }
        let mut ledger = CapLedger::new(granted, grant_on_use);
        ledger.set_allowed(allowed);

        let eff = ledger.effective();
        prop_assert_eq!(eff.contains("records.read"), granted_read && allowed_read);

        let decision = ledger.decide("records.read");
        if !allowed_read {
            prop_assert_eq!(decision, Decision::Deny(CapError::outside_ceiling()));
        } else if granted_read {
            prop_assert_eq!(decision, Decision::Allow);
        } else if grant_on_use {
            prop_assert_eq!(decision, Decision::AllowAndGrant);
        } else {
            prop_assert_eq!(decision, Decision::Deny(CapError::denied()));
        }

        // KV key validator boundary.
        let kv_key = "k".repeat(key_len);
        let kv_ok = (1..=MAX_KV_KEY_BYTES).contains(&key_len);
        prop_assert_eq!(validate_kv_key(&kv_key).is_ok(), kv_ok);

        // Schedule ID validator boundary.
        let sched_id = "s".repeat(sched_len);
        let sched_ok = (1..=MAX_SCHEDULE_ID_BYTES).contains(&sched_len);
        prop_assert_eq!(validate_schedule_id(&sched_id).is_ok(), sched_ok);

        // LocationSource round-trip.
        for src in [
            LocationSource::Gnss,
            LocationSource::Network,
            LocationSource::CallerSupplied,
        ] {
            prop_assert_eq!(LocationSource::parse(src.as_str()), Some(src));
        }

        // Production registry has no side contract violations.
        let prod = PROVIDER_REGISTRY;
        prop_assert!(!prod.entries().is_empty());
        for entry in prod.entries() {
            prop_assert!(entry.side_contract_violation().is_none());
        }
    }
}
