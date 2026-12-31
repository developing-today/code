import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import lib.RocText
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
## Button labels are the exact commands the parser accepts, so the
## default-controls deck, the text box and the terminal all drive the
## same commands. The deck is state-aware: only commands that do
## something in the current state are offered (no dead play/next
## mid-job, no dead answer/hint while idle). Panel.with_actions
## already adds example/reset, so reset is not duplicated here.
layout = |model, _w, _h| Panel.with_actions(panel(model), "example", actions_for(model))

actions_for : Model -> List({ id : Str, action : Str, label : Str })
actions_for = |model| if model.game_status == 1 {
    [
        { id: "plus", action: "+", label: "+" },
        { id: "plus10", action: "++", label: "++" },
        { id: "plus100", action: "+++", label: "+++" },
        { id: "minus", action: "-", label: "-" },
        { id: "minus10", action: "--", label: "--" },
        { id: "minus100", action: "---", label: "---" },
        { id: "answer", action: "answer", label: "answer" },
        { id: "hint", action: "hint", label: "hint" },
        { id: "undo", action: "undo", label: "undo" },
        { id: "quit", action: "quit", label: "quit" },
    ]
} else if model.game_status == 0 {
    [{ id: "play", action: "play", label: "play" }]
} else {
    [
        { id: "next", action: "next", label: "next" },
        { id: "quit", action: "quit", label: "quit" },
    ]
}

stdio_view : Model -> Str
stdio_view = |model| ascii_view(model)

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    word = lower_str(Str.trim(raw))
    if Str.count_utf8_bytes(raw) <= 160 and word == "reset" {
        handle_reset(model)
    } else if Str.count_utf8_bytes(raw) <= 160 and word == "example" {
        example(model)
    } else if Str.count_utf8_bytes(raw) <= 160 and (word == "help" or word == "?") {
        { ..model, ok: Bool.True, extra_lines: [], message: "${help} ${game_help} ${workspace_help}" }
    } else {
        Commands.dispatch_rows(model, raw, 160, "${help} ${game_help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })
    }
}

## ASCII lower-casing for command words; preset names keep their case.
lower_str : Str -> Str
lower_str = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => text
    }
}

## The command word (and a subcommand word where one exists) is
## case-insensitive: PLAY, Answer 16 and TILE ... all work.
normalize_words : List(Str) -> List(Str)
normalize_words = |words| match List.first(words) {
    Err(_) => words
    Ok(first) => {
        head = lower_str(first)
        rest = List.drop_first(words, 1)
        if head == "preset" or head == "sample" or head == "export" or head == "history" or head == "pin" {
            match List.first(rest) {
                Err(_) => [head]
                Ok(second) => List.concat([head, lower_str(second)], List.drop_first(rest, 1))
            }
        } else {
            List.prepend(rest, head)
        }
    }
}

game_reject : Model, Str -> Model
game_reject = |model, message| { ..model, ok: Bool.False, extra_lines: [], message }

## Reset during or after a campaign clears only the campaign; the
## calculator result and workspace survive, and the seed advances so
## the next campaign has fresh job sizes (no reset-farming the same
## jobs). Idle reset is the legacy full clear, except the seed (the
## campaign setup) is preserved rather than rewound to classic jobs.
handle_reset : Model -> Model
handle_reset = |model| if model.game_status == 0 {
    init(model.game_seed)
} else {
    cleared = clear_game(model)
    { ..cleared, ok: Bool.True, message: "Campaign cleared; your calculator result and workspace are kept and the next campaign gets fresh job sizes. Type play to start again." }
}

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

signed_u64 : U64, U64 -> Str
signed_u64 = |a, b| if a >= b { "+${(a - b).to_str()}" } else { "-${(b - a).to_str()}" }

signed_hundredths : U64, U64 -> Str
signed_hundredths = |a, b| if a >= b { "+${hundredths(a - b)}" } else { "-${hundredths(b - a)}" }

TileSpec : {
    length_m : U64,
    width_m : U64,
    tile_cm : U64,
    waste : U64,
    joint_mm : U64,
    depth_mm : U64,
    per_box : U64,
}

Model : {
    length_m : U64,
    width_m : U64,
    tile_cm : U64,
    waste : U64,
    joint_mm : U64,
    depth_mm : U64,
    per_box : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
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
    game_seed : U64,
}

title = "Tile & Grout Calculator"
app_id = "tile-grout-calc"
help = "Enter floor length and width in metres, tile size in centimetres, waste percent, joint width and depth in millimetres and tiles per box. Try tile 3 4 30 10 3 10 12"
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare, undo, redo, export csv|md|json|graph."
game_help = "Challenge: play the 8-job arcade campaign for a grade S-F (answer <n> or a bare number, +/++/+++ and -/--/--- set your pick then answer commits it, hint, undo, score, next, quit). Job sizes are shuffled by seed and change every campaign."

builtin_samples : List({ name : Str, cmd : Str, note : Str })
builtin_samples = [
    { name: "bath", cmd: "tile 2.5 2 20 10 3 8 25", note: "Small bathroom, 20 cm ceramic" },
    { name: "kitchen", cmd: "tile 4 3 30 10 3 10 12", note: "Kitchen floor, 30 cm porcelain" },
    { name: "hall", cmd: "tile 6 1.5 60 15 2 10 4", note: "Hallway, 60 cm rectified" },
    { name: "patio", cmd: "tile 5 4 45 10 5 12 6", note: "Outdoor patio, 45 cm wide joint" },
]

## The host seed picks the campaign's job sizes (seed 0 is the classic
## hand-checked set); it is kept modulo 100000 so variant arithmetic
## stays small, and it advances after every campaign so replays,
## quits and resets never deal the same jobs twice in a row.
init : U64 -> Model
init = |seed| {
    length_m: 0,
    width_m: 0,
    tile_cm: 0,
    waste: 0,
    joint_mm: 0,
    depth_mm: 0,
    per_box: 0,
    message: "${help} Type play for the 8-job challenge.",
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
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
    game_seed: seed % 100000,
}

example : Model -> Model
example = |model| apply(model, ["tile", "3", "4", "30", "10", "3", "10", "12"])

## Game commands route first. Mid-job the calculator (and workspace) is
## paused so a stale result can never answer a job; after a win or loss,
## using the calculator clears the campaign. `undo` restores only
## the pick while a campaign exists, else it is the workspace undo.
dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, raw_words| {
    words = normalize_words(raw_words)
    match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { game_reject(model, "DANGER: type enter on its own to commit your pick.") }
    "go" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { game_reject(model, "DANGER: type go on its own to commit your pick.") }
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, words, 1, Bool.True)
    "++" => adjust_pick(model, words, 10, Bool.True)
    "+++" => adjust_pick(model, words, 100, Bool.True)
    "up" => adjust_pick(model, words, 1, Bool.True)
    "right" => adjust_pick(model, words, 1, Bool.True)
    "more" => adjust_pick(model, words, 1, Bool.True)
    "w" => adjust_pick(model, words, 1, Bool.True)
    "d" => adjust_pick(model, words, 1, Bool.True)
    "-" => adjust_pick(model, words, 1, Bool.False)
    "--" => adjust_pick(model, words, 10, Bool.False)
    "---" => adjust_pick(model, words, 100, Bool.False)
    "down" => adjust_pick(model, words, 1, Bool.False)
    "left" => adjust_pick(model, words, 1, Bool.False)
    "less" => adjust_pick(model, words, 1, Bool.False)
    "s" => adjust_pick(model, words, 1, Bool.False)
    "a" => adjust_pick(model, words, 1, Bool.False)
    "score" => handle_score(model, words)
    "quit" => quit_game(model, words)
    "stop" => quit_game(model, words)
    "undo" => handle_undo_route(model, words)
    "example" => if List.len(words) == 1 { example(model) } else { game_reject(model, "DANGER: type example on its own; extra words were not run.") }
    "reset" => if List.len(words) == 1 { handle_reset(model) } else { game_reject(model, "DANGER: type reset on its own; nothing was cleared.") }
    "help" => if List.len(words) == 1 { { ..model, ok: Bool.True, extra_lines: [], message: "${help} ${game_help} ${workspace_help}" } } else { game_reject(model, "DANGER: type help on its own.") }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) != Portions.invalid {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        dispatch_calc(model, words)
    } else {
        dispatch_calc(clear_game(model), words)
    }
    }
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: the calculator is paused during job ${model.game_level.to_str()}/8 - answer the exact count, hint, undo, quit, or reset first; nothing was run." }

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) != 1 {
        game_reject(model, "DANGER: type undo on its own; nothing was undone.")
    } else if model.game_status != 0 and model.has_prev {
        game_undo(model)
    } else if model.game_status != 0 {
        game_reject(model, "DANGER: nothing to undo - that move is settled. Type next to play again or quit to leave.")
    } else {
        dispatch_calc(model, words)
    }
}

handle_score : Model, List(Str) -> Model
handle_score = |model, words| if List.len(words) != 1 {
    game_reject(model, "DANGER: type score on its own.")
} else if model.game_status == 0 {
    { ..model, ok: Bool.True, extra_lines: [], message: "No campaign yet. GOAL: clear 8 jobs for a grade S-F. Type play to start." }
} else if model.game_status == 1 {
    { ..model, ok: Bool.True, extra_lines: [], message: "${Campaign.score_text(model)} GOAL: exact count on job ${model.game_level.to_str()}/8; DANGER: ${model.game_lives.to_str()} lives, ${model.game_tries.to_str()} tries left." }
} else {
    { ..model, ok: Bool.True, extra_lines: [], message: "${Campaign.score_text(model)} Grade: ${grade_for(model)}. Type next for fresh job sizes." }
}

dispatch_calc : Model, List(Str) -> Model
dispatch_calc = |model, words| match Commands.arg(words, 0) {
    "samples" => handle_samples(model, words)
    "sample" => handle_sample(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => apply(model, words)
}

parse_tile : List(Str) -> Try(TileSpec, Str)
parse_tile = |words| {
    length_m = Portions.amount(Commands.arg(words, 1), 2)
    width_m = Portions.amount(Commands.arg(words, 2), 2)
    tile_cm = Portions.amount(Commands.arg(words, 3), 0)
    waste = Portions.amount(Commands.arg(words, 4), 0)
    joint_mm = Portions.amount(Commands.arg(words, 5), 0)
    depth_mm = Portions.amount(Commands.arg(words, 6), 0)
    per_box = Portions.amount(Commands.arg(words, 7), 0)
    if Commands.arg(words, 0) != "tile" or List.len(words) != 8 {
        Err(help)
    } else if length_m == 0 or length_m == Portions.invalid or length_m > 9999 or width_m == 0 or width_m == Portions.invalid or width_m > 9999 {
        Err("Enter each floor side from 0.01 to 99.99 metres.")
    } else if tile_cm == 0 or tile_cm == Portions.invalid or tile_cm > 200 {
        Err("Enter a square tile size from 1 to 200 centimetres.")
    } else if waste == Portions.invalid or waste > 100 {
        Err("Choose a whole waste percentage from 0 to 100.")
    } else if joint_mm == 0 or joint_mm == Portions.invalid or joint_mm > 50 {
        Err("Enter a joint width from 1 to 50 millimetres.")
    } else if depth_mm == 0 or depth_mm == Portions.invalid or depth_mm > 100 {
        Err("Enter a joint depth from 1 to 100 millimetres.")
    } else if per_box == 0 or per_box == Portions.invalid or per_box > 999 {
        Err("Enter from 1 to 999 tiles per box.")
    } else {
        Ok({ length_m, width_m, tile_cm, waste, joint_mm, depth_mm, per_box })
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| if model.game_status == 1 {
    paused(model)
} else match parse_tile(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(spec) => {
        next = {
            ..Campaign.cleared(model),
            length_m: spec.length_m,
            width_m: spec.width_m,
            tile_cm: spec.tile_cm,
            waste: spec.waste,
            joint_mm: spec.joint_mm,
            depth_mm: spec.depth_mm,
            per_box: spec.per_box,
            ok: Bool.True,
            extra_lines: [],
            message: "Waste applies before rounding up to whole tiles. Grout uses the two-direction joint model in the README.",
        }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    ws = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace: ws, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(model.game_seed), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_tile(Str.split_on(workspace.active.input, " ")) {
            Ok(spec) => {
                ..model,
                length_m: spec.length_m,
                width_m: spec.width_m,
                tile_cm: spec.tile_cm,
                waste: spec.waste,
                joint_mm: spec.joint_mm,
                depth_mm: spec.depth_mm,
                per_box: spec.per_box,
                workspace,
                ok: Bool.True,
                extra_lines: [],
                message: msg,
            }
            Err(_) => { ..init(model.game_seed), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_samples : Model, List(Str) -> Model
handle_samples = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use samples with no arguments." }
    } else {
        rows = List.map(builtin_samples, |s| "${s.name}: ${s.cmd} (${s.note})")
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use sample <name> to load a featured preset." }
    }
}

handle_sample : Model, List(Str) -> Model
handle_sample = |model, words| {
    target = Commands.arg(words, 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use sample bath|kitchen|hall|patio." }
    } else {
        found = List.fold(builtin_samples, Err(NotFound), |acc, s| match acc {
            Ok(v) => Ok(v)
            Err(_) => if s.name == target { Ok(s) } else { Err(NotFound) }
        })
        match found {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown sample: ${target}. Try samples." }
            Ok(s) => {
                updated = apply(model, Str.split_on(s.cmd, " "))
                { ..updated, message: "Loaded sample ${s.name}: ${s.note}." }
            }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin_history(model, words, snapshot(model), |current| active_entry(model, current, summary_text(model)))

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| Workspace.format_slot(label, slot)

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
    } else {
        ws = model.workspace
        row_a = format_slot("A", ws.slot_a)
        row_b = format_slot("B", ws.slot_b)
        if Workspace.has_comparison(ws) {
            diff_lines = match (ws.slot_a, ws.slot_b) {
                (Pinned(a), Pinned(b)) => compare_delta_lines(a.input, b.input)
                _ => ["Comparison: Incomplete"]
            }
            { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], diff_lines), message: "Comparing pinned slots A and B." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
        }
    }
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Delta: Same input"]
    } else {
        match (parse_tile(Str.split_on(input_a, " ")), parse_tile(Str.split_on(input_b, " "))) {
            (Ok(sa), Ok(sb)) => {
                ta = tiles_for(sa)
                tb = tiles_for(sb)
                ba = boxes_for(ta, sa.per_box)
                bb = boxes_for(tb, sb.per_box)
                ga = grout_for(sa)
                gb = grout_for(sb)
                [
                    "Delta (B - A): Tiles ${signed_u64(tb, ta)}, Boxes ${signed_u64(bb, ba)}, Grout ${signed_hundredths(gb, ga)} L",
                ]
            }
            _ => ["Delta: Different inputs"]
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

tiles_for : TileSpec -> U64
tiles_for = |s| {
    area = s.length_m * s.width_m
    tile_area = s.tile_cm * s.tile_cm
    (area * (100 + s.waste) + tile_area * 100 - 1) / (tile_area * 100)
}

boxes_for : U64, U64 -> U64
boxes_for = |count, per_box| (count + per_box - 1) / per_box

grout_for : TileSpec -> U64
grout_for = |s| {
    area = s.length_m * s.width_m
    numerator = area * 2 * s.joint_mm * s.depth_mm
    denominator = 1000 * s.tile_cm
    (numerator + denominator / 2) / denominator
}

spec_of : Model -> TileSpec
spec_of = |m| {
    length_m: m.length_m,
    width_m: m.width_m,
    tile_cm: m.tile_cm,
    waste: m.waste,
    joint_mm: m.joint_mm,
    depth_mm: m.depth_mm,
    per_box: m.per_box,
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.length_m == 0 {
        []
    } else {
        spec = spec_of(m)
        count = tiles_for(spec)
        boxes = boxes_for(count, m.per_box)
        [
            "Tiles: ${count.to_str()}",
            "Boxes: ${boxes.to_str()}",
            "Grout: ${hundredths(grout_for(spec))} L",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
    }
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    cleaned = sanitize_bytes(Str.to_utf8(text), Bool.False, [])
    match Str.from_utf8(cleaned) {
        Ok(s) => s
        Err(_) => ""
    }
}

sanitize_bytes : List(U8), Bool, List(U8) -> List(U8)
sanitize_bytes = |bytes, in_csi, out| match List.first(bytes) {
    Err(_) => out
    Ok(b) => {
        rest = List.drop_first(bytes, 1)
        if in_csi {
            if b >= 64 and b <= 126 {
                sanitize_bytes(rest, Bool.False, out)
            } else {
                sanitize_bytes(rest, Bool.True, out)
            }
        } else if b == 27 {
            match List.first(rest) {
                Ok(91) => sanitize_bytes(List.drop_first(rest, 1), Bool.True, out)
                _ => sanitize_bytes(rest, Bool.False, out)
            }
        } else if b >= 32 and b <= 126 {
            sanitize_bytes(rest, Bool.False, List.append(out, b))
        } else if b == 9 {
            sanitize_bytes(rest, Bool.False, List.append(out, 32))
        } else if b >= 192 {
            sanitize_bytes(rest, Bool.False, List.append(out, 63))
        } else {
            sanitize_bytes(rest, Bool.False, out)
        }
    }
}

split_chunks : List(U8), U64, List(Str) -> List(Str)
split_chunks = |bytes, width, acc| {
    len = List.len(bytes)
    if len == 0 {
        acc
    } else if len <= width {
        chunk = match Str.from_utf8(bytes) {
            Ok(s) => s
            Err(_) => ""
        }
        List.append(acc, chunk)
    } else {
        head = List.sublist(bytes, { start: 0, len: width })
        tail = List.sublist(bytes, { start: width, len: len - width })
        chunk = match Str.from_utf8(head) {
            Ok(s) => s
            Err(_) => ""
        }
        split_chunks(tail, width, List.append(acc, chunk))
    }
}

wrap_step : List(Str), Str, List(Str), U64 -> List(Str)
wrap_step = |words, current, acc, width| match List.first(words) {
    Err(_) => if current == "" { acc } else { List.append(acc, current) }
    Ok(word) => {
        rest = List.drop_first(words, 1)
        wlen = Str.count_utf8_bytes(word)
        if wlen > width {
            flushed = if current == "" { acc } else { List.append(acc, current) }
            chunks = split_chunks(Str.to_utf8(word), width, [])
            wrap_step(rest, "", List.concat(flushed, chunks), width)
        } else if current == "" {
            wrap_step(rest, word, acc, width)
        } else if Str.count_utf8_bytes(current) + 1 + wlen <= width {
            wrap_step(rest, "${current} ${word}", acc, width)
        } else {
            wrap_step(rest, word, List.append(acc, current), width)
        }
    }
}

wrap_line : Str, U64 -> List(Str)
wrap_line = |raw, width| {
    clean = sanitize_ascii(raw)
    if clean == "" {
        [""]
    } else if Str.count_utf8_bytes(clean) <= width {
        [clean]
    } else {
        wrap_step(Str.split_on(clean, " "), "", [], width)
    }
}

wrap_all : List(Str), U64 -> List(Str)
wrap_all = |rows, width|
    List.fold(rows, [], |acc, row| List.concat(acc, wrap_line(row, width)))

ascii_view : Model -> Str
ascii_view = |model| {
    body = if model.game_status != 0 {
        note = if model.ok { model.message } else { "Error: ${model.message}" }
        List.concat([title], List.concat(display_lines(model), Str.split_on(note, "\n")))
    } else if model.ok {
        List.concat([title], List.concat(display_lines(model), Str.split_on(model.message, "\n")))
    } else {
        prev = calc_lines(model)
        header = [title, "Error: ${model.message}"]
        if List.is_empty(prev) {
            header
        } else {
            List.concat(header, List.concat(["Previous result"], prev))
        }
    }
    Str.join_with(wrap_all(body, 78), "\n")
}

is_clean_ascii_78 : Str -> Bool
is_clean_ascii_78 = |text| {
    rows = Str.split_on(text, "\n")
    List.all(rows, |row| {
        bytes = Str.to_utf8(row)
        List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
    })
}

snapshot_base : Model -> Str
snapshot_base = |m| if m.length_m == 0 { "" } else {
    "tile ${hundredths(m.length_m)} ${hundredths(m.width_m)} ${m.tile_cm.to_str()} ${m.waste.to_str()} ${m.joint_mm.to_str()} ${m.depth_mm.to_str()} ${m.per_box.to_str()}"
}

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "tile ") { update(init(0), 1, text) } else { init(0) }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating tiling jobs, exact answers only: too low leaves the
## floor short, too high over-orders. Tiles needed is
## ceil(area / tile area x (1 + waste%)); boxes is ceil(tiles / per-box).
## GOAL: clear all 8 jobs for a grade S-F. DANGER: 3 lives per
## campaign, 3 tries per job dropping to 2 on jobs 7-8, misses and
## hints cost more on later jobs, and undo restores only the pick -
## it never refunds a miss or hint. Status: 0 idle, 1 playing, 2 won,
## 3 lost. Job sizes are derived from the seed (seed 0 is the classic
## hand-checked set) and the seed advances after every campaign, quit
## or reset, so answers cannot be memorised across replays. The
## calculator is paused mid-job (quit first); using it after a
## win/loss clears the campaign. State-aware button rows + Panel
## actions drive the same commands as the text box and terminal.

JobSpec : {
    length_cm : U64,
    width_cm : U64,
    tile_cm : U64,
    waste : U64,
    per_box : U64,
    ask_boxes : Bool,
}

## Classic (seed 0) jobs, hand-checked: 4/0.25=16; 6/0.09x1.1=73.33
## ->74; 10.5/0.09x1.1=128.33->129 tiles, 129/12->11 boxes;
## 6/0.0625x1.1=105.6->106; 24/0.2025x1.1=130.37->131 tiles,
## 131/6->22 boxes; 15/0.04x1.1=412.5->413; 40/0.09x1.15=511.11
## ->512; 80/0.2025x1.1=434.57->435 tiles, 435/6->73 boxes.
classic_spec : U64 -> JobSpec
classic_spec = |level| if level == 1 {
    { length_cm: 200, width_cm: 200, tile_cm: 50, waste: 0, per_box: 1, ask_boxes: Bool.False }
} else if level == 2 {
    { length_cm: 300, width_cm: 200, tile_cm: 30, waste: 10, per_box: 1, ask_boxes: Bool.False }
} else if level == 3 {
    { length_cm: 350, width_cm: 300, tile_cm: 30, waste: 10, per_box: 12, ask_boxes: Bool.True }
} else if level == 4 {
    { length_cm: 300, width_cm: 200, tile_cm: 25, waste: 10, per_box: 1, ask_boxes: Bool.False }
} else if level == 5 {
    { length_cm: 600, width_cm: 400, tile_cm: 45, waste: 10, per_box: 6, ask_boxes: Bool.True }
} else if level == 6 {
    { length_cm: 500, width_cm: 300, tile_cm: 20, waste: 10, per_box: 1, ask_boxes: Bool.False }
} else if level == 7 {
    { length_cm: 800, width_cm: 500, tile_cm: 30, waste: 15, per_box: 1, ask_boxes: Bool.False }
} else {
    { length_cm: 1000, width_cm: 800, tile_cm: 45, waste: 10, per_box: 6, ask_boxes: Bool.True }
}

spec_answer : JobSpec -> U64
spec_answer = |spec| {
    tiles = tiles_for({ length_m: spec.length_cm, width_m: spec.width_cm, tile_cm: spec.tile_cm, waste: spec.waste, joint_mm: 1, depth_mm: 1, per_box: spec.per_box })
    if spec.ask_boxes { boxes_for(tiles, spec.per_box) } else { tiles }
}

## The example and built-in samples publish their answers (147/13,
## 138/6, 29/8, 109/19) and the classic answers are the memorisable
## ones; a shuffled job must never coincide with either, or the
## tool/README/memory would leak its answer. Nudge the floor longer
## until it does not (bounded; classic jobs already differ).
banned_answer : JobSpec, U64 -> Bool
banned_answer = |spec, level| {
    answer = spec_answer(spec)
    if answer == spec_answer(classic_spec(level)) {
        Bool.True
    } else if spec.ask_boxes {
        answer == 13 or answer == 6 or answer == 8 or answer == 19
    } else {
        answer == 147 or answer == 138 or answer == 29 or answer == 109
    }
}

avoid_banned : JobSpec, U64, U64 -> JobSpec
avoid_banned = |spec, level, fuel| if fuel == 0 or !banned_answer(spec, level) {
    spec
} else {
    avoid_banned({ ..spec, length_cm: spec.length_cm + 50 }, level, fuel - 1)
}

shift_cm : U64, U64 -> U64
shift_cm = |base, step| if step >= 2 {
    base + (step - 2) * 50
} else {
    base - (2 - step) * 50
}

## Seed-shuffled job: floor sides move in 0.5 m steps, waste and
## tiles-per-box vary, tile size and the tiles/boxes question keep the
## level's identity. Answers stay within 1..999 at every level.
job_spec : U64, U64 -> JobSpec
job_spec = |level, seed| {
    base = classic_spec(level)
    if seed == 0 {
        base
    } else {
        hash = seed * 37 + level * 101 + seed * level * 7
        waste = if level == 1 { ((hash / 25) % 4) * 5 } else { 5 + ((hash / 25) % 4) * 5 }
        per_box = if base.per_box == 12 {
            if (hash / 100) % 3 == 0 { 10 } else if (hash / 100) % 3 == 1 { 12 } else { 15 }
        } else if base.per_box == 6 {
            if (hash / 100) % 3 == 0 { 5 } else if (hash / 100) % 3 == 1 { 6 } else { 8 }
        } else {
            base.per_box
        }
        avoid_banned({
            ..base,
            length_cm: shift_cm(base.length_cm, hash % 5),
            width_cm: shift_cm(base.width_cm, (hash / 5) % 5),
            waste,
            per_box,
        }, level, 4)
    }
}

job_answer : U64, U64 -> U64
job_answer = |level, seed| spec_answer(job_spec(level, seed))

job_unit : U64 -> Str
job_unit = |level| if level == 3 or level == 5 or level == 8 { "boxes" } else { "tiles" }

metres_text : U64 -> Str
metres_text = |cm| if cm % 100 == 0 {
    (cm / 100).to_str()
} else if cm % 10 == 0 {
    "${(cm / 100).to_str()}.${((cm % 100) / 10).to_str()}"
} else {
    hundredths(cm)
}

job_prompt : U64, U64 -> Str
job_prompt = |level, seed| {
    spec = job_spec(level, seed)
    head = "Job ${level.to_str()}: floor ${metres_text(spec.length_cm)} x ${metres_text(spec.width_cm)} m, ${spec.tile_cm.to_str()} cm tiles, ${spec.waste.to_str()}% waste"
    if spec.ask_boxes {
        "${head}, ${spec.per_box.to_str()} per box. Boxes?"
    } else {
        "${head}. How many tiles?"
    }
}

## Staged hints work from the prompt's own numbers only; hint 3 gives
## the finishing step, never the count itself.
job_hint : U64, U64, U64 -> Str
job_hint = |level, seed, which| {
    spec = job_spec(level, seed)
    if which == 1 {
        "One ${spec.tile_cm.to_str()} cm tile covers ${(spec.tile_cm * spec.tile_cm).to_str()} square centimetres."
    } else if which == 2 {
        "Floor is ${(spec.length_cm * spec.width_cm).to_str()} square centimetres; divide by ${(spec.tile_cm * spec.tile_cm).to_str()} before waste."
    } else if spec.ask_boxes {
        "Multiply by (100+${spec.waste.to_str()})/100, round up to whole tiles, divide by ${spec.per_box.to_str()}, round up."
    } else {
        "Multiply by (100+${spec.waste.to_str()})/100 for waste, then round up."
    }
}

## Escalation: the last two jobs allow only 2 tries, and misses and
## hints cost more the later the job.
tries_for : U64 -> U64
tries_for = |level| if level >= 7 { 2 } else { 3 }

tries_note : U64 -> Str
tries_note = |level| if level >= 7 { " - only 2 tries" } else { "" }

hint_cost : U64 -> U64
hint_cost = |level| 10 + 5 * level

miss_cost : U64 -> U64
miss_cost = |level| 5 + 5 * level

next_seed : U64 -> U64
next_seed = |seed| (seed + 1) % 100000

## Grade S-F. A win is graded on score (perfect campaign 1930); a
## loss can still earn C/D by falling late with points banked.
grade_for : Model -> Str
grade_for = |m| if m.game_status == 2 {
    if m.game_score >= 1750 { "S" } else if m.game_score >= 1500 { "A" } else if m.game_score >= 1200 { "B" } else if m.game_score >= 900 { "C" } else if m.game_score >= 600 { "D" } else { "F" }
} else if m.game_level >= 8 and m.game_score >= 1000 {
    "C"
} else if m.game_level >= 6 {
    "D"
} else {
    "F"
}

## Undo restores only the pick within the current job. Tries, hints,
## lives, score, streak and status stand, so undo can never refund a
## miss or a hint, revive a loss, or replay a settled job.
game_undo : Model -> Model
game_undo = |m| if m.game_status != 1 or m.prev_status != 1 or m.prev_level != m.game_level {
    game_reject(m, "DANGER: that move is settled - undo cannot revive a finished job or campaign. Type next to play again or quit to leave.")
} else {
    { ..m,
        game_pick: m.prev_pick,
        has_prev: Bool.False,
        ok: Bool.True,
        extra_lines: [],
        message: "Pick restored to ${m.prev_pick.to_str()} ${job_unit(m.game_level)}. Tries, hints, lives and score stand. ${Campaign.score_text(m)}",
    }
}

## Clearing a campaign (quit, reset, or using the calculator after
## it ends) advances the seed, so the next campaign deals fresh job
## sizes; the calculator result and workspace are preserved.
clear_game : Model -> Model
clear_game = |m| {
    cleared = Campaign.cleared(m)
    { ..cleared, extra_lines: [], game_seed: next_seed(m.game_seed) }
}

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    { ..started,
        game_tries: tries_for(1),
        extra_lines: [],
        ok: Bool.True,
        message: "GOAL: clear 8 jobs for a grade S-F. Job 1/8: answer exactly - no shortage, no overshoot. +/++/+++ and -/--/--- set your pick, answer commits it (or answer <n>). DANGER: 3 lives; jobs 7-8 allow only 2 tries.",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: type play or next on its own to start a campaign; extra words were not run." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss, with fresh job sizes." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    game_reject(m, "DANGER: type quit on its own; the campaign is still running.")
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "DANGER: no game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play for a fresh set of jobs, or use the calculator.",
    }
}

adjust_pick : Model, List(Str), U64, Bool -> Model
adjust_pick = |model, words, step, up| {
    if List.len(words) != 1 {
        game_reject(model, "DANGER: type +, ++, +++, -, -- or --- on its own; the pick was not changed.")
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: type play first, then +/++/+++ and -/--/--- set your pick." }
    } else {
        pick = if up {
            if model.game_pick + step > 999 { 999 } else { model.game_pick + step }
        } else if model.game_pick > step {
            model.game_pick - step
        } else {
            1
        }
        if pick == model.game_pick {
            { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                extra_lines: [],
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: type hint on its own; no hint was used." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        game_reject(model, "DANGER: no hints left on this job - all 3 are used and their cost stands.")
    } else {
        hints = model.game_hints + 1
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_seed, hints)} Each hint on this job takes ${hint_cost(model.game_level).to_str()} points off its award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: answer 1 to 999 with answer <n>, or set the pick then answer. Extra words were not run and no try was used." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: answer 1 to 999 with answer <n>, or set the pick then answer. That try was not used." }
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_seed)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - hint_cost(level) * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            won = { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                game_seed: next_seed(model.game_seed),
                ok: Bool.True,
                extra_lines: [],
            }
            { ..won, message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points - grade ${grade_for(won)}! Type next for fresh job sizes or reset to clear." }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(level + 1),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder${tries_note(level + 1)}.",
            }
        }
    } else {
        tries = model.game_tries - 1
        cost = miss_cost(level)
        score = if model.game_score >= cost { model.game_score - cost } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                game_streak: 0,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} -${cost.to_str()} points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust the pick or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(level),
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8; hints already used still count against its award and the answer is not revealed.",
            }
        } else {
            lost = { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                game_seed: next_seed(model.game_seed),
                ok: Bool.True,
                extra_lines: [],
            }
            { ..lost, message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points - grade ${grade_for(lost)}. Type next to retry with fresh job sizes or reset to clear." }
        }
    }
}

## Declared verbatim, state-aware: every label is a command the
## parser accepts in that state, so the default-controls deck, the
## text box and the Quake-style terminal all drive the same game.
button_row : Model -> Str
button_row = |m| if m.game_status == 1 {
    "Buttons: [+] [++] [+++] [-] [--] [---] [answer] [hint] [undo] [quit] [reset]"
} else if m.game_status == 0 {
    "Buttons: [play] [example] [reset]"
} else {
    "Buttons: [next] [quit] [reset] [example]"
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level, m.game_seed),
            "GOAL: exact count - too low leaves the floor short, too high over-orders.",
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer to commit it.",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try on your last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - running out of tries ends the campaign.")
        } else if m.game_hints >= 3 {
            List.append(head, "DANGER: all 3 hints used on this job; their cost stands.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} - grade ${grade_for(m)}.",
            "Type next to play again with fresh job sizes, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} - grade ${grade_for(m)}.",
            "Type next to retry with fresh job sizes, or reset to clear.",
        ]
    } else {
        [
            "GOAL: clear 8 tiling jobs - order the exact count, no shortage, no waste, for a grade S-F.",
            "DANGER: 3 lives, 3 tries per job (2 on jobs 7-8); misses and hints cost points, more on later jobs.",
            "Type play to start the 8-job challenge; job sizes change every campaign.",
        ]
    }
}

## What hosts show: a fresh panel declares the goal and button row,
## calculator rows untouched once a result exists, and game rows plus
## the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    if m.ok and m.length_m == 0 and List.is_empty(m.extra_lines) {
        List.append(game_lines(m), button_row(m))
    } else {
        lines(m)
    }
} else {
    List.append(game_lines(m), button_row(m))
}

## Perfect-campaign cumulative score after clearing that many jobs.
## Current rules (2 tries on jobs 7-8, escalating hint cost) cap at
## 1930; legacy snapshots predate those rules and cap at 1980 with 3
## tries throughout, so both tables are kept and every reachable
## legacy state still restores.
perfect_cum : U64, Bool -> U64
perfect_cum = |cleared, current| if cleared == 0 {
    0
} else if cleared == 1 {
    125
} else if cleared == 2 {
    285
} else if cleared == 3 {
    480
} else if cleared == 4 {
    710
} else if cleared == 5 {
    975
} else if cleared == 6 {
    1275
} else if cleared == 7 {
    if current { 1585 } else { 1610 }
} else if current {
    1930
} else {
    1980
}

score_cap : U64, U64, Bool -> U64
score_cap = |level, status, current| if level < 1 or level > 8 {
    0
} else if status == 2 {
    perfect_cum(8, current)
} else {
    perfect_cum(level - 1, current)
}

## Beyond the kit ranges: a win only at job 8, a loss only at 0 lives
## and 0 tries, a running job always has lives and tries left, the
## streak cannot exceed jobs cleared, tries never exceed the job's
## allowance, and the score (current and previous) never exceeds the
## perfect score for the jobs actually cleared - so a forged
## snapshot cannot bank points for jobs it has not cleared, claim a
## win early, or revive a loss. `current` selects the post-seed
## rules; legacy lines without a seed suffix use the legacy caps.
game_valid : Bool -> (List(Str) -> Bool)
game_valid = |current| |words| {
    n = |i| Portions.amount(Commands.arg(words, i), 0)
    status = n(8)
    Campaign.valid_words(words, 999)
        and n(1) >= 1 and n(1) <= 8
        and n(2) <= score_cap(n(1), status, current)
        and n(5) >= 1 and n(5) <= 999
        and n(6) <= 3
        and (if status == 1 {
            n(3) >= 1 and n(3) <= 3 and n(4) >= 1 and n(7) < n(1)
                and n(4) <= (if current { tries_for(n(1)) } else { 3 })
        } else if status == 2 {
            n(1) == 8 and n(3) >= 1 and n(3) <= 3 and n(4) >= 1 and n(7) >= 1
                and n(4) <= (if current { tries_for(8) } else { 3 })
                and (if current { n(2) >= 100 } else { Bool.True })
        } else if status == 3 {
            n(3) == 0 and n(4) == 0 and n(7) == 0
        } else {
            Bool.False
        })
        and (if n(17) == 1 {
            n(16) == 1 and n(9) >= 1 and n(9) <= 8
                and (n(9) == n(1) or n(9) + 1 == n(1))
                and n(10) <= score_cap(n(9), 1, current)
                and n(11) >= 1 and n(11) <= 3 and n(12) >= 1
                and n(12) <= (if current { tries_for(n(9)) } else { 3 })
                and n(13) >= 1 and n(13) <= 999 and n(14) <= 3 and n(15) < n(9)
        } else if n(17) == 0 {
            Bool.True
        } else {
            Bool.False
        })
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, extra_lines: [], message: Campaign.score_text(read) }
}

## Snapshot: the legacy calculator line and campaign suffix are
## unchanged; an additive " seed <n>" suffix carries the campaign
## seed. It is always written for a campaign (marking current-rules
## validation) and for an idle model whose seed has advanced, so
## legacy snapshots without it restore exactly as before (seed 0,
## classic jobs, legacy caps) and bare calculator snapshots stay bare.
snapshot : Model -> Str
snapshot = |model| {
    base = Campaign.attach(snapshot_base(model), model)
    if model.game_status != 0 or model.game_seed != 0 {
        if base == "" {
            "seed ${model.game_seed.to_str()}"
        } else {
            "${base} seed ${model.game_seed.to_str()}"
        }
    } else {
        base
    }
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, " seed ")
    if List.len(parts) > 2 {
        init(0)
    } else if List.len(parts) == 2 {
        seed = Portions.amount(Commands.arg(parts, 1), 0)
        if seed == Portions.invalid or seed > 99999 {
            init(0)
        } else {
            restore_seeded(Commands.arg(parts, 0), seed)
        }
    } else if Str.starts_with(text, "seed ") {
        seed_words = Str.split_on(text, " ")
        seed = Portions.amount(Commands.arg(seed_words, 1), 0)
        if List.len(seed_words) != 2 or seed == Portions.invalid or seed > 99999 {
            init(0)
        } else {
            { ..init(seed), message: "Campaign setup restored. Type play to start the 8-job challenge." }
        }
    } else {
        Campaign.restore(text, restore_base, game_valid(Bool.False), with_game, init(0))
    }
}

## A seeded snapshot validates under current rules; a campaign line
## that fails validation falls back to a fresh model rather than
## keeping the seed it tried to smuggle in.
restore_seeded : Str, U64 -> Model
restore_seeded = |base, seed| {
    restored = Campaign.restore(base, restore_base, game_valid(Bool.True), with_game, init(0))
    if Str.contains(base, "game ") and restored.game_status == 0 {
        init(0)
    } else {
        { ..restored, game_seed: seed }
    }
}

## Oracles: the filed worked example (3 x 4 m floor, 30 x 30 cm tiles, 10%
## waste -> 147 tiles: 12 / 0.09 = 133.33, x 1.1 = 146.67, rounded up),
## exact coverage, and the grout model (2.40 L for 3 mm joints 10 mm deep).
expect lines(example(init(0))) == ["Tiles: 147", "Boxes: 13", "Grout: 2.40 L"]
expect lines(restore("tile 1 1 100 0 1 1 1")) == ["Tiles: 1", "Boxes: 1", "Grout: 0.00 L"]
expect lines(restore("tile 2 2 50 0 5 10 4")) == ["Tiles: 16", "Boxes: 4", "Grout: 0.80 L"]
expect !restore("tile 0 4 30 10 3 10 12").ok
expect !restore("tile 3 4 0 10 3 10 12").ok
expect !restore("tile 3 4 30 101 3 10 12").ok
expect !restore("tile 3 4 30 10 0 10 12").ok
expect !restore("tile 3 4 30 10 3 10 0").ok
expect !restore("tile 3 4 30.5 10 3 10 12").ok
expect !restore("tile 3 4 30").ok
expect snapshot(restore("tile 1 2 3 4 5 6 7")) == "tile 1.00 2.00 3 4 5 6 7"
expect snapshot(update(example(init(0)), 1, "tile bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "tile bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect restore("") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Tile & Grout Calculator")
expect Str.contains(records(example(init(0))), "147")
expect Str.contains(stdio_view(example(init(0))), "Grout: 2.40 L")

## Workspace oracle: built-in featured samples and custom presets save/load/list/del.
expect {
    s0 = update(init(0), 1, "samples")
    s1 = update(s0, 1, "sample bath")
    m1 = update(s1, 1, "preset save bath")
    m2 = update(m1, 1, "example")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load bath")
    m5 = update(m4, 1, "preset del bath")
    m6 = update(m5, 1, "presets")
    List.len(lines(s0)) == 4
        and s1.ok and snapshot(s1) == "tile 2.50 2.00 20 10 3 8 25"
        and !update(s1, 1, "sample unknown").ok
        and m1.ok and m4.ok and snapshot(m4) == "tile 2.50 2.00 20 10 3 8 25"
        and List.any(lines(m3), |l| Str.contains(l, "bath:"))
        and m5.ok and lines(m6) == ["No saved presets."]
        and !update(m5, 1, "preset load bath").ok
}

## Workspace oracle: history newest-first, clear, pin by seq, A/B compare with deltas.
expect {
    m1 = update(init(0), 1, "tile 2 2 50 0 5 10 4")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    pin_gone = update(cleared, 1, "pin a 1")
    unpinned = update(cleared, 1, "pin clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 tile 3.00 4.00 30 10 3 10 12")
        and Str.contains(Commands.arg(lines(h), 1), "#1 tile 2.00 2.00 50 0 5 10 4")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Tiles +131, Boxes +9, Grout +1.60 L"))
        and cleared.ok and !pin_gone.ok
        and unpinned.ok and !Workspace.has_comparison(unpinned.workspace)
}

## Workspace oracle: undo/redo restores active calculation fields and guards empty stacks.
expect {
    m1 = update(init(0), 1, "tile 2 2 50 0 5 10 4")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "tile 2.00 2.00 50 0 5 10 4"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "tile 2.00 2.00 50 0 5 10 4"
        and r2.ok and snapshot(r2) == "tile 3.00 4.00 30 10 3 10 12"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save kitchen")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:tile-grout-calc:preset:kitchen")
}

## ASCII view oracle: escape-free printable ASCII wrapped to <= 78 columns across views.
expect {
    m1 = update(example(init(0)), 1, "preset save kitchen")
    m_err = update(m1, 1, "tile bad")
    m_js = update(m1, 1, "export json")
    m_gr = update(m1, 1, "export graph")
    is_clean_ascii_78(stdio_view(init(0)))
        and is_clean_ascii_78(stdio_view(m1))
        and is_clean_ascii_78(stdio_view(m_err))
        and is_clean_ascii_78(stdio_view(m_js))
        and is_clean_ascii_78(stdio_view(m_gr))
        and sanitize_ascii("ok\u(001b)[31m!\t€") == "ok! ?"
}

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+310+345 = 1930 with no misses or hints,
## jobs 7-8 allowing only 2 tries); grade S, seed advanced for the
## next campaign,
## the calculator then clears the campaign, next restarts it, and the
## campaign snapshot round-trips while legacy snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 16"), 1, "answer 74"), 1, "answer 11"), 1, "answer 106"), 1, "answer 22"), 1, "answer 413"), 1, "answer 512"), 1, "answer 73")
    calc = update(won, 1, "tile 2 2 50 0 5 10 4")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1930
        and grade_for(won) == "S" and won.game_seed == 1
        and Str.contains(view(won), "grade S")
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(records(won), "Buttons: [next] [quit] [reset] [example]")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and calc.game_status == 0 and lines(calc) == ["Tiles: 16", "Boxes: 4", "Grout: 0.80 L"]
        and snapshot(example(init(0))) == "tile 3.00 4.00 30 10 3 10 12"
        and display_lines(example(init(0))) == lines(example(init(0)))
}

## Challenge oracle: miss costs a try and breaks the streak, hint
## shaves the award, undo restores only the pick (tries and hints
## stand), +/- sets the pick, a bare number commits, the calculator
## is paused mid-job, and quit returns to the calculator.
expect {
    m1 = update(example(init(0)), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m5 = update(m4, 1, "answer 16")
    p1 = update(update(m1, 1, "+"), 1, "-")
    bare = update(m1, 1, "16")
    paused_calc = update(m1, 1, "tile 2 2 50 0 5 10 4")
    quit = update(m1, 1, "quit")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2
        and m5.game_level == 2 and m5.game_score == 85
        and p1.game_pick == 1 and bare.game_level == 2
        and Str.contains(view(m1), "Buttons: [+] [++] [+++] [-] [--] [---] [answer] [hint] [undo] [quit] [reset]")
        and is_clean_ascii_78(stdio_view(m1))
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and !paused_calc.ok and paused_calc.game_status == 1
        and quit.game_status == 0 and lines(quit) == lines(example(init(0)))
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try, hints kept, answer not revealed);
## nine misses end the campaign, and undo cannot revive the loss.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    lost = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m3.game_tries == 1 and Str.contains(view(m3), "DANGER: last try")
        and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and lost.game_status == 3 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and !update(lost, 1, "undo").ok and update(lost, 1, "undo").game_status == 3
        and update(lost, 1, "next").game_status == 1
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Challenge oracle: the fresh panel declares the goal and the exact
## button commands; commands are case-insensitive, extra words are
## rejected without using a try or quitting, the fourth hint is
## refused instead of repeated free, and reset mid-campaign keeps
## the calculator result.
expect {
    fresh = display_lines(init(0))
    m1 = update(init(0), 1, "PLAY")
    m2 = update(update(update(m1, 1, "hint"), 1, "Hint"), 1, "HINT")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    calc = update(init(0), 1, "TILE 2 2 50 0 5 10 4")
    bath = update(init(0), 1, "Sample BATH")
    kept = update(update(example(init(0)), 1, "play"), 1, "reset")
    List.any(fresh, |l| Str.contains(l, "GOAL: clear 8 tiling jobs"))
        and List.any(fresh, |l| Str.contains(l, "DANGER: 3 lives"))
        and List.any(fresh, |l| l == "Buttons: [play] [example] [reset]")
        and Str.contains(stdio_view(init(0)), "Buttons: [play]")
        and m1.game_status == 1 and m2.game_hints == 3
        and !m3.ok and m3.game_hints == 3
        and m4.game_hints == 3 and !update(m4, 1, "undo").ok
        and !update(m1, 1, "answer 16 please").ok
        and update(m1, 1, "answer 16 please").game_tries == 3
        and !update(m1, 1, "quit now").ok and update(m1, 1, "quit now").game_status == 1
        and !update(m1, 1, "score please").ok
        and !update(m1, 1, "+ please").ok and update(m1, 1, "+ please").game_pick == 1
        and !update(m1, 1, "reset now").ok and update(m1, 1, "reset now").game_status == 1
        and lines(calc) == ["Tiles: 16", "Boxes: 4", "Grout: 0.80 L"]
        and snapshot(bath) == "tile 2.50 2.00 20 10 3 8 25"
        and snapshot(update(example(init(0)), 1, "RESET")) == ""
        and kept.game_status == 0 and lines(kept) == lines(example(init(0)))
        and job_answer(3, 0) != 13 and job_answer(4, 0) != 138 and job_answer(5, 0) != 19
}

## Challenge oracle: every button label is a working command, and
## undoing every miss still loses a life - tries are never refunded.
## Hints used before a life is lost still count on the retry, and
## the exact answer is not revealed.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(update(m1, 1, "+"), 1, "-")
    m3 = update(m2, 1, "answer")
    m4 = update(m3, 1, "undo")
    m5 = update(update(m4, 1, "answer 1"), 1, "undo")
    m6 = update(m5, 1, "answer 1")
    hinted = update(update(update(update(m1, 1, "hint"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m2.game_pick == 1 and m3.game_tries == 2 and m4.game_tries == 2
        and m5.game_tries == 1 and m6.game_lives == 2 and m6.game_tries == 3
        and hinted.game_lives == 2 and hinted.game_hints == 1
        and !Str.contains(hinted.message, "exact answer was")
        and update(m6, 1, "quit").game_status == 0
        and update(update(m6, 1, "quit"), 1, "next").game_status == 1
}

## Snapshot oracle: forged campaign lines (a win at job 1, an
## impossible score, a running job with no lives, points banked for
## uncleared jobs, 3 tries on a current-rules job 7, a legacy 1980
## win relabelled as current) fall back to a fresh model, while a
## plausible legacy win, a legacy 3-try job 7, a current seeded win
## and legacy bare calculator snapshots restore as before.
expect {
    forged_win = restore("game 1 99999 3 3 1 0 0 2 0 0 0 0 1 0 0 0 0")
    forged_lives = restore("game 1 0 0 3 1 0 0 1 0 0 0 0 1 0 0 0 0")
    real_win = restore("game 8 1980 3 3 73 0 8 2 8 1610 3 3 1 0 7 1 1")
    forged_bank = restore("game 1 500 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 seed 0")
    forged_bank_legacy = restore("game 1 500 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0")
    forged_tries = restore("game 7 1275 3 3 1 0 6 1 6 975 3 3 1 0 5 1 1 seed 0")
    legacy_tries = restore("game 7 1275 3 3 1 0 6 1 6 975 3 3 1 0 5 1 1")
    relabelled_win = restore("game 8 1980 3 3 73 0 8 2 8 1610 3 3 1 0 7 1 1 seed 0")
    current_win = restore("game 8 1930 3 2 73 0 8 2 8 1585 3 2 1 0 7 1 1 seed 1")
    forged_win == init(0)
        and forged_lives == init(0)
        and real_win.game_status == 2 and real_win.game_score == 1980
        and forged_bank == init(0) and forged_bank_legacy == init(0)
        and forged_tries == init(0)
        and legacy_tries.game_status == 1 and legacy_tries.game_level == 7
        and relabelled_win == init(0)
        and current_win.game_status == 2 and current_win.game_seed == 1
        and grade_for(current_win) == "S"
        and restore("seed 7").game_seed == 7
        and restore("seed 999999") == init(0)
        and snapshot(restore("tile 3 4 30 10 3 10 12")) == "tile 3.00 4.00 30 10 3 10 12"
}

## Button-only helpers: these drive nothing but declared button
## labels typed verbatim, exactly as the deck/text box/terminal do.
tap : Model, Str, U64 -> Model
tap = |m, cmd, n| if n == 0 { m } else { tap(update(m, 1, cmd), cmd, n - 1) }

tap_to : Model, U64 -> Model
tap_to = |m, target| if m.game_pick == target {
    m
} else if target >= m.game_pick + 100 {
    tap_to(update(m, 1, "+++"), target)
} else if target >= m.game_pick + 10 {
    tap_to(update(m, 1, "++"), target)
} else {
    tap_to(update(m, 1, "+"), target)
}

clear_job_button : Model, U64 -> Model
clear_job_button = |m, answer| update(tap_to(m, answer), 1, "answer")

## Challenge oracle: the whole campaign is winnable and losable with
## button labels only (+/++/+++ to set the pick, answer to commit;
## nine bare answers spend 3 lives x 3 tries on job 1). Step buttons
## clamp at 1..999 with a DANGER notice, and out-of-range bare
## numbers are refused without using a try.
expect {
    won = clear_job_button(clear_job_button(clear_job_button(clear_job_button(clear_job_button(clear_job_button(clear_job_button(clear_job_button(update(init(0), 1, "play"), 16), 74), 11), 106), 22), 413), 512), 73)
    lost = tap(update(init(0), 1, "play"), "answer", 9)
    m1 = update(init(0), 1, "play")
    stepped = update(update(m1, 1, "+++"), 1, "---")
    won.game_status == 2 and won.game_score == 1930 and grade_for(won) == "S"
        and lost.game_status == 3 and lost.game_lives == 0 and grade_for(lost) == "F"
        and Str.contains(view(lost), "grade F")
        and stepped.game_pick == 1
        and !update(m1, 1, "--").ok and update(m1, 1, "--").game_pick == 1
        and !update(m1, 1, "0").ok and update(m1, 1, "0").game_tries == 3
        and !update(m1, 1, "1000").ok and update(m1, 1, "1000").game_tries == 3
        and update(m1, 1, "score").ok
}

## Challenge oracle: the seed shuffles job sizes, so memorised classic
## answers miss; quitting or resetting advances the seed (fresh jobs,
## calculator kept), idle reset preserves the seed setup, and no
## shuffled answer coincides with the classic answer for its job.
expect {
    s7 = update(init(7), 1, "play")
    quit = update(s7, 1, "quit")
    s8 = update(quit, 1, "play")
    kept = update(update(example(init(0)), 1, "play"), 1, "reset")
    idle_reset = update(example(init(7)), 1, "reset")
    job_answer(1, 7) == 18 and job_answer(1, 8) == 11 and job_answer(1, 1) == 13
        and Str.contains(view(s7), "floor 3 x 1.5 m")
        and update(s7, 1, "answer 16").game_tries == 2
        and update(s7, 1, "answer 18").game_level == 2
        and quit.game_seed == 8 and update(s8, 1, "answer 11").game_level == 2
        and kept.game_seed == 1 and lines(kept) == lines(example(init(0)))
        and update(update(kept, 1, "play"), 1, "answer 13").game_level == 2
        and idle_reset.game_seed == 7 and snapshot(idle_reset) == "seed 7"
        and restore(snapshot(idle_reset)).game_seed == 7
        and Str.contains(snapshot(s7), " seed 7")
        and snapshot(restore(snapshot(s7))) == snapshot(s7)
        and restore(snapshot(s7)).game_seed == 7
        and List.all([1, 2, 3, 7, 42, 99999], |seed| List.all([1, 2, 3, 4, 5, 6, 7, 8], |level| job_answer(level, seed) != job_answer(level, 0) and job_answer(level, seed) >= 1 and job_answer(level, seed) <= 999))
}

## Challenge oracle: escalation bites on job 7 (only 2 tries, hints
## cost 45, a miss costs 40), and grades span S-F on score.
expect {
    m7 = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 16"), 1, "answer 74"), 1, "answer 11"), 1, "answer 106"), 1, "answer 22"), 1, "answer 413")
    hinted = update(m7, 1, "hint")
    missed = update(m7, 1, "answer 1")
    m7.game_level == 7 and m7.game_tries == 2 and m7.game_score == 1275
        and Str.contains(hinted.message, "45 points")
        and missed.game_score == 1235 and missed.game_tries == 1
        and Str.contains(view(missed), "DANGER: last try")
        and grade_for({ ..m7, game_status: 2, game_score: 1750 }) == "S"
        and grade_for({ ..m7, game_status: 2, game_score: 1500 }) == "A"
        and grade_for({ ..m7, game_status: 2, game_score: 1200 }) == "B"
        and grade_for({ ..m7, game_status: 2, game_score: 900 }) == "C"
        and grade_for({ ..m7, game_status: 2, game_score: 600 }) == "D"
        and grade_for({ ..m7, game_status: 2, game_score: 599 }) == "F"
        and grade_for({ ..m7, game_status: 3, game_level: 8, game_score: 1000 }) == "C"
        and grade_for({ ..m7, game_status: 3, game_level: 6, game_score: 0 }) == "D"
}
