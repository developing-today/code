import cal.Recurrence
import kit.Commands
import kit.Panel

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
    message : Str,
    ok : Bool,
}

DateResult : { ok : Bool, value : Recurrence.Date }
NumberResult : { ok : Bool, value : U64 }
ShiftResult : { ok : Bool, value : Recurrence.Date }

title = "Seed Germination Planner"
app_id = "seed-germination-planner"
help = "plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE (e.g. plan 2026-04-15 8 7 65 50 85 2). challenge: 3 rounds, 6 moves each, seed budgets 60/110/220; plan/example/more-seeds/fresh/earlier/hasten/hint count as moves, hint costs 15 pts, premature next costs 10 pts and a move. Bank 100/150/200 minus 10 per extra move (min 25); win at 200+ (S 400+, A 300+, B 200+). Aliases (any case): start, bank, clue, more. reset keeps your plan and forfeits the challenge."

init : U64 -> Model
init = |_seed| {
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
    message: "Use help, try the worked example, or type challenge.",
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| "{}"

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

## Verbatim button row: every label is an exact arg-less command the
## update accepts, so the deck, text box and terminal all agree.
button_row = "Buttons: [challenge] [example] [more-seeds] [fresh] [earlier] [hasten] [hint] [next] [help] [reset]"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    data = panel(model)
    Panel.render({ ..data, lines: List.append(data.lines, button_row) }, [
        { id: "challenge", action: "challenge", label: "Start challenge" },
        { id: "example", action: "example", label: "Try worked example" },
        { id: "more-seeds", action: "more-seeds", label: "Sow 50 more seeds" },
        { id: "fresh", action: "fresh", label: "Fresher packet (+5% viability)" },
        { id: "earlier", action: "earlier", label: "Sow 2 weeks earlier" },
        { id: "hasten", action: "hasten", label: "Hasten maturity 5 days" },
        { id: "hint", action: "hint", label: "Get a hint (-15 pts)" },
        { id: "next", action: "next", label: "Bank round / next" },
        { id: "help", action: "help", label: "How to use" },
        { id: "reset", action: "reset", label: "Reset (keeps plan)" },
    ])
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${button_row}"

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
        verdict = if model.challenge_score >= 200 { "You win! Type challenge to play again, or reset." } else { "You lose this time. Type challenge to retry." }
        [
            "Challenge complete: score ${model.challenge_score.to_str()} pts, grade ${grade_text(model.challenge_score)}",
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
            "Challenge round ${model.challenge_round.to_str()}/3: score ${model.challenge_score.to_str()} pts, attempts ${model.challenge_attempts.to_str()}",
            "Goal: ${goal_text(model.challenge_round)}",
            status,
        ]
    }
}

goal_text : U64 -> Str
goal_text = |round_num| match round_num {
    1 => "40+ seedlings, 80%+ viability, 6+ weeks indoors, 60 seeds max"
    2 => "90+ seedlings, 90%+ viability, germ. 5-7d, maturity 55-70d, 110 seeds max"
    _ => "180+ seedlings, 95%+ viability, 10+ wks, maturity 55-60d, age 1-, 220 seeds max"
}

## A hint is a paid move (-15 pts, counts toward the 6-move round), so
## it can point at the tray buttons but never refunds itself.
hint_text : U64 -> Str
hint_text = |round_num| match round_num {
    1 => "Hint (-15 pts, counts as a move): the example tray already wins round 1 - press example, then next."
    2 => "Hint (-15 pts, counts as a move): from the example tray, more-seeds then fresh reaches 90 seedlings at 90%."
    _ => "Hint (-15 pts, counts as a move): more-seeds twice, fresh, earlier and hasten turns a round-2 tray into a round-3 winner."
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
    need_seedlings = if model.challenge_round == 1 { 40 } else if model.challenge_round == 2 { 90 } else { 180 }
    need_viability = if model.challenge_round == 1 { 80 } else if model.challenge_round == 2 { 90 } else { 95 }
    a = if seedlings < need_seedlings { "${(need_seedlings - seedlings).to_str()} more seedlings; " } else { "" }
    b = if model.viability_percent < need_viability { "viability ${need_viability.to_str()}%+; " } else { "" }
    c = if model.challenge_round == 1 and model.indoor_weeks < 6 { "6+ weeks indoors; " } else if model.challenge_round == 3 and model.indoor_weeks < 10 { "10+ weeks indoors; " } else { "" }
    d = if model.challenge_round == 2 and model.germination_days > 7 { "germination 7d or less; " } else if model.challenge_round == 2 and model.germination_days < 5 { "germination 5d or more (real packet); " } else { "" }
    e = if model.challenge_round == 2 and model.maturity_days > 70 { "maturity 70d or less; " } else if model.challenge_round == 3 and model.maturity_days > 60 { "maturity 60d or less; " } else if model.challenge_round >= 2 and model.maturity_days < 55 { "maturity 55d or more (real packet); " } else { "" }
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

grade_text : U64 -> Str
grade_text = |score| {
    if score >= 400 { "S" }
    else if score >= 300 { "A" }
    else if score >= 200 { "B" }
    else { "C" }
}

target_met : Model -> Bool
target_met = |model| {
    if !model.planned or model.challenge_round == 0 or model.challenge_done {
        Bool.False
    } else if model.seed_count > seed_budget(model.challenge_round) {
        Bool.False
    } else if model.challenge_round == 1 {
        expected_seedlings(model) >= 40 and model.viability_percent >= 80 and model.indoor_weeks >= 6
    } else if model.challenge_round == 2 {
        expected_seedlings(model) >= 90 and model.viability_percent >= 90 and model.germination_days >= 5 and model.germination_days <= 7 and model.maturity_days >= 55 and model.maturity_days <= 70
    } else {
        expected_seedlings(model) >= 180 and model.viability_percent >= 95 and model.indoor_weeks >= 10 and model.maturity_days >= 55 and model.maturity_days <= 60 and model.age_years <= 1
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

## Reset forfeits any challenge run but preserves the plan (setup),
## so it can never bank, refund or erase a score that still counts.
reset_model : Model -> Model
reset_model = |model| {
    ..model,
    challenge_round: 0,
    challenge_score: 0,
    challenge_attempts: 0,
    challenge_round_attempts: 0,
    challenge_done: Bool.False,
    ok: Bool.True,
    message: if model.planned { "Reset: challenge forfeited, plan kept. Type challenge for a fresh tray, or plan to change it." } else { "Reset: nothing to clear. Type example or challenge." },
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
        {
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
            ok: Bool.True,
            message: "Challenge round 1/3, fresh tray: ${goal_text(1)}. Press example or enter a plan; 6 moves this round.",
        }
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
    } else {
        charged = {
            ..model,
            challenge_score: if model.challenge_score >= 15 { model.challenge_score - 15 } else { 0 },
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
    } else if !target_met(model) {
        penalized = if model.challenge_score >= 10 { model.challenge_score - 10 } else { 0 }
        missing = if model.planned { missing_text(model) } else { "no tray yet - press example or enter a plan; " }
        spent = {
            ..model,
            challenge_score: penalized,
            challenge_attempts: model.challenge_attempts + 1,
            challenge_round_attempts: model.challenge_round_attempts + 1,
            ok: Bool.False,
            message: "Warning: goal not met, -10 pts and a move spent. Missing: ${missing}Goal: ${goal_text(model.challenge_round)}.",
        }
        if spent.challenge_round_attempts >= 6 {
            { ..spent, challenge_done: Bool.True, message: "DANGER: out of moves in round ${model.challenge_round.to_str()} - you lose. Final score ${penalized.to_str()} pts, grade ${grade_text(penalized)}. Type challenge to retry." }
        } else {
            spent
        }
    } else {
        banked = model.challenge_score + bank_points(model)
        if model.challenge_round >= 3 {
            verdict = if banked >= 200 { "You win!" } else { "You lose this time." }
            {
                ..model,
                challenge_score: banked,
                challenge_done: Bool.True,
                ok: Bool.True,
                message: "${verdict} Final score ${banked.to_str()} pts, grade ${grade_text(banked)}. Type challenge to play again, or reset (keeps plan).",
            }
        } else {
            upcoming = model.challenge_round + 1
            {
                ..model,
                challenge_round: upcoming,
                challenge_score: banked,
                challenge_round_attempts: 0,
                ok: Bool.True,
                message: "Round banked! Score ${banked.to_str()} pts. Round ${upcoming.to_str()}/3 (harder): ${goal_text(upcoming)}. Tray carried over; 6 moves.",
            }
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
        { ..candidate, message: "DANGER: low viability wastes seed. Missing: ${missing_text(candidate)}${moves_left(candidate).to_str()} moves left; hint costs 15 pts." }
    } else {
        { ..candidate, message: "Warning: goal not met yet. Missing: ${missing_text(candidate)}${moves_left(candidate).to_str()} moves left; hint costs 15 pts." }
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
                challenge_attempts: if in_challenge(model) { model.challenge_attempts + 1 } else { model.challenge_attempts },
                challenge_round_attempts: if in_challenge(model) { model.challenge_round_attempts + 1 } else { model.challenge_round_attempts },
                message: "Tray adjusted (${verb}).",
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
        Commands.fail(model, "Empty command. State unchanged. ${button_row} - or type help.")
    } else if verb == "help" or verb == "?" {
        if argc == 1 { { ..model, ok: Bool.True, message: help } } else { Commands.fail(model, "help takes no arguments. State unchanged.") }
    } else if verb == "reset" {
        if argc == 1 { reset_model(model) } else { Commands.fail(model, "reset takes no arguments; it forfeits the challenge and keeps your plan. State unchanged.") }
    } else if verb == "example" {
        if argc == 1 { example(model) } else { Commands.fail(model, "example takes no arguments. State unchanged.") }
    } else if verb == "challenge" or verb == "start" or verb == "play" {
        if argc == 1 { start_challenge(model) } else { Commands.fail(model, "challenge takes no arguments. State unchanged.") }
    } else if verb == "hint" or verb == "clue" {
        if argc == 1 { show_hint(model) } else { Commands.fail(model, "hint takes no arguments (in a challenge it costs 15 pts and a move). State unchanged.") }
    } else if verb == "next" or verb == "bank" {
        if argc == 1 { next_round(model) } else { Commands.fail(model, "next takes no arguments; it banks the round only if the target is met. State unchanged.") }
    } else if verb == "more-seeds" or verb == "more" or verb == "fresh" or verb == "earlier" or verb == "hasten" {
        if argc == 1 { adjust(model, if verb == "more" { "more-seeds" } else { verb }) } else { Commands.fail(model, "${verb} takes no arguments; it adjusts the current tray and costs a challenge move. State unchanged.") }
    } else if verb != "plan" and verb != "sow" {
        Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. State unchanged, no move spent. ${button_row} - or plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE.")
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
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_attempts: if in_challenge(model) { model.challenge_attempts + 1 } else { model.challenge_attempts },
                    challenge_round_attempts: if in_challenge(model) { model.challenge_round_attempts + 1 } else { model.challenge_round_attempts },
                    challenge_done: model.challenge_done,
                    message: "Current viability is the packet's estimated germination rate at its recorded age.",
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

challenge_suffix : Model -> Str
challenge_suffix = |model| {
    done_text = if model.challenge_done { "1" } else { "0" }
    "challenge ${model.challenge_round.to_str()} ${model.challenge_score.to_str()} ${model.challenge_attempts.to_str()} ${model.challenge_round_attempts.to_str()} ${done_text}"
}

snapshot : Model -> Str
snapshot = |model| {
    if model.challenge_round == 0 {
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
## scores move in 5-pt steps; rounds 2-3 always carry a tray; a tray
## in round 1 cost at least one move; an early finish is an
## out-of-moves loss. Forged grades/scores fall back to idle.
plausible_challenge : Model -> Bool
plausible_challenge = |model| {
    score_cap = if model.challenge_done and model.challenge_round == 3 { 450 } else if model.challenge_round == 1 { 0 } else if model.challenge_round == 2 { 100 } else { 250 }
    round_ok = model.challenge_round >= 1 and model.challenge_round <= 3
    score_ok = model.challenge_score <= score_cap and model.challenge_score % 5 == 0
    attempts_ok = model.challenge_attempts + 1 >= model.challenge_round_attempts + model.challenge_round
    tray_ok = (model.challenge_round == 1 or model.planned) and (!model.planned or model.challenge_round > 1 or model.challenge_round_attempts >= 1)
    finish_ok = (!model.challenge_done or model.challenge_round == 3 or model.challenge_round_attempts >= 6) and (!model.challenge_done or model.challenge_score < 200 or model.planned)
    round_ok and score_ok and attempts_ok and tray_ok and finish_ok
}

with_challenge_fields : Model, List(Str), U64 -> Model
with_challenge_fields = |base, words, offset| {
    round_num = parse_number(Commands.arg(words, offset + 1))
    score = parse_number(Commands.arg(words, offset + 2))
    attempts = parse_number(Commands.arg(words, offset + 3))
    round_attempts = parse_number(Commands.arg(words, offset + 4))
    done = parse_number(Commands.arg(words, offset + 5))
    candidate = {
        ..base,
        challenge_round: round_num.value,
        challenge_score: score.value,
        challenge_attempts: attempts.value,
        challenge_round_attempts: round_attempts.value,
        challenge_done: done.value == 1,
        message: if base.planned { "Plan restored." } else { "Challenge restored." },
        ok: Bool.True,
    }
    if round_num.ok and score.ok and attempts.ok and round_attempts.ok and done.ok and done.value <= 1 and plausible_challenge(candidate) {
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
    } else if Str.starts_with(text, "plan ") and List.len(words) == 14 and Commands.arg(words, 8) == "challenge" {
        plan_text = "plan ${Commands.arg(words, 1)} ${Commands.arg(words, 2)} ${Commands.arg(words, 3)} ${Commands.arg(words, 4)} ${Commands.arg(words, 5)} ${Commands.arg(words, 6)} ${Commands.arg(words, 7)}"
        planned_model = update(init(0), 1, plan_text)
        restored = with_challenge_fields(planned_model, words, 8)
        if planned_model.ok and snapshot(restored) == text { restored } else { init(0) }
    } else if Str.starts_with(text, "challenge ") and List.len(words) == 6 {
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
expect Str.contains(view(challenge_start), "Buttons: [challenge] [example] [more-seeds] [fresh] [earlier] [hasten] [hint] [next] [help] [reset]")
expect Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [more-seeds] [fresh] [earlier] [hasten] [hint] [next] [help] [reset]")
expect Str.contains(update(challenge_start, 1, "hint").message, "Hint (-15 pts, counts as a move)")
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
## sixth ends the run at 0 pts, grade C. Weak plans exhaust likewise.
spam1 = update(challenge_start, 1, "next")
spam2 = update(spam1, 1, "next")
spam3 = update(spam2, 1, "next")
spam4 = update(spam3, 1, "next")
spam5 = update(spam4, 1, "next")
expect !spam5.challenge_done
spam6 = update(spam5, 1, "next")
expect spam6.challenge_done
expect spam6.challenge_score == 0
expect grade_text(spam6.challenge_score) == "C"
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

## Hint is paid: it spends a move, so the bank drops from 100 to 90.
hinted = update(challenge_start, 1, "hint")
expect hinted.challenge_round_attempts == 1
hinted_tray = update(hinted, 1, "example")
hinted_banked = update(hinted_tray, 1, "next")
expect hinted_banked.challenge_score == 90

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
