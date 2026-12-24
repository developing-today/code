import kit.Commands
import kit.Panel

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}


## A rate is APR in thousandths of a percent, so 6.875% is 6875. Money is in cents.
Loan : { principal : U64, rate : U64, months : U64 }

Debt : { name : Str, balance : U64, rate : U64, minimum : U64 }

Model : { loan : [NoLoan, Loan(Loan)], debts : List(Debt), budget : U64, start : [Unset, From(U64)], showing : [Schedule, Payoff], message : Str, ok : Bool }

## The result of paying the debts down in one order.
Plan : { months : U64, interest : U64, order : List(Str), finished : Bool }

title = "Loan & Debt Amortizer"
app_id = "loan-debt-amortizer"
help = "Enter loan <amount> <APR%> <months> for a payment and schedule, like loan 1000 12% 12. For several debts, enter debt <name> <balance> <APR%> <minimum> for each and budget <monthly amount>; debts compares avalanche (highest APR first) with snowball (smallest balance first). Also: drop <name>, start <YYYY-MM> for dates, schedule to go back to the loan."

limit : U64
limit = 512

max_debts : U64
max_debts = 12

## The most months a payoff plan runs before it is called hopeless.
horizon : U64
horizon = 1200

## A balance past this many cents (100 billion dollars) has outgrown any
## budget the planner accepts, so the plan stops there as never finishing
## rather than let the interest arithmetic overflow.
ceiling : U64
ceiling = 10000000000000

max_money : U64
max_money = 500000000

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { loan: NoLoan, debts: [], budget: 0, start: Unset, showing: Schedule, message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 512 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one command at a time.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => List.fold(
        [["debt", "card", "5000", "24.99%", "150"], ["debt", "loan", "1200", "7%", "60"], ["debt", "store", "800", "19.99%", "35"], ["budget", "600"], ["loan", "1000", "12%", "12"]],
        init(0),
        apply,
    )
    Submit(words) => apply(model, words)
}

apply : Model, List(Str) -> Model
apply = |model, words| match words {
    ["loan", amount, rate_text, count] => match (money_of(amount), rate_of(rate_text), months_of(count)) {
        (Err(e), _, _) => Commands.fail(model, e)
        (_, Err(e), _) => Commands.fail(model, e)
        (_, _, Err(e)) => Commands.fail(model, e)
        (Ok(principal), Ok(rate), Ok(months)) => {
            if principal == 0 {
                Commands.fail(model, "Give the loan an amount above $0.")
            } else {
                payment = payment_for({ principal, rate, months })
                Commands.succeed({ ..model, loan: Loan({ principal, rate, months }), showing: Schedule }, "${money(principal)} at ${percent(rate)} APR over ${plural(months, "month")} costs ${money(payment)} a month.")
            }
        }
    }
    ["debt", name, amount, rate_text, low] => match (money_of(amount), rate_of(rate_text), money_of(low)) {
        (Err(e), _, _) => Commands.fail(model, e)
        (_, Err(e), _) => Commands.fail(model, e)
        (_, _, Err(e)) => Commands.fail(model, e)
        (Ok(balance), Ok(rate), Ok(minimum)) => {
            replacing = List.any(model.debts, |d| d.name == name)
            if !valid_name(name) {
                Commands.fail(model, "Name a debt with up to 24 letters, digits, - or _, like card.")
            } else if balance == 0 {
                Commands.fail(model, "Give ${name} a balance above $0; drop ${name} removes a paid debt.")
            } else if minimum == 0 {
                Commands.fail(model, "Give ${name} a minimum payment above $0.")
            } else if !replacing and List.len(model.debts) >= max_debts {
                Commands.fail(model, "This planner compares at most 12 debts.")
            } else {
                entry = { name, balance, rate, minimum }
                debts = if replacing { List.map(model.debts, |d| if d.name == name { entry } else { d }) } else { List.append(model.debts, entry) }
                verb = if replacing { "Updated" } else { "Added" }
                Commands.succeed({ ..model, debts, showing: Payoff }, "${verb} ${name}: ${money(balance)} at ${percent(rate)} APR, minimum ${money(minimum)}.")
            }
        }
    }
    ["drop", name] => {
        if List.any(model.debts, |d| d.name == name) {
            Commands.succeed({ ..model, debts: List.keep_if(model.debts, |d| d.name != name), showing: Payoff }, "Dropped ${name}.")
        } else {
            Commands.fail(model, no_debt(model, name))
        }
    }
    ["budget", amount] => match money_of(amount) {
        Err(e) => Commands.fail(model, e)
        Ok(budget) => Commands.succeed({ ..model, budget, showing: Payoff }, "Budget ${money(budget)} a month for all debts together.")
    }
    ["start", "none"] => Commands.succeed({ ..model, start: Unset }, "Schedules count months without dates.")
    ["start", text] => match month_of(text) {
        Ok(month) => Commands.succeed({ ..model, start: From(month) }, "The first payment is in ${month_label(month)}.")
        Err(_) => Commands.fail(model, "Give start a month as YYYY-MM, like start 2027-01, or start none.")
    }
    ["schedule"] => match model.loan {
        NoLoan => Commands.fail(model, "There is no loan yet. Enter one like loan 1000 12% 12.")
        Loan(_) => Commands.succeed({ ..model, showing: Schedule }, "Showing the loan schedule.")
    }
    ["debts"] => Commands.succeed({ ..model, showing: Payoff }, "Showing the debt payoff comparison.")
    _ => Commands.fail(model, help)
}

# --- Parsing ---

digits_of : List(U8) -> Try(U64, [Invalid])
digits_of = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 12 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

## The text with some ASCII bytes left out.
without : Str, List(U8) -> Str
without = |text, dropped| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(text), |b| !List.contains(dropped, b)))

## A whole number and up to `places` decimals, scaled by 10^places.
scaled : Str, U64 -> Try(U64, [Invalid])
scaled = |text, places| match Str.split_on(text, ".") {
    [whole] => match digits_of(Str.to_utf8(whole)) {
        Ok(n) => Ok(n * power(places))
        Err(e) => Err(e)
    }
    [whole, part] => {
        fraction = Str.to_utf8(part)
        if List.len(fraction) > places or List.is_empty(fraction) {
            Err(Invalid)
        } else {
            match (digits_of(Str.to_utf8(whole)), digits_of(fraction)) {
                (Ok(w), Ok(f)) => Ok(w * power(places) + f * power(places - List.len(fraction)))
                _ => Err(Invalid)
            }
        }
    }
    _ => Err(Invalid)
}

power : U64 -> U64
power = |n| if n == 0 { 1 } else { 10 * power(n - 1) }

## Dollars like 1000, $1,000 or 1000.50.
money_of : Str -> Try(U64, Str)
money_of = |text| {
    bare = without(text, [36, 44])
    match scaled(bare, 2) {
        Ok(cents) if cents <= max_money => Ok(cents)
        Ok(_) => Err("Keep amounts at or below $5,000,000.00.")
        Err(_) => Err("${quoted(text)} is not an amount. Write dollars like 1000, $1,000 or 1000.50.")
    }
}

## An APR like 12, 12% or 6.875%.
rate_of : Str -> Try(U64, Str)
rate_of = |text| {
    bare = without(text, [37])
    match scaled(bare, 3) {
        Ok(rate) if rate < 100000 => Ok(rate)
        _ => Err("${quoted(text)} is not an APR. Write a yearly rate from 0% to 99.999%, like 12% or 6.875%.")
    }
}

months_of : Str -> Try(U64, Str)
months_of = |text| match digits_of(Str.to_utf8(text)) {
    Ok(n) if n >= 1 and n <= 600 => Ok(n)
    _ => Err("Give the term in whole months from 1 to 600, like 360 for 30 years.")
}

## A month as years * 12 + month - 1.
month_of : Str -> Try(U64, [Invalid])
month_of = |text| match Str.split_on(text, "-") {
    [y, m] if Str.count_utf8_bytes(y) == 4 and Str.count_utf8_bytes(m) == 2 => match (digits_of(Str.to_utf8(y)), digits_of(Str.to_utf8(m))) {
        (Ok(year), Ok(month)) if year >= 1900 and year <= 2999 and month >= 1 and month <= 12 => Ok(year * 12 + month - 1)
        _ => Err(Invalid)
    }
    _ => Err(Invalid)
}

valid_name : Str -> Bool
valid_name = |name| {
    bytes = Str.to_utf8(name)
    !List.is_empty(bytes) and List.len(bytes) <= 24 and List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 45 or b == 95)
}

quoted : Str -> Str
quoted = |text| "'${text}'"

no_debt : Model, Str -> Str
no_debt = |model, name| {
    if List.is_empty(model.debts) {
        "There are no debts yet. Add one like debt card 5000 24.99% 150."
    } else {
        "There is no debt named ${name}. The debts are ${Str.join_with(List.map(model.debts, |d| d.name), ", ")}."
    }
}

# --- Formatting ---

## Thousands separators for a whole number.
grouped : U64 -> Str
grouped = |n| {
    if n < 1000 {
        n.to_str()
    } else {
        rest = n % 1000
        pad = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${grouped(n // 1000)},${pad}${rest.to_str()}"
    }
}

money : U64 -> Str
money = |cents| {
    part = cents % 100
    pad = if part < 10 { "0" } else { "" }
    Str.concat("$", "${grouped(cents // 100)}.${pad}${part.to_str()}")
}

percent : U64 -> Str
percent = |rate| {
    whole = (rate // 1000).to_str()
    part = rate % 1000
    if part == 0 {
        "${whole}%"
    } else if part % 100 == 0 {
        "${whole}.${(part // 100).to_str()}%"
    } else if part % 10 == 0 {
        pad = if part < 100 { "0" } else { "" }
        "${whole}.${pad}${(part // 10).to_str()}%"
    } else {
        pad = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
        "${whole}.${pad}${part.to_str()}%"
    }
}

plural : U64, Str -> Str
plural = |n, word| if n == 1 { "1 ${word}" } else { "${n.to_str()} ${word}s" }

month_label : U64 -> Str
month_label = |month| {
    names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
    "${List.get(names, month % 12) ?? ""} ${(month // 12).to_str()}"
}

# --- One loan ---

## One month's interest, rounded half up to the cent.
interest_on : U64, U64 -> U64
interest_on = |balance, rate| (balance * rate * 2 + 1200000) // 2400000

## Whether paying `payment` a month clears `balance` within `left` months.
clears : U64, U64, U64, U64 -> Bool
clears = |balance, rate, left, payment| {
    owed = balance + interest_on(balance, rate)
    if payment >= owed {
        Bool.True
    } else if left <= 1 {
        Bool.False
    } else {
        clears(owed - payment, rate, left - 1, payment)
    }
}

## The smallest whole-cent payment that pays the loan off within its term.
payment_for : Loan -> U64
payment_for = |loan| search(loan, 1, loan.principal + interest_on(loan.principal, loan.rate))

search : Loan, U64, U64 -> U64
search = |loan, low, high| {
    if low >= high {
        low
    } else {
        middle = (low + high) // 2
        if clears(loan.principal, loan.rate, loan.months, middle) { search(loan, low, middle) } else { search(loan, middle + 1, high) }
    }
}

Row : { interest : U64, principal : U64, balance : U64, paid : U64 }

## Every month of the loan, ending with the payment that clears it.
rows_for : Loan -> List(Row)
rows_for = |loan| step_rows(loan.principal, loan.rate, payment_for(loan), [])

step_rows : U64, U64, U64, List(Row) -> List(Row)
step_rows = |balance, rate, payment, sofar| {
    charge = interest_on(balance, rate)
    owed = balance + charge
    paid = if payment >= owed { owed } else { payment }
    row = { interest: charge, principal: paid - charge, balance: owed - paid, paid }
    grown = List.append(sofar, row)
    if row.balance == 0 or List.len(grown) >= 600 { grown } else { step_rows(row.balance, rate, payment, grown) }
}

loan_lines : Model, Loan -> List(Str)
loan_lines = |model, loan| {
    payment = payment_for(loan)
    rows = rows_for(loan)
    interest = List.fold(rows, 0, |acc, row| acc + row.interest)
    closing_row = List.last(rows) ?? { interest: 0, principal: 0, balance: 0, paid: payment }
    last_note = if closing_row.paid == payment { "" } else { ", with a last payment of ${money(closing_row.paid)}" }
    head = "Payment ${money(payment)} a month for ${plural(List.len(rows), "month")} at ${percent(loan.rate)} APR${last_note}"
    totals = "Total interest ${money(interest)}; total paid ${money(loan.principal + interest)}"
    detail = if List.len(rows) <= 24 {
        List.map_with_index(rows, |row, i| "${when_of(model, i)}: interest ${money(row.interest)}, principal ${money(row.principal)}, balance ${money(row.balance)}")
    } else {
        year_lines(model, rows)
    }
    List.concat([head, totals], detail)
}

when_of : Model, U64 -> Str
when_of = |model, index| match model.start {
    Unset => "Month ${(index + 1).to_str()}"
    From(month) => month_label(month + index)
}

year_lines : Model, List(Row) -> List(Str)
year_lines = |model, rows| {
    years = (List.len(rows) + 11) // 12
    List.map_with_index(List.repeat(0, years), |_, y| {
        chunk = List.sublist(rows, { start: y * 12, len: 12 })
        paid_interest = List.fold(chunk, 0, |acc, row| acc + row.interest)
        paid_principal = List.fold(chunk, 0, |acc, row| acc + row.principal)
        closing = (List.last(chunk) ?? { interest: 0, principal: 0, balance: 0, paid: 0 }).balance
        label = match model.start {
            Unset => "Year ${(y + 1).to_str()}"
            From(month) => "Year ${(y + 1).to_str()} (to ${month_label(month + y * 12 + List.len(chunk) - 1)})"
        }
        "${label}: interest ${money(paid_interest)}, principal ${money(paid_principal)}, balance ${money(closing)}"
    })
}

# --- Several debts ---

ranked : List(Debt), [Avalanche, Snowball] -> List(U64)
ranked = |debts, strategy| {
    indexed = List.map_with_index(debts, |debt, i| { debt, i })
    sorted = List.sort_with(indexed, |a, b| match strategy {
        Avalanche => compare_keys([b.debt.rate, a.debt.balance, a.i], [a.debt.rate, b.debt.balance, b.i])
        Snowball => compare_keys([a.debt.balance, b.debt.rate, a.i], [b.debt.balance, a.debt.rate, b.i])
    })
    List.map(sorted, |entry| entry.i)
}

compare_keys : List(U64), List(U64) -> [Before, Same, After]
compare_keys = |left, right| match (List.first(left), List.first(right)) {
    (Ok(x), Ok(y)) => if x < y { Before } else if x > y { After } else { compare_keys(List.drop_first(left, 1), List.drop_first(right, 1)) }
    _ => Same
}

## Pay every debt with the budget each month: interest first, then each
## minimum, then whatever is left to the debts in the strategy's order.
plan_for : List(Debt), U64, [Avalanche, Snowball] -> Plan
plan_for = |debts, budget, strategy| run_months(debts, budget, ranked(debts, strategy), List.map(debts, |d| d.balance), { months: 0, interest: 0, order: [], finished: Bool.False })

run_months : List(Debt), U64, List(U64), List(U64), Plan -> Plan
run_months = |debts, budget, order, balances, sofar| {
    if List.all(balances, |b| b == 0) {
        { ..sofar, finished: Bool.True }
    } else if sofar.months >= horizon or List.any(balances, |b| b > ceiling) {
        sofar
    } else {
        charged = List.map_with_index(balances, |b, i| if b == 0 { 0 } else { b + interest_on(b, rate_at(debts, i)) })
        charges = List.fold(List.map_with_index(balances, |b, i| interest_on(b, rate_at(debts, i))), 0, |acc, x| acc + x)
        after_minimums = List.map_with_index(charged, |b, i| b - lesser(b, minimum_at(debts, i)))
        spent = List.fold(List.map_with_index(charged, |b, i| lesser(b, minimum_at(debts, i))), 0, |acc, x| acc + x)
        extra = List.fold(order, { left: after_minimums, pool: budget - spent }, |acc, target| {
            owed = List.get(acc.left, target) ?? 0
            paid = lesser(owed, acc.pool)
            { left: List.map_with_index(acc.left, |b, i| if i == target { b - paid } else { b }), pool: acc.pool - paid }
        })
        cleared = List.keep_oks(List.map_with_index(extra.left, |b, i| { b, i }), |entry| if entry.b == 0 and (List.get(balances, entry.i) ?? 0) > 0 { List.get(debts, entry.i) } else { Err(OutOfBounds) })
        run_months(debts, budget, order, extra.left, { ..sofar, months: sofar.months + 1, interest: sofar.interest + charges, order: List.concat(sofar.order, List.map(cleared, |d| d.name)) })
    }
}

lesser : U64, U64 -> U64
lesser = |a, b| if a < b { a } else { b }

rate_at : List(Debt), U64 -> U64
rate_at = |debts, i| (List.get(debts, i) ?? { name: "", balance: 0, rate: 0, minimum: 0 }).rate

minimum_at : List(Debt), U64 -> U64
minimum_at = |debts, i| (List.get(debts, i) ?? { name: "", balance: 0, rate: 0, minimum: 0 }).minimum

plan_line : Model, Str, Plan -> Str
plan_line = |model, label, plan| {
    date = match model.start {
        Unset => ""
        From(month) => " (${month_label(month + plan.months - 1)})"
    }
    "${label}: debt-free in ${plural(plan.months, "month")}${date}, interest ${money(plan.interest)}; pays off ${Str.join_with(plan.order, ", ")}"
}

verdict : Plan, Plan -> Str
verdict = |avalanche, snowball| {
    if avalanche.interest == snowball.interest and avalanche.months == snowball.months {
        "Both orders cost the same."
    } else if avalanche.interest <= snowball.interest and avalanche.months <= snowball.months {
        sooner = if avalanche.months < snowball.months { " and finishes ${plural(snowball.months - avalanche.months, "month")} sooner" } else { "" }
        "Avalanche saves ${money(snowball.interest - avalanche.interest)} in interest${sooner}."
    } else if snowball.interest <= avalanche.interest and snowball.months <= avalanche.months {
        "Snowball saves ${money(avalanche.interest - snowball.interest)} in interest."
    } else {
        "Snowball finishes ${plural(avalanche.months - snowball.months, "month")} sooner, but avalanche saves ${money(snowball.interest - avalanche.interest)} in interest."
    }
}

payoff_lines : Model -> List(Str)
payoff_lines = |model| {
    listed = List.map(model.debts, |d| "${d.name}: ${money(d.balance)} at ${percent(d.rate)} APR, minimum ${money(d.minimum)}")
    minimums = List.fold(model.debts, 0, |acc, d| acc + d.minimum)
    if List.is_empty(model.debts) {
        []
    } else if model.budget == 0 {
        List.append(listed, "Set a monthly budget for all debts, like budget 600.")
    } else if model.budget < minimums {
        List.append(listed, "The budget of ${money(model.budget)} is ${money(minimums - model.budget)} short of the ${money(minimums)} in minimums.")
    } else {
        avalanche = plan_for(model.debts, model.budget, Avalanche)
        snowball = plan_for(model.debts, model.budget, Snowball)
        budget_line = "Budget ${money(model.budget)} a month; minimums take ${money(minimums)}"
        if !avalanche.finished or !snowball.finished {
            List.concat(listed, [budget_line, "This budget doesn't pay the debts off within 100 years."])
        } else {
            List.concat(listed, [budget_line, plan_line(model, "Avalanche (highest APR first)", avalanche), plan_line(model, "Snowball (smallest balance first)", snowball), verdict(avalanche, snowball)])
        }
    }
}

lines : Model -> List(Str)
lines = |model| match model.showing {
    Payoff => payoff_lines(model)
    Schedule => match model.loan {
        NoLoan => []
        Loan(loan) => loan_lines(model, loan)
    }
}

# --- Snapshots ---

snapshot : Model -> Str
snapshot = |model| {
    loan_line = match model.loan {
        NoLoan => "loan none"
        Loan(loan) => "loan ${loan.principal.to_str()} ${loan.rate.to_str()} ${loan.months.to_str()}"
    }
    start_line = match model.start {
        Unset => "start none"
        From(month) => "start ${month.to_str()}"
    }
    showing_line = match model.showing {
        Schedule => "view schedule"
        Payoff => "view debts"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    debt_lines = List.map(model.debts, |d| "debt ${d.name} ${d.balance.to_str()} ${d.rate.to_str()} ${d.minimum.to_str()}")
    Str.join_with(List.concat(["loan-debt-amortizer 1", loan_line, "budget ${model.budget.to_str()}", start_line, showing_line, ok_line, "message ${model.message}"], debt_lines), "\n")
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n")
    rebuilt = match List.take_first(parts, 7) {
        ["loan-debt-amortizer 1", loan_line, budget_line, start_line, showing_line, ok_line, message_line] => {
            loan = match Str.split_on(loan_line, " ") {
                ["loan", "none"] => Ok(NoLoan)
                ["loan", a, r, m] => match (number(a), number(r), number(m)) {
                    (Ok(principal), Ok(rate), Ok(months)) if principal >= 1 and principal <= max_money and rate < 100000 and months >= 1 and months <= 600 => Ok(Loan({ principal, rate, months }))
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
            budget = match Str.split_on(budget_line, " ") {
                ["budget", b] => match number(b) {
                    Ok(n) if n <= max_money => Ok(n)
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
            start = match Str.split_on(start_line, " ") {
                ["start", "none"] => Ok(Unset)
                ["start", m] => match number(m) {
                    Ok(n) if n >= 1900 * 12 and n < 3000 * 12 => Ok(From(n))
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
            showing = if showing_line == "view schedule" { Ok(Schedule) } else if showing_line == "view debts" { Ok(Payoff) } else { Err(Invalid) }
            debts = List.fold(List.drop_first(parts, 7), Ok([]), |acc, line| match (acc, debt_of(line)) {
                (Ok(found), Ok(entry)) => Ok(List.append(found, entry))
                _ => Err(Invalid)
            })
            match (loan, budget, start, showing, debts) {
                (Ok(l), Ok(b), Ok(s), Ok(v), Ok(list)) if Str.starts_with(message_line, "message ") and List.len(list) <= max_debts => Ok({ loan: l, budget: b, start: s, showing: v, debts: list, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)) })
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot(state) == text => state
        _ => init(0)
    }
}

number : Str -> Try(U64, [Invalid])
number = |text| digits_of(Str.to_utf8(text))

debt_of : Str -> Try(Debt, [Invalid])
debt_of = |line| match Str.split_on(line, " ") {
    ["debt", name, b, r, m] => match (number(b), number(r), number(m)) {
        (Ok(balance), Ok(rate), Ok(minimum)) if valid_name(name) and balance >= 1 and balance <= max_money and rate < 100000 and minimum >= 1 and minimum <= max_money => Ok({ name, balance, rate, minimum })
        _ => Err(Invalid)
    }
    _ => Err(Invalid)
}

# --- Tests ---

enter : Model, List(Str) -> Model
enter = |model, commands| List.fold(commands, model, |m, command| update(m, 1, command))

fixture = update(init(0), 1, "example")

# The issue's loan: $1,000 at 12% over 12 months.
expect lines(fixture) == [
    "Payment $88.85 a month for 12 months at 12% APR, with a last payment of $88.84",
    "Total interest $66.19; total paid $1,066.19",
    "Month 1: interest $10.00, principal $78.85, balance $921.15",
    "Month 2: interest $9.21, principal $79.64, balance $841.51",
    "Month 3: interest $8.42, principal $80.43, balance $761.08",
    "Month 4: interest $7.61, principal $81.24, balance $679.84",
    "Month 5: interest $6.80, principal $82.05, balance $597.79",
    "Month 6: interest $5.98, principal $82.87, balance $514.92",
    "Month 7: interest $5.15, principal $83.70, balance $431.22",
    "Month 8: interest $4.31, principal $84.54, balance $346.68",
    "Month 9: interest $3.47, principal $85.38, balance $261.30",
    "Month 10: interest $2.61, principal $86.24, balance $175.06",
    "Month 11: interest $1.75, principal $87.10, balance $87.96",
    "Month 12: interest $0.88, principal $87.96, balance $0.00",
]
expect fixture.message == "$1,000.00 at 12% APR over 12 months costs $88.85 a month."

# The issue's three debts: avalanche saves a stated amount over snowball.
expect lines(update(fixture, 1, "debts")) == [
    "card: $5,000.00 at 24.99% APR, minimum $150.00",
    "loan: $1,200.00 at 7% APR, minimum $60.00",
    "store: $800.00 at 19.99% APR, minimum $35.00",
    "Budget $600.00 a month; minimums take $245.00",
    "Avalanche (highest APR first): debt-free in 14 months, interest $861.77; pays off card, store, loan",
    "Snowball (smallest balance first): debt-free in 14 months, interest $1,013.98; pays off store, loan, card",
    "Avalanche saves $152.21 in interest.",
]
expect List.get(lines(enter(fixture, ["start 2027-01", "debts"])), 4) == Ok("Avalanche (highest APR first): debt-free in 14 months (Feb 2028), interest $861.77; pays off card, store, loan")
expect List.get(lines(update(fixture, 1, "start 2027-01")), 2) == Ok("Jan 2027: interest $10.00, principal $78.85, balance $921.15")

# Long loans show a line a year; a 0% loan splits evenly.
expect {
    house = lines(update(init(0), 1, "loan 300000 6.5% 360"))
    List.len(house) == 32 and List.first(house) == Ok("Payment $1,896.21 a month for 360 months at 6.5% APR, with a last payment of $1,889.51")
}
expect List.take_first(lines(update(init(0), 1, "loan 100 0% 3")), 2) == ["Payment $33.34 a month for 3 months at 0% APR, with a last payment of $33.32", "Total interest $0.00; total paid $100.00"]
expect List.get(lines(update(init(0), 1, "loan 1000 12% 1")), 0) == Ok("Payment $1,010.00 a month for 1 month at 12% APR")
expect List.get(lines(enter(init(0), ["start 2027-03", "loan 10000 5% 30"])), 2) == Ok("Year 1 (to Feb 2028): interest $412.55, principal $3,851.05, balance $6,148.95")

# Budgets that fall short or never finish say so.
expect List.last(lines(update(fixture, 1, "budget 200"))) == Ok("The budget of $200.00 is $45.00 short of the $245.00 in minimums.")
expect List.last(lines(enter(init(0), ["debt big 100000 30% 100", "budget 100"]))) == Ok("This budget doesn't pay the debts off within 100 years.")
expect List.last(lines(enter(init(0), ["debt a 100 0% 50", "debt b 100 0% 50", "budget 100"]))) == Ok("Both orders cost the same.")
expect lines(enter(init(0), ["debt a 100 0% 50"])) == ["a: $100.00 at 0% APR, minimum $50.00", "Set a monthly budget for all debts, like budget 600."]
expect update(fixture, 1, "debt card 4000 24.99% 120").debts == List.map(fixture.debts, |d| if d.name == "card" { { ..d, balance: 400000, minimum: 12000 } } else { d })
expect update(fixture, 1, "drop loan").debts == List.keep_if(fixture.debts, |d| d.name != "loan")

# Typed errors leave everything alone.
expect update(init(0), 1, "loan 1000 12% 0").message == "Give the term in whole months from 1 to 600, like 360 for 30 years."
expect update(init(0), 1, "loan 10,00x 12% 12").message == "'10,00x' is not an amount. Write dollars like 1000, $1,000 or 1000.50."
expect update(init(0), 1, "loan 6000000 5% 12").message == "Keep amounts at or below $5,000,000.00."
expect update(init(0), 1, "loan 1000 100% 12").message == "'100%' is not an APR. Write a yearly rate from 0% to 99.999%, like 12% or 6.875%."
expect update(fixture, 1, "drop boat").message == "There is no debt named boat. The debts are card, loan, store."
expect List.all(["loan 0 5% 12", "loan 1000 5.1234% 12", "debt x 0 5% 10", "debt x 100 5% 0", "debt b@d 100 5% 10", "budget -5", "start 2027-13", "nonsense", "loan 1000.123 5% 12"], |command| {
    after_state = update(fixture, 1, command)
    !after_state.ok and after_state.debts == fixture.debts and after_state.loan == fixture.loan and after_state.budget == fixture.budget
})
expect percent(6875) == "6.875%" and percent(6050) == "6.05%" and percent(6500) == "6.5%" and percent(5) == "0.005%"
expect money(123456789) == "$1,234,567.89" and money(5) == "$0.05"

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect {
    busy = enter(fixture, ["start 2027-01", "debts", "budget 50"])
    restore(snapshot(busy)) == busy
}
expect restore(snapshot(init(0))) == init(0)
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview debts\nok 1\nmessage hi\ndebt a 0 5 10") == init(0)
