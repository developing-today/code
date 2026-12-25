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
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${buttons}"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${buttons}"

## Declared controls for the player deck; each label is also a typed command.
buttons = "[Challenge] [Hint] [Undo] [Next] [Reset] [Help]"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = clean_words(raw)
    routed = if List.is_empty(words) { [] } else { List.concat([canon(Commands.arg(words, 0))], List.drop_first(words, 1)) }
    command = Commands.arg(routed, 0)
    if command == "challenge" {
        start_challenge(model, routed)
    } else if command == "guess" {
        attempt_guess(model, routed)
    } else if command == "hint" {
        use_hint(model, routed)
    } else if command == "undo" {
        undo_guess(model, routed)
    } else if command == "next" {
        next_level(model, routed)
    } else if command == "restart" {
        restart_level(model, routed)
    } else if command == "giveup" {
        give_up(model, routed)
    } else if command == "score" {
        score_report(model, routed)
    } else {
        Commands.dispatch(model, join_words(routed, " "), 160, "Challenge: type challenge, then guess <yearly> <rate> <years> to reach the target within the move budget. hint costs 30 points, undo takes back a guess, next starts a harder level after a win, restart retries a level, giveup concedes. Calculator rates are yearly percentages, like 7 or 4.5. Omit currency signs and commas. The yearly contribution is optional. ${help}", { reset: init, example, apply })
    }
}

## `balances` holds the balance in cents at the end of each year. Challenge
## fields stay zero while idle; `status` is 0 idle, 1 playing, 2 won, 3 lost,
## `score` is banked points, and `target`/`last_final`/`prev_last` are cents.
Model : { principal : U64, rate : U64, years : U64, yearly : U64, balances : List(U64), level : U64, score : U64, moves_left : U64, target : U64, guesses : U64, hints : U64, status : U64, last_final : U64, prev_moves : U64, prev_guesses : U64, prev_last : U64, undoable : Bool, message : Str, ok : Bool }

title = "Compound Growth"
app_id = "compound-growth"
help = "Grow: grow 10000 7 10. Or type challenge, then guess <yearly> <rate> <years>."

## The largest balance shown, in cents: $10 trillion.
limit : U64
limit = 1000000000000000

max_years : U64
max_years = 50

init : U64 -> Model
init = |_seed| { principal: 0, rate: 0, years: 0, yearly: 0, balances: [], level: 0, score: 0, moves_left: 0, target: 0, guesses: 0, hints: 0, status: 0, last_final: 0, prev_moves: 0, prev_guesses: 0, prev_last: 0, undoable: Bool.False, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["grow", "10000", "7", "10"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    principal = Portions.amount(Commands.arg(words, 1), 2)
    rate = Portions.amount(Commands.arg(words, 2), 2)
    years = Portions.amount(Commands.arg(words, 3), 0)
    yearly = if List.len(words) == 5 { Portions.amount(Commands.arg(words, 4), 2) } else { 0 }
    if Commands.arg(words, 0) != "grow" or List.len(words) < 4 or List.len(words) > 5 {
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
            message_text = if model.status == 1 {
                "Calculator result shown. Challenge level ${model.level.to_str()} still has ${moves_text(model.moves_left)} left."
            } else {
                "Interest compounds once a year. Contributions land at the end of each year."
            }
            {
                ..model,
                principal,
                rate,
                years,
                yearly,
                balances,
                ok: Bool.True,
                message: message_text,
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
    calc = if List.is_empty(model.balances) {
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
    if model.level == 0 { calc } else { List.concat(challenge_lines(model), calc) }
}

## Challenge mode: a seeded secret (yearly contribution, rate, years) sets
## the target from a fixed starting balance. Each guess spends a move;
## landing within the level tolerance wins and banks points, running out
## of moves loses. Levels shrink the budget and tolerance, hints reveal
## one secret at a time for 30 points, and undo takes back one guess.

level_principal : U64 -> U64
level_principal = |level| 1000 + 500 * ((level - 1) % 5)

secret_yearly : U64 -> U64
secret_yearly = |level| 50 + 50 * ((level - 1) % 4)

secret_rate : U64 -> U64
secret_rate = |level| (3 + ((level * 2) % 9)) * 100

secret_years : U64 -> U64
secret_years = |level| 5 + ((level - 1) % 6)

level_budget : U64 -> U64
level_budget = |level| if level >= 5 { 3 } else { 8 - level }

level_tolerance : U64 -> U64
level_tolerance = |level| if level >= 5 { 1 } else { 6 - level }

level_target : U64 -> U64
level_target = |level| List.last(grow(level_principal(level) * 100, secret_rate(level), secret_years(level), secret_yearly(level) * 100)) ?? 0

secret_text : U64 -> Str
secret_text = |level| "${money(secret_yearly(level) * 100)} a year at ${decimal(secret_rate(level))}% for ${secret_years(level).to_str()} years"

moves_text : U64 -> Str
moves_text = |count| if count == 1 { "1 move" } else { "${count.to_str()} moves" }

potential : Model -> U64
potential = |model| {
    base_points = 100 * model.level + 25 * model.moves_left
    if model.status != 1 or base_points <= 30 * model.hints { 0 } else { base_points - 30 * model.hints }
}

live_score : Model -> U64
live_score = |model| model.score + potential(model)

reject : Model, Str -> Model
reject = |model, message| { ..model, ok: Bool.False, message }

say : Model, Str -> Model
say = |model, message| { ..model, ok: Bool.True, message }

not_running : Model -> Str
not_running = |model| if model.level == 0 {
    "No challenge running. Type challenge to start one."
} else if model.status == 2 {
    "Level ${model.level.to_str()} already won. Type next for a harder level."
} else {
    "Level ${model.level.to_str()} lost. Type challenge to retry it."
}

setup_level : Model, U64, U64, Str -> Model
setup_level = |model, level, score, verb| {
    budget = level_budget(level)
    target_value = level_target(level)
    {
        ..model,
        level,
        score,
        moves_left: budget,
        target: target_value,
        guesses: 0,
        hints: 0,
        status: 1,
        last_final: 0,
        prev_moves: 0,
        prev_guesses: 0,
        prev_last: 0,
        undoable: Bool.False,
        ok: Bool.True,
        message: "Level ${level.to_str()} ${verb}: reach ${money(target_value)} in ${moves_text(budget)}. Banked score ${score.to_str()}.",
    }
}

start_challenge : Model, List(Str) -> Model
start_challenge = |model, words| if List.len(words) != 1 {
    reject(model, "challenge takes no extra words. Try challenge on its own.")
} else if model.status == 1 {
    reject(model, "Challenge already running: level ${model.level.to_str()}, ${moves_text(model.moves_left)} left. Type restart to retry.")
} else if model.status == 2 {
    reject(model, "Level ${model.level.to_str()} won and banked. Type next for level ${(model.level + 1).to_str()}.")
} else if model.status == 3 {
    setup_level(model, model.level, model.score, "restarted")
} else {
    setup_level(model, 1, model.score, "started")
}

attempt_guess : Model, List(Str) -> Model
attempt_guess = |model, words| {
    yearly = Portions.amount(Commands.arg(words, 1), 2)
    rate = Portions.amount(Commands.arg(words, 2), 2)
    years = Portions.amount(Commands.arg(words, 3), 0)
    if model.status != 1 {
        reject(model, not_running(model))
    } else if List.len(words) != 4 {
        reject(model, "Guess like: guess <yearly> <rate> <years>. No move spent.")
    } else if yearly == Portions.invalid or yearly > 100000 {
        reject(model, "Yearly contribution must be $0 to $1,000. No move spent.")
    } else if rate == Portions.invalid or rate > 2000 {
        reject(model, "Rate must be 0 to 20 percent, at most two decimals. No move spent.")
    } else if years == Portions.invalid or years < 1 or years > 20 {
        reject(model, "Years must be a whole number from 1 to 20. No move spent.")
    } else {
        final = List.last(grow(level_principal(model.level) * 100, rate, years, yearly)) ?? 0
        if model.guesses > 0 and final == model.last_final {
            reject(model, "Same result as your last guess. Change something - no move spent.")
        } else {
            moves_after = model.moves_left - 1
            diff = if final >= model.target { final - model.target } else { model.target - final }
            moved = { ..model, moves_left: moves_after, guesses: model.guesses + 1, last_final: final, prev_moves: model.moves_left, prev_guesses: model.guesses, prev_last: model.last_final, undoable: Bool.True, ok: Bool.True }
            if diff * 100 <= model.target * level_tolerance(model.level) {
                award_base = 100 * model.level + 25 * moves_after
                award = if award_base > 30 * model.hints { award_base - 30 * model.hints } else { 0 }
                { ..moved, status: 2, score: model.score + award, message: "You win! ${money(final)} is within ${level_tolerance(model.level).to_str()}% of target. Banked ${award.to_str()} points. Type next." }
            } else if moves_after == 0 {
                { ..moved, status: 3, undoable: Bool.False, message: "You lose! Secret: ${secret_text(model.level)}. Retry: challenge." }
            } else {
                direction = if final < model.target { "under" } else { "over" }
                verdict = if diff * 10 <= model.target {
                    if final < model.target { "Close, but low" } else { "Close, but high" }
                } else if final < model.target {
                    "Too low"
                } else {
                    "Too high"
                }
                pct_tenths = diff * 1000 / model.target
                danger = if moves_after == 1 { " Last chance!" } else if moves_after == 2 { " Danger: two moves left." } else { "" }
                { ..moved, message: "${verdict}: ${money(final)}, ${(pct_tenths / 10).to_str()}.${(pct_tenths % 10).to_str()}% ${direction} target. ${moves_text(moves_after)} left.${danger}" }
            }
        }
    }
}

use_hint : Model, List(Str) -> Model
use_hint = |model, words| if List.len(words) != 1 {
    reject(model, "hint takes no extra words. Try hint on its own.")
} else if model.status != 1 {
    reject(model, not_running(model))
} else if model.hints >= 3 {
    reject(model, "All three hints used: years, rate and yearly are revealed.")
} else {
    reveal = if model.hints == 0 {
        "the secret runs for ${secret_years(model.level).to_str()} years"
    } else if model.hints == 1 {
        "the secret rate is ${decimal(secret_rate(model.level))}% a year"
    } else {
        "the secret yearly contribution is ${money(secret_yearly(model.level) * 100)}"
    }
    remaining = 2 - model.hints
    remaining_text = if remaining == 1 { "1 hint left" } else { "${remaining.to_str()} hints left" }
    { ..model, hints: model.hints + 1, ok: Bool.True, message: "Hint (-30 points): ${reveal}. ${remaining_text}." }
}

undo_guess : Model, List(Str) -> Model
undo_guess = |model, words| if List.len(words) != 1 {
    reject(model, "undo takes no extra words. Try undo on its own.")
} else if model.status != 1 {
    reject(model, not_running(model))
} else if !model.undoable {
    reject(model, "Nothing to undo. Undo takes back your last guess.")
} else {
    { ..model, moves_left: model.prev_moves, guesses: model.prev_guesses, last_final: model.prev_last, undoable: Bool.False, ok: Bool.True, message: "Undid your last guess. ${moves_text(model.prev_moves)} left. Hint costs stay spent." }
}

next_level : Model, List(Str) -> Model
next_level = |model, words| if List.len(words) != 1 {
    reject(model, "next takes no extra words. Try next on its own.")
} else if model.status == 2 {
    setup_level(model, model.level + 1, model.score, "started")
} else if model.status == 1 {
    reject(model, "Win level ${model.level.to_str()} first - ${moves_text(model.moves_left)} left. Hint costs 30, undo takes back a guess.")
} else if model.status == 3 {
    reject(model, "Level ${model.level.to_str()} was lost. Type challenge to retry before next.")
} else {
    reject(model, "No challenge yet. Type challenge to start level 1.")
}

restart_level : Model, List(Str) -> Model
restart_level = |model, words| if List.len(words) != 1 {
    reject(model, "restart takes no extra words. Try restart on its own.")
} else if model.level == 0 {
    reject(model, "No challenge to restart. Type challenge to start one.")
} else if model.status == 2 {
    reject(model, "Level ${model.level.to_str()} is banked. Type next instead of restarting it.")
} else {
    setup_level(model, model.level, model.score, "restarted")
}

give_up : Model, List(Str) -> Model
give_up = |model, words| if List.len(words) != 1 {
    reject(model, "giveup takes no extra words. Try giveup on its own.")
} else if model.status != 1 {
    reject(model, not_running(model))
} else {
    { ..model, status: 3, moves_left: 0, undoable: Bool.False, ok: Bool.True, message: "You lose! Secret: ${secret_text(model.level)}. Retry: challenge." }
}

score_report : Model, List(Str) -> Model
score_report = |model, words| if List.len(words) != 1 {
    reject(model, "score takes no extra words. Try score on its own.")
} else if model.level == 0 {
    say(model, "Score 0. No challenge yet - type challenge to start level 1.")
} else if model.status == 1 {
    say(model, "Score ${live_score(model).to_str()}: banked ${model.score.to_str()} plus up to ${potential(model).to_str()} on level ${model.level.to_str()}. ${moves_text(model.moves_left)} left.")
} else if model.status == 2 {
    say(model, "Score ${model.score.to_str()} banked. Level ${model.level.to_str()} won - type next.")
} else {
    say(model, "Score ${model.score.to_str()} banked. Level ${model.level.to_str()} lost - type challenge to retry.")
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    verdict = if model.status == 2 {
        "Verdict: you win! Type next for a harder level."
    } else if model.status == 3 {
        "Verdict: you lose. Secret: ${secret_text(model.level)}."
    } else {
        "Within ${level_tolerance(model.level).to_str()}% wins. Guess: guess <yearly> <rate> <years>"
    }
    score_line = if model.status == 1 {
        "Score ${live_score(model).to_str()} (banked ${model.score.to_str()} + up to ${potential(model).to_str()}) - moves left ${model.moves_left.to_str()}"
    } else if model.status == 2 {
        "Score ${model.score.to_str()} banked - level ${model.level.to_str()} won. Type next."
    } else {
        "Score ${model.score.to_str()} banked - level ${model.level.to_str()} lost. Type challenge to retry."
    }
    undo_text = if model.undoable { "ready" } else { "empty" }
    last_direction = if model.last_final < model.target { "too low" } else if model.last_final > model.target { "too high" } else { "exact" }
    head_lines = [
        "Challenge level ${model.level.to_str()}: reach ${money(model.target)} from ${money(level_principal(model.level) * 100)}",
        verdict,
        score_line,
        "Guesses ${model.guesses.to_str()}, hints ${model.hints.to_str()}/3 (-30 points each), undo ${undo_text}",
    ]
    last_lines = if model.last_final > 0 { ["Last guess ${money(model.last_final)} (${last_direction})"] } else { [] }
    danger_lines = if model.status == 1 and model.moves_left == 1 {
        ["Last chance: one move left!"]
    } else if model.status == 1 and model.moves_left == 2 {
        ["Danger: only two moves left."]
    } else {
        []
    }
    List.concat(List.concat(head_lines, last_lines), danger_lines)
}

## Typed input: aliases and button labels canonicalise to one command word;
## everything else reaches the shared dispatcher exactly as typed, token by
## token, so calculator, help, example and reset behaviour is unchanged.
clean_words : Str -> List(Str)
clean_words = |raw| List.fold(Str.split_on(Str.trim(raw), " "), [], |acc, word| if word == "" { acc } else { List.append(acc, word) })

join_words : List(Str), Str -> Str
join_words = |words, sep| List.fold(words, "", |acc, word| if acc == "" { word } else { "${acc}${sep}${word}" })

matches : Str, List(Str) -> Bool
matches = |word, aliases| List.any(aliases, |alias| alias == word)

canon : Str -> Str
canon = |word| if matches(word, ["challenge", "Challenge", "CHALLENGE", "[Challenge]", "play", "Play", "start", "Start", "quest", "Quest"]) {
    "challenge"
} else if matches(word, ["guess", "Guess", "try", "Try", "attempt", "bid"]) {
    "guess"
} else if matches(word, ["hint", "Hint", "HINT", "[Hint]", "clue", "Clue"]) {
    "hint"
} else if matches(word, ["undo", "Undo", "UNDO", "[Undo]", "back", "Back"]) {
    "undo"
} else if matches(word, ["next", "Next", "NEXT", "[Next]", "advance", "continue"]) {
    "next"
} else if matches(word, ["restart", "Restart", "retry", "Retry"]) {
    "restart"
} else if matches(word, ["giveup", "surrender"]) {
    "giveup"
} else if matches(word, ["score", "Score", "status", "Status"]) {
    "score"
} else if matches(word, ["reset", "Reset", "RESET", "[Reset]"]) {
    "reset"
} else if matches(word, ["help", "Help", "HELP", "[Help]"]) {
    "help"
} else if matches(word, ["example", "Example", "EXAMPLE"]) {
    "example"
} else if matches(word, ["grow", "Grow", "GROW"]) {
    "grow"
} else {
    word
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

## Calculator-only snapshots keep the legacy `grow ...` form byte for byte,
## and legacy snapshots still restore. Challenge snapshots prefix the same
## calculator part (when present) with the game fields and append the
## message, so a mid-game state round-trips exactly; the target is
## recomputed from the level, and large cent amounts split at 10^6.
snapshot_body : Model -> Str
snapshot_body = |m| {
    legacy = if m.years == 0 { "" } else { "grow ${decimal(m.principal)} ${decimal(m.rate)} ${m.years.to_str()} ${decimal(m.yearly)}" }
    if m.level == 0 {
        legacy
    } else {
        quest = "quest ${m.level.to_str()} ${(m.score / 1000000).to_str()} ${(m.score % 1000000).to_str()} ${m.moves_left.to_str()} ${m.guesses.to_str()} ${m.hints.to_str()} ${m.status.to_str()} ${(m.last_final / 1000000).to_str()} ${(m.last_final % 1000000).to_str()} ${flag_text(m.undoable)} ${m.prev_moves.to_str()} ${m.prev_guesses.to_str()} ${(m.prev_last / 1000000).to_str()} ${(m.prev_last % 1000000).to_str()} ${flag_text(m.ok)}"
        body = if legacy == "" { quest } else { "${quest} ${legacy}" }
        "${body} | ${m.message}"
    }
}

flag_text : Bool -> Str
flag_text = |flag| if flag { "1" } else { "0" }

snap_num : List(Str), U64 -> U64
snap_num = |words, index| Portions.amount(Commands.arg(words, index), 0)

restore_body : Str -> Model
restore_body = |text| {
    parts = Str.split_on(text, " | ")
    words = clean_words(List.get(parts, 0) ?? "")
    if Commands.arg(words, 0) == "quest" {
        restore_quest(words, parts)
    } else if Str.starts_with(text, "grow ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

restore_quest : List(Str), List(Str) -> Model
restore_quest = |words, parts| {
    level = snap_num(words, 1)
    score = if snap_num(words, 2) == Portions.invalid or snap_num(words, 3) == Portions.invalid { 0 } else { snap_num(words, 2) * 1000000 + snap_num(words, 3) }
    moves_left = snap_num(words, 4)
    guesses = snap_num(words, 5)
    hints = snap_num(words, 6)
    status = snap_num(words, 7)
    last_final = if snap_num(words, 8) == Portions.invalid or snap_num(words, 9) == Portions.invalid { 0 } else { snap_num(words, 8) * 1000000 + snap_num(words, 9) }
    undoable = snap_num(words, 10) == 1
    prev_moves = snap_num(words, 11)
    prev_guesses = snap_num(words, 12)
    prev_last = if snap_num(words, 13) == Portions.invalid or snap_num(words, 14) == Portions.invalid { 0 } else { snap_num(words, 13) * 1000000 + snap_num(words, 14) }
    ok = snap_num(words, 15) == 1
    numbers_ok = level != Portions.invalid and snap_num(words, 2) != Portions.invalid and snap_num(words, 3) != Portions.invalid and moves_left != Portions.invalid and guesses != Portions.invalid and hints != Portions.invalid and status != Portions.invalid and snap_num(words, 8) != Portions.invalid and snap_num(words, 9) != Portions.invalid and snap_num(words, 10) != Portions.invalid and prev_moves != Portions.invalid and prev_guesses != Portions.invalid and snap_num(words, 13) != Portions.invalid and snap_num(words, 14) != Portions.invalid and snap_num(words, 15) != Portions.invalid
    snap_base = if List.len(words) == 21 { apply(init(0), List.drop_first(words, 16)) } else { init(0) }
    message = if List.len(parts) > 1 { join_words(List.drop_first(parts, 1), " | ") } else { "Challenge restored." }
    if !(List.len(words) == 16 or List.len(words) == 21) or !numbers_ok or level == 0 or status < 1 or status > 3 or hints > 3 or (List.len(words) == 21 and !snap_base.ok) {
        init(0)
    } else {
        { ..snap_base, level, score, moves_left, target: level_target(level), guesses, hints, status, last_final, prev_moves, prev_guesses, prev_last, undoable, ok, message }
    }
}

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
# Challenge oracles by hand: level 1 secret is $50 a year at 5% for 5 years
# from $1,000, so 1000 -> 1100 -> 1205 -> 1315.25 -> 1431.0125 -> $1,552.56
# in 7 moves within 5%; level 2 is $100 a year at 7% for 6 years from
# $1,500, ending $2,966.42, in 6 moves within 4%.
expect update(init(0), 1, "challenge").target == 155256 and update(init(0), 1, "challenge").moves_left == 7 and update(init(0), 1, "challenge").status == 1
expect update(init(0), 1, "challenge").message == "Level 1 started: reach $1,552.56 in 7 moves. Banked score 0."
expect Str.contains(view(update(init(0), 1, "challenge")), "[Challenge] [Hint] [Undo] [Next] [Reset] [Help]")
expect Str.contains(view(update(init(0), 1, "challenge")), "Score 275 (banked 0 + up to 275) - moves left 7")
expect update(update(init(0), 1, "challenge"), 1, "guess 50 5 5").status == 2 and update(update(init(0), 1, "challenge"), 1, "guess 50 5 5").score == 250 and update(update(init(0), 1, "challenge"), 1, "guess 50 5 5").moves_left == 6
expect update(update(init(0), 1, "challenge"), 1, "guess 50 5 5").message == "You win! $1,552.56 is within 5% of target. Banked 250 points. Type next."
expect update(update(update(init(0), 1, "challenge"), 1, "guess 50 5 5"), 1, "next").level == 2 and update(update(update(init(0), 1, "challenge"), 1, "guess 50 5 5"), 1, "next").moves_left == 6 and update(update(update(init(0), 1, "challenge"), 1, "guess 50 5 5"), 1, "next").target == 296642 and update(update(update(init(0), 1, "challenge"), 1, "guess 50 5 5"), 1, "next").score == 250
expect Str.contains(view(update(update(update(init(0), 1, "challenge"), 1, "guess 50 5 5"), 1, "next")), "Within 4% wins")
expect update(update(init(0), 1, "challenge"), 1, "hint").hints == 1 and update(update(init(0), 1, "challenge"), 1, "hint").message == "Hint (-30 points): the secret runs for 5 years. 2 hints left."
expect Str.contains(view(update(update(init(0), 1, "challenge"), 1, "hint")), "Score 245 (banked 0 + up to 245) - moves left 7")
expect Str.contains(update(update(update(init(0), 1, "challenge"), 1, "hint"), 1, "hint").message, "the secret rate is 5.00% a year")
expect update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "undo").moves_left == 7 and update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "undo").guesses == 0 and update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "undo").message == "Undid your last guess. 7 moves left. Hint costs stay spent."
expect !update(update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "undo"), 1, "undo").ok
expect update(update(init(0), 1, "challenge"), 1, "guess 10 0 1").message == "Too low: $1,010.00, 34.9% under target. 6 moves left."
expect !update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "guess 10 0 1").ok and update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "guess 10 0 1").moves_left == 6
expect !update(init(0), 1, "guess 50 5 5").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect !update(update(init(0), 1, "challenge"), 1, "guess 50 25 5").ok and update(update(init(0), 1, "challenge"), 1, "guess 50 25 5").moves_left == 7
expect !update(update(init(0), 1, "challenge"), 1, "next").ok and !update(update(init(0), 1, "challenge"), 1, "challenge").ok
expect update(update(init(0), 1, "challenge"), 1, "score").message == "Score 275: banked 0 plus up to 275 on level 1. 7 moves left."
# Six far guesses leave one move and warn; the seventh loses and reveals.
expect Str.contains(view(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "guess 10 0 2"), 1, "guess 10 0 3"), 1, "guess 10 0 4"), 1, "guess 10 0 5"), 1, "guess 10 0 6")), "Last chance: one move left!")
expect update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "guess 10 0 2"), 1, "guess 10 0 3"), 1, "guess 10 0 4"), 1, "guess 10 0 5"), 1, "guess 10 0 6"), 1, "guess 10 0 7").status == 3 and update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "guess 10 0 2"), 1, "guess 10 0 3"), 1, "guess 10 0 4"), 1, "guess 10 0 5"), 1, "guess 10 0 6"), 1, "guess 10 0 7").score == 0
expect update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "guess 10 0 2"), 1, "guess 10 0 3"), 1, "guess 10 0 4"), 1, "guess 10 0 5"), 1, "guess 10 0 6"), 1, "guess 10 0 7").message == "You lose! Secret: $50.00 a year at 5.00% for 5 years. Retry: challenge."
expect update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "restart").moves_left == 7 and update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "restart").guesses == 0
expect update(update(init(0), 1, "challenge"), 1, "giveup").status == 3 and update(update(update(init(0), 1, "challenge"), 1, "giveup"), 1, "challenge").status == 1
# Aliases and button labels canonicalise; the calculator still works mid-game.
expect update(update(update(init(0), 1, "Play"), 1, "try 50 5 5"), 1, "Next").level == 2
expect update(update(init(0), 1, "[Challenge]"), 1, "[Hint]").hints == 1
expect update(update(init(0), 1, "challenge"), 1, "grow 1000 10 3 100").level == 1 and update(update(init(0), 1, "challenge"), 1, "grow 1000 10 3 100").moves_left == 7 and Str.contains(view(update(update(init(0), 1, "challenge"), 1, "grow 1000 10 3 100")), "$1,662.00 after 3 years")
expect restore_body("grow 10000.00 7.00 10 0.00") == example(init(0))
expect restore_body(snapshot_body(update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "hint"))) == update(update(update(init(0), 1, "challenge"), 1, "guess 10 0 1"), 1, "hint")
expect restore_body(snapshot_body(update(example(init(0)), 1, "challenge"))) == update(example(init(0)), 1, "challenge")
