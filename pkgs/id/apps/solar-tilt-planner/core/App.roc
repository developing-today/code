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

ViewMode : [
    Calc,
    Seasons,
    Ascii,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

PlanParams : {
    lat : U64,
    offset : U64,
}

Model : {
    params : Try(PlanParams, [Empty]),
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Solar Tilt Planner"
app_id = "solar-tilt-planner"
help = "Enter plan 40 5 for latitude 40 degrees, 5 degrees east of the time-zone meridian."
workspace_help = "Workspace: seasons, ascii, preset save/load/del/defaults, presets, history [clear], pin a|b [seq], pins clear, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (seasons, ascii, presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| sanitize_ascii_lines(Panel.text(panel(model)), 78)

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

init : U64 -> Model
init = |_seed| {
    params: Err(Empty),
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Plan a panel tilt. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["plan", "40", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_plan(model, words)
}

parse_plan : List(Str) -> Try(PlanParams, Str)
parse_plan = |words| {
    if arg(words, 0) != "plan" or List.len(words) != 3 {
        Err("Try plan 40 5: latitude in degrees, then degrees east of the time-zone meridian.")
    } else if num_ok(arg(words, 1), 1, 70) and num_ok(arg(words, 2), 0, 60) {
        Ok({ lat: num(arg(words, 1)), offset: num(arg(words, 2)) })
    } else {
        Err("Use a latitude of 1 to 70 degrees and an east offset of 0 to 60 degrees.")
    }
}

format_plan_cmd : PlanParams -> Str
format_plan_cmd = |p| "plan ${p.lat.to_str()} ${p.offset.to_str()}"

apply_plan : Model, List(Str) -> Model
apply_plan = |model, words| match parse_plan(words) {
    Err(msg) => { ..model, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_plan_cmd(p)
        summary = compact_summary(p)
        ws = Workspace.finish_calculation(model.workspace, "plan", { input, summary })
        {
            ..model,
            params: Ok(p),
            workspace: ws,
            mode: Calc,
            ok: Bool.True,
            message: "Tilt planned.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, params: Err(Empty), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_plan(Str.split_on(ws.active.input, " ")) {
            Ok(p) => { ..model, params: Ok(p), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| match arg(words, 0) {
    "preset" => Ok(handle_preset(model, words))
    "presets" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Presets, ok: Bool.True, message: presets_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: presets" })
        }
    "history" => Ok(handle_history(model, words))
    "pin" => Ok(handle_pin(model, words))
    "pins" =>
        if List.len(words) == 2 and arg(words, 1) == "clear" {
            Ok({ ..model, workspace: Workspace.clear_slots(model.workspace), mode: Compare, ok: Bool.True, message: "Cleared pinned comparison slots A and B." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: pins clear" })
        }
    "compare" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Compare, ok: Bool.True, message: compare_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: compare" })
        }
    "undo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.undo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to undo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Undid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Undid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: undo" })
        }
    "redo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.redo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to redo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Redid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Redid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: redo" })
        }
    "seasons" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Seasons, ok: Bool.True, message: "Seasonal tilt and noon altitude estimates." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: seasons" })
        }
    "ascii" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Ascii, ok: Bool.True, message: "ASCII view ready (<= 78 cols)." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: ascii" })
        }
    "export" => Ok(handle_export(model, words))
    _ => Err(NotWorkspace)
}

seed_default_presets : Workspace.State -> Workspace.State
seed_default_presets = |ws| {
    defaults = [
        ("tropical", { lat: 15, offset: 0 }),
        ("temperate", { lat: 40, offset: 5 }),
        ("northern", { lat: 60, offset: 10 }),
    ]
    List.fold(defaults, ws, |acc, pair| {
        (name, p) = pair
        match Workspace.save_preset(acc, name, format_plan_cmd(p), compact_summary(p)) {
            Ok(next) => next
            Err(_) => acc
        }
    })
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    name = Str.join_with(List.drop_first(words, 2), " ")
    match arg(words, 1) {
        "defaults" =>
            if List.len(words) == 2 {
                ws = seed_default_presets(model.workspace)
                { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Loaded featured presets: tropical, temperate, northern." }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        "save" =>
            if Str.is_empty(model.workspace.active.input) {
                { ..model, ok: Bool.False, message: "Run a tilt plan before saving a preset." }
            } else {
                match Workspace.save_preset(model.workspace, name, model.workspace.active.input, model.workspace.active.summary) {
                    Err(_) => { ..model, ok: Bool.False, message: "Usage: preset save <name>" }
                    Ok(ws) => { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Saved preset '${Str.trim(name)}'." }
                }
            }
        "load" =>
            if Str.is_empty(Str.trim(name)) {
                { ..model, ok: Bool.False, message: "Usage: preset load <name>" }
            } else {
                match Workspace.load_preset(model.workspace, name) {
                    Err(_) => { ..model, ok: Bool.False, message: "Preset '${Str.trim(name)}' not found." }
                    Ok(ws) => load_active_fields(model, ws, "Loaded preset '${Str.trim(name)}'.")
                }
            }
        "del" =>
            if Str.is_empty(Str.trim(name)) {
                { ..model, ok: Bool.False, message: "Usage: preset del <name>" }
            } else {
                match Workspace.delete_preset(model.workspace, name) {
                    Err(_) => { ..model, ok: Bool.False, message: "Preset '${Str.trim(name)}' not found." }
                    Ok(ws) => { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Deleted preset '${Str.trim(name)}'." }
                }
            }
        _ => { ..model, ok: Bool.False, message: "Usage: preset save|load|del <name> | preset defaults" }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        { ..model, mode: History, ok: Bool.True, message: history_message(model.workspace) }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), mode: History, ok: Bool.True, message: "History cleared. Saved presets and pinned slots are kept." }
    } else {
        { ..model, ok: Bool.False, message: "Usage: history | history clear" }
    }
}

active_entry_for_pin : Workspace.State -> Try(Workspace.Entry, [NoActive])
active_entry_for_pin = |ws| {
    if Str.is_empty(ws.active.input) {
        Err(NoActive)
    } else {
        match List.get(Workspace.recent_entries(ws), 0) {
            Ok(latest) =>
                if latest.input == ws.active.input {
                    Ok(latest)
                } else {
                    Ok({ seq: ws.next_seq, label: "active", input: ws.active.input, summary: ws.active.summary })
                }
            Err(_) => Ok({ seq: ws.next_seq, label: "active", input: ws.active.input, summary: ws.active.summary })
        }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    count = List.len(words)
    if (count != 2 and count != 3) or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a [seq] | pin b [seq]" }
    } else if count == 3 {
        seq = Portions.amount(arg(words, 2), 0)
        if seq == Portions.invalid or seq == 0 {
            { ..model, ok: Bool.False, message: "Enter a positive history sequence number." }
        } else {
            side = if slot == "a" { SlotA } else { SlotB }
            match Workspace.pin_recent(model.workspace, side, seq) {
                Err(_) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
                Ok(ws) => { ..model, workspace: ws, ok: Bool.True, message: "Pinned #${seq.to_str()} to slot ${if slot == "a" { "A" } else { "B" }}." }
            }
        }
    } else {
        match active_entry_for_pin(model.workspace) {
            Err(_) => { ..model, ok: Bool.False, message: "Run a tilt plan before pinning slot ${slot}." }
            Ok(entry) =>
                if slot == "a" {
                    { ..model, workspace: Workspace.pin_slot_a(model.workspace, entry), ok: Bool.True, message: "Pinned slot A: ${entry.input}" }
                } else {
                    { ..model, workspace: Workspace.pin_slot_b(model.workspace, entry), ok: Bool.True, message: "Pinned slot B: ${entry.input}" }
                }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
    } else {
        match arg(words, 1) {
            "csv" => { ..model, mode: Export(Csv), ok: Bool.True, message: "CSV export ready." }
            "md" => { ..model, mode: Export(Md), ok: Bool.True, message: "Markdown export ready." }
            "json" => { ..model, mode: Export(Json), ok: Bool.True, message: "JSON export ready (id.utility-workspace/v1)." }
            "graph" => { ..model, mode: Export(Graph), ok: Bool.True, message: "ID-graph triple export ready." }
            _ => { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
        }
    }
}

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved. Try preset defaults or preset save <name>." } else { "Showing ${count.to_str()} saved preset(s)." }
}

history_message : Workspace.State -> Str
history_message = |ws| {
    count = List.len(Workspace.recent_entries(ws))
    if count == 0 { "No history entries yet." } else { "Showing ${count.to_str()} recent history entry(s), newest first." }
}

compare_message : Workspace.State -> Str
compare_message = |ws| {
    if Workspace.has_comparison(ws) {
        "Comparing pinned slots A and B."
    } else {
        "Pin both slots with pin a and pin b to compare."
    }
}

clock : U64 -> Str
clock = |minutes| {
    h = minutes / 60
    m = minutes % 60
    m_text = if m < 10 { "0${m.to_str()}" } else { m.to_str() }
    "${h.to_str()}:${m_text}"
}

tilt_metrics : PlanParams -> { winter : U64, summer : U64, year : U64, noon_min : U64 }
tilt_metrics = |p| {
    summer = if p.lat > 15 { p.lat - 15 } else { 0 }
    noon_min = 720 - 4 * p.offset
    { winter: p.lat + 15, summer, year: p.lat, noon_min }
}

compact_summary : PlanParams -> Str
compact_summary = |p| {
    m = tilt_metrics(p)
    "W=${m.winter.to_str()}d Y=${m.year.to_str()}d S=${m.summer.to_str()}d noon=${clock(m.noon_min)}"
}

signed_diff : U64, U64 -> Str
signed_diff = |b, a|
    if b >= a { "+${(b - a).to_str()}" } else { "-${(a - b).to_str()}" }

signed_noon_shift : U64, U64 -> Str
signed_noon_shift = |b, a|
    if b >= a { "+${(b - a).to_str()} min" } else { "-${(a - b).to_str()} min" }

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_plan(Str.split_on(a.input, " ")), parse_plan(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    ma = tilt_metrics(pa)
                    mb = tilt_metrics(pb)
                    [
                        slot_a_line,
                        "  A: ${compact_summary(pa)}",
                        slot_b_line,
                        "  B: ${compact_summary(pb)}",
                        "Tilt delta (B-A): W=${signed_diff(mb.winter, ma.winter)}d Y=${signed_diff(mb.year, ma.year)}d S=${signed_diff(mb.summer, ma.summer)}d",
                        "Noon shift (B-A): ${signed_noon_shift(mb.noon_min, ma.noon_min)}",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

## Seasonal tilt rules of thumb: winter tilt is latitude plus 15
## degrees, summer tilt is latitude minus 15 (never below zero), and
## the fixed year-round tilt is the latitude itself. Solar noon in
## clock time shifts four minutes earlier per degree east of the
## time-zone meridian: noon = 12:00 minus 4 * offset minutes.
plan_lines_for : PlanParams -> List(Str)
plan_lines_for = |p| {
    m = tilt_metrics(p)
    [
        "Winter tilt: ${m.winter.to_str()} degrees",
        "Summer tilt: ${m.summer.to_str()} degrees",
        "Year-round tilt: ${m.year.to_str()} degrees",
        "Solar noon: ${clock(m.noon_min)} (before any daylight-saving shift)",
        "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield.",
    ]
}

## Approximate solar noon altitude using +/-23 deg declination rule of thumb.
seasons_lines : Model -> List(Str)
seasons_lines = |model| match model.params {
    Err(Empty) => ["No active tilt plan. Try: plan 40 5"]
    Ok(p) => {
        m = tilt_metrics(p)
        equinox_alt = if 90 >= p.lat { 90 - p.lat } else { 0 }
        winter_alt = if equinox_alt >= 23 { equinox_alt - 23 } else { 0 }
        summer_alt = if equinox_alt + 23 <= 90 { equinox_alt + 23 } else { 90 }
        [
            "Site: lat ${p.lat.to_str()} deg, east offset ${p.offset.to_str()} deg (noon ${clock(m.noon_min)})",
            "Winter (Dec):  tilt ${m.winter.to_str()} deg | noon alt ~${winter_alt.to_str()} deg",
            "Equinox (M/S): tilt ${m.year.to_str()} deg | noon alt ~${equinox_alt.to_str()} deg",
            "Summer (Jun):  tilt ${m.summer.to_str()} deg | noon alt ~${summer_alt.to_str()} deg",
            "Clear shade:   09:00 to 15:00 solar time (peak 6 h window)",
        ]
    }
}

## Escape-free ASCII panel strictly <= 78 columns per line.
ascii_lines : Model -> List(Str)
ascii_lines = |model| match model.params {
    Err(Empty) => [
        "+-- Solar Tilt Planner -----------------------------------------------------+",
        "| No active tilt plan. Try: example  or  plan 40 5                          |",
        "+---------------------------------------------------------------------------+",
    ]
    Ok(p) => {
        m = tilt_metrics(p)
        [
            "Solar Tilt | lat ${p.lat.to_str()} deg | east offset ${p.offset.to_str()} deg | noon ${clock(m.noon_min)}",
            "Winter:     [${angle_bar(m.winter, 90, 27)}] ${pad2(m.winter)} deg",
            "Year-round: [${angle_bar(m.year, 90, 27)}] ${pad2(m.year)} deg",
            "Summer:     [${angle_bar(m.summer, 90, 27)}] ${pad2(m.summer)} deg",
            "Shade window: 06...09##########15...18 solar time (clear # zone)",
            "History: ${List.len(model.workspace.history).to_str()} | Presets: ${List.len(model.workspace.presets).to_str()} | Undo:${yesno(Workspace.can_undo(model.workspace))} Redo:${yesno(Workspace.can_redo(model.workspace))}",
        ]
    }
}

angle_bar : U64, U64, U64 -> Str
angle_bar = |deg, max_deg, width| {
    filled = if deg >= max_deg { width } else { deg * width / max_deg }
    Str.from_utf8_lossy(build_bar(0, width, filled, []))
}

build_bar : U64, U64, U64, List(U8) -> List(U8)
build_bar = |idx, width, filled, acc|
    if idx >= width {
        acc
    } else {
        ch = if idx < filled { 61 } else { 46 }
        build_bar(idx + 1, width, filled, List.append(acc, ch))
    }

pad2 : U64 -> Str
pad2 = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

yesno : Bool -> Str
yesno = |flag| if flag { "Y" } else { "N" }

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc => match m.params {
        Err(Empty) => []
        Ok(p) => plan_lines_for(p)
    }
    Seasons => seasons_lines(m)
    Ascii => ascii_lines(m)
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name> or preset defaults."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(m.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(m.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(m.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(m.workspace), "\n")
    Export(Json) => [Workspace.to_json(m.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(m.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

snapshot : Model -> Str
snapshot = |m| match m.params {
    Err(Empty) => ""
    Ok(p) => format_plan_cmd(p)
}

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "plan ") {
        restored = update(init(0), 1, text)
        if restored.ok { restored } else { init(0) }
    } else {
        init(0)
    }

sanitize_ascii_lines : Str, U64 -> Str
sanitize_ascii_lines = |text, max_cols| {
    raw_lines = Str.split_on(text, "\n")
    wrapped = List.fold(raw_lines, [], |acc, line|
        List.concat(acc, wrap_ascii(clean_ascii(line), max_cols)))
    Str.join_with(wrapped, "\n")
}

clean_ascii : Str -> Str
clean_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b|
        if b >= 32 and b <= 126 { List.append(acc, b) } else { acc })
    Str.from_utf8_lossy(bytes)
}

wrap_ascii : Str, U64 -> List(Str)
wrap_ascii = |text, max_cols| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= max_cols {
        [text]
    } else {
        chunk = Str.from_utf8_lossy(List.take_first(bytes, max_cols))
        rest = Str.from_utf8_lossy(List.drop_first(bytes, max_cols))
        List.concat([chunk], wrap_ascii(rest, max_cols))
    }
}

is_escape_free_ascii_within : Str, U64 -> Bool
is_escape_free_ascii_within = |text, max_cols| {
    bytes_ok = List.all(Str.to_utf8(text), |b| b == 10 or (b >= 32 and b <= 126))
    cols_ok = List.all(Str.split_on(text, "\n"), |l| Str.count_utf8_bytes(l) <= max_cols)
    bytes_ok and cols_ok
}

## Oracles: the filed fixture by hand — at latitude 40 the winter tilt
## is 40 + 15 = 55 degrees and the summer tilt is 40 - 15 = 25 degrees;
## five degrees east of the meridian moves solar noon 20 minutes
## earlier, to 11:40.
expect lines(example(init(0))) == ["Winter tilt: 55 degrees", "Summer tilt: 25 degrees", "Year-round tilt: 40 degrees", "Solar noon: 11:40 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
expect lines(update(init(0), 1, "plan 10 0")) == ["Winter tilt: 25 degrees", "Summer tilt: 0 degrees", "Year-round tilt: 10 degrees", "Solar noon: 12:00 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
expect !update(init(0), 1, "plan 0 5").ok
expect !update(init(0), 1, "plan 40 61").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "55 degrees")
expect Str.contains(view(example(init(0))), "Solar Tilt Planner")

## Snapshot oracle: canonical format, boundaries, and malformed fallback.
expect snapshot(init(0)) == ""
expect snapshot(example(init(0))) == "plan 40 5"
expect restore("") == init(0) and restore("plan bad") == init(0) and restore("plan 0 5") == init(0) and restore("plan 71 0") == init(0) and restore("charge 60 20 80 7.4 30 5") == init(0)
expect snapshot(update(example(init(0)), 1, "plan 99 5")) == "plan 40 5"
expect clock(720 - 4 * 60) == "8:00"

## Preset oracle: save, list, load, delete, and featured defaults.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save roof")
    m2 = update(m1, 1, "plan 55 15")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load roof")
    m5 = update(m4, 1, "preset del roof")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "roof: plan 40 5")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load roof").ok
}
expect {
    m1 = update(init(0), 1, "preset defaults")
    m2 = update(m1, 1, "preset load northern")
    m1.ok and
        m2.ok and
        List.len(Workspace.list_presets(m1.workspace)) == 3 and
        snapshot(m2) == "plan 60 10"
}

## History oracle: newest-first ordering and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save south")
    m4 = update(m3, 1, "plan 25 10")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 ") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 ") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Compare oracle: side-by-side tilt and noon shift deltas.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 25 10")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    cmp = update(m4, 1, "compare")
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(lines(cmp), |l| Str.contains(l, "Tilt delta (B-A): W=-15d Y=-15d S=-15d")) and
        List.any(lines(cmp), |l| Str.contains(l, "Noon shift (B-A): -20 min"))
}

## Undo/redo oracle: restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 25 10")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "plan 40 5" and
        snapshot(m4) == "plan 25 10" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Export oracle: csv, md, json, and graph emit expected markers.
expect {
    m1 = update(example(init(0)), 1, "preset save shed")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "shed") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:solar-tilt-planner:preset:shed")
}

## Seasons oracle: 90 - 40 = 50 equinox altitude, +/-23 deg solstice bounds.
expect {
    m = update(example(init(0)), 1, "seasons")
    m.ok and
        List.any(lines(m), |l| Str.contains(l, "noon alt ~27 deg")) and
        List.any(lines(m), |l| Str.contains(l, "noon alt ~50 deg")) and
        List.any(lines(m), |l| Str.contains(l, "noon alt ~73 deg"))
}

## ASCII view oracle: escape-free printable ASCII and <= 78 cols per line.
expect {
    m = update(example(init(0)), 1, "ascii")
    rendered = Str.join_with(lines(m), "\n")
    m.ok and
        is_escape_free_ascii_within(rendered, 78) and
        is_escape_free_ascii_within(stdio_view(m), 78) and
        Str.contains(rendered, "Winter:") and
        Str.contains(rendered, "Shade window:")
}
expect is_escape_free_ascii_within(Str.join_with(lines(update(init(0), 1, "ascii")), "\n"), 78)
