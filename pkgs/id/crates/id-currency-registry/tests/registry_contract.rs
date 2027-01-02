#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! # ABI.md Drift Audit (`2027-01-01T05:33:18Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `2cfe223e32b931e0ffd3e8a535d668e84f3c8ea5`.
//!
//! - **Surface**: Pure Rust `id-currency-registry` contract test covering currency registration,
//!   minter, and status lifecycle; defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest ABI surface is touched.

use id_currency_registry::registry::{
    CurrencyStatus, RegisterCurrency, Registry, RegistryError, SupplyPolicy,
};
use id_currency_registry::store::InMemoryStore;

#[test]
fn registry_currency_registration_minter_and_status_lifecycle() {
    let mut reg = Registry::new(InMemoryStore::new());
    let rec = reg
        .register_currency(RegisterCurrency {
            currency_id: "gold".to_owned(),
            name: "Gold Coin".to_owned(),
            symbol: "GLD".to_owned(),
            scale: 2,
            issuer_id: "issuer-1".to_owned(),
            supply_policy: SupplyPolicy {
                mintable: true,
                cap: Some(1_000_000),
                policy_uri: None,
            },
            graph_object_id: None,
        })
        .unwrap();

    assert_eq!(rec.status, CurrencyStatus::Active);
    assert_eq!(reg.resolve("gold").unwrap().symbol, "GLD");

    reg.grant_minter("gold", "minter-1", "issuer-1").unwrap();
    assert!(reg.minters("gold").contains(&"minter-1".to_owned()));

    let not_issuer = reg
        .grant_minter("gold", "minter-2", "stranger")
        .unwrap_err();
    assert!(matches!(not_issuer, RegistryError::NotIssuer { .. }));

    reg.freeze_currency("gold", "issuer-1").unwrap();
    assert_eq!(reg.resolve("gold").unwrap().status, CurrencyStatus::Frozen);

    reg.sunset_currency("gold", "issuer-1").unwrap();
    assert_eq!(reg.resolve("gold").unwrap().status, CurrencyStatus::Sunset);

    let invalid = reg.freeze_currency("gold", "issuer-1").unwrap_err();
    assert!(matches!(invalid, RegistryError::InvalidTransition { .. }));
}

// ABI.md drift audit (2027-01-02T18:27:06Z, base a12c9b0da6a7, model Gemini):
// Re-verified pure-Rust id-currency-registry contract test (Registry, RegisterCurrency, CurrencyStatus, RegistryError, SupplyPolicy, InMemoryStore). Zero C/Roc FFI or ABI symbols; no ABI.md drift.
// Verified statically (compiled_by_producer: false); Refs #20792, Refs #20785.
