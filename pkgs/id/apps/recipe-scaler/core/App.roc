import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

Ingredient : { label : Str, amount : U64 }
Model : {
    base : U64,
    target : U64,
    items : List(Ingredient),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Recipe Scaler"
app_id = "recipe-scaler"
help = "Use scale 4 6 1.5 cups flour to add or replace an ingredient. Use servings 4 8 to rescale everything or remove cups flour to delete that ingredient."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| {
    base: 1,
    target: 1,
    items: [],
    message: "Try scale 4 6 1.5 cups flour to turn four servings into six.",
    ok: Bool.True,
    workspace: empty_workspace,
}

is_empty_recipe : Model -> Bool
is_empty_recipe = |model| List.is_empty(model.items) and model.base == 1 and model.target == 1

## Never change the cook's serving counts or ingredients to show an example.
example : Model -> Model
example = |model| {
    if is_empty_recipe(model) {
        apply(model, ["scale", "4", "6", "1.5", "cups", "flour"])
    } else {
        { ..model, ok: Bool.True, message: "Your recipe is unchanged. For example, scale 4 6 1.5 cups flour turns 1.5 cups into 2.25 cups." }
    }
}

apply_step : Model, List(Str) -> Model
apply_step = |model, words| {
    command = Commands.arg(words, 0)
    base = Portions.amount(Commands.arg(words, 1), 0)
    target = Portions.amount(Commands.arg(words, 2), 0)
    if command == "remove" {
        label = Str.join_with(List.drop_first(words, 1), " ")
        items = List.keep_if(model.items, |item| item.label != label)
        if List.len(items) == List.len(model.items) {
            { ..model, ok: Bool.False, message: "Use the exact ingredient name, including its unit." }
        } else {
            { ..model, items, ok: Bool.True, message: "Ingredient removed." }
        }
    } else if command != "scale" and command != "servings" {
        { ..model, ok: Bool.False, message: help }
    } else if base < 1 or base > 1000 or target < 1 or target > 1000 {
        { ..model, ok: Bool.False, message: "Enter whole serving counts from 1 to 1000." }
    } else if command == "servings" {
        if List.len(words) == 3 {
            { ..model, base, target, ok: Bool.True, message: "All ingredients scaled from ${base.to_str()} servings." }
        } else {
            { ..model, ok: Bool.False, message: "Try servings 4 6." }
        }
    } else {
        amount = Portions.amount(Commands.arg(words, 3), 3)
        label = Str.join_with(List.drop_first(words, 4), " ")
        if amount == 0 or amount == Portions.invalid {
            { ..model, ok: Bool.False, message: "Enter a quantity from 0.001 to 999999.999 with up to three decimal places." }
        } else if label == "" or List.len(Str.to_utf8(label)) > 60 {
            { ..model, ok: Bool.False, message: "Give the ingredient a short name with its unit, like cups flour." }
        } else {
            other = List.keep_if(model.items, |item| item.label != label)
            if List.len(other) >= 32 {
                { ..model, ok: Bool.False, message: "There is room for 32 ingredients. Remove one first." }
            } else {
                { ..model, base, target, items: List.append(other, { amount, label }), ok: Bool.True, message: "All ingredients scaled from ${base.to_str()} servings." }
            }
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = apply_step(model, words)
    if !next.ok {
        next
    } else {
        input = legacy_snapshot(next)
        summary = calc_summary(next)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(next), input, summary)
        { ..next, workspace: next_ws }
    }
}

decimal : U64 -> Str
decimal = |amount| {
    whole = amount / 1000
    fraction = amount % 1000
    padded = fraction + 1000
    if fraction == 0 {
        whole.to_str()
    } else {
        digits = if fraction % 100 == 0 { padded / 100 } else if fraction % 10 == 0 { padded / 10 } else { padded }
        tail = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(digits.to_str()), 1))
        "${whole.to_str()}.${tail}"
    }
}

## Always scale from the original thousandths. Never feed rounded
## display values back into the ingredient list.
scaled : Model, Ingredient -> Str
scaled = |model, item| {
    numerator = item.amount * model.target
    rounded = (numerator + model.base / 2) / model.base
    quantity = if rounded == 0 { "<0.001" } else if numerator % model.base == 0 { decimal(rounded) } else { "about ${decimal(rounded)}" }
    "${quantity} ${item.label}"
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.items) {
        []
    } else {
        header = if model.target == 1 { "For 1 serving" } else { "For ${model.target.to_str()} servings" }
        List.prepend(List.map(model.items, |item| scaled(model, item)), header)
    }
}

calc_label : Model -> Str
calc_label = |model| "${model.base.to_str()}->${model.target.to_str()} (${List.len(model.items).to_str()} items)"

calc_summary : Model -> Str
calc_summary = |model| {
    if List.is_empty(model.items) {
        "Servings ${model.base.to_str()} -> ${model.target.to_str()} (0 items)"
    } else {
        Str.join_with(lines(model), " | ")
    }
}

display_input : Str -> Str
display_input = |text| if text == "" { "initial" } else { Str.join_with(Str.split_on(text, "\n"), "; ") }

legacy_snapshot : Model -> Str
legacy_snapshot = |model| {
    counts = "${model.base.to_str()} ${model.target.to_str()}"
    entries = List.map(model.items, |item| "scale ${counts} ${decimal(item.amount)} ${item.label}")
    Str.join_with(List.prepend(entries, "servings ${counts}"), "\n")
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({
            base: 1,
            target: 1,
            items: [],
            message: "Try scale 4 6 1.5 cups flour to turn four servings into six.",
            ok: Bool.True,
            workspace: model.workspace,
        })
    } else if List.len(Str.to_utf8(text)) > 4096 or !Str.starts_with(text, "servings ") {
        Err(BadState)
    } else {
        blank = { base: 1, target: 1, items: [], message: "", ok: Bool.True, workspace: empty_workspace }
        restored = List.fold(Str.split_on(text, "\n"), blank, |acc, line| {
            if acc.ok { apply_step(acc, Str.split_on(line, " ")) } else { acc }
        })
        if restored.ok and legacy_snapshot(restored) == text {
            Ok({ ..restored, workspace: model.workspace })
        } else {
            Err(BadState)
        }
    }
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    if is_empty_recipe(model) {
        Err(NoActive)
    } else {
        input = legacy_snapshot(model)
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input => Ok(latest)
            _ => Ok({ seq: 0, label: calc_label(model), input, summary: calc_summary(model) })
        }
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "presets" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use presets with no arguments." })
        } else {
            items = Workspace.list_presets(model.workspace)
            msg = if List.is_empty(items) {
                "No presets saved yet. Try preset save <name>."
            } else {
                formatted = List.map(items, |p| "${p.name} (${p.summary})")
                "Presets (${List.len(items).to_str()}): ${Str.join_with(formatted, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: msg })
        }
    } else if cmd == "preset" {
        sub = Commands.arg(words, 1)
        name = Str.join_with(List.drop_first(words, 2), " ")
        if sub == "save" {
            if is_empty_recipe(model) {
                Handled({ ..model, ok: Bool.False, message: "Add an ingredient or set servings before saving a preset." })
            } else {
                input = legacy_snapshot(model)
                match Workspace.save_preset(model.workspace, name, input, calc_summary(model)) {
                    Err(EmptyPresetName) => Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." })
                    Ok(next_ws) => Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." })
                }
            }
        } else if sub == "load" {
            if name == "" {
                Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." })
            } else {
                match Workspace.load_preset(model.workspace, name) {
                    Err(PresetNotFound) => Handled({ ..model, ok: Bool.False, message: "Preset \"${name}\" not found." })
                    Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                        Ok(loaded) => Handled({ ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${name}\"." })
                        Err(BadState) => Handled({ ..model, ok: Bool.False, message: "Preset \"${name}\" contains invalid input." })
                    }
                }
            }
        } else if sub == "del" {
            if name == "" {
                Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." })
            } else {
                match Workspace.delete_preset(model.workspace, name) {
                    Err(PresetNotFound) => Handled({ ..model, ok: Bool.False, message: "Preset \"${name}\" not found." })
                    Ok(next_ws) => Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." })
                }
            }
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." })
        }
    } else if cmd == "history" {
        if List.len(words) == 1 {
            recent = Workspace.recent_entries(model.workspace)
            msg = if List.is_empty(recent) {
                "History is empty."
            } else {
                rows = List.map(recent, |e| "#${e.seq.to_str()} ${e.label} [${display_input(e.input)}] -> ${e.summary}")
                "History (newest first): ${Str.join_with(rows, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: msg })
        } else if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
            next_ws = Workspace.clear_history(model.workspace)
            Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "History cleared." })
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use history or history clear." })
        }
    } else if cmd == "pin" {
        slot = Commands.arg(words, 1)
        if List.len(words) != 2 or (slot != "a" and slot != "b") {
            Handled({ ..model, ok: Bool.False, message: "Use pin a or pin b." })
        } else {
            match active_entry(model) {
                Err(NoActive) => Handled({ ..model, ok: Bool.False, message: "Add an ingredient or set servings before pinning a slot." })
                Ok(entry) => {
                    if slot == "a" {
                        next_ws = Workspace.pin_slot_a(model.workspace, entry)
                        Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.label} (${entry.summary})." })
                    } else {
                        next_ws = Workspace.pin_slot_b(model.workspace, entry)
                        Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.label} (${entry.summary})." })
                    }
                }
            }
        }
    } else if cmd == "compare" and List.len(words) == 1 {
        Handled(compare_slots(model))
    } else if cmd == "undo" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use undo with no arguments." })
        } else {
            match Workspace.undo(model.workspace) {
                Err(NothingToUndo) => Handled({ ..model, ok: Bool.False, message: "Nothing to undo." })
                Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                    Ok(restored) => {
                        msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${display_input(next_ws.active.input)}." }
                        Handled({ ..restored, workspace: next_ws, ok: Bool.True, message: msg })
                    }
                    Err(BadState) => Handled({ ..model, ok: Bool.False, message: "Could not restore previous state." })
                }
            }
        }
    } else if cmd == "redo" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use redo with no arguments." })
        } else {
            match Workspace.redo(model.workspace) {
                Err(NothingToRedo) => Handled({ ..model, ok: Bool.False, message: "Nothing to redo." })
                Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                    Ok(restored) => {
                        msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${display_input(next_ws.active.input)}." }
                        Handled({ ..restored, workspace: next_ws, ok: Bool.True, message: msg })
                    }
                    Err(BadState) => Handled({ ..model, ok: Bool.False, message: "Could not restore next state." })
                }
            }
        }
    } else if cmd == "export" {
        fmt = Commands.arg(words, 1)
        if List.len(words) != 2 {
            Handled({ ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." })
        } else if fmt == "csv" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_csv(model.workspace) })
        } else if fmt == "md" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_markdown(model.workspace) })
        } else if fmt == "json" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_json(model.workspace) })
        } else if fmt == "graph" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_graph_records(model.workspace, app_id) })
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." })
        }
    } else {
        NotWorkspace
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${display_input(e.input)}] -> ${e.summary}"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two recipes." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

is_legacy_ws_ok : Model -> Bool
is_legacy_ws_ok = |model| {
    ws = model.workspace
    if is_empty_recipe(model) and Workspace.is_pristine(ws) {
        Bool.True
    } else {
        legacy = legacy_snapshot(model)
        List.is_empty(ws.presets) and
        ws.slot_a == Empty and
        ws.slot_b == Empty and
        List.is_empty(ws.redo_stack) and
        ws.history_cap == Workspace.default_history_cap and
        ws.undo_cap == Workspace.default_undo_cap and
        ws.next_seq == List.len(ws.history) + 1 and
        List.len(ws.history) <= List.len(model.items) + 1 and
        List.len(ws.undo_stack) <= List.len(model.items) + 1 and
        ws.active.input == legacy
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
snapshot_body = |model| {
    legacy = legacy_snapshot(model)
    if is_legacy_ws_ok(model) {
        legacy
    } else {
        encode_ws_snapshot(legacy, model.workspace)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if List.len(Str.to_utf8(text)) > 4096 or !Str.starts_with(text, "servings ") {
        init(0)
    } else {
        restored = List.fold(Str.split_on(text, "\n"), init(0), |acc, line| {
            if acc.ok { update(acc, 1, line) } else { acc }
        })
        if restored.ok and legacy_snapshot(restored) == text { restored } else { init(0) }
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

## Oracles: proportional quantities and stability after save and rescale.
expect lines(example(init(0))) == ["For 6 servings", "2.25 cups flour"]
expect lines(update(init(0), 1, "scale 3 1 1 cup milk")) == ["For 1 serving", "about 0.333 cup milk"]
expect lines(update(init(0), 1, "scale 10 1 0.001 g salt")) == ["For 1 serving", "<0.001 g salt"]
expect !update(init(0), 1, "scale 0 1 5 g salt").ok
expect !update(init(0), 1, "scale 3 1 0 g salt").ok
expect {
    recipe = update(example(init(0)), 1, "scale 4 6 2 eggs")
    restored = restore_body(snapshot_body(recipe))
    lines(update(restored, 1, "servings 4 4")) == ["For 4 servings", "1.5 cups flour", "2 eggs"]
    and lines(update(restored, 1, "remove cups flour")) == ["For 6 servings", "3 eggs"]
}
expect Str.contains(records(example(init(0))), "2.25 cups flour")
expect Str.contains(view(example(init(0))), "Recipe Scaler")

## Oracle: requesting an example preserves custom counts and named ingredients.
expect {
    counts = update(init(0), 1, "servings 2 3")
    recipe = update(counts, 1, "scale 2 3 4 eggs")
    shown = update(recipe, 1, "example")
    snapshot_body(update(counts, 1, "example")) == snapshot_body(counts) and
        snapshot_body(shown) == snapshot_body(recipe) and lines(shown) == ["For 3 servings", "6 eggs"]
}

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot_body(example(init(0))) == "servings 4 6\nscale 4 6 1.5 cups flour"
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save pancake")
    m3 = update(m2, 1, "servings 4 8")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load pancake")
    m6 = update(m5, 1, "preset del pancake")
    m2.ok and m4.ok and Str.contains(m4.message, "pancake") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "scale 4 6 2 eggs")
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
    m3 = update(m2, 1, "servings 4 8")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "2.25 cups flour") and Str.contains(cmp.message, "3 cups flour")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "servings 4 8")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save pancake")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:recipe-scaler:preset:pancake\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save pancake")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "servings 4 8")
    m5 = update(m4, 1, "pin b")
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
