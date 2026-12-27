import econ.Currency

EconomyCurrency0225z := {}.{}

# Currency registration queries, mint/transfer/burn supply conservation, and affordability checks.
expect {
    spec : Currency.CurrencySpec
    spec = { code: "CRED", decimals: 2, symbol: "$" }

    b0 = Currency.empty
    empty_ok =
        !Currency.has_currency(b0, "CRED") and
        Currency.currency_count(b0) == 0 and
        Currency.get_currency(b0, "CRED") == Err(UnknownCurrency) and
        Currency.format_amount(b0, "CRED", 100) == Err(UnknownCurrency)

    flow_ok = match Currency.register_currency(b0, spec) {
        Err(_) => Bool.False
        Ok(b1) => match Currency.mint(b1, "CRED", "alice", 1000, "initial") {
            Err(_) => Bool.False
            Ok(b2) => match Currency.transfer(b2, "CRED", "alice", "bob", 350, "pay") {
                Err(_) => Bool.False
                Ok(b3) => match Currency.burn(b3, "CRED", "bob", 150, "fee") {
                    Err(_) => Bool.False
                    Ok(b4) =>
                        Currency.has_currency(b4, "CRED") and
                        Currency.currency_count(b4) == 1 and
                        Currency.balance_of(b4, "alice", "CRED") == 650 and
                        Currency.balance_of(b4, "bob", "CRED") == 200 and
                        Currency.has_balance(b4, "alice", "CRED") and
                        Currency.can_afford(b4, "alice", "CRED", 650) and
                        !Currency.can_afford(b4, "alice", "CRED", 651) and
                        Currency.total_minted(b4, "CRED") == 1000 and
                        Currency.total_burned(b4, "CRED") == 150 and
                        Currency.total_supply(b4, "CRED") == Ok(850) and
                        Currency.supply_conserved(b4, "CRED") and
                        Currency.conserved(b4) and
                        Currency.ledger_len(b4) == 3 and
                        Currency.format_amount(b4, "CRED", 850) == Ok("$8.50") and
                        Currency.mint(b4, "CRED", "alice", 0, "zero") == Err(ZeroAmount) and
                        Currency.transfer(b4, "CRED", "alice", "alice", 10, "self") == Err(SelfTransfer) and
                        Currency.burn(b4, "CRED", "bob", 201, "over") == Err(InsufficientFunds)
                }
            }
        }
    }

    empty_ok and flow_ok
}
