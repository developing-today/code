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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "brew", action: "brew", label: "Brew" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(display_lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Game: play, then brew <grams> (or + / - then brew) to serve each order. hint costs 15 award points; undo takes back one move; next restarts after a win or loss; quit leaves the game. ${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "brew" => handle_serve(model, words)
    "serve" => handle_serve(model, words)
    "guess" => handle_serve(model, words)
    "enter" => handle_serve(model, ["brew"])
    "go" => handle_serve(model, ["brew"])
    "submit" => handle_serve(model, ["brew"])
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { run_workspace_or_calc(model, words) }
    "+" => adjust_pick(model, Bool.True, 1)
    "++" => adjust_pick(model, Bool.True, 5)
    "up" => adjust_pick(model, Bool.True, 1)
    "right" => adjust_pick(model, Bool.True, 1)
    "more" => adjust_pick(model, Bool.True, 1)
    "w" => adjust_pick(model, Bool.True, 1)
    "d" => adjust_pick(model, Bool.True, 1)
    "-" => adjust_pick(model, Bool.False, 1)
    "--" => adjust_pick(model, Bool.False, 5)
    "down" => adjust_pick(model, Bool.False, 1)
    "left" => adjust_pick(model, Bool.False, 1)
    "less" => adjust_pick(model, Bool.False, 1)
    "s" => adjust_pick(model, Bool.False, 1)
    "a" => adjust_pick(model, Bool.False, 1)
    "score" => { ..model, ok: Bool.True, message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    _ => if model.game_status == 1 and List.len(words) == 1 and is_pick_word(Commands.arg(words, 0)) {
        handle_serve(model, ["brew", Commands.arg(words, 0)])
    } else {
        run_workspace_or_calc(model, words)
    }
}

run_workspace_or_calc : Model, List(Str) -> Model
run_workspace_or_calc = |model, words| match apply_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

## Word and key aliases above all canonicalise to the same game moves, so
## the tape/history keys (the legacy "brew ..." snapshot) never change.
is_pick_word : Str -> Bool
is_pick_word = |word| {
    n = Portions.amount(word, 0)
    n >= 1 and n <= 250
}

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

Model : {
    coffee : U64,
    ratio : U64,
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

title = "Coffee Brew Ratio"
app_id = "coffee-brew-ratio"
help = "Play the 8-order cafe challenge with play, or enter coffee in grams and the brew ratio denominator (15 for 1:15). Try brew 30 15"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
calc_message = "Bloom is twice the coffee weight; the rest splits into three pours, the last taking any remainder gram."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| {
    coffee: 0,
    ratio: 0,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 10,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 10,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["brew", "30", "15"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during order ${model.game_level.to_str()}/8 - brew <grams>, hint, undo, or quit first." }
    } else {
        apply_calc(model, words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    coffee = Portions.amount(Commands.arg(words, 1), 0)
    ratio = Portions.amount(Commands.arg(words, 2), 0)
    if Commands.arg(words, 0) != "brew" or List.len(words) != 3 {
        { ..model, ok: Bool.False, message: help }
    } else if coffee == 0 or coffee > 9999 {
        { ..model, ok: Bool.False, message: "Enter coffee from 1 to 9999 grams." }
    } else if ratio == 0 or ratio > 30 {
        { ..model, ok: Bool.False, message: "Enter a ratio denominator from 1 to 30 (for example 15 for 1:15)." }
    } else {
        base = { ..model, coffee, ratio, ok: Bool.True, message: calc_message }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

lines : Model -> List(Str)
lines = |m| {
    if m.coffee == 0 or !m.ok {
        []
    } else {
        water = m.coffee * m.ratio
        bloom = if m.coffee * 2 > water { water } else { m.coffee * 2 }
        rest = water - bloom
        pour = rest / 3
        last = rest - 2 * pour
        [
            "Water: ${water.to_str()} g",
            "Bloom: ${bloom.to_str()} g",
            "Pours: ${pour.to_str()} g + ${pour.to_str()} g + ${last.to_str()} g",
        ]
    }
}

calc_label : Model -> Str
calc_label = |m| "${m.coffee.to_str()}g 1:${m.ratio.to_str()}"

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.coffee == 0 { "" } else {
    "brew ${m.coffee.to_str()} ${m.ratio.to_str()}"
}

## Workspace replay: a legacy "brew ..." input restores the calculation
## and keeps any campaign running; a "game ..." suffix (or a game-only
## input, as stored inside ws1 snapshots) restores the campaign too.
apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    words = Str.split_on(text, " ")
    coffee = Portions.amount(Commands.arg(words, 1), 0)
    ratio = Portions.amount(Commands.arg(words, 2), 0)
    if text == "" {
        Ok({ ..model, coffee: 0, ratio: 0, message: help, ok: Bool.True })
    } else if Commands.arg(words, 0) == "game" and game_valid(words, 0) {
        Ok(with_game({ ..model, coffee: 0, ratio: 0, ok: Bool.True }, words, 0))
    } else if Commands.arg(words, 0) == "brew" and (List.len(words) == 3 or game_valid(words, 3)) and coffee >= 1 and coffee <= 9999 and ratio >= 1 and ratio <= 30 {
        base = { ..model, coffee, ratio, ok: Bool.True, message: calc_message }
        if List.len(words) == 3 {
            Ok(base)
        } else {
            Ok(with_game(base, words, 3))
        }
    } else {
        Err(BadState)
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

## --- Cafe Orders challenge ------------------------------------------------
## Eight escalating cafe orders. Each order wants a volume of water at a
## brew ratio; serve the grams of coffee that hit it, inside a tolerance
## that shrinks to exact-only on the final order. Too few grams tastes
## weak, too many tastes strong and wastes beans over the bean budget.
## Three tries per order, three lives per campaign, hints shave the award.
## Status: 0 idle, 1 playing, 2 won, 3 lost.

order_label : U64 -> Str
order_label = |level| if level == 1 { "1 classic mug" } else if level == 2 { "2 light cups" } else if level == 3 { "1 sharing pot" } else if level == 4 { "3 bold cups" } else if level == 5 { "4 light cups" } else if level == 6 { "5 classic cups" } else if level == 7 { "5 rich cups" } else { "6 delicate cups" }

## Water wanted, in grams.
order_water : U64 -> U64
order_water = |level| if level == 1 { 300 } else if level == 2 { 400 } else if level == 3 { 600 } else if level == 4 { 720 } else if level == 5 { 960 } else if level == 6 { 1200 } else if level == 7 { 1260 } else { 1800 }

## Ratio denominator: 12 is bold, 15 classic, 18 delicate.
order_ratio : U64 -> U64
order_ratio = |level| if level == 1 { 15 } else if level == 2 { 16 } else if level == 3 { 15 } else if level == 4 { 12 } else if level == 5 { 16 } else if level == 6 { 15 } else if level == 7 { 14 } else { 18 }

## Exact grams of coffee: water / ratio, whole on every order.
order_exact : U64 -> U64
order_exact = |level| order_water(level) / order_ratio(level)

## Serving window either side of exact; the finale is exact-only.
order_tolerance : U64 -> U64
order_tolerance = |level| if level <= 3 { 2 } else if level <= 7 { 1 } else { 0 }

## Bean budget in grams: covers the window, with shrinking slack.
order_budget : U64 -> U64
order_budget = |level| if level == 1 { 30 } else if level == 2 { 35 } else if level == 3 { 50 } else if level == 4 { 68 } else if level == 5 { 68 } else if level == 6 { 88 } else if level == 7 { 97 } else { 105 }

## Bean price in cents per gram, for waste feedback.
order_price : U64 -> U64
order_price = |level| if level <= 2 { 3 } else if level <= 4 { 4 } else if level <= 6 { 5 } else if level == 7 { 6 } else { 7 }

## Starting pick each order: half the exact dose, so + / - has work to do.
order_start : U64 -> U64
order_start = |level| order_exact(level) / 2

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Order: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-order challenge."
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
    game_pick: order_start(1),
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Order 1/8: serve the right grams. + / - adjusts the pick, brew serves it.",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish order ${model.game_level.to_str()}/8 first: brew, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 10,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    has_prev: Bool.False,
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-order challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at order ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool, U64 -> Model
adjust_pick = |model, up, step| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up {
            if model.game_pick + step > 250 { 250 } else { model.game_pick + step }
        } else if model.game_pick > step {
            model.game_pick - step
        } else {
            1
        }
        if pick == model.game_pick {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()} g; the pick range is 1 to 250 g." }
        } else {
            budget = order_budget(model.game_level)
            warning = if pick > budget { " Warning: over budget!" } else { "" }
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} g (budget ${budget.to_str()} g). Brew to serve.${warning}",
            }
        }
    }
}

hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    if which == 1 {
        "Hint 1/3: grams = water / ratio denominator."
    } else if which == 2 {
        "Hint 2/3: solve ${order_ratio(level).to_str()} x ? = ${order_water(level).to_str()} for the exact grams."
    } else if order_tolerance(level) == 0 {
        "Hint 3/3: only exactly ${order_exact(level).to_str()} g passes this final order."
    } else {
        "Hint 3/3: serve ${(order_exact(level) - order_tolerance(level)).to_str()}-${(order_exact(level) + order_tolerance(level)).to_str()} g to pass this order."
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running order." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "${hint_text(model, 3)} No hints left on this order." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "${hint_text(model, hints)} Each hint takes 15 points off this order's award.",
        }
    }
}

handle_serve : Model, List(Str) -> Model
handle_serve = |model, words| {
    if model.game_status != 1 {
        if Commands.arg(words, 0) == "brew" {
            apply(model, words)
        } else {
            { ..model, ok: Bool.False, message: "Type play to start an order, or brew <grams> <ratio> for the calculator." }
        }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "The calculator is paused during order ${model.game_level.to_str()}/8 - brew <grams> only, or quit first." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 250 {
            { ..model, ok: Bool.False, message: "Serve 1 to 250 g: brew <grams>, or + / - then brew. That try was not used." }
        } else {
            settle_serve(save_prev(model), pick)
        }
    }
}

settle_serve : Model, U64 -> Model
settle_serve = |model, pick| {
    level = model.game_level
    exact = order_exact(level)
    tolerance = order_tolerance(level)
    low = exact - tolerance
    high = exact + tolerance
    if pick >= low and pick <= high {
        exact_bonus = if pick == exact { 10 } else { 0 }
        award = 100 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak + exact_bonus - 15 * model.game_hints
        score = model.game_score + award
        served = if pick == exact {
            "Exact - ${pick.to_str()} g for ${order_water(level).to_str()} g at 1:${order_ratio(level).to_str()}!"
        } else {
            "Close enough - ${pick.to_str()} g is within ${tolerance.to_str()} g of exact."
        }
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "${served} +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: order_start(level + 1),
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "${served} +${award.to_str()} points. The next order is bigger; mind the ratio and budget.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        feedback = if pick < low {
            "Too weak: ${(low - pick).to_str()} g short of the window."
        } else {
            "Too strong: ${(pick - high).to_str()} g over; wasted $${hundredths((pick - high) * order_price(level))} in beans."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        danger = if tries == 1 { " DANGER: last try!" } else { "" }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${feedback} -10 points, ${tries.to_str()} ${tries_word} left on order ${level.to_str()}/8.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: order_start(level),
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${feedback} Out of tries - the exact dose was ${exact.to_str()} g. That costs a life; ${lives.to_str()} left. Retry order ${level.to_str()}/8.",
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
                message: "${feedback} Out of tries and out of lives - the exact dose was ${exact.to_str()} g. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Brew] [+] [-] [Hint] [Undo] [Next] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        tolerance_text = if order_tolerance(level) == 0 { "exact grams only" } else { "within ${order_tolerance(level).to_str()} g wins" }
        head = [
            "Order ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "${order_label(level)}: ${order_water(level).to_str()} g water at 1:${order_ratio(level).to_str()}. Pick: ${m.game_pick.to_str()} g coffee.",
            "Bean budget ${order_budget(level).to_str()} g; ${tolerance_text}. Brew serves, + / - adjusts.",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this order - a miss costs a life!")
        } else if m.game_pick > order_budget(level) {
            List.append(head, "Warning: your pick is over the bean budget - trim it with -.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 orders. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on order ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 cafe orders - serve the right grams, waste no beans.",
            "Type play to start. Calculator: brew 30 15",
        ]
    }
}

## What every host shows: game status, then calculator rows (suppressed
## mid-game so a stale result cannot answer the order), then the button
## row the default-controls deck, text box and terminal all drive.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row)
}

## Legacy snapshots stay exactly "brew ..." (or "" with no calculation).
## A running/finished campaign appends one "game ..." record carrying the
## score, lives, tries, pick, hints, streak, status and the one-step undo
## state; inside a ws1 snapshot the same record rides on the stored
## command line, so host saves restore the whole game either way.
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
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 250
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, start + 9), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, start + 11), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 12), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 13), 0) >= 1
        and Portions.amount(Commands.arg(words, start + 13), 0) <= 250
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
snapshot = |m| {
    legacy = legacy_snapshot(m)
    if m.game_status == 0 {
        if legacy == "" and Workspace.is_pristine(m.workspace) {
            ""
        } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
            legacy
        } else {
            encode_ws_snapshot(legacy, m.workspace)
        }
    } else if legacy == "" and Workspace.is_pristine(m.workspace) {
        game_text(m)
    } else if legacy != "" and (Workspace.is_single_calculation(m.workspace, legacy) or Workspace.is_pristine(m.workspace)) {
        "${legacy} ${game_text(m)}"
    } else if legacy == "" {
        encode_ws_snapshot(game_text(m), m.workspace)
    } else {
        encode_ws_snapshot("${legacy} ${game_text(m)}", m.workspace)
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
    } else if Str.starts_with(text, "game ") {
        if game_valid(words, 0) {
            with_game(init(0), words, 0)
        } else {
            init(0)
        }
    } else if Str.starts_with(text, "brew ") and game_valid(words, 3) {
        coffee = Portions.amount(Commands.arg(words, 1), 0)
        ratio = Portions.amount(Commands.arg(words, 2), 0)
        if coffee >= 1 and coffee <= 9999 and ratio >= 1 and ratio <= 30 {
            with_game(update(init(0), 1, "brew ${coffee.to_str()} ${ratio.to_str()}"), words, 3)
        } else {
            update(init(0), 1, text)
        }
    } else if Str.starts_with(text, "brew ") {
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

## Oracles: the filed worked example (30 g coffee at 1:15 -> 450 g water,
## a 60 g bloom plus three 130 g pours), plus a remainder-gram schedule.
expect lines(example(init(0))) == ["Water: 450 g", "Bloom: 60 g", "Pours: 130 g + 130 g + 130 g"]
expect lines(restore("brew 10 16")) == ["Water: 160 g", "Bloom: 20 g", "Pours: 46 g + 46 g + 48 g"]
expect lines(restore("brew 1 1")) == ["Water: 1 g", "Bloom: 1 g", "Pours: 0 g + 0 g + 0 g"]
expect !restore("brew 0 15").ok
expect !restore("brew 30 0").ok
expect !restore("brew 30 31").ok
expect !restore("brew 30.5 15").ok
expect !restore("brew 30").ok
expect snapshot(restore("brew 1 2")) == "brew 1 2"
expect snapshot(update(example(init(0)), 1, "brew bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "brew bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Coffee Brew Ratio")
expect Str.contains(records(example(init(0))), "450 g")
expect Str.contains(stdio_view(example(init(0))), "Bloom: 60 g")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "brew 30 15"
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save v60")
    m3 = update(m2, 1, "brew 18 16")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load v60")
    m6 = update(m5, 1, "preset del v60")
    m2.ok and m4.ok and Str.contains(m4.message, "v60") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "brew 18 16")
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
    m3 = update(m2, 1, "brew 18 16")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "450 g") and Str.contains(cmp.message, "288 g")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "brew 18 16")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save v60")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:coffee-brew-ratio:preset:v60\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save v60")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "brew 18 16")
    m5 = update(m4, 1, "pin b")
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}

## Game oracle: the eight orders escalate and their exact doses and
## tolerances are stable (the finale is exact-only).
expect [order_exact(1), order_exact(2), order_exact(3), order_exact(4), order_exact(5), order_exact(6), order_exact(7), order_exact(8)] == [20, 25, 40, 60, 60, 80, 90, 100]
expect [order_tolerance(1), order_tolerance(2), order_tolerance(3), order_tolerance(4), order_tolerance(5), order_tolerance(6), order_tolerance(7), order_tolerance(8)] == [2, 2, 2, 1, 1, 1, 1, 0]

## Game oracle: a clean exact playthrough wins the campaign, then next restarts.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "brew 20")
    m3 = update(m2, 1, "brew 25")
    m4 = update(m3, 1, "brew 40")
    m5 = update(m4, 1, "brew 60")
    m6 = update(m5, 1, "brew 60")
    m7 = update(m6, 1, "brew 80")
    m8 = update(m7, 1, "brew 90")
    won = update(m8, 1, "brew 100")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m1.game_pick == 10 and m2.game_score == 160
        and won.game_status == 2 and won.game_score == 4360 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(m1), "[Play] [Brew] [+] [-] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(stdio_view(m1), "Order 1/8")
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0 and again.game_lives == 3
}

## Game oracle: too weak and too strong feedback, waste cost, DANGER on
## the last try, and a within-tolerance serve that still passes.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "brew 17")
    m3 = update(m2, 1, "brew 23")
    done = update(m3, 1, "brew 22")
    m2.game_tries == 2 and Str.contains(m2.message, "Too weak: 1 g short")
        and m3.game_tries == 1 and Str.contains(m3.message, "Too strong: 1 g over")
        and Str.contains(m3.message, "wasted $0.03")
        and Str.contains(m3.message, "DANGER: last try")
        and Str.contains(view(m3), "DANGER: last try on this order")
        and done.game_level == 2 and done.game_score == 100 and done.game_streak == 1
        and Str.contains(done.message, "within 2 g of exact")
}

## Game oracle: nine misses burn three lives and lose; next retries fresh.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "brew 1")
    m2 = update(m1, 1, "brew 1")
    m3 = update(m2, 1, "brew 1")
    m4 = update(m3, 1, "brew 1")
    m5 = update(m4, 1, "brew 1")
    m6 = update(m5, 1, "brew 1")
    m7 = update(m6, 1, "brew 1")
    m8 = update(m7, 1, "brew 1")
    lost = update(m8, 1, "brew 1")
    retry = update(lost, 1, "next")
    m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}

## Game oracle: key/word aliases, pick stepping, hint, one-step undo,
## refused next and calculator mid-order, invalid serves spend no try,
## and a bare-number serve.
expect {
    m1 = update(init(0), 1, "start")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "++")
    m4 = update(m3, 1, "down")
    m5 = update(m4, 1, "--")
    m6 = update(m5, 1, "hint")
    m7 = update(m6, 1, "undo")
    m8 = update(m7, 1, "guess 1")
    m9 = update(m8, 1, "undo")
    bad = update(m9, 1, "brew 0")
    bad2 = update(m9, 1, "brew abc")
    paused = update(m9, 1, "brew 30 15")
    refused = update(m9, 1, "next")
    done = update(m9, 1, "20")
    m5.game_pick == 10 and m6.game_hints == 1 and Str.contains(m6.message, "grams = water / ratio")
        and m7.game_hints == 0 and m7.game_pick == 10
        and m8.game_tries == 2 and Str.contains(m8.message, "Too weak")
        and m9.game_tries == 3 and m9.game_score == 0
        and !bad.ok and bad.game_tries == 3 and !bad2.ok and bad2.game_tries == 3
        and !paused.ok and paused.game_tries == 3 and paused.coffee == 0
        and !refused.ok and refused.game_level == 1
        and done.game_level == 2 and done.game_score == 160
}

## Game oracle: over-budget picks warn; hints cap at three and shave the
## award (100 + 50 for spare tries + 10 exact - 45 hints = 115).
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "brew 31")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    m6 = update(m5, 1, "hint")
    done = update(m6, 1, "brew 20")
    m2.game_tries == 2 and Str.contains(m2.message, "wasted $0.27")
        and Str.contains(view(m2), "Warning: your pick is over the bean budget")
        and Str.contains(m5.message, "serve 18-22 g")
        and m6.game_hints == 3 and Str.contains(m6.message, "No hints left")
        and done.game_level == 2 and done.game_score == 115
}

## Game oracle: snapshot round-trips calculator+game, game-only, and
## ws1+game states (undo state included); legacy snapshots still restore
## the plain calculator, corrupt game records and quit fall back cleanly.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "brew 20")
    g_snap = snapshot(g2)
    g_back = restore(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "brew 1")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot(h3)
    h_back = restore(h_snap)
    h_undone = update(h_back, 1, "undo")
    w1 = update(example(init(0)), 1, "preset save v60")
    w2 = update(w1, 1, "play")
    w3 = update(w2, 1, "brew 1")
    w_snap = snapshot(w3)
    w_back = restore(w_snap)
    quit = update(g1, 1, "quit")
    Str.starts_with(g_snap, "brew 30 15 game 2 160 ")
        and snapshot(g_back) == g_snap and g_back.game_level == 2 and g_back.coffee == 30
        and Str.starts_with(h_snap, "game 1 ") and snapshot(h_back) == h_snap
        and h_back.game_hints == 1 and h_undone.game_hints == 0
        and Str.starts_with(w_snap, "ws1\n") and snapshot(w_back) == w_snap
        and w_back.game_tries == 2 and w_back.coffee == 30
        and restore("brew 30 15") == example(init(0))
        and restore("game 9 0 3 3 10 0 0 1 0 0 0 0 10 0 0 0 0") == init(0)
        and quit.game_status == 0 and snapshot(quit) == "brew 30 15"
        and Str.contains(update(quit, 1, "score").message, "No game running")
}
