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

## Capacity and percentages in tenths, the load in hundredths of a watt.
UpsParams : {
    battery : U64,
    load : U64,
    efficiency : U64,
    depth : U64,
}

Model : {
    battery : U64,
    load : U64,
    efficiency : U64,
    depth : U64,
    circuit_lines : List(Str),
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "UPS Runtime"
app_id = "ups-runtime"
help = "Enter battery watt-hours, load watts, and optionally inverter efficiency and depth of discharge in percent. Try runtime 1000 200 85 80"
workspace_help = "Workspace: ascii, size <min> <w> [eff] [dod], maxload <wh> <min> [eff] [dod], stage <min:w>..., preset save/load/del/defaults, presets, history [clear], pin a|b [seq], pins clear, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (ascii, size, maxload, stage, presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| sanitize_ascii_lines(Panel.text(panel(model)), 78)

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

init : U64 -> Model
init = |_seed| {
    battery: 0,
    load: 0,
    efficiency: 0,
    depth: 0,
    circuit_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Battery capacity is in watt-hours (volts times amp-hours) and the load in watts. Efficiency and depth of discharge are percentages; they default to 85 and 80. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["runtime", "1000", "200", "85", "80"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => match arg(words, 0) {
        "runtime" => apply_runtime(model, words)
        "size" => apply_size(model, words)
        "maxload" => apply_maxload(model, words)
        "stage" => apply_stage(model, words)
        _ => { ..model, ok: Bool.False, message: help }
    }
}

parse_runtime : List(Str) -> Try(UpsParams, Str)
parse_runtime = |words| {
    count = List.len(words)
    battery = Portions.amount(arg(words, 1), 1)
    load = Portions.amount(arg(words, 2), 2)
    efficiency = if count >= 4 { Portions.amount(arg(words, 3), 1) } else { 850 }
    depth = if count == 5 { Portions.amount(arg(words, 4), 1) } else { 800 }
    if arg(words, 0) != "runtime" or count < 3 or count > 5 {
        Err(help)
    } else if battery == Portions.invalid or battery == 0 {
        Err("Use a battery capacity from 0.1 to 999999.9 Wh.")
    } else if load == Portions.invalid or load == 0 {
        Err("Use a load from 0.01 to 999999.99 W.")
    } else if efficiency == Portions.invalid or efficiency == 0 or efficiency > 1000 {
        Err("Choose an inverter efficiency above 0 and up to 100 percent.")
    } else if depth == Portions.invalid or depth == 0 or depth > 1000 {
        Err("Choose a depth of discharge above 0 and up to 100 percent.")
    } else {
        Ok({ battery, load, efficiency, depth })
    }
}

format_runtime_cmd : UpsParams -> Str
format_runtime_cmd = |p|
    "runtime ${scaled(p.battery, 1)} ${scaled(p.load, 2)} ${scaled(p.efficiency, 1)} ${scaled(p.depth, 1)}"

apply_runtime : Model, List(Str) -> Model
apply_runtime = |model, words| match parse_runtime(words) {
    Err(msg) => { ..model, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_runtime_cmd(p)
        summary = compact_summary(p)
        ws = Workspace.finish_calculation(model.workspace, "runtime", { input, summary })
        {
            ..model,
            battery: p.battery,
            load: p.load,
            efficiency: p.efficiency,
            depth: p.depth,
            workspace: ws,
            mode: Calc,
            ok: Bool.True,
            message: "Assumes a steady load. Heavy loads, cold and battery age cut runtime further.",
        }
    }
}

eff_bps_of : U64, U64 -> U64
eff_bps_of = |efficiency, depth| efficiency * depth / 100

## Circuit-model sizing via id-circuits Runtime.energy_for (rounds up to whole mWh).
apply_size : Model, List(Str) -> Model
apply_size = |model, words| {
    count = List.len(words)
    mins = Portions.amount(arg(words, 1), 0)
    load = Portions.amount(arg(words, 2), 2)
    eff = if count >= 4 { Portions.amount(arg(words, 3), 1) } else { 850 }
    dod = if count == 5 { Portions.amount(arg(words, 4), 1) } else { 800 }
    bps = eff_bps_of(eff, dod)
    if count < 3 or count > 5 {
        { ..model, ok: Bool.False, message: "Usage: size <minutes> <load_w> [eff] [dod]" }
    } else if mins == Portions.invalid or mins == 0 or mins > 1000000 {
        { ..model, ok: Bool.False, message: "Enter minutes from 1 to 1000000." }
    } else if load == Portions.invalid or load == 0 or load > 99999999 {
        { ..model, ok: Bool.False, message: "Use a load from 0.01 to 999999.99 W." }
    } else if eff == Portions.invalid or eff == 0 or eff > 1000 or dod == Portions.invalid or dod == 0 or dod > 1000 or bps == 0 {
        { ..model, ok: Bool.False, message: "Choose eff and dod yielding at least 0.01% combined factor." }
    } else {
        match Runtime.energy_for(mins, load * 10, bps) {
            Err(_) => { ..model, ok: Bool.False, message: "Required battery exceeds circuit model limit (1000000 Wh)." }
            Ok(req_mwh) => {
                req_wh_tenths = (req_mwh + 99) / 100
                out = [
                    "Target: ${duration(mins)} at ${scaled(load, 2)} W (${scaled(eff, 1)}% eff, ${scaled(dod, 1)}% DoD)",
                    "Minimum battery (ceil): ${scaled(req_wh_tenths, 1)} Wh (${req_mwh.to_str()} mWh)",
                    "Effective factor: ${bps.to_str()} bps",
                    "Model: id-circuits Runtime.energy_for",
                ]
                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "UPS battery sizing computed." }
            }
        }
    }
}

## Circuit-model max load via id-circuits Runtime.load_for (floors to whole mW).
apply_maxload : Model, List(Str) -> Model
apply_maxload = |model, words| {
    count = List.len(words)
    wh = Portions.amount(arg(words, 1), 1)
    mins = Portions.amount(arg(words, 2), 0)
    eff = if count >= 4 { Portions.amount(arg(words, 3), 1) } else { 850 }
    dod = if count == 5 { Portions.amount(arg(words, 4), 1) } else { 800 }
    bps = eff_bps_of(eff, dod)
    if count < 3 or count > 5 {
        { ..model, ok: Bool.False, message: "Usage: maxload <wh> <minutes> [eff] [dod]" }
    } else if wh == Portions.invalid or wh == 0 or wh > 9999999 {
        { ..model, ok: Bool.False, message: "Use a battery capacity from 0.1 to 999999.9 Wh." }
    } else if mins == Portions.invalid or mins == 0 or mins > 1000000 {
        { ..model, ok: Bool.False, message: "Enter minutes from 1 to 1000000." }
    } else if eff == Portions.invalid or eff == 0 or eff > 1000 or dod == Portions.invalid or dod == 0 or dod > 1000 or bps == 0 {
        { ..model, ok: Bool.False, message: "Choose eff and dod yielding at least 0.01% combined factor." }
    } else {
        match Runtime.load_for(wh * 100, mins, bps) {
            Err(_) => { ..model, ok: Bool.False, message: "Inputs exceed circuit model range." }
            Ok(load_mw) => {
                out = [
                    "Battery: ${scaled(wh, 1)} Wh for ${duration(mins)} (${scaled(eff, 1)}% eff, ${scaled(dod, 1)}% DoD)",
                    "Max constant load (floor): ${scaled(load_mw, 3)} W (${load_mw.to_str()} mW)",
                    "Effective factor: ${bps.to_str()} bps",
                    "Model: id-circuits Runtime.load_for",
                ]
                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "Maximum supported load computed." }
            }
        }
    }
}

## Multi-stage outage simulation via id-circuits Runtime.remaining_after.
apply_stage : Model, List(Str) -> Model
apply_stage = |model, words| {
    if model.load == 0 {
        { ..model, ok: Bool.False, message: "Run a runtime calculation before simulating outage stages." }
    } else {
        raw_segs = List.drop_first(words, 1)
        if List.is_empty(raw_segs) {
            { ..model, ok: Bool.False, message: "Usage: stage <min:w> [<min:w> ...] (e.g. stage 30:300 60:100)" }
        } else {
            parsed = parse_segments(raw_segs)
            match parsed {
                Err(msg) => { ..model, ok: Bool.False, message: msg }
                Ok(segs) => {
                    bps = eff_bps_of(model.efficiency, model.depth)
                    avail_mwh = model.battery * 100
                    if bps == 0 {
                        { ..model, ok: Bool.False, message: "Effective factor rounds below 1 bps." }
                    } else {
                        match Runtime.remaining_after(avail_mwh, bps, segs) {
                            Ok(left_mwh) => {
                                left_wh_tenths = left_mwh / 100
                                out = [
                                    "Bank: ${scaled(model.battery, 1)} Wh | eff factor: ${bps.to_str()} bps | ${List.len(segs).to_str()} stage(s)",
                                    "Remaining stored energy: ${scaled(left_wh_tenths, 1)} Wh (${left_mwh.to_str()} mWh)",
                                    "Status: all outage stages supported",
                                    "Model: id-circuits Runtime.remaining_after (per-stage ceil)",
                                ]
                                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "Outage stage simulation complete." }
                            }
                            Err(SegmentFailed(idx, _)) => {
                                out = [
                                    "Bank: ${scaled(model.battery, 1)} Wh | eff factor: ${bps.to_str()} bps",
                                    "Status: stage #${(idx + 1).to_str()} exceeded available battery energy",
                                    "Model: id-circuits Runtime.remaining_after (per-stage ceil)",
                                ]
                                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.False, message: "Insufficient energy at stage #${(idx + 1).to_str()}." }
                            }
                            Err(_) => { ..model, ok: Bool.False, message: "Stages exceed circuit model limits (max 64 segments)." }
                        }
                    }
                }
            }
        }
    }
}

parse_segments : List(Str) -> Try(List(Runtime.LoadSegment), Str)
parse_segments = |tokens| {
    init_acc : Try(List(Runtime.LoadSegment), Str)
    init_acc = Ok([])
    List.fold(tokens, init_acc, |acc, tok| match acc {
        Err(msg) => Err(msg)
        Ok(list) => {
            parts = Str.split_on(tok, ":")
            if List.len(parts) != 2 {
                Err("Use min:watts format for each stage (e.g. 30:300).")
            } else {
                mins = Portions.amount(arg(parts, 0), 0)
                w = Portions.amount(arg(parts, 1), 2)
                if mins == Portions.invalid or mins == 0 or mins > 1000000 or w == Portions.invalid or w == 0 or w > 99999999 {
                    Err("Invalid stage '${tok}'. Minutes 1..1000000, watts 0.01..999999.99.")
                } else {
                    Ok(List.append(list, { duration_min: mins, load_mw: w * 10 }))
                }
            }
        }
    })
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, battery: 0, load: 0, efficiency: 0, depth: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_runtime(Str.split_on(ws.active.input, " ")) {
            Ok(p) => { ..model, battery: p.battery, load: p.load, efficiency: p.efficiency, depth: p.depth, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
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
        ("router-mini", { battery: 1200, load: 2500, efficiency: 900, depth: 850 }),
        ("workstation", { battery: 10000, load: 20000, efficiency: 850, depth: 800 }),
        ("rack-2u", { battery: 30000, load: 75000, efficiency: 920, depth: 800 }),
    ]
    List.fold(defaults, ws, |acc, pair| {
        (name, p) = pair
        match Workspace.save_preset(acc, name, format_runtime_cmd(p), compact_summary(p)) {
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
                { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Loaded featured presets: router-mini, workstation, rack-2u." }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        "save" =>
            if Str.is_empty(model.workspace.active.input) {
                { ..model, ok: Bool.False, message: "Run a runtime calculation before saving a preset." }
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
            Err(_) => { ..model, ok: Bool.False, message: "Run a runtime calculation before pinning slot ${slot}." }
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

## The stored energy the load can use, scaled: watt-hours times 10^7.
usable_raw : U64, U64, U64 -> U64
usable_raw = |battery, efficiency, depth| battery * efficiency * depth

## Usable energy divided by `load` (thousandths of a watt), times `scale`,
## rounded half up. Watt-hours over watts gives hours.
per_load_raw : U64, U64, U64, U64, U64 -> U64
per_load_raw = |battery, efficiency, depth, load, scale| {
    num = usable_raw(battery, efficiency, depth) * scale * 1000
    den = 10000000 * load
    (2 * num + den) / (2 * den)
}

compact_summary : UpsParams -> Str
compact_summary = |p| {
    mins = per_load_raw(p.battery, p.efficiency, p.depth, p.load * 10, 60)
    stored = (usable_raw(p.battery, p.efficiency, p.depth) + 500000) / 1000000
    "${duration(mins)} | ${scaled(stored, 1)} Wh usable"
}

signed_diff : U64, U64 -> Str
signed_diff = |b, a|
    if b >= a { "+${(b - a).to_str()}" } else { "-${(a - b).to_str()}" }

signed_scaled1_diff : U64, U64 -> Str
signed_scaled1_diff = |b, a|
    if b >= a { "+${scaled(b - a, 1)}" } else { "-${scaled(a - b, 1)}" }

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
            match (parse_runtime(Str.split_on(a.input, " ")), parse_runtime(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    mins_a = per_load_raw(pa.battery, pa.efficiency, pa.depth, pa.load * 10, 60)
                    mins_b = per_load_raw(pb.battery, pb.efficiency, pb.depth, pb.load * 10, 60)
                    wh_a = (usable_raw(pa.battery, pa.efficiency, pa.depth) + 500000) / 1000000
                    wh_b = (usable_raw(pb.battery, pb.efficiency, pb.depth) + 500000) / 1000000
                    [
                        slot_a_line,
                        "  A: ${compact_summary(pa)}",
                        slot_b_line,
                        "  B: ${compact_summary(pb)}",
                        "Delta (B-A): ${signed_diff(mins_b, mins_a)} min | ${signed_scaled1_diff(wh_b, wh_a)} Wh usable",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

duration : U64 -> Str
duration = |minutes| {
    hours = minutes / 60
    rest = minutes % 60
    if minutes == 0 {
        "under a minute"
    } else if hours == 0 {
        "${rest.to_str()} min"
    } else if rest == 0 {
        "${hours.to_str()} h"
    } else {
        "${hours.to_str()} h ${rest.to_str()} min"
    }
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = power(places)
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else {
        "${(n / unit).to_str()}.${digits(fraction, places)}"
    }
}

power : U64 -> U64
power = |places| match places {
    1 => 10
    2 => 100
    _ => 1000
}

## The fraction's digits, padded with leading zeros to `places`, trailing zeros dropped.
digits : U64, U64 -> Str
digits = |fraction, places| if fraction % 10 == 0 { digits(fraction / 10, places - 1) } else { pad(fraction.to_str(), places) }

pad : Str, U64 -> Str
pad = |text, width| if List.len(Str.to_utf8(text)) >= width { text } else { pad("0${text}", width) }

## Half, the same, one and a half, double and triple the load.
steps : List(U64)
steps = [1, 2, 3, 4, 6]

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.load == 0 {
        []
    } else {
        load = model.load * 10
        tenths = per_load_raw(model.battery, model.efficiency, model.depth, load, 10)
        stored = (usable_raw(model.battery, model.efficiency, model.depth) + 500000) / 1000000
        summary = [
            "Runs about ${duration(per_load_raw(model.battery, model.efficiency, model.depth, load, 60))} (${scaled(tenths, 1)} hours)",
            "${scaled(stored, 1)} Wh usable of ${scaled(model.battery, 1)} Wh",
        ]
        rows = List.map(steps, |k| {
            row_load = model.load * 5 * k
            "At ${scaled(row_load, 3)} W: ${duration(per_load_raw(model.battery, model.efficiency, model.depth, row_load, 60))}"
        })
        List.concat(summary, rows)
    }
}

## Escape-free ASCII runtime curve strictly <= 78 columns per line.
ascii_lines : Model -> List(Str)
ascii_lines = |model| {
    if model.load == 0 {
        [
            "+-- UPS Runtime ------------------------------------------------------------+",
            "| No active estimate. Try: example  or  runtime 1000 200 85 80              |",
            "+---------------------------------------------------------------------------+",
        ]
    } else {
        stored = (usable_raw(model.battery, model.efficiency, model.depth) + 500000) / 1000000
        bps = eff_bps_of(model.efficiency, model.depth)
        max_mins = per_load_raw(model.battery, model.efficiency, model.depth, model.load * 5, 60)
        floor_line = if bps > 0 {
            match Runtime.minutes(model.battery * 100, model.load * 10, bps) {
                Ok(fl) => "Circuit floor: ${duration(fl)} (id-circuits, ${bps.to_str()} bps)"
                Err(_) => "Circuit floor: n/a (outside id-circuits range)"
            }
        } else {
            "Circuit floor: n/a (effective factor below 1 bps)"
        }
        bar_rows = List.map(steps, |k| {
            row_load = model.load * 5 * k
            row_mins = per_load_raw(model.battery, model.efficiency, model.depth, row_load, 60)
            bar = runtime_bar(row_mins, max_mins, 22)
            "x${scaled(k * 5, 1)} [${bar}] ${duration(row_mins)}"
        })
        header = [
            "UPS | ${scaled(model.battery, 1)} Wh | ${scaled(model.load, 2)} W | ${scaled(stored, 1)} Wh usable",
            floor_line,
        ]
        footer = [
            "History: ${List.len(model.workspace.history).to_str()} | Presets: ${List.len(model.workspace.presets).to_str()} | Undo:${yesno(Workspace.can_undo(model.workspace))} Redo:${yesno(Workspace.can_redo(model.workspace))}",
        ]
        List.concat(List.concat(header, bar_rows), footer)
    }
}

runtime_bar : U64, U64, U64 -> Str
runtime_bar = |mins, max_mins, width| {
    filled = if max_mins == 0 {
        0
    } else if mins >= max_mins {
        width
    } else {
        mins * width / max_mins
    }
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

yesno : Bool -> Str
yesno = |flag| if flag { "Y" } else { "N" }

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc => calc_lines(m)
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
snapshot = |m| if m.load == 0 { "" } else {
    format_runtime_cmd({ battery: m.battery, load: m.load, efficiency: m.efficiency, depth: m.depth })
}

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "runtime ") {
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

## Oracles worked by hand: 1000 Wh x 0.85 x 0.80 = 680 Wh usable; 680 / 200 W
## = 3.4 h = 3 h 24 min; at 100 W 6.8 h, at 400 W 1.7 h = 1 h 42 min.
expect lines(example(init(0))) == ["Runs about 3 h 24 min (3.4 hours)", "680 Wh usable of 1000 Wh", "At 100 W: 6 h 48 min", "At 200 W: 3 h 24 min", "At 300 W: 2 h 16 min", "At 400 W: 1 h 42 min", "At 600 W: 1 h 8 min"]
expect lines(update(init(0), 1, "runtime 1000 200")) == lines(example(init(0)))
expect lines(update(init(0), 1, "runtime 1000 200 85")) == lines(example(init(0)))
expect List.take_first(lines(update(init(0), 1, "runtime 500 300 90 50")), 2) == ["Runs about 45 min (0.8 hours)", "225 Wh usable of 500 Wh"]
expect List.take_first(lines(update(init(0), 1, "runtime 1200 600 100 100")), 2) == ["Runs about 2 h (2 hours)", "1200 Wh usable of 1200 Wh"]
expect List.get(lines(update(init(0), 1, "runtime 1.2 999999.99 100 100")), 0) == Ok("Runs about under a minute (0 hours)")
expect List.get(lines(update(init(0), 1, "runtime 12.5 7.5 92.5 50")), 1) == Ok("5.8 Wh usable of 12.5 Wh")
expect List.get(lines(update(init(0), 1, "runtime 12.5 7.5 92.5 50")), 2) == Ok("At 3.75 W: 1 h 33 min")
expect List.get(lines(update(init(0), 1, "runtime 100 0.05")), 2) == Ok("At 0.025 W: 2720 h")
expect scaled(5, 2) == "0.05" and scaled(5, 3) == "0.005" and scaled(3750, 3) == "3.75" and scaled(10, 3) == "0.01" and scaled(250, 2) == "2.5" and scaled(375, 2) == "3.75" and scaled(10000, 1) == "1000" and scaled(125, 1) == "12.5"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "runtime 0 200").ok
expect !update(init(0), 1, "runtime 1000 0").ok
expect !update(init(0), 1, "runtime 1000 200 0").ok
expect !update(init(0), 1, "runtime 1000 200 100.1").ok
expect !update(init(0), 1, "runtime 1000 200 85 101").ok
expect !update(init(0), 1, "runtime 1000 200 85 0").ok
expect !update(init(0), 1, "runtime 1000").ok
expect !update(init(0), 1, "runtime 1000 200 85 80 1").ok
expect !update(init(0), 1, "runtime 1,000 200").ok
expect !update(init(0), 1, "runtime -5 200").ok
expect !update(init(0), 1, "battery 1000 200").ok
expect lines(update(example(init(0)), 1, "runtime 1000 0")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view, with malformed fallback.
expect snapshot(example(init(0))) == "runtime 1000 200 85 80"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "runtime 12.5 7.5 92.5 50"))) == update(init(0), 1, "runtime 12.5 7.5 92.5 50")
expect restore("") == init(0) and restore("battery 1 2") == init(0) and restore("runtime 1000 0") == init(0) and snapshot(init(0)) == ""
expect view(restore(snapshot(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "UPS Runtime") and Str.contains(records(example(init(0))), "Runs about 3 h 24 min (3.4 hours)")
expect Str.contains(stdio_view(example(init(0))), "At 600 W: 1 h 8 min")

## Preset oracle: save, list, load, delete, and featured defaults.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save desk")
    m2 = update(m1, 1, "runtime 500 100 90 80")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load desk")
    m5 = update(m4, 1, "preset del desk")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "desk: runtime 1000 200 85 80")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load desk").ok
}
expect {
    m1 = update(init(0), 1, "preset defaults")
    m2 = update(m1, 1, "preset load rack-2u")
    m1.ok and
        m2.ok and
        List.len(Workspace.list_presets(m1.workspace)) == 3 and
        snapshot(m2) == "runtime 3000 750 92 80"
}

## History oracle: newest-first and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save home")
    m4 = update(m3, 1, "runtime 500 250 90 80")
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

## Compare oracle: side-by-side runtime and usable Wh deltas.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "runtime 500 250 90 80")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    cmp = update(m4, 1, "compare")
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(lines(cmp), |l| Str.contains(l, "Delta (B-A): -118 min | -320 Wh usable"))
}

## Undo/redo oracle: restores active state without growing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "runtime 500 250 90 80")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "runtime 1000 200 85 80" and
        snapshot(m4) == "runtime 500 250 90 80" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Export oracle: csv, md, json, and graph emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save nas")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "nas") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:ups-runtime:preset:nas")
}

## Circuit helper oracle: id-circuits Runtime.energy_for, load_for, remaining_after.
expect {
    sz = update(init(0), 1, "size 120 100 100 100")
    sz.ok and List.any(lines(sz), |l| Str.contains(l, "Minimum battery (ceil): 200 Wh"))
}
expect {
    ml = update(init(0), 1, "maxload 100 96 80 100")
    ml.ok and List.any(lines(ml), |l| Str.contains(l, "Max constant load (floor): 50 W"))
}
expect {
    st_ok = update(example(init(0)), 1, "stage 60:200 60:100")
    st_fail = update(example(init(0)), 1, "stage 60:200 180:200")
    st_ok.ok and
        List.any(lines(st_ok), |l| Str.contains(l, "Status: all outage stages supported")) and
        !st_fail.ok and
        List.any(lines(st_fail), |l| Str.contains(l, "stage #2 exceeded"))
}

## ASCII view oracle: escape-free printable ASCII and <= 78 cols per line.
expect {
    m = update(example(init(0)), 1, "ascii")
    rendered = Str.join_with(lines(m), "\n")
    m.ok and
        is_escape_free_ascii_within(rendered, 78) and
        is_escape_free_ascii_within(stdio_view(m), 78) and
        Str.contains(rendered, "Circuit floor: 3 h 24 min") and
        Str.contains(rendered, "x0.5 [")
}
expect is_escape_free_ascii_within(Str.join_with(lines(update(init(0), 1, "ascii")), "\n"), 78)
