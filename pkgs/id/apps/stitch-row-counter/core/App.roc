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
    program = { init, update, view, layout, records, wants, snapshot, restore }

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

max_count : U64
max_count = 999999

Model : {
    gauge_stitches : U64,
    gauge_rows : U64,
    swatch_mm : U64,
    panel_width_mm : U64,
    panel_height_mm : U64,
    repeat_rows : U64,
    row_count : U64,
    stitch_count : U64,
    quest_status : U64,
    quest_round : U64,
    quest_cycle : U64,
    quest_rows : U64,
    quest_stitches : U64,
    quest_moves_left : U64,
    quest_lives : U64,
    quest_banked : U64,
    quest_penalty : U64,
    message : Str,
    ok : Bool,
}

title = "Stitch & Row Counter"
app_id = "stitch-row-counter"
success_message = "This gauge and counter are saved on this device."
button_row = "[Challenge] [Row] [Stitch] [Hint] [Next] [Example] [Help] [Reset]"
help = "Gauge: gauge <sts> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>. Counter: counter <repeat-rows>, then row, stitch or repeat. Example: 20 stitches per 100 mm gives 100 stitches across a 500 mm panel. Type a button word (challenge, row, stitch, hint, next, example, help, reset) to use it; again restarts the challenge."

init : U64 -> Model
init = |_seed| {
    gauge_stitches: 0,
    gauge_rows: 0,
    swatch_mm: 0,
    panel_width_mm: 0,
    panel_height_mm: 0,
    repeat_rows: 0,
    row_count: 0,
    stitch_count: 0,
    quest_status: 0,
    quest_round: 0,
    quest_cycle: 0,
    quest_rows: 0,
    quest_stitches: 0,
    quest_moves_left: 0,
    quest_lives: 0,
    quest_banked: 0,
    quest_penalty: 0,
    message: help,
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| "{}"

panel : Model -> Panel.Data
panel = |model| {
    app_id,
    title,
    lines: List.concat(lines(model), [button_row]),
    message: model.message,
    ok: model.ok,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.render(panel(model), if model.quest_status == 0 {
    [
        { id: "row", action: "row", label: "Add row" },
        { id: "stitch", action: "stitch", label: "Add stitch" },
        { id: "repeat", action: "repeat", label: "Complete repeat" },
        { id: "example", action: "example", label: "Load knitting example" },
        { id: "help", action: "help", label: "How to use" },
        { id: "reset", action: "reset", label: "Reset gauge and counter" },
        { id: "challenge", action: "challenge", label: "Challenge" },
    ]
} else {
    [
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "hint", action: "hint", label: "Hint" },
        { id: "next", action: "next", label: "Next" },
        { id: "help", action: "help", label: "Help" },
        { id: "reset", action: "reset", label: "Reset" },
        { id: "row", action: "row", label: "Add row" },
        { id: "stitch", action: "stitch", label: "Add stitch" },
        { id: "increase", action: "increase", label: "Increase +5" },
        { id: "repeat", action: "repeat", label: "Complete repeat" },
    ]
})

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |words, index| Commands.arg(words, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => Commands.fail(model, "Command too long. Use at most 160 UTF-8 bytes.")
    Multiline => Commands.fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => {
        verb = arg(words, 0)
        if words == ["challenge"] or words == ["again"] {
            start_quest(model)
        } else if words == ["hint"] {
            quest_hint(model)
        } else if words == ["next"] {
            quest_next(model)
        } else if words == ["increase"] {
            if model.quest_status == 1 {
                quest_move(model, 0, 5)
            } else if model.quest_status == 0 {
                Commands.fail(model, help)
            } else {
                Commands.fail(model, quest_finished_message)
            }
        } else if words == ["row"] {
            if model.quest_status == 1 {
                quest_move(model, 1, 0)
            } else if model.quest_status == 0 {
                add_rows(model, 1)
            } else {
                Commands.fail(model, quest_finished_message)
            }
        } else if words == ["stitch"] {
            if model.quest_status == 1 {
                quest_move(model, 0, 1)
            } else if model.quest_status == 0 {
                add_stitch(model)
            } else {
                Commands.fail(model, quest_finished_message)
            }
        } else if verb == "counter" {
            set_counter(model, words)
        } else if verb == "repeat" {
            if model.quest_status == 1 {
                quest_repeat(model, words)
            } else if model.quest_status == 0 {
                complete_repeats(model, words)
            } else {
                Commands.fail(model, quest_finished_message)
            }
        } else if verb == "gauge" {
            set_gauge(model, words)
        } else {
            Commands.fail(model, help)
        }
    }
}

number : Str -> U64
number = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

positive_number : Str -> U64
positive_number = |text| Portions.amount(text, 0)

set_gauge : Model, List(Str) -> Model
set_gauge = |model, words| {
    stitches = positive_number(arg(words, 1))
    rows = positive_number(arg(words, 2))
    swatch = positive_number(arg(words, 3))
    width = positive_number(arg(words, 4))
    height = positive_number(arg(words, 5))
    if List.len(words) != 6 {
        Commands.fail(model, "Use gauge <sts> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>.")
    } else if List.any([stitches, rows, swatch, width, height], |n| n == 0 or n == Portions.invalid or n > max_count) {
        Commands.fail(model, "Use whole numbers from 1 to 999999 for each gauge and size value.")
    } else {
        {
            ..model,
            gauge_stitches: stitches,
            gauge_rows: rows,
            swatch_mm: swatch,
            panel_width_mm: width,
            panel_height_mm: height,
            message: success_message,
            ok: Bool.True,
        }
    }
}

set_counter : Model, List(Str) -> Model
set_counter = |model, words| {
    repeat = positive_number(arg(words, 1))
    if List.len(words) != 2 {
        Commands.fail(model, "Use counter <repeat-rows> to start a fresh counter.")
    } else if repeat == 0 or repeat == Portions.invalid or repeat > max_count {
        Commands.fail(model, "Repeat size must be a whole number from 1 to 999999 rows.")
    } else {
        { ..model, repeat_rows: repeat, row_count: 0, stitch_count: 0, message: success_message, ok: Bool.True }
    }
}

add_rows : Model, U64 -> Model
add_rows = |model, amount| {
    if amount == 0 or amount > max_count or model.row_count > max_count - amount {
        Commands.fail(model, "Row counter limit reached; the saved count was kept.")
    } else {
        { ..model, row_count: model.row_count + amount, message: success_message, ok: Bool.True }
    }
}

add_stitch : Model -> Model
add_stitch = |model| {
    if model.stitch_count >= max_count {
        Commands.fail(model, "Stitch counter limit reached; the saved count was kept.")
    } else {
        { ..model, stitch_count: model.stitch_count + 1, message: success_message, ok: Bool.True }
    }
}

complete_repeats : Model, List(Str) -> Model
complete_repeats = |model, words| {
    count = if List.len(words) == 1 { 1 } else { positive_number(arg(words, 1)) }
    if model.repeat_rows == 0 {
        Commands.fail(model, "Set a repeat size first with counter <repeat-rows>.")
    } else if List.len(words) > 2 or count == 0 or count == Portions.invalid or count > max_count {
        Commands.fail(model, "Use repeat or repeat <count> with a whole number from 1 to 999999.")
    } else if count > (max_count - model.row_count) / model.repeat_rows {
        Commands.fail(model, "Row counter limit reached; the saved count was kept.")
    } else {
        add_rows(model, count * model.repeat_rows)
    }
}

example : Model -> Model
example = |_model| {
    gauge = set_gauge(init(0), ["gauge", "20", "10", "100", "500", "500"])
    counter = set_counter(gauge, ["counter", "8"])
    complete_repeats(counter, ["repeat", "3"])
}

## Arcade challenge: Pattern Quest. Status 0 is inactive (the legacy app,
## byte for byte), 1 is playing, 2 is a won round, 3 is a lost round. Each
## of the 5 rounds asks for an exact row and stitch target; row, repeat,
## stitch and increase are the moves, overshooting either target costs a
## life, and running out of moves or lives loses the round. Later cycles
## (after round 5) raise both targets. Quest progress never touches the
## saved gauge or counter.
quest_finished_message = "Quest finished. Use next for the next round or challenge to restart."

quest_cycle_extra : U64, U64 -> U64
quest_cycle_extra = |cycle, per_cycle| {
    capped = if cycle > 999 { 999 } else { cycle }
    if capped <= 1 { 0 } else { (capped - 1) * per_cycle }
}

quest_target_rows : U64, U64 -> U64
quest_target_rows = |round, cycle| {
    base = if round == 1 { 8 } else if round == 2 { 14 } else if round == 3 { 21 } else if round == 4 { 30 } else { 44 }
    base + quest_cycle_extra(cycle, 4)
}

quest_target_stitches : U64, U64 -> U64
quest_target_stitches = |round, cycle| {
    base = if round == 1 { 10 } else if round == 2 { 17 } else if round == 3 { 23 } else if round == 4 { 28 } else { 37 }
    base + quest_cycle_extra(cycle, 3)
}

quest_repeat_rows : U64 -> U64
quest_repeat_rows = |round| if round == 1 { 4 } else if round == 2 { 6 } else if round == 3 { 7 } else if round == 4 { 10 } else { 11 }

quest_budget : U64, U64 -> U64
quest_budget = |round, cycle| {
    base = if round == 1 { 6 } else if round == 2 { 11 } else if round == 3 { 12 } else if round == 4 { 13 } else { 15 }
    base + quest_cycle_extra(cycle, 2)
}

quest_sat_sub : U64, U64 -> U64
quest_sat_sub = |left, right| if left > right { left - right } else { 0 }

quest_progress_points : Model -> U64
quest_progress_points = |model| model.quest_rows * 10 + model.quest_stitches * 5

quest_score : Model -> U64
quest_score = |model| if model.quest_status == 1 {
    quest_sat_sub(model.quest_banked + quest_progress_points(model), model.quest_penalty)
} else {
    model.quest_banked
}

quest_grade : Model -> Str
quest_grade = |model| if model.quest_lives == 3 and model.quest_moves_left >= 2 {
    "S"
} else if model.quest_lives == 3 or model.quest_moves_left >= 2 {
    "A"
} else if model.quest_lives == 2 {
    "B"
} else {
    "C"
}

start_quest : Model -> Model
start_quest = |model| {
    started = {
        ..model,
        quest_status: 1,
        quest_round: 1,
        quest_cycle: 1,
        quest_rows: 0,
        quest_stitches: 0,
        quest_moves_left: quest_budget(1, 1),
        quest_lives: 3,
        quest_banked: 0,
        quest_penalty: 0,
        ok: Bool.True,
    }
    {
        ..started,
        message: "Challenge started: Pattern Quest round 1 of 5. Reach exactly ${quest_target_rows(1, 1).to_str()} rows and ${quest_target_stitches(1, 1).to_str()} stitches in ${quest_budget(1, 1).to_str()} moves. Overshooting costs a life; hint costs 25 points.",
    }
}

quest_move : Model, U64, U64 -> Model
quest_move = |model, delta_rows, delta_stitches| {
    target_rows = quest_target_rows(model.quest_round, model.quest_cycle)
    target_stitches = quest_target_stitches(model.quest_round, model.quest_cycle)
    new_rows = model.quest_rows + delta_rows
    new_stitches = model.quest_stitches + delta_stitches
    if new_rows > target_rows or new_stitches > target_stitches {
        lives = if model.quest_lives > 0 { model.quest_lives - 1 } else { 0 }
        hurt = { ..model, quest_lives: lives }
        if lives == 0 {
            Commands.fail({ ..hurt, quest_status: 3 }, "Too far! That overshoots the pattern and costs your last life. QUEST FAILED. Banked score kept: ${model.quest_banked.to_str()}. Use next for the next round or challenge to restart.")
        } else {
            Commands.fail(hurt, "Too far! That would overshoot the pattern, so the move is frogged and a life is lost. Lives left: ${lives.to_str()}.")
        }
    } else {
        moves = if model.quest_moves_left > 0 { model.quest_moves_left - 1 } else { 0 }
        moved = { ..model, quest_rows: new_rows, quest_stitches: new_stitches, quest_moves_left: moves }
        if new_rows == target_rows and new_stitches == target_stitches {
            award = quest_sat_sub(quest_progress_points(moved) + moves * 25 + model.quest_lives * 50, model.quest_penalty)
            banked = if model.quest_banked + award > max_count { max_count } else { model.quest_banked + award }
            won = { ..moved, quest_status: 2, quest_banked: banked, quest_penalty: 0, ok: Bool.True }
            {
                ..won,
                message: "QUEST COMPLETE! Round ${model.quest_round.to_str()} cleared. Grade ${quest_grade(won)}. Banked score: ${banked.to_str()}. Use next for a harder round.",
            }
        } else if moves == 0 {
            Commands.fail({ ..moved, quest_status: 3 }, "Out of moves! QUEST FAILED. Banked score kept: ${model.quest_banked.to_str()}. Use next for the next round or challenge to restart.")
        } else {
            {
                ..moved,
                ok: Bool.True,
                message: "Quest: ${new_rows.to_str()}/${target_rows.to_str()} rows, ${new_stitches.to_str()}/${target_stitches.to_str()} stitches. Moves left: ${moves.to_str()}. Score: ${quest_score(moved).to_str()}.",
            }
        }
    }
}

quest_repeat : Model, List(Str) -> Model
quest_repeat = |model, words| {
    count = if List.len(words) == 1 { 1 } else { positive_number(arg(words, 1)) }
    if List.len(words) > 2 or count == 0 or count == Portions.invalid or count > max_count {
        Commands.fail(model, "Use repeat or repeat <count> with a whole number from 1 to 999999.")
    } else {
        quest_move(model, count * quest_repeat_rows(model.quest_round), 0)
    }
}

quest_hint : Model -> Model
quest_hint = |model| {
    if model.quest_status == 1 {
        penalty = if model.quest_penalty + 25 > 9999 { 9999 } else { model.quest_penalty + 25 }
        hinted = { ..model, quest_penalty: penalty, ok: Bool.True }
        rows_left = quest_target_rows(model.quest_round, model.quest_cycle) - model.quest_rows
        stitches_left = quest_target_stitches(model.quest_round, model.quest_cycle) - model.quest_stitches
        suggestion = if rows_left >= quest_repeat_rows(model.quest_round) {
            "repeat"
        } else if rows_left > 0 {
            "row"
        } else if stitches_left >= 5 {
            "increase"
        } else {
            "stitch"
        }
        {
            ..hinted,
            message: "Hint (-25): ${rows_left.to_str()} rows and ${stitches_left.to_str()} stitches to go. Try ${suggestion}. Score: ${quest_score(hinted).to_str()}.",
        }
    } else if model.quest_status == 0 {
        Commands.fail(model, "No challenge is running. Use challenge to start Pattern Quest.")
    } else {
        Commands.fail(model, quest_finished_message)
    }
}

quest_next : Model -> Model
quest_next = |model| {
    if model.quest_status == 2 or model.quest_status == 3 {
        round = if model.quest_round >= 5 { 1 } else { model.quest_round + 1 }
        cycle = if model.quest_round >= 5 and model.quest_cycle < 999 { model.quest_cycle + 1 } else { model.quest_cycle }
        advanced = {
            ..model,
            quest_status: 1,
            quest_round: round,
            quest_cycle: cycle,
            quest_rows: 0,
            quest_stitches: 0,
            quest_moves_left: quest_budget(round, cycle),
            quest_lives: 3,
            quest_penalty: 0,
            ok: Bool.True,
        }
        {
            ..advanced,
            message: "Round ${round.to_str()} of 5 (cycle ${cycle.to_str()}): reach exactly ${quest_target_rows(round, cycle).to_str()} rows and ${quest_target_stitches(round, cycle).to_str()} stitches in ${quest_budget(round, cycle).to_str()} moves. Banked score: ${model.quest_banked.to_str()}.",
        }
    } else if model.quest_status == 1 {
        Commands.fail(model, "Finish round ${model.quest_round.to_str()} first: reach exactly ${quest_target_rows(model.quest_round, model.quest_cycle).to_str()} rows and ${quest_target_stitches(model.quest_round, model.quest_cycle).to_str()} stitches, or run out of moves or lives.")
    } else {
        Commands.fail(model, "No challenge is running. Use challenge to start Pattern Quest.")
    }
}

quest_lines : Model -> List(Str)
quest_lines = |model| {
    if model.quest_status == 0 {
        []
    } else {
        target_rows = quest_target_rows(model.quest_round, model.quest_cycle)
        target_stitches = quest_target_stitches(model.quest_round, model.quest_cycle)
        extra = if model.quest_status == 2 {
            ["QUEST COMPLETE! Round ${model.quest_round.to_str()} cleared. Grade ${quest_grade(model)}. Banked score: ${model.quest_banked.to_str()}. Use next for a harder round."]
        } else if model.quest_status == 3 {
            ["QUEST FAILED. Banked score kept: ${model.quest_banked.to_str()}. Use next for the next round or challenge to restart."]
        } else if model.quest_lives == 1 or model.quest_moves_left <= 2 {
            ["DANGER: ${model.quest_lives.to_str()} ${noun(model.quest_lives, "life", "lives")} and ${model.quest_moves_left.to_str()} moves left - one mistake could end the quest!"]
        } else {
            []
        }
        List.concat([
            "Challenge round ${model.quest_round.to_str()} of 5 (cycle ${model.quest_cycle.to_str()}): reach exactly ${target_rows.to_str()} rows and ${target_stitches.to_str()} stitches.",
            "Quest progress: ${model.quest_rows.to_str()}/${target_rows.to_str()} rows, ${model.quest_stitches.to_str()}/${target_stitches.to_str()} stitches. Moves left: ${model.quest_moves_left.to_str()}. Lives: ${model.quest_lives.to_str()}. Score: ${quest_score(model).to_str()}.",
            "Quest moves: row (+1 row), repeat (+${quest_repeat_rows(model.quest_round).to_str()} rows), stitch (+1 stitch), increase (+5 stitches). Overshooting costs a life.",
        ], extra)
    }
}

round_ratio : U64, U64, U64 -> U64
round_ratio = |count, target, swatch| (count * target + swatch / 2) / swatch

noun : U64, Str, Str -> Str
noun = |count, singular, plural| if count == 1 { singular } else { plural }

lines : Model -> List(Str)
lines = |model| {
    gauge = if model.gauge_stitches == 0 {
        []
    } else {
        stitches = round_ratio(model.gauge_stitches, model.panel_width_mm, model.swatch_mm)
        rows = round_ratio(model.gauge_rows, model.panel_height_mm, model.swatch_mm)
        [
            "Saved gauge: ${model.gauge_stitches.to_str()} ${noun(model.gauge_stitches, "stitch", "stitches")} and ${model.gauge_rows.to_str()} ${noun(model.gauge_rows, "row", "rows")} per ${model.swatch_mm.to_str()} mm swatch.",
            "Panel target: ${model.panel_width_mm.to_str()} by ${model.panel_height_mm.to_str()} mm needs ${stitches.to_str()} ${noun(stitches, "stitch", "stitches")} across and ${rows.to_str()} ${noun(rows, "row", "rows")} high.",
        ]
    }
    counter = if model.repeat_rows == 0 and model.row_count == 0 and model.stitch_count == 0 {
        []
    } else if model.repeat_rows == 0 {
        [
            "Saved counter: row ${model.row_count.to_str()}, stitches ${model.stitch_count.to_str()}.",
            "Set counter <repeat-rows> to turn on repeat reminders.",
        ]
    } else {
        completed = model.row_count / model.repeat_rows
        partial = model.row_count % model.repeat_rows
        reminder = if model.row_count > 0 and partial == 0 {
            "Repeat ${completed.to_str()} complete at row ${model.row_count.to_str()}."
        } else {
            "Repeat progress: ${completed.to_str()} complete, ${partial.to_str()} of ${model.repeat_rows.to_str()} rows to the next reminder."
        }
        [
            "Saved counter: row ${model.row_count.to_str()}, stitches ${model.stitch_count.to_str()}.",
            "Repeat reminder every ${model.repeat_rows.to_str()} rows. ${reminder}",
        ]
    }
    List.concat(List.concat(gauge, counter), quest_lines(model))
}

snapshot : Model -> Str
snapshot = |model| {
    if model.quest_status == 0 and model.gauge_stitches == 0 and model.repeat_rows == 0 and model.row_count == 0 and model.stitch_count == 0 {
        ""
    } else if model.quest_status == 0 {
        "state ${model.gauge_stitches.to_str()} ${model.gauge_rows.to_str()} ${model.swatch_mm.to_str()} ${model.panel_width_mm.to_str()} ${model.panel_height_mm.to_str()} ${model.repeat_rows.to_str()} ${model.row_count.to_str()} ${model.stitch_count.to_str()}"
    } else {
        "state ${model.gauge_stitches.to_str()} ${model.gauge_rows.to_str()} ${model.swatch_mm.to_str()} ${model.panel_width_mm.to_str()} ${model.panel_height_mm.to_str()} ${model.repeat_rows.to_str()} ${model.row_count.to_str()} ${model.stitch_count.to_str()} quest ${model.quest_status.to_str()} ${model.quest_round.to_str()} ${model.quest_cycle.to_str()} ${model.quest_rows.to_str()} ${model.quest_stitches.to_str()} ${model.quest_moves_left.to_str()} ${model.quest_lives.to_str()} ${model.quest_banked.to_str()} ${model.quest_penalty.to_str()}"
    }
}

valid_state : Model -> Bool
valid_state = |model| {
    gauge_is_empty = model.gauge_stitches == 0
        and model.gauge_rows == 0
        and model.swatch_mm == 0
        and model.panel_width_mm == 0
        and model.panel_height_mm == 0
    gauge_is_full = model.gauge_stitches > 0
        and model.gauge_stitches <= max_count
        and model.gauge_rows > 0
        and model.gauge_rows <= max_count
        and model.swatch_mm > 0
        and model.swatch_mm <= max_count
        and model.panel_width_mm > 0
        and model.panel_width_mm <= max_count
        and model.panel_height_mm > 0
        and model.panel_height_mm <= max_count
    (gauge_is_empty or gauge_is_full)
        and model.repeat_rows <= max_count
        and model.row_count <= max_count
        and model.stitch_count <= max_count
}

valid_quest : Model -> Bool
valid_quest = |model| {
    if model.quest_status == 0 {
        model.quest_round == 0
            and model.quest_cycle == 0
            and model.quest_rows == 0
            and model.quest_stitches == 0
            and model.quest_moves_left == 0
            and model.quest_lives == 0
            and model.quest_banked == 0
            and model.quest_penalty == 0
    } else {
        target_rows = quest_target_rows(model.quest_round, model.quest_cycle)
        target_stitches = quest_target_stitches(model.quest_round, model.quest_cycle)
        exact = model.quest_rows == target_rows and model.quest_stitches == target_stitches
        common = model.quest_status <= 3
            and model.quest_round >= 1
            and model.quest_round <= 5
            and model.quest_cycle >= 1
            and model.quest_cycle <= 999
            and model.quest_rows <= target_rows
            and model.quest_stitches <= target_stitches
            and model.quest_moves_left <= quest_budget(model.quest_round, model.quest_cycle)
            and model.quest_lives <= 3
            and model.quest_banked <= max_count
            and model.quest_penalty <= 9999
        common and (if model.quest_status == 1 {
            model.quest_lives >= 1 and model.quest_moves_left >= 1 and !exact
        } else if model.quest_status == 2 {
            model.quest_lives >= 1 and exact and model.quest_penalty == 0
        } else {
            (model.quest_lives == 0 or model.quest_moves_left == 0) and !exact
        })
    }
}

restore : Str -> Model
restore = |text| {
    match Commands.read(text, 160) {
        Submit(words) => {
            has_quest = List.len(words) == 19 and arg(words, 9) == "quest"
            state = {
                gauge_stitches: number(arg(words, 1)),
                gauge_rows: number(arg(words, 2)),
                swatch_mm: number(arg(words, 3)),
                panel_width_mm: number(arg(words, 4)),
                panel_height_mm: number(arg(words, 5)),
                repeat_rows: number(arg(words, 6)),
                row_count: number(arg(words, 7)),
                stitch_count: number(arg(words, 8)),
                quest_status: if has_quest { number(arg(words, 10)) } else { 0 },
                quest_round: if has_quest { number(arg(words, 11)) } else { 0 },
                quest_cycle: if has_quest { number(arg(words, 12)) } else { 0 },
                quest_rows: if has_quest { number(arg(words, 13)) } else { 0 },
                quest_stitches: if has_quest { number(arg(words, 14)) } else { 0 },
                quest_moves_left: if has_quest { number(arg(words, 15)) } else { 0 },
                quest_lives: if has_quest { number(arg(words, 16)) } else { 0 },
                quest_banked: if has_quest { number(arg(words, 17)) } else { 0 },
                quest_penalty: if has_quest { number(arg(words, 18)) } else { 0 },
                message: success_message,
                ok: Bool.True,
            }
            if (List.len(words) == 9 or has_quest) and arg(words, 0) == "state" and valid_state(state) and valid_quest(state) and snapshot(state) == text {
                state
            } else {
                init(0)
            }
        }
        _ => init(0)
    }
}

## Oracle: a 20-stitch/10-row swatch over 100 mm scales to 100 stitches
## and 50 rows on a 500 mm panel. Exact integer rounding is half up.
gauge_fixture = update(init(0), 1, "gauge 20 10 100 500 500")
expect lines(gauge_fixture) == [
    "Saved gauge: 20 stitches and 10 rows per 100 mm swatch.",
    "Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high.",
]
expect lines(update(init(0), 1, "gauge 1 1 1 1 1")) == [
    "Saved gauge: 1 stitch and 1 row per 1 mm swatch.",
    "Panel target: 1 by 1 mm needs 1 stitch across and 1 row high.",
]
expect lines(update(init(0), 1, "gauge 999999 999999 999999 999999 999999")) == [
    "Saved gauge: 999999 stitches and 999999 rows per 999999 mm swatch.",
    "Panel target: 999999 by 999999 mm needs 999999 stitches across and 999999 rows high.",
]

## Oracle: three 8-row repeats complete at row 24, with the reminder saved.
counter_fixture = update(update(gauge_fixture, 1, "counter 8"), 1, "repeat 3")
expect snapshot(counter_fixture) == "state 20 10 100 500 500 8 24 0"
expect List.any(lines(counter_fixture), |line| Str.contains(line, "Repeat 3 complete at row 24"))
expect lines(update(update(gauge_fixture, 1, "counter 8"), 1, "repeat")) == [
    "Saved gauge: 20 stitches and 10 rows per 100 mm swatch.",
    "Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high.",
    "Saved counter: row 8, stitches 0.",
    "Repeat reminder every 8 rows. Repeat 1 complete at row 8.",
]

## Oracle: the browser actions and both compiled adapter records use the same core.
fixture = example(init(0))
expect snapshot(fixture) == "state 20 10 100 500 500 8 24 0"
expect restore(snapshot(fixture)) == fixture
expect view(restore(snapshot(fixture))) == view(fixture)
expect Str.contains(view(fixture), "100 stitches across")
expect Str.contains(stdio_view(fixture), "100 stitches across")
expect Str.contains(records(fixture), "Repeat 3 complete at row 24")

## Oracle: malformed and boundary inputs leave the last saved work intact.
expect !update(init(0), 1, "").ok
expect !update(init(0), 1, "gauge").ok
expect !update(init(0), 1, "gauge 20 10 0 500 500").ok
expect !update(init(0), 1, "gauge 20 10 100 0 500").ok
expect !update(init(0), 1, "gauge 20 10 100 500 1000000").ok
expect !update(init(0), 1, "counter 0").ok
expect !update(init(0), 1, "counter 1000000").ok
expect !update(init(0), 1, "repeat 0").ok
expect !update(init(0), 1, "repeat nope").ok
expect !update(init(0), 1, "counter 8 extra").ok
expect !update(init(0), 1, "row extra").ok
expect !update(init(0), 1, "stitch extra").ok
rejected_gauge = update(counter_fixture, 1, "gauge bad 10 100 500 500")
expect !rejected_gauge.ok and snapshot(rejected_gauge) == snapshot(counter_fixture)
expect !update(counter_fixture, 1, "gauge 20 10 100 500 500\nrow").ok
expect snapshot(update(counter_fixture, 1, "gauge 20 10 100 500 500\nrow")) == snapshot(counter_fixture)
expect !add_rows({ ..counter_fixture, row_count: max_count }, 1).ok
expect !complete_repeats({ ..counter_fixture, row_count: max_count - 3 }, ["repeat", "1"]).ok

## Oracle: the persisted session restores identical visible results and valid resets clear it.
expect snapshot(restore(snapshot(counter_fixture))) == snapshot(counter_fixture)
expect view(restore(snapshot(counter_fixture))) == view(counter_fixture)
expect snapshot(update(counter_fixture, 1, "reset")) == ""
expect restore("example") == init(0)
expect restore("state 20 10 100 500 500 8 024 0") == init(0)

## Oracle: Pattern Quest round 1 asks for exactly 8 rows and 10 stitches in
## 6 moves (repeat is +4 rows, increase is +5 stitches), 3 lives, score 0.
quest_start = update(init(0), 1, "challenge")
expect lines(quest_start) == [
    "Challenge round 1 of 5 (cycle 1): reach exactly 8 rows and 10 stitches.",
    "Quest progress: 0/8 rows, 0/10 stitches. Moves left: 6. Lives: 3. Score: 0.",
    "Quest moves: row (+1 row), repeat (+4 rows), stitch (+1 stitch), increase (+5 stitches). Overshooting costs a life.",
]
expect snapshot(quest_start) == "state 0 0 0 0 0 0 0 0 quest 1 1 1 0 0 6 3 0 0"
expect Str.contains(view(quest_start), "Challenge")
expect Str.contains(view(quest_start), "Hint")
expect Str.contains(view(quest_start), "Next")
expect Str.contains(view(quest_start), "Increase +5")
expect Str.contains(records(quest_start), "reach exactly 8 rows and 10 stitches")

## Oracle: correct moves score 10 per row and 5 per stitch, spend one move
## each, and never touch the saved counter.
quest_after_repeat = update(quest_start, 1, "repeat")
expect quest_after_repeat.ok and quest_after_repeat.quest_rows == 4 and quest_after_repeat.quest_moves_left == 5 and quest_after_repeat.row_count == 0
expect List.any(lines(quest_after_repeat), |line| Str.contains(line, "Quest progress: 4/8 rows, 0/10 stitches. Moves left: 5. Lives: 3. Score: 40."))
quest_mid = update(quest_after_repeat, 1, "increase")
expect quest_mid.quest_stitches == 5 and quest_mid.quest_moves_left == 4
expect List.any(lines(quest_mid), |line| Str.contains(line, "Score: 65."))
expect update(quest_start, 1, "repeat 2").quest_rows == 8
expect update(quest_start, 1, "repeat 3").quest_lives == 2

## Oracle: a hint costs 25 points (floored at a score of 0) and names the
## remaining work plus a suggested move.
quest_hinted = update(quest_after_repeat, 1, "hint")
expect quest_hinted.quest_penalty == 25
expect Str.contains(quest_hinted.message, "Hint (-25): 4 rows and 10 stitches to go. Try repeat. Score: 15.")
expect List.any(lines(update(quest_start, 1, "hint")), |line| Str.contains(line, "Score: 0."))

## Oracle: overshooting frogs the move and costs a life each time; at one
## life the DANGER line shows, and the third overshoot loses the round.
quest_rows_done = update(quest_after_repeat, 1, "repeat")
quest_overshoot = update(quest_rows_done, 1, "row")
expect !quest_overshoot.ok and quest_overshoot.quest_rows == 8 and quest_overshoot.quest_moves_left == 4 and quest_overshoot.quest_lives == 2
quest_one_life = update(quest_overshoot, 1, "row")
expect quest_one_life.quest_lives == 1
expect List.any(lines(quest_one_life), |line| Str.contains(line, "DANGER: 1 life and 4 moves left"))
quest_frogged_out = update(quest_one_life, 1, "row")
expect quest_frogged_out.quest_status == 3 and quest_frogged_out.quest_lives == 0
expect List.any(lines(quest_frogged_out), |line| Str.contains(line, "QUEST FAILED. Banked score kept: 0."))
expect update(quest_frogged_out, 1, "next").quest_round == 2

## Oracle: spending the whole move budget short of the target also loses;
## two moves left already raises DANGER.
quest_danger = update(update(update(update(quest_start, 1, "row"), 1, "row"), 1, "row"), 1, "row")
expect quest_danger.quest_rows == 4 and quest_danger.quest_moves_left == 2
expect List.any(lines(quest_danger), |line| Str.contains(line, "DANGER: 3 lives and 2 moves left"))
quest_out_of_moves = update(update(quest_danger, 1, "row"), 1, "row")
expect quest_out_of_moves.quest_status == 3 and quest_out_of_moves.quest_moves_left == 0
expect List.any(lines(quest_out_of_moves), |line| Str.contains(line, "QUEST FAILED."))
expect update(quest_out_of_moves, 1, "next").quest_round == 2

## Oracle: the clean win (repeat, repeat, increase, increase) banks
## 130 progress + 2 moves x 25 + 3 lives x 50 = 330, grade S; winning after
## one overshoot banks 130 + 50 + 2 x 50 = 280, grade A.
quest_win = update(update(quest_rows_done, 1, "increase"), 1, "increase")
expect quest_win.ok and quest_win.quest_status == 2 and quest_win.quest_banked == 330 and quest_win.quest_moves_left == 2
expect List.any(lines(quest_win), |line| Str.contains(line, "QUEST COMPLETE! Round 1 cleared. Grade S. Banked score: 330."))
expect snapshot(quest_win) == "state 0 0 0 0 0 0 0 0 quest 2 1 1 8 10 2 3 330 0"
quest_scrappy_win = update(update(quest_overshoot, 1, "increase"), 1, "increase")
expect quest_scrappy_win.quest_banked == 280
expect List.any(lines(quest_scrappy_win), |line| Str.contains(line, "Grade A. Banked score: 280."))
expect !update(quest_win, 1, "row").ok

## Oracle: next after a win starts the harder round 2 (14 rows, 17 stitches,
## 11 moves) with the banked score carried into the live score.
quest_round_two = update(quest_win, 1, "next")
expect List.any(lines(quest_round_two), |line| Str.contains(line, "Challenge round 2 of 5 (cycle 1): reach exactly 14 rows and 17 stitches."))
expect List.any(lines(quest_round_two), |line| Str.contains(line, "Quest progress: 0/14 rows, 0/17 stitches. Moves left: 11. Lives: 3. Score: 330."))
expect snapshot(quest_round_two) == "state 0 0 0 0 0 0 0 0 quest 1 2 1 0 0 11 3 330 0"
expect !update(quest_start, 1, "next").ok
expect !update(init(0), 1, "hint").ok
expect !update(init(0), 1, "next").ok

## Oracle: clearing round 5 wraps to a harder cycle 2 (round 1 targets
## grow by 4 rows and 3 stitches, budget by 2), banked score kept.
quest_cycle_two = update(restore("state 0 0 0 0 0 0 0 0 quest 2 5 1 44 37 2 3 1000 0"), 1, "next")
expect quest_cycle_two.quest_round == 1 and quest_cycle_two.quest_cycle == 2 and quest_cycle_two.quest_moves_left == 8 and quest_cycle_two.quest_banked == 1000
expect List.any(lines(quest_cycle_two), |line| Str.contains(line, "Challenge round 1 of 5 (cycle 2): reach exactly 12 rows and 13 stitches."))

## Oracle: quest snapshots round-trip mid-round and alongside a saved gauge
## and counter, which quest moves leave untouched; malformed quest state
## restores to a fresh app.
expect snapshot(quest_mid) == "state 0 0 0 0 0 0 0 0 quest 1 1 1 4 5 4 3 0 0"
expect snapshot(restore(snapshot(quest_mid))) == snapshot(quest_mid)
expect lines(restore(snapshot(quest_mid))) == lines(quest_mid)
quest_on_counter = update(counter_fixture, 1, "challenge")
expect snapshot(quest_on_counter) == "state 20 10 100 500 500 8 24 0 quest 1 1 1 0 0 6 3 0 0"
expect update(quest_on_counter, 1, "row").row_count == 24
expect restore("state 0 0 0 0 0 0 0 0 quest 1 9 1 0 0 6 3 0 0") == init(0)
expect restore("state 0 0 0 0 0 0 0 0 quest 0 0 0 0 0 0 0 0 0") == init(0)
expect snapshot(update(quest_start, 1, "reset")) == ""

## Oracle: with no challenge running the legacy app is unchanged - empty
## snapshot and lines when fresh, the exact legacy snapshot after help, and
## the original buttons plus the additive Challenge button.
expect snapshot(init(0)) == ""
expect lines(init(0)) == []
expect snapshot(update(counter_fixture, 1, "help")) == "state 20 10 100 500 500 8 24 0"
expect Str.contains(view(fixture), "Add row")
expect Str.contains(view(fixture), "Challenge")

## Oracle: the declared button row (65 columns) shows in the view with and
## without a challenge running, again restarts the quest at round 1 with
## the banked score cleared, and every button word is accepted as a
## command in the state where it applies.
expect Str.contains(view(init(0)), "[Challenge] [Row] [Stitch] [Hint] [Next] [Example] [Help] [Reset]")
expect Str.contains(view(quest_start), "[Challenge] [Row] [Stitch] [Hint] [Next] [Example] [Help] [Reset]")
expect update(quest_round_two, 1, "again").quest_round == 1 and snapshot(update(quest_round_two, 1, "again")) == snapshot(quest_start)
expect update(init(0), 1, "challenge").ok
expect update(init(0), 1, "row").ok
expect update(init(0), 1, "stitch").ok
expect update(quest_start, 1, "hint").ok
expect update(quest_win, 1, "next").ok
expect update(init(0), 1, "example").ok
expect update(init(0), 1, "help").ok
expect update(quest_start, 1, "reset").ok
