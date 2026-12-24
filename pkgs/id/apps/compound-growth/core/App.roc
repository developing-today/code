import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocText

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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Rates are yearly percentages, like 7 or 4.5. Omit currency signs and commas. The yearly contribution is optional. ${help}", { reset: init, example, apply })

## `balances` holds the balance in cents at the end of each year.
Model : { principal : U64, rate : U64, years : U64, yearly : U64, balances : List(U64), message : Str, ok : Bool }

title = "Compound Growth"
app_id = "compound-growth"
help = "Enter a starting balance, a yearly rate, the years and an optional yearly contribution. Try grow 10000 7 10"

## The largest balance shown, in cents: $10 trillion.
limit : U64
limit = 1000000000000000

max_years : U64
max_years = 50

init : U64 -> Model
init = |_seed| { principal: 0, rate: 0, years: 0, yearly: 0, balances: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["grow", "10000", "7", "10"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    principal = Portions.amount(arg(words, 1), 2)
    rate = Portions.amount(arg(words, 2), 2)
    years = Portions.amount(arg(words, 3), 0)
    yearly = if List.len(words) == 5 { Portions.amount(arg(words, 4), 2) } else { 0 }
    if arg(words, 0) != "grow" or List.len(words) < 4 or List.len(words) > 5 {
        { ..model, ok: Bool.False, message: help }
    } else if principal == Portions.invalid or yearly == Portions.invalid {
        { ..model, ok: Bool.False, message: "Use amounts from $0 to $999999.99, without currency signs or commas." }
    } else if principal == 0 and yearly == 0 {
        { ..model, ok: Bool.False, message: "Enter a starting balance or a yearly contribution above $0." }
    } else if rate == Portions.invalid or rate > 10000 {
        { ..model, ok: Bool.False, message: "Choose a yearly rate from 0 to 100 percent, with at most two decimals." }
    } else if years == Portions.invalid or years < 1 or years > max_years {
        { ..model, ok: Bool.False, message: "Choose 1 to 50 whole years." }
    } else {
        balances = grow(principal, rate, years, yearly)
        if List.any(balances, |cents| cents >= limit) {
            { ..model, ok: Bool.False, message: "The balance would pass $10,000,000,000,000.00. Choose fewer years or a lower rate." }
        } else {
            {
                principal,
                rate,
                years,
                yearly,
                balances,
                ok: Bool.True,
                message: "Interest compounds once a year. Contributions land at the end of each year.",
            }
        }
    }
}

## Exact year-end balances. After `y` years the balance is N / 10000^y,
## where N starts at the principal in cents and each year becomes
## N * (10000 + rate) + yearly * 10000^y, with the rate in hundredths of a
## percent. N grows past 64 bits, so it is kept as base-10^9 limbs, least
## significant first. Each balance is rounded half up to the cent once.
grow : U64, U64, U64, U64 -> List(U64)
grow = |principal, rate, years, yearly| {
    done = List.fold(
        indices(years),
        { numerator: big(principal), deposit: big(yearly), balances: [] },
        |acc, y| {
            deposit = mul_small(acc.deposit, 10000)
            numerator = add_big(mul_small(acc.numerator, 10000 + rate), deposit)
            { numerator, deposit, balances: List.append(acc.balances, rounded(numerator, y + 1)) }
        },
    )
    done.balances
}

## N / 10000^years in cents, rounded half up; `limit` when it is larger.
rounded : List(U64), U64 -> U64
rounded = |numerator, years| {
    tenths = List.fold(indices(years), mul_small(numerator, 10), |acc, _y| div_small(acc, 10000))
    if List.len(tenths) > 2 {
        limit
    } else {
        value = (limb(tenths, 0) + limb(tenths, 1) * base + 5) / 10
        if value >= limit { limit } else { value }
    }
}

base : U64
base = 1000000000

## Below 10^18.
big : U64 -> List(U64)
big = |n| if n >= base { [n % base, n / base] } else { [n] }

limb : List(U64), U64 -> U64
limb = |limbs, index| List.get(limbs, index) ?? 0

indices : U64 -> List(U64)
indices = |count| List.map_with_index(List.repeat(0, count), |_z, i| i)

## Multiply by a factor of at most 20000.
mul_small : List(U64), U64 -> List(U64)
mul_small = |limbs, factor| {
    done = List.fold(limbs, { out: [], carry: 0 }, |acc, digit| {
        v = digit * factor + acc.carry
        { out: List.append(acc.out, v % base), carry: v / base }
    })
    if done.carry > 0 { List.append(done.out, done.carry) } else { done.out }
}

add_big : List(U64), List(U64) -> List(U64)
add_big = |a, b| {
    size = if List.len(a) > List.len(b) { List.len(a) } else { List.len(b) }
    done = List.fold(indices(size), { out: [], carry: 0 }, |acc, i| {
        v = limb(a, i) + limb(b, i) + acc.carry
        { out: List.append(acc.out, v % base), carry: v / base }
    })
    if done.carry > 0 { List.append(done.out, done.carry) } else { done.out }
}

## Floor division by a divisor of at most 10000.
div_small : List(U64), U64 -> List(U64)
div_small = |limbs, divisor| {
    done = List.fold(List.fold(limbs, [], |acc, d| List.prepend(acc, d)), { out: [], rem: 0 }, |acc, digit| {
        v = acc.rem * base + digit
        { out: List.prepend(acc.out, v / divisor), rem: v % divisor }
    })
    trim(done.out)
}

trim : List(U64) -> List(U64)
trim = |limbs| {
    top = List.last(limbs) ?? 1
    if top == 0 and List.len(limbs) > 1 { trim(List.drop_last(limbs, 1)) } else { limbs }
}

## ln(1 + rate / 10000) in billionths, from 2 * atanh(z) with
## z = rate / (20000 + rate), which is at most 1/3 here.
log_fixed : U64 -> U64
log_fixed = |rate| {
    scale = 1000000000
    z = rate * scale / (20000 + rate)
    z2 = z * z / scale
    series(z, z2, z, 3) * 2
}

series : U64, U64, U64, U64 -> U64
series = |total, z2, power, k| {
    next = power * z2 / 1000000000
    if next == 0 { total } else { series(total + next / k, z2, next, k + 2) }
}

## Exact doubling time in hundredths of a year, rounded half up.
doubling : U64 -> U64
doubling = |rate| {
    ln_rate = log_fixed(rate)
    (log_fixed(10000) * 200 + ln_rate) / (2 * ln_rate)
}

## 72 divided by the rate in percent, in hundredths of a year.
rule_of_72 : U64 -> U64
rule_of_72 = |rate| (1440000 + rate) / (2 * rate)

two : U64 -> Str
two = |n| RocText.zero_pad(n, 2)

three : U64 -> Str
three = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

grouped : U64 -> Str
grouped = |n| if n < 1000 { n.to_str() } else { "${grouped(n / 1000)},${three(n % 1000)}" }

money : U64 -> Str
money = |cents| "$${grouped(cents / 100)}.${two(cents % 100)}"

hundredths : U64 -> Str
hundredths = |n| "${(n / 100).to_str()}.${two(n % 100)}"

decimal : U64 -> Str
decimal = |n| "${(n / 100).to_str()}.${two(n % 100)}"

lines : Model -> List(Str)
lines = |model| {
    final = List.last(model.balances) ?? 0
    if List.is_empty(model.balances) {
        []
    } else {
        put_in = model.principal + model.yearly * model.years
        period = if model.years == 1 { "1 year" } else { "${model.years.to_str()} years" }
        double = if model.rate == 0 {
            "At 0% the balance never doubles"
        } else {
            "Doubles in about ${hundredths(doubling(model.rate))} years (Rule of 72: ${hundredths(rule_of_72(model.rate))})"
        }
        summary = [
            "${money(final)} after ${period}",
            "${money(put_in)} put in and ${money(final - put_in)} of growth",
            double,
        ]
        List.concat(summary, List.map_with_index(model.balances, |cents, i| "Year ${(i + 1).to_str()}: ${money(cents)}"))
    }
}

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
snapshot_body = |m| if m.years == 0 { "" } else { "grow ${decimal(m.principal)} ${decimal(m.rate)} ${m.years.to_str()} ${decimal(m.yearly)}" }

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "grow ") { update(init(0), 1, text) } else { init(0) }

## Oracles worked by hand: 10000 * 1.07^10 = 19671.5135..., so $19,671.51;
## 72 / 8 = 9.00 and ln 2 / ln 1.08 = 9.006...; contributions at year end:
## 1000 -> 1200 -> 1420 -> 1662 at 10% with $100 a year.
expect List.take_first(lines(example(init(0))), 3) == ["$19,671.51 after 10 years", "$10,000.00 put in and $9,671.51 of growth", "Doubles in about 10.24 years (Rule of 72: 10.29)"]
expect List.drop_first(lines(example(init(0))), 3) == ["Year 1: $10,700.00", "Year 2: $11,449.00", "Year 3: $12,250.43", "Year 4: $13,107.96", "Year 5: $14,025.52", "Year 6: $15,007.30", "Year 7: $16,057.81", "Year 8: $17,181.86", "Year 9: $18,384.59", "Year 10: $19,671.51"]
expect List.get(lines(update(init(0), 1, "grow 10000 8 9")), 2) == Ok("Doubles in about 9.01 years (Rule of 72: 9.00)")
expect lines(update(init(0), 1, "grow 1000 10 3 100")) == ["$1,662.00 after 3 years", "$1,300.00 put in and $362.00 of growth", "Doubles in about 7.27 years (Rule of 72: 7.20)", "Year 1: $1,200.00", "Year 2: $1,420.00", "Year 3: $1,662.00"]
expect lines(update(init(0), 1, "grow 100 0 1")) == ["$100.00 after 1 year", "$100.00 put in and $0.00 of growth", "At 0% the balance never doubles", "Year 1: $100.00"]
expect List.take_first(lines(update(init(0), 1, "grow 0 5 2 1000")), 1) == ["$2,050.00 after 2 years"]
expect List.get(lines(update(init(0), 1, "grow 1000 0.5 1")), 0) == Ok("$1,005.00 after 1 year")
expect List.get(lines(update(init(0), 1, "grow 0.01 100 1")), 0) == Ok("$0.02 after 1 year")
expect List.get(lines(update(init(0), 1, "grow 1 100 1")), 2) == Ok("Doubles in about 1.00 years (Rule of 72: 0.72)")
expect List.get(lines(update(init(0), 1, "grow 999999.99 0.01 50 999999.99")), 0) == Ok("$51,127,707.99 after 50 years")
expect money(123456789) == "$1,234,567.89" and money(5) == "$0.05" and money(100000) == "$1,000.00"
expect mul_small(big(999999999), 20000) == [999980000, 19999] and div_small([0, 1], 10000) == [100000]
expect add_big([999999999], [1]) == [0, 1] and trim([5, 0, 0]) == [5]
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "grow 0 7 10").ok
expect !update(init(0), 1, "grow 100 100.01 10").ok
expect !update(init(0), 1, "grow 100 7 0").ok
expect !update(init(0), 1, "grow 100 7 51").ok
expect !update(init(0), 1, "grow 100 7 5.5").ok
expect !update(init(0), 1, "grow -100 7 5").ok
expect !update(init(0), 1, "grow 1,000 7 5").ok
expect !update(init(0), 1, "grow 100 7").ok
expect !update(init(0), 1, "grow 100 7 5 10 10").ok
expect !update(init(0), 1, "plant 100 7 5").ok
expect update(init(0), 1, "grow 999999.99 100 50 999999.99").message == "The balance would pass $10,000,000,000,000.00. Choose fewer years or a lower rate."
expect lines(update(example(init(0)), 1, "grow 100 7 0")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "grow 10000.00 7.00 10 0.00"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "grow 1000 10 3 100"))) == update(init(0), 1, "grow 1000 10 3 100")
expect restore_body("") == init(0) and restore_body("plant 1 2 3") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "Compound Growth") and Str.contains(records(example(init(0))), "$19,671.51 after 10 years")
expect Str.contains(stdio_view(example(init(0))), "Year 10: $19,671.51")
