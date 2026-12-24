import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import util.WorkspaceLine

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
stdio_view = |model| {
    if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "To compare prices per ounce, use each package’s weight in ounces. ${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

Model : {
    price_a : U64,
    price_b : U64,
    size_a : U64,
    size_b : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Unit Price"
app_id = "unit-price"
help = "Enter both prices and sizes in the same unit. Try compare 3.75 12 6.50 24"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| {
    price_a: 0,
    price_b: 0,
    size_a: 0,
    size_b: 0,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
}

example : Model -> Model
example = |model| apply(model, ["compare", "3.75", "12", "6.50", "24"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    price_a = Portions.amount(Commands.arg(words, 1), 2)
    size_a = Portions.amount(Commands.arg(words, 2), 3)
    price_b = Portions.amount(Commands.arg(words, 3), 2)
    size_b = Portions.amount(Commands.arg(words, 4), 3)
    if Commands.arg(words, 0) != "compare" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if price_a == Portions.invalid or price_b == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter prices from 0 to 999999.99." }
    } else if size_a == 0 or size_b == 0 or size_a == Portions.invalid or size_b == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter sizes from 0.001 to 999999.999." }
    } else {
        base = {
            price_a,
            price_b,
            size_a,
            size_b,
            ok: Bool.True,
            message: "Both packages must use the same unit.",
            workspace: model.workspace,
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

## Quantities are thousandths, prices are cents. Cross products are below
## 10^17. Compare the exact fractions before rounding the displayed rates.
lines : Model -> List(Str)
lines = |model| {
    if model.size_a == 0 {
        []
    } else {
        left = model.price_a * model.size_b
        right = model.price_b * model.size_a
        best = if left == right {
            "Same price per unit"
        } else if left < right {
            "A costs less per unit"
        } else {
            "B costs less per unit"
        }
        [
            best,
            "A costs ${rate(model.price_a, model.size_a)} per unit",
            "B costs ${rate(model.price_b, model.size_b)} per unit",
        ]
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

rate : U64, U64 -> Str
rate = |price, size| {
    scaled = (price * 100000 + size / 2) / size
    if price > 0 and scaled == 0 { "under $0.0001" } else { "$${fixed(scaled, 10000)}" }
}

calc_label : Model -> Str
calc_label = |m| "$${fixed(m.price_a, 100)}/${fixed(m.size_a, 1000)} vs $${fixed(m.price_b, 100)}/${fixed(m.size_b, 1000)}"

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.size_a == 0 { "" } else {
    "compare ${fixed(m.price_a, 100)} ${fixed(m.size_a, 1000)} ${fixed(m.price_b, 100)} ${fixed(m.size_b, 1000)}"
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ price_a: 0, price_b: 0, size_a: 0, size_b: 0, message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        price_a = Portions.amount(Commands.arg(words, 1), 2)
        size_a = Portions.amount(Commands.arg(words, 2), 3)
        price_b = Portions.amount(Commands.arg(words, 3), 2)
        size_b = Portions.amount(Commands.arg(words, 4), 3)
        if Commands.arg(words, 0) != "compare" or List.len(words) != 5 or price_a == Portions.invalid or price_b == Portions.invalid or size_a == 0 or size_b == 0 or size_a == Portions.invalid or size_b == Portions.invalid {
            Err(BadState)
        } else {
            Ok({
                price_a,
                price_b,
                size_a,
                size_b,
                ok: Bool.True,
                message: "Both packages must use the same unit.",
                workspace: model.workspace,
            })
        }
    }
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    input = legacy_snapshot(model)
    if input == "" {
        Err(NoActive)
    } else {
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input => Ok(latest)
            _ => Ok({ seq: 0, label: calc_label(model), input, summary: calc_summary(model) })
        }
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| WorkspaceLine.apply(model, words, app_id, { snapshot: legacy_snapshot, summary: calc_summary, active: active_entry, replay: apply_domain_only, compare: compare_slots })

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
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
snapshot_body = |m| {
    legacy = legacy_snapshot(m)
    if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "compare ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |command, ws| Workspace.encode_lines(command, ws)

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| match Workspace.decode_lines(text, empty_workspace) {
    Ok(saved) => match apply_domain_only(init(0), saved.command) {
        Ok(domain) => Ok({ ..domain, workspace: saved.state })
        Err(_) => Err(BadSnapshot)
    }
    Err(_) => Err(BadSnapshot)
}

## Oracles: hand-calculated fractions, symmetry, canonical round trips.
expect lines(example(init(0))) == ["B costs less per unit", "A costs $0.3125 per unit", "B costs $0.2708 per unit"]
expect lines(update(init(0), 1, "compare 1 3 2 6")) == ["Same price per unit", "A costs $0.3333 per unit", "B costs $0.3333 per unit"]
expect lines(update(init(0), 1, "compare 1 999999 1 999998")) == ["A costs less per unit", "A costs under $0.0001 per unit", "B costs under $0.0001 per unit"]
expect !update(init(0), 1, "compare 1 0 2 3").ok
expect !update(init(0), 1, "compare 1 4 2 0.0001").ok
expect !update(init(0), 1, "compare 1 4 2.333 6").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Unit Price")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot_body(example(init(0))) == "compare 3.75 12.000 6.50 24.000"
expect lines(restore_body("compare 3.75 12.000 6.50 24.000")) == ["B costs less per unit", "A costs $0.3125 per unit", "B costs $0.2708 per unit"]
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save cereal")
    m3 = update(m2, 1, "compare 1 3 2 6")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load cereal")
    m6 = update(m5, 1, "preset del cereal")
    m2.ok and m4.ok and Str.contains(m4.message, "cereal") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "compare 1 3 2 6")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "compare 1 3 2 6")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "B costs less per unit") and Str.contains(cmp.message, "Same price per unit")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "compare 1 3 2 6")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save cereal")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:unit-price:preset:cereal\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save cereal")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "compare 1 3 2 6")
    m5 = update(m4, 1, "pin b")
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
