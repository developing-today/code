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

## Declared controls for deck / auto text box / terminal surfaces.
button_row = "[Challenge] [Hint] [Next] [Reset]"

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Str.concat(Str.concat(Panel.with_help(panel(model), "Try challenge or split 42.50 3 18"), "\n"), button_row)

stdio_view : Model -> Str
stdio_view = |model| {
    body = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
    "${body}\n${button_row}"
}

records : Model -> Str
records = |model| Panel.records(panel(model))

## Word/button aliases are canonicalised here, before Commands.dispatch
## sees the input, so any tape/command-log recording and every snapshot
## built downstream only ever contain the canonical command. Only the
## first word is rewritten, so preset names like "play" survive intact.
canonical_word : Str -> Str
canonical_word = |word|
    if List.contains(["challenge", "[challenge]", "Challenge", "[Challenge]", "CHALLENGE", "play", "[play]", "Play", "[Play]", "start", "game"], word) {
        "challenge"
    } else if List.contains(["hint", "[hint]", "Hint", "[Hint]", "HINT", "h", "clue"], word) {
        "hint"
    } else if List.contains(["next", "[next]", "Next", "[Next]", "NEXT", "skip", "n"], word) {
        "next"
    } else if List.contains(["reset", "[reset]", "Reset", "[Reset]", "RESET", "restart"], word) {
        "reset"
    } else if List.contains(["example", "[example]", "Example", "[Example]", "demo"], word) {
        "example"
    } else if List.contains(["divide", "share", "Split"], word) {
        "split"
    } else if List.contains(["[help]", "Help"], word) {
        "help"
    } else {
        word
    }

canonical_raw : Str -> Str
canonical_raw = |raw| {
    words = List.keep_if(Str.split_on(raw, " "), |w| w != "")
    if List.is_empty(words) {
        raw
    } else if List.len(words) == 1 {
        canonical_word(Commands.arg(words, 0))
    } else {
        "${canonical_word(Commands.arg(words, 0))} ${Str.join_with(List.drop_first(words, 1), " ")}"
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, canonical_raw(raw), 160, "Use 1 to 100 people and a whole tip percent. Omit currency and percent signs. ${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_challenge(model, words) {
    Handled(next) => next
    NotChallenge => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

Model : {
    cents : U64,
    people : U64,
    percent : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    round : U64,
    score : U64,
    solved : U64,
    attempts : U64,
    hints : U64,
    streak : U64,
    cleared : Bool,
}

title = "Bill Split"
app_id = "bill-split"
help = "Enter bill, people and tip, or challenge for a graded round. Try split 42.50 3 18"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| {
    cents: 0,
    people: 0,
    percent: 0,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
    round: 0,
    score: 0,
    solved: 0,
    attempts: 0,
    hints: 0,
    streak: 0,
    cleared: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["split", "42.50", "3", "18"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    cents = Portions.amount(Commands.arg(words, 1), 2)
    people = Portions.amount(Commands.arg(words, 2), 0)
    percent = Portions.amount(Commands.arg(words, 3), 0)
    if Commands.arg(words, 0) != "split" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Unknown command. Try split 42.50 3 18, or challenge / hint / next." }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a bill from 0 to 999999.99 with up to two decimal places." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "Choose 1 to 100 people." }
    } else if percent > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole tip percentage from 0 to 100." }
    } else {
        tip = (cents * percent + 50) / 100
        total = cents + tip
        ch = challenge_for(model.round)
        exact = model.round > 0 and !model.cleared and cents == ch.bill and people == ch.people and total == ch.target
        attempts_after = if model.round > 0 and !model.cleared { model.attempts + 1 } else { model.attempts }
        points = points_for(model, attempts_after)
        message = if model.round == 0 {
            "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip."
        } else if model.cleared {
            "Already cleared R${model.round.to_str()}. Press [Next] for a harder round."
        } else if exact {
            uneven = if total % people > 0 { " Shares uneven by 1c." } else { " Even shares." }
            "Cleared R${model.round.to_str()}! Grade ${grade_for(points)} +${points.to_str()} pts.${uneven} Press [Next]."
        } else if cents != ch.bill or people != ch.people {
            "Danger: challenge is $${decimal(ch.bill)} / ${ch.people.to_str()} people (attempt ${attempts_after.to_str()}). Wrong bill/people."
        } else if total > ch.target {
            "Danger: OVER target by $${decimal(total - ch.target)} (attempt ${attempts_after.to_str()}). Lower the tip."
        } else {
            "Warning: under target by $${decimal(ch.target - total)} (attempt ${attempts_after.to_str()}). Raise the tip."
        }
        base = {
            ..model,
            cents: cents,
            people: people,
            percent: percent,
            ok: Bool.True,
            message: message,
            attempts: attempts_after,
            score: if exact { model.score + points } else { model.score },
            solved: if exact { model.solved + 1 } else { model.solved },
            streak: if exact { model.streak + 1 } else { model.streak },
            cleared: model.cleared or exact,
            workspace: model.workspace,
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

share : U64, U64 -> Str
share = |count, cents| {
    if count == 1 { "1 person pays $${decimal(cents)}" } else { "${count.to_str()} people pay $${decimal(cents)}" }
}

## Round the tip once. Each extra penny goes to a different person.
calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.people == 0 {
        []
    } else {
        tip = (model.cents * model.percent + 50) / 100
        total = model.cents + tip
        base = total / model.people
        extra = total % model.people
        header = ["Total: $${decimal(total)}", "Tip: $${decimal(tip)}"]
        first = if extra > 0 { List.append(header, share(extra, base + 1)) } else { header }
        List.append(first, share(model.people - extra, base))
    }
}

## Free splitter output is unchanged; a challenge round prepends the
## goal, live score and danger/warning lines.
lines : Model -> List(Str)
lines = |model|
    if model.round == 0 {
        calc_lines(model)
    } else {
        List.concat([goal_line(model), score_line(model), warning_line(model)], calc_lines(model))
    }

## Rotating challenge table: find the whole tip percent that lands the
## total exactly on target for the stated bill and headcount. Rounds
## escalate (bigger bills, uneven shares, a half-cent tip rounding);
## after round 8 the table rotates at a higher level worth more points.
challenge_level : U64 -> U64
challenge_level = |round| if round == 0 { 1 } else { (round - 1) / 8 + 1 }

challenge_for : U64 -> { bill : U64, people : U64, tip : U64, target : U64 }
challenge_for = |round| {
    idx = if round == 0 { 0 } else { (round - 1) % 8 }
    if idx == 0 {
        { bill: 4000, people: 4, tip: 20, target: 4800 }
    } else if idx == 1 {
        { bill: 6000, people: 3, tip: 15, target: 6900 }
    } else if idx == 2 {
        { bill: 7500, people: 5, tip: 20, target: 9000 }
    } else if idx == 3 {
        { bill: 5000, people: 4, tip: 18, target: 5900 }
    } else if idx == 4 {
        { bill: 4250, people: 3, tip: 18, target: 5015 }
    } else if idx == 5 {
        { bill: 12000, people: 6, tip: 22, target: 14640 }
    } else if idx == 6 {
        { bill: 9999, people: 4, tip: 15, target: 11499 }
    } else {
        { bill: 20000, people: 8, tip: 25, target: 25000 }
    }
}

## 100 pts at level 1 (+25 per extra level), -15 per hint, -10 per
## extra attempt, floor 10. Grades: S >= 100, A >= 85, B >= 70, else C.
points_for : Model, U64 -> U64
points_for = |model, attempts| {
    base = 100 + 25 * (challenge_level(model.round) - 1)
    extra_attempts = if attempts > 1 { attempts - 1 } else { 0 }
    deductions = 15 * model.hints + 10 * extra_attempts
    if base > deductions + 10 { base - deductions } else { 10 }
}

grade_for : U64 -> Str
grade_for = |points|
    if points >= 100 {
        "S"
    } else if points >= 85 {
        "A"
    } else if points >= 70 {
        "B"
    } else {
        "C"
    }

goal_line : Model -> Str
goal_line = |model| {
    ch = challenge_for(model.round)
    "Goal R${model.round.to_str()}/8 Lv${challenge_level(model.round).to_str()}: split $${decimal(ch.bill)} among ${ch.people.to_str()} to hit $${decimal(ch.target)} total."
}

score_line : Model -> Str
score_line = |model| "Score: ${model.score.to_str()}  Solved: ${model.solved.to_str()}  Streak: ${model.streak.to_str()}  Attempts: ${model.attempts.to_str()}  Hints: ${model.hints.to_str()}"

warning_line : Model -> Str
warning_line = |model| {
    ch = challenge_for(model.round)
    tip = (model.cents * model.percent + 50) / 100
    total = model.cents + tip
    if model.cleared and model.people == 0 {
        "Cleared: exact total hit. Press [Next]."
    } else if model.cleared {
        if total % model.people > 0 {
            "Cleared: exact total, shares uneven by 1c. Press [Next]."
        } else {
            "Cleared: exact and even. Press [Next]."
        }
    } else if model.people == 0 {
        "Warning: no split yet - find the tip % that hits the target."
    } else if model.cents != ch.bill or model.people != ch.people {
        "Danger: bill/people do not match this challenge."
    } else if total > ch.target {
        "Danger: OVER target by $${decimal(total - ch.target)}."
    } else if total < ch.target {
        "Warning: under target by $${decimal(ch.target - total)}."
    } else {
        "Exact total entered."
    }
}

status_message : Model -> Str
status_message = |model|
    if model.cleared {
        "Cleared R${model.round.to_str()}! Press [Next] for the next challenge."
    } else {
        goal_line(model)
    }

apply_challenge : Model, List(Str) -> [Handled(Model), NotChallenge]
apply_challenge = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" and List.len(words) == 1 {
        Handled(start_challenge(model))
    } else if cmd == "hint" and List.len(words) == 1 {
        Handled(give_hint(model))
    } else if cmd == "next" and List.len(words) == 1 {
        Handled(next_challenge(model))
    } else if cmd == "challenge" or cmd == "hint" or cmd == "next" {
        Handled({ ..model, ok: Bool.False, message: "Use challenge, hint, or next on its own, with no extra words." })
    } else {
        NotChallenge
    }
}

start_challenge : Model -> Model
start_challenge = |model| {
    if model.round == 0 {
        next = { ..model, round: 1, attempts: 0, hints: 0, cleared: Bool.False, cents: 0, people: 0, percent: 0, ok: Bool.True, message: "" }
        { ..next, message: goal_line(next) }
    } else if model.cleared {
        { ..model, ok: Bool.True, message: "Round ${model.round.to_str()} cleared. Press [Next] for a harder round." }
    } else {
        { ..model, ok: Bool.True, message: goal_line(model) }
    }
}

give_hint : Model -> Model
give_hint = |model| {
    if model.round == 0 {
        { ..model, ok: Bool.False, message: "No challenge yet. Enter challenge to start round 1." }
    } else if model.cleared {
        { ..model, ok: Bool.False, message: "Already cleared. Press [Next] for a harder round." }
    } else {
        ch = challenge_for(model.round)
        low = if ch.tip >= 5 { ch.tip - 5 } else { 0 }
        high = if ch.tip + 5 > 100 { 100 } else { ch.tip + 5 }
        hints = if model.hints < 2 { model.hints + 1 } else { 2 }
        message = if model.hints == 0 {
            "Hint: tip is between ${low.to_str()}% and ${high.to_str()}%. Target total $${decimal(ch.target)}."
        } else {
            "Hint: tip is exactly ${ch.tip.to_str()}%. Enter split ${decimal(ch.bill)} ${ch.people.to_str()} ${ch.tip.to_str()}."
        }
        { ..model, hints: hints, ok: Bool.True, message: message }
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    if model.round == 0 {
        { ..model, ok: Bool.False, message: "No challenge yet. Enter challenge to start round 1." }
    } else {
        next = {
            ..model,
            round: model.round + 1,
            attempts: 0,
            hints: 0,
            cleared: Bool.False,
            cents: 0,
            people: 0,
            percent: 0,
            streak: if model.cleared { model.streak } else { 0 },
            ok: Bool.True,
            message: "",
        }
        prefix = if model.cleared { "Next round." } else { "Skipped. Streak reset." }
        { ..next, message: "${prefix} ${goal_line(next)}" }
    }
}

calc_label : Model -> Str
calc_label = |model| "$${decimal(model.cents)} / ${model.people.to_str()} @ ${model.percent.to_str()}%"

calc_summary : Model -> Str
calc_summary = |model| Str.join_with(calc_lines(model), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |model| if model.people == 0 { "" } else { "split ${decimal(model.cents)} ${model.people.to_str()} ${model.percent.to_str()}" }

## Replay (preset load, undo/redo) restores the calculation only;
## challenge progress in the live model is preserved, never rewound.
apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ ..model, cents: 0, people: 0, percent: 0, message: help, ok: Bool.True })
    } else {
        words = Str.split_on(text, " ")
        cents = Portions.amount(Commands.arg(words, 1), 2)
        people = Portions.amount(Commands.arg(words, 2), 0)
        percent = Portions.amount(Commands.arg(words, 3), 0)
        if Commands.arg(words, 0) != "split" or List.len(words) != 4 or cents == Portions.invalid or people < 1 or people > 100 or percent > 100 {
            Err(BadState)
        } else {
            Ok({
                ..model,
                cents,
                people,
                percent,
                ok: Bool.True,
                message: "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip.",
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

## Snapshot the validated input when workspace is minimal, or encode full
## workspace state cleanly so presets, history, pins, and undo/redo round-trip.
## Challenge progress rides additively as a ";ch=..." suffix on the ws1
## command; legacy snapshots without it restore as a free splitter.
challenge_suffix : Model -> Str
challenge_suffix = |model| {
    if model.round == 0 and model.score == 0 {
        ""
    } else {
        cleared01 = if model.cleared { "1" } else { "0" }
        ";ch=${model.round.to_str()},${model.score.to_str()},${model.solved.to_str()},${model.attempts.to_str()},${model.hints.to_str()},${model.streak.to_str()},${cleared01}"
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
snapshot_body = |model| {
    legacy = legacy_snapshot(model)
    suffix = challenge_suffix(model)
    command = Str.concat(legacy, suffix)
    if command == "" and Workspace.is_pristine(model.workspace) {
        ""
    } else if suffix == "" and legacy != "" and Workspace.is_single_calculation(model.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(command, model.workspace)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "split ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |command, ws| Workspace.encode_lines(command, ws)

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| match Workspace.decode_lines(text, empty_workspace) {
    Ok(saved) => {
        parts = Str.split_on(saved.command, ";ch=")
        match apply_domain_only(init(0), Commands.arg(parts, 0)) {
            Ok(domain) => {
                if List.len(parts) == 1 {
                    Ok({ ..domain, workspace: saved.state })
                } else if List.len(parts) == 2 {
                    fields = Str.split_on(Commands.arg(parts, 1), ",")
                    round = Portions.amount(Commands.arg(fields, 0), 0)
                    score = Portions.amount(Commands.arg(fields, 1), 0)
                    solved = Portions.amount(Commands.arg(fields, 2), 0)
                    attempts = Portions.amount(Commands.arg(fields, 3), 0)
                    hints = Portions.amount(Commands.arg(fields, 4), 0)
                    streak = Portions.amount(Commands.arg(fields, 5), 0)
                    cleared01 = Portions.amount(Commands.arg(fields, 6), 0)
                    if List.len(fields) != 7 or round < 1 or round == Portions.invalid or score == Portions.invalid or solved == Portions.invalid or attempts == Portions.invalid or hints == Portions.invalid or streak == Portions.invalid or cleared01 > 1 {
                        Err(BadSnapshot)
                    } else {
                        next = { ..domain, workspace: saved.state, round: round, score: score, solved: solved, attempts: attempts, hints: hints, streak: streak, cleared: cleared01 == 1, message: "" }
                        Ok({ ..next, message: status_message(next) })
                    }
                } else {
                    Err(BadSnapshot)
                }
            }
            Err(_) => Err(BadSnapshot)
        }
    }
    Err(_) => Err(BadSnapshot)
}

## Oracles: exact known splits, half-up tip rounding and round-trip equality.
expect lines(example(init(0))) == ["Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
expect lines(update(init(0), 1, "split 0.05 2 10")) == ["Total: $0.06", "Tip: $0.01", "2 people pay $0.03"]
expect !update(init(0), 1, "split 10 0 0").ok
expect !update(init(0), 1, "split 1.111 3 0").ok
expect !update(init(0), 1, "split 1 3 101").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "$16.72")
expect Str.contains(view(example(init(0))), "Bill Split")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot_body(example(init(0))) == "split 42.50 3 18"
expect lines(restore_body("split 42.50 3 18")) == ["Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save dinner")
    m3 = update(m2, 1, "split 100 4 20")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load dinner")
    m6 = update(m5, 1, "preset del dinner")
    m2.ok and m4.ok and Str.contains(m4.message, "dinner") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "split 100 4 20")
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
    m3 = update(m2, 1, "split 100 4 20")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "$50.15") and Str.contains(cmp.message, "$120.00")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "split 100 4 20")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save dinner")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:bill-split:preset:dinner\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save dinner")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "split 100 4 20")
    m5 = update(m4, 1, "pin b")
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}

## Challenge oracles: play all eight rounds to completion, then rotate.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "split 40 4 20")
    m2 = update(update(m1, 1, "next"), 1, "split 60 3 15")
    m3 = update(update(m2, 1, "next"), 1, "split 75 5 20")
    m4 = update(update(m3, 1, "next"), 1, "split 50 4 18")
    m5 = update(update(m4, 1, "next"), 1, "split 42.50 3 18")
    m6 = update(update(m5, 1, "next"), 1, "split 120 6 22")
    m7 = update(update(m6, 1, "next"), 1, "split 99.99 4 15")
    m8 = update(update(m7, 1, "next"), 1, "split 200 8 25")
    m9 = update(m8, 1, "next")
    m1.cleared and m1.score == 100 and Str.contains(m1.message, "Grade S") and
        m8.solved == 8 and m8.score == 800 and m8.streak == 8 and
        m9.round == 9 and !m9.cleared and Str.contains(goal_line(m9), "Lv2")
}
expect {
    m0 = update(init(0), 1, "challenge")
    over = update(m0, 1, "split 40 4 25")
    hinted = update(over, 1, "hint")
    solved = update(hinted, 1, "split 40 4 20")
    over.attempts == 1 and !over.cleared and Str.contains(over.message, "OVER target by $2.00") and
        hinted.hints == 1 and Str.contains(hinted.message, "between 15% and 25%") and
        solved.cleared and solved.score == 75 and Str.contains(solved.message, "Grade B")
}
expect {
    m0 = update(init(0), 1, "challenge")
    h1 = update(m0, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    solved = update(h3, 1, "split 40 4 20")
    h2.hints == 2 and h3.hints == 2 and Str.contains(h2.message, "exactly 20%") and
        solved.cleared and solved.score == 70 and Str.contains(solved.message, "Grade B")
}
expect {
    a0 = update(init(0), 1, "[Play]")
    a1 = update(a0, 1, "[Hint]")
    a2 = update(a1, 1, "divide 40 4 20")
    a3 = update(a2, 1, "[Next]")
    c3 = update(update(update(update(init(0), 1, "challenge"), 1, "hint"), 1, "split 40 4 20"), 1, "next")
    a0.round == 1 and a1.hints == 1 and a2.cleared and a2.score == 85 and
        Str.contains(a2.message, "Grade A") and a3.round == 2 and
        snapshot_body(a3) == snapshot_body(c3) and
        Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Reset]") and
        Str.contains(view(a3), "Goal R2/8")
}
expect {
    h = update(init(0), 1, "hint")
    n = update(init(0), 1, "next")
    u = update(init(0), 1, "frobnicate")
    c = update(init(0), 1, "challenge")
    bad = update(c, 1, "split 40 0 20")
    extra = update(c, 1, "hint please")
    p2 = update(example(init(0)), 1, "preset save play")
    p3 = update(p2, 1, "presets")
    !h.ok and h.round == 0 and !n.ok and n.round == 0 and
        !u.ok and Str.contains(u.message, "challenge") and
        !bad.ok and bad.attempts == 0 and bad.round == 1 and
        !extra.ok and extra.hints == 0 and Str.contains(p3.message, "play")
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    m2 = update(m1, 1, "next")
    m3 = update(m2, 1, "next")
    m5 = update(update(m3, 1, "next"), 1, "next")
    solved = update(m5, 1, "split 42.50 3 18")
    m2.round == 2 and m2.streak == 1 and m3.round == 3 and m3.streak == 0 and
        m5.round == 5 and solved.cleared and solved.solved == 2 and solved.score == 200 and
        Str.contains(Str.join_with(lines(solved), "\n"), "uneven")
}
expect {
    legacy = restore_body("split 42.50 3 18")
    c = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    restored = restore_body(snapshot_body(c))
    mid = update(update(init(0), 1, "challenge"), 1, "hint")
    mid_restored = restore_body(snapshot_body(mid))
    legacy.round == 0 and legacy.score == 0 and
        Str.starts_with(snapshot_body(c), "ws1\n") and
        restored.round == 1 and restored.cleared and restored.score == 100 and
        lines(restored) == lines(c) and
        mid_restored.round == 1 and mid_restored.hints == 1 and !mid_restored.cleared
}
expect {
    c = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    again = update(c, 1, "split 40 4 20")
    reset = update(c, 1, "[Reset]")
    demo = update(init(0), 1, "demo")
    again.score == 100 and again.solved == 1 and again.attempts == 1 and
        Str.contains(again.message, "Already cleared") and
        reset.round == 0 and reset.score == 0 and reset.people == 0 and
        lines(demo) == lines(example(init(0)))
}
expect {
    m0 = update(init(0), 1, "challenge")
    under = update(m0, 1, "split 40 4 10")
    resumed = update(under, 1, "challenge")
    solved = update(resumed, 1, "split 40 4 20")
    late_hint = update(solved, 1, "hint")
    m2 = update(solved, 1, "next")
    Str.contains(under.message, "under target by $4.00") and
        resumed.round == 1 and resumed.attempts == 1 and
        solved.cleared and solved.score == 90 and Str.contains(solved.message, "Grade A") and
        !late_hint.ok and late_hint.hints == 0 and
        m2.round == 2 and m2.attempts == 0 and m2.hints == 0
}
