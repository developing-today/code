//! Unified currency control-plane standards tests for deterministic account
//! derivation, transfer-code ranges, ledger kind bounds, and grant lifecycle
//! (`id-currency-registry`, Lane A 20261231-2210z; Refs #2062, #2318, #2294).

use std::collections::BTreeSet;

use id_currency_registry::factory::transfer_code::{self, TransferClass};
use id_currency_registry::{
    ACCOUNT_DOMAIN_SEP, AccountCluster, AccountKind, AccountSpec, CLAWBACK_TRANSFER_CODE,
    CURRENCY_RANGE_START, ClusterError, CreateOutcome, CurrencyRecord, CurrencyStatus,
    DEFAULT_TIMEOUT_SLACK_SECONDS, Factory, FactoryError, GRANT_TRANSFER_CODE, GrantConfig,
    GrantError, GrantService, GrantState, InMemoryGrantStore, LEDGER_ID_MAX, LedgerKind,
    PLATFORM_OWNER_ID, RegisterGrant, SYSTEM_RANGE_END, StubLedger, SupplyPolicy, account_spec,
    derive_account_id, steam_key_hash, steam_key_hash_u64,
};

#[derive(Debug, Default)]
struct RecordingCluster {
    created: BTreeSet<u128>,
    specs: Vec<AccountSpec>,
    fail_on_call: Option<usize>,
    calls: usize,
}

impl AccountCluster for RecordingCluster {
    fn create_account(&mut self, spec: &AccountSpec) -> Result<CreateOutcome, ClusterError> {
        self.calls += 1;
        if self.fail_on_call == Some(self.calls) {
            return Err(ClusterError {
                message: "simulated transient cluster unavailability".to_owned(),
            });
        }
        self.specs.push(spec.clone());
        if self.created.insert(spec.id) {
            Ok(CreateOutcome::Created)
        } else {
            Ok(CreateOutcome::Exists)
        }
    }
}

fn sample_currency(ledger_id: u32) -> CurrencyRecord {
    CurrencyRecord {
        ledger_id,
        currency_id: "gem-credits".to_owned(),
        name: "Gem Credits".to_owned(),
        symbol: "GEM".to_owned(),
        scale: 2,
        issuer_id: "issuer-core".to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: Some(10_000_000),
            policy_uri: None,
        },
        status: CurrencyStatus::Active,
        graph_object_id: None,
    }
}

#[test]
fn ledger_kind_ranges_and_account_derivation_are_disjoint_and_deterministic() {
    assert_eq!(SYSTEM_RANGE_END + 1, CURRENCY_RANGE_START);
    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );
    assert!(!LedgerKind::System.contains(0));
    assert!(LedgerKind::System.contains(1));
    assert!(LedgerKind::Tenancy.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::Tenancy.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::Currency.contains(LEDGER_ID_MAX));
    assert_eq!(LedgerKind::Currency.as_str(), "currency");
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");

    assert_eq!(ACCOUNT_DOMAIN_SEP, "id-currency/account/v1");
    assert_eq!(PLATFORM_OWNER_ID, "platform");

    // Length-prefixed BLAKE3 derivation prevents owner/salt boundary ambiguity.
    let id_ab_c = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "ab", "c");
    let id_a_bc = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "a", "bc");
    assert_ne!(id_ab_c, id_a_bc);
    assert_eq!(
        id_ab_c,
        derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "ab", "c")
    );

    let holder_spec = account_spec(CURRENCY_RANGE_START, AccountKind::Holder, "acct-1", "");
    assert_eq!(holder_spec.ledger_id, CURRENCY_RANGE_START);
    assert!(holder_spec.flags.debits_must_not_exceed_credits);
    assert!(!holder_spec.flags.credits_must_not_exceed_debits);
    assert!(holder_spec.flags.history);

    let issuer_spec = account_spec(CURRENCY_RANGE_START, AccountKind::Issuer, "issuer-1", "");
    assert!(!issuer_spec.flags.debits_must_not_exceed_credits);
    assert!(!issuer_spec.flags.history);
}

#[test]
fn factory_ensure_currency_accounts_recovers_idempotently_after_transient_error()
-> Result<(), FactoryError> {
    let currency = sample_currency(CURRENCY_RANGE_START + 42);
    let mut cluster = RecordingCluster {
        fail_on_call: Some(3),
        ..RecordingCluster::default()
    };

    let err = Factory::ensure_currency_accounts(
        &mut cluster,
        &currency,
        "lp-primary",
        &["buy", "sell"],
    );
    assert!(matches!(err, Err(FactoryError::Cluster(_))));
    assert_eq!(cluster.created.len(), 2);

    cluster.fail_on_call = None;
    let accounts = Factory::ensure_currency_accounts(
        &mut cluster,
        &currency,
        "lp-primary",
        &["buy", "sell"],
    )?;
    let repeat = Factory::ensure_currency_accounts(
        &mut cluster,
        &currency,
        "lp-primary",
        &["buy", "sell"],
    )?;
    assert_eq!(accounts, repeat);
    assert_eq!(cluster.created.len(), 5);
    assert_eq!(accounts.all_account_ids().len(), 5);
    assert_eq!(
        accounts.liquidity_for("buy"),
        Some(derive_account_id(
            currency.ledger_id,
            AccountKind::Liquidity,
            "lp-primary",
            "buy",
        ))
    );
    assert_eq!(accounts.liquidity_for("none"), None);
    Ok(())
}

#[test]
fn transfer_code_classification_and_grant_constants_align() {
    assert_eq!(
        transfer_code::classify(GRANT_TRANSFER_CODE),
        TransferClass::PendingHoldRedemption
    );
    assert_eq!(
        transfer_code::classify(CLAWBACK_TRANSFER_CODE),
        TransferClass::Correction
    );
    assert_eq!(DEFAULT_TIMEOUT_SLACK_SECONDS, 72 * 60 * 60);

    let all_reserved = [
        TransferClass::Issuance,
        TransferClass::HolderTransfer,
        TransferClass::ConversionLeg,
        TransferClass::Fee,
        TransferClass::Correction,
        TransferClass::PendingHoldRedemption,
    ];
    for class in all_reserved {
        assert!(class.is_reserved());
        if let Some((start, end)) = class.range() {
            assert!(start <= end);
            assert_eq!(transfer_code::classify(start), class);
            assert_eq!(transfer_code::classify(end), class);
        } else {
            assert!(class.range().is_some());
        }
    }
    assert!(!TransferClass::Unreserved.is_reserved());
    assert_eq!(transfer_code::classify(0), TransferClass::Unreserved);
    assert_eq!(transfer_code::classify(0x7000), TransferClass::Unreserved);
}

#[test]
fn grant_service_idempotent_register_partial_refund_vest_and_late_clawback()
-> Result<(), GrantError> {
    let ledger = CURRENCY_RANGE_START + 7;
    let pool_id = derive_account_id(ledger, AccountKind::Issuer, "issuer-core", "grant-pool");
    let holder_id = derive_account_id(ledger, AccountKind::Holder, "user-42", "");

    let hash_a = steam_key_hash("STEAM-KEY-ALPHA-001");
    let hash_b = steam_key_hash("STEAM-KEY-ALPHA-002");
    assert_ne!(hash_a, hash_b);
    assert_eq!(
        steam_key_hash_u64(&hash_a),
        u64::from_be_bytes([
            hash_a[0], hash_a[1], hash_a[2], hash_a[3], hash_a[4], hash_a[5], hash_a[6], hash_a[7]
        ])
    );

    let mut svc = GrantService::new(
        InMemoryGrantStore::new(),
        StubLedger::new(),
        GrantConfig::new(14 * 24 * 60 * 60),
    );

    // Zero-amount registration must fail cleanly.
    let zero_req = RegisterGrant {
        steam_key: "STEAM-ZERO".to_owned(),
        user_id: "user-42".to_owned(),
        ledger,
        amount: 0,
        grant_pool_account_id: pool_id,
        holder_account_id: holder_id,
    };
    assert_eq!(
        svc.register(&zero_req, 1_000),
        Err(GrantError::InvalidAmount {
            attempted: 0,
            grant_amount: 0,
        })
    );

    // Idempotent registration on steam_key_hash.
    let req = RegisterGrant {
        steam_key: "STEAM-KEY-ALPHA-001".to_owned(),
        user_id: "user-42".to_owned(),
        ledger,
        amount: 1_000,
        grant_pool_account_id: pool_id,
        holder_account_id: holder_id,
    };
    let g1 = svc.register(&req, 1_000)?;
    let g1_dup = svc.register(&req, 1_005)?;
    assert_eq!(g1.id, g1_dup.id);
    assert_eq!(g1.state, GrantState::Pending);
    assert!(!g1.state.is_resolved());
    assert_eq!(svc.ledger().credits_pending(holder_id), 1_000);
    assert_eq!(svc.ledger().credits_posted(holder_id), 0);

    // Partial refund voids original and reissues remainder with correction_of lineage.
    let (voided, reissued) = svc.refund_partial(g1.id, 400, pool_id, holder_id, 1_200)?;
    assert_eq!(voided.state, GrantState::Voided);
    assert!(voided.state.is_resolved());
    assert_eq!(reissued.state, GrantState::Pending);
    assert_eq!(reissued.amount, 600);
    assert_eq!(reissued.correction_of, Some(g1.id));
    assert_eq!(reissued.window_ends_at, g1.window_ends_at);
    assert_eq!(svc.ledger().credits_pending(holder_id), 600);

    // Vesting the reissued grant posts the full 600 balance.
    let posted = svc.vest(reissued.id, reissued.window_ends_at + 1)?;
    assert_eq!(posted.state, GrantState::Posted);
    assert_eq!(svc.ledger().credits_pending(holder_id), 0);
    assert_eq!(svc.ledger().credits_posted(holder_id), 600);

    // Second vest returns AlreadyResolved.
    assert_eq!(
        svc.vest(reissued.id, reissued.window_ends_at + 10),
        Err(GrantError::AlreadyResolved {
            grant_id: reissued.id,
            state: GrantState::Posted,
        })
    );

    // Late refund claws back posted balance cleanly when holder has funds.
    let settled = svc.refund_late(reissued.id, 600, pool_id, holder_id, reissued.window_ends_at + 20)?;
    assert_eq!(settled.state, GrantState::ClawbackSettled);
    assert_eq!(svc.ledger().credits_posted(holder_id), 0);
    assert_eq!(svc.grants_for_user("user-42").len(), 2);
    Ok(())
}
