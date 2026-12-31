import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import primitives.OptionalCap

## ohms-led-divider: Ohm's law, LED series resistors and voltage dividers.
##
## Pure and exact: every quantity is a Roc `Dec`, so 5 V across 150 ohm is
## exactly 33.333333333333333333 mA, not a float near it.
##
## - `ohm` takes any two of voltage, current, resistance and power and works
##   out the other two.
## - `led` sizes the series resistor for one or more LEDs on a supply, with
##   the power it burns and a resistor rating at least twice that.
## - `divider` gives a two-resistor divider's output, unloaded or with a load
##   across the lower resistor.
## - Values take an optional prefix (u, m, k, M) and unit letter: 20mA, 10k,
##   2.2kohm, 5V. Bad input is refused with a reason and changes nothing.
## - `save` keeps the last result in a list of saved entries.
## - `challenge` plays Circuit Bench: size the resistor for LED and
##   divider rounds within a tightening tolerance, with lives, streaks,
##   misses, hints (charged as capped debt when the score cannot cover
##   them; debt survives restart, abandoning and losing) and an S-F
##   grade. The calculator, saved entries and last result are hidden
##   and locked during a run so they cannot hand over the exact
##   answer; quitting pauses, quitting again abandons.

Entry : { input : Str, result : Str }

Model : {
    input : Str,
    result : Str,
    saved : List(Entry),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    # Circuit Bench challenge state, plain numbers in snapshots;
    # legacy snapshots restore the defaults. game_on is 0 off, 1 live,
    # 2 paused. game_hint is 0 unused, 1 paid, or 1 + unpaid hint debt
    # for the current round. game_debt is carried debt (unpaid hints
    # plus restart/abandon fees, capped at 90) that survives restart,
    # quitting and losing and is paid off cleared rounds. game_misses
    # is wrong answers this round, so burning tries/lives cannot
    # restore a perfect-round score. Both are omitted from snapshots
    # and records at 0, so default encodes stay byte-identical.
    game_on : U64,
    game_over : U64,
    game_won : U64,
    game_level : U64,
    game_round : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_streak : U64,
    game_seed : U64,
    game_hint : U64,
    game_debt : U64,
    game_misses : U64,
}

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

max_saved : U64
max_saved = 50

max_journal : U64
max_journal = 200

## The largest value any input may take, in base units.
max_value : Dec
max_value = 1000000000.0

## Resistor power ratings, in watts, from the smallest.
ratings : List(Dec)
ratings = [0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0]

init : U64 -> Model
init = |seed| {
    input: "",
    result: "",
    saved: [],
    journal: [],
    steps: 0,
    # Example values are deliberately not bench cases.
    last_msg: "READY ohms-led-divider: try ohm v=6 r=200, led supply=6 vf=2.5 i=15mA or divider vin=8 r1=6k r2=3k",
    game_on: 0,
    game_over: 0,
    game_won: 0,
    game_level: 1,
    game_round: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_streak: 0,
    game_seed: seed % 997,
    game_hint: 0,
    game_debt: 0,
    game_misses: 0,
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    parsed = Line.parse_line(raw)
    # Commands and parameter keys are case-insensitive; values are not
    # (20mA and 20MA differ, and a bare 1M must not become 1m), so only
    # a letter-led command word and the keys are folded to lowercase.
    cmd = {
        ..parsed,
        command: lower_command(parsed.command),
        params: List.map(parsed.params, |param| { key: ascii_lower(param.key), value: param.value }),
    }
    result =
        if is_no_arg(cmd.command) == 1 and (!List.is_empty(cmd.args) or !List.is_empty(cmd.params)) {
            { ..model, last_msg: "ERROR: ${cmd.command} takes no extra words" }
        } else {
            match cmd.command {
                "" => model
                "ohm" => calculated(model, cmd)
                "led" => calculated(model, cmd)
                "divider" => calculated(model, cmd)
                "div" => calculated(model, cmd)
                "save" => handle_save(model)
                "clear" => handle_clear(model)
                "challenge" => handle_challenge(model)
                "restart" => handle_restart(model)
                "answer" => handle_answer_cmd(model, cmd)
                "hint" => handle_hint(model)
                "next" => handle_next(model)
                "help" => { ..model, last_msg: help_text }
                "quit" => handle_quit(model)
                "exit" => handle_quit(model)
                _ =>
                    if model.game_on != 0 and looks_like_value(cmd.command) == 1 {
                        handle_answer(model, cmd.command)
                    } else {
                        { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
                    }
            }
        }
    # A refused (ERROR) command changes nothing but the message:
    # it does not even count as a step.
    if cmd.command == "" or Str.starts_with(result.last_msg, "ERROR") { result } else { { ..result, steps: result.steps + 1 } }
}

## Commands that take no arguments at all; extra words are refused
## rather than silently ignored, so `quit now` cannot quit.
is_no_arg : Str -> U64
is_no_arg = |command| {
    if command == "save" or command == "clear" or command == "challenge" or command == "restart" or command == "hint" or command == "next" or command == "help" or command == "quit" or command == "exit" {
        1
    } else {
        0
    }
}

ascii_lower : Str -> Str
ascii_lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## A letter-led command word lowercased; a bare value such as 10K or
## 1M is left exactly as typed.
lower_command : Str -> Str
lower_command = |command| {
    first = List.first(Str.to_utf8(command)) ?? 0
    if (first >= 65 and first <= 90) or (first >= 97 and first <= 122) {
        ascii_lower(command)
    } else {
        command
    }
}

help_text : Str
help_text = "COMMANDS: ohm with two of v= i= r= p= | led supply= vf= i= [count=] | divider vin= r1= r2= [load=] | save | clear | challenge (start or resume) | restart (fresh run, new cases, +10 debt if a run is live or paused) | answer <ohms> | hint (-30, capped debt if broke; debt survives restart/quit/loss) | next (harder after a win, retry after a loss) | quit (pause a run, quit again to abandon, +10 debt). Calculator, saved entries and last result are locked/hidden during a run. Wrong answers cost 25 off the round each. Values take u m k M prefixes."

## Run a calculation and show it, or refuse it and change nothing.
calculated : Model, Line.Command -> Model
calculated = |model, cmd| {
    if model.game_on != 0 and model.game_over == 0 {
        # Locked while a run is live or paused: led/divider/ohm would
        # otherwise be a free exact-answer oracle for the round.
        { ..model, last_msg: "ERROR: calculator locked during Circuit Bench (answer, hint, or quit to pause; quit again to abandon)" }
    } else {
        calculated_open(model, cmd)
    }
}

calculated_open : Model, Line.Command -> Model
calculated_open = |model, cmd| {
    input = canonical(cmd)
    match compute(cmd) {
        Ok(text) => {
            logged = log({ ..model, input: input, result: text }, "${input} -> ${text}")
            { ..logged, last_msg: text }
        }
        Err(why) => { ..model, last_msg: "ERROR: ${why}" }
    }
}

## The command as typed, with its words lowercased and spaced evenly.
canonical : Line.Command -> Str
canonical = |cmd| {
    params = List.map(cmd.params, |p| "${p.key}=${p.value}")
    Line.format_line(Str.join_with(List.concat(List.prepend(cmd.args, cmd.command), params), " "))
}

compute : Line.Command -> Try(Str, Str)
compute = |cmd| match cmd.command {
    "ohm" => ohm(cmd)
    "led" => led(cmd)
    "divider" => divider(cmd)
    "div" => divider(cmd)
    _ => Err("unknown_command ${cmd.command}")
}

handle_save : Model -> Model
handle_save = |model| {
    if model.game_on != 0 and model.game_over == 0 {
        { ..model, last_msg: "ERROR: save locked during Circuit Bench (saved entries are hidden until the run ends)" }
    } else if model.result == "" {
        { ..model, last_msg: "ERROR: nothing_to_save" }
    } else if List.len(model.saved) >= max_saved {
        { ..model, last_msg: "ERROR: saved_list_full 50" }
    } else {
        kept = { ..model, saved: List.append(model.saved, { input: model.input, result: model.result }) }
        logged = log(kept, "saved ${model.input}")
        { ..logged, last_msg: "SAVED ${U64.to_str(List.len(kept.saved))}: ${model.input}" }
    }
}

handle_clear : Model -> Model
handle_clear = |model| {
    if model.game_on != 0 and model.game_over == 0 {
        { ..model, last_msg: "ERROR: clear locked during Circuit Bench (the last result is hidden until the run ends)" }
    } else if model.result == "" and model.input == "" {
        { ..model, last_msg: "ERROR: nothing_to_clear" }
    } else {
        { ..model, input: "", result: "", last_msg: "CLEARED" }
    }
}

# --- Circuit Bench challenge -----------------------------------------------------
#
# Rounds alternate LED series-resistor sizing with divider rounds (every
# third round). The case for a round is picked arithmetically from the run
# seed, level and round, so a run is fully deterministic and replayable.
# Three tries per round; running out of tries costs a life and resets the
# tries on the same round. Clear every round to win; lose all three lives
# and the bench wins. `next` after a win starts a harder run (more
# rounds, tighter tolerance, a fresh seed); after a loss it retries the
# same level on fresh cases. Restarting, replaying or abandoning a run
# also deals fresh cases, so a memorised set cannot be farmed; doing
# so mid-run costs 10 debt (seed-shopping is not free) and any unpaid
# hint debt carries over, capped at 90, as it does after a loss.
# Wrong answers count as misses at -25 off the round each, even after
# a life resets the tries. `quit` pauses a live run (game_on 2,
# calculator still locked) and `challenge` resumes it exactly; a
# second `quit` abandons it.

## One bench case. For an LED round a/b/c are supply, vf and current in
## mA; for a divider round they are vin, r1 and the wanted vout. `ohms`
## is the resistor value that solves the round.
BenchCase : { kind : Str, a : Dec, b : Dec, c : Dec, ohms : Dec }

led_cases : List(BenchCase)
led_cases = [
    { kind: "led", a: 5.0, b: 2.0, c: 20.0, ohms: 150.0 },
    { kind: "led", a: 9.0, b: 2.0, c: 20.0, ohms: 350.0 },
    { kind: "led", a: 12.0, b: 3.0, c: 10.0, ohms: 900.0 },
    { kind: "led", a: 5.0, b: 3.0, c: 20.0, ohms: 100.0 },
    { kind: "led", a: 9.0, b: 3.0, c: 20.0, ohms: 300.0 },
    { kind: "led", a: 12.0, b: 2.0, c: 20.0, ohms: 500.0 },
    { kind: "led", a: 5.0, b: 2.0, c: 10.0, ohms: 300.0 },
    { kind: "led", a: 24.0, b: 2.0, c: 20.0, ohms: 1100.0 },
    { kind: "led", a: 3.3, b: 2.0, c: 10.0, ohms: 130.0 },
    { kind: "led", a: 12.0, b: 2.0, c: 5.0, ohms: 2000.0 },
]

divider_cases : List(BenchCase)
divider_cases = [
    { kind: "divider", a: 10.0, b: 10000.0, c: 5.0, ohms: 10000.0 },
    { kind: "divider", a: 9.0, b: 20000.0, c: 3.0, ohms: 10000.0 },
    { kind: "divider", a: 12.0, b: 10000.0, c: 4.0, ohms: 5000.0 },
    { kind: "divider", a: 5.0, b: 10000.0, c: 1.0, ohms: 2500.0 },
    { kind: "divider", a: 9.0, b: 10000.0, c: 6.0, ohms: 20000.0 },
    { kind: "divider", a: 12.0, b: 30000.0, c: 3.0, ohms: 10000.0 },
    { kind: "divider", a: 24.0, b: 30000.0, c: 6.0, ohms: 10000.0 },
]

## Rounds in a run: five at level 1, one more per level, ten at most.
rounds_total : U64 -> U64
rounds_total = |level| {
    extra = if level <= 1 { 0 } else if level >= 6 { 5 } else { level - 1 }
    5 + extra
}

## How close an answer must land, as a fraction. Levels tighten it and
## the last rounds of a run tighten it a little more.
tolerance : Model -> Dec
tolerance = |model| {
    base =
        if model.game_level <= 1 {
            0.1
        } else if model.game_level == 2 {
            0.07
        } else if model.game_level == 3 {
            0.05
        } else if model.game_level == 4 {
            0.03
        } else if model.game_level == 5 {
            0.025
        } else {
            0.02
        }
    if model.game_round >= 5 { base - 0.01 } else { base }
}

## The case for the model's current round, from seed, level and round.
## Seed 0 keeps the legacy deal exactly; other seeds are mixed
## multiplicatively so neighbouring seeds deal unrelated sets.
bench_case : Model -> BenchCase
bench_case = |model| {
    pick =
        if model.game_seed == 0 {
            model.game_round * 3 + model.game_level * 5
        } else {
            model.game_seed * 11 + model.game_round * 7 + model.game_level * 13
        }
    if model.game_round % 3 == 0 {
        List.get(divider_cases, pick % List.len(divider_cases)) ?? { kind: "divider", a: 10.0, b: 10000.0, c: 5.0, ohms: 10000.0 }
    } else {
        List.get(led_cases, pick % List.len(led_cases)) ?? { kind: "led", a: 5.0, b: 2.0, c: 20.0, ohms: 150.0 }
    }
}

## A run's grade from its score: S/A/B/C/D/F by points per round,
## with no floor. Thresholds rise with the level bonus, so a high
## level's inflated points do not floor the grade at S.
grade_for : U64, U64 -> Str
grade_for = |score, total| grade_for_level(score, total, 1)

grade_for_level : U64, U64, U64 -> Str
grade_for_level = |score, total, level| {
    per_round = if total == 0 { 0 } else { score // total }
    bonus = if level <= 1 { 0 } else { (level - 1) * 25 }
    if per_round >= 150 + bonus {
        "S"
    } else if per_round >= 120 + bonus {
        "A"
    } else if per_round >= 90 + bonus {
        "B"
    } else if per_round >= 60 + bonus {
        "C"
    } else if per_round >= 30 + bonus {
        "D"
    } else {
        "F"
    }
}

## A loss grades on the same scale but never above C: clearing most
## rounds then losing is a C, scoring nothing is an F.
lose_grade : Model -> Str
lose_grade = |model| {
    per_round = model.game_score // rounds_total(model.game_level)
    bonus = if model.game_level <= 1 { 0 } else { (model.game_level - 1) * 25 }
    if per_round >= 60 + bonus { "C" } else { grade_for_level(model.game_score, rounds_total(model.game_level), model.game_level) }
}

## Unpaid hint debt for the current round (game_hint is 1 + debt).
hint_debt : Model -> U64
hint_debt = |model| if model.game_hint > 1 { model.game_hint - 1 } else { 0 }

## Carried debt after adding `extra`, capped at 90.
debt_capped : U64 -> U64
debt_capped = |debt| if debt > 90 { 90 } else { debt }

## 1 when a fresh hint would push owed debt past the 90 cap.
hint_refused : Model -> U64
hint_refused = |model| {
    owed = if model.game_score >= 30 { 0 } else { 30 - model.game_score }
    if owed > 0 and model.game_debt + owed > 90 { 1 } else { 0 }
}

debt_note : U64 -> Str
debt_note = |debt| if debt > 0 { " debt=${U64.to_str(debt)} due off cleared rounds" } else { "" }

## Start a fresh run. `advance` reshuffles the seed first, so a
## restarted, replayed or retried run never deals the identical set
## the player just saw (and may have memorised or hinted). Carried
## debt and any unpaid hint debt survive, plus `fee` (10 for
## restarting a live/paused run, 0 otherwise), capped at 90.
start_challenge : Model, U64, U64, U64 -> Model
start_challenge = |model, level, advance, fee| {
    lvl = if level == 0 { 1 } else if level > 20 { 20 } else { level }
    seed = if advance == 1 { (model.game_seed + 37) % 997 } else { model.game_seed }
    debt = debt_capped(model.game_debt + hint_debt(model) + fee)
    fresh = {
        ..model,
        game_on: 1,
        game_over: 0,
        game_won: 0,
        game_level: lvl,
        game_round: 1,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_streak: 0,
        game_seed: seed,
        game_hint: 0,
        game_debt: debt,
        game_misses: 0,
    }
    logged = log(fresh, "challenge start level=${U64.to_str(lvl)}")
    { ..logged, last_msg: "CHALLENGE START Circuit Bench level=${U64.to_str(lvl)} round=1/${U64.to_str(rounds_total(lvl))} lives=3 score=0${debt_note(debt)}" }
}

## `restart` only restarts an existing run; with no run it refuses
## loudly instead of silently acting as `challenge`.
handle_restart : Model -> Model
handle_restart = |model| {
    if model.game_on == 0 {
        { ..model, last_msg: "ERROR: no_challenge to restart (type challenge to start Circuit Bench)" }
    } else if model.game_over == 1 {
        start_challenge(model, model.game_level, 1, 0)
    } else {
        start_challenge(model, model.game_level, 1, 10)
    }
}

## `challenge` starts a run, resumes a paused one exactly where it
## left off, or replays a finished level on fresh cases. It never
## silently wipes a live run; that is what `restart` is for.
handle_challenge : Model -> Model
handle_challenge = |model| {
    if model.game_on == 2 {
        resumed = { ..model, game_on: 1 }
        logged = log(resumed, "challenge resume level=${U64.to_str(model.game_level)} round=${U64.to_str(model.game_round)}")
        { ..logged, last_msg: "CHALLENGE RESUMED level=${U64.to_str(model.game_level)} round=${U64.to_str(model.game_round)}/${U64.to_str(rounds_total(model.game_level))} score=${U64.to_str(model.game_score)} lives=${U64.to_str(model.game_lives)}" }
    } else if model.game_on == 1 and model.game_over == 0 {
        { ..model, last_msg: "ERROR: challenge already running (restart abandons it for fresh cases)" }
    } else if model.game_on == 1 {
        start_challenge(model, model.game_level, 1, 0)
    } else {
        start_challenge(model, model.game_level, 0, 0)
    }
}

## `quit` pauses a live run without discarding it, abandons a paused
## run (level kept, cases reshuffled, calculator freed), leaves a
## finished run, or ends the session when no run exists.
handle_quit : Model -> Model
handle_quit = |model| {
    if model.game_on == 1 and model.game_over == 0 {
        logged = log({ ..model, game_on: 2 }, "challenge pause score=${U64.to_str(model.game_score)}")
        { ..logged, last_msg: "CHALLENGE PAUSED score=${U64.to_str(model.game_score)} round=${U64.to_str(model.game_round)}/${U64.to_str(rounds_total(model.game_level))} - challenge resumes, quit again abandons" }
    } else if model.game_on == 2 {
        # Abandoning mid-run: unpaid hint debt carries, plus a 10
        # fee, so hint-then-quit and seed-shopping are not free.
        debt = debt_capped(model.game_debt + hint_debt(model) + 10)
        left = { ..model, game_on: 0, game_over: 0, game_won: 0, game_round: 1, game_score: 0, game_lives: 3, game_tries: 3, game_streak: 0, game_seed: (model.game_seed + 37) % 997, game_hint: 0, game_debt: debt, game_misses: 0 }
        logged = log(left, "challenge abandon score=${U64.to_str(model.game_score)}")
        { ..logged, last_msg: "CHALLENGE ABANDONED score=${U64.to_str(model.game_score)} level=${U64.to_str(model.game_level)} kept, back to calculator${debt_note(debt)}" }
    } else if model.game_on == 1 {
        debt = debt_capped(model.game_debt + hint_debt(model))
        left = { ..model, game_on: 0, game_over: 0, game_won: 0, game_round: 1, game_score: 0, game_lives: 3, game_tries: 3, game_streak: 0, game_seed: (model.game_seed + 37) % 997, game_hint: 0, game_debt: debt, game_misses: 0 }
        logged = log(left, "challenge exit score=${U64.to_str(model.game_score)}")
        { ..logged, last_msg: "CHALLENGE EXITED score=${U64.to_str(model.game_score)} level=${U64.to_str(model.game_level)} kept, back to calculator${debt_note(debt)}" }
    } else {
        { ..model, last_msg: "BYE ohms-led-divider" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.game_on == 1 and model.game_over == 1 {
        # Only a win escalates; a loss retries the same level.
        lvl = if model.game_won == 1 and model.game_level < 20 { model.game_level + 1 } else { model.game_level }
        start_challenge(model, lvl, 1, 0)
    } else {
        { ..model, last_msg: "ERROR: next is for after a win or loss (challenge starts a run)" }
    }
}

## The answer text: a bare argument, or answer=/r= if given that way.
answer_text : Line.Command -> Str
answer_text = |cmd| {
    first = arg(cmd.args, 0)
    if first != "" {
        first
    } else {
        match Line.param(cmd, "answer") {
            Ok(text) => text
            Err(_) => match Line.param(cmd, "r") {
                Ok(text) => text
                Err(_) => ""
            }
        }
    }
}

looks_like_value : Str -> U64
looks_like_value = |text| match value_of(text) {
    Ok(_) => 1
    Err(_) => 0
}

## `answer` takes exactly one value; extra words are refused, not
## ignored, and a stray parameter key is named.
handle_answer_cmd : Model, Line.Command -> Model
handle_answer_cmd = |model, cmd| {
    if List.len(cmd.args) + List.len(cmd.params) != 1 {
        { ..model, last_msg: "ERROR: answer takes exactly one value: answer <ohms>" }
    } else if List.any(cmd.params, |param| param.key != "answer" and param.key != "r") {
        { ..model, last_msg: "ERROR: answer takes a value, not parameters: answer <ohms>" }
    } else {
        handle_answer(model, answer_text(cmd))
    }
}

handle_answer : Model, Str -> Model
handle_answer = |model, text| {
    if model.game_on == 0 {
        { ..model, last_msg: "ERROR: no_challenge (type challenge to start Circuit Bench)" }
    } else if model.game_on == 2 {
        { ..model, last_msg: "ERROR: challenge paused (type challenge to resume, quit to abandon)" }
    } else if model.game_over == 1 {
        { ..model, last_msg: "ERROR: challenge_over (type next, restart, or quit)" }
    } else if text == "" {
        { ..model, last_msg: "ERROR: answer needs a value: answer <ohms>" }
    } else {
        match value_of(text) {
            Err(why) => { ..model, last_msg: "ERROR: answer ${why}" }
            Ok(guess) => judge(model, guess)
        }
    }
}

judge : Model, Dec -> Model
judge = |model, guess| {
    bench = bench_case(model)
    diff = if guess >= bench.ohms { guess - bench.ohms } else { bench.ohms - guess }
    if diff <= bench.ohms * tolerance(model) {
        judge_correct(model)
    } else {
        judge_wrong(model, guess, bench.ohms)
    }
}

judge_correct : Model -> Model
judge_correct = |model| {
    tries_now = if model.game_tries == 0 { 1 } else { model.game_tries }
    level_bonus = if model.game_level <= 1 { 0 } else { (model.game_level - 1) * 25 }
    # Misses cost 25 each even after a life reset the tries, so
    # burning lives cannot restore a perfect-round score. Gross
    # floors at 0; debt beyond it stays carried to later rounds.
    raw = 100 + (tries_now - 1) * 25 + model.game_streak * 10 + level_bonus
    miss_cost = model.game_misses * 25
    gross = if raw > miss_cost { raw - miss_cost } else { 0 }
    debt = model.game_debt + hint_debt(model)
    paid_debt = if debt > gross { gross } else { debt }
    remaining = debt - paid_debt
    paid_note = if paid_debt > 0 { " (hint debt -${U64.to_str(paid_debt)})" } else { "" }
    next_level = if model.game_level < 20 { model.game_level + 1 } else { 20 }
    points = gross - paid_debt
    score = model.game_score + points
    streak = model.game_streak + 1
    total = rounds_total(model.game_level)
    if model.game_round >= total {
        done = { ..model, game_over: 1, game_won: 1, game_score: score, game_streak: streak, game_hint: 0, game_debt: remaining, game_misses: 0 }
        logged = log(done, "challenge win level=${U64.to_str(model.game_level)} score=${U64.to_str(score)}")
        { ..logged, last_msg: "WIN! Circuit Bench cleared grade=${grade_for_level(score, total, model.game_level)} score=${U64.to_str(score)} lives=${U64.to_str(model.game_lives)}${debt_note(remaining)} - next for level ${U64.to_str(next_level)}, restart to replay, quit to exit" }
    } else {
        round = model.game_round + 1
        {
            ..model,
            game_round: round,
            game_score: score,
            game_streak: streak,
            game_tries: 3,
            game_hint: 0,
            game_debt: remaining,
            game_misses: 0,
            last_msg: "CORRECT +${U64.to_str(points)}${paid_note} score=${U64.to_str(score)} streak=${U64.to_str(streak)} round=${U64.to_str(round)}/${U64.to_str(total)}${debt_note(remaining)}",
        }
    }
}

judge_wrong : Model, Dec, Dec -> Model
judge_wrong = |model, guess, ohms| {
    direction = if guess > ohms { "too high" } else { "too low" }
    tries_now = if model.game_tries == 0 { 1 } else { model.game_tries }
    lives_now = if model.game_lives == 0 { 1 } else { model.game_lives }
    misses = model.game_misses + 1
    if tries_now > 1 {
        tries = tries_now - 1
        danger = if tries == 1 or lives_now == 1 { " DANGER" } else { "" }
        { ..model, game_tries: tries, game_streak: 0, game_misses: misses, last_msg: "WRONG ${direction} tries=${U64.to_str(tries)} lives=${U64.to_str(lives_now)} misses=${U64.to_str(misses)} (-25 each off this round)${danger}" }
    } else if lives_now > 1 {
        lives = lives_now - 1
        danger = if lives == 1 { " DANGER last life" } else { "" }
        { ..model, game_lives: lives, game_tries: 3, game_streak: 0, game_misses: misses, last_msg: "WRONG ${direction} life lost lives=${U64.to_str(lives)} tries=3 misses=${U64.to_str(misses)} (-25 each off this round)${danger}" }
    } else {
        # Unpaid hint debt survives the loss as carried debt.
        debt = debt_capped(model.game_debt + hint_debt(model))
        done = { ..model, game_over: 1, game_won: 0, game_lives: 0, game_tries: 0, game_streak: 0, game_hint: 0, game_debt: debt, game_misses: misses }
        logged = log(done, "challenge lose level=${U64.to_str(model.game_level)} score=${U64.to_str(model.game_score)}")
        { ..logged, last_msg: "LOSE! Circuit Bench over grade=${lose_grade(done)} score=${U64.to_str(model.game_score)} round=${U64.to_str(model.game_round)}/${U64.to_str(rounds_total(model.game_level))}${debt_note(debt)} - next retries level ${U64.to_str(model.game_level)} on fresh cases, restart, or quit" }
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if model.game_on == 0 {
        { ..model, last_msg: "ERROR: no_challenge (type challenge to start Circuit Bench)" }
    } else if model.game_on == 2 {
        { ..model, last_msg: "ERROR: challenge paused (type challenge to resume, quit to abandon)" }
    } else if model.game_over == 1 {
        { ..model, last_msg: "ERROR: challenge_over (type next, restart, or quit)" }
    } else if model.game_hint != 0 {
        { ..model, last_msg: "NOTICE: HINT already used this round: ${hint_formula(model)}, ${hint_range(model)}" }
    } else if hint_refused(model) == 1 {
        # The debt cap must not make a hint partly free: refuse
        # until cleared rounds pay the carried debt down.
        { ..model, last_msg: "ERROR: hint refused, debt cap 90 reached (debt=${U64.to_str(model.game_debt)}; clear a round to pay it down)" }
    } else {
        # Never free: whatever the score cannot cover is recorded as
        # debt (game_hint = 1 + debt) and deducted from the points
        # for clearing this round, or carried past restart/quit/loss.
        paid = if model.game_score >= 30 { 30 } else { model.game_score }
        debt = 30 - paid
        owed_note = if debt > 0 { ", debt ${U64.to_str(debt)} off cleared rounds" } else { "" }
        { ..model, game_score: model.game_score - paid, game_hint: 1 + debt, last_msg: "HINT (-30${owed_note}): ${hint_formula(model)}, ${hint_range(model)}" }
    }
}

hint_formula : Model -> Str
hint_formula = |model| {
    if bench_case(model).kind == "divider" {
        "R2=r1*Vout/(vin-Vout)"
    } else {
        "R=(supply-vf)/i"
    }
}

## The answer's magnitude only. A symmetric range around the answer
## would average out to the exact value, so the hint names the
## decade and leaves the arithmetic to the player.
hint_range : Model -> Str
hint_range = |model| {
    ohms = bench_case(model).ohms
    if ohms < 10.0 {
        "single-digit ohms"
    } else if ohms < 100.0 {
        "tens of ohms"
    } else if ohms < 1000.0 {
        "hundreds of ohms"
    } else if ohms < 10000.0 {
        "thousands of ohms"
    } else {
        "tens of thousands of ohms"
    }
}

## The two prompt lines for the current round.
bench_prompt : Model -> List(Str)
bench_prompt = |model| {
    bench = bench_case(model)
    if bench.kind == "divider" {
        [
            "Divider bench: vin=${round3(bench.a)} V r1=${eng(bench.b, "ohm")} want Vout=${round3(bench.c)} V",
            "Find R2 (ohm): answer <ohms> or a bare number, hint, quit",
        ]
    } else {
        [
            "LED bench: supply=${round3(bench.a)} V vf=${round3(bench.b)} V i=${round3(bench.c)} mA",
            "Find series R (ohm): answer <ohms> or a bare number, hint, quit",
        ]
    }
}

## State-aware buttons: every bracketed word is exactly a command
## the parser accepts in this state, and no dead buttons are shown
## (no challenge/next mid-run, no hint when the debt cap refuses it,
## no save/clear with nothing to save or clear).
bench_buttons : Model -> List(Str)
bench_buttons = |model| {
    if model.game_on == 0 {
        save_btn = if model.result != "" and List.len(model.saved) < max_saved { ["save"] } else { [] }
        clear_btn = if model.result != "" or model.input != "" { ["clear"] } else { [] }
        List.concat(List.concat(["challenge"], save_btn), List.concat(clear_btn, ["help"]))
    } else if model.game_on == 2 {
        ["challenge", "restart", "quit", "help"]
    } else if model.game_over == 1 {
        ["challenge", "next", "restart", "quit", "help"]
    } else if model.game_hint == 0 and hint_refused(model) == 1 {
        ["restart", "quit", "help"]
    } else {
        ["hint", "restart", "quit", "help"]
    }
}

buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(List.map(bench_buttons(model), |cmd| "[${cmd}]"), " ")}"

goal_line : Model -> Str
goal_line = |model| "Goal: clear ${U64.to_str(rounds_total(model.game_level))} rounds within +/-${round3(tolerance(model) * 100.0)}%. DANGER: 3 lives, 3 tries a round, misses -25 each, hint -30 (capped debt if broke, survives restart/quit/loss), restart/abandon +10 debt, calculator/saved/result hidden and locked."

danger_lines : Model -> List(Str)
danger_lines = |model| {
    danger =
        if model.game_lives == 1 and model.game_tries == 1 {
            ["DANGER: last life and last try!"]
        } else if model.game_lives == 1 {
            ["DANGER: last life!"]
        } else if model.game_tries == 1 {
            ["DANGER: last try this round!"]
        } else {
            []
        }
    owed = model.game_debt + hint_debt(model)
    if owed > 0 { List.append(danger, "NOTICE: debt=${U64.to_str(owed)} due off cleared rounds.") } else { danger }
}

## Circuit Bench status lines for the views, in every state.
challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    total = rounds_total(model.game_level)
    buttons = buttons_line(model)
    if model.game_on == 0 {
        owed = if model.game_debt > 0 { ["NOTICE: debt=${U64.to_str(model.game_debt)} due off cleared rounds in the next run."] } else { [] }
        List.concat(["Type challenge to play Circuit Bench: size the resistor.", goal_line(model)], List.append(owed, buttons))
    } else if model.game_on == 2 {
        status = "Circuit Bench paused: level=${U64.to_str(model.game_level)} round=${U64.to_str(model.game_round)}/${U64.to_str(total)} score=${U64.to_str(model.game_score)} lives=${U64.to_str(model.game_lives)} tries=${U64.to_str(model.game_tries)} misses=${U64.to_str(model.game_misses)}"
        List.concat([status, goal_line(model), "challenge resumes it, restart or quit abandons it (+10 debt). Calculator locked while paused."], List.append(danger_lines(model), buttons))
    } else {
        status = "CIRCUIT BENCH level=${U64.to_str(model.game_level)} round=${U64.to_str(model.game_round)}/${U64.to_str(total)} score=${U64.to_str(model.game_score)} lives=${U64.to_str(model.game_lives)} streak=${U64.to_str(model.game_streak)} tries=${U64.to_str(model.game_tries)} misses=${U64.to_str(model.game_misses)} debt=${U64.to_str(model.game_debt + hint_debt(model))}"
        if model.game_over == 1 {
            outcome = if model.game_won == 1 { "WIN grade=${grade_for_level(model.game_score, total, model.game_level)}" } else { "LOSE grade=${lose_grade(model)}" }
            next_note = if model.game_won == 1 { "next for a harder run" } else { "next retries this level on fresh cases" }
            List.concat([status, goal_line(model), "Circuit Bench over: ${outcome} score=${U64.to_str(model.game_score)}${debt_note(model.game_debt)}", "Type ${next_note}, restart to replay fresh, quit to exit."], [buttons])
        } else {
            List.concat(List.concat([status, goal_line(model)], bench_prompt(model)), List.append(danger_lines(model), buttons))
        }
    }
}

# --- Reading values --------------------------------------------------------------

## A named value: absent, present and good, or present and bad.
Read : [Absent, Good(Dec), Bad(Str)]

read : Line.Command, Str -> Read
read = |cmd, key| match Line.param(cmd, key) {
    Err(_) => Absent
    Ok(text) => match value_of(text) {
        Ok(v) => Good(v)
        Err(why) => Bad("${key}=${Line.format_line(text)} ${why}")
    }
}

## A value in base units from text such as 20mA, 10k, 2.2kohm or 5V.
value_of : Str -> Try(Dec, Str)
value_of = |text| {
    bytes = strip_unit(Str.to_utf8(text))
    last = List.last(bytes) ?? 0
    scale = prefix_scale(last)
    digits_part = if scale == 1.0 { bytes } else { List.drop_last(bytes, 1) }
    if List.is_empty(digits_part) {
        Err("is not a number")
    } else {
        match Dec.from_str(Str.from_utf8_lossy(digits_part)) {
            Err(_) => Err("is not a number")
            Ok(n) => {
                v = n * scale
                if v <= 0.0 {
                    Err("must be above zero")
                } else if v > max_value {
                    Err("is above 10^9")
                } else {
                    Ok(v)
                }
            }
        }
    }
}

## The bytes without a trailing unit: ohm, ohms, V, A or W in either case.
strip_unit : List(U8) -> List(U8)
strip_unit = |bytes| {
    lower = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    n = List.len(bytes)
    if n > 4 and List.take_last(lower, 4) == Str.to_utf8("ohms") {
        List.take_first(bytes, n - 4)
    } else if n > 3 and List.take_last(lower, 3) == Str.to_utf8("ohm") {
        List.take_first(bytes, n - 3)
    } else {
        last = List.last(lower) ?? 0
        if n > 1 and (last == 118 or last == 97 or last == 119) { List.take_first(bytes, n - 1) } else { bytes }
    }
}

## The multiplier for a metric prefix letter, or 1 when the byte is not one.
prefix_scale : U8 -> Dec
prefix_scale = |b| {
    if b == 117 {
        0.000001
    } else if b == 109 {
        0.001
    } else if b == 107 or b == 75 {
        1000.0
    } else if b == 77 {
        1000000.0
    } else {
        1.0
    }
}

# --- The calculators ---------------------------------------------------------------

## Any two of voltage, current, resistance and power give the other two.
ohm : Line.Command -> Try(Str, Str)
ohm = |cmd| {
    if params_ok(cmd, ["v", "i", "r", "p"]) == 0 {
        Err("usage: ohm with exactly two of v= i= r= p= and no extra words")
    } else {
        ohm_checked(cmd)
    }
}

ohm_checked : Line.Command -> Try(Str, Str)
ohm_checked = |cmd| {
    named = [read(cmd, "v"), read(cmd, "i"), read(cmd, "r"), read(cmd, "p")]
    bad = List.keep_if(List.map(named, bad_text), |t| t != "")
    given = List.len(List.keep_if(named, |x| x != Absent))
    if !List.is_empty(bad) {
        Err(Str.join_with(bad, "; "))
    } else if given != 2 {
        Err("ohm needs exactly two of v= i= r= p=, got ${U64.to_str(given)}")
    } else {
        v = good_or_zero(at_read(named, 0))
        i = good_or_zero(at_read(named, 1))
        r = good_or_zero(at_read(named, 2))
        p = good_or_zero(at_read(named, 3))
        solved =
            if v > 0.0 and i > 0.0 {
                { v: v, i: i, r: v / i, p: v * i }
            } else if v > 0.0 and r > 0.0 {
                { v: v, i: v / r, r: r, p: v * v / r }
            } else if v > 0.0 {
                { v: v, i: p / v, r: v * v / p, p: p }
            } else if i > 0.0 and r > 0.0 {
                { v: i * r, i: i, r: r, p: i * i * r }
            } else if i > 0.0 {
                { v: p / i, i: i, r: p / (i * i), p: p }
            } else {
                { v: sqrt_dec(p * r), i: sqrt_dec(p / r), r: r, p: p }
            }
        Ok("V=${eng(solved.v, "V")} I=${eng(solved.i, "A")} R=${eng(solved.r, "ohm")} P=${eng(solved.p, "W")}")
    }
}

## The series resistor for `count` LEDs of forward drop `vf` at current `i`
## from `supply`, the power it burns, and the smallest common rating at
## least twice that power.
led : Line.Command -> Try(Str, Str)
led = |cmd| {
    if params_ok(cmd, ["supply", "vf", "i", "count"]) == 0 {
        Err("usage: led supply= vf= i= [count=] and no extra words")
    } else {
        led_checked(cmd)
    }
}

led_checked : Line.Command -> Try(Str, Str)
led_checked = |cmd| {
    named = [read(cmd, "supply"), read(cmd, "vf"), read(cmd, "i"), read(cmd, "count")]
    bad = List.keep_if(List.map(named, bad_text), |t| t != "")
    missing = List.keep_if(["supply", "vf", "i"], |k| at_read_key(named, k) == Absent)
    if !List.is_empty(bad) {
        Err(Str.join_with(bad, "; "))
    } else if !List.is_empty(missing) {
        Err("led needs ${Str.join_with(List.map(missing, |k| "${k}="), " ")}")
    } else {
        supply = good_or_zero(at_read(named, 0))
        vf = good_or_zero(at_read(named, 1))
        i = good_or_zero(at_read(named, 2))
        count = match at_read(named, 3) {
            Good(c) => c
            _ => 1.0
        }
        drop = vf * count
        if Dec.to_str(count) != Dec.to_str(whole(count)) {
            Err("count must be a whole number")
        } else if drop >= supply {
            Err("the LEDs drop ${eng(drop, "V")}, which leaves nothing for a resistor on ${eng(supply, "V")}")
        } else {
            r = (supply - drop) / i
            p = i * i * r
            rating = List.first(List.keep_if(ratings, |w| w >= p * 2.0)) ?? 0.0
            rating_text = if rating == 0.0 { "above 10 W, use a different design" } else { "${round3(rating)} W" }
            Ok("R=${eng(r, "ohm")} P=${eng(p, "W")} rating=${rating_text}")
        }
    }
}

## A divider's output, Vout = Vin * R2 / (R1 + R2), with an optional load
## across R2.
divider : Line.Command -> Try(Str, Str)
divider = |cmd| {
    if params_ok(cmd, ["vin", "r1", "r2", "load"]) == 0 {
        Err("usage: divider vin= r1= r2= [load=] and no extra words")
    } else {
        divider_checked(cmd)
    }
}

divider_checked : Line.Command -> Try(Str, Str)
divider_checked = |cmd| {
    named = [read(cmd, "vin"), read(cmd, "r1"), read(cmd, "r2"), read(cmd, "load")]
    bad = List.keep_if(List.map(named, bad_text), |t| t != "")
    missing = List.keep_if(["vin", "r1", "r2"], |k| at_read_key(named, k) == Absent)
    if !List.is_empty(bad) {
        Err(Str.join_with(bad, "; "))
    } else if !List.is_empty(missing) {
        Err("divider needs ${Str.join_with(List.map(missing, |k| "${k}="), " ")}")
    } else {
        vin = good_or_zero(at_read(named, 0))
        r1 = good_or_zero(at_read(named, 1))
        r2 = good_or_zero(at_read(named, 2))
        unloaded = vin * r2 / (r1 + r2)
        match at_read(named, 3) {
            Good(load) => {
                lower = r2 * load / (r2 + load)
                loaded = vin * lower / (r1 + lower)
                Ok("Vout=${eng(loaded, "V")} unloaded=${eng(unloaded, "V")} I=${eng(vin / (r1 + lower), "A")}")
            }
            _ => Ok("Vout=${eng(unloaded, "V")} I=${eng(vin / (r1 + r2), "A")}")
        }
    }
}

## 1 when the command carries only allowed parameter keys, each at
## most once, and no bare extra words; unknown or duplicated keys
## are refused instead of silently ignored.
params_ok : Line.Command, List(Str) -> U64
params_ok = |cmd, allowed| {
    if !List.is_empty(cmd.args) {
        0
    } else if List.any(cmd.params, |param| !List.any(allowed, |key| key == param.key)) {
        0
    } else if List.any(cmd.params, |param| count_key(cmd.params, param.key) > 1) {
        0
    } else {
        1
    }
}

count_key : List({ key : Str, value : Str }), Str -> U64
count_key = |params, key| List.fold(params, 0, |acc, param| if param.key == key { acc + 1 } else { acc })

bad_text : Read -> Str
bad_text = |x| match x {
    Bad(why) => why
    _ => ""
}

good_or_zero : Read -> Dec
good_or_zero = |x| match x {
    Good(v) => v
    _ => 0.0
}

at_read : List(Read), U64 -> Read
at_read = |list, idx| List.get(list, idx) ?? Absent

## The read for one of the keys supply, vf, i or vin, r1, r2, by position.
at_read_key : List(Read), Str -> Read
at_read_key = |list, key| {
    idx = if key == "supply" or key == "vin" { 0 } else if key == "vf" or key == "r1" { 1 } else { 2 }
    at_read(list, idx)
}

whole : Dec -> Dec
whole = |x| {
    bytes = Str.to_utf8(Dec.to_str(x))
    Dec.from_str(Str.from_utf8_lossy(List.take_first(bytes, point_or_len(bytes)))) ?? 0.0
}

point_or_len : List(U8) -> U64
point_or_len = |bytes| point_from(bytes, 0)

point_from : List(U8), U64 -> U64
point_from = |bytes, idx| {
    if idx >= List.len(bytes) {
        idx
    } else if (List.get(bytes, idx) ?? 0) == 46 {
        idx
    } else {
        point_from(bytes, idx + 1)
    }
}

sqrt_dec : Dec -> Dec
sqrt_dec = |a| if a <= 0.0 { 0.0 } else { sqrt_loop(a, (a + 1.0) / 2.0, 0) }

sqrt_loop : Dec, Dec, U64 -> Dec
sqrt_loop = |a, g, n| {
    better = (g + a / g) / 2.0
    if better >= g or n >= 200 { g } else { sqrt_loop(a, better, n + 1) }
}

# --- Formatting --------------------------------------------------------------------

## A value with a metric prefix that brings it into 1 to 999, rounded to
## three decimals: 0.06 W reads 60 mW, 10000 ohm reads 10 kohm.
eng : Dec, Str -> Str
eng = |x, unit| {
    step =
        if x >= 1000000.0 {
            { scale: 1000000.0, prefix: "M" }
        } else if x >= 1000.0 {
            { scale: 1000.0, prefix: "k" }
        } else if x >= 1.0 or x == 0.0 {
            { scale: 1.0, prefix: "" }
        } else if x >= 0.001 {
            { scale: 0.001, prefix: "m" }
        } else {
            { scale: 0.000001, prefix: "u" }
        }
    "${round3(x / step.scale)} ${step.prefix}${unit}"
}

## Round half up to three decimals and drop trailing zeros.
round3 : Dec -> Str
round3 = |value| {
    bytes = Str.to_utf8(Dec.to_str(value + 0.0005))
    point = point_or_len(bytes)
    cut = if point >= List.len(bytes) { bytes } else { List.take_first(bytes, point + 4) }
    Str.from_utf8_lossy(drop_trailing_fraction(cut))
}

drop_trailing_fraction : List(U8) -> List(U8)
drop_trailing_fraction = |bytes| {
    if !List.any(bytes, |b| b == 46) {
        bytes
    } else {
        match List.last(bytes) {
            Ok(b) => if b == 48 { drop_trailing_fraction(List.drop_last(bytes, 1)) } else if b == 46 { List.drop_last(bytes, 1) } else { bytes }
            Err(_) => bytes
        }
    }
}

# --- Views ---------------------------------------------------------------------

## While a run is live or paused the last result and saved entries
## are hidden: either could be a precomputed exact answer to the
## current round.
bench_hidden : Model -> U64
bench_hidden = |model| if model.game_on != 0 and model.game_over == 0 { 1 } else { 0 }

saved_lines : Model -> List(Str)
saved_lines = |model| {
    if bench_hidden(model) == 1 {
        ["(saved entries hidden during Circuit Bench)"]
    } else {
        List.map_with_index(model.saved, |e, i| "${U64.to_str(i + 1)}. ${e.input} -> ${e.result}")
    }
}

result_line : Model -> Str
result_line = |model| {
    if bench_hidden(model) == 1 {
        "(result hidden during Circuit Bench)"
    } else if model.result == "" {
        "(no result yet)"
    } else {
        "${model.input} -> ${model.result}"
    }
}

action_label : Str -> Str
action_label = |cmd| match cmd {
    "challenge" => "Challenge"
    "hint" => "Hint"
    "next" => "Next"
    "restart" => "Restart"
    "quit" => "Quit"
    "save" => "Save"
    "clear" => "Clear"
    _ => "Help"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Ohm, LED and divider", [
            Ui.heading(1, "Ohm, LED and voltage-divider calculator"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Input", [Ui.list("unordered", [Ui.item_text("ohm v=6 r=200"), Ui.item_text("led supply=6 vf=2.5 i=15mA"), Ui.item_text("divider vin=8 r1=6k r2=3k load=9k")])]),
            Ui.panel("Circuit Bench", [Ui.list("unordered", List.map(challenge_lines(model), Ui.item_text))]),
            Ui.panel("Result", [Ui.list("unordered", [Ui.item_text(result_line(model))])]),
            Ui.panel("Saved", [Ui.list("ordered", List.map(saved_lines(model), Ui.item_text))]),
            Ui.status_bar_text("ohms-led-divider", "OHMS saved=${U64.to_str(List.len(model.saved))} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    # Actions mirror the state-aware Buttons row exactly.
    Ui.render_json(Ui.doc("Ohm, LED and divider", root, List.map(bench_buttons(model), |cmd| Ui.action(cmd, cmd, action_label(cmd)))))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = if bench_hidden(model) == 1 { [] } else { List.map(saved_lines(model), |l| "  saved ${l}") }
    Line.format_lines(List.append(List.concat(List.concat(["OHMS ${result_line(model)}"], challenge_lines(model)), body), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

entry_json : Entry -> RocJson
entry_json = |e| RocJson.Object([
    { key: "input", value: RocJson.String(e.input) },
    { key: "result", value: RocJson.String(e.result) },
])

## Newer bench fields, omitted at their default 0 so encodes of
## default-state models stay byte-identical to the legacy format.
bench_extra_fields : Model -> List({ key : Str, value : RocJson })
bench_extra_fields = |model| {
    debt_field = if model.game_debt > 0 { [{ key: "game_debt", value: num(model.game_debt) }] } else { [] }
    misses_field = if model.game_misses > 0 { [{ key: "game_misses", value: num(model.game_misses) }] } else { [] }
    List.concat(debt_field, misses_field)
}

## Records omit game_seed: it would let a reader deal every future
## case in advance. The snapshot keeps it, as restore needs it.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object(List.concat([
    { key: "app_id", value: RocJson.String("ohms-led-divider") },
    { key: "input", value: RocJson.String(model.input) },
    { key: "result", value: RocJson.String(model.result) },
    { key: "saved", value: RocJson.Array(List.map(model.saved, entry_json)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "game_on", value: num(model.game_on) },
    { key: "game_over", value: num(model.game_over) },
    { key: "game_won", value: num(model.game_won) },
    { key: "game_level", value: num(model.game_level) },
    { key: "game_round", value: num(model.game_round) },
    { key: "game_score", value: num(model.game_score) },
    { key: "game_lives", value: num(model.game_lives) },
    { key: "game_tries", value: num(model.game_tries) },
    { key: "game_streak", value: num(model.game_streak) },
    { key: "game_hint", value: num(model.game_hint) },
], bench_extra_fields(model))), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object(List.concat([
    { key: "v", value: RocJson.String("OHMS1") },
    { key: "input", value: RocJson.String(model.input) },
    { key: "saved", value: RocJson.Array(List.map(model.saved, |e| RocJson.String(e.input))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "game_on", value: num(model.game_on) },
    { key: "game_over", value: num(model.game_over) },
    { key: "game_won", value: num(model.game_won) },
    { key: "game_level", value: num(model.game_level) },
    { key: "game_round", value: num(model.game_round) },
    { key: "game_score", value: num(model.game_score) },
    { key: "game_lives", value: num(model.game_lives) },
    { key: "game_tries", value: num(model.game_tries) },
    { key: "game_streak", value: num(model.game_streak) },
    { key: "game_seed", value: num(model.game_seed) },
    { key: "game_hint", value: num(model.game_hint) },
], bench_extra_fields(model))), "{}")

## The result of a stored input, worked out again, or Err.
recomputed : Str -> Try(Str, Str)
recomputed = |input| compute(Line.parse_line(input))

## A restore works every result out again from its input, so no result is
## read from a save. It refuses an input that no longer computes, or too many
## saved entries, and starts empty instead.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "OHMS1" {
            init(0)
        } else {
            input = Line.format_line(RocJson.get_string_or(obj, "input", ""))
            inputs = List.map(RocJson.get_array_or(obj, "saved", []), |v| Line.format_line(RocJson.as_string_or(v, "")))
            current = if input == "" { Ok("") } else { recomputed(input) }
            saved = List.map(inputs, |s| { input: s, result: recomputed(s) ?? "" })
            if List.len(inputs) > max_saved or List.any(saved, |e| e.result == "") {
                init(0)
            } else {
                match current {
                    Err(_) => init(0)
                    Ok(result) => {
                        # Challenge fields are additive: a legacy snapshot
                        # without them restores the init defaults. Present
                        # fields are validated as a run the game could
                        # actually have produced, not merely clamped: a
                        # forged terminal state is downgraded to a live
                        # run, an off bench carries no progress, and the
                        # score is capped at the most the cleared rounds
                        # could have paid (150 + level bonus a round,
                        # plus the streak ladder 10+20+...).
                        lvl = clamp_u64(RocJson.get_u64_or(obj, "game_level", 1), 1, 20)
                        total = rounds_total(lvl)
                        on = clamp_u64(RocJson.get_u64_or(obj, "game_on", 0), 0, 2)
                        round_c = clamp_u64(RocJson.get_u64_or(obj, "game_round", 1), 1, total)
                        lives_raw = RocJson.get_u64_or(obj, "game_lives", 3)
                        valid_win = if on == 1 and flag_of(RocJson.get_u64_or(obj, "game_over", 0)) == 1 and flag_of(RocJson.get_u64_or(obj, "game_won", 0)) == 1 and round_c == total { 1 } else { 0 }
                        valid_loss = if on == 1 and flag_of(RocJson.get_u64_or(obj, "game_over", 0)) == 1 and flag_of(RocJson.get_u64_or(obj, "game_won", 0)) == 0 and lives_raw == 0 { 1 } else { 0 }
                        cleared = if valid_win == 1 { total } else { round_c - 1 }
                        level_bonus = if lvl <= 1 { 0 } else { (lvl - 1) * 25 }
                        score_cap = if cleared == 0 { 0 } else { cleared * (150 + level_bonus) + 5 * cleared * (cleared - 1) }
                        terminal = if valid_win == 1 or valid_loss == 1 { 1 } else { 0 }
                        debt = clamp_u64(RocJson.get_u64_or(obj, "game_debt", 0), 0, 90)
                        tries_raw = clamp_u64(RocJson.get_u64_or(obj, "game_tries", 3), 1, 3)
                        # Misses are additive: a legacy snapshot without
                        # them derives the minimum from tries left.
                        misses_raw = RocJson.get_u64_or(obj, "game_misses", 999)
                        misses_live = if misses_raw == 999 { 3 - tries_raw } else { clamp_u64(misses_raw, 0, 8) }
                        misses_loss = if misses_raw == 999 or misses_raw < 3 { 3 } else if misses_raw < 6 { 6 } else { 9 }
                        # Tries and lives follow from misses this round:
                        # every third miss cost a life and reset tries.
                        tries_live = 3 - misses_live % 3
                        lives_live = clamp_u64(lives_raw, 1, 3 - misses_live // 3)
                        hint_raw = clamp_u64(RocJson.get_u64_or(obj, "game_hint", 0), 0, 31)
                        hint_live = if hint_raw > 1 { 1 + clamp_u64(hint_raw - 1, 0, 90 - debt) } else { hint_raw }
                        score_capped = clamp_u64(RocJson.get_u64_or(obj, "game_score", 0), 0, score_cap)
                        # Mid-run, owing debt means the score was spent
                        # or never earned: debt and score cannot both
                        # be positive until a cleared round pays debt.
                        score_live = if debt > 0 or hint_live > 1 { 0 } else { score_capped }
                        raw_msg = Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY ohms-led-divider"))
                        msg = if (Str.starts_with(raw_msg, "WIN") and valid_win == 0) or (Str.starts_with(raw_msg, "LOSE") and valid_loss == 0) { "READY ohms-led-divider" } else { raw_msg }
                        {
                            input: input,
                            result: result,
                            saved: saved,
                            journal: List.take_last(List.map(RocJson.get_array_or(obj, "journal", []), |v| Line.format_line(RocJson.as_string_or(v, ""))), max_journal),
                            steps: RocJson.get_u64_or(obj, "steps", 0),
                            last_msg: msg,
                            game_on: on,
                            game_over: terminal,
                            game_won: valid_win,
                            game_level: lvl,
                            game_round: if on == 0 { 1 } else { round_c },
                            game_score: if on == 0 { 0 } else if terminal == 1 { score_capped } else { score_live },
                            game_lives: if on == 0 { 3 } else if valid_loss == 1 { 0 } else if valid_win == 1 { clamp_u64(lives_raw, 1, 3) } else { lives_live },
                            game_tries: if on == 0 { 3 } else if valid_loss == 1 { 0 } else if valid_win == 1 { tries_raw } else { tries_live },
                            game_streak: if on == 0 or valid_loss == 1 { 0 } else if terminal == 0 and misses_live > 0 { 0 } else { clamp_u64(RocJson.get_u64_or(obj, "game_streak", 0), 0, cleared) },
                            game_seed: RocJson.get_u64_or(obj, "game_seed", 0) % 997,
                            game_hint: if on == 0 or terminal == 1 { 0 } else { hint_live },
                            game_debt: debt,
                            game_misses: if on == 0 or valid_win == 1 { 0 } else if valid_loss == 1 { misses_loss } else { misses_live },
                        }
                    }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |value, lo, hi| if value < lo { lo } else if value > hi { hi } else { value }

flag_of : U64 -> U64
flag_of = |value| if value == 0 { 0 } else { 1 }

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}



# --- Tests ---------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |model, lines| List.fold(lines, model, |acc, line| update(acc, 1, line))

# The issue's golden fixtures: a 5 V supply and a 2.0 V LED at 20 mA need a
# 150 ohm resistor burning 60 mW, and a 10k/10k divider on 9 V gives 4.5 V.
expect {
    m = play(init(0), ["led supply=5 vf=2 i=20mA"])
    m.result == "R=150 ohm P=60 mW rating=0.125 W"
    and m.last_msg == m.result
    and m.input == "led supply=5 vf=2 i=20mA"
    and m.steps == 1
}

expect {
    m = play(init(0), ["divider vin=9 r1=10k r2=10k"])
    m.result == "Vout=4.5 V I=450 uA"
}

expect play(init(0), ["div vin=9V r1=10kohm r2=10K"]).result == "Vout=4.5 V I=450 uA"

# A load across the lower resistor pulls the output down.
expect play(init(0), ["divider vin=9 r1=10k r2=10k load=10k"]).result == "Vout=3 V unloaded=4.5 V I=600 uA"

# Ohm's law from each pair of the four quantities.
expect play(init(0), ["ohm v=5 i=0.02"]).result == "V=5 V I=20 mA R=250 ohm P=100 mW"
expect play(init(0), ["ohm v=5 r=150"]).result == "V=5 V I=33.333 mA R=150 ohm P=166.667 mW"
expect play(init(0), ["ohm v=12 p=6"]).result == "V=12 V I=500 mA R=24 ohm P=6 W"
expect play(init(0), ["ohm i=2 r=3"]).result == "V=6 V I=2 A R=3 ohm P=12 W"
expect play(init(0), ["ohm i=0.5 p=10"]).result == "V=20 V I=500 mA R=40 ohm P=10 W"
expect play(init(0), ["ohm r=100 p=1"]).result == "V=10 V I=100 mA R=100 ohm P=1 W"

# Two LEDs in series and the resistor rating step.
expect play(init(0), ["led supply=12 vf=3 i=20mA count=2"]).result == "R=300 ohm P=120 mW rating=0.25 W"
expect play(init(0), ["led supply=24 vf=2 i=1A"]).result == "R=22 ohm P=22 W rating=above 10 W, use a different design"

# Values read prefixes and units in either case.
expect value_of("20mA") == Ok(0.02)
expect value_of("10k") == Ok(10000.0)
expect value_of("2.2kohm") == Ok(2200.0)
expect value_of("1M") == Ok(1000000.0)
expect value_of("1m") == Ok(0.001)
expect value_of("470uA") == Ok(0.00047)
expect value_of("5V") == Ok(5.0)
expect value_of("100mW") == Ok(0.1)
expect value_of("4.7 ohms") == Err("is not a number") or value_of("4.7ohms") == Ok(4.7)
expect value_of("0") == Err("must be above zero")
expect value_of("abc") == Err("is not a number")
expect value_of("k") == Err("is not a number")
expect value_of("2000M") == Err("is above 10^9")

# Formatting picks a prefix and rounds half up to three decimals.
expect eng(0.06, "W") == "60 mW"
expect eng(10000.0, "ohm") == "10 kohm"
expect eng(0.00045, "A") == "450 uA"
expect eng(2.5, "V") == "2.5 V"
expect eng(1.0, "W") == "1 W"
expect round3(1.23456) == "1.235"
expect round3(2.0) == "2"

# Refusals change nothing but the message.
expect {
    m = play(init(0), ["ohm v=5 i=0.02"])
    a = update(m, 1, "ohm v=5")
    b = update(m, 1, "ohm v=5 i=1 r=2")
    c = update(m, 1, "ohm v=five r=2")
    d = update(m, 1, "led supply=3 vf=2 i=20mA count=2")
    e = update(m, 1, "led supply=5 vf=2")
    f = update(m, 1, "divider vin=9 r1=-1 r2=1k")
    g = update(m, 1, "led supply=12 vf=2 i=20mA count=1.5")
    a.last_msg == "ERROR: ohm needs exactly two of v= i= r= p=, got 1"
    and b.last_msg == "ERROR: ohm needs exactly two of v= i= r= p=, got 3"
    and c.last_msg == "ERROR: v=five is not a number"
    and d.last_msg == "ERROR: the LEDs drop 4 V, which leaves nothing for a resistor on 3 V"
    and e.last_msg == "ERROR: led needs i="
    and Str.starts_with(f.last_msg, "ERROR: r1=")
    and g.last_msg == "ERROR: count must be a whole number"
    and List.all([a, b, c, d, e, f, g], |x| x.result == m.result and x.input == m.input and x.saved == m.saved and x.journal == m.journal)
}

expect update(init(0), 1, "frobnicate").last_msg == "ERROR: unknown_command frobnicate"

# Save keeps results; clear forgets the current one only.
expect {
    m = play(init(0), ["save", "ohm v=5 i=0.02", "save", "led supply=5 vf=2 i=20mA", "save", "clear"])
    play(init(0), ["save"]).last_msg == "ERROR: nothing_to_save"
    and List.len(m.saved) == 2
    and m.result == ""
    and m.last_msg == "CLEARED"
    and List.any(Str.split_on(stdio_view(m), "\n"), |l| l == "  saved 2. led supply=5 vf=2 i=20mA -> R=150 ohm P=60 mW rating=0.125 W")
}

expect {
    full = List.fold(RocList.indices(50), play(init(0), ["ohm v=1 r=1"]), |acc, _k| update(acc, 1, "save"))
    List.len(full.saved) == 50
    and update(full, 1, "save").last_msg == "ERROR: saved_list_full 50"
}

# A snapshot restores to the same model, and every result is worked out again.
expect {
    m = play(init(0), ["ohm v=5 i=0.02", "save", "divider vin=9 r1=10k r2=10k", "save", "led supply=5 vf=2 i=20mA"])
    restore(snapshot(m)) == m
}

expect restore(snapshot(init(0))) == init(0)
expect restore("not json") == init(0)
expect restore("{\"v\":\"OTHER\"}") == init(0)
expect restore("{\"v\":\"OHMS1\",\"input\":\"ohm v=5\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)
expect restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[\"led supply=1 vf=2 i=1\"],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)

# The views and records name the app.
expect Str.contains(view(init(0)), "Ohm, LED and voltage-divider calculator")
expect Str.contains(records(play(init(0), ["ohm v=1 r=1"])), "\"app_id\":\"ohms-led-divider\"")

# --- Circuit Bench expects -------------------------------------------------------
# Seed 0, level 1 deals LED 130, LED 350, divider 10k, LED 1100, LED 150.

# A perfect run wins with grade S, and next starts a harder run.
expect {
    m = play(init(0), ["challenge", "answer 130", "answer 350", "answer 10k", "answer 1100", "answer 150"])
    n = update(m, 1, "next")
    m.game_on == 1
    and m.game_over == 1
    and m.game_won == 1
    and m.game_score == 850
    and m.game_lives == 3
    and Str.contains(m.last_msg, "WIN")
    and Str.contains(m.last_msg, "grade=S")
    and n.game_level == 2
    and n.game_round == 1
    and n.game_score == 0
    and n.game_lives == 3
    and n.game_over == 0
    and rounds_total(n.game_level) == 6
    and Str.contains(stdio_view(n), "round=1/6")
    and Str.contains(stdio_view(n), "within +/-7%")
}

# Nine wrong answers burn three lives (three tries each) and lose;
# next retries the same level on fresh cases (seed 37 deals a 24 V
# first round, not the memorised 3.3 V one), and the last life warns
# DANGER on the way.
expect {
    hurt = play(init(0), ["challenge", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])
    m = play(hurt, ["answer 1", "answer 1", "answer 1"])
    n = update(m, 1, "next")
    hurt.game_lives == 1
    and Str.contains(stdio_view(hurt), "DANGER: last life")
    and m.game_over == 1
    and m.game_won == 0
    and m.game_lives == 0
    and Str.contains(m.last_msg, "LOSE")
    and Str.contains(m.last_msg, "grade=F")
    and n.game_level == 1
    and n.game_lives == 3
    and n.game_over == 0
    and Str.contains(stdio_view(n), "round=1/5")
    and Str.contains(stdio_view(n), "supply=24 V")
}

# Answers land within tolerance; outside it they cost a try and say
# which way, with DANGER on the last try.
expect {
    near = play(init(0), ["challenge", "answer 140"])
    far = play(init(0), ["challenge", "answer 999", "answer 999"])
    low = play(init(0), ["challenge", "answer 1"])
    near.game_round == 2
    and far.game_tries == 1
    and far.game_round == 1
    and Str.contains(far.last_msg, "too high")
    and Str.contains(stdio_view(far), "DANGER: last try")
    and Str.contains(low.last_msg, "too low")
}

# A hint costs 30 once per round and repeats free. At score 0 the
# whole 30 is debt (game_hint 31), not a free hint, and the hint
# names only the magnitude: no symmetric range to average out.
expect {
    broke = play(init(0), ["challenge", "hint"])
    m = play(init(0), ["challenge", "answer 130", "hint"])
    again = update(m, 1, "hint")
    broke.game_score == 0
    and broke.game_hint == 31
    and Str.contains(broke.last_msg, "debt 30")
    and m.game_score == 120
    and m.game_hint == 1
    and Str.contains(m.last_msg, "HINT (-30)")
    and Str.contains(m.last_msg, "hundreds of ohms")
    and again.game_score == 120
    and Str.contains(again.last_msg, "already used")
}

# Hint debt comes off the round's points: a perfect first round pays
# 100 + 50 tries bonus = 150, minus 30 debt = 120. A part-paid hint
# (score 10, debt 20, game_hint 21) nets 150 - 20 = 130 on round 2.
expect {
    full = play(init(0), ["challenge", "hint", "answer 130"])
    part = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_level\":1,\"game_round\":2,\"game_score\":10,\"game_lives\":3,\"game_tries\":3,\"game_streak\":0,\"game_seed\":0,\"game_hint\":0}")
    hinted = update(part, 1, "hint")
    done = update(hinted, 1, "answer 350")
    full.game_score == 120
    and full.game_hint == 0
    and Str.contains(full.last_msg, "hint debt -30")
    and hinted.game_score == 0
    and hinted.game_hint == 21
    and done.game_score == 130
    and done.game_round == 3
}

# Bare numbers answer while a run is on. The calculator is locked
# during a live or paused run (it would be an exact-answer oracle);
# quit pauses without discarding the run, challenge resumes it, a
# second quit abandons it and frees the calculator, and only then
# does quit say BYE. exit behaves the same as quit.
expect {
    m = play(init(0), ["challenge", "130"])
    locked = update(m, 1, "led supply=9 vf=3 i=20mA")
    q = update(m, 1, "quit")
    still_locked = update(q, 1, "ohm v=5 r=150")
    resumed = update(q, 1, "challenge")
    abandoned = update(q, 1, "quit")
    m.game_round == 2
    and Str.contains(locked.last_msg, "calculator locked")
    and locked.result == ""
    and locked.game_round == 2
    and q.game_on == 2
    and q.game_score == 150
    and Str.contains(q.last_msg, "CHALLENGE PAUSED")
    and Str.contains(still_locked.last_msg, "calculator locked")
    and resumed.game_on == 1
    and resumed.game_round == 2
    and resumed.game_score == 150
    and Str.contains(resumed.last_msg, "CHALLENGE RESUMED")
    and abandoned.game_on == 0
    and abandoned.game_score == 0
    and Str.contains(abandoned.last_msg, "CHALLENGE ABANDONED")
    and play(abandoned, ["led supply=5 vf=2 i=20mA"]).result == "R=150 ohm P=60 mW rating=0.125 W"
    and update(abandoned, 1, "quit").last_msg == "BYE ohms-led-divider"
    and update(m, 1, "exit").game_on == 2
    and update(init(0), 1, "exit").last_msg == "BYE ohms-led-divider"
}

# Challenge commands refuse cleanly with no run, mid-run, or bad input.
expect {
    playing = play(init(0), ["challenge"])
    bad = update(playing, 1, "answer banana")
    Str.contains(update(init(0), 1, "answer 150").last_msg, "no_challenge")
    and Str.contains(update(init(0), 1, "hint").last_msg, "no_challenge")
    and Str.contains(update(playing, 1, "next").last_msg, "ERROR: next is for after a win or loss")
    and Str.contains(update(playing, 1, "answer").last_msg, "answer takes exactly one value")
    and Str.contains(bad.last_msg, "ERROR: answer is not a number")
    and bad.game_tries == 3
    and bad.game_round == 1
}

# challenge never wipes a live run; restart resets it onto fresh
# cases (seed 37: 24 V supply, answer (24-2)/20mA = 1100 ohm, so the
# memorised 130 is now wrong). The view carries status, prompt and a
# verbatim lowercase button row.
expect {
    playing = play(init(0), ["challenge", "answer 130"])
    refused = update(playing, 1, "challenge")
    m = update(playing, 1, "restart")
    fresh = play(init(0), ["challenge"])
    refused.game_round == 2
    and refused.game_score == 150
    and Str.contains(refused.last_msg, "already running")
    and m.game_round == 1
    and m.game_score == 0
    and Str.contains(stdio_view(m), "supply=24 V")
    and update(m, 1, "answer 1100").game_round == 2
    and update(m, 1, "answer 130").game_tries == 2
    and Str.contains(stdio_view(fresh), "CIRCUIT BENCH level=1 round=1/5 score=0 lives=3")
    and Str.contains(stdio_view(fresh), "LED bench: supply=3.3 V vf=2 V i=10 mA")
    and Str.contains(stdio_view(fresh), "Buttons: [hint] [restart] [quit] [help]")
    and !Str.contains(stdio_view(fresh), "[Challenge]")
    and Str.contains(view(fresh), "Circuit Bench")
}

# Replaying a won run with challenge also deals fresh cases at the
# same level, and a paused run keeps its hint debt across the pause.
expect {
    won = play(init(0), ["challenge", "answer 130", "answer 350", "answer 10k", "answer 1100", "answer 150"])
    replay = update(won, 1, "challenge")
    paused = play(init(0), ["challenge", "hint", "quit"])
    resumed = update(paused, 1, "challenge")
    replay.game_level == 1
    and replay.game_round == 1
    and replay.game_score == 0
    and Str.contains(stdio_view(replay), "supply=24 V")
    and paused.game_on == 2
    and paused.game_hint == 31
    and restore(snapshot(paused)) == paused
    and resumed.game_hint == 31
    and update(resumed, 1, "answer 130").game_score == 120
}

# A legacy snapshot with no challenge fields restores with the bench
# off, and a mid-run snapshot restores the run exactly.
expect {
    legacy = restore("{\"v\":\"OHMS1\",\"input\":\"ohm v=5 r=150\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}")
    mid = play(init(0), ["challenge", "answer 130", "hint"])
    won = play(init(0), ["challenge", "answer 130", "answer 350", "answer 10k", "answer 1100", "answer 150"])
    legacy.result == "V=5 V I=33.333 mA R=150 ohm P=166.667 mW"
    and legacy.game_on == 0
    and legacy.game_level == 1
    and legacy.game_lives == 3
    and update(legacy, 1, "challenge").game_on == 1
    and restore(snapshot(mid)) == mid
    and restore(snapshot(won)) == won
}

# Grades and escalation follow points per round and level.
expect grade_for(750, 5) == "S"
expect grade_for(600, 5) == "A"
expect grade_for(450, 5) == "B"
expect grade_for(449, 5) == "C"
expect rounds_total(1) == 5 and rounds_total(2) == 6 and rounds_total(9) == 10

# Extra words are refused, never silently ignored: `quit now` does
# not quit or pause, `hint now` charges nothing, a second answer
# value does not judge, and unknown or duplicated calculator keys
# (or a bare word) refuse the calculation.
expect {
    playing = play(init(0), ["challenge"])
    calc = play(init(0), ["ohm v=5 r=150"])
    Str.contains(update(playing, 1, "quit now").last_msg, "takes no extra words")
    and update(playing, 1, "quit now").game_on == 1
    and update(playing, 1, "hint now").game_hint == 0
    and update(playing, 1, "answer 130 350").game_round == 1
    and update(playing, 1, "answer 130 350").game_tries == 3
    and Str.contains(update(playing, 1, "answer bogus=130").last_msg, "not parameters")
    and update(playing, 1, "restart now").game_round == 1
    and update(init(0), 1, "challenge now").game_on == 0
    and List.is_empty(update(calc, 1, "save now").saved)
    and update(calc, 1, "clear now").result == calc.result
    and Str.starts_with(update(calc, 1, "ohm v=5 r=150 bogus=1").last_msg, "ERROR: usage: ohm")
    and Str.starts_with(update(calc, 1, "ohm v=5 v=6").last_msg, "ERROR: usage: ohm")
    and Str.starts_with(update(calc, 1, "ohm 5 r=150").last_msg, "ERROR: usage: ohm")
    and Str.starts_with(update(calc, 1, "led supply=5 vf=2 i=20mA watts=1").last_msg, "ERROR: usage: led")
    and Str.starts_with(update(calc, 1, "divider vin=9 r1=10k r1=1k r2=10k").last_msg, "ERROR: usage: divider")
    and update(calc, 1, "ohm v=5 r=150 bogus=1").result == calc.result
}

# Commands and parameter keys are case-insensitive, values are not:
# the button row's lowercase commands and their capitalised forms
# both work, and a bare 10K still reads as ten thousand.
expect {
    m = play(init(0), ["Challenge", "HINT", "Answer 130", "answer 350", "10K"])
    play(init(0), ["OHM V=5 R=150"]).result == "V=5 V I=33.333 mA R=150 ohm P=166.667 mW"
    and m.game_round == 4
    and m.game_score == 120 + 160 + 170
}

# A tampered snapshot cannot forge a run: scores cap at what the
# cleared rounds could have paid (a perfect level-1 run is
# 150+160+170+180+190 = 850), an early "win" or a loss with lives
# left downgrades to a live run, and an off bench holds no progress.
expect {
    forged_win = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_over\":1,\"game_won\":1,\"game_level\":1,\"game_round\":5,\"game_score\":999999,\"game_lives\":3,\"game_tries\":3,\"game_streak\":5,\"game_seed\":0,\"game_hint\":0}")
    forged_active = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_level\":1,\"game_round\":1,\"game_score\":500,\"game_lives\":9,\"game_tries\":9,\"game_streak\":9,\"game_seed\":0,\"game_hint\":99}")
    forged_off = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":0,\"game_level\":3,\"game_round\":5,\"game_score\":500,\"game_lives\":1,\"game_tries\":1,\"game_streak\":4,\"game_seed\":0,\"game_hint\":31}")
    early_win = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_over\":1,\"game_won\":1,\"game_level\":1,\"game_round\":2,\"game_score\":999,\"game_lives\":3,\"game_tries\":3,\"game_streak\":1,\"game_seed\":0,\"game_hint\":0}")
    fake_loss = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_over\":1,\"game_won\":0,\"game_level\":1,\"game_round\":3,\"game_score\":999,\"game_lives\":2,\"game_tries\":3,\"game_streak\":0,\"game_seed\":0,\"game_hint\":0}")
    forged_win.game_won == 1
    and forged_win.game_score == 850
    and forged_active.game_score == 0
    and forged_active.game_lives == 3
    and forged_active.game_tries == 3
    and forged_active.game_streak == 0
    and forged_active.game_hint == 31
    and forged_off.game_score == 0
    and forged_off.game_round == 1
    and forged_off.game_level == 3
    and forged_off.game_hint == 0
    and early_win.game_over == 0
    and early_win.game_won == 0
    and early_win.game_score == 150
    and fake_loss.game_over == 0
    and fake_loss.game_lives == 2
    and fake_loss.game_score == 310
}

# Tolerance keeps tightening past level 4 instead of going flat.
expect {
    m = init(0)
    tolerance({ ..m, game_level: 4, game_round: 1 }) == 0.03
    and tolerance({ ..m, game_level: 5, game_round: 1 }) == 0.025
    and tolerance({ ..m, game_level: 6, game_round: 5 }) == 0.01
}

# Hint debt survives restart, abandoning and losing (plus the 10
# restart/abandon fee), capped at 90: hinting then resetting is not
# a free hint, and seed-shopping a live run is not free either.
# Seed 37's first case is 24 V / 2 V / 20 mA = 1100 ohm.
expect {
    restarted = play(init(0), ["challenge", "hint", "restart"])
    abandoned = play(init(0), ["challenge", "hint", "quit", "quit"])
    lost = play(init(0), ["challenge", "hint", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])
    shopped = play(init(0), ["challenge", "restart"])
    restarted.game_debt == 40
    and restarted.game_hint == 0
    and Str.contains(restarted.last_msg, "debt=40")
    and play(restarted, ["answer 1100"]).game_score == 110
    and abandoned.game_on == 0
    and abandoned.game_debt == 40
    and play(abandoned, ["challenge", "answer 1100"]).game_score == 110
    and lost.game_over == 1
    and lost.game_debt == 30
    and lost.game_misses == 9
    and Str.contains(lost.last_msg, "grade=F")
    and play(lost, ["next", "answer 1100"]).game_score == 120
    and shopped.game_debt == 10
    and play(shopped, ["answer 1100"]).game_score == 140
}

# At the debt cap a hint that the score cannot cover is refused
# loudly (never partly free) and the hint button disappears;
# clearing a round pays the debt down (150 - 90 = 60).
expect {
    capped = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_level\":1,\"game_round\":1,\"game_score\":0,\"game_lives\":3,\"game_tries\":3,\"game_streak\":0,\"game_seed\":0,\"game_hint\":0,\"game_debt\":90}")
    refused = update(capped, 1, "hint")
    Str.contains(refused.last_msg, "ERROR: hint refused, debt cap 90")
    and refused.game_hint == 0
    and refused.game_debt == 90
    and refused.steps == capped.steps
    and Str.contains(stdio_view(capped), "Buttons: [restart] [quit] [help]")
    and update(capped, 1, "answer 130").game_score == 60
    and update(capped, 1, "answer 130").game_debt == 0
}

# Misses cost 25 each even after a life resets the tries: one miss
# pays 125 - 25 = 100, six misses (two lives) pay 150 - 150 = 0,
# so burning lives cannot restore a perfect-round score.
expect {
    one = play(init(0), ["challenge", "answer 1", "answer 130"])
    six = play(init(0), ["challenge", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 130"])
    one.game_score == 100
    and one.game_misses == 0
    and six.game_score == 0
    and six.game_lives == 1
    and six.game_round == 2
}

# Grades reach F at the bottom with no floor: two misses and a hint
# every round still wins, at 100 points for five rounds (grade F),
# while clearing four rounds perfectly then losing grades C, not A.
expect {
    sloppy = play(init(0), ["challenge", "answer 1", "answer 1", "hint", "answer 130", "answer 1", "answer 1", "hint", "answer 350", "answer 1", "answer 1", "hint", "answer 10k", "answer 1", "answer 1", "hint", "answer 1100", "answer 1", "answer 1", "hint", "answer 150"])
    near = play(init(0), ["challenge", "answer 130", "answer 350", "answer 10k", "answer 1100", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])
    sloppy.game_won == 1
    and sloppy.game_score == 100
    and Str.contains(sloppy.last_msg, "grade=F")
    and near.game_won == 0
    and near.game_score == 660
    and Str.contains(near.last_msg, "grade=C")
    and grade_for(300, 5) == "C"
    and grade_for(299, 5) == "D"
    and grade_for(150, 5) == "D"
    and grade_for(149, 5) == "F"
    and grade_for_level(875, 5, 2) == "S"
    and grade_for_level(850, 5, 2) == "A"
}

# Buttons are state-aware and verbatim: no dead challenge/next
# mid-run, no hint/next while paused, save/clear only with a result.
expect {
    off = init(0)
    calc = play(init(0), ["ohm v=6 r=200"])
    live = play(init(0), ["challenge"])
    paused = update(live, 1, "quit")
    over = play(init(0), ["challenge", "answer 130", "answer 350", "answer 10k", "answer 1100", "answer 150"])
    Str.contains(stdio_view(off), "Buttons: [challenge] [help]")
    and Str.contains(stdio_view(calc), "Buttons: [challenge] [save] [clear] [help]")
    and Str.contains(stdio_view(live), "Buttons: [hint] [restart] [quit] [help]")
    and !Str.contains(stdio_view(live), "[next]")
    and Str.contains(stdio_view(paused), "Buttons: [challenge] [restart] [quit] [help]")
    and Str.contains(stdio_view(over), "Buttons: [challenge] [next] [restart] [quit] [help]")
    and Str.contains(stdio_view(live), "Goal: clear 5 rounds")
    and Str.contains(stdio_view(off), "DANGER:")
}

# A precomputed answer cannot leak mid-run: the last result and
# saved entries are hidden and save/clear locked while live or
# paused, and visible again after abandoning. Help, the opening
# message and the view examples name no bench case, and records
# omit the seed that would deal future cases.
expect {
    pre = play(init(0), ["led supply=3.3 vf=2 i=10mA", "save", "challenge"])
    paused = update(pre, 1, "quit")
    abandoned = update(paused, 1, "quit")
    pre.result == "R=130 ohm P=13 mW rating=0.125 W"
    and !Str.contains(stdio_view(pre), "130 ohm")
    and !Str.contains(stdio_view(pre), "led supply=3.3")
    and !Str.contains(view(pre), "130 ohm")
    and Str.contains(stdio_view(pre), "hidden during Circuit Bench")
    and !Str.contains(stdio_view(paused), "130 ohm")
    and Str.contains(update(pre, 1, "save").last_msg, "ERROR: save locked")
    and List.len(update(pre, 1, "save").saved) == 1
    and Str.contains(update(pre, 1, "clear").last_msg, "ERROR: clear locked")
    and update(pre, 1, "clear").result == pre.result
    and Str.contains(stdio_view(abandoned), "130 ohm")
    and !Str.contains(update(init(0), 1, "help").last_msg, "150")
    and !Str.contains(init(0).last_msg, "20mA")
    and !Str.contains(view(init(0)), "20mA")
    and !Str.contains(records(pre), "\"game_seed\"")
}

# Junk input changes nothing but the message, not even the step
# count; restart/clear with nothing to restart/clear refuse loudly.
expect {
    playing = play(init(0), ["challenge"])
    playing.steps == 1
    and update(playing, 1, "answer banana").steps == 1
    and update(playing, 1, "answer banana").game_tries == 3
    and update(playing, 1, "quit now").steps == 1
    and update(playing, 1, "quit now").game_on == 1
    and update(playing, 1, "frobnicate").steps == 1
    and update(playing, 1, "hint").steps == 2
    and Str.contains(update(init(0), 1, "restart").last_msg, "ERROR: no_challenge to restart")
    and update(init(0), 1, "restart").game_on == 0
    and update(init(0), 1, "clear").last_msg == "ERROR: nothing_to_clear"
}

# Non-zero seeds deal different sets (seed 1: 9/2/20mA = 350,
# seed 2: 12/3/10mA = 900) while seed 0 keeps the legacy deal.
expect {
    one = play(init(1), ["challenge"])
    two = play(init(2), ["challenge"])
    Str.contains(stdio_view(one), "LED bench: supply=9 V vf=2 V i=20 mA")
    and update(one, 1, "answer 350").game_round == 2
    and Str.contains(stdio_view(two), "LED bench: supply=12 V vf=3 V i=10 mA")
    and update(two, 1, "answer 900").game_round == 2
}

# Debt/misses are additive and omitted at 0; legacy snapshots
# derive misses from tries, and forged debt/misses/hint/streak
# clamp to reachable states (8 misses means 1 life, 1 try, no
# streak; a forged win carries no hint or misses; a forged WIN
# message on an off bench is dropped).
expect {
    debted = play(init(0), ["challenge", "restart"])
    missed = play(init(0), ["challenge", "answer 1"])
    legacy = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_level\":1,\"game_round\":1,\"game_score\":0,\"game_lives\":3,\"game_tries\":2,\"game_streak\":0,\"game_seed\":0,\"game_hint\":0}")
    forged = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":1,\"game_level\":1,\"game_round\":1,\"game_score\":500,\"game_lives\":3,\"game_tries\":3,\"game_streak\":5,\"game_seed\":0,\"game_hint\":31,\"game_debt\":999,\"game_misses\":8}")
    forged_win2 = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"WIN grade=S\",\"game_on\":1,\"game_over\":1,\"game_won\":1,\"game_level\":1,\"game_round\":5,\"game_score\":999999,\"game_lives\":3,\"game_tries\":3,\"game_streak\":5,\"game_seed\":0,\"game_hint\":31,\"game_debt\":999,\"game_misses\":5}")
    forged_msg = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"WIN grade=S\",\"game_on\":0}")
    off_debt = restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game_on\":0,\"game_level\":2,\"game_debt\":40}")
    !Str.contains(snapshot(init(0)), "game_debt")
    and !Str.contains(snapshot(init(0)), "game_misses")
    and Str.contains(snapshot(debted), "\"game_debt\":10")
    and restore(snapshot(debted)) == debted
    and Str.contains(snapshot(missed), "\"game_misses\":1")
    and restore(snapshot(missed)) == missed
    and legacy.game_misses == 1
    and legacy.game_tries == 2
    and legacy.game_debt == 0
    and forged.game_debt == 90
    and forged.game_misses == 8
    and forged.game_lives == 1
    and forged.game_tries == 1
    and forged.game_streak == 0
    and forged.game_score == 0
    and forged.game_hint == 1
    and forged_win2.game_score == 850
    and forged_win2.game_hint == 0
    and forged_win2.game_debt == 90
    and forged_win2.game_misses == 0
    and forged_msg.last_msg == "READY ohms-led-divider"
    and off_debt.game_debt == 40
    and off_debt.game_level == 2
    and update(off_debt, 1, "challenge").game_debt == 40
}
