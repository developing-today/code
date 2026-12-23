import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace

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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| ascii_view(model)

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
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
}

title = "Tile & Grout Calculator"
app_id = "tile-grout-calc"
help = "Enter floor length and width in metres, tile size in centimetres, waste percent, joint width and depth in millimetres and tiles per box. Try tile 3 4 30 10 3 10 12"
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare, undo, redo, export csv|md|json|graph."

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
}

example : Model -> Model
example = |model| apply(model, ["tile", "3", "4", "30", "10", "3", "10", "12"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match arg(words, 0) {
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
    length_m = Portions.amount(arg(words, 1), 2)
    width_m = Portions.amount(arg(words, 2), 2)
    tile_cm = Portions.amount(arg(words, 3), 0)
    waste = Portions.amount(arg(words, 4), 0)
    joint_mm = Portions.amount(arg(words, 5), 0)
    depth_mm = Portions.amount(arg(words, 6), 0)
    per_box = Portions.amount(arg(words, 7), 0)
    if arg(words, 0) != "tile" or List.len(words) != 8 {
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
apply = |model, words| match parse_tile(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(spec) => {
        next = {
            ..model,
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
    target = arg(words, 1)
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
handle_preset = |model, words| {
    sub = arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "save" {
        current = snapshot(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, current, summary_text(model)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, extra_lines: [], message: "Enter a preset name after preset save." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Saved preset ${Str.trim(name)}." }
            }
        }
    } else if sub == "load" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset load <name>" }
        } else {
            match Workspace.load_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => apply_workspace_snapshot(model, workspace, "Loaded preset ${Str.trim(name)}.")
            }
        }
    } else if sub == "del" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset del <name>" }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Deleted preset ${Str.trim(name)}." }
            }
        }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." }
    }
}

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use presets with no arguments." }
    } else {
        saved = Workspace.list_presets(model.workspace)
        if List.is_empty(saved) {
            { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: "Use preset save <name> to save the current calculation." }
        } else {
            rows = List.map(saved, |p| "${p.name}: ${p.input} -> ${p.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(saved))} saved preset(s)." }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        if List.is_empty(recent) {
            { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: "Run a calculation to record history." }
        } else {
            rows = List.map(recent, |e| "#${U64.to_str(e.seq)} ${e.input} -> ${e.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(recent))} history entry(ies), newest first." }
        }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        workspace = Workspace.clear_history(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared history." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use history or history clear." }
    }
}

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| {
    recent = Workspace.recent_entries(model.workspace)
    match List.get(recent, 0) {
        Ok(latest) if latest.input == current => latest
        _ => { seq: 0, label: current, input: current, summary }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        workspace = Workspace.clear_slots(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared comparison slots A and B." }
    } else if List.len(words) == 3 and (slot == "a" or slot == "b") {
        seq = Portions.amount(arg(words, 2), 0)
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
        current = snapshot(model)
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
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: (empty)"
    Pinned(e) => "Slot ${label}: #${U64.to_str(e.seq)} ${e.input} -> ${e.summary}"
}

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
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use undo with no arguments." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to undo." }
            Ok(workspace) => {
                msg = if workspace.active.input == "" { "Undid to empty state." } else { "Undid to ${workspace.active.input}." }
                apply_workspace_snapshot(model, workspace, msg)
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use redo with no arguments." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to redo." }
            Ok(workspace) => {
                msg = if workspace.active.input == "" { "Redid to empty state." } else { "Redid to ${workspace.active.input}." }
                apply_workspace_snapshot(model, workspace, msg)
            }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
    } else {
        match arg(words, 1) {
            "csv" => {
                out = Workspace.to_csv(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as CSV." }
            }
            "md" => {
                out = Workspace.to_markdown(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as Markdown." }
            }
            "json" => {
                out = Workspace.to_json(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as JSON." }
            }
            "graph" => {
                out = Workspace.to_graph_records(model.workspace, app_id)
                rows = if out == "" { ["(no graph records)"] } else { Str.split_on(out, "\n") }
                { ..model, ok: Bool.True, extra_lines: rows, message: "Exported workspace as ID-graph records." }
            }
            _ => { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
        }
    }
}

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
    body = if model.ok {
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

snapshot : Model -> Str
snapshot = |m| if m.length_m == 0 { "" } else {
    "tile ${hundredths(m.length_m)} ${hundredths(m.width_m)} ${m.tile_cm.to_str()} ${m.waste.to_str()} ${m.joint_mm.to_str()} ${m.depth_mm.to_str()} ${m.per_box.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "tile ") { update(init(0), 1, text) } else { init(0) }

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
        and Str.contains(arg(lines(h), 0), "#2 tile 3.00 4.00 30 10 3 10 12")
        and Str.contains(arg(lines(h), 1), "#1 tile 2.00 2.00 50 0 5 10 4")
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
