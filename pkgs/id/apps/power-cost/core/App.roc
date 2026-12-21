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
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

PowerParams : {
    watts : U64,
    hours : U64,
    days : U64,
    rate : U64,
}

Model : {
    watts : U64,
    hours : U64,
    days : U64,
    rate : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Power Cost"
app_id = "power-cost"
help = "Enter watts, hours per day, days and cents per kWh. Try power 1500 4 30 16.5"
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
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use cents for the rate, so $0.165 per kWh becomes 16.5. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

init : U64 -> Model
init = |_seed| {
    watts: 0,
    hours: 0,
    days: 0,
    rate: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["power", "1500", "4", "30", "16.5"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_calc(model, words)
}

parse_power : List(Str) -> Try(PowerParams, Str)
parse_power = |words| {
    watts = Portions.amount(arg(words, 1), 1)
    hours = Portions.amount(arg(words, 2), 2)
    days = Portions.amount(arg(words, 3), 0)
    rate = Portions.amount(arg(words, 4), 3)
    if arg(words, 0) != "power" or List.len(words) != 5 {
        Err(help)
    } else if watts == 0 or watts > 999999 {
        Err("Enter power from 0.1 to 99999.9 watts.")
    } else if hours > 2400 {
        Err("Enter 0 to 24 hours per day with up to two decimal places.")
    } else if days == 0 or days > 366 {
        Err("Choose 1 to 366 whole days.")
    } else if rate > 999999 {
        Err("Use a rate from 0 to 999.999 cents per kWh.")
    } else {
        Ok({ watts, hours, days, rate })
    }
}

format_power_cmd : PowerParams -> Str
format_power_cmd = |p|
    "power ${fixed(p.watts, 10)} ${fixed(p.hours, 100)} ${p.days.to_str()} ${fixed(p.rate, 1000)}"

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_power(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_power_cmd(p)
        summary = Str.join_with(calc_lines_for(p), " | ")
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "power", input, summary)
        {
            watts: p.watts,
            hours: p.hours,
            days: p.days,
            rate: p.rate,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: "Uses a flat energy rate. Fixed charges and taxes are separate.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, watts: 0, hours: 0, days: 0, rate: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_power(Str.split_on(ws.active.input, " ")) {
            Ok(p) => {
                watts: p.watts,
                hours: p.hours,
                days: p.days,
                rate: p.rate,
                workspace: ws,
                mode: Calc,
                ok: Bool.True,
                message: msg,
            }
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
                { ..model, ok: Bool.False, message: "Run a power cost calculation before saving a preset." }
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
            Err(_) => { ..model, ok: Bool.False, message: "Run a power cost calculation before pinning slot ${slot}." }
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

cost_cents_for : PowerParams -> U64
cost_cents_for = |p| {
    daily = p.watts * p.hours
    total = daily * p.days
    (total * p.rate + 500000000) / 1000000000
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
            match (parse_power(Str.split_on(a.input, " ")), parse_power(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    total_a = pa.watts * pa.hours * pa.days
                    total_b = pb.watts * pb.hours * pb.days
                    cost_a = cost_cents_for(pa)
                    cost_b = cost_cents_for(pb)
                    [
                        slot_a_line,
                        slot_b_line,
                        "Cost: A=$${fixed(cost_a, 100)}, B=$${fixed(cost_b, 100)} | Energy: A=${energy(total_a)}, B=${energy(total_b)}",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

energy : U64 -> Str
energy = |units| if units > 0 and units < 500 {
    "under 0.001 kWh"
} else {
    "${fixed((units + 500) / 1000, 1000)} kWh"
}

calc_lines_for : PowerParams -> List(Str)
calc_lines_for = |p| {
    daily = p.watts * p.hours
    total = daily * p.days
    cost = (total * p.rate + 500000000) / 1000000000
    [
        "Cost: $${fixed(cost, 100)}",
        "Energy: ${energy(total)}",
        "Daily use: ${energy(daily)}",
    ]
}

## Tenths of watts times hundredths of hours yield millionths of a
## kWh. Rate is thousandths of a cent. Keep both scales until the
## final cent calculation. The largest product stays below 9e17.
lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc =>
        if m.days == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ watts: m.watts, hours: m.hours, days: m.days, rate: m.rate })
        }
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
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
snapshot = |m| if m.days == 0 { "" } else {
    format_power_cmd({ watts: m.watts, hours: m.hours, days: m.days, rate: m.rate })
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "power ") { update(init(0), 1, text) } else { init(0) }

## Oracles: round the whole period once, including half-cent and tiny loads.
expect lines(example(init(0))) == ["Cost: $29.70", "Energy: 180.000 kWh", "Daily use: 6.000 kWh"]
expect lines(restore("power 500 1 1 1")) == ["Cost: $0.01", "Energy: 0.500 kWh", "Daily use: 0.500 kWh"]
expect lines(restore("power 500 1 2 1")) == ["Cost: $0.01", "Energy: 1.000 kWh", "Daily use: 0.500 kWh"]
expect lines(restore("power 0.1 0.01 1 0")) == ["Cost: $0.00", "Energy: under 0.001 kWh", "Daily use: under 0.001 kWh"]
expect lines(restore("power 100 0 366 12")) == ["Cost: $0.00", "Energy: 0.000 kWh", "Daily use: 0.000 kWh"]
expect !restore("power 0 1 1 1").ok
expect !restore("power 100000 1 1 1").ok
expect !restore("power 0.01 1 1 1").ok
expect !restore("power 1 24.01 1 1").ok
expect !restore("power 1 1 0 1").ok
expect !restore("power 1 1 367 1").ok
expect !restore("power 1 1 1.1 1").ok
expect !restore("power 1 1 1 1000").ok
expect !restore("power 1 1 1 1.0001").ok
expect !restore("power 1 1 1").ok
expect snapshot(restore("power 1 2 3 4")) == "power 1.0 2.00 3 4.000"
expect snapshot(update(example(init(0)), 1, "power bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "power bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Power Cost")
expect Str.contains(records(example(init(0))), "$29.70")
expect Str.contains(stdio_view(example(init(0))), "6.000 kWh")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save heater")
    m2 = update(m1, 1, "power 750 8 30 16.5")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load heater")
    m5 = update(m4, 1, "preset del heater")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "heater: power 1500.0 4.00 30 16.500")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load heater").ok
}

## Workspace oracle: history newest-first and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save space")
    m4 = update(m3, 1, "power 100 24 30 20")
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

## Workspace oracle: A/B compare shows cost and energy side-by-side.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "power 100 24 30 20")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Cost: A=$29.70, B=$14.40")) and
        List.any(cmp_lines, |l| Str.contains(l, "Energy: A=180.000 kWh, B=72.000 kWh"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "power 100 24 30 20")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "power 1500.0 4.00 30 16.500" and
        snapshot(m4) == "power 100.0 24.00 30 20.000" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save fridge")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "fridge") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:power-cost:preset:fridge")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore("power 1500 4 30 16.5")
    legacy.ok and legacy == example(init(0))
}
