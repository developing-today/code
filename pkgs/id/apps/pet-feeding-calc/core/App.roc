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
    { id: "answer", action: "answer", label: "Answer" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(display_lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    format_ascii_lines(raw_lines, 78)
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use feed for a daily food amount or dose for a weight-based dose. ${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match dispatch_game(model, words) {
    Handled(next) => next
    NotGame => match apply_workspace(clear_game(model), words) {
        Handled(next) => next
        NotWorkspace => apply(clear_game(model), words)
    }
}
## Game commands first; calculator/workspace paused mid-job, and using
## them after a win/loss clears the campaign (lane UA).
dispatch_game : Model, List(Str) -> [Handled(Model), NotGame]
dispatch_game = |model, words| match Commands.arg(words, 0) {
    "play" => Handled(handle_next(model, words))
    "start" => Handled(handle_next(model, words))
    "begin" => Handled(handle_next(model, words))
    "next" => Handled(handle_next(model, words))
    "again" => Handled(handle_next(model, words))
    "answer" => Handled(handle_answer(model, words))
    "guess" => Handled(handle_answer(model, words))
    "submit" => Handled(handle_answer(model, words))
    "enter" => Handled(handle_answer(model, ["answer"]))
    "go" => Handled(handle_answer(model, ["answer"]))
    "hint" => Handled(handle_hint(model, words))
    "clue" => Handled(handle_hint(model, words))
    "+" => Handled(adjust_pick(model, Bool.True))
    "up" => Handled(adjust_pick(model, Bool.True))
    "right" => Handled(adjust_pick(model, Bool.True))
    "more" => Handled(adjust_pick(model, Bool.True))
    "w" => Handled(adjust_pick(model, Bool.True))
    "d" => Handled(adjust_pick(model, Bool.True))
    "-" => Handled(adjust_pick(model, Bool.False))
    "down" => Handled(adjust_pick(model, Bool.False))
    "left" => Handled(adjust_pick(model, Bool.False))
    "less" => Handled(adjust_pick(model, Bool.False))
    "s" => Handled(adjust_pick(model, Bool.False))
    "a" => Handled(adjust_pick(model, Bool.False))
    "score" => Handled({ ..model, ok: Bool.True, message: score_text(model) })
    "quit" => Handled(quit_game(model))
    "stop" => Handled(quit_game(model))
    "undo" => if model.game_status != 0 {
        if model.has_prev and List.len(words) == 1 { Handled(game_undo(model)) } else { Handled({ ..model, ok: Bool.False, message: "Nothing to undo." }) }
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled({ ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." })
    } else {
        NotGame
    }
}


Model : {
    words : List(Str),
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

title = "Pet Feeding & Dose Calculator"
app_id = "pet-feeding-calc"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter feed 10 350 2 for a daily food amount, or dose 10 5 for a weight-based dose. Confirm any dose with your vet."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| apply(clear_game(model), ["feed", "10", "350", "2"])

record_calc : Model, List(Str), Str -> Model
record_calc = |model, words, message| {
    base = {
        words,
        ok: Bool.True,
        message,
        workspace: model.workspace,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 0,
        prev_tries: 0,
        prev_pick: 1,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        has_prev: Bool.False,
    }
    input = legacy_snapshot(base)
    summary = calc_summary(base)
    committed = Workspace.commit(model.workspace, { input, summary })
    next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
    { ..base, workspace: next_ws }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) == "feed" {
        apply_feed(model, words)
    } else if Commands.arg(words, 0) == "dose" {
        apply_dose(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try feed 10 350 2 or dose 10 5." }
    }
}

## Weights are tenths of a kilogram (Portions, one decimal place) and the
## feeding rule is whole percent points of body weight. The energy
## allowance is 10 kcal per kg per percent point, so the fixture 2% rule
## allows 20 kcal/kg: a 10 kg pet is allowed 200 kcal a day. Food grams
## are exact integer arithmetic: grams = allowance * 100 / density,
## rounded once at display.
apply_feed : Model, List(Str) -> Model
apply_feed = |model, words| {
    weight = Portions.amount(Commands.arg(words, 1), 1)
    density = Portions.amount(Commands.arg(words, 2), 0)
    percent = Portions.amount(Commands.arg(words, 3), 0)
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter feed, then weight in kg, food kcal per 100 g and the body-weight percent rule." }
    } else if weight == Portions.invalid or weight < 1 or weight > 2000 {
        { ..model, ok: Bool.False, message: "Enter a pet weight above 0 and at most 200 kg, with up to one decimal place." }
    } else if density == Portions.invalid or density < 1 or density > 1000 {
        { ..model, ok: Bool.False, message: "Enter a food energy density from 1 to 1000 kcal per 100 g." }
    } else if percent == Portions.invalid or percent < 1 or percent > 10 {
        { ..model, ok: Bool.False, message: "Enter a feeding rule from 1 to 10 percent of body weight." }
    } else {
        record_calc(model, words, "Daily food amount computed. Confirm any dose with your vet.")
    }
}

## Doses are milligrams per kilogram times kilograms; the product is
## computed in hundredths of a milligram so it stays exact, then shown
## to one decimal place.
apply_dose : Model, List(Str) -> Model
apply_dose = |model, words| {
    weight = Portions.amount(Commands.arg(words, 1), 1)
    rate = Portions.amount(Commands.arg(words, 2), 1)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter dose, then weight in kg and the dose rate in mg per kg." }
    } else if weight == Portions.invalid or weight < 1 or weight > 2000 {
        { ..model, ok: Bool.False, message: "Enter a pet weight above 0 and at most 200 kg, with up to one decimal place." }
    } else if rate == Portions.invalid or rate < 1 or rate > 1000 {
        { ..model, ok: Bool.False, message: "Enter a dose rate above 0 and at most 100 mg per kg, with up to one decimal place." }
    } else {
        record_calc(model, words, "Dose computed. Confirm any dose with your vet before giving it.")
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "feed" {
        feed_lines(model.words)
    } else {
        dose_lines(model.words)
    }
}

feed_lines : List(Str) -> List(Str)
feed_lines = |words| {
    weight = Portions.amount(Commands.arg(words, 1), 1)
    density = Portions.amount(Commands.arg(words, 2), 0)
    percent = Portions.amount(Commands.arg(words, 3), 0)
    allowance = weight * percent
    grams = (allowance * 100 + density / 2) / density
    [
        "Daily energy allowance: ${allowance.to_str()} kcal (${decimal1(weight)} kg at ${percent.to_str()} percent of body weight)",
        "Food energy density: ${density.to_str()} kcal per 100 g",
        "Food amount: ${grams.to_str()} g per day",
        "Confirm the amount with your vet if your pet's condition changes.",
    ]
}

dose_lines : List(Str) -> List(Str)
dose_lines = |words| {
    weight = Portions.amount(Commands.arg(words, 1), 1)
    rate = Portions.amount(Commands.arg(words, 2), 1)
    total_hundredths = weight * rate
    total_tenths = (total_hundredths + 5) / 10
    [
        "Dose rate: ${decimal1(rate)} mg per kg",
        "Pet weight: ${decimal1(weight)} kg",
        "Total dose: ${decimal1(total_tenths)} mg",
        "Confirm any dose with your vet before giving it.",
    ]
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

calc_label : Model -> Str
calc_label = |m| {
    if List.is_empty(m.words) {
        ""
    } else if Commands.arg(m.words, 0) == "feed" {
        weight = Portions.amount(Commands.arg(m.words, 1), 1)
        density = Portions.amount(Commands.arg(m.words, 2), 0)
        percent = Portions.amount(Commands.arg(m.words, 3), 0)
        "feed ${decimal1(weight)}kg ${density.to_str()}kcal ${percent.to_str()}%"
    } else {
        weight = Portions.amount(Commands.arg(m.words, 1), 1)
        rate = Portions.amount(Commands.arg(m.words, 2), 1)
        "dose ${decimal1(weight)}kg ${decimal1(rate)}mg/kg"
    }
}

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| Str.join_with(m.words, " ")

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({
            words: [],
            message: help,
            ok: Bool.True,
            workspace: model.workspace,
            game_level: 0,
            game_score: 0,
            game_lives: 3,
            game_tries: 3,
            game_pick: 1,
            game_hints: 0,
            game_streak: 0,
            game_status: 0,
            prev_level: 0,
            prev_score: 0,
            prev_lives: 0,
            prev_tries: 0,
            prev_pick: 1,
            prev_hints: 0,
            prev_streak: 0,
            prev_status: 0,
            has_prev: Bool.False,
        })
    } else {
        words = Str.split_on(text, " ")
        cmd = Commands.arg(words, 0)
        if cmd == "feed" and List.len(words) == 4 {
            weight = Portions.amount(Commands.arg(words, 1), 1)
            density = Portions.amount(Commands.arg(words, 2), 0)
            percent = Portions.amount(Commands.arg(words, 3), 0)
            if weight == Portions.invalid or weight < 1 or weight > 2000 or density == Portions.invalid or density < 1 or density > 1000 or percent == Portions.invalid or percent < 1 or percent > 10 {
                Err(BadState)
            } else {
                Ok({
                words,
                ok: Bool.True,
                message: "Daily food amount computed. Confirm any dose with your vet.",
                workspace: model.workspace,
                game_level: 0,
                game_score: 0,
                game_lives: 3,
                game_tries: 3,
                game_pick: 1,
                game_hints: 0,
                game_streak: 0,
                game_status: 0,
                prev_level: 0,
                prev_score: 0,
                prev_lives: 0,
                prev_tries: 0,
                prev_pick: 1,
                prev_hints: 0,
                prev_streak: 0,
                prev_status: 0,
                has_prev: Bool.False,
            })
            }
        } else if cmd == "dose" and List.len(words) == 3 {
            weight = Portions.amount(Commands.arg(words, 1), 1)
            rate = Portions.amount(Commands.arg(words, 2), 1)
            if weight == Portions.invalid or weight < 1 or weight > 2000 or rate == Portions.invalid or rate < 1 or rate > 1000 {
                Err(BadState)
            } else {
                Ok({
                words,
                ok: Bool.True,
                message: "Dose computed. Confirm any dose with your vet before giving it.",
                workspace: model.workspace,
                game_level: 0,
                game_score: 0,
                game_lives: 3,
                game_tries: 3,
                game_pick: 1,
                game_hints: 0,
                game_streak: 0,
                game_status: 0,
                prev_level: 0,
                prev_score: 0,
                prev_lives: 0,
                prev_tries: 0,
                prev_pick: 1,
                prev_hints: 0,
                prev_streak: 0,
                prev_status: 0,
                has_prev: Bool.False,
            })
            }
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

snapshot_base : Model -> Str
snapshot_base = |m| {
    legacy = legacy_snapshot(m)
    if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore_base : Str -> Model
restore_base = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "feed ") or Str.starts_with(text, "dose ") {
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


## --- Challenge campaign (lane UA, tranche CX) --------------------------
## Eight escalating exact-answer jobs over the calculator's own maths:
## too low falls short, too high overshoots. Three tries per job, three
## lives per campaign, staged hints shave the award, undo takes back one
## move, next restarts after a win/loss, quit returns to the calculator.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator/workspace is
## paused mid-job so a stale result can never answer a job; using it
## after a win/loss clears the campaign. The declared button row and
## Panel actions drive the same commands as the text box / terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: 10 kg pet, food 350 kcal/100g, 2% rule. Grams per day?" } else if level == 2 { "Job 2: 5 kg pet, food 400 kcal/100g, 3% rule. Grams per day?" } else if level == 3 { "Job 3: 4.5 kg pet, food 300 kcal/100g, 2% rule. Grams per day?" } else if level == 4 { "Job 4: 20 kg pet, food 320 kcal/100g, 2% rule. Grams per day?" } else if level == 5 { "Job 5: 7.5 kg pet, food 380 kcal/100g, 3% rule. Grams per day?" } else if level == 6 { "Job 6: 12 kg pet, food 280 kcal/100g, 4% rule. Grams per day?" } else if level == 7 { "Job 7: 3 kg pet, food 450 kcal/100g, 5% rule. Grams per day?" } else if level == 8 { "Job 8: 25 kg pet, food 300 kcal/100g, 3% rule. Grams per day?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 57 } else if level == 2 { 38 } else if level == 3 { 30 } else if level == 4 { 125 } else if level == 5 { 59 } else if level == 6 { 171 } else if level == 7 { 33 } else if level == 8 { 250 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "g" } else if level == 2 { "g" } else if level == 3 { "g" } else if level == 4 { "g" } else if level == 5 { "g" } else if level == 6 { "g" } else if level == 7 { "g" } else if level == 8 { "g" } else { "" }

job_step : U64 -> U64
job_step = |level| if level == 1 { 1 } else if level == 2 { 1 } else if level == 3 { 1 } else if level == 4 { 1 } else if level == 5 { 1 } else if level == 6 { 1 } else if level == 7 { 1 } else if level == 8 { 1 } else { 1 }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Allowance is 10 kcal per kg per percent point." } else if level == 2 { "Allowance is 10 kcal per kg per percent point." } else if level == 3 { "Allowance is 10 kcal per kg per percent point." } else if level == 4 { "Allowance is 10 kcal per kg per percent point." } else if level == 5 { "Allowance is 10 kcal per kg per percent point." } else if level == 6 { "Allowance is 10 kcal per kg per percent point." } else if level == 7 { "Allowance is 10 kcal per kg per percent point." } else if level == 8 { "Allowance is 10 kcal per kg per percent point." } else { "" }
} else if which == 2 {
    if level == 1 { "10 kg at 2% allows 200 kcal a day." } else if level == 2 { "5 kg at 3% allows 150 kcal a day." } else if level == 3 { "4.5 kg at 2% allows 90 kcal a day." } else if level == 4 { "20 kg at 2% allows 400 kcal a day." } else if level == 5 { "7.5 kg at 3% allows 225 kcal a day." } else if level == 6 { "12 kg at 4% allows 480 kcal a day." } else if level == 7 { "3 kg at 5% allows 150 kcal a day." } else if level == 8 { "25 kg at 3% allows 750 kcal a day." } else { "" }
} else {
    if level == 1 { "Grams = allowance x 100 / 350, rounded." } else if level == 2 { "Grams = allowance x 100 / 400, rounded." } else if level == 3 { "Grams = allowance x 100 / 300, rounded." } else if level == 4 { "Grams = allowance x 100 / 320, rounded." } else if level == 5 { "Grams = allowance x 100 / 380, rounded." } else if level == 6 { "Grams = allowance x 100 / 280, rounded." } else if level == 7 { "Grams = allowance x 100 / 450, rounded." } else if level == 8 { "Grams = allowance x 100 / 300, rounded." } else { "" }
}

grade_for : U64 -> Str
grade_for = |score| if score >= 1700 { "S" } else if score >= 1400 { "A" } else if score >= 1000 { "B" } else { "C" }

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score)}). Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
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

clear_game : Model -> Model
clear_game = |m| { ..m,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        step = job_step(model.game_level)
        pick = if up { model.game_pick + step } else if model.game_pick > step { model.game_pick - step } else { 1 }
        if pick == model.game_pick or pick > 99999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999." }
        } else {
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_for(score)})! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score)}).",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 feeding jobs - exact grams per day, no shortage, no waste.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## Calculator rows untouched while idle (records stay exact); game rows
## plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row)
}

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status and the
## one-step undo state, so host saves restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str) -> Bool
game_valid = |words| {
    level = Portions.amount(Commands.arg(words, 1), 0)
    score = Portions.amount(Commands.arg(words, 2), 0)
    lives = Portions.amount(Commands.arg(words, 3), 0)
    tries = Portions.amount(Commands.arg(words, 4), 0)
    pick = Portions.amount(Commands.arg(words, 5), 0)
    hints = Portions.amount(Commands.arg(words, 6), 0)
    streak = Portions.amount(Commands.arg(words, 7), 0)
    status = Portions.amount(Commands.arg(words, 8), 0)
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 99999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    restored = { ..m,
        game_level: Portions.amount(Commands.arg(words, 1), 0),
        game_score: Portions.amount(Commands.arg(words, 2), 0),
        game_lives: Portions.amount(Commands.arg(words, 3), 0),
        game_tries: Portions.amount(Commands.arg(words, 4), 0),
        game_pick: Portions.amount(Commands.arg(words, 5), 0),
        game_hints: Portions.amount(Commands.arg(words, 6), 0),
        game_streak: Portions.amount(Commands.arg(words, 7), 0),
        game_status: Portions.amount(Commands.arg(words, 8), 0),
        prev_level: Portions.amount(Commands.arg(words, 9), 0),
        prev_score: Portions.amount(Commands.arg(words, 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, 15), 0),
        prev_status: Portions.amount(Commands.arg(words, 16), 0),
        has_prev: Portions.amount(Commands.arg(words, 17), 0) == 1,
        ok: Bool.True,
    }
    { ..restored, message: score_text(restored) }
}

split_game : Str -> { base : Str, game_words : List(Str) }
split_game = |text| {
    nl_parts = Str.split_on(text, "\ngame ")
    sp_parts = Str.split_on(text, " game ")
    if List.len(nl_parts) == 2 {
        { base: Commands.arg(nl_parts, 0), game_words: Str.split_on("game ${Commands.arg(nl_parts, 1)}", " ") }
    } else if Str.starts_with(text, "game ") {
        { base: "", game_words: Str.split_on(text, " ") }
    } else if List.len(sp_parts) == 2 {
        { base: Commands.arg(sp_parts, 0), game_words: Str.split_on("game ${Commands.arg(sp_parts, 1)}", " ") }
    } else {
        { base: text, game_words: [] }
    }
}

snapshot : Model -> Str
snapshot = |model| {
    base = snapshot_base(model)
    if model.game_status == 0 {
        base
    } else if base == "" {
        game_text(model)
    } else if Str.contains(base, "\n") {
        "${base}\n${game_text(model)}"
    } else {
        "${base} ${game_text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}


## Oracles: the filed fixture (10 kg, 350 kcal/100 g, 2% rule) allows
## 10 * 2 * 10 = 200 kcal, and 200 * 100 / 350 = 57.14 rounds to 57 g.
## The dose oracles are 10 kg * 5.0 mg/kg = 50.0 mg exactly and
## 4.5 kg * 2.5 mg/kg = 11.25 mg, shown as 11.3 mg.
expect lines(example(init(0))) == ["Daily energy allowance: 200 kcal (10.0 kg at 2 percent of body weight)", "Food energy density: 350 kcal per 100 g", "Food amount: 57 g per day", "Confirm the amount with your vet if your pet's condition changes."]
expect lines(update(init(0), 1, "feed 5 400 3")) == ["Daily energy allowance: 150 kcal (5.0 kg at 3 percent of body weight)", "Food energy density: 400 kcal per 100 g", "Food amount: 38 g per day", "Confirm the amount with your vet if your pet's condition changes."]
expect lines(update(init(0), 1, "dose 10 5")) == ["Dose rate: 5.0 mg per kg", "Pet weight: 10.0 kg", "Total dose: 50.0 mg", "Confirm any dose with your vet before giving it."]
expect lines(update(init(0), 1, "dose 4.5 2.5")) == ["Dose rate: 2.5 mg per kg", "Pet weight: 4.5 kg", "Total dose: 11.3 mg", "Confirm any dose with your vet before giving it."]
expect !update(init(0), 1, "feed 0 350 2").ok
expect !update(init(0), 1, "feed 10 0 2").ok
expect !update(init(0), 1, "feed 10 350 11").ok
expect !update(init(0), 1, "dose 10 0").ok
expect !update(init(0), 1, "dose ten 5").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "dose 10 5"))) == update(init(0), 1, "dose 10 5")
expect Str.contains(records(update(init(0), 1, "feed 10 350 2")), "Food amount: 57 g per day")
expect Str.contains(view(example(init(0))), "Pet Feeding & Dose Calculator")

## Workspace oracles: presets, history ring, A/B compare, undo/redo, exports, ws1 snapshot, ASCII view.
expect snapshot(example(init(0))) == "feed 10 350 2"
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save beagle")
    m3 = update(m2, 1, "dose 4.5 2.5")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load beagle")
    m6 = update(m5, 1, "preset del beagle")
    m2.ok and m4.ok and Str.contains(m4.message, "beagle") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace)) and
        !update(m6, 1, "preset load beagle").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dose 10 5")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    m3 = update(h2, 1, "feed 5 400 3")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty") and m3.workspace.next_seq == 4
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "dose 10 5")
    m4 = update(m3, 1, "pin b")
    m5 = update(m4, 1, "history clear")
    cmp = update(m5, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "57 g per day") and Str.contains(cmp.message, "50.0 mg") and
        !update(init(0), 1, "compare").ok and !update(m2, 1, "compare").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dose 10 5")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2) and
        !update(u0, 1, "undo").ok and !update(r2, 1, "redo").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save beagle")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:pet-feeding-calc:preset:beagle\t") and
        !update(m2, 1, "export xml").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save beagle")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "dose 10 5")
    m5 = update(m4, 1, "pin b")
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
expect {
    restore("ws1\nbad") == init(0) and
        restore("ws1\nstate\t%ZZ\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\tfeed 0 350 2\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\t\ncaps\t32\t64\t0\nactive\t\t") == init(0) and
        restore("garbage") == init(0)
}
expect {
    m0 = init(0)
    m1 = example(m0)
    m2 = update(m1, 1, "help")
    m3 = update(m1, 1, "preset save beagle")
    m4 = update(m3, 1, "export md")
    m5 = update(m3, 1, "export json")
    m6 = update(m3, 1, "pin a")
    m7 = update(m6, 1, "dose 4.5 2.5")
    m8 = update(m7, 1, "pin b")
    m9 = update(m8, 1, "compare")
    List.all([m0, m1, m2, m4, m5, m9], |m| is_ascii_78(stdio_view(m)))
}
expect {
    esc_text = Str.from_utf8_lossy([27, 91, 51, 49, 109, 104, 105, 195, 169])
    clean = sanitize_ascii(esc_text)
    !List.contains(Str.to_utf8(clean), 27) and List.all(Str.to_utf8(clean), |b| b >= 32 and b <= 126)
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 57"), 1, "answer 38"), 1, "answer 30"), 1, "answer 125"), 1, "answer 59"), 1, "answer 171"), 1, "answer 33"), 1, "answer 250")
    won.game_status == 2 and won.game_level == 8 and won.game_score > 0
        and Str.contains(view(won), "YOU WIN")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and Str.contains(view(m1), "[Answer]")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0
        and !update(m1, 1, "feed 10 350 2").ok
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
}
