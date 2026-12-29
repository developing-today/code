//! Core ledger-range, monotonic allocator, deterministic account factory,
//! transfer-code classification, and migration constant standards tests for
//! `id-currency-registry` (Refs #2062, #2317).

use std::collections::BTreeSet;
use std::error::Error;

use id_currency_registry::allocator::{AllocError, Allocator};
use id_currency_registry::factory::{
    ACCOUNT_DOMAIN_SEP, AccountCluster, AccountSpec, ClusterError, CreateOutcome, Factory,
    PLATFORM_OWNER_ID, account_spec, derive_account_id, transfer_code,
};
use id_currency_registry::registry::AccountKind;
use id_currency_registry::store::InMemoryStore;
use id_currency_registry::{
    CURRENCY_RANGE_START, LEDGER_ID_MAX, LedgerKind, MIGRATION_0001_DOWN, MIGRATION_0001_UP,
    MIGRATION_0002_DOWN, MIGRATION_0002_UP, SYSTEM_RANGE_END,
};

struct RecordingCluster {
    created: BTreeSet<u128>,
}

impl AccountCluster for RecordingCluster {
    fn create_account(&mut self, spec: &AccountSpec) -> Result<CreateOutcome, ClusterError> {
        if self.created.insert(spec.id) {
            Ok(CreateOutcome::Created)
        } else {
            Ok(CreateOutcome::Exists)
        }
    }
}

#[test]
fn ledger_kind_ranges_and_allocator_monotonic_non_recycling_standards() -> Result<(), Box<dyn Error>>
{
    assert_eq!(LedgerKind::Currency.as_str(), "currency");
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");

    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );
    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));

    assert!(!LedgerKind::Currency.contains(0));
    assert!(!LedgerKind::System.contains(0));
    assert!(!LedgerKind::Currency.contains(SYSTEM_RANGE_END));
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::System.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::System.contains(CURRENCY_RANGE_START));

    let mut alloc = Allocator::new(InMemoryStore::new());
    let cap_before = alloc.remaining_capacity(LedgerKind::Currency);
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );

    let first = alloc.allocate(LedgerKind::Currency, "cur-std-1")?;
    let second = alloc.allocate(LedgerKind::Currency, "cur-std-2")?;
    assert_eq!(first, CURRENCY_RANGE_START);
    assert_eq!(second, CURRENCY_RANGE_START + 1);
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Currency),
        cap_before - 2
    );

    let out_of_range = alloc.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "bad");
    assert!(matches!(
        out_of_range,
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    ));

    let duplicate = alloc.reserve_specific(LedgerKind::Currency, first, "dup");
    assert!(duplicate.is_err());

    let reserved_sys = 42_u32;
    alloc.reserve_specific(LedgerKind::Tenancy, reserved_sys, "tenant-42")?;
    assert!(
        alloc
            .reserve_specific(LedgerKind::Tenancy, reserved_sys, "tenant-42-dup")
            .is_err()
    );

    Ok(())
}

#[test]
fn account_factory_deterministic_ids_and_transfer_code_boundaries() -> Result<(), Box<dyn Error>> {
    assert_eq!(ACCOUNT_DOMAIN_SEP, "id-currency/account/v1");
    assert_eq!(PLATFORM_OWNER_ID, "platform");

    let h1 = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "");
    let h2 = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "");
    let h_salted = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "s1");
    let h_other_ledger =
        derive_account_id(CURRENCY_RANGE_START + 1, AccountKind::Holder, "alice", "");
    assert_eq!(h1, h2);
    assert_ne!(h1, h_salted);
    assert_ne!(h1, h_other_ledger);

    let spec = account_spec(CURRENCY_RANGE_START, AccountKind::Holder, "alice", "");
    assert_eq!(spec.id, h1);
    assert_eq!(spec.ledger_id, CURRENCY_RANGE_START);
    assert_eq!(spec.kind, AccountKind::Holder);

    let mut cluster = RecordingCluster {
        created: BTreeSet::new(),
    };
    let ensured_a = Factory::ensure_account(
        &mut cluster,
        CURRENCY_RANGE_START,
        "alice",
        AccountKind::Holder,
        "",
    )?;
    let ensured_b = Factory::ensure_account(
        &mut cluster,
        CURRENCY_RANGE_START,
        "alice",
        AccountKind::Holder,
        "",
    )?;
    assert_eq!(ensured_a, h1);
    assert_eq!(ensured_b, h1);
    assert_eq!(cluster.created.len(), 1);

    use transfer_code::{
        CONVERSION_LEG_END, CONVERSION_LEG_START, CORRECTION_END, CORRECTION_START, FEE_END,
        FEE_START, HOLDER_TRANSFER_END, HOLDER_TRANSFER_START, ISSUANCE_END, ISSUANCE_START,
        PENDING_HOLD_REDEMPTION_END, PENDING_HOLD_REDEMPTION_START, TransferClass, classify,
    };

    assert_eq!(classify(0), TransferClass::Unreserved);
    assert!(!TransferClass::Unreserved.is_reserved());

    let bounded = [
        (ISSUANCE_START, ISSUANCE_END, TransferClass::Issuance),
        (
            HOLDER_TRANSFER_START,
            HOLDER_TRANSFER_END,
            TransferClass::HolderTransfer,
        ),
        (
            CONVERSION_LEG_START,
            CONVERSION_LEG_END,
            TransferClass::ConversionLeg,
        ),
        (FEE_START, FEE_END, TransferClass::Fee),
        (CORRECTION_START, CORRECTION_END, TransferClass::Correction),
        (
            PENDING_HOLD_REDEMPTION_START,
            PENDING_HOLD_REDEMPTION_END,
            TransferClass::PendingHoldRedemption,
        ),
    ];
    for (start, end, expected) in bounded {
        assert_eq!(classify(start), expected);
        assert_eq!(classify(end), expected);
        assert!(expected.is_reserved());
        assert_eq!(expected.range(), Some((start, end)));
        assert!(!expected.as_str().is_empty());
    }

    Ok(())
}

#[test]
fn currency_migrations_are_non_empty_and_reference_core_tables() {
    assert!(MIGRATION_0001_UP.contains("ledger_allocation"));
    assert!(MIGRATION_0001_UP.contains("currency"));
    assert!(!MIGRATION_0001_DOWN.trim().is_empty());
    assert!(MIGRATION_0002_UP.contains("grant_record"));
    assert!(!MIGRATION_0002_DOWN.trim().is_empty());
}
