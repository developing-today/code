#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_currency_registry::{
    AccountCluster, AccountKind, AccountSpec, CURRENCY_RANGE_START, ClusterError, CreateOutcome,
    CurrencyRecord, CurrencyStatus, Factory, SupplyPolicy, account_spec, derive_account_id,
};

struct MockCluster {
    created: BTreeSet<u128>,
}

impl AccountCluster for MockCluster {
    fn create_account(&mut self, spec: &AccountSpec) -> Result<CreateOutcome, ClusterError> {
        if self.created.insert(spec.id) {
            Ok(CreateOutcome::Created)
        } else {
            Ok(CreateOutcome::Exists)
        }
    }
}

#[test]
fn derive_account_id_is_deterministic_nonzero_and_domain_separated() {
    let a = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "");
    let b = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "");
    let c = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "alt");
    let d = derive_account_id(CURRENCY_RANGE_START, AccountKind::Issuer, "alice", "");

    assert_ne!(a, 0);
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_ne!(a, d);
}

#[test]
fn account_spec_assigns_kind_flags_and_preserves_metadata() {
    let spec = account_spec(CURRENCY_RANGE_START, AccountKind::Holder, "bob", "primary");
    assert_eq!(spec.ledger_id, CURRENCY_RANGE_START);
    assert_eq!(spec.kind, AccountKind::Holder);
    assert_eq!(spec.owner_id, "bob");
    assert_eq!(spec.salt, "primary");
    assert_eq!(spec.flags, AccountKind::Holder.flags());
}

#[test]
fn ensure_currency_accounts_is_idempotent_across_retries() {
    let mut cluster = MockCluster {
        created: BTreeSet::new(),
    };
    let currency = CurrencyRecord {
        ledger_id: CURRENCY_RANGE_START,
        currency_id: "usd-test".to_owned(),
        name: "Test Dollar".to_owned(),
        symbol: "TUSD".to_owned(),
        scale: 2,
        issuer_id: "issuer-1".to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: None,
            policy_uri: None,
        },
        status: CurrencyStatus::Active,
        graph_object_id: None,
    };

    let first = Factory::ensure_currency_accounts(&mut cluster, &currency, "lp-1", &["in", "out"])
        .unwrap();
    let second = Factory::ensure_currency_accounts(&mut cluster, &currency, "lp-1", &["in", "out"])
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(first.liquidity.len(), 2);
    assert_eq!(cluster.created.len(), 5);
}
