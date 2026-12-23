import kit.Commands
import kit.Panel
import recipe.Batch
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

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Compost Ratio Calculator"
app_id = "compost-ratio"
help = "Enter mix grass 2 leaves 1 to estimate the pile's carbon-to-nitrogen ratio."
extra_help = "Also: materials, scale <total-parts>, balance."
workspace_help = "Workspace: preset <n|name>, preset save|load|del <name>, presets, history [clear], pin [a|b|clear], compare, undo, redo, export csv|md|json|graph."
materials = "grass, leaves, straw, coffee, scraps, manure, wood or cardboard"

max_view_cols : U64
max_view_cols = 78

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

domain_presets : List({ idx : U64, name : Str, cmd : Str, note : Str })
domain_presets = [
    { idx: 1, name: "balanced", cmd: "mix grass 2 leaves 1", note: "Yard classic (~32.7:1)" },
    { idx: 2, name: "kitchen", cmd: "mix scraps 2 leaves 1 straw 1", note: "Kitchen hot pile (~42.5:1)" },
    { idx: 3, name: "coffee", cmd: "mix coffee 10 cardboard 1", note: "Coffee & cardboard (~50.0:1)" },
    { idx: 4, name: "autumn", cmd: "mix leaves 1 grass 2 scraps 1", note: "Autumn blend (~28.3:1)" },
]

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: sanitize_ascii(model.message), ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| sanitize_ascii(Panel.with_help(panel(model), "Try an example"))

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    clean_lines = List.map(raw_lines, sanitize_ascii)
    Str.join_with(wrap_all_lines(clean_lines, max_view_cols), "\n")
}

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Mix materials by volume parts. ${help} ${extra_help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True, workspace: empty_workspace }

example : Model -> Model
example = |model| apply(model, ["mix", "grass", "2", "leaves", "1"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = arg(words, 0)
    if verb == "materials" and List.len(words) == 1 {
        { ..model, ok: Bool.True, message: "C:N ratios — Greens: grass 19:1, coffee 20:1, scraps 15:1, manure 15:1 | Browns: leaves 60:1, straw 80:1, cardboard 350:1, wood 400:1." }
    } else if verb == "scale" {
        apply_scale(model, words)
    } else if verb == "balance" and List.len(words) == 1 {
        apply_balance(model)
    } else if verb == "mix" {
        pairs = List.drop_first(words, 1)
        if List.len(pairs) < 2 or List.len(pairs) % 2 != 0 {
            { ..model, ok: Bool.False, message: "Enter mix followed by material and parts pairs, like mix grass 2 leaves 1." }
        } else if valid_pairs(pairs) {
            base = { words, ok: Bool.True, message: "Mix estimated.", workspace: model.workspace }
            input = Str.join_with(words, " ")
            summary = calc_summary(words)
            next_ws = Workspace.finish_calculation(model.workspace, calc_label(words), { input, summary })
            { ..base, workspace: next_ws }
        } else {
            { ..model, ok: Bool.False, message: "Use materials ${materials}, with whole parts from 1 to 100." }
        }
    } else {
        { ..model, ok: Bool.False, message: "Try mix grass 2 leaves 1." }
    }
}

apply_scale : Model, List(Str) -> Model
apply_scale = |model, words| {
    if List.is_empty(model.words) {
        { ..model, ok: Bool.False, message: "Run a mix before scaling to a target volume." }
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Use scale <total-parts> (1 to 10000)." }
    } else {
        target = Portions.amount(arg(words, 1), 0)
        if target == Portions.invalid or target == 0 or target > 10000 {
            { ..model, ok: Bool.False, message: "Enter target total parts from 1 to 10000." }
        } else {
            named = named_pairs_of(model.words)
            weights = List.map(named, |p| p.parts)
            match Batch.allocate_reduced(weights, target) {
                Err(_) => { ..model, ok: Bool.False, message: "Could not scale this mix." }
                Ok(allocs) => {
                    parts_text = List.map_with_index(named, |item, idx| {
                        qty = List.get(allocs, idx) ?? 0
                        "${item.name} ${qty.to_str()}"
                    })
                    { ..model, ok: Bool.True, message: "Scaled to ${target.to_str()} parts: ${Str.join_with(parts_text, ", ")}." }
                }
            }
        }
    }
}

apply_balance : Model -> Model
apply_balance = |model| {
    if List.is_empty(model.words) {
        { ..model, ok: Bool.False, message: "Run a mix before asking for balance advice." }
    } else {
        totals = mix_totals(model.words)
        tenths = (totals.weighted * 10 + totals.parts / 2) / totals.parts
        if tenths >= 250 and tenths <= 350 {
            { ..model, ok: Bool.True, message: "Already balanced at ${decimal1(tenths)}:1 (ideal band 25:1 to 35:1)." }
        } else if tenths < 250 {
            ## Add dry leaves (60:1) to reach target 30:1: (w + 60*x) / (p + x) = 30 -> 30*x = 30*p - w
            deficit = 30 * totals.parts - totals.weighted
            add_leaves = (deficit + 29) / 30
            { ..model, ok: Bool.True, message: "At ${decimal1(tenths)}:1 (too green). Add ~${add_leaves.to_str()} parts leaves (60:1) toward 30:1." }
        } else {
            ## Add grass (19:1) to reach target 30:1: (w + 19*x) / (p + x) = 30 -> 11*x = w - 30*p
            excess = totals.weighted - 30 * totals.parts
            add_grass = (excess + 10) / 11
            { ..model, ok: Bool.True, message: "At ${decimal1(tenths)}:1 (too brown). Add ~${add_grass.to_str()} parts grass (19:1) toward 30:1." }
        }
    }
}

valid_pairs : List(Str) -> Bool
valid_pairs = |pairs| match pairs {
    [] => Bool.True
    [name, parts, .. as rest] => ratio(name) != invalid_ratio and parts_ok(parts) and valid_pairs(rest)
    _ => Bool.False
}

invalid_ratio : U64
invalid_ratio = 0

## Typical carbon-to-nitrogen ratios by volume for common materials
## (published composting references): grass clippings 19:1, dry leaves
## 60:1, straw 80:1, coffee grounds 20:1, kitchen scraps 15:1, manure
## 15:1, wood chips 400:1, cardboard 350:1.
ratio : Str -> U64
ratio = |name| match name {
    "grass" => 19
    "leaves" => 60
    "straw" => 80
    "coffee" => 20
    "scraps" => 15
    "manure" => 15
    "wood" => 400
    "cardboard" => 350
    _ => invalid_ratio
}

parts_ok : Str -> Bool
parts_ok = |text| {
    value = Portions.amount(text, 0)
    value != Portions.invalid and value >= 1 and value <= 100
}

mix_totals : List(Str) -> { weighted : U64, parts : U64 }
mix_totals = |words|
    List.fold(pairs_of(words), { weighted: 0, parts: 0 }, |acc, pair| {
        weighted: acc.weighted + pair.ratio * pair.parts,
        parts: acc.parts + pair.parts,
    })

mix_tenths : List(Str) -> U64
mix_tenths = |words| {
    totals = mix_totals(words)
    (totals.weighted * 10 + totals.parts / 2) / totals.parts
}

## The combined ratio is the volume-weighted mean of the material
## ratios, in tenths, rounded once at the end.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        totals = mix_totals(model.words)
        tenths = (totals.weighted * 10 + totals.parts / 2) / totals.parts
        guidance = if tenths < 250 {
            "Too green: add browns such as leaves, straw or cardboard."
        } else if tenths <= 350 {
            "In the ideal 25:1 to 35:1 band for hot composting."
        } else {
            "Too brown: add greens such as grass, scraps or manure."
        }
        [
            "Combined C:N ratio: ${decimal1(tenths)}:1",
            guidance,
            "Total volume: ${totals.parts.to_str()} parts",
            "Moisture: keep the pile damp throughout, like a wrung-out sponge.",
        ]
    }
}

calc_label : List(Str) -> Str
calc_label = |words| {
    totals = mix_totals(words)
    tenths = (totals.weighted * 10 + totals.parts / 2) / totals.parts
    "${decimal1(tenths)}:1 (${totals.parts.to_str()}p)"
}

calc_summary : List(Str) -> Str
calc_summary = |words| {
    totals = mix_totals(words)
    tenths = (totals.weighted * 10 + totals.parts / 2) / totals.parts
    "C:N ${decimal1(tenths)}:1 | ${totals.parts.to_str()} parts"
}

pairs_of : List(Str) -> List({ ratio : U64, parts : U64 })
pairs_of = |words| collect_pairs(List.drop_first(words, 1))

collect_pairs : List(Str) -> List({ ratio : U64, parts : U64 })
collect_pairs = |pairs| match pairs {
    [] => []
    [name, parts, .. as rest] => List.prepend(collect_pairs(rest), { ratio: ratio(name), parts: Portions.amount(parts, 0) })
    _ => []
}

named_pairs_of : List(Str) -> List({ name : Str, parts : U64 })
named_pairs_of = |words| collect_named_pairs(List.drop_first(words, 1))

collect_named_pairs : List(Str) -> List({ name : Str, parts : U64 })
collect_named_pairs = |pairs| match pairs {
    [] => []
    [name, parts, .. as rest] => List.prepend(collect_named_pairs(rest), { name, parts: Portions.amount(parts, 0) })
    _ => []
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

find_domain_preset : Str -> Try({ idx : U64, name : Str, cmd : Str, note : Str }, [NotFound])
find_domain_preset = |key| {
    trimmed = Str.trim(key)
    List.fold(domain_presets, Err(NotFound), |acc, p| match acc {
        Ok(found) => Ok(found)
        Err(_) => if p.name == trimmed or p.idx.to_str() == trimmed { Ok(p) } else { Err(NotFound) }
    })
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    if List.is_empty(model.words) {
        Err(NoActive)
    } else {
        input = Str.join_with(model.words, " ")
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input => Ok(latest)
            _ => Ok({ seq: 0, label: calc_label(model.words), input, summary: calc_summary(model.words) })
        }
    }
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ words: [], message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        pairs = List.drop_first(words, 1)
        if arg(words, 0) != "mix" or List.len(pairs) < 2 or List.len(pairs) % 2 != 0 or !valid_pairs(pairs) {
            Err(BadState)
        } else {
            Ok({ words, message: "Mix estimated.", ok: Bool.True, workspace: model.workspace })
        }
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| {
    cmd = arg(words, 0)
    if cmd == "presets" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use presets with no arguments." })
        } else {
            builtin = List.map(domain_presets, |p| "${p.idx.to_str()}:${p.name} (${p.note})")
            saved = Workspace.list_presets(model.workspace)
            saved_part = if List.is_empty(saved) {
                "Saved: none."
            } else {
                rows = List.map(saved, |p| "${p.name} (${p.summary})")
                "Saved (${List.len(saved).to_str()}): ${Str.join_with(rows, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: "Built-in: ${Str.join_with(builtin, "; ")}. ${saved_part}" })
        }
    } else if cmd == "preset" {
        Handled(handle_preset(model, words))
    } else if cmd == "history" {
        Handled(handle_history(model, words))
    } else if cmd == "pin" {
        Handled(handle_pin(model, words))
    } else if cmd == "compare" and List.len(words) == 1 {
        Handled(compare_slots(model))
    } else if cmd == "undo" {
        Handled(handle_undo(model, words))
    } else if cmd == "redo" {
        Handled(handle_redo(model, words))
    } else if cmd == "export" {
        Handled(handle_export(model, words))
    } else {
        NotWorkspace
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "" {
        { ..model, ok: Bool.False, message: "Use preset <1-4|name>, preset save|load|del <name>, or presets." }
    } else if sub == "save" {
        if List.is_empty(model.words) {
            { ..model, ok: Bool.False, message: "Run a mix before saving a preset." }
        } else {
            input = Str.join_with(model.words, " ")
            match Workspace.save_preset(model.workspace, name, input, calc_summary(model.words)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." }
            }
        }
    } else if sub == "load" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." }
        } else {
            load_named_preset(model, name)
        }
    } else if sub == "del" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${name}\" not found." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
            }
        }
    } else {
        load_named_preset(model, Str.join_with(List.drop_first(words, 1), " "))
    }
}

load_named_preset : Model, Str -> Model
load_named_preset = |model, key| {
    match find_domain_preset(key) {
        Ok(p) => {
            applied = apply(model, Str.split_on(p.cmd, " "))
            { ..applied, message: "Preset ${p.idx.to_str()} (${p.name}): ${p.note}." }
        }
        Err(_) => match Workspace.load_preset(model.workspace, key) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${key}\" not found. Try preset 1..4 or presets." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(loaded) => { ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${key}\"." }
                Err(BadState) => { ..model, ok: Bool.False, message: "Preset \"${key}\" contains invalid input." }
            }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        msg = if List.is_empty(recent) {
            "History is empty."
        } else {
            rows = List.map(recent, |e| "#${e.seq.to_str()} ${e.label} [${e.input}]")
            "History (newest first): ${Str.join_with(rows, "; ")}"
        }
        { ..model, ok: Bool.True, message: msg }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, message: "History cleared." }
    } else {
        { ..model, ok: Bool.False, message: "Use history or history clear." }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        { ..model, workspace: Workspace.clear_slots(model.workspace), ok: Bool.True, message: "Cleared comparison slots." }
    } else if List.len(words) > 2 or (List.len(words) == 2 and slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Use pin, pin a, pin b, or pin clear." }
    } else {
        match active_entry(model) {
            Err(NoActive) => { ..model, ok: Bool.False, message: "Run a mix before pinning a slot." }
            Ok(entry) => {
                target = if List.len(words) == 1 {
                    match model.workspace.slot_a {
                        Empty => "a"
                        Pinned(_) => "b"
                    }
                } else {
                    slot
                }
                if target == "a" {
                    next_ws = Workspace.pin_slot_a(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.input} (${entry.summary})." }
                } else {
                    next_ws = Workspace.pin_slot_b(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.input} (${entry.summary})." }
                }
            }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use undo with no arguments." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${next_ws.active.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore previous state." }
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use redo with no arguments." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${next_ws.active.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore next state." }
            }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    fmt = arg(words, 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." }
    } else if fmt == "csv" {
        { ..model, ok: Bool.True, message: Workspace.to_csv(model.workspace) }
    } else if fmt == "md" {
        { ..model, ok: Bool.True, message: Workspace.to_markdown(model.workspace) }
    } else if fmt == "json" {
        { ..model, ok: Bool.True, message: Workspace.to_json(model.workspace) }
    } else if fmt == "graph" {
        { ..model, ok: Bool.True, message: Workspace.to_graph_records(model.workspace, app_id) }
    } else {
        { ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}]"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        delta = match (ws.slot_a, ws.slot_b) {
            (Pinned(ea), Pinned(eb)) => {
                wa = Str.split_on(ea.input, " ")
                wb = Str.split_on(eb.input, " ")
                ta = mix_tenths(wa)
                tb = mix_tenths(wb)
                diff = if tb >= ta { "+${decimal1(tb - ta)}" } else { "-${decimal1(ta - tb)}" }
                " | Delta C:N (B - A): ${diff}:1"
            }
            _ => ""
        }
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}${delta}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two mixes." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

is_empty_ws : Workspace.State -> Bool
is_empty_ws = |ws| {
    ws.active.input == "" and
    ws.active.summary == "" and
    List.is_empty(ws.presets) and
    List.is_empty(ws.history) and
    ws.next_seq == 1 and
    ws.slot_a == Empty and
    ws.slot_b == Empty and
    List.is_empty(ws.undo_stack) and
    List.is_empty(ws.redo_stack) and
    ws.history_cap == Workspace.default_history_cap and
    ws.undo_cap == Workspace.default_undo_cap
}

is_single_calc_ws : Workspace.State, Str -> Bool
is_single_calc_ws = |ws, cmd| {
    List.is_empty(ws.presets) and
    ws.slot_a == Empty and
    ws.slot_b == Empty and
    List.is_empty(ws.redo_stack) and
    List.len(ws.history) == 1 and
    List.len(ws.undo_stack) == 1 and
    ws.next_seq == 2 and
    ws.history_cap == Workspace.default_history_cap and
    ws.undo_cap == Workspace.default_undo_cap and
    ws.active.input == cmd
}

snapshot : Model -> Str
snapshot = |model| {
    legacy = Str.join_with(model.words, " ")
    if legacy == "" and is_empty_ws(model.workspace) {
        ""
    } else if legacy != "" and is_single_calc_ws(model.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, model.workspace)
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "mix ") {
        next = update(init(0), 1, text)
        if next.ok { next } else { init(0) }
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |state_cmd, ws| {
    header = [
        "ws1",
        "state\t${pct_encode(state_cmd)}",
        "caps\t${ws.history_cap.to_str()}\t${ws.undo_cap.to_str()}\t${ws.next_seq.to_str()}",
        "active\t${pct_encode(ws.active.input)}\t${pct_encode(ws.active.summary)}",
    ]
    preset_lines = List.map(ws.presets, |p|
        "preset\t${pct_encode(p.name)}\t${pct_encode(p.input)}\t${pct_encode(p.summary)}")
    history_lines = List.map(ws.history, |e|
        "history\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}")
    slot_a_lines = match ws.slot_a {
        Empty => []
        Pinned(e) => ["slot_a\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}"]
    }
    slot_b_lines = match ws.slot_b {
        Empty => []
        Pinned(e) => ["slot_b\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}"]
    }
    undo_lines = List.map(ws.undo_stack, |s|
        "undo\t${pct_encode(s.input)}\t${pct_encode(s.summary)}")
    redo_lines = List.map(ws.redo_stack, |s|
        "redo\t${pct_encode(s.input)}\t${pct_encode(s.summary)}")
    all = List.concat(
        List.concat(header, preset_lines),
        List.concat(
            List.concat(history_lines, List.concat(slot_a_lines, slot_b_lines)),
            List.concat(undo_lines, redo_lines),
        ),
    )
    Str.join_with(all, "\n")
}

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| {
    if Str.count_utf8_bytes(text) > 65536 {
        Err(BadSnapshot)
    } else {
        rows = List.drop_first(Str.split_on(text, "\n"), 1)
        init_acc = {
            ok: Bool.True,
            state_cmd: "",
            ws: empty_workspace,
            saw_state: Bool.False,
            saw_caps: Bool.False,
            saw_active: Bool.False,
        }
        parsed = List.fold(rows, init_acc, |acc, line| {
            if !acc.ok {
                acc
            } else {
                cols = Str.split_on(line, "\t")
                tag = arg(cols, 0)
                if tag == "state" and List.len(cols) == 2 {
                    match pct_decode(arg(cols, 1)) {
                        Ok(cmd) => { ..acc, state_cmd: cmd, saw_state: Bool.True }
                        Err(_) => { ..acc, ok: Bool.False }
                    }
                } else if tag == "caps" and List.len(cols) == 4 {
                    match (parse_u64(arg(cols, 1)), parse_u64(arg(cols, 2)), parse_u64(arg(cols, 3))) {
                        (Ok(hcap), Ok(ucap), Ok(nseq)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, history_cap: hcap, undo_cap: ucap, next_seq: nseq }, saw_caps: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "active" and List.len(cols) == 3 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, active: { input: inp, summary: sum } }, saw_active: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "preset" and List.len(cols) == 4 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2)), pct_decode(arg(cols, 3))) {
                        (Ok(name), Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, presets: List.append(ws.presets, { name, input: inp, summary: sum }) } }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "history" or tag == "slot_a" or tag == "slot_b") and List.len(cols) == 5 {
                    match (parse_u64(arg(cols, 1)), pct_decode(arg(cols, 2)), pct_decode(arg(cols, 3)), pct_decode(arg(cols, 4))) {
                        (Ok(seq), Ok(lbl), Ok(inp), Ok(sum)) => {
                            entry = { seq, label: lbl, input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "history" {
                                { ..ws, history: List.append(ws.history, entry) }
                            } else if tag == "slot_a" {
                                { ..ws, slot_a: Pinned(entry) }
                            } else {
                                { ..ws, slot_b: Pinned(entry) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "undo" or tag == "redo") and List.len(cols) == 3 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            snap = { input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "undo" {
                                { ..ws, undo_stack: List.append(ws.undo_stack, snap) }
                            } else {
                                { ..ws, redo_stack: List.append(ws.redo_stack, snap) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else {
                    { ..acc, ok: Bool.False }
                }
            }
        })
        if !parsed.ok or !parsed.saw_state or !parsed.saw_caps or !parsed.saw_active {
            Err(BadSnapshot)
        } else {
            match apply_domain_only(init(0), parsed.state_cmd) {
                Ok(domain) => Ok({ ..domain, workspace: parsed.ws })
                Err(_) => Err(BadSnapshot)
            }
        }
    }
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 27 or b == 13 {
            out
        } else if b == 9 {
            List.append(out, 32)
        } else if b < 32 and b != 10 {
            out
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

wrap_all_lines : List(Str), U64 -> List(Str)
wrap_all_lines = |src, width| List.fold(src, [], |acc, line| List.concat(acc, wrap_one_line(line, width)))

wrap_one_line : Str, U64 -> List(Str)
wrap_one_line = |line, width| {
    if Str.count_utf8_bytes(line) <= width {
        [line]
    } else {
        chunks = wrap_bytes_step(Str.to_utf8(line), width, [])
        List.map(chunks, Str.from_utf8_lossy)
    }
}

wrap_bytes_step : List(U8), U64, List(List(U8)) -> List(List(U8))
wrap_bytes_step = |bytes, width, acc| {
    len = List.len(bytes)
    if len <= width {
        List.append(acc, bytes)
    } else {
        cut = find_break(bytes, width, width)
        head = List.sublist(bytes, { start: 0, len: cut })
        skip = if cut < len and (List.get(bytes, cut) ?? 0) == 32 { cut + 1 } else { cut }
        tail = List.sublist(bytes, { start: skip, len: len - skip })
        wrap_bytes_step(tail, width, List.append(acc, head))
    }
}

find_break : List(U8), U64, U64 -> U64
find_break = |bytes, pos, fallback| {
    if pos == 0 {
        fallback
    } else if (List.get(bytes, pos - 1) ?? 0) == 32 {
        pos - 1
    } else {
        find_break(bytes, pos - 1, fallback)
    }
}

has_no_esc_and_fits_78 : Str -> Bool
has_no_esc_and_fits_78 = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    fits = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= max_view_cols)
    no_esc and fits
}

parse_u64 : Str -> Try(U64, [BadUint])
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 18 {
        Err(BadUint)
    } else {
        res = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ..acc, ok: Bool.False }
            } else {
                { value: acc.value * 10 + (b - 48).to_u64(), ok: Bool.True }
            }
        })
        if res.ok { Ok(res.value) } else { Err(BadUint) }
    }
}

pct_encode : Str -> Str
pct_encode = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 37 or b == 9 or b == 10 or b == 13 or b < 32 {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

hex_val : U8 -> Try(U8, [BadHex])
hex_val = |b| {
    if b >= 48 and b <= 57 {
        Ok(b - 48)
    } else if b >= 65 and b <= 70 {
        Ok(b - 55)
    } else if b >= 97 and b <= 102 {
        Ok(b - 87)
    } else {
        Err(BadHex)
    }
}

pct_decode : Str -> Try(Str, [BadEncoding])
pct_decode = |text| {
    bytes = Str.to_utf8(text)
    decode_pct_loop(bytes, 0, List.len(bytes), [])
}

decode_pct_loop : List(U8), U64, U64, List(U8) -> Try(Str, [BadEncoding])
decode_pct_loop = |bytes, pos, len, out| {
    if pos >= len {
        match Str.from_utf8(out) {
            Ok(s) => Ok(s)
            Err(_) => Err(BadEncoding)
        }
    } else {
        b = List.get(bytes, pos) ?? 0
        if b == 37 {
            if pos + 2 >= len {
                Err(BadEncoding)
            } else {
                hi_b = List.get(bytes, pos + 1) ?? 0
                lo_b = List.get(bytes, pos + 2) ?? 0
                match (hex_val(hi_b), hex_val(lo_b)) {
                    (Ok(hi), Ok(lo)) => decode_pct_loop(bytes, pos + 3, len, List.append(out, hi * 16 + lo))
                    _ => Err(BadEncoding)
                }
            }
        } else {
            decode_pct_loop(bytes, pos + 1, len, List.append(out, b))
        }
    }
}

## 1. Golden fixture: 2 grass (19:1) + 1 leaves (60:1) = 32.7:1 (ideal band).
expect lines(example(init(0))) == ["Combined C:N ratio: 32.7:1", "In the ideal 25:1 to 35:1 band for hot composting.", "Total volume: 3 parts", "Moisture: keep the pile damp throughout, like a wrung-out sponge."]
## 2. Greens-only mix is too green.
expect lines(update(init(0), 1, "mix grass 1")) == ["Combined C:N ratio: 19.0:1", "Too green: add browns such as leaves, straw or cardboard.", "Total volume: 1 parts", "Moisture: keep the pile damp throughout, like a wrung-out sponge."]
## 3. Browns-only mix is too brown.
expect lines(update(init(0), 1, "mix wood 1")) == ["Combined C:N ratio: 400.0:1", "Too brown: add greens such as grass, scraps or manure.", "Total volume: 1 parts", "Moisture: keep the pile damp throughout, like a wrung-out sponge."]
## 4. Invalid material, zero parts, and odd argument count rejected.
expect !update(init(0), 1, "mix plastic 1").ok and !update(init(0), 1, "mix grass 0").ok and !update(init(0), 1, "mix grass").ok
## 5. Invalid mix preserves previous state.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "mix plastic 1")
    !m2.ok and snapshot(m2) == snapshot(m1)
}
## 6. Materials directory command lists greens and browns.
expect {
    m = update(init(0), 1, "materials")
    m.ok and Str.contains(m.message, "grass 19:1") and Str.contains(m.message, "wood 400:1")
}
## 7. id-ratio-recipe Batch.allocate_reduced scales active mix proportionally.
expect {
    m1 = example(init(0))
    s1 = update(m1, 1, "scale 9")
    s2 = update(m1, 1, "scale 10")
    s1.ok and s1.message == "Scaled to 9 parts: grass 6, leaves 3." and
        s2.ok and s2.message == "Scaled to 10 parts: grass 7, leaves 3."
}
## 8. Scale fails without active mix or out-of-range target.
expect !update(init(0), 1, "scale 10").ok and !update(example(init(0)), 1, "scale 0").ok
## 9. Balance recommends leaves for greens-only and grass for browns-only.
expect {
    b_ok = update(example(init(0)), 1, "balance")
    b_green = update(update(init(0), 1, "mix grass 3"), 1, "balance")
    b_brown = update(update(init(0), 1, "mix leaves 2"), 1, "balance")
    b_ok.ok and Str.contains(b_ok.message, "Already balanced") and
        b_green.ok and Str.contains(b_green.message, "parts leaves") and
        b_brown.ok and Str.contains(b_brown.message, "parts grass")
}
## 10. Built-in domain presets by number and name.
expect {
    p1 = update(init(0), 1, "preset 1")
    p4 = update(init(0), 1, "preset autumn")
    pl = update(p4, 1, "presets")
    p1.ok and p1.words == ["mix", "grass", "2", "leaves", "1"] and
        p4.ok and p4.words == ["mix", "leaves", "1", "grass", "2", "scraps", "1"] and
        pl.ok and Str.contains(pl.message, "balanced") and Str.contains(pl.message, "autumn")
}
## 11. Unknown preset fails cleanly.
expect !update(init(0), 1, "preset nope").ok
## 12. User-saved preset lifecycle: save, load, delete.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save yard")
    m3 = update(m2, 1, "mix straw 2 coffee 1")
    m4 = update(m3, 1, "preset load yard")
    m5 = update(m4, 1, "preset del yard")
    m2.ok and m4.ok and m4.words == m1.words and m5.ok and List.is_empty(Workspace.list_presets(m5.workspace))
}
## 13. Undo and redo restore active mix without clearing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "mix grass 1")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    ue = update(u0, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and u1.words == m1.words and u0.ok and List.is_empty(u0.words) and !ue.ok and
        r1.ok and r1.words == m1.words and r2.ok and r2.words == m2.words
}
## 14. Bounded history ring shows newest first and clears cleanly.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "mix grass 1")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and Str.contains(h3.message, "empty")
}
## 15. Pinned side-by-side comparison includes C:N ratio delta.
expect {
    m1 = update(init(0), 1, "mix grass 1")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "mix grass 2 leaves 1")
    m4 = update(m3, 1, "pin")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and Str.contains(cmp.message, "19.0:1") and
        Str.contains(cmp.message, "32.7:1") and Str.contains(cmp.message, "+13.7:1")
}
## 16. Pin clear and empty compare.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    cleared = update(m1, 1, "pin clear")
    cmp = update(cleared, 1, "compare")
    cleared.ok and !cmp.ok and Str.contains(cmp.message, "Nothing pinned")
}
## 17. Structured exports: csv, md, json, graph match Workspace helpers.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save base")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:compost-ratio:preset:base\t")
}
## 18. Legacy single-mix snapshot round-trip.
expect {
    m1 = example(init(0))
    snapshot(m1) == "mix grass 2 leaves 1" and restore(snapshot(m1)) == m1
}
## 19. Canonical ws1 snapshot round-trip preserves presets, history, and slots.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save yard")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "mix leaves 3 grass 1")
    m5 = update(m4, 1, "pin b")
    snap = snapshot(m5)
    restored = restore(snap)
    Str.starts_with(snap, "ws1\n") and restored.words == m5.words and restored.workspace == m5.workspace
}
## 20. Malformed snapshots fall back cleanly to init(0).
expect {
    restore("nonsense") == init(0) and
        restore("ws1\nstate\tmix grass 2") == init(0) and
        restore("ws1\nbad\tentry") == init(0) and
        restore("mix plastic 1") == init(0)
}
## 21. Escape-free ASCII view (no 0x1B, <= 78 cols) across views and records.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "preset 1")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset 3")
    m4 = update(m3, 1, "pin b")
    m_cmp = update(m4, 1, "compare")
    m_hist = update(m4, 1, "history")
    m_pre = update(m4, 1, "presets")
    m_md = update(m4, 1, "export md")
    has_no_esc_and_fits_78(stdio_view(m0)) and
        has_no_esc_and_fits_78(stdio_view(m1)) and
        has_no_esc_and_fits_78(stdio_view(m_cmp)) and
        has_no_esc_and_fits_78(stdio_view(m_hist)) and
        has_no_esc_and_fits_78(stdio_view(m_pre)) and
        has_no_esc_and_fits_78(stdio_view(m_md)) and
        Str.contains(records(m1), "32.7:1") and
        Str.contains(view(m1), "Compost Ratio Calculator")
}
