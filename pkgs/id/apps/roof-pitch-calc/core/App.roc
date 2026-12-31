import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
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

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), if model.game_status == 1 { "Example paused mid-job" } else { "Try an example" }, List.map(button_cmds(model), action_for))

## Panel action for one declared button command; the label is the
## exact command the text box and terminal accept.
action_for : Str -> { id : Str, action : Str, label : Str }
action_for = |cmd| {
    id = if cmd == "+100" { "plus100" } else if cmd == "+10" { "plus10" } else if cmd == "+" { "plus" } else if cmd == "-" { "minus" } else { cmd }
    { id, action: cmd, label: cmd }
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_pick : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
    game_variant : U64,
    game_debt : U64,
    game_runs : U64,
}

## The seed picks one of four job sets (seed % 4; set A is the
## original), so a memorised answer list does not replay. Debt is
## unpaid hint/abandon cost carried into the next campaign; runs
## counts campaigns started so each new campaign rotates the set.
init : U64 -> Model
init = |seed| {
    words: [],
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    game_variant: seed % 4,
    game_debt: 0,
    game_runs: 0,
}

snapshot_base : Model -> Str
snapshot_base = |model| Str.join_with(model.words, " ")

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

decimal3 : U64 -> Str
decimal3 = |thousandths| {
    part = thousandths % 1000
    zero = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(thousandths / 1000).to_str()}.${zero}${part.to_str()}"
}

title = "Roof Pitch & Rafter Length Calculator"
app_id = "roof-pitch-calc"
help = "Play the 8-job challenge with play: set a pick with +100/+10/+/- and commit with answer (or answer <n>), hint for staged clues (cost rises with the job), undo restores the pick only. Four seeded job sets rotate each campaign, so answers do not replay; quitting or resetting mid-job leaves a debt (30 plus unpaid hint cost) that the next campaign's awards pay off first. Win grades run S/A/B/C/D and next after a win is a harder rematch with one fewer life. The Buttons row lists only commands live in the current state. Or use the calculator: pitch 6 12 for rise over run, rafter 6 12 2 to add a horizontal overhang, area 15.65 10 10 for slope length, building length and waste percent."

update : Model, U64, Str -> Model
update = |model, _pid, raw| if raw == "reset" or raw == "Reset" or raw == "RESET" {
    reset_preserving(model)
} else {
    Commands.dispatch(model, raw, 400, "Use play, pitch, rafter or area. ${help}", { reset: init, example, apply: dispatch_submit })
}

## Debt after abandoning a running job: a flat 30 plus the current
## job's unpaid hint cost, capped at 300. Quitting or resetting
## mid-job therefore cannot dodge hint cost or farm a fresh perfect
## run; the next campaign's awards pay the debt off first. Leaving
## after a win/loss (or while idle) adds nothing.
abandon_debt : Model -> U64
abandon_debt = |model| {
    fee = if model.game_status == 1 { 30 + hint_cost(model.game_level, model.game_hints) } else { 0 }
    total = model.game_debt + fee
    if total > 300 { 300 } else { total }
}

debt_note : U64 -> Str
debt_note = |debt| if debt > 0 { " Debt: ${debt.to_str()} points - the next campaign's awards pay it off first." } else { "" }

## Reset clears any campaign but keeps the calculator setup (words),
## the job set, the run count and any debt, so reset is never a free
## restart. With no campaign history the idle snapshot stays
## byte-identical to the setup command.
reset_preserving : Model -> Model
reset_preserving = |model| {
    debt = abandon_debt(model)
    note = if List.is_empty(model.words) {
        "Reset. Type play for the 8-job challenge, or pitch 6 12 to calculate."
    } else {
        "Reset - campaign cleared, calculator setup kept (${snapshot_base(model)}). Type play, or enter a new calculation."
    }
    { ..init(0), words: model.words, game_variant: model.game_variant, game_debt: debt, game_runs: model.game_runs, ok: Bool.True, message: "${note}${debt_note(debt)}" }
}

## The example is a calculator oracle, so it is paused mid-job exactly
## like pitch/rafter/area; it must never clear a running campaign.
example : Model -> Model
example = |model| if model.game_status == 1 {
    Commands.fail(model, "Example paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first. The calculator cannot answer a job.")
} else {
    apply(model, ["pitch", "6", "12"])
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = canonical_cmd(Commands.arg(words, 0))
    if model.game_status == 1 {
        Commands.fail(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.")
    } else if cmd == "pitch" {
        cleared_note(model, apply_pitch(model, words))
    } else if cmd == "rafter" {
        cleared_note(model, apply_rafter(model, words))
    } else if cmd == "area" {
        cleared_note(model, apply_area(model, words))
    } else {
        { ..model, ok: Bool.False, message: "Unknown command. Try play, pitch 6 12, rafter 6 12 2 or area 15.65 10 10. ${button_row(model)}" }
    }
}

## Using the calculator after a win/loss clears the campaign; say so
## instead of silently discarding the result.
cleared_note : Model, Model -> Model
cleared_note = |before, result| if before.game_status > 1 and result.ok {
    { ..result, message: "${result.message} Campaign cleared - type play for a new challenge.${debt_note(result.game_debt)}" }
} else if before.game_status > 1 {
    { ..result, message: "${result.message} Finished campaign kept - type next, quit or reset, or enter a valid calculation to clear it." }
} else {
    result
}

whole : Str -> U64
whole = |text| Portions.amount(text, 0)

apply_pitch : Model, List(Str) -> Model
apply_pitch = |model, words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter pitch, then a rise and a run as whole numbers." }
    } else if rise == Portions.invalid or rise > 10000 {
        { ..model, ok: Bool.False, message: "Enter a rise from 0 to 10000, whole numbers only." }
    } else if run == Portions.invalid or run < 1 or run > 10000 {
        { ..model, ok: Bool.False, message: "Enter a run from 1 to 10000, whole numbers only." }
    } else {
        { ..Campaign.cleared(model), words: ["pitch", Commands.arg(words, 1), Commands.arg(words, 2)], ok: Bool.True, message: "Pitch computed." }
    }
}

apply_rafter : Model, List(Str) -> Model
apply_rafter = |model, words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    overhang = whole(Commands.arg(words, 3))
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter rafter, then rise, run and horizontal overhang as whole numbers." }
    } else if rise == Portions.invalid or rise > 1000 {
        { ..model, ok: Bool.False, message: "Enter a rise from 0 to 1000, whole numbers only." }
    } else if run == Portions.invalid or run < 1 or run > 1000 {
        { ..model, ok: Bool.False, message: "Enter a run from 1 to 1000, whole numbers only." }
    } else if overhang == Portions.invalid or overhang > 1000 {
        { ..model, ok: Bool.False, message: "Enter an overhang from 0 to 1000, whole numbers only." }
    } else {
        { ..Campaign.cleared(model), words: ["rafter", Commands.arg(words, 1), Commands.arg(words, 2), Commands.arg(words, 3)], ok: Bool.True, message: "Rafter length computed." }
    }
}

apply_area : Model, List(Str) -> Model
apply_area = |model, words| {
    slope = Portions.amount(Commands.arg(words, 1), 2)
    len = Portions.amount(Commands.arg(words, 2), 1)
    waste = whole(Commands.arg(words, 3))
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter area, then slope length, building length and a whole waste percent." }
    } else if slope == Portions.invalid or slope < 1 {
        { ..model, ok: Bool.False, message: "Enter a slope length above 0 with up to two decimal places." }
    } else if len == Portions.invalid or len < 1 {
        { ..model, ok: Bool.False, message: "Enter a building length above 0 with up to one decimal place." }
    } else if waste == Portions.invalid or waste > 100 {
        { ..model, ok: Bool.False, message: "Enter a waste percent from 0 to 100, whole numbers only." }
    } else {
        { ..Campaign.cleared(model), words: ["area", Commands.arg(words, 1), Commands.arg(words, 2), Commands.arg(words, 3)], ok: Bool.True, message: "Roof area computed." }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "pitch" {
        pitch_lines(model.words)
    } else if Commands.arg(model.words, 0) == "rafter" {
        rafter_lines(model.words)
    } else {
        area_lines(model.words)
    }
}

pitch_lines : List(Str) -> List(Str)
pitch_lines = |words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    micro = angle_micro(rise, run)
    angle_hundredths = (micro + 5000) / 10000
    grade_tenths = (rise * 1000 + run / 2) / run
    [
        "Pitch: ${rise.to_str()}:${run.to_str()}",
        "Angle: ${decimal2(angle_hundredths)} degrees",
        "Grade: ${decimal1(grade_tenths)}%",
    ]
}

## Angle of rise over run in microdegrees, by integer CORDIC vectoring:
## rotate (run, rise) onto the x axis, accumulating atan(2^-i) table
## angles in microdegrees. Inputs are scaled by a million so the
## truncating divisions keep far more precision than the display needs.
angle_micro : U64, U64 -> U64
angle_micro = |rise, run| {
    if rise == 0 {
        0
    } else {
        result = cordic(run.to_i64_wrap() * 1000000, rise.to_i64_wrap() * 1000000, 0, cordic_table)
        if result < 0 { 0 } else { result.to_u64_wrap() }
    }
}

cordic_table : List({ pow : I64, ang : I64 })
cordic_table = [
    { pow: 1, ang: 45000000 },
    { pow: 2, ang: 26565051 },
    { pow: 4, ang: 14036243 },
    { pow: 8, ang: 7125016 },
    { pow: 16, ang: 3576334 },
    { pow: 32, ang: 1789911 },
    { pow: 64, ang: 895174 },
    { pow: 128, ang: 447614 },
    { pow: 256, ang: 223811 },
    { pow: 512, ang: 111906 },
    { pow: 1024, ang: 55953 },
    { pow: 2048, ang: 27976 },
    { pow: 4096, ang: 13988 },
    { pow: 8192, ang: 6994 },
    { pow: 16384, ang: 3497 },
    { pow: 32768, ang: 1749 },
    { pow: 65536, ang: 873 },
    { pow: 131072, ang: 437 },
    { pow: 262144, ang: 218 },
    { pow: 524288, ang: 109 },
    { pow: 1048576, ang: 55 },
]

cordic : I64, I64, I64, List({ pow : I64, ang : I64 }) -> I64
cordic = |x, y, z, table| match table {
    [] => z
    [{ pow, ang }, .. as rest] => {
        if y > 0 {
            cordic(x + y / pow, y - x / pow, z + ang, rest)
        } else if y < 0 {
            cordic(x - y / pow, y + x / pow, z - ang, rest)
        } else {
            z
        }
    }
}

## Integer square root by Newton iteration: returns floor(sqrt(x)).
isqrt : U64 -> U64
isqrt = |x| {
    if x == 0 {
        0
    } else {
        newton(x, x / 2 + 1)
    }
}

newton : U64, U64 -> U64
newton = |x, guess| {
    next = (guess + x / guess) / 2
    if next >= guess {
        guess
    } else {
        newton(x, next)
    }
}

rafter_lines : List(Str) -> List(Str)
rafter_lines = |words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    overhang = whole(Commands.arg(words, 3))
    slope_scaled = isqrt((rise * rise + run * run) * 10000000000)
    rafter_scaled = (run + overhang) * slope_scaled / run
    hundredths = (rafter_scaled + 500) / 1000
    [
        "Rafter length: ${decimal2(hundredths)}",
        "Horizontal span covered: ${(run + overhang).to_str()} (run ${run.to_str()} + overhang ${overhang.to_str()})",
    ]
}

area_lines : List(Str) -> List(Str)
area_lines = |words| {
    slope = Portions.amount(Commands.arg(words, 1), 2)
    len = Portions.amount(Commands.arg(words, 2), 1)
    waste = whole(Commands.arg(words, 3))
    area_thousandths = slope * len
    area_hundredths = (area_thousandths + 5) / 10
    total_hundredths = (area_thousandths * (100 + waste) + 500) / 1000
    [
        "Roof area: ${decimal2(area_hundredths)}",
        "With ${waste.to_str()}% waste: ${decimal2(total_hundredths)}",
    ]
}

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "pitch ") or Str.starts_with(text, "rafter ") or Str.starts_with(text, "area ") { update(init(0), 1, text) } else { init(0) }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs in four seeded sets (A-D, seed % 4 at init,
## rotating every campaign after the first, so a memorised answer
## list never replays; set A is the original set). Exact integer
## answers only: too low falls short, too high overshoots. Three
## tries per job, three lives per campaign (a win rematch starts
## with one fewer life). Awards, miss penalties and staged-hint
## costs all rise with the job; hints shave the award, and quitting
## or resetting mid-job converts the unpaid hint cost plus a flat 30
## into debt the next campaign's awards pay off first (cap 300), so
## restart cannot farm a fresh perfect run. Undo restores the pick
## only, within the same job - tries, hints, lives and score are
## never refunded, and a clear/life-loss closes the undo window.
## Win grades are S/A/B/C/D by score, losses D/E/F. Status: 0 idle,
## 1 playing, 2 won, 3 lost. The calculator and example are paused
## mid-job (quit first) so neither can oracle a job; using the
## calculator after a win/loss clears the campaign and says so.
## The Buttons row and Panel actions list only commands live in the
## current state, labels exactly as typed. Every job answer is
## exact: grades that divide evenly, the equal rise/run right angle,
## Pythagorean rafters (scaled by the overhang on job 8), areas
## whose 10% waste is whole, and a rafter count with one at each
## end. Set A hand checks: 3/12 = 25%; 4/8 = 6/12; 12:12 = 45
## degrees; sqrt(36 + 64) = 10; 10 x 12 = 120, +10% = 132;
## 24/2 + 1 = 13; 2 x 15 x 20 = 600, +10% = 660; sqrt(81 + 144) =
## 15 per 12 of run, covering 16, so 15 x 16 / 12 = 20. Sets B/C/D
## vary every number the same way (see job_spec tables).

## Case-insensitive command names: lower, Capitalized and UPPER forms
## all map to the exact lowercase command the Buttons row declares.
canonical_cmd : Str -> Str
canonical_cmd = |cmd| {
    if cmd == "play" or cmd == "Play" or cmd == "PLAY" {
        "play"
    } else if cmd == "start" or cmd == "Start" or cmd == "START" {
        "start"
    } else if cmd == "begin" or cmd == "Begin" or cmd == "BEGIN" {
        "begin"
    } else if cmd == "next" or cmd == "Next" or cmd == "NEXT" {
        "next"
    } else if cmd == "again" or cmd == "Again" or cmd == "AGAIN" {
        "again"
    } else if cmd == "answer" or cmd == "Answer" or cmd == "ANSWER" {
        "answer"
    } else if cmd == "guess" or cmd == "Guess" or cmd == "GUESS" {
        "guess"
    } else if cmd == "submit" or cmd == "Submit" or cmd == "SUBMIT" {
        "submit"
    } else if cmd == "enter" or cmd == "Enter" or cmd == "ENTER" {
        "enter"
    } else if cmd == "go" or cmd == "Go" or cmd == "GO" {
        "go"
    } else if cmd == "hint" or cmd == "Hint" or cmd == "HINT" {
        "hint"
    } else if cmd == "clue" or cmd == "Clue" or cmd == "CLUE" {
        "clue"
    } else if cmd == "up" or cmd == "Up" or cmd == "UP" {
        "up"
    } else if cmd == "right" or cmd == "Right" or cmd == "RIGHT" {
        "right"
    } else if cmd == "more" or cmd == "More" or cmd == "MORE" {
        "more"
    } else if cmd == "down" or cmd == "Down" or cmd == "DOWN" {
        "down"
    } else if cmd == "left" or cmd == "Left" or cmd == "LEFT" {
        "left"
    } else if cmd == "less" or cmd == "Less" or cmd == "LESS" {
        "less"
    } else if cmd == "score" or cmd == "Score" or cmd == "SCORE" {
        "score"
    } else if cmd == "quit" or cmd == "Quit" or cmd == "QUIT" {
        "quit"
    } else if cmd == "stop" or cmd == "Stop" or cmd == "STOP" {
        "stop"
    } else if cmd == "undo" or cmd == "Undo" or cmd == "UNDO" {
        "undo"
    } else if cmd == "help" or cmd == "Help" or cmd == "HELP" {
        "help"
    } else if cmd == "example" or cmd == "Example" or cmd == "EXAMPLE" {
        "example"
    } else if cmd == "reset" or cmd == "Reset" or cmd == "RESET" {
        "reset"
    } else if cmd == "buttons" or cmd == "Buttons" or cmd == "BUTTONS" {
        "buttons"
    } else if cmd == "controls" or cmd == "Controls" or cmd == "CONTROLS" {
        "controls"
    } else if cmd == "pitch" or cmd == "Pitch" or cmd == "PITCH" {
        "pitch"
    } else if cmd == "rafter" or cmd == "Rafter" or cmd == "RAFTER" {
        "rafter"
    } else if cmd == "area" or cmd == "Area" or cmd == "AREA" {
        "area"
    } else if cmd == "w" or cmd == "W" {
        "w"
    } else if cmd == "a" or cmd == "A" {
        "a"
    } else if cmd == "s" or cmd == "S" {
        "s"
    } else if cmd == "d" or cmd == "D" {
        "d"
    } else {
        cmd
    }
}

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match canonical_cmd(Commands.arg(words, 0)) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { Commands.fail(model, "Type enter on its own to commit the pick, or answer <n> for a number.") }
    "go" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { Commands.fail(model, "Type go on its own to commit the pick, or answer <n> for a number.") }
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True, 1, words)
    "+10" => adjust_pick(model, Bool.True, 10, words)
    "+100" => adjust_pick(model, Bool.True, 100, words)
    "up" => adjust_pick(model, Bool.True, 1, words)
    "right" => adjust_pick(model, Bool.True, 1, words)
    "more" => adjust_pick(model, Bool.True, 1, words)
    "w" => adjust_pick(model, Bool.True, 1, words)
    "d" => adjust_pick(model, Bool.True, 1, words)
    "-" => adjust_pick(model, Bool.False, 1, words)
    "-10" => adjust_pick(model, Bool.False, 10, words)
    "-100" => adjust_pick(model, Bool.False, 100, words)
    "down" => adjust_pick(model, Bool.False, 1, words)
    "left" => adjust_pick(model, Bool.False, 1, words)
    "less" => adjust_pick(model, Bool.False, 1, words)
    "s" => adjust_pick(model, Bool.False, 1, words)
    "a" => adjust_pick(model, Bool.False, 1, words)
    "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: "${Campaign.score_text(model)} Goal: clear 8/8 jobs (set ${set_name(model.game_variant)}). Win grades: S 1800+, A 1500+, B 1100+, C 700+, else D.${debt_note(model.game_debt)}" } } else { Commands.fail(model, "Type score on its own.") }
    "quit" => if List.len(words) == 1 { quit_game(model) } else { Commands.fail(model, "Type quit on its own to leave the game.") }
    "stop" => if List.len(words) == 1 { quit_game(model) } else { Commands.fail(model, "Type stop on its own to leave the game.") }
    "undo" => if List.len(words) != 1 { Commands.fail(model, "Type undo on its own; it restores the pick only.") } else if model.game_status != 1 { Commands.fail(model, over_notice(model, "undo")) } else if model.has_prev { game_undo(model) } else { Commands.fail(model, "Nothing to undo yet on this job.") }
    "help" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: "${help} ${button_row(model)}" } } else { Commands.fail(model, "Type help on its own.") }
    "example" => if List.len(words) == 1 { example(model) } else { Commands.fail(model, "Type example on its own.") }
    "reset" => if List.len(words) == 1 { reset_preserving(model) } else { Commands.fail(model, "Type reset on its own; it clears the campaign and keeps the calculator setup.") }
    "buttons" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: button_row(model) } } else { Commands.fail(model, "Type buttons on its own.") }
    "controls" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: button_row(model) } } else { Commands.fail(model, "Type controls on its own.") }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        Commands.fail(model, "Not a job command - nothing was used. Answer 1 to 999 with answer <n>, set the pick with +100/+10/+/- then answer, or hint/undo/quit. The calculator is paused mid-job. ${button_row(model)}")
    } else {
        apply(model, words)
    }
}

## Why an in-game action is unavailable, by campaign state.
over_notice : Model, Str -> Str
over_notice = |model, action| if model.game_status == 2 {
    "Campaign won - cannot ${action} now. Type next for the harder rematch, quit or reset to clear, or use the calculator."
} else if model.game_status == 3 {
    "Campaign lost - cannot ${action} now. Type next to retry, quit or reset to clear, or use the calculator."
} else {
    "Type play first to ${action}."
}

## One parameter per set: pick4(variant, A, B, C, D).
pick4 : U64, U64, U64, U64, U64 -> U64
pick4 = |variant, a, b, c, d| if variant == 1 { b } else if variant == 2 { c } else if variant == 3 { d } else { a }

set_name : U64 -> Str
set_name = |variant| if variant == 1 { "B" } else if variant == 2 { "C" } else if variant == 3 { "D" } else { "A" }

JobSpec : { prompt : Str, answer : U64, unit : Str, hint1 : Str, hint2 : Str, hint3 : Str }

## The eight jobs for one set. Answers by set - A: 25 6 45 10 132 13
## 660 20; B: 50 9 45 15 198 7 440 25; C: 75 12 45 20 264 8 330 20;
## D: 100 15 45 5 66 11 880 10. Job 3 is the equal rise/run angle
## in every set (the concept is the answer); every other number
## changes, so no set's list clears another.
job_spec : U64, U64 -> JobSpec
job_spec = |level, variant| {
    if level == 1 {
        rise = pick4(variant, 3, 6, 9, 12)
        { prompt: "Job 1: a roof rises ${rise.to_str()} over a run of 12. What is the grade, in percent?", answer: rise * 100 / 12, unit: "% grade", hint1: "Grade is rise over run, times 100.", hint2: "${rise.to_str()}/12 of the run, as a percent.", hint3: "Compute ${rise.to_str()} * 100 / 12." }
    } else if level == 2 {
        rise = pick4(variant, 4, 6, 8, 10)
        { prompt: "Job 2: a pitch rises ${rise.to_str()} over a run of 8. Written as x:12, what is x?", answer: rise * 12 / 8, unit: "rise per 12 run", hint1: "Scale the run of 8 up to 12; scale the rise by the same factor.", hint2: "Going from run 8 to run 12 multiplies by 1.5.", hint3: "Apply that 1.5 factor to the rise of ${rise.to_str()}." }
    } else if level == 3 {
        side = pick4(variant, 12, 6, 9, 3)
        { prompt: "Job 3: a ${side.to_str()}:${side.to_str()} pitch. What is its angle, in degrees?", answer: 45, unit: "degrees", hint1: "Rise equals run, so the slope splits the right angle evenly.", hint2: "Halfway between flat (0 degrees) and vertical (90 degrees).", hint3: "Half of 90 degrees." }
    } else if level == 4 {
        rise = pick4(variant, 6, 9, 12, 3)
        run = pick4(variant, 8, 12, 16, 4)
        hyp = pick4(variant, 10, 15, 20, 5)
        { prompt: "Job 4: rise ${rise.to_str()}, run ${run.to_str()}, no overhang. How long is the rafter?", answer: hyp, unit: "length units", hint1: "The rafter is the hypotenuse: square the rise and the run and add.", hint2: "${rise.to_str()}^2 + ${run.to_str()}^2 = ${(rise * rise).to_str()} + ${(run * run).to_str()} = ${(hyp * hyp).to_str()}.", hint3: "Take the square root of ${(hyp * hyp).to_str()}." }
    } else if level == 5 {
        slope = pick4(variant, 10, 15, 20, 5)
        area = slope * 12
        { prompt: "Job 5: one slope ${slope.to_str()} long, building length 12, add 10% waste. How much roofing?", answer: area + area / 10, unit: "square units", hint1: "Slope area first: slope length times building length.", hint2: "That area is ${area.to_str()} square units; the waste is a tenth of it.", hint3: "Add a tenth of ${area.to_str()} to ${area.to_str()}." }
    } else if level == 6 {
        eave = pick4(variant, 24, 30, 28, 40)
        spacing = pick4(variant, 2, 5, 4, 4)
        gaps = eave / spacing
        { prompt: "Job 6: rafters every ${spacing.to_str()} along a ${eave.to_str()}-long eave, one at each end. How many rafters?", answer: gaps + 1, unit: "rafters", hint1: "Count the gaps between rafters first, then the rafters themselves.", hint2: "${eave.to_str()} / ${spacing.to_str()} gives ${gaps.to_str()} gaps along the eave.", hint3: "Gaps plus one: there is a rafter at each end." }
    } else if level == 7 {
        slope = pick4(variant, 15, 10, 15, 20)
        len = pick4(variant, 20, 20, 10, 20)
        both = 2 * slope * len
        { prompt: "Job 7: two slopes, each ${slope.to_str()} long over a ${len.to_str()}-long building, add 10% waste. How much roofing?", answer: both + both / 10, unit: "square units", hint1: "Work out one slope, double it, then add the waste.", hint2: "One slope is ${(slope * len).to_str()}, so both slopes together are ${both.to_str()}.", hint3: "Add a tenth of ${both.to_str()} to ${both.to_str()}." }
    } else if level == 8 {
        rise = pick4(variant, 9, 12, 6, 3)
        run = pick4(variant, 12, 16, 8, 4)
        over = pick4(variant, 4, 4, 8, 4)
        hyp = pick4(variant, 15, 20, 10, 5)
        cover = run + over
        { prompt: "Job 8: rise ${rise.to_str()}, run ${run.to_str()}, horizontal overhang ${over.to_str()}. How long is the rafter?", answer: hyp * cover / run, unit: "length units", hint1: "First the slope length over the run alone, by Pythagoras.", hint2: "${rise.to_str()}^2 + ${run.to_str()}^2 = ${(hyp * hyp).to_str()}, so the slope is ${hyp.to_str()} over a run of ${run.to_str()}.", hint3: "It must cover run plus overhang, ${cover.to_str()} across: scale ${hyp.to_str()} by ${cover.to_str()}/${run.to_str()}." }
    } else {
        { prompt: "", answer: 0, unit: "", hint1: "", hint2: "", hint3: "" }
    }
}

job_prompt : U64, U64 -> Str
job_prompt = |level, variant| job_spec(level, variant).prompt

job_answer : U64, U64 -> U64
job_answer = |level, variant| job_spec(level, variant).answer

job_unit : U64, U64 -> Str
job_unit = |level, variant| job_spec(level, variant).unit

job_hint : U64, U64, U64 -> Str
job_hint = |level, variant, which| {
    spec = job_spec(level, variant)
    if which == 1 { spec.hint1 } else if which == 2 { spec.hint2 } else { spec.hint3 }
}

## Undo restores the pick ONLY. Restoring tries/hints/score would let
## a player refund a miss or a hint and brute-force every job.
game_undo : Model -> Model
game_undo = |m| { ..m,
    game_pick: m.prev_pick,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Undid the pick only - back to ${m.prev_pick.to_str()} ${job_unit(m.game_level, m.game_variant)}. Tries, hints, lives and score stand; nothing is refunded. ${Campaign.score_text(m)}",
}

## Total award shaved by staged hints: 15/35/60 base, plus 5 per
## hint for each job past the first, so late hints cost more as
## awards grow (job 8: 50/105/165). Always a multiple of 5, and
## always below the job's minimum award, so awards stay positive.
hint_cost : U64, U64 -> U64
hint_cost = |level, hints| {
    base = if hints == 0 { 0 } else if hints == 1 { 15 } else if hints == 2 { 35 } else { 60 }
    base + 5 * (level - 1) * hints
}

## Miss penalty, rising with the job like the award: 10 on job 1,
## 45 on job 8.
miss_penalty : U64 -> U64
miss_penalty = |level| 10 + 5 * (level - 1)

win_grade : U64 -> Str
win_grade = |score| if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1100 { "B" } else if score >= 700 { "C" } else { "D" }

loss_grade : U64 -> Str
loss_grade = |level| if level >= 7 { "D" } else if level >= 5 { "E" } else { "F" }

## Lives for the next bank: a win rematch is harder (one fewer life,
## floor 1); any other start is the standard three lives.
rematch_lives : Model -> U64
rematch_lives = |m| if m.game_status == 2 and m.game_lives > 1 { m.game_lives - 1 } else if m.game_status == 2 { 1 } else { 3 }

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    lives = rematch_lives(m)
    variant = if m.game_runs > 0 { (m.game_variant + 1) % 4 } else { m.game_variant }
    bank = if m.game_status == 2 {
        "Rematch bank - harder: ${lives.to_str()} lives this time. "
    } else {
        ""
    }
    { ..started,
        words: m.words,
        game_lives: lives,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 0,
        prev_tries: 0,
        prev_pick: 1,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        has_prev: Bool.False,
        game_variant: variant,
        game_debt: m.game_debt,
        game_runs: m.game_runs + 1,
        ok: Bool.True,
        message: "${bank}Job 1/8 (set ${set_name(variant)}): answer exactly - no shortage, no overshoot. +100/+10/+/- sets your pick, answer commits it (or answer <n>). Goal: clear 8/8; win grades S 1800+, A 1500+, B 1100+, C 700+.${debt_note(m.game_debt)}",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts only after a win or loss; it does not skip or reset a running job." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = Campaign.cleared(m)
    debt = abandon_debt(m)
    { ..cleared,
        words: m.words,
        game_variant: m.game_variant,
        game_debt: debt,
        game_runs: m.game_runs,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}; calculator setup kept. Type play to start again (next set), or use the calculator.${debt_note(debt)}",
    }
}

adjust_pick : Model, Bool, U64, List(Str) -> Model
adjust_pick = |model, up, amount, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Type +100, +10, + or - on its own to set the pick; extra words change nothing.")
    } else if model.game_status != 1 {
        Commands.fail(model, over_notice(model, "set a pick"))
    } else {
        pick = if up { model.game_pick + amount } else if model.game_pick > amount { model.game_pick - amount } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level, model.game_variant)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: over_notice(model, "take a hint") }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, model.game_variant, 3)} No hints left on this job; repeating it costs nothing more." }
    } else {
        hints = model.game_hints + 1
        cost = hint_cost(model.game_level, hints) - hint_cost(model.game_level, model.game_hints)
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_variant, hints)} This hint takes ${cost.to_str()} more points off this job's award (${hint_cost(model.game_level, hints).to_str()} total); undo and quitting do not refund it.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: over_notice(model, "answer") }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or +100/+10/+/- then answer. That try was not used." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 999 as a whole number: answer <n>, or +100/+10/+/- then answer. That try was not used." }
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_variant)
    unit = job_unit(level, model.game_variant)
    if pick == exact {
        gross = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - hint_cost(level, model.game_hints)
        pay = if model.game_debt < gross { model.game_debt } else { gross }
        award = gross - pay
        debt = model.game_debt - pay
        paid_note = if pay == 0 { "" } else if debt > 0 { " (${pay.to_str()} of the award paid debt, ${debt.to_str()} left)" } else { " (${pay.to_str()} of the award paid debt - debt cleared)" }
        score = model.game_score + award
        if level >= 8 {
            next_lives = if model.game_lives > 1 { model.game_lives - 1 } else { 1 }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                game_debt: debt,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${unit}! +${award.to_str()} points${paid_note}. YOU WIN with ${score.to_str()} points - grade ${win_grade(score)}! Type next for the harder rematch (${next_lives.to_str()} lives, next set), quit/reset to clear, or use the calculator.",
            }
        } else {
            danger = if model.game_lives == 1 { " DANGER: last life - three misses on a job end the campaign." } else { "" }
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                game_debt: debt,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${unit}! +${award.to_str()} points${paid_note}. Job ${(level + 1).to_str()}/8 is harder and worth more.${danger}",
            }
        }
    } else {
        tries = model.game_tries - 1
        penalty = miss_penalty(level)
        score = if model.game_score >= penalty { model.game_score - penalty } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${unit} falls short."
        } else {
            "Too high: ${pick.to_str()} ${unit} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        danger = if tries == 1 and model.game_lives == 1 {
            " DANGER: last try, last life - a miss ends the campaign."
        } else if tries == 1 {
            " DANGER: last try on this job - a miss costs a life."
        } else if model.game_lives == 1 {
            " DANGER: last life."
        } else {
            ""
        }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -${penalty.to_str()} points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with +100/+10/+/- or answer a new number.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            last_life = if lives == 1 { " DANGER: last life - three misses end the campaign." } else { "" }
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${unit}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.${last_life}",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${unit}. GAME OVER with ${score.to_str()} points - grade ${loss_grade(level)}. Type next to retry (next set), quit/reset to clear, or use the calculator.${debt_note(model.game_debt)}",
            }
        }
    }
}

## Commands live in the current state, and only those: idle offers
## play/reset/help, a running job offers the pick steps that can
## still move the pick (no [-] at 1, no [+] at 999), answer, hint,
## undo only when there is a pick to restore, quit/reset/help, and
## a finished campaign offers next/quit/reset/help. Labels are the
## exact typed commands; the Panel actions mirror this list.
button_cmds : Model -> List(Str)
button_cmds = |m| {
    if m.game_status == 1 {
        steps = List.concat(
            List.concat(if m.game_pick <= 899 { ["+100"] } else { [] }, if m.game_pick <= 989 { ["+10"] } else { [] }),
            List.concat(if m.game_pick <= 998 { ["+"] } else { [] }, if m.game_pick > 1 { ["-"] } else { [] })
        )
        undo = if m.has_prev { ["undo"] } else { [] }
        List.concat(List.concat(steps, ["answer", "hint"]), List.concat(undo, ["quit", "reset", "help"]))
    } else if m.game_status == 0 {
        ["play", "reset", "help"]
    } else {
        ["next", "quit", "reset", "help"]
    }
}

button_row : Model -> Str
button_row = |m| "Buttons: ${Str.join_with(List.map(button_cmds(m), |cmd| "[${cmd}]"), " ")}"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        debt_part = if m.game_debt > 0 { "  Debt: ${m.game_debt.to_str()}" } else { "" }
        head = [
            "Goal: clear 8/8 jobs (set ${set_name(m.game_variant)}). Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}${debt_part}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level, m.game_variant),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level, m.game_variant)}. Answer exactly - a miss costs ${miss_penalty(m.game_level).to_str()} points!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try, last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses on a job end the campaign.")
        } else if m.game_level == 8 {
            List.append(head, "FINAL JOB: clear it to win; grades S 1800+, A 1500+, B 1100+, C 700+.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}. Grade: ${win_grade(m.game_score)}.",
            "Type next for the harder rematch (${rematch_lives(m).to_str()} lives, next set), quit/reset to clear, or use the calculator.${debt_note(m.game_debt)}",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}. Grade: ${loss_grade(m.game_level)}.",
            "Type next to retry the campaign (next set), quit/reset to clear, or use the calculator.${debt_note(m.game_debt)}",
        ]
    } else {
        [
            "Goal: clear 8 roofs - grade, pitch and rafter answers exact, no shortage, no overshoot. Win grades S/A/B/C/D; a win rematch has one fewer life and the next job set.",
            "Type play to start the 8-job challenge.${debt_note(m.game_debt)}",
        ]
    }
}

## What hosts show: calculator rows while idle (masked by game rows
## during/after a campaign, so a stale result cannot oracle a job),
## and the verbatim state-aware Buttons row in every state so the
## default-controls deck, text box and terminal can all start and
## play with exactly the commands declared, none of them dead.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    List.append(lines(m), button_row(m))
} else {
    List.append(game_lines(m), button_row(m))
}

## Highest score reachable before clearing a job: perfect awards so
## far (125/160/195/230/265/300/335 cumulative, same in every set).
## Misses, hints, debt payments and retries only lower it, and every
## award/penalty/debt step is a multiple of 5, so a snapshot above
## the bound or off the 5-point grid is forged. The prev_* undo
## fields are bounded the same way (prev_score was once allowed to
## 100000), prev_level can never be ahead of the current job, and a
## live undo window only ever points at a running job.
max_score_before : U64 -> U64
max_score_before = |level| if level <= 1 { 0 } else if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else { 1610 }

game_valid : U64, List(Str) -> Bool
game_valid = |variant, words| {
    level = Portions.amount(Commands.arg(words, 1), 0)
    score = Portions.amount(Commands.arg(words, 2), 0)
    lives = Portions.amount(Commands.arg(words, 3), 0)
    tries = Portions.amount(Commands.arg(words, 4), 0)
    pick = Portions.amount(Commands.arg(words, 5), 0)
    hints = Portions.amount(Commands.arg(words, 6), 0)
    streak = Portions.amount(Commands.arg(words, 7), 0)
    status = Portions.amount(Commands.arg(words, 8), 0)
    bound = if status == 2 { 1980 } else { max_score_before(level) }
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= bound and score % 5 == 0
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and (status != 1 or (tries >= 1 and lives >= 1 and streak < level))
        and (status != 2 or (level == 8 and lives >= 1 and tries >= 1 and streak >= 1 and pick == job_answer(8, variant)))
        and (status != 3 or (lives == 0 and tries == 0 and streak == 0 and pick != job_answer(level, variant)))
        and Portions.amount(Commands.arg(words, 9), 0) <= level
        and Portions.amount(Commands.arg(words, 10), 0) <= 1980
        and Portions.amount(Commands.arg(words, 10), 0) % 5 == 0
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and (Portions.amount(Commands.arg(words, 16), 0) != 1 or (Portions.amount(Commands.arg(words, 12), 0) >= 1 and Portions.amount(Commands.arg(words, 11), 0) >= 1))
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
        and (Portions.amount(Commands.arg(words, 17), 0) != 1 or Portions.amount(Commands.arg(words, 16), 0) == 1)
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, message: Campaign.score_text(read) }
}

## Snapshot: the legacy calculator command (plus the campaign
## "game ..." suffix while a campaign exists), plus a trailing
## "meta <set> <debt> <runs>" only when there is campaign history
## to carry - a seeded set, unpaid debt, or campaigns already run.
## Legacy snapshots without meta restore as set A, no debt, and a
## restored campaign counts as one run so its next campaign still
## rotates the set. Forged meta (set past D, debt past the 300 cap
## or off the 5-point grid) rejects the whole snapshot.
snapshot : Model -> Str
snapshot = |model| {
    base = Campaign.attach(snapshot_base(model), model)
    if model.game_variant == 0 and model.game_debt == 0 and model.game_runs == 0 {
        base
    } else if base == "" {
        "meta ${model.game_variant.to_str()} ${model.game_debt.to_str()} ${model.game_runs.to_str()}"
    } else {
        "${base} meta ${model.game_variant.to_str()} ${model.game_debt.to_str()} ${model.game_runs.to_str()}"
    }
}

restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    count = List.len(words)
    has_meta = count >= 4 and Commands.arg(words, count - 4) == "meta"
    variant = if has_meta { Portions.amount(Commands.arg(words, count - 3), 0) } else { 0 }
    debt = if has_meta { Portions.amount(Commands.arg(words, count - 2), 0) } else { 0 }
    runs = if has_meta { Portions.amount(Commands.arg(words, count - 1), 0) } else { 0 }
    if has_meta and (variant > 3 or debt > 300 or debt % 5 != 0 or runs > 100000) {
        init(0)
    } else {
        stripped = if has_meta { Str.join_with(List.take_first(words, count - 4), " ") } else { text }
        restored = Campaign.restore(stripped, restore_base, |game_words| game_valid(variant, game_words), with_game, init(0))
        runs_done = if has_meta { runs } else if restored.game_status != 0 { 1 } else { 0 }
        { ..restored, game_variant: variant, game_debt: debt, game_runs: runs_done }
    }
}

## Oracles: published pitch tables — a 6:12 pitch is 26.57 degrees and a
## 50.0% grade; 12:12 is exactly 45 degrees. Rafter: sqrt(6^2 + 12^2) =
## 13.4164 per 12 of run, so (12 + 2) * 13.4164 / 12 = 15.65 with the
## overhang included. Area: 15.65 x 10 = 156.50, plus 10% waste = 172.15.
expect lines(example(init(0))) == ["Pitch: 6:12", "Angle: 26.57 degrees", "Grade: 50.0%"]
expect lines(update(init(0), 1, "pitch 12 12")) == ["Pitch: 12:12", "Angle: 45.00 degrees", "Grade: 100.0%"]
expect lines(update(init(0), 1, "pitch 0 12")) == ["Pitch: 0:12", "Angle: 0.00 degrees", "Grade: 0.0%"]
expect lines(update(init(0), 1, "rafter 6 12 2")) == ["Rafter length: 15.65", "Horizontal span covered: 14 (run 12 + overhang 2)"]
expect lines(update(init(0), 1, "rafter 6 12 0")) == ["Rafter length: 13.42", "Horizontal span covered: 12 (run 12 + overhang 0)"]
expect lines(update(init(0), 1, "area 15.65 10 10")) == ["Roof area: 156.50", "With 10% waste: 172.15"]
expect !update(init(0), 1, "pitch 6 0").ok
expect !update(init(0), 1, "rafter 6 12").ok
expect !update(init(0), 1, "area 15.65 10 101").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "rafter 6 12 2"))) == update(init(0), 1, "rafter 6 12 2")
expect Str.contains(records(update(init(0), 1, "rafter 6 12 2")), "Rafter length: 15.65")
expect Str.contains(view(example(init(0))), "Roof Pitch & Rafter Length Calculator")

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125 + 160 + 195 + 230 + 265 + 300 + 335 + 370 = 1980, grade S, with
## no misses or hints, in every set); misses cost tries then lives;
## undo restores the pick only and never refunds a miss or hint; the
## calculator and the example are paused mid-job and clear the
## campaign after; forged snapshots outside reachable states are
## rejected; seeded sets rotate and abandon debt survives restart.

## Test helper: press one declared button/command n times.
press : Model, Str, U64 -> Model
press = |model, cmd, count| if count == 0 { model } else { press(update(model, 1, cmd), cmd, count - 1) }

expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 25"), 1, "answer 6"), 1, "answer 45"), 1, "answer 10"), 1, "answer 132"), 1, "answer 13"), 1, "answer 660"), 1, "answer 20")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Grade: S")
        and update(won, 1, "next").game_status == 1
        and update(won, 1, "next").game_lives == 2
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2
        and Str.contains(view(m1), "Buttons: [+100] [+10] [+] [answer] [hint] [quit] [reset] [help]")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and Str.contains(view(m3), "DANGER: last try")
}
expect {
    m1 = update(init(0), 1, "play")
    paused = update(m1, 1, "pitch 6 12")
    finished = restore("game 8 1980 3 3 20 0 8 2 8 1610 3 3 1 0 7 1 1")
    cleared = update(finished, 1, "pitch 6 12")
    !paused.ok and paused.game_status == 1
        and finished.game_status == 2
        and cleared.game_status == 0
        and lines(cleared) == ["Pitch: 6:12", "Angle: 26.57 degrees", "Grade: 50.0%"]
        and snapshot(cleared) == "pitch 6 12 meta 0 0 1"
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "-")
    m4 = update(m3, 1, "25")
    m2.game_pick == 2 and m3.game_pick == 1
        and m4.game_level == 2 and m4.game_score == 125
}

## Button-only WIN: only declared Buttons-row commands, pick set with
## +100/+10/+ and committed with answer, clear all 8 jobs.
expect {
    m1 = update(init(0), 1, "play")
    j1 = update(press(press(m1, "+10", 2), "+", 4), 1, "answer")
    j2 = update(press(j1, "+", 5), 1, "answer")
    j3 = update(press(press(j2, "+10", 4), "+", 4), 1, "answer")
    j4 = update(press(j3, "+", 9), 1, "answer")
    j5 = update(press(press(press(j4, "+100", 1), "+10", 3), "+", 1), 1, "answer")
    j6 = update(press(press(j5, "+10", 1), "+", 2), 1, "answer")
    j7 = update(press(press(press(j6, "+100", 6), "+10", 5), "+", 9), 1, "answer")
    j8 = update(press(press(j7, "+10", 1), "+", 9), 1, "answer")
    Str.contains(view(init(0)), "Buttons: [play]")
        and j1.game_level == 2 and j5.game_level == 6 and j7.game_level == 8
        and j8.game_status == 2 and j8.game_score == 1980
        and Str.contains(view(j8), "Grade: S")
}

## Button-only LOSE: committing pick 1 nine times burns 3 tries x 3
## lives; next then retries at full lives (no dead end).
expect {
    lost = press(update(init(0), 1, "play"), "answer", 9)
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "Grade: F")
        and update(lost, 1, "next").game_status == 1
        and update(lost, 1, "next").game_lives == 3
        and !update(lost, 1, "answer").ok
        and !update(lost, 1, "hint").ok
        and !update(lost, 1, "undo").ok
}

## Every declared button is accepted in a running job, in order.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "+100")
    m3 = update(m2, 1, "+10")
    m4 = update(m3, 1, "+")
    m5 = update(m4, 1, "-")
    m6 = update(m5, 1, "hint")
    m7 = update(m6, 1, "undo")
    m8 = update(m7, 1, "answer")
    m9 = update(m8, 1, "quit")
    m10 = update(m9, 1, "next")
    m11 = update(m10, 1, "reset")
    m2.game_pick == 101 and m3.game_pick == 111 and m4.game_pick == 112
        and m5.game_pick == 111 and m6.game_hints == 1
        and m7.game_pick == 111 and m7.game_hints == 1
        and m8.game_tries == 2 and m9.game_status == 0
        and m10.game_status == 1 and m11.game_status == 0
}

## Undo never refunds: a miss keeps its try, hints keep their cost
## (15 + 20 + 25 = 60 off the job-1 award), and a clear closes the
## undo window instead of resurrecting the old pick on the next job.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "undo")
    h1 = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "answer 25")
    c1 = update(update(init(0), 1, "play"), 1, "answer 25")
    c2 = update(c1, 1, "undo")
    m3.game_tries == 2 and m3.game_status == 1
        and h2.game_hints == 3 and h3.game_score == 65 and h3.game_level == 2
        and !c2.ok and c2.game_level == 2 and c2.game_score == 125 and c2.game_pick == 1
}

## Case-insensitive commands; invalid input is explanatory and free.
expect {
    m1 = update(init(0), 1, "PLAY")
    m2 = update(m1, 1, "Answer 25")
    bogus = update(m1, 1, "bogus")
    zero = update(m1, 1, "answer 0")
    extra = update(m1, 1, "+ 5")
    quit_extra = update(m1, 1, "quit now")
    m2.game_level == 2 and m2.game_score == 125
        and lines(update(init(0), 1, "Pitch 6 12")) == ["Pitch: 6:12", "Angle: 26.57 degrees", "Grade: 50.0%"]
        and snapshot(update(init(0), 1, "PITCH 6 12")) == "pitch 6 12"
        and !bogus.ok and bogus.game_status == 1 and bogus.game_tries == 3
        and !zero.ok and zero.game_tries == 3
        and !extra.ok and extra.game_pick == 1
        and !quit_extra.ok and quit_extra.game_status == 1
}

## Example cannot oracle or clear a running job; reset clears the
## campaign, preserves the calculator setup, and leaves abandon
## debt in the snapshot meta instead of a free restart.
expect {
    setup = update(init(0), 1, "pitch 6 12")
    m1 = update(setup, 1, "play")
    ex = update(m1, 1, "example")
    rs = update(m1, 1, "reset")
    !ex.ok and ex.game_status == 1 and ex.game_level == 1
        and rs.game_status == 0 and rs.game_debt == 30 and snapshot(rs) == "pitch 6 12 meta 0 30 1"
        and lines(rs) == ["Pitch: 6:12", "Angle: 26.57 degrees", "Grade: 50.0%"]
        and snapshot(update(setup, 1, "RESET")) == "pitch 6 12"
}

## Forged snapshots are rejected; legacy idle snapshots restore exact.
expect {
    restore("game 8 100000 3 3 20 0 8 2 8 1610 3 3 1 0 7 1 1").game_status == 0
        and restore("game 7 1275 3 3 660 0 7 2 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 1 500 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 1 0 3 0 1 0 0 3 0 0 0 0 1 0 0 0 0").game_status == 0
        and snapshot(restore("pitch 6 12")) == "pitch 6 12"
        and restore("game 8 1980 3 3 20 0 8 2 8 1610 3 3 1 0 7 1 1").game_status == 2
}

## Combined danger on the final job, then a graded win from it.
expect {
    m1 = restore("game 8 1610 1 1 1 0 7 1 0 0 0 0 1 0 0 0 0")
    won = update(m1, 1, "answer 20")
    m1.game_status == 1
        and Str.contains(view(m1), "DANGER: last try, last life")
        and won.game_status == 2 and won.game_score == 1930
        and Str.contains(view(won), "Grade: S")
        and update(won, 1, "next").game_lives == 1
}

## Buttons row is state-aware and verbatim: no dead play/next mid-job,
## no [-] or [undo] before they can act, no answer/hint when finished.
expect {
    idle = init(0)
    m1 = update(idle, 1, "play")
    m2 = update(m1, 1, "+")
    lost = press(m1, "answer", 9)
    Str.contains(view(idle), "Buttons: [play] [reset] [help]")
        and !Str.contains(view(m1), "[play]")
        and !Str.contains(view(m1), "[-]")
        and !Str.contains(view(m1), "[undo]")
        and Str.contains(view(m2), "Buttons: [+100] [+10] [+] [-] [answer] [hint] [undo] [quit] [reset] [help]")
        and Str.contains(view(lost), "Buttons: [next] [quit] [reset] [help]")
        and !Str.contains(view(lost), "[answer]")
        and update(m1, 1, "buttons").message == "Buttons: [+100] [+10] [+] [answer] [hint] [quit] [reset] [help]"
}

## Seed picks the set and each campaign rotates it: set B job 1 is
## 6/12 = 50 (set A's 25 misses), a win rematch moves A -> B, and
## the set survives a snapshot round trip through the meta suffix.
expect {
    b1 = update(init(1), 1, "play")
    b2 = update(b1, 1, "answer 25")
    b3 = update(b1, 1, "answer 50")
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 25"), 1, "answer 6"), 1, "answer 45"), 1, "answer 10"), 1, "answer 132"), 1, "answer 13"), 1, "answer 660"), 1, "answer 20")
    rematch = update(won, 1, "next")
    b1.game_variant == 1 and Str.contains(view(b1), "rises 6 over a run of 12")
        and b2.game_tries == 2 and b3.game_level == 2 and b3.game_score == 125
        and rematch.game_variant == 1 and rematch.game_lives == 2
        and Str.contains(view(rematch), "set B")
        and restore(snapshot(b1)).game_variant == 1
        and snapshot(restore(snapshot(b1))) == snapshot(b1)
        and update(init(5), 1, "play").game_variant == 1
}

## Button-only WIN on set B too (50 9 45 15 198 7 440 25), same
## perfect 1980: the rotated set is fully playable from the row.
expect {
    m1 = update(init(1), 1, "play")
    j1 = update(press(press(m1, "+10", 4), "+", 9), 1, "answer")
    j2 = update(press(j1, "+", 8), 1, "answer")
    j3 = update(press(press(j2, "+10", 4), "+", 4), 1, "answer")
    j4 = update(press(j3, "+", 14), 1, "answer")
    j5 = update(press(press(press(j4, "+100", 1), "+10", 9), "+", 7), 1, "answer")
    j6 = update(press(j5, "+", 6), 1, "answer")
    j7 = update(press(press(press(j6, "+100", 4), "+10", 3), "+", 9), 1, "answer")
    j8 = update(press(press(j7, "+10", 2), "+", 4), 1, "answer")
    j1.game_level == 2 and j5.game_level == 6 and j7.game_level == 8
        and j8.game_status == 2 and j8.game_score == 1980
        and Str.contains(view(j8), "Grade: S")
}

## Abandon debt: hint then quit leaves 30 + 15 unpaid, surviving
## snapshot restore; the next campaign (next set) pays it from the
## first award (125 - 45 = 80) instead of farming a fresh perfect.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "hint")
    quit = update(m1, 1, "quit")
    back = restore(snapshot(quit))
    again = update(back, 1, "play")
    cleared = update(again, 1, "answer 50")
    quit.game_status == 0 and quit.game_debt == 45
        and back.game_debt == 45 and again.game_variant == 1 and again.game_debt == 45
        and Str.contains(view(again), "Debt: 45")
        and cleared.game_score == 80 and cleared.game_debt == 0 and cleared.game_level == 2
}

## Escalation: job-8 hints and misses cost far more than job-1 ones
## (first hint 50, miss 45), matching the bigger late awards.
expect {
    m1 = restore("game 8 1610 3 3 1 0 7 1 0 0 0 0 1 0 0 0 0")
    hinted = update(m1, 1, "hint")
    missed = update(m1, 1, "answer 1")
    Str.contains(hinted.message, "50 more points")
        and missed.game_score == 1565 and missed.game_tries == 2
        and Str.contains(missed.message, "-45 points")
}

## Forged meta and off-grid/prev-field snapshots are rejected;
## valid meta restores set, debt and runs exactly.
expect {
    restore("pitch 6 12 meta 9 0 1").game_status == 0
        and restore("pitch 6 12 meta 9 0 1").game_variant == 0
        and restore("pitch 6 12 meta 0 301 1").game_debt == 0
        and restore("pitch 6 12 meta 0 33 1").game_debt == 0
        and restore("game 2 124 3 3 1 0 1 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 2 125 3 3 1 0 1 1 1 100000 3 3 1 0 0 1 1").game_status == 0
        and restore("game 2 125 3 3 1 0 1 1 5 0 0 0 1 0 0 0 0").game_status == 0
        and restore("pitch 6 12 meta 2 45 3").game_variant == 2
        and restore("pitch 6 12 meta 2 45 3").game_debt == 45
        and restore("pitch 6 12 meta 2 45 3").game_runs == 3
        and snapshot(restore("pitch 6 12 meta 2 45 3")) == "pitch 6 12 meta 2 45 3"
}
