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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), layout_help(model))

layout_help : Model -> Str
layout_help = |model| {
    ch = model.challenge
    if ch.phase == Playing {
        "GOAL: clear 8 of 10 rounds. DANGER: a 2x overdose costs a life. Answer in grams, or hint, next, quit."
    } else if ch.phase == Won {
        "Pool rescued. Next starts level ${next_level(ch.level).to_str()}; Challenge retries level ${ch.level.to_str()}; Quit exits."
    } else if ch.phase == Lost {
        "Pool lost. Next retries level ${ch.level.to_str()} with new pools; Quit exits."
    } else {
        "GOAL: clear 8 of 10 Pool Rescue rounds. Try: challenge, or dose 30000 10 30."
    }
}

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    format_ascii_lines(raw_lines, 78)
}

records : Model -> Str
records = |model| Panel.records(panel(model))

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

dispatch_cmd : Model, Str -> Model
dispatch_cmd = |model, text| Commands.dispatch(model, text, 300, "Dose a pool. ${help} ${challenge_help} ${workspace_help}", { reset: |_seed| reset_cmd(model), example, apply: run_words })

## Every declared Buttons label works typed verbatim, bracketed, or
## in any case, in the text box and the terminal alike: the verb (and
## known sub-verbs / numeric arguments) are canonicalised to one
## lowercase spelling before dispatch, so nothing downstream - the
## workspace, the snapshot words, or the game - ever records an alias
## spelling. Preset names keep their case. Multiline and over-long
## input is handed to dispatch untouched so it is rejected loudly,
## and every failure result is prefixed ERROR so invalid input is
## never silent.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    result = if Str.contains(raw, "\n") or Str.contains(raw, "\r") or Str.count_utf8_bytes(raw) > 300 {
        dispatch_cmd(model, raw)
    } else {
        words = List.keep_if(Str.split_on(raw, " "), |word| word != "")
        canon = canonical_words(words)
        verb = Commands.arg(canon, 0)
        if (verb == "reset" or verb == "example") and List.len(canon) != 1 {
            guidance(model, "Type ${verb} on its own.")
        } else {
            dispatch_cmd(model, Str.join_with(canon, " "))
        }
    }
    if result.ok or Str.starts_with(result.message, "ERROR:") {
        result
    } else {
        { ..result, message: "ERROR: ${result.message}" }
    }
}

## Only one balanced outer bracket pair is stripped, so a declared
## Buttons label works verbatim while junk with embedded brackets
## ("[chall]enge", "[[Hint]]", "answer [3]6") stays unrecognised
## and is rejected loudly instead of mutating the run.
strip_brackets : Str -> Str
strip_brackets = |word| {
    bytes = Str.to_utf8(word)
    inner = List.drop_last(List.drop_first(bytes, 1), 1)
    if List.len(bytes) >= 2 and List.first(bytes) == Ok(91) and List.last(bytes) == Ok(93) and !List.contains(inner, 91) and !List.contains(inner, 93) {
        match Str.from_utf8(inner) {
            Ok(clean) => clean
            Err(_) => word
        }
    } else {
        word
    }
}

normalize_token : Str -> Str
normalize_token = |word| RocText.lowercase(strip_brackets(word))

known_verb : Str -> Bool
known_verb = |verb| List.contains(["challenge", "answer", "hint", "next", "quit", "help", "dose", "example", "reset", "preset", "presets", "history", "pin", "compare", "undo", "redo", "export"], verb)

canonical_words : List(Str) -> List(Str)
canonical_words = |words| {
    verb = normalize_token(Commands.arg(words, 0))
    List.map_with_index(words, |word, i| {
        token = normalize_token(word)
        if i == 0 and (known_verb(token) or num_ok(strip_brackets(word), 0, 100000)) {
            token
        } else if i == 1 and verb == "preset" and List.contains(["save", "load", "del"], token) {
            token
        } else if i == 1 and ((verb == "quit" and token == "challenge") or (verb == "history" and token == "clear") or (verb == "pin" and (token == "a" or token == "b")) or (verb == "export" and List.contains(["csv", "md", "json", "graph"], token))) {
            token
        } else if i >= 1 and (verb == "answer" or verb == "dose") {
            strip_brackets(word)
        } else {
            word
        }
    })
}

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_challenge(model, words) {
    Handled(challenged) => challenged
    NotChallenge => if model.challenge.phase == Playing and workspace_verb(words) {
        guidance(model, "Workspace is locked during Pool Rescue: history, presets, compare, export, undo and redo could reveal a saved dose. Answer in grams, hint, next to skip, or quit first.")
    } else {
        match apply_workspace(model, words) {
            Handled(next_model) => next_model
            NotWorkspace => apply(model, words)
        }
    }
}

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    challenge : Challenge,
}

## Pool Rescue arcade mode. A run lives entirely in this record.
## The calculator keeps working between runs, but dose/example and
## every workspace command are locked while a round is live: they would
## print the exact answer for free and make the hint cost pointless.
Phase : [Idle, Playing, Won, Lost]

Challenge : {
    phase : Phase,
    seed : U64,
    level : U64,
    round_no : U64,
    lives : U64,
    tries_left : U64,
    score : U64,
    streak : U64,
    best_streak : U64,
    cleared : U64,
    hints_used : U64,
    hinted : Bool,
    penalty : U64,
    feedback : U64,
    last_guess : U64,
    last_exact : U64,
    last_award : U64,
    best_score : U64,
}

RoundParams : {
    litres : U64,
    current : U64,
    target : U64,
    delta : U64,
    exact : U64,
    tolerance : U64,
    shock : Bool,
}

total_rounds = 10
goal_cleared = 8
hint_cost = 40

title = "Pool Chemistry Calculator"
app_id = "pool-chemistry"
help = "Enter dose 30000 10 30 for a 30000 litre pool raising free chlorine from 1.0 to 3.0 ppm (tenths)."
intro = "${help} Type challenge for Pool Rescue: goal is to clear 8 of 10 rounds, and DANGER, a wild overdose costs a life. Type help for all commands."
challenge_help = "Pool Rescue game: challenge starts or restarts with new pools, answer <grams> (or a bare number), hint costs 40 pts and names a dose bucket, next skips a round, advances after a win, or retries after a loss, quit returns to the calculator. Buttons labels work typed verbatim, bracketed, or in any case. The calculator and workspace are locked while a round is live, hint debt and hint count carry through restart/reset/quit/retry, and reset keeps your level and best score."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |seed| { words: [], message: intro, ok: Bool.True, workspace: empty_workspace, challenge: idle_challenge(seed % 1000000) }

idle_challenge : U64 -> Challenge
idle_challenge = |seed| {
    phase: Idle,
    seed,
    level: 1,
    round_no: 1,
    lives: 3,
    tries_left: 3,
    score: 0,
    streak: 0,
    best_streak: 0,
    cleared: 0,
    hints_used: 0,
    hinted: Bool.False,
    penalty: 0,
    feedback: 0,
    last_guess: 0,
    last_exact: 0,
    last_award: 0,
    best_score: 0,
}

## A fresh run at the given level with the given seed. Restarts,
## retries, quits and resets pass a bumped seed so memorised exact
## doses from the abandoned run do not replay; advancing a level
## keeps the seed because the level already reshuffles the pools.
## The best score never drops, even when a run is abandoned mid-way,
## and unpaid hint debt always carries into the next run: restarting,
## resetting, quitting or retrying after a loss never refunds a hint.
## The hint count (which caps the grade) also carries, except when
## advancing a level after a win, which earns a clean grade sheet.
start_run : Challenge, U64, U64, U64, Bool -> Challenge
start_run = |ch, level, feedback, seed, keep_hints| {
    phase: Playing,
    seed,
    level,
    round_no: 1,
    lives: 3,
    tries_left: 3,
    score: 0,
    streak: 0,
    best_streak: 0,
    cleared: 0,
    hints_used: if keep_hints { ch.hints_used } else { 0 },
    hinted: Bool.False,
    penalty: ch.penalty,
    feedback,
    last_guess: 0,
    last_exact: 0,
    last_award: 0,
    best_score: if ch.score > ch.best_score { ch.score } else { ch.best_score },
}

next_seed : U64 -> U64
next_seed = |seed| if seed >= 999999 { 0 } else { seed + 1 }

example : Model -> Model
example = |model| apply(model, ["dose", "30000", "10", "30"])

## Reset clears the calculation and workspace, but never drops Pool
## Rescue setup: level and best score survive, and a run in progress
## (or just finished) restarts at the same level with new pools.
reset_cmd : Model -> Model
reset_cmd = |model| {
    ch = model.challenge
    if ch.phase == Idle {
        { words: [], message: intro, ok: Bool.True, workspace: empty_workspace, challenge: ch }
    } else {
        restarted = start_run(ch, ch.level, 11, next_seed(ch.seed), Bool.True)
        { words: [], message: challenge_message(restarted), ok: Bool.True, workspace: empty_workspace, challenge: restarted }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) == "dose" and model.challenge.phase == Playing {
        { ..model, ok: Bool.False, message: "Calculator locked during Pool Rescue: it would print the exact answer for free, so the 40 pt hint would mean nothing. Answer in grams, hint, next to skip, or quit to use the calculator." }
    } else if Commands.arg(words, 0) != "dose" {
        if model.challenge.phase == Playing {
            { ..model, ok: Bool.False, message: "Unknown command. Answer with whole grams (answer 92), or hint, next to skip, quit, or help. The calculator is locked while a round is live." }
        } else {
            { ..model, ok: Bool.False, message: "Unknown command. Try dose 30000 10 30, challenge for Pool Rescue, or help." }
        }
    } else if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Try dose 30000 10 30: litres, current chlorine in tenths of a ppm, target in tenths." }
    } else if num_ok(Commands.arg(words, 1), 100, 1000000) and num_ok(Commands.arg(words, 2), 0, 100) and num_ok(Commands.arg(words, 3), 0, 100) {
        base = { words, ok: Bool.True, message: "Dose calculated.", workspace: model.workspace, challenge: model.challenge }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    } else {
        { ..model, ok: Bool.False, message: "Use 100 to 1000000 litres and chlorine levels of 0.0 to 10.0 ppm, in tenths." }
    }
}

## Pure chlorine needed is volume in litres times the ppm rise in
## milligrams per litre: litres * delta_tenths / 10 gives milligrams.
## Calcium hypochlorite is 65 percent available chlorine, so the dose
## in grams is the pure milligrams times 100 / 65 / 1000, rounded to
## the nearest gram. The calculator and Pool Rescue share this exact
## formula, so a challenge answer is checked against the same dose
## the calculator would print.
dose_grams : U64, U64 -> U64
dose_grams = |litres, delta| {
    pure_mg = litres * delta / 10
    (pure_mg * 100 / 65 + 500) / 1000
}

## Challenge rows above the calculator rows. Even while idle the
## goal, the DANGER rule and the working Challenge/Help buttons are
## on screen, so the game is discoverable from the first view and
## from the plain-text terminal alike.
lines : Model -> List(Str)
lines = |model| {
    if model.challenge.phase == Playing and !List.is_empty(model.words) {
        List.concat(challenge_lines(model.challenge), ["Calculator result masked while a Pool Rescue round is live."])
    } else {
        List.concat(challenge_lines(model.challenge), calc_lines(model))
    }
}

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        litres = num(Commands.arg(model.words, 1))
        current = num(Commands.arg(model.words, 2))
        target = num(Commands.arg(model.words, 3))
        if target <= current {
            [
                "Free chlorine to add: 0.0 ppm",
                "Calcium hypochlorite (65%): 0 g",
                "No dose needed: the current level already meets the target.",
                "Safety: never mix chlorine products; add chemicals to water, never water to chemicals.",
            ]
        } else {
            delta = target - current
            dose = dose_grams(litres, delta)
            [
                "Free chlorine to add: ${decimal1(delta)} ppm",
                "Calcium hypochlorite (65%): ${dose.to_str()} g",
                "Dissolve in a bucket of pool water and spread around the deep end with the pump running.",
                "Safety: never mix chlorine products; add chemicals to water, never water to chemicals.",
            ]
        }
    }
}

calc_label : Model -> Str
calc_label = |m| {
    if List.is_empty(m.words) {
        ""
    } else {
        litres = num(Commands.arg(m.words, 1))
        current = num(Commands.arg(m.words, 2))
        target = num(Commands.arg(m.words, 3))
        "${litres.to_str()}L ${decimal1(current)}->${decimal1(target)}ppm"
    }
}

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(calc_lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| Str.join_with(m.words, " ")

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ words: [], message: intro, ok: Bool.True, workspace: model.workspace, challenge: model.challenge })
    } else {
        words = Str.split_on(text, " ")
        if Commands.arg(words, 0) != "dose" or List.len(words) != 4 {
            Err(BadState)
        } else if num_ok(Commands.arg(words, 1), 100, 1000000) and num_ok(Commands.arg(words, 2), 0, 100) and num_ok(Commands.arg(words, 3), 0, 100) {
            Ok({ words, ok: Bool.True, message: "Dose calculated.", workspace: model.workspace, challenge: model.challenge })
        } else {
            Err(BadState)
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

## Every workspace command is locked while a round is live: even the
## read-only ones (history, presets, compare, export) print saved
## dose summaries, which is the calculator oracle by another door.
workspace_verb : List(Str) -> Bool
workspace_verb = |words| List.contains(["preset", "presets", "history", "pin", "compare", "undo", "redo", "export"], Commands.arg(words, 0))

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

## --- Pool Rescue ---------------------------------------------------
##
## Clear 8 of 10 rounds to rescue the pool. Each round shows a pool
## volume and a chlorine rise; answer with grams of 65% calcium
## hypochlorite within tolerance. Three tries per round, three lives
## per run: a failed round or a skipped round costs a life, and a
## wild overdose (at least twice the exact dose) costs an extra life
## on the spot. Rounds escalate - bigger pools, tighter tolerance,
## shock rounds (4, 8 and the 10th) with a much bigger rise - and
## next after a win or loss starts the next level up. Round values
## derive arithmetically from seed, level and round number, so a run
## is fully deterministic and expects can play it to completion.

round_params : Challenge -> RoundParams
round_params = |ch| {
    hash = ch.seed * 37 + ch.level * 1013 + ch.round_no * 7919
    litres = 8000 + ch.round_no * 4000 + ch.level * 2000 + (hash % 9) * 1000
    current = 5 + (hash / 9) % 10
    shock = ch.round_no == 4 or ch.round_no == 8 or ch.round_no == 10
    delta = if shock { 30 + (hash / 90) % 21 } else { 10 + (hash / 90) % 16 }
    exact = dose_grams(litres, delta)
    level_penalty = if ch.level > 9 { 8 } else { ch.level - 1 }
    pct = if 22 > ch.round_no + level_penalty + 6 { 22 - ch.round_no - level_penalty } else { 6 }
    raw_tol = exact * pct / 100
    tolerance = if raw_tol < 2 { 2 } else { raw_tol }
    { litres, current, target: current + delta, delta, exact, tolerance, shock }
}

next_level : U64 -> U64
next_level = |level| if level >= 99 { 99 } else { level + 1 }

level_bonus_for : U64 -> U64
level_bonus_for = |level| if level > 11 { 50 } else { (level - 1) * 5 }

## Grade bars rise with the per-clear level bonus, so higher levels
## (which pay more per round) do not make S easier, and S also
## requires at least two lives left: deliberately failing the
## first two rounds to reach the late shock rounds can match a
## perfect run's score, but it cannot take the top grade. At level
## 1 a perfect run scores 1600, clearing every round on the third
## try scores 1200 (grade A, not S), and one hint caps at A.
grade_s : U64 -> U64
grade_s = |level| 1450 + 8 * level_bonus_for(level)

grade_a : U64 -> U64
grade_a = |level| 1050 + 8 * level_bonus_for(level)

grade_b : U64 -> U64
grade_b = |level| 650 + 8 * level_bonus_for(level)

grade_for : Challenge -> Str
grade_for = |ch| {
    if ch.phase == Won and ch.score >= grade_s(ch.level) and ch.hints_used == 0 and ch.lives >= 2 {
        "S"
    } else if ch.score >= grade_a(ch.level) and ch.hints_used <= 3 {
        "A"
    } else if ch.score >= grade_b(ch.level) {
        "B"
    } else {
        "C"
    }
}

## The most score a run can actually have banked after clearing
## `cleared` of the first `eligible` rounds at this level: first-try
## clears with a consecutive streak, both bonus shock rounds (4 and
## 8) among the clears, and the rescue bonus on the eighth clear.
## Snapshot validation caps score and best score at this reachable
## maximum instead of a loose per-round multiple.
max_score : U64, U64, U64 -> U64
max_score = |cleared, eligible, level| {
    streak_total = if cleared <= 1 { 0 } else if cleared <= 6 { 5 * cleared * (cleared - 1) } else { 150 + 50 * (cleared - 6) }
    bonus_shocks = (if eligible >= 4 { 1 } else { 0 }) + (if eligible >= 8 { 1 } else { 0 })
    shock_total = 50 * (if cleared < bonus_shocks { cleared } else { bonus_shocks })
    rescue = if cleared >= goal_cleared { 50 } else { 0 }
    cleared * (150 + level_bonus_for(level)) + streak_total + shock_total + rescue
}

## The most one clear can award, given the streak it completes.
award_cap : Challenge, U64 -> U64
award_cap = |ch, cleared_round| {
    streak_bonus = if ch.streak > 6 { 50 } else if ch.streak == 0 { 0 } else { (ch.streak - 1) * 10 }
    shock_bonus = if cleared_round == 4 or cleared_round == 8 { 50 } else { 0 }
    rescue = if ch.cleared >= goal_cleared { 50 } else { 0 }
    150 + level_bonus_for(ch.level) + streak_bonus + shock_bonus + rescue
}

## A hint names the bucket the exact dose falls in, never a range
## centred on it: averaging the ends of a symmetric range would
## hand back the exact answer, so the bucket boundaries are fixed
## multiples and the exact dose sits somewhere inside. The bucket
## is four tolerances wide, so no single guess is guaranteed to
## land within tolerance of every dose in it (a tolerance-sized
## bucket would make the hint a guaranteed solve for 40 pts); it
## narrows the search, and the low/high feedback does the rest.
hint_range : RoundParams -> { low : U64, high : U64 }
hint_range = |params| {
    bucket = params.tolerance * 4
    low = params.exact - params.exact % bucket
    { low, high: low + bucket - 1 }
}

## Feedback codes: 0 start, 1 correct, 2 too low, 3 too high,
## 4 wild overdose, 5 round failed, 6 hint, 7 skipped, 8 won,
## 9 lost, 10 quit, 11 restarted, 12 retry after a loss. The message is rebuilt from state
## alone, which is what lets a snapshot restore mid-run faithfully.
challenge_message : Challenge -> Str
challenge_message = |ch| {
    params = round_params(ch)
    if ch.phase == Won and ch.level >= 99 {
        "Pool rescued! Score ${ch.score.to_str()}, grade ${grade_for(ch)}. Next starts a fresh level 99 run with new pools."
    } else if ch.phase == Won {
        "Pool rescued! Score ${ch.score.to_str()}, grade ${grade_for(ch)}. Next starts level ${next_level(ch.level).to_str()}."
    } else if ch.phase == Lost {
        "Pool lost. Score ${ch.score.to_str()}, grade ${grade_for(ch)}. Next retries level ${ch.level.to_str()} with new pools."
    } else if ch.phase == Idle {
        "Challenge closed. Calculator ready; type challenge to play again."
    } else if ch.feedback == 1 {
        "Correct! Exact dose ${ch.last_exact.to_str()} g, +${ch.last_award.to_str()} pts. Next pool incoming."
    } else if ch.feedback == 2 {
        if ch.tries_left == 1 {
            "Too low: ${ch.last_guess.to_str()} g underdoses. DANGER: last try this round!"
        } else {
            "Too low: ${ch.last_guess.to_str()} g underdoses. ${ch.tries_left.to_str()} tries left; algae are winning."
        }
    } else if ch.feedback == 3 {
        if ch.tries_left == 1 {
            "Too high: ${ch.last_guess.to_str()} g overdoses. DANGER: last try this round!"
        } else {
            "Too high: ${ch.last_guess.to_str()} g overdoses. ${ch.tries_left.to_str()} tries left; swimmers out!"
        }
    } else if ch.feedback == 4 {
        "DANGER: ${ch.last_guess.to_str()} g is a wild overdose! Extra life lost; ${ch.lives.to_str()} lives left."
    } else if ch.feedback == 5 {
        if ch.last_exact > 0 and ch.last_guess >= ch.last_exact * 2 {
            "DANGER: wild overdose, round failed. Exact dose ${ch.last_exact.to_str()} g; ${ch.lives.to_str()} lives left."
        } else {
            "Round failed. Exact dose was ${ch.last_exact.to_str()} g. Life lost; ${ch.lives.to_str()} lives left."
        }
    } else if ch.feedback == 6 {
        "Hint (-40 pts): exact dose is in the ${hint_range(params).low.to_str()} to ${hint_range(params).high.to_str()} g bucket."
    } else if ch.feedback == 7 {
        "Skipped. Exact dose was ${ch.last_exact.to_str()} g. Life lost; ${ch.lives.to_str()} lives left."
    } else if ch.feedback == 11 {
        "Pool Rescue level ${ch.level.to_str()} restarted with new pools: clear 8 of 10 rounds. Answer in grams."
    } else if ch.feedback == 12 {
        "Pool Rescue level ${ch.level.to_str()} retry with new pools: clear 8 of 10 rounds. Answer in grams."
    } else {
        "Pool Rescue level ${ch.level.to_str()}: clear 8 of 10 rounds. Answer in grams."
    }
}

game_model : Model, Challenge -> Model
game_model = |model, ch| { ..model, challenge: ch, ok: Bool.True, message: challenge_message(ch) }

guidance : Model, Str -> Model
guidance = |model, message| { ..model, ok: Bool.False, message }

finish_run : Challenge, Phase, U64 -> Challenge
finish_run = |ch, phase, feedback| {
    ..ch,
    phase,
    feedback,
    best_score: if ch.score > ch.best_score { ch.score } else { ch.best_score },
}

## After a round resolves: win at 8 cleared, lose on no lives or on
## running out of rounds, otherwise move to the next round.
advance_round : Challenge -> Challenge
advance_round = |ch| {
    if ch.cleared >= goal_cleared {
        finish_run(ch, Won, 8)
    } else if ch.lives == 0 or ch.round_no >= total_rounds {
        finish_run(ch, Lost, 9)
    } else {
        { ..ch, round_no: ch.round_no + 1, tries_left: 3, hinted: Bool.False }
    }
}

answer_guess : Model, U64 -> Model
answer_guess = |model, guess| {
    ch = model.challenge
    params = round_params(ch)
    diff = if guess >= params.exact { guess - params.exact } else { params.exact - guess }
    if diff <= params.tolerance {
        streak_bonus = if ch.streak >= 5 { 50 } else { ch.streak * 10 }
        # Shock rounds 4 and 8 pay a bonus; the round-10 shock pays
        # the rescue bonus instead when it is the eighth clear, so
        # deliberately failing early rounds to reach round 10 can
        # never outscore clearing the first eight rounds.
        shock_bonus = if params.shock and ch.round_no != 10 { 50 } else { 0 }
        rescue_bonus = if ch.cleared + 1 >= goal_cleared { 50 } else { 0 }
        gross = 100 + (ch.tries_left - 1) * 25 + streak_bonus + shock_bonus + rescue_bonus + level_bonus_for(ch.level)
        award = if gross >= ch.penalty + 10 { gross - ch.penalty } else { 10 }
        penalty_after = if ch.penalty + 10 > gross { ch.penalty + 10 - gross } else { 0 }
        new_streak = ch.streak + 1
        updated = {
            ..ch,
            score: ch.score + award,
            streak: new_streak,
            best_streak: if new_streak > ch.best_streak { new_streak } else { ch.best_streak },
            cleared: ch.cleared + 1,
            penalty: penalty_after,
            feedback: 1,
            last_guess: guess,
            last_exact: params.exact,
            last_award: award,
        }
        game_model(model, advance_round(updated))
    } else {
        wild = guess >= params.exact * 2
        tries_after = ch.tries_left - 1
        lives_after_wild = if wild and ch.lives > 0 { ch.lives - 1 } else { ch.lives }
        if lives_after_wild == 0 {
            updated = { ..ch, lives: 0, tries_left: tries_after, streak: 0, feedback: 4, last_guess: guess, last_exact: params.exact, last_award: 0 }
            game_model(model, finish_run(updated, Lost, 9))
        } else if tries_after == 0 {
            updated = { ..ch, lives: lives_after_wild - 1, tries_left: 0, streak: 0, feedback: 5, last_guess: guess, last_exact: params.exact, last_award: 0 }
            game_model(model, advance_round(updated))
        } else {
            # The streak counts consecutive cleared rounds: a wrong
            # guess already forfeits the spare-tries bonus, so it
            # does not also break the streak. Only a failed or
            # skipped round does (above and in next_cmd). This is
            # what makes clearing every round on the third try
            # score 1200 (grade A) at level 1, per grade_for.
            feedback = if wild { 4 } else if guess < params.exact { 2 } else { 3 }
            updated = { ..ch, lives: lives_after_wild, tries_left: tries_after, feedback, last_guess: guess, last_exact: params.exact, last_award: 0 }
            game_model(model, updated)
        }
    }
}

## A hint narrows the answer to a four-tolerance bucket and
## costs 40 points: taken from the score when it can cover it, and
## otherwise held as a penalty against the next award, so the cost
## is real even on the first round. One hint per round.
hint_cmd : Model -> Model
hint_cmd = |model| {
    ch = model.challenge
    if ch.phase == Won {
        guidance(model, "No round in play: the pool is rescued. Next starts level ${next_level(ch.level).to_str()}, challenge retries level ${ch.level.to_str()}.")
    } else if ch.phase == Lost {
        guidance(model, "No round in play: the pool was lost. Next or challenge retries level ${ch.level.to_str()} with new pools.")
    } else if ch.phase != Playing {
        guidance(model, "No round in play. Type challenge to start Pool Rescue.")
    } else if ch.hinted {
        game_model(model, { ..ch, feedback: 6 })
    } else if ch.score < hint_cost and ch.penalty + (hint_cost - ch.score) > 10000 {
        guidance(model, "Hint refused: hint debt is at the 10000 pt cap. Clear rounds to pay it down first.")
    } else {
        paid = if ch.score >= hint_cost { hint_cost } else { ch.score }
        updated = {
            ..ch,
            score: ch.score - paid,
            penalty: ch.penalty + (hint_cost - paid),
            hints_used: if ch.hints_used >= 99 { 99 } else { ch.hints_used + 1 },
            hinted: Bool.True,
            feedback: 6,
        }
        game_model(model, updated)
    }
}

start_cmd : Model -> Model
start_cmd = |model| {
    ch = model.challenge
    if ch.phase == Idle {
        game_model(model, start_run(ch, ch.level, 0, ch.seed, Bool.True))
    } else {
        game_model(model, start_run(ch, ch.level, 11, next_seed(ch.seed), Bool.True))
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    ch = model.challenge
    if ch.phase == Playing {
        params = round_params(ch)
        updated = { ..ch, lives: ch.lives - 1, streak: 0, feedback: 7, last_guess: 0, last_exact: params.exact, last_award: 0 }
        game_model(model, advance_round(updated))
    } else if ch.phase == Won {
        seed = if ch.level >= 99 { next_seed(ch.seed) } else { ch.seed }
        game_model(model, start_run(ch, next_level(ch.level), 0, seed, Bool.False))
    } else if ch.phase == Lost {
        game_model(model, start_run(ch, ch.level, 12, next_seed(ch.seed), Bool.True))
    } else {
        guidance(model, "No challenge running. Type challenge to start Pool Rescue.")
    }
}

quit_cmd : Model -> Model
quit_cmd = |model| {
    ch = model.challenge
    if ch.phase == Idle {
        { ..model, ok: Bool.True, message: "Calculator ready. Type challenge to start Pool Rescue." }
    } else {
        idle = {
            phase: Idle,
            seed: next_seed(ch.seed),
            level: ch.level,
            round_no: 1,
            lives: 3,
            tries_left: 3,
            score: 0,
            streak: 0,
            best_streak: 0,
            cleared: 0,
            hints_used: ch.hints_used,
            hinted: Bool.False,
            penalty: ch.penalty,
            feedback: 10,
            last_guess: 0,
            last_exact: 0,
            last_award: 0,
            best_score: if ch.score > ch.best_score { ch.score } else { ch.best_score },
        }
        game_model(model, idle)
    }
}

## Words arrive canonicalised by update (case- and bracket-
## insensitive), so each command has exactly one spelling here.
apply_challenge : Model, List(Str) -> [Handled(Model), NotChallenge]
apply_challenge = |model, words| {
    word = Commands.arg(words, 0)
    count = List.len(words)
    if word == "challenge" {
        if count == 1 {
            Handled(start_cmd(model))
        } else {
            Handled(guidance(model, "Type challenge on its own to start Pool Rescue."))
        }
    } else if word == "answer" {
        if model.challenge.phase != Playing {
            Handled(guidance(model, "No round in play. Type challenge to start Pool Rescue."))
        } else if count == 2 and num_ok(Commands.arg(words, 1), 0, 100000) {
            Handled(answer_guess(model, num(Commands.arg(words, 1))))
        } else {
            Handled(guidance(model, "Answer with whole grams, for example answer 92."))
        }
    } else if word == "hint" {
        if count == 1 {
            Handled(hint_cmd(model))
        } else {
            Handled(guidance(model, "Type hint on its own; it costs 40 pts."))
        }
    } else if word == "next" {
        if count == 1 {
            Handled(next_cmd(model))
        } else {
            Handled(guidance(model, "Type next on its own to skip a round or advance a level."))
        }
    } else if word == "quit" {
        if count == 1 or (count == 2 and Commands.arg(words, 1) == "challenge") {
            Handled(quit_cmd(model))
        } else {
            Handled(guidance(model, "Type quit to leave Pool Rescue and return to the calculator."))
        }
    } else if word == "help" {
        if count == 1 {
            Handled({ ..model, ok: Bool.True, message: "Dose a pool. ${help} ${challenge_help} ${workspace_help}" })
        } else {
            Handled(guidance(model, "Type help on its own for all commands."))
        }
    } else if count == 1 and num_ok(word, 0, 100000) {
        if model.challenge.phase == Playing {
            Handled(answer_guess(model, num(word)))
        } else if model.challenge.phase == Won {
            Handled(guidance(model, "No round in play: the pool is rescued. Next starts level ${next_level(model.challenge.level).to_str()}, challenge retries this level."))
        } else if model.challenge.phase == Lost {
            Handled(guidance(model, "No round in play: the pool was lost. Next or challenge retries level ${model.challenge.level.to_str()} with new pools."))
        } else {
            Handled(guidance(model, "No round in play. Type challenge to start Pool Rescue, or dose 30000 10 30 for the calculator."))
        }
    } else {
        NotChallenge
    }
}

challenge_lines : Challenge -> List(Str)
challenge_lines = |ch| {
    if ch.phase == Playing {
        params = round_params(ch)
        pool_row = if params.shock {
            "SHOCK round: pool ${params.litres.to_str()} L, chlorine ${decimal1(params.current)} -> ${decimal1(params.target)} ppm"
        } else {
            "Pool ${params.litres.to_str()} L, chlorine ${decimal1(params.current)} -> ${decimal1(params.target)} ppm (rise ${decimal1(params.delta)})"
        }
        base_rows = [
            "GOAL: clear 8 of 10 rounds before 3 lives run out.",
            "Pool Rescue level ${ch.level.to_str()} - round ${ch.round_no.to_str()}/10 - cleared ${ch.cleared.to_str()}/8",
            "Score ${ch.score.to_str()} - lives ${ch.lives.to_str()} - streak ${ch.streak.to_str()} - tries ${ch.tries_left.to_str()}",
            "Grade pace: S ${grade_s(ch.level).to_str()}+ hint-free, 2+ lives; A ${grade_a(ch.level).to_str()}+ (max 3 hints); B ${grade_b(ch.level).to_str()}+; else C.",
            pool_row,
            "Answer in grams of 65% calcium hypochlorite, within +/-${params.tolerance.to_str()} g.",
        ]
        hint_rows = if ch.hinted {
            ["Hint bucket: ${hint_range(params).low.to_str()} to ${hint_range(params).high.to_str()} g (hint used, -40 pts)."]
        } else {
            []
        }
        penalty_rows = if ch.penalty > 0 {
            ["Hint debt: ${ch.penalty.to_str()} pts comes off your upcoming awards."]
        } else {
            []
        }
        needed = if ch.cleared >= goal_cleared { 0 } else { goal_cleared - ch.cleared }
        remaining = if ch.round_no <= total_rounds { total_rounds + 1 - ch.round_no } else { 0 }
        goal_danger = if needed >= remaining and needed > 0 {
            ["DANGER: must clear every remaining round!"]
        } else {
            []
        }
        life_danger = if ch.lives == 1 and ch.tries_left == 1 {
            ["DANGER: last life and last try this round!"]
        } else if ch.lives == 1 {
            ["DANGER: last life!"]
        } else if ch.tries_left == 1 {
            ["DANGER: last try this round!"]
        } else {
            []
        }
        danger_rows = List.concat(goal_danger, life_danger)
        tail_rows = [
            "DANGER: answering at least 2x the exact dose costs an extra life.",
            "Commands: answer <grams>, hint (-40 pts), next (skip, -1 life), challenge (restart, new pools), quit.",
            "Buttons: [Challenge] [Hint] [Next] [Quit] [Help]",
        ]
        List.concat(List.concat(List.concat(base_rows, hint_rows), List.concat(penalty_rows, danger_rows)), tail_rows)
    } else if ch.phase == Won or ch.phase == Lost {
        headline = if ch.phase == Won {
            "Pool Rescue level ${ch.level.to_str()} - RESCUED!"
        } else {
            "Pool Rescue level ${ch.level.to_str()} - POOL LOST"
        }
        goal_row = if ch.phase == Won {
            "GOAL cleared: 8 of 10 rounds rescued."
        } else {
            "GOAL missed: cleared ${ch.cleared.to_str()} of the 8 rounds needed."
        }
        base_rows = [
            headline,
            goal_row,
            "Score ${ch.score.to_str()} - grade ${grade_for(ch)} - best ${ch.best_score.to_str()} - cleared ${ch.cleared.to_str()}/8 - lives ${ch.lives.to_str()}",
        ]
        exact_rows = if ch.last_exact > 0 {
            ["Last exact dose was ${ch.last_exact.to_str()} g. Best streak ${ch.best_streak.to_str()}, hints used ${ch.hints_used.to_str()}."]
        } else {
            []
        }
        tail_rows = if ch.phase == Won {
            [
                if ch.level >= 99 { "Next starts a fresh level 99 run with new pools. Challenge retries level 99. Quit exits." } else { "Next starts level ${next_level(ch.level).to_str()}. Challenge retries level ${ch.level.to_str()} with new pools. Quit exits." },
                "Buttons: [Challenge] [Next] [Quit] [Help]",
            ]
        } else {
            [
                "Next retries level ${ch.level.to_str()} with new pools. Challenge does the same. Quit exits.",
                "Buttons: [Challenge] [Next] [Quit] [Help]",
            ]
        }
        List.concat(List.concat(base_rows, exact_rows), tail_rows)
    } else {
        setup_rows = if ch.level != 1 or ch.best_score != 0 or ch.penalty != 0 or ch.hints_used != 0 {
            [
                "Pool Rescue level ${ch.level.to_str()} - best score ${ch.best_score.to_str()}.",
                "Hint debt ${ch.penalty.to_str()} pts, hints used ${ch.hints_used.to_str()} - both carry into the next run.",
            ]
        } else {
            []
        }
        List.concat(
            setup_rows,
            [
                "GOAL: clear 8 of 10 Pool Rescue rounds before 3 lives run out.",
                "DANGER: answering at least 2x the exact dose costs an extra life.",
                "Buttons: [Challenge] [Help]",
            ],
        )
    }
}

## Snapshots stay additive: the legacy calculator snapshot (empty,
## a dose command, or a ws1 workspace block) is written exactly as
## before, and Pool Rescue state rides along as one extra final line
## only when there is something to remember. Legacy snapshots with
## no such line restore exactly as they always did.
snapshot : Model -> Str
snapshot = |m| {
    legacy = legacy_snapshot(m)
    base = if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
    ch = m.challenge
    if ch.phase != Idle or ch.level != 1 or ch.best_score != 0 or ch.seed != 0 or ch.feedback != 0 or ch.penalty != 0 or ch.hints_used != 0 {
        "${base}\n${encode_challenge(m)}"
    } else {
        base
    }
}

## While a round is unresolved the exact dose is masked out of the
## snapshot: after a wrong guess last_exact holds the live answer,
## and a saved snapshot must not become a free oracle. The message
## and view rebuild without it; legacy lines that still carry it are
## accepted on restore and masked there.
encode_challenge : Model -> Str
encode_challenge = |m| {
    ch = m.challenge
    saved_exact = if ch.phase == Playing and List.contains([2, 3, 4, 6], ch.feedback) { 0 } else { ch.last_exact }
    phase_word = match ch.phase {
        Idle => "idle"
        Playing => "playing"
        Won => "won"
        Lost => "lost"
    }
    Str.join_with(
        [
            "pool-rescue-v1",
            phase_word,
            ch.seed.to_str(),
            ch.level.to_str(),
            ch.round_no.to_str(),
            ch.lives.to_str(),
            ch.tries_left.to_str(),
            ch.score.to_str(),
            ch.streak.to_str(),
            ch.best_streak.to_str(),
            ch.cleared.to_str(),
            ch.hints_used.to_str(),
            if ch.hinted { "1" } else { "0" },
            ch.penalty.to_str(),
            ch.feedback.to_str(),
            ch.last_guess.to_str(),
            saved_exact.to_str(),
            ch.last_award.to_str(),
            ch.best_score.to_str(),
            if m.ok { "1" } else { "0" },
        ],
        "\t",
    )
}

## Reachable-state validation for a decoded challenge line. Field
## bounds alone would let a forged snapshot claim a huge score, a
## free hint, or eight cleared rounds in round one, so the relations
## a real run can actually reach are checked too: score, best score
## and the last award are at most the reachable maxima for the
## cleared count, rounds played and level (a loose 300-per-round
## cap would accept a forged 2100 pts from seven clears at level
## 1, where 1300 is the most those rounds can pay), streaks fit
## inside the cleared count,
## cleared rounds fit inside the rounds played, failed rounds have
## cost their lives, feedback matches the phase and the last guess,
## and last_exact is the dose the seed/level/round really produce
## (or masked, mid-round). Legacy lines restore exactly as before.
challenge_state_ok : Challenge -> Bool
challenge_state_ok = |ch| {
    params = round_params(ch)
    prev = if ch.round_no > 1 { round_params({ ..ch, round_no: ch.round_no - 1 }) } else { params }
    failed = if ch.cleared < ch.round_no { ch.round_no - 1 - ch.cleared } else { 0 }
    eligible = if ch.phase == Playing { ch.round_no - 1 } else { ch.round_no }
    common = ch.streak <= ch.cleared and ch.best_streak >= ch.streak and ch.best_streak <= ch.cleared and
        ch.score <= max_score(ch.cleared, eligible, ch.level) and
        ch.best_score <= max_score(goal_cleared, total_rounds, ch.level) and
        (!ch.hinted or ch.hints_used >= 1)
    if ch.phase == Playing {
        common and ch.lives >= 1 and ch.tries_left >= 1 and ch.cleared < goal_cleared and
            ch.cleared <= ch.round_no - 1 and ch.lives + failed <= 3 and
            List.contains([0, 1, 2, 3, 4, 5, 6, 7, 11, 12], ch.feedback) and
            (if List.contains([0, 11, 12], ch.feedback) {
                ch.round_no == 1 and ch.cleared == 0 and ch.score == 0 and ch.streak == 0 and
                    ch.last_guess == 0 and ch.last_exact == 0 and ch.last_award == 0 and !ch.hinted
            } else if ch.feedback == 1 {
                ch.round_no > 1 and ch.last_exact == prev.exact and ch.last_award >= 10 and
                    ch.last_award <= award_cap(ch, ch.round_no - 1) and
                    ch.last_guess + prev.tolerance >= prev.exact and prev.exact + prev.tolerance >= ch.last_guess
            } else if ch.feedback == 2 {
                ch.tries_left < 3 and ch.last_award == 0 and ch.last_guess + params.tolerance < params.exact and
                    (ch.last_exact == 0 or ch.last_exact == params.exact)
            } else if ch.feedback == 3 {
                ch.tries_left < 3 and ch.last_award == 0 and ch.last_guess > params.exact + params.tolerance and
                    ch.last_guess < params.exact * 2 and (ch.last_exact == 0 or ch.last_exact == params.exact)
            } else if ch.feedback == 4 {
                ch.tries_left < 3 and ch.lives <= 2 and ch.last_award == 0 and
                    ch.last_guess >= params.exact * 2 and (ch.last_exact == 0 or ch.last_exact == params.exact)
            } else if ch.feedback == 5 {
                ch.round_no > 1 and ch.last_exact == prev.exact and ch.last_award == 0
            } else if ch.feedback == 6 {
                ch.hinted and (ch.last_exact == 0 or ch.last_exact == params.exact or (ch.round_no > 1 and ch.last_exact == prev.exact)) and
                    (ch.last_award == 0 or (ch.round_no > 1 and ch.streak >= 1 and ch.last_award <= award_cap(ch, ch.round_no - 1)))
            } else {
                ch.round_no > 1 and ch.last_exact == prev.exact and ch.last_guess == 0 and ch.last_award == 0
            })
    } else if ch.phase == Won {
        common and ch.feedback == 8 and ch.cleared == goal_cleared and ch.round_no >= goal_cleared and
            ch.lives >= 1 and ch.tries_left >= 1 and ch.lives + (ch.round_no - goal_cleared) <= 3 and
            ch.best_score >= ch.score and ch.last_exact == params.exact and ch.last_award >= 10 and
            ch.last_award <= award_cap(ch, ch.round_no) and
            ch.last_guess + params.tolerance >= params.exact and params.exact + params.tolerance >= ch.last_guess
    } else if ch.phase == Lost {
        common and ch.feedback == 9 and ch.cleared < goal_cleared and ch.cleared <= ch.round_no - 1 and
            ch.lives <= 2 and (ch.lives == 0 or ch.round_no == total_rounds) and
            ch.best_score >= ch.score and ch.last_exact == params.exact and
            (ch.last_award == 0 or (ch.round_no == total_rounds and ch.streak >= 1 and ch.last_award <= award_cap(ch, ch.round_no)))
    } else {
        ch.best_score <= max_score(goal_cleared, total_rounds, ch.level) and
            ch.round_no == 1 and ch.lives == 3 and ch.tries_left == 3 and ch.score == 0 and
            ch.streak == 0 and ch.best_streak == 0 and ch.cleared == 0 and !ch.hinted and
            (ch.feedback == 0 or ch.feedback == 10) and
            (ch.feedback != 0 or (ch.hints_used == 0 and ch.penalty == 0)) and
            ch.last_guess == 0 and ch.last_exact == 0 and ch.last_award == 0
    }
}

decode_challenge_line : Str -> Try({ challenge : Challenge, ok_flag : Bool }, [BadChallenge])
decode_challenge_line = |line| {
    parts = Str.split_on(line, "\t")
    phase_word = Commands.arg(parts, 1)
    phase = if phase_word == "playing" {
        Playing
    } else if phase_word == "won" {
        Won
    } else if phase_word == "lost" {
        Lost
    } else {
        Idle
    }
    fields_ok = List.len(parts) == 20 and
        Commands.arg(parts, 0) == "pool-rescue-v1" and
        (phase_word == "idle" or phase_word == "playing" or phase_word == "won" or phase_word == "lost") and
        num_ok(Commands.arg(parts, 2), 0, 999999) and
        num_ok(Commands.arg(parts, 3), 1, 99) and
        num_ok(Commands.arg(parts, 4), 1, 10) and
        num_ok(Commands.arg(parts, 5), 0, 3) and
        num_ok(Commands.arg(parts, 6), 0, 3) and
        num_ok(Commands.arg(parts, 7), 0, 2400) and
        num_ok(Commands.arg(parts, 8), 0, 8) and
        num_ok(Commands.arg(parts, 9), 0, 8) and
        num_ok(Commands.arg(parts, 10), 0, 8) and
        num_ok(Commands.arg(parts, 11), 0, 99) and
        (Commands.arg(parts, 12) == "0" or Commands.arg(parts, 12) == "1") and
        num_ok(Commands.arg(parts, 13), 0, 10000) and
        num_ok(Commands.arg(parts, 14), 0, 12) and
        num_ok(Commands.arg(parts, 15), 0, 100000) and
        num_ok(Commands.arg(parts, 16), 0, 2000) and
        num_ok(Commands.arg(parts, 17), 0, 300) and
        num_ok(Commands.arg(parts, 18), 0, 2400) and
        (Commands.arg(parts, 19) == "0" or Commands.arg(parts, 19) == "1")
    if fields_ok {
        candidate = {
            phase,
            seed: num(Commands.arg(parts, 2)),
            level: num(Commands.arg(parts, 3)),
            round_no: num(Commands.arg(parts, 4)),
            lives: num(Commands.arg(parts, 5)),
            tries_left: num(Commands.arg(parts, 6)),
            score: num(Commands.arg(parts, 7)),
            streak: num(Commands.arg(parts, 8)),
            best_streak: num(Commands.arg(parts, 9)),
            cleared: num(Commands.arg(parts, 10)),
            hints_used: num(Commands.arg(parts, 11)),
            hinted: Commands.arg(parts, 12) == "1",
            penalty: num(Commands.arg(parts, 13)),
            feedback: num(Commands.arg(parts, 14)),
            last_guess: num(Commands.arg(parts, 15)),
            last_exact: num(Commands.arg(parts, 16)),
            last_award: num(Commands.arg(parts, 17)),
            best_score: num(Commands.arg(parts, 18)),
        }
        if challenge_state_ok(candidate) {
            masked = if candidate.phase == Playing and List.contains([2, 3, 4, 6], candidate.feedback) {
                { ..candidate, last_exact: 0 }
            } else {
                candidate
            }
            Ok({ challenge: masked, ok_flag: Commands.arg(parts, 19) == "1" })
        } else {
            Err(BadChallenge)
        }
    } else {
        Err(BadChallenge)
    }
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n")
    match List.last(parts) {
        Ok(last_line) if Str.starts_with(last_line, "pool-rescue-v1\t") => match decode_challenge_line(last_line) {
            Ok(saved) => {
                base = restore_base(Str.join_with(List.drop_last(parts, 1), "\n"))
                if saved.challenge.phase == Idle {
                    { ..base, challenge: saved.challenge, ok: saved.ok_flag }
                } else {
                    { ..base, challenge: saved.challenge, ok: saved.ok_flag, message: challenge_message(saved.challenge) }
                }
            }
            Err(_) => restore_base(text)
        }
        _ => restore_base(text)
    }
}

restore_base : Str -> Model
restore_base = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "dose ") {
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

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 9 {
            List.append(out, 32)
        } else if b >= 32 and b <= 126 {
            List.append(out, b)
        } else if b >= 128 {
            List.append(out, 63)
        } else {
            out
        }
    })
    Str.from_utf8_lossy(bytes)
}

chunk_ascii : List(U8), U64, List(Str) -> List(Str)
chunk_ascii = |bytes, width, acc| {
    len = List.len(bytes)
    if len == 0 {
        acc
    } else if len <= width {
        List.append(acc, Str.from_utf8_lossy(bytes))
    } else {
        head = List.sublist(bytes, { start: 0, len: width })
        tail = List.drop_first(bytes, width)
        chunk_ascii(tail, width, List.append(acc, Str.from_utf8_lossy(head)))
    }
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |raw_line, max_cols| {
    clean = sanitize_ascii(raw_line)
    if Str.count_utf8_bytes(clean) <= max_cols {
        [clean]
    } else {
        tokens = List.fold(Str.split_on(clean, " "), [], |acc, word| {
            if Str.count_utf8_bytes(word) <= max_cols {
                List.append(acc, word)
            } else {
                List.concat(acc, chunk_ascii(Str.to_utf8(word), max_cols, []))
            }
        })
        folded = List.fold(tokens, { out: [], cur: "" }, |st, tok| {
            cur_len = Str.count_utf8_bytes(st.cur)
            tok_len = Str.count_utf8_bytes(tok)
            if cur_len == 0 {
                { ..st, cur: tok }
            } else if cur_len + 1 + tok_len <= max_cols {
                { ..st, cur: "${st.cur} ${tok}" }
            } else {
                { out: List.append(st.out, st.cur), cur: tok }
            }
        })
        if folded.cur == "" and List.is_empty(folded.out) {
            [""]
        } else if folded.cur == "" {
            folded.out
        } else {
            List.append(folded.out, folded.cur)
        }
    }
}

format_ascii_lines : List(Str), U64 -> Str
format_ascii_lines = |raw_lines, max_cols| {
    wrapped = List.fold(raw_lines, [], |acc, line| List.concat(acc, wrap_ascii_line(line, max_cols)))
    Str.join_with(wrapped, "\n")
}

is_ascii_78 : Str -> Bool
is_ascii_78 = |text| {
    bytes_ok = List.all(Str.to_utf8(text), |b| b == 10 or (b >= 32 and b <= 126))
    lines_ok = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= 78)
    bytes_ok and lines_ok
}

## Oracles: the filed fixture by hand — 30000 litres raised by
## 2.0 ppm needs 30000 * 2 = 60000 mg = 60 g of pure chlorine; at
## 65 percent available chlorine that is 60 * 100 / 65 = 92 g of
## calcium hypochlorite, rounded to the nearest gram.
expect lines(example(init(0))) == ["GOAL: clear 8 of 10 Pool Rescue rounds before 3 lives run out.", "DANGER: answering at least 2x the exact dose costs an extra life.", "Buttons: [Challenge] [Help]", "Free chlorine to add: 2.0 ppm", "Calcium hypochlorite (65%): 92 g", "Dissolve in a bucket of pool water and spread around the deep end with the pump running.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect lines(update(init(0), 1, "dose 10000 20 20")) == ["GOAL: clear 8 of 10 Pool Rescue rounds before 3 lives run out.", "DANGER: answering at least 2x the exact dose costs an extra life.", "Buttons: [Challenge] [Help]", "Free chlorine to add: 0.0 ppm", "Calcium hypochlorite (65%): 0 g", "No dose needed: the current level already meets the target.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect !update(init(0), 1, "dose 99 10 30").ok
expect !update(init(0), 1, "dose 30000 10 101").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "92 g")
expect Str.contains(view(example(init(0))), "Pool Chemistry Calculator")

## Additional domain validation and workspace oracles.
expect !update(init(0), 1, "dose 1000001 10 30").ok
expect !update(init(0), 1, "dose 30000 10").ok
expect lines(update(init(0), 1, "dose 15000 30 10")) == ["GOAL: clear 8 of 10 Pool Rescue rounds before 3 lives run out.", "DANGER: answering at least 2x the exact dose costs an extra life.", "Buttons: [Challenge] [Help]", "Free chlorine to add: 0.0 ppm", "Calcium hypochlorite (65%): 0 g", "No dose needed: the current level already meets the target.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect snapshot(example(init(0))) == "dose 30000 10 30"
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save backyard")
    m3 = update(m2, 1, "dose 10000 10 20")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load backyard")
    m6 = update(m5, 1, "preset del backyard")
    m2.ok and m4.ok and Str.contains(m4.message, "backyard") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace)) and
        !update(m6, 1, "preset load backyard").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dose 10000 10 20")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    m3 = update(h2, 1, "dose 50000 5 25")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty") and m3.workspace.next_seq == 4
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "dose 10000 20 20")
    m4 = update(m3, 1, "pin b")
    m5 = update(m4, 1, "history clear")
    cmp = update(m5, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "92 g") and Str.contains(cmp.message, "0 g") and
        !update(init(0), 1, "compare").ok and !update(m2, 1, "compare").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dose 10000 10 20")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == ["GOAL: clear 8 of 10 Pool Rescue rounds before 3 lives run out.", "DANGER: answering at least 2x the exact dose costs an extra life.", "Buttons: [Challenge] [Help]"] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2) and
        !update(u0, 1, "undo").ok and !update(r2, 1, "redo").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save backyard")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:pool-chemistry:preset:backyard\t") and
        !update(m2, 1, "export yaml").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save backyard")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "dose 10000 10 20")
    m5 = update(m4, 1, "pin b")
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
expect {
    restore("ws1\nbad") == init(0) and
        restore("ws1\nstate\t%ZZ\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\tdose 5 10 30\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\t\ncaps\t32\t64\t0\nactive\t\t") == init(0) and
        restore("unknown") == init(0)
}
expect {
    m0 = init(0)
    m1 = example(m0)
    m2 = update(m1, 1, "help")
    m3 = update(m1, 1, "preset save backyard")
    m4 = update(m3, 1, "export md")
    m5 = update(m3, 1, "export json")
    m6 = update(m3, 1, "pin a")
    m7 = update(m6, 1, "dose 10000 20 20")
    m8 = update(m7, 1, "pin b")
    m9 = update(m8, 1, "compare")
    List.all([m0, m1, m2, m4, m5, m9], |m| is_ascii_78(stdio_view(m)))
}
expect {
    esc_text = Str.from_utf8_lossy([27, 91, 51, 49, 109, 112, 111, 111, 108, 195, 169])
    clean = sanitize_ascii(esc_text)
    !List.contains(Str.to_utf8(clean), 27) and List.all(Str.to_utf8(clean), |b| b >= 32 and b <= 126)
}

## Pool Rescue oracles. Rounds are deterministic from the seed, and
## the exact dose is recomputed with the same dose_grams formula the
## calculator prints, so these play whole runs to completion.
answer_exact : Model -> Model
answer_exact = |model| update(model, 1, "answer ${round_params(model.challenge).exact.to_str()}")

answer_wild : Model -> Model
answer_wild = |model| update(model, 1, "answer ${(round_params(model.challenge).exact * 3).to_str()}")

play_correct : Model, U64 -> Model
play_correct = |model, count| if count == 0 { model } else { play_correct(answer_exact(model), count - 1) }

play_wild : Model, U64 -> Model
play_wild = |model, count| if count == 0 { model } else { play_wild(answer_wild(model), count - 1) }

expect {
    m = update(init(0), 1, "Challenge")
    m.ok and m.challenge.phase == Playing and m.challenge.lives == 3 and
        m.challenge.tries_left == 3 and m.challenge.round_no == 1 and
        Str.contains(view(m), "Buttons: [Challenge] [Hint] [Next] [Quit] [Help]") and
        Str.contains(view(m), "Score 0") and Str.contains(view(m), "cleared 0/8") and
        Str.contains(view(m), "DANGER: answering at least 2x") and
        is_ascii_78(stdio_view(m))
}
expect {
    won = play_correct(update(init(0), 1, "challenge"), 8)
    won.challenge.phase == Won and won.challenge.cleared == 8 and
        won.challenge.lives == 3 and won.challenge.score == 1600 and
        won.challenge.best_score == 1600 and won.challenge.best_streak == 8 and
        Str.contains(won.message, "Pool rescued!") and Str.contains(won.message, "grade S") and
        Str.contains(view(won), "RESCUED!") and Str.contains(view(won), "GOAL cleared") and
        Str.contains(view(won), "Buttons: [Challenge] [Next] [Quit] [Help]") and
        !Str.contains(view(won), "[Hint]")
}
expect {
    m1 = answer_wild(update(init(0), 1, "challenge"))
    m2 = answer_wild(m1)
    m3 = answer_wild(m2)
    m1.challenge.lives == 2 and m1.challenge.tries_left == 2 and
        Str.contains(m1.message, "DANGER") and Str.contains(m1.message, "wild overdose") and
        m2.challenge.lives == 1 and m2.challenge.tries_left == 1 and
        Str.contains(view(m2), "DANGER: last life and last try") and
        m3.challenge.phase == Lost and m3.challenge.lives == 0 and
        Str.contains(m3.message, "Pool lost") and Str.contains(view(m3), "POOL LOST")
}
expect {
    start = update(init(0), 1, "challenge")
    plain = answer_exact(start)
    hinted_start = update(start, 1, "Hint")
    hinted_twice = update(hinted_start, 1, "hint")
    hinted = answer_exact(hinted_twice)
    hinted_start.challenge.hinted and hinted_start.challenge.penalty == 40 and
        Str.contains(hinted_start.message, "Hint (-40 pts)") and
        hinted_twice.challenge.hints_used == 1 and hinted_twice.challenge.penalty == 40 and
        hinted.challenge.cleared == 1 and hinted.challenge.score + 40 == plain.challenge.score
}
expect {
    won = play_correct(update(init(0), 1, "challenge"), 8)
    harder = update(won, 1, "Next")
    retry = update(won, 1, "challenge")
    harder.challenge.phase == Playing and harder.challenge.level == 2 and
        harder.challenge.round_no == 1 and harder.challenge.score == 0 and
        harder.challenge.lives == 3 and harder.challenge.cleared == 0 and
        harder.challenge.best_score == 1600 and
        Str.contains(harder.message, "level 2") and
        retry.challenge.phase == Playing and retry.challenge.level == 1
}
expect {
    lost = play_wild(update(init(0), 1, "challenge"), 3)
    retry = update(lost, 1, "Next")
    lost.challenge.phase == Lost and Str.contains(lost.message, "Next retries level 1") and
        Str.contains(view(lost), "GOAL missed") and !Str.contains(view(lost), "[Hint]") and
        retry.challenge.phase == Playing and retry.challenge.level == 1 and
        retry.challenge.seed == lost.challenge.seed + 1 and retry.challenge.lives == 3 and
        retry.challenge.score == 0 and Str.contains(retry.message, "retry with new pools")
}
expect {
    restored = restore("dose 30000 10 30")
    restored == example(init(0)) and restored.challenge.phase == Idle and
        restore("") == init(0) and snapshot(example(init(0))) == "dose 30000 10 30"
}
expect {
    with_dose = answer_exact(update(update(init(0), 1, "dose 30000 10 30"), 1, "challenge"))
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    Str.starts_with(snapshot(with_dose), "dose 30000 10 30\npool-rescue-v1\t") and
        restore(snapshot(with_dose)) == with_dose and
        restore(snapshot(hinted)) == hinted
}
expect {
    quit = update(update(init(0), 1, "challenge"), 1, "quit")
    dosed = update(quit, 1, "dose 10000 10 20")
    quit.challenge.phase == Idle and dosed.ok and
        lines(dosed) == ["GOAL: clear 8 of 10 Pool Rescue rounds before 3 lives run out.", "DANGER: answering at least 2x the exact dose costs an extra life.", "Buttons: [Challenge] [Help]", "Free chlorine to add: 1.0 ppm", "Calcium hypochlorite (65%): 15 g", "Dissolve in a bucket of pool water and spread around the deep end with the pump running.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."] and
        Str.starts_with(snapshot(dosed), "dose 10000 10 20\npool-rescue-v1\t") and
        restore(snapshot(dosed)) == dosed
}
expect {
    start = update(init(0), 1, "challenge")
    bare = update(start, 1, round_params(start.challenge).exact.to_str())
    idle_bare = update(init(0), 1, "92")
    bare.challenge.cleared == 1 and bare.challenge.round_no == 2 and
        !idle_bare.ok and idle_bare.challenge.phase == Idle
}
expect {
    start = update(init(0), 1, "challenge")
    m1 = update(start, 1, "answer 1")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m1.challenge.tries_left == 2 and Str.contains(m1.message, "Too low") and
        m2.challenge.tries_left == 1 and Str.contains(view(m2), "DANGER: last try") and
        m3.challenge.round_no == 2 and m3.challenge.lives == 2 and
        m3.challenge.cleared == 0 and m3.challenge.streak == 0 and
        Str.contains(m3.message, "Round failed. Exact dose was")
}
expect {
    skipped = update(update(init(0), 1, "challenge"), 1, "next")
    skipped.challenge.phase == Playing and skipped.challenge.round_no == 2 and
        skipped.challenge.lives == 2 and skipped.challenge.cleared == 0 and
        Str.contains(skipped.message, "Skipped. Exact dose was")
}
expect {
    m = play_correct(update(init(0), 1, "challenge"), 3)
    m.challenge.round_no == 4 and round_params(m.challenge).shock and
        Str.contains(view(m), "SHOCK round")
}
expect {
    start = update(init(0), 1, "challenge")
    dosed = update(start, 1, "dose 30000 10 30")
    exemplified = update(start, 1, "example")
    answered = answer_exact(dosed)
    !dosed.ok and Str.contains(dosed.message, "Calculator locked") and
        dosed.challenge == start.challenge and List.is_empty(dosed.words) and
        !exemplified.ok and exemplified.challenge == start.challenge and
        answered.challenge.cleared == 1
}
expect {
    won = play_correct(update(init(0), 1, "challenge"), 8)
    quit = update(update(won, 1, "next"), 1, "quit challenge")
    restored = restore(snapshot(quit))
    quit.challenge.phase == Idle and quit.challenge.level == 2 and
        quit.challenge.best_score == 1600 and restored.challenge == quit.challenge
}
expect {
    playing = update(init(0), 1, "challenge")
    won = play_correct(playing, 8)
    lost = play_wild(playing, 3)
    List.all([playing, won, lost], |m| is_ascii_78(stdio_view(m)))
}
expect {
    m1 = update(example(init(0)), 1, "preset save backyard")
    m2 = answer_exact(update(m1, 1, "challenge"))
    restored = restore(snapshot(m2))
    Str.starts_with(snapshot(m2), "ws1\n") and
        Str.contains(snapshot(m2), "\npool-rescue-v1\t") and
        restored.challenge == m2.challenge and
        restored.workspace == m2.workspace and
        lines(restored) == lines(m2)
}

## Second-pass oracles: idle discoverability, locked calculator,
## honest hint debt and grades, retry/reset/restart preserving setup
## without replaying memorised pools, and invalid-input feedback.
play_hinted : Model, U64 -> Model
play_hinted = |model, count| if count == 0 { model } else { play_hinted(answer_exact(update(model, 1, "hint")), count - 1) }

expect {
    idle = init(0)
    helped = update(idle, 1, "Help")
    Str.contains(view(idle), "GOAL: clear 8 of 10") and
        Str.contains(view(idle), "DANGER: answering at least 2x") and
        Str.contains(view(idle), "Buttons: [Challenge] [Help]") and
        Str.contains(stdio_view(idle), "Buttons: [Challenge] [Help]") and
        Str.contains(idle.message, "challenge for Pool Rescue") and
        helped.ok and Str.contains(helped.message, "locked while a round is live") and
        is_ascii_78(stdio_view(idle))
}
expect {
    saved = update(example(init(0)), 1, "preset save backyard")
    start = update(saved, 1, "challenge")
    loaded = update(start, 1, "preset load backyard")
    undone = update(start, 1, "undo")
    history = update(start, 1, "history")
    !loaded.ok and Str.contains(loaded.message, "Workspace is locked") and
        loaded.challenge == start.challenge and
        !undone.ok and undone.challenge == start.challenge and
        !history.ok and Str.contains(history.message, "Workspace is locked") and history.challenge == start.challenge
}
expect {
    won = play_hinted(update(init(0), 1, "challenge"), 8)
    won.challenge.phase == Won and won.challenge.hints_used == 8 and
        won.challenge.score == 1280 and Str.contains(won.message, "grade B")
}
expect {
    start = update(update(init(0), 1, "challenge"), 1, "hint")
    failed1 = update(update(update(start, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    hinted2 = update(failed1, 1, "hint")
    failed2 = update(update(update(hinted2, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    hinted3 = update(failed2, 1, "hint")
    wrong = update(update(hinted3, 1, "answer 1"), 1, "answer 1")
    correct = answer_exact(wrong)
    hinted3.challenge.penalty == 120 and correct.challenge.cleared == 1 and
        correct.challenge.score == 10 and correct.challenge.penalty == 30 and
        correct.challenge.lives == 1 and correct.challenge.round_no == 4
}
expect {
    before = play_correct(update(init(0), 1, "challenge"), 2)
    restarted = update(before, 1, "Challenge")
    before.challenge.score == 310 and restarted.challenge.phase == Playing and
        restarted.challenge.level == 1 and restarted.challenge.seed == before.challenge.seed + 1 and
        restarted.challenge.score == 0 and restarted.challenge.lives == 3 and
        restarted.challenge.best_score == 310 and
        Str.contains(restarted.message, "restarted with new pools")
}
expect {
    won = play_correct(update(init(0), 1, "challenge"), 8)
    level2 = answer_exact(update(won, 1, "next"))
    reset = update(level2, 1, "reset")
    lost = play_wild(update(init(0), 1, "challenge"), 3)
    reset_lost = update(lost, 1, "reset")
    idle_setup = update(update(won, 1, "next"), 1, "quit")
    reset_idle = update(idle_setup, 1, "reset")
    reset.challenge.phase == Playing and reset.challenge.level == 2 and
        reset.challenge.best_score == 1600 and reset.challenge.round_no == 1 and
        reset.challenge.score == 0 and reset.challenge.lives == 3 and
        reset.challenge.seed == level2.challenge.seed + 1 and List.is_empty(reset.words) and
        reset_lost.challenge.phase == Playing and reset_lost.challenge.level == 1 and
        reset_lost.challenge.seed == lost.challenge.seed + 1 and
        reset_idle.challenge == idle_setup.challenge and List.is_empty(reset_idle.words)
}
expect {
    start = update(init(0), 1, "challenge")
    unknown = update(start, 1, "answr 92")
    banana = update(start, 1, "answer banana")
    extra = update(start, 1, "answer 92 93")
    hint_extra = update(start, 1, "hint please")
    help_extra = update(start, 1, "help me")
    won = play_correct(start, 8)
    lost = play_wild(start, 3)
    List.all([unknown, banana, extra, hint_extra, help_extra], |m| !m.ok and m.challenge == start.challenge) and
        Str.contains(unknown.message, "Unknown command") and
        Str.contains(banana.message, "whole grams") and
        !update(won, 1, "92").ok and Str.contains(update(won, 1, "Hint").message, "pool is rescued") and
        !update(lost, 1, "92").ok and Str.contains(update(lost, 1, "Hint").message, "retries level 1") and
        !update(init(0), 1, "next").ok and !update(init(0), 1, "answer 92").ok and
        !update(init(0), 1, "frobnicate").ok
}
expect {
    lost = play_wild(update(init(0), 1, "challenge"), 3)
    retry = update(lost, 1, "next")
    snapshot(init(0)) == "" and restore(snapshot(init(123))) == init(123) and
        restore(snapshot(retry)) == retry and
        restore("pool-rescue-v1\tlost\t0\t1\t3\t2\t1\t0\t0\t0\t8\t0\t0\t0\t9\t0\t0\t0\t0\t1") == init(0)
}

## Third-pass oracles: verbatim/bracketed/mixed-case Buttons labels,
## bucket hint with carried debt, masked calculator and workspace
## oracles, loud invalid input, seed variation, must-clear danger,
## undo never resurrecting a loss, and forged-snapshot rejection.
expect {
    start = update(init(0), 1, "[Challenge]")
    hinted = update(start, 1, "[Hint]")
    again = update(hinted, 1, "hInT")
    skipped = update(again, 1, "[Next]")
    quit = update(skipped, 1, "[Quit]")
    helped = update(quit, 1, "[Help]")
    dosed = update(init(0), 1, "[DOSE] [30000] [10] [30]")
    exemplified = update(init(0), 1, "[Example]")
    reset = update(exemplified, 1, "[Reset]")
    start.challenge.phase == Playing and hinted.challenge.hinted and
        again.challenge.hints_used == 1 and skipped.challenge.round_no == 2 and
        skipped.challenge.lives == 2 and quit.challenge.phase == Idle and helped.ok and
        dosed.ok and snapshot(dosed) == "dose 30000 10 30" and
        exemplified.ok and List.is_empty(reset.words) and snapshot(reset) == "" and
        !update(init(0), 1, "reset now").ok and
        Str.starts_with(update(init(0), 1, "reset now").message, "ERROR:") and
        !update(init(0), 1, "example please").ok
}
expect {
    start = update(init(0), 1, "challenge")
    answered = update(start, 1, "[answer] [36]")
    bare = update(start, 1, "[36]")
    saved = update(example(init(0)), 1, "preset save Backyard")
    listed = update(saved, 1, "PRESETS")
    loaded = update(update(saved, 1, "dose 10000 10 20"), 1, "[Preset] [Load] Backyard")
    answered.challenge.cleared == 1 and bare.challenge.cleared == 1 and
        Str.contains(listed.message, "Backyard") and loaded.ok and
        lines(loaded) == lines(example(init(0)))
}
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    restarted = update(hinted, 1, "challenge")
    won = play_correct(restarted, 8)
    quit = update(hinted, 1, "quit")
    resumed = update(quit, 1, "challenge")
    lost = play_wild(hinted, 3)
    retry = update(lost, 1, "next")
    hinted_won = play_hinted(update(init(0), 1, "challenge"), 8)
    level2 = update(hinted_won, 1, "next")
    Str.contains(hinted.message, "28 to 55 g bucket") and
        !Str.contains(hinted.message, "35 to 41") and
        restarted.challenge.penalty == 40 and restarted.challenge.hints_used == 1 and
        won.challenge.phase == Won and won.challenge.score == 1560 and
        Str.contains(won.message, "grade A") and !Str.contains(won.message, "grade S") and
        quit.challenge.penalty == 40 and quit.challenge.hints_used == 1 and
        restore(snapshot(quit)).challenge == quit.challenge and
        resumed.challenge.penalty == 40 and resumed.challenge.hints_used == 1 and
        retry.challenge.penalty == 40 and retry.challenge.hints_used == 1 and
        level2.challenge.level == 2 and level2.challenge.hints_used == 0 and
        level2.challenge.penalty == 0
}
expect {
    start = update(example(init(0)), 1, "challenge")
    probes = List.map(["history", "export csv", "compare", "presets", "pin a", "preset save x", "undo", "redo", "[Undo]", "uNdO", "DOSE 18000 7 20", "[Example]"], |cmd| update(start, 1, cmd))
    !Str.contains(view(start), "92 g") and
        Str.contains(view(start), "Calculator result masked") and
        List.all(probes, |m| !m.ok and m.challenge == start.challenge and Str.starts_with(m.message, "ERROR:"))
}
expect {
    start = update(init(0), 1, "challenge")
    bad = List.map(["answr 92", "answer banana", "answer 92 93", "hint please", "next please", "quit now please", "[Frobnicate]"], |cmd| update(start, 1, cmd))
    List.all(bad, |m| !m.ok and m.challenge == start.challenge and Str.starts_with(m.message, "ERROR:")) and
        !update(init(0), 1, "dose 1 2 3 4").ok and
        Str.starts_with(update(init(0), 1, "dose 1 2 3 4").message, "ERROR:") and
        !update(init(0), 1, "challenge\nhint").ok and
        Str.starts_with(update(init(0), 1, "export yaml").message, "ERROR:")
}
expect {
    seed0 = update(init(0), 1, "challenge")
    seed1 = update(init(1), 1, "challenge")
    example_guess = update(seed0, 1, "answer 92")
    skipped = update(update(seed0, 1, "next"), 1, "next")
    round_lost = update(update(update(play_correct(seed0, 7), 1, "next"), 1, "next"), 1, "next")
    round_params(seed0.challenge).exact == 36 and round_params(seed1.challenge).exact == 38 and
        example_guess.challenge.lives == 2 and Str.contains(example_guess.message, "wild overdose") and
        skipped.challenge.round_no == 3 and skipped.challenge.lives == 1 and
        Str.contains(view(skipped), "DANGER: must clear every remaining round!") and
        Str.contains(view(skipped), "DANGER: last life!") and
        round_lost.challenge.phase == Lost and round_lost.challenge.cleared == 7 and
        round_lost.challenge.round_no == 10 and Str.contains(round_lost.message, "grade A")
}
expect {
    lost = play_wild(update(example(init(0)), 1, "challenge"), 3)
    undone = update(lost, 1, "undo")
    redone = update(undone, 1, "redo")
    lost.challenge.phase == Lost and undone.challenge.phase == Lost and
        undone.challenge.lives == 0 and redone.challenge.phase == Lost and
        redone.challenge.lives == 0 and Str.contains(view(undone), "Buttons: [Challenge] [Next] [Quit] [Help]")
}
expect {
    wrong = update(update(init(0), 1, "challenge"), 1, "answer 1")
    restored = restore(snapshot(wrong))
    legacy = restore("pool-rescue-v1\tplaying\t0\t1\t1\t3\t2\t0\t0\t0\t0\t0\t0\t0\t2\t1\t36\t0\t0\t1")
    Str.contains(snapshot(wrong), "\t2\t1\t0\t0\t") and
        restored.challenge == { ..wrong.challenge, last_exact: 0 } and
        restored.message == wrong.message and
        legacy.challenge.phase == Playing and legacy.challenge.last_exact == 0 and
        Str.contains(legacy.message, "Too low") and
        restore(snapshot(legacy)).challenge == legacy.challenge
}
expect {
    restore("pool-rescue-v1\tplaying\t0\t1\t1\t3\t3\t0\t0\t0\t7\t0\t0\t0\t0\t0\t0\t0\t0\t1") == init(0) and
        restore("pool-rescue-v1\tplaying\t0\t1\t1\t3\t3\t0\t0\t0\t0\t0\t1\t0\t6\t0\t0\t0\t0\t1") == init(0) and
        restore("pool-rescue-v1\twon\t0\t1\t8\t3\t3\t100000\t8\t8\t8\t0\t0\t0\t8\t36\t36\t200\t100000\t1") == init(0) and
        restore("pool-rescue-v1\twon\t0\t1\t8\t3\t3\t1550\t8\t8\t8\t0\t0\t0\t8\t1\t1\t200\t1550\t1") == init(0) and
        restore("pool-rescue-v1\tplaying\t0\t1\t1\t3\t3\t300\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t300\t1") == init(0)
}

## Fourth-pass oracles: no fail-first score farming, honest grade
## bars, a hint bucket that is not a guaranteed solve, bracket junk
## rejected, and forged scores above the reachable maximum refused.
play_third_try : Model, U64 -> Model
play_third_try = |model, count| if count == 0 { model } else { play_third_try(answer_exact(update(update(model, 1, "answer 1"), 1, "answer 1")), count - 1) }

expect {
    perfect = play_correct(update(init(0), 1, "challenge"), 8)
    fail_first = play_correct(update(update(update(init(0), 1, "challenge"), 1, "next"), 1, "next"), 8)
    third_try = play_third_try(update(init(0), 1, "challenge"), 8)
    perfect.challenge.score == 1600 and Str.contains(perfect.message, "grade S") and
        fail_first.challenge.phase == Won and fail_first.challenge.round_no == 10 and
        fail_first.challenge.lives == 1 and fail_first.challenge.score == 1600 and
        Str.contains(fail_first.message, "grade A") and
        third_try.challenge.phase == Won and third_try.challenge.score == 1200 and
        Str.contains(third_try.message, "grade A") and
        restore(snapshot(fail_first)) == fail_first
}
expect {
    start = update(init(0), 1, "challenge")
    junk = List.map(["[chall]enge", "[[Hint]]", "[ans]wer 36", "answer [3]6", "[36]x"], |cmd| update(start, 1, cmd))
    hinted = update(start, 1, "[Hint]")
    range = hint_range(round_params(start.challenge))
    List.all(junk, |m| !m.ok and m.challenge == start.challenge and Str.starts_with(m.message, "ERROR:")) and
        hinted.challenge.hinted and range.low == 28 and range.high == 55 and
        range.high - range.low > 2 * round_params(start.challenge).tolerance
}
expect {
    restore("pool-rescue-v1\tplaying\t0\t1\t8\t3\t3\t2100\t7\t7\t7\t0\t0\t0\t1\t90\t90\t300\t2100\t1") == init(0) and
        restore("pool-rescue-v1\twon\t0\t1\t8\t3\t3\t2400\t8\t8\t8\t0\t0\t0\t8\t229\t229\t300\t2400\t1") == init(0) and
        restore("pool-rescue-v1\tidle\t0\t1\t1\t3\t3\t0\t0\t0\t0\t0\t0\t0\t10\t0\t0\t0\t2400\t1") == init(0)
}
