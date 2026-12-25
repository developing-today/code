#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
