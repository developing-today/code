import cal.Recurrence
import kit.Commands
import kit.Panel
import primitives.OptionalCap

App := {}. {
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
        update: |model, line| update(model, 1, line),
        view: stdio_view,
    }
}

Model : {
    planned : Bool,
    last_frost : Recurrence.Date,
    sow_date : Recurrence.Date,
    germination_date : Recurrence.Date,
    maturity_date : Recurrence.Date,
    indoor_weeks : U64,
    germination_days : U64,
    maturity_days : U64,
    seed_count : U64,
    age_years : U64,
    viability_percent : U64,
    challenge_round : U64,
    challenge_score : U64,
    challenge_attempts : U64,
    challenge_round_attempts : U64,
    challenge_done : Bool,
    challenge_debt : U64,
    seed_variant : U64,
    message : Str,
    ok : Bool,
}

DateResult : { ok : Bool, value : Recurrence.Date }
NumberResult : { ok : Bool, value : U64 }
ShiftResult : { ok : Bool, value : Recurrence.Date }

title = "Seed Germination Planner"
app_id = "seed-germination-planner"
help = "plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE (e.g. plan 2026-04-15 8 7 65 50 85 2). challenge: 3 rounds, 6 moves each, seed budgets 60/110/220; plan/example/more-seeds/fresh/earlier/hasten/hint count as moves, hint costs 15 pts, premature next costs 10 pts and a move; unpaid penalties become debt repaid from the next bank and kept across reset/retry, and hint/premature next are refused once debt reaches 60+ pts until a bank repays it. Bank 100/150/200 minus 10 per extra move (min 25); win by banking round 3 at 200+ (S 400+, A 300+, B 200+, C 125+, D 75+, E 25+, F under 25). A win rotates the next run to the next goal variant, a loss eases it toward the legacy variant, however the finished run is cleared. Aliases (any case): start, play, bank, clue, more, sow. reset keeps your plan and forfeits the challenge; resetting a live run at score 0 adds 10 pts of debt per move already spent, so wasted moves cannot be laundered."

## Seed 0 is the legacy goal set; seeds 1 and 2 (mod 3) tighten
## different clauses, so a memorised tray sequence is not enough.
init : U64 -> Model
init = |seed| {
    planned: Bool.False,
    last_frost: { year: 0, month: 0, day: 0 },
    sow_date: { year: 0, month: 0, day: 0 },
    germination_date: { year: 0, month: 0, day: 0 },
    maturity_date: { year: 0, month: 0, day: 0 },
    indoor_weeks: 0,
    germination_days: 0,
    maturity_days: 0,
    seed_count: 0,
    age_years: 0,
    viability_percent: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_attempts: 0,
    challenge_round_attempts: 0,
    challenge_done: Bool.False,
    challenge_debt: 0,
    seed_variant: seed % 3,
    message: "Use help, try the worked example, or type challenge.",
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

## Verbatim, state-aware button row: every label is an exact
## arg-less command the update accepts in this state, so the deck,
## text box and terminal all agree. Tray buttons at their cap or
## over the seed budget, a hint/premature next refused at the debt
## cap, and every move button once the sixth move has met the
## target are omitted rather than listed dead. Panel labels below
## are the same strings, built from the same verb list.
adjust_legal : Model, Str -> Bool
adjust_legal = |model, verb| {
    if !model.planned {
        Bool.False
    } else if in_challenge(model) and model.challenge_round_attempts >= 6 and target_met(model) {
        Bool.False
    } else if verb == "more-seeds" and in_challenge(model) and model.seed_count + 50 > seed_budget(model.challenge_round) {
        Bool.False
    } else if verb == "more-seeds" and model.seed_count + 50 > 100000 {
        Bool.False
    } else if verb == "fresh" and model.viability_percent >= 100 and model.age_years == 0 {
        Bool.False
    } else if verb == "earlier" and model.indoor_weeks + 2 > 52 {
        Bool.False
    } else if verb == "hasten" and in_challenge(model) and model.maturity_days <= 55 {
        Bool.False
    } else if verb == "hasten" and model.maturity_days == 0 {
        Bool.False
    } else {
        Bool.True
    }
}

hint_legal : Model -> Bool
hint_legal = |model| in_challenge(model) and model.challenge_round_attempts < 6 and !(model.challenge_score < 15 and model.challenge_debt >= 60)

next_legal : Model -> Bool
next_legal = |model| in_challenge(model) and (target_met(model) or !(model.challenge_score < 10 and model.challenge_debt >= 60))

example_legal : Model -> Bool
example_legal = |model| !(in_challenge(model) and model.challenge_round_attempts >= 6 and target_met(model))

button_verbs : Model -> List(Str)
button_verbs = |model| {
    if model.challenge_done {
        ["challenge", "example", "help", "reset"]
    } else if model.challenge_round > 0 and !model.planned {
        with_example = if example_legal(model) { ["example"] } else { [] }
        with_hint = if hint_legal(model) { List.append(with_example, "hint") } else { with_example }
        with_next = if next_legal(model) { List.append(with_hint, "next") } else { with_hint }
        List.concat(with_next, ["help", "reset"])
    } else if model.challenge_round > 0 {
        tray = List.keep_if(["more-seeds", "fresh", "earlier", "hasten"], |verb| adjust_legal(model, verb))
        with_example = if example_legal(model) { List.concat(["example"], tray) } else { tray }
        with_hint = if hint_legal(model) { List.append(with_example, "hint") } else { with_example }
        with_next = if next_legal(model) { List.append(with_hint, "next") } else { with_hint }
        List.concat(with_next, ["help", "reset"])
    } else if model.planned {
        tray = List.keep_if(["more-seeds", "fresh", "earlier", "hasten"], |verb| adjust_legal(model, verb))
        List.concat(List.concat(["challenge", "example"], tray), ["help", "reset"])
    } else {
        ["challenge", "example", "help"]
    }
}

button_row : Model -> Str
button_row = |model| "Buttons: ${Str.join_with(List.map(button_verbs(model), |verb| "[${verb}]"), " ")}"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    buttons = List.map(button_verbs(model), |verb| { id: verb, action: verb, label: verb })
    data = panel(model)
    Panel.render({ ..data, lines: List.append(data.lines, button_row(model)) }, buttons)
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${button_row(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| {
    base = if !model.planned {
        []
    } else {
        [
            "Last frost: ${format_date(model.last_frost)}",
            "Indoor sow date: ${format_date(model.sow_date)} (${model.indoor_weeks.to_str()} weeks before last frost)",
            "Expected germination: ${format_date(model.germination_date)} (${model.germination_days.to_str()} days after sowing)",
            "Approximate maturity: ${format_date(model.maturity_date)} (${model.maturity_days.to_str()} days after last frost)",
            "Expected seedlings: ${expected_seedlings(model).to_str()} of ${model.seed_count.to_str()}",
            "Packet age: ${model.age_years.to_str()} years; current viability: ${model.viability_percent.to_str()}%",
        ]
    }
    List.concat(base, challenge_lines(model))
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_round == 0 {
        []
    } else if model.challenge_done {
        verdict = if run_won(model) { "You win! Type challenge to play again, or reset." } else { "You lose this time. Type challenge to retry." }
        [
            "Challenge complete: score ${model.challenge_score.to_str()} pts, grade ${grade_text(model.challenge_score)}",
            "DANGER: unpaid penalty debt ${model.challenge_debt.to_str()} pts is repaid from the next bank, even after reset/retry.",
            verdict,
        ]
    } else {
        status = if !model.planned {
            "Status: fresh tray - enter a plan or press example. ${moves_left(model).to_str()} moves left."
        } else if target_met(model) {
            "Status: target met! Type next to bank ${bank_points(model).to_str()} pts."
        } else if model.viability_percent < 60 {
            "DANGER: viability under 60% wastes seed. Missing: ${missing_text(model)}(${moves_left(model).to_str()} moves left)"
        } else if moves_left(model) <= 2 {
            "DANGER: only ${moves_left(model).to_str()} moves left this round. Missing: ${missing_text(model)}"
        } else {
            "Warning: target not met yet. Missing: ${missing_text(model)}(${moves_left(model).to_str()} moves left)"
        }
        [
            "Challenge round ${model.challenge_round.to_str()}/3: score ${model.challenge_score.to_str()} pts, attempts ${model.challenge_attempts.to_str()}, debt ${model.challenge_debt.to_str()} pts",
            "GOAL: ${goal_text(model)}",
            "DANGER: 6 moves this round (${moves_left(model).to_str()} left); hint/premature next penalties become debt at score 0; seed budget ${seed_budget(model.challenge_round).to_str()} max.",
            status,
        ]
    }
}

## Variant thresholds (seed 0 legacy): variant 1 needs 10 indoor
## weeks in round 1; variant 2 needs 90% viability in round 1,
## maturity 55-60d in round 2 and 12 indoor weeks in round 3.
need_seedlings : Model -> U64
need_seedlings = |model| if model.challenge_round == 1 { 40 } else if model.challenge_round == 2 { 90 } else { 180 }

need_viability : Model -> U64
need_viability = |model| {
    if model.challenge_round == 1 and model.seed_variant == 2 { 90 }
    else if model.challenge_round == 1 { 80 }
    else if model.challenge_round == 2 { 90 }
    else { 95 }
}

need_weeks : Model -> U64
need_weeks = |model| {
    if model.challenge_round == 1 and model.seed_variant == 1 { 10 }
    else if model.challenge_round == 1 { 6 }
    else if model.challenge_round == 3 and model.seed_variant == 2 { 12 }
    else if model.challenge_round == 3 { 10 }
    else { 0 }
}

maturity_cap : Model -> U64
maturity_cap = |model| {
    if model.challenge_round == 3 { 60 }
    else if model.seed_variant == 2 { 60 }
    else { 70 }
}

goal_text : Model -> Str
goal_text = |model| {
    if model.challenge_round == 1 {
        "${need_seedlings(model).to_str()}+ seedlings, ${need_viability(model).to_str()}%+ viability, ${need_weeks(model).to_str()}+ weeks indoors, 60 seeds max"
    } else if model.challenge_round == 2 {
        "90+ seedlings, 90%+ viability, germ. 5-7d, maturity 55-${maturity_cap(model).to_str()}d, 110 seeds max"
    } else {
        "180+ seedlings, 95%+ viability, ${need_weeks(model).to_str()}+ wks, maturity 55-60d, age 1-, 220 seeds max"
    }
}

## A hint is a paid move (-15 pts or debt, counts toward the
## 6-move round). It names which tray buttons move which clause,
## never an exact winning sequence.
hint_text : U64 -> Str
hint_text = |round_num| match round_num {
    1 => "Hint (-15 pts/debt, counts as a move): compare the tray with the GOAL line; fresh lifts viability, earlier lifts indoor weeks, more-seeds lifts seedlings within budget."
    2 => "Hint (-15 pts/debt, counts as a move): seedlings are seeds x viability rounded; check the germination/maturity windows before spending moves on size."
    _ => "Hint (-15 pts/debt, counts as a move): every clause tightens at once, so fix the clause the status line names first and watch the seed budget."
}

seed_budget : U64 -> U64
seed_budget = |round_num| match round_num {
    1 => 60
    2 => 110
    _ => 220
}

moves_left : Model -> U64
moves_left = |model| if model.challenge_round_attempts >= 6 { 0 } else { 6 - model.challenge_round_attempts }

## Exactly which goal clauses the current tray misses, so a failed
## move teaches instead of just warning.
missing_text : Model -> Str
missing_text = |model| {
    seedlings = expected_seedlings(model)
    a = if seedlings < need_seedlings(model) { "${(need_seedlings(model) - seedlings).to_str()} more seedlings; " } else { "" }
    b = if model.viability_percent < need_viability(model) { "viability ${need_viability(model).to_str()}%+; " } else { "" }
    c = if need_weeks(model) > 0 and model.indoor_weeks < need_weeks(model) { "${need_weeks(model).to_str()}+ weeks indoors; " } else { "" }
    d = if model.challenge_round == 2 and model.germination_days > 7 { "germination 7d or less; " } else if model.challenge_round == 2 and model.germination_days < 5 { "germination 5d or more (real packet); " } else { "" }
    e = if model.challenge_round >= 2 and model.maturity_days > maturity_cap(model) { "maturity ${maturity_cap(model).to_str()}d or less; " } else if model.challenge_round >= 2 and model.maturity_days < 55 { "maturity 55d or more (real packet); " } else { "" }
    f = if model.challenge_round == 3 and model.age_years > 1 { "packet age 1 year or less; " } else { "" }
    g = if model.seed_count > seed_budget(model.challenge_round) { "seed budget ${seed_budget(model.challenge_round).to_str()} max (have ${model.seed_count.to_str()}); " } else { "" }
    "${a}${b}${c}${d}${e}${f}${g}"
}

base_points : U64 -> U64
base_points = |round_num| match round_num {
    1 => 100
    2 => 150
    _ => 200
}

bank_points : Model -> U64
bank_points = |model| {
    extra = if model.challenge_round_attempts > 1 { model.challenge_round_attempts - 1 } else { 0 }
    penalty = extra * 10
    base = base_points(model.challenge_round)
    if penalty + 25 >= base { 25 } else { base - penalty }
}

## Every band is reachable in a finished run: S/A/B by banking,
## C by banking two rounds then failing, D/E by banking one, F by
## banking none.
grade_text : U64 -> Str
grade_text = |score| {
    if score >= 400 { "S" }
    else if score >= 300 { "A" }
    else if score >= 200 { "B" }
    else if score >= 125 { "C" }
    else if score >= 75 { "D" }
    else if score >= 25 { "E" }
    else { "F" }
}

## A win is banking round 3 at 200+, not merely holding 200+ pts:
## banking two rounds then running out of moves in round 3 leaves
## a B-grade score on a lost run, and the verdict must say so.
run_won : Model -> Bool
run_won = |model| model.challenge_done and model.challenge_round == 3 and model.challenge_score >= 200 and target_met({ ..model, challenge_done: Bool.False })

## The next run is never an identical replay: a win rotates to the
## next goal variant, a loss eases one step toward the legacy
## variant 0. Applied however a finished run is cleared (retry,
## reset, or editing the tray), exactly once, so the rotation
## cannot be laundered; deliberate losses still carry their debt.
rotated_variant : Model -> U64
rotated_variant = |model| if run_won(model) { (model.seed_variant + 1) % 3 } else if model.seed_variant > 0 { model.seed_variant - 1 } else { 0 }

## Penalties are never floored away: what the score cannot pay
## becomes debt, repaid from the next bank and kept across
## reset/retry, so hint/premature-next farming cannot go free.
charge_points : Model, U64 -> Model
charge_points = |model, amount| {
    if model.challenge_score >= amount {
        { ..model, challenge_score: model.challenge_score - amount }
    } else {
        owed = model.challenge_debt + (amount - model.challenge_score)
        { ..model, challenge_score: 0, challenge_debt: if owed > 90 { 90 } else { owed } }
    }
}

target_met : Model -> Bool
target_met = |model| {
    if !model.planned or model.challenge_round == 0 or model.challenge_done {
        Bool.False
    } else if model.seed_count > seed_budget(model.challenge_round) {
        Bool.False
    } else if model.challenge_round == 1 {
        expected_seedlings(model) >= need_seedlings(model) and model.viability_percent >= need_viability(model) and model.indoor_weeks >= need_weeks(model)
    } else if model.challenge_round == 2 {
        expected_seedlings(model) >= 90 and model.viability_percent >= 90 and model.germination_days >= 5 and model.germination_days <= 7 and model.maturity_days >= 55 and model.maturity_days <= maturity_cap(model)
    } else {
        expected_seedlings(model) >= 180 and model.viability_percent >= 95 and model.indoor_weeks >= need_weeks(model) and model.maturity_days >= 55 and model.maturity_days <= 60 and model.age_years <= 1
    }
}

update : Model, U64, Str -> Model
update = |model, _process_id, raw| match Commands.read(raw, 160) {
    Multiline => Commands.fail(model, Commands.multiline_message)
    TooLong => Commands.fail(model, "Use at most 160 UTF-8 bytes. State unchanged.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => reset_model(model)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## Reset forfeits any challenge run but preserves the plan (setup)
## and any penalty debt, so it can never bank or refund a score.
## Resetting a live run at score 0 also converts the moves already
## spent this round into debt at 10 pts each (the same rate the
## bank would have deducted), so hint/premature-next information
## and wasted moves cannot be laundered into a full-price retry;
## a live run holding a banked score already forfeits that score.
## Resetting a finished run rotates the variant for the next run.
reset_model : Model -> Model
reset_model = |model| {
    forfeit_debt = if in_challenge(model) and model.challenge_score == 0 { model.challenge_debt + model.challenge_round_attempts * 10 } else { model.challenge_debt }
    capped_debt = if forfeit_debt > 90 { 90 } else { forfeit_debt }
    {
        ..model,
        challenge_round: 0,
        challenge_score: 0,
        challenge_attempts: 0,
        challenge_round_attempts: 0,
        challenge_done: Bool.False,
        challenge_debt: capped_debt,
        seed_variant: if model.challenge_done { rotated_variant(model) } else { model.seed_variant },
        ok: Bool.True,
        message: if model.planned { "Reset: challenge forfeited, plan kept, debt ${capped_debt.to_str()} pts kept. Type challenge for a fresh tray, or plan to change it." } else { "Reset: nothing to clear, debt ${capped_debt.to_str()} pts kept. Type example or challenge." },
    }
}

example : Model -> Model
example = |model| apply(model, ["plan", "2026-04-15", "8", "7", "65", "50", "85", "2"])

## Starting clears the tray: a plan loaded before the challenge (even
## a round-3-grade one) can never be banked without playing a move.
start_challenge : Model -> Model
start_challenge = |model| {
    if model.challenge_round > 0 and !model.challenge_done {
        Commands.fail(model, "Challenge already running: round ${model.challenge_round.to_str()}/3, score ${model.challenge_score.to_str()} pts, ${moves_left(model).to_str()} moves left. Bank it with next, or reset to forfeit (plan kept). State unchanged.")
    } else {
        fresh = {
            planned: Bool.False,
            last_frost: { year: 0, month: 0, day: 0 },
            sow_date: { year: 0, month: 0, day: 0 },
            germination_date: { year: 0, month: 0, day: 0 },
            maturity_date: { year: 0, month: 0, day: 0 },
            indoor_weeks: 0,
            germination_days: 0,
            maturity_days: 0,
            seed_count: 0,
            age_years: 0,
            viability_percent: 0,
            challenge_round: 1,
            challenge_score: 0,
            challenge_attempts: 0,
            challenge_round_attempts: 0,
            challenge_done: Bool.False,
            challenge_debt: model.challenge_debt,
            seed_variant: if model.challenge_done { rotated_variant(model) } else { model.seed_variant },
            ok: Bool.True,
            message: "",
        }
        { ..fresh, message: "Challenge round 1/3, fresh tray (goal variant ${fresh.seed_variant.to_str()}). GOAL: ${goal_text(fresh)}. DANGER: 6 moves this round; debt ${fresh.challenge_debt.to_str()} pts repaid from the first bank. Press example or enter a plan." }
    }
}

in_challenge : Model -> Bool
in_challenge = |model| model.challenge_round > 0 and !model.challenge_done

show_hint : Model -> Model
show_hint = |model| {
    if model.challenge_round == 0 {
        { ..model, ok: Bool.True, message: "Hint: type challenge to start, or example for a worked plan." }
    } else if model.challenge_done {
        { ..model, ok: Bool.True, message: "Hint: type challenge to play again for a better grade." }
    } else if model.challenge_round_attempts >= 6 {
        Commands.fail(model, "DANGER: no moves left this round, hint refused. Type next to bank if the target is met. State unchanged.")
    } else if model.challenge_score < 15 and model.challenge_debt >= 60 {
        Commands.fail(model, "DANGER: penalty debt is capped at 60+ pts until a bank repays it; hint refused. State unchanged, no move spent.")
    } else {
        charged_base = charge_points(model, 15)
        charged = {
            ..charged_base,
            challenge_attempts: model.challenge_attempts + 1,
            challenge_round_attempts: model.challenge_round_attempts + 1,
            ok: Bool.True,
            message: hint_text(model.challenge_round),
        }
        if charged.challenge_round_attempts >= 6 and !target_met(charged) {
            { ..charged, challenge_done: Bool.True, ok: Bool.False, message: "${hint_text(model.challenge_round)} DANGER: that was the last move and the target is unmet - you lose. Final score ${charged.challenge_score.to_str()} pts, grade ${grade_text(charged.challenge_score)}. Type challenge to retry." }
        } else {
            charged
        }
    }
}

next_round : Model -> Model
next_round = |model| {
    if model.challenge_round == 0 {
        Commands.fail(model, "No challenge yet. Type challenge to start round 1. State unchanged.")
    } else if model.challenge_done {
        { ..model, ok: Bool.True, message: "Challenge complete: grade ${grade_text(model.challenge_score)}. Type challenge to retry, or reset (keeps plan)." }
    } else if !target_met(model) and model.challenge_score < 10 and model.challenge_debt >= 60 {
        Commands.fail(model, "DANGER: penalty debt is capped at 60+ pts until a bank repays it; premature next refused. Make a tray move instead. State unchanged, no move spent.")
    } else if !target_met(model) {
        missing = if model.planned { missing_text(model) } else { "no tray yet - press example or enter a plan; " }
        spent_base = charge_points(model, 10)
        spent = {
            ..spent_base,
            challenge_attempts: model.challenge_attempts + 1,
            challenge_round_attempts: model.challenge_round_attempts + 1,
            ok: Bool.False,
            message: "Warning: goal not met, -10 pts/debt and a move spent. Missing: ${missing}GOAL: ${goal_text(model)}.",
        }
        if spent.challenge_round_attempts >= 6 {
            { ..spent, challenge_done: Bool.True, message: "DANGER: out of moves in round ${model.challenge_round.to_str()} - you lose. Final score ${spent.challenge_score.to_str()} pts, grade ${grade_text(spent.challenge_score)}, debt ${spent.challenge_debt.to_str()} pts kept. Type challenge to retry." }
        } else {
            spent
        }
    } else {
        gross = bank_points(model)
        repaid = if gross >= model.challenge_debt { model.challenge_debt } else { gross }
        banked = model.challenge_score + (gross - repaid)
        remaining_debt = model.challenge_debt - repaid
        if model.challenge_round >= 3 {
            verdict = if banked >= 200 { "You win!" } else { "You lose this time." }
            {
                ..model,
                challenge_score: banked,
                challenge_debt: remaining_debt,
                challenge_done: Bool.True,
                ok: Bool.True,
                message: "${verdict} Final score ${banked.to_str()} pts, grade ${grade_text(banked)}, debt ${remaining_debt.to_str()} pts. Type challenge to play again, or reset (keeps plan).",
            }
        } else {
            upcoming = model.challenge_round + 1
            advanced = {
                ..model,
                challenge_round: upcoming,
                challenge_score: banked,
                challenge_debt: remaining_debt,
                challenge_round_attempts: 0,
                ok: Bool.True,
                message: "",
            }
            { ..advanced, message: "Round banked! Score ${banked.to_str()} pts, debt ${remaining_debt.to_str()} pts. Round ${upcoming.to_str()}/3 (harder). GOAL: ${goal_text(advanced)}. Tray carried over; 6 moves." }
        }
    }
}

## Shared ending for every tray move (plan/example/adjust buttons):
## counts already applied by the caller, then win-check, exhaustion
## lose, danger and exact missing clauses.
finish_move : Model -> Model
finish_move = |candidate| {
    if !in_challenge(candidate) {
        candidate
    } else if target_met(candidate) {
        { ..candidate, message: "Target met! Type next to bank ${bank_points(candidate).to_str()} pts." }
    } else if candidate.challenge_round_attempts >= 6 {
        { ..candidate, challenge_done: Bool.True, ok: Bool.False, message: "DANGER: out of moves in round ${candidate.challenge_round.to_str()} - you lose. Missing: ${missing_text(candidate)}Final score ${candidate.challenge_score.to_str()} pts, grade ${grade_text(candidate.challenge_score)}. Type challenge to retry." }
    } else if candidate.viability_percent < 60 {
        { ..candidate, message: "DANGER: low viability wastes seed. Missing: ${missing_text(candidate)}${moves_left(candidate).to_str()} moves left; hint costs 15 pts/debt." }
    } else {
        { ..candidate, message: "Warning: goal not met yet. Missing: ${missing_text(candidate)}${moves_left(candidate).to_str()} moves left; hint costs 15 pts/debt." }
    }
}

## Tray-adjust buttons: real moves on the current plan, each costing
## a challenge move. Refusals explain the cap and spend nothing.
adjust : Model, Str -> Model
adjust = |model, verb| {
    if !model.planned {
        Commands.fail(model, "No tray yet: press example or enter a plan before ${verb}. State unchanged.")
    } else if in_challenge(model) and model.challenge_round_attempts >= 6 and target_met(model) {
        Commands.fail(model, "DANGER: no moves left and the target is met - type next to bank ${bank_points(model).to_str()} pts. State unchanged.")
    } else if verb == "more-seeds" and in_challenge(model) and model.seed_count + 50 > seed_budget(model.challenge_round) {
        Commands.fail(model, "Seed budget: round ${model.challenge_round.to_str()} allows ${seed_budget(model.challenge_round).to_str()} seeds max, tray has ${model.seed_count.to_str()}; more-seeds would exceed it. State unchanged, no move spent.")
    } else if verb == "more-seeds" and model.seed_count + 50 > 100000 {
        Commands.fail(model, "Seed cap: at most 100000 seeds. State unchanged, no move spent.")
    } else if verb == "fresh" and model.viability_percent >= 100 and model.age_years == 0 {
        Commands.fail(model, "Already the freshest packet: 100% viability, age 0. State unchanged, no move spent.")
    } else if verb == "earlier" and model.indoor_weeks + 2 > 52 {
        Commands.fail(model, "Indoor cap: at most 52 weeks before last frost. State unchanged, no move spent.")
    } else if verb == "hasten" and in_challenge(model) and model.maturity_days <= 55 {
        Commands.fail(model, "Packet floor: challenge maturity cannot go below 55 days. State unchanged, no move spent.")
    } else if verb == "hasten" and model.maturity_days == 0 {
        Commands.fail(model, "Maturity is already 0 days. State unchanged, no move spent.")
    } else {
        weeks = if verb == "earlier" { model.indoor_weeks + 2 } else { model.indoor_weeks }
        new_maturity = if verb == "hasten" { if model.maturity_days < 5 { 0 } else if in_challenge(model) and model.maturity_days - 5 < 55 { 55 } else { model.maturity_days - 5 } } else { model.maturity_days }
        sow = subtract_days(model.last_frost, weeks * 7)
        germ_date = add_days(sow.value, model.germination_days)
        maturity_date = add_days(model.last_frost, new_maturity)
        if !sow.ok or !germ_date.ok or !maturity_date.ok {
            Commands.fail(model, "The schedule falls outside the supported calendar range. State unchanged, no move spent.")
        } else {
            finish_move({
                ..model,
                sow_date: sow.value,
                germination_date: germ_date.value,
                maturity_date: maturity_date.value,
                indoor_weeks: weeks,
                maturity_days: new_maturity,
                seed_count: if verb == "more-seeds" { model.seed_count + 50 } else { model.seed_count },
                viability_percent: if verb == "fresh" { if model.viability_percent + 5 > 100 { 100 } else { model.viability_percent + 5 } } else { model.viability_percent },
                age_years: if verb == "fresh" and model.age_years > 0 { model.age_years - 1 } else { model.age_years },
                challenge_round: if model.challenge_done { 0 } else { model.challenge_round },
                challenge_score: if model.challenge_done { 0 } else { model.challenge_score },
                challenge_attempts: if in_challenge(model) { model.challenge_attempts + 1 } else if model.challenge_done { 0 } else { model.challenge_attempts },
                challenge_round_attempts: if in_challenge(model) { model.challenge_round_attempts + 1 } else if model.challenge_done { 0 } else { model.challenge_round_attempts },
                challenge_done: if model.challenge_done { Bool.False } else { model.challenge_done },
                seed_variant: if model.challenge_done { rotated_variant(model) } else { model.seed_variant },
                message: if model.challenge_done { "Tray adjusted (${verb}); finished challenge cleared, debt ${model.challenge_debt.to_str()} pts kept, next run uses goal variant ${rotated_variant(model).to_str()}." } else { "Tray adjusted (${verb})." },
                ok: Bool.True,
            })
        }
    }
}

lower_word : Str -> Str
lower_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = lower_word(Commands.arg(words, 0))
    argc = List.len(words)
    if verb == "" {
        Commands.fail(model, "Empty command. State unchanged. ${button_row(model)} - or type help.")
    } else if verb == "help" or verb == "?" {
        if argc == 1 { { ..model, ok: Bool.True, message: help } } else { Commands.fail(model, "help takes no arguments. State unchanged.") }
    } else if verb == "reset" {
        if argc == 1 { reset_model(model) } else { Commands.fail(model, "reset takes no arguments; it forfeits the challenge and keeps your plan. State unchanged.") }
    } else if verb == "example" {
        if argc == 1 { example(model) } else { Commands.fail(model, "example takes no arguments. State unchanged.") }
    } else if verb == "challenge" or verb == "start" or verb == "play" {
        if argc == 1 { start_challenge(model) } else { Commands.fail(model, "challenge takes no arguments. State unchanged.") }
    } else if verb == "hint" or verb == "clue" {
        if argc == 1 { show_hint(model) } else { Commands.fail(model, "hint takes no arguments (in a challenge it costs 15 pts/debt and a move). State unchanged.") }
    } else if verb == "next" or verb == "bank" {
        if argc == 1 { next_round(model) } else { Commands.fail(model, "next takes no arguments; it banks the round only if the target is met. State unchanged.") }
    } else if verb == "more-seeds" or verb == "more" or verb == "fresh" or verb == "earlier" or verb == "hasten" {
        if argc == 1 { adjust(model, if verb == "more" { "more-seeds" } else { verb }) } else { Commands.fail(model, "${verb} takes no arguments; it adjusts the current tray and costs a challenge move. State unchanged.") }
    } else if verb != "plan" and verb != "sow" {
        Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. State unchanged, no move spent. ${button_row(model)} - or plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE.")
    } else if argc != 8 {
        Commands.fail(model, "plan needs exactly 7 values (LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE), got ${(argc - 1).to_str()}. Example: plan 2026-04-15 8 7 65 50 85 2. State unchanged, no move spent.")
    } else if in_challenge(model) and model.challenge_round_attempts >= 6 and target_met(model) {
        Commands.fail(model, "DANGER: no moves left and the target is met - type next to bank ${bank_points(model).to_str()} pts. State unchanged.")
    } else {
        frost = parse_date(Commands.arg(words, 1))
        weeks = parse_number(Commands.arg(words, 2))
        germination = parse_number(Commands.arg(words, 3))
        maturity = parse_number(Commands.arg(words, 4))
        seeds = parse_number(Commands.arg(words, 5))
        viability = parse_number(Commands.arg(words, 6))
        age = parse_number(Commands.arg(words, 7))
        if !frost.ok {
            Commands.fail(model, "Invalid last-frost date '${Commands.arg(words, 1)}': use a real YYYY-MM-DD date. State unchanged, no move spent.")
        } else if !weeks.ok or !germination.ok or !maturity.ok or !seeds.ok or !viability.ok or !age.ok {
            Commands.fail(model, "Packet values must be whole numbers (WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE). State unchanged, no move spent.")
        } else if weeks.value > 52 or germination.value > 180 or maturity.value > 365 or seeds.value == 0 or seeds.value > 100000 or viability.value > 100 or age.value > 50 {
            Commands.fail(model, "Out of range: weeks 0-52, germination days 0-180, maturity days 0-365, seeds 1-100000, viability 0-100%, age 0-50 years. State unchanged, no move spent.")
        } else {
            sow = subtract_days(frost.value, weeks.value * 7)
            germ_date = add_days(sow.value, germination.value)
            maturity_date = add_days(frost.value, maturity.value)
            if !sow.ok or !germ_date.ok or !maturity_date.ok {
                Commands.fail(model, "The schedule falls outside the supported calendar range. State unchanged, no move spent.")
            } else {
                finish_move({
                    planned: Bool.True,
                    last_frost: frost.value,
                    sow_date: sow.value,
                    germination_date: germ_date.value,
                    maturity_date: maturity_date.value,
                    indoor_weeks: weeks.value,
                    germination_days: germination.value,
                    maturity_days: maturity.value,
                    seed_count: seeds.value,
                    age_years: age.value,
                    viability_percent: viability.value,
                    challenge_round: if model.challenge_done { 0 } else { model.challenge_round },
                    challenge_score: if model.challenge_done { 0 } else { model.challenge_score },
                    challenge_attempts: if in_challenge(model) { model.challenge_attempts + 1 } else if model.challenge_done { 0 } else { model.challenge_attempts },
                    challenge_round_attempts: if in_challenge(model) { model.challenge_round_attempts + 1 } else if model.challenge_done { 0 } else { model.challenge_round_attempts },
                    challenge_done: if model.challenge_done { Bool.False } else { model.challenge_done },
                    challenge_debt: model.challenge_debt,
                    seed_variant: if model.challenge_done { rotated_variant(model) } else { model.seed_variant },
                    message: if model.challenge_done { "Finished challenge cleared by the new plan; debt ${model.challenge_debt.to_str()} pts kept, next run uses goal variant ${rotated_variant(model).to_str()}. Current viability is the packet's estimated germination rate at its recorded age." } else { "Current viability is the packet's estimated germination rate at its recorded age." },
                    ok: Bool.True,
                })
            }
        }
    }
}

expected_seedlings : Model -> U64
expected_seedlings = |model| (model.seed_count * model.viability_percent + 50) / 100

parse_number : Str -> NumberResult
parse_number = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) { { ok: Bool.False, value: 0 } } else { parse_digits(bytes, 0, 0) }
}

parse_digits : List(U8), U64, U64 -> NumberResult
parse_digits = |bytes, index, value| {
    if index == List.len(bytes) {
        { ok: Bool.True, value }
    } else {
        byte = List.get(bytes, index) ?? 0
        if byte < 48 or byte > 57 {
            { ok: Bool.False, value: 0 }
        } else {
            next_value = value * 10 + (byte.to_u64() - 48)
            if next_value > 100000 { { ok: Bool.False, value: 0 } }
            else { parse_digits(bytes, index + 1, next_value) }
        }
    }
}

parse_date : Str -> DateResult
parse_date = |text| {
    parts = Str.split_on(text, "-")
    if List.len(Str.to_utf8(text)) != 10 or List.len(parts) != 3 or List.len(Str.to_utf8(Commands.arg(parts, 0))) != 4 or List.len(Str.to_utf8(Commands.arg(parts, 1))) != 2 or List.len(Str.to_utf8(Commands.arg(parts, 2))) != 2 {
        { ok: Bool.False, value: { year: 0, month: 0, day: 0 } }
    } else {
        year = parse_number(Commands.arg(parts, 0))
        month = parse_number(Commands.arg(parts, 1))
        day = parse_number(Commands.arg(parts, 2))
        date = { year: year.value, month: month.value, day: day.value }
        { ok: year.ok and month.ok and day.ok and Recurrence.is_valid_date(date), value: date }
    }
}

leap_year : U64 -> Bool
leap_year = |year| year % 400 == 0 or (year % 4 == 0 and year % 100 != 0)

month_days : U64, U64 -> U64
month_days = |year, month| match month {
    2 => if leap_year(year) { 29 } else { 28 }
    4 | 6 | 9 | 11 => 30
    _ => 31
}

previous_day : Recurrence.Date -> ShiftResult
previous_day = |date| {
    if date.day > 1 {
        { ok: Bool.True, value: { ..date, day: date.day - 1 } }
    } else if date.month > 1 {
        month = date.month - 1
        { ok: Bool.True, value: { year: date.year, month, day: month_days(date.year, month) } }
    } else if date.year > 1 {
        { ok: Bool.True, value: { year: date.year - 1, month: 12, day: 31 } }
    } else {
        { ok: Bool.False, value: date }
    }
}

next_day : Recurrence.Date -> ShiftResult
next_day = |date| {
    if date.day < month_days(date.year, date.month) {
        { ok: Bool.True, value: { ..date, day: date.day + 1 } }
    } else if date.month < 12 {
        { ok: Bool.True, value: { year: date.year, month: date.month + 1, day: 1 } }
    } else if date.year < 9999 {
        { ok: Bool.True, value: { year: date.year + 1, month: 1, day: 1 } }
    } else {
        { ok: Bool.False, value: date }
    }
}

subtract_days : Recurrence.Date, U64 -> ShiftResult
subtract_days = |date, days| {
    if days == 0 {
        { ok: Bool.True, value: date }
    } else {
        previous = previous_day(date)
        if previous.ok { subtract_days(previous.value, days - 1) } else { previous }
    }
}

add_days : Recurrence.Date, U64 -> ShiftResult
add_days = |date, days| {
    if days == 0 {
        { ok: Bool.True, value: date }
    } else {
        next = next_day(date)
        if next.ok { add_days(next.value, days - 1) } else { next }
    }
}

format_date : Recurrence.Date -> Str
format_date = |date| "${four_digits(date.year)}-${two_digits(date.month)}-${two_digits(date.day)}"

four_digits : U64 -> Str
four_digits = |value| {
    if value < 10 { "000${value.to_str()}" }
    else if value < 100 { "00${value.to_str()}" }
    else if value < 1000 { "0${value.to_str()}" }
    else { value.to_str() }
}

two_digits : U64 -> Str
two_digits = |value| if value < 10 { "0${value.to_str()}" } else { value.to_str() }

## Debt/variant tokens are appended only when nonzero, so every
## legacy snapshot (idle, plain plan, old challenge suffix) stays
## byte-identical and restores with debt 0, variant 0.
challenge_suffix : Model -> Str
challenge_suffix = |model| {
    done_text = if model.challenge_done { "1" } else { "0" }
    base = "challenge ${model.challenge_round.to_str()} ${model.challenge_score.to_str()} ${model.challenge_attempts.to_str()} ${model.challenge_round_attempts.to_str()} ${done_text}"
    if model.challenge_debt > 0 or model.seed_variant > 0 {
        "${base} ${model.challenge_debt.to_str()} ${model.seed_variant.to_str()}"
    } else {
        base
    }
}

snapshot : Model -> Str
snapshot = |model| {
    if model.challenge_round == 0 and model.challenge_debt == 0 and model.seed_variant == 0 {
        if !model.planned { "" } else {
            "plan ${format_date(model.last_frost)} ${model.indoor_weeks.to_str()} ${model.germination_days.to_str()} ${model.maturity_days.to_str()} ${model.seed_count.to_str()} ${model.viability_percent.to_str()} ${model.age_years.to_str()}"
        }
    } else if !model.planned {
        challenge_suffix(model)
    } else {
        "plan ${format_date(model.last_frost)} ${model.indoor_weeks.to_str()} ${model.germination_days.to_str()} ${model.maturity_days.to_str()} ${model.seed_count.to_str()} ${model.viability_percent.to_str()} ${model.age_years.to_str()} ${challenge_suffix(model)}"
    }
}

## Snapshot fields must describe a run that could actually have been
## played (legacy runs included): round 1 has banked nothing, round 2
## at most the 100-pt bank, round 3 at most 250 before the final bank;
## scores/debt move in 5-pt steps, debt is capped and only exists at
## score 0, variant is 0-2; at most 6 moves in the current round and
## total attempts fit the rounds played; a surviving 6-move round
## must have met its target; rounds 2-3 always carry a tray; a tray
## in round 1 cost at least one move; a live round 2/3 tray with no
## moves spent this round is the tray carried over from banking the
## previous round, so it must meet that round's target; an early
## finish is an out-of-moves loss, except a finished round 3 with
## moves to spare, which banked the final round and so must sit on
## a tray meeting round 3 (as must any score past the pre-final
## cap of 250). A round-0 suffix carries only debt/variant. Forged
## grades/scores fall back to idle.
plausible_challenge : Model -> Bool
plausible_challenge = |model| {
    score_cap = if model.challenge_done and model.challenge_round == 3 { 450 } else if model.challenge_round <= 1 { 0 } else if model.challenge_round == 2 { 100 } else { 250 }
    idle_ok = model.challenge_round != 0 or (model.challenge_score == 0 and model.challenge_attempts == 0 and model.challenge_round_attempts == 0 and !model.challenge_done)
    round_ok = model.challenge_round <= 3 and idle_ok
    score_ok = model.challenge_score <= score_cap and model.challenge_score % 5 == 0
    debt_ok = model.challenge_debt <= 90 and model.challenge_debt % 5 == 0 and (model.challenge_debt == 0 or model.challenge_score == 0) and model.seed_variant <= 2
    attempts_ok = model.challenge_round == 0 or (model.challenge_round_attempts <= 6 and model.challenge_attempts >= (model.challenge_round - 1) + model.challenge_round_attempts and model.challenge_attempts <= (model.challenge_round - 1) * 6 + model.challenge_round_attempts)
    tray_ok = (model.challenge_round <= 1 or model.planned) and (!model.planned or model.challenge_round != 1 or model.challenge_round_attempts >= 1)
    tray_meets = target_met({ ..model, challenge_done: Bool.False })
    carried_ok = (model.challenge_round != 2 or model.challenge_round_attempts > 0 or target_met({ ..model, challenge_round: 1, challenge_done: Bool.False })) and (model.challenge_round != 3 or model.challenge_round_attempts > 0 or model.challenge_done or target_met({ ..model, challenge_round: 2, challenge_done: Bool.False }))
    finish_ok = (!model.challenge_done or model.challenge_round == 3 or model.challenge_round_attempts >= 6) and (!model.challenge_done or model.challenge_score < 200 or model.planned) and (model.challenge_score <= 250 or tray_meets) and (model.challenge_done or model.challenge_round_attempts < 6 or tray_meets) and (!model.challenge_done or model.challenge_round != 3 or model.challenge_round_attempts >= 6 or tray_meets)
    round_ok and score_ok and debt_ok and attempts_ok and tray_ok and carried_ok and finish_ok
}

with_challenge_fields : Model, List(Str), U64 -> Model
with_challenge_fields = |base, words, offset| {
    round_num = parse_number(Commands.arg(words, offset + 1))
    score = parse_number(Commands.arg(words, offset + 2))
    attempts = parse_number(Commands.arg(words, offset + 3))
    round_attempts = parse_number(Commands.arg(words, offset + 4))
    done = parse_number(Commands.arg(words, offset + 5))
    extended = List.len(words) == offset + 8
    debt = if extended { parse_number(Commands.arg(words, offset + 6)) } else { { ok: Bool.True, value: 0 } }
    variant = if extended { parse_number(Commands.arg(words, offset + 7)) } else { { ok: Bool.True, value: 0 } }
    candidate = {
        ..base,
        challenge_round: round_num.value,
        challenge_score: score.value,
        challenge_attempts: attempts.value,
        challenge_round_attempts: round_attempts.value,
        challenge_done: done.value == 1,
        challenge_debt: debt.value,
        seed_variant: variant.value,
        message: if base.planned { "Plan restored." } else { "Challenge restored." },
        ok: Bool.True,
    }
    if round_num.ok and score.ok and attempts.ok and round_attempts.ok and done.ok and debt.ok and variant.ok and done.value <= 1 and plausible_challenge(candidate) {
        candidate
    } else {
        init(0)
    }
}

restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    if text == "" {
        init(0)
    } else if Str.starts_with(text, "plan ") and List.len(words) == 8 {
        restored = update(init(0), 1, text)
        if restored.ok and snapshot(restored) == text { { ..restored, message: "Plan restored." } } else { init(0) }
    } else if Str.starts_with(text, "plan ") and (List.len(words) == 14 or List.len(words) == 16) and Commands.arg(words, 8) == "challenge" {
        plan_text = "plan ${Commands.arg(words, 1)} ${Commands.arg(words, 2)} ${Commands.arg(words, 3)} ${Commands.arg(words, 4)} ${Commands.arg(words, 5)} ${Commands.arg(words, 6)} ${Commands.arg(words, 7)}"
        planned_model = update(init(0), 1, plan_text)
        restored = with_challenge_fields(planned_model, words, 8)
        if planned_model.ok and snapshot(restored) == text { restored } else { init(0) }
    } else if Str.starts_with(text, "challenge ") and (List.len(words) == 6 or List.len(words) == 8) {
        restored = with_challenge_fields(init(0), words, 0)
        if snapshot(restored) == text { restored } else { init(0) }
    } else {
        init(0)
    }
}

## Golden fixture: 8 weeks before last frost is Feb 18; rounded yield is 43.
expect lines(update(init(0), 1, "plan 2026-04-15 8 7 65 50 85 2")) == [
    "Last frost: 2026-04-15",
    "Indoor sow date: 2026-02-18 (8 weeks before last frost)",
    "Expected germination: 2026-02-25 (7 days after sowing)",
    "Approximate maturity: 2026-06-19 (65 days after last frost)",
    "Expected seedlings: 43 of 50",
    "Packet age: 2 years; current viability: 85%",
]
expect lines(example(init(0))) == lines(update(init(0), 1, "plan 2026-04-15 8 7 65 50 85 2"))
fixture = update(init(0), 1, "plan 2026-04-15 8 7 65 50 85 2")
expect expected_seedlings(fixture) == 43
expect Str.contains(stdio_view(fixture), "Expected seedlings: 43 of 50")
expect Str.contains(view(fixture), "Seed Germination Planner")
expect snapshot(restore(snapshot(fixture))) == snapshot(fixture)
expect lines(restore(snapshot(fixture))) == lines(fixture)

## Boundary and calendar oracles: zero offsets, leap-day crossing and malformed fields.
expect format_date(next_day({ year: 2028, month: 2, day: 28 }).value) == "2028-02-29"
expect !next_day({ year: 9999, month: 12, day: 31 }).ok
expect lines(update(init(0), 1, "plan 2028-03-01 1 0 0 1 0 0")) == [
    "Last frost: 2028-03-01",
    "Indoor sow date: 2028-02-23 (1 weeks before last frost)",
    "Expected germination: 2028-02-23 (0 days after sowing)",
    "Approximate maturity: 2028-03-01 (0 days after last frost)",
    "Expected seedlings: 0 of 1",
    "Packet age: 0 years; current viability: 0%",
]
expect !update(init(0), 1, "").ok
expect !update(init(0), 1, "plan 2026-02-29 8 7 65 50 85 2").ok
expect !update(init(0), 1, "plan 2026-04-15 8 7 65 50 eighty-five 2").ok
expect !update(init(0), 1, "plan 2026-04-15 53 7 65 50 85 2").ok
expect !update(init(0), 1, "plan 2026-04-15 8 7 65 50 101 2").ok
expect snapshot(update(fixture, 1, "plan 2026-02-29 8 7 65 50 85 2")) == snapshot(fixture)
expect snapshot(update(fixture, 1, "reset")) == snapshot(fixture)
expect Str.contains(update(fixture, 1, "reset").message, "plan kept")

## Challenge loop: start, hint, known-good escalating sequence, grade, restore.
challenge_start = update(init(0), 1, "challenge")
expect challenge_start.challenge_round == 1
expect Str.contains(stdio_view(challenge_start), "Challenge round 1/3: score 0 pts")
expect Str.contains(view(challenge_start), "Buttons: [example] [hint] [next] [help] [reset]")
expect Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [help]")
expect Str.contains(update(challenge_start, 1, "hint").message, "Hint (-15 pts/debt, counts as a move)")
expect !update(challenge_start, 1, "next").ok
round1_plan = update(challenge_start, 1, "plan 2026-04-15 8 7 65 50 85 2")
expect target_met(round1_plan)
expect Str.contains(round1_plan.message, "Target met!")
round2 = update(round1_plan, 1, "next")
expect round2.challenge_round == 2
expect round2.challenge_score == 100
round2_plan = update(round2, 1, "plan 2026-04-15 8 7 65 100 90 2")
expect target_met(round2_plan)
round3 = update(round2_plan, 1, "next")
expect round3.challenge_round == 3
expect round3.challenge_score == 250
round3_plan = update(round3, 1, "plan 2026-04-15 10 7 60 200 95 1")
expect target_met(round3_plan)
challenge_won = update(round3_plan, 1, "next")
expect challenge_won.challenge_done
expect challenge_won.challenge_score == 450
expect grade_text(challenge_won.challenge_score) == "S"
expect Str.contains(stdio_view(challenge_won), "Challenge complete: score 450 pts, grade S")
expect Str.contains(challenge_won.message, "You win!")
expect snapshot(restore(snapshot(round2_plan))) == snapshot(round2_plan)
expect restore(snapshot(round2_plan)).challenge_score == 100
expect snapshot(restore(snapshot(challenge_start))) == snapshot(challenge_start)
expect snapshot(restore("plan 2026-04-15 8 7 65 50 85 2")) == "plan 2026-04-15 8 7 65 50 85 2"
expect lines(restore("plan 2026-04-15 8 7 65 50 85 2")) == lines(fixture)
weak_plan = update(challenge_start, 1, "plan 2026-04-15 2 7 65 10 40 5")
expect !target_met(weak_plan)
expect Str.contains(weak_plan.message, "DANGER:")
expect Str.contains(stdio_view(weak_plan), "DANGER:")
expect Str.contains(weak_plan.message, "more seedlings")

## Button-only WIN: only verbatim button commands, tray buttons carry
## the example tray up the escalating rounds (100 + 140 + 160 = 400, S).
btn_tray = update(challenge_start, 1, "example")
expect target_met(btn_tray)
btn_round2 = update(btn_tray, 1, "next")
expect btn_round2.challenge_score == 100
btn_more = update(btn_round2, 1, "more-seeds")
expect !target_met(btn_more)
btn_fresh = update(btn_more, 1, "fresh")
expect target_met(btn_fresh)
btn_round3 = update(btn_fresh, 1, "next")
expect btn_round3.challenge_score == 240
btn_big1 = update(btn_round3, 1, "more-seeds")
btn_big2 = update(btn_big1, 1, "more-seeds")
btn_fresher = update(btn_big2, 1, "fresh")
btn_earlier = update(btn_fresher, 1, "earlier")
btn_hastened = update(btn_earlier, 1, "hasten")
expect target_met(btn_hastened)
btn_won = update(btn_hastened, 1, "next")
expect btn_won.challenge_done
expect btn_won.challenge_score == 400
expect grade_text(btn_won.challenge_score) == "S"
expect Str.contains(btn_won.message, "You win!")
expect snapshot(restore(snapshot(btn_won))) == snapshot(btn_won)
expect update(btn_won, 1, "challenge").challenge_round == 1
expect !update(btn_won, 1, "challenge").planned

## Button-only LOSE: premature next spends a move each time; the
## sixth ends the run at 0 pts, grade F, with 60 pts of debt kept.
## Weak plans exhaust likewise.
spam1 = update(challenge_start, 1, "next")
spam2 = update(spam1, 1, "next")
spam3 = update(spam2, 1, "next")
spam4 = update(spam3, 1, "next")
spam5 = update(spam4, 1, "next")
expect !spam5.challenge_done
spam6 = update(spam5, 1, "next")
expect spam6.challenge_done
expect spam6.challenge_score == 0
expect grade_text(spam6.challenge_score) == "F"
expect Str.contains(spam6.message, "you lose")
expect Str.contains(stdio_view(spam6), "You lose this time")
expect snapshot(restore(snapshot(spam6))) == snapshot(spam6)
weak2 = update(weak_plan, 1, "plan 2026-04-15 2 7 65 10 40 5")
weak3 = update(weak2, 1, "plan 2026-04-15 2 7 65 10 40 5")
weak4 = update(weak3, 1, "plan 2026-04-15 2 7 65 10 40 5")
weak5 = update(weak4, 1, "plan 2026-04-15 2 7 65 10 40 5")
expect Str.contains(stdio_view(weak5), "DANGER:")
expect Str.contains(stdio_view(weak5), "(1 moves left)")
weak6 = update(weak5, 1, "plan 2026-04-15 2 7 65 10 40 5")
expect weak6.challenge_done
expect Str.contains(weak6.message, "you lose")

## Hint is paid in full: at score 0 the 15 pts become debt (not
## floored away), the move drops the gross bank to 90, and the
## bank repays the debt first, netting 75.
hinted = update(challenge_start, 1, "hint")
expect hinted.challenge_round_attempts == 1
expect hinted.challenge_debt == 15
hinted_tray = update(hinted, 1, "example")
hinted_banked = update(hinted_tray, 1, "next")
expect hinted_banked.challenge_score == 75
expect hinted_banked.challenge_debt == 0

## No preload / max-number oracle: challenge clears the tray, and a
## 100000-seed plan busts the round seed budget instead of winning.
preloaded = update(init(0), 1, "plan 2026-04-15 10 7 60 200 95 1")
pre_challenge = update(preloaded, 1, "challenge")
expect !pre_challenge.planned
expect !update(pre_challenge, 1, "next").ok
maxed = update(challenge_start, 1, "plan 2026-04-15 52 0 0 100000 100 0")
expect !target_met(maxed)
expect Str.contains(maxed.message, "seed budget 60 max")
budget_try = update(round1_plan, 1, "more-seeds")
expect !budget_try.ok
expect budget_try.challenge_round_attempts == 1
expect Str.contains(budget_try.message, "Seed budget")
expect !update(challenge_start, 1, "more-seeds").ok
expect Str.contains(update(challenge_start, 1, "more-seeds").message, "No tray yet")

## Restart/reset cannot farm: mid-run challenge is refused, reset
## forfeits the run but preserves the plan setup.
expect !update(round1_plan, 1, "challenge").ok
expect snapshot(update(round1_plan, 1, "challenge")) == snapshot(round1_plan)
expect snapshot(update(round2_plan, 1, "reset")) == "plan 2026-04-15 8 7 65 100 90 2"

## Case-insensitive verbs and aliases; explanatory invalid commands
## leave state (and the move count) untouched.
expect update(init(0), 1, "Challenge").challenge_round == 1
expect update(init(0), 1, "START").challenge_round == 1
expect lines(update(init(0), 1, "EXAMPLE")) == lines(fixture)
expect lines(update(init(0), 1, "PLAN 2026-04-15 8 7 65 50 85 2")) == lines(fixture)
expect update(fixture, 1, "Help").message == help
expect snapshot(update(fixture, 1, "RESET")) == snapshot(fixture)
expect update(challenge_start, 1, "clue").challenge_round_attempts == 1
expect update(btn_tray, 1, "BANK").challenge_round == 2
expect !update(fixture, 1, "frobnicate").ok
expect Str.contains(update(fixture, 1, "frobnicate").message, "Unknown command 'frobnicate'")
expect snapshot(update(fixture, 1, "frobnicate")) == snapshot(fixture)
expect Str.contains(update(fixture, 1, "plan 2026-04-15 8").message, "plan needs exactly 7 values")
expect Str.contains(update(fixture, 1, "hint please").message, "hint takes no arguments")
expect Str.contains(update(fixture, 1, "plan 2026-02-29 8 7 65 50 85 2").message, "Invalid last-frost date")

## Snapshot forgery is rejected; legacy snapshots still restore
## byte-identically (idle, plain plan, carried tray, old final bank).
expect snapshot(restore("")) == ""
expect snapshot(restore("challenge 3 450 0 0 1")) == ""
expect snapshot(restore("challenge 1 100 1 1 0")) == ""
expect snapshot(restore("challenge 2 100 1 0 0")) == ""
expect snapshot(restore("plan 2026-04-15 8 7 65 50 85 2 challenge 1 0 0 0 0")) == ""
expect snapshot(restore("plan 2026-04-15 8 7 65 50 85 2 challenge 2 100 1 0 0")) == "plan 2026-04-15 8 7 65 50 85 2 challenge 2 100 1 0 0"
expect snapshot(restore("plan 2026-04-15 10 7 60 200 95 1 challenge 3 450 3 0 1")) == "plan 2026-04-15 10 7 60 200 95 1 challenge 3 450 3 0 1"
expect snapshot(restore(snapshot(challenge_won))) == snapshot(challenge_won)

## Second pass: state-aware verbatim buttons in every phase, with
## GOAL and DANGER lines while a round is live.
expect Str.contains(stdio_view(fixture), "Buttons: [challenge] [example] [more-seeds] [fresh] [earlier] [hasten] [help] [reset]")
expect Str.contains(stdio_view(btn_tray), "Buttons: [example] [fresh] [earlier] [hasten] [hint] [next] [help] [reset]")
expect Str.contains(stdio_view(btn_won), "Buttons: [challenge] [example] [help] [reset]")
expect Str.contains(stdio_view(challenge_start), "GOAL: 40+ seedlings")
expect Str.contains(stdio_view(challenge_start), "DANGER: 6 moves this round")
expect !update(challenge_start, 1, "next please").ok
expect snapshot(update(challenge_start, 1, "next please")) == snapshot(challenge_start)
expect !update(init(0), 1, "challenge please").ok
expect update(btn_round2, 1, "MORE-SEEDS").seed_count == 100

## Grade bands S-F are all defined and reachable (see grade_text).
expect grade_text(400) == "S"
expect grade_text(300) == "A"
expect grade_text(200) == "B"
expect grade_text(150) == "C"
expect grade_text(100) == "D"
expect grade_text(50) == "E"
expect grade_text(0) == "F"
d_lose1 = update(btn_round2, 1, "plan 2026-04-15 2 7 65 10 40 5")
d_lose2 = update(d_lose1, 1, "plan 2026-04-15 2 7 65 10 40 5")
d_lose3 = update(d_lose2, 1, "plan 2026-04-15 2 7 65 10 40 5")
d_lose4 = update(d_lose3, 1, "plan 2026-04-15 2 7 65 10 40 5")
d_lose5 = update(d_lose4, 1, "plan 2026-04-15 2 7 65 10 40 5")
d_lose6 = update(d_lose5, 1, "plan 2026-04-15 2 7 65 10 40 5")
expect d_lose6.challenge_done
expect grade_text(d_lose6.challenge_score) == "D"

## Debt survives reset, retry and snapshot/restore, and resetting
## the hinted live run adds 10 pts for the move spent (15 + 10 =
## 25, so the retry nets the same 75 as continuing); hints are
## refused once debt hits the cap until a bank repays it.
hinted_reset = update(hinted, 1, "reset")
expect hinted_reset.challenge_debt == 25
expect snapshot(hinted_reset) == "challenge 0 0 0 0 0 25 0"
expect restore(snapshot(hinted_reset)).challenge_debt == 25
debt_retry = update(hinted_reset, 1, "challenge")
expect debt_retry.challenge_debt == 25
expect update(update(debt_retry, 1, "example"), 1, "next").challenge_score == 75
expect spam6.challenge_debt == 60
spam_retry = update(spam6, 1, "challenge")
expect spam_retry.challenge_debt == 60
expect !update(spam_retry, 1, "hint").ok
expect update(spam_retry, 1, "hint").challenge_attempts == 0
expect update(update(spam_retry, 1, "example"), 1, "next").challenge_score == 40

## Seed variants: seed 0/3 legacy, seeds 1/2 tighten different
## clauses; both are still button-winnable, by different routes.
expect snapshot(init(0)) == ""
expect snapshot(init(3)) == ""
expect snapshot(init(1)) == "challenge 0 0 0 0 0 0 1"
expect restore(snapshot(init(1))).seed_variant == 1
v1_start = update(init(1), 1, "challenge")
expect Str.contains(stdio_view(v1_start), "GOAL: 40+ seedlings, 80%+ viability, 10+ weeks indoors")
v1_tray = update(v1_start, 1, "example")
expect !target_met(v1_tray)
v1_earlier = update(v1_tray, 1, "earlier")
expect target_met(v1_earlier)
v1_round2 = update(v1_earlier, 1, "next")
v1_more = update(v1_round2, 1, "more-seeds")
v1_fresh = update(v1_more, 1, "fresh")
expect target_met(v1_fresh)
v1_round3 = update(v1_fresh, 1, "next")
v1_big1 = update(v1_round3, 1, "more-seeds")
v1_big2 = update(v1_big1, 1, "more-seeds")
v1_fresher = update(v1_big2, 1, "fresh")
v1_hastened = update(v1_fresher, 1, "hasten")
expect target_met(v1_hastened)
v1_won = update(v1_hastened, 1, "next")
expect v1_won.challenge_done
expect v1_won.challenge_score == 400
expect Str.contains(v1_won.message, "You win!")
expect snapshot(restore(snapshot(v1_won))) == snapshot(v1_won)
v2_start = update(init(2), 1, "challenge")
expect Str.contains(stdio_view(v2_start), "GOAL: 40+ seedlings, 90%+ viability, 6+ weeks indoors")
v2_tray = update(v2_start, 1, "example")
expect !target_met(v2_tray)
v2_fresh = update(v2_tray, 1, "fresh")
expect target_met(v2_fresh)
v2_round2 = update(v2_fresh, 1, "next")
v2_more = update(v2_round2, 1, "more-seeds")
expect !target_met(v2_more)
v2_hastened = update(v2_more, 1, "hasten")
expect target_met(v2_hastened)
v2_round3 = update(v2_hastened, 1, "next")
v2_big1 = update(v2_round3, 1, "more-seeds")
v2_big2 = update(v2_big1, 1, "more-seeds")
v2_fresher = update(v2_big2, 1, "fresh")
v2_earlier1 = update(v2_fresher, 1, "earlier")
v2_earlier2 = update(v2_earlier1, 1, "earlier")
v2_hastened2 = update(v2_earlier2, 1, "hasten")
expect target_met(v2_hastened2)
v2_won = update(v2_hastened2, 1, "next")
expect v2_won.challenge_done
expect v2_won.challenge_score == 380
expect grade_text(v2_won.challenge_score) == "A"
expect snapshot(restore(snapshot(v2_won))) == snapshot(v2_won)

## Editing the tray after a finished run clears the run (debt
## kept), so a winning score can never be snapshotted over a
## tray that did not earn it.
expect update(challenge_won, 1, "example").challenge_round == 0
expect snapshot(update(challenge_won, 1, "example")) == "plan 2026-04-15 8 7 65 50 85 2 challenge 0 0 0 0 0 0 1"
expect update(btn_won, 1, "fresh").challenge_round == 0

## Forged snapshots past the reachable-state bounds fall to idle:
## winning score on a weak tray, 7 moves in a round, a surviving
## 6-move unmet round, too many total attempts, debt beside a
## positive score, and an out-of-range variant.
expect snapshot(restore("plan 2026-04-15 8 7 65 50 85 2 challenge 3 450 3 1 1")) == ""
expect snapshot(restore("challenge 1 0 7 7 0")) == ""
expect snapshot(restore("plan 2026-04-15 2 7 65 10 40 5 challenge 1 0 6 6 0")) == ""
expect snapshot(restore("plan 2026-04-15 8 7 65 50 85 2 challenge 2 100 7 0 0")) == ""
expect snapshot(restore("plan 2026-04-15 8 7 65 50 85 2 challenge 2 100 1 0 0 15 0")) == ""
expect snapshot(restore("challenge 1 0 0 0 0 0 3")) == ""
expect snapshot(restore("challenge 0 0 0 0 0 15 0")) == "challenge 0 0 0 0 0 15 0"

## Third pass: no dead buttons. A tray button at its cap or over
## the seed budget is omitted (btn_tray above omits more-seeds),
## as are hint/next at the debt cap and every move button once
## the sixth move has met the target.
freshest = update(init(0), 1, "plan 2026-04-15 8 7 65 50 100 0")
expect Str.contains(stdio_view(freshest), "Buttons: [challenge] [example] [more-seeds] [earlier] [hasten] [help] [reset]")
expect Str.contains(stdio_view(spam_retry), "Buttons: [example] [help] [reset]")
ex_met1 = update(challenge_start, 1, "example")
ex_met2 = update(ex_met1, 1, "earlier")
ex_met3 = update(ex_met2, 1, "earlier")
ex_met4 = update(ex_met3, 1, "earlier")
ex_met5 = update(ex_met4, 1, "earlier")
ex_met6 = update(ex_met5, 1, "earlier")
expect ex_met6.challenge_round_attempts == 6
expect target_met(ex_met6)
expect Str.contains(stdio_view(ex_met6), "Buttons: [next] [help] [reset]")
expect !update(ex_met6, 1, "hint").ok
expect snapshot(update(ex_met6, 1, "example")) == snapshot(ex_met6)
expect update(ex_met6, 1, "next").challenge_round == 2

## Premature next is refused at the debt cap, like hint, so the
## cap cannot be farmed for free penalties.
expect !update(spam_retry, 1, "next").ok
expect update(spam_retry, 1, "next").challenge_attempts == 0
expect update(spam_retry, 1, "next").challenge_debt == 60
expect snapshot(update(spam_retry, 1, "next")) == snapshot(spam_retry)

## Resetting a live run at score 0 prices the moves spent at
## 10 pts each; resetting before any move stays free.
expect update(weak_plan, 1, "reset").challenge_debt == 10
expect update(weak5, 1, "reset").challenge_debt == 50
expect update(challenge_start, 1, "reset").challenge_debt == 0
expect snapshot(update(challenge_start, 1, "reset")) == ""

## No identical replay: a win rotates the next run to the next
## goal variant and a loss eases toward legacy, exactly once,
## however the finished run is cleared.
won_retry = update(btn_won, 1, "challenge")
expect won_retry.seed_variant == 1
expect Str.contains(stdio_view(won_retry), "GOAL: 40+ seedlings, 80%+ viability, 10+ weeks indoors")
expect !target_met(update(won_retry, 1, "example"))
won_reset = update(btn_won, 1, "reset")
expect won_reset.seed_variant == 1
expect update(won_reset, 1, "challenge").seed_variant == 1
expect update(btn_won, 1, "fresh").seed_variant == 1
v2_spam1 = update(v2_start, 1, "next")
v2_spam2 = update(v2_spam1, 1, "next")
v2_spam3 = update(v2_spam2, 1, "next")
v2_spam4 = update(v2_spam3, 1, "next")
v2_spam5 = update(v2_spam4, 1, "next")
v2_spam6 = update(v2_spam5, 1, "next")
expect v2_spam6.challenge_done
expect v2_spam6.seed_variant == 2
expect update(v2_spam6, 1, "challenge").seed_variant == 1
expect update(v2_spam6, 1, "challenge").challenge_debt == 60
expect update(v2_spam6, 1, "reset").seed_variant == 1

## Banking two rounds then running out of moves in round 3 is a
## loss with a B-grade score, never a win by score alone.
r3_weak1 = update(btn_round3, 1, "plan 2026-04-15 2 7 65 10 40 5")
r3_weak2 = update(r3_weak1, 1, "plan 2026-04-15 2 7 65 10 40 5")
r3_weak3 = update(r3_weak2, 1, "plan 2026-04-15 2 7 65 10 40 5")
r3_weak4 = update(r3_weak3, 1, "plan 2026-04-15 2 7 65 10 40 5")
r3_weak5 = update(r3_weak4, 1, "plan 2026-04-15 2 7 65 10 40 5")
r3_weak6 = update(r3_weak5, 1, "plan 2026-04-15 2 7 65 10 40 5")
expect r3_weak6.challenge_done
expect r3_weak6.challenge_score == 240
expect !run_won(r3_weak6)
expect Str.contains(stdio_view(r3_weak6), "Challenge complete: score 240 pts, grade B")
expect Str.contains(stdio_view(r3_weak6), "You lose this time")
expect !Str.contains(stdio_view(r3_weak6), "You win!")

## Forged carried trays and early finishes fall to idle, while
## real carried trays restore byte-identically.
expect snapshot(restore("plan 2026-04-15 2 7 65 10 40 5 challenge 2 100 1 0 0")) == ""
expect snapshot(restore("plan 2026-04-15 2 7 65 10 40 5 challenge 3 100 2 0 1")) == ""
expect snapshot(restore(snapshot(btn_round2))) == snapshot(btn_round2)
expect snapshot(restore(snapshot(btn_round3))) == snapshot(btn_round3)
# ABI boundary note (Refs #20792, Refs #20785): Pure Roc application module
# (`App`) whose 8-callback `program` record matches `pkgs/id/examples/roc-world/platform.roc`
# (`pkgs/id/examples/roc-world/ABI.md` Plaza guest ABI v1) and whose 3-callback
# `stdio_program` record matches `pkgs/id/examples/roc-stdio/platform.roc`
# (also distinct from `pkgs/id/examples/roc-web-wasm/ABI.md` /
# `pkgs/id/examples/roc-web-wasm/platform.roc`); defines no direct C/WASM FFI shims.
