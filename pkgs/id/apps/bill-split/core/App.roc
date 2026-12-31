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

## Declared controls for deck / auto text box / terminal surfaces.
## Labels are verbatim working commands.
button_row : Model -> Str
button_row = |model|
    if model.round == 0 {
        "Buttons: [challenge] [example] [help] [reset]"
    } else if model.fails >= fail_limit {
        "Buttons: [reset] [help]"
    } else if model.failed {
        "Buttons: [next] [quit] [reset] [help]"
    } else if model.cleared {
        "Buttons: [next] [example] [quit] [reset] [help]"
    } else {
        "Buttons: [hint] [quit] [next] [reset] [help]"
    }

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    data = panel(model)
    # Render the controls inside the document.
    Panel.with_help({ ..data, lines: List.append(data.lines, button_row(model)) }, "GOAL: clear 8 rounds. DANGER: 5 attempts/round (+ease after a loss), 3 fails or quit = forfeit. Hint debt survives reset/quit. Try challenge or split 42.50 3 18")
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
    "${body}\n${button_row(model)}"
}

records : Model -> Str
records = |model| Panel.records(panel(model))

## Word/button aliases are canonicalised here, before Commands.dispatch
## sees the input, so any tape/command-log recording and every snapshot
## built downstream only ever contain the canonical command. Only the
## first word is rewritten, so preset names like "play" survive intact.
ascii_lower : Str -> Str
ascii_lower = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

unbracket : Str -> Str
unbracket = |word|
    if Str.starts_with(word, "[") and Str.ends_with(word, "]") and Str.count_utf8_bytes(word) > 2 {
        Str.from_utf8_lossy(List.drop_last(List.drop_first(Str.to_utf8(word), 1), 1))
    } else {
        word
    }

canonical_word : Str -> Str
canonical_word = |word| {
    w = ascii_lower(unbracket(word))
    if List.contains(["play", "start", "game"], w) {
        "challenge"
    } else if List.contains(["h", "clue"], w) {
        "hint"
    } else if List.contains(["skip", "n"], w) {
        "next"
    } else if List.contains(["forfeit", "giveup"], w) {
        "quit"
    } else if w == "restart" {
        "reset"
    } else if w == "demo" {
        "example"
    } else if List.contains(["divide", "share"], w) {
        "split"
    } else {
        w
    }
}

## Second-word subcommands are canonicalised too (preset SAVE, pin A,
## export CSV, history CLEAR); later words such as preset names keep
## their exact spelling and case.
canonical_second : Str, Str -> Str
canonical_second = |first, word|
    if List.contains(["preset", "export", "history", "pin"], first) {
        w = ascii_lower(unbracket(word))
        if first == "preset" and w == "delete" { "del" } else { w }
    } else {
        word
    }

canonical_raw : Str -> Str
canonical_raw = |raw| {
    normalized = Str.join_with(Str.split_on(raw, "\t"), " ")
    words = List.keep_if(Str.split_on(normalized, " "), |w| w != "")
    if List.is_empty(words) {
        raw
    } else if List.len(words) == 1 {
        canonical_word(Commands.arg(words, 0))
    } else {
        first = canonical_word(Commands.arg(words, 0))
        second = canonical_second(first, Commands.arg(words, 1))
        rest = List.drop_first(words, 2)
        if List.is_empty(rest) {
            "${first} ${second}"
        } else {
            "${first} ${second} ${Str.join_with(rest, " ")}"
        }
    }
}

## Reset clears progress and workspace. Resetting a started campaign
## rotates the seed, so a probed/hinted table cannot be replayed
## identically for a clean score, and unpaid hint debt survives the
## reset. A free-mode reset with no debt is exactly init(seed), so the
## fresh/default snapshot stays byte-identical.
reset_model : Model -> Model
reset_model = |model|
    if model.round == 0 and model.debt == 0 {
        init(model.seed)
    } else if model.round == 0 {
        { ..init(model.seed), debt: model.debt, message: "Reset. Hint debt ${model.debt.to_str()} pts still owed; it is paid from your next clears." }
    } else {
        { ..init(model.seed + 1), debt: model.debt, message: "Reset: campaign abandoned, seed rotated so the old table cannot be replayed. Hint debt ${model.debt.to_str()} pts survives and is paid from your next clears. Enter challenge." }
    }

update : Model, U64, Str -> Model
update = |model, _pid, raw|
    if List.is_empty(List.keep_if(Str.split_on(Str.join_with(Str.split_on(raw, "\t"), " "), " "), |w| w != "")) {
        { ..model, ok: Bool.False, message: "ERROR: empty command. Try split 42.50 3 18, or challenge / hint / quit / next." }
    } else {
        Commands.dispatch(model, canonical_raw(raw), 160, "Use 1 to 100 people and a whole tip percent. Omit currency and percent signs. ${help} ${workspace_help}", { reset: |_seed| reset_model(model), example, apply: run_words })
    }

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    cmd = Commands.arg(words, 0)
    live = model.round > 0 and !model.cleared and !model.failed and model.fails < fail_limit
    if live and List.contains(["history", "export", "compare", "presets"], cmd) {
        ## History/export/compare echo pinned or saved inputs verbatim;
        ## during a live round that is a free answer peek, so they lock
        ## until the round is cleared, lost, or skipped.
        { ..model, ok: Bool.False, message: "Locked during a live round: history/export/compare/presets would reveal saved splits for free. Clear, lose, or [next] first." }
    } else if workspace_shape_bad(words) {
        { ..model, ok: Bool.False, message: "ERROR: bad workspace command. ${workspace_help}" }
    } else if List.contains(["help", "example", "reset", "compare"], cmd) and List.len(words) != 1 {
        ## Single-word forms are handled by Commands.dispatch (help /
        ## example / reset) or the workspace line (compare); reaching
        ## here means extra words were typed, so say so instead of
        ## silently ignoring them or resetting anyway.
        { ..model, ok: Bool.False, message: "ERROR: use ${cmd} on its own, with no extra words." }
    } else {
        match apply_challenge(model, words) {
            Handled(next) => next
            NotChallenge => match apply_workspace(model, words) {
                Handled(next) => note_replay_charge(model, next)
                NotWorkspace => apply(model, words)
            }
        }
    }
}

## Junk workspace shapes are rejected here, before WorkspaceLine can
## soft-no-op them: ERROR, and no field of the model changes.
workspace_shape_bad : List(Str) -> Bool
workspace_shape_bad = |words| {
    cmd = Commands.arg(words, 0)
    second = Commands.arg(words, 1)
    if List.contains(["presets", "undo", "redo"], cmd) {
        List.len(words) != 1
    } else if cmd == "history" {
        !(List.len(words) == 1 or (List.len(words) == 2 and second == "clear"))
    } else if cmd == "pin" {
        !(List.len(words) == 2 and (second == "a" or second == "b"))
    } else if cmd == "export" {
        !(List.len(words) == 2 and List.contains(["csv", "md", "json", "graph"], second))
    } else if cmd == "preset" {
        !(List.len(words) == 3 and List.contains(["save", "load", "del"], second))
    } else {
        Bool.False
    }
}

## WorkspaceLine overwrites the replay message for preset load /
## undo / redo ("Loaded preset ...", "Undone to ..."), which hid the
## live-round attempt charge and any round loss it caused. Restate it.
note_replay_charge : Model, Model -> Model
note_replay_charge = |before, after|
    if after.attempts > before.attempts {
        suffix = if after.failed and after.fails >= fail_limit {
            " Replay counts as attempt ${after.attempts.to_str()}/${limit_for(after).to_str()}. GAME OVER - final grade ${campaign_grade(after.score)}. Press [reset]."
        } else if after.failed {
            " Replay counts as attempt ${after.attempts.to_str()}/${limit_for(after).to_str()}. Round lost (fail ${after.fails.to_str()}/${fail_limit.to_str()}). Press [next]."
        } else {
            " Replay counts as attempt ${after.attempts.to_str()}/${limit_for(after).to_str()}."
        }
        { ..after, ok: if after.failed and !before.failed { Bool.False } else { after.ok }, message: Str.concat(after.message, suffix) }
    } else {
        after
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
    seed : U64,
    fails : U64,
    failed : Bool,
    debt : U64,
    ease : U64,
    quit : Bool,
}

title = "Bill Split"
app_id = "bill-split"
help = "Enter bill, people and tip, or challenge for a graded round (hint/quit/next in a round). Try split 42.50 3 18"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

## Arcade limits: five scored attempts per round, three lost rounds end
## the campaign. Correct on the fifth attempt still clears.
attempt_limit : U64
attempt_limit = 5
## Unpaid hint debt cap: at the cap, further charged hints refuse
## until clears pay the debt down, so debt can never grow unbounded.
debt_cap : U64
debt_cap = 300

## Loss eases the next round (+1 attempt, tighter first-hint range,
## up to +2); a clear removes the ease and the table escalates.
limit_for : Model -> U64
limit_for = |model| attempt_limit + model.ease
fail_limit : U64
fail_limit = 3

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |seed| {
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
    seed: seed % 1000000,
    fails: 0,
    failed: Bool.False,
    debt: 0,
    ease: 0,
    quit: Bool.False,
}

## The example is a fixed known split; during a live (or lost) round it
## would hand over a candidate answer for free, so it locks until the
## round is cleared. In free mode and after a clear it works as before.
example : Model -> Model
example = |model|
    if model.round > 0 and !model.cleared {
        { ..model, ok: Bool.False, message: "Example is locked during a challenge round. Use [hint] (debt) or [next] to skip or [quit] to forfeit." }
    } else {
        apply(model, ["split", "42.50", "3", "18"])
    }

apply : Model, List(Str) -> Model
apply = |model, words| {
    cents = Portions.amount(Commands.arg(words, 1), 2)
    people = Portions.amount(Commands.arg(words, 2), 0)
    percent = Portions.amount(Commands.arg(words, 3), 0)
    if Commands.arg(words, 0) == "split" and List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "ERROR: use split <bill> <people> <tip_pct>, e.g. split 42.50 3 18. No currency or percent signs." }
    } else if Commands.arg(words, 0) != "split" {
        { ..model, ok: Bool.False, message: "ERROR: unknown command. Try split 42.50 3 18, or challenge / hint / quit / next." }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "ERROR: enter a bill from 0 to 999999.99 with up to two decimal places." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "ERROR: choose 1 to 100 people." }
    } else if percent > 100 {
        { ..model, ok: Bool.False, message: "ERROR: enter a whole tip percentage from 0 to 100." }
    } else {
        tip = (cents * percent + 50) / 100
        total = cents + tip
        ch = challenge_for(model.seed, model.round)
        live = model.round > 0 and !model.cleared and !model.failed and model.fails < fail_limit
        exact = live and cents == ch.bill and people == ch.people and total == ch.target
        attempts_after = if live { model.attempts + 1 } else { model.attempts }
        failed_now = live and !exact and attempts_after >= limit_for(model)
        fails_after = if failed_now { model.fails + 1 } else { model.fails }
        solved_after = if exact { model.solved + 1 } else { model.solved }
        score_after = if exact { model.score + points_for(model, attempts_after) } else { model.score }
        points = points_for(model, attempts_after)
        champion = exact and model.round == 8 and solved_after == 8
        debt_note = if exact and model.debt > 0 { " Hint debt paid down to ${debt_after_clear(model, attempts_after).to_str()} pts." } else { "" }
        lose_message = if fails_after >= fail_limit {
            "DANGER: out of attempts (${attempts_after.to_str()}/${limit_for(model).to_str()}). GAME OVER - ${fail_limit.to_str()} failed rounds, final score ${score_after.to_str()}, final grade ${campaign_grade(score_after)}. Press [reset] to restart."
        } else {
            "DANGER: out of attempts (${attempts_after.to_str()}/${limit_for(model).to_str()}). Round ${model.round.to_str()} lost (fail ${fails_after.to_str()}/${fail_limit.to_str()}), streak reset. Press [next] - loss eases the next round (+1 attempt)."
        }
        message = if model.round == 0 {
            "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip."
        } else if model.fails >= fail_limit {
            "GAME OVER - campaign ended at score ${model.score.to_str()}. Splitter still works; press [reset] to play again."
        } else if model.failed {
            "Round ${model.round.to_str()} already lost (fail ${model.fails.to_str()}/${fail_limit.to_str()}). Press [next] or [reset]; no late clear."
        } else if model.cleared {
            "Already cleared R${model.round.to_str()}. Press [next] for a harder round."
        } else if champion {
            "CHAMPION! Campaign cleared R8/8. Grade ${grade_for(points, base_points(model))} +${points.to_str()} pts, final grade ${campaign_grade(score_after)} (${score_after.to_str()}/800).${debt_note} Press [next] for Lv2 endless."
        } else if failed_now {
            lose_message
        } else if exact {
            uneven = if total % people > 0 { " Shares uneven by 1c." } else { " Even shares." }
            "Cleared R${model.round.to_str()}! Grade ${grade_for(points, base_points(model))} +${points.to_str()} pts.${uneven}${debt_note} Press [next] - win escalates: ease removed, harder split."
        } else if cents != ch.bill or people != ch.people {
            "DANGER: challenge is $${decimal(ch.bill)} / ${ch.people.to_str()} people (attempt ${attempts_after.to_str()}/${limit_for(model).to_str()}). Wrong bill/people."
        } else if total > ch.target {
            "DANGER: OVER target (${closeness(total - ch.target, ch.bill)}) (attempt ${attempts_after.to_str()}/${limit_for(model).to_str()}). Lower the tip."
        } else {
            "WARNING: under target (${closeness(ch.target - total, ch.bill)}) (attempt ${attempts_after.to_str()}/${limit_for(model).to_str()}). Raise the tip."
        }
        base = {
            ..model,
            cents: cents,
            people: people,
            percent: percent,
            ok: Bool.True,
            message: message,
            attempts: attempts_after,
            score: score_after,
            solved: solved_after,
            streak: if exact { model.streak + 1 } else if failed_now { 0 } else { model.streak },
            cleared: model.cleared or exact,
            debt: if exact { debt_after_clear(model, attempts_after) } else { model.debt },
            failed: model.failed or failed_now,
            fails: fails_after,
            workspace: model.workspace,
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

## Banded distance only: printing the exact over/under amount would
## hand over the exact tip correction after a single probe attempt.
closeness : U64, U64 -> Str
closeness = |delta, bill| if delta * 20 <= bill { "close" } else { "far" }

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

## GOAL / SCORE / GRADE / DANGER lines always show. During a live
## round the exact Total/Tip/shares are suppressed: printing them
## next to the known target would hand over the exact over/under
## delta (a calculator oracle) and make the banded close/far
## feedback pointless. They return once the round is cleared/lost.
lines : Model -> List(Str)
lines = |model| {
    live = model.round > 0 and !model.cleared and !model.failed and model.fails < fail_limit
    calc = if live { [] } else { calc_lines(model) }
    List.concat([goal_line(model), score_line(model), grade_line(model), warning_line(model)], calc)
}

## Rotating challenge table: find the whole tip percent that lands the
## total exactly on target for the stated bill and headcount. The seed
## rotates the table and nudges bills, so seeded runs are not identical
## replays; each level past 8 multiplies bills and raises tip percents
## instead of replaying the same rounds for inflated points. Target is
## always computed from bill and tip, so an exact whole-percent answer
## always exists. Seed 0 level 1 is the original table.
challenge_level : U64 -> U64
challenge_level = |round| if round == 0 { 1 } else { (round - 1) / 8 + 1 }

challenge_for : U64, U64 -> { bill : U64, people : U64, tip : U64, target : U64 }
challenge_for = |seed, round| {
    idx = if round == 0 { 0 } else { ((round - 1) % 8 + seed % 8) % 8 }
    base = if idx == 0 {
        { bill: 4000, people: 4, tip: 20 }
    } else if idx == 1 {
        { bill: 6000, people: 3, tip: 15 }
    } else if idx == 2 {
        { bill: 7500, people: 5, tip: 20 }
    } else if idx == 3 {
        { bill: 5000, people: 4, tip: 18 }
    } else if idx == 4 {
        { bill: 4550, people: 3, tip: 18 }
    } else if idx == 5 {
        { bill: 12000, people: 6, tip: 22 }
    } else if idx == 6 {
        { bill: 9999, people: 4, tip: 15 }
    } else {
        { bill: 20000, people: 8, tip: 25 }
    }
    level = challenge_level(round)
    bill = (base.bill + (seed % 7) * 125) * level
    tip_raw = base.tip + 3 * (level - 1)
    tip = if tip_raw > 100 { 100 } else { tip_raw }
    { bill, people: base.people, tip, target: bill + (bill * tip + 50) / 100 }
}

## 100 pts at level 1 (+25 per extra level), -10 per extra attempt,
## floor 10, minus unpaid hint debt (hint 1 charges 15, the exact
## reveal charges 30 more). Debt is not per-round: it survives skip,
## loss, quit, reset and restore, and is paid only by points foregone
## on clears - a floor-10 clear pays only part of a large debt, the
## rest carries on. Grades are relative to the level base, so level
## 2 does not hand out S for a hinted clear: S = full base,
## A = base-15, B = base-30, else C.
base_points : Model -> U64
base_points = |model| 100 + 25 * (challenge_level(model.round) - 1)

gross_points : Model, U64 -> U64
gross_points = |model, attempts| {
    base = base_points(model)
    extra_attempts = if attempts > 1 { attempts - 1 } else { 0 }
    deductions = 10 * extra_attempts
    if base > deductions + 10 { base - deductions } else { 10 }
}

points_for : Model, U64 -> U64
points_for = |model, attempts| {
    gross = gross_points(model, attempts)
    if gross > model.debt + 10 { gross - model.debt } else { 10 }
}

debt_after_clear : Model, U64 -> U64
debt_after_clear = |model, attempts| {
    gross = gross_points(model, attempts)
    paid = gross - points_for(model, attempts)
    if model.debt > paid { model.debt - paid } else { 0 }
}

grade_for : U64, U64 -> Str
grade_for = |points, base|
    if points >= base {
        "S"
    } else if points >= base - 15 {
        "A"
    } else if points >= base - 30 {
        "B"
    } else {
        "C"
    }

## Campaign final grade over the eight level-1 rounds (800 max).
campaign_grade : U64 -> Str
campaign_grade = |score|
    if score >= 760 {
        "S"
    } else if score >= 680 {
        "A"
    } else if score >= 560 {
        "B"
    } else {
        "C"
    }

goal_line : Model -> Str
goal_line = |model|
    if model.round == 0 {
        "GOAL: clear 8 rounds with challenge, or split freely."
    } else {
        ch = challenge_for(model.seed, model.round)
        "GOAL: R${model.round.to_str()}/8 Lv${challenge_level(model.round).to_str()} split $${decimal(ch.bill)} among ${ch.people.to_str()} to hit $${decimal(ch.target)} total."
    }

score_line : Model -> Str
score_line = |model| "SCORE: ${model.score.to_str()}  Solved: ${model.solved.to_str()}  Streak: ${model.streak.to_str()}  Attempts: ${model.attempts.to_str()}/${limit_for(model).to_str()}  Hints: ${model.hints.to_str()}  Fails: ${model.fails.to_str()}/${fail_limit.to_str()}  Debt: ${model.debt.to_str()}  Ease: +${model.ease.to_str()}"

grade_line : Model -> Str
grade_line = |model|
    if model.round == 0 {
        "GRADE: - (no campaign; S needs 760/800, hint debt ${model.debt.to_str()} owed)"
    } else if !model.cleared and !model.failed and model.fails < fail_limit {
        points_next = points_for(model, model.attempts + 1)
        "GRADE: clear next attempt +${points_next.to_str()} pts (grade ${grade_for(points_next, base_points(model))}); campaign ${campaign_grade(model.score)} pace (${model.score.to_str()}/800)"
    } else {
        "GRADE: campaign ${campaign_grade(model.score)} (${model.score.to_str()}/800)"
    }

warning_line : Model -> Str
warning_line = |model| {
    ch = challenge_for(model.seed, model.round)
    tip = (model.cents * model.percent + 50) / 100
    total = model.cents + tip
    if model.round == 0 {
        "DANGER: 5 attempts/round (+ease after a loss), 3 fails or quit = forfeit; hint debt survives reset/quit."
    } else if model.quit {
        "DANGER: forfeited. Press [reset] (seed rotates, hint debt ${model.debt.to_str()} survives)."
    } else if model.fails >= fail_limit {
        "DANGER: GAME OVER (${fail_limit.to_str()} failed rounds). Press [reset] to restart."
    } else if model.failed {
        "DANGER: round lost - out of attempts. Press [next] (loss eases the next round) or [quit]."
    } else if model.cleared and model.people == 0 {
        "CLEARED: exact total hit. Press [next] - win escalates."
    } else if model.cleared {
        if total % model.people > 0 {
            "CLEARED: exact total, shares uneven by 1c. Press [next] - win escalates."
        } else {
            "CLEARED: exact and even. Press [next] - win escalates."
        }
    } else if model.people == 0 {
        "WARNING: no split yet - find the tip % that hits the target. Exact totals stay hidden until the round ends."
    } else if model.cents != ch.bill or model.people != ch.people {
        "DANGER: bill/people do not match this challenge."
    } else if total > ch.target {
        "DANGER: OVER target (${closeness(total - ch.target, ch.bill)})."
    } else if total < ch.target {
        "WARNING: under target (${closeness(ch.target - total, ch.bill)})."
    } else {
        "WARNING: exact total entered."
    }
}

status_message : Model -> Str
status_message = |model|
    if model.quit {
        "FORFEIT - final score ${model.score.to_str()}, final grade ${campaign_grade(model.score)}, hint debt ${model.debt.to_str()} owed. Press [reset]."
    } else if model.fails >= fail_limit {
        "GAME OVER - final score ${model.score.to_str()}. Press [reset] to restart."
    } else if model.failed {
        "Round ${model.round.to_str()} lost (fail ${model.fails.to_str()}/${fail_limit.to_str()}). Press [next]."
    } else if model.cleared {
        "Cleared R${model.round.to_str()}! Press [next] for the next challenge."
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
    } else if cmd == "quit" and List.len(words) == 1 {
        Handled(give_quit(model))
    } else if List.contains(["challenge", "hint", "next", "quit"], cmd) {
        Handled({ ..model, ok: Bool.False, message: "ERROR: use challenge, hint, next, or quit on its own, with no extra words." })
    } else {
        NotChallenge
    }
}

start_challenge : Model -> Model
start_challenge = |model| {
    if model.round == 0 {
        next = { ..model, round: 1, attempts: 0, hints: 0, cleared: Bool.False, failed: Bool.False, quit: Bool.False, ease: 0, cents: 0, people: 0, percent: 0, ok: Bool.True, message: "" }
        { ..next, message: goal_line(next) }
    } else if model.fails >= fail_limit {
        { ..model, ok: Bool.False, message: "GAME OVER - final score ${model.score.to_str()}. Press [reset] to restart the campaign." }
    } else if model.failed {
        { ..model, ok: Bool.False, message: "Round ${model.round.to_str()} lost. Press [next] for the next round or [reset] to restart." }
    } else if model.cleared {
        { ..model, ok: Bool.True, message: "Round ${model.round.to_str()} cleared. Press [next] for a harder round." }
    } else {
        { ..model, ok: Bool.True, message: goal_line(model) }
    }
}

## Hints charge debt, not a per-round discount: 15 for the range,
## 30 more for the exact reveal. The debt survives skip/loss/quit/
## reset/restore and is paid from later clears, so hint-then-reset
## cannot launder a revealed answer into a clean score. Re-asking
## in the same round repeats the already-charged reveal for free.
give_hint : Model -> Model
give_hint = |model| {
    if model.round == 0 {
        { ..model, ok: Bool.False, message: "ERROR: no challenge yet. Enter challenge to start round 1." }
    } else if model.fails >= fail_limit {
        { ..model, ok: Bool.False, message: "ERROR: campaign over. Press [reset] to restart." }
    } else if model.failed {
        { ..model, ok: Bool.False, message: "ERROR: round lost - no hints after the fact. Press [next] or [quit]." }
    } else if model.cleared {
        { ..model, ok: Bool.False, message: "ERROR: already cleared. Press [next] for a harder round." }
    } else {
        ch = challenge_for(model.seed, model.round)
        charge = if model.hints == 0 { 15 } else if model.hints == 1 { 30 } else { 0 }
        if model.debt + charge > debt_cap {
            { ..model, ok: Bool.False, message: "ERROR: hint debt cap ${debt_cap.to_str()} reached (owed ${model.debt.to_str()}). Clear rounds to pay it down first." }
        } else {
            range = if model.ease >= 2 { 3 } else if model.ease == 1 { 4 } else { 5 }
            low = if ch.tip >= range { ch.tip - range } else { 0 }
            high = if ch.tip + range > 100 { 100 } else { ch.tip + range }
            hints = if model.hints < 2 { model.hints + 1 } else { 2 }
            debt = model.debt + charge
            message = if model.hints == 0 {
                "Hint: tip is between ${low.to_str()}% and ${high.to_str()}%. Debt +15 (owed ${debt.to_str()}); debt survives reset/quit."
            } else if model.hints == 1 {
                "Hint: tip is exactly ${ch.tip.to_str()}%. Enter split ${decimal(ch.bill)} ${ch.people.to_str()} ${ch.tip.to_str()}. Debt +30 (owed ${debt.to_str()}); debt survives reset/quit."
            } else {
                "Hint already revealed: tip is exactly ${ch.tip.to_str()}% (no extra charge; both hints already charged to debt ${debt.to_str()})."
            }
            { ..model, hints: hints, debt: debt, ok: Bool.True, message: message }
        }
    }
}

## Quit is a forfeit: the campaign ends now with its current score
## and grade, challenge/next/hint refuse, and unpaid hint debt is
## still owed after the reset that starts the next campaign.
give_quit : Model -> Model
give_quit = |model|
    if model.round == 0 {
        { ..model, ok: Bool.False, message: "ERROR: no campaign to forfeit. Enter challenge first." }
    } else if model.quit or model.fails >= fail_limit {
        { ..model, ok: Bool.False, message: "ERROR: campaign already over. Press [reset]." }
    } else {
        { ..model, quit: Bool.True, failed: model.failed or !model.cleared, fails: fail_limit, streak: 0, ok: Bool.False, message: "FORFEIT: campaign quit at R${model.round.to_str()} - final score ${model.score.to_str()}, final grade ${campaign_grade(model.score)}. Hint debt ${model.debt.to_str()} pts survives [reset]." }
    }

next_challenge : Model -> Model
next_challenge = |model| {
    if model.round == 0 {
        { ..model, ok: Bool.False, message: "ERROR: no challenge yet. Enter challenge to start round 1." }
    } else if model.fails >= fail_limit {
        { ..model, ok: Bool.False, message: "ERROR: campaign over - final score ${model.score.to_str()}, final grade ${campaign_grade(model.score)}. Press [reset] to restart the campaign." }
    } else if model.round >= 1000 {
        { ..model, ok: Bool.False, message: "Round cap reached at R${model.round.to_str()}. Press [reset] for a fresh campaign." }
    } else if !model.cleared and !model.failed and model.fails + 1 >= fail_limit {
        ## Skipping a live round records a fail, so [next] cannot be
        ## used to farm higher-level rounds for inflated points; the
        ## third skip ends the campaign on the spot.
        lost = { ..model, failed: Bool.True, fails: model.fails + 1, streak: 0, ok: Bool.False, message: "" }
        { ..lost, message: "DANGER: skipped live round ${model.round.to_str()} (fail ${lost.fails.to_str()}/${fail_limit.to_str()}). GAME OVER - final score ${model.score.to_str()}, final grade ${campaign_grade(model.score)}. Press [reset]." }
    } else {
        skipped = !model.cleared and !model.failed
        fails_after = if skipped { model.fails + 1 } else { model.fails }
        next = {
            ..model,
            round: model.round + 1,
            attempts: 0,
            hints: 0,
            cleared: Bool.False,
            failed: Bool.False,
            cents: 0,
            people: 0,
            percent: 0,
            fails: fails_after,
            ease: if model.cleared { 0 } else if model.ease < 2 { model.ease + 1 } else { 2 },
            streak: if model.cleared { model.streak } else { 0 },
            ok: Bool.True,
            message: "",
        }
        prefix = if model.cleared { "Next round - win escalates (ease removed)." } else if model.failed { "Round lost. Next round eased (+1 attempt, tighter hint range)." } else { "Skipped live round (fail ${fails_after.to_str()}/${fail_limit.to_str()}). Streak reset; next round eased." }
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
        Ok({ ..model, cents: 0, people: 0, percent: 0, message: if model.round > 0 { status_message(model) } else { help }, ok: Bool.True })
    } else {
        words = Str.split_on(text, " ")
        cents = Portions.amount(Commands.arg(words, 1), 2)
        people = Portions.amount(Commands.arg(words, 2), 0)
        percent = Portions.amount(Commands.arg(words, 3), 0)
        if Commands.arg(words, 0) != "split" or List.len(words) != 4 or cents == Portions.invalid or people < 1 or people > 100 or percent > 100 {
            Err(BadState)
        } else {
            ## Replaying a saved split during a live round reveals its
            ## over/under/exact verdict in the warning line, so a replay
            ## that changes the calculation costs one scored attempt,
            ## exactly like submitting it. Replaying the identical
            ## calculation reveals nothing and is free. A replay never
            ## clears the round by itself.
            live = model.round > 0 and !model.cleared and !model.failed and model.fails < fail_limit
            changed = cents != model.cents or people != model.people or percent != model.percent
            charged = live and changed
            attempts_after = if charged { model.attempts + 1 } else { model.attempts }
            failed_now = charged and attempts_after >= limit_for(model)
            fails_after = if failed_now { model.fails + 1 } else { model.fails }
            message = if failed_now and fails_after >= fail_limit {
                "DANGER: replay used the last attempt (${attempts_after.to_str()}/${limit_for(model).to_str()}). GAME OVER - press [reset]."
            } else if failed_now {
                "DANGER: replay used the last attempt (${attempts_after.to_str()}/${limit_for(model).to_str()}). Round lost (fail ${fails_after.to_str()}/${fail_limit.to_str()}). Press [next]."
            } else if charged {
                "Replay counts as attempt ${attempts_after.to_str()}/${limit_for(model).to_str()}. Bill: $${decimal(cents)} before a ${percent.to_str()}% tip."
            } else {
                "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip."
            }
            Ok({
                ..model,
                cents,
                people,
                percent,
                ok: Bool.True,
                message,
                attempts: attempts_after,
                failed: model.failed or failed_now,
                fails: fails_after,
                streak: if failed_now { 0 } else { model.streak },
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
    ## Fresh/default (and the plain example) stay byte-identical:
    ## no suffix at all until a campaign, seed, or hint debt exists.
    if model.round == 0 and model.score == 0 and model.seed == 0 and model.fails == 0 and model.debt == 0 and !model.quit {
        ""
    } else {
        cleared01 = if model.cleared { "1" } else { "0" }
        failed01 = if model.failed { "1" } else { "0" }
        quit01 = if model.quit { "1" } else { "0" }
        ";ch=${model.round.to_str()},${model.score.to_str()},${model.solved.to_str()},${model.attempts.to_str()},${model.hints.to_str()},${model.streak.to_str()},${cleared01},${model.seed.to_str()},${model.fails.to_str()},${failed01},${model.debt.to_str()},${model.ease.to_str()},${quit01}"
    }
}

snapshot : Model -> Str
snapshot = |model| {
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

restore : Str -> Model
restore = |text| {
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
                    ## Legacy suffixes have seven or ten fields;
                    ## seed/fails/failed and debt/ease/quit default
                    ## to a fresh unseeded, debt-free campaign.
                    seed = if List.len(fields) >= 10 { Portions.amount(Commands.arg(fields, 7), 0) } else { 0 }
                    fails = if List.len(fields) >= 10 { Portions.amount(Commands.arg(fields, 8), 0) } else { 0 }
                    failed01 = if List.len(fields) >= 10 { Portions.amount(Commands.arg(fields, 9), 0) } else { 0 }
                    debt = if List.len(fields) == 13 { Portions.amount(Commands.arg(fields, 10), 0) } else { 0 }
                    ease = if List.len(fields) == 13 { Portions.amount(Commands.arg(fields, 11), 0) } else { 0 }
                    quit01 = if List.len(fields) == 13 { Portions.amount(Commands.arg(fields, 12), 0) } else { 0 }
                    cleared = cleared01 == 1
                    failed = failed01 == 1
                    quit = quit01 == 1
                    limit = attempt_limit + ease
                    ## Tamper checks: every field must be reachable in
                    ## real play, so a hand-edited snapshot cannot mint
                    ## score, solved rounds, streak, or a clear, and no
                    ## field is large enough to overflow later arithmetic.
                    round_capped = if round > 1000 { 1000 } else { round }
                    solved_capped = if solved > 1000 { 1000 } else { solved }
                    max_score = solved_capped * (100 + 25 * (challenge_level(round_capped) - 1))
                    shape_ok = (List.len(fields) == 7 or List.len(fields) == 10 or List.len(fields) == 13) and
                        round != Portions.invalid and round <= 1000 and
                        score != Portions.invalid and solved != Portions.invalid and
                        attempts != Portions.invalid and attempts <= attempt_limit + 2 and
                        hints <= 2 and streak != Portions.invalid and
                        cleared01 <= 1 and seed != Portions.invalid and seed < 1000000 and
                        fails <= fail_limit and failed01 <= 1 and
                        debt != Portions.invalid and debt <= debt_cap and debt % 5 == 0 and
                        ease <= 2 and quit01 <= 1
                    ## Reachability, incl. states the old checks made
                    ## un-restorable: a third skip / quit ends the
                    ## campaign with attempts below the limit, and an
                    ## eased round implies an earlier fail. Current
                    ## (13-field) snapshots cannot erase hint debt
                    ## while keeping the hints it bought.
                    state_ok = solved <= round and streak <= solved and
                        score <= max_score and score >= 10 * solved_capped and
                        !(cleared and failed) and
                        (!cleared or (solved >= 1 and streak >= 1 and attempts >= 1)) and
                        (!failed or (fails >= 1 and (attempts >= limit or fails >= fail_limit))) and
                        (attempts < limit or cleared or failed) and
                        (round == 0 or solved < round or cleared) and
                        (round == 0 or quit or solved + fails <= round) and
                        score % 5 == 0 and
                        (fails < fail_limit or failed or quit) and
                        (!quit or (round > 0 and fails == fail_limit and (failed or cleared))) and
                        (ease == 0 or (round >= 2 and fails >= 1)) and
                        (List.len(fields) != 13 or cleared or hints == 0 or (hints == 1 and debt >= 15) or (hints == 2 and debt >= 45)) and
                        (round > 0 or (score == 0 and solved == 0 and attempts == 0 and hints == 0 and streak == 0 and fails == 0 and ease == 0 and !cleared and !failed and !quit))
                    if !(shape_ok and state_ok) {
                        Err(BadSnapshot)
                    } else {
                        next = { ..domain, workspace: saved.state, round, score, solved, attempts, hints, streak, cleared, seed, fails, failed, debt, ease, quit, message: "" }
                        Ok({ ..next, message: if round > 0 { status_message(next) } else if debt > 0 { "Restored. Hint debt ${debt.to_str()} pts still owed; it is paid from your next clears." } else { domain.message } })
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
expect lines(example(init(0))) == ["GOAL: clear 8 rounds with challenge, or split freely.", "SCORE: 0  Solved: 0  Streak: 0  Attempts: 0/5  Hints: 0  Fails: 0/3  Debt: 0  Ease: +0", "GRADE: - (no campaign; S needs 760/800, hint debt 0 owed)", "DANGER: 5 attempts/round (+ease after a loss), 3 fails or quit = forfeit; hint debt survives reset/quit.", "Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
expect lines(update(init(0), 1, "split 0.05 2 10")) == ["GOAL: clear 8 rounds with challenge, or split freely.", "SCORE: 0  Solved: 0  Streak: 0  Attempts: 0/5  Hints: 0  Fails: 0/3  Debt: 0  Ease: +0", "GRADE: - (no campaign; S needs 760/800, hint debt 0 owed)", "DANGER: 5 attempts/round (+ease after a loss), 3 fails or quit = forfeit; hint debt survives reset/quit.", "Total: $0.06", "Tip: $0.01", "2 people pay $0.03"]
expect !update(init(0), 1, "split 10 0 0").ok
expect !update(init(0), 1, "split 1.111 3 0").ok
expect !update(init(0), 1, "split 1 3 101").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "$16.72")
expect Str.contains(view(example(init(0))), "Bill Split")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "split 42.50 3 18"
expect lines(restore("split 42.50 3 18")) == ["GOAL: clear 8 rounds with challenge, or split freely.", "SCORE: 0  Solved: 0  Streak: 0  Attempts: 0/5  Hints: 0  Fails: 0/3  Debt: 0  Ease: +0", "GRADE: - (no campaign; S needs 760/800, hint debt 0 owed)", "DANGER: 5 attempts/round (+ease after a loss), 3 fails or quit = forfeit; hint debt survives reset/quit.", "Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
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
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == lines(init(0)) and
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
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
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
    m5 = update(update(m4, 1, "next"), 1, "split 45.50 3 18")
    m6 = update(update(m5, 1, "next"), 1, "split 120 6 22")
    m7 = update(update(m6, 1, "next"), 1, "split 99.99 4 15")
    m8 = update(update(m7, 1, "next"), 1, "split 200 8 25")
    m9 = update(m8, 1, "next")
    m9s = update(m9, 1, "split 80 4 23")
    m1.cleared and m1.score == 100 and Str.contains(m1.message, "Grade S") and
        m8.solved == 8 and m8.score == 800 and m8.streak == 8 and
        Str.contains(m8.message, "CHAMPION") and Str.contains(m8.message, "final grade S") and
        m9.round == 9 and !m9.cleared and Str.contains(goal_line(m9), "Lv2") and
        Str.contains(goal_line(m9), "$80.00") and
        m9s.cleared and m9s.score == 925 and Str.contains(m9s.message, "Grade S")
}
expect {
    m0 = update(init(0), 1, "challenge")
    over = update(m0, 1, "split 40 4 25")
    hinted = update(over, 1, "hint")
    solved = update(hinted, 1, "split 40 4 20")
    over.attempts == 1 and !over.cleared and Str.contains(over.message, "OVER target (close)") and !Str.contains(over.message, "$2.00") and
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
        solved.cleared and solved.score == 55 and solved.debt == 0 and Str.contains(solved.message, "Grade C")
}
expect {
    a0 = update(init(0), 1, "[Play]")
    a1 = update(a0, 1, "[Hint]")
    a2 = update(a1, 1, "divide 40 4 20")
    a3 = update(a2, 1, "[Next]")
    c3 = update(update(update(update(init(0), 1, "challenge"), 1, "hint"), 1, "split 40 4 20"), 1, "next")
    a0.round == 1 and a1.hints == 1 and a2.cleared and a2.score == 85 and
        Str.contains(a2.message, "Grade A") and a3.round == 2 and
        snapshot(a3) == snapshot(c3) and
        Str.contains(view(init(0)), "Buttons: [challenge] [example] [help] [reset]") and
        Str.contains(view(a3), "GOAL: R2/8")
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
    m4 = update(m3, 1, "split 75 5 20")
    m5 = update(update(m4, 1, "next"), 1, "next")
    solved = update(m5, 1, "split 45.50 3 18")
    m2.round == 2 and m2.streak == 1 and m3.round == 3 and m3.streak == 0 and m3.fails == 1 and
        Str.contains(m3.message, "Skipped live round (fail 1/3)") and
        m4.cleared and m5.round == 5 and m5.fails == 2 and
        solved.cleared and solved.solved == 3 and solved.score == 300 and
        Str.contains(Str.join_with(lines(solved), "\n"), "uneven")
}
expect {
    legacy = restore("split 42.50 3 18")
    c = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    restored = restore(snapshot(c))
    mid = update(update(init(0), 1, "challenge"), 1, "hint")
    mid_restored = restore(snapshot(mid))
    legacy.round == 0 and legacy.score == 0 and
        Str.starts_with(snapshot(c), "ws1\n") and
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
    Str.contains(under.message, "under target (far)") and !Str.contains(under.message, "$4.00") and
        resumed.round == 1 and resumed.attempts == 1 and
        solved.cleared and solved.score == 90 and Str.contains(solved.message, "Grade A") and
        !late_hint.ok and late_hint.hints == 0 and
        m2.round == 2 and m2.attempts == 0 and m2.hints == 0
}

## Arcade second pass: lose to completion, seed, anti-peek, tamper checks.
expect {
    r1 = update(init(0), 1, "challenge")
    w1 = update(update(update(update(update(r1, 1, "split 40 4 0"), 1, "split 40 4 1"), 1, "split 40 4 2"), 1, "split 40 4 3"), 1, "split 40 4 4")
    late = update(w1, 1, "split 40 4 20")
    late_hint = update(w1, 1, "hint")
    r2 = update(w1, 1, "next")
    w2 = update(update(update(update(update(update(r2, 1, "split 60 3 0"), 1, "split 60 3 1"), 1, "split 60 3 2"), 1, "split 60 3 3"), 1, "split 60 3 4"), 1, "split 60 3 5")
    r3 = update(w2, 1, "next")
    w3 = update(update(update(update(update(update(update(r3, 1, "split 75 5 0"), 1, "split 75 5 1"), 1, "split 75 5 2"), 1, "split 75 5 3"), 1, "split 75 5 4"), 1, "split 75 5 5"), 1, "split 75 5 6")
    no_next = update(w3, 1, "next")
    no_challenge = update(w3, 1, "challenge")
    restarted = update(w3, 1, "[reset]")
    w1.failed and w1.fails == 1 and w1.attempts == 5 and w1.streak == 0 and
        Str.contains(w1.message, "Round 1 lost") and
        !late.cleared and late.score == 0 and late.attempts == 5 and
        !late_hint.ok and r2.round == 2 and !r2.failed and
        w3.failed and w3.fails == 3 and Str.contains(w3.message, "GAME OVER") and
        !no_next.ok and no_next.round == 3 and !no_challenge.ok and
        restarted.round == 0 and restarted.fails == 0 and !restarted.failed and
        update(restarted, 1, "challenge").round == 1
}
expect {
    seeded = update(init(1), 1, "challenge")
    plain = update(init(0), 1, "challenge")
    restored = restore(snapshot(seeded))
    reset_seeded = update(seeded, 1, "reset")
    replayed = update(reset_seeded, 1, "challenge")
    goal_line(seeded) != goal_line(plain) and
        restored.seed == 1 and restored.round == 1 and goal_line(restored) == goal_line(seeded) and
        reset_seeded.seed == 2 and reset_seeded.round == 0 and
        goal_line(replayed) != goal_line(seeded)
}
expect {
    c = update(init(0), 1, "challenge")
    ex = update(c, 1, "example")
    saved = update(update(init(0), 1, "split 40 4 20"), 1, "preset save answer")
    live = update(saved, 1, "challenge")
    locked_history = update(live, 1, "history")
    locked_export = update(live, 1, "export csv")
    locked_compare = update(live, 1, "compare")
    peeked = update(live, 1, "preset load answer")
    solved = update(peeked, 1, "split 40 4 20")
    !ex.ok and ex.attempts == 0 and ex.people == 0 and
        !locked_history.ok and !locked_export.ok and !locked_compare.ok and
        locked_history.attempts == 0 and
        peeked.attempts == 1 and !peeked.cleared and
        solved.cleared and solved.attempts == 2 and solved.score == 90
}
expect {
    c = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    head = Commands.arg(Str.split_on(snapshot(c), ";ch="), 0)
    minted = restore("${head};ch=1,999999,1,1,0,1,1,0,0,0")
    fake_clear = restore("${head};ch=1,0,0,1,0,0,1,0,0,0")
    fake_hints = restore("${head};ch=1,0,0,0,99,0,0,0,0,0")
    huge_round = restore("${head};ch=999999,0,0,0,0,0,0,0,0,0")
    legacy = restore(encode_ws_snapshot("split 40 4 20;ch=1,100,1,1,0,1,1", empty_workspace))
    minted.round == 0 and minted.score == 0 and
        fake_clear.round == 0 and fake_hints.round == 0 and huge_round.round == 0 and
        legacy.round == 1 and legacy.cleared and legacy.score == 100 and legacy.seed == 0 and !legacy.failed
}
expect {
    caps = update(update(update(init(0), 1, "PLAY"), 1, "HINT"), 1, "SPLIT 40 4 20")
    saved = update(example(init(0)), 1, "Preset SAVE Dinner")
    listed = update(saved, 1, "PRESETS")
    pinned = update(update(saved, 1, "Pin A"), 1, "split 100 4 20")
    compared = update(update(pinned, 1, "pin B"), 1, "COMPARE")
    tabbed = update(init(0), 1, "split\t40\t4\t20")
    caps.cleared and caps.score == 85 and
        saved.ok and Str.contains(listed.message, "Dinner") and
        compared.ok and Str.contains(compared.message, "$120.00") and
        tabbed.ok and tabbed.people == 4
}
expect {
    c = update(init(0), 1, "challenge")
    h3 = update(update(update(c, 1, "hint"), 1, "hint"), 1, "hint")
    solved = update(h3, 1, "split 40 4 20")
    lost = update(update(update(update(update(c, 1, "split 40 4 0"), 1, "split 40 4 1"), 1, "split 40 4 2"), 1, "split 40 4 3"), 1, "split 40 4 4")
    lost_restored = restore(snapshot(lost))
    h3.hints == 2 and Str.contains(h3.message, "no extra charge") and
        solved.cleared and solved.score == 55 and
        lost_restored.failed and lost_restored.fails == 1 and lost_restored.attempts == 5 and lost_restored.round == 1
}
expect {
    help_ok = update(init(0), 1, "help")
    bracket_help = update(init(0), 1, "[help]")
    arity = update(init(0), 1, "split 40 4")
    help_ok.ok and bracket_help.ok and
        Str.contains(view(init(0)), "Buttons: [challenge] [example] [help] [reset]") and
        !arity.ok and Str.contains(arity.message, "split <bill> <people> <tip_pct>")
}

## Arcade third pass: state-aware buttons, skip-as-fail, replay notice,
## tighter snapshot validation, extra-word notices.
expect {
    free = view(init(0))
    live = update(init(0), 1, "ChAlLeNgE")
    hinted = update(live, 1, "[HiNt]")
    cleared = update(hinted, 1, "SpLiT 40 4 20")
    Str.contains(free, "Buttons: [challenge] [example] [help] [reset]") and
        Str.contains(view(live), "Buttons: [hint] [quit] [next] [reset] [help]") and
        live.round == 1 and hinted.hints == 1 and cleared.cleared and
        Str.contains(view(cleared), "Buttons: [next] [example] [quit] [reset] [help]")
}
expect {
    c = update(init(0), 1, "challenge")
    s1 = update(c, 1, "next")
    s2 = update(s1, 1, "next")
    s3 = update(s2, 1, "next")
    restarted = update(s3, 1, "[reset]")
    s1.round == 2 and s1.fails == 1 and s2.round == 3 and s2.fails == 2 and
        s3.round == 3 and s3.fails == 3 and s3.failed and !s3.ok and
        Str.contains(s3.message, "GAME OVER") and Str.contains(s3.message, "final grade") and
        Str.contains(view(s3), "Buttons: [reset] [help]") and
        restarted.round == 0 and restarted.fails == 0
}
expect {
    saved = update(update(init(0), 1, "split 40 4 20"), 1, "preset save answer")
    live = update(saved, 1, "challenge")
    locked = update(live, 1, "presets")
    peeked = update(live, 1, "preset load answer")
    !locked.ok and locked.attempts == 0 and
        peeked.attempts == 1 and Str.contains(peeked.message, "Replay counts as attempt 1/5")
}
expect {
    c = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    head = Commands.arg(Str.split_on(snapshot(c), ";ch="), 0)
    sixth_attempt = restore("${head};ch=1,0,0,6,0,0,0,0,0,0")
    minted_score = restore("${head};ch=8,799,8,1,0,8,1,0,0,0")
    phantom_solve = restore("${head};ch=1,100,1,1,0,1,0,0,0,0")
    sixth_attempt.round == 0 and minted_score.round == 0 and phantom_solve.round == 0
}
expect {
    c = update(init(0), 1, "challenge")
    help_extra = update(c, 1, "help please")
    reset_extra = update(c, 1, "reset now")
    example_extra = update(c, 1, "example please")
    compare_extra = update(c, 1, "compare a b")
    !help_extra.ok and Str.contains(help_extra.message, "no extra words") and
        !reset_extra.ok and reset_extra.round == 1 and
        !example_extra.ok and !compare_extra.ok and compare_extra.attempts == 0
}

## Arcade quarter pass: quit=forfeit, hint debt survives quit/reset/
## restore and is paid from clears, seed rotates on campaign reset.
expect {
    c = update(init(0), 1, "challenge")
    h2 = update(update(c, 1, "hint"), 1, "hint")
    q = update(h2, 1, "[quit]")
    restored = restore(snapshot(q))
    r = update(q, 1, "reset")
    r_restored = restore(snapshot(r))
    c2 = update(r, 1, "challenge")
    paid = update(c2, 1, "split 61.25 3 15")
    h2.debt == 45 and !q.ok and q.quit and q.failed and q.fails == 3 and q.debt == 45 and
        Str.contains(q.message, "FORFEIT") and Str.contains(view(q), "Buttons: [reset] [help]") and
        !update(q, 1, "next").ok and !update(q, 1, "challenge").ok and
        restored.quit and restored.debt == 45 and restored.fails == 3 and
        r.round == 0 and r.debt == 45 and r.seed == 1 and
        r_restored.round == 0 and r_restored.debt == 45 and r_restored.seed == 1 and
        paid.cleared and paid.score == 55 and paid.debt == 0
}
## Loss eases (extra attempt, tighter hint range); win escalates
## (ease removed, harder table round).
expect {
    r1 = update(init(0), 1, "challenge")
    lost = update(update(update(update(update(r1, 1, "split 40 4 0"), 1, "split 40 4 1"), 1, "split 40 4 2"), 1, "split 40 4 3"), 1, "split 40 4 4")
    r2 = update(lost, 1, "next")
    hinted = update(r2, 1, "hint")
    cleared = update(hinted, 1, "split 60 3 15")
    r3 = update(cleared, 1, "next")
    lost.failed and r2.round == 2 and r2.ease == 1 and
        Str.contains(score_line(r2), "Attempts: 0/6") and
        Str.contains(hinted.message, "between 11% and 19%") and hinted.debt == 15 and
        cleared.cleared and cleared.score == 85 and cleared.debt == 0 and
        r3.round == 3 and r3.ease == 0 and Str.contains(r3.message, "win escalates")
}
## Junk is an ERROR with zero state change (snapshot-identical).
expect {
    c = update(init(0), 1, "challenge")
    j1 = update(c, 1, "")
    j2 = update(c, 1, "frobnicate")
    j3 = update(c, 1, "preset bogus x")
    j4 = update(c, 1, "export bogus")
    j5 = update(c, 1, "pin c")
    j6 = update(c, 1, "history bogus")
    j7 = update(c, 1, "quit now")
    j8 = update(c, 1, "split 40 4")
    free_quit = update(init(0), 1, "quit")
    alias_quit = update(c, 1, "forfeit")
    !j1.ok and !j2.ok and !j3.ok and !j4.ok and !j5.ok and !j6.ok and !j7.ok and !j8.ok and
        Str.starts_with(j1.message, "ERROR:") and Str.starts_with(j2.message, "ERROR:") and
        Str.starts_with(j3.message, "ERROR:") and Str.starts_with(j7.message, "ERROR:") and
        snapshot(j1) == snapshot(c) and snapshot(j2) == snapshot(c) and
        snapshot(j3) == snapshot(c) and snapshot(j4) == snapshot(c) and
        snapshot(j5) == snapshot(c) and snapshot(j6) == snapshot(c) and
        snapshot(j7) == snapshot(c) and snapshot(j8) == snapshot(c) and
        !free_quit.ok and free_quit.round == 0 and alias_quit.quit
}
## No calculator oracle in a live round: exact totals are hidden
## until the round ends; GOAL/SCORE/GRADE/DANGER lines always show.
expect {
    c = update(init(0), 1, "challenge")
    over = update(c, 1, "split 40 4 25")
    cleared = update(over, 1, "split 40 4 20")
    live_text = Str.join_with(lines(over), "\n")
    Str.contains(live_text, "GOAL: R1/8") and Str.contains(live_text, "SCORE:") and
        Str.contains(live_text, "GRADE:") and Str.contains(live_text, "DANGER: OVER target (close)") and
        !Str.contains(live_text, "Total:") and !Str.contains(view(over), "$50.00") and
        cleared.cleared and Str.contains(Str.join_with(lines(cleared), "\n"), "Total: $48.00")
}
## Snapshot forgery: debt cannot be erased while keeping its hints,
## ease/quit must be reachable; skip-third and eased states restore.
expect {
    c = update(update(init(0), 1, "challenge"), 1, "split 40 4 20")
    head = Commands.arg(Str.split_on(snapshot(c), ";ch="), 0)
    erased_debt = restore("${head};ch=1,0,0,0,2,0,0,0,0,0,0,0,0")
    forged_ease = restore("${head};ch=2,0,0,0,0,0,0,0,0,0,0,2,0")
    forged_quit = restore("${head};ch=1,0,0,0,0,0,0,0,0,1,0,0,1")
    skipped = update(update(update(update(init(0), 1, "challenge"), 1, "next"), 1, "next"), 1, "next")
    skipped_restored = restore(snapshot(skipped))
    erased_debt.round == 0 and forged_ease.round == 0 and forged_quit.round == 0 and
        skipped_restored.round == 3 and skipped_restored.fails == 3 and skipped_restored.failed
}
