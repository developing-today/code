import kit.Commands
import kit.Panel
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
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

PaceParams : {
    secs : U64,
    km : U64,
    label : Str,
    message : Str,
}

Model : {
    secs : U64,
    km : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Race Pace & Split Calculator"
app_id = "race-pace-splits"
help = "Enter pace 50:00 10 for the per-kilometre splits of a 50:00 10 km race, or predict 50:00 10 20 for an even-pace 20 km prediction from a 10 km time."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 4000) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 4000 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Work out a race pace with pace followed by a finish time and distance in kilometres. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

init : U64 -> Model
init = |_seed| {
    secs: 0,
    km: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["pace", "50:00", "10"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_calc(model, words)
}

parse_pace_cmd : List(Str) -> Try(PaceParams, Str)
parse_pace_cmd = |words| {
    if arg(words, 0) == "pace" and List.len(words) == 3 {
        match parse_time(arg(words, 1)) {
            Ok(secs) =>
                match parse_km(arg(words, 2)) {
                    Ok(km) => Ok({ secs, km, label: "pace", message: "Splits below." })
                    Err(_) => Err("Enter a whole distance in kilometres from 1 to 200 after the finish time.")
                }

            Err(_) => Err("Enter a finish time as minutes:seconds (50:00) or hours:minutes:seconds (1:30:00).")
        }
    } else if arg(words, 0) == "predict" and List.len(words) == 4 {
        match parse_time(arg(words, 1)) {
            Ok(secs) =>
                match parse_km(arg(words, 2)) {
                    Ok(from_km) =>
                        match parse_km(arg(words, 3)) {
                            Ok(to_km) => Ok({ secs: secs * to_km / from_km, km: to_km, label: "predict", message: "Even-pace prediction below." })
                            Err(_) => Err("Enter a whole target distance in kilometres from 1 to 200.")
                        }

                    Err(_) => Err("Enter a whole source distance in kilometres from 1 to 200.")
                }

            Err(_) => Err("Enter a finish time as minutes:seconds (50:00) or hours:minutes:seconds (1:30:00).")
        }
    } else {
        Err("Try pace followed by a finish time and kilometres, or predict followed by a time and two distances.")
    }
}

pace_label_for : U64, U64 -> Str
pace_label_for = |secs, km| {
    base = secs / km
    rem = secs % km
    if rem == 0 {
        "${fmt(base)} per km"
    } else {
        "${fmt(base)}-${fmt(base + 1)} per km"
    }
}

summary_for_pace : U64, U64 -> Str
summary_for_pace = |secs, km|
    "Finish: ${fmt(secs)} for ${km.to_str()} km | Target pace: ${pace_label_for(secs, km)}"

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_pace_cmd(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
    Ok(p) => {
        input = "pace ${fmt(p.secs)} ${p.km.to_str()}"
        summary = summary_for_pace(p.secs, p.km)
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, p.label, input, summary)
        {
            secs: p.secs,
            km: p.km,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: p.message,
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, secs: 0, km: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_pace_cmd(Str.split_on(ws.active.input, " ")) {
            Ok(p) => { secs: p.secs, km: p.km, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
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
    "export" => Ok(handle_export(model, words))
    _ => Err(NotWorkspace)
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    name = Str.join_with(List.drop_first(words, 2), " ")
    match arg(words, 1) {
        "save" =>
            if Str.is_empty(model.workspace.active.input) {
                { ..model, ok: Bool.False, message: "Run a pace or predict calculation before saving a preset." }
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
        _ => { ..model, ok: Bool.False, message: "Usage: preset save <name> | preset load <name> | preset del <name>" }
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
    if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a | pin b" }
    } else {
        match active_entry_for_pin(model.workspace) {
            Err(_) => { ..model, ok: Bool.False, message: "Run a pace or predict calculation before pinning slot ${slot}." }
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
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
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

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_pace_cmd(Str.split_on(a.input, " ")), parse_pace_cmd(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => [
                    slot_a_line,
                    slot_b_line,
                    "Finish: A=${fmt(pa.secs)}, B=${fmt(pb.secs)} | Pace: A=${pace_label_for(pa.secs, pa.km)}, B=${pace_label_for(pb.secs, pb.km)}",
                ]
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

## Parse a whole number from ASCII digits only (no sign, no decimals);
## an empty or non-digit string is an error, never a silent zero.
parse_km : Str -> Try(U64, [Invalid])
parse_km = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value >= 1 and value <= 200 { Ok(value) } else { Err(Invalid) }
    }
}

## Parse one time field: ASCII digits only, zero allowed.
parse_field : Str -> Try(U64, [Invalid])
parse_field = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value <= 9999 { Ok(value) } else { Err(Invalid) }
    }
}

## Parse "mm:ss" or "h:mm:ss" into total seconds; every field must be
## ASCII digits, minutes and seconds fields must be under 60 when a
## larger field precedes them, and the total must be positive.
parse_time : Str -> Try(U64, [Invalid])
parse_time = |text| {
    parts = Str.split_on(text, ":")
    if List.len(parts) == 2 or List.len(parts) == 3 {
        fields = List.map(parts, |part| parse_field(part))
        if List.any(fields, |field| match field { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            Err(Invalid)
        } else {
            values = List.map(fields, |field| match field { Ok(v) => v, Err(_) => 0 })
            total = List.fold(values, 0, |acc, v| acc * 60 + v)
            tail_ok = List.all(List.drop_first(values, 1), |v| v < 60)
            if total > 0 and tail_ok and total <= 359999 { Ok(total) } else { Err(Invalid) }
        }
    } else {
        Err(Invalid)
    }
}

## Format total seconds as "m:ss" under an hour, else "h:mm:ss".
fmt : U64 -> Str
fmt = |secs| {
    h = secs / 3600
    m = (secs % 3600) / 60
    s = secs % 60
    if h > 0 {
        "${h.to_str()}:${pad2(m)}:${pad2(s)}"
    } else {
        "${m.to_str()}:${pad2(s)}"
    }
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

## Even splits: each kilometre takes secs/km seconds, with the first
## (secs % km) splits one second longer, so the cumulative split times
## sum exactly to the finish time.
lines : Model -> List(Str)
lines = |model| match model.mode {
    Calc => {
        if model.km == 0 {
            []
        } else {
            base = model.secs / model.km
            rem = model.secs % model.km
            header = [
                "Finish: ${fmt(model.secs)} for ${model.km.to_str()} km",
                "Target pace: ${pace_label_for(model.secs, model.km)}",
            ]
            splits = split_lines(model.km, base, rem, 1, 0, [])
            List.concat(List.concat(header, splits), ["Total: ${fmt(model.secs)}"])
        }
    }
    Presets => {
        presets = Workspace.list_presets(model.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(model.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(model.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(model.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(model.workspace), "\n")
    Export(Json) => [Workspace.to_json(model.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(model.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

split_lines : U64, U64, U64, U64, U64, List(Str) -> List(Str)
split_lines = |km, base, rem, k, cum, acc| {
    if k > km {
        acc
    } else {
        step = if k <= rem { base + 1 } else { base }
        next_cum = cum + step
        split_lines(km, base, rem, k + 1, next_cum, List.append(acc, "Km ${k.to_str()}: ${fmt(next_cum)}"))
    }
}

snapshot : Model -> Str
snapshot = |model| if model.km == 0 { "" } else { "pace ${fmt(model.secs)} ${model.km.to_str()}" }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "pace ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example (a 50:00 10K needs 5:00/km even
## splits, all ten kilometre splits listed, summing to 50:00), an
## even-pace prediction (50:00 for 10 km predicts 1:40:00 for 20 km at
## the same 5:00/km), remainder distribution (10 seconds over 3 km is
## 4, 3, 3), typed errors, and the snapshot round-trip.
expect lines(example(init(0))) == ["Finish: 50:00 for 10 km", "Target pace: 5:00 per km", "Km 1: 5:00", "Km 2: 10:00", "Km 3: 15:00", "Km 4: 20:00", "Km 5: 25:00", "Km 6: 30:00", "Km 7: 35:00", "Km 8: 40:00", "Km 9: 45:00", "Km 10: 50:00", "Total: 50:00"]
expect lines(update(init(0), 1, "predict 50:00 10 20")) == ["Finish: 1:40:00 for 20 km", "Target pace: 5:00 per km", "Km 1: 5:00", "Km 2: 10:00", "Km 3: 15:00", "Km 4: 20:00", "Km 5: 25:00", "Km 6: 30:00", "Km 7: 35:00", "Km 8: 40:00", "Km 9: 45:00", "Km 10: 50:00", "Km 11: 55:00", "Km 12: 1:00:00", "Km 13: 1:05:00", "Km 14: 1:10:00", "Km 15: 1:15:00", "Km 16: 1:20:00", "Km 17: 1:25:00", "Km 18: 1:30:00", "Km 19: 1:35:00", "Km 20: 1:40:00", "Total: 1:40:00"]
expect lines(update(init(0), 1, "pace 0:10 3")) == ["Finish: 0:10 for 3 km", "Target pace: 0:03-0:04 per km", "Km 1: 0:04", "Km 2: 0:07", "Km 3: 0:10", "Total: 0:10"]
expect !update(init(0), 1, "pace").ok
expect !update(init(0), 1, "pace ten 10").ok
expect !update(init(0), 1, "pace 50:00 0").ok
expect !update(init(0), 1, "pace 50:99 10").ok
expect !update(init(0), 1, "stroll 50:00 10").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Km 10: 50:00")
expect Str.contains(view(example(init(0))), "Race Pace & Split Calculator")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save tenk")
    m2 = update(m1, 1, "pace 20:00 5")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load tenk")
    m5 = update(m4, 1, "preset del tenk")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "tenk: pace 50:00 10")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load tenk").ok
}

## Workspace oracle: history newest-first preserves predict label and clear keeps pins/presets.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save goal")
    m4 = update(m3, 1, "predict 50:00 10 20")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 [predict]") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 [pace]") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Workspace oracle: A/B compare shows finish times and paces for both slots.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "pace 20:00 5")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Finish: A=50:00, B=20:00")) and
        List.any(cmp_lines, |l| Str.contains(l, "Pace: A=5:00 per km, B=4:00 per km"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pace 20:00 5")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "pace 50:00 10" and
        snapshot(m4) == "pace 20:00 5" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save easy")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "easy") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:race-pace-splits:preset:easy")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore("pace 50:00 10")
    legacy.ok and legacy == example(init(0))
}
