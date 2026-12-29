## Multi-currency integer minor-unit accounts with overflow-safe arithmetic,
## immutable ledger entries, conservation-of-supply checks, and formatted display.
Currency := {}.{
    CurrencySpec : { code : Str, decimals : U8, symbol : Str }
    Balance : { account : Str, currency : Str, amount : U64 }
    SupplyTotal : { currency : Str, amount : U64 }

    EntryKind : [Mint, Burn, Transfer]

    LedgerEntry : {
        seq : U64,
        kind : EntryKind,
        currency : Str,
        from_account : Str,
        to_account : Str,
        amount : U64,
        memo : Str,
    }

    Bank : {
        specs : List(CurrencySpec),
        balances : List(Balance),
        ledger : List(LedgerEntry),
        next_seq : U64,
        minted : List(SupplyTotal),
        burned : List(SupplyTotal),
    }

    u64_max : U64
    u64_max = 18446744073709551615.U64

    max_decimals : U8
    max_decimals = 18

    ## Create an empty multi-currency bank with no registered currencies or entries.
    empty : Bank
    empty = {
        specs: [],
        balances: [],
        ledger: [],
        next_seq: 0,
        minted: [],
        burned: [],
    }

    ## Overflow-safe U64 addition.
    checked_add : U64, U64 -> Try(U64, [Overflow])
    checked_add = |a, b| {
        if a > u64_max - b {
            Err(Overflow)
        } else {
            Ok(a + b)
        }
    }

    ## Underflow-safe U64 subtraction.
    checked_sub : U64, U64 -> Try(U64, [InsufficientFunds])
    checked_sub = |a, b| {
        if b > a {
            Err(InsufficientFunds)
        } else {
            Ok(a - b)
        }
    }

    ## Overflow-safe floor(amount * bps / 10000) for basis points in 0..=10000.
    checked_mul_bps : U64, U64 -> Try(U64, [InvalidBasisPoints])
    checked_mul_bps = |amount, bps| {
        if bps > 10000 {
            Err(InvalidBasisPoints)
        } else {
            q = amount / 10000
            r = amount % 10000
            # Since bps <= 10000, q * bps + (r * bps) / 10000 <= amount <= u64_max.
            Ok(q * bps + (r * bps) / 10000)
        }
    }

    ## Register a currency specification. Codes must be 1..=8 uppercase ASCII
    ## letters or digits, and decimals must be 0..=18 so 10^decimals fits in U64.
    register_currency : Bank, CurrencySpec -> Try(Bank, [InvalidCode, InvalidDecimals, DuplicateCurrency])
    register_currency = |bank, spec| {
        if !valid_code(spec.code) {
            Err(InvalidCode)
        } else if spec.decimals > max_decimals {
            Err(InvalidDecimals)
        } else if has_currency(bank, spec.code) {
            Err(DuplicateCurrency)
        } else {
            Ok({ ..bank, specs: List.append(bank.specs, spec) })
        }
    }

    ## Return whether a currency code is registered in the bank.
    has_currency : Bank, Str -> Bool
    has_currency = |bank, code| List.any(bank.specs, |spec| spec.code == code)

    ## Look up a registered currency specification.
    get_currency : Bank, Str -> Try(CurrencySpec, [UnknownCurrency])
    get_currency = |bank, code| {
        found = List.fold(bank.specs, Err(UnknownCurrency), |acc, spec| match acc {
            Ok(_) => acc
            Err(_) => if spec.code == code { Ok(spec) } else { acc }
        })
        found
    }

    ## Return the minor-unit balance for an account and currency (0 if absent).
    balance_of : Bank, Str, Str -> U64
    balance_of = |bank, account, currency| {
        List.fold(bank.balances, 0.U64, |acc, b| {
            if b.account == account and b.currency == currency { b.amount } else { acc }
        })
    }

    ## Mint new minor units into an account, appending an immutable Mint entry.
    mint : Bank, Str, Str, U64, Str -> Try(Bank, [UnknownCurrency, InvalidAccount, ZeroAmount, Overflow])
    mint = |bank, currency, to_account, amount, memo| {
        if !has_currency(bank, currency) {
            Err(UnknownCurrency)
        } else if !valid_account(to_account) {
            Err(InvalidAccount)
        } else if amount == 0 {
            Err(ZeroAmount)
        } else {
            current = balance_of(bank, to_account, currency)
            minted_now = supply_of(bank.minted, currency)
            match checked_add(current, amount) {
                Err(Overflow) => Err(Overflow)
                Ok(next_bal) => match checked_add(minted_now, amount) {
                    Err(Overflow) => Err(Overflow)
                    Ok(next_minted) => match checked_add(bank.next_seq, 1) {
                        Err(Overflow) => Err(Overflow)
                        Ok(next_seq) => {
                            entry : LedgerEntry
                            entry = {
                                seq: bank.next_seq,
                                kind: Mint,
                                currency,
                                from_account: "",
                                to_account,
                                amount,
                                memo,
                            }
                            Ok({
                                ..bank,
                                balances: set_balance(bank.balances, to_account, currency, next_bal),
                                ledger: List.append(bank.ledger, entry),
                                next_seq,
                                minted: set_supply(bank.minted, currency, next_minted),
                            })
                        }
                    }
                }
            }
        }
    }

    ## Burn minor units from an account, appending an immutable Burn entry.
    burn : Bank, Str, Str, U64, Str -> Try(Bank, [UnknownCurrency, InvalidAccount, ZeroAmount, InsufficientFunds, Overflow])
    burn = |bank, currency, from_account, amount, memo| {
        if !has_currency(bank, currency) {
            Err(UnknownCurrency)
        } else if !valid_account(from_account) {
            Err(InvalidAccount)
        } else if amount == 0 {
            Err(ZeroAmount)
        } else {
            current = balance_of(bank, from_account, currency)
            burned_now = supply_of(bank.burned, currency)
            match checked_sub(current, amount) {
                Err(InsufficientFunds) => Err(InsufficientFunds)
                Ok(next_bal) => match checked_add(burned_now, amount) {
                    Err(Overflow) => Err(Overflow)
                    Ok(next_burned) => match checked_add(bank.next_seq, 1) {
                        Err(Overflow) => Err(Overflow)
                        Ok(next_seq) => {
                            entry : LedgerEntry
                            entry = {
                                seq: bank.next_seq,
                                kind: Burn,
                                currency,
                                from_account,
                                to_account: "",
                                amount,
                                memo,
                            }
                            Ok({
                                ..bank,
                                balances: set_balance(bank.balances, from_account, currency, next_bal),
                                ledger: List.append(bank.ledger, entry),
                                next_seq,
                                burned: set_supply(bank.burned, currency, next_burned),
                            })
                        }
                    }
                }
            }
        }
    }

    ## Atomically transfer minor units between two distinct accounts.
    ## Fails with no state mutation on insufficient funds or destination overflow.
    transfer : Bank, Str, Str, Str, U64, Str -> Try(Bank, [UnknownCurrency, InvalidAccount, ZeroAmount, SelfTransfer, InsufficientFunds, Overflow])
    transfer = |bank, currency, from_account, to_account, amount, memo| {
        if !has_currency(bank, currency) {
            Err(UnknownCurrency)
        } else if !valid_account(from_account) or !valid_account(to_account) {
            Err(InvalidAccount)
        } else if from_account == to_account {
            Err(SelfTransfer)
        } else if amount == 0 {
            Err(ZeroAmount)
        } else {
            src = balance_of(bank, from_account, currency)
            dst = balance_of(bank, to_account, currency)
            match checked_sub(src, amount) {
                Err(InsufficientFunds) => Err(InsufficientFunds)
                Ok(next_src) => match checked_add(dst, amount) {
                    Err(Overflow) => Err(Overflow)
                    Ok(next_dst) => match checked_add(bank.next_seq, 1) {
                        Err(Overflow) => Err(Overflow)
                        Ok(next_seq) => {
                            entry : LedgerEntry
                            entry = {
                                seq: bank.next_seq,
                                kind: Transfer,
                                currency,
                                from_account,
                                to_account,
                                amount,
                                memo,
                            }
                            after_src = set_balance(bank.balances, from_account, currency, next_src)
                            after_dst = set_balance(after_src, to_account, currency, next_dst)
                            Ok({
                                ..bank,
                                balances: after_dst,
                                ledger: List.append(bank.ledger, entry),
                                next_seq,
                            })
                        }
                    }
                }
            }
        }
    }

    ## Overflow-safe sum of all live account balances for a currency.
    total_supply : Bank, Str -> Try(U64, [Overflow])
    total_supply = |bank, currency| {
        List.fold_until(bank.balances, Ok(0.U64), |acc, b| match acc {
            Err(Overflow) => Break(Err(Overflow))
            Ok(total) => {
                if b.currency == currency {
                    match checked_add(total, b.amount) {
                        Ok(next) => Continue(Ok(next))
                        Err(Overflow) => Break(Err(Overflow))
                    }
                } else {
                    Continue(Ok(total))
                }
            }
        })
    }

    ## Cumulative minted minor units recorded for a currency.
    total_minted : Bank, Str -> U64
    total_minted = |bank, currency| supply_of(bank.minted, currency)

    ## Cumulative burned minor units recorded for a currency.
    total_burned : Bank, Str -> U64
    total_burned = |bank, currency| supply_of(bank.burned, currency)

    ## Check conservation of supply for one currency:
    ## sum(live balances) + total_burned == total_minted.
    supply_conserved : Bank, Str -> Bool
    supply_conserved = |bank, currency| {
        match total_supply(bank, currency) {
            Err(Overflow) => Bool.False
            Ok(live) => match checked_add(live, total_burned(bank, currency)) {
                Err(Overflow) => Bool.False
                Ok(accounted) => accounted == total_minted(bank, currency)
            }
        }
    }

    ## Check supply conservation for every registered currency and verify that
    ## replaying the immutable ledger from zero reproduces every account balance.
    conserved : Bank -> Bool
    conserved = |bank| {
        specs_ok = List.all(bank.specs, |spec| supply_conserved(bank, spec.code))
        seq_ok = bank.next_seq == List.len(bank.ledger)
        if !specs_ok or !seq_ok {
            Bool.False
        } else {
            match replay_ledger(bank.ledger, bank.specs) {
                Err(_) => Bool.False
                Ok(replayed) => balances_match(bank, replayed) and balances_match(replayed, bank)
            }
        }
    }

    ## Return all immutable ledger entries in append order.
    ledger_entries : Bank -> List(LedgerEntry)
    ledger_entries = |bank| bank.ledger

    ## Return all ledger entries where the account is sender or recipient.
    ledger_for_account : Bank, Str -> List(LedgerEntry)
    ledger_for_account = |bank, account| {
        List.keep_if(bank.ledger, |e| e.from_account == account or e.to_account == account)
    }

    ## Format minor units according to a CurrencySpec (e.g. "$123.45" or "500 GOLD").
    format_minor : CurrencySpec, U64 -> Str
    format_minor = |spec, amount| {
        if spec.decimals == 0 or spec.decimals > max_decimals {
            if spec.symbol == "" {
                "${U64.to_str(amount)} ${spec.code}"
            } else {
                "${spec.symbol}${U64.to_str(amount)}"
            }
        } else {
            divisor = pow10(spec.decimals)
            whole = amount / divisor
            frac = amount % divisor
            frac_raw = U64.to_str(frac)
            frac_padded = pad_left_zero(frac_raw, U8.to_u64(spec.decimals))
            if spec.symbol == "" {
                "${U64.to_str(whole)}.${frac_padded} ${spec.code}"
            } else {
                "${spec.symbol}${U64.to_str(whole)}.${frac_padded}"
            }
        }
    }

    ## Number of registered currency specifications in the bank.
    currency_count : Bank -> U64
    currency_count = |bank| List.len(bank.specs)

    ## Registered currency codes in registration order.
    currency_codes : Bank -> List(Str)
    currency_codes = |bank| List.map(bank.specs, |spec| spec.code)

    ## Number of immutable entries currently recorded in the ledger.
    ledger_len : Bank -> U64
    ledger_len = |bank| List.len(bank.ledger)

    ## Report whether an account holds a strictly positive balance in a currency.
    has_balance : Bank, Str, Str -> Bool
    has_balance = |bank, account, currency| balance_of(bank, account, currency) > 0

    ## Report whether an account holds at least `amount` minor units of a currency.
    can_afford : Bank, Str, Str, U64 -> Bool
    can_afford = |bank, account, currency, amount| balance_of(bank, account, currency) >= amount

    ## Format minor units using a currency registered in the bank.
    format_amount : Bank, Str, U64 -> Try(Str, [UnknownCurrency])
    format_amount = |bank, currency, amount| {
        match get_currency(bank, currency) {
            Err(UnknownCurrency) => Err(UnknownCurrency)
            Ok(spec) => Ok(format_minor(spec, amount))
        }
    }
}

valid_code : Str -> Bool
valid_code = |code| {
    bytes = Str.to_utf8(code)
    n = List.len(bytes)
    n >= 1 and n <= 8 and List.all(bytes, |b| (b >= 65 and b <= 90) or (b >= 48 and b <= 57))
}

valid_account : Str -> Bool
valid_account = |account| Str.count_utf8_bytes(account) > 0

supply_of : List(Currency.SupplyTotal), Str -> U64
supply_of = |totals, currency| {
    List.fold(totals, 0.U64, |acc, t| if t.currency == currency { t.amount } else { acc })
}

set_supply : List(Currency.SupplyTotal), Str, U64 -> List(Currency.SupplyTotal)
set_supply = |totals, currency, amount| {
    replaced = List.fold(totals, { found: Bool.False, items: [] }, |acc, t| {
        if t.currency == currency {
            { found: Bool.True, items: List.append(acc.items, { currency, amount }) }
        } else {
            { found: acc.found, items: List.append(acc.items, t) }
        }
    })
    if replaced.found {
        replaced.items
    } else {
        List.append(replaced.items, { currency, amount })
    }
}

set_balance : List(Currency.Balance), Str, Str, U64 -> List(Currency.Balance)
set_balance = |balances, account, currency, amount| {
    replaced = List.fold(balances, { found: Bool.False, items: [] }, |acc, b| {
        if b.account == account and b.currency == currency {
            next_items = if amount == 0 {
                acc.items
            } else {
                List.append(acc.items, { account, currency, amount })
            }
            { found: Bool.True, items: next_items }
        } else {
            { found: acc.found, items: List.append(acc.items, b) }
        }
    })
    if replaced.found or amount == 0 {
        replaced.items
    } else {
        List.append(replaced.items, { account, currency, amount })
    }
}

replay_ledger : List(Currency.LedgerEntry), List(Currency.CurrencySpec) -> Try(Currency.Bank, [ReplayFailed])
replay_ledger = |entries, specs| {
    seed_bank = List.fold(specs, Currency.empty, |b, spec| { ..b, specs: List.append(b.specs, spec) })
    List.fold_until(entries, Ok(seed_bank), |acc, entry| match acc {
        Err(e) => Break(Err(e))
        Ok(b) => {
            if entry.seq != b.next_seq {
                Break(Err(ReplayFailed))
            } else {
                step = match entry.kind {
                    Mint => match Currency.mint(b, entry.currency, entry.to_account, entry.amount, entry.memo) {
                        Ok(nb) => Ok(nb)
                        Err(_) => Err(ReplayFailed)
                    }
                    Burn => match Currency.burn(b, entry.currency, entry.from_account, entry.amount, entry.memo) {
                        Ok(nb) => Ok(nb)
                        Err(_) => Err(ReplayFailed)
                    }
                    Transfer => match Currency.transfer(b, entry.currency, entry.from_account, entry.to_account, entry.amount, entry.memo) {
                        Ok(nb) => Ok(nb)
                        Err(_) => Err(ReplayFailed)
                    }
                }
                match step {
                    Ok(nb) => Continue(Ok(nb))
                    Err(e) => Break(Err(e))
                }
            }
        }
    })
}

balances_match : Currency.Bank, Currency.Bank -> Bool
balances_match = |a, b| {
    List.all(a.balances, |bal| Currency.balance_of(b, bal.account, bal.currency) == bal.amount)
}

pow10 : U8 -> U64
pow10 = |exp| {
    if exp == 0 {
        1.U64
    } else {
        10.U64 * pow10(exp - 1)
    }
}

pad_left_zero : Str, U64 -> Str
pad_left_zero = |text, width| {
    len = Str.count_utf8_bytes(text)
    if len >= width {
        text
    } else {
        pad_left_zero("0${text}", width)
    }
}

# Unit expectations for Currency bank queries, ledger conservation, and formatting.
expect {
    usd = { code: "USD", decimals: 2, symbol: "$" }
    b1 = Currency.register_currency(Currency.empty, usd) ?? Currency.empty
    b2 = Currency.mint(b1, "USD", "alice", 1234, "seed") ?? b1
    b3 = Currency.transfer(b2, "USD", "alice", "bob", 234, "split") ?? b2
    b4 = Currency.burn(b3, "USD", "bob", 34, "fee") ?? b3
    Currency.currency_count(b4) == 1
        and Currency.currency_codes(b4) == ["USD"]
        and Currency.ledger_len(b4) == 3
        and Currency.has_balance(b4, "alice", "USD")
        and !Currency.has_balance(b4, "carol", "USD")
        and Currency.can_afford(b4, "alice", "USD", 1000)
        and !Currency.can_afford(b4, "alice", "USD", 1001)
        and Currency.balance_of(b4, "bob", "USD") == 200
        and Currency.conserved(b4)
        and Currency.format_amount(b4, "USD", 1234) == Ok("$12.34")
}
