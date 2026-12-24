#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_currency_registry::{
    CurrencyStatus, InMemoryStore, RegisterCurrency, Registry, RegistryError, SupplyPolicy,
};

fn currency_input(id: &str, symbol: &str, issuer: &str) -> RegisterCurrency {
    RegisterCurrency {
        currency_id: id.to_owned(),
        name: format!("Currency {symbol}"),
        symbol: symbol.to_owned(),
        scale: 2,
        issuer_id: issuer.to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: Some(1_000_000),
            policy_uri: None,
        },
        graph_object_id: None,
    }
}

#[test]
fn register_currency_and_grant_minter_enforce_issuer_only_rule() {
    let mut reg = Registry::new(InMemoryStore::new());
    let rec = reg
        .register_currency(currency_input("gold", "GLD", "issuer-a"))
        .unwrap();
    assert_eq!(rec.status, CurrencyStatus::Active);
    assert_eq!(reg.resolve("gold").unwrap().ledger_id, rec.ledger_id);

    assert!(matches!(
        reg.grant_minter("gold", "minter-1", "intruder"),
        Err(RegistryError::NotIssuer { .. })
    ));
    reg.grant_minter("gold", "minter-1", "issuer-a").unwrap();
    assert_eq!(reg.minters("gold"), vec!["minter-1".to_owned()]);
}

#[test]
fn freeze_and_sunset_transitions_enforce_terminal_sunset_invariant() {
    let mut reg = Registry::new(InMemoryStore::new());
    reg.register_currency(currency_input("silver", "SLV", "issuer-b"))
        .unwrap();

    let frozen = reg.freeze_currency("silver", "issuer-b").unwrap();
    assert_eq!(frozen.status, CurrencyStatus::Frozen);

    let sunset = reg.sunset_currency("silver", "issuer-b").unwrap();
    assert_eq!(sunset.status, CurrencyStatus::Sunset);

    // Terminal sunset cannot move back to frozen.
    assert!(matches!(
        reg.freeze_currency("silver", "issuer-b"),
        Err(RegistryError::InvalidTransition {
            from: CurrencyStatus::Sunset,
            to: CurrencyStatus::Frozen,
            ..
        })
    ));
}

#[test]
fn duplicate_currency_id_or_symbol_does_not_burn_ledger_ids() {
    let mut reg = Registry::new(InMemoryStore::new());
    let first = reg
        .register_currency(currency_input("c1", "SYM", "issuer-a"))
        .unwrap();
    assert!(
        reg.register_currency(currency_input("c1", "OTH", "issuer-a"))
            .is_err()
    );
    assert!(
        reg.register_currency(currency_input("c2", "SYM", "issuer-a"))
            .is_err()
    );

    let next = reg
        .register_currency(currency_input("c2", "NEW", "issuer-a"))
        .unwrap();
    assert_eq!(next.ledger_id, first.ledger_id + 1);
}
