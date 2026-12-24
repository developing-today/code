import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands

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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try a 10 by 8 print")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Measure only the printable area. Fit keeps the entire image and fill crops it to the page. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    px : U64,
    py : U64,
    width : U64,
    height : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

title = "Print Fit"
app_id = "print-fit"
help = "Enter width and height in pixels, then paper width and height in inches. Try print 3600 2400 10 8"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    px: 0,
    py: 0,
    width: 0,
    height: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

example : Model -> Model
example = |model| apply(model, ["print", "3600", "2400", "10", "8"])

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
    px = Portions.amount(Commands.arg(words, 1), 0)
    py = Portions.amount(Commands.arg(words, 2), 0)
    width = Portions.amount(Commands.arg(words, 3), 2)
    height = Portions.amount(Commands.arg(words, 4), 2)
    if Commands.arg(words, 0) != "print" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if px < 1 or px > 999999 or py < 1 or py > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Image dimensions must be 1 to 999999 whole pixels." }
    } else if width < 1 or width > 999999 or height < 1 or height > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use inches from 0.01 to 9999.99 with up to two decimal places." }
    } else {
        next = { ..model, px, py, width, height, ok: Bool.True, extra_lines: [], message: "Use the printable area after margins. Both layouts preserve the image shape." }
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
        px = Portions.amount(Commands.arg(words, 1), 0)
        py = Portions.amount(Commands.arg(words, 2), 0)
        width = Portions.amount(Commands.arg(words, 3), 2)
        height = Portions.amount(Commands.arg(words, 4), 2)
        if Commands.arg(words, 0) == "print" and List.len(words) == 5 and px >= 1 and px <= 999999 and py >= 1 and py <= 999999 and width >= 1 and width <= 999999 and height >= 1 and height <= 999999 {
            { ..model, px, py, width, height, workspace, ok: Bool.True, extra_lines: [], message: msg }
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

fixed : U64 -> Str
fixed = |value| {
    cents = value % 100
    suffix = if cents < 10 { "0${cents.to_str()}" } else { cents.to_str() }
    "${(value / 100).to_str()}.${suffix}"
}

size_text : U64 -> Str
size_text = |n| if n == 0 { "under 0.01" } else { fixed(n) }

ppi : U64, U64 -> Str
ppi = |pixels, inches| {
    rate = pixels * 100 / inches
    if rate == 0 { "under 1 ppi" } else { "${rate.to_str()} ppi" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.px == 0 { [] }
    else {
        x = m.px * m.height
        y = m.py * m.width
        wide = x > y
        w = if wide { m.width } else { (x + m.py / 2) / m.py }
        h = if wide { (y + m.px / 2) / m.px } else { m.height }
        fit = if wide { ppi(m.px, m.width) } else { ppi(m.py, m.height) }
        fill = if wide { ppi(m.py, m.height) } else { ppi(m.px, m.width) }
        # Report the total loss across both sides relative to the full image.
        larger = if wide { x } else { y }
        smaller = if wide { y } else { x }
        loss = ((larger - smaller) * 10000 + larger / 2) / larger
        amount = if loss == 0 { "under 0.01%" } else if loss == 10000 { "over 99.99%" } else { "${fixed(loss)}%" }
        side = if wide { "width" } else { "height" }
        crop = if x == y { "No cropping needed" } else { "Filling trims ${amount} of the image ${side}" }
        [
            "Fit the full photo at ${size_text(w)} by ${size_text(h)} in",
            "Fit resolution is ${fit}",
            "Fill the paper at ${fixed(m.width)} by ${fixed(m.height)} in",
            "Fill resolution is ${fill}",
            crop,
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Compare aspect ratios before rounding. The limiting dimension for fit
## becomes the cropped dimension for fill. All products stay below 10^16.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok { [] }
    else if !List.is_empty(m.extra_lines) { m.extra_lines }
    else { calc_lines(m) }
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
snapshot_body = |m| if m.px == 0 { "" } else {
    "print ${m.px.to_str()} ${m.py.to_str()} ${fixed(m.width)} ${fixed(m.height)}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "print ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 3600 by 2400 fits 10 inches at 360 ppi. Filling 8 inches
## takes 300 ppi and trims 600 of 3600 pixels horizontally.
expect lines(example(init(0))) == [
    "Fit the full photo at 10.00 by 6.67 in", "Fit resolution is 360 ppi",
    "Fill the paper at 10.00 by 8.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image width",
]
expect lines(restore_body("print 2400 3600 8 10")) == [
    "Fit the full photo at 6.67 by 10.00 in", "Fit resolution is 360 ppi",
    "Fill the paper at 8.00 by 10.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image height",
]
expect Commands.arg(lines(restore_body("print 1200 1800 4 6")), 4) == "No cropping needed"
expect Commands.arg(lines(restore_body("print 999999 1 0.01 9999.99")), 4) == "Filling trims over 99.99% of the image width"
expect Commands.arg(lines(restore_body("print 999999 999998 1 1")), 4) == "Filling trims under 0.01% of the image width"
expect ppi(1, 200) == "under 1 ppi" and ppi(100, 300) == "33 ppi" and size_text(0) == "under 0.01"
expect snapshot_body(restore_body("print 1680 1050 8.5 11")) == "print 1680 1050 8.50 11.00"
expect List.all(["print 0 1200 8 10", "print 1200 0 8 10", "print 20.5 20 8 10", "print 1000000 1 1 1", "print 60 50 0.001 2", "print 60 50 0 2", "print 60 50 2 10000", "print 1 1 1"], |text| !restore_body(text).ok)
## Pixel input is a whole-number token. Exercise decimal normalization
## only in the two fields that take fractional inches.
expect List.all(["1", "13", "157", "999999"], |side| {
    m = restore_body("print ${side} ${side} 3.5 3.50")
    m.ok and snapshot_body(m) == "print ${side} ${side} 3.50 3.50" and
        Commands.arg(lines(m), 4) == "No cropping needed" and restore_body(snapshot_body(m)) == m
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

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "print 2400 3600 8 10")
    m2 = update(m1, 1, "preset save portrait")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load portrait")
    m6 = update(m5, 1, "preset del portrait")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "print 2400 3600 8.00 10.00"
        and List.any(lines(m4), |l| Str.contains(l, "portrait:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load portrait").ok
        and restore_body("print 3600 2400 10 8") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "print 2400 3600 8 10")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 print 3600 2400 10.00 8.00")
        and Str.contains(Commands.arg(lines(h), 1), "#1 print 2400 3600 8.00 10.00")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "print 2400 3600 8 10")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "print 2400 3600 8.00 10.00"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "print 2400 3600 8.00 10.00"
        and r2.ok and snapshot_body(r2) == "print 3600 2400 10.00 8.00"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save frame")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:print-fit:preset:frame")
}
