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

DoughParams : {
    flour : U64,
    water : U64,
    starter : U64,
    starter_hydration : U64,
    target : U64,
}

Model : {
    flour : U64,
    water : U64,
    starter : U64,
    starter_hydration : U64,
    target : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Sourdough Hydration"
app_id = "sourdough-hydration"
help = "Enter flour, water and starter in grams, the starter hydration percent and the target total dough in grams. Try dough 500 350 100 100 1000"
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
    Help => { ..model, ok: Bool.True, message: "${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

init : U64 -> Model
init = |_seed| {
    flour: 0,
    water: 0,
    starter: 0,
    starter_hydration: 0,
    target: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["dough", "500", "350", "100", "100", "1000"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_calc(model, words)
}

parse_dough : List(Str) -> Try(DoughParams, Str)
parse_dough = |words| {
    flour = Portions.amount(arg(words, 1), 0)
    water = Portions.amount(arg(words, 2), 0)
    starter = Portions.amount(arg(words, 3), 0)
    starter_hydration = Portions.amount(arg(words, 4), 0)
    target = Portions.amount(arg(words, 5), 0)
    if arg(words, 0) != "dough" or List.len(words) != 6 {
        Err(help)
    } else if flour == 0 or flour > 99999 {
        Err("Enter flour from 1 to 99999 grams.")
    } else if water > 99999 {
        Err("Enter water from 0 to 99999 grams.")
    } else if starter > 99999 {
        Err("Enter starter from 0 to 99999 grams.")
    } else if starter_hydration == 0 or starter_hydration > 300 {
        Err("Enter the starter hydration as a whole percent from 1 to 300.")
    } else if target == 0 or target > 999999 {
        Err("Enter a target total dough from 1 to 999999 grams.")
    } else {
        Ok({ flour, water, starter, starter_hydration, target })
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_dough(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
    Ok(d) => {
        input = format_dough_cmd(d)
        summary = Str.join_with(calc_lines_for(d), " | ")
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "dough", input, summary)
        {
            flour: d.flour,
            water: d.water,
            starter: d.starter,
            starter_hydration: d.starter_hydration,
            target: d.target,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: "Total hydration counts the starter in both the flour and water totals, per the filed worked example. Scaled amounts round to the nearest gram.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, flour: 0, water: 0, starter: 0, starter_hydration: 0, target: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_dough(Str.split_on(ws.active.input, " ")) {
            Ok(d) => {
                flour: d.flour,
                water: d.water,
                starter: d.starter,
                starter_hydration: d.starter_hydration,
                target: d.target,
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
                { ..model, ok: Bool.False, message: "Run a dough calculation before saving a preset." }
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
            Err(_) => { ..model, ok: Bool.False, message: "Run a dough calculation before pinning slot ${slot}." }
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

fmt_tenths : U64 -> Str
fmt_tenths = |t| "${(t / 10).to_str()}.${(t % 10).to_str()}%"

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
            match (parse_dough(Str.split_on(a.input, " ")), parse_dough(Str.split_on(b.input, " "))) {
                (Ok(da), Ok(db)) => {
                    ha = hydration_tenths_for(da)
                    hb = hydration_tenths_for(db)
                    [slot_a_line, slot_b_line, "Hydration: A=${fmt_tenths(ha)}, B=${fmt_tenths(hb)}"]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

hydration_tenths_for : DoughParams -> U64
hydration_tenths_for = |d| ((d.water + d.starter) * 1000 + (d.flour + d.starter) / 2) / (d.flour + d.starter)

hydration_tenths : Model -> U64
hydration_tenths = |m| hydration_tenths_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })

scaled_for : DoughParams, U64 -> U64
scaled_for = |d, value| {
    total = d.flour + d.water + d.starter
    (value * d.target * 2 + total) / (2 * total)
}

scaled : Model, U64 -> U64
scaled = |m, value| scaled_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target }, value)

calc_lines_for : DoughParams -> List(Str)
calc_lines_for = |d| {
    tenths = hydration_tenths_for(d)
    whole = tenths / 10
    part = tenths % 10
    flour_g = scaled_for(d, d.flour)
    water_g = scaled_for(d, d.water)
    starter_g = scaled_for(d, d.starter)
    [
        "Total hydration: ${whole.to_str()}.${part.to_str()}%",
        "Scaled flour: ${flour_g.to_str()} g",
        "Scaled water: ${water_g.to_str()} g",
        "Scaled starter: ${starter_g.to_str()} g",
    ]
}

format_dough_cmd : DoughParams -> Str
format_dough_cmd = |d|
    "dough ${d.flour.to_str()} ${d.water.to_str()} ${d.starter.to_str()} ${d.starter_hydration.to_str()} ${d.target.to_str()}"

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc =>
        if m.flour == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })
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
snapshot = |m| if m.flour == 0 { "" } else {
    format_dough_cmd({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "dough ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example (500 g flour, 350 g water, 100 g starter
## at 100% hydration -> 75.0% total hydration; the formula scaled to a 1,000 g
## dough lists 526 g flour, 368 g water, 105 g starter), plus boundary cases.
expect lines(example(init(0))) == ["Total hydration: 75.0%", "Scaled flour: 526 g", "Scaled water: 368 g", "Scaled starter: 105 g"]
expect lines(restore("dough 100 0 0 100 100")) == ["Total hydration: 0.0%", "Scaled flour: 100 g", "Scaled water: 0 g", "Scaled starter: 0 g"]
expect lines(restore("dough 200 150 0 100 350")) == ["Total hydration: 75.0%", "Scaled flour: 200 g", "Scaled water: 150 g", "Scaled starter: 0 g"]
expect !restore("dough 0 350 100 100 1000").ok
expect !restore("dough 500 350 100 0 1000").ok
expect !restore("dough 500 350 100 301 1000").ok
expect !restore("dough 500 350 100 100 0").ok
expect !restore("dough 500 350 100.5 100 1000").ok
expect !restore("dough 500 350").ok
expect snapshot(restore("dough 1 2 3 4 5")) == "dough 1 2 3 4 5"
expect snapshot(update(example(init(0)), 1, "dough bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "dough bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sourdough Hydration")
expect Str.contains(records(example(init(0))), "75.0%")
expect Str.contains(stdio_view(example(init(0))), "Scaled flour: 526 g")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save boule")
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load boule")
    m5 = update(m4, 1, "preset del boule")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "boule: dough 500 350 100 100 1000")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load boule").ok
}

## Workspace oracle: history newest-first and clear preserves presets and pinned slots.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save country")
    m4 = update(m3, 1, "dough 400 320 80 100 800")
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

## Workspace oracle: A/B compare shows hydration percentages for both pinned doughs.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Hydration: A=75.0%, B=83.3%"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "dough 500 350 100 100 1000" and
        snapshot(m4) == "dough 400 320 80 100 800" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save hearth")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "hearth") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:sourdough-hydration:preset:hearth")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore("dough 500 350 100 100 1000")
    legacy.ok and legacy == example(init(0))
}
