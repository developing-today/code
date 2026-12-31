import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import util.WorkspaceLine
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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

## Calculator results are hidden while a round is unanswered, so a
## comparison entered before the game cannot leak the round's answer.
display_lines : Model -> List(Str)
display_lines = |model| List.concat(if active_round(model) { [] } else { lines(model) }, challenge_lines(model))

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
update = |model, _pid, raw| {
    words = input_words(raw)
    head_canon = if List.is_empty(words) { "" } else { canon_word(Commands.arg(words, 0)) }
    builtin = head_canon == "reset" or head_canon == "help" or head_canon == "example"
    if List.is_empty(words) {
        error_notice(model, "empty command. Type help.")
    } else if words == ["reset"] {
        reset_model(model)
    } else if builtin and words != [head_canon] {
        error_notice(model, "unknown command '${Commands.arg(words, 0)}'. Buttons list exact tokens; type help.")
    } else {
        Commands.dispatch(model, raw, 160, "To compare prices per ounce, use each package’s weight in ounces. ${help} Challenge: challenge starts 5 rounds; answer a, answer b, or answer tie; hint costs 30 pts on a debt tab that survives quit and reset; quit forfeits as a loss; next advances after answering. The Buttons row lists exact tokens that fire now. ${workspace_help}", { reset: init, example, apply: run_words })
    }
}

## Words of a raw line (spaces and tabs separate). Commands are exact:
## case, [brackets] and trailing punctuation are junk, never folded
## into a command. canon_word is used only to spot near-miss spellings
## of the host builtins (help/reset/example) so they ERROR instead of
## reaching the dispatcher.
input_words : Str -> List(Str)
input_words = |raw| List.keep_if(Str.split_on(Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b == 9 { 32 } else { b })), " "), |w| w != "")

canon_word : Str -> Str
canon_word = |word| Str.from_utf8_lossy(List.map(List.keep_if(Str.to_utf8(word), |b| b != 91 and b != 93 and b != 46 and b != 33 and b != 63), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Junk and inapplicable input: ERROR, and nothing but ok/message moves.
error_notice : Model, Str -> Model
error_notice = |model, message| { ..model, ok: Bool.False, message: "ERROR: ${message}" }

ensure_error : Model -> Model
ensure_error = |model| if !model.ok and !Str.starts_with(model.message, "ERROR:") {
    { ..model, message: "ERROR: ${model.message}" }
} else {
    model
}

active_round : Model -> Bool
active_round = |model| model.challenge.stage > 0 and !model.challenge.done and !model.challenge.answered

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    head = Commands.arg(words, 0)
    oracle = head == "compare" or head == "preset" or head == "presets" or head == "pin" or head == "undo" or head == "redo" or head == "export" or head == "history"
    if oracle and active_round(model) {
        error_notice(model, "calculator locked during round ${model.challenge.stage.to_str()} - no oracle! Answer a, b, or tie, or pay 30 pts for hint.")
    } else match words {
        ["challenge"] => start_challenge(model)
        ["play"] => start_challenge(model)
        ["start"] => start_challenge(model)
        ["next"] => next_round(model)
        ["continue"] => next_round(model)
        ["hint"] => use_hint(model)
        ["quit"] => quit_challenge(model)
        ["answer", pick] => answer_round(model, pick)
        ["pick", pick] => answer_round(model, pick)
        ["a"] => answer_round(model, head)
        ["b"] => answer_round(model, head)
        ["tie"] => answer_round(model, head)
        _ => if workspace_head(head) {
            if !valid_workspace_shape(words) {
                error_notice(model, "malformed '${head}' command. ${workspace_help}")
            } else {
                match apply_workspace(model, words) {
                    Handled(next) => ensure_error(next)
                    NotWorkspace => if head == "compare" {
                        apply(model, words)
                    } else {
                        error_notice(model, "Unknown command '${head}'. ${help}")
                    }
                }
            }
        } else {
            error_notice(model, "Unknown command '${head}'. ${help}")
        }
    }
}

workspace_head : Str -> Bool
workspace_head = |head| head == "compare" or head == "preset" or head == "presets" or head == "pin" or head == "undo" or head == "redo" or head == "export" or head == "history"

## Exact shapes only: workspace junk ERRORs here, before the workspace
## layer can mutate anything.
valid_workspace_shape : List(Str) -> Bool
valid_workspace_shape = |words| {
    head = Commands.arg(words, 0)
    arg1 = Commands.arg(words, 1)
    n = List.len(words)
    if head == "presets" or head == "undo" or head == "redo" {
        n == 1
    } else if head == "history" {
        n == 1 or words == ["history", "clear"]
    } else if head == "pin" {
        n == 2 and (arg1 == "a" or arg1 == "b")
    } else if head == "export" {
        n == 2 and (arg1 == "csv" or arg1 == "md" or arg1 == "json" or arg1 == "graph")
    } else if head == "preset" {
        n == 3 and (arg1 == "save" or arg1 == "load" or arg1 == "del")
    } else if head == "compare" {
        n == 1 or n == 5
    } else {
        Bool.False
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

## Arcade challenge state. Stage 0 means no game in progress (the meta
## fields attempt/debt/tier/ease_next/played/seed still persist there,
## so quit/reset cannot launder a hint tab or replay a memorised board);
## stages 1-5 are the rounds. attempt+seed+tier+ease determine the
## scenarios (see scenario_for), so this record alone fully determines
## a game in progress. ease marks an eased game (4 lives, wider margins,
## grade capped at A); ease_next is the pending easing after a loss.
Challenge : {
    stage : U64,
    score : U64,
    streak : U64,
    wins : U64,
    lives : U64,
    answered : Bool,
    hinted : Bool,
    done : Bool,
    attempt : U64,
    debt : U64,
    hints : U64,
    tier : U64,
    ease : Bool,
    ease_next : Bool,
    played : Bool,
    forfeited : Bool,
    seed : U64,
}

no_challenge : Challenge
no_challenge = { stage: 0, score: 0, streak: 0, wins: 0, lives: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False, attempt: 0, debt: 0, hints: 0, tier: 0, ease: Bool.False, ease_next: Bool.False, played: Bool.False, forfeited: Bool.False, seed: 0 }

title = "Unit Price"
app_id = "unit-price"
help = "Enter both prices and sizes in the same unit. Try compare 3.75 12 6.50 24"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |seed| {
    price_a: 0,
    price_b: 0,
    size_a: 0,
    size_b: 0,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
    challenge: { ..no_challenge, seed: seed % 100003 },
}

example : Model -> Model
example = |model| if active_round(model) {
    error_notice(model, "calculator locked during round ${model.challenge.stage.to_str()} - no oracle! Answer a, b, or tie, or pay 30 pts for hint.")
} else {
    apply(model, ["compare", "3.75", "12", "6.50", "24"])
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    price_a = Portions.amount(Commands.arg(words, 1), 2)
    size_a = Portions.amount(Commands.arg(words, 2), 3)
    price_b = Portions.amount(Commands.arg(words, 3), 2)
    size_b = Portions.amount(Commands.arg(words, 4), 3)
    if Commands.arg(words, 0) != "compare" {
        error_notice(model, "Unknown command '${Commands.arg(words, 0)}'. ${help}")
    } else if List.len(words) != 5 {
        error_notice(model, "compare needs price and size for both packages. ${help}")
    } else if price_a == Portions.invalid or price_b == Portions.invalid {
        error_notice(model, "Enter prices from 0 to 999999.99.")
    } else if size_a == 0 or size_b == 0 or size_a == Portions.invalid or size_b == Portions.invalid {
        error_notice(model, "Enter sizes from 0.001 to 999999.999.")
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
    if m.challenge == no_challenge {
        inner
    } else {
        saved_message = if Str.contains(m.message, "\n") { "" } else { m.message }
        header = if legacy_representable(m.challenge) { "up2\n${encode_challenge(m)}" } else { "up3\n${encode_challenge2(m)}" }
        "${header}\nmsg\t${saved_message}\n${inner}"
    }
}

## A challenge whose meta fields are all at their legacy defaults still
## serialises as the old up2 envelope, byte for byte. Anything else
## (attempt, debt tab, tier, easing, forfeit, seed, idle meta) uses the
## additive up3 envelope. Legacy snapshots ("", "compare ...", "ws1\n...",
## "up2\n...") restore exactly as before.
legacy_representable : Challenge -> Bool
legacy_representable = |c| c.stage >= 1 and c.attempt == 0 and c.debt == 0 and
    c.tier == 0 and !c.ease and !c.ease_next and c.played and !c.forfeited and
    c.seed == 0 and c.hints == (if c.hinted { 1 } else { 0 })

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "up2\n") or Str.starts_with(text, "up3\n") {
        parts = Str.split_on(text, "\n")
        inner = Str.join_with(List.drop_first(parts, 3), "\n")
        decoded = if Str.starts_with(text, "up2\n") {
            decode_challenge(Commands.arg(parts, 1))
        } else {
            decode_challenge2(Commands.arg(parts, 1))
        }
        match decoded {
            Ok(saved) => {
                base = restore(inner)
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

encode_challenge2 : Model -> Str
encode_challenge2 = |m| {
    c = m.challenge
    flag = |b| if b { "1" } else { "0" }
    "ch2 ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${flag(m.ok)} ${c.attempt.to_str()} ${c.debt.to_str()} ${c.hints.to_str()} ${c.tier.to_str()} ${flag(c.ease)} ${flag(c.ease_next)} ${flag(c.played)} ${flag(c.forfeited)} ${c.seed.to_str()}"
}

decode_challenge : Str -> Try({ challenge : Challenge, ok : Bool }, [BadState])
decode_challenge = |text| {
    words = Str.split_on(text, " ")
    num = |i| Portions.amount(Commands.arg(words, i), 0)
    c = { ..no_challenge, stage: num(1), score: num(2), streak: num(3), wins: num(4), lives: num(5), answered: num(6) == 1, hinted: num(7) == 1, done: num(8) == 1, hints: num(7), played: Bool.True }
    bounded = List.len(words) == 10 and num(6) <= 1 and num(7) <= 1 and num(8) <= 1 and num(9) <= 1
    if Commands.arg(words, 0) == "ch" and bounded and c.stage >= 1 and valid_challenge(c) {
        Ok({ challenge: c, ok: num(9) == 1 })
    } else {
        Err(BadState)
    }
}

decode_challenge2 : Str -> Try({ challenge : Challenge, ok : Bool }, [BadState])
decode_challenge2 = |text| {
    words = Str.split_on(text, " ")
    num = |i| Portions.amount(Commands.arg(words, i), 0)
    c = { stage: num(1), score: num(2), streak: num(3), wins: num(4), lives: num(5), answered: num(6) == 1, hinted: num(7) == 1, done: num(8) == 1, attempt: num(10), debt: num(11), hints: num(12), tier: num(13), ease: num(14) == 1, ease_next: num(15) == 1, played: num(16) == 1, forfeited: num(17) == 1, seed: num(18) }
    bounded = List.len(words) == 19 and num(6) <= 1 and num(7) <= 1 and num(8) <= 1 and num(9) <= 1 and
        num(14) <= 1 and num(15) <= 1 and num(16) <= 1 and num(17) <= 1
    if Commands.arg(words, 0) == "ch2" and bounded and valid_challenge(c) {
        Ok({ challenge: c, ok: num(9) == 1 })
    } else {
        Err(BadState)
    }
}

## Most points the wins could have earned: the wins assumed to be the
## latest, highest-value rounds, all consecutive for the streak bonus.
top_points : U64, U64, U64 -> U64
top_points = |wins, rounds_done, tier| if wins == 0 {
    0
} else {
    points_for(rounds_done, tier) + top_points(wins - 1, rounds_done - 1, tier)
}

max_gains : U64, U64, U64 -> U64
max_gains = |wins, rounds_done, tier| top_points(wins, rounds_done, tier) + 25 * wins * (if wins == 0 { 0 } else { wins - 1 }) / 2

## Snapshot forgery bounds. Every field is capped before any arithmetic
## touches it (no U64 overflow on forged values), then the record must
## be reachable: lives match losses, done matches its causes, and
## score + 30*hints <= max_gains + debt (hint costs are paid from score
## or sit on the debt tab; earnings repay debt before banking).
valid_challenge : Challenge -> Bool
valid_challenge = |c| {
    capped = c.stage <= 5 and c.score <= 10000 and c.streak <= 5 and c.wins <= 5 and
        c.lives <= 4 and c.attempt <= 1000000 and c.debt <= 10000 and c.hints <= 5 and
        c.tier <= 5 and c.seed <= 100002
    if !capped {
        Bool.False
    } else if c.stage == 0 {
        c.score == 0 and c.streak == 0 and c.wins == 0 and c.lives == 0 and
            !c.answered and !c.hinted and !c.done and c.hints == 0 and
            !c.ease and !c.forfeited and
            (c.played or (c.attempt == 0 and c.debt == 0 and c.tier == 0 and !c.ease_next))
    } else {
        rounds_done = c.stage - 1 + (if c.answered { 1 } else { 0 })
        losses = if c.wins <= rounds_done { rounds_done - c.wins } else { 99 }
        start_lives = if c.ease { 4 } else { 3 }
        c.played and c.wins <= rounds_done and losses <= start_lives and
            c.lives + losses == start_lives and
            c.done == (c.lives == 0 or (c.stage == 5 and c.answered) or c.forfeited) and
            (!c.forfeited or c.done) and (!c.ease_next or (c.done and !c.forfeited and c.wins <= 2)) and
            c.streak <= c.wins and (losses > 0 or c.streak == c.wins) and
            (c.wins > 0 or (c.score == 0 and c.streak == 0)) and
            c.hints <= rounds_done + (if c.hinted and !c.answered { 1 } else { 0 }) and
            (!c.hinted or c.hints >= 1) and
            c.debt <= 30 * c.hints and (c.debt == 0 or c.score == 0) and
            c.score + 30 * c.hints <= max_gains(c.wins, rounds_done, c.tier) + c.debt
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

## Challenge mode: five rounds, margins shrink as the stage rises.
## Pick the cheaper package per unit (or tie) with answer a|b|tie.
## Correct answers earn points plus a streak bonus (earnings repay any
## hint debt first); wrong answers cost 50 pts and a life. A hint costs
## 30 pts once per round, on the debt tab if the score cannot cover it;
## the tab survives quit, reset and restore. The first game on seed 0
## is the legacy fixed board; every later attempt (and any seeded game)
## deals a fresh board from attempt+seed, so restarts cannot replay a
## memorised tape. Winning (3+ wins) raises the tier - tighter margins,
## +10 pts per round per tier; losing eases the next game (4 lives,
## wider margins, grade capped at A). Quit/reset mid-game forfeits as
## a loss with no easing.

Scenario : { item : Str, price_a : U64, size_a : U64, price_b : U64, size_b : U64 }

legacy_scenario : U64 -> Scenario
legacy_scenario = |stage| match stage {
    1 => { item: "Pasta", price_a: 289, size_a: 16000, price_b: 499, size_b: 32000 }
    2 => { item: "Rice", price_a: 180, size_a: 12000, price_b: 390, size_b: 24000 }
    3 => { item: "Coffee", price_a: 200, size_a: 8000, price_b: 300, size_b: 12000 }
    4 => { item: "Detergent", price_a: 749, size_a: 50000, price_b: 1099, size_b: 75000 }
    _ => { item: "Trail mix", price_a: 671, size_a: 20000, price_b: 437, size_b: 13000 }
}

item_for : U64 -> Str
item_for = |n| match n % 8 {
    0 => "Pasta"
    1 => "Rice"
    2 => "Coffee"
    3 => "Detergent"
    4 => "Trail mix"
    5 => "Oats"
    6 => "Beans"
    _ => "Soap"
}

scenario_for : Challenge -> Scenario
scenario_for = |c| {
    if c.attempt == 0 and c.seed == 0 and c.tier == 0 and !c.ease {
        legacy_scenario(c.stage)
    } else {
        h0 = (c.seed * 7919 + (c.attempt + 1) * 104729 + c.stage * 1299709) % 1000003
        h1 = (h0 * 48271 + 12345) % 1000003
        h2 = (h1 * 48271 + 12345) % 1000003
        h3 = (h2 * 48271 + 12345) % 1000003
        size_a = 8 + h1 % 21
        size_b = size_a + 4 + h2 % 17
        rate_cents = 14 + h3 % 38
        base_margin = match c.stage {
            1 => 140
            2 => 100
            3 => 70
            4 => 45
            _ => 25
        }
        margin = if c.ease { base_margin * 2 } else { base_margin * (10 - c.tier) / 10 }
        tie = h1 % 5 == 0
        price_a = if tie { rate_cents * size_a } else { rate_cents * size_a + h3 % 11 }
        raw_b = if tie {
            rate_cents * size_b
        } else if h2 % 2 == 0 {
            rate_cents * size_b * (1000 - margin) / 1000
        } else {
            rate_cents * size_b * (1000 + margin) / 1000
        }
        price_b = if !tie and price_a * size_b == raw_b * size_a { raw_b + 1 } else { raw_b }
        { item: item_for(h1 + c.stage), price_a, size_a: size_a * 1000, price_b, size_b: size_b * 1000 }
    }
}

points_for : U64, U64 -> U64
points_for = |stage, tier| 100 + (stage - 1) * 50 + tier * 10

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

scenario_text : Challenge -> Str
scenario_text = |c| {
    sc = scenario_for(c)
    "Round ${c.stage.to_str()} ${sc.item}: A $${fixed(sc.price_a, 100)} for ${(sc.size_a / 1000).to_str()} units vs B $${fixed(sc.price_b, 100)} for ${(sc.size_b / 1000).to_str()} units"
}

## S needs a flawless, hint-free, debt-free, uneased game; a forfeit
## grades F. Every band S-F is reachable on wins 5/4/3/2/1/0.
grade_for : Challenge -> Str
grade_for = |c| {
    if c.forfeited {
        "F"
    } else {
        match c.wins {
            5 => if c.hints == 0 and c.debt == 0 and !c.ease { "S" } else { "A" }
            4 => "A"
            3 => "B"
            2 => "C"
            1 => "D"
            _ => "F"
        }
    }
}

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.stage == 0 {
        "GOAL: challenge starts 5 rounds - pick the cheaper unit price. Debt tab ${c.debt.to_str()} pts carries into the next game."
    } else if c.done {
        "Challenge over: score ${c.score.to_str()}, wins ${c.wins.to_str()}/5, grade ${grade_for(c)}. Type challenge to play again."
    } else {
        "${scenario_text(c)}. Answer a, b, or tie (worth ${points_for(c.stage, c.tier).to_str()} pts)."
    }
}

## Verbatim tokens that fire in the current state, for the
## default-controls deck, text box and Quake terminal. No brackets,
## no dead labels: a listed token always does something.
buttons_for : Model -> Str
buttons_for = |model| {
    c = model.challenge
    pin = if model.size_a == 0 { "" } else { " | pin a | pin b" }
    if active_round(model) {
        "Buttons: answer a | answer b | answer tie | hint | quit | help | reset"
    } else if c.stage > 0 and !c.done {
        "Buttons: next | quit | example | help | reset | presets | history | export csv${pin}"
    } else {
        "Buttons: challenge | example | help | reset | presets | history | export csv${pin}"
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    buttons = buttons_for(model)
    if c.stage == 0 {
        ease_note = if c.ease_next { ", next game eased (4 lives, grade capped at A)" } else { "" }
        [
            "GOAL: challenge = 5 rounds, pick the cheaper unit price (or tie)!",
            "DANGER: wrong answers cost a life; hint debt (${c.debt.to_str()} pts on tab) survives quit and reset.",
            "SCORE: 0 pts, tier ${c.tier.to_str()}${ease_note}",
            "GRADE: none yet - S needs 5 wins with no hints, A/B/C/D/F on 4/3/2/1/0 wins",
            buttons,
        ]
    } else if c.done {
        outcome = if c.forfeited { "forfeited - recorded as a loss" } else if c.wins >= 3 { "challenge won" } else { "challenge lost" }
        ease_note = if c.ease_next { ", next game eased" } else { "" }
        [
            "GOAL: ${outcome} (${c.wins.to_str()}/5 rounds)",
            "DANGER: debt tab ${c.debt.to_str()} pts carries into the next game; next board is a fresh deal.",
            "SCORE: ${c.score.to_str()} pts, streak ${c.streak.to_str()}, lives ${c.lives.to_str()}, next tier ${c.tier.to_str()}${ease_note}",
            "GRADE: ${grade_for(c)}",
            buttons,
        ]
    } else {
        danger = if c.lives == 1 and !c.answered {
            "one life left - a wrong answer ends the game!"
        } else if c.debt > 0 {
            "debt tab ${c.debt.to_str()} pts - earnings repay it before banking."
        } else {
            "margins shrink each round; hint costs 30 pts on the tab."
        }
        cap_note = if c.hints > 0 or c.ease { " (capped at A)" } else { " (S still live)" }
        [
            "GOAL: round ${c.stage.to_str()}/5 - answer a, b, or tie for the cheaper unit price!",
            scenario_text(c),
            "DANGER: ${danger}",
            "SCORE: ${c.score.to_str()} pts, streak ${c.streak.to_str()}, lives ${c.lives.to_str()}, tier ${c.tier.to_str()}, debt ${c.debt.to_str()} pts",
            "GRADE: in progress, ${c.wins.to_str()} wins so far${cap_note}",
            buttons,
        ]
    }
}

start_challenge : Model -> Model
start_challenge = |model| {
    c = model.challenge
    if c.stage > 0 and !c.done {
        error_notice(model, "a challenge is already in progress - answer, quit (forfeit), or reset (forfeit) first.")
    } else {
        fresh = { stage: 1, score: 0, streak: 0, wins: 0, lives: if c.ease_next { 4 } else { 3 }, answered: Bool.False, hinted: Bool.False, done: Bool.False, attempt: if c.played { c.attempt + 1 } else { 0 }, debt: c.debt, hints: 0, tier: c.tier, ease: c.ease_next, ease_next: Bool.False, played: Bool.True, forfeited: Bool.False, seed: c.seed }
        note = if fresh.debt > 0 {
            " Debt tab ${fresh.debt.to_str()} pts carried in - earnings repay it first."
        } else if fresh.ease {
            " Eased game: 4 lives, wider margins, grade capped at A."
        } else if fresh.tier > 0 {
            " Tier ${fresh.tier.to_str()}: tighter margins, richer rounds."
        } else {
            ""
        }
        { ..model, ok: Bool.True, challenge: fresh, message: "${challenge_message(fresh)}${note}" }
    }
}

## Quit and mid-game reset forfeit: recorded as a loss (grade F), no
## easing, debt tab and attempt survive into the next deal.
quit_challenge : Model -> Model
quit_challenge = |model| {
    c = model.challenge
    if c.stage == 0 or c.done {
        error_notice(model, "no round in play to quit. Type challenge to start.")
    } else {
        forfeited = { ..c, done: Bool.True, forfeited: Bool.True, streak: 0, ease_next: Bool.False }
        { ..model, ok: Bool.False, challenge: forfeited, message: "Forfeit recorded as a loss: GRADE F, score ${c.score.to_str()} pts, debt tab ${c.debt.to_str()} pts carries on. Type challenge for a fresh board." }
    }
}

reset_model : Model -> Model
reset_model = |model| {
    c = model.challenge
    idle = { ..no_challenge, attempt: c.attempt, debt: c.debt, tier: c.tier, ease_next: if c.stage > 0 and !c.done { Bool.False } else { c.ease_next }, played: c.played, seed: c.seed }
    note = if c.stage > 0 and !c.done {
        "Reset forfeits the game in progress - recorded as a loss, no easing."
    } else {
        "Reset."
    }
    { price_a: 0, price_b: 0, size_a: 0, size_b: 0, message: "${note} Debt tab ${idle.debt.to_str()} pts and tier ${idle.tier.to_str()} carry on. ${help}", ok: Bool.True, workspace: empty_workspace, challenge: idle }
}

next_round : Model -> Model
next_round = |model| {
    c = model.challenge
    if c.stage == 0 or c.done {
        error_notice(model, "nothing to advance - type challenge to start a game.")
    } else if !c.answered {
        error_notice(model, "answer round ${c.stage.to_str()} first (answer a, b, or tie) - skipping is not allowed!")
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False }
        { ..model, ok: Bool.True, challenge: advanced, message: "Margins shrink, stakes rise. ${challenge_message(advanced)}" }
    }
}

use_hint : Model -> Model
use_hint = |model| {
    c = model.challenge
    sc = scenario_for(c)
    rates = "A is ${rate(sc.price_a, sc.size_a)}/unit, B is ${rate(sc.price_b, sc.size_b)}/unit."
    if c.stage == 0 or c.done {
        error_notice(model, "no round in play. Type challenge to start.")
    } else if c.answered {
        error_notice(model, "round ${c.stage.to_str()} is already answered. Type next.")
    } else if c.hinted {
        { ..model, ok: Bool.True, message: "Hint (already paid): ${rates}" }
    } else {
        paid = if c.score >= 30 { 30 } else { c.score }
        charged = { ..c, hinted: Bool.True, hints: c.hints + 1, score: c.score - paid, debt: c.debt + (30 - paid) }
        tab = if charged.debt > 0 { ", ${charged.debt.to_str()} pts on the debt tab" } else { "" }
        { ..model, ok: Bool.True, challenge: charged, message: "Hint (-30 pts${tab}): ${rates} Score ${charged.score.to_str()}." }
    }
}

## Apply the end-of-game ladder: a win raises the tier, a loss eases
## the next game. Forfeits never reach here (no easing for quitting).
finish_game : Challenge -> Challenge
finish_game = |c| {
    if c.wins >= 3 {
        { ..c, tier: if c.tier >= 5 { 5 } else { c.tier + 1 }, ease_next: Bool.False }
    } else {
        { ..c, ease_next: Bool.True }
    }
}

answer_round : Model, Str -> Model
answer_round = |model, pick| {
    c = model.challenge
    sc = scenario_for(c)
    winner = correct_pick(sc)
    verdict = "${pick_label(winner)} wins: A ${rate(sc.price_a, sc.size_a)}/unit vs B ${rate(sc.price_b, sc.size_b)}/unit."
    if pick != "a" and pick != "b" and pick != "tie" {
        error_notice(model, "answer a, answer b, or answer tie.")
    } else if c.stage == 0 or c.done {
        error_notice(model, "no round in play. Type challenge to start.")
    } else if c.answered {
        error_notice(model, "round ${c.stage.to_str()} is already answered. Type next.")
    } else if pick == winner {
        bonus = c.streak * 25
        gained = points_for(c.stage, c.tier) + bonus
        repaid = if c.debt >= gained { gained } else { c.debt }
        settled = { ..c, score: c.score + gained - repaid, debt: c.debt - repaid, streak: c.streak + 1, wins: c.wins + 1, answered: Bool.True, done: c.stage == 5 }
        won = if settled.done { finish_game(settled) } else { settled }
        tail = if won.done {
            "Challenge complete: grade ${grade_for(won)}! Type challenge to play again."
        } else {
            "Type next for round ${(c.stage + 1).to_str()}."
        }
        tab = if repaid > 0 { " (${repaid.to_str()} pts repaid the debt tab)" } else { "" }
        { ..model, ok: Bool.True, challenge: won, message: "Correct! ${verdict} +${gained.to_str()} pts (streak bonus ${bonus.to_str()})${tab}. Score ${won.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        settled = { ..c, score: if c.score >= 50 { c.score - 50 } else { 0 }, streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 5 }
        lost = if settled.done { finish_game(settled) } else { settled }
        tail = if lives == 0 {
            "Game over: grade ${grade_for(lost)}. Type challenge to retry eased."
        } else if lost.done {
            "Challenge complete: grade ${grade_for(lost)}. Type challenge to play again."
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
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Unit Price")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "compare 3.75 12.000 6.50 24.000"
expect lines(restore("compare 3.75 12.000 6.50 24.000")) == ["B costs less per unit", "A costs $0.3125 per unit", "B costs $0.2708 per unit"]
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
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}

## Challenge oracles: start, win, lose, escalate, hint, snapshot, full run.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.stage == 1 and m.challenge.lives == 3 and
        Str.contains(m.message, "Round 1 Pasta") and
        Str.contains(view(m), "GOAL: round 1/5") and
        Str.contains(view(m), "DANGER:") and Str.contains(view(m), "SCORE: 0 pts") and
        Str.contains(view(m), "GRADE: in progress") and
        Str.contains(view(m), "Buttons: answer a | answer b | answer tie | hint | quit | help | reset")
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
    restore(snapshot(m2)) == m2 and Str.starts_with(snapshot(m2), "up2\n")
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer b")
    restore(snapshot(m2)) == m2 and lines(restore(snapshot(m2))) == lines(m2)
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    r2 = update(update(r1, 1, "next"), 1, "answer a")
    r3 = update(update(r2, 1, "next"), 1, "answer tie")
    r4 = update(update(r3, 1, "next"), 1, "answer b")
    r5 = update(update(r4, 1, "next"), 1, "answer a")
    r5.challenge.done and r5.challenge.wins == 5 and
        r5.challenge.score == 1250 and Str.contains(r5.message, "grade S") and
        restore(snapshot(r5)) == r5
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer a")
    r2 = update(update(r1, 1, "next"), 1, "answer b")
    r3 = update(update(r2, 1, "next"), 1, "answer a")
    r3.challenge.done and r3.challenge.lives == 0 and
        Str.contains(r3.message, "Game over") and Str.contains(r3.message, "grade F")
}
expect snapshot(init(0)) == "" and restore("compare 3.75 12.000 6.50 24.000").challenge.stage == 0

## Second-pass oracles: exact tokens only (bracket/case/punctuation
## junk ERRORs with zero state change), hint debt tab, no oracle,
## forged snapshots rejected, unknown feedback. Behaviour changed on
## purpose from the first pass: capitalised/bracketed commands no
## longer fold into commands, hint at score 0 goes on the tab instead
## of being refused, and next no longer starts a game.
expect {
    m1 = update(init(0), 1, "Challenge")
    m2 = update(init(0), 1, "[challenge]")
    m3 = update(update(init(0), 1, "challenge"), 1, "[answer b]")
    m4 = update(update(init(0), 1, "challenge"), 1, "Answer B")
    m5 = update(update(init(0), 1, "challenge"), 1, "answer b!")
    !m1.ok and !m2.ok and m1.challenge.stage == 0 and m2.challenge.stage == 0 and
        Str.starts_with(m1.message, "ERROR:") and Str.starts_with(m3.message, "ERROR:") and
        !m3.challenge.answered and !m4.challenge.answered and !m5.challenge.answered and
        m3.challenge.score == 0 and m4.challenge.score == 0 and m5.challenge.score == 0
}
expect {
    m1 = update(init(0), 1, "challenge")
    h = update(m1, 1, "hint")
    a = update(h, 1, "answer b")
    h.ok and h.challenge.score == 0 and h.challenge.debt == 30 and h.challenge.hinted and
        Str.contains(h.message, "debt tab") and
        a.challenge.score == 70 and a.challenge.debt == 0 and
        Str.contains(a.message, "repaid the debt tab")
}
expect {
    m1 = update(init(0), 1, "challenge")
    calc = update(m1, 1, "compare 2.89 16 4.99 32")
    ex = update(m1, 1, "example")
    un = update(m1, 1, "undo")
    !calc.ok and !ex.ok and !un.ok and
        Str.starts_with(calc.message, "ERROR:") and
        Str.contains(calc.message, "calculator locked") and
        calc.challenge == m1.challenge and lines(calc) == []
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    !Str.contains(view(m1), "B costs less per unit") and
        Str.contains(view(m1), "Round 1 Pasta")
}
expect restore("up2\nch 5 9999 5 5 3 0 0 0 1\nmsg\t\n") == init(0)
expect restore("up2\nch 5 0 0 0 0 1 0 0 1\nmsg\t\n") == init(0)
expect restore("up2\nch 1 0 0 0 3 0 1 0 1\nmsg\t\n") == init(0)
expect restore("up2\nch 2 100 1 1 2 0 0 0 1\nmsg\t\n") == init(0)
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "b")
    r2 = update(update(r1, 1, "next"), 1, "a")
    r3 = update(update(r2, 1, "next"), 1, "tie")
    r4 = update(update(r3, 1, "next"), 1, "b")
    r5 = update(update(r4, 1, "next"), 1, "a")
    blocked = update(r5, 1, "next")
    again = update(r5, 1, "challenge")
    r5.challenge.done and r5.challenge.score == 1250 and r5.challenge.tier == 1 and
        !blocked.ok and Str.starts_with(blocked.message, "ERROR:") and blocked.challenge == r5.challenge and
        again.challenge.stage == 1 and again.challenge.score == 0 and
        again.challenge.lives == 3 and again.challenge.attempt == 1 and
        again.challenge.tier == 1 and !again.challenge.done and
        scenario_text(again.challenge) != "Round 1 Pasta: A $2.89 for 16 units vs B $4.99 for 32 units"
}
expect {
    m1 = update(init(0), 1, "challenge")
    bad = update(m1, 1, "frobnicate")
    !bad.ok and Str.starts_with(bad.message, "ERROR:") and
        Str.contains(bad.message, "Unknown command 'frobnicate'") and
        bad.challenge == m1.challenge and !bad.challenge.answered
}

## Arcade-quarter oracles: state-aware buttons, quit/reset forfeits,
## debt surviving quit/reset/restore, escalation and easing, grade
## cap, generated boards played to a win and a loss, workspace junk,
## inapplicable input, tighter snapshot forgery bounds.
expect {
    idle = view(init(0))
    active = view(update(init(0), 1, "challenge"))
    answered = view(update(update(init(0), 1, "challenge"), 1, "answer b"))
    Str.contains(idle, "GOAL:") and Str.contains(idle, "DANGER:") and
        Str.contains(idle, "SCORE:") and Str.contains(idle, "GRADE:") and
        Str.contains(idle, "Buttons: challenge | example | help | reset | presets | history | export csv") and
        Str.contains(active, "Buttons: answer a | answer b | answer tie | hint | quit | help | reset") and
        Str.contains(answered, "Buttons: next | quit | example | help | reset | presets | history | export csv")
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "hint")
    q = update(m1, 1, "quit")
    again = update(q, 1, "challenge")
    !q.ok and q.challenge.done and q.challenge.forfeited and
        Str.contains(q.message, "recorded as a loss") and Str.contains(view(q), "GRADE: F") and
        again.challenge.attempt == 1 and again.challenge.debt == 30 and
        !again.challenge.ease and again.challenge.lives == 3
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "hint")
    r = update(m1, 1, "reset")
    again = update(r, 1, "challenge")
    junk = update(m1, 1, "[reset]")
    r.challenge.stage == 0 and r.challenge.debt == 30 and r.challenge.played and
        restore(snapshot(r)) == r and Str.starts_with(snapshot(r), "up3\n") and
        again.challenge.attempt == 1 and again.challenge.debt == 30 and
        !junk.ok and Str.starts_with(junk.message, "ERROR:") and junk.challenge == m1.challenge
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "hint")
    restored = restore(snapshot(m1))
    Str.starts_with(snapshot(m1), "up3\n") and restored == m1 and restored.challenge.debt == 30
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer a")
    r2 = update(update(r1, 1, "next"), 1, "answer b")
    r3 = update(update(r2, 1, "next"), 1, "answer a")
    again = update(r3, 1, "challenge")
    r3.challenge.done and r3.challenge.ease_next and
        again.challenge.ease and again.challenge.lives == 4 and again.challenge.attempt == 1
}
expect {
    h = update(update(init(0), 1, "challenge"), 1, "hint")
    r1 = update(h, 1, "answer b")
    r2 = update(update(r1, 1, "next"), 1, "answer a")
    r3 = update(update(r2, 1, "next"), 1, "answer tie")
    r4 = update(update(r3, 1, "next"), 1, "answer b")
    r5 = update(update(r4, 1, "next"), 1, "answer a")
    r5.challenge.wins == 5 and r5.challenge.score == 1220 and
        grade_for(r5.challenge) == "A" and Str.contains(view(r5), "GRADE: A")
}
expect {
    g1 = update(update(update(init(0), 1, "challenge"), 1, "quit"), 1, "challenge")
    p1 = correct_pick(scenario_for(g1.challenge))
    a1 = update(g1, 1, "answer ${p1}")
    g2 = update(a1, 1, "next")
    p2 = correct_pick(scenario_for(g2.challenge))
    a2 = update(g2, 1, "answer ${p2}")
    g3 = update(a2, 1, "next")
    p3 = correct_pick(scenario_for(g3.challenge))
    a3 = update(g3, 1, "answer ${p3}")
    g4 = update(a3, 1, "next")
    p4 = correct_pick(scenario_for(g4.challenge))
    a4 = update(g4, 1, "answer ${p4}")
    g5 = update(a4, 1, "next")
    p5 = correct_pick(scenario_for(g5.challenge))
    a5 = update(g5, 1, "answer ${p5}")
    g1.challenge.attempt == 1 and a5.challenge.done and a5.challenge.wins == 5 and
        grade_for(a5.challenge) == "S" and restore(snapshot(a5)) == a5
}
expect {
    g1 = update(update(update(init(0), 1, "challenge"), 1, "quit"), 1, "challenge")
    wrong = if correct_pick(scenario_for(g1.challenge)) == "a" { "b" } else { "a" }
    a1 = update(g1, 1, "answer ${wrong}")
    g2 = update(a1, 1, "next")
    wrong2 = if correct_pick(scenario_for(g2.challenge)) == "a" { "b" } else { "a" }
    a2 = update(g2, 1, "answer ${wrong2}")
    g3 = update(a2, 1, "next")
    wrong3 = if correct_pick(scenario_for(g3.challenge)) == "a" { "b" } else { "a" }
    a3 = update(g3, 1, "answer ${wrong3}")
    a3.challenge.done and a3.challenge.lives == 0 and a3.challenge.wins == 0 and
        grade_for(a3.challenge) == "F" and a3.challenge.ease_next
}
expect {
    m1 = example(init(0))
    j1 = update(m1, 1, "preset bogus x")
    j2 = update(m1, 1, "export bogus")
    j3 = update(m1, 1, "pin c")
    j4 = update(m1, 1, "history bogus")
    j5 = update(m1, 1, "undo extra")
    j6 = update(m1, 1, "compare 1 2 3")
    !j1.ok and !j2.ok and !j3.ok and !j4.ok and !j5.ok and !j6.ok and
        Str.starts_with(j1.message, "ERROR:") and Str.starts_with(j6.message, "ERROR:") and
        j1.workspace == m1.workspace and j3.workspace == m1.workspace and
        j5.workspace == m1.workspace and lines(j2) == lines(m1)
}
expect {
    idle = init(0)
    active = update(idle, 1, "challenge")
    j1 = update(idle, 1, "next")
    j2 = update(idle, 1, "hint")
    j3 = update(idle, 1, "answer a")
    j4 = update(idle, 1, "quit")
    j5 = update(active, 1, "challenge")
    j6 = update(active, 1, "answer c")
    j7 = update(active, 1, "tick")
    !j1.ok and !j2.ok and !j3.ok and !j4.ok and !j5.ok and !j6.ok and !j7.ok and
        Str.starts_with(j5.message, "ERROR:") and Str.starts_with(j7.message, "ERROR:") and
        j1.challenge == idle.challenge and j5.challenge == active.challenge and
        j6.challenge == active.challenge and !j6.challenge.answered
}
expect restore("up2\nch 1 101 1 1 3 1 0 0 1\nmsg\t\n") == init(0)
expect restore("up2\nch 5 1250 2 2 0 1 0 1 1\nmsg\t\n") == init(0)
expect restore("up3\nch2 1 0 0 0 3 0 1 0 1 0 30 1 0 0 0 1 0 0\nmsg\t\n").challenge.debt == 30
expect restore("up3\nch2 1 900 1 1 3 1 0 0 1 0 0 0 0 0 0 1 0 0\nmsg\t\n") == init(0)
expect restore("up3\nch2 0 500 0 0 0 0 0 0 1 3 0 0 0 0 0 1 0 0\nmsg\t\n") == init(0)
expect restore("up3\nch2 1 0 0 0 99999999999999999999 0 0 0 1 0 0 0 0 0 0 1 0 0\nmsg\t\n") == init(0)
expect {
    seeded = update(init(7), 1, "challenge")
    seeded.challenge.seed == 7 and seeded.challenge.attempt == 0 and
        restore(snapshot(seeded)) == seeded and
        scenario_text(seeded.challenge) != "Round 1 Pasta: A $2.89 for 16 units vs B $4.99 for 32 units"
}
