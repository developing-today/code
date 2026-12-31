import lib.RocNum
import lib.RocJson
import kit.Commands
import kit.Panel
import lib.RocList
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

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

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), semantic_actions(model))

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${buttons(model)}"

## The button row: every label is a command the player can also type.
## It is state-aware and never offers a dead button: no roll before
## notation is chosen, no example/pool button that only re-picks the
## dice already chosen, and no hint button once the per-run hint cap
## is spent, the round is banked, or the challenge is over. The hint
## names the strongest notation, but it is capped and paid for in
## debt (see hint_command), so reading the table stays the game.
action_tokens : Model -> List(Str)
action_tokens = |m| {
    hint = if m.round > 0 and !m.done and !m.finished and m.hints < max_hints { ["hint"] } else { [] }
    tail = List.concat(hint, ["again", "lab", "help"])
    if m.finished {
        ["again", "lab", "help"]
    } else if m.round > 0 and m.done {
        ["next", "again", "lab", "help"]
    } else if m.round > 0 and !m.picked {
        List.prepend(tail, pool_text(m.round))
    } else if m.round > 0 and m.label == pool_text(m.round) {
        List.prepend(tail, "roll")
    } else if m.round > 0 {
        List.concat(["roll", pool_text(m.round)], tail)
    } else if m.picked and canonical_dice(m.dice) == "4d6kh3" {
        ["challenge", "roll", "help"]
    } else if m.picked {
        ["challenge", "roll", "example", "help"]
    } else {
        ["challenge", "example", "help"]
    }
}

semantic_actions : Model -> List(Panel.Action)
semantic_actions = |m| List.map(action_tokens(m), |command| { id: command, action: command, label: command })

buttons : Model -> Str
buttons = |m| {
    labels = List.map(action_tokens(m), |label| "[${label}]")
    "Buttons: ${Str.join_with(labels, " ")}"
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |model| Panel.records(panel(model))

## Canonicalise before anything sees the command, so the button deck,
## the text box and a terminal all drive identical commands: case is
## folded and bracketed button labels ("[challenge]", "[4d6kh3]") lose
## their brackets instead of decomposing into unknown words. Only the
## canonical form is ever recorded in a snapshot history.
canonical_input : Str -> Str
canonical_input = |raw| Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| {
    if b == 91 or b == 93 { 32 } else { lower(b) }
}))

## Every refusal is a loud ERROR and changes nothing but the message:
## the wrapped result keeps the pre-command state, so junk input can
## never spend an attempt, move the generator, or alter debt/tier.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    result = match Commands.read(canonical_input(raw), 160) {
        TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
        Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
        Help => { ..model, ok: Bool.True, message: "Dice notation is NdS, then khK, klK, dhK or dlK to keep or drop dice, then +M or -M. ${help}" }
        Reset => reset_model(model)
        Example => if model.round > 0 { choose_dice(model, pool_text(model.round)) } else { example(model) }
        Submit(words) => apply(model, words)
    }
    if result.ok or Str.starts_with(result.message, "ERROR:") {
        result
    } else {
        { ..result, message: "ERROR: ${result.message}" }
    }
}

## Reset preserves the setup instead of dropping it: in a challenge it
## is a rematch (recorded as the canonical "again") with a fresh roll
## sequence and any quit debt that applies, in the lab it re-picks
## the same dice and seed and clears the rolls. Debt and tier are
## never cleared by reset.
reset_model : Model -> Model
reset_model = |model| {
    if model.round > 0 {
        again(model)
    } else if model.picked {
        choose_dice(model, model.label)
    } else {
        settle({ ..model, rng: start_rng(model.seed), rolls: 0, last: [], history: record(model, "seed ${model.seed.to_str()}") })
    }
}

## One dice expression: `count` dice with `sides` faces, keeping the `keep`
## highest (or lowest, when `low`), then adding or subtracting `modifier`.
Dice : { count : U64, sides : U64, low : Bool, keep : U64, minus : Bool, modifier : U64 }

## `label` is the notation as entered. Rolls come from a seeded
## Park-Miller generator: in the lab `rng` restarts from `seed` whenever
## the seed or the dice change, so the rolls depend only on the seed, the
## dice and `rolls`, the number made since then. In a challenge (`round`
## 1 to 5; 0 is the lab) the generator runs on across notation changes,
## `score` is banked points, `best` is the current round's best attempt,
## and `history` holds the canonical commands since the challenge began
## (aliases are normalized into it), which is what a snapshot saves.
Model : { picked : Bool, dice : Dice, label : Str, seed : U64, rng : U64, rolls : U64, last : List(U64), message : Str, ok : Bool, round : U64, attempts : U64, score : U64, best : U64, done : Bool, finished : Bool, history : List(Str), tier : U64, debt : U64, hints : U64, runs : U64 }

title = "Dice Notation & Probability Lab"
app_id = "dice-notation-lab"
help = "GOAL: enter challenge and bank the tier mark (350+ at tier 1) over five target rounds. DANGER: three attempts a round, falling too far behind eliminates you early, hints and quitting a started run add debt, and every rematch rolls a fresh sequence. SCORE and GRADE lines track the net score. Try 4d6kh3, 2d20+5, 3d6, then roll or roll 10, or seed 42 to restart the rolls."

## Exact tables need every outcome counted in a U64, so the dice may have
## at most 10^15 outcomes (8d100 is too many; 20d5 and 7d100 fit).
max_outcomes : U64
max_outcomes = 1000000000000000

max_rolls : U64
max_rolls = 1000000

## Tables longer than this show only the summary lines.
max_rows : U64
max_rows = 40

no_dice : Dice
no_dice = { count: 0, sides: 0, low: Bool.False, keep: 0, minus: Bool.False, modifier: 0 }

start_rng : U64 -> U64
start_rng = |seed| seed % 2147483646 + 1

init : U64 -> Model
init = |seed| {
    picked: Bool.False,
    dice: no_dice,
    label: "",
    seed,
    rng: start_rng(seed),
    rolls: 0,
    last: [],
    message: help,
    ok: Bool.True,
    round: 0,
    attempts: 0,
    score: 0,
    best: 0,
    done: Bool.False,
    finished: Bool.False,
    history: [],
    tier: 1,
    debt: 0,
    hints: 0,
    runs: 0,
}

example : Model -> Model
example = |model| apply(model, ["dice", "4d6kh3"])

## Every accepted command leaves a message that depends only on the state,
## so a restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = if !model.picked {
        help
    } else if model.rolls == 0 {
        "Percentages are rounded to two places. Enter roll to roll these dice."
    } else {
        "Rolls are seeded: the same seed and dice give the same rolls."
    }
    { ..model, ok: Bool.True, message }
}

## Aliases (play, r, n, retry, free, ...) run the same commands; only the
## canonical name is ever written to the history a snapshot saves.
apply : Model, List(Str) -> Model
apply = |model, words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    if count == 1 and (command == "challenge" or command == "play" or command == "quest" or command == "start" or command == "c") {
        start_challenge(model)
    } else if count == 1 and (command == "again" or command == "retry" or command == "rematch" or command == "a") {
        again(model)
    } else if count == 1 and command == "restart" {
        reset_model(model)
    } else if count == 1 and (command == "next" or command == "n") {
        next_round(model)
    } else if count == 1 and (command == "lab" or command == "free" or command == "l") {
        leave_lab(model)
    } else if count == 1 and command == "hint" {
        hint_command(model)
    } else if command == "dice" and count == 2 {
        choose_dice(model, Commands.arg(words, 1))
    } else if (command == "roll" or command == "r") and count == 1 {
        roll_times(model, 1)
    } else if (command == "roll" or command == "r") and count == 2 {
        times = digits(Str.to_utf8(Commands.arg(words, 1)), 7)
        if times.ok {
            roll_times(model, times.value)
        } else {
            chosen = choose_dice(model, Commands.arg(words, 1))
            if chosen.ok { roll_times(chosen, 1) } else { chosen }
        }
    } else if command == "seed" and count == 2 {
        seed = digits(Str.to_utf8(Commands.arg(words, 1)), 19)
        if model.round > 0 {
            Commands.fail(model, "The seed is locked during a challenge. Enter lab to change it.")
        } else if seed.ok {
            settle({ ..model, seed: seed.value, rng: start_rng(seed.value), rolls: 0, last: [], history: record(model, "seed ${seed.value.to_str()}") })
        } else {
            Commands.fail(model, "Enter a seed as a whole number of at most 19 digits.")
        }
    } else if count == 1 and looks_like_dice(command) {
        ## Notation-shaped input gets the parser's specific refusal
        ## (wrong count, sides, keep, ...) instead of generic help.
        choose_dice(model, command)
    } else if count == 0 {
        Commands.fail(model, "Enter a command: challenge, 4d6kh3, roll, or help.")
    } else if command == "dice" or command == "seed" or command == "roll" or command == "r" {
        Commands.fail(model, "Usage: dice 4d6kh3, seed 42, roll, or roll 10. Nothing changed.")
    } else if command == "challenge" or command == "play" or command == "quest" or command == "start" or command == "c" or command == "again" or command == "retry" or command == "rematch" or command == "a" or command == "next" or command == "n" or command == "lab" or command == "free" or command == "l" or command == "restart" or command == "hint" {
        Commands.fail(model, "Enter ${command} on its own, with nothing after it. Nothing changed.")
    } else {
        Commands.fail(model, "Unknown command '${command}'. Enter help for the commands. Nothing changed.")
    }
}

## Notation starts with a digit count or a bare d followed by digits.
looks_like_dice : Str -> Bool
looks_like_dice = |command| {
    bytes = Str.to_utf8(command)
    first = RocText.byte_at(bytes, 0)
    second = RocText.byte_at(bytes, 1)
    (first >= 48 and first <= 57) or (first == 100 and second >= 48 and second <= 57)
}

## Append a canonical command to the history, once a challenge has begun
## one; plain lab sessions keep the compact seed/dice/roll snapshot.
record : Model, Str -> List(Str)
record = |model, entry| {
    if List.is_empty(model.history) { model.history } else { List.append(model.history, entry) }
}

choose_dice : Model, Str -> Model
choose_dice = |model, text| {
    parsed = parse_dice(text)
    if !parsed.ok {
        Commands.fail(model, parsed.why)
    } else if model.round > 0 {
        choose_challenge_dice(model, parsed.dice)
    } else {
        label = if List.is_empty(model.history) { text } else { canonical_dice(parsed.dice) }
        next = { ..model, picked: Bool.True, dice: parsed.dice, label, rng: start_rng(model.seed), rolls: 0, last: [], history: record(model, "dice ${label}") }
        settle(next)
    }
}

## The one spelling of a dice expression that history and challenge
## labels use: 4d6dl1 and 4D6KH3 both become 4d6kh3.
canonical_dice : Dice -> Str
canonical_dice = |dice| {
    keep = if dice.keep == dice.count {
        ""
    } else if dice.low {
        "kl${dice.keep.to_str()}"
    } else {
        "kh${dice.keep.to_str()}"
    }
    modifier = if dice.modifier == 0 {
        ""
    } else if dice.minus {
        "-${dice.modifier.to_str()}"
    } else {
        "+${dice.modifier.to_str()}"
    }
    "${dice.count.to_str()}d${dice.sides.to_str()}${keep}${modifier}"
}

roll_times : Model, U64 -> Model
roll_times = |model, times| {
    if model.round > 0 {
        if times == 1 {
            challenge_roll(model)
        } else {
            Commands.fail(model, "Challenge rolls one at a time. Enter roll.")
        }
    } else if !model.picked {
        Commands.fail(model, "Enter dice first, like 4d6kh3.")
    } else if times == 0 {
        Commands.fail(model, "Roll at least once.")
    } else if model.rolls + times > max_rolls {
        Commands.fail(model, "Make at most 1000000 rolls per seed. Enter seed to restart.")
    } else {
        rolled = List.fold(List.repeat(0, times), { rng: model.rng, last: model.last }, |acc, _x| roll_once(acc.rng, model.dice))
        settle({ ..model, rng: rolled.rng, rolls: model.rolls + times, last: rolled.last, history: record(model, "roll ${times.to_str()}") })
    }
}

## The challenge: five rounds, each with a fixed dice pool and a target
## total. The player picks any keep/drop notation for the pool (the lab
## table shows the exact odds of each choice), then rolls up to three
## attempts; notation may change between attempts, but the seeded
## generator runs on, so a change never replays the same dice. A round
## banks its best attempt: 100 for an exact hit, 50/30/10 for landing
## 1/2/3 away, 0 further off, plus 25 per unused attempt when an exact
## hit ends the round early. Win by banking 350 or more.
total_rounds : U64
total_rounds = 5

attempts_per_round : U64
attempts_per_round = 3

win_score : U64
win_score = 350

## Tier 1 is the original game (win at 350). Winning raises the tier
## for the next run (+25 on the mark and every grade band, capped at
## tier 7 / 500); losing lowers it (-25, floored at tier 0 / 325), so
## a win escalates and a loss eases the retry. Debt is points owed
## for hints and for quitting a started run: it is deducted from the
## run's net score and grade, survives again/reset/lab/seed changes
## and snapshot restore, and is only settled when a run finishes.
max_tier : U64
max_tier = 7

max_hints : U64
max_hints = 2

hint_cost : U64
hint_cost = 30

quit_cost : U64
quit_cost = 25

max_debt : U64
max_debt = 150

win_at : U64 -> U64
win_at = |tier| win_score - 25 + 25 * tier

capped_debt : U64, U64 -> U64
capped_debt = |debt, extra| if debt + extra > max_debt { max_debt } else { debt + extra }

round_count : U64 -> U64
round_count = |round_no| if round_no == 2 { 3 } else if round_no == 3 { 5 } else if round_no == 4 { 2 } else if round_no == 5 { 6 } else { 4 }

round_sides : U64 -> U64
round_sides = |round_no| if round_no == 2 { 8 } else if round_no == 4 { 20 } else { 6 }

round_target : U64 -> U64
round_target = |round_no| if round_no == 2 { 14 } else if round_no == 3 { 17 } else if round_no == 4 { 15 } else if round_no == 5 { 20 } else { 13 }

pool_text : U64 -> Str
pool_text = |round_no| "${round_count(round_no).to_str()}d${round_sides(round_no).to_str()}"

## The challenge generator starts from a shifted seed, so rolling the
## same dice in the lab first cannot preview the challenge sequence.
## Each run in a history shifts it again by its run index, so a
## rematch, reset or lab-and-rechallenge never replays memorised
## dice: run 0 is the original sequence, later runs differ.
challenge_rng : U64, U64 -> U64
challenge_rng = |seed, run_index| start_rng(seed + 1000003 + 7919 * run_index)

## Final grade bands over the 750-point maximum (150 a round), on the
## net score; every band shifts with the tier like the win mark.
grade_at : U64, U64 -> Str
grade_at = |score, tier| {
    shift = 25 * tier
    if score + 25 >= 600 + shift {
        "S"
    } else if score + 25 >= 500 + shift {
        "A"
    } else if score + 25 >= 425 + shift {
        "B"
    } else if score >= win_at(tier) {
        "C"
    } else if score + 25 >= 250 + shift {
        "D"
    } else {
        "F"
    }
}

grade_for : U64 -> Str
grade_for = |score| grade_at(score, 1)

attempts_text : U64 -> Str
attempts_text = |left| if left == 1 { "1 attempt left" } else { "${left.to_str()} attempts left" }

round_intro : Model, U64 -> Str
round_intro = |model, round_no| "Round ${round_no.to_str()}/${total_rounds.to_str()}: hit ${round_target(round_no).to_str()} with ${pool_text(round_no)} (keep/drop only). Tier ${model.tier.to_str()}: bank ${win_at(model.tier).to_str()}+ net of ${model.debt.to_str()} debt. Enter notation, hint, or example."

fresh_challenge : Model, List(Str), Str -> Model
fresh_challenge = |model, history, message| {
    ..model,
    picked: Bool.False,
    dice: no_dice,
    label: "",
    rng: challenge_rng(model.seed, model.runs),
    rolls: 0,
    last: [],
    message,
    ok: Bool.True,
    round: 1,
    attempts: 0,
    score: 0,
    best: 0,
    done: Bool.False,
    finished: Bool.False,
    history,
    hints: 0,
    runs: model.runs + 1,
}

start_challenge : Model -> Model
start_challenge = |model| {
    if model.round > 0 {
        Commands.fail(model, "A challenge is already running. Enter again to restart it or lab to leave.")
    } else {
        ## Re-entering from the lab keeps the previous runs, debt and
        ## tier. Replay needs those same commands to rebuild the next RNG.
        history = if List.is_empty(model.history) { ["seed ${model.seed.to_str()}"] } else { model.history }
        fresh_challenge(model, List.append(history, "challenge"), round_intro(model, 1))
    }
}

## Leaving a finished run settles its debt and moves the tier: up
## after a win, down after a loss. Quitting a started run instead
## adds quit debt and keeps the tier, so reset/again/lab farming
## cannot shed a bad start for free.
settled : Model -> Model
settled = |model| {
    if model.finished {
        won_run = RocNum.sub_floor(model.score, model.debt) >= win_at(model.tier)
        tier = if won_run {
            if model.tier >= max_tier { max_tier } else { model.tier + 1 }
        } else if model.tier == 0 {
            0
        } else {
            model.tier - 1
        }
        { ..model, tier, debt: 0 }
    } else if model.rolls > 0 {
        { ..model, debt: capped_debt(model.debt, quit_cost) }
    } else {
        model
    }
}

again : Model -> Model
again = |model| {
    if model.round == 0 {
        start_challenge(model)
    } else {
        next = settled(model)
        fresh_challenge(next, List.append(model.history, "again"), "Again! ${round_intro(next, 1)}")
    }
}

next_round : Model -> Model
next_round = |model| {
    if model.round == 0 {
        Commands.fail(model, "No challenge is running. Enter challenge to play.")
    } else if model.finished {
        Commands.fail(model, "The challenge is finished. Enter again for a rematch or lab for free rolls.")
    } else if !model.done {
        left = attempts_per_round - model.attempts
        Commands.fail(model, "Finish round ${model.round.to_str()} first: ${attempts_text(left)}.")
    } else {
        round_no = model.round + 1
        { ..model, picked: Bool.False, dice: no_dice, label: "", last: [], ok: Bool.True, message: round_intro(model, round_no), round: round_no, attempts: 0, best: 0, done: Bool.False, history: List.append(model.history, "next") }
    }
}

leave_lab : Model -> Model
leave_lab = |model| {
    if model.round == 0 {
        Commands.fail(model, "Already in the lab. Enter challenge to play.")
    } else {
        next = settled(model)
        note = if model.finished {
            "Next challenge is tier ${next.tier.to_str()} (bank ${win_at(next.tier).to_str()}+); debt settled."
        } else if next.debt > model.debt {
            "Quitting a started run adds ${quit_cost.to_str()} debt (now ${next.debt.to_str()}); it carries into the next challenge."
        } else {
            "Debt ${next.debt.to_str()} carries into the next challenge."
        }
        { ..next, ok: Bool.True, message: "Left at score ${model.score.to_str()}. ${note} Back in the lab: notation, roll, or challenge.", round: 0, attempts: 0, best: 0, done: Bool.False, finished: Bool.False, history: List.append(model.history, "lab") }
    }
}

## The hint is the one oracle: it names the keep/drop notation with
## the highest expected points for this round's target (exact table,
## ties by exact-hit count). It is capped at max_hints per run, costs
## hint_cost debt each, never picks the dice for you, and its debt
## survives again/reset/lab/seed/restore until a run finishes.
hint_command : Model -> Model
hint_command = |model| {
    if model.round == 0 {
        Commands.fail(model, "Hints are for a challenge round. Enter challenge to play; the lab table is free.")
    } else if model.finished {
        Commands.fail(model, "The challenge is finished. Enter again for a rematch or lab for free rolls.")
    } else if model.done {
        Commands.fail(model, "Round ${model.round.to_str()} is banked. Enter next.")
    } else if model.hints >= max_hints {
        Commands.fail(model, "No hints left this run (cap ${max_hints.to_str()}). Read the exact table and enter notation.")
    } else if model.debt + hint_cost > max_debt {
        Commands.fail(model, "Debt is at the ${max_debt.to_str()} cap; finish this run to settle it before another hint.")
    } else {
        best = best_notation(model.round)
        debt = model.debt + hint_cost
        hints = model.hints + 1
        { ..model, ok: Bool.True, debt, hints, message: "Hint ${hints.to_str()}/${max_hints.to_str()} (+${hint_cost.to_str()} debt, now ${debt.to_str()}): try ${best.label} - exact ${best.exact}, expected ${best.expected} points. Enter it or roll your own.", history: List.append(model.history, "hint") }
    }
}

## Every legal keep/drop form of the pool, scored by expected points
## against the target over the exact distribution.
best_notation : U64 -> { label : Str, exact : Str, expected : Str }
best_notation = |round_no| {
    count = round_count(round_no)
    sides = round_sides(round_no)
    target = round_target(round_no)
    total = outcomes(count, sides)
    forms = List.concat(
        List.map(RocList.indices(count), |i| { count, sides, low: Bool.False, keep: i + 1, minus: Bool.False, modifier: 0 }),
        List.map(RocList.indices(count), |i| { count, sides, low: Bool.True, keep: i + 1, minus: Bool.False, modifier: 0 }),
    )
    scored = List.map(forms, |dice| {
        counts = distribution(dice)
        weighted = List.fold(RocList.indices(List.len(counts)), 0, |acc, i| acc + points_for(i, target) * (List.get(counts, i) ?? 0))
        exact_count = List.get(counts, target) ?? 0
        { dice, weighted, exact_count }
    })
    best = List.fold(scored, { dice: { count, sides, low: Bool.False, keep: count, minus: Bool.False, modifier: 0 }, weighted: 0, exact_count: 0 }, |acc, entry| {
        if entry.weighted > acc.weighted or (entry.weighted == acc.weighted and entry.exact_count > acc.exact_count) { entry } else { acc }
    })
    hundredths = (best.weighted * 100 + total / 2) / total
    { label: canonical_dice(best.dice), exact: percent_text(best.exact_count, total), expected: "${(hundredths / 100).to_str()}.${pad2(hundredths % 100)}" }
}

choose_challenge_dice : Model, Dice -> Model
choose_challenge_dice = |model, dice| {
    if model.finished {
        Commands.fail(model, "The challenge is finished. Enter again for a rematch or lab for free rolls.")
    } else if model.done {
        Commands.fail(model, "Round ${model.round.to_str()} is banked. Enter next.")
    } else if dice.count != round_count(model.round) or dice.sides != round_sides(model.round) or dice.modifier > 0 {
        Commands.fail(model, "Round ${model.round.to_str()} uses ${pool_text(model.round)} with keep/drop only, no modifier. Start from ${pool_text(model.round)} and add kh, kl, dh or dl.")
    } else {
        label = canonical_dice(dice)
        left = attempts_per_round - model.attempts
        { ..model, picked: Bool.True, dice, label, last: [], ok: Bool.True, message: "Target ${round_target(model.round).to_str()} with ${label}. Enter roll (${attempts_text(left)}).", history: List.append(model.history, "dice ${label}") }
    }
}

points_for : U64, U64 -> U64
points_for = |total, target| {
    distance = if total >= target { total - target } else { target - total }
    if distance == 0 {
        100
    } else if distance == 1 {
        50
    } else if distance == 2 {
        30
    } else if distance == 3 {
        10
    } else {
        0
    }
}

challenge_roll : Model -> Model
challenge_roll = |model| {
    if model.finished {
        Commands.fail(model, "The challenge is finished. Enter again for a rematch or lab for free rolls.")
    } else if model.done {
        Commands.fail(model, "Round ${model.round.to_str()} is banked. Enter next.")
    } else if !model.picked {
        Commands.fail(model, "Choose notation first: enter ${pool_text(model.round)} or a keep/drop form of it.")
    } else {
        rolled = roll_once(model.rng, model.dice)
        kept = kept_dice(model.dice, rolled.last)
        total = List.fold(kept, 0, |acc, v| acc + v)
        target = round_target(model.round)
        points = points_for(total, target)
        attempts = model.attempts + 1
        best = if points > model.best { points } else { model.best }
        exact_hit = total == target
        round_done = exact_hit or attempts >= attempts_per_round
        bonus = if exact_hit { 25 * (attempts_per_round - attempts) } else { 0 }
        banked = if round_done { best + bonus } else { 0 }
        score = model.score + banked
        ## Sudden death: once even perfect remaining rounds (150 each)
        ## cannot reach the winning mark, the challenge ends at once
        ## instead of dragging through rounds that cannot matter.
        mark = win_at(model.tier)
        net = RocNum.sub_floor(score, model.debt)
        reachable = RocNum.sub_floor(score + 150 * (total_rounds - model.round), model.debt)
        finished = round_done and (model.round == total_rounds or reachable < mark)
        left = attempts_per_round - attempts
        debt_note = if model.debt > 0 { " (gross ${score.to_str()} - debt ${model.debt.to_str()})" } else { "" }
        message = if finished and net >= mark {
            "Total ${total.to_str()}: banked ${banked.to_str()}. Final ${net.to_str()}/${mark.to_str()}: you win! Grade ${grade_at(net, model.tier)}.${debt_note} Enter again (tier up) or lab."
        } else if finished and model.round < total_rounds {
            "Total ${total.to_str()}: banked ${banked.to_str()}. Eliminated: even perfect rounds reach only ${reachable.to_str()}/${mark.to_str()}. Grade ${grade_at(net, model.tier)}.${debt_note} Enter again (tier down) or lab."
        } else if finished {
            "Total ${total.to_str()}: banked ${banked.to_str()}. Final ${net.to_str()}/${mark.to_str()}: not enough. Grade ${grade_at(net, model.tier)}.${debt_note} Enter again (tier down) or lab."
        } else if exact_hit {
            "Exact ${total.to_str()}! Banked ${banked.to_str()} (${best.to_str()} + ${bonus.to_str()} bonus). Score ${score.to_str()}. Enter next."
        } else if round_done {
            "Total ${total.to_str()}, ${points.to_str()} points. Banked ${banked.to_str()}; score ${score.to_str()}. Enter next."
        } else {
            "Total ${total.to_str()} vs target ${target.to_str()}: ${points.to_str()} points; round best ${best.to_str()}. ${attempts_text(left)}."
        }
        { ..model, rng: rolled.rng, rolls: model.rolls + 1, last: rolled.last, ok: Bool.True, message, attempts, score, best: if round_done { 0 } else { best }, done: round_done, finished, history: List.append(model.history, "roll") }
    }
}

roll_once : U64, Dice -> { rng : U64, last : List(U64) }
roll_once = |rng, dice| List.fold(List.repeat(0, dice.count), { rng, last: [] }, |acc, _x| {
    drawn = sample(acc.rng, dice.sides)
    { rng: drawn.rng, last: List.append(acc.last, drawn.index + 1) }
})

## Park-Miller MINSTD with rejection, so every face is equally likely.
sample : U64, U64 -> { rng : U64, index : U64 }
sample = |rng, width| {
    next = (rng * 48271) % 2147483647
    raw = next - 1
    if raw >= 2147483646 - (2147483646 % width) {
        sample(next, width)
    } else {
        { rng: next, index: raw % width }
    }
}

## ASCII digits only, at least one and at most `most` of them.
digits : List(U8), U64 -> { ok : Bool, value : U64 }
digits = |bytes, most| {
    if List.is_empty(bytes) or List.len(bytes) > most {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

## The run of digits from `index`, at most seven of them.
take_digits : List(U8), U64, U64, U64 -> { value : U64, next : U64, count : U64 }
take_digits = |bytes, index, value, count| {
    b = RocText.byte_at(bytes, index)
    if b >= 48 and b <= 57 and count < 7 {
        take_digits(bytes, index + 1, value * 10 + (b - 48).to_u64(), count + 1)
    } else {
        { value, next: index, count }
    }
}

lower : U8 -> U8
lower = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

bad_notation = "Write dice like 3d6, 4d6kh3, 4d6dl1, 2d20kl1 or 2d20+5."

## NdS, an optional khK / klK / dhK / dlK, and an optional +M or -M.
parse_dice : Str -> { ok : Bool, dice : Dice, why : Str }
parse_dice = |text| {
    bytes = List.map(Str.to_utf8(text), lower)
    n = take_digits(bytes, 0, 0, 0)
    count = if n.count == 0 { 1 } else { n.value }
    s = take_digits(bytes, n.next + 1, 0, 0)
    mark = RocText.byte_at(bytes, s.next)
    side = RocText.byte_at(bytes, s.next + 1)
    k = take_digits(bytes, s.next + 2, 0, 0)
    selecting = (mark == 107 or mark == 100) and (side == 104 or side == 108) and k.count > 0
    after = if selecting { k.next } else { s.next }
    keep_high = if !selecting { Bool.True } else if mark == 107 { side == 104 } else { side == 108 }
    dropping = selecting and mark == 100
    sign = RocText.byte_at(bytes, after)
    m = take_digits(bytes, after + 1, 0, 0)
    signed = (sign == 43 or sign == 45) and m.count > 0
    finish = if signed { m.next } else { after }
    keep = if !selecting { count } else if dropping { if k.value < count { count - k.value } else { 0 } } else { k.value }
    dice = { count, sides: s.value, low: !keep_high, keep, minus: signed and sign == 45, modifier: if signed { m.value } else { 0 } }
    if RocText.byte_at(bytes, n.next) != 100 or s.count == 0 or finish != List.len(bytes) {
        { ok: Bool.False, dice: no_dice, why: bad_notation }
    } else if count < 1 or count > 20 {
        { ok: Bool.False, dice: no_dice, why: "Roll from 1 to 20 dice." }
    } else if s.value < 2 or s.value > 100 {
        { ok: Bool.False, dice: no_dice, why: "Use dice with 2 to 100 sides." }
    } else if keep < 1 or keep > count {
        { ok: Bool.False, dice: no_dice, why: "Keep at least one die and no more than you roll." }
    } else if dice.modifier > 1000 {
        { ok: Bool.False, dice: no_dice, why: "Keep the modifier between -1000 and +1000." }
    } else if outcomes(count, s.value) > max_outcomes {
        { ok: Bool.False, dice: no_dice, why: "Those dice have too many outcomes to count exactly. Use fewer or smaller dice." }
    } else {
        { ok: Bool.True, dice, why: "" }
    }
}

## sides^count, stopping just past max_outcomes so it cannot overflow.
outcomes : U64, U64 -> U64
outcomes = |count, sides| List.fold(List.repeat(0, count), 1, |acc, _x| {
    if acc > max_outcomes / sides { max_outcomes + 1 } else { acc * sides }
})

## n choose k, exact at every step.
choose : U64, U64 -> U64
choose = |n, k| List.fold(RocList.indices(k), 1, |acc, i| acc * (n - i) / (i + 1))

## dst[i] += ways * src[i - shift] for every i at or past `shift`.
add_shifted : List(U64), List(U64), U64, U64 -> List(U64)
add_shifted = |dst, src, shift, ways| List.map_with_index(dst, |x, i| {
    if i >= shift { x + ways * (List.get(src, i - shift) ?? 0) } else { x }
})

## How many of the `sides`^`count` outcomes give each kept sum (the list
## index), before the modifier. Faces are visited from the best end: high
## faces first when keeping the highest dice, low faces first otherwise.
## State n holds the sums with n dice not yet given a face; the dice
## already placed are exactly the best ones, so the first `keep` of them
## count. Each step places c of the remaining dice on the current face in
## choose(n, c) ways, and the last face takes every die left.
distribution : Dice -> List(U64)
distribution = |dice| {
    width = dice.keep * dice.sides + 1
    zeros = List.repeat(0, width)
    unit = List.set(zeros, 0, 1) ?? zeros
    start = List.map_with_index(List.repeat(0, dice.count + 1), |_z, i| if i == dice.count { unit } else { zeros })
    faces = List.map(RocList.indices(dice.sides), |i| if dice.low { i + 1 } else { dice.sides - i })
    final = List.fold(faces, { states: start, step: 0 }, |acc, face| {
        last = acc.step + 1 == dice.sides
        next = List.fold(RocList.indices(dice.count + 1), List.repeat(zeros, dice.count + 1), |built, left| {
            src = List.get(acc.states, left) ?? zeros
            placed = dice.count - left
            choices = if last { [left] } else { RocList.indices(left + 1) }
            List.fold(choices, built, |inner, c| {
                gained = RocNum.min_u64(placed + c, dice.keep) - RocNum.min_u64(placed, dice.keep)
                dest = left - c
                old = List.get(inner, dest) ?? zeros
                List.set(inner, dest, add_shifted(old, src, face * gained, choose(left, c))) ?? inner
            })
        })
        { states: next, step: acc.step + 1 }
    })
    List.get(final.states, 0) ?? zeros
}

## A kept sum with the modifier applied, as text that may be negative.
total_text : Dice, U64 -> Str
total_text = |dice, sum| {
    if !dice.minus {
        (sum + dice.modifier).to_str()
    } else if sum >= dice.modifier {
        (sum - dice.modifier).to_str()
    } else {
        "-${(dice.modifier - sum).to_str()}"
    }
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

pad3 : U64 -> Str
pad3 = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

pad4 : U64 -> Str
pad4 = |n| if n < 10 { "000${n.to_str()}" } else if n < 100 { "00${n.to_str()}" } else if n < 1000 { "0${n.to_str()}" } else { n.to_str() }

## Ten-thousandths without trailing zeros: 12.2446, 7.5, 7.
units_text : U64 -> Str
units_text = |units| {
    whole = (units / 10000).to_str()
    f = units % 10000
    if f == 0 {
        whole
    } else if f % 1000 == 0 {
        "${whole}.${(f / 1000).to_str()}"
    } else if f % 100 == 0 {
        "${whole}.${pad2(f / 100)}"
    } else if f % 10 == 0 {
        "${whole}.${pad3(f / 10)}"
    } else {
        "${whole}.${pad4(f)}"
    }
}

## The exact mean rounded half up to four places, modifier included.
mean_text : Dice, List(U64), U64 -> Str
mean_text = |dice, counts, total| {
    weighted = List.fold(RocList.indices(List.len(counts)), 0, |acc, i| acc + i * (List.get(counts, i) ?? 0))
    quotient = weighted / total
    rounded = ((weighted % total) * 10000 + total / 2) / total
    units = quotient * 10000 + rounded
    shift = dice.modifier * 10000
    if !dice.minus {
        units_text(units + shift)
    } else if units >= shift {
        units_text(units - shift)
    } else {
        "-${units_text(shift - units)}"
    }
}

## A share of the outcomes as a percentage rounded half up to two places.
percent_text : U64, U64 -> Str
percent_text = |count, total| {
    hundredths = (count * 10000 + total / 2) / total
    "${(hundredths / 100).to_str()}.${pad2(hundredths % 100)}%"
}

kept_dice : Dice, List(U64) -> List(U64)
kept_dice = |dice, rolled| {
    ordered = List.sort_with(rolled, |a, b| {
        if a == b { Same } else if (a > b) != dice.low { Before } else { After }
    })
    List.take_first(ordered, dice.keep)
}

spaced : List(U64) -> Str
spaced = |values| Str.join_with(List.map(values, |v| v.to_str()), " ")

lines : Model -> List(Str)
lines = |model| {
    if model.round == 0 {
        lab_lines(model)
    } else {
        List.concat(challenge_lines(model), lab_lines(model))
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.finished {
        mark = win_at(model.tier)
        net = RocNum.sub_floor(model.score, model.debt)
        verdict = if net >= mark { "you win!" } else { "not enough." }
        [
            "GOAL: bank ${mark.to_str()}+ net over ${total_rounds.to_str()} rounds (tier ${model.tier.to_str()}).",
            "DANGER: none - the challenge is over; again moves the tier and settles debt.",
            "SCORE: ${net.to_str()} net (${model.score.to_str()} banked - ${model.debt.to_str()} debt) | Win at ${mark.to_str()}",
            "GRADE: ${grade_at(net, model.tier)} final (S at ${(575 + 25 * model.tier).to_str()}, win/C at ${mark.to_str()})",
            "Challenge finished: score ${net.to_str()} (win at ${mark.to_str()}) - ${verdict} Grade ${grade_at(net, model.tier)}.",
            "Enter again for a rematch or lab for free rolls.",
        ]
    } else {
        live = model.score + model.best
        left = attempts_per_round - model.attempts
        ## Best this round can still bank: an exact hit on the next
        ## attempt (with its unused-attempt bonus) or the best so far.
        round_max = if model.done {
            0
        } else if left == 0 {
            model.best
        } else {
            exact_next = 100 + 25 * (left - 1)
            if exact_next > model.best { exact_next } else { model.best }
        }
        mark = win_at(model.tier)
        live_net = RocNum.sub_floor(live, model.debt)
        reachable = RocNum.sub_floor(model.score + round_max + 150 * (total_rounds - model.round), model.debt)
        danger = if RocNum.sub_floor(model.score, model.debt) >= mark {
            "DANGER: the win is secured at ${RocNum.sub_floor(model.score, model.debt).to_str()} net; only your grade is at risk. ${attempts_text(left)} this round."
        } else if live_net >= mark {
            "DANGER: the live net score is past ${mark.to_str()} but not banked yet; finish the round to keep it. ${attempts_text(left)}."
        } else if reachable < mark {
            "DANGER: ${mark.to_str()} is out of reach (at most ${reachable.to_str()} net); this round only sets your grade. ${attempts_text(left)}."
        } else {
            "DANGER: ${attempts_text(left)} this round; need ${(mark - live_net).to_str()} more net points, at most ${reachable.to_str()} still reachable or you are eliminated."
        }
        status = if model.done {
            "SCORE: ${RocNum.sub_floor(model.score, model.debt).to_str()} net (${model.score.to_str()} banked - ${model.debt.to_str()} debt) | Round banked - enter next | Win at ${mark.to_str()}"
        } else {
            "SCORE: ${live_net.to_str()} live net (${model.score.to_str()} banked + ${model.best.to_str()} round best - ${model.debt.to_str()} debt) | Attempts left: ${left.to_str()} | Win at ${mark.to_str()}"
        }
        [
            "GOAL: bank ${mark.to_str()}+ net over ${total_rounds.to_str()} rounds (tier ${model.tier.to_str()}); round ${model.round.to_str()} target is ${round_target(model.round).to_str()} with ${pool_text(model.round)}.",
            danger,
            status,
            "GRADE: ${grade_at(live_net, model.tier)} projected at the live net score (S at ${(575 + 25 * model.tier).to_str()}, win/C at ${mark.to_str()}); hints left ${(max_hints - model.hints).to_str()} at ${hint_cost.to_str()} debt each.",
            "Challenge round ${model.round.to_str()}/${total_rounds.to_str()}: hit ${round_target(model.round).to_str()} with ${pool_text(model.round)} (keep/drop, no modifier)",
        ]
    }
}

lab_lines : Model -> List(Str)
lab_lines = |model| {
    if !model.picked {
        []
    } else {
        dice = model.dice
        counts = distribution(dice)
        total = outcomes(dice.count, dice.sides)
        sums = List.keep_if(RocList.indices(List.len(counts)), |i| (List.get(counts, i) ?? 0) > 0)
        top = List.fold(counts, 0, |acc, c| if c > acc { c } else { acc })
        modes = List.keep_if(sums, |i| (List.get(counts, i) ?? 0) == top)
        lowest = dice.keep
        highest = dice.keep * dice.sides
        summary = [
            "Dice: ${model.label}",
            "Range: ${total_text(dice, lowest)} to ${total_text(dice, highest)}",
            "Mean: ${mean_text(dice, counts, total)}",
            "Most likely: ${Str.join_with(List.map(modes, |i| total_text(dice, i)), ", ")} (${top.to_str()}/${total.to_str()} each, ${percent_text(top, total)})",
        ]
        table = if List.len(sums) > max_rows {
            ["Table: ${List.len(sums).to_str()} totals, too many to list here."]
        } else {
            List.map(sums, |i| {
                c = List.get(counts, i) ?? 0
                "${total_text(dice, i)}: ${c.to_str()}/${total.to_str()} ${percent_text(c, total)}"
            })
        }
        rolled = if model.rolls == 0 or List.is_empty(model.last) {
            []
        } else {
            kept = kept_dice(dice, model.last)
            sum = List.fold(kept, 0, |acc, v| acc + v)
            ["Roll ${model.rolls.to_str()}: ${spaced(model.last)} | kept ${spaced(kept)} | total ${total_text(dice, sum)}"]
        }
        List.concat(List.concat(summary, rolled), table)
    }
}

## A plain first run / lab session encodes byte-identically to the
## legacy form. Once debt, tier or run count carry state a player
## would want to edit away, an additive check token seals the
## history: deleting a hint/again part or altering the token makes
## restore fall back instead of forging a cleaner state. Legacy
## snapshots without the token still replay exactly as before.
checksum : Str -> U64
checksum = |text| List.fold(Str.to_utf8(text), 5381, |acc, b| (acc * 33 + b.to_u64()) % 1000000007)

snapshot : Model -> Str
snapshot = |m| {
    if List.is_empty(m.history) {
        seed = ["seed ${m.seed.to_str()}"]
        dice = if m.picked { ["dice ${m.label}"] } else { [] }
        rolled = if m.rolls == 0 { [] } else { ["roll ${m.rolls.to_str()}"] }
        Str.join_with(List.concat(List.concat(seed, dice), rolled), "; ")
    } else {
        body = Str.join_with(m.history, "; ")
        if m.debt > 0 or m.tier != 1 or m.runs > 1 or m.hints > 0 {
            "${body}; check ${checksum(body).to_str()}"
        } else {
            body
        }
    }
}

## Old lab snapshots replay as before, challenge histories replay
## command by command, and alias parts are accepted and normalized.
restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "; ")
    last_part = List.last(parts) ?? ""
    sealed = Str.starts_with(last_part, "check ")
    body_parts = if sealed { List.take_first(parts, List.len(parts) - 1) } else { parts }
    seal_value = digits(Str.to_utf8(Commands.arg(Str.split_on(last_part, " "), 1)), 10)
    seal_ok = if sealed {
        seal_value.ok and !List.is_empty(body_parts) and seal_value.value == checksum(Str.join_with(body_parts, "; "))
    } else {
        Bool.True
    }
    replayed = List.fold(body_parts, { model: init(0), good: Bool.True }, |acc, part| {
        ## A snapshot only ever records canonical commands and carries
        ## no score field, so replaying it cannot forge a result;
        ## alias/case/bracket spellings are accepted and normalized.
        canon = Str.trim(canonical_input(part))
        known = Str.starts_with(canon, "seed ") or Str.starts_with(canon, "dice ") or Str.starts_with(canon, "roll ")
            or canon == "roll" or canon == "r" or canon == "challenge" or canon == "play" or canon == "quest"
            or canon == "start" or canon == "c" or canon == "again" or canon == "retry" or canon == "rematch" or canon == "a"
            or canon == "next" or canon == "n" or canon == "lab" or canon == "free" or canon == "l"
            or canon == "reset" or canon == "restart" or canon == "example" or canon == "help" or canon == "hint"
        next = update(acc.model, 1, part)
        { model: next, good: acc.good and known and next.ok }
    })
    if replayed.good and seal_ok { replayed.model } else { init(0) }
}

## Golden fixtures, checked by hand and by brute force over every roll:
## 4d6 keep highest 3 has 1296 outcomes, mean 15869/1296 = 12.2446, and
## 13 is the most likely total with 172 ways; 2d6 peaks at 7 with 6/36.
fixture : Model
fixture = example(init(0))


semantic_document_ok : Model -> Bool
semantic_document_ok = |m| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_document_ok(init(0))
expect semantic_document_ok(example(init(0)))
expect semantic_document_ok(update(init(42), 1, "challenge"))
expect action_tokens(update(init(42), 1, "challenge")) == ["4d6", "hint", "again", "lab", "help"]

expect List.take_first(lines(fixture), 4) == ["Dice: 4d6kh3", "Range: 3 to 18", "Mean: 12.2446", "Most likely: 13 (172/1296 each, 13.27%)"]
expect distribution(parse_dice("4d6kh3").dice) == [0, 0, 0, 1, 4, 10, 21, 38, 62, 91, 122, 148, 167, 172, 160, 131, 94, 54, 21]
expect List.fold(distribution(parse_dice("4d6kh3").dice), 0, |acc, c| acc + c) == 1296
expect List.get(lines(fixture), 4) == Ok("3: 1/1296 0.08%") and List.last(lines(fixture)) == Ok("18: 21/1296 1.62%")
expect List.len(lines(fixture)) == 20
two_d6 : List(Str)
two_d6 = lines(update(init(0), 1, "2d6"))
expect List.get(two_d6, 2) == Ok("Mean: 7") and List.get(two_d6, 3) == Ok("Most likely: 7 (6/36 each, 16.67%)")
expect List.get(two_d6, 9) == Ok("7: 6/36 16.67%")
# Dropping the lowest is keeping the rest; keeping the lowest mirrors it.
expect distribution(parse_dice("4d6dl1").dice) == distribution(parse_dice("4d6kh3").dice)
expect distribution(parse_dice("4d6kl3").dice) == [0, 0, 0, 21, 54, 94, 131, 160, 172, 167, 148, 122, 91, 62, 38, 21, 10, 4, 1]
expect distribution(parse_dice("4d6dh1").dice) == distribution(parse_dice("4d6kl3").dice)
expect List.get(lines(update(init(0), 1, "4d6kl3")), 2) == Ok("Mean: 8.7554")
# Ties list every most likely total, and modifiers shift every total.
expect List.get(lines(update(init(0), 1, "3d6")), 3) == Ok("Most likely: 10, 11 (27/216 each, 12.50%)")
expect List.take_first(lines(update(init(0), 1, "2d20+5")), 4) == ["Dice: 2d20+5", "Range: 7 to 45", "Mean: 26", "Most likely: 26 (20/400 each, 5.00%)"]
expect List.take_first(lines(update(init(0), 1, "d4-10")), 4) == ["Dice: d4-10", "Range: -9 to -6", "Mean: -7.5", "Most likely: -9, -8, -7, -6 (1/4 each, 25.00%)"]
expect List.get(lines(update(init(0), 1, "1d4-2")), 4) == Ok("-1: 1/4 25.00%")
expect List.get(lines(update(init(0), 1, "4D6KH3")), 2) == Ok("Mean: 12.2446")
# Big tables show the summary only.
expect List.last(lines(update(init(0), 1, "10d20"))) == Ok("Table: 191 totals, too many to list here.")
expect List.fold(distribution(parse_dice("7d100").dice), 0, |acc, c| acc + c) == 100000000000000
# Seeded rolls: seed 0 rolls 1 6 6 1 first, and seed 42 rolls 1 3 5 5 then 2 3 1 6.
expect List.get(lines(update(fixture, 1, "roll")), 4) == Ok("Roll 1: 1 6 6 1 | kept 6 6 1 | total 13")
seeded : Model
seeded = update(update(update(init(0), 1, "seed 42"), 1, "4d6kh3"), 1, "roll 2")
expect List.get(lines(seeded), 4) == Ok("Roll 2: 2 3 1 6 | kept 6 3 2 | total 11")
expect List.get(lines(update(update(init(0), 1, "seed 42"), 1, "roll 2d20+5")), 4) == Ok("Roll 1: 13 1 | kept 13 1 | total 19")
expect List.get(lines(update(update(update(init(0), 1, "seed 42"), 1, "4d6kl3"), 1, "roll")), 4) == Ok("Roll 1: 1 3 5 5 | kept 1 3 5 | total 9")
expect update(seeded, 1, "roll").rolls == 3 and update(update(seeded, 1, "roll"), 1, "dice 4d6kh3").rolls == 0
# Malformed input is a typed error that keeps the previous result.
expect update(init(0), 1, "dice 4x6").message == "ERROR: ${bad_notation}"
expect !update(init(0), 1, "dice 4d").ok and !update(init(0), 1, "dice d").ok and !update(init(0), 1, "dice 4d6k3").ok
expect !update(init(0), 1, "dice 4d6kh3+").ok and !update(init(0), 1, "dice 4d6kh3x").ok and !update(init(0), 1, "dice 4d6+1+1").ok
expect update(init(0), 1, "dice 21d6").message == "ERROR: Roll from 1 to 20 dice."
expect update(init(0), 1, "dice 0d6").message == "ERROR: Roll from 1 to 20 dice."
expect update(init(0), 1, "dice 2d1").message == "ERROR: Use dice with 2 to 100 sides."
expect update(init(0), 1, "dice 2d101").message == "ERROR: Use dice with 2 to 100 sides."
expect update(init(0), 1, "dice 4d6kh5").message == "ERROR: Keep at least one die and no more than you roll."
expect update(init(0), 1, "dice 4d6dl4").message == "ERROR: Keep at least one die and no more than you roll."
expect update(init(0), 1, "dice 4d6kh0").message == "ERROR: Keep at least one die and no more than you roll."
expect update(init(0), 1, "dice 2d6+1001").message == "ERROR: Keep the modifier between -1000 and +1000."
expect update(init(0), 1, "dice 8d100").message == "ERROR: Those dice have too many outcomes to count exactly. Use fewer or smaller dice."
expect update(init(0), 1, "dice 20d5").ok and update(init(0), 1, "dice 2d6-1000").ok
expect update(init(0), 1, "roll").message == "ERROR: Enter dice first, like 4d6kh3."
expect !update(fixture, 1, "roll 0").ok and !update(fixture, 1, "roll 1000001").ok
expect !update(fixture, 1, "seed -1").ok and !update(fixture, 1, "").ok
expect lines(update(fixture, 1, "dice nope")) == lines(fixture)
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(fixture) == "seed 0; dice 4d6kh3"
expect restore(snapshot(fixture)) == fixture
expect snapshot(seeded) == "seed 42; dice 4d6kh3; roll 2"
expect restore(snapshot(seeded)) == seeded
# A browser starts the lab with the clock as its seed, and a save keeps it.
expect restore(snapshot(init(1766560007919))).seed == 1766560007919
expect restore(snapshot(init(7))) == init(7)
expect restore("seed 0; dice 4d6kh9") == init(0) and restore("seed 0; nope") == init(0) and restore("") == init(0)
expect view(restore(snapshot(seeded))) == view(seeded)
expect Str.contains(view(fixture), "Dice Notation & Probability Lab") and Str.contains(records(fixture), "Mean: 12.2446")
expect Str.contains(stdio_view(update(init(0), 1, "2d6")), "7: 6/36 16.67%")

## Challenge fixtures (the challenge generator is seed-shifted, so
## these differ from lab rolls of the same dice). Seed 6 banks
## 100 + 150 + 125 + 0 + 125 = 500, a grade-A win. Seed 2 banks
## 30 + 10 + 30 + 50 = 120 and is eliminated after round 4, when
## even a perfect round 5 reaches only 270.
play : Model, List(Str) -> Model
play = |model, commands| List.fold(commands, model, |acc, command| update(acc, 1, command))

won : Model
won = play(init(6), ["play", "4d6kh3", "r", "r", "r", "n", "dice 3d8kh2", "roll", "next", "5d6kh4", "roll", "roll", "next", "dice 2d20kh1", "roll", "roll", "roll", "next", "6d6kh4", "roll", "roll"])

lost : Model
lost = play(init(2), ["challenge", "dice 4d6kh3", "roll", "roll", "roll", "next", "dice 3d8kh2", "roll", "roll", "roll", "next", "dice 5d6kh4", "roll", "roll", "roll", "next", "dice 2d20kh1", "roll", "roll", "roll"])

expect points_for(13, 13) == 100 and points_for(12, 13) == 50 and points_for(15, 13) == 30 and points_for(10, 13) == 10 and points_for(9, 13) == 0
expect List.take_first(lines(update(init(42), 1, "challenge")), 5) == ["GOAL: bank 350+ net over 5 rounds (tier 1); round 1 target is 13 with 4d6.", "DANGER: 3 attempts left this round; need 350 more net points, at most 750 still reachable or you are eliminated.", "SCORE: 0 live net (0 banked + 0 round best - 0 debt) | Attempts left: 3 | Win at 350", "GRADE: F projected at the live net score (S at 600, win/C at 350); hints left 2 at 30 debt each.", "Challenge round 1/5: hit 13 with 4d6 (keep/drop, no modifier)"]
expect Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [help]")
expect Str.contains(stdio_view(update(init(42), 1, "challenge")), "Buttons: [4d6] [hint] [again] [lab] [help]")
# Warnings keep the challenge state and spend no attempt.
expect update(update(init(42), 1, "challenge"), 1, "roll").message == "ERROR: Choose notation first: enter 4d6 or a keep/drop form of it."
expect update(update(init(42), 1, "challenge"), 1, "2d20+5").message == "ERROR: Round 1 uses 4d6 with keep/drop only, no modifier. Start from 4d6 and add kh, kl, dh or dl."
expect !update(update(init(42), 1, "challenge"), 1, "4d6+1").ok and update(update(init(42), 1, "challenge"), 1, "4d6+1").attempts == 0
expect update(update(init(42), 1, "challenge"), 1, "next").message == "ERROR: Finish round 1 first: 3 attempts left."
expect update(update(init(42), 1, "challenge"), 1, "seed 7").message == "ERROR: The seed is locked during a challenge. Enter lab to change it."
expect update(play(init(42), ["challenge", "4d6kh3"]), 1, "roll 3").message == "ERROR: Challenge rolls one at a time. Enter roll."
expect !update(update(init(42), 1, "challenge"), 1, "challenge").ok and !update(init(0), 1, "next").ok and !update(init(0), 1, "lab").ok and snapshot(play(init(42), ["again"])) == "seed 42; challenge"
# An exact first roll banks 100 plus the 50 unused-attempt bonus, and
# aliases and shouting notation normalize into the canonical history.
exact : Model
exact = play(init(23), ["play", "4D6KH3", "r"])
expect exact.score == 150 and exact.done and exact.label == "4d6kh3"
expect exact.message == "Exact 13! Banked 150 (100 + 50 bonus). Score 150. Enter next."
expect snapshot(exact) == "seed 23; challenge; dice 4d6kh3; roll" and restore(snapshot(exact)) == exact
expect snapshot(restore("seed 23; play; dice 4d6kh3; r")) == "seed 23; challenge; dice 4d6kh3; roll"
expect update(exact, 1, "roll").message == "ERROR: Round 1 is banked. Enter next."
expect play(exact, ["n", "example"]).label == "3d8" and play(exact, ["n"]).round == 2 and play(exact, ["n"]).attempts == 0
expect play(init(23), ["challenge", "roll 4d6kh3"]).score == 150
# Changing notation between attempts keeps the generator running:
# seed 0 rolls 4 6 1 6 (plain total 17, 0 points), then 5 4 1 5
# keeping the highest three for 14 (50 points).
switched : Model
switched = play(init(0), ["challenge", "4d6", "roll", "4d6kh3", "roll"])
expect switched.attempts == 2 and switched.best == 50 and switched.score == 0
expect switched.message == "Total 14 vs target 13: 50 points; round best 50. 1 attempt left."
expect List.get(lines(switched), 2) == Ok("SCORE: 50 live net (0 banked + 50 round best - 0 debt) | Attempts left: 1 | Win at 350")
# Full playthroughs to a win and a loss, with snapshot roundtrips.
expect won.finished and won.score == 500 and won.round == 5
expect won.message == "Total 20: banked 125. Final 500/350: you win! Grade A. Enter again (tier up) or lab."
expect List.get(lines(won), 4) == Ok("Challenge finished: score 500 (win at 350) - you win! Grade A.") and List.get(lines(won), 3) == Ok("GRADE: A final (S at 600, win/C at 350)")
expect Str.contains(stdio_view(won), "Buttons: [again] [lab] [help]")
expect snapshot(won) == "seed 6; challenge; dice 4d6kh3; roll; roll; roll; next; dice 3d8kh2; roll; next; dice 5d6kh4; roll; roll; next; dice 2d20kh1; roll; roll; roll; next; dice 6d6kh4; roll; roll"
expect restore(snapshot(won)) == won and view(restore(snapshot(won))) == view(won)
expect lost.finished and lost.score == 120 and lost.round == 4
expect lost.message == "Total 18: banked 50. Eliminated: even perfect rounds reach only 270/350. Grade F. Enter again (tier down) or lab."
expect restore(snapshot(lost)) == lost
expect !update(won, 1, "roll").ok and !update(won, 1, "next").ok
# Again restarts the challenge; lab hands the dice back to free play,
# and later lab commands keep appending canonical history.
expect play(won, ["again"]).round == 1 and play(won, ["again"]).score == 0 and play(won, ["again"]).attempts == 0
expect Str.starts_with(snapshot(play(won, ["retry"])), "${snapshot(won)}; again; check ") and restore(snapshot(play(won, ["again"]))) == play(won, ["again"])
expect play(won, ["lab"]).round == 0 and restore(snapshot(play(won, ["lab"]))) == play(won, ["lab"])
expect Str.starts_with(snapshot(play(won, ["free", "dice 2d6", "r"])), "${snapshot(won)}; lab; dice 2d6; roll 1; check ")
expect restore(snapshot(play(won, ["lab", "dice 2d6", "roll"]))) == play(won, ["lab", "dice 2d6", "roll"])

# Canonicalisation: caps and bracketed button labels drive the same
# commands as typing them, and only canonical names reach the tape.
expect update(init(42), 1, "[CHALLENGE]").round == 1
expect play(init(23), ["Challenge", "[4D6KH3]", "[ROLL]"]).score == 150
expect snapshot(play(init(23), ["[Play]", "4D6KH3", "R"])) == "seed 23; challenge; dice 4d6kh3; roll"
expect update(init(0), 1, "HELP").ok and update(fixture, 1, "[example]").label == "4d6kh3"
expect snapshot(restore("seed 23; [CHALLENGE]; dice 4D6KH3; [r]")) == "seed 23; challenge; dice 4d6kh3; roll"
# Every rejection says what was wrong and changes nothing.
expect update(fixture, 1, "bogus").message == "ERROR: Unknown command 'bogus'. Enter help for the commands. Nothing changed."
expect !update(fixture, 1, "challenge now").ok and Str.contains(update(fixture, 1, "challenge now").message, "on its own")
expect !update(fixture, 1, "dice").ok and Str.contains(update(fixture, 1, "dice").message, "Usage:")
expect update(init(0), 1, "4d6kh9").message == "ERROR: Keep at least one die and no more than you roll."
expect update(fixture, 1, "bogus").label == fixture.label and update(fixture, 1, "bogus").rolls == fixture.rolls
# Buttons are state-aware: no roll before notation, no re-pick button
# for the dice already chosen, and the hint button only while the
# capped, debt-paid hint is still available.
expect Str.contains(stdio_view(play(init(42), ["challenge", "4d6"])), "Buttons: [roll] [hint] [again] [lab] [help]")
expect Str.contains(stdio_view(play(init(42), ["challenge", "4d6kh3"])), "Buttons: [roll] [4d6] [hint] [again] [lab] [help]")
expect Str.contains(stdio_view(fixture), "Buttons: [challenge] [roll] [help]")
expect play(init(42), ["challenge", "example"]).label == "4d6"
# Reset preserves the setup: a challenge rematches from the same
# seed, the lab keeps its dice and seed and only clears the rolls.
expect play(exact, ["reset"]).round == 1 and play(exact, ["reset"]).score == 0 and play(exact, ["reset"]).seed == 23
expect Str.starts_with(snapshot(play(exact, ["RESET"])), "${snapshot(exact)}; again; check ")
expect restore(snapshot(play(exact, ["reset"]))) == play(exact, ["reset"])
expect update(seeded, 1, "reset").label == "4d6kh3" and update(seeded, 1, "reset").seed == 42 and update(seeded, 1, "reset").rolls == 0
expect Str.starts_with(snapshot(play(won, ["rematch"])), "${snapshot(won)}; again; check ")
# Grades, and the lab cannot preview the challenge sequence: seed 23
# rolls a lab total of 14 with these dice, the challenge hits 13.
expect grade_for(600) == "S" and grade_for(500) == "A" and grade_for(425) == "B" and grade_for(350) == "C" and grade_for(250) == "D" and grade_for(249) == "F"
expect List.get(lines(play(init(23), ["4d6kh3", "roll"])), 4) == Ok("Roll 1: 6 4 4 3 | kept 6 4 4 | total 14")
expect exact.score == 150

# Second pass: hint oracle is capped and debt-paid; debt survives
# again/reset/lab/seed/restore; quitting a started run adds debt;
# rematches roll a fresh sequence; win escalates, loss eases.
hinted : Model
hinted = play(init(42), ["challenge", "hint"])
expect hinted.debt == 30 and hinted.hints == 1 and !hinted.picked
expect hinted.message == "Hint 1/2 (+30 debt, now 30): try 4d6kh3 - exact 13.27%, expected 34.01 points. Enter it or roll your own."
expect play(hinted, ["hint"]).debt == 60 and !play(hinted, ["hint", "hint"]).ok and play(hinted, ["hint", "hint"]).debt == 60
expect Str.contains(play(hinted, ["hint", "hint"]).message, "ERROR:")
expect !Str.contains(stdio_view(play(hinted, ["hint"])), "[hint]") and Str.contains(stdio_view(hinted), "Buttons: [4d6] [hint] [again] [lab] [help]")
expect play(hinted, ["again"]).debt == 30 and play(hinted, ["again"]).hints == 0 and play(hinted, ["reset"]).debt == 30
expect play(hinted, ["lab"]).debt == 30 and play(hinted, ["lab", "seed 7", "challenge"]).debt == 30
expect restore(snapshot(hinted)) == hinted and Str.contains(snapshot(hinted), "; hint; check ")
expect restore("${snapshot(hinted)}x") == init(0)
expect !update(init(0), 1, "hint").ok and update(hinted, 1, "[HINT]").debt == 60
# Quitting after seeing a roll costs debt and the rematch sequence
# differs (seed 0 run 0 rolls 4 6 1 6; run 1 rolls 3 4 3 6), so
# memorised dice cannot be replayed for an exact hit.
quit_run : Model
quit_run = play(init(0), ["challenge", "4d6", "roll", "again"])
expect quit_run.debt == 25 and quit_run.runs == 2 and quit_run.tier == 1 and quit_run.score == 0
expect play(quit_run, ["4d6", "roll"]).last == [3, 4, 3, 6]
expect play(init(0), ["challenge", "4d6", "roll", "lab"]).debt == 25
expect restore(snapshot(quit_run)) == quit_run
# Win escalates the next run, loss eases it, via again or via lab.
expect play(won, ["again"]).tier == 2 and win_at(play(won, ["again"]).tier) == 375 and play(won, ["again"]).debt == 0
expect play(won, ["lab", "challenge"]).tier == 2
expect play(lost, ["again"]).tier == 0 and win_at(play(lost, ["again"]).tier) == 325
expect play(lost, ["lab", "challenge"]).tier == 0
# Re-entry must replay the same run index, tier, debt and generator.
expect restore(snapshot(play(won, ["lab", "play"]))) == play(won, ["lab", "play"])
expect restore(snapshot(play(lost, ["lab", "retry"]))) == play(lost, ["lab", "retry"])
expect restore(snapshot(play(hinted, ["lab", "seed 7", "challenge"]))) == play(hinted, ["lab", "seed 7", "challenge"])
expect grade_at(600, 1) == "S" and grade_at(600, 2) == "A" and grade_at(325, 0) == "C" and grade_at(324, 0) == "D"
# Junk is a loud ERROR with zero state change, snapshot included,
# in the lab and mid-challenge with debt on the books.
expect snapshot(update(hinted, 1, "bogus junk")) == snapshot(hinted) and update(hinted, 1, "bogus junk").debt == 30
expect update(hinted, 1, "hint now").message == "ERROR: Enter hint on its own, with nothing after it. Nothing changed."
expect update(hinted, 1, "roll!!").ok == Bool.False and update(hinted, 1, "roll!!").attempts == hinted.attempts and update(hinted, 1, "roll!!").rng == hinted.rng
expect Str.starts_with(update(fixture, 1, "dice").message, "ERROR: Usage:")
