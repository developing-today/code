import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import lib.RocText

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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    area : U64,
    coats : U64,
    coverage : U64,
    extra : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

title = "Paint Plan"
app_id = "paint-plan"
help = "Enter surface area, coats, coverage per can and extra percent. Try paint 420 2 350 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    area: 0,
    coats: 0,
    coverage: 0,
    extra: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

example : Model -> Model
example = |model| apply(model, ["paint", "420", "2", "350", "10"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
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

apply : Model, List(Str) -> Model
apply = |model, words| {
    area = Portions.amount(Commands.arg(words, 1), 2)
    coats = Portions.amount(Commands.arg(words, 2), 0)
    coverage = Portions.amount(Commands.arg(words, 3), 2)
    extra = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "paint" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if area == 0 or area == Portions.invalid or coverage == 0 or coverage == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use an area and coverage from 0.01 to 999999.99." }
    } else if coats < 1 or coats > 10 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose 1 to 10 whole coats." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole extra percentage from 0 to 100." }
    } else {
        next = { ..model, area, coats, coverage, extra, ok: Bool.True, extra_lines: [], message: "Measure area and coverage in the same square units." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_body(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        area = Portions.amount(Commands.arg(words, 1), 2)
        coats = Portions.amount(Commands.arg(words, 2), 0)
        coverage = Portions.amount(Commands.arg(words, 3), 2)
        extra = Portions.amount(Commands.arg(words, 4), 0)
        if Commands.arg(words, 0) == "paint" and List.len(words) == 5 and area != 0 and area != Portions.invalid and coverage != 0 and coverage != Portions.invalid and coats >= 1 and coats <= 10 and extra <= 100 {
            { ..model, area, coats, coverage, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot_body(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

area_text : U64 -> Str
area_text = |n| {
    base = hundredths(n / 100)
    if n % 100 == 0 { base } else { "${base}${RocText.zero_pad(n % 100, 2)}" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.coverage == 0 {
        []
    } else {
        needed = m.area * m.coats * (100 + m.extra)
        per_can = m.coverage * 100
        cans = (needed + per_can - 1) / per_can
        left = cans * per_can - needed
        buy = if cans == 1 { "Buy 1 can" } else { "Buy ${cans.to_str()} cans" }
        [
            buy,
            "Area with extra: ${area_text(needed)}",
            "Coverage left: ${area_text(left)}",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Area and coverage enter as hundredths. Retain ten-thousandths through
## the percentage adjustment. The largest requirement is less than 2e11.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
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
snapshot_body = |m| if m.coverage == 0 { "" } else {
    "paint ${hundredths(m.area)} ${m.coats.to_str()} ${hundredths(m.coverage)} ${m.extra.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "paint ") { update(init(0), 1, text) } else { init(0) }

## Oracles: exact multiples, the smallest positive excess and maximum inputs.
expect lines(example(init(0))) == ["Buy 3 cans", "Area with extra: 924.00", "Coverage left: 126.00"]
expect lines(restore_body("paint 350 1 350 0")) == ["Buy 1 can", "Area with extra: 350.00", "Coverage left: 0.00"]
expect lines(restore_body("paint 0.01 1 0.01 1")) == ["Buy 2 cans", "Area with extra: 0.0101", "Coverage left: 0.0099"]
expect lines(restore_body("paint 999999.99 10 0.01 100")) == ["Buy 1999999980 cans", "Area with extra: 19999999.80", "Coverage left: 0.00"]
expect !restore_body("paint 0 1 350 0").ok
expect !restore_body("paint 1 1 0 0").ok
expect !restore_body("paint 1 0 1 0").ok
expect !restore_body("paint 1 11 1 0").ok
expect !restore_body("paint 1 1 350 101").ok
expect !restore_body("paint 10.001 1 90 0").ok
expect !restore_body("paint 10 1.5 90 0").ok
expect !restore_body("paint 10 1 90 1.5").ok
expect !restore_body("paint 1000000 1 90 0").ok
expect snapshot_body(restore_body("paint 1.5 1 3 20")) == "paint 1.50 1 3.00 20"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Paint Plan")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "preset save bath")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load bath")
    m6 = update(m5, 1, "preset del bath")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "paint 350.00 1 350.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "bath:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load bath").ok
        and restore_body("paint 420 2 350 10") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 paint 420.00 2 350.00 10")
        and Str.contains(Commands.arg(lines(h), 1), "#1 paint 350.00 1 350.00 0")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "paint 350.00 1 350.00 0"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "paint 350.00 1 350.00 0"
        and r2.ok and snapshot_body(r2) == "paint 420.00 2 350.00 10"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save living")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:paint-plan:preset:living")
}
