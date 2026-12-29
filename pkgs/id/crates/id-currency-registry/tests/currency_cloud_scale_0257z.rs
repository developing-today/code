//! Control-plane scalability, idempotent account derivation, grant-store
//! indexing, and monotonic allocator invariants for `id-currency-registry`
//! (Refs #2062, #2317, #2318).

use std::collections::BTreeSet;
use std::error::Error;

use id_currency_registry::factory::{
    AccountCluster, AccountSpec, ClusterError, CreateOutcome, Factory, account_spec,
    derive_account_id, transfer_code,
};
use id_currency_registry::grants::{
    DEFAULT_TIMEOUT_SLACK_SECONDS, Grant, GrantConfig, GrantState, GrantStore, GrantStoreError,
    InMemoryGrantStore, steam_key_hash, steam_key_hash_u64,
};
use id_currency_registry::registry::AccountKind;
use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LedgerKind, SYSTEM_RANGE_END,
};

type TestResult = Result<(), Box<dyn Error>>;

struct CountingCluster {
    created: BTreeSet<u128>,
    create_calls: usize,
}

impl AccountCluster for CountingCluster {
    fn create_account(&mut self, spec: &AccountSpec) -> Result<CreateOutcome, ClusterError> {
        self.create_calls += 1;
        if self.created.insert(spec.id) {
            Ok(CreateOutcome::Created)
        } else {
            Ok(CreateOutcome::Exists)
        }
    }
}

#[test]
fn factory_ensure_account_is_idempotent_and_separates_subaccounts() -> TestResult {
    let mut cluster = CountingCluster {
        created: BTreeSet::new(),
        create_calls: 0,
    };

    let ledger = CURRENCY_RANGE_START + 7;
    let holder_main =
        Factory::ensure_account(&mut cluster, ledger, "acct-1", AccountKind::Holder, "")?;
    let holder_dup =
        Factory::ensure_account(&mut cluster, ledger, "acct-1", AccountKind::Holder, "")?;
    let holder_sub = Factory::ensure_account(
        &mut cluster,
        ledger,
        "acct-1",
        AccountKind::Holder,
        "escrow",
    )?;
    let issuer_main =
        Factory::ensure_account(&mut cluster, ledger, "acct-1", AccountKind::Issuer, "")?;

    assert_eq!(holder_main, holder_dup);
    assert_ne!(holder_main, holder_sub);
    assert_ne!(holder_main, issuer_main);
    assert_eq!(cluster.created.len(), 3);
    assert_eq!(cluster.create_calls, 4);

    let spec = account_spec(ledger, AccountKind::Holder, "acct-1", "escrow");
    assert_eq!(
        spec.id,
        derive_account_id(ledger, AccountKind::Holder, "acct-1", "escrow")
    );
    assert_eq!(spec.id, holder_sub);

    assert_eq!(
        transfer_code::classify(transfer_code::ISSUANCE_START),
        transfer_code::TransferClass::Issuance
    );
    assert_eq!(
        transfer_code::classify(transfer_code::HOLDER_TRANSFER_START),
        transfer_code::TransferClass::HolderTransfer
    );
    assert_eq!(
        transfer_code::classify(transfer_code::FEE_START),
        transfer_code::TransferClass::Fee
    );
    assert_eq!(
        transfer_code::classify(transfer_code::CORRECTION_START),
        transfer_code::TransferClass::Correction
    );
    assert_eq!(
        transfer_code::classify(transfer_code::PENDING_HOLD_REDEMPTION_START),
        transfer_code::TransferClass::PendingHoldRedemption
    );
    Ok(())
}

#[test]
fn grant_store_and_allocator_scale_cleanly_without_collisions() -> TestResult {
    let cfg = GrantConfig::new(43_200);
    assert_eq!(cfg.window_seconds, 43_200);
    assert_eq!(cfg.timeout_slack_seconds, DEFAULT_TIMEOUT_SLACK_SECONDS);
    assert!(!GrantState::Pending.is_resolved());
    assert!(GrantState::Posted.is_resolved());

    let mut store = InMemoryGrantStore::new();
    for idx in 1_u64..=5 {
        let user = if idx % 2 == 0 {
            "user-even"
        } else {
            "user-odd"
        };
        let key_str = format!("CLOUD-GRANT-KEY-{idx}");
        let hash = steam_key_hash(&key_str);
        assert_eq!(
            steam_key_hash_u64(&hash),
            steam_key_hash_u64(&steam_key_hash(&key_str))
        );
        let grant = Grant {
            id: u128::from(idx),
            steam_key_hash: hash,
            user_id: user.to_owned(),
            ledger: CURRENCY_RANGE_START,
            amount: 100 * u128::from(idx),
            state: GrantState::Pending,
            pending_transfer_id: 1_000 + u128::from(idx),
            resolution_transfer_id: None,
            window_started_at: 10_000,
            window_ends_at: 53_200,
            created_at: 10_000,
            updated_at: 10_000,
            attempt_count: 1,
            last_error: None,
            correction_of: None,
        };
        store.insert_grant(&grant)?;
    }

    assert_eq!(store.grants_for_user("user-odd").len(), 3);
    assert_eq!(store.grants_for_user("user-even").len(), 2);

    let dup_grant = store.grant(1).ok_or("missing inserted grant 1")?.clone();
    assert!(matches!(
        store.insert_grant(&dup_grant),
        Err(GrantStoreError::DuplicateGrantId(1))
    ));

    let mut alloc = Allocator::new(InMemoryStore::new());
    let first_cur = alloc.allocate(LedgerKind::Currency, "cur-a")?;
    let second_cur = alloc.allocate(LedgerKind::Currency, "cur-b")?;
    assert_eq!(first_cur, CURRENCY_RANGE_START);
    assert_eq!(second_cur, CURRENCY_RANGE_START + 1);

    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "bad-cur"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );
    Ok(())
}
