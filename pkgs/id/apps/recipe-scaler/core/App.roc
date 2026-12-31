import lib.RocNum
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    data = panel(model)
    # Render the controls inside the document. Records stay calculator-only.
    Panel.with_help({ ..data, lines: List.append(data.lines, buttons_line(model)) }, "Try an example")
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
    "${body}\n${buttons_line(model)}"
}

records : Model -> Str
records = |model| Panel.records(panel(model))

## Commands are case-insensitive (button labels, text box, and terminal all
## drive the same words); only the command word is folded, never ingredient
## labels or preset names.
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

## A fresh seed for a replayed run, so quitting/resetting and restarting the
## same run level never re-deals memorised answers.
advance_seed : U64 -> U64
advance_seed = |seed| {
    base = if seed == 0 or seed > 996 { 11 } else { seed }
    ((base + 136) % 996) + 1
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(raw, " "), |word| word != "")
    first = lower_ascii(Commands.arg(words, 0))
    if (first == "reset" or first == "help" or first == "example") and List.len(words) != 1 {
        ## Extra words must never wipe or trigger anything: `reset now`
        ## is an error, not a reset.
        { ..model, ok: Bool.False, message: "Use ${first} with no arguments." }
    } else if first == "reset" and List.len(words) == 1 {
        seed = if model.game.run > 0 { advance_seed(model.game.seed) } else { model.game.seed }
        ## Reset never launders quit debt, and resetting mid-run prices
        ## the re-deal exactly like quitting does.
        debt = RocNum.min_u64(model.game.debt + (if model.game.active and !model.game.over { quit_penalty } else { 0 }), debt_cap)
        fresh = init(seed)
        { ..fresh, game: { ..fresh.game, debt } }
    } else if first == "example" and List.len(words) == 1 and model.game.active and !model.game.over {
        { ..model, ok: Bool.False, message: "Calculator paused during Banquet Rush - answer, hint, or quit challenge first." }
    } else if first == "help" and List.len(words) == 1 and Commands.arg(words, 0) != "help" {
        { ..model, ok: Bool.True, message: "${help} ${workspace_help}" }
    } else if first == "example" and List.len(words) == 1 and Commands.arg(words, 0) != "example" {
        example(model)
    } else {
        Commands.dispatch(model, raw, 160, "${help} ${workspace_help}", { reset: init, example, apply: run_words })
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_game(model, words) {
    Handled(next) => next
    NotGame => {
        if model.game.active and !model.game.over {
            ## The calculator/workspace would compute or reveal the exact
            ## round answer (scale, export, history, undo), so they pause
            ## until the run ends or is quit.
            { ..model, ok: Bool.False, message: "Calculator paused during Banquet Rush - answer, hint, or quit challenge first." }
        } else {
            match apply_workspace(model, words) {
                Handled(next) => next
                NotWorkspace => apply(model, words)
            }
        }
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
    debt : U64,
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
help = "Use scale 4 6 1.5 cups flour to add or replace an ingredient. Use servings 4 8 to rescale everything or remove cups flour to delete that ingredient. Type challenge for Banquet Rush: answer <value> (or a bare number), hint (costs points, more on later runs), next (harder after a win, easier after a loss), quit challenge (quitting mid-run adds score debt). Calculator pauses mid-run."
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
    debt: 0,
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
    command = lower_ascii(Commands.arg(words, 0))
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
    cmd = lower_ascii(Commands.arg(words, 0))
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
        sub = lower_ascii(Commands.arg(words, 1))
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
        } else if List.len(words) == 2 and lower_ascii(Commands.arg(words, 1)) == "clear" {
            next_ws = Workspace.clear_history(model.workspace)
            Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "History cleared." })
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use history or history clear." })
        }
    } else if cmd == "pin" {
        slot = lower_ascii(Commands.arg(words, 1))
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
        fmt = lower_ascii(Commands.arg(words, 1))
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
## `next` after a win starts a harder, longer run; after a loss it
## eases one level instead of ratcheting difficulty upward forever.

RoundSpec : { base : U64, target : U64, amount : U64, correct : U64, label : Str }

## Hints get pricier on later runs, where rounds pay more.
hint_cost_for_run : U64 -> U64
hint_cost_for_run = |run| RocNum.min_u64(30 + (if run == 0 { 0 } else { run - 1 }) * 15, 90)

## Quitting (or resetting) mid-run re-deals fresh orders, so it is priced:
## each abandonment adds score debt, paid out of the next run's earnings
## before any points bank. Debt survives quit/reset/restore and is capped,
## so seed-shopping for easy orders costs more grade than it can buy.
quit_penalty : U64
quit_penalty = 30

debt_cap : U64
debt_cap = 120

## Four answer choices for the dealt round: the correct value plus three
## decoys 7-16% away (always outside the answer tolerance, whose absolute
## floor is small), one decoy omitted and the correct slot shuffled by a
## seed/run/round hash so its position is not memorisable. The same round
## always deals the same choices, including after a life is lost.
choice_values : Game, RoundSpec -> List(U64)
choice_values = |game, spec| {
    decoys_all = [spec.correct * 86 / 100, spec.correct * 93 / 100, spec.correct * 107 / 100, spec.correct * 116 / 100]
    hash = game.seed * 131 + game.run * 17 + game.round * 29
    omit = hash % 4
    decoys = List.concat(List.take_first(decoys_all, omit), List.drop_first(decoys_all, omit + 1))
    pos = (hash / 4) % 4
    List.concat(List.concat(List.take_first(decoys, pos), [spec.correct]), List.drop_first(decoys, pos))
}

## Declared controls-deck row: every label shown is a verbatim command
## valid in the current state. Mid-run the answer choices are literal
## `Answer <value>` commands, so a run can be won or lost button-only;
## Hint appears only once paid for or affordable, Next only after a
## finished run, Quit always reachable while a run is on screen.
## A run counts as finished while its result is on screen and after it is
## closed with quit (including legacy snapshots where quit cleared `over`
## but kept `won`/zero lives), so closing a finished run never destroys
## the earned `next`.
run_finished : Game -> Bool
run_finished = |game| game.over or (!game.active and game.run > 0 and (game.won or game.lives == 0))

buttons_line : Model -> Str
buttons_line = |model| {
    game = model.game
    if !game.active and run_finished(game) {
        "Buttons: [Next] [Challenge] [Example] [Help]"
    } else if !game.active {
        "Buttons: [Challenge] [Example] [Help]"
    } else if game.over {
        "Buttons: [Next] [Challenge] [Quit] [Help]"
    } else {
        spec = round_spec(game)
        choices = Str.join_with(List.map(choice_values(game, spec), |value| "[Answer ${decimal(value)}]"), " ")
        hint_part = if game.hint_used or game.score >= hint_cost_for_run(game.run) { "[Hint] " } else { "" }
        "Buttons: ${choices} ${hint_part}[Quit] [Help]"
    }
}

## Escalation past the goal/tolerance plateau: fewer tries from run 4,
## fewer lives from run 6.
tries_for_run : U64 -> U64
tries_for_run = |run| if run >= 4 { 2 } else { 3 }

lives_for_run : U64 -> U64
lives_for_run = |run| if run >= 6 { 2 } else { 3 }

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
    h1 = (seed * 73 + round_no * 149 + run * 271) % 997
    h2 = (seed * 191 + round_no * 83 + run * 337) % 991
    h3 = (seed * 307 + round_no * 59 + run * 179) % 983
    difficulty = round_no + (run - 1) * 2
    base = if difficulty <= 2 {
        if h1 % 2 == 0 { 2 } else { 4 }
    } else if difficulty <= 5 {
        if h1 % 3 == 0 { 3 } else if h1 % 3 == 1 { 4 } else { 6 }
    } else if difficulty <= 10 {
        6 + h1 % 4
    } else if difficulty <= 16 {
        7 + h1 % 6
    } else {
        9 + h1 % 8
    }
    target = if difficulty <= 2 {
        base + 2 + (h2 % 2) * 2
    } else if difficulty <= 5 {
        base + 1 + h2 % 5
    } else if difficulty <= 10 {
        base + 2 + h2 % 8
    } else if difficulty <= 16 {
        base + 3 + h2 % 11
    } else {
        base + 4 + h2 % 17
    }
    amount = if difficulty <= 2 {
        500 + (h3 % 5) * 500
    } else if difficulty <= 5 {
        250 + (h3 % 9) * 250
    } else if difficulty <= 10 {
        375 + (h3 % 13) * 125
    } else if difficulty <= 16 {
        125 + (h3 % 17) * 125
    } else {
        175 + (h3 % 29) * 75
    }
    label = ingredient_label(seed + round_no * 3 + run * 5)
    correct = (amount * target + base / 2) / base
    { base, target, amount, correct, label }
}

## Accepted error: 2% (1% from run 3, 0.5% from run 7), with a small
## absolute floor so tiny amounts stay answerable at three decimal
## places. The floor stays well under the 7% nearest answer-choice
## decoy, so a decoy is never accidentally within tolerance.
tolerance : Game, U64 -> U64
tolerance = |game, correct| {
    pct = if game.run >= 7 { correct / 200 } else if game.run >= 3 { correct / 100 } else { correct * 2 / 100 }
    floor_tol = if game.run >= 7 { 3 } else if game.run >= 3 { 4 } else { 5 }
    RocNum.max_u64(pct, floor_tol)
}

## S needs a near-perfect run (first-try answers, streak kept, few
## hints); winning sloppily slides through A/B/C/D as hints, debt, and
## burned tries eat the score, and a lost run is an F no matter how many
## points the cleared rounds banked.
grade : Game -> Str
grade = |game| {
    raw = if game.score >= game.goal * 100 {
        "S"
    } else if game.score >= game.goal * 80 {
        "A"
    } else if game.score >= game.goal * 60 {
        "B"
    } else if game.score >= game.goal * 45 {
        "C"
    } else if game.score >= game.goal * 30 {
        "D"
    } else {
        "F"
    }
    if run_finished(game) and !game.won { "F" } else { raw }
}

## Exact score bounds for the cleared rounds: every correct answer pays
## at least 50 + round*5 and at most that plus full streak and try
## bonuses; hints are the only deduction, at most one per round and
## never in round 1 (score starts at 0). Snapshot validation uses these
## so forged scores - and a free hint - cannot restore; its paid-hint
## allowance uses the old flat 30 so first-pass `game1` lines written
## before hint costs scaled with the run still restore exactly.
max_cleared_score : Game -> U64
max_cleared_score = |game| game.cleared * 45 + 5 * game.cleared * (game.cleared + 1) + game.cleared * (tries_for_run(game.run) - 1) * 10

min_cleared_score : Game -> U64
min_cleared_score = |game| {
    base_min = game.cleared * 50 + 5 * game.cleared * (game.cleared + 1) / 2
    cleared_hints = if game.cleared == 0 { 0 } else { game.cleared - 1 }
    current_hint = if game.hint_used and !game.won { 1 } else { 0 }
    ## Points may also have gone to paying quit debt (at most the cap,
    ## less whatever debt still remains); that only ever lowers a score,
    ## so the allowance cannot forge an advantage.
    debt_allowance = if game.debt >= debt_cap { 0 } else { debt_cap - game.debt }
    allowance = (cleared_hints + current_hint) * hint_cost_for_run(game.run) + debt_allowance
    if base_min > allowance { base_min - allowance } else { 0 }
}

start_run : Model, U64, U64 -> Model
start_run = |model, run, raw_seed| {
    seed = if raw_seed == 0 or raw_seed > 996 { 11 } else { raw_seed }
    ## Cap the run level so a snapshot the game itself wrote always
    ## restores (the parser bounds run at 999); past the cap, winning
    ## replays the top level instead of overflowing the format.
    capped_run = RocNum.min_u64(run, 999)
    goal = 7 + RocNum.min_u64(capped_run, 3)
    game = {
        active: Bool.True,
        over: Bool.False,
        won: Bool.False,
        seed,
        run: capped_run,
        round: 1,
        goal,
        lives: lives_for_run(capped_run),
        tries: tries_for_run(capped_run),
        score: 0,
        streak: 0,
        best: 0,
        cleared: 0,
        hint_used: Bool.False,
        debt: model.game.debt,
    }
    debt_note = if game.debt > 0 { " Quit debt ${game.debt.to_str()} pts is paid from your earnings first." } else { "" }
    { ..model, game, ok: Bool.True, message: "Banquet Rush run ${capped_run.to_str()}! GOAL: clear ${goal.to_str()} rounds with ${game.lives.to_str()} lives, ${game.tries.to_str()} tries each. Type answer <value>, a bare number, or tap an Answer choice.${debt_note}" }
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
    paid = RocNum.min_u64(game.debt, points)
    score = game.score + points - paid
    debt = game.debt - paid
    debt_note = if paid > 0 { " Quit debt paid ${paid.to_str()} pts." } else { "" }
    best = RocNum.max_u64(game.best, streak)
    if cleared >= game.goal {
        finished = { ..game, over: Bool.True, won: Bool.True, score, streak, best, cleared, debt }
        { ..model, game: finished, ok: Bool.True, message: "Correct: ${decimal(spec.correct)} ${spec.label} (+${points.to_str()} pts).${debt_note} Banquet cleared! Final score ${score.to_str()}, grade ${grade(finished)}. Type next for a harder run or quit challenge." }
    } else {
        advanced = { ..game, round: game.round + 1, tries: tries_for_run(game.run), score, streak, best, cleared, hint_used: Bool.False, debt }
        { ..model, game: advanced, ok: Bool.True, message: "Correct: ${decimal(spec.correct)} ${spec.label} (+${points.to_str()} pts, streak ${streak.to_str()}).${debt_note} Round ${advanced.round.to_str()} of ${game.goal.to_str()} next." }
    }
}

wrong_answer : Model, RoundSpec, U64 -> Model
wrong_answer = |model, spec, value| {
    game = model.game
    direction = if value < spec.correct { "Too low." } else { "Too high." }
    diff = if value >= spec.correct { value - spec.correct } else { spec.correct - value }
    close = if diff <= tolerance(game, spec.correct) * 3 { " Close!" } else { "" }
    ## Picking a wrong menu choice burns an extra try: eliminating the
    ## four choices by tapping would otherwise clear every round inside
    ## one life. A typed miss that is not a menu value costs one try.
    decoy = List.any(choice_values(game, spec), |choice| choice == value)
    burn = if decoy { 2 } else { 1 }
    extra_note = if decoy { " Wrong menu pick costs an extra try." } else { "" }
    tries_left = if game.tries > burn { game.tries - burn } else { 0 }
    if tries_left > 0 {
        tries_word = if tries_left == 1 { "try" } else { "tries" }
        { ..model, game: { ..game, tries: tries_left, streak: 0 }, ok: Bool.True, message: "${direction}${close}${extra_note} ${tries_left.to_str()} ${tries_word} left this round." }
    } else {
        lives_left = if game.lives == 0 { 0 } else { game.lives - 1 }
        if lives_left == 0 {
            finished = { ..game, over: Bool.True, won: Bool.False, lives: 0, tries: 0, streak: 0 }
            { ..model, game: finished, ok: Bool.True, message: "${direction}${extra_note} Out of lives - the answer was ${decimal(spec.correct)} ${spec.label}. Final score ${game.score.to_str()}, grade ${grade(finished)}. Type next for an easier run or quit challenge." }
        } else {
            lives_word = if lives_left == 1 { "life" } else { "lives" }
            { ..model, game: { ..game, lives: lives_left, tries: tries_for_run(game.run), streak: 0 }, ok: Bool.True, message: "${direction}${close}${extra_note} Out of tries - a life is lost! ${lives_left.to_str()} ${lives_word} left. Same order again, ${tries_for_run(game.run).to_str()} fresh tries." }
        }
    }
}

answer_game : Model, Str -> Model
answer_game = |model, text| {
    game = model.game
    if !game.active and run_finished(game) {
        game_error(model, "That run is finished. Type next to continue or challenge to retry it.")
    } else if !game.active {
        game_error(model, "No Banquet Rush round in play. Type challenge to start.")
    } else if game.over {
        game_error(model, "That run is over. Type next to continue or quit challenge.")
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
    ## One decimal place only: a three-decimal multiplier times the shown
    ## amount lands inside tolerance, which would make the hint the exact
    ## answer instead of arithmetic help.
    multiplier = ((spec.target * 10 + spec.base / 2) / spec.base) * 100
    low = spec.correct * 9 / 10
    high = spec.correct * 11 / 10 + 1
    "multiply by about ${decimal(multiplier)}; the answer is between ${decimal(low)} and ${decimal(high)} ${spec.label}"
}

hint_game : Model -> Model
hint_game = |model| {
    game = model.game
    cost = hint_cost_for_run(game.run)
    if !game.active and run_finished(game) {
        game_error(model, "That run is finished. Type next to continue or challenge to retry it.")
    } else if !game.active {
        game_error(model, "No Banquet Rush round in play. Type challenge to start.")
    } else if game.over {
        game_error(model, "That run is over. Type next to continue or quit challenge.")
    } else if game.hint_used {
        { ..model, ok: Bool.True, message: "Hint (already paid): ${hint_text(round_spec(game))}." }
    } else if game.score < cost {
        game_error(model, "Hint costs ${cost.to_str()} pts - earn points first (score ${game.score.to_str()}).")
    } else {
        score = game.score - cost
        { ..model, game: { ..game, score, hint_used: Bool.True }, ok: Bool.True, message: "Hint (-${cost.to_str()} pts): ${hint_text(round_spec(game))}." }
    }
}

next_game : Model -> Model
next_game = |model| {
    game = model.game
    if run_finished(game) {
        ## Winning earns a harder run; losing eases one level (floor run
        ## 1) instead of ratcheting a struggling player into tighter
        ## tolerance forever. Either way it deals fresh orders rather
        ## than reusing the finished run's seed, and closing a finished
        ## run with quit does not forfeit it.
        next_run = if game.won { game.run + 1 } else if game.run > 1 { game.run - 1 } else { 1 }
        start_run(model, next_run, advance_seed(game.seed))
    } else if game.active {
        game_error(model, "Finish this run first - next continues after a win or loss.")
    } else if game.run > 0 {
        game_error(model, "That run was quit, not finished - challenge replays it; next unlocks after a win or loss.")
    } else {
        game_error(model, "No Banquet Rush run yet. Type challenge to start.")
    }
}

quit_game : Model -> Model
quit_game = |model| {
    game = model.game
    if game.active and game.over {
        { ..model, game: { ..game, active: Bool.False }, ok: Bool.True, message: "Banquet Rush closed at run ${game.run.to_str()}, score ${game.score.to_str()}. Back to the calculator - next continues from the finished run, challenge retries it with fresh orders." }
    } else if game.active {
        debt = RocNum.min_u64(game.debt + quit_penalty, debt_cap)
        { ..model, game: { ..game, active: Bool.False, debt }, ok: Bool.True, message: "Banquet Rush quit mid-run at run ${game.run.to_str()}, score ${game.score.to_str()}: +${quit_penalty.to_str()} quit debt (now ${debt.to_str()} pts, paid from the next run's earnings). Back to the calculator - challenge replays this run with fresh orders." }
    } else if run_finished(game) {
        game_error(model, "That run is already closed. Type next to continue or challenge to retry it.")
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
## Matching is case-insensitive (button labels send `Challenge`, the text
## box and terminal may send any case), with a few aliases. A bare number
## only answers while a run is on screen, so calculator input is never
## shadowed. `challenge` mid-run is refused: restarting would wipe a
## losing run and re-deal memorised answers; quit first, and the replay
## gets a fresh seed.
apply_game : Model, List(Str) -> [Handled(Model), NotGame]
apply_game = |model, words| {
    cmd = lower_ascii(Commands.arg(words, 0))
    if cmd == "challenge" or cmd == "play" or cmd == "start" or cmd == "rush" {
        if List.len(words) != 1 {
            Handled(game_error(model, "Use challenge with no arguments to start Banquet Rush."))
        } else if model.game.active and !model.game.over {
            Handled(game_error(model, "Banquet Rush run ${model.game.run.to_str()} is already in play - finish it or quit challenge first."))
        } else if model.game.run == 0 {
            Handled(start_run(model, 1, model.game.seed))
        } else {
            Handled(start_run(model, model.game.run, advance_seed(model.game.seed)))
        }
    } else if cmd == "answer" or cmd == "guess" {
        if List.len(words) == 2 {
            Handled(answer_game(model, Commands.arg(words, 1)))
        } else {
            Handled(game_error(model, "Use answer <value> with no unit, like answer 2.25."))
        }
    } else if cmd == "hint" or cmd == "clue" {
        if List.len(words) == 1 {
            Handled(hint_game(model))
        } else {
            Handled(game_error(model, "Use hint with no arguments."))
        }
    } else if cmd == "next" or cmd == "harder" {
        if List.len(words) == 1 {
            Handled(next_game(model))
        } else {
            Handled(game_error(model, "Use next with no arguments."))
        }
    } else if cmd == "quit" or cmd == "exit" or cmd == "leave" {
        if List.len(words) == 1 or (List.len(words) == 2 and lower_ascii(Commands.arg(words, 1)) == "challenge") {
            Handled(quit_game(model))
        } else {
            Handled(game_error(model, "Use quit challenge to return to the calculator."))
        }
    } else if cmd == "help" {
        if List.len(words) == 1 {
            Handled({ ..model, ok: Bool.True, message: "${help} ${workspace_help}" })
        } else {
            Handled(game_error(model, "Use help with no arguments."))
        }
    } else if cmd == "example" {
        if List.len(words) != 1 {
            Handled(game_error(model, "Use example with no arguments."))
        } else if model.game.active and !model.game.over {
            Handled(game_error(model, "Calculator paused during Banquet Rush - answer, hint, or quit challenge first."))
        } else {
            Handled(example(model))
        }
    } else if model.game.active and List.len(words) == 1 and is_number_word(cmd) {
        Handled(answer_game(model, cmd))
    } else if model.game.active and !model.game.over and List.len(words) == 1 and cmd != "presets" and cmd != "history" and cmd != "compare" and cmd != "undo" and cmd != "redo" {
        ## Invalid bare input (0, -5, a typo) gets game feedback, not silence.
        Handled(game_error(model, "Use answer <value> (like answer 2.25), hint, or quit challenge."))
    } else {
        NotGame
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    game = model.game
    spec = round_spec(game)
    header = "Banquet Rush run ${game.run.to_str()} - round ${game.round.to_str()}/${game.goal.to_str()}"
    debt_part = if game.debt > 0 { "  Debt ${game.debt.to_str()}" } else { "" }
    score_line = "Score ${game.score.to_str()}  Lives ${game.lives.to_str()}  Streak ${game.streak.to_str()}  Tries ${game.tries.to_str()}${debt_part}"
    if game.over {
        result = if game.won { "Banquet cleared!" } else { "Banquet lost." }
        [
            header,
            score_line,
            "${result} Final score ${game.score.to_str()}, grade ${grade(game)}.",
            "Cleared ${game.cleared.to_str()}/${game.goal.to_str()} rounds. Best streak ${game.best.to_str()}.",
            if game.won { "Type next for a harder run, challenge to retry this run, or quit challenge." } else { "Type next for an easier run, challenge to retry this run, or quit challenge." },
        ]
    } else {
        s_threshold = game.goal * 100
        max_so_far = max_cleared_score(game)
        pace = if game.cleared == 0 {
            "ungraded"
        } else if game.score * 100 >= max_so_far * 90 {
            "S"
        } else if game.score * 100 >= max_so_far * 75 {
            "A"
        } else if game.score * 100 >= max_so_far * 55 {
            "B"
        } else if game.score * 100 >= max_so_far * 35 {
            "C"
        } else if game.score * 100 >= max_so_far * 15 {
            "D"
        } else {
            "F"
        }
        hint_line = if game.hint_used {
            "Hint paid for this round."
        } else if game.score >= hint_cost_for_run(game.run) {
            "Hint available for ${hint_cost_for_run(game.run).to_str()} pts."
        } else {
            "Hint unlocks at ${hint_cost_for_run(game.run).to_str()} pts."
        }
        order = [
            header,
            score_line,
            "GOAL: clear ${game.goal.to_str()} rounds. Grade S at ${s_threshold.to_str()}+ pts, pace grade ${pace}.",
            "For ${spec.base.to_str()} servings: ${decimal(spec.amount)} ${spec.label}.",
            "Scale for ${spec.target.to_str()} servings. Answer <value> (${spec.label}).",
            hint_line,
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
        List.concat(order, danger)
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
    base_line = "game1 ${active.to_str()} ${over.to_str()} ${won.to_str()} ${game.seed.to_str()} ${game.run.to_str()} ${game.round.to_str()} ${game.goal.to_str()} ${game.lives.to_str()} ${game.tries.to_str()} ${game.score.to_str()} ${game.streak.to_str()} ${game.best.to_str()} ${game.cleared.to_str()} ${hint_used.to_str()}"
    ## Debt rides as one additive trailing word, present only when owed,
    ## so debt-free snapshots stay byte-identical to the first pass.
    if game.debt == 0 { base_line } else { "${base_line} ${game.debt.to_str()}" }
}

snapshot : Model -> Str
snapshot = |model| {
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

## Only states a real run can reach restore: goal must match the run level,
## cleared/round/lives/tries must agree with the phase, and score/streak/
## best cannot exceed what the cleared rounds could have earned. This
## rejects forged lines (9 lives, a huge score with nothing cleared, a win
## that cleared nothing) while every snapshot the game itself wrote -
## including first-pass `game1` lines - still restores exactly.
game_state_ok : Game -> Bool
game_state_ok = |game| {
    if game.run == 0 {
        !game.active and !game.over and !game.won and game.round == 0 and game.goal == 0 and
            game.lives == 0 and game.tries == 0 and game.score == 0 and game.streak == 0 and
            game.best == 0 and game.cleared == 0 and !game.hint_used and game.debt <= debt_cap
    } else {
        common = game.seed >= 1 and game.seed <= 996 and
            game.goal == 7 + RocNum.min_u64(game.run, 3) and
            game.round >= 1 and game.round <= game.goal and
            game.cleared <= game.goal and
            game.lives <= lives_for_run(game.run) and game.tries <= tries_for_run(game.run) and
            game.streak <= game.cleared and game.best <= game.cleared and game.best >= game.streak and
            (!game.hint_used or game.cleared >= 1) and game.debt <= debt_cap and
            game.score >= min_cleared_score(game) and
            game.score + (if game.hint_used { 30 } else { 0 }) <= max_cleared_score(game)
        phase = if game.active and !game.over {
            !game.won and game.cleared + 1 == game.round and game.lives >= 1 and game.tries >= 1
        } else if game.active and game.won {
            game.over and game.cleared == game.goal and game.round == game.goal and game.lives >= 1 and game.tries >= 1
        } else if game.active {
            game.over and game.cleared + 1 == game.round and game.lives == 0 and game.tries == 0
        } else if game.won {
            ## Closed after a win: `over` stays set now, but legacy lines
            ## written when quit cleared it restore too.
            game.cleared == game.goal and game.round == game.goal and game.lives >= 1 and game.tries >= 1
        } else {
            ## Closed mid-run (lives left, never `over` - a forged closed
            ## line must not unlock `next`) or closed after a loss.
            game.cleared + 1 == game.round and
                ((game.lives >= 1 and game.tries >= 1 and !game.over) or (game.lives == 0 and game.tries == 0))
        }
        common and phase
    }
}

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
    debt = if List.len(words) == 16 { game_num(words, 15) } else { 0 }
    game = {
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
        debt,
    }
    if (List.len(words) != 15 and List.len(words) != 16) or debt > debt_cap or Commands.arg(words, 0) != "game1" or !List.all(words, |word| word != "") or active > 1 or over > 1 or won > 1 or hint_used > 1 or seed > 996 or run > 999 or round_no > 99 or goal > 99 or lives > 9 or tries > 9 or score > 999999 or streak > 99 or best > 99 or cleared > 99 or game_snapshot_line(game) != line or !game_state_ok(game) {
        Err(BadSnapshot)
    } else {
        Ok(game)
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

restore : Str -> Model
restore = |text| {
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

## Button-only oracles: press the literal `Answer <value>` label from
## the Buttons row - the correct choice, or a decoy choice.
play_choice_correct : Model -> Model
play_choice_correct = |model| update(model, 1, "Answer ${decimal(round_spec(model.game).correct)}")

play_choice_wrong : Model -> Model
play_choice_wrong = |model| {
    spec = round_spec(model.game)
    decoy = match List.first(List.keep_if(choice_values(model.game, spec), |value| value != spec.correct)) {
        Ok(value) => value
        Err(_) => 9999000
    }
    update(model, 1, "Answer ${decimal(decoy)}")
}

choice_button_shown : Model -> Bool
choice_button_shown = |model| Str.contains(view(model), "[Answer ${decimal(round_spec(model.game).correct)}]")

## Oracles: proportional quantities and stability after save and rescale.
expect lines(example(init(0))) == ["For 6 servings", "2.25 cups flour"]
expect lines(update(init(0), 1, "scale 3 1 1 cup milk")) == ["For 1 serving", "about 0.333 cup milk"]
expect lines(update(init(0), 1, "scale 10 1 0.001 g salt")) == ["For 1 serving", "<0.001 g salt"]
expect !update(init(0), 1, "scale 0 1 5 g salt").ok
expect !update(init(0), 1, "scale 3 1 0 g salt").ok
expect {
    recipe = update(example(init(0)), 1, "scale 4 6 2 eggs")
    restored = restore(snapshot(recipe))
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
    snapshot(update(counts, 1, "example")) == snapshot(counts) and
        snapshot(shown) == snapshot(recipe) and lines(shown) == ["For 3 servings", "6 eggs"]
}

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "servings 4 6\nscale 4 6 1.5 cups flour"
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
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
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
        choice_button_shown(start) and Str.contains(view(start), "[Quit] [Help]") and
        !Str.contains(view(start), "[Hint]") and
        Str.contains(view(start), "GOAL: clear 8 rounds") and
        Str.contains(view(r1), "[Hint] [Quit] [Help]") and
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

## Banquet Rush hint: never free - refused below 30 pts, then costs 30
## once per round and re-shows free.
expect {
    start = update(init(0), 1, "challenge")
    broke = update(start, 1, "hint")
    r1 = play_correct(start)
    hinted = update(r1, 1, "hint")
    again = update(hinted, 1, "hint")
    !broke.ok and broke.game.score == 0 and !broke.game.hint_used and
        Str.contains(broke.message, "earn points first") and
        Str.contains(hinted.message, "between") and
        hinted.game.score == r1.game.score - 30 and
        again.game.score == hinted.game.score and
        Str.contains(again.message, "already paid")
}

## Banquet Rush: next after a win starts a harder, longer run and after
## a loss eases back to run 1; next mid-run and answer with no run are
## refused.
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
        harder.game.lives == 3 and retry.game.run == 1 and retry.game.goal == 8 and
        !update(init(0), 1, "answer 2.25").ok
}

## Banquet Rush snapshots: legacy snapshots restore untouched, and a run
## round-trips through the additive game1 line with the recipe intact.
expect {
    legacy = restore("servings 4 6\nscale 4 6 1.5 cups flour")
    recipe = example(init(0))
    start = update(recipe, 1, "challenge")
    r1 = play_correct(start)
    restored = restore(snapshot(r1))
    !legacy.game.active and lines(legacy) == ["For 6 servings", "2.25 cups flour"] and
        snapshot(legacy) == "servings 4 6\nscale 4 6 1.5 cups flour" and
        Str.starts_with(snapshot(r1), "game1 ") and
        restored.game == r1.game and lines(restored) == lines(r1) and
        lines(update(restored, 1, "quit challenge")) == ["For 6 servings", "2.25 cups flour"]
}

## Calculator/workspace pause during a run (they would reveal the exact
## answer), and quitting returns to the untouched recipe view.
expect {
    start = update(example(init(0)), 1, "challenge")
    scaled_run = update(start, 1, "scale 4 6 2 eggs")
    exported = update(start, 1, "export json")
    undone = update(start, 1, "undo")
    sampled = update(start, 1, "example")
    quit = update(scaled_run, 1, "quit challenge")
    resized = update(quit, 1, "servings 4 8")
    bare = update(quit, 1, "5")
    !scaled_run.ok and scaled_run.game.active and
        !exported.ok and !undone.ok and !sampled.ok and
        Str.contains(scaled_run.message, "Calculator paused") and
        !quit.game.active and quit.game.run == 1 and
        lines(quit) == ["For 6 servings", "2.25 cups flour"] and
        lines(resized) == ["For 8 servings", "3 cups flour"] and
        !bare.ok and lines(bare) == lines(quit)
}

## Banquet Rush is deterministic per seed, and button labels are accepted.
expect {
    a = update(init(42), 1, "Challenge")
    b = update(init(42), 1, "challenge")
    hinted = update(play_correct(a), 1, "Hint")
    a.game == b.game and round_spec(a.game) == round_spec(b.game) and
        hinted.game.hint_used and
        snapshot(a) == snapshot(b) and restore(snapshot(a)).game == a.game
}

## Commands are case-insensitive everywhere, and extra words after
## reset/help are errors that change nothing (never a wipe).
expect {
    start = update(init(42), 1, "CHALLENGE")
    r1 = play_correct(start)
    hinted = update(r1, 1, "Hint")
    quit = update(hinted, 1, "QUIT Challenge")
    recipe = example(init(0))
    reset_extra = update(recipe, 1, "reset now")
    help_extra = update(recipe, 1, "help please")
    scaled_case = update(init(0), 1, "SCALE 4 6 1.5 cups flour")
    start.game.active and hinted.game.hint_used and !quit.game.active and
        !reset_extra.ok and lines(reset_extra) == lines(recipe) and
        !help_extra.ok and lines(help_extra) == lines(recipe) and
        lines(scaled_case) == ["For 6 servings", "2.25 cups flour"]
}

## Challenge mid-run cannot wipe a losing run; quitting and replaying the
## same run level re-deals with a fresh seed, not memorised answers.
expect {
    start = update(init(42), 1, "challenge")
    mid = update(start, 1, "challenge")
    r1 = play_correct(start)
    quit = update(r1, 1, "quit challenge")
    retry = update(quit, 1, "challenge")
    !mid.ok and mid.game == start.game and
        retry.game.active and retry.game.run == 1 and retry.game.score == 0 and
        retry.game.seed != start.game.seed and
        round_spec(retry.game) != round_spec(start.game)
}

## Forged game1 lines (impossible lives/score/win, non-canonical numbers)
## restore to a fresh model; a reachable mid-run line restores exactly.
expect {
    forged_lives = restore("game1 1 0 0 11 1 1 8 9 9 0 0 0 0 0\nservings 1 1")
    forged_score = restore("game1 1 0 0 11 1 1 8 3 3 999999 0 0 0 0\nservings 1 1")
    forged_win = restore("game1 1 1 1 11 1 8 8 3 3 0 0 0 0 0\nservings 1 1")
    padded = restore("game1 01 0 0 11 1 1 8 3 3 0 0 0 0 0\nservings 1 1")
    valid = restore("game1 1 0 0 11 1 2 8 3 3 75 1 1 1 0\nservings 1 1")
    !forged_lives.game.active and !forged_score.game.active and
        !forged_win.game.active and !padded.game.active and
        valid.game.active and valid.game.round == 2 and valid.game.score == 75
}

## Buttons row is state-valid, and escalation continues past run 3:
## 2 tries from run 4, 2 lives from run 6, pricier hints, tighter
## tolerance from run 7. Next is earned by finishing a run (restored
## wins stand in for played ones), never by quitting, and it re-seeds.
expect {
    won3 = restore("game1 1 1 1 11 3 10 10 3 3 900 2 5 10 0\nservings 1 1")
    run4 = update(won3, 1, "next")
    won5 = restore("game1 1 1 1 11 5 10 10 3 2 900 2 5 10 0\nservings 1 1")
    run6 = update(won5, 1, "next")
    start = update(init(0), 1, "challenge")
    quit_next = update(update(start, 1, "quit challenge"), 1, "next")
    deep = restore("game1 1 0 0 11 6 4 10 2 2 200 3 3 3 0\nservings 1 1")
    hinted = update(deep, 1, "hint")
    w1 = play_wrong(start)
    w2 = play_wrong(w1)
    w3 = play_wrong(w2)
    w4 = play_wrong(w3)
    w5 = play_wrong(w4)
    w6 = play_wrong(w5)
    w7 = play_wrong(w6)
    w8 = play_wrong(w7)
    w9 = play_wrong(w8)
    Str.contains(view(init(0)), "Buttons: [Challenge] [Example] [Help]") and
        run4.game.run == 4 and run4.game.tries == 2 and run4.game.lives == 3 and
        run4.game.seed != 11 and
        run6.game.run == 6 and run6.game.tries == 2 and run6.game.lives == 2 and
        !quit_next.ok and !quit_next.game.active and quit_next.game.run == 1 and
        hinted.game.score == 110 and Str.contains(hinted.message, "-90 pts") and
        tolerance({ ..start.game, run: 7 }, 10000) == 50 and
        tolerance(start.game, 10000) == 200 and
        Str.contains(view(w9), "Buttons: [Next] [Challenge] [Quit] [Help]") and
        !Str.contains(view(w9), "[Hint]")
}

## The seed actually deals the banquet: neighbouring seeds differ.
expect {
    a = update(init(42), 1, "challenge")
    b = update(init(43), 1, "challenge")
    round_spec(a.game) != round_spec(b.game)
}

## Button-only win: every round's correct choice is a literal Buttons
## label, and pressing only those labels clears the run.
expect {
    start = update(init(0), 1, "challenge")
    r1 = play_choice_correct(start)
    r2 = play_choice_correct(r1)
    r3 = play_choice_correct(r2)
    r4 = play_choice_correct(r3)
    r5 = play_choice_correct(r4)
    r6 = play_choice_correct(r5)
    r7 = play_choice_correct(r6)
    r8 = play_choice_correct(r7)
    choice_button_shown(start) and choice_button_shown(r1) and
        choice_button_shown(r2) and choice_button_shown(r3) and
        choice_button_shown(r4) and choice_button_shown(r5) and
        choice_button_shown(r6) and choice_button_shown(r7) and
        r8.game.over and r8.game.won and r8.game.cleared == 8 and
        Str.contains(view(r8), "Buttons: [Next] [Challenge] [Quit] [Help]")
}

## Button-only loss: a wrong menu pick burns an extra try, so tapping
## decoys costs a life every two presses and loses in six.
expect {
    start = update(init(0), 1, "challenge")
    w1 = play_choice_wrong(start)
    w2 = play_choice_wrong(w1)
    w3 = play_choice_wrong(w2)
    w4 = play_choice_wrong(w3)
    w5 = play_choice_wrong(w4)
    w6 = play_choice_wrong(w5)
    w1.game.tries == 1 and w1.game.lives == 3 and
        Str.contains(w1.message, "extra try") and
        w2.game.lives == 2 and w2.game.tries == 3 and w2.game.round == 1 and
        w4.game.lives == 1 and
        w6.game.over and !w6.game.won and w6.game.lives == 0 and
        Str.contains(view(w6), "Banquet lost.")
}

## Tightened snapshot validation: a free hint, run-6 extra life, a score
## one point above the exact maximum, and a cheap forged win all reject;
## a paid-hint state restores. Grades: a high-scoring loss is an F and
## a sloppy win is A, not S.
expect {
    forged_hint = restore("game1 1 0 0 11 1 1 8 3 3 0 0 0 0 1\nservings 1 1")
    forged_life = restore("game1 1 0 0 11 6 1 10 3 2 0 0 0 0 0\nservings 1 1")
    forged_score = restore("game1 1 0 0 11 1 2 8 3 3 76 1 1 1 0\nservings 1 1")
    forged_win = restore("game1 1 1 1 11 1 8 8 3 3 100 0 8 8 0\nservings 1 1")
    paid_hint = restore("game1 1 0 0 11 1 2 8 3 3 45 1 1 1 1\nservings 1 1")
    lost = restore("game1 1 1 0 11 1 8 8 0 0 735 0 7 7 0\nservings 1 1")
    sloppy_win = restore("game1 1 1 1 11 1 8 8 3 3 670 8 8 8 0\nservings 1 1")
    !forged_hint.game.active and !forged_life.game.active and
        !forged_score.game.active and !forged_win.game.active and
        paid_hint.game.active and paid_hint.game.hint_used and
        paid_hint.game.score == 45 and
        grade(lost.game) == "F" and grade(sloppy_win.game) == "A"
}

## Quit debt prices seed-shopping: quitting mid-run adds debt that the
## replay pays from its earnings, repeat quits stack it, reset cannot
## launder it, and it round-trips through the additive snapshot word
## while debt-free lines stay in the legacy 15-word form.
expect {
    start = update(init(0), 1, "challenge")
    r1 = play_correct(start)
    quit = update(r1, 1, "quit challenge")
    retry = update(quit, 1, "challenge")
    quit_again = update(retry, 1, "quit challenge")
    repaid = play_correct(retry)
    reset_path = update(update(quit, 1, "reset"), 1, "challenge")
    reset_repaid = play_correct(reset_path)
    quit.game.debt == 30 and !quit.game.active and
        restore(snapshot(quit)).game == quit.game and
        Str.contains(snapshot(quit), " 30\nservings") and
        retry.game.debt == 30 and retry.game.score == 0 and
        quit_again.game.debt == 60 and
        repaid.game.score == 45 and repaid.game.debt == 0 and
        reset_path.game.run == 1 and reset_path.game.debt == 30 and
        reset_repaid.game.score == 45 and reset_repaid.game.debt == 0
}

## Closing a finished run keeps the earned next (win escalates, loss
## eases one level), legacy closed-after-win lines still unlock it, and
## a forged closed-mid-run line claiming `over` cannot.
expect {
    won = restore("game1 1 1 1 11 3 10 10 3 3 900 2 5 10 0\nservings 1 1")
    closed = update(won, 1, "quit challenge")
    harder = update(closed, 1, "next")
    lost3 = restore("game1 1 1 0 11 3 1 10 0 0 0 0 0 0 0\nservings 1 1")
    eased = update(lost3, 1, "next")
    legacy_closed = restore("game1 0 0 1 11 1 8 8 3 3 670 8 8 8 0\nservings 1 1")
    legacy_next = update(legacy_closed, 1, "next")
    forged = restore("game1 0 1 0 11 1 2 8 3 3 75 1 1 1 0\nservings 1 1")
    !closed.game.active and closed.game.over and closed.game.won and
        Str.contains(view(closed), "Buttons: [Next] [Challenge] [Example] [Help]") and
        harder.game.run == 4 and harder.game.active and
        eased.game.run == 2 and eased.game.goal == 9 and
        legacy_next.game.run == 2 and
        forged.game.run == 0 and !forged.game.active
}

## The run level caps at 999 so its own snapshot restores, a debt-and-
## hint-eaten win grades D, the hint multiplier is too coarse to be the
## answer, junk mid-run errors with zero state change, and forged debt
## above the cap rejects.
expect {
    capped = restore("game1 1 1 1 11 999 10 10 2 2 900 2 5 10 0\nservings 1 1")
    top = update(capped, 1, "next")
    d_win = restore("game1 1 1 1 11 1 8 8 3 3 300 0 8 8 0\nservings 1 1")
    start = update(init(0), 1, "challenge")
    junk_answer = update(start, 1, "answer 1 2")
    junk_words = update(start, 1, "xyz abc")
    junk_word = update(start, 1, "frobnicate")
    forged_debt = restore("game1 1 0 0 11 1 1 8 3 3 0 0 0 0 0 121\nservings 1 1")
    top.game.run == 999 and top.game.active and
        restore(snapshot(top)).game == top.game and
        grade(d_win.game) == "D" and
        Str.contains(hint_text({ base: 6, target: 7, amount: 1000, correct: 1167, label: "cups flour" }), "multiply by about 1.2;") and
        !junk_answer.ok and junk_answer.game == start.game and
        !junk_words.ok and junk_words.game == start.game and
        !junk_word.ok and junk_word.game == start.game and
        forged_debt.game.run == 0
}
