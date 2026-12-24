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

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Both loans are fixed-rate with monthly payments of principal and interest; taxes and insurance are left out. ${help}", { reset: init, example, apply })

## `lines` holds the last result and `command` the input that made it.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool }

title = "Mortgage Refinance"
app_id = "mortgage-refinance"
help = "Enter refi 300000 7 6 6000 for a $300,000 balance at 7% refinanced to 6% with $6,000 of closing costs. Add the years left on the current loan and the new loan's term, like refi 300000 7 6 6000 25 30; both default to 30 years, and the new term defaults to the years left."

init : U64 -> Model
init = |_seed| { lines: [], command: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["refi", "300000", "7", "6", "6000"])

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "refi" => refi(model, words)
    _ => fail(model, help)
}

## Rates are thousandths of a percent and money is cents throughout.
refi : Model, List(Str) -> Model
refi = |model, words| {
    count = List.len(words)
    balance = money(arg(words, 1))
    old_rate = number(arg(words, 2), 3)
    new_rate = number(arg(words, 3), 3)
    costs = money(arg(words, 4))
    years_left = if count >= 6 { number(arg(words, 5), 0) } else { 30 }
    new_years = if count == 7 { number(arg(words, 6), 0) } else { years_left }
    if count < 5 or count > 7 {
        fail(model, help)
    } else if balance < 100 or balance > 1000000000 {
        fail(model, "Use a loan balance from $1 to $10,000,000, like 300000 or 300,000.50.")
    } else if old_rate > 25000 or new_rate > 25000 {
        fail(model, "Use yearly rates from 0 to 25 percent with up to 3 decimals, like 6.125.")
    } else if costs > 100000000 {
        fail(model, "Use closing costs from $0 to $1,000,000.")
    } else if years_left < 1 or years_left > 50 or new_years < 1 or new_years > 50 {
        fail(model, "Use whole loan terms from 1 to 50 years.")
    } else {
        {
            lines: compare(balance, old_rate, new_rate, costs, years_left * 12, new_years * 12),
            command: Str.join_with(words, " "),
            ok: Bool.True,
            message: "Payments are principal and interest only, rounded half up to the cent. Totals count every month at that payment.",
        }
    }
}

compare : U64, U64, U64, U64, U64, U64 -> List(Str)
compare = |balance, old_rate, new_rate, costs, old_months, new_months| {
    old_pay = payment(balance, old_rate, old_months)
    new_pay = payment(balance, new_rate, new_months)
    change = if new_pay < old_pay {
        "Saves ${dollars(old_pay - new_pay)} a month"
    } else if new_pay > old_pay {
        "Costs ${dollars(new_pay - old_pay)} more a month"
    } else {
        "The monthly payment stays the same"
    }
    even = if costs == 0 {
        "With no closing costs there is nothing to win back"
    } else if new_pay >= old_pay {
        "The monthly payment never wins back the ${dollars(costs)} of costs"
    } else {
        month = (costs + (old_pay - new_pay) - 1) / (old_pay - new_pay)
        if month > new_months {
            "The savings would need ${month.to_str()} months to cover the ${dollars(costs)} of costs, longer than the new loan"
        } else {
            "Breaks even in month ${month.to_str()}, when the savings first cover the ${dollars(costs)} of costs"
        }
    }
    [
        "Now: ${dollars(old_pay)} a month at ${percent(old_rate)} for ${years(old_months)}",
        "After: ${dollars(new_pay)} a month at ${percent(new_rate)} over ${years(new_months)}",
        change,
        even,
        "All payments: ${dollars(old_pay * old_months)} now, ${dollars(new_pay * new_months + costs)} after, costs included",
    ]
}

## The level monthly payment in cents, rounded half up:
## balance x r / (1 - (1 + r)^-months) with r = rate / 1200000. The factor
## (1 + r)^-months is built month by month in Dec, 18 decimal places.
payment : U64, U64, U64 -> U64
payment = |cents, rate, months| {
    if rate == 0 {
        (2 * cents + months) / (2 * months)
    } else {
        grown = dec(1200000 + rate)
        base = 1200000.0
        left = List.fold(List.repeat(0, months), 1.0, |acc, _z| acc * base / grown)
        exact = dec(cents) * dec(rate) / (base * (1.0 - left))
        whole(exact + 0.5)
    }
}

dec : U64 -> Dec
dec = |n| Dec.from_str(n.to_str()) ?? 0.0

## The whole part of a non-negative Dec.
whole : Dec -> U64
whole = |value| {
    digits = List.fold(Str.to_utf8(Dec.to_str(value)), { n: 0, done: Bool.False }, |acc, b| {
        if acc.done or b < 48 or b > 57 {
            { ..acc, done: Bool.True }
        } else {
            { ..acc, n: acc.n * 10 + (b - 48).to_u64() }
        }
    })
    digits.n
}

## A decimal with at most `places` decimals and 12 whole digits, scaled by
## 10^places, or a value above every limit when it does not parse.
number : Str, U64 -> U64
number = |text, places| {
    parsed = List.fold(Str.to_utf8(text), { value: 0, dot: Bool.False, whole: 0, fraction: 0, ok: Bool.True }, |acc, b| {
        if !acc.ok {
            acc
        } else if b == 46 and !acc.dot and acc.whole > 0 and places > 0 {
            { ..acc, dot: Bool.True }
        } else if b < 48 or b > 57 or (acc.dot and acc.fraction >= places) or (!acc.dot and acc.whole >= 12) {
            { ..acc, ok: Bool.False }
        } else {
            value = acc.value * 10 + (b - 48).to_u64()
            if acc.dot {
                { ..acc, value, fraction: acc.fraction + 1 }
            } else {
                { ..acc, value, whole: acc.whole + 1 }
            }
        }
    })
    if !parsed.ok or parsed.whole == 0 or (parsed.dot and parsed.fraction == 0) {
        invalid
    } else {
        parsed.value * pow10(places - parsed.fraction)
    }
}

invalid : U64
invalid = 1000000000000000000

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Dollars in cents, allowing a leading $ and thousands commas.
money : Str -> U64
money = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b| if b == 36 or b == 44 { acc } else { List.append(acc, b) })
    number(Str.from_utf8_lossy(bytes), 2)
}

## Cents as dollars with thousands commas, like $1,995.91.
dollars : U64 -> Str
dollars = |cents| {
    rest = cents % 100
    padding = if rest < 10 { "0" } else { "" }
    "$${grouped(cents / 100)}.${padding}${rest.to_str()}"
}

grouped : U64 -> Str
grouped = |n| {
    if n < 1000 {
        n.to_str()
    } else {
        rest = n % 1000
        padding = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${grouped(n / 1000)},${padding}${rest.to_str()}"
    }
}

## Thousandths of a percent, dropping trailing zeros, like 7% or 6.125%.
percent : U64 -> Str
percent = |rate| {
    rest = rate % 1000
    if rest == 0 {
        "${(rate / 1000).to_str()}%"
    } else if rest % 100 == 0 {
        "${(rate / 1000).to_str()}.${(rest / 100).to_str()}%"
    } else if rest % 10 == 0 {
        tenths = rest / 10
        padding = if tenths < 10 { "0" } else { "" }
        "${(rate / 1000).to_str()}.${padding}${tenths.to_str()}%"
    } else {
        padding = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${(rate / 1000).to_str()}.${padding}${rest.to_str()}%"
    }
}

years : U64 -> Str
years = |months| if months == 12 { "1 year" } else { "${(months / 12).to_str()} years" }

lines : Model -> List(Str)
lines = |model| model.lines

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |model| model.command

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "refi ") { update(init(0), 1, text) } else { init(0) }

## Hand-checked oracle, from exact fractions: $300,000 over 360 months is
## $1,995.91 at 7% and $1,798.65 at 6%, $197.26 less a month, and
## 6000 / 197.26 = 30.4, so the savings cover the costs in month 31.
expect lines(example(init(0))) == [
    "Now: $1,995.91 a month at 7% for 30 years",
    "After: $1,798.65 a month at 6% over 30 years",
    "Saves $197.26 a month",
    "Breaks even in month 31, when the savings first cover the $6,000.00 of costs",
    "All payments: $718,527.60 now, $653,514.00 after, costs included",
]
expect lines(update(init(0), 1, "refi $300,000 7 6 $6,000")) == lines(example(init(0)))
# 25 years left at 7% is $2,120.34; restarting at 30 years saves $321.69 and
# breaks even in month 19, but pays more in total.
expect lines(update(init(0), 1, "refi 300000 7 6 6000 25 30")) == [
    "Now: $2,120.34 a month at 7% for 25 years",
    "After: $1,798.65 a month at 6% over 30 years",
    "Saves $321.69 a month",
    "Breaks even in month 19, when the savings first cover the $6,000.00 of costs",
    "All payments: $636,102.00 now, $653,514.00 after, costs included",
]
expect List.get(lines(update(init(0), 1, "refi 1000 7 7 6000")), 2) == Ok("The monthly payment stays the same")
expect List.get(lines(update(init(0), 1, "refi 1000 7 7 6000")), 3) == Ok("The monthly payment never wins back the $6,000.00 of costs")
expect List.get(lines(update(init(0), 1, "refi 300000 6 7 0")), 2) == Ok("Costs $197.26 more a month")
expect List.get(lines(update(init(0), 1, "refi 300000 6 7 0")), 3) == Ok("With no closing costs there is nothing to win back")
# At 0% the payment is the balance over the months: 120000 / 120 = 1000.
expect List.get(lines(update(init(0), 1, "refi 120000 0.5 0 100 10")), 1) == Ok("After: $1,000.00 a month at 0% over 10 years")
expect List.get(lines(update(init(0), 1, "refi 100000 6.125 6.1 1000000 1")), 3) == Ok("The savings would need 869566 months to cover the $1,000,000.00 of costs, longer than the new loan")
expect percent(6125) == "6.125%" and percent(6100) == "6.1%" and percent(6050) == "6.05%" and percent(1) == "0.001%" and percent(25000) == "25%"
expect dollars(5) == "$0.05" and dollars(100000000000) == "$1,000,000,000.00" and grouped(1001) == "1,001"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "refi 0.99 7 6 6000").ok
expect !update(init(0), 1, "refi 10000000.01 7 6 6000").ok
expect !update(init(0), 1, "refi 300000 25.001 6 6000").ok
expect !update(init(0), 1, "refi 300000 7 6.0001 6000").ok
expect !update(init(0), 1, "refi 300000 7 6 1000000.01").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 0").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 30 51").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 30.5").ok
expect !update(init(0), 1, "refi 300000 7 6").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 30 30 1").ok
expect !update(init(0), 1, "refi -300000 7 6 6000").ok
expect !update(init(0), 1, "loan 300000 7").ok
expect !update(init(0), 1, "").ok
expect lines(update(example(init(0)), 1, "refi 0 7 6 6000")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "refi 300000 7 6 6000"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "refi 300000 7 6 6000 25 30"))) == update(init(0), 1, "refi 300000 7 6 6000 25 30")
expect restore_body("") == init(0) and restore_body("loan 1") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body("refi 450000 6.875 5.99 8500 28 30")) == view(update(init(0), 1, "refi 450000 6.875 5.99 8500 28 30"))
expect Str.contains(view(example(init(0))), "Mortgage Refinance") and Str.contains(records(example(init(0))), "Saves $197.26 a month")
