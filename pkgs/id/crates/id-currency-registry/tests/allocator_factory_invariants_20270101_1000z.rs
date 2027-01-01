//! Additive integration tests for `id_currency_registry::allocator` (#2317)
//! and `id_currency_registry::factory` (#2318), Refs #2062.

use id_currency_registry::{
    ACCOUNT_DOMAIN_SEP, AccountFlags, AccountKind, AllocError, Allocator, CURRENCY_RANGE_START,
    InMemoryStore, LEDGER_ID_MAX, LedgerKind, PLATFORM_OWNER_ID, SYSTEM_RANGE_END, account_spec,
    derive_account_id,
};

#[test]
fn allocator_enforces_range_split_monotonicity_and_exhaustion() -> Result<(), AllocError> {
    assert_eq!(SYSTEM_RANGE_END, 0x000F_FFFF);
    assert_eq!(CURRENCY_RANGE_START, 0x0010_0000);
    assert_eq!(LEDGER_ID_MAX, u32::MAX);

    let mut alloc = Allocator::new(InMemoryStore::new());
    assert_eq!(alloc.next_candidate(LedgerKind::System), Some(1));
    assert_eq!(alloc.next_candidate(LedgerKind::Tenancy), Some(1));
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::System),
        u64::from(SYSTEM_RANGE_END)
    );

    // Monotonic allocation in system/tenancy range never issues 0.
    let s1 = alloc.allocate(LedgerKind::System, "sys-1")?;
    let t1 = alloc.allocate(LedgerKind::Tenancy, "tenant-1")?;
    assert_eq!(s1, 1);
    assert_eq!(t1, 2);

    // Out-of-range reservation fails cleanly.
    assert_eq!(
        alloc.reserve_specific(LedgerKind::System, 0, "zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: 0,
        })
    );
    assert_eq!(
        alloc.reserve_specific(LedgerKind::System, CURRENCY_RANGE_START, "wrong-range"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: CURRENCY_RANGE_START,
        })
    );
    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "wrong-range"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );

    // Out-of-band high reservation advances next_candidate monotonically and shrinks capacity.
    alloc.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END - 1, "block-high")?;
    assert_eq!(
        alloc.next_candidate(LedgerKind::System),
        Some(SYSTEM_RANGE_END)
    );
    assert_eq!(alloc.remaining_capacity(LedgerKind::System), 1);

    // Re-reserving an already-spent ledger id fails (never recycled).
    assert!(matches!(
        alloc.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END - 1, "dup"),
        Err(AllocError::Store(_))
    ));

    // Allocating the last system ledger exhausts the range; currency range stays unaffected.
    let last_sys = alloc.allocate(LedgerKind::System, "sys-last")?;
    assert_eq!(last_sys, SYSTEM_RANGE_END);
    assert_eq!(alloc.next_candidate(LedgerKind::System), None);
    assert_eq!(alloc.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        alloc.allocate(LedgerKind::System, "sys-overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::System,
        })
    );

    let c1 = alloc.allocate(LedgerKind::Currency, "usd-test")?;
    assert_eq!(c1, CURRENCY_RANGE_START);
    Ok(())
}

#[test]
fn factory_derivation_is_unambiguous_and_sets_fixed_kind_flags() {
    assert_eq!(ACCOUNT_DOMAIN_SEP, "id-currency/account/v1");
    assert_eq!(PLATFORM_OWNER_ID, "platform");

    // Length-prefixed BLAKE3 derivation separates (owner="ab", salt="c") from (owner="a", salt="bc").
    let id_ab_c = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "ab", "c");
    let id_a_bc = derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "a", "bc");
    assert_ne!(id_ab_c, id_a_bc);

    // Deterministic across repeated calls and distinct across ledgers and kinds.
    assert_eq!(
        id_ab_c,
        derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "ab", "c")
    );
    assert_ne!(
        derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "alice", ""),
        derive_account_id(CURRENCY_RANGE_START + 1, AccountKind::Holder, "alice", "")
    );
    assert_ne!(
        derive_account_id(
            CURRENCY_RANGE_START,
            AccountKind::Fee,
            PLATFORM_OWNER_ID,
            ""
        ),
        derive_account_id(
            CURRENCY_RANGE_START,
            AccountKind::Burn,
            PLATFORM_OWNER_ID,
            ""
        )
    );

    // Creation-fixed flags policy per AccountKind.
    assert_eq!(
        AccountKind::Issuer.flags(),
        AccountFlags {
            debits_must_not_exceed_credits: false,
            credits_must_not_exceed_debits: false,
            history: false,
        }
    );
    assert_eq!(AccountKind::Liquidity.flags(), AccountKind::Issuer.flags());
    assert_eq!(
        AccountKind::Fee.flags(),
        AccountFlags {
            debits_must_not_exceed_credits: true,
            credits_must_not_exceed_debits: false,
            history: false,
        }
    );
    assert_eq!(AccountKind::Burn.flags(), AccountKind::Fee.flags());
    assert_eq!(
        AccountKind::Holder.flags(),
        AccountFlags {
            debits_must_not_exceed_credits: true,
            credits_must_not_exceed_debits: false,
            history: true,
        }
    );

    let spec = account_spec(CURRENCY_RANGE_START, AccountKind::Holder, "acct-42", "main");
    assert_eq!(
        spec.id,
        derive_account_id(CURRENCY_RANGE_START, AccountKind::Holder, "acct-42", "main")
    );
    assert_eq!(spec.ledger_id, CURRENCY_RANGE_START);
    assert_eq!(spec.kind, AccountKind::Holder);
    assert_eq!(spec.owner_id, "acct-42");
    assert_eq!(spec.salt, "main");
    assert_eq!(spec.flags, AccountKind::Holder.flags());
}
