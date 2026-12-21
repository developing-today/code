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
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Include return miles for a round trip and use the fuel price per gallon. ${help} ${ws_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => match handle_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    miles : U64,
    mpg : U64,
    mills : U64,
    people : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Trip Cost"
app_id = "trip-cost"
history_cap = 32
help = "Enter total miles, miles per gallon, fuel price and travelers. Try trip 300 30 3.5 2"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    miles: 0,
    mpg: 0,
    mills: 0,
    people: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, miles: 0, mpg: 0, mills: 0, people: 0 }

example : Model -> Model
example = |model| apply(model, ["trip", "300", "30", "3.5", "2"])

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    miles = Portions.amount(arg(words, 1), 2)
    mpg = Portions.amount(arg(words, 2), 2)
    mills = Portions.amount(arg(words, 3), 3)
    people = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "trip" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "Enter the total trip distance from 0.01 to 99999.99 miles." }
    } else if mpg == 0 or mpg > 999999 {
        { ..model, ok: Bool.False, message: "Enter fuel economy from 0.01 to 9999.99 miles per gallon." }
    } else if mills > 999999 {
        { ..model, ok: Bool.False, message: "Enter a gallon price from 0 to 999.999 with up to three decimals." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole number of travelers from 1 to 100." }
    } else {
        { ..model, miles, mpg, mills, people, ok: Bool.True, message: "Estimate for fuel only. Include return miles for a round trip." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| match words {
    ["preset", "save", ..] => Handled(save_preset(model, join_from(words, 2)))
    ["preset", "load", ..] => Handled(load_preset(model, join_from(words, 2)))
    ["preset", "del", ..] => Handled(delete_preset(model, join_from(words, 2)))
    ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "Use: preset save|load|del <name>" })
    ["presets"] => Handled(show_presets(model))
    ["history"] => Handled(show_history(model))
    ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
    ["history", ..] => Handled({ ..model, ok: Bool.False, message: "Use: history | history clear" })
    ["pin", "a"] => Handled(pin_slot(model, SlotA))
    ["pin", "b"] => Handled(pin_slot(model, SlotB))
    ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "Use: pin a | pin b" })
    ["compare"] => Handled(show_compare(model))
    ["undo"] => Handled(do_undo(model))
    ["redo"] => Handled(do_redo(model))
    ["export", "csv"] => Handled(export_workspace(model, Csv))
    ["export", "md"] => Handled(export_workspace(model, Md))
    ["export", "json"] => Handled(export_workspace(model, Json))
    ["export", "graph"] => Handled(export_workspace(model, Graph))
    ["export", ..] => Handled({ ..model, ok: Bool.False, message: "Use: export csv | export md | export json | export graph" })
    _ => NotWorkspace
}

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

summary_line : Model -> Str
summary_line = |model| arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    base = { ..reset_fields(model), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else {
        loaded = parse_calc(base, Str.split_on(input, " "))
        if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    }
}

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    cmd = snapshot(model)
    name = Str.trim(raw_name)
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Calculate a valid result before saving a preset." }
    } else {
        summary = summary_line(model)
        match Workspace.save_preset(model.workspace, raw_name, cmd, summary) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: "Saved preset \"${name}\"." }
        }
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}. Enter presets to list saved presets." }
            Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset del <name>" }
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
        }
    }
}

show_presets : Model -> Model
show_presets = |model| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name>" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.input} (${p.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${(List.len(saved)).to_str()} preset(s). Use: preset load <name> | preset del <name>" }
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "History is empty." }
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} ${e.input} -> ${e.summary}")
        noun = if count == 1 { "entry" } else { "entries" }
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${count.to_str()} recent ${noun} (newest first). Use: pin a | pin b | history clear" }
    }
}

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
    }
}

pin_slot : Model, [SlotA, SlotB] -> Model
pin_slot = |model, slot| {
    cmd = snapshot(model)
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Calculate a valid result before pinning slot ${slot_label}." }
    } else {
        entry = current_entry(model, cmd)
        next_ws = match slot {
            SlotA => Workspace.pin_slot_a(model.workspace, entry)
            SlotB => Workspace.pin_slot_b(model.workspace, entry)
        }
        { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot ${slot_label}: ${entry.input} (${entry.summary})." }
    }
}

show_compare : Model -> Model
show_compare = |model| match (model.workspace.slot_a, model.workspace.slot_b) {
    (Empty, Empty) => { ..model, workspace_view: Lines([]), ok: Bool.True, message: "Both comparison slots are empty. Use: pin a and pin b" }
    (Pinned(a), Empty) => {
        out = ["Slot A: ${a.input} -> ${a.summary}", "Slot B: (empty)"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot B with: pin b" }
    }
    (Empty, Pinned(b)) => {
        out = ["Slot A: (empty)", "Slot B: ${b.input} -> ${b.summary}"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot A with: pin a" }
    }
    (Pinned(a), Pinned(b)) => {
        relation = if a.input == b.input { "Same inputs" } else { "Different inputs" }
        out = [
            "Slot A: ${a.input} -> ${a.summary}",
            "Slot B: ${b.input} -> ${b.summary}",
            "Status: ${relation}",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Comparing slot A and slot B." }
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty state." } else { "Undid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Redid to empty state." } else { "Redid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

export_workspace : Model, [Csv, Md, Json, Graph] -> Model
export_workspace = |model, format| match format {
    Csv => {
        text = Workspace.to_csv(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as CSV." }
    }
    Md => {
        text = Workspace.to_markdown(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as Markdown." }
    }
    Json => {
        text = Workspace.to_json(model.workspace)
        { ..model, workspace_view: Lines([text]), ok: Bool.True, message: "Exported workspace as JSON." }
    }
    Graph => {
        text = Workspace.to_graph_records(model.workspace, app_id)
        if text == "" {
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet. Calculate a result or save a preset first." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
        }
    }
}

## Pad the fraction to exactly the width of the divisor minus one digit.
fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

share : U64, U64 -> Str
share = |count, cents| {
    if count == 1 { "1 person pays $${fixed(cents, 100)}" } else { "${count.to_str()} people pay $${fixed(cents, 100)}" }
}

fuel : U64 -> Str
fuel = |thousandths| {
    if thousandths == 0 {
        "under 0.001 gallons"
    } else if thousandths == 1000 {
        "1.000 gallon"
    } else {
        "${fixed(thousandths, 1000)} gallons"
    }
}

## Distance and efficiency are both in hundredths. Cancel those scales,
## then convert mills to cents using the unrounded ratio. The largest
## numerator is below 10^13. Round once and distribute every extra cent.
calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.people == 0 or !model.ok {
        []
    } else {
        gallons = (model.miles * 1000 + model.mpg / 2) / model.mpg
        total = (model.miles * model.mills + model.mpg * 5) / (model.mpg * 10)
        base = total / model.people
        extra = total % model.people
        header = ["Fuel cost: $${fixed(total, 100)}", "Fuel needed: ${fuel(gallons)}"]
        first = if extra > 0 { List.append(header, share(extra, base + 1)) } else { header }
        List.append(first, share(model.people - extra, base))
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => calc_lines(model)
        }
    }
}

## Recompute the estimate from canonical inputs, never from displayed gallons.
snapshot : Model -> Str
snapshot = |m| if m.people == 0 { "" } else {
    "trip ${fixed(m.miles, 100)} ${fixed(m.mpg, 100)} ${fixed(m.mills, 1000)} ${m.people.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "trip ") { update(init(0), 1, text) } else { init(0) }

## Oracles: exact fuel quantities, half cents, unrounded ratios and remainder conservation.
expect lines(example(init(0))) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
expect lines(update(init(0), 1, "trip 1 3 3.015 3")) == ["Fuel cost: $1.01", "Fuel needed: 0.333 gallons", "2 people pay $0.34", "1 person pays $0.33"]
expect lines(update(init(0), 1, "trip 1 2 0.01 2")) == ["Fuel cost: $0.01", "Fuel needed: 0.500 gallons", "1 person pays $0.01", "1 person pays $0.00"]
expect lines(update(init(0), 1, "trip 0.01 9999.99 0 1")) == ["Fuel cost: $0.00", "Fuel needed: under 0.001 gallons", "1 person pays $0.00"]
expect lines(update(init(0), 1, "trip 0.01 0.01 0 100")) == ["Fuel cost: $0.00", "Fuel needed: 1.000 gallon", "100 people pay $0.00"]
expect !update(init(0), 1, "trip 0 30 2 2").ok
expect !update(init(0), 1, "trip 300 0 2 2").ok
expect !update(init(0), 1, "trip 300 30 2.1111 2").ok
expect !update(init(0), 1, "trip 300 30 2 0").ok
expect !update(init(0), 1, "trip 100000 30 2 2").ok
expect !update(init(0), 1, "trip 1 10000 2 2").ok
expect !update(init(0), 1, "trip 1 30 1000 2").ok
expect !update(init(0), 1, "trip 1 30 2 101").ok
expect !update(init(0), 1, "trip 1 30 2 1.5").ok
expect snapshot(update(example(init(0)), 1, "trip 0")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "trip 0")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("sale 80 25 5.5") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Trip Cost")
expect Str.contains(records(example(init(0))), "$17.50")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "preset save weekend")
    m3 = update(m2, 1, "trip 120 40 4.0 1")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load weekend")
    deleted = update(loaded, 1, "preset del weekend")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load weekend")
    m2.ok
    and arg(lines(listed), 0) == "weekend: trip 300.00 30.00 3.500 2 (Fuel cost: $35.00)"
    and loaded.ok
    and lines(loaded) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "trip 120 40 4.0 1")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(arg(lines(hist), 0), "#2 trip 120.00 40.00 4.000 1")
    and Str.starts_with(arg(lines(hist), 1), "#1 trip 300.00 30.00 3.500 2")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "trip 120 40 4.0 1")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and arg(lines(cmp), 0) == "Slot A: trip 300.00 30.00 3.500 2 -> Fuel cost: $35.00"
    and arg(lines(cmp), 1) == "Slot B: trip 120.00 40.00 4.000 1 -> Fuel cost: $12.00"
    and arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "trip 120 40 4.0 1")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore("trip 300 30 3.5 2")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:trip-cost:preset:base")
    and lines(legacy) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
    and snapshot(legacy) == "trip 300.00 30.00 3.500 2"
}
