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

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

signed_u64 : U64, U64 -> Str
signed_u64 = |a, b| if a >= b { "+${(a - b).to_str()}" } else { "-${(b - a).to_str()}" }

signed1 : U64, U64 -> Str
signed1 = |a, b| if a >= b { "+${decimal1(a - b)}" } else { "-${decimal1(b - a)}" }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 200 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Use yield, size or flush. ${help} ${workspace_help}" }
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

title = "Rainwater Harvesting Calculator"
app_id = "rain-harvest-calc"
help = "Enter yield 50 20 90 for a catchment yield, size 100 14 for storage, or flush 50 for a first-flush volume."
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare, undo, redo, export csv|md|json|graph."

builtin_samples : List({ name : Str, cmd : Str, note : Str })
builtin_samples = [
    { name: "shed", cmd: "yield 25 15 85", note: "Garden shed catchment yield" },
    { name: "house", cmd: "yield 120 25 90", note: "House roof storm yield" },
    { name: "dry-spell", cmd: "size 100 14", note: "Two-week garden storage target" },
    { name: "diverter", cmd: "flush 50", note: "First-flush volume for 50 m2" },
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
example = |model| apply(model, ["yield", "50", "20", "90"])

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

parse_rain_words : List(Str) -> Try({ canon : List(Str), msg : Str }, Str)
parse_rain_words = |words| {
    if arg(words, 0) == "yield" {
        area = Portions.amount(arg(words, 1), 1)
        rain = Portions.amount(arg(words, 2), 1)
        efficiency = Portions.amount(arg(words, 3), 0)
        if List.len(words) != 4 {
            Err("Enter yield, then roof area in m2, rainfall in mm and efficiency percent.")
        } else if area == Portions.invalid or area < 1 {
            Err("Enter a roof area above 0 m2 with up to one decimal place.")
        } else if rain == Portions.invalid or rain < 1 {
            Err("Enter rainfall above 0 mm with up to one decimal place.")
        } else if efficiency == Portions.invalid or efficiency < 1 or efficiency > 100 {
            Err("Enter a whole efficiency percentage from 1 to 100.")
        } else {
            Ok({ canon: ["yield", decimal1(area), decimal1(rain), efficiency.to_str()], msg: "Catchment yield computed." })
        }
    } else if arg(words, 0) == "size" {
        daily = Portions.amount(arg(words, 1), 0)
        days = Portions.amount(arg(words, 2), 0)
        if List.len(words) != 3 {
            Err("Enter size, then daily use in litres and dry days to cover.")
        } else if daily == Portions.invalid or daily < 1 or daily > 100000 {
            Err("Enter daily use from 1 to 100000 litres.")
        } else if days == Portions.invalid or days < 1 or days > 365 {
            Err("Enter a dry spell from 1 to 365 days.")
        } else {
            Ok({ canon: ["size", daily.to_str(), days.to_str()], msg: "Storage sized." })
        }
    } else if arg(words, 0) == "flush" {
        area = Portions.amount(arg(words, 1), 1)
        if List.len(words) != 2 {
            Err("Enter flush, then roof area in m2.")
        } else if area == Portions.invalid or area < 1 {
            Err("Enter a roof area above 0 m2 with up to one decimal place.")
        } else {
            Ok({ canon: ["flush", decimal1(area)], msg: "First-flush volume computed." })
        }
    } else {
        Err("Try yield 50 20 90, size 100 14 or flush 50.")
    }
}

## Areas and rainfall are fixed point tenths (Portions, one decimal
## place). One millimetre of rain on one square metre is one litre, so
## the yield in tenths of a litre is area * rain * efficiency / 1000.
apply : Model, List(Str) -> Model
apply = |model, words| match parse_rain_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(parsed) => {
        next = { ..model, words: parsed.canon, ok: Bool.True, extra_lines: [], message: parsed.msg }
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
        match parse_rain_words(Str.split_on(workspace.active.input, " ")) {
            Ok(parsed) => { ..model, words: parsed.canon, workspace, ok: Bool.True, extra_lines: [], message: msg }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "Use sample shed|house|dry-spell|diverter." }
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
                _ => ["Delta: Incomplete"]
            }
            { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], diff_lines), message: "Comparing pinned slots A and B." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
        }
    }
}

yield_tenths : List(Str) -> U64
yield_tenths = |words| {
    area = Portions.amount(arg(words, 1), 1)
    rain = Portions.amount(arg(words, 2), 1)
    efficiency = Portions.amount(arg(words, 3), 0)
    (area * rain * efficiency + 500) / 1000
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Delta: Same input"]
    } else {
        wa = Str.split_on(input_a, " ")
        wb = Str.split_on(input_b, " ")
        va = arg(wa, 0)
        vb = arg(wb, 0)
        if va != vb {
            ["Delta: Different modes (${va} vs ${vb})"]
        } else if va == "yield" {
            ["Delta (B - A): Yield ${signed1(yield_tenths(wb), yield_tenths(wa))} litres"]
        } else if va == "size" {
            need_a = Portions.amount(arg(wa, 1), 0) * Portions.amount(arg(wa, 2), 0)
            need_b = Portions.amount(arg(wb, 1), 0) * Portions.amount(arg(wb, 2), 0)
            bar_a = (need_a + 199) / 200
            bar_b = (need_b + 199) / 200
            ["Delta (B - A): Storage ${signed_u64(need_b, need_a)} litres, Barrels ${signed_u64(bar_b, bar_a)}"]
        } else if va == "flush" {
            fa = Portions.amount(arg(wa, 1), 1) / 2
            fb = Portions.amount(arg(wb, 1), 1) / 2
            ["Delta (B - A): First-flush ${signed1(fb, fa)} litres"]
        } else {
            ["Delta: Different inputs"]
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

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if arg(model.words, 0) == "yield" {
        ["Catchment yield: ${decimal1(yield_tenths(model.words))} litres"]
    } else if arg(model.words, 0) == "size" {
        daily = Portions.amount(arg(model.words, 1), 0)
        days = Portions.amount(arg(model.words, 2), 0)
        needed = daily * days
        barrels = (needed + 199) / 200
        ["Storage needed: ${needed.to_str()} litres", "200-litre barrels: ${barrels.to_str()}"]
    } else {
        area = Portions.amount(arg(model.words, 1), 1)
        ["First-flush diversion: ${decimal1(area / 2)} litres"]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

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
restore = |text| if Str.starts_with(text, "yield ") or Str.starts_with(text, "size ") or Str.starts_with(text, "flush ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand-computed catchment arithmetic (50 m2 * 20 mm * 90% =
## 900 litres; the first 0.5 mm over 50 m2 is 25 litres) and a 14-day
## garden target (100 litres a day needs 1400 litres, seven 200-litre
## barrels), plus round-trip equality.
expect lines(example(init(0))) == ["Catchment yield: 900.0 litres"]
expect lines(update(init(0), 1, "yield 100 10 100")) == ["Catchment yield: 1000.0 litres"]
expect lines(update(init(0), 1, "size 100 14")) == ["Storage needed: 1400 litres", "200-litre barrels: 7"]
expect lines(update(init(0), 1, "size 50 3")) == ["Storage needed: 150 litres", "200-litre barrels: 1"]
expect lines(update(init(0), 1, "flush 50")) == ["First-flush diversion: 25.0 litres"]
expect !update(init(0), 1, "yield 0 20 90").ok
expect !update(init(0), 1, "yield 50 20 0").ok
expect !update(init(0), 1, "size 100 366").ok
expect !update(init(0), 1, "flush 0").ok
expect snapshot(restore("yield 50 20 90")) == "yield 50.0 20.0 90"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "size 100 14"))) == update(init(0), 1, "size 100 14")
expect restore("unknown cmd") == init(0)
expect restore("") == init(0)
expect Str.contains(records(update(init(0), 1, "size 100 14")), "1400 litres")
expect Str.contains(view(example(init(0))), "Rainwater Harvesting Calculator")
expect Str.contains(stdio_view(example(init(0))), "900.0 litres")

## Workspace oracle: built-in featured samples and custom presets save/load/list/del.
expect {
    s0 = update(init(0), 1, "samples")
    s1 = update(s0, 1, "sample house")
    m1 = update(s1, 1, "preset save house")
    m2 = update(m1, 1, "size 100 14")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load house")
    m5 = update(m4, 1, "preset del house")
    m6 = update(m5, 1, "presets")
    List.len(lines(s0)) == 4
        and s1.ok and snapshot(s1) == "yield 120.0 25.0 90"
        and !update(s1, 1, "sample unknown").ok
        and m1.ok and m4.ok and snapshot(m4) == "yield 120.0 25.0 90"
        and List.any(lines(m3), |l| Str.contains(l, "house:"))
        and m5.ok and lines(m6) == ["No saved presets."]
        and !update(m5, 1, "preset load house").ok
}

## Workspace oracle: history newest-first, clear, pin by seq, A/B compare with deltas.
expect {
    m1 = update(init(0), 1, "yield 50 20 90")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "yield 100 20 90")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    m5 = update(m4, 1, "size 100 14")
    m6 = update(m5, 1, "pin b")
    cmp_mixed = update(m6, 1, "compare")
    cleared = update(m6, 1, "history clear")
    pin_gone = update(cleared, 1, "pin a 1")
    unpinned = update(cleared, 1, "pin clear")
    List.len(lines(h)) == 2
        and Str.contains(arg(lines(h), 0), "#2 yield 100.0 20.0 90")
        and Str.contains(arg(lines(h), 1), "#1 yield 50.0 20.0 90")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta (B - A): Yield +900.0 litres"))
        and List.any(lines(cmp_mixed), |l| Str.contains(l, "Different modes (yield vs size)"))
        and cleared.ok and !pin_gone.ok
        and unpinned.ok and !Workspace.has_comparison(unpinned.workspace)
}

## Workspace oracle: undo/redo restores active calculation and handles empty stacks.
expect {
    m1 = update(init(0), 1, "size 100 14")
    m2 = update(m1, 1, "flush 50")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "size 100 14"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "size 100 14"
        and r2.ok and snapshot(r2) == "flush 50.0"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save roof")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:rain-harvest-calc:preset:roof")
}

## ASCII view oracle: escape-free printable ASCII wrapped to <= 78 columns across views.
expect {
    m1 = update(example(init(0)), 1, "preset save roof")
    m_err = update(m1, 1, "yield 0 20 90")
    m_js = update(m1, 1, "export json")
    m_gr = update(m1, 1, "export graph")
    is_clean_ascii_78(stdio_view(init(0)))
        and is_clean_ascii_78(stdio_view(m1))
        and is_clean_ascii_78(stdio_view(m_err))
        and is_clean_ascii_78(stdio_view(m_js))
        and is_clean_ascii_78(stdio_view(m_gr))
        and sanitize_ascii("ok\u(001b)[31m!\t€") == "ok! ?"
}
