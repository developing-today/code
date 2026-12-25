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
run_words = |model, words| match apply_game(model, words) {
    Handled(next) => next
    NotGame => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

Ingredient : { label : Str, amount : U64 }

## Banquet Rush challenge state. `active` shows the game view (including a
## finished run awaiting `next`/`quit challenge`); `run` is the difficulty
## level, kept after quitting so `challenge` restarts it and `next` raises it.
Game : {
    active : Bool,
    over : Bool,
    won : Bool,
    seed : U64,
    run : U64,
    round : U64,
    goal : U64,
    lives : U64,
    tries : U64,
    score : U64,
    streak : U64,
    best : U64,
    cleared : U64,
    hint_used : Bool,
}

Model : {
    base : U64,
    target : U64,
    items : List(Ingredient),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    game : Game,
}

title = "Recipe Scaler"
app_id = "recipe-scaler"
help = "Use scale 4 6 1.5 cups flour to add or replace an ingredient. Use servings 4 8 to rescale everything or remove cups flour to delete that ingredient. Type challenge for Banquet Rush: answer <value> (or a bare number), hint, next, quit challenge."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

## The seed is folded into a small range so challenge rounds are
## deterministic per seed and the snapshot line stays short.
idle_game : U64 -> Game
idle_game = |seed| {
    active: Bool.False,
    over: Bool.False,
    won: Bool.False,
    seed: seed % 997,
    run: 0,
    round: 0,
    goal: 0,
    lives: 0,
    tries: 0,
    score: 0,
    streak: 0,
    best: 0,
    cleared: 0,
    hint_used: Bool.False,
}

init : U64 -> Model
init = |seed| {
    base: 1,
    target: 1,
    items: [],
    message: "Try scale 4 6 1.5 cups flour to turn four servings into six. Type challenge for Banquet Rush.",
    ok: Bool.True,
    workspace: empty_workspace,
    game: idle_game(seed),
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

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.items) {
        []
    } else {
        header = if model.target == 1 { "For 1 serving" } else { "For ${model.target.to_str()} servings" }
        List.prepend(List.map(model.items, |item| scaled(model, item)), header)
    }
}

## The challenge view replaces the recipe list while a run is on screen;
## the calculator list itself is untouched underneath.
lines : Model -> List(Str)
lines = |model| if model.game.active { game_lines(model) } else { calc_lines(model) }

calc_label : Model -> Str
calc_label = |model| "${model.base.to_str()}->${model.target.to_str()} (${List.len(model.items).to_str()} items)"

calc_summary : Model -> Str
calc_summary = |model| {
    if List.is_empty(model.items) {
        "Servings ${model.base.to_str()} -> ${model.target.to_str()} (0 items)"
    } else {
        Str.join_with(calc_lines(model), " | ")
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
            message: "Try scale 4 6 1.5 cups flour to turn four servings into six. Type challenge for Banquet Rush.",
            ok: Bool.True,
            workspace: model.workspace,
            game: model.game,
        })
    } else if List.len(Str.to_utf8(text)) > 4096 or !Str.starts_with(text, "servings ") {
        Err(BadState)
    } else {
        blank = { base: 1, target: 1, items: [], message: "", ok: Bool.True, workspace: empty_workspace, game: idle_game(0) }
        restored = List.fold(Str.split_on(text, "\n"), blank, |acc, line| {
            if acc.ok { apply_step(acc, Str.split_on(line, " ")) } else { acc }
        })
        if restored.ok and legacy_snapshot(restored) == text {
            Ok({ ..restored, workspace: model.workspace, game: model.game })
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

## ---- Banquet Rush -------------------------------------------------------
## Arcade scaling challenge: each round shows an ingredient amount for a
## base serving count and asks for the amount at a new serving count.
## Clear the run's goal rounds to win; 3 wrong tries cost a life, 3 lives
## per run. Rounds escalate from tidy halves to awkward multipliers, and
## `next` after a win or loss starts a harder, longer run.

RoundSpec : { base : U64, target : U64, amount : U64, correct : U64, label : Str }

button_row = "[Challenge] [Hint] [Next] [Help]"
hint_cost : U64
hint_cost = 30

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

max_u64 : U64, U64 -> U64
max_u64 = |a, b| if a > b { a } else { b }

ingredient_label : U64 -> Str
ingredient_label = |index| match index % 10 {
    0 => "cups flour"
    1 => "tbsp sugar"
    2 => "tsp salt"
    3 => "cups milk"
    4 => "g butter"
    5 => "ml cream"
    6 => "cups rice"
    7 => "tbsp cocoa"
    8 => "g cheese"
    _ => "cups oats"
}

## Deterministic round from seed + run + round, so a given seed always
## deals the same banquet and expects can play a run to completion.
## Amounts and the correct answer are thousandths, like the calculator;
## the correct answer rounds exactly the way `scaled` displays it.
round_spec : Game -> RoundSpec
round_spec = |game| {
    seed = if game.seed == 0 { 11 } else { game.seed }
    run = if game.run == 0 { 1 } else { game.run }
    round_no = if game.round == 0 { 1 } else { game.round }
    h1 = seed * 31 + round_no * 17 + run * 13
    h2 = seed * 17 + round_no * 29 + run * 7
    h3 = seed * 13 + round_no * 41 + run * 19
    difficulty = round_no + (run - 1) * 2
    base = if difficulty <= 2 {
        if h1 % 2 == 0 { 2 } else { 4 }
    } else if difficulty <= 5 {
        if h1 % 3 == 0 { 3 } else if h1 % 3 == 1 { 4 } else { 6 }
    } else {
        6 + h1 % 4
    }
    target = if difficulty <= 2 {
        base + 2 + (h2 % 2) * 2
    } else if difficulty <= 5 {
        base + 1 + h2 % 5
    } else {
        base + 2 + h2 % 8
    }
    amount = if difficulty <= 2 {
        500 + (h3 % 5) * 500
    } else if difficulty <= 5 {
        250 + (h3 % 9) * 250
    } else {
        375 + (h3 % 13) * 125
    }
    label = ingredient_label(seed + round_no * 3 + run * 5)
    correct = (amount * target + base / 2) / base
    { base, target, amount, correct, label }
}

## Accepted error: 2% (1% from run 3), with a small absolute floor so
## tiny amounts stay answerable at three decimal places.
tolerance : Game, U64 -> U64
tolerance = |game, correct| {
    pct = if game.run >= 3 { correct / 100 } else { correct * 2 / 100 }
    floor_tol = if game.run >= 3 { 10 } else { 20 }
    max_u64(pct, floor_tol)
}

grade : Game -> Str
grade = |game| {
    if game.score >= game.goal * 85 {
        "S"
    } else if game.score >= game.goal * 68 {
        "A"
    } else if game.score >= game.goal * 48 {
        "B"
    } else {
        "C"
    }
}

start_run : Model, U64 -> Model
start_run = |model, run| {
    seed = if model.game.seed == 0 { 11 } else { model.game.seed }
    goal = 7 + min_u64(run, 3)
    game = {
        active: Bool.True,
        over: Bool.False,
        won: Bool.False,
        seed,
        run,
        round: 1,
        goal,
        lives: 3,
        tries: 3,
        score: 0,
        streak: 0,
        best: 0,
        cleared: 0,
        hint_used: Bool.False,
    }
    { ..model, game, ok: Bool.True, message: "Banquet Rush run ${run.to_str()}! Clear ${goal.to_str()} rounds. Type answer <value> or a bare number." }
}

game_error : Model, Str -> Model
game_error = |model, message| { ..model, ok: Bool.False, message }

correct_answer : Model, RoundSpec -> Model
correct_answer = |model, spec| {
    game = model.game
    tries_left = if game.tries == 0 { 1 } else { game.tries }
    points = 50 + game.round * 5 + game.streak * 5 + (tries_left - 1) * 10
    streak = game.streak + 1
    cleared = game.cleared + 1
    score = game.score + points
    best = max_u64(game.best, streak)
    if cleared >= game.goal {
        finished = { ..game, over: Bool.True, won: Bool.True, score, streak, best, cleared }
        { ..model, game: finished, ok: Bool.True, message: "Correct: ${decimal(spec.correct)} ${spec.label} (+${points.to_str()} pts). Banquet cleared! Final score ${score.to_str()}, grade ${grade(finished)}. Type next for a harder run or quit challenge." }
    } else {
        advanced = { ..game, round: game.round + 1, tries: 3, score, streak, best, cleared, hint_used: Bool.False }
        { ..model, game: advanced, ok: Bool.True, message: "Correct: ${decimal(spec.correct)} ${spec.label} (+${points.to_str()} pts). Round ${advanced.round.to_str()} of ${game.goal.to_str()} next." }
    }
}

wrong_answer : Model, RoundSpec, U64 -> Model
wrong_answer = |model, spec, value| {
    game = model.game
    direction = if value < spec.correct { "Too low." } else { "Too high." }
    tries_left = if game.tries == 0 { 0 } else { game.tries - 1 }
    if tries_left > 0 {
        tries_word = if tries_left == 1 { "try" } else { "tries" }
        { ..model, game: { ..game, tries: tries_left, streak: 0 }, ok: Bool.True, message: "${direction} ${tries_left.to_str()} ${tries_word} left this round." }
    } else {
        lives_left = if game.lives == 0 { 0 } else { game.lives - 1 }
        if lives_left == 0 {
            finished = { ..game, over: Bool.True, won: Bool.False, lives: 0, tries: 0, streak: 0 }
            { ..model, game: finished, ok: Bool.True, message: "${direction} Out of lives - the answer was ${decimal(spec.correct)} ${spec.label}. Final score ${game.score.to_str()}, grade ${grade(finished)}. Type next for a harder run or quit challenge." }
        } else {
            lives_word = if lives_left == 1 { "life" } else { "lives" }
            { ..model, game: { ..game, lives: lives_left, tries: 3, streak: 0 }, ok: Bool.True, message: "${direction} Out of tries - a life is lost! ${lives_left.to_str()} ${lives_word} left. Same order again, 3 fresh tries." }
        }
    }
}

answer_game : Model, Str -> Model
answer_game = |model, text| {
    game = model.game
    if !game.active {
        game_error(model, "No Banquet Rush round in play. Type challenge to start.")
    } else if game.over {
        game_error(model, "That run is over. Type next for a harder run or quit challenge.")
    } else {
        value = Portions.amount(text, 3)
        if value == 0 or value == Portions.invalid {
            game_error(model, "Enter answer <value>, like answer 2.25.")
        } else {
            spec = round_spec(game)
            diff = if value >= spec.correct { value - spec.correct } else { spec.correct - value }
            if diff <= tolerance(game, spec.correct) {
                correct_answer(model, spec)
            } else {
                wrong_answer(model, spec, value)
            }
        }
    }
}

hint_text : RoundSpec -> Str
hint_text = |spec| {
    multiplier = spec.target * 1000 / spec.base
    low = spec.correct * 9 / 10
    high = spec.correct * 11 / 10 + 1
    "multiply by about ${decimal(multiplier)}; the answer is between ${decimal(low)} and ${decimal(high)} ${spec.label}"
}

hint_game : Model -> Model
hint_game = |model| {
    game = model.game
    if !game.active {
        game_error(model, "No Banquet Rush round in play. Type challenge to start.")
    } else if game.over {
        game_error(model, "That run is over. Type next for a harder run or quit challenge.")
    } else if game.hint_used {
        { ..model, ok: Bool.True, message: "Hint (already paid): ${hint_text(round_spec(game))}." }
    } else {
        score = if game.score >= hint_cost { game.score - hint_cost } else { 0 }
        { ..model, game: { ..game, score, hint_used: Bool.True }, ok: Bool.True, message: "Hint (-${hint_cost.to_str()} pts): ${hint_text(round_spec(game))}." }
    }
}

next_game : Model -> Model
next_game = |model| {
    game = model.game
    if game.over or (!game.active and game.run > 0) {
        start_run(model, game.run + 1)
    } else if game.active {
        game_error(model, "Finish this run first - next starts a harder run after a win or loss.")
    } else {
        game_error(model, "No Banquet Rush run yet. Type challenge to start.")
    }
}

quit_game : Model -> Model
quit_game = |model| {
    game = model.game
    if game.active {
        { ..model, game: { ..game, active: Bool.False, over: Bool.False }, ok: Bool.True, message: "Banquet Rush closed at run ${game.run.to_str()}, score ${game.score.to_str()}. Back to the calculator - challenge replays this run, next goes harder." }
    } else {
        game_error(model, "No Banquet Rush run to quit. Type challenge to start.")
    }
}

is_number_word : Str -> Bool
is_number_word = |text| {
    value = Portions.amount(text, 3)
    value != 0 and value != Portions.invalid
}

## Challenge commands are intercepted before workspace/calculator commands.
## Capitalised forms are accepted because the controls deck sends the
## button label text. A bare number only answers while a run is on screen,
## so calculator input is never shadowed.
apply_game : Model, List(Str) -> [Handled(Model), NotGame]
apply_game = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" or cmd == "Challenge" {
        if List.len(words) == 1 {
            run = if model.game.run == 0 { 1 } else { model.game.run }
            Handled(start_run(model, run))
        } else {
            Handled(game_error(model, "Use challenge with no arguments to start Banquet Rush."))
        }
    } else if cmd == "answer" or cmd == "Answer" {
        if List.len(words) == 2 {
            Handled(answer_game(model, Commands.arg(words, 1)))
        } else {
            Handled(game_error(model, "Use answer <value>, like answer 2.25."))
        }
    } else if cmd == "hint" or cmd == "Hint" {
        if List.len(words) == 1 {
            Handled(hint_game(model))
        } else {
            Handled(game_error(model, "Use hint with no arguments."))
        }
    } else if cmd == "next" or cmd == "Next" {
        if List.len(words) == 1 {
            Handled(next_game(model))
        } else {
            Handled(game_error(model, "Use next with no arguments."))
        }
    } else if cmd == "quit" or cmd == "Quit" {
        if List.len(words) == 1 or (List.len(words) == 2 and Commands.arg(words, 1) == "challenge") {
            Handled(quit_game(model))
        } else {
            Handled(game_error(model, "Use quit challenge to return to the calculator."))
        }
    } else if cmd == "Help" {
        Handled({ ..model, ok: Bool.True, message: "${help} ${workspace_help}" })
    } else if model.game.active and List.len(words) == 1 and is_number_word(cmd) {
        Handled(answer_game(model, cmd))
    } else {
        NotGame
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    game = model.game
    spec = round_spec(game)
    header = "Banquet Rush run ${game.run.to_str()} - round ${game.round.to_str()}/${game.goal.to_str()}"
    score_line = "Score ${game.score.to_str()}  Lives ${game.lives.to_str()}  Streak ${game.streak.to_str()}  Tries ${game.tries.to_str()}"
    if game.over {
        result = if game.won { "Banquet cleared!" } else { "Banquet lost." }
        [
            header,
            score_line,
            "${result} Final score ${game.score.to_str()}, grade ${grade(game)}.",
            "Cleared ${game.cleared.to_str()}/${game.goal.to_str()} rounds. Best streak ${game.best.to_str()}.",
            "Type next for a harder run, or quit challenge.",
            button_row,
        ]
    } else {
        s_threshold = game.goal * 85
        order = [
            header,
            score_line,
            "Goal: clear ${game.goal.to_str()} rounds. Grade S at ${s_threshold.to_str()}+ pts.",
            "For ${spec.base.to_str()} servings: ${decimal(spec.amount)} ${spec.label}.",
            "Scale for ${spec.target.to_str()} servings. Answer <value> (${spec.label}).",
        ]
        danger = if game.lives == 1 and game.tries == 1 {
            ["DANGER: last life and last try!"]
        } else if game.lives == 1 {
            ["DANGER: last life!"]
        } else if game.tries == 1 {
            ["DANGER: last try this round!"]
        } else {
            []
        }
        List.concat(List.concat(order, danger), [button_row])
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

## Challenge state rides in one additive `game1 ...` line ahead of the
## unchanged calculator snapshot (legacy or `ws1`). With no challenge
## state the snapshot is byte-identical to before, and legacy snapshots
## restore exactly as they always did.
bool_num : Bool -> U64
bool_num = |flag| if flag { 1 } else { 0 }

game_snapshot_line : Game -> Str
game_snapshot_line = |game| {
    active = bool_num(game.active)
    over = bool_num(game.over)
    won = bool_num(game.won)
    hint_used = bool_num(game.hint_used)
    "game1 ${active.to_str()} ${over.to_str()} ${won.to_str()} ${game.seed.to_str()} ${game.run.to_str()} ${game.round.to_str()} ${game.goal.to_str()} ${game.lives.to_str()} ${game.tries.to_str()} ${game.score.to_str()} ${game.streak.to_str()} ${game.best.to_str()} ${game.cleared.to_str()} ${hint_used.to_str()}"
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
    base_snapshot = if is_legacy_ws_ok(model) {
        legacy
    } else {
        encode_ws_snapshot(legacy, model.workspace)
    }
    if model.game == idle_game(0) {
        base_snapshot
    } else {
        "${game_snapshot_line(model.game)}\n${base_snapshot}"
    }
}

game_num : List(Str), U64 -> U64
game_num = |words, index| Portions.amount(Commands.arg(words, index), 0)

parse_game_line : Str -> Try(Game, [BadSnapshot])
parse_game_line = |line| {
    words = Str.split_on(line, " ")
    active = game_num(words, 1)
    over = game_num(words, 2)
    won = game_num(words, 3)
    seed = game_num(words, 4)
    run = game_num(words, 5)
    round_no = game_num(words, 6)
    goal = game_num(words, 7)
    lives = game_num(words, 8)
    tries = game_num(words, 9)
    score = game_num(words, 10)
    streak = game_num(words, 11)
    best = game_num(words, 12)
    cleared = game_num(words, 13)
    hint_used = game_num(words, 14)
    if List.len(words) != 15 or Commands.arg(words, 0) != "game1" or !List.all(words, |word| word != "") or active > 1 or over > 1 or won > 1 or hint_used > 1 or seed > 996 or run > 999 or round_no > 99 or goal > 99 or lives > 9 or tries > 9 or score > 999999 or streak > 99 or best > 99 or cleared > 99 or (over == 1 and active == 0) or (active == 1 and (run == 0 or goal == 0 or round_no == 0 or round_no > goal)) or (active == 1 and over == 0 and (lives == 0 or tries == 0)) {
        Err(BadSnapshot)
    } else {
        Ok({
            active: active == 1,
            over: over == 1,
            won: won == 1,
            seed,
            run,
            round: round_no,
            goal,
            lives,
            tries,
            score,
            streak,
            best,
            cleared,
            hint_used: hint_used == 1,
        })
    }
}

restore_plain : Str -> Try(Model, [BadSnapshot])
restore_plain = |text| {
    if Str.starts_with(text, "ws1\n") {
        decode_ws_snapshot(text)
    } else if List.len(Str.to_utf8(text)) > 4096 or !Str.starts_with(text, "servings ") {
        Err(BadSnapshot)
    } else {
        restored = List.fold(Str.split_on(text, "\n"), init(0), |acc, line| {
            if acc.ok { update(acc, 1, line) } else { acc }
        })
        if restored.ok and legacy_snapshot(restored) == text { Ok(restored) } else { Err(BadSnapshot) }
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "game1 ") {
        parts = Str.split_on(text, "\n")
        match List.first(parts) {
            Ok(first_line) => match parse_game_line(first_line) {
                Ok(game) => match restore_plain(Str.join_with(List.drop_first(parts, 1), "\n")) {
                    Ok(base_model) => { ..base_model, game }
                    Err(_) => init(0)
                }
                Err(_) => init(0)
            }
            Err(_) => init(0)
        }
    } else {
        match restore_plain(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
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

## Oracle helpers for Banquet Rush: answer the dealt round correctly using
## the same rounding formula as the calculator, or miss it with a bare
## number far outside tolerance.
play_correct : Model -> Model
play_correct = |model| {
    spec = round_spec(model.game)
    correct = (spec.amount * spec.target + spec.base / 2) / spec.base
    update(model, 1, "answer ${decimal(correct)}")
}

play_wrong : Model -> Model
play_wrong = |model| update(model, 1, "9999")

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

## Banquet Rush oracles: win path, button row, live score/goal in view.
expect {
    start = update(init(0), 1, "challenge")
    r1 = play_correct(start)
    r2 = play_correct(r1)
    r3 = play_correct(r2)
    r4 = play_correct(r3)
    r5 = play_correct(r4)
    r6 = play_correct(r5)
    r7 = play_correct(r6)
    r8 = play_correct(r7)
    start.ok and start.game.active and start.game.run == 1 and start.game.goal == 8 and
        start.game.lives == 3 and start.game.tries == 3 and
        Str.contains(view(start), "[Challenge] [Hint] [Next] [Help]") and
        Str.contains(view(start), "Score 0") and Str.contains(view(start), "round 1/8") and
        r1.game.cleared == 1 and r1.game.round == 2 and r1.game.streak == 1 and
        r8.game.over and r8.game.won and r8.game.cleared == 8 and r8.game.best == 8 and
        grade(r8.game) == "S" and Str.contains(view(r8), "Banquet cleared!")
}

## Banquet Rush: bare numbers answer, tolerance accepts near misses, and a
## wrong answer costs a try and the streak but not a life.
expect {
    start = update(init(0), 1, "challenge")
    spec = round_spec(start.game)
    bare = update(start, 1, decimal(spec.correct))
    near = update(start, 1, "answer ${decimal(spec.correct + 10)}")
    wrong = play_wrong(bare)
    bare.game.cleared == 1 and near.game.cleared == 1 and
        wrong.ok and wrong.game.tries == 2 and wrong.game.lives == 3 and
        wrong.game.streak == 0 and wrong.game.round == 2
}

## Banquet Rush lose path: 3 tries per life, DANGER on the last life/try.
expect {
    start = update(init(0), 1, "challenge")
    w1 = play_wrong(start)
    w2 = play_wrong(w1)
    w3 = play_wrong(w2)
    w4 = play_wrong(w3)
    w5 = play_wrong(w4)
    w6 = play_wrong(w5)
    w7 = play_wrong(w6)
    w8 = play_wrong(w7)
    w9 = play_wrong(w8)
    w3.game.lives == 2 and w3.game.tries == 3 and w3.game.round == 1 and
        w6.game.lives == 1 and Str.contains(view(w6), "DANGER: last life!") and
        w8.game.tries == 1 and Str.contains(view(w8), "DANGER: last life and last try!") and
        w9.game.over and !w9.game.won and w9.game.lives == 0 and
        Str.contains(view(w9), "Banquet lost.")
}

## Banquet Rush hint: costs 30 once per round, floors at zero, re-shows free.
expect {
    start = update(init(0), 1, "challenge")
    broke = update(start, 1, "hint")
    r1 = play_correct(start)
    hinted = update(r1, 1, "hint")
    again = update(hinted, 1, "hint")
    broke.game.score == 0 and broke.game.hint_used and
        Str.contains(broke.message, "between") and
        hinted.game.score == r1.game.score - 30 and
        again.game.score == hinted.game.score and
        Str.contains(again.message, "already paid")
}

## Banquet Rush: next after a win or loss starts a harder, longer run;
## next mid-run and answer with no run are refused.
expect {
    start = update(init(0), 1, "challenge")
    mid = update(start, 1, "next")
    r1 = play_correct(start)
    r2 = play_correct(r1)
    r3 = play_correct(r2)
    r4 = play_correct(r3)
    r5 = play_correct(r4)
    r6 = play_correct(r5)
    r7 = play_correct(r6)
    r8 = play_correct(r7)
    harder = update(r8, 1, "next")
    w1 = play_wrong(start)
    w2 = play_wrong(w1)
    w3 = play_wrong(w2)
    w4 = play_wrong(w3)
    w5 = play_wrong(w4)
    w6 = play_wrong(w5)
    w7 = play_wrong(w6)
    w8 = play_wrong(w7)
    w9 = play_wrong(w8)
    retry = update(w9, 1, "next")
    !mid.ok and mid.game.run == 1 and
        harder.game.active and !harder.game.over and harder.game.run == 2 and
        harder.game.goal == 9 and harder.game.round == 1 and harder.game.score == 0 and
        harder.game.lives == 3 and retry.game.run == 2 and retry.game.goal == 9 and
        !update(init(0), 1, "answer 2.25").ok
}

## Banquet Rush snapshots: legacy snapshots restore untouched, and a run
## round-trips through the additive game1 line with the recipe intact.
expect {
    legacy = restore_body("servings 4 6\nscale 4 6 1.5 cups flour")
    recipe = example(init(0))
    start = update(recipe, 1, "challenge")
    r1 = play_correct(start)
    restored = restore_body(snapshot_body(r1))
    !legacy.game.active and lines(legacy) == ["For 6 servings", "2.25 cups flour"] and
        snapshot_body(legacy) == "servings 4 6\nscale 4 6 1.5 cups flour" and
        Str.starts_with(snapshot_body(r1), "game1 ") and
        restored.game == r1.game and lines(restored) == lines(r1) and
        lines(update(restored, 1, "quit challenge")) == ["For 6 servings", "2.25 cups flour"]
}

## Calculator still works during and after a challenge, and quitting
## returns to the recipe view without losing the run level.
expect {
    start = update(example(init(0)), 1, "challenge")
    scaled_run = update(start, 1, "scale 4 6 2 eggs")
    quit = update(scaled_run, 1, "quit challenge")
    resized = update(quit, 1, "servings 4 8")
    bare = update(quit, 1, "5")
    scaled_run.ok and scaled_run.game.active and
        !quit.game.active and quit.game.run == 1 and
        lines(quit) == ["For 6 servings", "2.25 cups flour", "3 eggs"] and
        lines(resized) == ["For 8 servings", "3 cups flour", "4 eggs"] and
        !bare.ok and lines(bare) == lines(quit)
}

## Banquet Rush is deterministic per seed, and button labels are accepted.
expect {
    a = update(init(42), 1, "Challenge")
    b = update(init(42), 1, "challenge")
    hinted = update(a, 1, "Hint")
    a.game == b.game and round_spec(a.game) == round_spec(b.game) and
        hinted.game.hint_used and
        snapshot_body(a) == snapshot_body(b) and restore_body(snapshot_body(a)).game == a.game
}
