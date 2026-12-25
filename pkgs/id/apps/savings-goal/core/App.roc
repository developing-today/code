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

button_row = "[Challenge] [Hint] [Undo] [Next] [Reset] [Help]"

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${button_row}"

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        body = Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
        "${body}\n${button_row}"
    } else {
        "${Panel.text(panel(model))}\n${button_row}"
    }
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Enter 0 if you are starting from scratch. Use whole weeks and omit currency signs. ${help} Game: challenge, save <amount>, hint, undo, next, restart. ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    canon = canonical_words(words)
    if is_game_command(model, canon) {
        apply_game(model, canon)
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
    game_prev_balance : U64,
    game_prev_month : U64,
    game_prev_score : U64,
    game_prev_status : U64,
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
init = |_seed| {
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
    game_prev_balance: 0,
    game_prev_month: 0,
    game_prev_score: 0,
    game_prev_status: 0,
    game_has_prev: Bool.False,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
}

example : Model -> Model
example = |model| apply(model, ["plan", "500", "125", "8"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    goal = Portions.amount(Commands.arg(words, 1), 2)
    saved = Portions.amount(Commands.arg(words, 2), 2)
    weeks = Portions.amount(Commands.arg(words, 3), 0)
    if Commands.arg(words, 0) != "plan" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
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

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "sg1 ") {
        match decode_game_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "plan ") {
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

## Challenge mode: a seeded-by-level savings race. Each save is one
## month earning 1% interest; every third month an expense shock hits.
## Status: 0 idle, 1 playing, 2 won, 3 lost. All amounts are cents.
command_alias : Str -> Str
command_alias = |word| {
    if word == "play" or word == "start" or word == "game" {
        "challenge"
    } else if word == "deposit" or word == "put" or word == "pay" {
        "save"
    } else if word == "clue" {
        "hint"
    } else if word == "continue" or word == "advance" {
        "next"
    } else if word == "retry" {
        "restart"
    } else {
        word
    }
}

canonical_words : List(Str) -> List(Str)
canonical_words = |words| {
    if List.is_empty(words) {
        words
    } else {
        List.concat([command_alias(Commands.arg(words, 0))], List.drop_first(words, 1))
    }
}

is_game_command : Model, List(Str) -> Bool
is_game_command = |model, words| {
    first = Commands.arg(words, 0)
    first == "challenge" or first == "save" or first == "hint" or first == "next" or first == "restart" or first == "status" or (first == "undo" and model.game_status != 0)
}

ceil_div : U64, U64 -> U64
ceil_div = |a, b| (a + b - 1) / b

level_target : U64 -> U64
level_target = |level| 55000 + level * 5000

level_deadline : U64 -> U64
level_deadline = |level| if level >= 3 { 4 } else { 7 - level }

level_income : U64 -> U64
level_income = |level| 13000 + level * 2000

level_shock : U64 -> U64
level_shock = |level| 2000 + level * 1000

total_score : Model -> U64
total_score = |model| model.game_banked + model.game_score

game_error : Model, Str -> Model
game_error = |model, message| { ..model, ok: Bool.False, message: message }

start_level : Model, U64, U64 -> Model
start_level = |model, level, banked| {
    target = level_target(level)
    deadline = level_deadline(level)
    income = level_income(level)
    {
        ..model,
        game_level: level,
        game_target: target,
        game_balance: 0,
        game_month: 0,
        game_deadline: deadline,
        game_income: income,
        game_score: 500,
        game_banked: banked,
        game_status: 1,
        game_hints: 0,
        game_prev_balance: 0,
        game_prev_month: 0,
        game_prev_score: 500,
        game_prev_status: 1,
        game_has_prev: Bool.False,
        ok: Bool.True,
        message: "Level ${level.to_str()}: save $${decimal(target)} in ${deadline.to_str()} months, up to $${decimal(income)}/month. Interest 1%/month; $${decimal(level_shock(level))} shock in month 3. Try save 100.",
    }
}

game_warning : Model, U64, U64 -> Str
game_warning = |model, balance, month| {
    months_left = model.game_deadline - month
    needed = ceil_div(model.game_target - balance, months_left)
    if months_left == 1 {
        " LAST CHANCE: save $${decimal(model.game_target - balance)} next month or lose!"
    } else if needed > model.game_income {
        " DANGER: goal now needs $${decimal(needed)}/month, over your cap!"
    } else if needed * 4 > model.game_income * 3 {
        " Danger: tight - need $${decimal(needed)}/month from here."
    } else {
        ""
    }
}

apply_save : Model, List(Str) -> Model
apply_save = |model, words| {
    amount = Portions.amount(Commands.arg(words, 1), 2)
    if model.game_status != 1 {
        game_error(model, "No live challenge. Type challenge to start, next after a win, or restart to retry.")
    } else if List.len(words) != 2 or amount == 0 or amount == Portions.invalid {
        game_error(model, "Save a positive amount, e.g. save 100. Month not used.")
    } else if amount > model.game_income {
        game_error(model, "Over your $${decimal(model.game_income)} monthly cap. Month not used.")
    } else {
        month = model.game_month + 1
        grown = model.game_balance + amount
        interest = grown / 100
        balance = grown + interest
        score = model.game_score + amount / 1000
        base = {
            ..model,
            game_balance: balance,
            game_month: month,
            game_score: score,
            game_prev_balance: model.game_balance,
            game_prev_month: model.game_month,
            game_prev_score: model.game_score,
            game_prev_status: model.game_status,
            game_has_prev: Bool.True,
            ok: Bool.True,
            message: "",
        }
        if balance >= model.game_target {
            bonus = 200 + 75 * (model.game_deadline - month)
            total = model.game_banked + score + bonus
            {
                ..base,
                game_score: score + bonus,
                game_status: 2,
                message: "WIN! Month ${month.to_str()}: $${decimal(balance)} beats $${decimal(model.game_target)} with ${(model.game_deadline - month).to_str()} month(s) to spare. Bonus ${bonus.to_str()} pts, score ${total.to_str()}. Type next.",
            }
        } else if month >= model.game_deadline {
            halved = score / 2
            {
                ..base,
                game_score: halved,
                game_status: 3,
                message: "LOSE. Month ${month.to_str()}: $${decimal(balance)} of $${decimal(model.game_target)} at the deadline. Score halved to ${(model.game_banked + halved).to_str()}. Type restart to retry.",
            }
        } else if month % 3 == 0 {
            shock = level_shock(model.game_level)
            paid = if shock > balance { balance } else { shock }
            after = balance - paid
            {
                ..base,
                game_balance: after,
                message: "Month ${month.to_str()}: saved $${decimal(amount)}, interest $${decimal(interest)}, shock -$${decimal(paid)}. Balance $${decimal(after)}. Score ${(model.game_banked + score).to_str()}.${game_warning(model, after, month)}",
            }
        } else {
            {
                ..base,
                message: "Month ${month.to_str()}: saved $${decimal(amount)}, interest $${decimal(interest)}. Balance $${decimal(balance)}. Score ${(model.game_banked + score).to_str()}.${game_warning(model, balance, month)}",
            }
        }
    }
}

apply_hint : Model, List(Str) -> Model
apply_hint = |model, words| {
    if model.game_status != 1 {
        game_error(model, "No live challenge to hint. Type challenge to start.")
    } else if List.len(words) != 1 {
        game_error(model, "Type hint on its own. No points charged.")
    } else {
        months_left = model.game_deadline - model.game_month
        raw = ceil_div(model.game_target - model.game_balance, months_left)
        suggested = if raw > model.game_income { model.game_income } else { raw }
        score = if model.game_score >= 50 { model.game_score - 50 } else { 0 }
        {
            ..model,
            game_score: score,
            game_hints: model.game_hints + 1,
            ok: Bool.True,
            message: "Hint (-50 pts): save about $${decimal(suggested)} a month for ${months_left.to_str()} months; keep a buffer for the month-3 shock. Score ${(model.game_banked + score).to_str()}.",
        }
    }
}

apply_game_undo : Model -> Model
apply_game_undo = |model| {
    if !model.game_has_prev {
        game_error(model, "Nothing to undo in this challenge yet.")
    } else {
        {
            ..model,
            game_balance: model.game_prev_balance,
            game_month: model.game_prev_month,
            game_score: model.game_prev_score,
            game_status: model.game_prev_status,
            game_has_prev: Bool.False,
            ok: Bool.True,
            message: "Undid month ${model.game_month.to_str()}. Balance $${decimal(model.game_prev_balance)}, score ${(model.game_banked + model.game_prev_score).to_str()}.",
        }
    }
}

game_status_reply : Model -> Model
game_status_reply = |model| {
    if model.game_level == 0 {
        game_error(model, "No challenge yet. Type challenge to start level 1.")
    } else {
        { ..model, ok: Bool.True, message: "Level ${model.game_level.to_str()}: $${decimal(model.game_balance)} of $${decimal(model.game_target)}, month ${model.game_month.to_str()}/${model.game_deadline.to_str()}, score ${total_score(model).to_str()}." }
    }
}

apply_game : Model, List(Str) -> Model
apply_game = |model, words| {
    first = Commands.arg(words, 0)
    if first == "challenge" {
        if List.len(words) != 1 {
            game_error(model, "Type challenge on its own to start a new game.")
        } else {
            start_level(model, 1, 0)
        }
    } else if first == "restart" {
        if model.game_level == 0 {
            game_error(model, "No challenge to restart. Type challenge to start.")
        } else if List.len(words) != 1 {
            game_error(model, "Type restart on its own to retry this level.")
        } else {
            start_level(model, model.game_level, model.game_banked)
        }
    } else if first == "next" {
        if model.game_status != 2 {
            game_error(model, "Next level unlocks after a WIN. Finish this challenge first.")
        } else if List.len(words) != 1 {
            game_error(model, "Type next on its own for the harder level.")
        } else {
            started = start_level(model, model.game_level + 1, model.game_banked + model.game_score)
            { ..started, message: "Banked ${model.game_score.to_str()} points. ${started.message}" }
        }
    } else if first == "save" {
        apply_save(model, words)
    } else if first == "hint" {
        apply_hint(model, words)
    } else if first == "undo" {
        apply_game_undo(model)
    } else {
        game_status_reply(model)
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
        "WIN! Type next for level ${(model.game_level + 1).to_str()}; banked score carries."
    } else if model.game_status == 3 {
        "LOSE. Type restart to retry level ${model.game_level.to_str()}."
    } else {
        months_left = model.game_deadline - model.game_month
        needed = ceil_div(model.game_target - model.game_balance, months_left)
        if months_left == 1 {
            "LAST CHANCE: save $${decimal(model.game_target - model.game_balance)} or lose!"
        } else if needed > model.game_income {
            "DANGER: needs $${decimal(needed)}/month, over your cap!"
        } else {
            "Need $${decimal(needed)}/month. Shocks hit every 3rd month."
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
], " ")

restored_game_message : Model -> Str
restored_game_message = |model| {
    if model.game_status == 2 {
        "WIN restored on level ${model.game_level.to_str()}. Type next. Score ${total_score(model).to_str()}."
    } else if model.game_status == 3 {
        "LOSE restored on level ${model.game_level.to_str()}. Type restart. Score ${total_score(model).to_str()}."
    } else {
        "Challenge restored: level ${model.game_level.to_str()}, month ${model.game_month.to_str()}/${model.game_deadline.to_str()}, score ${total_score(model).to_str()}."
    }
}

decode_game_snapshot : Str -> Try(Model, [BadSnapshot])
decode_game_snapshot = |text| {
    parts = Str.split_on(text, "\n")
    head = Commands.arg(parts, 0)
    inner = Str.join_with(List.drop_first(parts, 1), "\n")
    words = Str.split_on(head, " ")
    num = |i| Portions.amount(Commands.arg(words, i), 0)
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
    bad = List.len(words) != 16 or level == 0 or level == Portions.invalid or target == Portions.invalid or balance == Portions.invalid or month == Portions.invalid or deadline == 0 or deadline == Portions.invalid or income == Portions.invalid or score == Portions.invalid or banked == Portions.invalid or status > 3 or hints == Portions.invalid or prev_balance == Portions.invalid or prev_month == Portions.invalid or prev_score == Portions.invalid or prev_status > 3
    if bad {
        Err(BadSnapshot)
    } else {
        base = restore_body(inner)
        restored = {
            ..base,
            game_level: level,
            game_target: target,
            game_balance: balance,
            game_month: month,
            game_deadline: deadline,
            game_income: income,
            game_score: score,
            game_banked: banked,
            game_status: status,
            game_hints: hints,
            game_prev_balance: prev_balance,
            game_prev_month: prev_month,
            game_prev_score: prev_score,
            game_prev_status: prev_status,
            game_has_prev: Commands.arg(words, 15) == "1",
            ok: Bool.True,
            message: "",
        }
        Ok({ ..restored, message: restored_game_message(restored) })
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
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Savings Goal")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot_body(example(init(0))) == "plan 500.00 125.00 8"
expect lines(restore_body("plan 500.00 125.00 8")) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"]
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
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}

## Challenge oracles: hand-traced win (shock $30 in month 3, 1% interest),
## loss, escalation, hint cost, aliases, undo, danger, snapshots, buttons.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "save 150")
    m5 = update(m4, 1, "save 150")
    m6 = update(m5, 1, "save 150")
    m1.game_target == 60000 and m1.game_deadline == 6 and m1.game_income == 15000 and
        m4.game_balance == 42905 and m6.game_status == 2 and m6.game_month == 5 and
        m6.game_balance == 74218 and m6.game_score == 850 and Str.contains(m6.message, "WIN")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    m3 = update(m2, 1, "save 150")
    m4 = update(m3, 1, "save 150")
    m5 = update(m4, 1, "save 150")
    m6 = update(m5, 1, "save 150")
    m7 = update(m6, 1, "next")
    m7.game_level == 2 and m7.game_target == 65000 and m7.game_deadline == 5 and
        m7.game_income == 17000 and m7.game_banked == 850 and m7.game_score == 500 and
        m7.game_balance == 0 and m7.game_status == 1 and Str.contains(view(m7), "Score 1350")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 10")
    m3 = update(m2, 1, "save 10")
    m4 = update(m3, 1, "save 10")
    m5 = update(m4, 1, "save 10")
    m6 = update(m5, 1, "save 10")
    m7 = update(m6, 1, "save 10")
    m8 = update(m7, 1, "restart")
    m7.game_status == 3 and m7.game_month == 6 and m7.game_balance == 3120 and
        m7.game_score == 253 and Str.contains(m7.message, "LOSE") and
        m8.game_status == 1 and m8.game_month == 0 and m8.game_balance == 0 and m8.game_score == 500
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "clue")
    bad = update(m2, 1, "deposit 999")
    m3 = update(m2, 1, "deposit 150")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and !update(m1, 1, "next").ok and
        m2.game_score == 450 and m2.game_hints == 1 and Str.contains(m2.message, "Hint (-50 pts)") and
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
        Str.contains(m6.message, "LAST CHANCE") and Str.contains(view(m6), "LAST CHANCE")
}
expect {
    m1 = update(init(0), 1, "challenge")
    Str.contains(view(init(0)), "[Challenge] [Hint] [Undo] [Next] [Reset] [Help]") and
        Str.contains(view(m1), "[Challenge] [Hint] [Undo] [Next] [Reset] [Help]") and
        Str.contains(view(m1), "Score 500") and Str.contains(view(m1), "Challenge L1")
}
expect {
    legacy = restore_body("plan 500.00 125.00 8")
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "plan 500 125 8")
    legacy.game_level == 0 and legacy.game_status == 0 and
        lines(legacy) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"] and
        m2.goal == 50000 and m2.saved == 12500 and m2.weeks == 8 and m2.game_status == 1 and
        lines(update(init(0), 1, "plan 10 0 5")) == ["$10.00 left to save", "$2.00 a week for 5 weeks"]
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "save 150")
    restored = restore_body(snapshot_body(m2))
    Str.starts_with(snapshot_body(m2), "sg1 ") and
        restored.game_level == 1 and restored.game_balance == 15150 and
        restored.game_month == 1 and restored.game_score == 515 and restored.game_status == 1
}
