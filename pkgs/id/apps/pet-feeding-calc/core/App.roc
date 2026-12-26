import kit.Campaign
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
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", panel_actions(model))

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

## Every rejection is a free, explanatory NOTICE: state is returned
## unchanged apart from ok/message, so a rejected command never costs
## a try, a life, points, a hint, an undo, or the campaign itself.
reject : Model, Str -> Model
reject = |model, msg| { ..model, ok: Bool.False, message: "NOTICE: ${msg}" }

## Canonicalise typed input so button labels work typed exactly (any
## case, optionally bracketed) in the text box and the terminal alike:
## the first two tokens are lowercased (command and subcommand, so
## "Challenge", "CHALLENGE", "[challenge]", "preset SAVE x" and
## "pin A" all work), tabs become spaces, and later tokens keep their
## case (preset names stay as typed).
canonical_input : Str -> Str
canonical_input = |raw| {
    folded = List.fold(Str.to_utf8(raw), { out: [], tok: 0, in_tok: Bool.False }, |st, b| {
        if b == 32 or b == 9 {
            if st.in_tok {
                { out: List.append(st.out, 32), tok: st.tok + 1, in_tok: Bool.False }
            } else {
                st
            }
        } else if st.tok == 0 and (b == 91 or b == 93) {
            st
        } else {
            lowered = if st.tok < 2 and b >= 65 and b <= 90 { b + 32 } else { b }
            { out: List.append(st.out, lowered), tok: st.tok, in_tok: Bool.True }
        }
    })
    Str.from_utf8_lossy(folded.out)
}

## reset/example/help are intercepted before the kit dispatcher so a
## mid-job example cannot wipe or oracle the campaign, help is
## state-aware, and reset restarts preserving setup (workspace, seed,
## and - during/after a campaign - the set and banked score) instead
## of wiping everything back to a bare init.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    canon = canonical_input(raw)
    words = List.keep_if(Str.split_on(canon, " "), |w| w != "")
    cmd = Commands.arg(words, 0)
    if Str.count_utf8_bytes(raw) > 400 {
        reject(model, "That command is over 400 characters. Type help for the short commands. Nothing changed.")
    } else if List.is_empty(words) {
        reject(model, "Empty command. Type challenge to play, feed 7 300 2 or dose 10 5 to calculate, or help. Nothing changed.")
    } else if cmd == "reset" or cmd == "restart" {
        handle_reset(model, words)
    } else if cmd == "example" or cmd == "demo" {
        if List.len(words) != 1 {
            reject(model, "Type example on its own. Nothing changed.")
        } else if model.game_status == 1 {
            reject(model, "Example is locked during job ${model.game_level.to_str()}/8 and the calculator is masked, so it cannot answer the job. Answer, hint, undo, or quit first. Nothing changed.")
        } else {
            example(model)
        }
    } else if cmd == "help" or cmd == "rules" or cmd == "goal" {
        if List.len(words) != 1 {
            reject(model, "Type help on its own. Nothing changed.")
        } else {
            { ..model, ok: Bool.True, message: help_text(model) }
        }
    } else {
        Commands.dispatch(model, canon, 400, "Use feed for a daily food amount or dose for a weight-based dose. ${help} ${workspace_help}", { reset: init, example, apply: run_words })
    }
}

help_text : Model -> Str
help_text = |m| if m.game_status == 1 {
    "${goal_line} ${buttons_row(m)} Answer the exact whole grams (answer <n>, a bare number, or + / - / +10 / -10 then answer). A miss costs 10 points and a try; hint costs 15 award points (max 3 per job); undo costs 25 points (max 3 per set). The calculator, example and workspace are locked and masked until you quit, win, or lose."
} else {
    "${help} ${workspace_help} ${goal_line} ${buttons_row(m)}"
}

handle_reset : Model, List(Str) -> Model
handle_reset = |model, words| {
    if List.len(words) != 1 {
        reject(model, "Type reset on its own. Nothing changed.")
    } else if model.game_status != 0 {
        started = start_campaign(model, model.game_set, model.game_banked)
        { ..started, message: "Restarted set ${(model.game_set + 1).to_str()} from the banked score ${model.game_banked.to_str()}; workspace and seed kept. ${started.message}" }
    } else {
        cleared = clear_game(model)
        { ..cleared, words: [], ok: Bool.True, message: "Reset: calculator cleared; workspace presets/history and seed kept. Type challenge to play, or feed/dose to calculate." }
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| match dispatch_game(model, words) {
    Handled(next) => next
    NotGame => {
        cleared = clear_game(model)
        result = match apply_workspace(cleared, words) {
            Handled(next) => next
            NotWorkspace => apply(cleared, words)
        }
        if result.ok {
            result
        } else if Str.starts_with(result.message, "NOTICE:") {
            { ..model, ok: Bool.False, message: result.message }
        } else {
            { ..model, ok: Bool.False, message: "NOTICE: ${result.message} Nothing changed." }
        }
    }
}
## Game commands first; calculator/workspace paused mid-job, and using
## them after a win/loss clears the campaign (lane UA).
dispatch_game : Model, List(Str) -> [Handled(Model), NotGame]
dispatch_game = |model, words| match Commands.arg(words, 0) {
    "challenge" => Handled(handle_start(model, words))
    "play" => Handled(handle_start(model, words))
    "start" => Handled(handle_start(model, words))
    "begin" => Handled(handle_start(model, words))
    "next" => Handled(handle_next(model, words))
    "again" => Handled(handle_next(model, words))
    "retry" => Handled(handle_next(model, words))
    "answer" => Handled(handle_answer(model, words))
    "guess" => Handled(handle_answer(model, words))
    "submit" => Handled(handle_answer(model, words))
    "enter" => Handled(handle_answer(model, words))
    "go" => Handled(handle_answer(model, words))
    "hint" => Handled(handle_hint(model, words))
    "clue" => Handled(handle_hint(model, words))
    "+" => Handled(handle_adjust(model, words, Bool.True, 1))
    "up" => Handled(handle_adjust(model, words, Bool.True, 1))
    "right" => Handled(handle_adjust(model, words, Bool.True, 1))
    "more" => Handled(handle_adjust(model, words, Bool.True, 1))
    "w" => Handled(handle_adjust(model, words, Bool.True, 1))
    "d" => Handled(handle_adjust(model, words, Bool.True, 1))
    "+10" => Handled(handle_adjust(model, words, Bool.True, 10))
    "up10" => Handled(handle_adjust(model, words, Bool.True, 10))
    "more10" => Handled(handle_adjust(model, words, Bool.True, 10))
    "-" => Handled(handle_adjust(model, words, Bool.False, 1))
    "down" => Handled(handle_adjust(model, words, Bool.False, 1))
    "left" => Handled(handle_adjust(model, words, Bool.False, 1))
    "less" => Handled(handle_adjust(model, words, Bool.False, 1))
    "s" => Handled(handle_adjust(model, words, Bool.False, 1))
    "a" => Handled(handle_adjust(model, words, Bool.False, 1))
    "-10" => Handled(handle_adjust(model, words, Bool.False, 10))
    "down10" => Handled(handle_adjust(model, words, Bool.False, 10))
    "less10" => Handled(handle_adjust(model, words, Bool.False, 10))
    "score" => Handled(handle_score(model, words))
    "quit" => Handled(handle_quit(model, words))
    "off" => Handled(handle_quit(model, words))
    "stop" => Handled(handle_quit(model, words))
    "undo" => if model.game_status != 0 {
        Handled(handle_undo(model, words))
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled(reject(model, "That is locked during job ${model.game_level.to_str()}/8: the calculator, example and workspace are paused and masked so they cannot answer the job. Answer exact whole grams, hint, undo, score, or quit. Nothing changed and no try was used."))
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
    game_set : U64,
    game_banked : U64,
    game_undos : U64,
    game_seed : U64,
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
help = "Play the 8-job challenge with challenge (answer <n> or a bare number, + / - / +10 / -10 pick, hint, undo, next, quit/off; reset restarts keeping workspace and seed), or use the calculator. Enter feed 7 300 2 for a daily food amount, or dose 10 5 for a weight-based dose. Confirm any dose with your vet."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |seed| {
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
    game_set: 0,
    game_banked: 0,
    game_undos: 0,
    game_seed: seed % 5,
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
## The example deliberately uses inputs that are no job in any set or
## seed variant, so it can never leak a job answer.
example = |model| apply(clear_game(model), ["feed", "7", "300", "2"])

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
        game_set: 0,
        game_banked: 0,
        game_undos: 0,
        game_seed: model.game_seed,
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
        reject(model, "Unknown command. Try feed 7 300 2, dose 10 5, or challenge; after a win or loss type next for the next set. Nothing changed.")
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
        reject(model, "Enter feed, then weight in kg, food kcal per 100 g and the body-weight percent rule, for example feed 7 300 2. Nothing changed.")
    } else if weight == Portions.invalid or weight < 1 or weight > 2000 {
        reject(model, "Enter a pet weight above 0 and at most 200 kg, with up to one decimal place. Nothing changed.")
    } else if density == Portions.invalid or density < 1 or density > 1000 {
        reject(model, "Enter a food energy density from 1 to 1000 kcal per 100 g. Nothing changed.")
    } else if percent == Portions.invalid or percent < 1 or percent > 10 {
        reject(model, "Enter a feeding rule from 1 to 10 percent of body weight. Nothing changed.")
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
        reject(model, "Enter dose, then weight in kg and the dose rate in mg per kg, for example dose 10 5. Nothing changed.")
    } else if weight == Portions.invalid or weight < 1 or weight > 2000 {
        reject(model, "Enter a pet weight above 0 and at most 200 kg, with up to one decimal place. Nothing changed.")
    } else if rate == Portions.invalid or rate < 1 or rate > 1000 {
        reject(model, "Enter a dose rate above 0 and at most 100 mg per kg, with up to one decimal place. Nothing changed.")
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
            game_set: 0,
            game_banked: 0,
            game_undos: 0,
            game_seed: model.game_seed,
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
                game_set: 0,
                game_banked: 0,
                game_undos: 0,
                game_seed: model.game_seed,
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
                game_set: 0,
                game_banked: 0,
                game_undos: 0,
                game_seed: model.game_seed,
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
## lives per set, staged hints shave the award, undo takes back one
## move for 25 points (max 3 per set, so a miss/hint cannot be undone
## for free forever), next banks the score into a harder set after a
## win (retrying the same set after a loss), reset restarts the set
## from the banked score keeping workspace and seed, quit/off returns
## to the calculator. Started by challenge (aliases play/start/begin);
## answer <n> or a bare number. The host seed picks one of five job
## variants (seed 0 is the original table) so memorised answers do
## not carry across seeds. Status: 0 idle, 1 playing, 2 won, 3 lost.
## The calculator, example and workspace are locked and masked mid-job
## so they can never answer a job; using them after a win/loss clears
## the campaign, but a rejected command never does. The declared
## state-aware Buttons row and Panel actions drive the same commands
## as the text box / terminal, typed exactly in any case.

## Job inputs (weight tenths of kg, density kcal/100g, percent rule).
## Harder sets lift weight and density (capped at set 12) and raise the
## percent rule by one every four sets (capped at +2), so next never
## goes flat; the seed variant shifts weight/density a little more.
## Answers use the calculator's own feed formula, rounded once.
JobSpec : {
    weight : U64,
    density : U64,
    percent : U64,
}

job_spec : U64, U64, U64 -> JobSpec
job_spec = |level, set_no, seed| {
    base = match level {
        1 => { weight: 100, density: 350, percent: 2 }
        2 => { weight: 50, density: 400, percent: 3 }
        3 => { weight: 45, density: 300, percent: 2 }
        4 => { weight: 200, density: 320, percent: 2 }
        5 => { weight: 75, density: 380, percent: 3 }
        6 => { weight: 120, density: 280, percent: 4 }
        7 => { weight: 30, density: 450, percent: 5 }
        _ => { weight: 250, density: 300, percent: 3 }
    }
    lift = if set_no > 12 { 12 } else { set_no }
    percent_lift = if set_no / 4 > 2 { 2 } else { set_no / 4 }
    { weight: base.weight + lift * 25 + seed * 5, density: base.density + lift * 20 + seed * 10, percent: base.percent + percent_lift }
}

job_weight_str : U64 -> Str
job_weight_str = |tenths| if tenths % 10 == 0 { (tenths / 10).to_str() } else { decimal1(tenths) }

job_prompt : U64, U64, U64 -> Str
job_prompt = |level, set_no, seed| {
    spec = job_spec(level, set_no, seed)
    "Job ${level.to_str()}: ${job_weight_str(spec.weight)} kg pet, food ${spec.density.to_str()} kcal/100g, ${spec.percent.to_str()}% rule. Grams per day?"
}

job_answer : U64, U64, U64 -> U64
job_answer = |level, set_no, seed| {
    spec = job_spec(level, set_no, seed)
    allowance = spec.weight * spec.percent
    (allowance * 100 + spec.density / 2) / spec.density
}

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "g" } else if level == 2 { "g" } else if level == 3 { "g" } else if level == 4 { "g" } else if level == 5 { "g" } else if level == 6 { "g" } else if level == 7 { "g" } else if level == 8 { "g" } else { "" }

job_hint : U64, U64, U64, U64 -> Str
job_hint = |level, set_no, seed, which| {
    spec = job_spec(level, set_no, seed)
    if which == 1 {
        "Allowance is 10 kcal per kg per percent point."
    } else if which == 2 {
        "${job_weight_str(spec.weight)} kg at ${spec.percent.to_str()}% allows ${(spec.weight * spec.percent).to_str()} kcal a day."
    } else {
        "Grams = allowance x 100 / ${spec.density.to_str()}, rounded."
    }
}

grade_for : U64, U64 -> Str
grade_for = |score, banked| {
    earned = if score > banked { score - banked } else { 0 }
    if earned >= 1700 { "S" } else if earned >= 1400 { "A" } else if earned >= 1000 { "B" } else { "C" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3  Undos: ${m.game_undos.to_str()}/3  Grade pace: ${grade_for(m.game_score, m.game_banked)} (S>=1700 A>=1400 B>=1000 this set)"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}). Type next for a harder set, or reset to replay this set."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}). Type next to retry this set."
} else {
    "No game running. Type challenge to start the 8-job challenge."
}

handle_score : Model, List(Str) -> Model
handle_score = |model, words| {
    if List.len(words) != 1 {
        reject(model, "Type score on its own. Nothing changed.")
    } else if model.game_status == 0 {
        reject(model, "No game running, so no score yet. Type challenge to start the 8-job challenge. Nothing changed.")
    } else {
        { ..model, ok: Bool.True, message: score_text(model) }
    }
}

## Undo is capped (3 per set) and costed (25 points, paid from the
## restored score, which must sit above the banked floor): undoing a
## miss, a hint, or a correct answer can never be a free loop.
handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        reject(model, "Type undo on its own. Nothing changed.")
    } else if model.game_status != 1 {
        reject(model, "Undo only works during a job. After a win or loss use next for the next set or reset to replay this set. Nothing changed.")
    } else if !model.has_prev {
        reject(model, "Nothing to undo on this set yet. Nothing changed.")
    } else if model.game_undos >= 3 {
        reject(model, "Undo cap reached: 3 undos per set, and all 3 are spent. Nothing changed.")
    } else if model.prev_score < model.game_banked + 25 {
        reject(model, "Undo costs 25 points and needs a restored score above the banked ${model.game_banked.to_str()}; undoing now would restore only ${model.prev_score.to_str()}. Earn more points first. Nothing changed.")
    } else {
        game_undo(model)
    }
}

game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score - 25,
        game_undos: m.game_undos + 1,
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
    { ..back, message: "Undid the last move for 25 points (${(3 - back.game_undos).to_str()} undos left this set). ${score_text(back)}" }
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
    game_set: 0,
    game_banked: 0,
    game_undos: 0,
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

start_campaign : Model, U64, U64 -> Model
start_campaign = |model, set_no, banked| {
    started = { ..model,
        words: [],
        game_level: 1,
        game_score: banked,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 1,
        game_set: set_no,
        game_banked: banked,
        game_undos: 0,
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
    if set_no == 0 and (model.game_status == 2 or model.game_status == 3) and model.game_score > 0 {
        { ..started, message: "Fresh campaign: the previous final score ${model.game_score.to_str()} is cleared (next would have preserved it into a harder set). ${started.message}" }
    } else if set_no == 0 {
        started
    } else {
        set_label = set_no + 1
        { ..started, message: "Harder set ${set_label.to_str()} (banked score ${banked.to_str()}). ${started.message}" }
    }
}

## challenge/play/start/begin always start a fresh set 1 campaign;
## challenge off (or quit/off) leaves the game.
handle_start : Model, List(Str) -> Model
handle_start = |model, words| {
    if List.len(words) == 2 and (Commands.arg(words, 1) == "off" or Commands.arg(words, 1) == "quit") {
        quit_game(model)
    } else if List.len(words) != 1 {
        reject(model, "Type challenge on its own to start a campaign, or challenge off to leave one. Nothing changed.")
    } else if model.game_status == 1 {
        reject(model, "A campaign is already running at job ${model.game_level.to_str()}/8: answer, hint, undo, score, quit, or reset to restart this set. Nothing changed.")
    } else {
        start_campaign(model, 0, 0)
    }
}

## next after a win banks the score into a harder set; after a loss it
## retries the same set from the banked score; idle it just starts.
handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        reject(model, "Type next on its own after a win or loss. Nothing changed.")
    } else if model.game_status == 1 {
        reject(model, "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next starts a harder set after a win, or retries this set after a loss; reset restarts this set now. Nothing changed.")
    } else if model.game_status == 2 {
        start_campaign(model, model.game_set + 1, model.game_score)
    } else if model.game_status == 3 {
        start_campaign(model, model.game_set, model.game_banked)
    } else {
        start_campaign(model, 0, 0)
    }
}

handle_quit : Model, List(Str) -> Model
handle_quit = |model, words| {
    if List.len(words) != 1 {
        reject(model, "Type quit on its own to leave the campaign. Nothing changed.")
    } else {
        quit_game(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    reject(m, "No game running, so there is nothing to quit. Type challenge to start the 8-job challenge. Nothing changed.")
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

handle_adjust : Model, List(Str), Bool, U64 -> Model
handle_adjust = |model, words, up, step| {
    if List.len(words) != 1 {
        reject(model, "Type +, -, +10, or -10 on its own to move the pick. Nothing changed.")
    } else if model.game_status != 1 {
        reject(model, "No job is running, so there is no pick to move. Type challenge first, then + / - / +10 / -10 sets your pick. Nothing changed.")
    } else {
        pick = if up { model.game_pick + step } else if model.game_pick > step { model.game_pick - step } else { 1 }
        if pick == model.game_pick or pick > 99999 {
            reject(model, "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999 whole grams. Nothing changed.")
        } else {
            base = Campaign.save_prev(model)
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
        reject(model, "Type hint on its own. Nothing changed and no hint was spent.")
    } else if model.game_status != 1 {
        reject(model, "No job is running, so there is no hint to give. Type challenge first; hints belong to a running job. Nothing changed.")
    } else if model.game_hints >= 3 {
        reject(model, "Hint cap reached: all 3 hints on this job are spent, and spent hints are not repeated. Answer from the job figures, or undo for 25 points. Nothing changed.")
    } else {
        hints = model.game_hints + 1
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_set, model.game_seed, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        reject(model, "No job is running, so there is nothing to answer. Type challenge to start a job, then answer the exact whole grams. Nothing changed.")
    } else if List.len(words) > 2 {
        reject(model, "Answer one whole number from 1 to 99999: answer <n>, a bare number, or + / - / +10 / -10 then answer. That try was not used.")
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            reject(model, "That is not a whole number from 1 to 99999. Answer <n>, a bare number, or + / - / +10 / -10 then answer. That try was not used.")
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_set, model.game_seed)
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
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_for(score, model.game_banked)})! Type next for a harder set, reset to replay this set, or quit for the calculator.",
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
        score = if model.game_score >= model.game_banked + 10 { model.game_score - 10 } else { model.game_banked }
        deducted = model.game_score - score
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
                message: "${miss} -${deducted.to_str()} points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - / +10 / -10 or answer a new count.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points (grade ${grade_for(score, model.game_banked)}). Type next to retry this set, reset to restart it, or quit for the calculator.",
            }
        }
    }
}

goal_line = "GOAL: clear 8 jobs with exact grams per day. Grade marks per set: S>=1700 A>=1400 B>=1000 C<1000. DANGER: 3 misses on a job cost a life; 3 lives per set."

## Declared, state-aware Buttons row: every label works typed exactly
## (any case) in the text box and the terminal, and the Panel actions
## below carry the same labels. Buttons that cannot act right now
## (spent hints, unavailable undo) are omitted rather than dead.
buttons_row : Model -> Str
buttons_row = |m| if m.game_status == 1 {
    hint_part = if m.game_hints < 3 { " [Hint]" } else { "" }
    undo_part = if m.has_prev and m.game_undos < 3 and m.prev_score >= m.game_banked + 25 { " [Undo]" } else { "" }
    "Buttons: [Answer] [+] [-] [+10] [-10]${hint_part}${undo_part} [Score] [Quit] [Help]"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [Next] [Challenge] [Quit] [Example] [Help]"
} else {
    "Buttons: [Challenge] [Next] [Example] [Help]"
}

panel_actions : Model -> List({ id : Str, action : Str, label : Str })
panel_actions = |m| if m.game_status == 1 {
    base = [
        { id: "answer", action: "answer", label: "Answer" },
        { id: "plus", action: "+", label: "+" },
        { id: "minus", action: "-", label: "-" },
        { id: "plus10", action: "+10", label: "+10" },
        { id: "minus10", action: "-10", label: "-10" },
    ]
    with_hint = if m.game_hints < 3 {
        List.append(base, { id: "hint", action: "hint", label: "Hint" })
    } else {
        base
    }
    with_undo = if m.has_prev and m.game_undos < 3 and m.prev_score >= m.game_banked + 25 {
        List.append(with_hint, { id: "undo", action: "undo", label: "Undo" })
    } else {
        with_hint
    }
    List.concat(with_undo, [
        { id: "score", action: "score", label: "Score" },
        { id: "quit", action: "quit", label: "Quit" },
        { id: "help", action: "help", label: "Help" },
    ])
} else if m.game_status == 2 or m.game_status == 3 {
    [
        { id: "next", action: "next", label: "Next" },
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "quit", action: "quit", label: "Quit" },
        { id: "example", action: "example", label: "Example" },
        { id: "help", action: "help", label: "Help" },
    ]
} else {
    [
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "next", action: "next", label: "Next" },
        { id: "example", action: "example", label: "Example" },
        { id: "help", action: "help", label: "Help" },
    ]
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        set_part = if m.game_set == 0 { "" } else { " (set ${(m.game_set + 1).to_str()})" }
        head = [
            goal_line,
            "Job ${m.game_level.to_str()}/8${set_part}  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3  Undos: ${m.game_undos.to_str()}/3  Grade pace: ${grade_for(m.game_score, m.game_banked)}",
            job_prompt(m.game_level, m.game_set, m.game_seed),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count! Calculator locked and masked.",
        ]
        danger = if m.game_tries == 1 and m.game_lives == 1 {
            ["DANGER: last try and last life - a miss ends the campaign."]
        } else if m.game_tries == 1 {
            ["DANGER: last try on this job - a miss costs a life."]
        } else if m.game_lives == 1 {
            ["DANGER: last life - three misses end the campaign."]
        } else {
            []
        }
        List.concat(head, danger)
    } else if m.game_status == 2 {
        [
            goal_line,
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}).",
            "Type next for a harder set, reset to replay this set, or quit for the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            goal_line,
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}).",
            "Type next to retry this set, reset to restart it, or quit for the calculator.",
        ]
    } else {
        [
            goal_line,
            "Type challenge to start the 8-job challenge.",
        ]
    }
}

## Calculator rows while idle, game rows (calculator masked) during
## and after a campaign; the GOAL line and declared Buttons row are
## always present so every surface shows the same controls.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    List.concat(lines(m), [goal_line, buttons_row(m)])
} else {
    List.append(game_lines(m), buttons_row(m))
}

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status, the
## one-step undo state, set, banked score, undos spent and seed
## variant, so host saves restore the whole game. The older 18-word
## (no set/banked) and 20-word (no undos/seed) records still restore
## with those fields defaulted, byte-identical legacy bases included.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag} ${m.game_set.to_str()} ${m.game_banked.to_str()} ${m.game_undos.to_str()} ${m.game_seed.to_str()}"
}

parse_count : Str -> U64
parse_count = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

## Forged snapshots are bounded to reachable states: score sits
## between the banked floor and banked + a perfect set (1980), the
## banked score cannot exceed 1980 per completed set, status matches
## lives/tries/level/streak shape (no zero-try playing state that
## would underflow, no level-1 win, no lives left on a loss), and the
## undo state - when present - is itself a reachable playing state
## with a bounded score, so undo cannot inflate the score.
game_valid : List(Str) -> Bool
game_valid = |words| {
    level = parse_count(Commands.arg(words, 1))
    score = parse_count(Commands.arg(words, 2))
    lives = parse_count(Commands.arg(words, 3))
    tries = parse_count(Commands.arg(words, 4))
    pick = parse_count(Commands.arg(words, 5))
    hints = parse_count(Commands.arg(words, 6))
    streak = parse_count(Commands.arg(words, 7))
    status = parse_count(Commands.arg(words, 8))
    prev_level = parse_count(Commands.arg(words, 9))
    prev_score = parse_count(Commands.arg(words, 10))
    prev_lives = parse_count(Commands.arg(words, 11))
    prev_tries = parse_count(Commands.arg(words, 12))
    prev_pick = parse_count(Commands.arg(words, 13))
    prev_hints = parse_count(Commands.arg(words, 14))
    prev_streak = parse_count(Commands.arg(words, 15))
    prev_status = parse_count(Commands.arg(words, 16))
    has_prev = parse_count(Commands.arg(words, 17))
    set_no = if List.len(words) >= 20 { parse_count(Commands.arg(words, 18)) } else { 0 }
    banked = if List.len(words) >= 20 { parse_count(Commands.arg(words, 19)) } else { 0 }
    undos = if List.len(words) == 22 { parse_count(Commands.arg(words, 20)) } else { 0 }
    seed = if List.len(words) == 22 { parse_count(Commands.arg(words, 21)) } else { 0 }
    shape_ok = if status == 1 {
        lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak < level
    } else if status == 2 {
        level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak >= 1 and streak <= 8
    } else if status == 3 {
        lives == 0 and tries == 0 and streak == 0
    } else {
        Bool.False
    }
    prev_ok = if has_prev == 0 {
        Bool.True
    } else if has_prev == 1 {
        prev_level >= 1 and prev_level <= 8 and prev_status == 1
            and prev_lives >= 1 and prev_lives <= 3
            and prev_tries >= 1 and prev_tries <= 3
            and prev_pick >= 1 and prev_pick <= 99999
            and prev_hints <= 3 and prev_streak < prev_level
            and prev_score >= banked and prev_score <= banked + 1980
    } else {
        Bool.False
    }
    (List.len(words) == 18 or List.len(words) == 20 or List.len(words) == 22)
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8
        and pick >= 1 and pick <= 99999
        and hints <= 3 and status >= 1 and status <= 3
        and set_no <= 9999 and banked <= 1980 * set_no
        and score >= banked and score <= banked + 1980
        and undos <= 3 and seed <= 4
        and shape_ok and prev_ok
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    restored = { ..m,
        game_level: parse_count(Commands.arg(words, 1)),
        game_score: parse_count(Commands.arg(words, 2)),
        game_lives: parse_count(Commands.arg(words, 3)),
        game_tries: parse_count(Commands.arg(words, 4)),
        game_pick: parse_count(Commands.arg(words, 5)),
        game_hints: parse_count(Commands.arg(words, 6)),
        game_streak: parse_count(Commands.arg(words, 7)),
        game_status: parse_count(Commands.arg(words, 8)),
        prev_level: parse_count(Commands.arg(words, 9)),
        prev_score: parse_count(Commands.arg(words, 10)),
        prev_lives: parse_count(Commands.arg(words, 11)),
        prev_tries: parse_count(Commands.arg(words, 12)),
        prev_pick: parse_count(Commands.arg(words, 13)),
        prev_hints: parse_count(Commands.arg(words, 14)),
        prev_streak: parse_count(Commands.arg(words, 15)),
        prev_status: parse_count(Commands.arg(words, 16)),
        has_prev: parse_count(Commands.arg(words, 17)) == 1,
        game_set: if List.len(words) >= 20 { parse_count(Commands.arg(words, 18)) } else { 0 },
        game_banked: if List.len(words) >= 20 { parse_count(Commands.arg(words, 19)) } else { 0 },
        game_undos: if List.len(words) == 22 { parse_count(Commands.arg(words, 20)) } else { 0 },
        game_seed: if List.len(words) == 22 { parse_count(Commands.arg(words, 21)) } else { 0 },
        ok: Bool.True,
    }
    { ..restored, message: score_text(restored) }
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
    parts = Campaign.split(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}


## Oracles: the example (7 kg, 300 kcal/100 g, 2% rule - inputs that
## are no job in any set or seed variant) allows 7 * 2 * 10 = 140
## kcal, and 140 * 100 / 300 = 46.67 rounds to 47 g.
## The dose oracles are 10 kg * 5.0 mg/kg = 50.0 mg exactly and
## 4.5 kg * 2.5 mg/kg = 11.25 mg, shown as 11.3 mg.
expect lines(example(init(0))) == ["Daily energy allowance: 140 kcal (7.0 kg at 2 percent of body weight)", "Food energy density: 300 kcal per 100 g", "Food amount: 47 g per day", "Confirm the amount with your vet if your pet's condition changes."]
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
expect snapshot(example(init(0))) == "feed 7 300 2"
## Reset clears the calculator but preserves setup: workspace (and
## seed, checked below) survive, so the snapshot is a ws1 record.
expect {
    m = example(init(0))
    r = update(m, 1, "reset")
    r.ok and lines(r) == [] and r.workspace == m.workspace
        and Str.starts_with(snapshot(r), "ws1\n")
        and restore(snapshot(r)).workspace == m.workspace
}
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
        Str.contains(cmp.message, "47 g per day") and Str.contains(cmp.message, "50.0 mg") and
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
        and !m4.ok and Str.contains(m4.message, "NOTICE: Undo costs 25 points")
        and m4.game_hints == 1 and m4.game_tries == 2 and m4.game_undos == 0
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

## Arcade: challenge verb, bare-number answer, quit/off, declared button
## row and goal in the idle view; legacy snapshots restore challenge-off
## and idle snapshots stay byte-identical to the calculator command.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "57")
    legacy = restore("feed 10 350 2")
    m1.game_status == 1 and m1.game_level == 1
        and m2.game_level == 2 and m2.game_score == 125
        and update(m1, 1, "off").game_status == 0
        and update(m1, 1, "challenge off").game_status == 0
        and Str.contains(view(init(0)), "Buttons: [Challenge] [Next] [Example] [Help]")
        and Str.contains(view(init(0)), "GOAL: clear 8 jobs")
        and Str.contains(view(init(0)), "Grade marks per set: S>=1700")
        and legacy.game_status == 0 and snapshot(legacy) == "feed 10 350 2"
        and restore("dose 10 5").game_status == 0
        and snapshot(init(0)) == "" and snapshot(example(init(0))) == "feed 7 300 2"
}

## Arcade: a hint costs 15 points off the job award (125 - 15 = 110);
## DANGER shows on the last try.
expect {
    m1 = update(init(0), 1, "challenge")
    hinted = update(m1, 1, "hint")
    m2 = update(hinted, 1, "answer 57")
    miss2 = update(update(m1, 1, "answer 1"), 1, "answer 1")
    hinted.game_hints == 1 and Str.contains(hinted.message, "15 points")
        and m2.game_level == 2 and m2.game_score == 110
        and miss2.game_tries == 1 and Str.contains(view(miss2), "DANGER: last try")
}

## Arcade: perfect win scores 1980 (grade S); next banks it into harder
## set 2, whose job 1 is 12.5 kg / 370 kcal / 2% = 68 g.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 57"), 1, "answer 38"), 1, "answer 30"), 1, "answer 125"), 1, "answer 59"), 1, "answer 171"), 1, "answer 33"), 1, "answer 250")
    harder = update(won, 1, "next")
    advanced = update(harder, 1, "answer 68")
    won.game_status == 2 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN") and Str.contains(view(won), "grade S")
        and harder.game_status == 1 and harder.game_set == 1
        and harder.game_banked == 1980 and harder.game_score == 1980
        and harder.game_level == 1 and harder.game_lives == 3
        and Str.contains(view(harder), "12.5 kg pet, food 370 kcal/100g")
        and advanced.game_level == 2 and advanced.game_score == 2105
        and snapshot(restore(snapshot(harder))) == snapshot(harder)
}

## Arcade: nine misses (3 tries x 3 lives) lose the campaign; DANGER on
## the last life; next retries the same set from the banked score.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "answer 1")
    m6 = update(m5, 1, "answer 1")
    m7 = update(m6, 1, "answer 1")
    m8 = update(m7, 1, "answer 1")
    m9 = update(m8, 1, "answer 1")
    lost = update(m9, 1, "answer 1")
    retried = update(lost, 1, "next")
    m4.game_lives == 2 and m7.game_lives == 1 and m7.game_tries == 3
        and Str.contains(view(m7), "DANGER: last life")
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and snapshot(lost) == "game 1 0 0 0 1 0 0 3 1 0 1 1 1 0 0 1 1 0 0 0 0"
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
        and retried.game_status == 1 and retried.game_level == 1
        and retried.game_lives == 3 and retried.game_score == 0 and retried.game_set == 0
}

## Arcade: snapshot round-trip mid-campaign carries the additive game
## record (level, score, lives, tries, pick, hints, streak, status, undo
## state, set, banked, undos, seed); the old 18-word record still
## restores, defaulting set/banked/undos/seed to zero.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 57")
    restored = restore(snapshot(m2))
    old = restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1")
    snapshot(m2) == "game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1 0 0 0 0"
        and restored.game_level == 2 and restored.game_score == 125
        and snapshot(restored) == snapshot(m2)
        and old.game_status == 1 and old.game_level == 2 and old.game_set == 0
}

## Arcade: button labels work typed exactly in any case (bracketed
## too); calculator/example are locked mid-job with free NOTICE
## rejections that change nothing; case canonicalisation reaches the
## calculator and workspace subcommands.
expect {
    m1 = update(init(0), 1, "[Challenge]")
    m2 = update(m1, 1, "+10")
    m3 = update(m2, 1, "-")
    m4 = update(m3, 1, "Hint")
    locked = update(m4, 1, "feed 7 300 2")
    ex = update(m4, 1, "Example")
    ans = update(m4, 1, "ANSWER 57")
    calc = update(init(0), 1, "FEED 7 300 2")
    saved = update(example(init(0)), 1, "preset SAVE beagle")
    loaded = update(saved, 1, "preset LOAD beagle")
    m1.game_status == 1
        and Str.contains(view(m1), "Buttons: [Answer] [+] [-] [+10] [-10] [Hint] [Score] [Quit] [Help]")
        and m2.game_pick == 11 and m3.game_pick == 10 and m4.game_hints == 1
        and !locked.ok and Str.contains(locked.message, "NOTICE:")
        and locked.game_status == 1 and locked.game_tries == 3
        and locked.game_hints == 1 and locked.game_pick == 10 and locked.game_score == 0
        and !ex.ok and Str.contains(ex.message, "NOTICE: Example is locked")
        and ex.game_status == 1 and ex.game_hints == 1
        and ans.game_level == 2 and ans.game_score == 110
        and calc.ok and Str.contains(calc.message, "computed")
        and saved.ok and loaded.ok and lines(loaded) == lines(example(init(0)))
        and !update(init(0), 1, "frobnicate").ok
        and Str.contains(update(init(0), 1, "frobnicate").message, "NOTICE: Unknown command")
        and !update(m1, 1, "answer 0").ok and update(m1, 1, "answer 0").game_tries == 3
        and !update(m1, 1, "answer xyz").ok and update(m1, 1, "answer xyz").game_tries == 3
        and !update(m1, 1, "score extra").ok
        and !update(m1, 1, "quit now").ok and update(m1, 1, "quit now").game_status == 1
}

## Arcade: undo is costed (25 points from the restored score) and
## capped (3 per set); hints are capped at 3 with no free repeat.
expect {
    h1 = update(init(0), 1, "challenge")
    h4 = update(update(update(h1, 1, "hint"), 1, "hint"), 1, "hint")
    h5 = update(h4, 1, "hint")
    u1 = update(h1, 1, "answer 57")
    u2 = update(u1, 1, "answer 1")
    u3 = update(u2, 1, "undo")
    u4 = update(u3, 1, "undo")
    c1 = update(update(u3, 1, "answer 1"), 1, "undo")
    c2 = update(update(c1, 1, "answer 1"), 1, "undo")
    c3 = update(c2, 1, "answer 1")
    c4 = update(c3, 1, "undo")
    h4.game_hints == 3 and !h5.ok and h5.game_hints == 3
        and Str.contains(h5.message, "NOTICE: Hint cap reached")
        and Str.contains(view(h4), "Buttons: [Answer] [+] [-] [+10] [-10] [Score] [Quit] [Help]")
        and u1.game_score == 125 and u2.game_score == 115 and u2.game_tries == 2
        and u3.ok and u3.game_score == 100 and u3.game_tries == 3 and u3.game_undos == 1
        and !u4.ok and Str.contains(u4.message, "NOTICE: Nothing to undo")
        and c1.game_score == 75 and c2.game_score == 50 and c2.game_undos == 3
        and c3.game_score == 40 and c3.game_tries == 2
        and !c4.ok and Str.contains(c4.message, "NOTICE: Undo cap reached")
        and c4.game_score == 40 and c4.game_tries == 2
}

## Arcade: the seed picks a job variant (seed 1 job 1 is 10.5 kg /
## 360 kcal / 2% = 58 g, so the memorised 57 misses); reset preserves
## workspace, seed, set and banked score; next keeps escalating past
## the old flat cap (set 5 raises the percent rule to 3%).
expect {
    s1 = update(init(1), 1, "challenge")
    s2 = update(s1, 1, "answer 57")
    s3 = update(s2, 1, "answer 58")
    e = example(init(2))
    r = update(e, 1, "reset")
    won3 = restore("game 8 5940 3 3 250 0 8 2 8 5815 3 3 1 0 7 1 1 3 3960 0 0")
    set5 = update(won3, 1, "next")
    set5b = update(set5, 1, "answer 140")
    harder = update(update(restore("game 8 1980 3 3 250 0 8 2 8 1855 3 3 1 0 7 1 1 0 0 0 0"), 1, "next"), 1, "answer 68")
    restarted = update(harder, 1, "reset")
    Str.contains(view(s1), "10.5 kg pet, food 360 kcal/100g, 2% rule")
        and s2.game_tries == 2 and s2.game_level == 1
        and s3.game_level == 2 and s3.game_score == 100
        and r.game_seed == 2 and r.workspace == e.workspace and lines(r) == []
        and won3.game_status == 2 and set5.game_set == 4 and set5.game_banked == 5940
        and Str.contains(view(set5), "20 kg pet, food 430 kcal/100g, 3% rule")
        and set5b.game_level == 2 and set5b.game_score == 6065
        and harder.game_level == 2 and harder.game_score == 2105
        and restarted.game_status == 1 and restarted.game_level == 1
        and restarted.game_set == 1 and restarted.game_banked == 1980
        and restarted.game_score == 1980 and restarted.game_lives == 3
        and Str.contains(view(restarted), "12.5 kg pet, food 370 kcal/100g")
}

## Arcade: forged snapshots outside reachable states are rejected to
## init; the 20-word record restores and re-snapshots additively; a
## rejected calculator command after a win preserves the campaign;
## terminal Buttons rows and grades show on win and loss alike.
expect {
    won = restore("game 8 1980 3 3 250 0 8 2 8 1855 3 3 1 0 7 1 1 0 0 0 0")
    bad_calc = update(won, 1, "feed 0 350 2")
    lost = restore("game 1 0 0 0 1 0 0 3 1 0 1 1 1 0 0 1 1 0 0 0 0")
    legacy20 = restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1 0 0")
    won.game_status == 2
        and Str.contains(view(won), "Buttons: [Next] [Challenge] [Quit] [Example] [Help]")
        and Str.contains(view(won), "grade S")
        and !bad_calc.ok and Str.contains(bad_calc.message, "NOTICE:")
        and bad_calc.game_status == 2 and bad_calc.game_score == 1980
        and lost.game_status == 3 and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "grade C")
        and Str.contains(view(lost), "Buttons: [Next] [Challenge] [Quit] [Example] [Help]")
        and update(lost, 1, "next").game_status == 1
        and legacy20.game_level == 2 and legacy20.game_undos == 0 and legacy20.game_seed == 0
        and snapshot(legacy20) == "game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1 0 0 0 0"
        and restore("game 1 0 3 0 1 0 0 1 0 0 0 0 1 0 0 0 0 0 0 0 0") == init(0)
        and restore("game 1 1980 3 3 57 0 1 2 1 1855 3 3 1 0 0 1 1 0 0 0 0") == init(0)
        and restore("game 2 125 3 3 1 0 1 1 1 999999 3 3 1 0 0 1 1 0 0 0 0") == init(0)
        and restore("game 8 9999 3 3 250 0 8 2 8 9874 3 3 1 0 7 1 1 0 0 0 0") == init(0)
        and restore("game 1 0 3 3 1 0 0 3 1 0 1 1 1 0 0 1 1 0 0 0 0") == init(0)
        and restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1 0 0 0 9") == init(0)
}
