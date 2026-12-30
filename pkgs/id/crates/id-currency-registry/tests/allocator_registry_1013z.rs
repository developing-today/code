#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_currency_registry::CURRENCY_RANGE_START;
use id_currency_registry::registry::{
    CurrencyStatus, RegisterCurrency, Registry, RegistryError, SupplyPolicy,
};
use id_currency_registry::store::InMemoryStore;

fn sample_currency(currency_id: &str, symbol: &str, issuer_id: &str) -> RegisterCurrency {
    RegisterCurrency {
        currency_id: currency_id.to_owned(),
        name: format!("Currency {currency_id}"),
        symbol: symbol.to_owned(),
        scale: 2,
        issuer_id: issuer_id.to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: Some(1_000_000),
            policy_uri: None,
        },
        graph_object_id: None,
    }
}

#[test]
fn rejected_duplicate_registrations_do_not_burn_ledger_ids() {
    let mut reg = Registry::new(InMemoryStore::new());
    let first = reg
        .register_currency(sample_currency("cur-alpha", "ALP", "issuer-1"))
        .unwrap();
    assert_eq!(first.ledger_id, CURRENCY_RANGE_START);
    assert_eq!(first.status, CurrencyStatus::Active);
    assert!(reg.is_issuer("cur-alpha", "issuer-1"));

    // Duplicate currency_id must fail without consuming a ledger id.
    let dup_id = reg.register_currency(sample_currency("cur-alpha", "ALP2", "issuer-2"));
    assert!(matches!(dup_id, Err(RegistryError::Store(_))));

    // Duplicate symbol under the same issuer must fail without consuming a ledger id.
    let dup_sym = reg.register_currency(sample_currency("cur-alpha-2", "ALP", "issuer-1"));
    assert!(matches!(dup_sym, Err(RegistryError::Store(_))));

    // Same symbol under a different issuer succeeds and gets the immediate next ledger id.
    let second = reg
        .register_currency(sample_currency("cur-beta", "ALP", "issuer-2"))
        .unwrap();
    assert_eq!(second.ledger_id, CURRENCY_RANGE_START + 1);
    assert_eq!(
        reg.resolve_by_ledger(second.ledger_id)
            .map(|c| c.currency_id.as_str()),
        Some("cur-beta")
    );
}

#[test]
fn minter_grants_and_lifecycle_transitions_enforce_issuer_and_sunset_terminality() {
    assert_eq!(CurrencyStatus::Active.as_str(), "active");
    assert_eq!(CurrencyStatus::Frozen.as_str(), "frozen");
    assert_eq!(CurrencyStatus::Sunset.as_str(), "sunset");
    assert!(CurrencyStatus::Active.allows_writes());
    assert!(!CurrencyStatus::Frozen.allows_writes());
    assert!(!CurrencyStatus::Sunset.allows_writes());
    assert!(CurrencyStatus::Sunset.is_terminal());
    assert!(!CurrencyStatus::Sunset.can_transition_to(CurrencyStatus::Frozen));

    let mut reg = Registry::new(InMemoryStore::new());
    reg.register_currency(sample_currency("cur-life", "LIF", "issuer-1"))
        .unwrap();

    // Non-issuer cannot grant minter or freeze.
    assert!(matches!(
        reg.grant_minter("cur-life", "minter-a", "intruder"),
        Err(RegistryError::NotIssuer { .. })
    ));
    assert!(matches!(
        reg.freeze_currency("cur-life", "intruder"),
        Err(RegistryError::NotIssuer { .. })
    ));

    // Issuer grants minter.
    reg.grant_minter("cur-life", "minter-a", "issuer-1")
        .unwrap();
    assert!(reg.is_minter("cur-life", "minter-a"));
    assert_eq!(reg.minters("cur-life"), vec!["minter-a".to_owned()]);

    // Active -> Frozen (idempotent) -> Sunset (terminal).
    let frozen = reg.freeze_currency("cur-life", "issuer-1").unwrap();
    assert_eq!(frozen.status, CurrencyStatus::Frozen);
    let frozen_again = reg.freeze_currency("cur-life", "issuer-1").unwrap();
    assert_eq!(frozen_again.status, CurrencyStatus::Frozen);

    let sunset = reg.sunset_currency("cur-life", "issuer-1").unwrap();
    assert_eq!(sunset.status, CurrencyStatus::Sunset);
    assert!(matches!(
        reg.freeze_currency("cur-life", "issuer-1"),
        Err(RegistryError::InvalidTransition {
            from: CurrencyStatus::Sunset,
            to: CurrencyStatus::Frozen,
            ..
        })
    ));
}
