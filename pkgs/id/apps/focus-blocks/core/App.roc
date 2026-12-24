import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import util.WorkspaceView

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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try four focus blocks")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Use a 24-hour clock and 1 to 12 blocks. Breaks go between blocks only. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match handle_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    start : U64,
    work : U64,
    rest : U64,
    blocks : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Focus Blocks"
app_id = "focus-blocks"
history_cap = 32
help = "Enter start time, work minutes, break minutes and blocks. Try focus 09:00 25 5 4"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    start: 0,
    work: 0,
    rest: 0,
    blocks: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, start: 0, work: 0, rest: 0, blocks: 0 }

example : Model -> Model
example = |model| apply(model, ["focus", "09:00", "25", "5", "4"])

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

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    start = clock(Commands.arg(words, 1))
    work = Portions.amount(Commands.arg(words, 2), 0)
    rest = Portions.amount(Commands.arg(words, 3), 0)
    blocks = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "focus" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if start == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a start time from 00:00 to 23:59." }
    } else if work < 1 or work > 180 {
        { ..model, ok: Bool.False, message: "Choose 1 to 180 minutes per work block." }
    } else if rest > 120 {
        { ..model, ok: Bool.False, message: "Allow 0 to 120 minutes between blocks." }
    } else if blocks < 1 or blocks > 12 {
        { ..model, ok: Bool.False, message: "Choose 1 to 12 blocks." }
    } else {
        { ..model, start, work, rest, blocks, ok: Bool.True, message: "Wall-clock schedule only. No alarms are set." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot_body(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot: snapshot_body, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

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

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
    }
}

stamp : U64 -> Str
stamp = |n| {
    day = n / 1440
    text = "${RocText.zero_pad((n / 60) % 24, 2)}:${RocText.zero_pad(n % 60, 2)}"
    if day == 0 { text }
    else if day == 1 { "${text} (+1 day)" }
    else { "${text} (+${day.to_str()} days)" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.blocks == 0 or !m.ok {
        []
    } else {
        work = m.work * m.blocks
        rest = m.rest * (m.blocks - 1)
        timeline = List.map_with_index(List.repeat("", m.blocks), |_slot, i| {
            start = m.start + (m.work + m.rest) * i
            "Block ${(i + 1).to_str()} from ${stamp(start)} to ${stamp(start + m.work)}"
        })
        List.concat([
            "Finish at ${stamp(m.start + work + rest)}",
            "Focus for ${work.to_str()} min and rest for ${rest.to_str()} min",
        ], timeline)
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
snapshot_body = |m| if m.blocks == 0 { "" } else {
    "focus ${stamp(m.start)} ${m.work.to_str()} ${m.rest.to_str()} ${m.blocks.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "focus ") { update(init(0), 1, text) } else { init(0) }

## Oracle: four sessions have three breaks, with no rest after the last.
expect lines(example(init(0))) == [
    "Finish at 10:55",
    "Focus for 100 min and rest for 15 min",
    "Block 1 from 09:00 to 09:25", "Block 2 from 09:30 to 09:55",
    "Block 3 from 10:00 to 10:25", "Block 4 from 10:30 to 10:55",
]
expect lines(restore_body("focus 23:50 10 5 2")) == [
    "Finish at 00:15 (+1 day)", "Focus for 20 min and rest for 5 min",
    "Block 1 from 23:50 to 00:00 (+1 day)", "Block 2 from 00:05 (+1 day) to 00:15 (+1 day)",
]
expect lines(restore_body("focus 00:00 1 120 1")) == [
    "Finish at 00:01", "Focus for 1 min and rest for 0 min", "Block 1 from 00:00 to 00:01",
]
expect stamp(4919) == "09:59 (+3 days)"
expect Commands.arg(lines(restore_body("focus 23:59 180 120 12")), 0) == "Finish at 09:59 (+3 days)"
expect List.all(["focus 1:30 1 0 1", "focus 24:00 1 0 1", "focus 00:60 1 0 1", "focus 00:00 181 0 1", "focus 00:00 1 121 1", "focus 00:00 1 0 13", "focus 00:00 0 0 1", "focus 00:00 1 0 0", "focus 00:00 1 0 3 x"], |text| !restore_body(text).ok)
expect List.all([1, 2, 3, 6, 12], |n| {
    m = restore_body("focus 07:30 25 0 ${n.to_str()}")
    List.len(lines(m)) == n + 2 and restore_body(snapshot_body(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot_body(rejected) == snapshot_body(m)
    and restore_body(snapshot_body(m)) == m and snapshot_body(update(m, 1, "reset")) == ""
    and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
    and Str.contains(view(m), title) and wants(m) == "{}"
}

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "preset save morning")
    m3 = update(m2, 1, "focus 14:00 50 10 2")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load morning")
    deleted = update(loaded, 1, "preset del morning")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load morning")
    m2.ok
    and Commands.arg(lines(listed), 0) == "morning: focus 09:00 25 5 4 (Finish at 10:55)"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "Finish at 10:55"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "focus 14:00 50 10 2")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 focus 14:00 50 10 2")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 focus 09:00 25 5 4")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "focus 14:00 50 10 2")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: focus 09:00 25 5 4 -> Finish at 10:55"
    and Commands.arg(lines(cmp), 1) == "Slot B: focus 14:00 50 10 2 -> Finish at 15:50"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "focus 14:00 50 10 2")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot_body(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("focus 09:00 25 5 4")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:focus-blocks:preset:base")
    and Commands.arg(lines(legacy), 0) == "Finish at 10:55"
    and snapshot_body(legacy) == "focus 09:00 25 5 4"
}
