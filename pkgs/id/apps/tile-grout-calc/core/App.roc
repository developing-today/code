import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "reset", action: "reset", label: "Reset" },
])

stdio_view : Model -> Str
stdio_view = |model| ascii_view(model)

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "${help} ${game_help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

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
}

title = "Tile & Grout Calculator"
app_id = "tile-grout-calc"
help = "Enter floor length and width in metres, tile size in centimetres, waste percent, joint width and depth in millimetres and tiles per box. Try tile 3 4 30 10 3 10 12"
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare, undo, redo, export csv|md|json|graph."
game_help = "Challenge: play the 8-job arcade campaign (answer <n> or a bare number, + / - sets your pick then answer commits it, hint, undo, next, quit)."

builtin_samples : List({ name : Str, cmd : Str, note : Str })
builtin_samples = [
    { name: "bath", cmd: "tile 2.5 2 20 10 3 8 25", note: "Small bathroom, 20 cm ceramic" },
    { name: "kitchen", cmd: "tile 4 3 30 10 3 10 12", note: "Kitchen floor, 30 cm porcelain" },
    { name: "hall", cmd: "tile 6 1.5 60 15 2 10 4", note: "Hallway, 60 cm rectified" },
    { name: "patio", cmd: "tile 5 4 45 10 5 12 6", note: "Outdoor patio, 45 cm wide joint" },
]

init : U64 -> Model
init = |_seed| {
    length_m: 0,
    width_m: 0,
    tile_cm: 0,
    waste: 0,
    joint_mm: 0,
    depth_mm: 0,
    per_box: 0,
    message: help,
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
}

example : Model -> Model
example = |model| apply(model, ["tile", "3", "4", "30", "10", "3", "10", "12"])

## Game commands route first. Mid-job the calculator (and workspace) is
## paused so a stale result can never answer a job; after a win or loss,
## using the calculator clears the campaign. `undo` is the game's
## one-move undo while a campaign exists, else the workspace undo.
dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => handle_answer(model, ["answer"])
    "go" => handle_answer(model, ["answer"])
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True)
    "up" => adjust_pick(model, Bool.True)
    "right" => adjust_pick(model, Bool.True)
    "more" => adjust_pick(model, Bool.True)
    "w" => adjust_pick(model, Bool.True)
    "d" => adjust_pick(model, Bool.True)
    "-" => adjust_pick(model, Bool.False)
    "down" => adjust_pick(model, Bool.False)
    "left" => adjust_pick(model, Bool.False)
    "less" => adjust_pick(model, Bool.False)
    "s" => adjust_pick(model, Bool.False)
    "a" => adjust_pick(model, Bool.False)
    "score" => { ..model, ok: Bool.True, message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    "undo" => handle_undo_route(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        dispatch_calc(model, words)
    } else {
        dispatch_calc(clear_game(model), words)
    }
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) == 1 and model.has_prev and model.game_status != 0 {
        game_undo(model)
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        dispatch_calc(model, words)
    } else {
        dispatch_calc(clear_game(model), words)
    }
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
            ..clear_game(model),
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
    input = snapshot_body(next)
    summary = summary_text(next)
    ws = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace: ws, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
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
            Err(_) => { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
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
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        workspace = Workspace.clear_slots(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared comparison slots A and B." }
    } else if List.len(words) == 3 and (slot == "a" or slot == "b") {
        seq = Portions.amount(Commands.arg(words, 2), 0)
        if seq == 0 or seq == Portions.invalid {
            { ..model, ok: Bool.False, extra_lines: [], message: "Enter a positive history sequence number after pin ${slot}." }
        } else {
            side = if slot == "a" { SlotA } else { SlotB }
            label = if slot == "a" { "A" } else { "B" }
            match Workspace.pin_recent(model.workspace, side, seq) {
                Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "History entry #${seq.to_str()} not found." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned #${seq.to_str()} to slot ${label}." }
            }
        }
    } else if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a, pin b, pin a|b <seq>, or pin clear." }
    } else {
        current = snapshot_body(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }
        } else {
            entry = active_entry(model, current, summary_text(model))
            if slot == "a" {
                workspace = Workspace.pin_slot_a(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }
            } else {
                workspace = Workspace.pin_slot_b(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }
            }
        }
    }
}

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
        List.concat([title], List.concat(lines(model), Str.split_on(model.message, "\n")))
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
## Three tries per job, three lives per campaign, hints shave the award,
## undo takes back one move. Status: 0 idle, 1 playing, 2 won, 3 lost.
## The calculator is paused mid-job (quit first); using it after a
## win/loss clears the campaign. Button row + Panel actions drive the
## same commands as the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: floor 2 x 2 m, 50 cm tiles, 0% waste. How many tiles?" } else if level == 2 { "Job 2: floor 3 x 2 m, 30 cm tiles, 10% waste. How many tiles?" } else if level == 3 { "Job 3: floor 3 x 4 m, 30 cm tiles, 10% waste, 12 per box. Boxes?" } else if level == 4 { "Job 4: floor 2.5 x 2 m, 20 cm tiles, 10% waste. How many tiles?" } else if level == 5 { "Job 5: floor 5 x 4 m, 45 cm tiles, 10% waste, 6 per box. Boxes?" } else if level == 6 { "Job 6: floor 5 x 3 m, 20 cm tiles, 10% waste. How many tiles?" } else if level == 7 { "Job 7: floor 8 x 5 m, 30 cm tiles, 15% waste. How many tiles?" } else if level == 8 { "Job 8: floor 10 x 8 m, 45 cm tiles, 10% waste, 6 per box. Boxes?" } else { "" }

## Hand-checked: 4/0.25=16; 6/0.09x1.1=73.33->74; 12/0.09x1.1=146.67
## ->147 tiles, 147/12->13 boxes; 5/0.04x1.1=137.5->138;
## 20/0.2025x1.1=108.64->109 tiles, 109/6->19 boxes; 15/0.04x1.1=412.5
## ->413; 40/0.09x1.15=511.11->512; 80/0.2025x1.1=434.57->435 tiles,
## 435/6->73 boxes.
job_answer : U64 -> U64
job_answer = |level| if level == 1 { 16 } else if level == 2 { 74 } else if level == 3 { 13 } else if level == 4 { 138 } else if level == 5 { 19 } else if level == 6 { 413 } else if level == 7 { 512 } else if level == 8 { 73 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 3 or level == 5 or level == 8 { "boxes" } else { "tiles" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "One 50 cm tile covers 0.5 x 0.5 = 0.25 square metres." } else if level == 2 { "One 30 cm tile covers 0.09 square metres; floor is 6." } else if level == 3 { "Floor is 12 square metres; one tile covers 0.09." } else if level == 4 { "Floor is 5 square metres; one 20 cm tile covers 0.04." } else if level == 5 { "Floor is 20 square metres; one 45 cm tile covers 0.2025." } else if level == 6 { "Floor is 15 square metres; one tile covers 0.04." } else if level == 7 { "Floor is 40 square metres; one tile covers 0.09." } else if level == 8 { "Floor is 80 square metres; one tile covers 0.2025." } else { "" }
} else if which == 2 {
    if level == 1 { "No waste: just divide the floor area by one tile." } else if level == 2 { "Before waste: 6 / 0.09 = 66.67 tiles." } else if level == 3 { "Before waste: 12 / 0.09 = 133.33 tiles." } else if level == 4 { "Before waste: 5 / 0.04 = 125 tiles." } else if level == 5 { "Before waste: 20 / 0.2025 = 98.77 tiles." } else if level == 6 { "Before waste: 15 / 0.04 = 375 tiles." } else if level == 7 { "Before waste: 40 / 0.09 = 444.44 tiles." } else if level == 8 { "Before waste: 80 / 0.2025 = 395.06 tiles." } else { "" }
} else {
    if level == 1 { "Divide 4 by 0.25; it comes out exact." } else if level == 2 { "Multiply by 1.10 for waste, then round up." } else if level == 3 { "x1.10 then round up gives 147 tiles; divide by 12, round up." } else if level == 4 { "Multiply 125 by 1.10, then round up." } else if level == 5 { "x1.10 then round up gives 109 tiles; divide by 6, round up." } else if level == 6 { "Multiply 375 by 1.10, then round up." } else if level == 7 { "Multiply by 1.15 for waste, then round up." } else if level == 8 { "x1.10 then round up gives 435 tiles; divide by 6, round up." } else { "" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_pick: m.prev_pick,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_status: m.prev_status,
        has_prev: Bool.False,
        ok: Bool.True,
        extra_lines: [],
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
    extra_lines: [],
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

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    extra_lines: [],
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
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
    message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = save_prev(model)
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
        { ..model, ok: Bool.False, extra_lines: [], message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder.",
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
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.",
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
                extra_lines: [],
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 floors - order the exact tiles, no shortage, no waste.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator rows untouched while idle (records stay
## exact), game rows plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row)
}

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status and the
## one-step undo state, so host saves restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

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
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    restored = { ..m,
        game_level: Portions.amount(Commands.arg(words, 1), 0),
        game_score: Portions.amount(Commands.arg(words, 2), 0),
        game_lives: Portions.amount(Commands.arg(words, 3), 0),
        game_tries: Portions.amount(Commands.arg(words, 4), 0),
        game_pick: Portions.amount(Commands.arg(words, 5), 0),
        game_hints: Portions.amount(Commands.arg(words, 6), 0),
        game_streak: Portions.amount(Commands.arg(words, 7), 0),
        game_status: Portions.amount(Commands.arg(words, 8), 0),
        prev_level: Portions.amount(Commands.arg(words, 9), 0),
        prev_score: Portions.amount(Commands.arg(words, 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, 15), 0),
        prev_status: Portions.amount(Commands.arg(words, 16), 0),
        has_prev: Portions.amount(Commands.arg(words, 17), 0) == 1,
        ok: Bool.True,
        extra_lines: [],
    }
    { ..restored, message: score_text(restored) }
}

split_game : Str -> { base : Str, game_words : List(Str) }
split_game = |text| {
    nl_parts = Str.split_on(text, "\ngame ")
    sp_parts = Str.split_on(text, " game ")
    if List.len(nl_parts) == 2 {
        { base: Commands.arg(nl_parts, 0), game_words: Str.split_on("game ${Commands.arg(nl_parts, 1)}", " ") }
    } else if Str.starts_with(text, "game ") {
        { base: "", game_words: Str.split_on(text, " ") }
    } else if List.len(sp_parts) == 2 {
        { base: Commands.arg(sp_parts, 0), game_words: Str.split_on("game ${Commands.arg(sp_parts, 1)}", " ") }
    } else {
        { base: text, game_words: [] }
    }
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

snapshot_body : Model -> Str
snapshot_body = |model| {
    base = snapshot_base(model)
    if model.game_status == 0 {
        base
    } else if base == "" {
        game_text(model)
    } else if Str.contains(base, "\n") {
        "${base}\n${game_text(model)}"
    } else {
        "${base} ${game_text(model)}"
    }
}

restore_body : Str -> Model
restore_body = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}

## Oracles: the filed worked example (3 x 4 m floor, 30 x 30 cm tiles, 10%
## waste -> 147 tiles: 12 / 0.09 = 133.33, x 1.1 = 146.67, rounded up),
## exact coverage, and the grout model (2.40 L for 3 mm joints 10 mm deep).
expect lines(example(init(0))) == ["Tiles: 147", "Boxes: 13", "Grout: 2.40 L"]
expect lines(restore_body("tile 1 1 100 0 1 1 1")) == ["Tiles: 1", "Boxes: 1", "Grout: 0.00 L"]
expect lines(restore_body("tile 2 2 50 0 5 10 4")) == ["Tiles: 16", "Boxes: 4", "Grout: 0.80 L"]
expect !restore_body("tile 0 4 30 10 3 10 12").ok
expect !restore_body("tile 3 4 0 10 3 10 12").ok
expect !restore_body("tile 3 4 30 101 3 10 12").ok
expect !restore_body("tile 3 4 30 10 0 10 12").ok
expect !restore_body("tile 3 4 30 10 3 10 0").ok
expect !restore_body("tile 3 4 30.5 10 3 10 12").ok
expect !restore_body("tile 3 4 30").ok
expect snapshot_body(restore_body("tile 1 2 3 4 5 6 7")) == "tile 1.00 2.00 3 4 5 6 7"
expect snapshot_body(update(example(init(0)), 1, "tile bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "tile bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("drive 12:00 1 1 1") == init(0)
expect restore_body("") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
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
        and s1.ok and snapshot_body(s1) == "tile 2.50 2.00 20 10 3 8 25"
        and !update(s1, 1, "sample unknown").ok
        and m1.ok and m4.ok and snapshot_body(m4) == "tile 2.50 2.00 20 10 3 8 25"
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
    u1.ok and snapshot_body(u1) == "tile 2.00 2.00 50 0 5 10 4"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "tile 2.00 2.00 50 0 5 10 4"
        and r2.ok and snapshot_body(r2) == "tile 3.00 4.00 30 10 3 10 12"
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
## 125+160+195+230+265+300+335+370 = 1980 with no misses or hints);
## the calculator then clears the campaign, next restarts it, and the
## campaign snapshot round-trips while legacy snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 16"), 1, "answer 74"), 1, "answer 13"), 1, "answer 138"), 1, "answer 19"), 1, "answer 413"), 1, "answer 512"), 1, "answer 73")
    calc = update(won, 1, "tile 2 2 50 0 5 10 4")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(records(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
        and calc.game_status == 0 and lines(calc) == ["Tiles: 16", "Boxes: 4", "Grout: 0.80 L"]
        and snapshot_body(example(init(0))) == "tile 3.00 4.00 30 10 3 10 12"
        and display_lines(example(init(0))) == lines(example(init(0)))
}

## Challenge oracle: miss costs a try, hint shaves the award, undo takes
## back one move, +/- sets the pick, a bare number commits, the
## calculator is paused mid-job, and quit returns to the calculator.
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
        and m4.game_hints == 0 and m4.game_tries == 2
        and m5.game_level == 2 and m5.game_score == 100
        and p1.game_pick == 1 and bare.game_level == 2
        and Str.contains(view(m1), "[Answer]")
        and is_clean_ascii_78(stdio_view(m1))
        and snapshot_body(restore_body(snapshot_body(m2))) == snapshot_body(m2)
        and !paused_calc.ok and paused_calc.game_status == 1
        and quit.game_status == 0 and lines(quit) == lines(example(init(0)))
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try); nine misses end the campaign, and
## undo after the loss revives the last move.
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
        and update(lost, 1, "undo").game_status == 1
        and snapshot_body(restore_body(snapshot_body(lost))) == snapshot_body(lost)
}
