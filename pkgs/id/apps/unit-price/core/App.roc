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

display_lines : Model -> List(Str)
display_lines = |model| List.concat(lines(model), challenge_lines(model))

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "To compare prices per ounce, use each package’s weight in ounces. ${help} Challenge: challenge starts 5 rounds; answer a, answer b, or answer tie; hint costs 30 pts; next advances. ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match words {
    ["challenge"] => start_challenge(model)
    ["next"] => next_round(model)
    ["hint"] => use_hint(model)
    ["answer", pick] => answer_round(model, pick)
    _ => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

Model : {
    price_a : U64,
    price_b : U64,
    size_a : U64,
    size_b : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    challenge : Challenge,
}

## Arcade challenge state. Stage 0 means no game; stages 1-5 are the
## escalating rounds. The scenario for a stage is fixed (see scenario_for),
## so this record alone fully determines a game in progress.
Challenge : {
    stage : U64,
    score : U64,
    streak : U64,
    wins : U64,
    lives : U64,
    answered : Bool,
    hinted : Bool,
    done : Bool,
}

no_challenge : Challenge
no_challenge = { stage: 0, score: 0, streak: 0, wins: 0, lives: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False }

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
    challenge: no_challenge,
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
            challenge: model.challenge,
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
        Ok({ price_a: 0, price_b: 0, size_a: 0, size_b: 0, message: help, ok: Bool.True, workspace: model.workspace, challenge: model.challenge })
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
                challenge: model.challenge,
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
    if m.challenge == no_challenge {
        inner
    } else {
        saved_message = if Str.contains(m.message, "\n") { "" } else { m.message }
        "up2\n${encode_challenge(m)}\nmsg\t${saved_message}\n${inner}"
    }
}

## Legacy snapshots ("", "compare ...", "ws1\n...") restore exactly as
## before, with no challenge. A challenge wraps that same inner snapshot
## in an "up2" envelope carrying the challenge record, the ok flag and
## the one-line message, so a game survives a round trip exactly.
restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "up2\n") {
        parts = Str.split_on(text, "\n")
        inner = Str.join_with(List.drop_first(parts, 3), "\n")
        match decode_challenge(Commands.arg(parts, 1)) {
            Ok(saved) => {
                base = restore_body(inner)
                stored = Commands.arg(parts, 2)
                message = if Str.starts_with(stored, "msg\t") {
                    Str.from_utf8_lossy(List.drop_first(Str.to_utf8(stored), 4))
                } else {
                    ""
                }
                { ..base, challenge: saved.challenge, ok: saved.ok, message: if message == "" { challenge_message(saved.challenge) } else { message } }
            }
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "ws1\n") {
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

encode_challenge : Model -> Str
encode_challenge = |m| {
    c = m.challenge
    flag = |b| if b { "1" } else { "0" }
    "ch ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${flag(m.ok)}"
}

decode_challenge : Str -> Try({ challenge : Challenge, ok : Bool }, [BadState])
decode_challenge = |text| {
    words = Str.split_on(text, " ")
    num = |i| Portions.amount(Commands.arg(words, i), 0)
    stage = num(1)
    score = num(2)
    streak = num(3)
    wins = num(4)
    lives = num(5)
    answered = num(6)
    hinted = num(7)
    done = num(8)
    ok_flag = num(9)
    valid = Commands.arg(words, 0) == "ch" and List.len(words) == 10 and
        stage >= 1 and stage <= 5 and score != Portions.invalid and
        streak <= 5 and wins <= 5 and lives <= 3 and
        answered <= 1 and hinted <= 1 and done <= 1 and ok_flag <= 1
    if valid {
        Ok({
            challenge: { stage, score, streak, wins, lives, answered: answered == 1, hinted: hinted == 1, done: done == 1 },
            ok: ok_flag == 1,
        })
    } else {
        Err(BadState)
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

## Challenge mode: five deterministic rounds, margins shrink as the stage
## rises. Pick the cheaper package per unit (or tie) with answer a|b|tie.
## Correct answers earn points plus a streak bonus; wrong answers cost
## 50 pts and a life (three lives); a hint costs 30 pts once per round.

Scenario : { item : Str, price_a : U64, size_a : U64, price_b : U64, size_b : U64 }

scenario_for : U64 -> Scenario
scenario_for = |stage| match stage {
    1 => { item: "Cereal", price_a: 375, size_a: 12000, price_b: 650, size_b: 24000 }
    2 => { item: "Rice", price_a: 180, size_a: 12000, price_b: 390, size_b: 24000 }
    3 => { item: "Coffee", price_a: 200, size_a: 8000, price_b: 300, size_b: 12000 }
    4 => { item: "Detergent", price_a: 749, size_a: 50000, price_b: 1099, size_b: 75000 }
    _ => { item: "Trail mix", price_a: 671, size_a: 20000, price_b: 437, size_b: 13000 }
}

points_for : U64 -> U64
points_for = |stage| 100 + (stage - 1) * 50

correct_pick : Scenario -> Str
correct_pick = |sc| {
    left = sc.price_a * sc.size_b
    right = sc.price_b * sc.size_a
    if left == right { "tie" } else if left < right { "a" } else { "b" }
}

pick_label : Str -> Str
pick_label = |pick| match pick {
    "a" => "A"
    "b" => "B"
    _ => "Tie"
}

scenario_text : U64 -> Str
scenario_text = |stage| {
    sc = scenario_for(stage)
    "Round ${stage.to_str()} ${sc.item}: A $${fixed(sc.price_a, 100)} for ${(sc.size_a / 1000).to_str()} units vs B $${fixed(sc.price_b, 100)} for ${(sc.size_b / 1000).to_str()} units"
}

grade_for : U64 -> Str
grade_for = |wins| match wins {
    5 => "S"
    4 => "A"
    3 => "B"
    2 => "C"
    1 => "D"
    _ => "F"
}

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.done {
        "Challenge over: score ${c.score.to_str()}, wins ${c.wins.to_str()}/5, grade ${grade_for(c.wins)}. Type challenge to play again."
    } else {
        "${scenario_text(c.stage)}. Answer a, b, or tie (worth ${points_for(c.stage).to_str()} pts)."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    buttons = "[Challenge] [Answer A] [Answer B] [Answer Tie] [Next] [Hint] [Help] [Reset]"
    if c.stage == 0 {
        ["Goal: challenge = 5 rounds, pick the cheaper unit price!", buttons]
    } else if c.done {
        ["Challenge over: score ${c.score.to_str()} wins ${c.wins.to_str()}/5 grade ${grade_for(c.wins)}", buttons]
    } else {
        [
            "Goal: round ${c.stage.to_str()}/5 score ${c.score.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} - answer a, b, or tie!",
            scenario_text(c.stage),
            buttons,
        ]
    }
}

start_challenge : Model -> Model
start_challenge = |model| {
    fresh = { stage: 1, score: 0, streak: 0, wins: 0, lives: 3, answered: Bool.False, hinted: Bool.False, done: Bool.False }
    warning = if model.challenge.stage > 0 and !model.challenge.done {
        "Warning: restarting loses your score of ${model.challenge.score.to_str()}. "
    } else {
        ""
    }
    { ..model, ok: Bool.True, challenge: fresh, message: "${warning}${challenge_message(fresh)}" }
}

next_round : Model -> Model
next_round = |model| {
    c = model.challenge
    if c.stage == 0 {
        start_challenge(model)
    } else if c.done {
        { ..model, ok: Bool.True, message: challenge_message(c) }
    } else if !c.answered {
        { ..model, ok: Bool.False, message: "Danger: answer round ${c.stage.to_str()} first (answer a, b, or tie) - skipping is not allowed!" }
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False }
        { ..model, ok: Bool.True, challenge: advanced, message: "Margins shrink, stakes rise. ${challenge_message(advanced)}" }
    }
}

use_hint : Model -> Model
use_hint = |model| {
    c = model.challenge
    sc = scenario_for(c.stage)
    rates = "A is ${rate(sc.price_a, sc.size_a)}/unit, B is ${rate(sc.price_b, sc.size_b)}/unit."
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if c.hinted {
        { ..model, ok: Bool.True, message: "Hint (already paid): ${rates}" }
    } else {
        charged = { ..c, hinted: Bool.True, score: if c.score >= 30 { c.score - 30 } else { 0 } }
        { ..model, ok: Bool.True, challenge: charged, message: "Hint (-30 pts): ${rates} Score ${charged.score.to_str()}." }
    }
}

answer_round : Model, Str -> Model
answer_round = |model, pick| {
    c = model.challenge
    sc = scenario_for(c.stage)
    winner = correct_pick(sc)
    verdict = "${pick_label(winner)} wins: A ${rate(sc.price_a, sc.size_a)}/unit vs B ${rate(sc.price_b, sc.size_b)}/unit."
    if pick != "a" and pick != "b" and pick != "tie" {
        { ..model, ok: Bool.False, message: "Answer a, answer b, or answer tie." }
    } else if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if pick == winner {
        bonus = c.streak * 25
        gained = points_for(c.stage) + bonus
        won = { ..c, score: c.score + gained, streak: c.streak + 1, wins: c.wins + 1, answered: Bool.True, done: c.stage == 5 }
        tail = if won.done {
            "Challenge complete: grade ${grade_for(won.wins)}! Type challenge to play again."
        } else {
            "Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.True, challenge: won, message: "Correct! ${verdict} +${gained.to_str()} pts (streak bonus ${bonus.to_str()}). Score ${won.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        lost = { ..c, score: if c.score >= 50 { c.score - 50 } else { 0 }, streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 5 }
        tail = if lives == 0 {
            "Game over: grade ${grade_for(lost.wins)}. Type challenge to retry."
        } else if lost.done {
            "Challenge complete: grade ${grade_for(lost.wins)}. Type challenge to play again."
        } else if lives == 1 {
            "Danger: one life left! Type next for round ${(c.stage + 1).to_str()}."
        } else {
            "Lives left ${lives.to_str()}. Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.False, challenge: lost, message: "Wrong! ${verdict} -50 pts. Score ${lost.score.to_str()}. ${tail}" }
    }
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

## Challenge oracles: start, win, lose, escalate, hint, snapshot, full run.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.stage == 1 and m.challenge.lives == 3 and
        Str.contains(m.message, "Round 1 Cereal") and
        Str.contains(view(m), "Goal: round 1/5") and
        Str.contains(view(m), "[Challenge] [Answer A] [Answer B] [Answer Tie] [Next] [Hint] [Help] [Reset]")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer b")
    m2.ok and m2.challenge.score == 100 and m2.challenge.streak == 1 and
        m2.challenge.wins == 1 and Str.contains(m2.message, "Correct!")
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer b")
    m3 = update(m2, 1, "next")
    m4 = update(m3, 1, "answer b")
    !m4.ok and m4.challenge.lives == 2 and m4.challenge.score == 50 and
        m4.challenge.streak == 0 and Str.contains(m4.message, "Wrong!")
}
expect {
    m1 = update(init(0), 1, "challenge")
    blocked = update(m1, 1, "next")
    m2 = update(m1, 1, "answer b")
    m3 = update(m2, 1, "next")
    !blocked.ok and blocked.challenge.stage == 1 and
        m3.challenge.stage == 2 and Str.contains(m3.message, "Round 2 Rice")
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    m2 = update(m1, 1, "next")
    h1 = update(m2, 1, "hint")
    h2 = update(h1, 1, "hint")
    h1.ok and h1.challenge.score == 70 and Str.contains(h1.message, "Hint (-30 pts)") and
        h2.challenge.score == 70
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    m2 = update(m1, 1, "next")
    restore_body(snapshot_body(m2)) == m2 and Str.starts_with(snapshot_body(m2), "up2\n")
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer b")
    restore_body(snapshot_body(m2)) == m2 and lines(restore_body(snapshot_body(m2))) == lines(m2)
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    r2 = update(update(r1, 1, "next"), 1, "answer a")
    r3 = update(update(r2, 1, "next"), 1, "answer tie")
    r4 = update(update(r3, 1, "next"), 1, "answer b")
    r5 = update(update(r4, 1, "next"), 1, "answer a")
    r5.challenge.done and r5.challenge.wins == 5 and
        r5.challenge.score == 1250 and Str.contains(r5.message, "grade S") and
        restore_body(snapshot_body(r5)) == r5
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer a")
    r2 = update(update(r1, 1, "next"), 1, "answer b")
    r3 = update(update(r2, 1, "next"), 1, "answer a")
    r3.challenge.done and r3.challenge.lives == 0 and
        Str.contains(r3.message, "Game over") and Str.contains(r3.message, "grade F")
}
expect snapshot_body(init(0)) == "" and restore_body("compare 3.75 12.000 6.50 24.000").challenge.stage == 0
