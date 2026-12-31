import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocText
import primitives.OptionalCap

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
## Challenge modes: 0 idle, 1 playing, 2 won, 3 lost naturally (out of
## lives or below goal after round 9), 4 quit/forfeited. `attempt` salts
## every new challenge after the first so revealed answers cannot be
## replayed; `hints` counts this game's hints (cap 3); `debt` is hint
## debt carried through quit/reset/restore until a game finishes
## naturally. Tier/attempt/debt/seed are lineage: reset never launders
## them.
Model : { basis : U64, amount : U64, hours : U64, period : U64, rates : List(Rate), message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : U64, prompt : Str, hinted : Bool, tier : U64, attempt : U64, hints : U64, debt : U64 }

title = "Paycheck & Withholding Estimator"
app_id = "paycheck-estimator"
help = "Try salary 80000 biweekly, then withhold 22. Rates are yours to enter; this is an estimate, not tax advice. Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600, 3 lives; winning then typing next raises the goal, losing naturally eases it, quitting does not), answer <dollars> (or guess) answers, hint adds escalating debt (cap 3 a game, carried through quit and reset until a game finishes naturally), next forfeits the round and a life, quit forfeits the game, restart retries the seed with fresh questions after the end. The estimator is locked while a challenge runs so it cannot leak the answer."
more = "Commands: salary <yearly> [period], wage <per cheque> [period], hourly <rate> <hours a week> [period], paid <period>, withhold [name] <percent>, drop <name>, clear, challenge [seed], answer <dollars>, hint, next, quit, restart, example, reset, reset all, help. Periods: weekly, biweekly, semimonthly, monthly, quarterly, annually."
estimate = "An estimate from the rates you entered, not tax advice."

## The largest yearly gross: $99,999,999.99.
yearly_limit : U64
yearly_limit = 9999999999

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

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

## The host seed seeds the first challenge (init(0) is the legacy blank
## state: first challenge is seed 1, attempt 0, legacy questions).
init : U64 -> Model
init = |host_seed| { basis: 0, amount: 0, hours: 0, period: 1, rates: [], message: help, ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: if host_seed == 0 { 0 } else { 1 + (host_seed - 1) % 100000000 }, target: 0, prompt: "", hinted: Bool.False, tier: 0, attempt: 0, hints: 0, debt: 0 }

## Help/example/reset are intercepted so the declared button labels work
## exactly as typed in any case, and so none of them can be used mid-round
## to escape a challenge or read the estimator as an answer oracle.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(lower(Str.replace_each(raw, "\t", " ")), " "), |word| word != "")
    first = Commands.arg(words, 0)
    if first == "help" and List.len(words) == 1 {
        { ..model, ok: Bool.True, message: "${more} ${help}" }
    } else if first == "example" and List.len(words) == 1 {
        example_cmd(model)
    } else if first == "reset" and List.len(words) == 1 {
        reset_cmd(model)
    } else if first == "reset" and List.len(words) == 2 and Commands.arg(words, 1) == "all" {
        reset_all_cmd(model)
    } else if first == "help" or first == "example" or first == "reset" {
        suffix = if first == "reset" { " (or reset all)" } else { "" }
        refuse(model, "Type ${first} on its own${suffix}; nothing changed.")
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
        { ..base, gmode: model.gmode, score: model.score, lives: model.lives, streak: model.streak, round_no: model.round_no, seed: model.seed, target: model.target, prompt: model.prompt, hinted: model.hinted, tier: model.tier, attempt: model.attempt, hints: model.hints, debt: model.debt }
    }
}

## Reset clears the challenge display but keeps the pay setup and the
## challenge lineage (seed, attempt, hint debt), applying any pending
## tier transition (a win still escalates, a natural loss still
## eases), so it cannot launder an escalated goal or unpaid hint debt. Reset all also
## clears the pay setup, still keeping lineage. Both locked mid-round
## so neither can dodge a loss.
reset_cmd : Model -> Model
reset_cmd = |model| {
    if model.gmode == 1 {
        refuse(model, "Reset is locked during the challenge: answer, hint, next (forfeits a life) or quit first.")
    } else {
        base = init(0)
        { ..base, basis: model.basis, amount: model.amount, hours: model.hours, period: model.period, rates: model.rates, seed: model.seed, tier: tier_onward(model), attempt: model.attempt, debt: model.debt, message: "Reset: challenge cleared, your pay setup is kept. Type reset all to clear the pay setup too, or challenge to play." }
    }
}

reset_all_cmd : Model -> Model
reset_all_cmd = |model| {
    if model.gmode == 1 {
        refuse(model, "Reset is locked during the challenge: answer, hint, next (forfeits a life) or quit first.")
    } else {
        base = init(0)
        { ..base, seed: model.seed, tier: tier_onward(model), attempt: model.attempt, debt: model.debt, message: "Reset all: pay setup and challenge cleared; challenge lineage (tier, attempt, hint debt) is kept. Type challenge to play." }
    }
}

## Every refusal is a loud ERROR and changes no game state (only the
## status message/ok flag the panel shows).
refuse : Model, Str -> Model
refuse = |model, text| { ..model, ok: Bool.False, message: "ERROR: ${text}" }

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
        if count == 1 { hint_cmd(model) } else { refuse(model, "Type hint on its own; it adds debt once a round. Nothing changed.") }
    } else if command == "next" {
        if count == 1 { next_cmd(model) } else { refuse(model, "Type next on its own; during a challenge it forfeits the round and a life. Nothing changed.") }
    } else if command == "quit" {
        if count == 1 { quit_cmd(model) } else { refuse(model, "Type quit on its own to forfeit the challenge. Nothing changed.") }
    } else if command == "restart" {
        if count == 1 { restart_cmd(model) } else { refuse(model, "Type restart on its own to retry the seed with fresh questions after the game ends. Nothing changed.") }
    } else if command == "challenge-state" {
        refuse(model, "Challenge snapshots restore through the host, not as a typed command. Nothing changed.")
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

## A refusal with no game-state change: loud ERROR, like `refuse`.
fail_msg : Model, Str -> Model
fail_msg = |model, text| { ..model, ok: Bool.False, message: "ERROR: ${text}" }

## Questions use the same period table and div_round cheque maths as the
## estimator, with round numbers so answers are exact dollars: level 1
## gross per cheque from a salary, level 2 net after a withholding rate,
## level 3 yearly gross from an hourly wage. Attempt 0 at tier 0/1 is
## the legacy question set; later attempts salt the seed so a revealed
## answer set cannot be replayed, and tier 2+ widens the numbers
## (finer gross steps, more rates/hours) while keeping exact dollars.
## The worked-example numbers in prompts are never reachable targets.
challenge_question : U64, U64, U64, U64 -> { prompt : Str, target : U64 }
challenge_question = |seed, round_no, attempt, tier| {
    salted = if attempt == 0 { seed } else { seed + attempt * 100003 }
    level = challenge_level(round_no)
    period = List.get([period_at(0), period_at(1), period_at(3)], challenge_pick(salted, round_no, 0, 3)) ?? period_at(1)
    gross_cheque = if tier >= 4 {
        (5 + challenge_pick(salted, round_no, 1, 41)) * 100
    } else if tier >= 2 {
        (2 + challenge_pick(salted, round_no, 1, 17)) * 250
    } else {
        (1 + challenge_pick(salted, round_no, 1, 9)) * 500
    }
    salary = gross_cheque * period.cheques
    pct = if tier >= 2 {
        List.get([10, 20, 30, 40], challenge_pick(salted, round_no, 2, 4)) ?? 20
    } else {
        List.get([10, 20, 25], challenge_pick(salted, round_no, 2, 3)) ?? 20
    }
    rate = if tier >= 2 { 13 + challenge_pick(salted, round_no, 3, 28) } else { 15 + challenge_pick(salted, round_no, 3, 6) * 5 }
    hours = if tier >= 2 {
        List.get([16, 20, 24, 30, 32, 40], challenge_pick(salted, round_no, 4, 6)) ?? 40
    } else {
        List.get([20, 30, 40], challenge_pick(salted, round_no, 4, 3)) ?? 40
    }
    if level == 1 {
        { prompt: "A salary of $${salary.to_str()} a year is paid ${period.adverb} (${period.cheques.to_str()} cheques) — answer the gross pay per cheque in dollars like answer 1234.", target: gross_cheque }
    } else if level == 2 {
        { prompt: "A salary of $${salary.to_str()} a year is paid ${period.adverb} (${period.cheques.to_str()} cheques) with ${pct.to_str()}% withheld — answer the net pay per cheque in dollars like answer 1234.", target: gross_cheque * (100 - pct) / 100 }
    } else {
        { prompt: "At $${rate.to_str()} an hour for ${hours.to_str()} hours a week, 52 weeks a year — answer the yearly gross pay in dollars like answer 12345.", target: rate * hours * 52 }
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

## Level-specific formula hint; never the numbers' result.
hint_text : Model, Str -> Str
hint_text = |model, prefix| {
    formula = match challenge_level(model.round_no) {
        1 => "divide the yearly salary by the number of cheques"
        2 => "divide the yearly salary by the number of cheques, then multiply by (100 - percent) / 100"
        _ => "multiply the hourly rate by the hours a week, then by 52"
    }
    "${prefix} ${formula}. ${model.prompt}"
}

## Banked score minus unpaid hint debt, floored at zero. The goal and
## grade judge this effective score.
effective_score : Model -> U64
effective_score = |model| less(model.score, model.debt)

## S-F grade: any loss or forfeit is F; a win grades on effective
## score against the goal, hints cap it (1 hint: at most A, 2+: at
## most B), and S needs a near-perfect, untouched run.
grade_text : Bool, U64, U64, U64, U64 -> Str
grade_text = |won, effective, goal, lives, hints| {
    base = if !won {
        "F"
    } else if effective >= 1400 and lives == 3 {
        "S"
    } else if effective >= 1100 or effective >= goal + 300 {
        "A"
    } else if effective >= goal + 150 {
        "B"
    } else if effective >= goal + 50 {
        "C"
    } else {
        "D"
    }
    if hints >= 2 and (base == "S" or base == "A") {
        "B"
    } else if hints == 1 and base == "S" {
        "A"
    } else {
        base
    }
}

## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels,
## 3 lives, goal 600 at tier 0. Correct answers pay 50 + 50/level plus
## a streak bonus; hint adds escalating debt (cap 3 a game) that
## survives quit/reset/restore until a game finishes naturally; next
## forfeits the round and a life (after the end it starts the next
## seed, escalating the tier after a win and easing it after a natural
## loss, never after a quit); restart retries the seed with fresh
## attempt-salted questions; quit forfeits.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

## Escalation tier: raised only by winning and then typing next (or
## challenge); a natural loss eases it one step for the retry; quitting
## or skipping never moves it, and reset keeps it. Each tier raises
## the goal by 150 and the first hint's debt by 5, capped at tier 5.
goal_for : U64 -> U64
goal_for = |tier| challenge_goal + tier * 150

## Debt for the next hint: base by tier, +10 per hint already taken
## this game. At most 3 hints a game.
hint_cost : U64, U64 -> U64
hint_cost = |tier, hints| 25 + tier * 5 + hints * 10

hint_cap : U64
hint_cap = 3

next_tier : U64 -> U64
next_tier = |tier| if tier >= 5 { 5 } else { tier + 1 }

eased_tier : U64 -> U64
eased_tier = |tier| if tier == 0 { 0 } else { tier - 1 }

## Tier for a fresh game started with next/challenge from this state.
tier_onward : Model -> U64
tier_onward = |model| if model.gmode == 2 { next_tier(model.tier) } else if model.gmode == 3 { eased_tier(model.tier) } else { model.tier }

## Tier for restart: a win replays at the same tier, a natural loss
## eases, a quit keeps the tier.
tier_on_restart : Model -> U64
tier_on_restart = |model| if model.gmode == 3 { eased_tier(model.tier) } else { model.tier }

next_seed : U64 -> U64
next_seed = |seed| if seed >= 100000000 { 1 } else { seed + 1 }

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
    goal = goal_for(model.tier)
    if model.gmode == 0 {
        [
            "GOAL: reach ${goal.to_str()} in 9 rounds (tier ${model.tier.to_str()}). DANGER: a wrong answer or next costs 1 of 3 lives; hints cap at 3 a game and add debt that carries through quit and reset until a game finishes naturally.",
            "SCORE: 0 / GOAL: ${goal.to_str()}  Lives: 3  Hint debt: ${model.debt.to_str()}  Attempt: ${model.attempt.to_str()}",
            "Buttons: [challenge] [example] [reset] [help]",
        ]
    } else {
        effective = effective_score(model)
        hint_button = if model.hinted or (model.hints < hint_cap and model.score >= model.debt + hint_cost(model.tier, model.hints)) { "[hint] " } else { "" }
        buttons = if model.gmode == 1 { "Buttons: ${hint_button}[next] [quit] [help]" } else { "Buttons: [next] [restart] [challenge] [example] [reset] [help]" }
        status = "SCORE: ${effective.to_str()} / GOAL: ${goal.to_str()} (banked ${model.score.to_str()}, hint debt ${model.debt.to_str()}, hints ${model.hints.to_str()}/3)  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${effective.to_str()} / goal ${goal.to_str()}. Next raises the goal; restart retries this seed with fresh questions at the same goal."
        } else if model.gmode == 4 {
            "Forfeited. Final score ${effective.to_str()} / goal ${goal.to_str()}. Hint debt ${model.debt.to_str()} carries into the next game; next or restart deals fresh questions at the same goal."
        } else {
            "Game over. Final score ${effective.to_str()} / goal ${goal.to_str()}. Next or restart deals fresh questions at the eased goal ${goal_for(eased_tier(model.tier)).to_str()}."
        }
        base = [status, headline]
        hint_note = if model.hinted {
            "this round's hint is already paid for (${model.hints.to_str()}/3 used)"
        } else if model.hints >= hint_cap {
            "hints are exhausted (3/3 used)"
        } else {
            "hint adds ${hint_cost(model.tier, model.hints).to_str()} debt (${model.hints.to_str()}/3 used)"
        }
        guided = if model.gmode == 1 {
            List.append(base, "GOAL: reach ${goal.to_str()} in 9 rounds. DANGER: a wrong answer or next costs 1 of your lives; ${hint_note}.")
        } else {
            grade = grade_text(model.gmode == 2, effective, goal, model.lives, model.hints)
            List.append(base, "GRADE: ${grade}  SCORE: ${effective.to_str()} / GOAL: ${goal.to_str()}")
        }
        warned = if model.gmode == 1 and model.lives == 1 { List.append(guided, "⚠ DANGER: 1 life left!") } else { guided }
        List.append(warned, buttons)
    }
}

## While a challenge runs the estimator result is hidden so a setup
## entered beforehand cannot leak the round's answer; it returns,
## unchanged, when the game ends.
view_lines : Model -> List(Str)
view_lines = |model| if model.gmode == 1 { game_lines(model) } else { List.concat(lines(model), game_lines(model)) }

## Every start after the very first advances the attempt salt, however
## it is reached (next, restart, an explicit seed, after reset), so no
## revealed question set can be replayed. Unpaid hint debt and the
## caller's tier carry in; hints reset for the new game.
start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    attempt = if model.gmode == 0 and model.round_no == 0 and model.attempt == 0 { 0 } else if model.attempt >= 1000000 { 1 } else { model.attempt + 1 }
    question = challenge_question(seed, 1, attempt, model.tier)
    debt_note = if model.debt == 0 { "" } else { " Hint debt ${model.debt.to_str()} carried in: your effective score starts below zero until banked points cover it." }
    { ..model, gmode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, attempt, hints: 0, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()}, attempt ${attempt.to_str()})! GOAL: ${goal_for(model.tier).to_str()} in 9 rounds, 3 lives.${debt_note} ${question.prompt} Hint adds ${hint_cost(model.tier, 0).to_str()} debt (cap 3), next forfeits the round and a life, quit forfeits the game." }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if model.gmode == 1 {
        fail_msg(model, "A challenge is already running: answer, hint, next (forfeits a life) or quit. Restarting mid-game is locked.")
    } else if List.len(words) == 1 {
        ready = { ..model, tier: tier_onward(model) }
        seed = if model.seed == 0 {
            1
        } else if model.gmode == 0 and model.round_no == 0 and model.attempt == 0 {
            model.seed
        } else {
            next_seed(model.seed)
        }
        start_challenge(ready, seed)
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42; nothing changed.")
        } else {
            start_challenge({ ..model, tier: tier_onward(model) }, seed)
        }
    } else {
        fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42; nothing changed.")
    }
}

## A natural finish (round 9 done) settles hint debt against the
## final effective score; the grade is judged before it clears.
finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    effective = effective_score(model)
    goal = goal_for(model.tier)
    won = effective >= goal
    gmode = if won { 2 } else { 3 }
    grade = grade_text(won, effective, goal, model.lives, model.hints)
    verdict = if won { "You win! 🏆" } else { "Game over." }
    onward = if won {
        "next for a new seed at goal ${goal_for(next_tier(model.tier)).to_str()}"
    } else {
        "next for a new seed at the eased goal ${goal_for(eased_tier(model.tier)).to_str()}"
    }
    { ..model, gmode, target: 0, prompt: "", debt: 0, ok: Bool.True, message: "${prefix} ${verdict} GRADE: ${grade}  SCORE: ${effective.to_str()} / GOAL: ${goal.to_str()}. Type restart to retry seed ${model.seed.to_str()} with fresh questions, or ${onward}." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no, model.attempt, model.tier)
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
    }
}

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one; nothing changed.")
    } else if List.len(words) != 2 {
        fail_msg(model, "Enter exactly answer <dollars> like answer 1234; nothing changed, no life lost. ${model.prompt}")
    } else {
        verdict = check_answer(model, Commands.arg(words, 1))
        if verdict == 0 {
            fail_msg(model, "Enter whole dollars like answer 1234 (optional $ and commas; no decimals or words). No life lost, nothing changed. ${model.prompt}")
        } else if verdict == 1 {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus
            scored = { ..model, score: model.score + points, streak: model.streak + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (SCORE: ${effective_score(scored).to_str()} / GOAL: ${goal_for(model.tier).to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: 0, prompt: "", debt: 0, ok: Bool.False, message: "Wrong — out of lives! The answer was ${answer_display(model)}. GRADE: F  SCORE: ${effective_score(model).to_str()} / GOAL: ${goal_for(model.tier).to_str()}. Type restart to retry with fresh questions, or next for a new seed at the eased goal ${goal_for(eased_tier(model.tier)).to_str()}." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ DANGER: 1 life left!" } else { "" }
                { ..hurt, ok: Bool.False, message: "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}" }
            }
        }
    }
}

## Hints cap at 3 a game; each adds escalating debt instead of
## deducting banked score, so the debt can survive quit/reset/restore
## and is settled only when a game finishes naturally. A hint needs
## enough effective score to cover the new debt. Re-reading this
## round's hint is free.
hint_cmd : Model -> Model
hint_cmd = |model| {
    cost = hint_cost(model.tier, model.hints)
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one; nothing changed.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "Hint already paid for this round:") }
    } else if model.hints >= hint_cap {
        fail_msg(model, "Hint cap reached: 3 hints a game. Nothing changed. ${model.prompt}")
    } else if model.score < model.debt + cost {
        fail_msg(model, "Hint adds ${cost.to_str()} debt and your effective score is ${effective_score(model).to_str()} — bank points with a correct answer first. Nothing changed. ${model.prompt}")
    } else {
        charged = { ..model, debt: model.debt + cost, hints: model.hints + 1, hinted: Bool.True }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (+${cost.to_str()} debt, SCORE: ${effective_score(charged).to_str()} / GOAL: ${goal_for(model.tier).to_str()}, hints ${charged.hints.to_str()}/3):") }
    }
}

## Next during a round forfeits that round and a life, so skipping the
## cheap early rounds to farm the 250-point level-3 rounds cannot win;
## the revealed answer cannot be replayed because the next game salts
## the attempt. After a win it escalates the tier, after a natural
## loss it eases it, after a quit it keeps it (debt carries too).
next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        lives = model.lives - 1
        hurt = { ..model, lives, streak: 0 }
        if lives == 0 {
            { ..hurt, gmode: 3, target: 0, prompt: "", debt: 0, ok: Bool.False, message: "Skipped — out of lives! The answer was ${answer_display(model)}. GRADE: F  SCORE: ${effective_score(model).to_str()} / GOAL: ${goal_for(model.tier).to_str()}. Type restart to retry with fresh questions, or next for a new seed at the eased goal ${goal_for(eased_tier(model.tier)).to_str()}." }
        } else {
            life_word = if lives == 1 { "life" } else { "lives" }
            advance_challenge(hurt, "Skipped (-1 life, ${lives.to_str()} ${life_word} left) — the answer was ${answer_display(model)}.")
        }
    } else if model.gmode == 2 or model.gmode == 3 or model.gmode == 4 {
        start_challenge({ ..model, tier: tier_onward(model) }, next_seed(model.seed))
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one; nothing changed.")
    }
}

## Quit forfeits (grade F, tier kept, hint debt carried); it never
## eases the goal or settles debt like a natural loss does.
quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.gmode == 1 {
        { ..model, gmode: 4, lives: 0, streak: 0, target: 0, prompt: "", ok: Bool.True, message: "Forfeited — the answer was ${answer_display(model)}. GRADE: F  SCORE: ${effective_score(model).to_str()} / GOAL: ${goal_for(model.tier).to_str()}. Hint debt ${model.debt.to_str()} carries into the next game. Type restart to retry seed ${model.seed.to_str()} with fresh questions, or next for a new seed at the same goal. Your pay setup is kept." }
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one; nothing changed.")
    }
}

## Restart retries the same seed with fresh attempt-salted questions
## (same tier after a win or quit, eased after a natural loss),
## keeping the pay setup and any unpaid hint debt; locked mid-round
## so it cannot dodge a loss or farm a seed.
restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.gmode == 1 {
        fail_msg(model, "Restart is locked during the challenge: answer, hint, next (forfeits a life) or quit first.")
    } else {
        start_challenge({ ..model, tier: tier_on_restart(model) }, if model.seed == 0 { 1 } else { model.seed })
    }
}

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. The tier word
## and the attempt/hints/debt words are additive: snapshots without
## the tier restore at tier 0, snapshots without attempt/hints/debt
## restore attempt 0 with hints derived from the hinted flag and no
## debt (their hint already deducted score). Prompt/target are
## re-derived from seed+round+attempt+tier, never stored. Only states
## play can actually reach validate: no forged instant wins, no score
## above what perfect earlier rounds could have banked, no streak or
## lives combination a wrong answer or skip would have prevented, no
## hint state that could not have been bought, no unpaid debt after a
## natural finish, and idle lineage only in its canonical reset form.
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
    attempt_word = parse_nat(Commands.arg(words, 9))
    has_lineage = has_tier and attempt_word != 999999999
    attempt = if has_lineage { attempt_word } else { 0 }
    hints_word = parse_nat(Commands.arg(words, 10))
    debt_word = parse_nat(Commands.arg(words, 11))
    hints = if has_lineage { hints_word } else { hinted }
    debt = if has_lineage { debt_word } else { 0 }
    offset = if has_lineage { 12 } else if has_tier { 9 } else { 8 }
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
    effective = less(score, debt)
    goal = goal_for(tier)
    score_grain = if has_lineage { score % 10 == 0 } else { score % 5 == 0 }
    hint_state_ok = hints <= hint_cap and (!has_lineage or hints_word != 999999999) and (!has_lineage or debt_word != 999999999) and (hinted == 0 or hints >= 1) and (hinted == 0 or round_no >= 2) and (gmode != 1 or hints <= round_no) and (gmode != 1 or hinted == 1 or hints < round_no) and (!has_lineage or hints == 0 or gmode == 2 or gmode == 3 or debt >= hint_cost(tier, 0))
    playing_ok = gmode == 1 and lives >= 1 and lives <= 3 and score <= earned and streak < round_no and (streak + 1 == round_no or lives <= 2) and (!has_lineage or streak + 1 != round_no or score == earned) and (!has_lineage or hinted == 0 or score >= debt) and (has_lineage or hinted == 0 or score + 25 + tier * 5 <= earned)
    won_ok = gmode == 2 and round_no == challenge_rounds and lives >= 1 and lives <= 3 and effective >= goal and score <= 1650 and streak <= challenge_rounds and debt == 0 and (streak == challenge_rounds or lives <= 2) and (streak != 0 or score <= 1400) and (streak != challenge_rounds or score == 1650)
    lost_ok = gmode == 3 and debt == 0 and ((lives == 0 and streak == 0 and score <= earned) or (lives >= 1 and lives <= 3 and round_no == challenge_rounds and effective < goal and score <= 1650 and streak <= challenge_rounds and (streak == challenge_rounds or lives <= 2) and (streak != challenge_rounds or score == 1650)))
    forfeit_ok = gmode == 4 and lives == 0 and streak == 0 and score <= earned
    idle_ok = gmode == 0 and round_no == 0 and score == 0 and lives == 0 and streak == 0 and hinted == 0 and hints == 0
    valid = seed <= 100000000 and (gmode == 0 or seed >= 1) and (gmode == 0 or (round_no >= 1 and round_no <= challenge_rounds)) and hinted <= 1 and tier <= 5 and attempt <= 1000000 and debt <= 1650 and score_grain and hint_state_ok and (playing_ok or won_ok or lost_ok or forfeit_ok or idle_ok)
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no, attempt, tier)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { 0 }
            grade = grade_text(gmode == 2, effective, goal, lives, hints)
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won! GRADE: ${grade}  SCORE: ${effective.to_str()} / GOAL: ${goal.to_str()}. Type restart or next."
            } else if gmode == 4 {
                "Challenge restored: forfeited. GRADE: F  SCORE: ${effective.to_str()} / GOAL: ${goal.to_str()}. Hint debt ${debt.to_str()} carries on. Type restart or next."
            } else if gmode == 0 {
                "Challenge lineage restored (tier ${tier.to_str()}, attempt ${attempt.to_str()}, hint debt ${debt.to_str()}). Type challenge to play."
            } else {
                "Challenge restored: game over. GRADE: F  SCORE: ${effective.to_str()} / GOAL: ${goal.to_str()}. Type restart or next."
            }
            { ..base, gmode, score, lives, streak, round_no, seed, target, prompt, hinted: hinted == 1, tier, attempt, hints, debt, ok: Bool.True, message }
        }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))

## With no challenge and no lineage the snapshot is exactly the legacy
## form, so old snapshots restore unchanged and the default encode is
## byte-identical. A challenge (or idle lineage after reset) adds its
## numeric state ahead of the same legacy text; attempt/hints/debt
## words are appended only when one is nonzero or lineage is idle, so
## a first-attempt, hint-free challenge encodes exactly as before.
snapshot : Model -> Str
snapshot = |model| {
    lineage = model.seed != 0 or model.tier != 0 or model.attempt != 0 or model.debt != 0
    if model.gmode == 0 and !lineage {
        legacy_snapshot(model)
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        base_state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted} ${model.tier.to_str()}"
        state = if model.gmode == 0 or model.attempt != 0 or model.hints != 0 or model.debt != 0 {
            "${base_state} ${model.attempt.to_str()} ${model.hints.to_str()} ${model.debt.to_str()}"
        } else {
            base_state
        }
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
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: [next] [quit] [help]")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "SCORE: 0 / GOAL: 600 (banked 0, hint debt 0, hints 0/3)  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("guess ", update(init(0), 1, "challenge 1").target.to_str())).round_no == 2
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())).score == 100
expect update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint").debt == 25 and update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint").score == 100
expect update(update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint"), 1, "hint").debt == 25
expect !update(update(init(0), 1, "challenge 1"), 1, "hint").ok and update(update(init(0), 1, "challenge 1"), 1, "hint").hinted == Bool.False
expect update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next").round_no == 3
expect List.fold([1, 2, 3], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).gmode == 3 and List.fold([1, 2, 3], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).lives == 0
expect challenge_play_perfect(1).gmode == 2 and challenge_play_perfect(1).score == 1650 and challenge_play_perfect(1).streak == 9
expect update(challenge_play_perfect(1), 1, "next").seed == 2 and update(challenge_play_perfect(1), 1, "next").gmode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 1 and update(challenge_play_perfect(1), 1, "restart").round_no == 1
expect update(update(init(0), 1, "challenge 1"), 1, "answer 999999").lives == 2
expect Str.contains(view(update(update(update(init(0), 1, "challenge 1"), 1, "answer 999999"), 1, "answer 999999")), "DANGER: 1 life left")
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

## Buttons render verbatim (lowercase) per state and every label
## works exactly as typed from deck, text box or Quake terminal; the
## hint button appears only when a hint can actually be bought or
## re-read.
expect Str.contains(view(init(0)), "Buttons: [challenge] [example] [reset] [help]") and Str.contains(view(challenge_play_perfect(1)), "Buttons: [next] [restart] [challenge] [example] [reset] [help]")
expect update(init(0), 1, "Challenge").gmode == 1 and update(init(0), 1, "EXAMPLE") == example(init(0)) and update(init(0), 1, "Help").ok
expect update(update(init(0), 1, "challenge 1"), 1, "HELP").gmode == 1 and update(update(init(0), 1, "challenge 1"), 1, "quit").gmode == 4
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
expect run(["salary 80000 biweekly", "challenge 1", "quit"]).gmode == 4 and run(["salary 80000 biweekly", "challenge 1", "quit", "restart"]).basis == 1 and run(["salary 80000 biweekly", "challenge 1", "quit", "restart"]).lives == 3
# Winning escalates the goal on next; a natural loss at tier 0 stays.
expect Str.contains(view(update(challenge_play_perfect(1), 1, "next")), "GOAL: 750") and update(challenge_play_perfect(1), 1, "challenge").tier == 1
expect {
    lost = update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 999999"), 1, "answer 999999"), 1, "answer 999999")
    lost.gmode == 3 and update(lost, 1, "next").tier == 0 and Str.contains(view(update(lost, 1, "next")), "GOAL: 600")
}
expect {
    m = update(challenge_play_perfect(1), 1, "next")
    answered = update(m, 1, Str.concat("answer ", m.target.to_str()))
    update(answered, 1, "hint").debt == 30 and effective_score(update(answered, 1, "hint")) == 70
}
# Forged snapshots cannot mint a win or unearned points; the tier
# round-trips and the pre-tier snapshot form still restores above.
expect restore("challenge-state 1 1 1650 3 9 2 0 0") == init(0) and restore("challenge-state 1 9 100 3 9 2 0 0") == init(0) and restore("challenge-state 1 2 1650 3 1 1 0 0") == init(0)
expect restore(snapshot(update(challenge_play_perfect(1), 1, "next"))).tier == 1 and restore(snapshot(update(challenge_play_perfect(1), 1, "next"))).seed == 2
# Reset keeps the pay setup; reset all clears it (lineage kept).
expect run(["salary 80000 biweekly", "withhold 22", "reset"]).basis == 1 and run(["salary 80000 biweekly", "withhold 22", "reset"]).rates == [{ name: "combined", pct: 2200 }] and run(["salary 80000 biweekly", "reset all"]).basis == 0

## Second pass: attempt salt, hint debt, grades, ERROR junk, lineage.

## Answer every remaining round exactly, through the public commands.
play_out : Model -> Model
play_out = |start| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], start, |model, _round| if model.gmode == 1 { update(model, 1, "answer ${perfect_answer(model)}") } else { model })

# The host seed seeds the first challenge; init(0) is legacy seed 1.
expect update(init(42), 1, "challenge").seed == 42 and update(init(42), 1, "challenge").attempt == 0 and update(init(0), 1, "challenge").seed == 1
expect restore(snapshot(init(42))).seed == 42 and snapshot(init(0)) == ""
# Restart/next/explicit-seed all salt the attempt: revealed questions
# cannot be replayed, however the new game is reached.
expect {
    restarted = update(challenge_play_perfect(1), 1, "restart")
    restarted.attempt == 1 and restarted.seed == 1 and restarted.prompt != update(init(0), 1, "challenge 1").prompt
}
expect {
    quit_game = update(update(init(0), 1, "challenge 1"), 1, "quit")
    update(quit_game, 1, "restart").attempt == 1 and update(quit_game, 1, "challenge 1").attempt == 1 and update(quit_game, 1, "challenge 1").prompt != update(init(0), 1, "challenge 1").prompt and update(quit_game, 1, "next").seed == 2 and update(quit_game, 1, "next").attempt == 1
}
expect update(restore("challenge-state 100000000 9 1650 3 9 2 0 0"), 1, "next").seed == 1 and update(restore("challenge-state 100000000 9 1650 3 9 2 0 0"), 1, "next").tier == 1
# Reset/reset all are locked mid-game and never launder tier/attempt.
expect {
    playing = update(init(0), 1, "challenge 1")
    locked_all = update(playing, 1, "reset all")
    !locked_all.ok and locked_all.gmode == 1 and locked_all.target == playing.target and locked_all.lives == 3
}
expect {
    escalated = update(challenge_play_perfect(1), 1, "next")
    reset_game = update(update(escalated, 1, "quit"), 1, "reset")
    reset_game.gmode == 0 and reset_game.tier == 1 and reset_game.attempt == 1 and update(reset_game, 1, "challenge").tier == 1 and update(reset_game, 1, "challenge").attempt == 2
}
# Hints cap at 3 with escalating debt; re-reads are free (above).
expect {
    g1 = update(update(init(0), 1, "challenge 1"), 1, "answer ${update(init(0), 1, "challenge 1").target.to_str()}")
    h1 = update(g1, 1, "hint")
    g2 = update(h1, 1, "answer ${h1.target.to_str()}")
    h2 = update(g2, 1, "hint")
    g3 = update(h2, 1, "answer ${h2.target.to_str()}")
    h3 = update(g3, 1, "hint")
    g4 = update(h3, 1, "answer ${h3.target.to_str()}")
    capped = update(g4, 1, "hint")
    h1.debt == 25 and h2.debt == 60 and h3.debt == 105 and h3.hints == 3 and !capped.ok and capped.debt == 105 and capped.hints == 3 and Str.starts_with(capped.message, "ERROR:")
}
# Hint debt survives quit, restart, reset, example and restore; a
# natural finish settles it and the hint caps the grade at A.
expect {
    a1 = update(update(init(0), 1, "challenge 1"), 1, "answer ${update(init(0), 1, "challenge 1").target.to_str()}")
    hinted_game = update(a1, 1, "hint")
    quit_hinted = update(hinted_game, 1, "quit")
    quit_hinted.gmode == 4 and quit_hinted.debt == 25 and update(quit_hinted, 1, "restart").debt == 25 and update(quit_hinted, 1, "reset").debt == 25 and update(update(quit_hinted, 1, "reset"), 1, "challenge").debt == 25 and update(quit_hinted, 1, "example").debt == 25 and update(quit_hinted, 1, "example").basis == 1 and restore(snapshot(quit_hinted)).debt == 25 and restore(snapshot(quit_hinted)).hints == 1 and restore(snapshot(quit_hinted)).gmode == 4
}
expect {
    b1 = update(update(init(0), 1, "challenge 1"), 1, "answer ${update(init(0), 1, "challenge 1").target.to_str()}")
    finished = play_out(update(b1, 1, "hint"))
    finished.gmode == 2 and finished.score == 1650 and finished.debt == 0 and finished.hints == 1 and Str.contains(view(finished), "GRADE: A")
}
# A natural loss eases the tier and settles debt; a quit does neither.
expect {
    tier_one = update(challenge_play_perfect(1), 1, "next")
    c1 = update(tier_one, 1, "answer ${tier_one.target.to_str()}")
    c2 = update(c1, 1, "hint")
    lost_game = update(update(update(c2, 1, "answer 999999"), 1, "answer 999999"), 1, "answer 999999")
    lost_game.gmode == 3 and lost_game.debt == 0 and update(lost_game, 1, "next").tier == 0 and update(lost_game, 1, "restart").tier == 0 and Str.contains(view(lost_game), "GRADE: F")
}
expect {
    tier_one_quit = update(update(challenge_play_perfect(1), 1, "next"), 1, "quit")
    update(tier_one_quit, 1, "next").tier == 1 and update(tier_one_quit, 1, "restart").tier == 1 and update(tier_one_quit, 1, "challenge").tier == 1
}
# Grades: S for the perfect run, F for loss/quit, D-C-B by margin,
# hint caps, loss always F.
expect Str.contains(view(challenge_play_perfect(1)), "GRADE: S") and grade_text(Bool.True, 600, 600, 1, 0) == "D" and grade_text(Bool.True, 650, 600, 2, 0) == "C" and grade_text(Bool.True, 750, 600, 2, 0) == "B" and grade_text(Bool.True, 1650, 600, 3, 2) == "B" and grade_text(Bool.False, 1650, 600, 3, 0) == "F"
# Finishing round 9 below goal is a natural loss, grade F.
expect {
    last_round = restore("challenge-state 1 9 300 2 1 1 0 0 0 0 0")
    below_goal = update(last_round, 1, "next")
    last_round.gmode == 1 and below_goal.gmode == 3 and below_goal.debt == 0 and Str.contains(view(below_goal), "GRADE: F")
}
# Tier 2 questions are wider but still exact: perfect play wins.
expect {
    tier_two = restore("challenge-state 5 1 0 3 0 1 0 2 0 0 0")
    tier_two_done = play_out(tier_two)
    tier_two_done.gmode == 2 and tier_two_done.score == 1650 and tier_two_done.tier == 2 and Str.contains(view(tier_two_done), "GRADE: S")
}
# Junk and wrong arity: loud ERROR, zero game-state change.
expect {
    d1 = update(update(init(0), 1, "challenge 1"), 1, "answer ${update(init(0), 1, "challenge 1").target.to_str()}")
    junked = List.fold(["bogus", "answer 1 2", "hint extra", "next extra", "quit extra", "restart extra", "help extra", "example extra", "reset junk", "challenge 1 2", "salary 1 2 3 4"], d1, |model, command| update(model, 1, command))
    !junked.ok and Str.starts_with(junked.message, "ERROR:") and junked.score == d1.score and junked.lives == d1.lives and junked.round_no == d1.round_no and junked.target == d1.target and junked.debt == d1.debt
}
expect {
    pay_setup = run(["salary 80000 biweekly", "withhold 22"])
    junk_pay = update(pay_setup, 1, "salary 80000 daily")
    !junk_pay.ok and Str.starts_with(junk_pay.message, "ERROR:") and junk_pay.amount == pay_setup.amount and junk_pay.rates == pay_setup.rates
}
# Every button label works exactly as typed in its state, and the
# hint button appears once a hint is buyable.
expect update(init(0), 1, "challenge").gmode == 1 and update(init(0), 1, "example").basis == 1 and update(init(0), 1, "reset").ok and update(init(0), 1, "help").ok
expect {
    e1 = update(update(init(0), 1, "challenge 1"), 1, "answer ${update(init(0), 1, "challenge 1").target.to_str()}")
    Str.contains(view(e1), "Buttons: [hint] [next] [quit] [help]") and update(e1, 1, "hint").ok and update(e1, 1, "next").round_no == 3 and update(e1, 1, "quit").gmode == 4 and update(e1, 1, "help").gmode == 1
}
expect update(challenge_play_perfect(1), 1, "next").gmode == 1 and update(challenge_play_perfect(1), 1, "restart").gmode == 1 and update(challenge_play_perfect(1), 1, "challenge").gmode == 1 and update(challenge_play_perfect(1), 1, "example").basis == 1 and update(challenge_play_perfect(1), 1, "reset").gmode == 0 and update(challenge_play_perfect(1), 1, "help").ok
# Forged snapshots: unreachable hint/streak/lives/debt states reject;
# idle lineage round-trips byte-identically.
expect restore("challenge-state 1 1 0 3 0 1 1 0 0 1 25") == init(0) and restore("challenge-state 1 9 1650 0 9 3 0 0 0 0 0") == init(0) and restore("challenge-state 1 9 1650 3 0 2 0 0 0 0 0") == init(0)
expect restore("challenge-state 1 3 100 3 2 1 0 0 0 0 0") == init(0) and restore("challenge-state 1 3 210 3 1 1 0 0 0 0 0") == init(0) and restore("challenge-state 1 9 1650 3 9 2 0 0 0 1 25") == init(0)
expect restore("challenge-state 7 0 0 0 0 0 0 2 3 0 40").tier == 2 and restore("challenge-state 7 0 0 0 0 0 0 2 3 0 40").attempt == 3 and restore("challenge-state 7 0 0 0 0 0 0 2 3 0 40").debt == 40 and snapshot(restore("challenge-state 7 0 0 0 0 0 0 2 3 0 40")) == "challenge-state 7 0 0 0 0 0 0 2 3 0 40"
expect update(challenge_play_perfect(1), 1, "reset").tier == 1 and update(update(challenge_play_perfect(1), 1, "reset"), 1, "challenge").tier == 1 and update(challenge_play_perfect(1), 1, "reset all").tier == 1
