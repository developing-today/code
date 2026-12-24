import Currency

## Safe atomic two-phase user-to-user trade state machine with escrow validation.
## Any OfferChanged event ALWAYS resets BOTH locks and confirmations and bumps
## the trade revision so neither party can bait-and-switch, duplicate items, or
## spend unavailable currency/items.
Trade := {}.{
    Side : [PartyA, PartyB]
    Phase : [Open, Locked, Confirmed, Executed, Cancelled]

    ItemStack : { item_id : Str, qty : U64 }
    Offer : { currency : Str, amount : U64, items : List(ItemStack) }
    InventoryEntry : { owner : Str, item_id : Str, qty : U64 }

    LedgerState : {
        bank : Currency.Bank,
        inventories : List(InventoryEntry),
    }

    Session : {
        id : U64,
        party_a : Str,
        party_b : Str,
        offer_a : Offer,
        offer_b : Offer,
        phase : Phase,
        lock_a : Bool,
        lock_b : Bool,
        confirm_a : Bool,
        confirm_b : Bool,
        revision : U64,
    }

    Event : [
        OfferChanged(Side, Offer),
        Lock(Side),
        Unlock(Side),
        Confirm(Side, U64),
        Cancel(Side),
    ]

    Error : [
        InvalidParty,
        SameParty,
        TerminalState,
        AlreadyConfirmed,
        NotBothLocked,
        NotConfirmed,
        StaleRevision,
        DuplicateItem,
        ZeroItemQty,
        InvalidItemId,
        InvalidCurrency,
        UnknownCurrency,
        InsufficientFunds,
        InsufficientItems,
        Overflow,
    ]

    ## Construct an empty offer with no currency and no items.
    empty_offer : Offer
    empty_offer = { currency: "", amount: 0.U64, items: [] }

    ## Open a new two-party trade session at revision 0.
    open : U64, Str, Str -> Try(Session, [InvalidParty, SameParty])
    open = |id, party_a, party_b| {
        if Str.count_utf8_bytes(party_a) == 0 or Str.count_utf8_bytes(party_b) == 0 {
            Err(InvalidParty)
        } else if party_a == party_b {
            Err(SameParty)
        } else {
            Ok({
                id,
                party_a,
                party_b,
                offer_a: empty_offer,
                offer_b: empty_offer,
                phase: Open,
                lock_a: Bool.False,
                lock_b: Bool.False,
                confirm_a: Bool.False,
                confirm_b: Bool.False,
                revision: 0.U64,
            })
        }
    }

    ## Validate an offer shape without consulting account balances.
    validate_offer : Offer -> Try({}, [DuplicateItem, ZeroItemQty, InvalidItemId, InvalidCurrency])
    validate_offer = |offer| {
        if offer.amount > 0 and Str.count_utf8_bytes(offer.currency) == 0 {
            Err(InvalidCurrency)
        } else {
            validate_items(offer.items, [])
        }
    }

    ## Update one party's offer. ALWAYS returns phase to Open, clears BOTH locks
    ## and BOTH confirmations, and increments revision (bait-and-switch defense).
    offer_changed : Session, Side, Offer -> Try(Session, Error)
    offer_changed = |session, side, offer| {
        if is_terminal(session.phase) {
            Err(TerminalState)
        } else {
            match validate_offer(offer) {
                Err(DuplicateItem) => Err(DuplicateItem)
                Err(ZeroItemQty) => Err(ZeroItemQty)
                Err(InvalidItemId) => Err(InvalidItemId)
                Err(InvalidCurrency) => Err(InvalidCurrency)
                Ok({}) => match Currency.checked_add(session.revision, 1) {
                    Err(Overflow) => Err(Overflow)
                    Ok(next_rev) => {
                        base = {
                            ..session,
                            phase: Open,
                            lock_a: Bool.False,
                            lock_b: Bool.False,
                            confirm_a: Bool.False,
                            confirm_b: Bool.False,
                            revision: next_rev,
                        }
                        match side {
                            PartyA => Ok({ ..base, offer_a: offer })
                            PartyB => Ok({ ..base, offer_b: offer })
                        }
                    }
                }
            }
        }
    }

    ## Lock one party's current offer. Transitions Open -> Locked once both lock.
    lock : Session, Side -> Try(Session, Error)
    lock = |session, side| {
        if is_terminal(session.phase) {
            Err(TerminalState)
        } else if session.phase == Confirmed {
            Err(AlreadyConfirmed)
        } else {
            next_lock_a = if side == PartyA { Bool.True } else { session.lock_a }
            next_lock_b = if side == PartyB { Bool.True } else { session.lock_b }
            next_phase = if next_lock_a and next_lock_b { Locked } else { Open }
            Ok({
                ..session,
                lock_a: next_lock_a,
                lock_b: next_lock_b,
                phase: next_phase,
            })
        }
    }

    ## Unlock one party's offer. Returns phase to Open and clears both confirmations.
    unlock : Session, Side -> Try(Session, Error)
    unlock = |session, side| {
        if is_terminal(session.phase) {
            Err(TerminalState)
        } else {
            match Currency.checked_add(session.revision, 1) {
                Err(Overflow) => Err(Overflow)
                Ok(next_rev) => {
                    next_lock_a = if side == PartyA { Bool.False } else { session.lock_a }
                    next_lock_b = if side == PartyB { Bool.False } else { session.lock_b }
                    Ok({
                        ..session,
                        phase: Open,
                        lock_a: next_lock_a,
                        lock_b: next_lock_b,
                        confirm_a: Bool.False,
                        confirm_b: Bool.False,
                        revision: next_rev,
                    })
                }
            }
        }
    }

    ## Confirm the locked trade at an exact revision. Rejects stale confirmations
    ## and transitions Locked -> Confirmed once both parties confirm.
    confirm : Session, Side, U64 -> Try(Session, Error)
    confirm = |session, side, expected_revision| {
        if is_terminal(session.phase) {
            Err(TerminalState)
        } else if !session.lock_a or !session.lock_b {
            Err(NotBothLocked)
        } else if expected_revision != session.revision {
            Err(StaleRevision)
        } else {
            next_confirm_a = if side == PartyA { Bool.True } else { session.confirm_a }
            next_confirm_b = if side == PartyB { Bool.True } else { session.confirm_b }
            next_phase = if next_confirm_a and next_confirm_b { Confirmed } else { Locked }
            Ok({
                ..session,
                confirm_a: next_confirm_a,
                confirm_b: next_confirm_b,
                phase: next_phase,
            })
        }
    }

    ## Cancel an open, locked, or confirmed trade, clearing all locks and confirmations.
    cancel : Session, Side -> Try(Session, Error)
    cancel = |session, _side| {
        if is_terminal(session.phase) {
            Err(TerminalState)
        } else {
            match Currency.checked_add(session.revision, 1) {
                Err(Overflow) => Err(Overflow)
                Ok(next_rev) => Ok({
                    ..session,
                    phase: Cancelled,
                    lock_a: Bool.False,
                    lock_b: Bool.False,
                    confirm_a: Bool.False,
                    confirm_b: Bool.False,
                    revision: next_rev,
                })
            }
        }
    }

    ## Apply a typed trade state-machine event.
    apply : Session, Event -> Try(Session, Error)
    apply = |session, event| match event {
        OfferChanged(side, offer) => offer_changed(session, side, offer)
        Lock(side) => lock(session, side)
        Unlock(side) => unlock(session, side)
        Confirm(side, rev) => confirm(session, side, rev)
        Cancel(side) => cancel(session, side)
    }

    ## Query a party's item quantity in a LedgerState (0 if absent).
    item_balance : LedgerState, Str, Str -> U64
    item_balance = |ledger, owner, item_id| {
        List.fold(ledger.inventories, 0.U64, |acc, entry| {
            if entry.owner == owner and entry.item_id == item_id { entry.qty } else { acc }
        })
    }

    ## Add items to a party's inventory with overflow and duplicate-ID safety.
    add_item : LedgerState, Str, Str, U64 -> Try(LedgerState, Error)
    add_item = |ledger, owner, item_id, qty| {
        if Str.count_utf8_bytes(owner) == 0 {
            Err(InvalidParty)
        } else if Str.count_utf8_bytes(item_id) == 0 {
            Err(InvalidItemId)
        } else if qty == 0 {
            Err(ZeroItemQty)
        } else {
            current = item_balance(ledger, owner, item_id)
            match Currency.checked_add(current, qty) {
                Err(Overflow) => Err(Overflow)
                Ok(next_qty) => Ok({
                    ..ledger,
                    inventories: set_item(ledger.inventories, owner, item_id, next_qty),
                })
            }
        }
    }

    ## Overflow-safe sum of all holdings of an item_id across all owners.
    total_item_supply : LedgerState, Str -> Try(U64, [Overflow])
    total_item_supply = |ledger, item_id| {
        List.fold_until(ledger.inventories, Ok(0.U64), |acc, entry| match acc {
            Err(Overflow) => Break(Err(Overflow))
            Ok(total) => {
                if entry.item_id == item_id {
                    match Currency.checked_add(total, entry.qty) {
                        Ok(next) => Continue(Ok(next))
                        Err(Overflow) => Break(Err(Overflow))
                    }
                } else {
                    Continue(Ok(total))
                }
            }
        })
    }

    ## Validate that both parties currently hold the offered currency and items
    ## without duplicating items or overflowing recipient balances.
    validate_escrow : Session, LedgerState -> Try({}, Error)
    validate_escrow = |session, ledger| {
        match validate_side_escrow(session.party_a, session.party_b, session.offer_a, ledger) {
            Err(e) => Err(e)
            Ok({}) => validate_side_escrow(session.party_b, session.party_a, session.offer_b, ledger)
        }
    }

    ## Atomically execute a Confirmed trade against a LedgerState.
    ## Verifies both locks, both confirmations, offer validity, and escrow holdings.
    ## On any error, the caller's original session and ledger remain unchanged.
    execute : Session, LedgerState -> Try({ session : Session, ledger : LedgerState }, Error)
    execute = |session, ledger| {
        if is_terminal(session.phase) {
            Err(TerminalState)
        } else if !session.lock_a or !session.lock_b {
            Err(NotBothLocked)
        } else if session.phase != Confirmed or !session.confirm_a or !session.confirm_b {
            Err(NotConfirmed)
        } else {
            match validate_escrow(session, ledger) {
                Err(e) => Err(e)
                Ok({}) => {
                    memo = "trade:${U64.to_str(session.id)}"
                    match transfer_offer(ledger, session.party_a, session.party_b, session.offer_a, memo) {
                        Err(e) => Err(e)
                        Ok(after_a) => match transfer_offer(after_a, session.party_b, session.party_a, session.offer_b, memo) {
                            Err(e) => Err(e)
                            Ok(after_b) => match Currency.checked_add(session.revision, 1) {
                                Err(Overflow) => Err(Overflow)
                                Ok(next_rev) => Ok({
                                    session: {
                                        ..session,
                                        phase: Executed,
                                        revision: next_rev,
                                    },
                                    ledger: after_b,
                                })
                            }
                        }
                    }
                }
            }
        }
    }

    ## Return Bool.True when the session is in the Open phase.
    is_open : Session -> Bool
    is_open = |session| session.phase == Open

    ## Return Bool.True when the session is in the Locked phase.
    is_locked : Session -> Bool
    is_locked = |session| session.phase == Locked

    ## Return Bool.True when the session is in the Confirmed phase.
    is_confirmed : Session -> Bool
    is_confirmed = |session| session.phase == Confirmed

    ## Return Bool.True when both parties have locked their offers.
    both_locked : Session -> Bool
    both_locked = |session| session.lock_a and session.lock_b

    ## Return Bool.True when both parties have confirmed the current revision.
    both_confirmed : Session -> Bool
    both_confirmed = |session| session.confirm_a and session.confirm_b

    ## Return the current offer for the specified party side.
    offer_for : Session, Side -> Offer
    offer_for = |session, side| match side {
        PartyA => session.offer_a
        PartyB => session.offer_b
    }

    ## Return Bool.True when an offer contains zero currency and no item stacks.
    is_empty_offer : Offer -> Bool
    is_empty_offer = |offer| offer.amount == 0 and List.is_empty(offer.items)

    ## Overflow-safe total item quantity across all stacks in an offer.
    total_offer_items : Offer -> Try(U64, [Overflow])
    total_offer_items = |offer| {
        List.fold_until(offer.items, Ok(0.U64), |acc, stack| match acc {
            Err(Overflow) => Break(Err(Overflow))
            Ok(total) => match Currency.checked_add(total, stack.qty) {
                Ok(next) => Continue(Ok(next))
                Err(Overflow) => Break(Err(Overflow))
            }
        })
    }
}

is_terminal : Trade.Phase -> Bool
is_terminal = |phase| phase == Executed or phase == Cancelled

validate_items : List(Trade.ItemStack), List(Str) -> Try({}, [DuplicateItem, ZeroItemQty, InvalidItemId])
validate_items = |items, seen| {
    res = List.fold_until(items, Ok(seen), |acc, stack| match acc {
        Err(e) => Break(Err(e))
        Ok(ids) => {
            if Str.count_utf8_bytes(stack.item_id) == 0 {
                Break(Err(InvalidItemId))
            } else if stack.qty == 0 {
                Break(Err(ZeroItemQty))
            } else if List.any(ids, |id| id == stack.item_id) {
                Break(Err(DuplicateItem))
            } else {
                Continue(Ok(List.append(ids, stack.item_id)))
            }
        }
    })
    match res {
        Ok(_) => Ok({})
        Err(e) => Err(e)
    }
}

validate_side_escrow : Str, Str, Trade.Offer, Trade.LedgerState -> Try({}, Trade.Error)
validate_side_escrow = |sender, receiver, offer, ledger| {
    match Trade.validate_offer(offer) {
        Err(DuplicateItem) => Err(DuplicateItem)
        Err(ZeroItemQty) => Err(ZeroItemQty)
        Err(InvalidItemId) => Err(InvalidItemId)
        Err(InvalidCurrency) => Err(InvalidCurrency)
        Ok({}) => {
            currency_ok = if offer.amount == 0 {
                Ok({})
            } else if !Currency.has_currency(ledger.bank, offer.currency) {
                Err(UnknownCurrency)
            } else if Currency.balance_of(ledger.bank, sender, offer.currency) < offer.amount {
                Err(InsufficientFunds)
            } else {
                match Currency.checked_add(Currency.balance_of(ledger.bank, receiver, offer.currency), offer.amount) {
                    Ok(_) => Ok({})
                    Err(Overflow) => Err(Overflow)
                }
            }
            match currency_ok {
                Err(e) => Err(e)
                Ok({}) => {
                    List.fold_until(offer.items, Ok({}), |acc, stack| match acc {
                        Err(e) => Break(Err(e))
                        Ok({}) => {
                            have = Trade.item_balance(ledger, sender, stack.item_id)
                            recv_have = Trade.item_balance(ledger, receiver, stack.item_id)
                            if have < stack.qty {
                                Break(Err(InsufficientItems))
                            } else {
                                match Currency.checked_add(recv_have, stack.qty) {
                                    Ok(_) => Continue(Ok({}))
                                    Err(Overflow) => Break(Err(Overflow))
                                }
                            }
                        }
                    })
                }
            }
        }
    }
}

transfer_offer : Trade.LedgerState, Str, Str, Trade.Offer, Str -> Try(Trade.LedgerState, Trade.Error)
transfer_offer = |ledger, sender, receiver, offer, memo| {
    after_currency = if offer.amount == 0 {
        Ok(ledger.bank)
    } else {
        match Currency.transfer(ledger.bank, offer.currency, sender, receiver, offer.amount, memo) {
            Ok(nb) => Ok(nb)
            Err(UnknownCurrency) => Err(UnknownCurrency)
            Err(InsufficientFunds) => Err(InsufficientFunds)
            Err(Overflow) => Err(Overflow)
            Err(InvalidAccount) => Err(InvalidParty)
            Err(SelfTransfer) => Err(SameParty)
            Err(ZeroAmount) => Ok(ledger.bank)
        }
    }
    match after_currency {
        Err(e) => Err(e)
        Ok(bank) => {
            after_items = List.fold_until(offer.items, Ok(ledger.inventories), |acc, stack| match acc {
                Err(e) => Break(Err(e))
                Ok(invs) => {
                    src = item_qty(invs, sender, stack.item_id)
                    dst = item_qty(invs, receiver, stack.item_id)
                    match Currency.checked_sub(src, stack.qty) {
                        Err(InsufficientFunds) => Break(Err(InsufficientItems))
                        Ok(next_src) => match Currency.checked_add(dst, stack.qty) {
                            Err(Overflow) => Break(Err(Overflow))
                            Ok(next_dst) => {
                                s1 = set_item(invs, sender, stack.item_id, next_src)
                                s2 = set_item(s1, receiver, stack.item_id, next_dst)
                                Continue(Ok(s2))
                            }
                        }
                    }
                }
            })
            match after_items {
                Err(e) => Err(e)
                Ok(inventories) => Ok({ bank, inventories })
            }
        }
    }
}

item_qty : List(Trade.InventoryEntry), Str, Str -> U64
item_qty = |invs, owner, item_id| {
    List.fold(invs, 0.U64, |acc, entry| {
        if entry.owner == owner and entry.item_id == item_id { entry.qty } else { acc }
    })
}

set_item : List(Trade.InventoryEntry), Str, Str, U64 -> List(Trade.InventoryEntry)
set_item = |invs, owner, item_id, qty| {
    replaced = List.fold(invs, { found: Bool.False, items: [] }, |acc, entry| {
        if entry.owner == owner and entry.item_id == item_id {
            next_items = if qty == 0 {
                acc.items
            } else {
                List.append(acc.items, { owner, item_id, qty })
            }
            { found: Bool.True, items: next_items }
        } else {
            { found: acc.found, items: List.append(acc.items, entry) }
        }
    })
    if replaced.found or qty == 0 {
        replaced.items
    } else {
        List.append(replaced.items, { owner, item_id, qty })
    }
}

expect Trade.is_empty_offer(Trade.empty_offer)

expect match Trade.open(1.U64, "alice", "alice") {
    Err(SameParty) => Bool.True
    _ => Bool.False
}

expect match Trade.open(1.U64, "alice", "bob") {
    Err(_) => Bool.False
    Ok(s0) => {
        offer_a = { currency: "GOLD", amount: 50.U64, items: [{ item_id: "gem", qty: 2.U64 }] }
        offer_b = { currency: "", amount: 0.U64, items: [{ item_id: "potion", qty: 3.U64 }] }
        match Trade.apply(s0, OfferChanged(PartyA, offer_a)) {
            Err(_) => Bool.False
            Ok(s1) => match Trade.apply(s1, Lock(PartyA)) {
                Err(_) => Bool.False
                Ok(s2) => match Trade.apply(s2, OfferChanged(PartyB, offer_b)) {
                    Err(_) => Bool.False
                    Ok(s3) => {
                        # Offer change must reset locks and bump revision (anti-bait-and-switch).
                        reset_ok = Trade.is_open(s3) and !Trade.both_locked(s3) and !s3.lock_a and s3.revision == 2.U64
                        items_ok = match Trade.total_offer_items(Trade.offer_for(s3, PartyB)) {
                            Ok(total) => total == 3.U64
                            Err(_) => Bool.False
                        }
                        reset_ok and items_ok and !Trade.is_empty_offer(Trade.offer_for(s3, PartyA))
                    }
                }
            }
        }
    }
}

expect match Trade.open(2.U64, "alice", "bob") {
    Err(_) => Bool.False
    Ok(s0) => match Trade.apply(s0, Lock(PartyA)) {
        Err(_) => Bool.False
        Ok(s1) => match Trade.apply(s1, Lock(PartyB)) {
            Err(_) => Bool.False
            Ok(s2) => {
                stale_rejected = match Trade.apply(s2, Confirm(PartyA, 99.U64)) {
                    Err(StaleRevision) => Bool.True
                    _ => Bool.False
                }
                locked_ok = Trade.is_locked(s2) and Trade.both_locked(s2) and !Trade.both_confirmed(s2)
                match Trade.apply(s2, Confirm(PartyA, s2.revision)) {
                    Err(_) => Bool.False
                    Ok(s3) => match Trade.apply(s3, Confirm(PartyB, s3.revision)) {
                        Err(_) => Bool.False
                        Ok(s4) => stale_rejected and locked_ok and Trade.is_confirmed(s4) and Trade.both_confirmed(s4)
                    }
                }
            }
        }
    }
}
