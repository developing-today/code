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
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Use a 24-hour clock. An earlier end time means the shift crosses midnight. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    start : U64,
    finish : U64,
    pause : U64,
    count : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

title = "Shift Hours"
app_id = "shift-hours"
help = "Enter start, end, unpaid minutes and shifts. Try shift 22:30 06:15 30 4"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    start: 0,
    finish: 0,
    pause: 0,
    count: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

example : Model -> Model
example = |model| apply(model, ["shift", "22:30", "06:15", "30", "4"])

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

clock : Str -> U64
clock = |text| {
    parts = Str.split_on(text, ":")
    hh = Commands.arg(parts, 0)
    mm = Commands.arg(parts, 1)
    hour = Portions.amount(hh, 0)
    minute = Portions.amount(mm, 0)
    if List.len(parts) != 2 or Str.count_utf8_bytes(hh) != 2 or Str.count_utf8_bytes(mm) != 2 or hour > 23 or minute > 59 {
        Portions.invalid
    } else {
        hour * 60 + minute
    }
}

## Valid clocks are 0..1439, so adding a day before subtraction
## makes the unsigned calculation work on both sides of midnight.
elapsed : U64, U64 -> U64
elapsed = |start, finish| (finish + 1440 - start) % 1440

apply : Model, List(Str) -> Model
apply = |model, words| {
    start = clock(Commands.arg(words, 1))
    finish = clock(Commands.arg(words, 2))
    pause = Portions.amount(Commands.arg(words, 3), 0)
    count = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "shift" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if start == Portions.invalid or finish == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use two 24-hour times from 00:00 to 23:59." }
    } else if start == finish {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose different start and end times." }
    } else if pause >= elapsed(start, finish) {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use whole unpaid minutes shorter than the shift." }
    } else if count < 1 or count > 31 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose 1 to 31 identical shifts." }
    } else {
        next = { ..model, start, finish, pause, count, ok: Bool.True, extra_lines: [], message: "Uses clock times without daylight saving adjustments." }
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
        start = clock(Commands.arg(words, 1))
        finish = clock(Commands.arg(words, 2))
        pause = Portions.amount(Commands.arg(words, 3), 0)
        count = Portions.amount(Commands.arg(words, 4), 0)
        if Commands.arg(words, 0) == "shift" and List.len(words) == 5 and start != Portions.invalid and finish != Portions.invalid and start != finish and pause < elapsed(start, finish) and count >= 1 and count <= 31 {
            { ..model, start, finish, pause, count, workspace, ok: Bool.True, extra_lines: [], message: msg }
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

time_text : U64 -> Str
time_text = |n| "${RocText.zero_pad(n / 60, 2)}:${RocText.zero_pad(n % 60, 2)}"

duration : U64 -> Str
duration = |n| {
    hours = n / 60
    minutes = n % 60
    hundredths = (n * 100 + 30) / 60
    whole = hundredths / 100
    "${hours.to_str()} h ${minutes.to_str()} min (${whole.to_str()}.${RocText.zero_pad(hundredths % 100, 2)} hours)"
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.count == 0 {
        []
    } else {
        worked = elapsed(m.start, m.finish) - m.pause
        kind = if m.start > m.finish { "Overnight shift" } else { "Same-day shift" }
        [
            "Per shift: ${duration(worked)}",
            "Total: ${duration(worked * m.count)}",
            kind,
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Multiply minutes first. Three 20-minute shifts are 1.00 hours,
## even when each shift displays as 0.33 hours.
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
snapshot_body = |m| if m.count == 0 { "" } else {
    "shift ${time_text(m.start)} ${time_text(m.finish)} ${m.pause.to_str()} ${m.count.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "shift ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand-counted minutes crossing midnight and final-only rounding.
expect lines(example(init(0))) == ["Per shift: 7 h 15 min (7.25 hours)", "Total: 29 h 0 min (29.00 hours)", "Overnight shift"]
expect lines(restore_body("shift 09:00 09:20 0 3")) == ["Per shift: 0 h 20 min (0.33 hours)", "Total: 1 h 0 min (1.00 hours)", "Same-day shift"]
expect lines(restore_body("shift 23:59 00:00 0 31")) == ["Per shift: 0 h 1 min (0.02 hours)", "Total: 0 h 31 min (0.52 hours)", "Overnight shift"]
expect !restore_body("shift 15:30 15:30 0 1").ok
expect !restore_body("shift 09:00 09:30 30 1").ok
expect !restore_body("shift 9:00 11:30 0 1").ok
expect !restore_body("shift 23:59 24:00 0 1").ok
expect !restore_body("shift 09:00 16:60 0 1").ok
expect !restore_body("shift 09:00 16:00 0.5 1").ok
expect !restore_body("shift 09:00 16:00 0 32").ok
expect !restore_body("shift 09:00 16:00 0 0").ok
expect snapshot_body(restore_body("shift 00:01 23:59 1 31")) == "shift 00:01 23:59 1 31"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Shift Hours")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "preset save day")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load day")
    m6 = update(m5, 1, "preset del day")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "shift 09:00 17:00 30 5"
        and List.any(lines(m4), |l| Str.contains(l, "day:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load day").ok
        and restore_body("shift 22:30 06:15 30 4") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 shift 22:30 06:15 30 4")
        and Str.contains(Commands.arg(lines(h), 1), "#1 shift 09:00 17:00 30 5")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "shift 09:00 17:00 30 5"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "shift 09:00 17:00 30 5"
        and r2.ok and snapshot_body(r2) == "shift 22:30 06:15 30 4"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save night")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:shift-hours:preset:night")
}
