import kit.Commands
import kit.Panel
import recipe.Batch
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

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_pick : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
}

title = "Compost Ratio Calculator"
app_id = "compost-ratio"
help = "Type play to balance 8 piles, or enter mix grass 2 leaves 1 to estimate the pile's carbon-to-nitrogen ratio."
extra_help = "Game: add <parts> (or + / - then add), hint, undo, next, quit. Also: materials, scale <total-parts>, balance."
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
panel = |model| { app_id, title, lines: display_lines(model), message: sanitize_ascii(model.message), ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| sanitize_ascii(Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "add", action: "add", label: "Add" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
]))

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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 300, "Game: play, then add <parts> (or + / - then add) to land in the target C:N band. hint costs 15 award points; undo takes back one move; next restarts after a win or loss; quit leaves the game. Calculator: mix materials by volume parts. ${help} ${extra_help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["mix", "grass", "2", "leaves", "1"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "play" or verb == "start" or verb == "begin" or verb == "next" or verb == "again" {
        handle_next(model, words)
    } else if verb == "add" or verb == "guess" or verb == "order" {
        handle_add(model, words)
    } else if verb == "enter" or verb == "go" or verb == "submit" {
        handle_add(model, ["add"])
    } else if verb == "hint" or verb == "clue" {
        handle_hint(model, words)
    } else if verb == "+" or verb == "up" or verb == "right" or verb == "more" or verb == "w" or verb == "d" {
        adjust_pick(model, Bool.True)
    } else if verb == "-" or verb == "down" or verb == "left" or verb == "less" or verb == "s" or verb == "a" {
        adjust_pick(model, Bool.False)
    } else if verb == "score" {
        { ..model, ok: Bool.True, message: score_text(model) }
    } else if verb == "quit" or verb == "stop" {
        quit_game(model)
    } else if model.game_status == 1 and List.len(words) == 1 and is_pick_word(verb) {
        handle_add(model, ["add", verb])
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during pile ${model.game_level.to_str()}/8 - add, hint, undo, or quit first." }
    } else if verb == "materials" and List.len(words) == 1 {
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
            base = { ..model, words, ok: Bool.True, message: "Mix estimated." }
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
        target = Portions.amount(Commands.arg(words, 1), 0)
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
        Ok({ ..model, words: [], message: help, ok: Bool.True })
    } else {
        words = Str.split_on(text, " ")
        pairs = List.drop_first(words, 1)
        if Commands.arg(words, 0) != "mix" or List.len(pairs) < 2 or List.len(pairs) % 2 != 0 or !valid_pairs(pairs) {
            Err(BadState)
        } else {
            Ok({ ..model, words, message: "Mix estimated.", ok: Bool.True })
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
        ## Game undo wins while a campaign move can be taken back;
        ## otherwise undo steps the calculator workspace as before.
        if model.has_prev and model.game_status != 0 and List.len(words) == 1 {
            Handled(game_undo(model))
        } else {
            Handled(handle_undo(model, words))
        }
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
    sub = Commands.arg(words, 1)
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
    } else if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, message: "History cleared." }
    } else {
        { ..model, ok: Bool.False, message: "Use history or history clear." }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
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
    fmt = Commands.arg(words, 1)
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

## --- Compost pile challenge -------------------------------------------
## Eight escalating piles: a starting heap plus one material to add by
## volume parts. Land the combined C:N ratio inside the target band,
## which narrows as the piles grow trickier. Three tries per pile,
## three lives per campaign, hints shave the award.
## Status: 0 idle, 1 playing, 2 won, 3 lost.

pile_base_name : U64 -> Str
pile_base_name = |level| if level == 1 { "grass" } else if level == 2 { "scraps" } else if level == 3 { "leaves" } else if level == 4 { "manure" } else if level == 5 { "straw" } else if level == 6 { "grass" } else if level == 7 { "leaves" } else { "coffee" }

pile_base_parts : U64 -> U64
pile_base_parts = |level| if level == 1 { 4 } else if level == 2 { 6 } else if level == 3 { 3 } else if level == 4 { 10 } else if level == 5 { 2 } else if level == 6 { 12 } else if level == 7 { 6 } else { 30 }

pile_add_name : U64 -> Str
pile_add_name = |level| if level == 1 { "leaves" } else if level == 2 { "straw" } else if level == 3 { "grass" } else if level == 4 { "leaves" } else if level == 5 { "coffee" } else if level == 6 { "straw" } else if level == 7 { "scraps" } else { "cardboard" }

## Target band edges in tenths of the C:N ratio.
pile_lo : U64 -> U64
pile_lo = |level| if level == 1 { 250 } else if level == 2 { 260 } else if level == 3 { 290 } else if level == 4 { 285 } else if level == 5 { 295 } else if level == 6 { 290 } else if level == 7 { 295 } else { 295 }

pile_hi : U64 -> U64
pile_hi = |level| if level == 1 { 350 } else if level == 2 { 340 } else if level == 3 { 320 } else if level == 4 { 325 } else if level == 5 { 315 } else if level == 6 { 320 } else if level == 7 { 320 } else { 315 }

## Combined ratio in tenths after adding pick parts, rounded once.
pile_tenths : U64, U64 -> U64
pile_tenths = |level, pick| {
    weighted = ratio(pile_base_name(level)) * pile_base_parts(level) + ratio(pile_add_name(level)) * pick
    parts = pile_base_parts(level) + pick
    (weighted * 10 + parts / 2) / parts
}

pile_in_band : U64, U64 -> Bool
pile_in_band = |level, pick| {
    tenths = pile_tenths(level, pick)
    tenths >= pile_lo(level) and tenths <= pile_hi(level)
}

## First winning add for a pile, revealed when a life is lost.
pile_solution : U64 -> U64
pile_solution = |level| pile_solution_from(level, 1)

pile_solution_from : U64, U64 -> U64
pile_solution_from = |level, pick| {
    if pick > 99 or pile_in_band(level, pick) {
        pick
    } else {
        pile_solution_from(level, pick + 1)
    }
}

pile_brief : U64 -> Str
pile_brief = |level| "add ${pile_add_name(level)} to ${pile_base_parts(level).to_str()} parts ${pile_base_name(level)}, target ${decimal1(pile_lo(level))}:1 to ${decimal1(pile_hi(level))}:1"

is_pick_word : Str -> Bool
is_pick_word = |word| {
    n = Portions.amount(word, 0)
    n >= 1 and n <= 99
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Pile: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-pile challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_pick: m.prev_pick,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_status: m.prev_status,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Pile 1/8: ${pile_brief(1)}. + / - sets your pick, add commits it.",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish pile ${model.game_level.to_str()}/8 first: add, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-pile challenge." }
} else {
    { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Left the game at pile ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 99 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()} parts; the pick range is 1 to 99." }
        } else {
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} parts ${pile_add_name(model.game_level)} (target ${decimal1(pile_lo(model.game_level))}:1 to ${decimal1(pile_hi(model.game_level))}:1). Add to commit.",
            }
        }
    }
}

hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    add_name = pile_add_name(level)
    add_ratio = ratio(add_name)
    weighted = ratio(pile_base_name(level)) * pile_base_parts(level)
    if which == 1 {
        if add_ratio > 35 {
            "Hint 1/3: ${add_name} (${add_ratio.to_str()}:1) is a brown - adding it raises the ratio."
        } else {
            "Hint 1/3: ${add_name} (${add_ratio.to_str()}:1) is a green - adding it lowers the ratio."
        }
    } else if which == 2 {
        "Hint 2/3: the start weighs ${weighted.to_str()} over ${pile_base_parts(level).to_str()} parts; each part added adds ${add_ratio.to_str()}."
    } else {
        mid = (pile_lo(level) + pile_hi(level)) / 2
        "Hint 3/3: solve (${weighted.to_str()} + ${add_ratio.to_str()}*x) / (${pile_base_parts(level).to_str()} + x) near ${decimal1(mid)}:1, then add x."
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running pile." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "${hint_text(model, 3)} No hints left on this pile." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "${hint_text(model, hints)} Each hint takes 15 points off this pile's award.",
        }
    }
}

handle_add : Model, List(Str) -> Model
handle_add = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a pile, then add parts to hit the target band." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Add 1 to 99 parts: add <n>, or + / - then add." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99 {
            { ..model, ok: Bool.False, message: "Add 1 to 99 parts: add <n>, or + / - then add. That try was not used." }
        } else {
            settle_add(save_prev(model), pick)
        }
    }
}

settle_add : Model, U64 -> Model
settle_add = |model, pick| {
    level = model.game_level
    tenths = pile_tenths(level, pick)
    if pile_in_band(level, pick) {
        award = 100 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Balanced at ${decimal1(tenths)}:1! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Balanced at ${decimal1(tenths)}:1! +${award.to_str()} points. Pile ${(level + 1).to_str()}/8: ${pile_brief(level + 1)}.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        adding_brown = ratio(pile_add_name(level)) > 35
        miss = if tenths < pile_lo(level) {
            advice = if adding_brown { "add more ${pile_add_name(level)}" } else { "add fewer ${pile_add_name(level)}" }
            "Too green at ${decimal1(tenths)}:1 (target ${decimal1(pile_lo(level))}:1 to ${decimal1(pile_hi(level))}:1) - ${advice}."
        } else {
            advice = if adding_brown { "add fewer ${pile_add_name(level)}" } else { "add more ${pile_add_name(level)}" }
            "Too brown at ${decimal1(tenths)}:1 (target ${decimal1(pile_lo(level))}:1 to ${decimal1(pile_hi(level))}:1) - ${advice}."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            danger = if tries == 1 { " DANGER: last try on this pile - a miss costs a life!" } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on pile ${level.to_str()}/8.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - adding ${pile_solution(level).to_str()} parts would have balanced it. That costs a life; ${lives.to_str()} left. Retry pile ${level.to_str()}/8.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - adding ${pile_solution(level).to_str()} parts would have balanced it. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Add] [+] [-] [Hint] [Undo] [Next] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        head = [
            "Pile ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "Start: ${pile_base_parts(level).to_str()} parts ${pile_base_name(level)} (${ratio(pile_base_name(level)).to_str()}:1). Add ${pile_add_name(level)} (${ratio(pile_add_name(level)).to_str()}:1) by volume parts.",
            "Target C:N ${decimal1(pile_lo(level))}:1 to ${decimal1(pile_hi(level))}:1. Pick: ${m.game_pick.to_str()} parts ${pile_add_name(level)}. Add to commit!",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this pile - a miss costs a life!")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Balanced 8/8 piles. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on pile ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: balance 8 piles into their target C:N band.",
            "Type play to start. Calculator: mix grass 2 leaves 1",
        ]
    }
}

## What every host shows: game status, then calculator rows (suppressed
## mid-game so a stale mix cannot answer the pile), then the button row
## the default-controls deck, text box and terminal all drive.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row)
}

## Legacy snapshots stay exactly "mix ..." (or "" / the ws1 workspace
## form). A running/finished campaign appends one "game ..." record
## carrying score, lives, tries, pick, hints, streak, status and the
## one-step undo state, so host saves restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str), U64 -> Bool
game_valid = |words, start| {
    level = Portions.amount(Commands.arg(words, start + 1), 0)
    score = Portions.amount(Commands.arg(words, start + 2), 0)
    lives = Portions.amount(Commands.arg(words, start + 3), 0)
    tries = Portions.amount(Commands.arg(words, start + 4), 0)
    pick = Portions.amount(Commands.arg(words, start + 5), 0)
    hints = Portions.amount(Commands.arg(words, start + 6), 0)
    streak = Portions.amount(Commands.arg(words, start + 7), 0)
    status = Portions.amount(Commands.arg(words, start + 8), 0)
    List.len(words) == start + 18
        and Commands.arg(words, start) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, start + 9), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, start + 11), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 12), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 13), 0) >= 1
        and Portions.amount(Commands.arg(words, start + 13), 0) <= 99
        and Portions.amount(Commands.arg(words, start + 14), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 15), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 16), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 17), 0) <= 1
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or level == 8)
        and (status != 3 or (lives == 0 and tries == 0))
}

with_game : Model, List(Str), U64 -> Model
with_game = |m, words, start| {
    applied = { ..m,
        game_level: Portions.amount(Commands.arg(words, start + 1), 0),
        game_score: Portions.amount(Commands.arg(words, start + 2), 0),
        game_lives: Portions.amount(Commands.arg(words, start + 3), 0),
        game_tries: Portions.amount(Commands.arg(words, start + 4), 0),
        game_pick: Portions.amount(Commands.arg(words, start + 5), 0),
        game_hints: Portions.amount(Commands.arg(words, start + 6), 0),
        game_streak: Portions.amount(Commands.arg(words, start + 7), 0),
        game_status: Portions.amount(Commands.arg(words, start + 8), 0),
        prev_level: Portions.amount(Commands.arg(words, start + 9), 0),
        prev_score: Portions.amount(Commands.arg(words, start + 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, start + 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, start + 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, start + 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, start + 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, start + 15), 0),
        prev_status: Portions.amount(Commands.arg(words, start + 16), 0),
        has_prev: Portions.amount(Commands.arg(words, start + 17), 0) == 1,
        ok: Bool.True,
    }
    { ..applied, message: score_text(applied) }
}

snapshot : Model -> Str
snapshot = |model| {
    legacy = Str.join_with(model.words, " ")
    combined = if model.game_status == 0 {
        legacy
    } else if legacy == "" {
        game_text(model)
    } else {
        "${legacy} ${game_text(model)}"
    }
    if combined == "" and Workspace.is_pristine(model.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(model.workspace, legacy) {
        combined
    } else if legacy == "" and Workspace.is_pristine(model.workspace) {
        combined
    } else {
        encode_ws_snapshot(combined, model.workspace)
    }
}

restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "game ") and game_valid(words, 0) {
        with_game(init(0), words, 0)
    } else if Str.starts_with(text, "mix ") and List.len(words) > 18 and game_valid(words, List.len(words) - 18) {
        prefix = Str.join_with(List.sublist(words, { start: 0, len: List.len(words) - 18 }), " ")
        next = update(init(0), 1, prefix)
        if next.ok { with_game(next, words, List.len(words) - 18) } else { init(0) }
    } else if Str.starts_with(text, "mix ") {
        next = update(init(0), 1, text)
        if next.ok { next } else { init(0) }
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |command, ws| Workspace.encode_lines(command, ws)

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| match Workspace.decode_lines(text, empty_workspace) {
    Ok(saved) => match apply_saved_command(saved.command) {
        Ok(domain) => Ok({ ..domain, workspace: saved.state })
        Err(_) => Err(BadSnapshot)
    }
    Err(_) => Err(BadSnapshot)
}

## A saved command is "", a legacy "mix ...", either with a trailing
## "game ..." record, or a bare "game ..." record with no mix.
apply_saved_command : Str -> Try(Model, [BadState])
apply_saved_command = |command| {
    words = Str.split_on(command, " ")
    if Str.starts_with(command, "game ") and game_valid(words, 0) {
        Ok(with_game(init(0), words, 0))
    } else if List.len(words) > 18 and game_valid(words, List.len(words) - 18) {
        prefix = Str.join_with(List.sublist(words, { start: 0, len: List.len(words) - 18 }), " ")
        match apply_domain_only(init(0), prefix) {
            Ok(domain) => Ok(with_game(domain, words, List.len(words) - 18))
            Err(_) => Err(BadState)
        }
    } else {
        apply_domain_only(init(0), command)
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

## 22. Game oracle: the eight piles escalate and a clean playthrough
## wins the campaign (4280 points), then next restarts fresh.
expect [pile_solution(1), pile_solution(2), pile_solution(3), pile_solution(4), pile_solution(5), pile_solution(6), pile_solution(7), pile_solution(8)] == [1, 2, 7, 5, 9, 3, 10, 1]
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "add 2")
    m3 = update(m2, 1, "add 2")
    m4 = update(m3, 1, "add 8")
    m5 = update(m4, 1, "add 5")
    m6 = update(m5, 1, "add 10")
    m7 = update(m6, 1, "add 3")
    m8 = update(m7, 1, "add 12")
    won = update(m8, 1, "add 1")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m2.game_score == 150
        and Str.contains(m2.message, "Balanced at 32.7:1")
        and won.game_status == 2 and won.game_score == 4280 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(m1), "[Play] [Add] [+] [-] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(stdio_view(m1), "Pile 1/8")
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0 and again.game_lives == 3
}
## 23. Game oracle: nine misses burn three lives and lose; the last
## try warns DANGER; next retries fresh.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "add 99")
    m2 = update(m1, 1, "add 99")
    m3 = update(m2, 1, "add 99")
    m4 = update(m3, 1, "add 99")
    m5 = update(m4, 1, "add 99")
    m6 = update(m5, 1, "add 99")
    m7 = update(m6, 1, "add 99")
    m8 = update(m7, 1, "add 99")
    lost = update(m8, 1, "add 99")
    retry = update(lost, 1, "next")
    Str.contains(m1.message, "Too brown") and Str.contains(m2.message, "DANGER")
        and m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and Str.contains(m3.message, "adding 1 parts would have balanced it")
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}
## 24. Game oracle: aliases, hint, one-step undo (game undo beats
## workspace undo), too-green feedback, bare-number add, refused next
## mid-pile, paused calculator, invalid adds spend no try.
expect {
    m1 = update(init(0), 1, "start")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m5 = update(m4, 1, "add 3")
    m6 = update(m5, 1, "undo")
    bad = update(m6, 1, "add 0")
    bad2 = update(m6, 1, "add abc")
    refused = update(m6, 1, "next")
    paused = update(m6, 1, "mix grass 2 leaves 1")
    done = update(m6, 1, "2")
    green = update(done, 1, "add 1")
    m2.game_pick == 2 and m3.game_hints == 1 and Str.contains(m3.message, "brown")
        and m4.game_hints == 0 and m4.game_pick == 2
        and m5.game_tries == 2 and Str.contains(m5.message, "Too brown at 36.6:1")
        and m6.game_tries == 3 and m6.game_score == 0
        and !bad.ok and bad.game_tries == 3 and !bad2.ok and bad2.game_tries == 3
        and !refused.ok and refused.game_level == 1
        and !paused.ok and Str.contains(paused.message, "paused")
        and done.game_level == 2 and done.game_score == 150
        and green.game_tries == 2 and Str.contains(green.message, "Too green at 24.3:1")
        and Str.contains(green.message, "add more straw")
}
## 25. Game oracle: hints cap at three and shave the award
## (100 + 50 for spare tries - 45 in hints = 105).
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    done = update(m5, 1, "add 2")
    m5.game_hints == 3 and Str.contains(m5.message, "No hints left")
        and done.game_level == 2 and done.game_score == 105
}
## 26. Game oracle: snapshot round-trips calculator+game, game-only
## (undo state included) and ws1+game states; legacy snapshots and
## corrupt game records fall back cleanly; quit clears the game.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "add 3")
    g_snap = snapshot(g2)
    g_back = restore(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "add 3")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot(h3)
    h_back = restore(h_snap)
    h_undone = update(h_back, 1, "undo")
    w1 = update(example(init(0)), 1, "preset save yard")
    w2 = update(w1, 1, "play")
    w3 = update(w2, 1, "add 3")
    w_snap = snapshot(w3)
    w_back = restore(w_snap)
    quit = update(h1, 1, "quit")
    Str.starts_with(g_snap, "mix grass 2 leaves 1 game 1 ")
        and snapshot(g_back) == g_snap and g_back.game_tries == 2 and g_back.words == g2.words
        and Str.starts_with(h_snap, "game 1 ") and snapshot(h_back) == h_snap
        and h_back.game_hints == 1 and h_undone.game_hints == 0
        and Str.starts_with(w_snap, "ws1\n") and snapshot(w_back) == w_snap
        and w_back.game_tries == 2 and w_back.workspace == w3.workspace
        and restore("mix grass 2 leaves 1") == example(init(0))
        and restore("game 9 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and quit.game_status == 0 and snapshot(quit) == ""
        and Str.contains(update(quit, 1, "score").message, "No game running")
}
## 27. Game oracle: escape-free view fits 78 columns mid-game, on the
## DANGER last try, and after a win.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "add 3")
    m3 = update(m2, 1, "add 3")
    has_no_esc_and_fits_78(stdio_view(m1)) and
        has_no_esc_and_fits_78(stdio_view(m3)) and
        Str.contains(stdio_view(m3), "DANGER: last try") and
        Str.contains(stdio_view(m1), "[Play] [Add] [+] [-] [Hint] [Undo] [Next] [Reset]")
}
