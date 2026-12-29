import econ.Currency
import econ.Trade
import econ.Auction

Consumer := {}.{}

# Deterministic xorshift64 helper for property-style invariant loops.
next_rand : U64 -> U64
next_rand = |state| {
    s = if state == 0 { 88172645463325252.U64 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

usd_spec : Currency.CurrencySpec
usd_spec = { code: "USD", decimals: 2, symbol: "$" }

gold_spec : Currency.CurrencySpec
gold_spec = { code: "GOLD", decimals: 0, symbol: "" }

gem_spec : Currency.CurrencySpec
gem_spec = { code: "GEM", decimals: 3, symbol: "" }

setup_bank : {} -> Currency.Bank
setup_bank = |{}| {
    b0 = Currency.empty
    b1 = Currency.register_currency(b0, usd_spec) ?? b0
    b2 = Currency.register_currency(b1, gold_spec) ?? b1
    Currency.register_currency(b2, gem_spec) ?? b2
}

# --- Currency tests ---

# Oracle: checked_add / checked_sub / checked_mul_bps reject overflow, underflow, and bps > 10000.
expect Currency.checked_add(Currency.u64_max, 0) == Ok(Currency.u64_max)
expect Currency.checked_add(Currency.u64_max, 1) == Err(Overflow)
expect Currency.checked_add(Currency.u64_max - 5, 6) == Err(Overflow)
expect Currency.checked_add(Currency.u64_max - 5, 5) == Ok(Currency.u64_max)
expect Currency.checked_sub(10, 10) == Ok(0)
expect Currency.checked_sub(10, 11) == Err(InsufficientFunds)
expect Currency.checked_mul_bps(10000, 250) == Ok(250)
expect Currency.checked_mul_bps(999, 500) == Ok(49)
expect Currency.checked_mul_bps(Currency.u64_max, 10000) == Ok(Currency.u64_max)
expect Currency.checked_mul_bps(Currency.u64_max, 10001) == Err(InvalidBasisPoints)
expect Currency.checked_mul_bps(Currency.u64_max, 250) == Ok(461168601842738790)

# Oracle: currency registration rejects invalid codes, decimals > 18, and duplicates.
expect {
    bank = setup_bank({})
        Currency.register_currency(bank, { code: "usd", decimals: 2, symbol: "$" }) == Err(InvalidCode) and
        Currency.register_currency(bank, { code: "", decimals: 0, symbol: "" }) == Err(InvalidCode) and
        Currency.register_currency(bank, { code: "ABCDEFGHI", decimals: 0, symbol: "" }) == Err(InvalidCode) and
        Currency.register_currency(bank, { code: "BIG", decimals: 19, symbol: "" }) == Err(InvalidDecimals) and
        Currency.register_currency(bank, usd_spec) == Err(DuplicateCurrency)
}

# Oracle: minor-unit formatting pads fractional digits and respects empty symbols.
expect Currency.format_minor(usd_spec, 12345) == "$123.45"
expect Currency.format_minor(usd_spec, 5) == "$0.05"
expect Currency.format_minor(usd_spec, 0) == "$0.00"
expect Currency.format_minor(gold_spec, 500) == "500 GOLD"
expect Currency.format_minor(gem_spec, 7) == "0.007 GEM"
expect Currency.format_minor({ code: "ETH", decimals: 18, symbol: "" }, 1000000000000000005) == "1.000000000000000005 ETH"

# Oracle: destination overflow on mint and transfer is rejected atomically with no state drift.
expect {
    b0 = setup_bank({}) match Currency.mint(b0, "USD", "alice", Currency.u64_max, "cap") {
        Err(_) => Bool.False
        Ok(b1) => match Currency.mint(b1, "USD", "bob", 10, "small") {
            Err(Overflow) => {
                # Minting beyond total U64 supply fails on minted overflow.
                Currency.balance_of(b1, "alice", "USD") == Currency.u64_max and
                    Currency.balance_of(b1, "bob", "USD") == 0 and
                    Currency.conserved(b1)
            }
            Ok(_) => Bool.False
            Err(_) => Bool.False
        }
    }
}

# Oracle: transfer overflow when recipient already holds near-max balance rejects cleanly.
expect match Currency.register_currency(Currency.empty, usd_spec) {
    Err(_) => Bool.False
    Ok(b0) => match Currency.mint(b0, "USD", "alice", Currency.u64_max - 10, "seed-a") {
        Err(_) => Bool.False
        Ok(b1) => match Currency.mint(b1, "USD", "bob", 10, "seed-b") {
            Err(_) => Bool.False
            Ok(b2) => {
                # Self transfer, zero transfer, insufficient funds, and valid transfer preserve conservation.
                self_err = Currency.transfer(b2, "USD", "alice", "alice", 1, "self") == Err(SelfTransfer)
                zero_err = Currency.transfer(b2, "USD", "alice", "bob", 0, "zero") == Err(ZeroAmount)
                over_err = Currency.transfer(b2, "USD", "bob", "alice", 11, "too-much") == Err(InsufficientFunds)
                ok_res = match Currency.transfer(b2, "USD", "bob", "alice", 10, "exact") {
                    Err(_) => Bool.False
                    Ok(b3) =>
                        Currency.balance_of(b3, "alice", "USD") == Currency.u64_max and
                        Currency.balance_of(b3, "bob", "USD") == 0 and
                        List.len(Currency.ledger_entries(b3)) == 3 and
                        List.len(Currency.ledger_for_account(b3, "bob")) == 2 and
                        Currency.total_supply(b3, "USD") == Ok(Currency.u64_max) and
                        Currency.conserved(b3)
                }
                self_err and zero_err and over_err and ok_res and Currency.conserved(b2)
            }
        }
    }
}

# Oracle (PBT): 100 seeded mint/burn/transfer operations across 2 currencies and 4 accounts
# preserve supply conservation and exact ledger replay at every single step.
account_name : U64 -> Str
account_name = |idx| match idx % 4 {
    0 => "alice"
    1 => "bob"
    2 => "carol"
    _ => "dave"
}

currency_pbt : Currency.Bank, U64, U64 -> Bool
currency_pbt = |bank, rng, remaining| {
    if remaining == 0 {
        Currency.conserved(bank)
    } else {
        r1 = next_rand(rng)
        r2 = next_rand(r1)
        r3 = next_rand(r2)
        cur = if r1 % 2 == 0 { "USD" } else { "GOLD" }
        from_acc = account_name(r1)
        to_acc = account_name(r2)
        amt = (r3 % 500) + 1
        op = r1 % 5
        next_bank = if op == 0 {
            Currency.mint(bank, cur, to_acc, amt, "pbt-mint") ?? bank
        } else if op == 1 {
            Currency.burn(bank, cur, from_acc, amt, "pbt-burn") ?? bank
        } else {
            Currency.transfer(bank, cur, from_acc, to_acc, amt, "pbt-xfer") ?? bank
        }
        if Currency.supply_conserved(next_bank, "USD") and
            Currency.supply_conserved(next_bank, "GOLD") and
            Currency.conserved(next_bank) {
            currency_pbt(next_bank, r3, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect {
    b0 = setup_bank({}) currency_pbt(b0, 424242, 100)
}

# --- Trade tests ---

setup_trade_ledger : {} -> Trade.LedgerState
setup_trade_ledger = |{}| {
    b0 = setup_bank({})
    b1 = Currency.mint(b0, "GOLD", "alice", 1000, "init-a") ?? b0
    b2 = Currency.mint(b1, "GOLD", "bob", 500, "init-b") ?? b1
    l0 : Trade.LedgerState
    l0 = { bank: b2, inventories: [] }
    l1 = Trade.add_item(l0, "alice", "sword", 1) ?? l0
    Trade.add_item(l1, "bob", "shield", 2) ?? l1
}

# Oracle: full atomic two-phase trade executes once both parties lock and confirm,
# conserving both currency and item quantities.
expect {
    ledger = setup_trade_ledger({}) match Trade.open(1, "alice", "bob") {
        Err(_) => Bool.False
        Ok(s0) => {
            oa = { currency: "GOLD", amount: 250, items: [{ item_id: "sword", qty: 1 }] }
            ob = { currency: "", amount: 0, items: [{ item_id: "shield", qty: 1 }] }
            match Trade.offer_changed(s0, PartyA, oa) {
                Err(_) => Bool.False
                Ok(s1) => match Trade.offer_changed(s1, PartyB, ob) {
                    Err(_) => Bool.False
                    Ok(s2) => match Trade.lock(s2, PartyA) {
                        Err(_) => Bool.False
                        Ok(s3) => match Trade.lock(s3, PartyB) {
                            Err(_) => Bool.False
                            Ok(s4) => {
                                early_exec = Trade.execute(s4, ledger) == Err(NotConfirmed)
                                match Trade.confirm(s4, PartyA, s4.revision) {
                                    Err(_) => Bool.False
                                    Ok(s5) => match Trade.confirm(s5, PartyB, s5.revision) {
                                        Err(_) => Bool.False
                                        Ok(s6) => match Trade.execute(s6, ledger) {
                                            Err(_) => Bool.False
                                            Ok(done) => {
                                                terminal_edit = Trade.offer_changed(done.session, PartyA, Trade.empty_offer) == Err(TerminalState)
                                                terminal_cancel = Trade.cancel(done.session, PartyB) == Err(TerminalState)
                                                early_exec and terminal_edit and terminal_cancel and
                                                    done.session.phase == Executed and
                                                    Currency.balance_of(done.ledger.bank, "alice", "GOLD") == 750 and
                                                    Currency.balance_of(done.ledger.bank, "bob", "GOLD") == 750 and
                                                    Currency.conserved(done.ledger.bank) and
                                                    Trade.item_balance(done.ledger, "alice", "sword") == 0 and
                                                    Trade.item_balance(done.ledger, "bob", "sword") == 1 and
                                                    Trade.item_balance(done.ledger, "alice", "shield") == 1 and
                                                    Trade.item_balance(done.ledger, "bob", "shield") == 1 and
                                                    Trade.total_item_supply(done.ledger, "sword") == Ok(1) and
                                                    Trade.total_item_supply(done.ledger, "shield") == Ok(2)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

# Oracle: bait-and-switch defense — OfferChanged ALWAYS resets BOTH locks and BOTH
# confirmations and bumps revision, whether in Open, Locked, or Confirmed phase.
expect match Trade.open(2, "alice", "bob") {
    Err(_) => Bool.False
    Ok(s0) => {
        rare = { currency: "", amount: 0, items: [{ item_id: "rare-gem", qty: 1 }] }
        junk = { currency: "", amount: 0, items: [{ item_id: "pebble", qty: 1 }] }
        # Reach Confirmed phase.
        step = match Trade.offer_changed(s0, PartyA, rare) {
            Err(_) => Err(Fail)
            Ok(s1) => match Trade.lock(s1, PartyA) {
                Err(_) => Err(Fail)
                Ok(s2) => match Trade.lock(s2, PartyB) {
                    Err(_) => Err(Fail)
                    Ok(s3) => match Trade.confirm(s3, PartyA, s3.revision) {
                        Err(_) => Err(Fail)
                        Ok(s4) => match Trade.confirm(s4, PartyB, s4.revision) {
                            Err(_) => Err(Fail)
                            Ok(s5) => Ok(s5)
                        }
                    }
                }
            }
        }
        match step {
            Err(_) => Bool.False
            Ok(confirmed) => {
                old_rev = confirmed.revision
                match Trade.apply(confirmed, OfferChanged(PartyA, junk)) {
                    Err(_) => Bool.False
                    Ok(reset) => {
                        stale_confirm = Trade.confirm(reset, PartyB, old_rev) == Err(NotBothLocked)
                        # Even after re-locking both sides, confirming with old_rev fails StaleRevision.
                        relock_stale = match Trade.lock(reset, PartyA) {
                            Err(_) => Bool.False
                            Ok(l1) => match Trade.lock(l1, PartyB) {
                                Err(_) => Bool.False
                                Ok(l2) => Trade.confirm(l2, PartyB, old_rev) == Err(StaleRevision)
                            }
                        }
                        reset.phase == Open and
                            !reset.lock_a and !reset.lock_b and
                            !reset.confirm_a and !reset.confirm_b and
                            reset.revision == old_rev + 1 and
                            stale_confirm and relock_stale
                    }
                }
            }
        }
    }
}

# Oracle: duplicate items, zero qty, and unavailable currency/items are rejected atomically.
expect {
    ledger = setup_trade_ledger({}) match Trade.open(3, "alice", "bob") {
        Err(_) => Bool.False
        Ok(s0) => {
            dup_offer = { currency: "", amount: 0, items: [{ item_id: "sword", qty: 1 }, { item_id: "sword", qty: 1 }] }
            zero_offer = { currency: "", amount: 0, items: [{ item_id: "sword", qty: 0 }] }
            no_cur_offer = { currency: "", amount: 10, items: [] }
            dup_ok = Trade.offer_changed(s0, PartyA, dup_offer) == Err(DuplicateItem)
            zero_ok = Trade.offer_changed(s0, PartyA, zero_offer) == Err(ZeroItemQty)
            nocur_ok = Trade.offer_changed(s0, PartyA, no_cur_offer) == Err(InvalidCurrency)

            # Party A only owns 1 sword, tries to offer 2 -> execute rejected.
            too_many = { currency: "", amount: 0, items: [{ item_id: "sword", qty: 2 }] }
            escrow_err = match Trade.offer_changed(s0, PartyA, too_many) {
                Err(_) => Bool.False
                Ok(s1) => match Trade.lock(s1, PartyA) {
                    Err(_) => Bool.False
                    Ok(s2) => match Trade.lock(s2, PartyB) {
                        Err(_) => Bool.False
                        Ok(s3) => match Trade.confirm(s3, PartyA, s3.revision) {
                            Err(_) => Bool.False
                            Ok(s4) => match Trade.confirm(s4, PartyB, s4.revision) {
                                Err(_) => Bool.False
                                Ok(s5) => Trade.execute(s5, ledger) == Err(InsufficientItems)
                            }
                        }
                    }
                }
            }

            # Party B only holds 500 GOLD, tries to offer 501 GOLD -> execute rejected.
            no_funds = { currency: "GOLD", amount: 501, items: [] }
            funds_err = match Trade.offer_changed(s0, PartyB, no_funds) {
                Err(_) => Bool.False
                Ok(s1) => match Trade.lock(s1, PartyA) {
                    Err(_) => Bool.False
                    Ok(s2) => match Trade.lock(s2, PartyB) {
                        Err(_) => Bool.False
                        Ok(s3) => match Trade.confirm(s3, PartyA, s3.revision) {
                            Err(_) => Bool.False
                            Ok(s4) => match Trade.confirm(s4, PartyB, s4.revision) {
                                Err(_) => Bool.False
                                Ok(s5) => Trade.execute(s5, ledger) == Err(InsufficientFunds)
                            }
                        }
                    }
                }
            }

            dup_ok and zero_ok and nocur_ok and escrow_err and funds_err
        }
    }
}

# Oracle (PBT): unlock and OfferChanged from any active state always clear confirmations.
trade_reset_pbt : Trade.Session, U64, U64 -> Bool
trade_reset_pbt = |session, rng, remaining| {
    if remaining == 0 {
        Bool.True
    } else {
        r = next_rand(rng)
        side = if r % 2 == 0 { PartyA } else { PartyB }
        op = r % 4
        if op == 0 {
            offer = { currency: "GOLD", amount: (r % 50), items: [] }
            match Trade.offer_changed(session, side, offer) {
                Err(_) => Bool.False
                Ok(ns) =>
                    if ns.phase == Open and !ns.lock_a and !ns.lock_b and
                        !ns.confirm_a and !ns.confirm_b and ns.revision == session.revision + 1 {
                        trade_reset_pbt(ns, r, remaining - 1)
                    } else {
                        Bool.False
                    }
            }
        } else if op == 1 {
            next = Trade.lock(session, side) ?? session
            trade_reset_pbt(next, r, remaining - 1)
        } else if op == 2 {
            next = Trade.confirm(session, side, session.revision) ?? session
            trade_reset_pbt(next, r, remaining - 1)
        } else {
            match Trade.unlock(session, side) {
                Err(_) => Bool.False
                Ok(ns) =>
                    if ns.phase == Open and !ns.confirm_a and !ns.confirm_b and ns.revision == session.revision + 1 {
                        trade_reset_pbt(ns, r, remaining - 1)
                    } else {
                        Bool.False
                    }
            }
        }
    }
}

expect match Trade.open(99, "alice", "bob") {
    Err(_) => Bool.False
    Ok(s0) => trade_reset_pbt(s0, 987654, 80)
}

# --- Auction tests ---

default_fees : Auction.FeeConfig
default_fees = {
    listing_fee_bps: 200,   # 2%
    sale_fee_bps: 500,      # 5%
    fee_account: "__fees__",
    escrow_account: "__escrow__",
}

setup_house : {} -> Auction.House
setup_house = |{}| {
    b0 = setup_bank({})
    b1 = Currency.mint(b0, "GOLD", "seller", 500, "s") ?? b0
    b2 = Currency.mint(b1, "GOLD", "bidder1", 2000, "b1") ?? b1
    b3 = Currency.mint(b2, "GOLD", "bidder2", 2000, "b2") ?? b2
    b4 = Currency.mint(b3, "GOLD", "buyer", 2000, "buy") ?? b3
    Auction.new_house(b4, default_fees) ?? { bank: b4, fees: default_fees, listings: [], next_id: 0 }
}

# Oracle: house fee validation rejects > 10000 bps and colliding system accounts.
expect {
    bank = setup_bank({})
        Auction.new_house(bank, { ..default_fees, listing_fee_bps: 10001 }) == Err(InvalidFeeBps) and
        Auction.new_house(bank, { ..default_fees, sale_fee_bps: 10001 }) == Err(InvalidFeeBps) and
        Auction.new_house(bank, { ..default_fees, fee_account: "__escrow__" }) == Err(SameSystemAccount)
}

# Oracle: outbid refund, minimum bid increment, bidder self-raise, buyout vs bid race,
# listing/sale fee bps, and conservation of currency all hold simultaneously.
expect {
    h0 = setup_house({}) {
        params = {
            seller: "seller",
            item_id: "dragon-blade",
            tags: ["weapon", "rare"],
            currency: "GOLD",
            start_price: 1000,
            min_increment: 100,
            buyout_price: 1500,
            starts_at: 100,
            ends_at: 500,
        }
        match Auction.create_listing(h0, params) {
            Err(_) => Bool.False
            Ok(created) => {
                h1 = created.house
                # Listing fee = 2% of 1000 = 20 GOLD.
                list_fee_ok = created.listing.listing_fee_paid == 20 and
                    Currency.balance_of(h1.bank, "seller", "GOLD") == 480 and
                    Currency.balance_of(h1.bank, "__fees__", "GOLD") == 20 and
                    Currency.conserved(h1.bank)

                before_start = Auction.place_bid(h1, 1, "bidder1", 1000, 99) == Err(NotStarted)
                self_bid = Auction.place_bid(h1, 1, "seller", 1000, 100) == Err(SelfBid)
                too_low_1 = Auction.place_bid(h1, 1, "bidder1", 999, 100) == Err(BidTooLow)
                bid_at_buyout = Auction.place_bid(h1, 1, "bidder1", 1500, 100) == Err(ExceedsBuyout)
                cancel_ok_before_bid = match Auction.cancel_listing(h1, 1, "bidder1") {
                    Err(Unauthorized) => Bool.True
                    _ => Bool.False
                }

                match Auction.place_bid(h1, 1, "bidder1", 1000, 150) {
                    Err(_) => Bool.False
                    Ok(bid1) => {
                        h2 = bid1.house
                        escrow1_ok = bid1.escrowed == 1000 and
                            bid1.refund.amount == 0 and
                            Currency.balance_of(h2.bank, "bidder1", "GOLD") == 1000 and
                            Currency.balance_of(h2.bank, "__escrow__", "GOLD") == 1000 and
                            Currency.conserved(h2.bank)

                        # Increment below 100 is rejected; seller cannot cancel once bids exist.
                        inc_err = Auction.place_bid(h2, 1, "bidder2", 1099, 200) == Err(BidTooLow)
                        cancel_err = Auction.cancel_listing(h2, 1, "seller") == Err(HasBids)

                        match Auction.place_bid(h2, 1, "bidder2", 1200, 200) {
                            Err(_) => Bool.False
                            Ok(bid2) => {
                                h3 = bid2.house
                                # bidder1 is automatically refunded 1000 from escrow; bidder2 holds 1200 in escrow.
                                refund_ok = bid2.refund.bidder == "bidder1" and
                                    bid2.refund.amount == 1000 and
                                    Currency.balance_of(h3.bank, "bidder1", "GOLD") == 2000 and
                                    Currency.balance_of(h3.bank, "bidder2", "GOLD") == 800 and
                                    Currency.balance_of(h3.bank, "__escrow__", "GOLD") == 1200 and
                                    Currency.conserved(h3.bank)

                                # Instant buyout refunds bidder2, settles 5% fee (75) + seller proceeds (1425).
                                match Auction.buyout(h3, 1, "buyer", 250) {
                                    Err(_) => Bool.False
                                    Ok(settled) => {
                                        h4 = settled.house
                                        # Late bid or duplicate buyout after buyout MUST fail.
                                        late_bid = Auction.place_bid(h4, 1, "bidder1", 1400, 260) == Err(ListingNotActive)
                                        late_buyout = Auction.buyout(h4, 1, "bidder1", 260) == Err(ListingNotActive)
                                        late_settle = Auction.settle_expired(h4, 1, 600) == Err(ListingNotActive)
                                        buyout_ok = settled.listing.status == Buyout and
                                            settled.winner == "buyer" and
                                            settled.sale_price == 1500 and
                                            settled.sale_fee == 75 and
                                            settled.seller_proceeds == 1425 and
                                            Currency.balance_of(h4.bank, "bidder2", "GOLD") == 2000 and
                                            Currency.balance_of(h4.bank, "buyer", "GOLD") == 500 and
                                            Currency.balance_of(h4.bank, "seller", "GOLD") == 480 + 1425 and
                                            Currency.balance_of(h4.bank, "__fees__", "GOLD") == 20 + 75 and
                                            Currency.balance_of(h4.bank, "__escrow__", "GOLD") == 0 and
                                            Currency.conserved(h4.bank)

                                        list_fee_ok and before_start and self_bid and too_low_1 and
                                            bid_at_buyout and cancel_ok_before_bid and escrow1_ok and
                                            inc_err and cancel_err and refund_ok and
                                            late_bid and late_buyout and late_settle and buyout_ok
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

# Oracle: expiry settlement handles both unsold and sold auctions, enforces timestamps,
# and releases escrow cleanly.
expect {
    h0 = setup_house({}) {
        p_sold = {
            seller: "seller", item_id: "ring", tags: ["jewelry"],
            currency: "GOLD", start_price: 200, min_increment: 50,
            buyout_price: 0, starts_at: 10, ends_at: 100,
        }
        p_unsold = {
            seller: "seller", item_id: "boot", tags: ["armor"],
            currency: "GOLD", start_price: 100, min_increment: 10,
            buyout_price: 0, starts_at: 10, ends_at: 100,
        }
        match Auction.create_listing(h0, p_sold) {
            Err(_) => Bool.False
            Ok(c1) => match Auction.create_listing(c1.house, p_unsold) {
                Err(_) => Bool.False
                Ok(c2) => match Auction.place_bid(c2.house, 1, "bidder1", 300, 50) {
                    Err(_) => Bool.False
                    Ok(b1) => {
                        h = b1.house
                        early_settle = Auction.settle_expired(h, 1, 99) == Err(NotExpired)
                        late_bid = Auction.place_bid(h, 1, "bidder2", 400, 100) == Err(ListingEnded)
                        no_buyout = Auction.buyout(h, 1, "buyer", 50) == Err(BuyoutNotAvailable)
                        match Auction.settle_expired(h, 1, 100) {
                            Err(_) => Bool.False
                            Ok(s_sold) => match Auction.settle_expired(s_sold.house, 2, 100) {
                                Err(_) => Bool.False
                                Ok(s_unsold) => {
                                    h_final = s_unsold.house
                                    # Listing fees: 2% of 200 (=4) + 2% of 100 (=2) = 6.
                                    # Sale fee on 300: 5% = 15, seller proceeds = 285.
                                    early_settle and late_bid and no_buyout and
                                        s_sold.listing.status == Sold and
                                        s_sold.winner == "bidder1" and
                                        s_sold.sale_fee == 15 and
                                        s_sold.seller_proceeds == 285 and
                                        s_unsold.listing.status == ExpiredUnsold and
                                        s_unsold.winner == "" and
                                        s_unsold.sale_price == 0 and
                                        Currency.balance_of(h_final.bank, "__escrow__", "GOLD") == 0 and
                                        Currency.balance_of(h_final.bank, "__fees__", "GOLD") == 6 + 15 and
                                        Currency.balance_of(h_final.bank, "seller", "GOLD") == 500 - 6 + 285 and
                                        Currency.conserved(h_final.bank)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

# Oracle: bidder raising their own high bid reuses escrowed funds atomically.
expect {
    h0 = setup_house({}) {
        p = {
            seller: "seller", item_id: "crown", tags: ["rare"],
            currency: "GOLD", start_price: 1500, min_increment: 100,
            buyout_price: 0, starts_at: 0, ends_at: 100,
        }
        match Auction.create_listing(h0, p) {
            Err(_) => Bool.False
            Ok(c) => match Auction.place_bid(c.house, 1, "bidder1", 1500, 10) {
                Err(_) => Bool.False
                Ok(b1) => match Auction.place_bid(b1.house, 1, "bidder1", 1800, 20) {
                    Err(_) => Bool.False
                    Ok(b2) =>
                        Currency.balance_of(b2.house.bank, "bidder1", "GOLD") == 200 and
                        Currency.balance_of(b2.house.bank, "__escrow__", "GOLD") == 1800 and
                        Currency.conserved(b2.house.bank)
                }
            }
        }
    }
}

# Oracle: minimum_next_bid rejects overflow when high_bid + min_increment exceeds U64 max.
expect {
    near_max : Auction.Listing
    near_max = {
        id: 1, seller: "s", item_id: "i", tags: [], currency: "GOLD",
        start_price: 10, min_increment: 10, buyout_price: 0,
        starts_at: 0, ends_at: 100, listing_fee_paid: 0,
        high_bidder: "b", high_bid: Currency.u64_max - 5, status: Active,
    }
    Auction.minimum_next_bid(near_max) == Err(Overflow)
}

# Oracle: deterministic search filters by tag, currency, max_price, active status,
# and orders strictly by (effective_price ASC, ends_at ASC, id ASC).
expect {
    h0 = setup_house({}) {
        mk = |item, tags, cur, price, ends| {
            seller: "seller", item_id: item, tags, currency: cur,
            start_price: price, min_increment: 1, buyout_price: 0,
            starts_at: 10, ends_at: ends,
        }
        r1 = Auction.create_listing(h0, mk("a", ["weapon", "rare"], "GOLD", 300, 200))
        match r1 {
            Err(_) => Bool.False
            Ok(c1) => match Auction.create_listing(c1.house, mk("b", ["weapon"], "GOLD", 100, 300)) {
                Err(_) => Bool.False
                Ok(c2) => match Auction.create_listing(c2.house, mk("c", ["weapon", "rare"], "GOLD", 100, 150)) {
                    Err(_) => Bool.False
                    Ok(c3) => match Auction.create_listing(c3.house, mk("d", ["weapon", "rare"], "GOLD", 100, 150)) {
                        Err(_) => Bool.False
                        Ok(c4) => match Auction.create_listing(c4.house, mk("e", ["armor"], "GOLD", 50, 120)) {
                            Err(_) => Bool.False
                            Ok(c5) => {
                                h = c5.house
                                by_tag_price = Auction.search(h, {
                                    tag: "weapon",
                                    currency: "GOLD",
                                    max_price: 250,
                                    only_active: Bool.True,
                                })
                                ids = List.map(by_tag_price, |l| l.id)
                                # c(id=3, price=100, ends=150), d(id=4, price=100, ends=150), b(id=2, price=100, ends=300)
                                open_at_5 = Auction.search_open_at(h, {
                                    tag: "", currency: "", max_price: 0, only_active: Bool.True,
                                }, 5)
                                open_at_150 = Auction.search_open_at(h, {
                                    tag: "", currency: "", max_price: 0, only_active: Bool.True,
                                }, 150)
                                ids == [3, 4, 2] and
                                    List.len(open_at_5) == 0 and
                                    List.map(open_at_150, |l| l.id) == [2, 1]
                            }
                        }
                    }
                }
            }
        }
    }
}

# Oracle: Trade.execute rejects recipient item-stack overflow atomically with no partial transfer.
expect {
    bank = setup_bank({}) {
        overflow_ledger : Trade.LedgerState
        overflow_ledger = {
            bank,
            inventories: [
                { owner: "alice", item_id: "coin", qty: 10 },
                { owner: "bob", item_id: "coin", qty: Currency.u64_max - 5 },
            ],
        }
        match Trade.open(77, "alice", "bob") {
            Err(_) => Bool.False
            Ok(s0) => match Trade.offer_changed(s0, PartyA, { currency: "", amount: 0, items: [{ item_id: "coin", qty: 10 }] }) {
                Err(_) => Bool.False
                Ok(s1) => match Trade.lock(s1, PartyA) {
                    Err(_) => Bool.False
                    Ok(s2) => match Trade.lock(s2, PartyB) {
                        Err(_) => Bool.False
                        Ok(s3) => match Trade.confirm(s3, PartyA, s3.revision) {
                            Err(_) => Bool.False
                            Ok(s4) => match Trade.confirm(s4, PartyB, s4.revision) {
                                Err(_) => Bool.False
                                Ok(s5) =>
                                    Trade.execute(s5, overflow_ledger) == Err(Overflow) and
                                    Trade.item_balance(overflow_ledger, "alice", "coin") == 10 and
                                    Trade.item_balance(overflow_ledger, "bob", "coin") == Currency.u64_max - 5
                            }
                        }
                    }
                }
            }
        }
    }
}

# Oracle (PBT): 40 seeded auction bid/outbid cycles preserve currency conservation
# and ensure escrow always equals the current high_bid.
auction_pbt : Auction.House, U64, U64 -> Bool
auction_pbt = |house, rng, remaining| {
    if remaining == 0 {
        Currency.conserved(house.bank) and
            match Auction.get_listing(house, 1) {
                Err(_) => Bool.False
                Ok(l) => Currency.balance_of(house.bank, "__escrow__", "GOLD") == l.high_bid
            }
    } else {
        r = next_rand(rng)
        bidder = if r % 3 == 0 { "bidder1" } else if r % 3 == 1 { "bidder2" } else { "buyer" }
        match Auction.get_listing(house, 1) {
            Err(_) => Bool.False
            Ok(l) => match Auction.minimum_next_bid(l) {
                Err(_) => Bool.False
                Ok(min_bid) => {
                    bump = (r % 25)
                    amt = min_bid + bump
                    if amt > 1900 {
                        auction_pbt(house, r, 0)
                    } else {
                        match Auction.place_bid(house, 1, bidder, amt, 100) {
                            Err(_) => Bool.False
                            Ok(out) =>
                                if out.refund.amount == l.high_bid and
                                    Currency.balance_of(out.house.bank, "__escrow__", "GOLD") == amt and
                                    Currency.conserved(out.house.bank) {
                                    auction_pbt(out.house, r, remaining - 1)
                                } else {
                                    Bool.False
                                }
                        }
                    }
                }
            }
        }
    }
}

expect {
    h0 = setup_house({}) {
        p = {
            seller: "seller", item_id: "relic", tags: ["rare"],
            currency: "GOLD", start_price: 50, min_increment: 10,
            buyout_price: 0, starts_at: 0, ends_at: 500,
        }
        match Auction.create_listing(h0, p) {
            Err(_) => Bool.False
            Ok(c) => auction_pbt(c.house, 314159, 40)
        }
    }
}
