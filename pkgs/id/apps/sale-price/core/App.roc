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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Tax applies after the discount. Use 25 for 25% and 0 for no tax. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match handle_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    cents : U64,
    discount : U64,
    tax : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Sale Price"
app_id = "sale-price"
history_cap = 32
help = "Enter price, discount % and sales tax %. Try sale 80 25 5.5"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    cents: Portions.invalid,
    discount: 0,
    tax: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, cents: Portions.invalid, discount: 0, tax: 0 }

example : Model -> Model
example = |model| apply(model, ["sale", "80", "25", "5.5"])

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    cents = Portions.amount(Commands.arg(words, 1), 2)
    discount = Portions.amount(Commands.arg(words, 2), 2)
    tax = Portions.amount(Commands.arg(words, 3), 2)
    if Commands.arg(words, 0) != "sale" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter an original price from 0 to 999999.99." }
    } else if discount > 10000 {
        { ..model, ok: Bool.False, message: "Enter a discount from 0 to 100% with up to two decimals." }
    } else if tax > 10000 {
        { ..model, ok: Bool.False, message: "Enter sales tax from 0 to 100% with up to two decimals." }
    } else {
        { ..model, cents, discount, tax, ok: Bool.True, message: "The discount applies before sales tax." }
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

## Pad the fraction to exactly the width of the divisor minus one digit.
fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

## Both rates are basis points. Round each line once to the nearest
## cent, halves up. Products fit within 100 million cents x 10000.
portion : U64, U64 -> U64
portion = |cents, rate| (cents * rate + 5000) / 10000

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.cents == Portions.invalid or !model.ok {
        []
    } else {
        saved = portion(model.cents, model.discount)
        subtotal = model.cents - saved
        tax = portion(subtotal, model.tax)
        [
            "Total: $${fixed(subtotal + tax, 100)}",
            "You save $${fixed(saved, 100)}",
            "Sale price: $${fixed(subtotal, 100)}",
            "Sales tax: $${fixed(tax, 100)}",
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

## Store the last valid inputs so a bad edit never overwrites the calculation.
snapshot_body : Model -> Str
snapshot_body = |m| if m.cents == Portions.invalid { "" } else {
    "sale ${fixed(m.cents, 100)} ${fixed(m.discount, 100)} ${fixed(m.tax, 100)}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "sale ") { update(init(0), 1, text) } else { init(0) }

## Oracles: a receipt, exact half-cent boundaries, zero and full discounts.
expect lines(example(init(0))) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
expect lines(update(init(0), 1, "sale 0.03 50 50")) == ["Total: $0.02", "You save $0.02", "Sale price: $0.01", "Sales tax: $0.01"]
expect lines(update(init(0), 1, "sale 999999.99 100 100")) == ["Total: $0.00", "You save $999999.99", "Sale price: $0.00", "Sales tax: $0.00"]
expect lines(update(init(0), 1, "sale 999999.99 0 100")) == ["Total: $1999999.98", "You save $0.00", "Sale price: $999999.99", "Sales tax: $999999.99"]
expect !update(init(0), 1, "sale 1 100.01 0").ok
expect !update(init(0), 1, "sale 1 0 100.01").ok
expect !update(init(0), 1, "sale 1.009 10 0").ok
expect !update(init(0), 1, "sale 1 0 -1").ok
expect !update(init(0), 1, "sale 1 0 1.005").ok
expect snapshot_body(update(example(init(0)), 1, "sale 0")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "sale 0")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("trip 300 30 3.5 2") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sale Price")
expect Str.contains(records(example(init(0))), "$63.30")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "preset save spring deal")
    m3 = update(m2, 1, "sale 100 10 8")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load spring deal")
    deleted = update(loaded, 1, "preset del spring deal")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load spring deal")
    m2.ok
    and Commands.arg(lines(listed), 0) == "spring deal: sale 80.00 25.00 5.50 (Total: $63.30)"
    and loaded.ok
    and lines(loaded) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "sale 100 10 0")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 sale 100.00 10.00 0.00")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 sale 80.00 25.00 5.50")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "sale 100 10 0")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: sale 80.00 25.00 5.50 -> Total: $63.30"
    and Commands.arg(lines(cmp), 1) == "Slot B: sale 100.00 10.00 0.00 -> Total: $90.00"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "sale 100 10 0")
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
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("sale 80 25 5.5")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:sale-price:preset:base")
    and lines(legacy) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
    and snapshot_body(legacy) == "sale 80.00 25.00 5.50"
}
