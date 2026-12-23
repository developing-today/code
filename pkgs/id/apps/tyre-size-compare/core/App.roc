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

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

signed1 : U64, U64 -> Str
signed1 = |a, b| if a >= b { "+${decimal1(a - b)}" } else { "-${decimal1(b - a)}" }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Compare tyre sizes. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

title = "Tyre Size Comparator"
app_id = "tyre-size-compare"
help = "Enter compare 225 65 17 235 60 17 100 to compare 225/65R17 with 235/60R17 at 100 km/h."
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare (slots), undo, redo, export csv|md|json|graph."

builtin_samples : List({ name : Str, cmd : Str, note : Str })
builtin_samples = [
    { name: "suv-plus1", cmd: "compare 225 65 17 235 55 18 100", note: "SUV 17 to 18 inch wheel swap" },
    { name: "sedan", cmd: "compare 205 55 16 225 45 17 100", note: "Compact sedan low-profile upgrade" },
    { name: "truck", cmd: "compare 265 70 17 285 70 17 100", note: "Pickup upsize for clearance" },
    { name: "winter", cmd: "compare 235 45 18 215 55 17 100", note: "Narrower winter wheel package" },
]

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

example : Model -> Model
example = |model| apply(model, ["compare", "225", "65", "17", "235", "60", "17", "100"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match arg(words, 0) {
    "samples" => handle_samples(model, words)
    "sample" => handle_sample(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" if List.len(words) == 1 => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => apply(model, words)
}

canonical_compare_words : List(Str) -> Try(List(Str), Str)
canonical_compare_words = |words| {
    if arg(words, 0) != "compare" or List.len(words) != 8 {
        Err("Try compare 225 65 17 235 60 17 100: width, aspect and rim for both tyres, then speed in km/h.")
    } else if tyre_ok(words, 1) and tyre_ok(words, 4) and num_ok(arg(words, 7), 1, 300) {
        Ok([
            "compare",
            num(arg(words, 1)).to_str(),
            num(arg(words, 2)).to_str(),
            num(arg(words, 3)).to_str(),
            num(arg(words, 4)).to_str(),
            num(arg(words, 5)).to_str(),
            num(arg(words, 6)).to_str(),
            num(arg(words, 7)).to_str(),
        ])
    } else {
        Err("Use widths of 100 to 400 mm, aspects of 20 to 90, rims of 10 to 30 inches and a speed of 1 to 300 km/h.")
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match canonical_compare_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(canon) => {
        next = { ..model, words: canon, ok: Bool.True, extra_lines: [], message: "Tyres compared." }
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
        match canonical_compare_words(Str.split_on(workspace.active.input, " ")) {
            Ok(canon) => { ..model, words: canon, workspace, ok: Bool.True, extra_lines: [], message: msg }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "Use sample suv-plus1|sedan|truck|winter." }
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
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a comparison before saving a preset." }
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
            { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: "Use preset save <name> to save the current comparison." }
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
            { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: "Run a comparison to record history." }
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
        seq = num(arg(words, 2))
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
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a comparison before pinning a slot." }
        } else {
            entry = active_entry(model, current, summary_text(model))
            if slot == "a" {
                workspace = Workspace.pin_slot_a(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current comparison to slot A." }
            } else {
                workspace = Workspace.pin_slot_b(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current comparison to slot B." }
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
handle_compare = |model, _words| {
    ws = model.workspace
    row_a = format_slot("A", ws.slot_a)
    row_b = format_slot("B", ws.slot_b)
    if Workspace.has_comparison(ws) {
        diff_lines = match (ws.slot_a, ws.slot_b) {
            (Pinned(a), Pinned(b)) => compare_slot_deltas(a.input, b.input)
            _ => ["Delta: Incomplete"]
        }
        { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], diff_lines), message: "Comparing pinned slots A and B." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
    }
}

compare_slot_deltas : Str, Str -> List(Str)
compare_slot_deltas = |input_a, input_b| {
    if input_a == input_b {
        ["Delta: Same input"]
    } else {
        match (canonical_compare_words(Str.split_on(input_a, " ")), canonical_compare_words(Str.split_on(input_b, " "))) {
            (Ok(wa), Ok(wb)) => {
                new_a = diameter(wa, 4)
                new_b = diameter(wb, 4)
                spd_a = num(arg(wa, 7)) * 10 * new_a / diameter(wa, 1)
                spd_b = num(arg(wb, 7)) * 10 * new_b / diameter(wb, 1)
                ["Delta (B - A): New dia ${signed1(new_b, new_a)} mm, Actual speed ${signed1(spd_b, spd_a)} km/h"]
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

tyre_ok : List(Str), U64 -> Bool
tyre_ok = |words, base| num_ok(arg(words, base), 100, 400) and num_ok(arg(words, base + 1), 20, 90) and num_ok(arg(words, base + 2), 10, 30)

## Overall diameter in tenths of a millimetre: the rim contributes
## rim_inches * 254 tenths, and each sidewall contributes
## width * aspect / 10 tenths (width in mm times aspect percent).
diameter : List(Str), U64 -> U64
diameter = |words, base| num(arg(words, base + 2)) * 254 + 2 * (num(arg(words, base)) * num(arg(words, base + 1)) / 10)

sidewall : List(Str), U64 -> U64
sidewall = |words, base| num(arg(words, base)) * num(arg(words, base + 1)) / 10

## Circumference in tenths of a millimetre, using pi * 10000 = 31416.
circumference : U64 -> U64
circumference = |dia| dia * 31416 / 10000

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        old_dia = diameter(model.words, 1)
        new_dia = diameter(model.words, 4)
        speed = num(arg(model.words, 7))
        actual_tenths = speed * 10 * new_dia / old_dia
        pct_tenths = if new_dia >= old_dia { (new_dia - old_dia) * 1000 / old_dia } else { (old_dia - new_dia) * 1000 / old_dia }
        pct = if new_dia >= old_dia { "+${decimal1(pct_tenths)}" } else { "-${decimal1(pct_tenths)}" }
        [
            "Current diameter: ${decimal1(old_dia)} mm (sidewall ${decimal1(sidewall(model.words, 1))} mm, circumference ${decimal1(circumference(old_dia))} mm)",
            "New diameter: ${decimal1(new_dia)} mm (sidewall ${decimal1(sidewall(model.words, 4))} mm, circumference ${decimal1(circumference(new_dia))} mm)",
            "Diameter change: ${signed1(new_dia, old_dia)} mm (${pct}%)",
            "At ${speed.to_str()} km/h indicated, actual speed is ${decimal1(actual_tenths)} km/h.",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| {
    if List.is_empty(m.words) {
        ""
    } else {
        old_dia = diameter(m.words, 1)
        new_dia = diameter(m.words, 4)
        speed = num(arg(m.words, 7))
        actual_tenths = speed * 10 * new_dia / old_dia
        "Old ${decimal1(old_dia)} mm | New ${decimal1(new_dia)} mm | Actual ${decimal1(actual_tenths)} km/h"
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model)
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
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "compare ") { update(init(0), 1, text) } else { init(0) }

## Oracles: by hand — 225/65R17 has a 146.2 mm sidewall (225 * 65 / 100,
## truncated to tenths) and a 431.8 + 292.4 = 724.2 mm diameter;
## 235/60R17 has a 141.0 mm sidewall and a 713.8 mm diameter, 10.4 mm
## smaller, so at 100 km/h indicated the actual speed is
## 100 * 713.8 / 724.2 = 98.5 km/h and the change is -1.4 percent.
expect lines(example(init(0))) == ["Current diameter: 724.2 mm (sidewall 146.2 mm, circumference 2275.1 mm)", "New diameter: 713.8 mm (sidewall 141.0 mm, circumference 2242.4 mm)", "Diameter change: -10.4 mm (-1.4%)", "At 100 km/h indicated, actual speed is 98.5 km/h."]
expect !update(init(0), 1, "compare 225 65 17 235 60 17 0").ok
expect !update(init(0), 1, "compare 99 65 17 235 60 17 100").ok
expect !update(init(0), 1, "compare 225 19 17 235 60 17 100").ok
expect !update(init(0), 1, "compare 225 65 9 235 60 17 100").ok
expect !update(init(0), 1, "compare 225 65 17 235 60 17 301").ok
expect !update(init(0), 1, "compare 225 65 17").ok
expect snapshot(restore("compare 0225 65 17 235 60 17 100")) == "compare 225 65 17 235 60 17 100"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("garbage input") == init(0)
expect restore("") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(records(example(init(0))), "713.8 mm")
expect Str.contains(view(example(init(0))), "Tyre Size Comparator")
expect Str.contains(stdio_view(example(init(0))), "713.8 mm")

## Workspace oracle: built-in featured samples and custom presets save/load/list/del.
expect {
    s0 = update(init(0), 1, "samples")
    s1 = update(s0, 1, "sample sedan")
    m1 = update(s1, 1, "preset save sedan")
    m2 = update(m1, 1, "example")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load sedan")
    m5 = update(m4, 1, "preset del sedan")
    m6 = update(m5, 1, "presets")
    List.len(lines(s0)) == 4
        and s1.ok and snapshot(s1) == "compare 205 55 16 225 45 17 100"
        and !update(s1, 1, "sample unknown").ok
        and m1.ok and m4.ok and snapshot(m4) == "compare 205 55 16 225 45 17 100"
        and List.any(lines(m3), |l| Str.contains(l, "sedan:"))
        and m5.ok and lines(m6) == ["No saved presets."]
        and !update(m5, 1, "preset load sedan").ok
}

## Workspace oracle: history newest-first, clear, pin by seq, and bare compare deltas.
expect {
    m1 = update(init(0), 1, "compare 205 55 16 225 45 17 100")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    pin_gone = update(cleared, 1, "pin a 1")
    unpinned = update(cleared, 1, "pin clear")
    List.len(lines(h)) == 2
        and Str.contains(arg(lines(h), 0), "#2 compare 225 65 17 235 60 17 100")
        and Str.contains(arg(lines(h), 1), "#1 compare 205 55 16 225 45 17 100")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta (B - A): New dia +"))
        and cleared.ok and !pin_gone.ok
        and unpinned.ok and !Workspace.has_comparison(unpinned.workspace)
}

## Workspace oracle: undo/redo restores active calculation and handles empty stacks.
expect {
    m1 = update(init(0), 1, "compare 205 55 16 225 45 17 100")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "compare 205 55 16 225 45 17 100"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "compare 205 55 16 225 45 17 100"
        and r2.ok and snapshot(r2) == "compare 225 65 17 235 60 17 100"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:tyre-size-compare:preset:daily")
}

## ASCII view oracle: escape-free printable ASCII wrapped to <= 78 columns across views.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    m_err = update(m1, 1, "compare 99 65 17 235 60 17 100")
    m_js = update(m1, 1, "export json")
    m_gr = update(m1, 1, "export graph")
    is_clean_ascii_78(stdio_view(init(0)))
        and is_clean_ascii_78(stdio_view(m1))
        and is_clean_ascii_78(stdio_view(m_err))
        and is_clean_ascii_78(stdio_view(m_js))
        and is_clean_ascii_78(stdio_view(m_gr))
        and sanitize_ascii("ok\u(001b)[31m!\t€") == "ok! ?"
}
