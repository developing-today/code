//! Monotonic ledger-u32 allocator, range-split boundaries, and deterministic
//! BLAKE3 account derivation tests for `id_currency_registry` (Refs #2317, #2318).

use id_currency_registry::{
    ACCOUNT_DOMAIN_SEP, AccountKind, AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore,
    LEDGER_ID_MAX, LedgerKind, PLATFORM_OWNER_ID, SYSTEM_RANGE_END, account_spec,
    derive_account_id,
};

#[test]
fn ledger_range_split_and_monotonic_never_recycled_allocation() -> Result<(), String> {
    if SYSTEM_RANGE_END != 0x000F_FFFF || CURRENCY_RANGE_START != 0x0010_0000 {
        return Err("ratified ledger range split constants drifted".to_owned());
    }
    if LedgerKind::System.contains(0)
        || LedgerKind::Tenancy.contains(0)
        || LedgerKind::Currency.contains(0)
    {
        return Err("ledger 0 must never be valid in any LedgerKind".to_owned());
    }
    if !LedgerKind::System.contains(1)
        || !LedgerKind::System.contains(SYSTEM_RANGE_END)
        || LedgerKind::System.contains(CURRENCY_RANGE_START)
    {
        return Err("System ledger range bounds mismatch".to_owned());
    }
    if !LedgerKind::Currency.contains(CURRENCY_RANGE_START)
        || !LedgerKind::Currency.contains(LEDGER_ID_MAX)
        || LedgerKind::Currency.contains(SYSTEM_RANGE_END)
    {
        return Err("Currency ledger range bounds mismatch".to_owned());
    }

    let mut alloc = Allocator::new(InMemoryStore::new());
    let first_sys = alloc
        .allocate(LedgerKind::System, "sys:bootstrap")
        .map_err(|err| format!("allocate system 1: {err}"))?;
    let first_cur = alloc
        .allocate(LedgerKind::Currency, "cur:gold")
        .map_err(|err| format!("allocate currency 1: {err}"))?;
    if first_sys != 1 || first_cur != CURRENCY_RANGE_START {
        return Err(format!(
            "unexpected initial allocations: sys={first_sys}, cur={first_cur}"
        ));
    }

    // Out-of-band reservation advances the monotonic cursor past the reserved id.
    let reserved_cur = CURRENCY_RANGE_START + 50;
    alloc
        .reserve_specific(LedgerKind::Currency, reserved_cur, "cur:reserved")
        .map_err(|err| format!("reserve_specific failed: {err}"))?;
    let next_cur = alloc
        .allocate(LedgerKind::Currency, "cur:silver")
        .map_err(|err| format!("allocate after reserve: {err}"))?;
    if next_cur != reserved_cur + 1 {
        return Err(format!(
            "expected monotonic id {} after reserve, got {next_cur}",
            reserved_cur + 1
        ));
    }

    // Re-reserving an already spent id must fail (never recycled).
    if alloc
        .reserve_specific(LedgerKind::Currency, reserved_cur, "cur:dup")
        .is_ok()
    {
        return Err("re-reserving an already allocated ledger id must fail".to_owned());
    }

    // Reserving outside a kind's range must fail with AllocError::OutOfRange.
    let cross_range = alloc.reserve_specific(LedgerKind::Currency, 42, "cur:bad");
    if !matches!(
        cross_range,
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: 42
        })
    ) {
        return Err(format!("expected OutOfRange, got {cross_range:?}"));
    }

    // Exhaustion check at LEDGER_ID_MAX.
    alloc
        .reserve_specific(LedgerKind::Currency, LEDGER_ID_MAX, "cur:cap")
        .map_err(|err| format!("reserve max: {err}"))?;
    if alloc.remaining_capacity(LedgerKind::Currency) != 0
        || alloc.next_candidate(LedgerKind::Currency).is_some()
    {
        return Err("range at LEDGER_ID_MAX must report 0 remaining capacity".to_owned());
    }
    if !matches!(
        alloc.allocate(LedgerKind::Currency, "cur:overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::Currency
        })
    ) {
        return Err("allocating past LEDGER_ID_MAX must fail with Exhausted".to_owned());
    }
    Ok(())
}

#[test]
fn deterministic_account_derivation_and_fixed_kind_flags() -> Result<(), String> {
    if ACCOUNT_DOMAIN_SEP != "id-currency/account/v1" || PLATFORM_OWNER_ID != "platform" {
        return Err("factory domain separator or platform owner constant drifted".to_owned());
    }

    let ledger = CURRENCY_RANGE_START + 7;
    // Length-prefixed encoding prevents concatenation collisions ("ab"+"c" != "a"+"bc").
    let id_ab_c = derive_account_id(ledger, AccountKind::Holder, "ab", "c");
    let id_a_bc = derive_account_id(ledger, AccountKind::Holder, "a", "bc");
    if id_ab_c == id_a_bc {
        return Err("length-prefixed account derivation must separate owner and salt".to_owned());
    }
    if id_ab_c != derive_account_id(ledger, AccountKind::Holder, "ab", "c") {
        return Err("derive_account_id must be deterministic".to_owned());
    }

    // Distinct account kinds on the same ledger/owner/salt produce distinct ids and policy flags.
    let issuer = account_spec(ledger, AccountKind::Issuer, PLATFORM_OWNER_ID, "main");
    let fee = account_spec(ledger, AccountKind::Fee, PLATFORM_OWNER_ID, "main");
    let burn = account_spec(ledger, AccountKind::Burn, PLATFORM_OWNER_ID, "main");
    let holder = account_spec(ledger, AccountKind::Holder, "user-1", "main");

    if issuer.id == fee.id || fee.id == burn.id {
        return Err(
            "distinct AccountKind codes must yield distinct derived account ids".to_owned(),
        );
    }
    if issuer.flags.debits_must_not_exceed_credits || issuer.flags.history {
        return Err("Issuer account flags must be unconstrained and non-history".to_owned());
    }
    if !fee.flags.debits_must_not_exceed_credits || !burn.flags.debits_must_not_exceed_credits {
        return Err("Fee and Burn accounts must enforce debits_must_not_exceed_credits".to_owned());
    }
    if !holder.flags.debits_must_not_exceed_credits || !holder.flags.history {
        return Err(
            "Holder account must enforce debits_must_not_exceed_credits and history".to_owned(),
        );
    }
    Ok(())
}
