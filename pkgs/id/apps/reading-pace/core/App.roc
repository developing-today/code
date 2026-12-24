import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try a two-week reading plan")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Enter 0 pages finished for a new book. Update progress and days remaining to replan. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match handle_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    pages : U64,
    done : U64,
    days : U64,
    pace : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Reading Pace"
app_id = "reading-pace"
history_cap = 32
help = "Enter book length, pages finished, available days and pages per hour. Try read 320 72 14 30"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    pages: 0,
    done: 0,
    days: 0,
    pace: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, pages: 0, done: 0, days: 0, pace: 0 }

example : Model -> Model
example = |model| apply(model, ["read", "320", "72", "14", "30"])

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    pages = Portions.amount(Commands.arg(words, 1), 0)
    done = Portions.amount(Commands.arg(words, 2), 0)
    days = Portions.amount(Commands.arg(words, 3), 0)
    pace = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "read" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if pages == 0 or pages > 999999 {
        { ..model, ok: Bool.False, message: "Use 1 to 999999 pages." }
    } else if done > pages {
        { ..model, ok: Bool.False, message: "Pages finished cannot exceed the book length." }
    } else if days == 0 or days > 365 {
        { ..model, ok: Bool.False, message: "Choose 1 to 365 reading days." }
    } else if pace == 0 or pace > 1000 {
        { ..model, ok: Bool.False, message: "Enter 1 to 1000 pages per hour." }
    } else {
        { ..model, pages, done, days, pace, ok: Bool.True, message: "Update pages finished and days left to make a new plan." }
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

duration : U64, U64 -> Str
duration = |count, pace| {
    minutes = (count * 60 + pace - 1) / pace
    if minutes < 60 { "${minutes.to_str()} min" }
    else { "${(minutes / 60).to_str()} h ${(minutes % 60).to_str()} min" }
}

pages_text : U64 -> Str
pages_text = |n| if n == 1 { "1 page" } else { "${n.to_str()} pages" }

## The first remainder days get one extra page each. The cumulative
## target includes the already-finished prefix of the book.
through : Model, U64 -> U64
through = |m, day| {
    left = m.pages - m.done
    extra = left % m.days
    m.done + (left / m.days) * day + (if day < extra { day } else { extra })
}

segment : Model, U64, U64 -> Str
segment = |m, first, last| {
    per = through(m, first) - through(m, first - 1)
    label = if first == last { "Day ${first.to_str()}" } else { "Days ${first.to_str()} to ${last.to_str()}" }
    "${label} at ${pages_text(per)} per day (${duration(per, m.pace)}). Finish page ${through(m, last).to_str()}."
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.pages == 0 or !m.ok { [] }
    else if m.pages == m.done { ["Book finished", "0 pages left"] }
    else {
        left = m.pages - m.done
        first = m.done + 1
        target = through(m, 1)
        today = if first == target { "Today, read page ${first.to_str()}" }
            else { "Today, read pages ${first.to_str()} to ${target.to_str()}" }
        extra = left % m.days
        plan =
            if extra == 0 { [segment(m, 1, m.days)] }
            else if left < m.days { [segment(m, 1, left), "Finish early on day ${left.to_str()}"] }
            else { [segment(m, 1, extra), segment(m, extra + 1, m.days)] }
        List.concat(["${pages_text(left)} left", today, "Estimated time remaining is ${duration(left, m.pace)}"], plan)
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
snapshot_body = |m| if m.pages == 0 { "" } else {
    "read ${m.pages.to_str()} ${m.done.to_str()} ${m.days.to_str()} ${m.pace.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "read ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 248 = 10 * 18 + 4 * 17. The first interval ends after page 252.
expect lines(example(init(0))) == [
    "248 pages left", "Today, read pages 73 to 90", "Estimated time remaining is 8 h 16 min",
    "Days 1 to 10 at 18 pages per day (36 min). Finish page 252.",
    "Days 11 to 14 at 17 pages per day (34 min). Finish page 320.",
]
expect lines(restore_body("read 50 49 4 20")) == [
    "1 page left", "Today, read page 50", "Estimated time remaining is 3 min",
    "Day 1 at 1 page per day (3 min). Finish page 50.", "Finish early on day 1",
]
expect lines(restore_body("read 123 123 1 20")) == ["Book finished", "0 pages left"]
expect Commands.arg(lines(restore_body("read 500 0 2 20")), 3) == "Days 1 to 2 at 250 pages per day (12 h 30 min). Finish page 500."
expect duration(1, 1000) == "1 min" and duration(1, 7) == "9 min"
expect List.all(["read 0 0 10 2", "read 200 201 1 1", "read 50 2 0 5", "read 50 2 366 10", "read 10 0 3 0", "read 10 2 1 1001", "read 1 0 1.5 2", "read 1 0 1"], |text| !restore_body(text).ok)
expect List.all([1, 2, 5, 17, 42, 365], |days| {
    m = restore_body("read 999999 1 ${days.to_str()} 1000")
    through(m, 0) == 1 and through(m, days) == 999999 and restore_body(snapshot_body(m)) == m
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
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "preset save novel")
    m3 = update(m2, 1, "read 200 0 10 25")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load novel")
    deleted = update(loaded, 1, "preset del novel")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load novel")
    m2.ok
    and Commands.arg(lines(listed), 0) == "novel: read 320 72 14 30 (248 pages left)"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "248 pages left"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "read 200 0 10 25")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 read 200 0 10 25")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 read 320 72 14 30")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "read 200 0 10 25")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: read 320 72 14 30 -> 248 pages left"
    and Commands.arg(lines(cmp), 1) == "Slot B: read 200 0 10 25 -> 200 pages left"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "read 200 0 10 25")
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
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("read 320 72 14 30")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:reading-pace:preset:base")
    and Commands.arg(lines(legacy), 0) == "248 pages left"
    and snapshot_body(legacy) == "read 320 72 14 30"
}
