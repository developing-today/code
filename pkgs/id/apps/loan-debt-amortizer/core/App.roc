import kit.Commands
import kit.Panel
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

## One challenge level: clear `balance` within `deadline` months and
## `cap` cents of interest, paying at most `budget` a month. `score`
## is this level's points; `banked` is points locked in by past wins.
GameStatus : [Playing, Won, Lost]

Prev : { balance : U64, month : U64, interest : U64, paid : U64, score : U64, banked : U64, status : GameStatus }

Game : { level : U64, balance : U64, rate : U64, budget : U64, deadline : U64, cap : U64, month : U64, interest : U64, paid : U64, score : U64, banked : U64, status : GameStatus, hints : U64, retries : U64, history : List(Prev) }

Model : { loan : [NoLoan, Loan(Loan)], debts : List(Debt), budget : U64, start : [Unset, From(U64)], showing : [Schedule, Payoff, Challenge], game : [NoGame, Game(Game)], seed : U64, message : Str, ok : Bool }

## The result of paying the debts down in one order.
Plan : { months : U64, interest : U64, order : List(Str), finished : Bool }

title = "Loan & Debt Amortizer"
app_id = "loan-debt-amortizer"
help = "Enter loan <amount> <APR%> <months> for a payment and schedule, like loan 1000 12% 12. For several debts, enter debt <name> <balance> <APR%> <minimum> for each and budget <monthly amount>; debts compares avalanche (highest APR first) with snowball (smallest balance first). Also: drop <name>, start <YYYY-MM> for dates, schedule to go back to the loan. Game: challenge starts or resumes a level; pay <amount> (or pay max) each month to clear the debt before the deadline and interest cap; paying more than the amount needed to clear in time costs 2 points per $1 over, so pay max wins fast but grades poorly; hint costs 50 points the first time and 100 the second (at most two a level, never refunded by undo, restart or retry) and names that needed amount, undo takes back a month for 25 points, restart retries the level for 50 points a retry, next after a win raises the level. The calculator is locked while a level is in play or lost awaiting its retry so it cannot work the payment out for you. Reset clears the calculator and challenge and rotates the seed; restart keeps your setup and banked score."

## The declared button row the player deck drives; each label is a
## verbatim command the parser accepts, and only commands that can
## act in the current state are declared (no dead buttons).
buttons_for : Model -> Str
buttons_for = |model| match model.game {
    NoGame => "Buttons: [challenge] [example] [help] [reset]"
    Game(game) => match game.status {
        Playing => {
            hint_part = if game.hints < 2 and game.score >= hint_cost(game) { " [hint]" } else { "" }
            undo_part = if List.is_empty(game.history) { "" } else { " [undo]" }
            "Buttons: [pay max]${hint_part}${undo_part} [restart] [help]"
        }
        Won => "Buttons: [next] [reset] [help]"
        Lost => {
            undo_part = if List.is_empty(game.history) { "" } else { " [undo]" }
            "Buttons: [challenge]${undo_part} [reset] [help]"
        }
    }
}

## What the next hint costs: 50, then 100; a third is refused.
hint_cost : Game -> U64
hint_cost = |game| if game.hints == 0 { 50 } else { 100 }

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
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat([buttons_for(model)], panel_lines(model)), message: model.message, ok: model.ok }

## The calculator/challenge lines, with the live score kept on screen
## while the player looks at the calculator mid-level.
panel_lines : Model -> List(Str)
panel_lines = |model| match model.game {
    Game(game) if model.showing != Challenge => List.concat([score_line(game)], lines(model))
    _ => lines(model)
}

score_line : Game -> Str
score_line = |game| "Challenge level ${game.level.to_str()}: score ${game.score.to_str()} (grade ${grade_of(game)}), banked ${game.banked.to_str()}, balance ${money(game.balance)}"

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |seed| { loan: NoLoan, debts: [], budget: 0, start: Unset, showing: Schedule, game: NoGame, seed: seed % 1000000, message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| if junk_kit_word(raw) {
    Commands.fail(model, "help, example and reset take no extra words. Enter one on its own. Nothing changed.")
} else match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 512 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one command at a time.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => reset_state(model)
    Example => example_state(model)
    Submit(words) => apply(model, words)
}

## The calculator example, keeping any won challenge and its banked
## score; refused while a level is in play or lost awaiting its
## retry, when it would be an oracle for the retry (oracle leak).
example_state : Model -> Model
example_state = |model| match model.game {
    Game(game) if game.status != Won => Commands.fail(model, "The example is locked while level ${game.level.to_str()} is in play or awaiting its retry, so it cannot work the payment out for you. Win the level first; nothing changed.")
    _ => {
        shown = List.fold(
            [["debt", "card", "5000", "24.99%", "150"], ["debt", "loan", "1200", "7%", "60"], ["debt", "store", "800", "19.99%", "35"], ["budget", "600"], ["loan", "1000", "12%", "12"]],
            init(model.seed),
            apply,
        )
        { ..shown, game: model.game, seed: model.seed }
    }
}

## Reset clears the calculator, the challenge and its banked score,
## and rotates the seed so the next challenge is a different
## variant (restart is the do-over that preserves the setup).
reset_state : Model -> Model
reset_state = |model| {
    fresh = init(model.seed + 1)
    { ..fresh, message: "Reset: calculator and challenge cleared, seed rotated. Enter challenge for a new level 1, or example for the sample debts." }
}

## ASCII-lowercased text, so button labels and typed commands match
## whatever case the deck or terminal sends ("Challenge", "PAY max").
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Whether the raw line is a kit-intercepted word (help, example,
## reset) with extra words after it. The kit may normalise such a
## line to the bare command before `apply` can refuse the extra
## words, so `update` refuses it first: junk must never reset a
## banked score or load the example over a level.
junk_kit_word : Str -> Bool
junk_kit_word = |raw| {
    spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(lower_ascii(raw)), |b| if b == 9 { 32 } else { b }))
    words = List.keep_if(Str.split_on(spaced, " "), |word| word != "")
    List.len(words) > 1 and List.contains(["help", "example", "reset"], List.first(words) ?? "")
}

## Word aliases for the game commands, canonicalised before dispatch so
## buttons, keyboard words and synonyms all reach the same handler.
alias_of : Str -> Str
alias_of = |raw_word| {
    word = lower_ascii(raw_word)
    if word == "play" or word == "game" or word == "retry" {
        "challenge"
    } else if word == "tip" {
        "hint"
    } else if word == "back" {
        "undo"
    } else if word == "next-level" or word == "advance" {
        "next"
    } else if word == "payment" {
        "pay"
    } else {
        word
    }
}

canonical : List(Str) -> List(Str)
canonical = |words| match List.first(words) {
    Ok(head) => List.concat([alias_of(head)], List.drop_first(words, 1))
    Err(_) => words
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    typed = canonical(words)
    head = List.first(typed) ?? ""
    count = List.len(typed)
    if count == 0 {
        Commands.fail(model, "Enter a command, like challenge, pay max, or loan 1000 12% 12. Nothing changed.")
    } else if !List.contains(["loan", "debt", "drop", "budget", "start", "schedule", "debts", "challenge", "pay", "hint", "undo", "next", "restart", "example", "help", "reset"], head) {
        Commands.fail(model, "'${head}' is not a command. Try challenge, pay max, hint, undo, next, restart, loan, debt, budget, schedule, debts, example, reset, or help. Nothing changed.")
    } else if count > 1 and List.contains(["challenge", "hint", "undo", "next", "restart", "schedule", "debts", "help", "reset", "example"], head) {
        Commands.fail(model, "${head} takes no extra words. Enter ${head} on its own. Nothing changed, and no points were spent.")
    } else if (head == "loan" and count != 4) or (head == "debt" and count != 5) or ((head == "drop" or head == "budget" or head == "start") and count != 2) {
        Commands.fail(model, "Use loan <amount> <APR%> <months>, debt <name> <balance> <APR%> <minimum>, drop <name>, budget <amount>, or start <YYYY-MM>. Nothing changed.")
    } else if calculator_locked(model) and List.contains(["loan", "debt", "drop", "budget", "schedule", "debts", "example"], head) {
        Commands.fail(model, "The calculator is locked while a level is in play or awaiting its retry, so it cannot work the payment out for you. Pay, hint, undo or restart; win the level to use ${head} again. Nothing changed.")
    } else {
        apply_words(model, typed)
    }
}

## While a level is in play, or lost awaiting a retry of the same
## level, the calculator (and its schedule and payoff views) would
## be a free oracle for the hint's answer: losing on purpose must
## not unlock the exact clearing payment for the retry.
calculator_locked : Model -> Bool
calculator_locked = |model| match model.game {
    Game(game) => game.status != Won
    NoGame => Bool.False
}

apply_words : Model, List(Str) -> Model
apply_words = |model, words| match words {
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
        Ok(budget) => {
            if budget == 0 {
                Commands.fail(model, "Give a monthly budget above $0, like budget 600.")
            } else {
                Commands.succeed({ ..model, budget, showing: Payoff }, "Budget ${money(budget)} a month for all debts together.")
            }
        }
    }
    ["start", "none"] => Commands.succeed({ ..model, start: Unset }, "Schedules count months without dates.")
    ["start", text] if lower_ascii(text) == "none" => Commands.succeed({ ..model, start: Unset }, "Schedules count months without dates.")
    ["start", text] => match month_of(text) {
        Ok(month) => Commands.succeed({ ..model, start: From(month) }, "The first payment is in ${month_label(month)}.")
        Err(_) => Commands.fail(model, "Give start a month as YYYY-MM, like start 2027-01, or start none.")
    }
    ["schedule"] => match model.loan {
        NoLoan => Commands.fail(model, "There is no loan yet. Enter one like loan 1000 12% 12.")
        Loan(_) => Commands.succeed({ ..model, showing: Schedule }, "Showing the loan schedule.")
    }
    ["debts"] => Commands.succeed({ ..model, showing: Payoff }, "Showing the debt payoff comparison.")
    ["challenge"] => start_challenge(model)
    ["pay", amount] => pay_challenge(model, amount)
    ["pay"] => Commands.fail(model, "Pay how much? Like pay 150, or pay max for the whole monthly budget.")
    ["pay", _, _] => Commands.fail(model, "Pay one amount a month, like pay 150 or pay max. Nothing changed.")
    ["hint"] => hint_challenge(model)
    ["undo"] => undo_challenge(model)
    ["next"] => next_challenge(model)
    ["restart"] => restart_challenge(model)
    ["example"] => example_state(model)
    ["help"] => { ..model, ok: Bool.True, message: help }
    ["reset"] => reset_state(model)
    _ => Commands.fail(model, "That command did not parse. Enter help for the commands; nothing changed.")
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
    Challenge => match model.game {
        NoGame => ["No challenge yet. Enter challenge to start level 1."]
        Game(game) => challenge_lines(game)
    }
    Schedule => match model.loan {
        NoLoan => []
        Loan(loan) => loan_lines(model, loan)
    }
}

challenge_lines : Game -> List(Str)
challenge_lines = |game| [
    "CHALLENGE level ${game.level.to_str()}  Score ${game.score.to_str()}  Grade ${grade_of(game)}  Banked ${game.banked.to_str()}  Total ${total_of(game).to_str()}",
    "GOAL: debt-free in ${plural(game.deadline, "month")}, interest at most ${money(game.cap)}; pay up to ${money(game.budget)} a month",
    "DANGER: ${danger_text(game)}",
    "Balance ${money(game.balance)} at ${percent(game.rate)} APR; budget ${money(game.budget)} a month",
    "Month ${game.month.to_str()} of ${game.deadline.to_str()}; interest ${money(game.interest)} of ${money(game.cap)}; paid ${money(game.paid)}; hints used ${game.hints.to_str()} of 2",
    status_line(game),
    "pay <amount> or pay max each month (overpaying the needed amount costs points); hint -50 then -100 (2 max); undo -25; restart -50 a retry; next after a win",
]

## The score a level starts with, before deductions and bonuses.
start_score : U64 -> U64
start_score = |level| 1000 + (level - 1) * 100

## Letter grade for the live or final score, S down to F. A lost
## level is always F and an unstarted level has no grade yet (the
## starting score is not an earned S); the rest is the score as a share of the
## level's starting score (a win bonus can push it over 100%).
grade_of : Game -> Str
grade_of = |game| match game.status {
    Lost => "F"
    Playing if game.month == 0 => "-"
    _ => {
        share = game.score * 100 // start_score(game.level)
        if share >= 90 { "S" } else if share >= 80 { "A" } else if share >= 65 { "B" } else if share >= 50 { "C" } else if share >= 35 { "D" } else if share >= 20 { "E" } else { "F" }
    }
}

## Banked points plus the live level score while it is still in play.
total_of : Game -> U64
total_of = |game| match game.status {
    Playing => game.banked + game.score
    Won => game.banked
    Lost => game.banked
}

status_line : Game -> Str
status_line = |game| match game.status {
    Playing => "Playing: ${plural(game.deadline - game.month, "month")} left to clear ${money(game.balance)}.${danger_note(game)}"
    Won => "WON level ${game.level.to_str()}: score ${game.score.to_str()} banked. Enter next for level ${(game.level + 1).to_str()}."
    Lost => "LOST level ${game.level.to_str()}: enter restart to retry, or undo the last month."
}

## The smallest monthly payment that still clears the level in time.
needed_payment : Game -> U64
needed_payment = |game| payment_for({ principal: game.balance, rate: game.rate, months: game.deadline - game.month })

# --- Challenge game ---

## A level is seeded by its number and the session seed. Seed 0 is
## the original level at every level number; any other seed picks
## one of seven steps (seed 1 level 1 is step 1: $50 more owed, 1
## point more APR, $10 more budget and $5 more cap per step), and
## the step moves with the level so the same seed does not repeat
## the same offset, and reset rotates the seed. Each level owes
## $100 more at 3 points more APR (capped at 36%). From level 3
## the budget and the interest cap grow more slowly than the
## balance, so the share of the budget that must be paid rises
## every level; the starting score grows with the level so
## interest deductions and hints stay in reach. `hints` and
## `retries` carried into a retry or restart keep the hint cap and
## its cost, and the 50-points-a-retry cost, from being refunded
## by a do-over: the fresh score is docked what they cost (never
## below 100, so a much-retried level is still worth finishing).
variant_step : U64, U64 -> U64
variant_step = |seed, level| if seed == 0 { 0 } else { 1 + ((seed - 1) * 5 + (level - 1) * 3) % 7 }

hint_penalty : U64 -> U64
hint_penalty = |hints| if hints == 0 { 0 } else if hints == 1 { 50 } else { 150 }

## The score a fresh copy of a level starts with, after the hint
## and retry debt it carries in.
fresh_score : U64, U64, U64 -> U64
fresh_score = |level, hints, retries| start_score(level) - lesser(hint_penalty(hints) + retries * 50, start_score(level) - 100)

new_game : U64, U64, U64, U64, U64 -> Game
new_game = |level, banked, seed, hints, retries| {
    variant = variant_step(seed, level)
    {
        level,
        balance: 50000 + level * 10000 + variant * 5000,
        rate: lesser(9000 + level * 3000 + variant * 1000, 36000),
        budget: (if level <= 2 { 12500 + level * 2500 } else { 13100 + level * 2200 }) + variant * 1000,
        deadline: 6,
        cap: (if level <= 2 { 1500 + level * 1500 } else { 1700 + level * 1400 }) + variant * 500,
        month: 0,
        interest: 0,
        paid: 0,
        score: fresh_score(level, hints, retries),
        banked,
        status: Playing,
        hints,
        retries,
        history: [],
    }
}

challenge_intro : Game -> Str
challenge_intro = |game| "Level ${game.level.to_str()}: clear ${money(game.balance)} at ${percent(game.rate)} APR in ${plural(game.deadline, "month")}, interest at most ${money(game.cap)}. Pay up to ${money(game.budget)} a month; score ${game.score.to_str()}."

prev_of : Game -> Prev
prev_of = |game| { balance: game.balance, month: game.month, interest: game.interest, paid: game.paid, score: game.score, banked: game.banked, status: game.status }

## Challenge starts level 1, retries a lost level, resumes a level in
## progress (pressing it mid-level never throws the level away; that
## is restart's job), and after a win moves up instead of letting the
## same level be farmed.
start_challenge : Model -> Model
start_challenge = |model| match model.game {
    NoGame => {
        game = new_game(1, 0, model.seed, 0, 0)
        Commands.succeed({ ..model, game: Game(game), showing: Challenge }, challenge_intro(game))
    }
    Game(game) => match game.status {
        Won => advance(model, game)
        Lost => {
            retry = new_game(game.level, game.banked, model.seed, game.hints, game.retries + 1)
            Commands.succeed({ ..model, game: Game(retry), showing: Challenge }, "Retry (-50). ${challenge_intro(retry)}")
        }
        Playing => Commands.succeed({ ..model, showing: Challenge }, "Back to level ${game.level.to_str()}: balance ${money(game.balance)}, score ${game.score.to_str()}, month ${game.month.to_str()} of ${game.deadline.to_str()}. Enter restart to start this level over.")
    }
}

## Restart is the deliberate do-over: a fresh copy of the level in
## progress or just lost, keeping banked points, at 50 points a
## retry (cumulative, like the hint debt) so probing a level and
## restarting it is never free. A won level cannot be restarted
## and re-banked; next moves up.
restart_challenge : Model -> Model
restart_challenge = |model| match model.game {
    NoGame => start_challenge(model)
    Game(game) => match game.status {
        Won => Commands.fail(model, "Level ${game.level.to_str()} is already won and banked. Enter next for level ${(game.level + 1).to_str()}.")
        _ => {
            fresh = new_game(game.level, game.banked, model.seed, game.hints, game.retries + 1)
            Commands.succeed({ ..model, game: Game(fresh), showing: Challenge }, "Restarted (-50). ${challenge_intro(fresh)}")
        }
    }
}

advance : Model, Game -> Model
advance = |model, game| {
    next_game = new_game(game.level + 1, game.banked, model.seed, 0, 0)
    Commands.succeed({ ..model, game: Game(next_game), showing: Challenge }, "Banked ${game.banked.to_str()}. ${challenge_intro(next_game)}")
}

next_challenge : Model -> Model
next_challenge = |model| match model.game {
    NoGame => Commands.fail(model, "No challenge yet. Enter challenge to start level 1.")
    Game(game) => match game.status {
        Won => advance(model, game)
        Playing => Commands.fail(model, "Win level ${game.level.to_str()} first: ${money(game.balance)} still owed in month ${game.month.to_str()} of ${game.deadline.to_str()}.")
        Lost => Commands.fail(model, "Level ${game.level.to_str()} was lost. Enter challenge to retry it, or undo the last month.")
    }
}

pay_challenge : Model, Str -> Model
pay_challenge = |model, amount_text| match model.game {
    NoGame => Commands.fail(model, "No challenge yet. Enter challenge to start level 1, then pay each month.")
    Game(game) => match game.status {
        Won => Commands.fail(model, "Level ${game.level.to_str()} is already won. Enter next for level ${(game.level + 1).to_str()}.")
        Lost => Commands.fail(model, "Level ${game.level.to_str()} is lost. Enter challenge to retry it, or undo the last month.")
        Playing => {
            amount_result = if lower_ascii(amount_text) == "max" or lower_ascii(amount_text) == "full" { Ok(game.budget) } else { money_of(amount_text) }
            match amount_result {
                Err(e) => Commands.fail(model, e)
                Ok(amount) => {
                    if amount == 0 {
                        Commands.fail(model, "Pay above $0; a month of interest is coming either way.")
                    } else if amount > game.budget {
                        Commands.fail(model, "Your budget is ${money(game.budget)} a month; pay at most that, or pay max.")
                    } else {
                        settle_month(model, game, amount)
                    }
                }
            }
        }
    }
}

## One month passes: interest accrues, the payment lands (capped at
## what is owed), score drops for the month, its interest, and any
## overpayment past the amount needed to clear in time (2 points
## per $1 over, so paying the full budget every month wins fast
## but grades poorly and the hint's needed amount is worth buying),
## and the level is judged: cap broken, debt cleared, deadline
## hit, or a balance even the full budget can no longer clear in
## time. A win bonuses months to spare and interest cap to spare.
settle_month : Model, Game, U64 -> Model
settle_month = |model, game, amount| {
    charge = interest_on(game.balance, game.rate)
    owed = game.balance + charge
    paid_now = lesser(amount, owed)
    balance = owed - paid_now
    month = game.month + 1
    interest = game.interest + charge
    overpaid = if paid_now > needed_payment(game) { paid_now - needed_payment(game) } else { 0 }
    deduction = 25 + charge // 20 + overpaid // 50
    score = if game.score > deduction { game.score - deduction } else { 0 }
    settled = { ..game, balance, month, interest, paid: game.paid + paid_now, score, history: List.concat([prev_of(game)], game.history) }
    if interest > game.cap {
        Commands.fail({ ..model, game: Game({ ..settled, score: 0, status: Lost }), showing: Challenge }, "LOSE: interest ${money(interest)} broke the ${money(game.cap)} cap in month ${month.to_str()}. Enter challenge to retry level ${game.level.to_str()}, or undo. Grade F.")
    } else if balance == 0 {
        bonus = (game.deadline - month) * 50 + (game.cap - interest) // 5
        final = score + bonus
        won = { ..settled, score: final, banked: game.banked + final, status: Won }
        Commands.succeed({ ..model, game: Game(won), showing: Challenge }, "WIN! Debt-free in ${plural(month, "month")}, interest ${money(interest)}. Score ${final.to_str()} (grade ${grade_of(won)}) banked; total ${won.banked.to_str()}. Enter next for level ${(game.level + 1).to_str()}.")
    } else if month >= game.deadline {
        Commands.fail({ ..model, game: Game({ ..settled, score: 0, status: Lost }), showing: Challenge }, "LOSE: ${money(balance)} left after ${plural(month, "month")}. Enter challenge to retry level ${game.level.to_str()}, or undo. Grade F.")
    } else if !clears(balance, game.rate, game.deadline - month, game.budget) {
        Commands.fail({ ..model, game: Game({ ..settled, score: 0, status: Lost }), showing: Challenge }, "LOSE: ${money(balance)} cannot clear in ${plural(game.deadline - month, "month")} on ${money(game.budget)} a month. Enter challenge to retry level ${game.level.to_str()}, or undo. Grade F.")
    } else {
        Commands.succeed({ ..model, game: Game(settled), showing: Challenge }, "Month ${month.to_str()}: interest ${money(charge)}, paid ${money(paid_now)}, balance ${money(balance)}. Score ${score.to_str()}.${danger_note(settled)}")
    }
}

## Last-chance and danger warnings while the level is still
## winnable. They never name the exact clearing payment: that is
## what a paid hint sells, so the warning only says how close the
## edge is.
danger_text : Game -> Str
danger_text = |game| match game.status {
    Won => "none, the level is won."
    Lost => "the level is lost; retry it or undo the last month."
    Playing => {
        remaining = game.deadline - game.month
        needed = needed_payment(game)
        if remaining == 1 {
            "LAST CHANCE: one month left, so pay max next month or lose."
        } else if needed * 20 >= game.budget * 17 {
            "you must now pay close to the full ${money(game.budget)} budget every month."
        } else if game.interest * 5 >= game.cap * 3 {
            "interest ${money(game.interest)} is near the ${money(game.cap)} cap."
        } else {
            "none yet; interest ${money(game.interest)} of the ${money(game.cap)} cap, ${plural(remaining, "month")} left."
        }
    }
}

danger_note : Game -> Str
danger_note = |game| {
    remaining = game.deadline - game.month
    needed = needed_payment(game)
    if remaining == 1 {
        " LAST CHANCE: pay max next month or lose."
    } else if needed * 20 >= game.budget * 17 {
        " DANGER: you must now pay close to the full ${money(game.budget)} budget every month."
    } else if game.interest * 5 >= game.cap * 3 {
        " DANGER: interest ${money(game.interest)} is near the ${money(game.cap)} cap."
    } else {
        ""
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| match model.game {
    NoGame => Commands.fail(model, "No challenge yet. Enter challenge to start level 1.")
    Game(game) => match game.status {
        Won => Commands.fail(model, "Level ${game.level.to_str()} is already won. Enter next for level ${(game.level + 1).to_str()}.")
        Lost => Commands.fail(model, "Level ${game.level.to_str()} is lost. Enter challenge to retry it, or undo the last month.")
        Playing => {
            cost = hint_cost(game)
            if game.hints >= 2 {
                Commands.fail(model, "No hints left this level: two is the cap, and undo, restart and retry do not refund them. Nothing changed.")
            } else if game.score < cost {
                Commands.fail(model, "A hint costs ${cost.to_str()} points; your score is ${game.score.to_str()}. Nothing changed.")
            } else {
                # The undo entry keeps the deduction, and the hint
                # count lives outside the history, so hint-then-undo
                # cannot make the hint free or restore the cap.
                hinted = { ..game, score: game.score - cost, hints: game.hints + 1, history: List.concat([{ ..prev_of(game), score: game.score - cost }], game.history) }
                Commands.succeed({ ..model, game: Game(hinted), showing: Challenge }, "Hint (-${cost.to_str()}, score ${hinted.score.to_str()}, ${(2 - hinted.hints).to_str()} left): pay at least ${money(needed_payment(game))} a month for ${plural(game.deadline - game.month, "month")} to clear it; paying more clears sooner but costs 2 points per $1 over that amount.")
            }
        }
    }
}

undo_challenge : Model -> Model
undo_challenge = |model| match model.game {
    NoGame => Commands.fail(model, "Nothing to undo. Enter challenge to start level 1.")
    Game(game) if game.status == Won => Commands.fail(model, "Level ${game.level.to_str()} is won and its score is banked; undo cannot un-bank it for a replay. Enter next for level ${(game.level + 1).to_str()}.")
    Game(game) => match List.first(game.history) {
        Err(_) => Commands.fail(model, "Nothing to undo yet this level.")
        Ok(prev) => {
            # Undo is not a free probe: each one costs 25 points on
            # top of whatever the restored entry already carries
            # (including a hint deduction), so pay-see-undo cycles
            # and undoing a loss both leave a mark on the score.
            restored_score = if prev.score > 25 { prev.score - 25 } else { 0 }
            restored = { ..game, balance: prev.balance, month: prev.month, interest: prev.interest, paid: prev.paid, score: restored_score, banked: prev.banked, status: prev.status, history: List.drop_first(game.history, 1) }
            Commands.succeed({ ..model, game: Game(restored), showing: Challenge }, "Undone (-25). Month ${prev.month.to_str()}, balance ${money(prev.balance)}, score ${restored_score.to_str()}.")
        }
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
        Challenge => "view challenge"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    debt_lines = List.map(model.debts, |d| "debt ${d.name} ${d.balance.to_str()} ${d.rate.to_str()} ${d.minimum.to_str()}")
    # No game line while no challenge has started, so snapshots written
    # before the game existed restore and re-save byte for byte.
    game_lines = match model.game {
        NoGame => []
        Game(game) => List.concat([game_snapshot_line(game)], List.map(game.history, prev_snapshot_line))
    }
    # Additive lines, emitted only when non-default, so snapshots
    # written before the seed and hint cap existed restore and
    # re-save byte for byte.
    seed_lines = if model.seed == 0 { [] } else { ["seed ${model.seed.to_str()}"] }
    hint_lines = match model.game {
        Game(game) if game.hints > 0 => ["hints ${game.hints.to_str()}"]
        _ => []
    }
    retry_lines = match model.game {
        Game(game) if game.retries > 0 => ["retries ${game.retries.to_str()}"]
        _ => []
    }
    Str.join_with(List.concat(List.concat(List.concat(["loan-debt-amortizer 1", loan_line, "budget ${model.budget.to_str()}", start_line, showing_line, ok_line, "message ${model.message}"], debt_lines), game_lines), List.concat(List.concat(seed_lines, hint_lines), retry_lines)), "\n")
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
            showing = if showing_line == "view schedule" { Ok(Schedule) } else if showing_line == "view debts" { Ok(Payoff) } else if showing_line == "view challenge" { Ok(Challenge) } else { Err(Invalid) }
            rest = List.drop_first(parts, 7)
            debt_texts = List.keep_if(rest, |line| Str.starts_with(line, "debt "))
            game_texts = List.keep_if(rest, |line| Str.starts_with(line, "game "))
            prev_texts = List.keep_if(rest, |line| Str.starts_with(line, "prev "))
            seed_texts = List.keep_if(rest, |line| Str.starts_with(line, "seed "))
            hint_texts = List.keep_if(rest, |line| Str.starts_with(line, "hints "))
            retry_texts = List.keep_if(rest, |line| Str.starts_with(line, "retries "))
            seed = match seed_texts {
                [] => Ok(0)
                [line] => match Str.split_on(line, " ") {
                    ["seed", n] => match number(n) {
                        Ok(v) if v >= 1 and v < 1000000 => Ok(v)
                        _ => Err(Invalid)
                    }
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
            hints = match hint_texts {
                [] => Ok(0)
                [line] => match Str.split_on(line, " ") {
                    ["hints", n] => match number(n) {
                        Ok(v) if v >= 1 and v <= 2 => Ok(v)
                        _ => Err(Invalid)
                    }
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
            retries = match retry_texts {
                [] => Ok(0)
                [line] => match Str.split_on(line, " ") {
                    ["retries", n] => match number(n) {
                        Ok(v) if v >= 1 and v <= 999 => Ok(v)
                        _ => Err(Invalid)
                    }
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
            debts = List.fold(debt_texts, Ok([]), |acc, line| match (acc, debt_of(line)) {
                (Ok(found), Ok(entry)) => Ok(List.append(found, entry))
                _ => Err(Invalid)
            })
            history = List.fold(prev_texts, Ok([]), |acc, line| match (acc, prev_from(line)) {
                (Ok(found), Ok(entry)) => Ok(List.append(found, entry))
                _ => Err(Invalid)
            })
            game = match (game_texts, history, seed, hints, retries) {
                ([], Ok([]), Ok(_), Ok(0), Ok(0)) => Ok(NoGame)
                ([line], Ok(entries), Ok(seed_value), Ok(hint_count), Ok(retry_count)) => match game_from(line, entries, seed_value, hint_count, retry_count) {
                    Ok(entry) => Ok(Game(entry))
                    Err(e) => Err(e)
                }
                _ => Err(Invalid)
            }
            match (loan, budget, start, showing, debts, game, seed) {
                (Ok(l), Ok(b), Ok(s), Ok(v), Ok(list), Ok(g), Ok(seed_value)) if Str.starts_with(message_line, "message ") and (ok_line == "ok 1" or ok_line == "ok 0") and List.len(list) <= max_debts and !duplicate_names(list) and List.len(rest) == List.len(debt_texts) + List.len(game_texts) + List.len(prev_texts) + List.len(seed_texts) + List.len(hint_texts) + List.len(retry_texts) and (v != Challenge or g != NoGame) => Ok({ loan: l, budget: b, start: s, showing: v, debts: list, game: g, seed: seed_value, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)) })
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

## Whether two debts share a name, which no command sequence can make.
duplicate_names : List(Debt) -> Bool
duplicate_names = |debts| match List.first(debts) {
    Err(_) => Bool.False
    Ok(first) => List.any(List.drop_first(debts, 1), |d| d.name == first.name) or duplicate_names(List.drop_first(debts, 1))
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

status_text : GameStatus -> Str
status_text = |status| match status {
    Playing => "playing"
    Won => "won"
    Lost => "lost"
}

status_from : Str -> Try(GameStatus, [Invalid])
status_from = |text| {
    if text == "playing" {
        Ok(Playing)
    } else if text == "won" {
        Ok(Won)
    } else if text == "lost" {
        Ok(Lost)
    } else {
        Err(Invalid)
    }
}

game_snapshot_line : Game -> Str
game_snapshot_line = |game| "game ${game.level.to_str()} ${game.balance.to_str()} ${game.rate.to_str()} ${game.budget.to_str()} ${game.deadline.to_str()} ${game.cap.to_str()} ${game.month.to_str()} ${game.interest.to_str()} ${game.paid.to_str()} ${game.score.to_str()} ${game.banked.to_str()} ${status_text(game.status)}"

prev_snapshot_line : Prev -> Str
prev_snapshot_line = |prev| "prev ${prev.balance.to_str()} ${prev.month.to_str()} ${prev.interest.to_str()} ${prev.paid.to_str()} ${prev.score.to_str()} ${prev.banked.to_str()} ${status_text(prev.status)}"

numbers_of : List(Str) -> Try(List(U64), [Invalid])
numbers_of = |texts| List.fold(texts, Ok([]), |acc, text| match (acc, number(text)) {
    (Ok(found), Ok(entry)) => Ok(List.append(found, entry))
    _ => Err(Invalid)
})

at : List(U64), U64 -> U64
at = |numbers, index| List.get(numbers, index) ?? 0

## A restored game must be one play can reach: its rate, budget,
## deadline and cap are exactly the seeded level's, the accounting
## identity (starting balance + interest = balance + paid) holds
## for the game and every history entry, interest is at least what
## paying the full budget every month would have charged, the
## score is no more than the deductions and bonuses allow, every
## history entry carries the banked score play would have left it,
## and its history is no longer than its months plus its hints.
## Anything else is forged or corrupt and the snapshot is rejected.
game_from : Str, List(Prev), U64, U64, U64 -> Try(Game, [Invalid])
game_from = |line, history, seed, hints, retries| {
    fields = Str.split_on(line, " ")
    match (numbers_of(List.drop_first(List.take_first(fields, 12), 1)), status_from(List.last(fields) ?? "")) {
        (Ok(n), Ok(status)) if List.len(fields) == 13 and at(n, 0) >= 1 and at(n, 0) <= 999 => {
            template = new_game(at(n, 0), 0, seed, hints, retries)
            banked_before = if status == Won and at(n, 10) >= at(n, 9) { at(n, 10) - at(n, 9) } else { at(n, 10) }
            if at(n, 2) == template.rate and at(n, 3) == template.budget and at(n, 4) == template.deadline and at(n, 5) == template.cap and template.balance + at(n, 7) == at(n, 1) + at(n, 8) and at(n, 6) <= at(n, 4) and at(n, 8) >= at(n, 6) and at(n, 8) <= template.budget * at(n, 6) and at(n, 7) >= min_interest(template, if status == Won { at(n, 6) - 1 } else { at(n, 6) }) and score_plausible(status, at(n, 0), at(n, 4), at(n, 5), at(n, 6), at(n, 7), hints, retries, at(n, 9)) and at(n, 10) <= at(n, 0) * (start_score(at(n, 0)) + 600) and (status != Won or at(n, 10) >= at(n, 9)) and List.len(history) <= at(n, 6) + hints and status_consistent(status, at(n, 1), at(n, 4), at(n, 5), at(n, 6), at(n, 7)) and List.all(history, |prev| prev.balance >= 1 and template.balance + prev.interest == prev.balance + prev.paid and prev.month < at(n, 4) and prev.month <= at(n, 6) and prev.interest <= at(n, 5) and prev.interest >= min_interest(template, prev.month) and prev.paid >= prev.month and prev.paid <= template.budget * prev.month and prev.score <= score_ceiling(at(n, 0), prev.month, prev.interest, 0, retries) and prev.banked == banked_before) {
                Ok({ level: at(n, 0), balance: at(n, 1), rate: at(n, 2), budget: at(n, 3), deadline: at(n, 4), cap: at(n, 5), month: at(n, 6), interest: at(n, 7), paid: at(n, 8), score: at(n, 9), banked: at(n, 10), status, hints, retries, history })
            } else {
                Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
}

## The least interest `months` months of a level can charge: paying
## the full budget every month, which no payment can beat.
min_interest : Game, U64 -> U64
min_interest = |template, months| min_interest_from(template.balance, template.rate, template.budget, months)

min_interest_from : U64, U64, U64, U64 -> U64
min_interest_from = |balance, rate, budget, months| {
    if months == 0 or balance == 0 {
        0
    } else {
        charge = interest_on(balance, rate)
        owed = balance + charge
        paid = lesser(budget, owed)
        charge + min_interest_from(owed - paid, rate, budget, months - 1)
    }
}

## The most score a level can still hold after `month` months
## charging `interest` in total: the fresh score (after hint and
## retry debt) less the least the month and interest deductions
## can have taken. Overpayment and undo deductions only lower it
## further, and the floor at 0 only raises it to 0.
score_ceiling : U64, U64, U64, U64, U64 -> U64
score_ceiling = |level, month, interest, hints, retries| {
    fresh = fresh_score(level, hints, retries)
    interest_part = if interest > 19 * month { (interest - 19 * month) // 20 } else { 0 }
    deductions = 25 * month + interest_part
    if fresh > deductions { fresh - deductions } else { 0 }
}

## Playing scores only fall from the fresh score; a win adds at
## most the month and interest bonuses on top of what is left; a
## loss zeroes the score.
score_plausible : GameStatus, U64, U64, U64, U64, U64, U64, U64, U64 -> Bool
score_plausible = |status, level, deadline, cap, month, interest, hints, retries, score| match status {
    Playing => score <= score_ceiling(level, month, interest, hints, retries)
    Won => interest <= cap and score <= score_ceiling(level, month, interest, hints, retries) + (deadline - month) * 50 + (cap - interest) // 5
    Lost => score == 0
}

## A status no play sequence can reach (won with money still owed,
## playing past the deadline, interest over the cap while still
## playing or won) marks the snapshot as forged or corrupt.
status_consistent : GameStatus, U64, U64, U64, U64, U64 -> Bool
status_consistent = |status, balance, deadline, cap, month, interest| match status {
    Playing => balance >= 1 and month < deadline and interest <= cap
    Won => balance == 0 and month >= 1 and interest <= cap
    Lost => balance >= 1 and month >= 1
}

prev_from : Str -> Try(Prev, [Invalid])
prev_from = |line| {
    fields = Str.split_on(line, " ")
    match (numbers_of(List.drop_first(List.take_first(fields, 7), 1)), status_from(List.last(fields) ?? "")) {
        (Ok(n), Ok(status)) if List.len(fields) == 8 and status == Playing and at(n, 0) <= 100000000 and at(n, 1) <= 600 and at(n, 2) <= max_money and at(n, 3) <= 1000000000 and at(n, 4) <= 100000000 and at(n, 5) <= 100000000 => Ok({ balance: at(n, 0), month: at(n, 1), interest: at(n, 2), paid: at(n, 3), score: at(n, 4), banked: at(n, 5), status })
        _ => Err(Invalid)
    }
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

# Challenge mode: level 1 is $600 at 12% APR, $150 a month for 6 months,
# at most $30 interest, starting score 1000.
expect lines(update(init(0), 1, "challenge")) == [
    "CHALLENGE level 1  Score 1000  Grade -  Banked 0  Total 1000",
    "GOAL: debt-free in 6 months, interest at most $30.00; pay up to $150.00 a month",
    "DANGER: none yet; interest $0.00 of the $30.00 cap, 6 months left.",
    "Balance $600.00 at 12% APR; budget $150.00 a month",
    "Month 0 of 6; interest $0.00 of $30.00; paid $0.00; hints used 0 of 2",
    "Playing: 6 months left to clear $600.00.",
    "pay <amount> or pay max each month (overpaying the needed amount costs points); hint -50 then -100 (2 max); undo -25; restart -50 a retry; next after a win",
]
expect update(init(0), 1, "challenge").message == "Level 1: clear $600.00 at 12% APR in 6 months, interest at most $30.00. Pay up to $150.00 a month; score 1000."
expect Str.contains(view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
expect List.contains(panel(update(init(0), 1, "challenge")).lines, "Buttons: [pay max] [hint] [restart] [help]")

# Paying the full budget clears level 1 in 5 months: interest $15.46,
# but overpaying the needed amount costs 2 points per $1 over, so
# score 1000 - 747 for the months, interest and overpayment + 340
# bonus = 593, grade C. Pay max wins; it no longer grades S.
expect {
    won = enter(init(0), ["challenge", "pay 150", "pay 150", "pay 150", "pay 150", "pay 150"])
    match won.game {
        Game(game) => game.status == Won and game.month == 5 and game.balance == 0 and game.interest == 1546 and game.paid == 61546 and game.score == 593 and game.banked == 593
        NoGame => Bool.False
    }
}
expect enter(init(0), ["challenge", "pay 150", "pay 150", "pay 150", "pay 150", "pay 150"]).message == "WIN! Debt-free in 5 months, interest $15.46. Score 593 (grade C) banked; total 593. Enter next for level 2."

# Paying $100 a month runs out of deadline with $21.71 still owed; the
# month before, the last-chance warning flags it without naming
# the exact clearing payment a hint would sell.
expect enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100"]).message == "Month 5: interest $2.18, paid $100.00, balance $120.50. Score 775. LAST CHANCE: pay max next month or lose."
expect {
    lost = enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100"])
    match lost.game {
        Game(game) => game.status == Lost and game.month == 6 and game.balance == 2171 and game.interest == 2171 and game.score == 0 and game.banked == 0 and !lost.ok
        NoGame => Bool.False
    }
}
expect enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100"]).message == "LOSE: $21.71 left after 6 months. Enter challenge to retry level 1, or undo. Grade F."

# Next after a win escalates to $700 at 15% APR on $175 a month with a
# $45 cap, keeping the 593 banked; challenge after a win does the same
# rather than farming level 1, and next before a win is refused.
expect {
    level2 = enter(init(0), ["challenge", "pay 150", "pay 150", "pay 150", "pay 150", "pay 150", "next"])
    match level2.game {
        Game(game) => game.level == 2 and game.balance == 70000 and game.rate == 15000 and game.budget == 17500 and game.cap == 4500 and game.score == 1100 and game.banked == 593 and game.status == Playing
        NoGame => Bool.False
    }
}
expect {
    again = enter(init(0), ["challenge", "pay 150", "pay 150", "pay 150", "pay 150", "pay 150", "challenge"])
    match again.game {
        Game(game) => game.level == 2 and game.banked == 593
        NoGame => Bool.False
    }
}
expect !update(update(init(0), 1, "challenge"), 1, "next").ok

# A hint costs 50 points and names the smallest clearing payment
# (which the status line no longer gives away free); undo does not
# refund it and costs 25 more, and undo after a loss revives the
# month before at the same 25-point cost.
expect enter(init(0), ["challenge", "hint"]).message == "Hint (-50, score 950, 1 left): pay at least $103.53 a month for 6 months to clear it; paying more clears sooner but costs 2 points per $1 over that amount."
expect {
    hinted = enter(init(0), ["challenge", "hint"])
    undone = update(hinted, 1, "undo")
    match (hinted.game, undone.game) {
        (Game(before), Game(after)) => before.score == 950 and after.score == 925 and after.month == 0 and after.balance == 60000
        _ => Bool.False
    }
}
expect {
    revived = enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "undo"])
    match revived.game {
        Game(game) => game.status == Playing and game.month == 5 and game.balance == 12050 and game.score == 750
        NoGame => Bool.False
    }
}
expect {
    retried = enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "challenge"])
    match retried.game {
        Game(game) => game.level == 1 and game.status == Playing and game.balance == 60000 and game.score == 950 and game.banked == 0 and game.retries == 1
        NoGame => Bool.False
    }
}

# Illegal plays change nothing and say why; aliases reach the same game.
expect List.all(["pay 200", "pay 0", "pay xyz", "pay", "next"], |command| {
    after_state = update(update(init(0), 1, "challenge"), 1, command)
    match after_state.game {
        Game(game) => !after_state.ok and game.month == 0 and game.balance == 60000 and game.score == 1000
        NoGame => Bool.False
    }
})
expect List.all(["pay 150", "hint", "undo", "next"], |command| !update(init(0), 1, command).ok)
expect {
    aliased = enter(init(0), ["play", "payment 150", "tip", "back"])
    match aliased.game {
        Game(game) => game.month == 1 and game.balance == 45600 and game.score == 778
        NoGame => Bool.False
    }
}

# The calculator is locked mid-level (it would be a free oracle for
# the hint's answer), the refusal changes nothing, and challenge
# resumes the level instead of restarting it.
expect {
    mixed = enter(init(0), ["challenge", "pay 150", "loan 600 12% 6"])
    resumed = update(mixed, 1, "challenge")
    match resumed.game {
        Game(game) => !mixed.ok and Str.contains(mixed.message, "calculator is locked") and mixed.loan == NoLoan and resumed.showing == Challenge and game.month == 1 and game.balance == 45600 and game.score == 853
        NoGame => Bool.False
    }
}

# Snapshots: a legacy snapshot with no game line restores and re-saves
# byte for byte, and mid-level and won states round-trip with history.
expect restore("loan-debt-amortizer 1\nloan 100000 12000 12\nbudget 0\nstart none\nview schedule\nok 1\nmessage hi") == { ..init(0), loan: Loan({ principal: 100000, rate: 12000, months: 12 }), message: "hi" }
expect snapshot(restore("loan-debt-amortizer 1\nloan 100000 12000 12\nbudget 0\nstart none\nview schedule\nok 1\nmessage hi")) == "loan-debt-amortizer 1\nloan 100000 12000 12\nbudget 0\nstart none\nview schedule\nok 1\nmessage hi"
expect {
    mid = enter(init(0), ["challenge", "pay 150", "hint", "loan 1000 12% 12"])
    restore(snapshot(mid)) == mid
}
expect {
    won = enter(init(0), ["challenge", "pay 150", "pay 150", "pay 150", "pay 150", "pay 150"])
    restore(snapshot(won)) == won
}

# The declared buttons are verbatim commands, and case does not matter:
# the button row alone (challenge, then pay max) wins level 1, and the
# same words capitalised in the text box win it too.
expect {
    buttons_won = enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])
    typed_won = enter(init(0), ["Challenge", "PAY MAX", "Pay Max", "pay max", "pay max", "pay max"])
    match (buttons_won.game, typed_won.game) {
        (Game(a), Game(b)) => a.status == Won and b.status == Won and a.banked == 593 and b.banked == 593
        _ => Bool.False
    }
}
expect update(init(0), 1, "Help").ok and update(enter(init(0), ["challenge"]), 1, "Reset").game == NoGame

# Challenge mid-level resumes instead of discarding progress; restart
# is the deliberate do-over, and a won level cannot be restarted to
# bank its score twice.
expect {
    resumed = enter(init(0), ["challenge", "pay 150", "challenge"])
    restarted = update(resumed, 1, "restart")
    match (resumed.game, restarted.game) {
        (Game(a), Game(b)) => a.month == 1 and a.balance == 45600 and b.month == 0 and b.balance == 60000 and b.score == 950 and b.retries == 1
        _ => Bool.False
    }
}
expect {
    won = enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])
    refused = update(won, 1, "restart")
    match refused.game {
        Game(game) => !refused.ok and game.status == Won and game.banked == 593
        NoGame => Bool.False
    }
}

# Dawdling warns DANGER in the message and on the status line before
# the last-chance month, then loses at the deadline (above).
expect enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100"]).message == "Month 4: interest $3.15, paid $100.00, balance $218.32. Score 810. DANGER: interest $18.32 is near the $30.00 cap."
expect Str.contains(Str.join_with(lines(enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100"])), "\n"), "DANGER")

# Escalation: winning levels 1 and 2 with pay max reaches level 3,
# where the budget ($197) and cap ($59) have grown more slowly than
# the $800 balance; pay max still wins it (poor grade each time),
# banking 2134 in total.
expect {
    level3 = enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max", "next", "pay max", "pay max", "pay max", "pay max", "pay max", "next"])
    match level3.game {
        Game(game) => game.level == 3 and game.balance == 80000 and game.rate == 18000 and game.budget == 19700 and game.cap == 5900 and game.score == 1200 and game.banked == 1319 and game.status == Playing
        NoGame => Bool.False
    }
}
expect {
    level3_won = enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max", "next", "pay max", "pay max", "pay max", "pay max", "pay max", "next", "pay max", "pay max", "pay max", "pay max", "pay max"])
    match level3_won.game {
        Game(game) => game.level == 3 and game.status == Won and game.month == 5 and game.interest == 3184 and game.score == 815 and game.banked == 2134
        NoGame => Bool.False
    }
}

# Extra words on a no-argument command are refused without acting (a
# mistyped hint is not charged), budget 0 is refused, and loading the
# calculator example mid-level is refused without touching it.
expect List.all(["hint please", "challenge now", "next level", "undo it"], |command| {
    after_state = update(update(init(0), 1, "challenge"), 1, command)
    match after_state.game {
        Game(game) => !after_state.ok and game.month == 0 and game.score == 1000
        NoGame => Bool.False
    }
})
expect update(fixture, 1, "budget 0").message == "Give a monthly budget above $0, like budget 600."
expect {
    kept = enter(init(0), ["challenge", "pay 150", "example"])
    match kept.game {
        Game(game) => !kept.ok and game.month == 1 and game.balance == 45600 and List.is_empty(kept.debts) and kept.showing == Challenge
        NoGame => Bool.False
    }
}

# Forged snapshots no play sequence can reach are rejected whole: a
# won game with money still owed, and duplicate debt names.
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview challenge\nok 1\nmessage hi\ngame 1 60000 12000 15000 6 3000 1 600 0 900 0 won") == init(0)
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview debts\nok 1\nmessage hi\ndebt a 10000 5000 1000\ndebt a 20000 5000 1000") == init(0)

# Second pass: hints are capped at two a level with escalating cost,
# and neither undo nor restart refunds the cap or the points.
expect {
    capped = enter(init(0), ["challenge", "hint", "hint", "hint"])
    match capped.game {
        Game(game) => !capped.ok and game.hints == 2 and game.score == 850 and Str.contains(capped.message, "No hints left")
        NoGame => Bool.False
    }
}
expect {
    restarted = enter(init(0), ["challenge", "hint", "restart"])
    match restarted.game {
        Game(game) => game.hints == 1 and game.retries == 1 and game.score == 900 and game.month == 0 and game.balance == 60000
        NoGame => Bool.False
    }
}

# Unknown and malformed commands explain themselves and change
# nothing: no month, score or setup is consumed.
expect List.all(["frobnicate", "loan 1000 12%", "debt card 5000", "budget", "drop", "pay 150 150"], |command| {
    before = enter(init(0), ["challenge", "pay 150"])
    after_state = update(before, 1, command)
    match after_state.game {
        Game(game) => !after_state.ok and game.month == 1 and game.balance == 45600 and game.score == 853 and (Str.contains(after_state.message, "Nothing changed") or Str.contains(after_state.message, "nothing changed"))
        NoGame => Bool.False
    }
})

# Buttons are state-aware and verbatim: a won level offers next, a
# lost level offers the retry, and button words alone win and the
# typed equivalents lose to completion with grade F on screen.
expect buttons_for(enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])) == "Buttons: [next] [reset] [help]"
expect buttons_for(enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100"])) == "Buttons: [challenge] [undo] [reset] [help]"
expect Str.contains(Str.join_with(lines(enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100"])), "\n"), "Grade F")
expect Str.contains(Str.join_with(lines(enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])), "\n"), "GOAL:")

# A won level cannot be undone and re-banked.
expect {
    won = enter(init(0), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])
    refused = update(won, 1, "undo")
    match refused.game {
        Game(game) => !refused.ok and game.status == Won and game.banked == 593
        NoGame => Bool.False
    }
}

# The seed picks the variant step (seed 1 owes $650 at 13% on $160) and
# pay max still wins it; reset clears the challenge and rotates
# the seed to the next variant, restart preserves the setup.
expect {
    seeded = enter(init(1), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])
    match seeded.game {
        Game(game) => game.status == Won and game.rate == 13000 and game.budget == 16000 and game.banked > 0
        NoGame => Bool.False
    }
}
expect {
    reset = update(enter(fixture, ["challenge", "pay 150"]), 1, "reset")
    reset.game == NoGame and reset.seed == 1 and reset.loan == NoLoan and List.is_empty(reset.debts)
}

# Snapshots with seed and hints round-trip; forged snapshots with an
# inflated budget or score no play sequence can reach are rejected.
expect {
    mid = enter(init(1), ["challenge", "hint", "pay max"])
    restore(snapshot(mid)) == mid
}
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview challenge\nok 1\nmessage hi\ngame 1 60000 12000 999999 6 3000 0 0 0 1000 0 playing") == init(0)
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview challenge\nok 1\nmessage hi\ngame 1 60000 12000 15000 6 3000 0 0 0 99999 0 playing") == init(0)

# Third pass: paying the hint's needed amount (not pay max) is the
# S line: six payments of $103.53 clear level 1 in 6 months with
# $21.16 interest, score 921 grade S banked.
expect {
    precise = enter(init(0), ["challenge", "pay 103.53", "pay 103.53", "pay 103.53", "pay 103.53", "pay 103.53", "pay 103.53"])
    match precise.game {
        Game(game) => game.status == Won and game.month == 6 and game.interest == 2116 and game.score == 921 and game.banked == 921 and grade_of(game) == "S"
        NoGame => Bool.False
    }
}

# Losing does not unlock the calculator or the example for the
# retry of the same level (that was a free oracle for the exact
# clearing payment); both refusals change nothing.
expect List.all(["loan 600 12% 6", "example", "debts", "schedule"], |command| {
    lost = enter(init(0), ["challenge", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100", "pay 100"])
    after_state = update(lost, 1, command)
    match after_state.game {
        Game(game) => !after_state.ok and game.status == Lost and game.balance == 2171 and after_state.loan == NoLoan and List.is_empty(after_state.debts)
        NoGame => Bool.False
    }
})

# Kit-intercepted words with junk after them never act: reset junk
# keeps the level and its score, help/example junk change nothing.
expect List.all(["reset junk", "help please", "example now", "Reset  junk"], |command| {
    before = enter(init(0), ["challenge", "pay 150"])
    after_state = update(before, 1, command)
    match after_state.game {
        Game(game) => !after_state.ok and game.month == 1 and game.balance == 45600 and game.score == 853 and List.is_empty(after_state.debts)
        NoGame => Bool.False
    }
})

# Retries accumulate: restart after restart docks 50 a time on top
# of any hint debt, and the retry count round-trips a snapshot
# (the additive retries line is omitted while it is 0).
expect {
    twice = enter(init(0), ["challenge", "restart", "restart"])
    match twice.game {
        Game(game) => game.retries == 2 and game.score == 900 and restore(snapshot(twice)) == twice
        NoGame => Bool.False
    }
}
expect !Str.contains(snapshot(update(init(0), 1, "challenge")), "retries")

# The seed step moves with the seed and the level: seed 2 level 1
# is step 6 ($900 at 18% on $210, $60 cap), a different level from
# both seed 0 and seed 1, and pay max still wins it.
expect {
    seeded = enter(init(2), ["challenge", "pay max", "pay max", "pay max", "pay max", "pay max"])
    match seeded.game {
        Game(game) => game.status == Won and game.rate == 18000 and game.budget == 21000 and game.cap == 6000 and game.banked > 0
        NoGame => Bool.False
    }
}

# Forged snapshots that break the accounting identity or invent
# banked history are rejected whole: a 1-cent balance at month 0,
# and a history entry carrying banked points play never left it.
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview challenge\nok 1\nmessage hi\ngame 1 1 12000 15000 6 3000 0 0 0 1000 0 playing") == init(0)
expect restore("loan-debt-amortizer 1\nloan none\nbudget 0\nstart none\nview challenge\nok 1\nmessage hi\ngame 1 45600 12000 15000 6 3000 1 600 15000 853 0 playing\nprev 60000 0 0 0 1000 500 playing") == init(0)
