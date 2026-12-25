import kit.Commands
import kit.Panel
import shared.Portions
import circuits.Runtime
import util.Workspace
import util.WorkspaceModes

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

title = "UPS Runtime"
app_id = "ups-runtime"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter battery watt-hours, load watts, and optionally inverter efficiency and depth of discharge in percent. Try runtime 1000 200 85 80"
workspace_help = "Workspace: ascii, size <min> <w> [eff] [dod], maxload <wh> <min> [eff] [dod], stage <min:w>..., preset save/load/del/defaults, presets, history [clear], pin a|b [seq], pins clear, compare, undo, redo, export csv|md|json|graph."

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
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| sanitize_ascii_lines(Panel.text(panel(model)), 78)

records : Model -> Str
records = |model| Panel.records(panel(model))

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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Battery capacity is in watt-hours (volts times amp-hours) and the load in watts. Efficiency and depth of discharge are percentages; they default to 85 and 80. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

example : Model -> Model
example = |model| apply(clear_game(model), ["runtime", "1000", "200", "85", "80"])

apply : Model, List(Str) -> Model
apply = |model, words| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: paused_text(model) }
} else {
    result = match try_workspace(model, words) {
        Ok(next) => next
        Err(NotWorkspace) => match Commands.arg(words, 0) {
            "runtime" => apply_runtime(model, words)
            "size" => apply_size(model, words)
            "maxload" => apply_maxload(model, words)
            "stage" => apply_stage(model, words)
            _ => { ..model, ok: Bool.False, message: help }
        }
    }
    if result.ok { clear_game(result) } else { result }
}

parse_runtime : List(Str) -> Try(UpsParams, Str)
parse_runtime = |words| {
    count = List.len(words)
    battery = Portions.amount(Commands.arg(words, 1), 1)
    load = Portions.amount(Commands.arg(words, 2), 2)
    efficiency = if count >= 4 { Portions.amount(Commands.arg(words, 3), 1) } else { 850 }
    depth = if count == 5 { Portions.amount(Commands.arg(words, 4), 1) } else { 800 }
    if Commands.arg(words, 0) != "runtime" or count < 3 or count > 5 {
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
    mins = Portions.amount(Commands.arg(words, 1), 0)
    load = Portions.amount(Commands.arg(words, 2), 2)
    eff = if count >= 4 { Portions.amount(Commands.arg(words, 3), 1) } else { 850 }
    dod = if count == 5 { Portions.amount(Commands.arg(words, 4), 1) } else { 800 }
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
    wh = Portions.amount(Commands.arg(words, 1), 1)
    mins = Portions.amount(Commands.arg(words, 2), 0)
    eff = if count >= 4 { Portions.amount(Commands.arg(words, 3), 1) } else { 850 }
    dod = if count == 5 { Portions.amount(Commands.arg(words, 4), 1) } else { 800 }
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
                mins = Portions.amount(Commands.arg(parts, 0), 0)
                w = Portions.amount(Commands.arg(parts, 1), 2)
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
try_workspace = |model, words| match Commands.arg(words, 0) {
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
        if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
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
handle_preset = |model, words|
    match Commands.arg(words, 1) {
        "defaults" =>
            if List.len(words) == 2 {
                ws = seed_default_presets(model.workspace)
                { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Loaded featured presets: router-mini, workstation, rack-2u." }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        _ => WorkspaceModes.preset_with(model, words, "Run a runtime calculation", load_active_fields, "Usage: preset save|load|del <name> | preset defaults")
    }

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceModes.history(model, words)

active_entry_for_pin : Workspace.State -> Try(Workspace.Entry, [NoActive])
active_entry_for_pin = |ws| WorkspaceModes.active_entry(ws)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    count = List.len(words)
    if (count != 2 and count != 3) or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a [seq] | pin b [seq]" }
    } else if count == 3 {
        seq = Portions.amount(Commands.arg(words, 2), 0)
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
handle_export = |model, words| WorkspaceModes.export(model, words)

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved. Try preset defaults or preset save <name>." } else { "Showing ${count.to_str()} saved preset(s)." }
}

compare_message : Workspace.State -> Str
compare_message = |ws| WorkspaceModes.compare_message(ws)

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

snapshot_base : Model -> Str
snapshot_base = |m| if m.load == 0 { "" } else {
    format_runtime_cmd({ battery: m.battery, load: m.load, efficiency: m.efficiency, depth: m.depth })
}

restore_base : Str -> Model
restore_base = |text|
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
    "undo" => if List.len(words) == 1 and model.game_status != 0 and model.has_prev {
        game_undo(model)
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Nothing to undo." }
    } else {
        apply(clear_game(model), words)
    }
    "preset" => workspace_submit(model, words)
    "presets" => workspace_submit(model, words)
    "history" => workspace_submit(model, words)
    "pin" => workspace_submit(model, words)
    "pins" => workspace_submit(model, words)
    "compare" => workspace_submit(model, words)
    "redo" => workspace_submit(model, words)
    "ascii" => workspace_submit(model, words)
    "export" => workspace_submit(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}


## Workspace commands are paused mid-job (game undo takes the `undo`
## word); after a win/loss they clear the campaign first.
workspace_submit : Model, List(Str) -> Model
workspace_submit = |model, words| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: paused_text(model) }
} else {
    apply(clear_game(model), words)
}

paused_text : Model -> Str
paused_text = |m| "The calculator and workspace are paused during job ${m.game_level.to_str()}/8 - answer, hint, undo, or quit first."


## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award, undo takes back one move. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Button row + Panel actions drive the same commands as
## the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: 500 Wh battery, 80% efficiency, 50% depth of discharge. Usable watt-hours?" } else if level == 2 { "Job 2: 1000 Wh battery, 200 W load, 85% efficiency, 80% depth. Runtime in minutes?" } else if level == 3 { "Job 3: 600 Wh battery, 50 W load, 80% efficiency, 75% depth. Runtime in minutes?" } else if level == 4 { "Job 4: size a battery for 120 minutes at 100 W, 80% efficiency, 50% depth. Minimum watt-hours?" } else if level == 5 { "Job 5: 1000 Wh battery must last 120 minutes, 85% efficiency, 80% depth. Maximum load in watts?" } else if level == 6 { "Job 6: 1000 Wh bank, 80% efficiency, 50% depth; stages 30 min at 200 W then 60 min at 100 W. Stored watt-hours remaining?" } else if level == 7 { "Job 7: 2400 Wh battery must last 240 minutes, 90% efficiency, 80% depth. Maximum load in watts?" } else if level == 8 { "Job 8: 2000 Wh bank, 85% efficiency, 80% depth; after 60 min at 340 W, how many minutes at 170 W remain?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 200 } else if level == 2 { 204 } else if level == 3 { 432 } else if level == 4 { 500 } else if level == 5 { 340 } else if level == 6 { 500 } else if level == 7 { 432 } else if level == 8 { 360 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "Wh usable" } else if level == 2 { "minutes" } else if level == 3 { "minutes" } else if level == 4 { "Wh" } else if level == 5 { "watts" } else if level == 6 { "Wh remaining" } else if level == 7 { "watts" } else if level == 8 { "minutes" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Usable energy = battery x efficiency x depth of discharge." } else if level == 2 { "Usable energy first: 1000 x 0.85 x 0.80 watt-hours." } else if level == 3 { "Usable energy first: 600 x 0.80 x 0.75 watt-hours." } else if level == 4 { "Energy delivered first: 100 W for 120 minutes." } else if level == 5 { "Usable energy first: 1000 x 0.85 x 0.80 watt-hours." } else if level == 6 { "The combined factor is 0.80 x 0.50 = 0.40; stored energy used is delivered over 0.40." } else if level == 7 { "Usable energy first: 2400 x 0.90 x 0.80 watt-hours." } else if level == 8 { "The combined factor is 0.85 x 0.80 = 0.68; the stage uses 340 / 0.68 stored watt-hours." } else { "" }
} else if which == 2 {
    if level == 1 { "That is 500 x 0.80 x 0.50." } else if level == 2 { "That is 680 Wh usable at a 200 W load." } else if level == 3 { "That is 360 Wh usable at a 50 W load." } else if level == 4 { "That is 200 Wh delivered, at a combined factor of 0.80 x 0.50." } else if level == 5 { "That is 680 Wh usable spread over 2 hours." } else if level == 6 { "Delivered: 200 W for half an hour plus 100 W for an hour." } else if level == 7 { "That is 1728 Wh usable spread over 4 hours." } else if level == 8 { "That leaves 1500 Wh stored, of which 68% is usable at 170 W." } else { "" }
} else {
    if level == 1 { "500 x 0.4 - no rounding needed." } else if level == 2 { "680 / 200 = 3.4 hours; convert to minutes." } else if level == 3 { "360 / 50 = 7.2 hours; convert to minutes." } else if level == 4 { "Divide 200 Wh by the 0.40 combined factor." } else if level == 5 { "Divide 680 Wh by 2 hours." } else if level == 6 { "200 Wh delivered uses 500 Wh stored; subtract from 1000." } else if level == 7 { "Divide 1728 Wh by 4 hours." } else if level == 8 { "1020 Wh usable at 170 W is 6 hours; convert to minutes." } else { "" }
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
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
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
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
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
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer exactly." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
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
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new number.",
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
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer exactly!",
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
            "Goal: clear 8 UPS jobs - exact usable watt-hours, minutes and watts.",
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
## one-step undo state, so host saves restore the whole game. Workspace
## state itself is not in the snapshot, as before.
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
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or level == 8)
        and (status != 3 or (lives == 0 and tries == 0))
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
expect snapshot_body(example(init(0))) == "runtime 1000 200 85 80"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "runtime 12.5 7.5 92.5 50"))) == update(init(0), 1, "runtime 12.5 7.5 92.5 50")
expect restore_body("") == init(0) and restore_body("battery 1 2") == init(0) and restore_body("runtime 1000 0") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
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
        snapshot_body(m2) == "runtime 3000 750 92 80"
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
        snapshot_body(m3) == "runtime 1000 200 85 80" and
        snapshot_body(m4) == "runtime 500 250 90 80" and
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

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 first-try, no hints; answers
## 200 Wh usable, 204 min, 432 min, 500 Wh, 340 W, 500 Wh remaining,
## 432 W, 360 min by the calculator's own formulas); misses cost tries
## then lives; hint/undo/next/quit and snapshot restore work; the
## calculator and workspace are paused mid-job and clear it after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 200"), 1, "answer 204"), 1, "answer 432"), 1, "answer 500"), 1, "answer 340"), 1, "answer 500"), 1, "answer 432"), 1, "answer 360")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
        and update(won, 1, "runtime 1000 200 85 80").game_status == 0
        and lines(update(won, 1, "runtime 1000 200 85 80")) == lines(example(init(0)))
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    hinted = update(update(m1, 1, "hint"), 1, "answer 200")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and hinted.game_level == 2 and hinted.game_score == 110
        and Str.contains(view(m1), "[Answer]")
        and Str.contains(view(m1), "Job 1: 500 Wh battery")
        and snapshot_body(restore_body(snapshot_body(m2))) == snapshot_body(m2)
        and update(m1, 1, "quit").game_status == 0
        and !update(m1, 1, "runtime 1000 200 85 80").ok
        and update(m1, 1, "runtime 1000 200 85 80").game_status == 1
        and !update(m1, 1, "history").ok
        and update(m1, 1, "history").game_status == 1
        and !update(m1, 1, "undo").ok
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    over = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and Str.contains(view(m3), "DANGER: last try")
        and over.game_status == 3 and over.game_lives == 0
        and Str.contains(view(over), "GAME OVER")
        and update(over, 1, "next").game_status == 1
}
expect {
    m1 = update(init(0), 1, "play")
    picked = update(update(update(m1, 1, "+"), 1, "+"), 1, "-")
    picked.game_pick == 2
        and update(m1, 1, "200").game_level == 2
        and update(update(m1, 1, "+"), 1, "answer").game_tries == 2
        and snapshot_body(restore_body(snapshot_body(picked))) == snapshot_body(picked)
}
expect {
    m1 = update(example(init(0)), 1, "play")
    quit = update(m1, 1, "quit")
    undone = update(quit, 1, "undo")
    snapshot_body(m1) == "runtime 1000 200 85 80 game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0"
        and restore_body(snapshot_body(m1)).game_status == 1
        and snapshot_body(restore_body(snapshot_body(m1))) == snapshot_body(m1)
        and restore_body("runtime 1000 200 85 80") == example(init(0))
        and restore_body("game 1 0 0 0 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and quit.game_status == 0
        and undone.ok and snapshot_body(undone) == ""
}
