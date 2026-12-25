import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions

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
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "play" },
    { id: "plus100", action: "+100", label: "+100" },
    { id: "plus10", action: "+10", label: "+10" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "answer", action: "answer", label: "answer" },
    { id: "hint", action: "hint", label: "hint" },
    { id: "undo", action: "undo", label: "undo" },
    { id: "next", action: "next", label: "next" },
    { id: "quit", action: "quit", label: "quit" },
    { id: "reset", action: "reset", label: "reset" },
    { id: "help", action: "help", label: "help" },
])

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
}

init : U64 -> Model
init = |_seed| {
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
help = "Play the 8-job challenge with play: set a pick with +100/+10/+/- and commit with answer (or answer <n>), hint for staged clues, undo restores the pick only, next/quit/reset leave or restart. Win grades run S/A/B/C/D and next after a win is a harder rematch with one fewer life. Or use the calculator: pitch 6 12 for rise over run, rafter 6 12 2 to add a horizontal overhang, area 15.65 10 10 for slope length, building length and waste percent."

update : Model, U64, Str -> Model
update = |model, _pid, raw| if raw == "reset" or raw == "Reset" or raw == "RESET" {
    reset_preserving(model)
} else {
    Commands.dispatch(model, raw, 400, "Use play, pitch, rafter or area. ${help}", { reset: init, example, apply: dispatch_submit })
}

## Reset clears any campaign but keeps the calculator setup (words), so
## the idle snapshot stays byte-identical to the setup command.
reset_preserving : Model -> Model
reset_preserving = |model| {
    note = if List.is_empty(model.words) {
        "Reset. Type play for the 8-job challenge, or pitch 6 12 to calculate."
    } else {
        "Reset - campaign cleared, calculator setup kept (${snapshot_base(model)}). Type play, or enter a new calculation."
    }
    { ..init(0), words: model.words, ok: Bool.True, message: note }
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
        { ..model, ok: Bool.False, message: "Unknown command. Try play, pitch 6 12, rafter 6 12 2 or area 15.65 10 10. ${button_row}" }
    }
}

## Using the calculator after a win/loss clears the campaign; say so
## instead of silently discarding the result.
cleared_note : Model, Model -> Model
cleared_note = |before, result| if before.game_status > 1 and result.ok {
    { ..result, message: "${result.message} Campaign cleared - type play for a new challenge." }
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
## Eight escalating jobs, exact integer answers only: too low falls
## short, too high overshoots. Three tries per job, three lives per
## campaign (a win rematch starts with one fewer life), staged hints
## shave the award (15/35/60 total), and undo restores the pick only -
## tries, hints, lives and score are never refunded, so a miss or a
## hint cannot be taken back to brute-force a job. Win grades are
## S/A/B/C/D by score. Status:
## 0 idle, 1 playing, 2 won, 3 lost. The calculator is paused mid-job
## (quit first) so a stale result can never answer a job; using it
## after a win/loss clears the campaign. Button row + Panel actions
## drive the same commands as the text box and terminal. Every job is
## chosen so the answer is exact: grades that divide evenly, the
## 12:12 right angle, Pythagorean rafters (6-8-10, 9-12-15 scaled by
## the overhang), areas whose waste is a whole number, and a rafter
## count with one at each end. Hand checks: 3/12 = 25%; 4/8 = 6/12;
## 12:12 = 45 degrees; sqrt(36 + 64) = 10; 10 x 12 = 120, +10% = 132;
## 24/2 + 1 = 13; 2 x 15 x 20 = 600, +10% = 660; sqrt(81 + 144) = 15
## per 12 of run, covering 12 + 4 = 16, so 15 x 16 / 12 = 20.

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
    "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: "${Campaign.score_text(model)} Goal: clear 8/8 jobs. Win grades: S 1800+, A 1500+, B 1100+, C 700+, else D." } } else { Commands.fail(model, "Type score on its own.") }
    "quit" => if List.len(words) == 1 { quit_game(model) } else { Commands.fail(model, "Type quit on its own to leave the game.") }
    "stop" => if List.len(words) == 1 { quit_game(model) } else { Commands.fail(model, "Type stop on its own to leave the game.") }
    "undo" => if List.len(words) != 1 { Commands.fail(model, "Type undo on its own; it restores the pick only.") } else if model.game_status != 1 { Commands.fail(model, over_notice(model, "undo")) } else if model.has_prev { game_undo(model) } else { Commands.fail(model, "Nothing to undo yet on this job.") }
    "help" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: "${help} ${button_row}" } } else { Commands.fail(model, "Type help on its own.") }
    "example" => if List.len(words) == 1 { example(model) } else { Commands.fail(model, "Type example on its own.") }
    "reset" => if List.len(words) == 1 { reset_preserving(model) } else { Commands.fail(model, "Type reset on its own; it clears the campaign and keeps the calculator setup.") }
    "buttons" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: button_row } } else { Commands.fail(model, "Type buttons on its own.") }
    "controls" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: button_row } } else { Commands.fail(model, "Type controls on its own.") }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        Commands.fail(model, "Not a job command - nothing was used. Answer 1 to 999 with answer <n>, set the pick with +100/+10/+/- then answer, or hint/undo/quit. The calculator is paused mid-job. ${button_row}")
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

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: a roof rises 3 over a run of 12. What is the grade, in percent?" } else if level == 2 { "Job 2: a pitch rises 4 over a run of 8. Written as x:12, what is x?" } else if level == 3 { "Job 3: a 12:12 pitch. What is its angle, in degrees?" } else if level == 4 { "Job 4: rise 6, run 8, no overhang. How long is the rafter?" } else if level == 5 { "Job 5: one slope 10 long, building length 12, add 10% waste. How much roofing?" } else if level == 6 { "Job 6: rafters every 2 along a 24-long eave, one at each end. How many rafters?" } else if level == 7 { "Job 7: two slopes, each 15 long over a 20-long building, add 10% waste. How much roofing?" } else if level == 8 { "Job 8: rise 9, run 12, horizontal overhang 4. How long is the rafter?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 25 } else if level == 2 { 6 } else if level == 3 { 45 } else if level == 4 { 10 } else if level == 5 { 132 } else if level == 6 { 13 } else if level == 7 { 660 } else if level == 8 { 20 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "% grade" } else if level == 2 { "rise per 12 run" } else if level == 3 { "degrees" } else if level == 4 { "length units" } else if level == 5 { "square units" } else if level == 6 { "rafters" } else if level == 7 { "square units" } else if level == 8 { "length units" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Grade is rise over run, times 100." } else if level == 2 { "Scale the run of 8 up to 12; scale the rise by the same factor." } else if level == 3 { "Rise equals run, so the slope splits the right angle evenly." } else if level == 4 { "The rafter is the hypotenuse: square the rise and the run and add." } else if level == 5 { "Slope area first: slope length times building length." } else if level == 6 { "Count the gaps between rafters first, then the rafters themselves." } else if level == 7 { "Work out one slope, double it, then add the waste." } else if level == 8 { "First the slope length over the run alone, by Pythagoras." } else { "" }
} else if which == 2 {
    if level == 1 { "3/12 simplifies to one quarter." } else if level == 2 { "Going from run 8 to run 12 multiplies by 1.5." } else if level == 3 { "Halfway between flat (0 degrees) and vertical (90 degrees)." } else if level == 4 { "6^2 + 8^2 = 36 + 64 = 100." } else if level == 5 { "That area is 120 square units; the waste is a tenth of it." } else if level == 6 { "24 / 2 gives 12 gaps along the eave." } else if level == 7 { "One slope is 300, so both slopes together are 600." } else if level == 8 { "9^2 + 12^2 = 225, so the slope is 15 over a run of 12." } else { "" }
} else {
    if level == 1 { "One quarter as a percent is the answer." } else if level == 2 { "Apply that 1.5 factor to the rise of 4." } else if level == 3 { "Half of 90 degrees." } else if level == 4 { "Take the square root of 100." } else if level == 5 { "Add a tenth of 120 to 120." } else if level == 6 { "Gaps plus one: there is a rafter at each end." } else if level == 7 { "Add a tenth of 600 to 600." } else if level == 8 { "It must cover run plus overhang, 16 across: scale 15 by 16/12." } else { "" }
}

## Undo restores the pick ONLY. Restoring tries/hints/score would let
## a player refund a miss or a hint and brute-force every job.
game_undo : Model -> Model
game_undo = |m| { ..m,
    game_pick: m.prev_pick,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Undid the pick only - back to ${m.prev_pick.to_str()} ${job_unit(m.game_level)}. Tries, hints, lives and score stand; nothing is refunded. ${Campaign.score_text(m)}",
}

## Total award shaved by staged hints: 15, then +20, then +25.
hint_cost : U64 -> U64
hint_cost = |hints| if hints == 0 { 0 } else if hints == 1 { 15 } else if hints == 2 { 35 } else { 60 }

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
        ok: Bool.True,
        message: "${bank}Job 1/8: answer exactly - no shortage, no overshoot. +100/+10/+/- sets your pick, answer commits it (or answer <n>). Goal: clear 8/8; win grades S 1800+, A 1500+, B 1100+, C 700+.",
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
    { ..cleared,
        words: m.words,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}; calculator setup kept. Type play to start again, or use the calculator.",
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
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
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
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job; repeating it costs nothing more." }
    } else {
        hints = model.game_hints + 1
        cost = hint_cost(hints) - hint_cost(model.game_hints)
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} This hint takes ${cost.to_str()} more points off this job's award (${hint_cost(hints).to_str()} total); undo does not refund it.",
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
    exact = job_answer(level)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - hint_cost(model.game_hints)
        score = model.game_score + award
        if level >= 8 {
            next_lives = if model.game_lives > 1 { model.game_lives - 1 } else { 1 }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points - grade ${win_grade(score)}! Type next for the harder rematch (${next_lives.to_str()} lives), quit/reset to clear, or use the calculator.",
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
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder and worth more.${danger}",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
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
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with +100/+10/+/- or answer a new number.${danger}",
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
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.${last_life}",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points - grade ${loss_grade(level)}. Type next to retry, quit/reset to clear, or use the calculator.",
            }
        }
    }
}

button_row = "Buttons: [play] [+100] [+10] [+] [-] [answer] [hint] [undo] [next] [quit] [reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer exactly!",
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
            "Type next for the harder rematch (${rematch_lives(m).to_str()} lives), quit/reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}. Grade: ${loss_grade(m.game_level)}.",
            "Type next to retry the campaign, quit/reset to clear, or use the calculator.",
        ]
    } else {
        [
            "Goal: clear 8 roofs - grade, pitch and rafter answers exact, no shortage, no overshoot. Win grades S/A/B/C/D; a win rematch has one fewer life.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator rows while idle, game rows during/after
## a campaign, and the verbatim Buttons row in every state so the
## default-controls deck, text box and terminal can all start and play
## with exactly the commands declared. The idle snapshot is unchanged.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    List.append(lines(m), button_row)
} else {
    List.append(game_lines(m), button_row)
}

## Highest score reachable before clearing a job: perfect awards so
## far (125/160/195/230/265/300/335 cumulative). Misses, hints and
## retries only lower it, so a snapshot above the bound is forged.
max_score_before : U64 -> U64
max_score_before = |level| if level <= 1 { 0 } else if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else { 1610 }

game_valid : List(Str) -> Bool
game_valid = |words| {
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
        and level >= 1 and level <= 8 and score <= bound
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and (status != 1 or (tries >= 1 and lives >= 1 and streak < level))
        and (status != 2 or (level == 8 and lives >= 1 and tries >= 1 and streak >= 1 and pick == job_answer(8)))
        and (status != 3 or (lives == 0 and tries == 0 and streak == 0 and pick != job_answer(level)))
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and (Portions.amount(Commands.arg(words, 16), 0) != 1 or (Portions.amount(Commands.arg(words, 12), 0) >= 1 and Portions.amount(Commands.arg(words, 11), 0) >= 1))
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, message: Campaign.score_text(read) }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(text, restore_base, game_valid, with_game, init(0))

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
## no misses or hints); misses cost tries then lives; undo restores the
## pick only and never refunds a miss or hint; the calculator and the
## example are paused mid-job and clear the campaign after; forged
## snapshots above the reachable score bound are rejected.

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
        and Str.contains(view(m1), "Buttons: [play] [+100] [+10] [+] [-] [answer] [hint] [undo] [next] [quit] [reset]")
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
        and snapshot(cleared) == "pitch 6 12"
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
## (15 + 20 + 25 = 60 off the award), a clear keeps level and score.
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
        and c2.game_level == 2 and c2.game_score == 125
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
## campaign but preserves the calculator setup byte-identically.
expect {
    setup = update(init(0), 1, "pitch 6 12")
    m1 = update(setup, 1, "play")
    ex = update(m1, 1, "example")
    rs = update(m1, 1, "reset")
    !ex.ok and ex.game_status == 1 and ex.game_level == 1
        and rs.game_status == 0 and snapshot(rs) == "pitch 6 12"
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
