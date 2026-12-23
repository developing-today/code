import kit.Commands
import kit.Panel
import shared.Portions
import circuits.Runtime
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
    Ascii,
    Circuit,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

ChargeParams : {
    battery : U64,
    from_pct : U64,
    to_pct : U64,
    kw : U64,
    tariff : U64,
    efficiency : U64,
}

Model : {
    params : Try(ChargeParams, [Empty]),
    circuit_lines : List(Str),
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "EV Charging Time & Cost Planner"
app_id = "ev-charging-planner"
help = "Enter charge 60 20 80 7.4 30 5 for battery kWh, from and to percent, charger kW, tariff cents per kWh and efficiency in km per kWh."
workspace_help = "Workspace: preset save/load/del/defaults, presets, history [clear], pin a|b [seq], pins clear, compare, undo, redo, ascii, need <min> <kw> [eff], charger <kwh> <min> [eff], export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, ascii, export)")

stdio_view : Model -> Str
stdio_view = |model| sanitize_ascii_lines(Panel.text(panel(model)), 78)

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

init : U64 -> Model
init = |_seed| {
    params: Err(Empty),
    circuit_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use charge for a charging session. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["charge", "60", "20", "80", "7.4", "30", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => match arg(words, 0) {
        "charge" => apply_charge(model, words)
        "need" => apply_need(model, words)
        "charger" => apply_charger(model, words)
        _ => { ..model, ok: Bool.False, message: "Try charge 60 20 80 7.4 30 5." }
    }
}

parse_charge : List(Str) -> Try(ChargeParams, Str)
parse_charge = |words| {
    battery = Portions.amount(arg(words, 1), 1)
    from_pct = Portions.amount(arg(words, 2), 0)
    to_pct = Portions.amount(arg(words, 3), 0)
    kw = Portions.amount(arg(words, 4), 1)
    tariff = Portions.amount(arg(words, 5), 0)
    efficiency = Portions.amount(arg(words, 6), 1)
    if arg(words, 0) != "charge" or List.len(words) != 7 {
        Err("Enter charge, then battery kWh, from and to percent, charger kW, tariff cents per kWh and km per kWh.")
    } else if battery == Portions.invalid or battery < 1 or battery > 10000 {
        Err("Enter a battery size above 0 and at most 1000 kWh, up to one decimal place.")
    } else if from_pct == Portions.invalid or from_pct > 100 or to_pct == Portions.invalid or to_pct > 100 or from_pct >= to_pct {
        Err("Enter a from percent below the to percent, both from 0 to 100, whole numbers only.")
    } else if kw == Portions.invalid or kw < 1 {
        Err("Enter a charger power above 0 kW, up to one decimal place.")
    } else if tariff == Portions.invalid or tariff > 10000 {
        Err("Enter a tariff from 0 to 10000 cents per kWh, whole numbers only.")
    } else if efficiency == Portions.invalid or efficiency < 1 {
        Err("Enter an efficiency above 0 km per kWh, up to one decimal place.")
    } else {
        Ok({ battery, from_pct, to_pct, kw, tariff, efficiency })
    }
}

format_charge_cmd : ChargeParams -> Str
format_charge_cmd = |p|
    "charge ${decimal1(p.battery)} ${p.from_pct.to_str()} ${p.to_pct.to_str()} ${decimal1(p.kw)} ${p.tariff.to_str()} ${decimal1(p.efficiency)}"

apply_charge : Model, List(Str) -> Model
apply_charge = |model, words| match parse_charge(words) {
    Err(msg) => { ..model, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_charge_cmd(p)
        summary = compact_summary(p)
        ws = Workspace.finish_calculation(model.workspace, "charge", { input, summary })
        {
            ..model,
            params: Ok(p),
            workspace: ws,
            mode: Calc,
            ok: Bool.True,
            message: "Charge plan computed.",
        }
    }
}

## Circuit-model helper: energy drawn (via id-circuits Runtime.energy_for) for a time window.
apply_need : Model, List(Str) -> Model
apply_need = |model, words| {
    count = List.len(words)
    mins = Portions.amount(arg(words, 1), 0)
    kw = Portions.amount(arg(words, 2), 1)
    eff = if count == 4 { Portions.amount(arg(words, 3), 0) } else { 100 }
    if count < 3 or count > 4 {
        { ..model, ok: Bool.False, message: "Usage: need <minutes> <kw> [eff_pct]" }
    } else if mins == Portions.invalid or mins == 0 or mins > 1000000 {
        { ..model, ok: Bool.False, message: "Enter minutes from 1 to 1000000." }
    } else if kw == Portions.invalid or kw < 1 or kw > 10000 {
        { ..model, ok: Bool.False, message: "Enter charger power from 0.1 to 1000.0 kW." }
    } else if eff == Portions.invalid or eff == 0 or eff > 100 {
        { ..model, ok: Bool.False, message: "Enter efficiency from 1 to 100 percent." }
    } else {
        match Runtime.energy_for(mins, kw * 100000, eff * 100) {
            Err(_) => { ..model, ok: Bool.False, message: "Window exceeds circuit model energy limits." }
            Ok(energy_mwh) => {
                delivered_mwh = energy_mwh * eff / 100
                out = [
                    "Window: ${duration_str(mins)} at ${decimal1(kw)} kW (${eff.to_str()}% eff)",
                    "Grid energy (ceil): ${mwh_to_kwh(energy_mwh)} kWh",
                    "Approx pack energy: ${mwh_to_kwh(delivered_mwh)} kWh",
                    "Model: id-circuits Runtime.energy_for (ideal constant power)",
                ]
                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "Charging window energy computed." }
            }
        }
    }
}

## Circuit-model helper: ideal constant charger power (via id-circuits Runtime.load_for).
apply_charger : Model, List(Str) -> Model
apply_charger = |model, words| {
    count = List.len(words)
    kwh = Portions.amount(arg(words, 1), 1)
    mins = Portions.amount(arg(words, 2), 0)
    eff = if count == 4 { Portions.amount(arg(words, 3), 0) } else { 100 }
    if count < 3 or count > 4 {
        { ..model, ok: Bool.False, message: "Usage: charger <kwh> <minutes> [eff_pct]" }
    } else if kwh == Portions.invalid or kwh < 1 or kwh > 10000 {
        { ..model, ok: Bool.False, message: "Enter energy from 0.1 to 1000.0 kWh." }
    } else if mins == Portions.invalid or mins == 0 or mins > 1000000 {
        { ..model, ok: Bool.False, message: "Enter minutes from 1 to 1000000." }
    } else if eff == Portions.invalid or eff == 0 or eff > 100 {
        { ..model, ok: Bool.False, message: "Enter efficiency from 1 to 100 percent." }
    } else {
        match Runtime.load_for(kwh * 100000, mins, eff * 100) {
            Err(_) => { ..model, ok: Bool.False, message: "Target exceeds circuit model limits." }
            Ok(load_mw) => {
                kw_tenths = load_mw / 100000
                out = [
                    "Target: ${decimal1(kwh)} kWh in ${duration_str(mins)} (${eff.to_str()}% eff)",
                    "Ideal max load (floor): ${decimal1(kw_tenths)} kW (${load_mw.to_str()} mW)",
                    "Note: real chargers taper near 80%-100% SoC.",
                    "Model: id-circuits Runtime.load_for (ideal constant power)",
                ]
                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "Circuit load sizing computed." }
            }
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, params: Err(Empty), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_charge(Str.split_on(ws.active.input, " ")) {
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
        ("home-l2", { battery: 600, from_pct: 20, to_pct: 80, kw: 74, tariff: 16, efficiency: 55 }),
        ("garage-11kw", { battery: 750, from_pct: 10, to_pct: 80, kw: 110, tariff: 14, efficiency: 60 }),
        ("dc-fast", { battery: 820, from_pct: 10, to_pct: 80, kw: 1500, tariff: 42, efficiency: 52 }),
    ]
    List.fold(defaults, ws, |acc, pair| {
        (name, p) = pair
        match Workspace.save_preset(acc, name, format_charge_cmd(p), compact_summary(p)) {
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
                { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Loaded featured presets: home-l2, garage-11kw, dc-fast." }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        "save" =>
            if Str.is_empty(model.workspace.active.input) {
                { ..model, ok: Bool.False, message: "Run a charge calculation before saving a preset." }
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
            Err(_) => { ..model, ok: Bool.False, message: "Run a charge calculation before pinning slot ${slot}." }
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

metrics_for : ChargeParams -> { energy_tenths : U64, minutes : U64, time_tenths : U64, cost_cents : U64, per100_tenths : U64, per100_cents : U64 }
metrics_for = |p| {
    energy_tenths = p.battery * (p.to_pct - p.from_pct) / 100
    minutes = (energy_tenths * 600 + p.kw * 5) / (p.kw * 10)
    time_tenths = (minutes * 10 + 30) / 60
    cost_cents = (energy_tenths * p.tariff + 5) / 10
    per100_tenths = 10000 / p.efficiency
    per100_cents = (per100_tenths * p.tariff + 5) / 10
    { energy_tenths, minutes, time_tenths, cost_cents, per100_tenths, per100_cents }
}

compact_summary : ChargeParams -> Str
compact_summary = |p| {
    m = metrics_for(p)
    "${decimal1(m.energy_tenths)} kWh | ${duration_str(m.minutes)} | ${money(m.cost_cents)} | ${money(m.per100_cents)}/100km"
}

signed_diff : U64, U64 -> Str
signed_diff = |b, a|
    if b >= a { "+${(b - a).to_str()}" } else { "-${(a - b).to_str()}" }

signed_money_diff : U64, U64 -> Str
signed_money_diff = |b, a|
    if b >= a { "+${money(b - a)}" } else { "-${money(a - b)}" }

signed_dec1_diff : U64, U64 -> Str
signed_dec1_diff = |b, a|
    if b >= a { "+${decimal1(b - a)}" } else { "-${decimal1(a - b)}" }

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
            match (parse_charge(Str.split_on(a.input, " ")), parse_charge(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    ma = metrics_for(pa)
                    mb = metrics_for(pb)
                    [
                        slot_a_line,
                        "  A: ${compact_summary(pa)}",
                        slot_b_line,
                        "  B: ${compact_summary(pb)}",
                        "Delta (B-A): ${signed_dec1_diff(mb.energy_tenths, ma.energy_tenths)} kWh | ${signed_diff(mb.minutes, ma.minutes)} min",
                        "Cost delta:  ${signed_money_diff(mb.cost_cents, ma.cost_cents)} session | ${signed_money_diff(mb.per100_cents, ma.per100_cents)} /100km",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

charge_lines_for : ChargeParams -> List(Str)
charge_lines_for = |p| {
    m = metrics_for(p)
    base = [
        "Energy needed: ${decimal1(m.energy_tenths)} kWh",
        "Charge time: ${decimal1(m.time_tenths)} h (${(m.minutes / 60).to_str()} h ${(m.minutes % 60).to_str()} min at full power)",
        "Charge cost: ${money(m.cost_cents)}",
        "Energy per 100 km: ${decimal1(m.per100_tenths)} kWh",
        "Cost per 100 km: ${money(m.per100_cents)}",
    ]
    if p.to_pct >= 80 {
        List.append(base, "Taper note: at and above 80% most chargers slow down, so real time may be longer.")
    } else {
        base
    }
}

## Escape-free ASCII panel strictly <= 78 columns per line.
ascii_lines : Model -> List(Str)
ascii_lines = |model| match model.params {
    Err(Empty) => [
        "+-- EV Charging Time & Cost Planner ----------------------------------------+",
        "| No active charge plan. Try: example  or  charge 60 20 80 7.4 30 5         |",
        "+---------------------------------------------------------------------------+",
    ]
    Ok(p) => {
        m = metrics_for(p)
        bar = soc_bar(p.from_pct, p.to_pct, 25)
        floor_line = if p.kw <= 10000 {
            match Runtime.minutes(m.energy_tenths * 100000, p.kw * 100000, 10000) {
                Ok(fl) => "Circuit floor: ${duration_str(fl)} (id-circuits ideal constant power)"
                Err(_) => "Circuit floor: n/a (outside id-circuits range)"
            }
        } else {
            "Circuit floor: n/a (charger above 1000 kW model cap)"
        }
        taper = if p.to_pct >= 80 { "Taper: yes (above 80% real charging slows down)" } else { "Taper: low (target below 80% SoC)" }
        [
            "EV Charge Session | ${decimal1(p.battery)} kWh | ${decimal1(p.kw)} kW | ${p.tariff.to_str()}c/kWh",
            "SoC: [${bar}] ${p.from_pct.to_str()}% -> ${p.to_pct.to_str()}%",
            "Energy needed: ${decimal1(m.energy_tenths)} kWh | Time: ${duration_str(m.minutes)}",
            floor_line,
            "Cost: ${money(m.cost_cents)} | Per 100 km: ${decimal1(m.per100_tenths)} kWh (${money(m.per100_cents)})",
            taper,
            "History: ${List.len(model.workspace.history).to_str()} | Presets: ${List.len(model.workspace.presets).to_str()} | Undo:${yesno(Workspace.can_undo(model.workspace))} Redo:${yesno(Workspace.can_redo(model.workspace))}",
        ]
    }
}

soc_bar : U64, U64, U64 -> Str
soc_bar = |from_pct, to_pct, width| {
    start_cell = from_pct * width / 100
    end_cell = to_pct * width / 100
    Str.from_utf8_lossy(build_soc_bar(0, width, start_cell, end_cell, []))
}

build_soc_bar : U64, U64, U64, U64, List(U8) -> List(U8)
build_soc_bar = |idx, width, start_cell, end_cell, acc|
    if idx >= width {
        acc
    } else {
        ch = if idx >= start_cell and idx < end_cell {
            61 # '='
        } else if idx < start_cell {
            35 # '#'
        } else {
            46 # '.'
        }
        build_soc_bar(idx + 1, width, start_cell, end_cell, List.append(acc, ch))
    }

yesno : Bool -> Str
yesno = |flag| if flag { "Y" } else { "N" }

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc => match m.params {
        Err(Empty) => []
        Ok(p) => charge_lines_for(p)
    }
    Ascii => ascii_lines(m)
    Circuit => m.circuit_lines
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
    Ok(p) => format_charge_cmd(p)
}

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "charge ") {
        restored = update(init(0), 1, text)
        if restored.ok { restored } else { init(0) }
    } else {
        init(0)
    }

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

mwh_to_kwh : U64 -> Str
mwh_to_kwh = |mwh| {
    whole = mwh / 1000000
    rem = (mwh % 1000000) / 1000
    pad = if rem < 10 { "00" } else if rem < 100 { "0" } else { "" }
    "${whole.to_str()}.${pad}${rem.to_str()}"
}

duration_str : U64 -> Str
duration_str = |mins| {
    h = mins / 60
    r = mins % 60
    if mins == 0 {
        "0 min"
    } else if h == 0 {
        "${r.to_str()} min"
    } else if r == 0 {
        "${h.to_str()} h"
    } else {
        "${h.to_str()} h ${r.to_str()} min"
    }
}

money : U64 -> Str
money = |cents| "$${decimal2(cents)}"

## Wrap each line to <= max_cols and strip any non-printable / escape bytes.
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

## Oracles: hand arithmetic. 20% to 80% of 60 kWh is 36.0 kWh; at
## 7.4 kW that is 36 / 7.4 = 4.86 hours, displayed 4.9 h (292 minutes,
## 4 h 52 min). At 30 cents per kWh the charge costs 36 x 30 = 1080
## cents. At 5 km per kWh, 100 km takes 20.0 kWh and costs 600 cents.
expect lines(example(init(0))) == ["Energy needed: 36.0 kWh", "Charge time: 4.9 h (4 h 52 min at full power)", "Charge cost: $10.80", "Energy per 100 km: 20.0 kWh", "Cost per 100 km: $6.00", "Taper note: at and above 80% most chargers slow down, so real time may be longer."]
expect lines(update(init(0), 1, "charge 60 20 50 7.4 30 5")) == ["Energy needed: 18.0 kWh", "Charge time: 2.4 h (2 h 26 min at full power)", "Charge cost: $5.40", "Energy per 100 km: 20.0 kWh", "Cost per 100 km: $6.00"]
expect lines(update(init(0), 1, "charge 40 0 100 11 25 4")) == ["Energy needed: 40.0 kWh", "Charge time: 3.6 h (3 h 38 min at full power)", "Charge cost: $10.00", "Energy per 100 km: 25.0 kWh", "Cost per 100 km: $6.25", "Taper note: at and above 80% most chargers slow down, so real time may be longer."]
expect !update(init(0), 1, "charge 60 80 20 7.4 30 5").ok
expect !update(init(0), 1, "charge 60 20 101 7.4 30 5").ok
expect !update(init(0), 1, "charge 60 20 80 0 30 5").ok
expect !update(init(0), 1, "charge 60 20 80 7.4 30").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Charge cost: $10.80")
expect Str.contains(view(example(init(0))), "EV Charging Time & Cost Planner")

## Snapshot oracle: canonical format and malformed fallback.
expect snapshot(init(0)) == ""
expect snapshot(example(init(0))) == "charge 60.0 20 80 7.4 30 5.0"
expect restore("") == init(0) and restore("charge bad") == init(0) and restore("charge 60 90 20 7.4 30 5") == init(0) and restore("plan 40 5") == init(0)

## Error oracle: rejected command leaves active plan unchanged.
expect snapshot(update(example(init(0)), 1, "charge 60 20 80 0 30 5")) == "charge 60.0 20 80 7.4 30 5.0"

## Preset oracle: save, list, load, delete, and featured defaults.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save commute")
    m2 = update(m1, 1, "charge 75 10 90 11 20 6")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load commute")
    m5 = update(m4, 1, "preset del commute")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "commute: charge 60.0 20 80 7.4 30 5.0")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load commute").ok
}
expect {
    m1 = update(init(0), 1, "preset defaults")
    m2 = update(m1, 1, "preset load dc-fast")
    m1.ok and
        m2.ok and
        List.len(Workspace.list_presets(m1.workspace)) == 3 and
        snapshot(m2) == "charge 82.0 10 80 150.0 42 5.2"
}

## History oracle: newest-first ordering and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save home")
    m4 = update(m3, 1, "charge 40 20 80 11 25 5")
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

## Compare oracle: pin by active and by sequence shows side-by-side deltas.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "charge 40 20 80 11 25 5")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    cmp = update(m4, 1, "compare")
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(lines(cmp), |l| Str.contains(l, "Delta (B-A): -12.0 kWh")) and
        List.any(lines(cmp), |l| Str.contains(l, "Cost delta:  -$4.80 session"))
}

## Undo/redo oracle: restores active state without growing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "charge 40 20 80 11 25 5")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "charge 60.0 20 80 7.4 30 5.0" and
        snapshot(m4) == "charge 40.0 20 80 11.0 25 5.0" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Export oracle: csv, md, json, and graph formats emit expected headers/markers.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "daily") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:ev-charging-planner:preset:daily")
}

## Circuit helper oracle: id-circuits Runtime.energy_for and Runtime.load_for.
expect {
    need = update(init(0), 1, "need 60 7.4 100")
    need.ok and List.any(lines(need), |l| Str.contains(l, "Grid energy (ceil): 7.400 kWh"))
}
expect {
    chg = update(init(0), 1, "charger 36 240 100")
    chg.ok and List.any(lines(chg), |l| Str.contains(l, "Ideal max load (floor): 9.0 kW"))
}

## ASCII view oracle: escape-free printable ASCII and <= 78 cols per line.
expect {
    m = update(example(init(0)), 1, "ascii")
    rendered = Str.join_with(lines(m), "\n")
    m.ok and
        is_escape_free_ascii_within(rendered, 78) and
        is_escape_free_ascii_within(stdio_view(m), 78) and
        Str.contains(rendered, "Circuit floor: 4 h 51 min") and
        Str.contains(rendered, "SoC: [")
}
expect is_escape_free_ascii_within(Str.join_with(lines(update(init(0), 1, "ascii")), "\n"), 78)
