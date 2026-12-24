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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Use a 24-hour clock. Round stops to whole minutes and use 0 for a nonstop trip. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match handle_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    depart : U64,
    miles : U64,
    speed : U64,
    stops : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Drive Time"
app_id = "drive-time"
history_cap = 32
help = "Enter departure, miles, average mph and stop minutes. Try drive 22:15 180 60 30"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    depart: 0,
    miles: 0,
    speed: 0,
    stops: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, depart: 0, miles: 0, speed: 0, stops: 0 }

example : Model -> Model
example = |model| apply(model, ["drive", "22:15", "180", "60", "30"])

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
    depart = clock(Commands.arg(words, 1))
    miles = Portions.amount(Commands.arg(words, 2), 2)
    speed = Portions.amount(Commands.arg(words, 3), 2)
    stops = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "drive" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if depart == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a departure time from 00:00 to 23:59." }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "Enter 0.01 to 99999.99 miles." }
    } else if speed < 100 or speed > 99999 {
        { ..model, ok: Bool.False, message: "Enter an average speed from 1 to 999.99 mph." }
    } else if stops > 1440 {
        { ..model, ok: Bool.False, message: "Use whole stop minutes from 0 to 1440." }
    } else {
        { ..model, depart, miles, speed, stops, ok: Bool.True, message: "Rounds up to the next minute. Uses the departure time zone without clock changes." }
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

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

time_text : U64 -> Str
time_text = |n| "${RocText.zero_pad(n / 60, 2)}:${RocText.zero_pad(n % 60, 2)}"

duration : U64 -> Str
duration = |n| "${(n / 60).to_str()} h ${(n % 60).to_str()} min"

day_text : U64 -> Str
day_text = |n|
    if n == 0 { "same day" }
    else if n == 1 { "next day" }
    else { "${n.to_str()} days later" }

## The distance and speed have the same scale. Count full days before
## taking the clock remainder so trips longer than 24 hours stay clear.
calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.speed == 0 or !m.ok {
        []
    } else {
        driving = (m.miles * 60 + m.speed - 1) / m.speed
        total = driving + m.stops
        arrival = m.depart + total
        [
            "Arrival: ${time_text(arrival % 1440)} ${day_text(arrival / 1440)}",
            "Driving: ${duration(driving)}",
            "Stops: ${m.stops.to_str()} min",
            "Total: ${duration(total)}",
        ]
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
snapshot_body = |m| if m.speed == 0 { "" } else {
    "drive ${time_text(m.depart)} ${hundredths(m.miles)} ${hundredths(m.speed)} ${m.stops.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "drive ") { update(init(0), 1, text) } else { init(0) }

## Oracles: whole-minute boundary, midnight and multi-day rollover.
expect lines(example(init(0))) == ["Arrival: 01:45 next day", "Driving: 3 h 0 min", "Stops: 30 min", "Total: 3 h 30 min"]
expect lines(restore_body("drive 23:59 0.01 60 0")) == ["Arrival: 00:00 next day", "Driving: 0 h 1 min", "Stops: 0 min", "Total: 0 h 1 min"]
expect lines(restore_body("drive 00:00 24 1 1440")) == ["Arrival: 00:00 2 days later", "Driving: 24 h 0 min", "Stops: 1440 min", "Total: 48 h 0 min"]
expect lines(restore_body("drive 11:00 60.01 60 0")) == ["Arrival: 12:01 same day", "Driving: 1 h 1 min", "Stops: 0 min", "Total: 1 h 1 min"]
expect !restore_body("drive 24:00 1 1 0").ok
expect !restore_body("drive 12:60 1 1 0").ok
expect !restore_body("drive 1:00 1 1 0").ok
expect !restore_body("drive 11:00 0 1 0").ok
expect !restore_body("drive 11:00 100000 1 0").ok
expect !restore_body("drive 11:00 1 0.99 0").ok
expect !restore_body("drive 11:00 1 1000 0").ok
expect !restore_body("drive 11:00 1 1 1441").ok
expect !restore_body("drive 11:00 1 1 0.5").ok
expect !restore_body("drive 11:00 1 1").ok
expect snapshot_body(restore_body("drive 01:23 1 2 3")) == "drive 01:23 1.00 2.00 3"
expect snapshot_body(update(example(init(0)), 1, "drive bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "drive bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("shift 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Drive Time")
expect Str.contains(records(example(init(0))), "01:45")
expect Str.contains(stdio_view(example(init(0))), "next day")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "preset save night run")
    m3 = update(m2, 1, "drive 08:00 120 60 0")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load night run")
    deleted = update(loaded, 1, "preset del night run")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load night run")
    m2.ok
    and Commands.arg(lines(listed), 0) == "night run: drive 22:15 180.00 60.00 30 (Arrival: 01:45 next day)"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "Arrival: 01:45 next day"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "drive 08:00 120 60 0")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 drive 08:00 120.00 60.00 0")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 drive 22:15 180.00 60.00 30")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "drive 08:00 120 60 0")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: drive 22:15 180.00 60.00 30 -> Arrival: 01:45 next day"
    and Commands.arg(lines(cmp), 1) == "Slot B: drive 08:00 120.00 60.00 0 -> Arrival: 10:00 same day"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "drive 08:00 120 60 0")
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
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("drive 22:15 180 60 30")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:drive-time:preset:base")
    and Commands.arg(lines(legacy), 0) == "Arrival: 01:45 next day"
    and snapshot_body(legacy) == "drive 22:15 180.00 60.00 30"
}
