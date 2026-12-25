import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText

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
##   hints and a grade. The calculator keeps working during a run.

Entry : { input : Str, result : Str }

Model : {
    input : Str,
    result : Str,
    saved : List(Entry),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    # Circuit Bench challenge state. Flags are 0 or 1 so they ride in
    # snapshots as plain numbers; legacy snapshots restore the defaults.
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
    last_msg: "READY ohms-led-divider: try ohm v=5 r=150, led supply=5 vf=2 i=20mA or divider vin=9 r1=10k r2=10k",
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
}

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "ohm" => calculated(model, cmd)
        "led" => calculated(model, cmd)
        "divider" => calculated(model, cmd)
        "div" => calculated(model, cmd)
        "save" => handle_save(model)
        "clear" => { ..model, input: "", result: "", last_msg: "CLEARED" }
        "challenge" => start_challenge(model, model.game_level)
        "restart" => start_challenge(model, model.game_level)
        "answer" => handle_answer(model, answer_text(cmd))
        "hint" => handle_hint(model)
        "next" => handle_next(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => if model.game_on == 1 { exit_challenge(model) } else { { ..model, last_msg: "BYE ohms-led-divider" } }
        "exit" => if model.game_on == 1 { exit_challenge(model) } else { { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" } }
        _ =>
            if model.game_on == 1 and model.game_over == 0 and looks_like_value(cmd.command) == 1 {
                handle_answer(model, cmd.command)
            } else {
                { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
            }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: ohm with two of v= i= r= p= | led supply= vf= i= [count=] | divider vin= r1= r2= [load=] | save | clear | challenge | answer <ohms> | hint | next | quit. Values take u m k M prefixes, as in 20mA or 10k."

## Run a calculation and show it, or refuse it and change nothing.
calculated : Model, Line.Command -> Model
calculated = |model, cmd| {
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
    if model.result == "" {
        { ..model, last_msg: "ERROR: nothing_to_save" }
    } else if List.len(model.saved) >= max_saved {
        { ..model, last_msg: "ERROR: saved_list_full 50" }
    } else {
        kept = { ..model, saved: List.append(model.saved, { input: model.input, result: model.result }) }
        logged = log(kept, "saved ${model.input}")
        { ..logged, last_msg: "SAVED ${U64.to_str(List.len(kept.saved))}: ${model.input}" }
    }
}

# --- Circuit Bench challenge -----------------------------------------------------
#
# Rounds alternate LED series-resistor sizing with divider rounds (every
# third round). The case for a round is picked arithmetically from the run
# seed, level and round, so a run is fully deterministic and replayable.
# Three tries per round; running out of tries costs a life and resets the
# tries on the same round. Clear every round to win; lose all three lives
# and the bench wins. `next` after a win or a loss starts a harder run:
# more rounds, tighter tolerance, a fresh seed.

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
        } else {
            0.03
        }
    if model.game_round >= 5 { base - 0.01 } else { base }
}

## The case for the model's current round, from seed, level and round.
bench_case : Model -> BenchCase
bench_case = |model| {
    pick = model.game_seed + model.game_round * 3 + model.game_level * 5
    if model.game_round % 3 == 0 {
        List.get(divider_cases, pick % List.len(divider_cases)) ?? { kind: "divider", a: 10.0, b: 10000.0, c: 5.0, ohms: 10000.0 }
    } else {
        List.get(led_cases, pick % List.len(led_cases)) ?? { kind: "led", a: 5.0, b: 2.0, c: 20.0, ohms: 150.0 }
    }
}

## A run's grade from its score: S/A/B/C by points per round.
grade_for : U64, U64 -> Str
grade_for = |score, total| {
    per_round = if total == 0 { 0 } else { score // total }
    if per_round >= 150 {
        "S"
    } else if per_round >= 120 {
        "A"
    } else if per_round >= 90 {
        "B"
    } else {
        "C"
    }
}

start_challenge : Model, U64 -> Model
start_challenge = |model, level| {
    lvl = if level == 0 { 1 } else if level > 20 { 20 } else { level }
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
        game_hint: 0,
    }
    logged = log(fresh, "challenge start level=${U64.to_str(lvl)}")
    { ..logged, last_msg: "CHALLENGE START Circuit Bench level=${U64.to_str(lvl)} round=1/${U64.to_str(rounds_total(lvl))} lives=3 score=0" }
}

exit_challenge : Model -> Model
exit_challenge = |model| {
    logged = log({ ..model, game_on: 0, game_over: 0 }, "challenge exit score=${U64.to_str(model.game_score)}")
    { ..logged, last_msg: "CHALLENGE EXITED score=${U64.to_str(model.game_score)} back to calculator" }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.game_on == 1 and model.game_over == 1 {
        lvl = if model.game_level >= 20 { 20 } else { model.game_level + 1 }
        start_challenge({ ..model, game_seed: (model.game_seed + 37) % 997 }, lvl)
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

handle_answer : Model, Str -> Model
handle_answer = |model, text| {
    if model.game_on == 0 {
        { ..model, last_msg: "ERROR: no_challenge (type challenge to start Circuit Bench)" }
    } else if model.game_over == 1 {
        { ..model, last_msg: "ERROR: challenge_over (type next for a harder run, or quit)" }
    } else if text == "" {
        { ..model, last_msg: "ERROR: answer needs a value, as in answer 150 or answer 10k" }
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
    points = 100 + (tries_now - 1) * 25 + model.game_streak * 10 + level_bonus
    score = model.game_score + points
    streak = model.game_streak + 1
    total = rounds_total(model.game_level)
    if model.game_round >= total {
        done = { ..model, game_over: 1, game_won: 1, game_score: score, game_streak: streak, game_hint: 0 }
        logged = log(done, "challenge win level=${U64.to_str(model.game_level)} score=${U64.to_str(score)}")
        { ..logged, last_msg: "WIN! Circuit Bench cleared grade=${grade_for(score, total)} score=${U64.to_str(score)} lives=${U64.to_str(model.game_lives)}" }
    } else {
        round = model.game_round + 1
        {
            ..model,
            game_round: round,
            game_score: score,
            game_streak: streak,
            game_tries: 3,
            game_hint: 0,
            last_msg: "CORRECT +${U64.to_str(points)} score=${U64.to_str(score)} streak=${U64.to_str(streak)} round=${U64.to_str(round)}/${U64.to_str(total)}",
        }
    }
}

judge_wrong : Model, Dec, Dec -> Model
judge_wrong = |model, guess, ohms| {
    direction = if guess > ohms { "too high" } else { "too low" }
    tries_now = if model.game_tries == 0 { 1 } else { model.game_tries }
    lives_now = if model.game_lives == 0 { 1 } else { model.game_lives }
    if tries_now > 1 {
        tries = tries_now - 1
        danger = if tries == 1 or lives_now == 1 { " DANGER" } else { "" }
        { ..model, game_tries: tries, game_streak: 0, last_msg: "WRONG ${direction} tries=${U64.to_str(tries)} lives=${U64.to_str(lives_now)}${danger}" }
    } else if lives_now > 1 {
        lives = lives_now - 1
        danger = if lives == 1 { " DANGER last life" } else { "" }
        { ..model, game_lives: lives, game_tries: 3, game_streak: 0, last_msg: "WRONG ${direction} life lost lives=${U64.to_str(lives)} tries=3${danger}" }
    } else {
        done = { ..model, game_over: 1, game_won: 0, game_lives: 0, game_tries: 0, game_streak: 0 }
        logged = log(done, "challenge lose level=${U64.to_str(model.game_level)} score=${U64.to_str(model.game_score)}")
        { ..logged, last_msg: "LOSE! Circuit Bench over grade=C score=${U64.to_str(model.game_score)} round=${U64.to_str(model.game_round)}/${U64.to_str(rounds_total(model.game_level))}" }
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if model.game_on == 0 {
        { ..model, last_msg: "ERROR: no_challenge (type challenge to start Circuit Bench)" }
    } else if model.game_over == 1 {
        { ..model, last_msg: "ERROR: challenge_over (type next for a harder run, or quit)" }
    } else if model.game_hint == 1 {
        { ..model, last_msg: "HINT already used this round: ${hint_range(model)}" }
    } else {
        score = if model.game_score >= 30 { model.game_score - 30 } else { 0 }
        { ..model, game_score: score, game_hint: 1, last_msg: "HINT (-30): ${hint_formula(model)}, ${hint_range(model)}" }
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

## A range a little wider than the tolerance band, so a hint narrows
## the search without handing over the answer.
hint_range : Model -> Str
hint_range = |model| {
    bench = bench_case(model)
    spread = tolerance(model) + 0.15
    "between ${eng(bench.ohms * (1.0 - spread), "ohm")} and ${eng(bench.ohms * (1.0 + spread), "ohm")}"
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

## Circuit Bench status lines for the views; empty when no run is on.
challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.game_on == 0 {
        []
    } else {
        total = rounds_total(model.game_level)
        status = "CIRCUIT BENCH level=${U64.to_str(model.game_level)} round=${U64.to_str(model.game_round)}/${U64.to_str(total)} score=${U64.to_str(model.game_score)} lives=${U64.to_str(model.game_lives)} streak=${U64.to_str(model.game_streak)} tries=${U64.to_str(model.game_tries)}"
        goal = "Goal: clear ${U64.to_str(total)} rounds, tolerance +/-${round3(tolerance(model) * 100.0)}%. 3 tries a round."
        buttons = "[Challenge] [Hint] [Next] [Help]"
        if model.game_over == 1 {
            outcome = if model.game_won == 1 { "WIN grade=${grade_for(model.game_score, total)}" } else { "LOSE grade=C" }
            [status, goal, "Circuit Bench over: ${outcome} score=${U64.to_str(model.game_score)}", "Type next for a harder run, challenge to replay, quit to exit.", buttons]
        } else {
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
            List.concat(List.concat([status, goal], bench_prompt(model)), List.append(danger, buttons))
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

saved_lines : Model -> List(Str)
saved_lines = |model| List.map_with_index(model.saved, |e, i| "${U64.to_str(i + 1)}. ${e.input} -> ${e.result}")

result_line : Model -> Str
result_line = |model| if model.result == "" { "(no result yet)" } else { "${model.input} -> ${model.result}" }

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
            Ui.panel("Input", [Ui.list("unordered", [Ui.item_text("ohm v=5 r=150"), Ui.item_text("led supply=5 vf=2 i=20mA"), Ui.item_text("divider vin=9 r1=10k r2=10k load=100k")])]),
            Ui.panel("Circuit Bench", [Ui.list("unordered", List.map(bench_panel_lines(model), Ui.item_text))]),
            Ui.panel("Result", [Ui.list("unordered", [Ui.item_text(result_line(model))])]),
            Ui.panel("Saved", [Ui.list("ordered", List.map(saved_lines(model), Ui.item_text))]),
            Ui.status_bar_text("ohms-led-divider", "OHMS saved=${U64.to_str(List.len(model.saved))} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Ohm, LED and divider", root, [
        Ui.action("challenge", "challenge", "Challenge"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Next"),
        Ui.action("save", "save", "Save"),
        Ui.action("clear", "clear", "Clear"),
        Ui.action("help", "help", "Help"),
    ]))
}

## Bench lines for the panel: the run's status, or an invitation.
bench_panel_lines : Model -> List(Str)
bench_panel_lines = |model| {
    if model.game_on == 1 {
        challenge_lines(model)
    } else {
        ["Type challenge to play Circuit Bench: size the resistor.", "[Challenge] [Help]"]
    }
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(saved_lines(model), |l| "  saved ${l}")
    Line.format_lines(List.append(List.concat(List.concat(["OHMS ${result_line(model)}"], challenge_lines(model)), body), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

entry_json : Entry -> RocJson
entry_json = |e| RocJson.Object([
    { key: "input", value: RocJson.String(e.input) },
    { key: "result", value: RocJson.String(e.result) },
])

records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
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
    { key: "game_seed", value: num(model.game_seed) },
    { key: "game_hint", value: num(model.game_hint) },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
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
]), "{}")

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
                        # without them restores the init defaults, and
                        # out-of-range values are clamped to a playable run.
                        lvl = clamp_u64(RocJson.get_u64_or(obj, "game_level", 1), 1, 20)
                        {
                            input: input,
                            result: result,
                            saved: saved,
                            journal: List.take_last(List.map(RocJson.get_array_or(obj, "journal", []), |v| Line.format_line(RocJson.as_string_or(v, ""))), max_journal),
                            steps: RocJson.get_u64_or(obj, "steps", 0),
                            last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY ohms-led-divider")),
                            game_on: flag_of(RocJson.get_u64_or(obj, "game_on", 0)),
                            game_over: flag_of(RocJson.get_u64_or(obj, "game_over", 0)),
                            game_won: flag_of(RocJson.get_u64_or(obj, "game_won", 0)),
                            game_level: lvl,
                            game_round: clamp_u64(RocJson.get_u64_or(obj, "game_round", 1), 1, rounds_total(lvl)),
                            game_score: clamp_u64(RocJson.get_u64_or(obj, "game_score", 0), 0, 1000000),
                            game_lives: clamp_u64(RocJson.get_u64_or(obj, "game_lives", 3), 0, 3),
                            game_tries: clamp_u64(RocJson.get_u64_or(obj, "game_tries", 3), 0, 3),
                            game_streak: clamp_u64(RocJson.get_u64_or(obj, "game_streak", 0), 0, 99),
                            game_seed: RocJson.get_u64_or(obj, "game_seed", 0) % 997,
                            game_hint: flag_of(RocJson.get_u64_or(obj, "game_hint", 0)),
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
    and Str.contains(stdio_view(n), "tolerance +/-7%")
}

# Nine wrong answers burn three lives (three tries each) and lose;
# next still escalates, and the last life warns DANGER on the way.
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
    and Str.contains(m.last_msg, "grade=C")
    and n.game_level == 2
    and n.game_lives == 3
    and n.game_over == 0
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

# A hint costs 30 once per round, repeats free, and never below zero.
expect {
    broke = play(init(0), ["challenge", "hint"])
    m = play(init(0), ["challenge", "answer 130", "hint"])
    again = update(m, 1, "hint")
    broke.game_score == 0
    and m.game_score == 120
    and m.game_hint == 1
    and Str.contains(m.last_msg, "HINT (-30)")
    and Str.contains(m.last_msg, "between 262.5 ohm and 437.5 ohm")
    and again.game_score == 120
    and Str.contains(again.last_msg, "already used")
}

# Bare numbers answer while a run is on; the calculator still works
# during and after it, and quit leaves the bench before it says BYE.
expect {
    m = play(init(0), ["challenge", "130", "ohm v=5 r=150"])
    q = update(m, 1, "quit")
    m.game_round == 2
    and m.game_on == 1
    and m.result == "V=5 V I=33.333 mA R=150 ohm P=166.667 mW"
    and q.game_on == 0
    and Str.contains(q.last_msg, "CHALLENGE EXITED")
    and update(q, 1, "quit").last_msg == "BYE ohms-led-divider"
    and update(m, 1, "exit").game_on == 0
    and play(q, ["led supply=5 vf=2 i=20mA"]).result == "R=150 ohm P=60 mW rating=0.125 W"
}

# Challenge commands refuse cleanly with no run, mid-run, or bad input.
expect {
    playing = play(init(0), ["challenge"])
    bad = update(playing, 1, "answer banana")
    Str.contains(update(init(0), 1, "answer 150").last_msg, "no_challenge")
    and Str.contains(update(init(0), 1, "hint").last_msg, "no_challenge")
    and Str.contains(update(playing, 1, "next").last_msg, "ERROR: next is for after a win or loss")
    and Str.contains(update(playing, 1, "answer").last_msg, "answer needs a value")
    and Str.contains(bad.last_msg, "ERROR: answer is not a number")
    and bad.game_tries == 3
    and bad.game_round == 1
}

# Restarting a run resets it; the view carries status, prompt, buttons.
expect {
    m = play(init(0), ["challenge", "answer 130", "challenge"])
    fresh = play(init(0), ["challenge"])
    m.game_round == 1
    and m.game_score == 0
    and Str.contains(stdio_view(fresh), "CIRCUIT BENCH level=1 round=1/5 score=0 lives=3")
    and Str.contains(stdio_view(fresh), "LED bench: supply=3.3 V vf=2 V i=10 mA")
    and Str.contains(stdio_view(fresh), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(fresh), "Circuit Bench")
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
