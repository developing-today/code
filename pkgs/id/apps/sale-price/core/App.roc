import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceView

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
layout = |model, _w, _h| {
    body = Panel.render(panel(model), [
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "hint", action: "hint", label: "Hint" },
        { id: "next", action: "next", label: "Next" },
        { id: "example", action: "example", label: "Example" },
        { id: "help", action: "help", label: "Help" },
        { id: "reset", action: "reset", label: "Reset" },
    ])
    "${body}\nGoal: clear all 5 challenge rounds by entering each exact total. Enter challenge to play.\n[Challenge] [Hint] [Next] [Example] [Help] [Reset]"
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Tax applies after the discount. Use 25 for 25% and 0 for no tax. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| if is_challenge_cmd(words) {
    challenge_cmd(model, words)
} else {
    match handle_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    cents : U64,
    discount : U64,
    tax : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : U64,
    challenge_lives : U64,
    challenge_phase : U64,
    challenge_streak : U64,
    challenge_banked : U64,
}

title = "Sale Price"
app_id = "sale-price"
history_cap = 32
help = "Enter price, discount % and sales tax %. Try sale 80 25 5.5. Challenge: challenge, answer <total>, hint, next."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    cents: Portions.invalid,
    discount: 0,
    tax: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_lives: 0,
    challenge_phase: 0,
    challenge_streak: 0,
    challenge_banked: 0,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, cents: Portions.invalid, discount: 0, tax: 0 }

example : Model -> Model
example = |model| apply(model, ["sale", "80", "25", "5.5"])

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    cents = Portions.amount(Commands.arg(words, 1), 2)
    discount = Portions.amount(Commands.arg(words, 2), 2)
    tax = Portions.amount(Commands.arg(words, 3), 2)
    if Commands.arg(words, 0) != "sale" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter an original price from 0 to 999999.99." }
    } else if discount > 10000 {
        { ..model, ok: Bool.False, message: "Enter a discount from 0 to 100% with up to two decimals." }
    } else if tax > 10000 {
        { ..model, ok: Bool.False, message: "Enter sales tax from 0 to 100% with up to two decimals." }
    } else {
        { ..model, cents, discount, tax, ok: Bool.True, message: "The discount applies before sales tax." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| if is_challenge_cmd(words) {
    challenge_cmd(model, words)
} else {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot_body(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot: snapshot_body, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    words = Str.split_on(input, " ")
    base = { ..clear_challenge(reset_fields(model)), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else if has_challenge_suffix(words) {
        offset = if Commands.arg(words, 0) == "sale" { 4 } else { 0 }
        loaded = if offset == 4 {
            parse_calc(base, ["sale", Commands.arg(words, 1), Commands.arg(words, 2), Commands.arg(words, 3)])
        } else {
            base
        }
        if loaded.ok and challenge_suffix_valid(words, offset) {
            restored = with_challenge(loaded, words, offset)
            { ..restored, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    } else {
        loaded = parse_calc(base, words)
        if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    }
}

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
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

## Both rates are basis points. Round each line once to the nearest
## cent, halves up. Products fit within 100 million cents x 10000.
portion : U64, U64 -> U64
portion = |cents, rate| (cents * rate + 5000) / 10000

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.cents == Portions.invalid or !model.ok {
        []
    } else {
        saved = portion(model.cents, model.discount)
        subtotal = model.cents - saved
        tax = portion(subtotal, model.tax)
        [
            "Total: $${fixed(subtotal + tax, 100)}",
            "You save $${fixed(saved, 100)}",
            "Sale price: $${fixed(subtotal, 100)}",
            "Sales tax: $${fixed(tax, 100)}",
        ]
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        challenge_lines(model)
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => List.concat(challenge_lines(model), calc_lines(model))
        }
    }
}

## Arcade challenge: phase 0 inactive, 1 playing, 2 won, 3 lost. Challenge
## commands are intercepted before the workspace so they never commit a
## workspace entry; a normal sale command keeps the challenge state and its
## snapshot carries the suffix below.
ChallengeSpec : {
    cents : U64,
    discount : U64,
    tax : U64,
}

is_challenge_cmd : List(Str) -> Bool
is_challenge_cmd = |words| {
    verb = Commands.arg(words, 0)
    verb == "challenge" or verb == "answer" or verb == "hint" or verb == "next"
}

clear_challenge : Model -> Model
clear_challenge = |model| {
    ..model,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_lives: 0,
    challenge_phase: 0,
    challenge_streak: 0,
    challenge_banked: 0,
}

## Deterministic escalating rounds (price cents, discount bp, tax bp).
## Harder sets lift every round a little; the lift caps at set 4.
challenge_spec : U64, U64 -> ChallengeSpec
challenge_spec = |set_no, round_no| {
    base = match round_no {
        1 => { cents: 8000, discount: 2500, tax: 550 }
        2 => { cents: 12000, discount: 3000, tax: 800 }
        3 => { cents: 4999, discount: 2000, tax: 625 }
        4 => { cents: 19950, discount: 4000, tax: 750 }
        _ => { cents: 7525, discount: 1500, tax: 975 }
    }
    lift = if set_no > 4 { 4 } else { set_no }
    {
        cents: base.cents + lift * 1375,
        discount: base.discount + lift * 125,
        tax: base.tax + lift * 25,
    }
}

challenge_subtotal : ChallengeSpec -> U64
challenge_subtotal = |spec| spec.cents - portion(spec.cents, spec.discount)

challenge_total : ChallengeSpec -> U64
challenge_total = |spec| {
    subtotal = challenge_subtotal(spec)
    subtotal + portion(subtotal, spec.tax)
}

challenge_prompt : Model -> Str
challenge_prompt = |model| {
    spec = challenge_spec(model.challenge_set, model.challenge_round)
    round_no = model.challenge_round
    score = model.challenge_score
    lives = model.challenge_lives
    set_part = if model.challenge_set == 0 {
        ""
    } else {
        set_no = model.challenge_set + 1
        " (set ${set_no.to_str()})"
    }
    danger = if lives == 1 { " DANGER: 1 life left!" } else { "" }
    "Challenge round ${round_no.to_str()}/5${set_part} Score ${score.to_str()} Lives ${lives.to_str()}: $${fixed(spec.cents, 100)} at ${fixed(spec.discount, 100)}% off + ${fixed(spec.tax, 100)}% tax - enter: answer <total>${danger}"
}

challenge_grade : Model -> Str
challenge_grade = |model| {
    earned = if model.challenge_score > model.challenge_banked {
        model.challenge_score - model.challenge_banked
    } else {
        0
    }
    if earned >= 650 and model.challenge_lives == 3 {
        "S"
    } else if earned >= 550 {
        "A"
    } else if earned >= 450 {
        "B"
    } else {
        "C"
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    score = model.challenge_score
    lives = model.challenge_lives
    round_no = model.challenge_round
    if model.challenge_phase == 1 {
        [
            challenge_prompt(model),
            "Goal: enter the exact total each round; correct +100 plus round/streak bonuses, wrong loses a life, hint -25.",
        ]
    } else if model.challenge_phase == 2 {
        [
            "=== CHALLENGE WON === Grade ${challenge_grade(model)} Score ${score.to_str()} Lives ${lives.to_str()}",
            "Enter next for a harder set (score banked), or challenge to restart.",
        ]
    } else if model.challenge_phase == 3 {
        [
            "=== CHALLENGE LOST === Score ${score.to_str()} Round ${round_no.to_str()}/5",
            "Enter next or challenge to restart.",
        ]
    } else {
        []
    }
}

start_challenge : Model, U64, U64 -> Model
start_challenge = |model, set_no, banked| {
    next = {
        ..model,
        challenge_set: set_no,
        challenge_round: 1,
        challenge_score: banked,
        challenge_lives: 3,
        challenge_phase: 1,
        challenge_streak: 0,
        challenge_banked: banked,
        ok: Bool.True,
        workspace_view: Calc,
    }
    { ..next, message: challenge_prompt(next) }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "challenge" {
        if List.len(words) == 1 {
            start_challenge(model, 0, 0)
        } else {
            { ..model, ok: Bool.True, workspace_view: Calc, message: "Enter challenge to start round 1. ${help}" }
        }
    } else if verb == "next" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.True, workspace_view: Calc, message: "Enter next after a win or loss, or challenge to start." }
        } else if model.challenge_phase == 2 {
            start_challenge(model, model.challenge_set + 1, model.challenge_score)
        } else if model.challenge_phase == 3 {
            start_challenge(model, model.challenge_set, model.challenge_banked)
        } else if model.challenge_phase == 1 {
            { ..model, ok: Bool.True, workspace_view: Calc, message: "Finish this round first. ${challenge_prompt(model)}" }
        } else {
            start_challenge(model, 0, 0)
        }
    } else if verb == "hint" {
        if model.challenge_phase != 1 or List.len(words) != 1 {
            { ..model, ok: Bool.True, workspace_view: Calc, message: "Hints work during a challenge round. Enter challenge to start." }
        } else {
            spec = challenge_spec(model.challenge_set, model.challenge_round)
            score = if model.challenge_score >= 25 { model.challenge_score - 25 } else { 0 }
            next = { ..model, challenge_score: score, ok: Bool.True, workspace_view: Calc }
            {
                ..next,
                message: "Hint (-25): sale price is $${fixed(challenge_subtotal(spec), 100)}; add ${fixed(spec.tax, 100)}% tax on that. ${challenge_prompt(next)}",
            }
        }
    } else if model.challenge_phase != 1 {
        {
            ..model,
            ok: Bool.True,
            workspace_view: Calc,
            message: "No challenge round in play. Enter challenge to start, or next after a win or loss.",
        }
    } else {
        answer = Portions.amount(Commands.arg(words, 1), 2)
        if List.len(words) != 2 or answer == Portions.invalid {
            {
                ..model,
                ok: Bool.True,
                workspace_view: Calc,
                message: "Enter answer <total>, e.g. answer 63.30. ${challenge_prompt(model)}",
            }
        } else {
            spec = challenge_spec(model.challenge_set, model.challenge_round)
            expected = challenge_total(spec)
            if answer == expected {
                gain = 100 + (model.challenge_round - 1) * 10 + model.challenge_streak * 10
                score = model.challenge_score + gain
                streak = model.challenge_streak + 1
                if model.challenge_round >= 5 {
                    next = {
                        ..model,
                        challenge_score: score,
                        challenge_streak: streak,
                        challenge_phase: 2,
                        ok: Bool.True,
                        workspace_view: Calc,
                    }
                    {
                        ..next,
                        message: "Correct! +${gain.to_str()} === CHALLENGE WON === Grade ${challenge_grade(next)} Score ${score.to_str()}. Enter next for a harder set, or challenge to restart.",
                    }
                } else {
                    next = {
                        ..model,
                        challenge_round: model.challenge_round + 1,
                        challenge_score: score,
                        challenge_streak: streak,
                        ok: Bool.True,
                        workspace_view: Calc,
                    }
                    { ..next, message: "Correct! +${gain.to_str()}. ${challenge_prompt(next)}" }
                }
            } else {
                direction = if answer > expected { "too high" } else { "too low" }
                lives = if model.challenge_lives >= 1 { model.challenge_lives - 1 } else { 0 }
                if lives == 0 {
                    next = {
                        ..model,
                        challenge_lives: 0,
                        challenge_streak: 0,
                        challenge_phase: 3,
                        ok: Bool.True,
                        workspace_view: Calc,
                    }
                    score = model.challenge_score
                    {
                        ..next,
                        message: "Wrong - ${direction}. === CHALLENGE LOST === Score ${score.to_str()}. Enter next or challenge to restart.",
                    }
                } else {
                    next = {
                        ..model,
                        challenge_lives: lives,
                        challenge_streak: 0,
                        ok: Bool.True,
                        workspace_view: Calc,
                    }
                    { ..next, message: "Wrong - ${direction}, you lose a life. ${challenge_prompt(next)}" }
                }
            }
        }
    }
}

parse_count : Str -> U64
parse_count = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

has_challenge_suffix : List(Str) -> Bool
has_challenge_suffix = |words| (List.len(words) == 8 and Commands.arg(words, 0) == "challenge") or (List.len(words) == 12 and Commands.arg(words, 0) == "sale" and Commands.arg(words, 4) == "challenge")

challenge_suffix_valid : List(Str), U64 -> Bool
challenge_suffix_valid = |words, offset| {
    set_no = parse_count(Commands.arg(words, offset + 1))
    round_no = parse_count(Commands.arg(words, offset + 2))
    score = parse_count(Commands.arg(words, offset + 3))
    lives = parse_count(Commands.arg(words, offset + 4))
    phase = parse_count(Commands.arg(words, offset + 5))
    streak = parse_count(Commands.arg(words, offset + 6))
    banked = parse_count(Commands.arg(words, offset + 7))
    set_no != Portions.invalid
    and set_no <= 9999
    and round_no >= 1
    and round_no <= 5
    and score != Portions.invalid
    and score <= 9999999
    and lives <= 3
    and phase >= 1
    and phase <= 3
    and streak != Portions.invalid
    and streak <= 99
    and banked != Portions.invalid
    and banked <= 9999999
    and (phase != 3 or lives == 0)
    and (phase == 3 or lives >= 1)
}

with_challenge : Model, List(Str), U64 -> Model
with_challenge = |model, words, offset| {
    next = {
        ..model,
        challenge_set: parse_count(Commands.arg(words, offset + 1)),
        challenge_round: parse_count(Commands.arg(words, offset + 2)),
        challenge_score: parse_count(Commands.arg(words, offset + 3)),
        challenge_lives: parse_count(Commands.arg(words, offset + 4)),
        challenge_phase: parse_count(Commands.arg(words, offset + 5)),
        challenge_streak: parse_count(Commands.arg(words, offset + 6)),
        challenge_banked: parse_count(Commands.arg(words, offset + 7)),
        ok: Bool.True,
        workspace_view: Calc,
    }
    { ..next, message: Commands.arg(challenge_lines(next), 0) }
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

## Store the last valid inputs so a bad edit never overwrites the calculation.
## Inactive challenge keeps the legacy format byte-identical; an active
## challenge appends its state, or stands alone when no calculation exists.
snapshot_body : Model -> Str
snapshot_body = |m| if m.challenge_phase == 0 {
    if m.cents == Portions.invalid {
        ""
    } else {
        "sale ${fixed(m.cents, 100)} ${fixed(m.discount, 100)} ${fixed(m.tax, 100)}"
    }
} else {
    set_no = m.challenge_set
    round_no = m.challenge_round
    score = m.challenge_score
    lives = m.challenge_lives
    phase = m.challenge_phase
    streak = m.challenge_streak
    banked = m.challenge_banked
    suffix = "challenge ${set_no.to_str()} ${round_no.to_str()} ${score.to_str()} ${lives.to_str()} ${phase.to_str()} ${streak.to_str()} ${banked.to_str()}"
    if m.cents == Portions.invalid {
        suffix
    } else {
        "sale ${fixed(m.cents, 100)} ${fixed(m.discount, 100)} ${fixed(m.tax, 100)} ${suffix}"
    }
}

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(text, " ")
    if has_challenge_suffix(words) {
        offset = if Commands.arg(words, 0) == "sale" { 4 } else { 0 }
        base = if offset == 4 {
            parse_calc(init(0), ["sale", Commands.arg(words, 1), Commands.arg(words, 2), Commands.arg(words, 3)])
        } else {
            init(0)
        }
        if base.ok and challenge_suffix_valid(words, offset) {
            with_challenge(base, words, offset)
        } else if base.ok {
            base
        } else {
            init(0)
        }
    } else if Str.starts_with(text, "sale ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: a receipt, exact half-cent boundaries, zero and full discounts.
expect lines(example(init(0))) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
expect lines(update(init(0), 1, "sale 0.03 50 50")) == ["Total: $0.02", "You save $0.02", "Sale price: $0.01", "Sales tax: $0.01"]
expect lines(update(init(0), 1, "sale 999999.99 100 100")) == ["Total: $0.00", "You save $999999.99", "Sale price: $0.00", "Sales tax: $0.00"]
expect lines(update(init(0), 1, "sale 999999.99 0 100")) == ["Total: $1999999.98", "You save $0.00", "Sale price: $999999.99", "Sales tax: $999999.99"]
expect !update(init(0), 1, "sale 1 100.01 0").ok
expect !update(init(0), 1, "sale 1 0 100.01").ok
expect !update(init(0), 1, "sale 1.009 10 0").ok
expect !update(init(0), 1, "sale 1 0 -1").ok
expect !update(init(0), 1, "sale 1 0 1.005").ok
expect snapshot_body(update(example(init(0)), 1, "sale 0")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "sale 0")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("trip 300 30 3.5 2") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sale Price")
expect Str.contains(records(example(init(0))), "$63.30")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "preset save spring deal")
    m3 = update(m2, 1, "sale 100 10 8")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load spring deal")
    deleted = update(loaded, 1, "preset del spring deal")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load spring deal")
    m2.ok
    and Commands.arg(lines(listed), 0) == "spring deal: sale 80.00 25.00 5.50 (Total: $63.30)"
    and loaded.ok
    and lines(loaded) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "sale 100 10 0")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 sale 100.00 10.00 0.00")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 sale 80.00 25.00 5.50")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "sale 100 10 0")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: sale 80.00 25.00 5.50 -> Total: $63.30"
    and Commands.arg(lines(cmp), 1) == "Slot B: sale 100.00 10.00 0.00 -> Total: $90.00"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "sale 100 10 0")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot_body(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("sale 80 25 5.5")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:sale-price:preset:base")
    and lines(legacy) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
    and snapshot_body(legacy) == "sale 80.00 25.00 5.50"
}

## Arcade: challenge start prompt, legacy snapshot untouched when inactive.
expect {
    m = update(init(0), 1, "challenge")
    Str.contains(Commands.arg(lines(m), 0), "Challenge round 1/5 Score 0 Lives 3")
    and Str.contains(Commands.arg(lines(m), 0), "$80.00 at 25.00% off + 5.50% tax")
    and Str.contains(m.message, "answer <total>")
    and snapshot_body(m) == "challenge 0 1 0 3 1 0 0"
    and restore_body(snapshot_body(m)) == m
    and snapshot_body(init(0)) == ""
    and snapshot_body(example(init(0))) == "sale 80.00 25.00 5.50"
    and lines(example(init(0))) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
}

## Arcade: correct answer scores and advances; invalid answer costs no life.
expect {
    m1 = update(init(0), 1, "challenge")
    bad = update(m1, 1, "answer banana")
    m2 = update(bad, 1, "answer 63.30")
    bad.challenge_lives == 3
    and m2.challenge_round == 2
    and m2.challenge_score == 100
    and Str.contains(m2.message, "Correct! +100")
    and Str.contains(Commands.arg(lines(m2), 0), "Challenge round 2/5 Score 100 Lives 3")
    and Str.contains(Commands.arg(lines(m2), 0), "$120.00 at 30.00% off + 8.00% tax")
}

## Arcade: wrong answers lose lives with too-high/too-low and DANGER feedback.
expect {
    m1 = update(init(0), 1, "challenge")
    high = update(m1, 1, "answer 99")
    low = update(high, 1, "answer 1")
    high.challenge_lives == 2
    and Str.contains(high.message, "too high")
    and low.challenge_lives == 1
    and low.challenge_round == 1
    and Str.contains(low.message, "too low")
    and Str.contains(low.message, "DANGER: 1 life left!")
    and Str.contains(Commands.arg(lines(low), 0), "Lives 1")
}

## Arcade: hint shows the sale-price subtotal for -25, floored at zero.
expect {
    m1 = update(init(0), 1, "challenge")
    free = update(m1, 1, "hint")
    m2 = update(m1, 1, "answer 63.30")
    hinted = update(m2, 1, "hint")
    free.challenge_score == 0
    and Str.contains(free.message, "sale price is $60.00")
    and hinted.challenge_score == 75
    and Str.contains(hinted.message, "Hint (-25): sale price is $84.00")
    and hinted.challenge_round == 2
}

## Arcade: win path over all five rounds, grade S, next starts a harder set.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 63.30")
    m3 = update(m2, 1, "answer 90.72")
    m4 = update(m3, 1, "answer 42.49")
    m5 = update(m4, 1, "answer 128.68")
    won = update(m5, 1, "answer 70.20")
    harder = update(won, 1, "next")
    advanced = update(harder, 1, "answer 73.12")
    won.challenge_phase == 2
    and won.challenge_score == 700
    and Str.contains(Commands.arg(lines(won), 0), "CHALLENGE WON")
    and Str.contains(Commands.arg(lines(won), 0), "Grade S")
    and harder.challenge_set == 1
    and harder.challenge_round == 1
    and harder.challenge_score == 700
    and harder.challenge_banked == 700
    and Str.contains(Commands.arg(lines(harder), 0), "Challenge round 1/5 (set 2) Score 700 Lives 3")
    and Str.contains(Commands.arg(lines(harder), 0), "$93.75 at 26.25% off + 5.75% tax")
    and advanced.challenge_round == 2
    and advanced.challenge_score == 800
}

## Arcade: lose path on the third wrong answer; next and challenge restart.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    lost = update(m3, 1, "answer 1")
    retried = update(lost, 1, "next")
    restarted = update(lost, 1, "challenge")
    lost.challenge_phase == 3
    and lost.challenge_lives == 0
    and Str.contains(Commands.arg(lines(lost), 0), "CHALLENGE LOST")
    and retried.challenge_phase == 1
    and retried.challenge_round == 1
    and retried.challenge_lives == 3
    and retried.challenge_score == 0
    and restarted.challenge_phase == 1
    and restarted.challenge_lives == 3
}

## Arcade: button row and goal in view; records carry score and round.
expect {
    m = update(init(0), 1, "challenge")
    Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]")
    and Str.contains(view(init(0)), "Goal: clear all 5 challenge rounds")
    and Str.contains(view(m), "Challenge round 1/5")
    and Str.contains(records(m), "Score 0")
    and Str.contains(records(m), "round 1/5")
}

## Arcade: snapshot/restore round-trip mid-challenge, with and without a sale.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 63.30")
    m3 = update(m2, 1, "answer 1")
    restored = restore_body(snapshot_body(m3))
    s1 = update(init(0), 1, "sale 80 25 5.5")
    s2 = update(s1, 1, "challenge")
    s3 = update(s2, 1, "answer 63.30")
    s_restored = restore_body(snapshot_body(s3))
    snapshot_body(m3) == "challenge 0 2 100 2 1 0 0"
    and snapshot_body(restored) == snapshot_body(m3)
    and lines(restored) == lines(m3)
    and restored.challenge_score == 100
    and restored.challenge_lives == 2
    and snapshot_body(s3) == "sale 80.00 25.00 5.50 challenge 0 2 100 3 1 1 0"
    and snapshot_body(s_restored) == snapshot_body(s3)
    and lines(s_restored) == lines(s3)
}

## Arcade: a normal sale during a challenge keeps state; presets restore it.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 63.30")
    saved = update(m2, 1, "preset save game")
    sold = update(saved, 1, "sale 100 10 0")
    restarted = update(sold, 1, "challenge")
    loaded = update(restarted, 1, "preset load game")
    sold.challenge_round == 2
    and sold.challenge_score == 100
    and Str.contains(Str.join_with(lines(sold), "\n"), "Total: $90.00")
    and Str.contains(snapshot_body(sold), "challenge 0 2 100 3 1 1 0")
    and loaded.challenge_round == 2
    and loaded.challenge_score == 100
    and Str.contains(Commands.arg(lines(loaded), 0), "Challenge round 2/5 Score 100 Lives 3")
}

## Arcade: next during play is a no-op prompt; legacy restore still exact.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "next")
    legacy = restore_body("sale 80 25 5.5")
    m2.challenge_round == 1
    and m2.challenge_phase == 1
    and Str.contains(m2.message, "Finish this round first")
    and legacy.challenge_phase == 0
    and snapshot_body(legacy) == "sale 80.00 25.00 5.50"
    and lines(legacy) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
}
