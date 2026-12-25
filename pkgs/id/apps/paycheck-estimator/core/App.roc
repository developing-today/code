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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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

## A named flat withholding rate in hundredths of a percent.
Rate : { name : Str, pct : U64 }

## `basis` is 0 before any pay is entered, 1 for a yearly salary, 2 for a
## gross amount per cheque and 3 for an hourly wage. `amount` is in cents
## (the salary, the cheque or the hourly rate), `hours` is hours a week in
## hundredths and `period` indexes `periods`.
Model : { basis : U64, amount : U64, hours : U64, period : U64, rates : List(Rate), message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : U64, prompt : Str, hinted : Bool, tier : U64 }

title = "Paycheck & Withholding Estimator"
app_id = "paycheck-estimator"
help = "Try salary 80000 biweekly, then withhold 22. Rates are yours to enter; this is an estimate, not tax advice. Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600, 3 lives; winning then typing next raises the goal), answer <dollars> (or guess) answers, hint costs points and needs that many banked, next forfeits the round and a life, quit forfeits the game, restart retries the seed after the end. The estimator is locked while a challenge runs so it cannot leak the answer."
more = "Commands: salary <yearly> [period], wage <per cheque> [period], hourly <rate> <hours a week> [period], paid <period>, withhold [name] <percent>, drop <name>, clear, challenge [seed], answer <dollars>, hint, next, quit, restart, example, reset, help. Periods: weekly, biweekly, semimonthly, monthly, quarterly, annually."
estimate = "An estimate from the rates you entered, not tax advice."

## The largest yearly gross: $99,999,999.99.
yearly_limit : U64
yearly_limit = 9999999999

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id: app_id, title: title, lines: view_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { basis: 0, amount: 0, hours: 0, period: 1, rates: [], message: help, ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: 0, prompt: "", hinted: Bool.False, tier: 0 }

## Help/example/reset are intercepted so the declared button labels work
## exactly as typed in any case, and so none of them can be used mid-round
## to escape a challenge or read the estimator as an answer oracle.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(lower(raw), " "), |word| word != "")
    first = Commands.arg(words, 0)
    if first == "help" and List.len(words) == 1 {
        { ..model, ok: Bool.True, message: "${more} ${help}" }
    } else if first == "example" and List.len(words) == 1 {
        example_cmd(model)
    } else if first == "reset" and List.len(words) == 1 {
        reset_cmd(model)
    } else if first == "reset" and List.len(words) == 2 and Commands.arg(words, 1) == "all" {
        init(0)
    } else {
        Commands.dispatch(model, raw, 200, "${more} ${help}", { reset: init, example, apply })
    }
}

example : Model -> Model
example = |_model| apply(apply(init(0), ["salary", "80000", "biweekly"]), ["withhold", "22"])

## The example replaces the pay setup but keeps any finished challenge
## (and its escalation tier); it is locked while a challenge runs.
example_cmd : Model -> Model
example_cmd = |model| {
    if model.gmode == 1 {
        refuse(model, "Estimator locked during the challenge: answer, hint, next (forfeits a life) or quit first.")
    } else {
        base = example(init(0))
        { ..base, gmode: model.gmode, score: model.score, lives: model.lives, streak: model.streak, round_no: model.round_no, seed: model.seed, target: model.target, prompt: model.prompt, hinted: model.hinted, tier: model.tier }
    }
}

## Reset clears the challenge but keeps the pay setup; reset all clears
## everything. Locked mid-round so it cannot dodge a loss.
reset_cmd : Model -> Model
reset_cmd = |model| {
    if model.gmode == 1 {
        refuse(model, "Reset is locked during the challenge: answer, hint, next (forfeits a life) or quit first.")
    } else {
        base = init(0)
        { ..base, basis: model.basis, amount: model.amount, hours: model.hours, period: model.period, rates: model.rates, message: "Reset: challenge cleared, your pay setup is kept. Type reset all to clear everything, or challenge to play." }
    }
}

refuse : Model, Str -> Model
refuse = |model, text| { ..model, ok: Bool.False, message: text }

# --- numbers ---------------------------------------------------------------------------

lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## n / d rounded half up.
div_round : U64, U64 -> U64
div_round = |n, d| (n * 2 + d) / (d * 2)

two : U64 -> Str
two = |n| RocText.zero_pad(n, 2)

three : U64 -> Str
three = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

grouped : U64 -> Str
grouped = |n| if n < 1000 { n.to_str() } else { "${grouped(n / 1000)},${three(n % 1000)}" }

money : U64 -> Str
money = |cents| "$${grouped(cents / 100)}.${two(cents % 100)}"

## Hundredths without trailing zeros: 2200 is "22", 765 is "7.65", 4050 is "40.5".
hundredths : U64 -> Str
hundredths = |n| {
    whole = (n / 100).to_str()
    part = n % 100
    if part == 0 { whole } else if part % 10 == 0 { "${whole}.${(part / 10).to_str()}" } else { "${whole}.${two(part)}" }
}

## A percent with up to two decimals and an optional % sign.
percent : Str -> U64
percent = |word| {
    bytes = Str.to_utf8(word)
    trimmed = if List.last(bytes) == Ok(37) { List.drop_last(bytes, 1) } else { bytes }
    Portions.amount(Str.from_utf8_lossy(trimmed), 2)
}

# --- pay periods -----------------------------------------------------------------------

Period : { name : Str, cheques : U64, adverb : Str }

periods : List(Period)
periods = [
    { name: "weekly", cheques: 52, adverb: "weekly" },
    { name: "biweekly", cheques: 26, adverb: "every two weeks" },
    { name: "semimonthly", cheques: 24, adverb: "twice a month" },
    { name: "monthly", cheques: 12, adverb: "monthly" },
    { name: "quarterly", cheques: 4, adverb: "quarterly" },
    { name: "annually", cheques: 1, adverb: "once a year" },
]

period_at : U64 -> Period
period_at = |i| List.get(periods, i) ?? { name: "biweekly", cheques: 26, adverb: "every two weeks" }

period_index : Str -> U64
period_index = |word| {
    key = match lower(word) {
        "fortnightly" => "biweekly"
        "twice-monthly" => "semimonthly"
        "yearly" => "annually"
        "annual" => "annually"
        other => other
    }
    count = List.len(periods)
    List.fold(List.map_with_index(periods, |p, i| if p.name == key { i } else { count }), count, |best, i| if i < best { i } else { best })
}

# --- the estimate ----------------------------------------------------------------------

yearly_gross : Model -> U64
yearly_gross = |model| match model.basis {
    1 => model.amount
    2 => model.amount * period_at(model.period).cheques
    3 => div_round(model.amount * model.hours * 52, 100)
    _ => 0
}

cheque_gross : Model -> U64
cheque_gross = |model| if model.basis == 2 { model.amount } else { div_round(yearly_gross(model), period_at(model.period).cheques) }

total_pct : List(Rate) -> U64
total_pct = |rates| List.fold(rates, 0, |sum, r| sum + r.pct)

plural : U64, Str -> Str
plural = |n, word| if n == 1 { "1 ${word}" } else { "${n.to_str()} ${word}s" }

## Subtracts without going below zero: each rate rounds to the cent on its own, so
## rates that add up to 100 percent can round to a cent more than the gross.
less : U64, U64 -> U64
less = |a, b| if b > a { 0 } else { a - b }

lines : Model -> List(Str)
lines = |model| {
    if model.basis == 0 {
        []
    } else {
        period = period_at(model.period)
        year = yearly_gross(model)
        cheque = cheque_gross(model)
        held_cheque = List.map(model.rates, |r| div_round(cheque * r.pct, 10000))
        held_year = List.map(model.rates, |r| div_round(year * r.pct, 10000))
        both = |a, b| "${money(a)} a cheque, ${money(b)} a year"
        basis_line =
            if model.basis == 3 {
                ["At ${money(model.amount)} an hour for ${hundredths(model.hours)} hours a week, 52 weeks a year"]
            } else {
                []
            }
        cheques = plural(period.cheques, "cheque")
        head = ["Paid ${period.adverb}: ${cheques} a year", "Gross: ${both(cheque, year)}"]
        withheld = List.map_with_index(model.rates, |r, i| "${r.name} ${hundredths(r.pct)}%: ${both(List.get(held_cheque, i) ?? 0, List.get(held_year, i) ?? 0)}")
        net_cheque = less(cheque, List.fold(held_cheque, 0, |a, b| a + b))
        net_year = less(year, List.fold(held_year, 0, |a, b| a + b))
        net = ["Net: ${both(net_cheque, net_year)}"]
        paid_out = cheque * period.cheques
        drift =
            if paid_out != year {
                ["Cheques round to the cent, so ${cheques} pay ${money(paid_out)} gross."]
            } else {
                []
            }
        summary =
            if List.is_empty(model.rates) {
                ["No withholding entered, so net pay equals gross pay."]
            } else {
                ["Withheld: ${hundredths(total_pct(model.rates))}% of gross"]
            }
        List.join([basis_line, head, withheld, net, summary, drift])
    }
}

# --- commands --------------------------------------------------------------------------

## Validates a pay basis and its period word, if one is given.
set_pay : Model, U64, U64, U64, Str -> Model
set_pay = |model, basis, amount, hours, period_word| {
    period = if period_word == "" { model.period } else { period_index(period_word) }
    next = { ..model, basis: basis, amount: amount, hours: hours, period: period, ok: Bool.True, message: estimate }
    if period >= List.len(periods) {
        refuse(model, "Choose a pay period: weekly, biweekly, semimonthly, monthly, quarterly or annually.")
    } else if yearly_gross(next) == 0 {
        refuse(model, "Enter pay above $0.")
    } else if yearly_gross(next) > yearly_limit {
        refuse(model, "Keep yearly pay at or below $99,999,999.99.")
    } else {
        next
    }
}

name_ok : Str -> Bool
name_ok = |name| {
    bytes = Str.to_utf8(name)
    List.len(bytes) >= 1 and List.len(bytes) <= 16 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45) and (List.first(bytes) ?? 0) >= 97
}

withhold : Model, Str, Str -> Model
withhold = |model, name, pct_word| {
    pct = percent(pct_word)
    others = List.keep_if(model.rates, |r| r.name != name)
    replaced = List.len(others) < List.len(model.rates)
    fresh = { name: name, pct: pct }
    updated = if replaced { List.map(model.rates, |r| if r.name == name { fresh } else { r }) } else { List.append(model.rates, fresh) }
    if model.basis == 0 {
        refuse(model, "Enter pay first, such as salary 80000.")
    } else if !name_ok(name) {
        refuse(model, "Name a rate with 1 to 16 letters, digits or dashes, starting with a letter, such as federal or state.")
    } else if pct == Portions.invalid or pct > 10000 {
        refuse(model, "Give a rate from 0 to 100 percent, with at most two decimals.")
    } else if !replaced and List.len(model.rates) >= 8 {
        refuse(model, "Up to 8 rates fit. Drop one first, or combine them.")
    } else if total_pct(updated) > 10000 {
        refuse(model, "The rates would add up to more than 100 percent.")
    } else {
        { ..model, rates: updated, ok: Bool.True, message: estimate }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = lower(Commands.arg(words, 0))
    count = List.len(words)
    amount = Portions.amount(Commands.arg(words, 1), 2)
    if command == "challenge" {
        challenge_cmd(model, words)
    } else if command == "answer" or command == "guess" {
        answer_cmd(model, words)
    } else if command == "hint" {
        if count == 1 { hint_cmd(model) } else { refuse(model, "Type hint on its own; it costs points once a round.") }
    } else if command == "next" {
        if count == 1 { next_cmd(model) } else { refuse(model, "Type next on its own; during a challenge it forfeits the round and a life.") }
    } else if command == "quit" {
        if count == 1 { quit_cmd(model) } else { refuse(model, "Type quit on its own to forfeit the challenge.") }
    } else if command == "restart" {
        if count == 1 { restart_cmd(model) } else { refuse(model, "Type restart on its own to retry the seed after the game ends.") }
    } else if command == "challenge-state" {
        refuse(model, "Challenge snapshots restore through the host, not as a typed command.")
    } else if model.gmode == 1 and (command == "salary" or command == "wage" or command == "hourly" or command == "paid" or command == "withhold" or command == "drop" or command == "clear") {
        refuse(model, "Estimator locked during the challenge so it cannot leak the answer: answer, hint, next (forfeits a life) or quit first. Your pay setup is kept for afterwards.")
    } else if (command == "salary" or command == "wage") and (count == 2 or count == 3) {
        basis = if command == "salary" { 1 } else { 2 }
        if amount == Portions.invalid {
            refuse(model, "Use an amount from 0 to 999999.99, without currency signs or commas.")
        } else {
            set_pay(model, basis, amount, 0, Commands.arg(words, 2))
        }
    } else if command == "hourly" and (count == 3 or count == 4) {
        hours = Portions.amount(Commands.arg(words, 2), 2)
        if amount == Portions.invalid {
            refuse(model, "Use an hourly rate from 0 to 999999.99, without currency signs or commas.")
        } else if hours == Portions.invalid or hours > 16800 {
            refuse(model, "Give hours a week from 0 to 168, with at most two decimals.")
        } else {
            set_pay(model, 3, amount, hours, Commands.arg(words, 3))
        }
    } else if command == "paid" and count == 2 {
        if model.basis == 0 {
            refuse(model, "Enter pay first, such as salary 80000.")
        } else {
            set_pay(model, model.basis, model.amount, model.hours, Commands.arg(words, 1))
        }
    } else if command == "withhold" and count == 2 {
        withhold(model, "combined", Commands.arg(words, 1))
    } else if command == "withhold" and count == 3 {
        withhold(model, lower(Commands.arg(words, 1)), Commands.arg(words, 2))
    } else if command == "drop" and count == 2 {
        name = lower(Commands.arg(words, 1))
        kept = List.keep_if(model.rates, |r| r.name != name)
        if List.len(kept) == List.len(model.rates) {
            refuse(model, "No rate is named ${name}.")
        } else {
            { ..model, rates: kept, ok: Bool.True, message: estimate }
        }
    } else if command == "clear" and count == 1 {
        if List.is_empty(model.rates) {
            refuse(model, "No rates to clear.")
        } else {
            { ..model, rates: [], ok: Bool.True, message: estimate }
        }
    } else {
        refuse(model, more)
    }
}

## The pay command, then one withhold command a rate.
legacy_snapshot : Model -> Str
legacy_snapshot = |model| {
    period = period_at(model.period).name
    pay = match model.basis {
        1 => ["salary ${hundredths_fixed(model.amount)} ${period}"]
        2 => ["wage ${hundredths_fixed(model.amount)} ${period}"]
        3 => ["hourly ${hundredths_fixed(model.amount)} ${hundredths_fixed(model.hours)} ${period}"]
        _ => []
    }
    Str.join_with(List.concat(pay, List.map(model.rates, |r| "withhold ${r.name} ${hundredths_fixed(r.pct)}")), "\n")
}

hundredths_fixed : U64 -> Str
hundredths_fixed = |n| "${(n / 100).to_str()}.${two(n % 100)}"

## Replays the snapshot's commands; anything else restores the blank estimator.
legacy_restore_lines : Str -> Model
legacy_restore_lines = |text| {
    entries = if text == "" { [] } else { Str.split_on(text, "\n") }
    numbered = List.map_with_index(entries, |entry, i| { entry, i })
    replayed = List.fold(numbered, { model: init(0), good: Bool.True }, |st, item| {
        entry = item.entry
        i = item.i
        allowed = if i == 0 { Str.starts_with(entry, "salary ") or Str.starts_with(entry, "wage ") or Str.starts_with(entry, "hourly ") } else { Str.starts_with(entry, "withhold ") }
        next = update(st.model, 1, entry)
        kept = { model: next, good: Bool.True }
        failed = { model: st.model, good: Bool.False }
        if st.good and allowed and next.ok { kept } else { failed }
    })
    if replayed.good and !List.is_empty(entries) { replayed.model } else { init(0) }
}

# --- tests -----------------------------------------------------------------------------

run : List(Str) -> Model
run = |commands| List.fold(commands, init(0), |m, command| update(m, 1, command))

# The worked example: $80,000 a year paid biweekly at a combined 22%.
expect lines(example(init(0))) == [
    "Paid every two weeks: 26 cheques a year",
    "Gross: $3,076.92 a cheque, $80,000.00 a year",
    "combined 22%: $676.92 a cheque, $17,600.00 a year",
    "Net: $2,400.00 a cheque, $62,400.00 a year",
    "Withheld: 22% of gross",
    "Cheques round to the cent, so 26 cheques pay $79,999.92 gross.",
]
expect update(init(0), 1, "example") == example(init(0)) and example(init(0)).message == estimate
expect lines(run(["wage 1000 weekly", "withhold federal 12", "withhold fica 7.65%", "withhold state 4.5"])) == [
    "Paid weekly: 52 cheques a year",
    "Gross: $1,000.00 a cheque, $52,000.00 a year",
    "federal 12%: $120.00 a cheque, $6,240.00 a year",
    "fica 7.65%: $76.50 a cheque, $3,978.00 a year",
    "state 4.5%: $45.00 a cheque, $2,340.00 a year",
    "Net: $758.50 a cheque, $39,442.00 a year",
    "Withheld: 24.15% of gross",
]
expect lines(run(["hourly 25 40 monthly"])) == [
    "At $25.00 an hour for 40 hours a week, 52 weeks a year",
    "Paid monthly: 12 cheques a year",
    "Gross: $4,333.33 a cheque, $52,000.00 a year",
    "Net: $4,333.33 a cheque, $52,000.00 a year",
    "No withholding entered, so net pay equals gross pay.",
    "Cheques round to the cent, so 12 cheques pay $51,999.96 gross.",
]
expect List.first(lines(run(["salary 60000", "paid semimonthly"]))) == Ok("Paid twice a month: 24 cheques a year")
expect List.get(lines(run(["salary 50000 Fortnightly", "withhold 100"])), 3) == Ok("Net: $0.00 a cheque, $0.00 a year")
expect List.get(lines(run(["wage 0.01 weekly", "withhold a 50", "withhold b 50"])), 4) == Ok("Net: $0.00 a cheque, $0.00 a year")
expect List.get(lines(run(["salary 0.01 annual"])), 1) == Ok("Gross: $0.01 a cheque, $0.01 a year")
expect run(["salary 80000", "withhold 22", "withhold combined 20"]).rates == [{ name: "combined", pct: 2000 }]
expect run(["salary 80000", "withhold a 10", "withhold b 10", "drop A"]).rates == [{ name: "b", pct: 1000 }]
# Mistakes leave everything as it was and say why.
expect !update(init(0), 1, "salary").ok and !update(init(0), 1, "salary 0").ok and !update(init(0), 1, "salary 1,000").ok
expect !update(init(0), 1, "salary $500").ok and !update(init(0), 1, "salary 80000 daily").ok and !update(init(0), 1, "paid weekly").ok
expect !update(init(0), 1, "hourly 25 169").ok and !update(init(0), 1, "hourly 999999 168").ok
expect !run(["salary 1", "withhold 100.01"]).ok and !run(["salary 1", "withhold a 60", "withhold b 41"]).ok and !run(["salary 1", "withhold 1fed 5"]).ok
expect !run(["salary 1", "drop state"]).ok and !run(["salary 1", "clear"]).ok and !update(init(0), 1, "").ok and update(init(0), 1, "help").ok
expect {
    full = List.fold(["a", "b", "c", "d", "e", "f", "g", "h"], run(["salary 1"]), |m, n| update(m, 1, "withhold ${n} 1"))
    List.len(full.rates) == 8 and !update(full, 1, "withhold i 1").ok and update(full, 1, "withhold h 2").ok
}
expect {
    before = run(["salary 80000", "withhold 22"])
    after = update(before, 1, "salary 80000 daily")
    after.rates == before.rates and after.amount == before.amount and !after.ok
}
# Snapshots restore the same estimate.
expect snapshot(example(init(0))) == "salary 80000.00 biweekly\nwithhold combined 22.00"
expect {
    m = run(["hourly 31.5 37.5 semimonthly", "withhold federal 12", "withhold fica 7.65"])
    restore(snapshot(m)) == m and view(restore(snapshot(m))) == view(m)
}
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("") == init(0) and restore("withhold 22") == init(0) and restore("help") == init(0) and restore("salary 1\nsalary 2") == init(0)
expect Str.contains(view(example(init(0))), "Paycheck & Withholding Estimator") and Str.contains(records(example(init(0))), "2,400.00") and Str.contains(stdio_view(example(init(0))), "Net: $2,400.00")

fail_msg : Model, Str -> Model
fail_msg = |model, text| { ..model, ok: Bool.False, message: text }

## Questions use the same period table and div_round cheque maths as the
## estimator, with round numbers so answers are exact dollars: level 1
## gross per cheque from a salary, level 2 net after a withholding rate,
## level 3 yearly gross from an hourly wage.
challenge_question : U64, U64 -> { prompt : Str, target : U64 }
challenge_question = |seed, round_no| {
    level = challenge_level(round_no)
    period = List.get([period_at(0), period_at(1), period_at(3)], challenge_pick(seed, round_no, 0, 3)) ?? period_at(1)
    gross_cheque = (1 + challenge_pick(seed, round_no, 1, 9)) * 500
    salary = gross_cheque * period.cheques
    pct = List.get([10, 20, 25], challenge_pick(seed, round_no, 2, 3)) ?? 20
    rate = 15 + challenge_pick(seed, round_no, 3, 6) * 5
    hours = List.get([20, 30, 40], challenge_pick(seed, round_no, 4, 3)) ?? 40
    if level == 1 {
        { prompt: "A salary of $${salary.to_str()} a year is paid ${period.adverb} (${period.cheques.to_str()} cheques) — answer the gross pay per cheque in dollars like answer 2000.", target: gross_cheque }
    } else if level == 2 {
        { prompt: "A salary of $${salary.to_str()} a year is paid ${period.adverb} (${period.cheques.to_str()} cheques) with ${pct.to_str()}% withheld — answer the net pay per cheque in dollars like answer 1600.", target: gross_cheque * (100 - pct) / 100 }
    } else {
        { prompt: "At $${rate.to_str()} an hour for ${hours.to_str()} hours a week, 52 weeks a year — answer the yearly gross pay in dollars like answer 62400.", target: rate * hours * 52 }
    }
}

## Plain whole dollars: an optional leading $ and commas between digits.
## Anything else (decimals, letters, signs, stray commas) is invalid (0)
## rather than being silently mangled into a different number.
parse_answer : Str -> U64
parse_answer = |text| {
    bytes = Str.to_utf8(text)
    body = if List.first(bytes) == Ok(36) { List.drop_first(bytes, 1) } else { bytes }
    parsed = List.fold(body, { value: 0, ok: Bool.True, seen: Bool.False, digit: Bool.False }, |acc, b| {
        if b >= 48 and b <= 57 and acc.value <= 100000000 {
            { value: acc.value * 10 + (b - 48).to_u64(), ok: acc.ok, seen: Bool.True, digit: Bool.True }
        } else if b == 44 and acc.digit {
            { ..acc, digit: Bool.False }
        } else {
            { ..acc, ok: Bool.False, digit: Bool.False }
        }
    })
    if parsed.ok and parsed.seen and parsed.digit { parsed.value } else { 0 }
}

check_answer : Model, Str -> U64
check_answer = |model, text| {
    guess = parse_answer(text)
    if guess == 0 { 0 } else if guess == model.target { 1 } else { 2 }
}

answer_display : Model -> Str
answer_display = |model| "$${model.target.to_str()}"

perfect_answer : Model -> Str
perfect_answer = |model| model.target.to_str()

hint_text : Model, Str -> Str
hint_text = |model, prefix| "${prefix} divide the yearly salary by the number of cheques; net is gross times (100 - percent) / 100; yearly hourly pay is rate times hours times 52. ${model.prompt}"
## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels,
## 3 lives, goal 600 at tier 0. Correct answers pay 50 + 50/level plus
## a streak bonus; hint costs points once per round and needs that many
## banked; next forfeits the round and a life (after the end it starts
## the next seed, escalating the tier only after a win); restart
## retries the seed after the end; quit forfeits.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

## Escalation tier: raised only by winning and then typing next (or
## challenge), never by losing, quitting or skipping. Each tier raises
## the goal by 150 and the hint price by 5, capped at tier 5.
goal_for : U64 -> U64
goal_for = |tier| challenge_goal + tier * 150

hint_cost : U64 -> U64
hint_cost = |tier| 25 + tier * 5

next_tier : U64 -> U64
next_tier = |tier| if tier >= 5 { 5 } else { tier + 1 }

## Most points bankable before a round starts (perfect play, no hints):
## rounds pay 100/110/120, 180/190/200, then 250 each. Snapshot scores
## above this for their round cannot have been earned.
max_score_before : U64 -> U64
max_score_before = |round_no| if round_no >= 1 and round_no <= challenge_rounds { List.get([0, 100, 210, 330, 510, 700, 900, 1150, 1400], round_no - 1) ?? 0 } else { 0 }

challenge_level : U64 -> U64
challenge_level = |round_no| if round_no <= 3 { 1 } else if round_no <= 6 { 2 } else { 3 }

## Deterministic LCG kept under 2^31 so the multiply never overflows U64.
challenge_rng_steps : U64, U64 -> U64
challenge_rng_steps = |value, steps| if steps == 0 { value } else { challenge_rng_steps((value * 1103515245 + 12345) % 2147483648, steps - 1) }

challenge_pick : U64, U64, U64, U64 -> U64
challenge_pick = |seed, round_no, salt, span| challenge_rng_steps(((seed % 1000003) * 1000003 + round_no * 97 + 12345) % 2147483648, salt + 1) % span

## Plain natural number for seeds/snapshots; 999999999 means unparseable.
parse_nat : Str -> U64
parse_nat = |text| {
    parsed = List.fold(Str.to_utf8(text), { value: 0, ok: Bool.True, count: 0 }, |acc, b| {
        if b < 48 or b > 57 or acc.value > 100000000 {
            { ..acc, ok: Bool.False }
        } else {
            { value: acc.value * 10 + (b - 48).to_u64(), ok: acc.ok, count: acc.count + 1 }
        }
    })
    if parsed.ok and parsed.count > 0 { parsed.value } else { 999999999 }
}

## Challenge status under any normal result, plus the declared button row
## hosts render as default controls / auto text box / Quake terminal keys.
game_lines : Model -> List(Str)
game_lines = |model| {
    if model.gmode == 0 {
        ["Challenge: 9 rounds, goal ${challenge_goal.to_str()}, 3 lives. Wrong answers and skips cost a life.", "Buttons: [Challenge] [Example] [Help]"]
    } else {
        buttons = if model.gmode == 1 { "Buttons: [Hint] [Next] [Quit] [Help]" } else { "Buttons: [Next] [Restart] [Help]" }
        status = "Score: ${model.score.to_str()} / Goal: ${goal_for(model.tier).to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${model.score.to_str()} / goal ${goal_for(model.tier).to_str()}. Next raises the goal; Restart replays this seed."
        } else {
            "Game over. Final score ${model.score.to_str()} / goal ${goal_for(model.tier).to_str()}. Next tries a new seed at the same goal; Restart replays this seed."
        }
        base = [status, headline]
        guided = if model.gmode == 1 {
            List.append(base, "Goal: reach ${goal_for(model.tier).to_str()} in 9 rounds. Danger: a wrong answer or next costs 1 of your lives; hint costs ${hint_cost(model.tier).to_str()} points.")
        } else {
            base
        }
        warned = if model.gmode == 1 and model.lives == 1 { List.append(guided, "⚠ Danger: 1 life left!") } else { guided }
        List.append(warned, buttons)
    }
}

## While a challenge runs the estimator result is hidden so a setup
## entered beforehand cannot leak the round's answer; it returns,
## unchanged, when the game ends.
view_lines : Model -> List(Str)
view_lines = |model| if model.gmode == 1 { game_lines(model) } else { List.concat(lines(model), game_lines(model)) }

start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    question = challenge_question(seed, 1)
    { ..model, gmode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()})! Goal ${goal_for(model.tier).to_str()} in 9 rounds, 3 lives. ${question.prompt} Hint costs ${hint_cost(model.tier).to_str()} points, next forfeits the round and a life, quit forfeits the game." }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if model.gmode == 1 {
        fail_msg(model, "A challenge is already running: answer, hint, next (forfeits a life) or quit. Restarting mid-game is locked.")
    } else {
        tier = if model.gmode == 2 { next_tier(model.tier) } else { model.tier }
        ready = { ..model, tier }
        if List.len(words) == 1 {
            start_challenge(ready, if model.seed == 0 { 1 } else { model.seed + 1 })
        } else if List.len(words) == 2 {
            seed = parse_nat(Commands.arg(words, 1))
            if seed == 0 or seed > 100000000 {
                fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
            } else {
                start_challenge(ready, seed)
            }
        } else {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        }
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= goal_for(model.tier)
    gmode = if won { 2 } else { 3 }
    verdict = if won { "You win! 🏆" } else { "Game over." }
    onward = if won { "next for a new seed at goal ${goal_for(next_tier(model.tier)).to_str()}" } else { "next for a new seed at the same goal" }
    { ..model, gmode, target: 0, prompt: "", ok: Bool.True, message: "${prefix} ${verdict} Final score ${model.score.to_str()} / goal ${goal_for(model.tier).to_str()}. Type restart to retry seed ${model.seed.to_str()}, or ${onward}." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no)
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
    }
}

answer_text_of : List(Str) -> Str
answer_text_of = |words| List.fold(words, { index: 0, text: "" }, |acc, word| {
    if acc.index == 0 {
        { index: 1, text: "" }
    } else if acc.text == "" {
        { index: acc.index + 1, text: word }
    } else {
        { index: acc.index + 1, text: "${acc.text} ${word}" }
    }
}).text

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else {
        verdict = check_answer(model, answer_text_of(words))
        if verdict == 0 {
            fail_msg(model, "Enter whole dollars like answer 2000 (optional $ and commas; no decimals or words). No life lost. ${model.prompt}")
        } else if verdict == 1 {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus
            scored = { ..model, score: model.score + points, streak: model.streak + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (score ${scored.score.to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: 0, prompt: "", ok: Bool.False, message: "Wrong — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${goal_for(model.tier).to_str()}. Type restart to retry, or next for a new seed at the same goal." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ Danger: 1 life left!" } else { "" }
                fail_msg(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}")
            }
        }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    cost = hint_cost(model.tier)
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "Hint already paid for this round:") }
    } else if model.score < cost {
        fail_msg(model, "Hint costs ${cost.to_str()} points and you have ${model.score.to_str()} — bank points with a correct answer first. ${model.prompt}")
    } else {
        score = model.score - cost
        charged = { ..model, score, hinted: Bool.True }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (-${cost.to_str()} points, score ${score.to_str()}):") }
    }
}

## Next during a round forfeits that round and a life, so skipping the
## cheap early rounds to farm the 250-point level-3 rounds cannot win.
## After a win it escalates the tier; after a loss it keeps the goal.
next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        lives = model.lives - 1
        hurt = { ..model, lives, streak: 0 }
        if lives == 0 {
            { ..hurt, gmode: 3, target: 0, prompt: "", ok: Bool.False, message: "Skipped — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${goal_for(model.tier).to_str()}. Type restart to retry, or next for a new seed at the same goal." }
        } else {
            life_word = if lives == 1 { "life" } else { "lives" }
            advance_challenge(hurt, "Skipped (-1 life, ${lives.to_str()} ${life_word} left) — the answer was ${answer_display(model)}.")
        }
    } else if model.gmode == 2 {
        start_challenge({ ..model, tier: next_tier(model.tier) }, model.seed + 1)
    } else if model.gmode == 3 {
        start_challenge(model, model.seed + 1)
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.gmode == 1 {
        { ..model, gmode: 3, lives: 0, streak: 0, target: 0, prompt: "", ok: Bool.True, message: "Forfeited — the answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${goal_for(model.tier).to_str()}. Type restart to retry seed ${model.seed.to_str()}, or next for a new seed at the same goal. Your pay setup is kept." }
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

## Restart retries the same seed at the same tier, keeping the pay
## setup; locked mid-round so it cannot dodge a loss or farm a seed.
restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.gmode == 1 {
        fail_msg(model, "Restart is locked during the challenge: answer, hint, next (forfeits a life) or quit first.")
    } else {
        start_challenge(model, if model.seed == 0 { 1 } else { model.seed })
    }
}

## Snapshot form for challenge state: numeric state (the tier word is
## additive; snapshots without it restore at tier 0), then the legacy
## snapshot text, replayed so the normal result matches. Prompt/target
## are re-derived from seed+round_no, never stored. Only states that
## play can actually reach validate: no forged instant wins, no score
## above what perfect earlier rounds could have banked.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    tier_word = parse_nat(Commands.arg(words, 8))
    has_tier = tier_word != 999999999
    tier = if has_tier { tier_word } else { 0 }
    offset = if has_tier { 9 } else { 8 }
    legacy = List.fold(words, { index: 0, text: "" }, |acc, word| {
        if acc.index < offset {
            { index: acc.index + 1, text: "" }
        } else if acc.text == "" {
            { index: acc.index + 1, text: word }
        } else {
            { index: acc.index + 1, text: "${acc.text} ${word}" }
        }
    }).text
    earned = max_score_before(round_no)
    playing_ok = gmode == 1 and lives >= 1 and lives <= 3 and score <= earned and streak < round_no
    won_ok = gmode == 2 and round_no == challenge_rounds and lives >= 1 and lives <= 3 and score >= goal_for(tier) and score <= 1650 and streak <= challenge_rounds
    lost_ok = gmode == 3 and ((lives == 0 and score <= earned) or (lives >= 1 and lives <= 3 and round_no == challenge_rounds and score < goal_for(tier) and score <= 1650)) and streak <= challenge_rounds
    valid = seed >= 1 and seed <= 100000000 and round_no >= 1 and round_no <= challenge_rounds and hinted <= 1 and tier <= 5 and (playing_ok or won_ok or lost_ok)
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { 0 }
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won with ${score.to_str()} points! Type restart or next."
            } else {
                "Challenge restored: game over with ${score.to_str()} points. Type restart or next."
            }
            { ..base, gmode, score, lives, streak, round_no, seed, target, prompt, hinted: hinted == 1, tier, ok: Bool.True, message }
        }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))

## With no challenge running the snapshot is exactly the legacy form, so
## old snapshots restore unchanged; a challenge adds its numeric state
## ahead of the same legacy text (aliases like guess are never stored).
snapshot : Model -> Str
snapshot = |model| {
    if model.gmode == 0 {
        legacy_snapshot(model)
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted} ${model.tier.to_str()}"
        legacy = legacy_snapshot(model)
        if legacy == "" { state } else { "${state} ${legacy}" }
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge-state ") {
        restored = restore_challenge(init(0), Str.split_on(text, " "))
        if restored.ok { restored } else { init(0) }
    } else {
        legacy_restore(text)
    }
}


## Challenge: seeded determinism, hint/next, win/lose to completion,
## restart after the end, and snapshot restore (legacy and challenge).
expect update(init(0), 1, "challenge 1").gmode == 1 and update(init(0), 1, "challenge 1").lives == 3
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: [Hint] [Next] [Quit] [Help]")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Score: 0 / Goal: 600  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("guess ", update(init(0), 1, "challenge 1").target.to_str())).round_no == 2
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())).score == 100
expect update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint").score == 75
expect update(update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint"), 1, "hint").score == 75
expect !update(update(init(0), 1, "challenge 1"), 1, "hint").ok and update(update(init(0), 1, "challenge 1"), 1, "hint").hinted == Bool.False
expect update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next").round_no == 3
expect List.fold([1, 2, 3], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).gmode == 3 and List.fold([1, 2, 3], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).lives == 0
expect challenge_play_perfect(1).gmode == 2 and challenge_play_perfect(1).score == 1650 and challenge_play_perfect(1).streak == 9
expect update(challenge_play_perfect(1), 1, "next").seed == 2 and update(challenge_play_perfect(1), 1, "next").gmode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 1 and update(challenge_play_perfect(1), 1, "restart").round_no == 1
expect update(update(init(0), 1, "challenge 1"), 1, "answer 999999").lives == 2
expect Str.contains(view(update(update(update(init(0), 1, "challenge 1"), 1, "answer 999999"), 1, "answer 999999")), "Danger: 1 life left")
expect update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 999999"), 1, "answer 999999"), 1, "answer 999999").gmode == 3
expect update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 999999"), 1, "answer 999999"), 1, "answer 999999"), 1, "restart").lives == 3
expect challenge_play_perfect(1).seed == 1 and challenge_play_perfect(1).round_no == 9 and challenge_play_perfect(1).lives == 3 and challenge_play_perfect(1).hinted == Bool.False
expect legacy_snapshot(challenge_play_perfect(1)) == ""
expect snapshot(challenge_play_perfect(1)) == "challenge-state 1 9 1650 3 9 2 0 0"
expect restore("challenge-state 1 9 1650 3 9 2 0").gmode == 2 and restore("challenge-state 1 9 1650 3 9 2 0").score == 1650
expect restore(snapshot(challenge_play_perfect(1))).gmode == 2 and restore(snapshot(challenge_play_perfect(1))).score == 1650
expect restore(snapshot(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())))).score == 100
expect !update(init(0), 1, "answer 999999").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect parse_answer("2000") == 2000 and parse_answer("$2,000") == 2000 and parse_answer("banana") == 0
expect snapshot(example(init(0))) == legacy_snapshot(example(init(0))) and restore(legacy_snapshot(example(init(0)))).basis == 1
expect restore(snapshot(update(update(update(init(0), 1, "salary 80000 biweekly"), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())))).basis == 1

## Challenge snapshots space-join the legacy text; restore also accepts
## that form by re-splitting before each withhold entry.
legacy_restore : Str -> Model
legacy_restore = |text| legacy_restore_lines(Str.replace_each(text, " withhold ", "\nwithhold "))

expect restore(snapshot(update(update(update(init(0), 1, "salary 80000 biweekly"), 1, "withhold 22"), 1, "challenge 1"))).rates == [{ name: "combined", pct: 2200 }]

## Buttons render verbatim per mode and every label works exactly as
## typed, in any case, from the deck, text box or Quake terminal alike.
expect Str.contains(view(init(0)), "Buttons: [Challenge] [Example] [Help]") and Str.contains(view(challenge_play_perfect(1)), "Buttons: [Next] [Restart] [Help]")
expect update(init(0), 1, "Challenge").gmode == 1 and update(init(0), 1, "EXAMPLE") == example(init(0)) and update(init(0), 1, "Help").ok
expect update(update(init(0), 1, "challenge 1"), 1, "HELP").gmode == 1 and update(update(init(0), 1, "challenge 1"), 1, "Quit").gmode == 3
expect update(challenge_play_perfect(1), 1, "Next").tier == 1 and update(challenge_play_perfect(1), 1, "Restart").tier == 0 and update(challenge_play_perfect(1), 1, "Restart").seed == 1
# The estimator cannot be used as an answer oracle mid-round, and a
# setup entered beforehand is hidden until the game ends, then kept.
expect {
    m = run(["salary 80000 biweekly", "withhold 22", "challenge 1"])
    locked = update(m, 1, "salary 52000 weekly")
    !locked.ok and locked.amount == m.amount and locked.target == m.target and !Str.contains(view(m), "Net:") and Str.contains(view(update(m, 1, "quit")), "Net: $2,400.00")
}
expect {
    m = update(init(0), 1, "challenge 1")
    !update(m, 1, "withhold 22").ok and !update(m, 1, "example").ok and !update(m, 1, "reset").ok and !update(m, 1, "challenge 2").ok and !update(m, 1, "restart").ok and update(m, 1, "restart").gmode == 1 and update(m, 1, "restart").lives == 3
}
expect !update(init(0), 1, "challenge-state 1 9 1650 3 9 2 0 0").ok and update(init(0), 1, "challenge-state 1 9 1650 3 9 2 0 0").gmode == 0
# Malformed answers are rejected with a notice and cost no life.
expect !update(update(init(0), 1, "challenge 1"), 1, "answer 2000.50").ok and update(update(init(0), 1, "challenge 1"), 1, "answer 2000.50").lives == 3 and update(update(init(0), 1, "challenge 1"), 1, "answer 12abc").lives == 3 and update(update(init(0), 1, "challenge 1"), 1, "answer").lives == 3
expect parse_answer("2,000") == 2000 and parse_answer("-2000") == 0 and parse_answer("2000,") == 0 and parse_answer("$") == 0
# Skipping costs a life, so level-3 rounds cannot be farmed; quit and
# restart keep the pay setup.
expect update(update(init(0), 1, "challenge 1"), 1, "next").lives == 2 and update(update(init(0), 1, "challenge 1"), 1, "next").round_no == 2
expect run(["salary 80000 biweekly", "challenge 1", "quit"]).gmode == 3 and run(["salary 80000 biweekly", "challenge 1", "quit", "restart"]).basis == 1 and run(["salary 80000 biweekly", "challenge 1", "quit", "restart"]).lives == 3
# Winning escalates the goal on next; losing does not.
expect Str.contains(view(update(challenge_play_perfect(1), 1, "next")), "Goal: 750") and update(challenge_play_perfect(1), 1, "challenge").tier == 1
expect {
    lost = update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 999999"), 1, "answer 999999"), 1, "answer 999999")
    lost.gmode == 3 and update(lost, 1, "next").tier == 0 and Str.contains(view(update(lost, 1, "next")), "Goal: 600")
}
expect {
    m = update(challenge_play_perfect(1), 1, "next")
    answered = update(m, 1, Str.concat("answer ", m.target.to_str()))
    update(answered, 1, "hint").score == 70
}
# Forged snapshots cannot mint a win or unearned points; the tier
# round-trips and the pre-tier snapshot form still restores above.
expect restore("challenge-state 1 1 1650 3 9 2 0 0") == init(0) and restore("challenge-state 1 9 100 3 9 2 0 0") == init(0) and restore("challenge-state 1 2 1650 3 1 1 0 0") == init(0)
expect restore(snapshot(update(challenge_play_perfect(1), 1, "next"))).tier == 1 and restore(snapshot(update(challenge_play_perfect(1), 1, "next"))).seed == 2
# Reset keeps the pay setup; reset all clears it.
expect run(["salary 80000 biweekly", "withhold 22", "reset"]).basis == 1 and run(["salary 80000 biweekly", "withhold 22", "reset"]).rates == [{ name: "combined", pct: 2200 }] and run(["salary 80000 biweekly", "reset all"]).basis == 0
