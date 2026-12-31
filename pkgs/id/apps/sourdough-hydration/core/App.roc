import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes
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

ViewMode : [
    Calc,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

DoughParams : {
    flour : U64,
    water : U64,
    starter : U64,
    starter_hydration : U64,
    target : U64,
}

Model : {
    flour : U64,
    water : U64,
    starter : U64,
    starter_hydration : U64,
    target : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
    ch_active : Bool,
    ch_set : U64,
    ch_round : U64,
    ch_score : U64,
    ch_banked : U64,
    ch_lives : U64,
    ch_done : Bool,
    ch_won : Bool,
    ch_hinted : Bool,
    ch_correct : U64,
    ch_variant : U64,
    ch_debt : U64,
}

ChRound : {
    flour : U64,
    starter : U64,
    pct : U64,
}

title = "Sourdough Hydration"
app_id = "sourdough-hydration"
help = "Enter flour, water and starter in grams, the starter hydration percent and the target total dough in grams. Try dough 500 350 100 100 1000"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(lines(model), arcade_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h|
    if in_play(model) {
        Panel.with_help(panel(model), "Type answer <water grams>, or hint, help or reset")
    } else if model.ch_active and model.ch_done {
        Panel.with_help(panel(model), "Type next to bank and continue, or example, help or reset")
    } else {
        Panel.with_help(panel(model), "Try an example, challenge or help (presets, history, compare, undo/redo, export)")
    }

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arcade_help = "${help} ${workspace_help} Arcade: challenge starts 5 rounds; answer <water grams> (within 5 g), hint (25 points, or debt up to 75 if you cannot pay), next after a win/lose banks the score; reset restarts the set on a new variant, keeping banked score, hint debt and your dough."
live_help = "Commands: answer <water grams>, hint (25 points or debt), reset, help. Calculator, example and workspace views are paused during a round."

## Intercept reset so restarting a challenge keeps the setup (banked
## score, dough, workspace); dispatch's reset step only sees a seed.
update : Model, U64, Str -> Model
update = |model, _pid, raw|
    match Commands.read(raw, 160) {
        Reset => reset_model(model)
        _ => Commands.dispatch(model, raw, 160, (if in_play(model) { live_help } else { arcade_help }), { reset: init, example, apply })
    }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

## Seed picks the challenge variant (seed % 4); seed 0 is the legacy table.
init : U64 -> Model
init = |seed| {
    flour: 0,
    water: 0,
    starter: 0,
    starter_hydration: 0,
    target: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
    ch_active: Bool.False,
    ch_set: 0,
    ch_round: 0,
    ch_score: 0,
    ch_banked: 0,
    ch_lives: 0,
    ch_done: Bool.False,
    ch_won: Bool.False,
    ch_hinted: Bool.False,
    ch_correct: 0,
    ch_variant: seed % 4,
    ch_debt: 0,
}

in_play : Model -> Bool
in_play = |model| model.ch_active and !model.ch_done

## A refused command: state untouched, and mid-round the prompt is repeated
## so the player never loses the thread.
refuse : Model, Str -> Model
refuse = |model, msg|
    { ..model, ok: Bool.False, message: (if in_play(model) { "${msg} ${ch_prompt(model)}" } else { msg }) }

example : Model -> Model
example = |model|
    if in_play(model) {
        # The example dough is round 2's exact answer; pause it mid-round.
        refuse(model, "Example is paused during a challenge round.")
    } else {
        apply(model, ["dough", "500", "350", "100", "100", "1000"])
    }

## Restart preserving setup: mid-challenge, reset replays the same set on
## the next variant (so memorised answers and a paid hint cannot be farmed)
## and keeps banked score, hint debt, dough and workspace (unbanked score
## is discarded); idle, it is the legacy full clear, keeping seed variant
## and any hint debt.
reset_model : Model -> Model
reset_model = |model|
    if model.ch_active {
        restarted = ch_start({ ..model, ch_variant: (model.ch_variant + 1) % 4 }, model.ch_set, model.ch_banked)
        { ..restarted, message: "Restarted set ${model.ch_set.to_str()} on variant ${restarted.ch_variant.to_str()} (banked ${model.ch_banked.to_str()} kept, hint debt ${restarted.ch_debt.to_str()} carried; unbanked score discarded, type next after a win/lose to bank). ${ch_prompt(restarted)}" }
    } else {
        { ..init(model.ch_variant), ch_debt: model.ch_debt }
    }

## Commands are case-insensitive (button labels are capitalised); preset
## names keep their case, only command and subcommand words are lowered.
normalize_words : List(Str) -> List(Str)
normalize_words = |words| {
    cmd = RocText.lowercase(Commands.arg(words, 0))
    if List.is_empty(words) {
        words
    } else if (cmd == "preset" or cmd == "pin" or cmd == "history" or cmd == "export") and List.len(words) >= 2 {
        List.concat([cmd, RocText.lowercase(Commands.arg(words, 1))], List.drop_first(words, 2))
    } else {
        List.concat([cmd], List.drop_first(words, 1))
    }
}

is_known_command : Str -> Bool
is_known_command = |cmd|
    cmd == "dough" or cmd == "preset" or cmd == "presets" or cmd == "history" or cmd == "pin" or cmd == "compare" or cmd == "undo" or cmd == "redo" or cmd == "export"

## Exact argument shapes for calculator/workspace commands, checked before
## delegating so junk arguments refuse instead of acting (e.g. undo extra).
shape_ok : List(Str) -> Bool
shape_ok = |words| {
    cmd = Commands.arg(words, 0)
    arg1 = Commands.arg(words, 1)
    n = List.len(words)
    if cmd == "dough" {
        n == 6
    } else if cmd == "presets" or cmd == "compare" or cmd == "undo" or cmd == "redo" {
        n == 1
    } else if cmd == "history" {
        n == 1 or (n == 2 and arg1 == "clear")
    } else if cmd == "pin" {
        n == 2 and (arg1 == "a" or arg1 == "b")
    } else if cmd == "export" {
        n == 2 and (arg1 == "csv" or arg1 == "md" or arg1 == "json" or arg1 == "graph")
    } else if cmd == "preset" {
        n == 3 and (arg1 == "save" or arg1 == "load" or arg1 == "del")
    } else {
        Bool.True
    }
}

## Workspace views that would reveal a stored dough (an oracle) or swap the
## setup mid-round; preset save/del stay available.
workspace_blocked_live : List(Str) -> Bool
workspace_blocked_live = |words| {
    cmd = Commands.arg(words, 0)
    cmd == "presets" or cmd == "history" or cmd == "pin" or cmd == "compare" or cmd == "undo" or cmd == "redo" or cmd == "export" or (cmd == "preset" and Commands.arg(words, 1) == "load")
}

apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = normalize_words(raw_words)
    cmd = Commands.arg(words, 0)
    if cmd == "reset" or cmd == "example" or cmd == "help" or cmd == "?" {
        if List.len(words) != 1 {
            refuse(model, "Usage: ${cmd}")
        } else if cmd == "reset" {
            reset_model(model)
        } else if cmd == "example" {
            example(model)
        } else if in_play(model) {
            # Full help quotes the worked example, a live round's answer.
            { ..model, ok: Bool.True, message: live_help }
        } else {
            { ..model, ok: Bool.True, message: arcade_help }
        }
    } else if cmd == "challenge" or cmd == "answer" or cmd == "hint" or cmd == "next" {
        apply_challenge(model, words)
    } else if cmd == "dough" and in_play(model) {
        # The calculator would solve the round exactly; pause it mid-round.
        refuse(model, "Calculator is paused during a challenge round.")
    } else if List.is_empty(words) {
        refuse(model, "Enter a command: answer <water grams>, challenge, example, or help.")
    } else if !is_known_command(cmd) {
        refuse(model, "Unknown command '${cmd}'. Type help for the command list.")
    } else if in_play(model) and workspace_blocked_live(words) {
        refuse(model, "Workspace views are paused during a challenge round.")
    } else if !shape_ok(words) {
        refuse(model, "Invalid arguments for '${cmd}'. Type help for the command list.")
    } else {
        match try_workspace(model, words) {
            Ok(next) => next
            Err(NotWorkspace) => apply_calc(model, words)
        }
    }
}

## Arcade challenge: given flour + starter + a target total hydration,
## find the water. Reuses the calculator's own convention that the starter
## counts in both totals: hydration = (water + starter) / (flour + starter),
## so water = pct% of (flour + starter) - starter. Later sets scale the
## flour up by 100 g per set (capped at +500 g so answers stay in range);
## escalation is monotonic, never cycling back to an easier set.
ch_params : U64, U64, U64 -> ChRound
ch_params = |set, round, variant| {
    off = if set <= 1 { 0 } else if set >= 6 { 500 } else { (set - 1) * 100 }
    base = match round {
        0 => { flour: 400 + off, starter: 0, pct: 70 }
        1 => { flour: 500 + off, starter: 100, pct: 75 }
        2 => { flour: 600 + off, starter: 100, pct: 80 }
        3 => { flour: 450 + off, starter: 150, pct: 72 }
        _ => { flour: 800 + off, starter: 200, pct: 78 }
    }
    # Variant 0 is the legacy table; other variants shift the target percent
    # (flour + starter is always a multiple of 100, so answers stay whole).
    pct = if variant == 1 { base.pct + 3 } else if variant == 2 { base.pct - 3 } else if variant == 3 { base.pct + 6 } else { base.pct }
    { ..base, pct: pct }
}

ch_needed_total : ChRound -> U64
ch_needed_total = |r| (r.flour + r.starter) * r.pct / 100

ch_answer_for : ChRound -> U64
ch_answer_for = |r| ch_needed_total(r) - r.starter

## Every grade is reachable: a win scores 375-750 (D-S), a loss can score 0 (F).
ch_grade : U64 -> Str
ch_grade = |score|
    if score >= 700 { "S" } else if score >= 600 { "A" } else if score >= 500 { "B" } else if score >= 400 { "C" } else if score >= 300 { "D" } else if score >= 150 { "E" } else { "F" }

ch_next_word : Model -> Str
ch_next_word = |m| if m.ch_set >= 6 { "another" } else { "a harder" }

ch_prompt : Model -> Str
ch_prompt = |m|
    if m.ch_done and m.ch_won {
        "YOU WIN! All 5 rounds cleared. Score: ${m.ch_score.to_str()} Grade: ${ch_grade(m.ch_score)}. Type next for ${ch_next_word(m)} set (score banks)."
    } else if m.ch_done {
        "GAME OVER - out of lives. Score: ${m.ch_score.to_str()} Grade: ${ch_grade(m.ch_score)}. Type next for ${ch_next_word(m)} set (score banks)."
    } else {
        r = ch_params(m.ch_set, m.ch_round, m.ch_variant)
        "Round ${(m.ch_round + 1).to_str()}/5: flour ${r.flour.to_str()} g + starter ${r.starter.to_str()} g, target hydration ${r.pct.to_str()}%. Enter answer <water grams> (within 5 g)."
    }

## The prompt as view lines, each within 78 columns.
ch_prompt_lines : Model -> List(Str)
ch_prompt_lines = |m|
    if m.ch_done and m.ch_won {
        ["YOU WIN! All 5 rounds cleared. Score: ${m.ch_score.to_str()} Grade: ${ch_grade(m.ch_score)}.", "Type next for ${ch_next_word(m)} set (score banks)."]
    } else if m.ch_done {
        ["GAME OVER - out of lives. Score: ${m.ch_score.to_str()} Grade: ${ch_grade(m.ch_score)}.", "Type next for ${ch_next_word(m)} set (score banks)."]
    } else {
        r = ch_params(m.ch_set, m.ch_round, m.ch_variant)
        ["Round ${(m.ch_round + 1).to_str()}/5: flour ${r.flour.to_str()} g + starter ${r.starter.to_str()} g,", "target hydration ${r.pct.to_str()}%. Enter answer <water grams> (within 5 g)."]
    }

## State-aware buttons: every label is an exact typed command that works
## right now (no dead or capitalised labels).
buttons_line : Model -> Str
buttons_line = |m|
    if in_play(m) {
        if !m.ch_hinted and m.ch_debt < 75 { "Buttons: [hint] [help] [reset]" } else { "Buttons: [help] [reset]" }
    } else if m.ch_active and m.ch_done {
        "Buttons: [next] [example] [help] [reset]"
    } else {
        "Buttons: [challenge] [example] [help] [reset]"
    }

arcade_lines : Model -> List(Str)
arcade_lines = |m| {
    goal = ["GOAL: clear 5 rounds - find the water grams for the target", "hydration (within 5 g). 3 lives; exact +50 bonus; hint 25 or debt."]
    buttons = buttons_line(m)
    debt = if m.ch_debt > 0 { ["Hint debt: ${m.ch_debt.to_str()} (next points pay it first; cap 75)."] } else { [] }
    if m.ch_active {
        variant = if m.ch_variant > 0 { "  Variant: ${m.ch_variant.to_str()}" } else { "" }
        status = "Challenge set ${m.ch_set.to_str()} - Round ${(if m.ch_round >= 5 { 5 } else { m.ch_round + 1 }).to_str()}/5  Score: ${m.ch_score.to_str()}  Banked: ${m.ch_banked.to_str()}  Lives: ${m.ch_lives.to_str()}${variant}"
        danger = if !m.ch_done and m.ch_lives == 1 { ["DANGER: 1 life left!"] } else { [] }
        List.concat(goal, List.concat([status], List.concat(ch_prompt_lines(m), List.concat(danger, List.concat(debt, [buttons])))))
    } else {
        List.concat(goal, List.concat(debt, [buttons]))
    }
}

ch_start : Model, U64, U64 -> Model
ch_start = |model, set, banked| {
    started = {
        ..model,
        mode: Calc,
        ok: Bool.True,
        ch_active: Bool.True,
        ch_set: set,
        ch_round: 0,
        ch_score: 0,
        ch_banked: banked,
        ch_lives: 3,
        ch_done: Bool.False,
        ch_won: Bool.False,
        ch_hinted: Bool.False,
        ch_correct: 0,
        message: "",
    }
    { ..started, message: "Challenge started! ${ch_prompt(started)}" }
}

apply_challenge : Model, List(Str) -> Model
apply_challenge = |model, words| {
    cmd = Commands.arg(words, 0)
    if (cmd == "challenge" or cmd == "hint" or cmd == "next") and List.len(words) != 1 {
        refuse(model, "Usage: ${cmd}")
    } else if cmd == "challenge" {
        if in_play(model) {
            refuse(model, "Challenge already in play; reset restarts this set (banked score kept).")
        } else if model.ch_active and model.ch_done {
            refuse(model, "Set finished; type next to bank ${model.ch_score.to_str()} points, or reset to replay this set.")
        } else {
            ch_start(model, 1, model.ch_banked)
        }
    } else if cmd == "next" {
        if model.ch_active and model.ch_done {
            ch_start(model, model.ch_set + 1, model.ch_banked + model.ch_score)
        } else {
            refuse(model, "Finish the current challenge first (or type challenge to start one).")
        }
    } else if !model.ch_active or model.ch_done {
        refuse(model, "No challenge round in play. Type challenge to start, or next after a win/lose.")
    } else if cmd == "hint" {
        ch_hint(model)
    } else {
        ch_answer(model, words)
    }
}

## Hint costs 25 once per round: paid from score when possible, otherwise
## as debt (capped at 75) that the next points pay first. Debt survives
## reset and next, so a hint is never free and cannot be reset away.
ch_hint : Model -> Model
ch_hint = |model|
    if model.ch_hinted {
        { ..model, ok: Bool.True, message: "Hint already used this round (no extra charge). ${ch_prompt(model)}" }
    } else if model.ch_debt >= 75 {
        refuse(model, "Hint debt is capped at 75; clear a round to pay it down.")
    } else {
        r = ch_params(model.ch_set, model.ch_round, model.ch_variant)
        paid = if model.ch_score >= 25 { 25 } else { model.ch_score }
        score = model.ch_score - paid
        debt = model.ch_debt + (25 - paid)
        cost = if paid == 25 { "Hint (-25)" } else { "Hint (25 on debt, debt now ${debt.to_str()})" }
        {
            ..model,
            ok: Bool.True,
            ch_score: score,
            ch_debt: debt,
            ch_hinted: Bool.True,
            message: "${cost}: total flour basis is ${(r.flour + r.starter).to_str()} g, so water + starter should total ${ch_needed_total(r).to_str()} g. Score: ${score.to_str()}. ${ch_prompt(model)}",
        }
    }

ch_answer : Model, List(Str) -> Model
ch_answer = |model, words| {
    guess = Portions.amount(Commands.arg(words, 1), 0)
    if List.len(words) != 2 or guess == 0 or guess > 99999 {
        { ..model, ok: Bool.False, message: "Enter answer <water grams>. ${ch_prompt(model)}" }
    } else {
        r = ch_params(model.ch_set, model.ch_round, model.ch_variant)
        want = ch_answer_for(r)
        diff = if guess > want { guess - want } else { want - guess }
        if diff <= 5 {
            # A hinted round earns no exact bonus: the hint reveals the total.
            points = if guess == want and !model.ch_hinted { 150 } else { 100 }
            # Points pay hint debt first (debt is capped below the minimum
            # award, so this never underflows).
            score = model.ch_score + points - model.ch_debt
            bonus = if points == 150 { " (exact +50 bonus)" } else { "" }
            debt_note = if model.ch_debt > 0 { " (${model.ch_debt.to_str()} paid hint debt)" } else { "" }
            if model.ch_round >= 4 {
                won_model = {
                    ..model,
                    ok: Bool.True,
                    ch_round: 5,
                    ch_score: score,
                    ch_done: Bool.True,
                    ch_won: Bool.True,
                    ch_hinted: Bool.False,
                    ch_correct: model.ch_correct + 1,
                    ch_debt: 0,
                    message: "",
                }
                { ..won_model, message: "Correct! +${points.to_str()} points${bonus}${debt_note}. ${ch_prompt(won_model)}" }
            } else {
                advanced = {
                    ..model,
                    ok: Bool.True,
                    ch_round: model.ch_round + 1,
                    ch_score: score,
                    ch_hinted: Bool.False,
                    ch_correct: model.ch_correct + 1,
                    ch_debt: 0,
                    message: "",
                }
                { ..advanced, message: "Correct! +${points.to_str()} points${bonus}${debt_note}. Score: ${score.to_str()}. ${ch_prompt(advanced)}" }
            }
        } else {
            lives = if model.ch_lives > 0 { model.ch_lives - 1 } else { 0 }
            direction = if guess > want { "too high" } else { "too low" }
            if lives == 0 {
                lost = {
                    ..model,
                    ok: Bool.False,
                    ch_lives: 0,
                    ch_done: Bool.True,
                    ch_won: Bool.False,
                    message: "",
                }
                { ..lost, message: "Wrong - ${direction}. The water was ${want.to_str()} g. ${ch_prompt(lost)}" }
            } else if lives == 1 {
                { ..model, ok: Bool.False, ch_lives: lives, message: "Wrong - ${direction}. DANGER: 1 life left! ${ch_prompt(model)}" }
            } else {
                { ..model, ok: Bool.False, ch_lives: lives, message: "Wrong - ${direction}. Lives left: ${lives.to_str()}. ${ch_prompt(model)}" }
            }
        }
    }
}

parse_dough : List(Str) -> Try(DoughParams, Str)
parse_dough = |words| {
    flour = Portions.amount(Commands.arg(words, 1), 0)
    water = Portions.amount(Commands.arg(words, 2), 0)
    starter = Portions.amount(Commands.arg(words, 3), 0)
    starter_hydration = Portions.amount(Commands.arg(words, 4), 0)
    target = Portions.amount(Commands.arg(words, 5), 0)
    if Commands.arg(words, 0) != "dough" or List.len(words) != 6 {
        Err(help)
    } else if flour == 0 or flour > 99999 {
        Err("Enter flour from 1 to 99999 grams.")
    } else if water > 99999 {
        Err("Enter water from 0 to 99999 grams.")
    } else if starter > 99999 {
        Err("Enter starter from 0 to 99999 grams.")
    } else if starter_hydration == 0 or starter_hydration > 300 {
        Err("Enter the starter hydration as a whole percent from 1 to 300.")
    } else if target == 0 or target > 999999 {
        Err("Enter a target total dough from 1 to 999999 grams.")
    } else {
        Ok({ flour, water, starter, starter_hydration, target })
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_dough(words) {
    Err(msg) => refuse(model, msg)
    Ok(d) => {
        input = format_dough_cmd(d)
        summary = Str.join_with(calc_lines_for(d), " | ")
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "dough", input, summary)
        {
            ..model,
            flour: d.flour,
            water: d.water,
            starter: d.starter,
            starter_hydration: d.starter_hydration,
            target: d.target,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: "Total hydration counts the starter in both the flour and water totals, per the filed worked example. Scaled amounts round to the nearest gram.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, flour: 0, water: 0, starter: 0, starter_hydration: 0, target: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_dough(Str.split_on(ws.active.input, " ")) {
            Ok(d) => {
                ..model,
                flour: d.flour,
                water: d.water,
                starter: d.starter,
                starter_hydration: d.starter_hydration,
                target: d.target,
                workspace: ws,
                mode: Calc,
                ok: Bool.True,
                message: msg,
            }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| WorkspaceModes.apply(model, words, { preset: handle_preset, pin: handle_pin, restore: load_active_fields, presets_message })

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    result = WorkspaceModes.preset(model, words, "Run a dough calculation", load_active_fields)
    # Mid-round only save/del reach here; keep any stored dough out of view.
    if in_play(model) and result.ok {
        { ..result, message: "Preset ${Commands.arg(words, 1)} done. ${ch_prompt(result)}" }
    } else {
        result
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceModes.pin(model, words, "Run a dough calculation")

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
}

fmt_tenths : U64 -> Str
fmt_tenths = |t| "${(t / 10).to_str()}.${(t % 10).to_str()}%"

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_dough(Str.split_on(a.input, " ")), parse_dough(Str.split_on(b.input, " "))) {
                (Ok(da), Ok(db)) => {
                    ha = hydration_tenths_for(da)
                    hb = hydration_tenths_for(db)
                    [slot_a_line, slot_b_line, "Hydration: A=${fmt_tenths(ha)}, B=${fmt_tenths(hb)}"]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

hydration_tenths_for : DoughParams -> U64
hydration_tenths_for = |d| ((d.water + d.starter) * 1000 + (d.flour + d.starter) / 2) / (d.flour + d.starter)

hydration_tenths : Model -> U64
hydration_tenths = |m| hydration_tenths_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })

scaled_for : DoughParams, U64 -> U64
scaled_for = |d, value| {
    total = d.flour + d.water + d.starter
    (value * d.target * 2 + total) / (2 * total)
}

scaled : Model, U64 -> U64
scaled = |m, value| scaled_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target }, value)

calc_lines_for : DoughParams -> List(Str)
calc_lines_for = |d| {
    tenths = hydration_tenths_for(d)
    whole = tenths / 10
    part = tenths % 10
    flour_g = scaled_for(d, d.flour)
    water_g = scaled_for(d, d.water)
    starter_g = scaled_for(d, d.starter)
    [
        "Total hydration: ${whole.to_str()}.${part.to_str()}%",
        "Scaled flour: ${flour_g.to_str()} g",
        "Scaled water: ${water_g.to_str()} g",
        "Scaled starter: ${starter_g.to_str()} g",
    ]
}

format_dough_cmd : DoughParams -> Str
format_dough_cmd = |d|
    "dough ${d.flour.to_str()} ${d.water.to_str()} ${d.starter.to_str()} ${d.starter_hydration.to_str()} ${d.target.to_str()}"

## Calculator/workspace lines are masked while a round is live: a stored
## dough could otherwise solve it.
lines : Model -> List(Str)
lines = |m| if in_play(m) { [] } else { mode_lines(m) }

mode_lines : Model -> List(Str)
mode_lines = |m| match m.mode {
    Calc =>
        if m.flour == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })
        }
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(m.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(m.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(m.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(m.workspace), "\n")
    Export(Json) => [Workspace.to_json(m.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(m.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

bool_num : Bool -> U64
bool_num = |b| if b { 1 } else { 0 }

## Legacy form is 10 words; variant/debt append two more words only when
## nonzero, so variant-0 debt-free snapshots stay byte-identical.
ch_snapshot : Model -> Str
ch_snapshot = |m| {
    base = "ch1 ${m.ch_set.to_str()} ${m.ch_round.to_str()} ${m.ch_score.to_str()} ${m.ch_banked.to_str()} ${m.ch_lives.to_str()} ${bool_num(m.ch_done).to_str()} ${bool_num(m.ch_won).to_str()} ${bool_num(m.ch_hinted).to_str()} ${m.ch_correct.to_str()}"
    if m.ch_variant == 0 and m.ch_debt == 0 { base } else { "${base} ${m.ch_variant.to_str()} ${m.ch_debt.to_str()}" }
}

seed_snapshot : Model -> Str
seed_snapshot = |m| "seed1 ${m.ch_variant.to_str()} ${m.ch_debt.to_str()}"

snapshot : Model -> Str
snapshot = |m| {
    legacy = if m.flour == 0 { "" } else {
        format_dough_cmd({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })
    }
    segment = if m.ch_active { ch_snapshot(m) } else if m.ch_variant > 0 or m.ch_debt > 0 { seed_snapshot(m) } else { "" }
    if Str.is_empty(segment) {
        legacy
    } else if Str.is_empty(legacy) {
        segment
    } else {
        "${legacy};${segment}"
    }
}

apply_ch_snapshot : Model, Str -> Model
apply_ch_snapshot = |base, text| {
    words = Str.split_on(text, " ")
    set = Portions.amount(Commands.arg(words, 1), 0)
    round = Portions.amount(Commands.arg(words, 2), 0)
    score = Portions.amount(Commands.arg(words, 3), 0)
    banked = Portions.amount(Commands.arg(words, 4), 0)
    lives = Portions.amount(Commands.arg(words, 5), 0)
    done_n = Portions.amount(Commands.arg(words, 6), 0)
    won_n = Portions.amount(Commands.arg(words, 7), 0)
    hinted_n = Portions.amount(Commands.arg(words, 8), 0)
    correct = Portions.amount(Commands.arg(words, 9), 0)
    variant = if List.len(words) == 12 { Portions.amount(Commands.arg(words, 10), 0) } else { 0 }
    debt = if List.len(words) == 12 { Portions.amount(Commands.arg(words, 11), 0) } else { 0 }
    # Only states the game itself can reach restore: a forged segment must
    # not create an unwinnable/unlosable round or an unearned score. Every
    # correct answer advances the round, so correct == round always; scores
    # and banked totals are multiples of 25, banked comes only from earlier
    # sets (at most 750 each), a hinted round has already paid its 25, and
    # debt only exists before the first correct answer of a set.
    banked_cap = if set >= 1 { 750 * (set - 1) } else { 0 }
    state_ok =
        if done_n == 1 {
            (won_n == 1 and round == 5 and lives >= 1 and hinted_n == 0 and debt == 0) or
            (won_n == 0 and round < 5 and lives == 0)
        } else {
            won_n == 0 and round < 5 and lives >= 1
        }
    valid =
        Commands.arg(words, 0) == "ch1" and
        (List.len(words) == 10 or List.len(words) == 12) and
        set >= 1 and set <= 100000 and
        round <= 5 and
        correct == round and
        score % 25 == 0 and
        score <= correct * 150 and
        (hinted_n == 0 or score == 0 or score + 25 <= correct * 150) and
        banked % 25 == 0 and
        banked <= banked_cap and
        lives <= 3 and
        done_n <= 1 and won_n <= 1 and hinted_n <= 1 and
        variant <= 3 and
        debt <= 75 and debt % 25 == 0 and
        (debt == 0 or (score == 0 and correct == 0)) and
        state_ok
    if !valid {
        { ..base, ok: Bool.False, message: "Stored challenge snapshot was invalid; challenge not restored." }
    } else {
        restored = {
            ..base,
            mode: Calc,
            ok: Bool.True,
            ch_active: Bool.True,
            ch_set: set,
            ch_round: round,
            ch_score: score,
            ch_banked: banked,
            ch_lives: lives,
            ch_done: done_n == 1,
            ch_won: won_n == 1,
            ch_hinted: hinted_n == 1,
            ch_correct: correct,
            ch_variant: variant,
            ch_debt: debt,
            message: "",
        }
        { ..restored, message: ch_prompt(restored) }
    }
}

apply_seed_snapshot : Model, Str -> Model
apply_seed_snapshot = |base, text| {
    words = Str.split_on(text, " ")
    variant = Portions.amount(Commands.arg(words, 1), 0)
    debt = Portions.amount(Commands.arg(words, 2), 0)
    valid =
        Commands.arg(words, 0) == "seed1" and
        List.len(words) == 3 and
        variant <= 3 and
        debt <= 75 and debt % 25 == 0
    if !valid {
        { ..base, ok: Bool.False, message: "Stored seed snapshot was invalid; seed not restored." }
    } else {
        { ..base, ok: Bool.True, ch_variant: variant, ch_debt: debt }
    }
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, ";")
    first = List.get(parts, 0) ?? ""
    second = List.get(parts, 1) ?? ""
    base = if Str.starts_with(first, "dough ") { update(init(0), 1, first) } else { init(0) }
    if List.len(parts) == 2 {
        # The two-part form is only ever "<valid dough>;<ch1/seed1 ...>".
        match parse_dough(Str.split_on(first, " ")) {
            Ok(_) =>
                if Str.starts_with(second, "ch1 ") {
                    apply_ch_snapshot(base, second)
                } else if Str.starts_with(second, "seed1 ") {
                    apply_seed_snapshot(base, second)
                } else {
                    { ..base, ok: Bool.False, message: "Stored snapshot could not be parsed." }
                }
            Err(_) => { ..init(0), ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    } else if List.len(parts) > 2 {
        { ..base, ok: Bool.False, message: "Stored snapshot could not be parsed." }
    } else if Str.starts_with(text, "ch1 ") {
        apply_ch_snapshot(init(0), text)
    } else if Str.starts_with(text, "seed1 ") {
        apply_seed_snapshot(init(0), text)
    } else {
        base
    }
}

## Oracles: the filed worked example (500 g flour, 350 g water, 100 g starter
## at 100% hydration -> 75.0% total hydration; the formula scaled to a 1,000 g
## dough lists 526 g flour, 368 g water, 105 g starter), plus boundary cases.
expect lines(example(init(0))) == ["Total hydration: 75.0%", "Scaled flour: 526 g", "Scaled water: 368 g", "Scaled starter: 105 g"]
expect lines(restore("dough 100 0 0 100 100")) == ["Total hydration: 0.0%", "Scaled flour: 100 g", "Scaled water: 0 g", "Scaled starter: 0 g"]
expect lines(restore("dough 200 150 0 100 350")) == ["Total hydration: 75.0%", "Scaled flour: 200 g", "Scaled water: 150 g", "Scaled starter: 0 g"]
expect !restore("dough 0 350 100 100 1000").ok
expect !restore("dough 500 350 100 0 1000").ok
expect !restore("dough 500 350 100 301 1000").ok
expect !restore("dough 500 350 100 100 0").ok
expect !restore("dough 500 350 100.5 100 1000").ok
expect !restore("dough 500 350").ok
expect snapshot(restore("dough 1 2 3 4 5")) == "dough 1 2 3 4 5"
expect snapshot(update(example(init(0)), 1, "dough bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "dough bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sourdough Hydration")
expect Str.contains(records(example(init(0))), "75.0%")
expect Str.contains(stdio_view(example(init(0))), "Scaled flour: 526 g")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save boule")
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load boule")
    m5 = update(m4, 1, "preset del boule")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "boule: dough 500 350 100 100 1000")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load boule").ok
}

## Workspace oracle: history newest-first and clear preserves presets and pinned slots.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save country")
    m4 = update(m3, 1, "dough 400 320 80 100 800")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 ") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 ") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Workspace oracle: A/B compare shows hydration percentages for both pinned doughs.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Hydration: A=75.0%, B=83.3%"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "dough 500 350 100 100 1000" and
        snapshot(m4) == "dough 400 320 80 100 800" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save hearth")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "hearth") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:sourdough-hydration:preset:hearth")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore("dough 500 350 100 100 1000")
    legacy.ok and legacy == example(init(0))
}

## Arcade oracle: challenge start prompt (round 1: 400 g flour, no starter,
## 70% target -> 280 g water), buttons and goal line in the view.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and
        m.ch_active and
        m.ch_round == 0 and
        m.ch_lives == 3 and
        m.ch_score == 0 and
        Str.contains(m.message, "Round 1/5") and
        Str.contains(m.message, "flour 400 g + starter 0 g") and
        Str.contains(m.message, "target hydration 70%") and
        Str.contains(view(m), "GOAL: clear 5 rounds") and
        Str.contains(view(m), "Buttons: [hint] [help] [reset]") and
        Str.contains(view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
}

## Arcade oracle: exact answer earns +100 and the +50 exact bonus; an answer
## within the 5 g tolerance (354 vs the round-2 answer 350) earns +100.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "answer 354")
    m1.ok and
        m1.ch_score == 150 and
        m1.ch_round == 1 and
        Str.contains(m1.message, "flour 500 g + starter 100 g") and
        m2.ok and
        m2.ch_score == 250 and
        m2.ch_round == 2 and
        m2.ch_lives == 3
}

## Arcade oracle: wrong answers cost a life with too-high/too-low feedback,
## and DANGER shows at 1 life.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 400")
    m2 = update(m1, 1, "answer 100")
    !m1.ok and
        m1.ch_lives == 2 and
        m1.ch_round == 0 and
        Str.contains(m1.message, "too high") and
        !m2.ok and
        m2.ch_lives == 1 and
        Str.contains(m2.message, "too low") and
        Str.contains(m2.message, "DANGER: 1 life left") and
        Str.contains(view(m2), "DANGER: 1 life left")
}

## Arcade oracle: hint costs 25 once per round and reveals the intermediate
## totals (round 2: basis 600 g, water + starter must total 450 g).
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "hint")
    m2.ok and
        m2.ch_score == 125 and
        Str.contains(m2.message, "total flour basis is 600 g") and
        Str.contains(m2.message, "water + starter should total 450 g") and
        m3.ch_score == 125
}

## Arcade oracle: full win path. Answers from (flour + starter) * pct - starter:
## 400*70% = 280; 600*75% - 100 = 350; 700*80% - 100 = 460;
## 600*72% - 150 = 282; 1000*78% - 200 = 580. All exact: 5 * 150 = 750, grade S.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 280")
    m3 = update(m2, 1, "answer 350")
    m4 = update(m3, 1, "answer 460")
    m5 = update(m4, 1, "answer 282")
    m6 = update(m5, 1, "answer 580")
    m6.ok and
        m6.ch_done and
        m6.ch_won and
        m6.ch_correct == 5 and
        m6.ch_score == 750 and
        Str.contains(m6.message, "YOU WIN") and
        Str.contains(m6.message, "Grade: S") and
        Str.contains(view(m6), "YOU WIN")
}

## Arcade oracle: lose path - three wrong answers end the game at 0 lives.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 999")
    m3 = update(m2, 1, "answer 999")
    m4 = update(m3, 1, "answer 999")
    !m4.ok and
        m4.ch_lives == 0 and
        m4.ch_done and
        !m4.ch_won and
        Str.contains(m4.message, "GAME OVER") and
        Str.contains(m4.message, "The water was 280 g") and
        Str.contains(view(m4), "GAME OVER")
}

## Arcade oracle: next after a win banks the score and starts a harder set
## (set 2 round 1: 500 g flour at 70% -> 350 g water); next mid-game refuses.
expect {
    m1 = update(init(0), 1, "challenge")
    refused = update(m1, 1, "next")
    m2 = update(m1, 1, "answer 280")
    m3 = update(m2, 1, "answer 350")
    m4 = update(m3, 1, "answer 460")
    m5 = update(m4, 1, "answer 282")
    m6 = update(m5, 1, "answer 580")
    m7 = update(m6, 1, "next")
    m8 = update(m7, 1, "answer 350")
    !refused.ok and
        refused.ch_round == 0 and
        m7.ok and
        m7.ch_set == 2 and
        m7.ch_banked == 750 and
        m7.ch_score == 0 and
        m7.ch_lives == 3 and
        m7.ch_round == 0 and
        Str.contains(m7.message, "flour 500 g + starter 0 g") and
        m8.ok and
        m8.ch_score == 150
}

## Arcade oracle: snapshot round-trips mid-challenge, with and without a
## dough calculation underneath; legacy snapshots stay byte-identical.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "hint")
    back = restore(snapshot(m2))
    with_dough = update(update(example(init(0)), 1, "challenge"), 1, "answer 280")
    back2 = restore(snapshot(with_dough))
    snapshot(m2) == "ch1 1 1 125 0 3 0 0 1 1" and
        back.ch_active and
        back.ch_round == 1 and
        back.ch_score == 125 and
        back.ch_hinted and
        snapshot(back) == snapshot(m2) and
        snapshot(with_dough) == "dough 500 350 100 100 1000;ch1 1 1 150 0 3 0 0 0 1" and
        back2.flour == 500 and
        back2.ch_score == 150 and
        snapshot(back2) == snapshot(with_dough) and
        snapshot(example(init(0))) == "dough 500 350 100 100 1000" and
        snapshot(init(0)) == "" and
        !restore("dough 500 350 100 100 1000").ch_active
}

## Arcade oracle: challenge commands never touch workspace history, preset
## save keeps working mid-challenge, and calculator/workspace views (undo
## included) are paused mid-round so they cannot solve the round.
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer 280")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "preset save arcade")
    m5 = update(m4, 1, "dough 400 320 80 100 800")
    m6 = update(m5, 1, "undo")
    List.len(Workspace.recent_entries(m3.workspace)) == 1 and
        m4.ok and
        List.len(Workspace.list_presets(m4.workspace)) == 1 and
        !m5.ok and
        m5.ch_active and
        m5.ch_score == 125 and
        m5.flour == 500 and
        !m6.ok and
        m6.ch_active and
        m6.flour == 500 and
        snapshot(m6) == "dough 500 350 100 100 1000;ch1 1 1 125 0 3 0 0 1 1"
}

## Regression (second pass): capitalised button labels and typed commands
## work verbatim; extra arguments, unknown words and empty input refuse
## with feedback and leave the round untouched.
expect {
    m1 = update(init(0), 1, "Challenge")
    m2 = update(m1, 1, "ANSWER 280")
    extra = update(m2, 1, "hint please")
    unknown = update(m2, 1, "banana")
    empty = update(m2, 1, "")
    m1.ok and
        m2.ok and
        m2.ch_score == 150 and
        !extra.ok and
        !extra.ch_hinted and
        extra.ch_score == 150 and
        Str.contains(extra.message, "Usage: hint") and
        !unknown.ok and
        unknown.ch_round == 1 and
        unknown.ch_score == 150 and
        Str.contains(unknown.message, "Unknown command 'banana'") and
        Str.contains(unknown.message, "Round 2/5") and
        !empty.ok and
        empty.ch_round == 1 and
        !update(m2, 1, "challenge 2").ok and
        !update(m2, 1, "next now").ok and
        !update(init(0), 1, "reset now").ok and
        update(init(0), 1, "Help").ok and
        update(init(0), 1, "Example").flour == 500
}

## Regression: reset mid-challenge restarts the same set on the next
## variant, keeping banked score, dough and workspace; idle reset stays
## the legacy full clear.
expect {
    m1 = update(update(example(init(0)), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "Reset")
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "answer 280")
    w3 = update(w2, 1, "answer 350")
    w4 = update(w3, 1, "answer 460")
    w5 = update(w4, 1, "answer 282")
    w6 = update(w5, 1, "answer 580")
    w7 = update(w6, 1, "next")
    w8 = update(update(w7, 1, "answer 350"), 1, "reset")
    m2.ok and
        m2.ch_active and
        m2.ch_set == 1 and
        m2.ch_round == 0 and
        m2.ch_score == 0 and
        m2.ch_lives == 3 and
        m2.flour == 500 and
        snapshot(m2) == "dough 500 350 100 100 1000;ch1 1 0 0 0 3 0 0 0 0 1 0" and
        m2.ch_variant == 1 and
        Str.contains(m2.message, "target hydration 73%") and
        w8.ch_variant == 1 and
        w8.ch_set == 2 and
        w8.ch_banked == 750 and
        w8.ch_round == 0 and
        snapshot(update(example(init(0)), 1, "reset")) == ""
}

## Regression: pressing Challenge mid-round or after a win no longer
## silently discards the round or the unbanked score.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    mid = update(m1, 1, "challenge")
    w2 = update(m1, 1, "answer 350")
    w3 = update(w2, 1, "answer 460")
    w4 = update(w3, 1, "answer 282")
    w5 = update(w4, 1, "answer 580")
    after = update(w5, 1, "challenge")
    banked = update(after, 1, "next")
    !mid.ok and
        mid.ch_round == 1 and
        mid.ch_score == 150 and
        !after.ok and
        after.ch_done and
        after.ch_score == 750 and
        after.ch_banked == 0 and
        banked.ch_banked == 750 and
        banked.ch_set == 2
}

## Regression: a hint at 0 points goes on debt (never free) and the next
## award pays it; a hinted exact answer earns no exact bonus
## (150 - 25 hint + 100 = 225).
expect {
    m0 = update(init(0), 1, "challenge")
    free = update(m0, 1, "hint")
    m1 = update(m0, 1, "answer 280")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "answer 350")
    free.ok and
        free.ch_hinted and
        free.ch_score == 0 and
        free.ch_debt == 25 and
        Str.contains(free.message, "25 on debt") and
        update(free, 1, "answer 280").ch_score == 75 and
        update(free, 1, "answer 280").ch_debt == 0 and
        m3.ok and
        m3.ch_score == 225 and
        Str.contains(m3.message, "+100 points") and
        !Str.contains(m3.message, "exact +50")
}

## Regression: dough/example cannot be used as an oracle mid-round, but
## the calculator works again once the set is over.
expect {
    m1 = update(init(0), 1, "challenge")
    calc = update(m1, 1, "dough 400 280 0 100 680")
    ex = update(m1, 1, "example")
    l2 = update(m1, 1, "answer 999")
    l3 = update(l2, 1, "answer 999")
    l4 = update(l3, 1, "answer 999")
    after = update(l4, 1, "dough 400 280 0 100 680")
    !calc.ok and
        calc.flour == 0 and
        calc.ch_round == 0 and
        Str.contains(calc.message, "Calculator is paused") and
        !ex.ok and
        ex.flour == 0 and
        l4.ch_done and
        after.ok and
        after.flour == 400 and
        after.ch_done
}

## Regression: escalation is monotonic (set 4 no longer cycles back to
## set 1) and caps at +500 g flour (set 6 and beyond).
expect {
    s4 = restore("ch1 4 0 0 2250 3 0 0 0 0")
    s6 = restore("ch1 6 0 0 3750 3 0 0 0 0")
    s9 = restore("ch1 9 0 0 6000 3 0 0 0 0")
    s4.ok and
        Str.contains(s4.message, "flour 700 g + starter 0 g") and
        update(s4, 1, "answer 490").ch_score == 150 and
        Str.contains(s6.message, "flour 900 g + starter 0 g") and
        Str.contains(s9.message, "flour 900 g + starter 0 g")
}

## Regression: forged or corrupt challenge snapshots do not restore an
## unwinnable/unlosable round or unearned score; valid ones still do.
expect {
    forged_round = restore("ch1 1 5 750 0 3 0 0 0 5")
    no_lives = restore("ch1 1 0 0 0 0 0 0 0 0")
    rich = restore("ch1 1 0 750 0 3 0 0 0 0")
    mismatch = restore("ch1 1 2 300 0 3 0 0 0 1")
    extra = restore("dough 500 350 100 100 1000;ch1 1 1 150 0 3 0 0 0 1;junk")
    bad_dough = restore("dough 0 350 100 100 1000;ch1 1 1 150 0 3 0 0 0 1")
    valid = restore("ch1 1 1 150 0 3 0 0 0 1")
    !forged_round.ch_active and
        !no_lives.ch_active and
        !rich.ch_active and
        !mismatch.ch_active and
        !extra.ch_active and
        extra.flour == 500 and
        !bad_dough.ch_active and
        bad_dough.flour == 0 and
        valid.ok and
        valid.ch_active and
        valid.ch_score == 150 and
        snapshot(valid) == "ch1 1 1 150 0 3 0 0 0 1"
}

## Regression: next after a loss banks the partial score too, and every
## arcade view line fits 78 columns in idle, play, danger and win states.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    l2 = update(m1, 1, "answer 999")
    l3 = update(l2, 1, "answer 999")
    l4 = update(l3, 1, "answer 999")
    nxt = update(l4, 1, "next")
    danger = update(update(update(init(0), 1, "challenge"), 1, "answer 999"), 1, "answer 999")
    nxt.ok and
        nxt.ch_banked == 150 and
        nxt.ch_set == 2 and
        List.all(arcade_lines(init(0)), |l| Str.count_utf8_bytes(l) <= 78) and
        List.all(arcade_lines(m1), |l| Str.count_utf8_bytes(l) <= 78) and
        List.all(arcade_lines(danger), |l| Str.count_utf8_bytes(l) <= 78) and
        List.all(arcade_lines(l4), |l| Str.count_utf8_bytes(l) <= 78)
}

## Regression (lane YQ): buttons are state-aware and every label is an exact
## typed command that works in that state; GOAL line always shows.
expect {
    play = update(init(0), 1, "challenge")
    hinted = update(play, 1, "hint")
    lost = update(update(update(play, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    buttons_line(init(0)) == "Buttons: [challenge] [example] [help] [reset]" and
        buttons_line(play) == "Buttons: [hint] [help] [reset]" and
        buttons_line(hinted) == "Buttons: [help] [reset]" and
        buttons_line(lost) == "Buttons: [next] [example] [help] [reset]" and
        Str.contains(view(play), "GOAL: clear 5 rounds") and
        Str.contains(view(play), "Buttons: [hint] [help] [reset]") and
        update(lost, 1, "next").ch_set == 2
}

## Regression: seed picks a challenge variant (seed 0 and multiples of 4 are
## the legacy table), and variant/debt survive idle snapshots and reset.
expect {
    s1 = update(init(1), 1, "challenge")
    s2 = update(init(2), 1, "challenge")
    back1 = restore(snapshot(s1))
    seeded = restore("seed1 2 25")
    reset_seeded = update(seeded, 1, "reset")
    Str.contains(s1.message, "target hydration 73%") and
        update(s1, 1, "answer 292").ch_score == 150 and
        Str.contains(s2.message, "target hydration 67%") and
        update(s2, 1, "answer 268").ch_score == 150 and
        Str.contains(update(init(4), 1, "challenge").message, "target hydration 70%") and
        snapshot(init(4)) == "" and
        snapshot(init(1)) == "seed1 1 0" and
        snapshot(s1) == "ch1 1 0 0 0 3 0 0 0 0 1 0" and
        back1.ch_variant == 1 and
        Str.contains(back1.message, "target hydration 73%") and
        snapshot(example(init(2))) == "dough 500 350 100 100 1000;seed1 2 0" and
        restore(snapshot(example(init(2)))).ch_variant == 2 and
        snapshot(reset_seeded) == "seed1 2 25" and
        update(reset_seeded, 1, "challenge").ch_debt == 25
}

## Regression: hint debt is capped at 75, survives reset (which advances the
## variant) and next, and the next award pays it first.
expect {
    h1 = update(update(init(0), 1, "challenge"), 1, "hint")
    r1 = update(h1, 1, "reset")
    h2 = update(r1, 1, "hint")
    r2 = update(h2, 1, "reset")
    h3 = update(r2, 1, "hint")
    r3 = update(h3, 1, "reset")
    capped = update(r3, 1, "hint")
    paid = update(r3, 1, "answer 304")
    lost = update(update(update(h1, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    nxt = update(lost, 1, "next")
    h1.ch_debt == 25 and
        r1.ch_variant == 1 and
        r1.ch_debt == 25 and
        r1.ch_score == 0 and
        h2.ch_debt == 50 and
        h3.ch_debt == 75 and
        r3.ch_variant == 3 and
        !capped.ok and
        capped.ch_debt == 75 and
        !capped.ch_hinted and
        paid.ok and
        paid.ch_score == 75 and
        paid.ch_debt == 0 and
        snapshot(r3) == "ch1 1 0 0 0 3 0 0 0 0 3 75" and
        restore(snapshot(r3)).ch_debt == 75 and
        lost.ch_debt == 25 and
        nxt.ch_set == 2 and
        nxt.ch_debt == 25 and
        nxt.ch_banked == 0 and
        List.all(arcade_lines(r3), |l| Str.count_utf8_bytes(l) <= 78)
}

## Regression: while a round is live, help is masked and calculator/workspace
## views cannot reveal a stored dough; they work again after the set.
expect {
    m0 = update(example(init(0)), 1, "preset save boule")
    m1 = update(m0, 1, "challenge")
    help_live = update(m1, 1, "help")
    lost = update(update(update(m1, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    lines(m1) == [] and
        !Str.contains(view(m1), "75.0%") and
        !Str.contains(view(m1), "350") and
        help_live.ok and
        !Str.contains(help_live.message, "350") and
        !Str.contains(help_live.message, "500") and
        !update(m1, 1, "history").ok and
        !update(m1, 1, "presets").ok and
        !update(m1, 1, "compare").ok and
        !update(m1, 1, "export csv").ok and
        !update(m1, 1, "undo").ok and
        !update(m1, 1, "pin a").ok and
        !update(m1, 1, "preset load boule").ok and
        snapshot(update(m1, 1, "history")) == snapshot(m1) and
        snapshot(update(m1, 1, "preset load boule")) == snapshot(m1) and
        !Str.contains(update(m1, 1, "answer").message, "280") and
        !Str.contains(update(m1, 1, "").message, "350") and
        update(lost, 1, "history").ok and
        update(lost, 1, "example").flour == 500
}

## Regression: every grade S-F is reachable; a hinted, inexact win scores
## 400 (grade C) and grade boundaries are exact.
expect {
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "answer 284")
    w3 = update(update(w2, 1, "hint"), 1, "answer 354")
    w4 = update(update(w3, 1, "hint"), 1, "answer 464")
    w5 = update(update(w4, 1, "hint"), 1, "answer 286")
    w6 = update(update(w5, 1, "hint"), 1, "answer 584")
    ch_grade(750) == "S" and
        ch_grade(699) == "A" and
        ch_grade(599) == "B" and
        ch_grade(499) == "C" and
        ch_grade(399) == "D" and
        ch_grade(299) == "E" and
        ch_grade(149) == "F" and
        w6.ch_won and
        w6.ch_score == 400 and
        Str.contains(w6.message, "Grade: C")
}

## Regression: losing at 0, 150 and 300 points grades F, E and D.
expect {
    f1 = update(init(0), 1, "challenge")
    f4 = update(update(update(f1, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    e1 = update(f1, 1, "answer 280")
    e4 = update(update(update(e1, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    d1 = update(e1, 1, "answer 350")
    d4 = update(update(update(d1, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    f4.ch_done and
        f4.ch_score == 0 and
        Str.contains(f4.message, "Grade: F") and
        e4.ch_score == 150 and
        Str.contains(e4.message, "Grade: E") and
        d4.ch_score == 300 and
        Str.contains(d4.message, "Grade: D")
}

## Regression: junk arguments to calculator/workspace commands refuse with
## a notice and change nothing (mode included).
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "presets")
    m2 = update(m0, 1, "dough 400 320 80 100 800")
    junk_dough = update(m1, 1, "dough 1 2")
    !junk_dough.ok and
        junk_dough.mode == Presets and
        lines(junk_dough) == lines(m1) and
        !update(m2, 1, "undo extra").ok and
        snapshot(update(m2, 1, "undo extra")) == snapshot(m2) and
        !update(m0, 1, "history junk").ok and
        !update(m0, 1, "export junk").ok and
        !update(m0, 1, "pin c").ok and
        !update(m0, 1, "preset save").ok and
        !update(m0, 1, "presets extra").ok and
        !update(m0, 1, "compare extra").ok and
        snapshot(update(m0, 1, "history junk")) == snapshot(m0)
}

## Regression: forged variant/debt/banked/score snapshot fields do not
## restore; reachable debt and banked states still do.
expect {
    valid_debt = restore("ch1 1 0 0 0 3 0 0 1 0 0 25")
    valid_banked = restore("ch1 2 0 0 750 3 0 0 0 0")
    !restore("ch1 1 1 150 750 3 0 0 0 1").ch_active and
        !restore("ch1 2 0 0 740 3 0 0 0 0").ch_active and
        !restore("ch1 1 1 149 0 3 0 0 0 1").ch_active and
        !restore("ch1 1 1 150 0 3 0 0 1 1").ch_active and
        !restore("ch1 1 0 0 0 3 0 0 0 0 4 0").ch_active and
        !restore("ch1 1 0 0 0 3 0 0 0 0 0 100").ch_active and
        !restore("ch1 1 1 0 0 3 0 0 0 1 0 25").ch_active and
        !restore("seed1 4 0").ok and
        !restore("seed1 1 30").ok and
        valid_debt.ok and
        valid_debt.ch_debt == 25 and
        valid_debt.ch_hinted and
        snapshot(valid_debt) == "ch1 1 0 0 0 3 0 0 1 0 0 25" and
        valid_banked.ok and
        valid_banked.ch_banked == 750
}
