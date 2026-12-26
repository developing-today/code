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
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

## Only buttons that work in the current state are declared, as the
## exact lowercase command tokens verbatim, pipe-separated (e.g.
## "save 150.00" is typed exactly so); no bracketed/capitalised dead
## labels. Idle workspace undo is not declared: with no history it
## is a no-op.
button_row : Model -> Str
button_row = |model| {
    if model.game_status == 1 {
        undo = if model.game_has_prev { "undo | " } else { "" }
        hint = if hint_available(model) { "hint | " } else { "" }
        "Buttons: save ${decimal(model.game_income)} | ${hint}${undo}status | restart | help"
    } else if model.game_status == 2 {
        "Buttons: next | status | help"
    } else if model.game_status == 3 {
        "Buttons: restart | status | help"
    } else {
        "Buttons: challenge | example | help"
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${button_row(model)}"

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        body = Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
        "${body}\n${button_row(model)}"
    } else {
        "${Panel.text(panel(model))}\n${button_row(model)}"
    }
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    ## Intercept reset before dispatch: the dispatch reset callback
    ## receives no model, so it cannot enforce the mid-challenge
    ## lock or preserve the host seed (see run_words).
    words = List.keep_if(Str.split_on(raw, " "), |word| !Str.is_empty(word))
    if List.len(words) == 1 and Commands.arg(canonical_words(words), 0) == "reset" {
        run_words(model, words)
    } else {
        Commands.dispatch(model, raw, 160, "Enter 0 if you are starting from scratch. Use whole weeks and omit currency signs. ${help} Game: challenge, save <amount>, hint (-50 pts, max 3/level), undo, next, restart (live restart after a month forfeits: score halved, hints carried; a loss retry is eased +1 month), status. Calculator/workspace locked while playing. ${workspace_help}", { reset: init, example, apply: run_words })
    }
}

## A verb glued to its argument ("save150") gets pointed feedback
## instead of falling through to the calculator's generic help.
decomposed : Str -> Str
decomposed = |word| {
    if Str.starts_with(word, "save") or Str.starts_with(word, "Save") or Str.starts_with(word, "SAVE") {
        "Use save <amount> with a space, e.g. save 100. Month not used."
    } else if Str.starts_with(word, "challenge") or Str.starts_with(word, "Challenge") or Str.starts_with(word, "CHALLENGE") {
        "Type challenge on its own to start."
    } else if Str.starts_with(word, "hint") or Str.starts_with(word, "Hint") or Str.starts_with(word, "HINT") {
        "Type hint on its own."
    } else if Str.starts_with(word, "next") or Str.starts_with(word, "Next") or Str.starts_with(word, "NEXT") {
        "Type next on its own after a win."
    } else if Str.starts_with(word, "restart") or Str.starts_with(word, "Restart") or Str.starts_with(word, "RESTART") {
        "Type restart on its own to retry."
    } else if Str.starts_with(word, "plan") or Str.starts_with(word, "Plan") or Str.starts_with(word, "PLAN") {
        "Use plan <goal> <saved> <weeks> with spaces, e.g. plan 500 125 8."
    } else if Str.starts_with(word, "undo") or Str.starts_with(word, "Undo") or Str.starts_with(word, "UNDO") {
        "Type undo on its own."
    } else if Str.starts_with(word, "status") or Str.starts_with(word, "Status") or Str.starts_with(word, "STATUS") {
        "Type status on its own."
    } else if Str.starts_with(word, "help") or Str.starts_with(word, "Help") or Str.starts_with(word, "HELP") {
        "Type help on its own."
    } else if Str.starts_with(word, "example") or Str.starts_with(word, "Example") or Str.starts_with(word, "EXAMPLE") {
        "Type example on its own."
    } else if Str.starts_with(word, "reset") or Str.starts_with(word, "Reset") or Str.starts_with(word, "RESET") {
        "Type reset on its own."
    } else {
        ""
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    canon = canonical_words(words)
    first = Commands.arg(canon, 0)
    glued = if first == "save" or first == "challenge" or first == "hint" or first == "next" or first == "restart" or first == "plan" or first == "undo" or first == "status" or first == "help" or first == "example" or first == "reset" {
        ""
    } else {
        decomposed(Commands.arg(words, 0))
    }
    if glued != "" {
        { ..model, ok: Bool.False, message: glued }
    } else if first == "help" or first == "reset" or first == "example" {
        if List.len(canon) != 1 {
            { ..model, ok: Bool.False, message: "Type ${first} on its own." }
        } else if first == "help" {
            { ..model, ok: Bool.True, message: "${help} Game: challenge, save <amount>, hint (-50 pts, max 3/level), undo, next, restart (live restart after a month forfeits: score halved, hints carried; a loss retry is eased +1 month), status. Calculator/workspace locked while playing. ${workspace_help}" }
        } else if first == "reset" and model.game_level != 0 {
            ## No mid-round escape: reset must not refund hints, dodge
            ## a loss halving, or drop banked points. Abandoning is
            ## challenge new / restart, both priced; see apply_game.
            { ..model, ok: Bool.False, message: "Reset is locked while a challenge is on level ${model.game_level.to_str()} (${game_status_word(model)}); it would refund hints and drop banked points. Use restart or challenge new (both priced), or next after a win. Game unchanged." }
        } else if first == "reset" {
            ## Preserve the host seed: resetting to seed 0 would deal
            ## the canonical, already-memorised board every time.
            init(model.game_seed)
        } else if model.game_status == 1 {
            { ..model, ok: Bool.False, message: "Example is locked during the challenge (calculator oracle). Month not used; your game is unchanged." }
        } else {
            example(model)
        }
    } else if is_game_command(model, canon) {
        apply_game(model, canon)
    } else if model.game_status == 1 and (first == "plan" or first == "preset" or first == "presets" or first == "history" or first == "pin" or first == "compare" or first == "redo" or first == "export") {
        { ..model, ok: Bool.False, message: "Calculator and workspace are locked during the challenge (no oracle mid-round). Month not used; save, hint, undo, restart, or status." }
    } else {
        match apply_workspace(model, canon) {
            Handled(next) => next
            NotWorkspace => apply(model, canon)
        }
    }
}

Model : {
    goal : U64,
    saved : U64,
    weeks : U64,
    game_level : U64,
    game_target : U64,
    game_balance : U64,
    game_month : U64,
    game_deadline : U64,
    game_income : U64,
    game_score : U64,
    game_banked : U64,
    game_status : U64,
    game_hints : U64,
    game_hint_month : U64,
    game_hint_balance : U64,
    game_prev_balance : U64,
    game_prev_month : U64,
    game_prev_score : U64,
    game_prev_status : U64,
    game_prev_hints : U64,
    game_seed : U64,
    game_ease : U64,
    game_has_prev : Bool,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Savings Goal"
app_id = "savings-goal"
help = "Enter your goal, current savings and weeks left. Try plan 500 125 8, or challenge to play."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |seed| {
    goal: 0,
    saved: 0,
    weeks: 0,
    game_level: 0,
    game_target: 0,
    game_balance: 0,
    game_month: 0,
    game_deadline: 0,
    game_income: 0,
    game_score: 0,
    game_banked: 0,
    game_status: 0,
    game_hints: 0,
    game_hint_month: 999,
    game_hint_balance: 0,
    game_prev_balance: 0,
    game_prev_month: 0,
    game_prev_score: 0,
    game_prev_status: 0,
    game_prev_hints: 0,
    ## Normalised so any host seed snapshots/restores (decode caps
    ## the seed) and variant arithmetic can never overflow.
    game_seed: seed % 1000000000,
    game_ease: 0,
    game_has_prev: Bool.False,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
}

example : Model -> Model
example = |model| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Example is locked during the challenge (calculator oracle). Month not used; your game is unchanged." }
    } else {
        apply(model, ["plan", "500", "125", "8"])
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    goal = Portions.amount(Commands.arg(words, 1), 2)
    saved = Portions.amount(Commands.arg(words, 2), 2)
    weeks = Portions.amount(Commands.arg(words, 3), 0)
    if Commands.arg(words, 0) != "plan" {
        { ..model, ok: Bool.False, message: "Unknown command '${Commands.arg(words, 0)}'. ${help} Or type challenge to play." }
    } else if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Use plan <goal> <saved> <weeks>, e.g. plan 500 125 8." }
    } else if goal == 0 or goal == Portions.invalid or saved == Portions.invalid {
        { ..model, ok: Bool.False, message: "Use a positive goal and nonnegative savings, up to $999999.99." }
    } else if weeks < 1 or weeks > 5200 {
        { ..model, ok: Bool.False, message: "Choose 1 to 5200 whole weeks." }
    } else {
        base = {
            ..model,
            goal: goal,
            saved: saved,
            weeks: weeks,
            ok: Bool.True,
            message: "Assumes no interest or fees.",
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

decimal : U64 -> Str
decimal = |cents| {
    whole = cents / 100
    part = cents % 100
    zero = if part < 10 { "0" } else { "" }
    "${whole.to_str()}.${zero}${part.to_str()}"
}

deposit : U64, U64 -> Str
deposit = |weeks, cents| {
    period = if weeks == 1 { "1 week" } else { "${weeks.to_str()} weeks" }
    "$${decimal(cents)} a week for ${period}"
}

lines : Model -> List(Str)
lines = |model| List.concat(game_lines(model), calc_lines(model))

## Each extra penny goes into one of the earliest deposits. This
## reaches the exact amount even when there are more weeks than cents.
calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.weeks == 0 {
        []
    } else if model.game_status == 1 {
        ["Calculator locked during the challenge."]
    } else if model.saved >= model.goal {
        ["Goal reached", "$${decimal(model.saved - model.goal)} above your goal"]
    } else {
        remaining = model.goal - model.saved
        each = remaining / model.weeks
        extra = remaining % model.weeks
        amount = "$${decimal(remaining)} left to save"
        if extra == 0 {
            [amount, deposit(model.weeks, each)]
        } else {
            [amount, deposit(extra, each + 1), "Then ${deposit(model.weeks - extra, each)}"]
        }
    }
}

calc_label : Model -> Str
calc_label = |m| "$${decimal(m.goal)} in ${m.weeks.to_str()}w"

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(calc_lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.weeks == 0 { "" } else { "plan ${decimal(m.goal)} ${decimal(m.saved)} ${m.weeks.to_str()}" }

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ ..model, goal: 0, saved: 0, weeks: 0, message: help, ok: Bool.True })
    } else {
        words = Str.split_on(text, " ")
        goal = Portions.amount(Commands.arg(words, 1), 2)
        saved = Portions.amount(Commands.arg(words, 2), 2)
        weeks = Portions.amount(Commands.arg(words, 3), 0)
        if Commands.arg(words, 0) != "plan" or List.len(words) != 4 or goal == 0 or goal == Portions.invalid or saved == Portions.invalid or weeks < 1 or weeks > 5200 {
            Err(BadState)
        } else {
            Ok({
                ..model,
                goal: goal,
                saved: saved,
                weeks: weeks,
                ok: Bool.True,
                message: "Assumes no interest or fees.",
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

snapshot : Model -> Str
snapshot = |m| {
    legacy = legacy_snapshot(m)
    inner = if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
    if m.game_level == 0 {
        inner
    } else {
        "sg1 ${game_fields(m)}\n${inner}"
    }
}

invalid_snapshot : Model
invalid_snapshot = { ..init(0), ok: Bool.False, message: "That saved state was invalid, so a fresh Savings Goal was started. ${help}" }

restore : Str -> Model
restore = |text| {
    if text == "" {
        init(0)
    } else if Str.starts_with(text, "sg1 ") {
        match decode_game_snapshot(text) {
            Ok(restored) => restored
            Err(_) => invalid_snapshot
        }
    } else if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => invalid_snapshot
        }
    } else if Str.starts_with(text, "plan ") {
        update(init(0), 1, text)
    } else {
        invalid_snapshot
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

## Challenge mode: a seeded-by-level savings race. Each save is one
## month earning 1% interest; every third month an expense shock hits.
## Status: 0 idle, 1 playing, 2 won, 3 lost. All amounts are cents.
## Button labels arrive verbatim ("Challenge", "Save 150", "Help"),
## so capitalized and bracketed forms map to the typed commands.
command_alias : Str -> Str
command_alias = |word| {
    if word == "play" or word == "start" or word == "game" or word == "Challenge" or word == "CHALLENGE" or word == "[Challenge]" or word == "[challenge]" or word == "Play" or word == "Start" or word == "Game" {
        "challenge"
    } else if word == "deposit" or word == "put" or word == "pay" or word == "Save" or word == "SAVE" or word == "[Save" or word == "[save" or word == "Deposit" or word == "Put" or word == "Pay" {
        "save"
    } else if word == "clue" or word == "Hint" or word == "HINT" or word == "[Hint]" or word == "[hint]" or word == "Clue" {
        "hint"
    } else if word == "continue" or word == "advance" or word == "Next" or word == "NEXT" or word == "[Next]" or word == "[next]" or word == "Continue" or word == "Advance" {
        "next"
    } else if word == "retry" or word == "Restart" or word == "RESTART" or word == "[Restart]" or word == "[restart]" or word == "Retry" {
        "restart"
    } else if word == "Undo" or word == "UNDO" or word == "[Undo]" or word == "[undo]" {
        "undo"
    } else if word == "Status" or word == "STATUS" {
        "status"
    } else if word == "Plan" or word == "PLAN" {
        "plan"
    } else if word == "Help" or word == "HELP" or word == "[Help]" or word == "[help]" {
        "help"
    } else if word == "Reset" or word == "RESET" or word == "[Reset]" or word == "[reset]" {
        "reset"
    } else if word == "Example" or word == "EXAMPLE" or word == "[Example]" or word == "[example]" {
        "example"
    } else if word == "Preset" or word == "PRESET" {
        "preset"
    } else if word == "Presets" or word == "PRESETS" {
        "presets"
    } else if word == "History" or word == "HISTORY" {
        "history"
    } else if word == "Pin" or word == "PIN" {
        "pin"
    } else if word == "Compare" or word == "COMPARE" {
        "compare"
    } else if word == "Redo" or word == "REDO" {
        "redo"
    } else if word == "Export" or word == "EXPORT" {
        "export"
    } else {
        word
    }
}

## Known second words are canonicalised too ("challenge NEW",
## "preset SAVE trip", "pin A", "export CSV"); a bracketed button
## amount ("[Save 150.00]") loses its closing bracket. Names and
## amounts otherwise pass through untouched.
second_alias : Str, Str -> Str
second_alias = |first, word| {
    if first == "save" {
        Commands.arg(Str.split_on(word, "]"), 0)
    } else if first == "challenge" and (word == "New" or word == "NEW") {
        "new"
    } else if first == "preset" and (word == "Save" or word == "SAVE") {
        "save"
    } else if first == "preset" and (word == "Load" or word == "LOAD") {
        "load"
    } else if first == "preset" and (word == "Del" or word == "DEL" or word == "delete" or word == "Delete" or word == "DELETE") {
        "del"
    } else if first == "history" and (word == "Clear" or word == "CLEAR") {
        "clear"
    } else if first == "pin" and word == "A" {
        "a"
    } else if first == "pin" and word == "B" {
        "b"
    } else if first == "export" and (word == "Csv" or word == "CSV") {
        "csv"
    } else if first == "export" and (word == "Md" or word == "MD") {
        "md"
    } else if first == "export" and (word == "Json" or word == "JSON") {
        "json"
    } else if first == "export" and (word == "Graph" or word == "GRAPH") {
        "graph"
    } else {
        word
    }
}

canonical_words : List(Str) -> List(Str)
canonical_words = |words| {
    if List.is_empty(words) {
        words
    } else {
        first = command_alias(Commands.arg(words, 0))
        if List.len(words) == 1 {
            [first]
        } else {
            List.concat([first, second_alias(first, Commands.arg(words, 1))], List.drop_first(words, 2))
        }
    }
}

## Undo belongs to the challenge only while a live month can be taken
## back; otherwise it stays workspace undo (a finished game is final).
is_game_command : Model, List(Str) -> Bool
is_game_command = |model, words| {
    first = Commands.arg(words, 0)
    first == "challenge" or first == "save" or first == "hint" or first == "next" or first == "restart" or first == "status" or (first == "undo" and model.game_status == 1)
}

## Escalation: the target grows faster than the cap, so the share of
## the cap a winning month needs rises every level (and stays winnable:
## the shock stops growing at level 5).
level_target : U64 -> U64
level_target = |level| 50000 + level * 10000

level_deadline : U64 -> U64
level_deadline = |level| if level == 1 { 6 } else { 5 }

level_income : U64 -> U64
level_income = |level| 12900 + level * 2100

level_shock : U64 -> U64
level_shock = |level| if level >= 5 { 7000 } else { 2000 + level * 1000 }

## The init seed varies each round (seed 0 is the canonical ladder):
## variant 0..4 shifts target, cap, and shock together, rotating by
## level, and stays winnable because the cap shift outruns the target.
variant_for : U64, U64 -> U64
variant_for = |seed, level| if seed == 0 { 0 } else { ((seed % 5) + ((level - 1) % 5)) % 5 }

target_for : U64, U64 -> U64
target_for = |seed, level| level_target(level) + variant_for(seed, level) * 1000

income_for : U64, U64 -> U64
income_for = |seed, level| level_income(level) + variant_for(seed, level) * 300

shock_for : Model -> U64
shock_for = |model| level_shock(model.game_level) + variant_for(model.game_seed, model.game_level) * 100

total_score : Model -> U64
total_score = |model| model.game_banked + model.game_score

game_error : Model, Str -> Model
game_error = |model, message| { ..model, ok: Bool.False, message: message }

terminal_hint : Model -> Str
terminal_hint = |model| {
    if model.game_status == 2 {
        "Type next for the harder level."
    } else if model.game_status == 3 {
        "Type restart to retry this level."
    } else {
        "Type challenge to start."
    }
}

## Every grade is reachable: S is a month-early, hint-free, uneased
## win (the fastest finish this ladder allows); A/B/C/D step down by
## spare months and hints; a close loss (>=90% of target) is E, else F.
grade : Model -> Str
grade = |model| {
    spare = if model.game_deadline > model.game_month { model.game_deadline - model.game_month } else { 0 }
    if model.game_status == 3 {
        if model.game_balance * 10 >= model.game_target * 9 { "E" } else { "F" }
    } else if spare >= 1 and model.game_hints == 0 and model.game_ease == 0 {
        "S"
    } else if spare >= 1 or model.game_hints == 0 {
        "A"
    } else if model.game_hints <= 1 {
        "B"
    } else if model.game_hints == 2 {
        "C"
    } else {
        "D"
    }
}

## Final balance if `amount` is saved every remaining month, with 1%
## interest and the every-third-month shock applied before judging.
projected : Model, U64, U64, U64 -> U64
projected = |model, balance, month, amount| {
    if month >= model.game_deadline or balance >= model.game_target {
        balance
    } else {
        next_month = month + 1
        grown = balance + amount
        with_interest = grown + grown / 100
        shock = shock_for(model)
        after = if next_month % 3 == 0 {
            if shock > with_interest { 0 } else { with_interest - shock }
        } else {
            with_interest
        }
        if after >= model.game_target or next_month >= model.game_deadline {
            after
        } else {
            projected(model, after, next_month, amount)
        }
    }
}

## Smallest monthly amount that still wins, by binary search over the
## exact simulation (the cap itself when the goal is already doomed).
search_amount : Model, U64, U64, U64, U64 -> U64
search_amount = |model, balance, month, lo, hi| {
    if lo >= hi {
        lo
    } else {
        mid = (lo + hi) / 2
        if projected(model, balance, month, mid) >= model.game_target {
            search_amount(model, balance, month, lo, mid)
        } else {
            search_amount(model, balance, month, mid + 1, hi)
        }
    }
}

hint_amount : Model -> U64
hint_amount = |model| search_amount(model, model.game_balance, model.game_month, 1, model.game_income)

doomed : Model, U64, U64 -> Bool
doomed = |model, balance, month| projected(model, balance, month, model.game_income) < model.game_target

## ease is 1 only on a retry after an actual loss: +1 month, grade
## capped at A. It never stacks and resets on next / challenge new.
start_level : Model, U64, U64, U64, U64 -> Model
start_level = |model, level, banked, score, ease| {
    target = target_for(model.game_seed, level)
    deadline = level_deadline(level) + ease
    income = income_for(model.game_seed, level)
    shock = level_shock(level) + variant_for(model.game_seed, level) * 100
    ease_note = if ease == 1 { " Eased retry: grade capped at A." } else { "" }
    {
        ..model,
        game_level: level,
        game_target: target,
        game_balance: 0,
        game_month: 0,
        game_deadline: deadline,
        game_income: income,
        game_score: score,
        game_banked: banked,
        game_status: 1,
        game_hints: 0,
        game_hint_month: 999,
        game_hint_balance: 0,
        game_prev_balance: 0,
        game_prev_month: 0,
        game_prev_score: score,
        game_prev_status: 1,
        game_prev_hints: 0,
        game_ease: ease,
        game_has_prev: Bool.False,
        ok: Bool.True,
        message: "Level ${level.to_str()}: GOAL save $${decimal(target)} in ${deadline.to_str()} months, up to $${decimal(income)}/month. Interest 1%/month; $${decimal(shock)} shock every 3rd month. Save an amount each month; hint costs 50 pts (max 3/level). Restarting after a month forfeits (score halved, hints carried); losing earns an eased retry (+1 month).${ease_note}",
    }
}

## Qualitative only: the exact winning amount is what a hint sells,
## so the free warning never prints it. DANGER means even saving the
## cap every remaining month (shocks included) cannot reach the goal.
game_warning : Model, U64, U64 -> Str
game_warning = |model, balance, month| {
    months_left = model.game_deadline - month
    if doomed(model, balance, month) and months_left == 1 {
        " DANGER - LAST CHANCE: even the $${decimal(model.game_income)} cap cannot reach the goal now!"
    } else if doomed(model, balance, month) {
        " DANGER: even saving the $${decimal(model.game_income)} cap every month cannot reach the goal!"
    } else if months_left == 1 {
        " LAST CHANCE: one month left to reach $${decimal(model.game_target)}!"
    } else if search_amount(model, balance, month, 1, model.game_income) * 4 > model.game_income * 3 {
        " Danger: tight from here - most of your cap is spoken for."
    } else {
        ""
    }
}

apply_save : Model, List(Str) -> Model
apply_save = |model, words| {
    amount = Portions.amount(Commands.arg(words, 1), 2)
    if model.game_status != 1 {
        game_error(model, "No live challenge to save in. ${terminal_hint(model)} Month not used.")
    } else if List.len(words) != 2 {
        game_error(model, "Use save <amount> only, e.g. save 100. Month not used.")
    } else if amount == 0 or amount == Portions.invalid {
        game_error(model, "Save a positive amount without a currency sign, e.g. save 100. Month not used.")
    } else if amount > model.game_income {
        game_error(model, "Over your $${decimal(model.game_income)} monthly cap. Month not used.")
    } else {
        month = model.game_month + 1
        grown = model.game_balance + amount
        interest = grown / 100
        with_interest = grown + interest
        shock = shock_for(model)
        paid = if month % 3 == 0 {
            if shock > with_interest { with_interest } else { shock }
        } else {
            0
        }
        balance = with_interest - paid
        score = model.game_score + amount / 1000
        shock_note = if paid > 0 { ", shock -$${decimal(paid)}" } else { "" }
        base = {
            ..model,
            game_balance: balance,
            game_month: month,
            game_score: score,
            game_prev_balance: model.game_balance,
            game_prev_month: model.game_month,
            game_prev_score: model.game_score,
            game_prev_status: model.game_status,
            game_prev_hints: model.game_hints,
            game_has_prev: Bool.True,
            ok: Bool.True,
            message: "",
        }
        if balance >= model.game_target {
            bonus = 200 + 75 * (model.game_deadline - month)
            total = model.game_banked + score + bonus
            won = { ..base, game_score: score + bonus, game_status: 2 }
            {
                ..won,
                message: "WIN! Grade ${grade(won)}. Month ${month.to_str()}: $${decimal(balance)} beats $${decimal(model.game_target)} with ${(model.game_deadline - month).to_str()} month(s) to spare${shock_note}. Bonus ${bonus.to_str()} pts, score ${total.to_str()}. Type next.",
            }
        } else if month >= model.game_deadline {
            halved = score / 2
            lost = { ..base, game_score: halved, game_status: 3 }
            {
                ..lost,
                message: "LOSE. Grade ${grade(lost)}. Month ${month.to_str()}: $${decimal(balance)} of $${decimal(model.game_target)} at the deadline${shock_note}. Score halved to ${(model.game_banked + halved).to_str()}; restart keeps that score and eases the retry (+1 month). Type restart to retry.",
            }
        } else {
            {
                ..base,
                message: "Month ${month.to_str()}: saved $${decimal(amount)}, interest $${decimal(interest)}${shock_note}. Balance $${decimal(balance)} of $${decimal(model.game_target)}. Score ${(model.game_banked + score).to_str()}.${game_warning(model, balance, month)}",
            }
        }
    }
}

## A hint button is only declared when a hint would actually sell:
## not when doomed, not at the 3-per-level cap, not when unaffordable
## (repeating an already-paid hint in the same state stays free).
hint_available : Model -> Bool
hint_available = |model| !doomed(model, model.game_balance, model.game_month) and ((model.game_hint_month == model.game_month and model.game_hint_balance == model.game_balance) or (model.game_hints < 3 and model.game_score >= 50))

## Honest cost: exactly 50 pts, at most 3 per level, refused (not
## discounted) when the score cannot cover it, free to repeat in the
## same state, and not sold at all when the goal is already doomed
## (the free DANGER warning says so without exact figures). The
## amount is the smallest monthly saving that actually wins under
## interest and shocks.
apply_hint : Model, List(Str) -> Model
apply_hint = |model, words| {
    months_left = model.game_deadline - model.game_month
    suggested = hint_amount(model)
    projected_balance = projected(model, model.game_balance, model.game_month, suggested)
    if model.game_status != 1 {
        game_error(model, "No live challenge to hint. ${terminal_hint(model)} No points charged.")
    } else if List.len(words) != 1 {
        game_error(model, "Type hint on its own. No points charged.")
    } else if doomed(model, model.game_balance, model.game_month) {
        game_error(model, "Hint not sold: DANGER - even saving the cap every remaining month cannot reach the goal, so an exact amount would not help. No points charged; restart to retry.")
    } else if model.game_hint_month == model.game_month and model.game_hint_balance == model.game_balance {
        {
            ..model,
            ok: Bool.True,
            message: "Hint (already paid this month, no points charged): save $${decimal(suggested)} a month for ${months_left.to_str()} month(s) to reach about $${decimal(projected_balance)}. Score ${total_score(model).to_str()}.",
        }
    } else if model.game_hints >= 3 {
        game_error(model, "Hint limit reached (3 per level). No points charged; save from here, or restart to retry.")
    } else if model.game_score < 50 {
        game_error(model, "A hint costs 50 pts and your score is ${model.game_score.to_str()}. No points charged; save to earn points first.")
    } else {
        score = model.game_score - 50
        {
            ..model,
            game_score: score,
            game_hints: model.game_hints + 1,
            game_hint_month: model.game_month,
            game_hint_balance: model.game_balance,
            ok: Bool.True,
            message: "Hint (-50 pts): save $${decimal(suggested)} a month for ${months_left.to_str()} month(s) to reach about $${decimal(projected_balance)}; that already allows for interest and the every-3rd-month shock. Score ${(model.game_banked + score).to_str()}.",
        }
    }
}

## Undoing a month never refunds hints bought after that month.
apply_game_undo : Model, List(Str) -> Model
apply_game_undo = |model, words| {
    extra_hints = if model.game_hints > model.game_prev_hints { model.game_hints - model.game_prev_hints } else { 0 }
    deduction = extra_hints * 50
    score = if model.game_prev_score > deduction { model.game_prev_score - deduction } else { 0 }
    if List.len(words) != 1 {
        game_error(model, "Type undo on its own.")
    } else if model.game_status != 1 or !model.game_has_prev {
        game_error(model, "Nothing to undo in this challenge. ${terminal_hint(model)}")
    } else {
        {
            ..model,
            game_balance: model.game_prev_balance,
            game_month: model.game_prev_month,
            game_score: score,
            game_status: model.game_prev_status,
            game_has_prev: Bool.False,
            ok: Bool.True,
            message: "Undid month ${model.game_month.to_str()}. Balance $${decimal(model.game_prev_balance)}, score ${(model.game_banked + score).to_str()}.",
        }
    }
}

game_status_reply : Model, List(Str) -> Model
game_status_reply = |model, words| {
    if List.len(words) != 1 {
        game_error(model, "Type status on its own.")
    } else if model.game_level == 0 {
        game_error(model, "No challenge yet. Type challenge to start level 1.")
    } else if model.game_status == 1 {
        { ..model, ok: Bool.True, message: "Level ${model.game_level.to_str()}: $${decimal(model.game_balance)} of $${decimal(model.game_target)}, month ${model.game_month.to_str()}/${model.game_deadline.to_str()}, cap $${decimal(model.game_income)}/month, score ${total_score(model).to_str()}.${game_warning(model, model.game_balance, model.game_month)}" }
    } else {
        { ..model, ok: Bool.True, message: "Level ${model.game_level.to_str()} ${game_status_word(model)}, grade ${grade(model)}: $${decimal(model.game_balance)} of $${decimal(model.game_target)}, month ${model.game_month.to_str()}/${model.game_deadline.to_str()}, score ${total_score(model).to_str()}. ${terminal_hint(model)}" }
    }
}

## Priced abandonment: restarting or abandoning a LIVE round after
## at least one month is a forfeit -- score halved exactly as a loss
## would, so a doomed round cannot dodge the penalty by restarting
## before the deadline. Hints already bought carry into the retry
## (count and grade effect; no free repeat, hint bookkeeping resets),
## and the carried score is capped at 500 minus 50 per carried hint,
## so abandoning a hinted win cannot launder the hint cost either.
## Month 0 with no month played is free to re-deal; a loss restart
## keeps its already-halved score and gains the eased deadline.
retry_score : Model -> U64
retry_score = |model| {
    raw = if model.game_status == 1 and model.game_month > 0 { model.game_score / 2 } else { model.game_score }
    cap = 500 - model.game_hints * 50
    if raw > cap { cap } else { raw }
}

apply_game : Model, List(Str) -> Model
apply_game = |model, words| {
    first = Commands.arg(words, 0)
    if first == "challenge" {
        if List.len(words) == 2 and Commands.arg(words, 1) == "new" {
            score = if model.game_level == 0 { 500 } else { retry_score(model) }
            started = start_level(model, 1, 0, score, 0)
            forfeit = if model.game_status == 1 and model.game_month > 0 { "Forfeit: live round abandoned, score halved. " } else { "" }
            { ..started, game_hints: model.game_hints, message: "${forfeit}Abandoned the old challenge and its banked points; score ${score.to_str()} kept (no hint refund; hints carried). ${started.message}" }
        } else if List.len(words) != 1 {
            game_error(model, "Type challenge on its own, or challenge new to abandon this game and start over.")
        } else if model.game_level != 0 {
            game_error(model, "A challenge is already ${game_status_word(model)} on level ${model.game_level.to_str()} with score ${total_score(model).to_str()}; challenge would drop it. ${terminal_hint(model)} Or type challenge new to abandon it.")
        } else {
            start_level(model, 1, 0, 500, 0)
        }
    } else if first == "restart" {
        if List.len(words) != 1 {
            game_error(model, "Type restart on its own to retry this level.")
        } else if model.game_level == 0 {
            game_error(model, "No challenge to restart. Type challenge to start.")
        } else if model.game_status == 2 {
            game_error(model, "You won level ${model.game_level.to_str()}; restart would drop its ${model.game_score.to_str()} points. Type next to bank them.")
        } else {
            score = retry_score(model)
            ease = if model.game_status == 3 { 1 } else { model.game_ease }
            started = start_level(model, model.game_level, model.game_banked, score, ease)
            note = if model.game_status == 1 and model.game_month > 0 {
                "Forfeit: live round abandoned, score halved to ${score.to_str()} (banked ${model.game_banked.to_str()} kept, hints carried). "
            } else if model.game_status == 3 {
                "Eased retry of level ${model.game_level.to_str()} (+1 month) with score ${score.to_str()} (banked ${model.game_banked.to_str()} kept, hints carried). "
            } else {
                "Retry level ${model.game_level.to_str()} with score ${score.to_str()} (banked ${model.game_banked.to_str()} kept, hints carried). "
            }
            { ..started, game_hints: model.game_hints, message: "${note}${started.message}" }
        }
    } else if first == "next" {
        if List.len(words) != 1 {
            game_error(model, "Type next on its own for the harder level.")
        } else if model.game_status == 3 {
            game_error(model, "Next level unlocks after a WIN; this level was lost. Type restart to retry it.")
        } else if model.game_status != 2 {
            game_error(model, "Next level unlocks after a WIN. ${terminal_hint(model)}")
        } else {
            started = start_level(model, model.game_level + 1, model.game_banked + model.game_score, 500, 0)
            { ..started, message: "Banked ${model.game_score.to_str()} points. ${started.message}" }
        }
    } else if first == "save" {
        apply_save(model, words)
    } else if first == "hint" {
        apply_hint(model, words)
    } else if first == "undo" {
        apply_game_undo(model, words)
    } else {
        game_status_reply(model, words)
    }
}

game_status_word : Model -> Str
game_status_word = |model| {
    if model.game_status == 2 {
        "WON"
    } else if model.game_status == 3 {
        "LOST"
    } else {
        "playing"
    }
}

game_progress_line : Model -> Str
game_progress_line = |model| {
    if model.game_status == 2 {
        "WIN! Grade ${grade(model)}. Type next for level ${(model.game_level + 1).to_str()}; banked score carries."
    } else if model.game_status == 3 {
        "LOSE. Grade ${grade(model)}. Type restart for an eased retry (+1 month) of level ${model.game_level.to_str()}."
    } else {
        months_left = model.game_deadline - model.game_month
        shock_note = if (model.game_month + 1) % 3 == 0 { " Shock hits this month!" } else { " Shocks hit every 3rd month." }
        if doomed(model, model.game_balance, model.game_month) and months_left == 1 {
            "DANGER - LAST CHANCE: even the cap cannot reach the goal!"
        } else if doomed(model, model.game_balance, model.game_month) {
            "DANGER: even saving the cap every month cannot reach the goal!"
        } else if months_left == 1 {
            "LAST CHANCE: one month left to reach the goal!${shock_note}"
        } else if hint_amount(model) * 4 > model.game_income * 3 {
            "Danger: tight - most of your cap is spoken for.${shock_note}"
        } else {
            "GOAL $${decimal(model.game_target)} in ${months_left.to_str()} month(s).${shock_note}"
        }
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_level == 0 {
        []
    } else {
        [
            "Challenge L${model.game_level.to_str()} ${game_status_word(model)}: $${decimal(model.game_balance)} / $${decimal(model.game_target)} by month ${model.game_deadline.to_str()}",
            "Month ${model.game_month.to_str()}/${model.game_deadline.to_str()}  Cap $${decimal(model.game_income)}/mo  Score ${total_score(model).to_str()} (banked ${model.game_banked.to_str()})",
            game_progress_line(model),
        ]
    }
}

game_fields : Model -> Str
game_fields = |m| Str.join_with([
    m.game_level.to_str(),
    m.game_target.to_str(),
    m.game_balance.to_str(),
    m.game_month.to_str(),
    m.game_deadline.to_str(),
    m.game_income.to_str(),
    m.game_score.to_str(),
    m.game_banked.to_str(),
    m.game_status.to_str(),
    m.game_hints.to_str(),
    m.game_prev_balance.to_str(),
    m.game_prev_month.to_str(),
    m.game_prev_score.to_str(),
    m.game_prev_status.to_str(),
    if m.game_has_prev { "1" } else { "0" },
    m.game_hint_month.to_str(),
    m.game_hint_balance.to_str(),
    m.game_prev_hints.to_str(),
    m.game_seed.to_str(),
    m.game_ease.to_str(),
], " ")

restored_game_message : Model -> Str
restored_game_message = |model| {
    if model.game_status == 2 {
        "WIN restored on level ${model.game_level.to_str()}, grade ${grade(model)}. Type next. Score ${total_score(model).to_str()}."
    } else if model.game_status == 3 {
        "LOSE restored on level ${model.game_level.to_str()}, grade ${grade(model)}. Type restart for an eased retry (+1 month). Score ${total_score(model).to_str()}."
    } else {
        "Challenge restored: level ${model.game_level.to_str()}, month ${model.game_month.to_str()}/${model.game_deadline.to_str()}, score ${total_score(model).to_str()}.${game_warning(model, model.game_balance, model.game_month)}"
    }
}

## Forged snapshots are rejected, legacy ones clamped to reachable:
## 16-field (pre-hint), 19-field (pre-seed), and 20-field (pre-ease)
## sg1 headers restore with target/cap/deadline normalised to the
## canonical ladder for their level and hints clamped to the cap;
## 21-field headers must match the ladder for their seed exactly,
## deadline included (+1 only when the additive ease field is 1).
## Every cap below is computed from bounds-checked values only --
## forged fields (including the invalid sentinel) are clamped before
## any arithmetic, so restore can never overflow. Score, banked
## points, and balances are bounded by what play can actually reach
## at that month/status/hint count, so a forged WIN cannot bank
## invented points via next. Hints with hint_month 999 are carried
## hints from a priced restart/abandon: no free repeat is owed.
decode_game_snapshot : Str -> Try(Model, [BadSnapshot])
decode_game_snapshot = |text| {
    parts = Str.split_on(text, "\n")
    head = Commands.arg(parts, 0)
    inner = Str.join_with(List.drop_first(parts, 1), "\n")
    words = Str.split_on(head, " ")
    # Snapshot counters include a normalized seed wider than the calculator's
    # six-digit input limit, so parse header integers as U64s directly.
    num = |i| match U64.from_str(Commands.arg(words, i)) {
        Ok(value) => value
        Err(_) => Portions.invalid
    }
    level = num(1)
    target = num(2)
    balance = num(3)
    month = num(4)
    deadline = num(5)
    income = num(6)
    score = num(7)
    banked = num(8)
    status = num(9)
    hints = num(10)
    prev_balance = num(11)
    prev_month = num(12)
    prev_score = num(13)
    prev_status = num(14)
    has_prev_word = Commands.arg(words, 15)
    has_prev = has_prev_word == "1"
    ## Additive fields: legacy sg1 snapshots end at has_prev, then
    ## hint bookkeeping, then the seed, then ease.
    hint_month = if List.len(words) >= 19 { num(16) } else { 999 }
    hint_balance = if List.len(words) >= 19 { num(17) } else { 0 }
    ## Legacy headers carry no prev_hints: assume 0 so undoing a
    ## restored legacy month can never refund a hint (it may
    ## over-deduct, never under-deduct).
    prev_hints = if List.len(words) >= 19 { num(18) } else { 0 }
    seed = if List.len(words) >= 20 { num(19) } else { 0 }
    ease = if List.len(words) == 21 { num(20) } else { 0 }
    safe_level = if level >= 1 and level <= 10000 { level } else { 1 }
    safe_seed = if seed <= 1000000000 { seed } else { 0 }
    safe_ease = if ease <= 1 { ease } else { 0 }
    canonical_target = target_for(safe_seed, safe_level)
    canonical_income = income_for(safe_seed, safe_level)
    canonical_deadline = level_deadline(safe_level) + safe_ease
    eff_target = if List.len(words) >= 20 { target } else { canonical_target }
    eff_income = if List.len(words) >= 20 { income } else { canonical_income }
    eff_deadline = if List.len(words) >= 20 { deadline } else { canonical_deadline }
    eff_hints = if List.len(words) < 20 and hints > 3 { 3 } else { hints }
    eff_prev_hints = if List.len(words) < 20 and prev_hints > 3 { 3 } else { prev_hints }
    ## Bounds-check BEFORE arithmetic: caps use only these clamped
    ## values, never a raw forged field.
    safe_income = if eff_income <= 100000000 { eff_income } else { 0 }
    safe_deadline = if eff_deadline <= 12 { eff_deadline } else { 0 }
    safe_month = if month <= 12 { month } else { 12 }
    safe_prev_month = if prev_month <= 12 { prev_month } else { 12 }
    safe_hint_month = if hint_month <= 12 { hint_month } else { 0 }
    safe_hints = if eff_hints <= 3 { eff_hints } else { 3 }
    safe_prev_hints = if eff_prev_hints <= 3 { eff_prev_hints } else { 3 }
    spare = if safe_deadline > safe_month { safe_deadline - safe_month } else { 0 }
    points = safe_income / 1000
    ## Reachable score at this month/status: 500 start, at most
    ## points/month saved, win bonus, loss halving, minus 50/hint.
    score_cap = if status == 2 {
        500 + safe_month * points + 200 + 75 * spare - safe_hints * 50
    } else if status == 3 {
        (500 + safe_deadline * points - safe_hints * 50) / 2 + 1
    } else {
        500 + safe_month * points - safe_hints * 50
    }
    prev_score_cap = 500 + safe_prev_month * points - safe_prev_hints * 50
    banked_cap = if safe_level <= 1 { 0 } else { (safe_level - 1) * (1025 + safe_level * 11) }
    ## Balance: at most the cap saved monthly plus 10% interest slack
    ## (shocks only subtract); no free extra month of cap.
    balance_cap = safe_month * safe_income + safe_month * safe_income / 10
    prev_balance_cap = safe_prev_month * safe_income + safe_prev_month * safe_income / 10
    hint_balance_cap = safe_hint_month * safe_income + safe_hint_month * safe_income / 10
    bad_numbers = (List.len(words) != 16 and List.len(words) != 19 and List.len(words) != 20 and List.len(words) != 21) or level == 0 or level > 10000 or level == Portions.invalid or target == 0 or target > 100000000 or target == Portions.invalid or balance > 100000000 or balance == Portions.invalid or month > 12 or month == Portions.invalid or deadline == 0 or deadline > 12 or deadline == Portions.invalid or income == 0 or income > 100000000 or income == Portions.invalid or score > 100000000 or score == Portions.invalid or banked > 100000000 or banked == Portions.invalid or status == 0 or status > 3 or hints > 10000 or hints == Portions.invalid or (List.len(words) >= 20 and hints > 3) or prev_balance > 100000000 or prev_balance == Portions.invalid or prev_month > 12 or prev_month == Portions.invalid or prev_score > 100000000 or prev_score == Portions.invalid or prev_status != 1 or (has_prev_word != "0" and has_prev_word != "1") or hint_balance > 100000000 or hint_balance == Portions.invalid or prev_hints > hints or prev_hints == Portions.invalid or seed > 1000000000 or seed == Portions.invalid or ease > 1 or ease == Portions.invalid or (List.len(words) >= 20 and (target != canonical_target or income != canonical_income or deadline != canonical_deadline)) or score > score_cap or prev_score > prev_score_cap or banked > banked_cap or balance > balance_cap or prev_balance > prev_balance_cap or hint_balance > hint_balance_cap or (hint_month != 999 and hint_month > month) or (List.len(words) >= 19 and ((eff_hints == 0 and hint_month != 999) or (hint_month == 999 and hint_balance != 0)))
    bad_state = month > eff_deadline or prev_month > eff_deadline or (status == 1 and (month >= eff_deadline or balance >= eff_target)) or (status == 2 and (month == 0 or balance < eff_target)) or (status == 3 and (month != eff_deadline or balance >= eff_target)) or (has_prev and safe_prev_month + 1 != month) or (has_prev and prev_balance >= eff_target) or (hint_month != 999 and hint_balance >= eff_target) or (has_prev and List.len(words) >= 19 and safe_hints > safe_prev_hints + 1) or Str.starts_with(inner, "sg1 ")
    if bad_numbers or bad_state {
        Err(BadSnapshot)
    } else {
        base = restore(inner)
        if inner != "" and !base.ok {
            Err(BadSnapshot)
        } else {
            restored = {
                ..base,
                game_level: level,
                game_target: eff_target,
                game_balance: balance,
                game_month: month,
                game_deadline: eff_deadline,
                game_income: eff_income,
                game_score: score,
                game_banked: banked,
                game_status: status,
                game_hints: eff_hints,
                game_hint_month: hint_month,
                game_hint_balance: hint_balance,
                game_prev_balance: prev_balance,
                game_prev_month: prev_month,
                game_prev_score: prev_score,
                game_prev_status: prev_status,
                game_prev_hints: eff_prev_hints,
                game_seed: seed,
                game_ease: safe_ease,
                game_has_prev: has_prev,
                ok: Bool.True,
                message: "",
            }
            Ok({ ..restored, message: restored_game_message(restored) })
        }
    }
}

## Oracles: cents add to target, deadlines include all weeks, round-trip equality.
expect lines(example(init(0))) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"]
expect lines(update(init(0), 1, "plan 10 0 5")) == ["$10.00 left to save", "$2.00 a week for 5 weeks"]
expect lines(update(init(0), 1, "plan 1 0.99 2")) == ["$0.01 left to save", "$0.01 a week for 1 week", "Then $0.00 a week for 1 week"]
expect lines(update(init(0), 1, "plan 10 15 4")) == ["Goal reached", "$5.00 above your goal"]
expect !update(init(0), 1, "plan 0 0 5").ok
expect !update(init(0), 1, "plan 100 0 0").ok
expect !update(init(0), 1, "plan 100 -1 8").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Savings Goal")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "plan 500.00 125.00 8"
expect lines(restore("plan 500.00 125.00 8")) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"]
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save trip")
    m3 = update(m2, 1, "plan 1000 200 10")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load trip")
    m6 = update(m5, 1, "preset del trip")
    m2.ok and m4.ok and Str.contains(m4.message, "trip") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 1000 200 10")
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
    m3 = update(m2, 1, "plan 1000 200 10")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "$375.00 left to save") and Str.contains(cmp.message, "$800.00 left to save")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 1000 200 10")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save trip")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:savings-goal:preset:trip\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save trip")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "plan 1000 200 10")
    m5 = update(m4, 1, "pin b")
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}

## Challenge oracles: hand-traced win (shock $30 in months 3 and 6, 1%
## interest), loss, escalation, honest hint, aliases, undo, danger,
## snapshots, and state-valid buttons sent verbatim.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "save 150")
    m5 = update(m4, 1, "save 150")
    m6 = update(m5, 1, "save 150")
    m1.game_target == 60000 and m1.game_deadline == 6 and m1.game_income == 15000 and
        m4.game_balance == 42905 and m6.game_status == 2 and m6.game_month == 5 and
        m6.game_balance == 74218 and m6.game_score == 850 and Str.contains(m6.message, "WIN! Grade S") and
        Str.contains(view(m6), "Buttons: next | status | help") and !update(m6, 1, "restart").ok and
        !update(m6, 1, "challenge").ok and update(m6, 1, "challenge").game_score == 850
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "save 150")
    m5 = update(m4, 1, "save 150")
    m6 = update(m5, 1, "save 150")
    m7 = update(m6, 1, "next")
    n1 = update(m7, 1, "save 171")
    n2 = update(n1, 1, "save 171")
    n3 = update(n2, 1, "save 171")
    n4 = update(n3, 1, "save 171")
    n5 = update(n4, 1, "save 171")
    n6 = update(n5, 1, "next")
    m7.game_level == 2 and m7.game_target == 70000 and m7.game_deadline == 5 and
        m7.game_income == 17100 and m7.game_banked == 850 and m7.game_score == 500 and
        m7.game_balance == 0 and m7.game_status == 1 and Str.contains(view(m7), "Score 1350") and
        n5.game_status == 2 and n5.game_balance == 84017 and Str.contains(n5.message, "WIN! Grade A") and
        n6.game_level == 3 and n6.game_target == 80000 and n6.game_deadline == 5 and
        n6.game_income == 19200 and n6.game_banked == 1635 and n6.game_score == 500
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 10")
    m3 = update(m2, 1, "save 10")
    m4 = update(m3, 1, "save 10")
    m5 = update(m4, 1, "save 10")
    m6 = update(m5, 1, "save 10")
    doomed_hint = update(m6, 1, "hint")
    m7 = update(m6, 1, "save 10")
    m8 = update(m7, 1, "restart")
    m7.game_status == 3 and m7.game_month == 6 and m7.game_balance == 120 and
        m7.game_score == 253 and Str.contains(m7.message, "LOSE. Grade F") and
        !doomed_hint.ok and doomed_hint.game_score == 505 and doomed_hint.game_hints == 0 and
        Str.contains(doomed_hint.message, "Hint not sold") and !Str.contains(doomed_hint.message, "$") and
        !update(m7, 1, "next").ok and Str.contains(view(m7), "Buttons: restart | status | help") and
        m8.game_status == 1 and m8.game_month == 0 and m8.game_balance == 0 and m8.game_score == 253 and m8.game_ease == 1 and m8.game_deadline == 7
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "clue")
    repeat = update(m2, 1, "hint")
    bad = update(m2, 1, "deposit 999")
    m3 = update(m2, 1, "deposit 150")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and !update(m1, 1, "next").ok and
        m2.game_score == 450 and m2.game_hints == 1 and
        Str.contains(m2.message, "Hint (-50 pts): save $106.38") and
        Str.contains(m2.message, "$600.05") and
        repeat.game_score == 450 and repeat.game_hints == 1 and
        Str.contains(repeat.message, "already paid") and
        !bad.ok and bad.game_month == 0 and
        m3.game_balance == 15150 and m3.game_score == 465 and
        m4.game_balance == 0 and m4.game_month == 0 and m4.game_score == 450 and
        !update(m4, 1, "undo").ok and !update(m4, 1, "save abc").ok and !update(m4, 1, "save 0").ok
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 10")
    m3 = update(m2, 1, "save 10")
    m4 = update(m3, 1, "save 10")
    m5 = update(m4, 1, "save 10")
    m6 = update(m5, 1, "save 10")
    m6.game_status == 1 and m6.game_month == 5 and m6.game_balance == 2090 and
        Str.contains(m6.message, "DANGER - LAST CHANCE") and
        Str.contains(view(m6), "DANGER - LAST CHANCE") and
        Str.contains(view(m1), "GOAL $600.00")
}
expect {
    m1 = update(init(0), 1, "Challenge")
    m2 = update(m1, 1, "Save 150")
    m3 = update(m2, 1, "Hint")
    m4 = update(m3, 1, "Undo")
    m5 = update(m4, 1, "Restart")
    help_reply = update(m5, 1, "Help")
    Str.contains(view(init(0)), "Buttons: challenge | example | help") and
        Str.contains(view(m1), "Buttons: save 150.00 | hint | status | restart | help") and
        Str.contains(view(m2), "Buttons: save 150.00 | hint | undo | status | restart | help") and
        Str.contains(view(m1), "Score 500") and Str.contains(view(m1), "Challenge L1") and
        m2.game_balance == 15150 and m3.game_score == 465 and
        m4.game_balance == 0 and m4.game_score == 450 and
        m5.game_status == 1 and m5.game_month == 0 and m5.game_score == 450 and
        help_reply.ok and Str.contains(help_reply.message, "challenge")
}
expect {
    legacy = restore("plan 500.00 125.00 8")
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "plan 500 125 8")
    legacy.game_level == 0 and legacy.game_status == 0 and
        lines(legacy) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"] and
        !m2.ok and m2.weeks == 0 and m2.game_status == 1 and m2.game_month == 0 and
        Str.contains(m2.message, "locked") and
        lines(update(init(0), 1, "plan 10 0 5")) == ["$10.00 left to save", "$2.00 a week for 5 weeks"]
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "save 150")
    restored = restore(snapshot(m3))
    legacy_game = restore("sg1 2 65000 0 0 5 17000 500 850 1 0 0 0 500 1 0\n")
    Str.starts_with(snapshot(m3), "sg1 ") and
        restored.game_level == 1 and restored.game_balance == 15150 and
        restored.game_month == 1 and restored.game_score == 465 and restored.game_status == 1 and
        restored.game_hint_month == 0 and restored.game_prev_hints == 1 and
        legacy_game.ok and legacy_game.game_level == 2 and legacy_game.game_target == 70000 and
        legacy_game.game_income == 17100 and legacy_game.game_banked == 850 and
        legacy_game.game_hint_month == 999
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    guarded = update(m2, 1, "challenge")
    fresh = update(m2, 1, "challenge new")
    glued = update(m1, 1, "save150")
    m1.game_status == 1 and !guarded.ok and guarded.game_balance == 15150 and
        fresh.game_level == 1 and fresh.game_balance == 0 and fresh.game_banked == 0 and
        !glued.ok and Str.contains(glued.message, "save <amount>") and glued.game_month == 0 and
        !update(m1, 1, "status please").ok and !update(m2, 1, "undo please").ok and
        !update(m1, 1, "save 100 100").ok and !update(init(0), 1, "frobnicate").ok and
        Str.contains(update(init(0), 1, "frobnicate").message, "Unknown command")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "plan 500 125 8")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "undo")
    m5 = update(m4, 1, "undo")
    m4.game_month == 0 and m4.weeks == 0 and
        !m5.ok and m5.game_level == 1 and m5.game_status == 1 and m5.weeks == 0 and
        Str.contains(m5.message, "Nothing to undo")
}
expect {
    broke = restore("sg1 1 60000 0 0 6 15000 40 0 1 0 0 0 500 1 0\n")
    refused = update(broke, 1, "hint")
    impossible = restore("sg1 1 60000 0 6 6 15000 500 0 1 0 0 5 500 1 1\n")
    nested = restore("sg1 1 60000 0 0 6 15000 500 0 1 0 0 0 500 1 0\nsg1 1 60000 0 0 6 15000 500 0 1 0 0 0 500 1 0\n")
    broke.ok and !refused.ok and refused.game_score == 40 and refused.game_hints == 0 and
        Str.contains(refused.message, "costs 50 pts") and
        !impossible.ok and Str.contains(impossible.message, "invalid") and
        !nested.ok and !restore("nonsense").ok and restore("").ok
}

## Second-pass oracles: oracle lock, hint cap, seed variation,
## verbatim buttons, invalid-input feedback, no hint refund via
## abandon/restart, forged snapshots, doomed buttons, hinted grade,
## and canonicalised second words. All values hand-traced.
expect {
    m0 = update(init(0), 1, "plan 500 125 8")
    m1 = update(m0, 1, "challenge")
    locked_plan = update(m1, 1, "plan 600 0 6")
    locked_example = update(m1, 1, "example")
    locked_history = update(m1, 1, "history")
    locked_export = update(m1, 1, "export csv")
    locked_preset = update(m1, 1, "preset save trip")
    locked_compare = update(m1, 1, "compare")
    locked_redo = update(m1, 1, "redo")
    m2 = update(m1, 1, "save 150")
    Str.contains(view(m1), "Calculator locked during the challenge.") and
        !Str.contains(view(m1), "$46.88") and
        !locked_plan.ok and !locked_example.ok and !locked_history.ok and
        !locked_export.ok and !locked_preset.ok and !locked_compare.ok and !locked_redo.ok and
        locked_plan.weeks == 8 and locked_plan.goal == 50000 and
        locked_plan.game_month == 0 and locked_plan.game_score == 500 and
        Str.contains(locked_plan.message, "locked") and
        m2.game_balance == 15150 and m2.game_month == 1
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "save 150")
    m6 = update(m5, 1, "hint")
    repeat = update(m6, 1, "hint")
    m7 = update(m6, 1, "save 150")
    capped = update(m7, 1, "hint")
    m2.game_score == 450 and m4.game_score == 415 and m6.game_score == 380 and
        m6.game_hints == 3 and repeat.game_score == 380 and repeat.game_hints == 3 and
        Str.contains(repeat.message, "already paid") and
        m7.game_month == 3 and m7.game_score == 395 and
        !capped.ok and capped.game_score == 395 and capped.game_hints == 3 and
        Str.contains(capped.message, "Hint limit reached") and
        Str.contains(view(m7), "Buttons: save 150.00 | undo | status | restart | help")
}
expect {
    m1 = update(init(1), 1, "challenge")
    restored = restore(snapshot(m1))
    m2 = update(m1, 1, "save 153")
    m3 = update(m2, 1, "save 153")
    m4 = update(m3, 1, "save 153")
    m5 = update(m4, 1, "save 153")
    m6 = update(m5, 1, "save 153")
    m7 = update(m6, 1, "next")
    m1.game_target == 61000 and m1.game_income == 15300 and
        Str.contains(m1.message, "$610.00") and Str.contains(m1.message, "$31.00") and
        Str.contains(view(m1), "Buttons: save 153.00 | hint | status | restart | help") and
        restored.ok and restored.game_seed == 1 and restored.game_target == 61000 and
        m4.game_balance == 43723 and m6.game_status == 2 and m6.game_balance == 75662 and
        m6.game_score == 850 and Str.contains(m6.message, "WIN! Grade S") and
        m7.game_level == 2 and m7.game_target == 72000 and m7.game_income == 17700 and
        m7.game_banked == 850 and Str.contains(m7.message, "$42.00") and
        Str.contains(view(m7), "Buttons: save 177.00 | hint | status | restart | help")
}
expect {
    m1 = update(init(0), 1, "Challenge")
    m2 = update(m1, 1, "[Save 150.00]")
    m3 = update(m2, 1, "HINT")
    m4 = update(m3, 1, "[Undo]")
    m5 = update(m4, 1, "Restart")
    m6 = update(m5, 1, "SAVE 150")
    help_reply = update(m6, 1, "Help")
    Str.contains(view(init(0)), "Buttons: challenge | example | help") and
        m2.game_balance == 15150 and m2.game_score == 515 and
        m3.game_score == 465 and m3.game_hints == 1 and
        m4.game_balance == 0 and m4.game_month == 0 and m4.game_score == 450 and
        m5.game_status == 1 and m5.game_score == 450 and
        m6.game_balance == 15150 and help_reply.ok
}
expect {
    m1 = update(init(0), 1, "challenge")
    bad_amount = update(m1, 1, "save abc")
    bad_sign = update(m1, 1, "save $150")
    bad_cap = update(m1, 1, "save 999")
    bad_extra = update(m1, 1, "save 100 100")
    bad_hint = update(m1, 1, "hint extra")
    bad_next = update(m1, 1, "next")
    bad_glued = update(m1, 1, "SAVE150")
    bad_unknown = update(m1, 1, "frobnicate")
    !bad_amount.ok and !bad_sign.ok and !bad_cap.ok and !bad_extra.ok and
        !bad_hint.ok and !bad_next.ok and !bad_glued.ok and !bad_unknown.ok and
        bad_cap.game_month == 0 and bad_cap.game_score == 500 and bad_cap.game_balance == 0 and
        Str.contains(bad_cap.message, "Month not used") and
        Str.contains(bad_hint.message, "Type hint on its own") and
        Str.contains(bad_next.message, "after a WIN") and
        Str.contains(bad_glued.message, "save <amount>") and
        Str.contains(bad_unknown.message, "Unknown command")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "challenge NEW")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "restart")
    m2.game_score == 450 and m3.game_level == 1 and m3.game_month == 0 and
        m3.game_banked == 0 and m3.game_score == 450 and
        Str.contains(m3.message, "no hint refund") and
        m4.game_score == 400 and m5.game_score == 400 and m5.game_hints == 2
}
expect {
    valid = restore("sg1 1 60000 0 0 6 15000 500 0 1 0 0 0 500 1 0 999 0 0 0\n")
    forged_win = restore("sg1 1 60000 60000 5 6 15000 100000 0 2 0 0 4 500 1 1 999 0 0 0\n")
    forged_target = restore("sg1 1 50000 0 0 6 15000 500 0 1 0 0 0 500 1 0 999 0 0 0\n")
    forged_free_hint = restore("sg1 1 60000 0 0 6 15000 500 0 1 0 0 0 500 1 0 0 0 0 0\n")
    forged_balance = restore("sg1 1 60000 59999 1 6 15000 515 0 1 0 0 0 500 1 1 999 0 0 0\n")
    forged_banked = restore("sg1 1 60000 0 0 6 15000 500 5000 1 0 0 0 500 1 0 999 0 0 0\n")
    valid.ok and valid.game_target == 60000 and valid.game_seed == 0 and
        !forged_win.ok and !forged_target.ok and !forged_free_hint.ok and
        !forged_balance.ok and !forged_banked.ok and
        Str.contains(forged_win.message, "invalid")
}
expect {
    planned = update(init(1766560007919), 1, "plan 500.00 125.00 8")
    started = update(planned, 1, "challenge")
    refused = update(started, 1, "document")
    refused.game_level == 1 and !refused.ok
}
expect {
    planned = update(init(1766560007919), 1, "plan 500.00 125.00 8")
    started = update(planned, 1, "challenge")
    refused = update(started, 1, "document")
    core_restored = restore(snapshot(refused))
    core_restored.game_level == refused.game_level
}
expect {
    planned = update(init(1766560007919), 1, "plan 500.00 125.00 8")
    started = update(planned, 1, "challenge")
    refused = update(started, 1, "document")
    saved = (App.program.snapshot)(refused)
    restored = (App.program.restore)(saved)
    restored.game_level == refused.game_level
}
expect {
    planned = update(init(1766560007919), 1, "plan 500.00 125.00 8")
    started = update(planned, 1, "challenge")
    refused = update(started, 1, "document")
    saved = (App.program.snapshot)(refused)
    restored = (App.program.restore)(saved)
    (App.program.snapshot)(restored) == saved
}
expect {
    header = "sg1 1 64000 0 0 6 16200 500 0 1 0 0 0 500 1 0 999 0 0 560007919 0"
    restored_header = restore(header)
    restored_plan = restore("plan 500.00 125.00 8")
    combined = restore("${header}\nplan 500.00 125.00 8")
    restored_header.ok and restored_header.game_level == 1 and
        restored_plan.ok and combined.ok and combined.game_level == 1
}
expect restore("sg1 1 64000 0 0 6 16200 500 0 1 0 0 0 500 1 0 999 0 0 560007919 0").game_level == 1
expect restore("plan 500.00 125.00 8").ok
expect restore("sg1 1 64000 0 0 6 16200 500 0 1 0 0 0 500 1 0 999 0 0 560007919 0\nplan 500.00 125.00 8").game_level == 1

expect {
    planned = update(init(1766560007919), 1, "plan 500.00 125.00 8")
    started = update(planned, 1, "challenge")
    refused = update(started, 1, "document")
    snapshot(refused) == "sg1 1 64000 0 0 6 16200 500 0 1 0 0 0 500 1 0 999 0 0 560007919 0\nplan 500.00 125.00 8"
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 10")
    m3 = update(m2, 1, "save 10")
    m4 = update(m3, 1, "save 10")
    m5 = update(m4, 1, "save 10")
    m6 = update(m5, 1, "save 10")
    hint_reply = update(m6, 1, "hint")
    m7 = update(m6, 1, "restart")
    m6.game_month == 5 and m6.game_balance == 2090 and m6.game_score == 505 and
        Str.contains(view(m6), "DANGER - LAST CHANCE") and
        Str.contains(view(m6), "Buttons: save 150.00 | undo | status | restart | help") and
        !hint_reply.ok and hint_reply.game_score == 505 and
        m7.game_status == 1 and m7.game_month == 0 and m7.game_score == 252 and m7.game_ease == 0 and m7.game_deadline == 6 and Str.contains(m7.message, "Forfeit")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "save 150")
    m5 = update(m4, 1, "save 150")
    m6 = update(m5, 1, "save 150")
    m7 = update(m6, 1, "save 150")
    m8 = update(m7, 1, "next")
    m7.game_status == 2 and m7.game_month == 5 and m7.game_hints == 1 and
        m7.game_score == 800 and Str.contains(m7.message, "WIN! Grade A") and
        m8.game_level == 2 and m8.game_banked == 800 and m8.game_score == 500 and
        m8.game_target == 70000 and m8.game_deadline == 5
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "Preset SAVE trip")
    m3 = update(m2, 1, "PIN A")
    m4 = update(m3, 1, "Export CSV")
    m5 = update(m4, 1, "History CLEAR")
    m6 = update(m5, 1, "history")
    m2.ok and m3.ok and m4.ok and m5.ok and m6.ok and
        Str.contains(m6.message, "empty")
}

## Third-pass oracles: priced forfeit (live restart/abandon halved,
## hints carried, no grade laundering), reset locked mid-game and
## seed-preserving when idle, eased loss retry, D/E grades, junk
## input with zero state change, overflow-safe tightened snapshot
## caps, and host-seed normalisation. All values hand-traced.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "restart")
    restored = restore(snapshot(m4))
    rebuy = update(m4, 1, "hint")
    w1 = update(m4, 1, "save 150")
    w2 = update(w1, 1, "save 150")
    w3 = update(w2, 1, "save 150")
    w4 = update(w3, 1, "save 150")
    w5 = update(w4, 1, "save 150")
    m3.game_score == 465 and m4.game_score == 232 and m4.game_hints == 1 and
        m4.game_month == 0 and m4.game_deadline == 6 and m4.game_ease == 0 and
        Str.contains(m4.message, "Forfeit") and
        restored.ok and restored.game_score == 232 and restored.game_hints == 1 and
        rebuy.game_score == 182 and rebuy.game_hints == 2 and
        w5.game_status == 2 and w5.game_month == 5 and w5.game_balance == 74218 and
        w5.game_score == 582 and Str.contains(w5.message, "WIN! Grade A")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    abandoned = update(m2, 1, "challenge new")
    hinted = update(m1, 1, "hint")
    reset_locked = update(hinted, 1, "reset")
    idle_reset = update(init(1), 1, "reset")
    seeded = update(idle_reset, 1, "challenge")
    abandoned.game_level == 1 and abandoned.game_month == 0 and
        abandoned.game_banked == 0 and abandoned.game_score == 257 and
        Str.contains(abandoned.message, "Forfeit") and
        !reset_locked.ok and reset_locked.game_status == 1 and
        reset_locked.game_score == 450 and reset_locked.game_hints == 1 and
        Str.contains(reset_locked.message, "Reset is locked") and
        idle_reset.ok and idle_reset.game_seed == 1 and idle_reset.weeks == 0 and
        seeded.game_target == 61000 and seeded.game_income == 15300
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 106")
    m3 = update(m2, 1, "save 106")
    m4 = update(m3, 1, "save 106")
    m5 = update(m4, 1, "save 106")
    m6 = update(m5, 1, "save 106")
    m7 = update(m6, 1, "save 106")
    retry = update(m7, 1, "restart")
    restored = restore(snapshot(retry))
    forged_ease = restore("sg1 1 60000 0 0 7 15000 280 0 1 0 0 0 280 1 0 999 0 0 0 2\n")
    r1 = update(retry, 1, "save 106")
    r2 = update(r1, 1, "save 106")
    r3 = update(r2, 1, "save 106")
    r4 = update(r3, 1, "save 106")
    r5 = update(r4, 1, "save 106")
    r6 = update(r5, 1, "save 106")
    r7 = update(r6, 1, "save 106")
    m7.game_status == 3 and m7.game_month == 6 and m7.game_balance == 59771 and
        m7.game_score == 280 and Str.contains(m7.message, "LOSE. Grade E") and
        retry.game_status == 1 and retry.game_ease == 1 and retry.game_deadline == 7 and
        retry.game_score == 280 and Str.contains(retry.message, "Eased retry") and
        restored.ok and restored.game_ease == 1 and restored.game_deadline == 7 and
        !forged_ease.ok and
        r6.game_status == 1 and r6.game_balance == 59771 and
        r7.game_status == 2 and r7.game_month == 7 and r7.game_balance == 71074 and
        r7.game_score == 550 and Str.contains(r7.message, "WIN! Grade A")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "save 110")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "save 110")
    m6 = update(m5, 1, "hint")
    m7 = update(m6, 1, "save 110")
    m8 = update(m7, 1, "save 110")
    m9 = update(m8, 1, "save 110")
    m10 = update(m9, 1, "save 110")
    m10.game_status == 2 and m10.game_month == 6 and m10.game_hints == 3 and
        m10.game_balance == 62256 and m10.game_score == 616 and
        Str.contains(m10.message, "WIN! Grade D")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    j1 = update(m2, 1, "frobnicate")
    j2 = update(m2, 1, "deposit150")
    j3 = update(m2, 1, "SaVe 150")
    j4 = update(m2, 1, "restart please")
    j5 = update(m2, 1, "challenge frobnicate")
    j6 = update(m2, 1, "save 150 extra")
    !j1.ok and !j2.ok and !j3.ok and !j4.ok and !j5.ok and !j6.ok and
        j1.game_month == 1 and j2.game_month == 1 and j3.game_month == 1 and
        j4.game_month == 1 and j5.game_month == 1 and j6.game_month == 1 and
        j4.game_balance == 15150 and j4.game_score == 515 and
        j6.game_balance == 15150 and j6.game_score == 515 and
        j6.game_status == 1 and j6.game_hints == 0 and
        Str.contains(view(m2), "Buttons: save 150.00 | hint | undo | status | restart | help")
}
expect {
    overflow_income = restore("sg1 1 60000 0 0 6 99999999999999999999 500 0 1 0 0 0 500 1 0 999 0 0 0 0\n")
    overflow_prev = restore("sg1 1 60000 15150 1 6 15000 515 0 1 0 0 99999999999999999999 500 1 1 999 0 0 0 0\n")
    forged_score = restore("sg1 1 60000 0 0 6 15000 1075 0 1 0 0 0 500 1 0 999 0 0 0 0\n")
    forged_banked = restore("sg1 2 70000 0 0 5 17100 500 1500 1 0 0 0 500 1 0 999 0 0 0 0\n")
    forged_balance = restore("sg1 1 60000 20000 1 6 15000 515 0 1 0 0 0 500 1 1 999 0 0 0 0\n")
    seeded = update(init(1000000001), 1, "challenge")
    restored = restore(snapshot(seeded))
    !overflow_income.ok and !overflow_prev.ok and !forged_score.ok and
        !forged_banked.ok and !forged_balance.ok and
        Str.contains(overflow_income.message, "invalid") and
        seeded.game_seed == 1 and seeded.game_target == 61000 and
        seeded.game_income == 15300 and restored.ok and restored.game_seed == 1
}
