import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText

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

Mode := [
    None,
    Change({ tank_cL : U64, current_ppm : U64, target_ppm : U64 }),
    SourceMix({ tank_cL : U64, current_ppm : U64, target_ppm : U64, source_ppm : U64 }),
    Series({ tank_cL : U64, current_ppm : U64, pct : U64, steps : U64 }),
    Stock({ tank_cL : U64, fish_cm : U64 }),
].{}

Model : {
    mode : Mode,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    ## Tank Rescue game state. game_level 0 = no run; game_status:
    ## 0 idle, 1 playing, 2 won, 3 lost. Difficulty: 0 easy, 1 normal, 2 hard.
    game_level : U64,
    game_difficulty : U64,
    game_status : U64,
    game_ppm_tenths : U64,
    game_moves_left : U64,
    game_water_left_cL : U64,
    game_score : U64,
    game_level_start_score : U64,
    ## One-step undo for the last pour: "level,status,ppm,moves,water,score" or "".
    game_prev : Str,
}

title = "Aquarium Water-Change Calculator"
app_id = "aquarium-stocking"
disclaimer = "Calculation only, not veterinary advice."
help = "Calculation only, not veterinary advice. Try change 75 40 20 (tank L, current ppm, target ppm)."
extra_help = "Also: mix <L> <cur> <tgt> <tap>, series <L> <cur> <pct> <steps>, stock <L> <fish-cm>."
workspace_help = "Workspace: preset <n|name>, preset save|load|del <name>, presets, history [clear], pin [a|b|clear], compare, undo, redo, export csv|md|json|graph."
game_help = "Game: play [easy|normal|hard] starts Tank Rescue; pour <1-75> changes that percent of the tank toward tap-water nitrate. Reach the target ppm before moves/water run out. hint, undo (last pour), retry (same level), next (after a win)."
button_row = "[play] [pour 10] [pour 25] [pour 50] [hint] [undo] [next] [reset]"

max_view_cols : U64
max_view_cols = 78

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

domain_presets : List({ idx : U64, name : Str, cmd : Str, note : Str })
domain_presets = [
    { idx: 1, name: "nano", cmd: "change 20 40 20", note: "Nano 20 L tank: 40 -> 20 ppm" },
    { idx: 2, name: "community", cmd: "change 75 40 20", note: "Community 75 L tank: 40 -> 20 ppm" },
    { idx: 3, name: "planted", cmd: "change 120 30 15", note: "Planted 120 L tank: 30 -> 15 ppm" },
    { idx: 4, name: "cichlid", cmd: "change 240 60 20", note: "Cichlid 240 L tank: 60 -> 20 ppm" },
]

wants : Model -> Str
wants = |_model| "{}"

init : U64 -> Model
init = |_seed| {
    mode: Mode.None,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
    game_level: 0,
    game_difficulty: 1,
    game_status: 0,
    game_ppm_tenths: 0,
    game_moves_left: 0,
    game_water_left_cL: 0,
    game_score: 0,
    game_level_start_score: 0,
    game_prev: "",
}

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: sanitize_ascii(model.message), ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    body = sanitize_ascii(Panel.with_help(panel(model), "Try an example"))
    Str.join_with(List.concat([body], view_footer(model)), "\n")
}

## Footer shown in text/terminal views only (never in records lines, so
## calculator records stay byte-compatible): live game score when a
## calculation is covering the game lines, then the button row.
view_footer : Model -> List(Str)
view_footer = |model| {
    score_line = if model.game_level > 0 {
        match model.mode {
            Mode.None => []
            _ => ["Tank Rescue L${model.game_level.to_str()} score ${model.game_score.to_str()} | ${game_status_word(model.game_status)} | moves ${model.game_moves_left.to_str()}"]
        }
    } else {
        []
    }
    List.concat(score_line, [button_row])
}

game_status_word : U64 -> Str
game_status_word = |status| if status == 2 { "won" } else if status == 3 { "lost" } else if status == 1 { "playing" } else { "idle" }

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    clean_lines = List.map(raw_lines, sanitize_ascii)
    wrapped = wrap_all_lines(clean_lines, max_view_cols)
    Str.join_with(List.concat(wrapped, view_footer(model)), "\n")
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if Str.trim(raw) == "reset" {
        ## Full reset, but keep the chosen difficulty (reset must not
        ## silently drop it back to normal).
        { ..init(0), game_difficulty: model.game_difficulty }
    } else {
        Commands.dispatch(model, raw, 160, "${help} ${extra_help} ${game_help} ${workspace_help}", { reset: init, example: |m| apply(m, ["change", "75", "40", "20"]), apply: route })
    }
}

## Game verbs and pour-undo first, then workspace, then calculator verbs.
route : Model, List(Str) -> Model
route = |model, raw_words| {
    words = canonical_words(raw_words)
    verb = Commands.arg(words, 0)
    if verb == "play" or verb == "pour" or verb == "hint" or verb == "retry" or verb == "next" {
        apply_game(model, words)
    } else if verb == "undo" and List.len(words) == 1 and model.game_prev != "" {
        undo_pour(model)
    } else {
        match apply_workspace(model, words) {
            Handled(next) => next
            NotWorkspace => apply(model, words)
        }
    }
}

## Aliases are canonicalised here, before history/snapshot recording, so
## tape/history/snapshot keys only ever carry the canonical command.
canonical_words : List(Str) -> List(Str)
canonical_words = |words| {
    verb = Commands.arg(words, 0)
    rest = List.drop_first(words, 1)
    if verb == "game" or verb == "start" {
        List.concat(["play"], rest)
    } else if verb == "restart" {
        ["retry"]
    } else if verb == "pour10" or verb == "small" {
        ["pour", "10"]
    } else if verb == "pour25" or verb == "medium" {
        ["pour", "25"]
    } else if verb == "pour50" or verb == "large" {
        ["pour", "50"]
    } else if verb == "wc" {
        List.concat(["change"], rest)
    } else if verb == "tap" {
        List.concat(["mix"], rest)
    } else {
        words
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "change" {
        apply_change(model, words)
    } else if verb == "mix" {
        apply_mix(model, words)
    } else if verb == "series" {
        apply_series(model, words)
    } else if verb == "stock" {
        apply_stock(model, words)
    } else {
        { ..model, ok: Bool.False, message: help }
    }
}

apply_change : Model, List(Str) -> Model
apply_change = |model, words| {
    tank_cL = Portions.amount(Commands.arg(words, 1), 2)
    current = Portions.amount(Commands.arg(words, 2), 0)
    target = Portions.amount(Commands.arg(words, 3), 0)
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or target == Portions.invalid or current == 0 or current > 1000000 or target > current {
        { ..model, ok: Bool.False, message: "Enter current nitrate above 0 ppm and a target from 0 to current ppm." }
    } else {
        base = {
            ..model,
            mode: Mode.Change({ tank_cL, current_ppm: current, target_ppm: target }),
            ok: Bool.True,
            message: "Dilution assumes replacement water has 0 ppm nitrate. ${disclaimer}",
        }
        commit_model(model, base)
    }
}

apply_mix : Model, List(Str) -> Model
apply_mix = |model, words| {
    tank_cL = Portions.amount(Commands.arg(words, 1), 2)
    current = Portions.amount(Commands.arg(words, 2), 0)
    target = Portions.amount(Commands.arg(words, 3), 0)
    source = Portions.amount(Commands.arg(words, 4), 0)
    if List.len(words) != 5 {
        { ..model, ok: Bool.False, message: "Use mix <tank-L> <current-ppm> <target-ppm> <source-ppm>." }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or target == Portions.invalid or source == Portions.invalid or current == 0 or current > 1000000 {
        { ..model, ok: Bool.False, message: "Enter whole-number ppm values up to 1000000." }
    } else if target > current or source >= current or source >= target {
        { ..model, ok: Bool.False, message: "Require source-ppm < target-ppm <= current-ppm so dilution can reach target." }
    } else {
        base = {
            ..model,
            mode: Mode.SourceMix({ tank_cL, current_ppm: current, target_ppm: target, source_ppm: source }),
            ok: Bool.True,
            message: "Accounts for source-water nitrate assuming complete mixing. ${disclaimer}",
        }
        commit_model(model, base)
    }
}

apply_series : Model, List(Str) -> Model
apply_series = |model, words| {
    tank_cL = Portions.amount(Commands.arg(words, 1), 2)
    current = Portions.amount(Commands.arg(words, 2), 0)
    pct = Portions.amount(Commands.arg(words, 3), 0)
    steps = Portions.amount(Commands.arg(words, 4), 0)
    if List.len(words) != 5 {
        { ..model, ok: Bool.False, message: "Use series <tank-L> <current-ppm> <pct> <steps>." }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or current == 0 or current > 1000000 {
        { ..model, ok: Bool.False, message: "Enter current nitrate from 1 to 1000000 ppm." }
    } else if pct == Portions.invalid or pct == 0 or pct > 95 {
        { ..model, ok: Bool.False, message: "Enter change percent from 1 to 95." }
    } else if steps == Portions.invalid or steps == 0 or steps > 20 {
        { ..model, ok: Bool.False, message: "Enter steps from 1 to 20." }
    } else {
        base = {
            ..model,
            mode: Mode.Series({ tank_cL, current_ppm: current, pct, steps }),
            ok: Bool.True,
            message: "Sequential partial changes assume 0 ppm replacement water. ${disclaimer}",
        }
        commit_model(model, base)
    }
}

apply_stock : Model, List(Str) -> Model
apply_stock = |model, words| {
    tank_cL = Portions.amount(Commands.arg(words, 1), 2)
    fish_cm = Portions.amount(Commands.arg(words, 2), 0)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Use stock <tank-L> <total-fish-cm>." }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if fish_cm == Portions.invalid or fish_cm == 0 or fish_cm > 100000 {
        { ..model, ok: Bool.False, message: "Enter total adult fish length from 1 to 100000 cm." }
    } else {
        base = {
            ..model,
            mode: Mode.Stock({ tank_cL, fish_cm }),
            ok: Bool.True,
            message: "Rule-of-thumb only (approx 1 cm small fish per 1-2 L). ${disclaimer}",
        }
        commit_model(model, base)
    }
}

## --- Tank Rescue game ---------------------------------------------------
## Goal: pour replacement water (pour <1-75> = change that percent of the
## tank) to bring nitrate from the start ppm down to the target, before
## moves or the water budget run out. Each pour moves nitrate toward the
## tap-water ppm, so later levels (dirtier tap, higher start, bigger tank,
## tighter budget) need bigger or better-judged pours. Live score: points
## per ppm removed, plus a win bonus for level, spare moves, and spare
## water (doubled on hard). Lose by running out of moves/water; retry
## replays the level at its starting score, next advances after a win.

game_min : U64, U64 -> U64
game_min = |a, b| if a < b { a } else { b }

game_tank_cL : U64 -> U64
game_tank_cL = |level| (40 + 20 * level) * 100

game_start_tenths : U64 -> U64
game_start_tenths = |level| 350 + 50 * game_min(level, 4)

game_target_tenths : U64
game_target_tenths = 200

game_source_tenths : U64 -> U64
game_source_tenths = |level| if level == 0 { 0 } else { game_min((level - 1) * 20, 100) }

game_moves_total : U64 -> U64
game_moves_total = |difficulty| if difficulty == 0 { 4 } else if difficulty == 2 { 2 } else { 3 }

game_budget_cL : U64, U64 -> U64
game_budget_cL = |level, difficulty| {
    pct = 130 - 3 * game_min(level, 10)
    base = game_tank_cL(level) * pct / 100
    if difficulty == 0 {
        base * 125 / 100
    } else if difficulty == 2 {
        base * 85 / 100
    } else {
        base
    }
}

game_difficulty_word : U64 -> Str
game_difficulty_word = |difficulty| if difficulty == 0 { "easy" } else if difficulty == 2 { "hard" } else { "normal" }

game_score_mult : U64 -> U64
game_score_mult = |difficulty| if difficulty == 2 { 2 } else { 1 }

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_level == 0 {
        []
    } else {
        status_line = if model.game_status == 2 {
            "Won! Type next for level ${(model.game_level + 1).to_str()}, or retry to beat your score."
        } else if model.game_status == 3 {
            "Out of moves/water. Type retry to replay this level, or play for a new run."
        } else {
            "Pour a percent: pour 10, pour 25, pour 50, or hint for the exact pour."
        }
        [
            "Tank Rescue L${model.game_level.to_str()}: ${fixed(model.game_ppm_tenths, 10)} -> target ${fixed(game_target_tenths, 10)} ppm (tap ${fixed(game_source_tenths(model.game_level), 10)} ppm)",
            "Moves left: ${model.game_moves_left.to_str()} | Water left: ${fixed(model.game_water_left_cL, 100)} L | Score: ${model.game_score.to_str()}",
            status_line,
        ]
    }
}

start_level : Model, U64, U64, U64, Str -> Model
start_level = |model, level, difficulty, score, verb_word| {
    tank_cL = game_tank_cL(level)
    budget_cL = game_budget_cL(level, difficulty)
    moves = game_moves_total(difficulty)
    {
        ..model,
        mode: Mode.None,
        ok: Bool.True,
        game_level: level,
        game_difficulty: difficulty,
        game_status: 1,
        game_ppm_tenths: game_start_tenths(level),
        game_moves_left: moves,
        game_water_left_cL: budget_cL,
        game_score: score,
        game_level_start_score: score,
        game_prev: "",
        message: "${verb_word} Tank Rescue L${level.to_str()} (${game_difficulty_word(difficulty)}): ${fixed(tank_cL, 100)} L tank at ${fixed(game_start_tenths(level), 10)} ppm, tap ${fixed(game_source_tenths(level), 10)} ppm. Reach <= ${fixed(game_target_tenths, 10)} ppm in ${moves.to_str()} pours with ${fixed(budget_cL, 100)} L. pour <1-75>; hint is free.",
    }
}

apply_game : Model, List(Str) -> Model
apply_game = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "play" {
        arg = Commands.arg(words, 1)
        if List.len(words) == 1 {
            start_level(model, 1, model.game_difficulty, 0, "New run:")
        } else if List.len(words) == 2 and arg == "easy" {
            start_level(model, 1, 0, 0, "New run:")
        } else if List.len(words) == 2 and arg == "normal" {
            start_level(model, 1, 1, 0, "New run:")
        } else if List.len(words) == 2 and arg == "hard" {
            start_level(model, 1, 2, 0, "New run:")
        } else {
            { ..model, ok: Bool.False, message: "Use play, play easy, play normal, or play hard." }
        }
    } else if verb == "pour" {
        apply_pour(model, words)
    } else if verb == "hint" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use hint with no arguments." }
        } else {
            game_hint(model)
        }
    } else if verb == "retry" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use retry with no arguments." }
        } else if model.game_level == 0 {
            { ..model, ok: Bool.False, message: "No Tank Rescue run yet. Type play to start level 1." }
        } else {
            start_level(model, model.game_level, model.game_difficulty, model.game_level_start_score, "Retry:")
        }
    } else if verb == "next" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use next with no arguments." }
        } else if model.game_level == 0 {
            { ..model, ok: Bool.False, message: "No Tank Rescue run yet. Type play to start level 1." }
        } else if model.game_status == 3 {
            { ..model, ok: Bool.False, message: "Level lost: type retry to replay it, or play for a new run." }
        } else if model.game_status != 2 {
            { ..model, ok: Bool.False, message: "Win this level first (reach <= ${fixed(game_target_tenths, 10)} ppm), then type next. hint shows the exact pour." }
        } else {
            start_level(model, model.game_level + 1, model.game_difficulty, model.game_score, "Next level:")
        }
    } else {
        { ..model, ok: Bool.False, message: game_help }
    }
}

## Smallest whole percent pour that reaches the target in one pour.
game_needed_pct : Model -> U64
game_needed_pct = |model| {
    cur = model.game_ppm_tenths
    source = game_source_tenths(model.game_level)
    if cur <= game_target_tenths {
        0
    } else {
        num = (cur - game_target_tenths) * 100
        den = cur - source
        (num + den - 1) / den
    }
}

game_hint : Model -> Model
game_hint = |model| {
    if model.game_level == 0 {
        { ..model, ok: Bool.False, message: "No Tank Rescue run yet. Type play to start level 1." }
    } else if model.game_status == 2 {
        { ..model, ok: Bool.True, message: "Already won. Type next for level ${(model.game_level + 1).to_str()}, or retry to beat your score." }
    } else if model.game_status == 3 {
        { ..model, ok: Bool.True, message: "Level lost. Type retry: the exact winning pour is hinted once you are playing again." }
    } else {
        needed = game_needed_pct(model)
        max_pct = model.game_water_left_cL * 100 / game_tank_cL(model.game_level)
        msg = if needed > 75 {
            "Hint: even pour 75 cannot reach ${fixed(game_target_tenths, 10)} ppm in one pour; pour 75 now, then hint again. Moves left: ${model.game_moves_left.to_str()}."
        } else if needed > max_pct {
            "Hint: winning needs pour ${needed.to_str()}, but only ${fixed(model.game_water_left_cL, 100)} L left (max pour ${max_pct.to_str()}). undo refunds the last pour, or retry the level."
        } else if model.game_moves_left == 1 {
            "Hint: last move - pour ${needed.to_str()} exactly reaches the target; smaller loses, bigger wastes water bonus."
        } else {
            "Hint: pour ${needed.to_str()} reaches <= ${fixed(game_target_tenths, 10)} ppm in one pour. A smaller pour now can still win and may save water."
        }
        { ..model, ok: Bool.True, message: msg }
    }
}

encode_game_prev : Model -> Str
encode_game_prev = |model| "${model.game_level.to_str()},${model.game_status.to_str()},${model.game_ppm_tenths.to_str()},${model.game_moves_left.to_str()},${model.game_water_left_cL.to_str()},${model.game_score.to_str()}"

parse_game_u64 : Str -> Try(U64, [BadNum])
parse_game_u64 = |text| {
    value = Portions.amount(text, 0)
    if value == Portions.invalid or text == "" {
        Err(BadNum)
    } else {
        Ok(value)
    }
}

undo_pour : Model -> Model
undo_pour = |model| {
    parts = Str.split_on(model.game_prev, ",")
    parsed = List.map(parts, parse_game_u64)
    if List.len(parts) == 6 and List.all(parsed, |r| match r { Ok(_) => Bool.True, Err(_) => Bool.False }) {
        level = num_at(parsed, 0)
        status = num_at(parsed, 1)
        ppm = num_at(parsed, 2)
        moves = num_at(parsed, 3)
        water = num_at(parsed, 4)
        score = num_at(parsed, 5)
        {
            ..model,
            mode: Mode.None,
            ok: Bool.True,
            game_level: level,
            game_status: status,
            game_ppm_tenths: ppm,
            game_moves_left: moves,
            game_water_left_cL: water,
            game_score: score,
            game_prev: "",
            message: "Undid last pour: back to ${fixed(ppm, 10)} ppm, score ${score.to_str()}, ${moves.to_str()} moves and ${fixed(water, 100)} L left.",
        }
    } else {
        { ..model, ok: Bool.False, message: "Nothing to undo." }
    }
}

num_at : List(Try(U64, [BadNum])), U64 -> U64
num_at = |nums, idx| match List.get(nums, idx) {
    Ok(Ok(value)) => value
    _ => 0
}

apply_pour : Model, List(Str) -> Model
apply_pour = |model, words| {
    pct = Portions.amount(Commands.arg(words, 1), 0)
    tank_cL = game_tank_cL(model.game_level)
    if model.game_level == 0 {
        { ..model, ok: Bool.False, message: "No Tank Rescue run yet. Type play to start level 1, then pour <1-75>." }
    } else if model.game_status == 2 {
        { ..model, ok: Bool.False, message: "Level already won. Type next for level ${(model.game_level + 1).to_str()}, or retry to beat your score." }
    } else if model.game_status == 3 {
        { ..model, ok: Bool.False, message: "Level lost. Type retry to replay it at score ${model.game_level_start_score.to_str()}, or play for a new run." }
    } else if List.len(words) != 2 or pct == Portions.invalid or pct == 0 or pct > 75 {
        { ..model, ok: Bool.False, message: "Use pour <1-75>: percent of the tank to change, e.g. pour 25. hint shows the exact pour." }
    } else {
        used_cL = tank_cL * pct / 100
        if used_cL > model.game_water_left_cL {
            max_pct = model.game_water_left_cL * 100 / tank_cL
            { ..model, ok: Bool.False, message: "Not enough water left: ${fixed(model.game_water_left_cL, 100)} L (max pour ${max_pct.to_str()}). Try pour ${max_pct.to_str()}, hint, or undo to refund the last pour." }
        } else {
            source = game_source_tenths(model.game_level)
            cur = model.game_ppm_tenths
            next_ppm = source + ((cur - source) * (100 - pct) + 50) / 100
            reduction = cur - next_ppm
            mult = game_score_mult(model.game_difficulty)
            points = reduction / 5 * mult
            moves_after = model.game_moves_left - 1
            water_after = model.game_water_left_cL - used_cL
            score_after = model.game_score + points
            base = {
                ..model,
                mode: Mode.None,
                ok: Bool.True,
                game_ppm_tenths: next_ppm,
                game_moves_left: moves_after,
                game_water_left_cL: water_after,
                game_prev: encode_game_prev(model),
            }
            if next_ppm <= game_target_tenths {
                bonus = (100 * model.game_level + moves_after * 10 + water_after / 100) * mult
                overshoot = if next_ppm + 50 < game_target_tenths {
                    " Overshot well below target: a smaller pour keeps more water bonus."
                } else {
                    ""
                }
                {
                    ..base,
                    game_status: 2,
                    game_score: score_after + bonus,
                    message: "Won L${model.game_level.to_str()}! Poured ${pct.to_str()}%: ${fixed(cur, 10)} -> ${fixed(next_ppm, 10)} ppm (target ${fixed(game_target_tenths, 10)}). +${points.to_str()} pts, win bonus +${bonus.to_str()}. Score ${(score_after + bonus).to_str()}.${overshoot} Type next for level ${(model.game_level + 1).to_str()}.",
                }
            } else if moves_after == 0 or water_after < tank_cL / 100 {
                {
                    ..base,
                    game_status: 3,
                    game_score: score_after,
                    message: "Lost L${model.game_level.to_str()}: poured ${pct.to_str()}% to ${fixed(next_ppm, 10)} ppm, still above ${fixed(game_target_tenths, 10)} ppm with no moves/water left. Score ${score_after.to_str()}. Type retry (score back to ${model.game_level_start_score.to_str()}) - hint gives the exact pour.",
                }
            } else {
                warning = if moves_after == 1 {
                    " Last move: hint shows the exact winning pour."
                } else {
                    ""
                }
                {
                    ..base,
                    game_status: 1,
                    game_score: score_after,
                    message: "Poured ${pct.to_str()}%: ${fixed(cur, 10)} -> ${fixed(next_ppm, 10)} ppm (target ${fixed(game_target_tenths, 10)}). +${points.to_str()} pts, score ${score_after.to_str()}. Moves ${moves_after.to_str()}, water ${fixed(water_after, 100)} L left.${warning}",
                }
            }
        }
    }
}

commit_model : Model, Model -> Model
commit_model = |prev, next| {
    input = legacy_snapshot(next)
    summary = calc_summary(next)
    next_ws = Workspace.finish_calculation(prev.workspace, calc_label(next), { input, summary })
    { ..next, workspace: next_ws }
}

fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.mode {
            Mode.None => game_lines(model)
            Mode.Change(c) => {
                changed = c.current_ppm - c.target_ppm
                percent = (changed * 100 + c.current_ppm / 2) / c.current_ppm
                volume_cL = (c.tank_cL * changed + c.current_ppm / 2) / c.current_ppm
                ["Nitrate reduction: ${percent.to_str()}%", "Water change: ${fixed(volume_cL, 100)} L"]
            }
            Mode.SourceMix(m) => {
                denom = m.current_ppm - m.source_ppm
                changed = m.current_ppm - m.target_ppm
                percent = (changed * 100 + denom / 2) / denom
                volume_cL = (m.tank_cL * changed + denom / 2) / denom
                [
                    "Source water: ${m.source_ppm.to_str()} ppm nitrate",
                    "Effective change: ${percent.to_str()}%",
                    "Water change: ${fixed(volume_cL, 100)} L",
                ]
            }
            Mode.Series(s) => {
                step_vol_cL = (s.tank_cL * s.pct + 50) / 100
                final_tenths = iterate_dilution(s.current_ppm * 10, s.pct, s.steps)
                total_vol_cL = step_vol_cL * s.steps
                [
                    "Each change (${s.pct.to_str()}%): ${fixed(step_vol_cL, 100)} L",
                    "After ${s.steps.to_str()} changes: ${fixed(final_tenths, 10)} ppm nitrate",
                    "Total water used: ${fixed(total_vol_cL, 100)} L",
                ]
            }
            Mode.Stock(st) => {
                ## Liters per cm in tenths: (tank_cL / 100) / fish_cm * 10 = tank_cL / (10 * fish_cm)
                l_per_cm_tenths = (st.tank_cL + 5 * st.fish_cm) / (10 * st.fish_cm)
                band = if l_per_cm_tenths >= 20 {
                    "Guideline band: light bioload (>= 2.0 L/cm)."
                } else if l_per_cm_tenths >= 10 {
                    "Guideline band: moderate bioload (1.0-1.9 L/cm)."
                } else {
                    "Guideline band: heavy bioload (< 1.0 L/cm)."
                }
                [
                    "Tank: ${fixed(st.tank_cL, 100)} L | Fish length: ${st.fish_cm.to_str()} cm",
                    "Water per cm: ${fixed(l_per_cm_tenths, 10)} L/cm",
                    band,
                ]
            }
        }
    }
}

iterate_dilution : U64, U64, U64 -> U64
iterate_dilution = |ppm_tenths, pct, remaining| {
    if remaining == 0 {
        ppm_tenths
    } else {
        keep = 100 - pct
        next_tenths = (ppm_tenths * keep + 50) / 100
        iterate_dilution(next_tenths, pct, remaining - 1)
    }
}

calc_label : Model -> Str
calc_label = |m| match m.mode {
    Mode.None => ""
    Mode.Change(c) => "${fixed(c.tank_cL, 100)}L ${c.current_ppm.to_str()}->${c.target_ppm.to_str()}ppm"
    Mode.SourceMix(x) => "mix ${fixed(x.tank_cL, 100)}L src=${x.source_ppm.to_str()}"
    Mode.Series(s) => "${s.steps.to_str()}x${s.pct.to_str()}% ${fixed(s.tank_cL, 100)}L"
    Mode.Stock(st) => "stock ${fixed(st.tank_cL, 100)}L ${st.fish_cm.to_str()}cm"
}

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| match m.mode {
    Mode.None => ""
    Mode.Change(c) => "change ${fixed(c.tank_cL, 100)} ${c.current_ppm.to_str()} ${c.target_ppm.to_str()}"
    Mode.SourceMix(x) => "mix ${fixed(x.tank_cL, 100)} ${x.current_ppm.to_str()} ${x.target_ppm.to_str()} ${x.source_ppm.to_str()}"
    Mode.Series(s) => "series ${fixed(s.tank_cL, 100)} ${s.current_ppm.to_str()} ${s.pct.to_str()} ${s.steps.to_str()}"
    Mode.Stock(st) => "stock ${fixed(st.tank_cL, 100)} ${st.fish_cm.to_str()}"
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ ..model, mode: Mode.None, message: help, ok: Bool.True })
    } else {
        words = Str.split_on(text, " ")
        next = apply(init(0), words)
        if next.ok {
            ## Preserve any Tank Rescue run across calculator undo/preset loads.
            Ok({
                ..next,
                workspace: model.workspace,
                game_level: model.game_level,
                game_difficulty: model.game_difficulty,
                game_status: model.game_status,
                game_ppm_tenths: model.game_ppm_tenths,
                game_moves_left: model.game_moves_left,
                game_water_left_cL: model.game_water_left_cL,
                game_score: model.game_score,
                game_level_start_score: model.game_level_start_score,
                game_prev: model.game_prev,
            })
        } else {
            Err(BadState)
        }
    }
}

find_domain_preset : Str -> Try({ idx : U64, name : Str, cmd : Str, note : Str }, [NotFound])
find_domain_preset = |key| {
    trimmed = Str.trim(key)
    List.fold(domain_presets, Err(NotFound), |acc, p| match acc {
        Ok(found) => Ok(found)
        Err(_) => if p.name == trimmed or p.idx.to_str() == trimmed { Ok(p) } else { Err(NotFound) }
    })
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
apply_workspace = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "presets" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use presets with no arguments." })
        } else {
            builtin = List.map(domain_presets, |p| "${p.idx.to_str()}:${p.name} (${p.note})")
            saved = Workspace.list_presets(model.workspace)
            saved_part = if List.is_empty(saved) {
                "Saved: none."
            } else {
                rows = List.map(saved, |p| "${p.name} (${p.summary})")
                "Saved (${List.len(saved).to_str()}): ${Str.join_with(rows, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: "Built-in: ${Str.join_with(builtin, "; ")}. ${saved_part}" })
        }
    } else if cmd == "preset" {
        Handled(handle_preset(model, words))
    } else if cmd == "history" {
        Handled(handle_history(model, words))
    } else if cmd == "pin" {
        Handled(handle_pin(model, words))
    } else if cmd == "compare" and List.len(words) == 1 {
        Handled(compare_slots(model))
    } else if cmd == "undo" {
        Handled(handle_undo(model, words))
    } else if cmd == "redo" {
        Handled(handle_redo(model, words))
    } else if cmd == "export" {
        Handled(handle_export(model, words))
    } else {
        NotWorkspace
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = Commands.arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "" {
        { ..model, ok: Bool.False, message: "Use preset <1-4|name>, preset save|load|del <name>, or presets." }
    } else if sub == "save" {
        input = legacy_snapshot(model)
        if input == "" {
            { ..model, ok: Bool.False, message: "Run a calculation before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, input, calc_summary(model)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." }
            }
        }
    } else if sub == "load" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." }
        } else {
            load_named_preset(model, name)
        }
    } else if sub == "del" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${name}\" not found." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
            }
        }
    } else {
        key = Str.join_with(List.drop_first(words, 1), " ")
        load_named_preset(model, key)
    }
}

load_named_preset : Model, Str -> Model
load_named_preset = |model, key| {
    match find_domain_preset(key) {
        Ok(p) => {
            applied = apply(model, Str.split_on(p.cmd, " "))
            { ..applied, message: "Preset ${p.idx.to_str()} (${p.name}): ${p.note}. ${disclaimer}" }
        }
        Err(_) => match Workspace.load_preset(model.workspace, key) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${key}\" not found. Try preset 1..4 or presets." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(loaded) => { ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${key}\"." }
                Err(BadState) => { ..model, ok: Bool.False, message: "Preset \"${key}\" contains invalid input." }
            }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        msg = if List.is_empty(recent) {
            "History is empty."
        } else {
            rows = List.map(recent, |e| "#${e.seq.to_str()} ${e.label} -> ${e.summary}")
            "History (newest first): ${Str.join_with(rows, "; ")}"
        }
        { ..model, ok: Bool.True, message: msg }
    } else if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, message: "History cleared." }
    } else {
        { ..model, ok: Bool.False, message: "Use history or history clear." }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        { ..model, workspace: Workspace.clear_slots(model.workspace), ok: Bool.True, message: "Cleared comparison slots." }
    } else if List.len(words) > 2 or (List.len(words) == 2 and slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Use pin, pin a, pin b, or pin clear." }
    } else {
        match active_entry(model) {
            Err(NoActive) => { ..model, ok: Bool.False, message: "Run a calculation before pinning a slot." }
            Ok(entry) => {
                target = if List.len(words) == 1 {
                    match model.workspace.slot_a {
                        Empty => "a"
                        Pinned(_) => "b"
                    }
                } else {
                    slot
                }
                if target == "a" {
                    next_ws = Workspace.pin_slot_a(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.input} (${entry.summary})." }
                } else {
                    next_ws = Workspace.pin_slot_b(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.input} (${entry.summary})." }
                }
            }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use undo with no arguments." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${next_ws.active.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore previous state." }
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use redo with no arguments." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${next_ws.active.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore next state." }
            }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    fmt = Commands.arg(words, 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." }
    } else if fmt == "csv" {
        { ..model, ok: Bool.True, message: Workspace.to_csv(model.workspace) }
    } else if fmt == "md" {
        { ..model, ok: Bool.True, message: Workspace.to_markdown(model.workspace) }
    } else if fmt == "json" {
        { ..model, ok: Bool.True, message: Workspace.to_json(model.workspace) }
    } else if fmt == "graph" {
        { ..model, ok: Bool.True, message: Workspace.to_graph_records(model.workspace, app_id) }
    } else {
        { ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"
}

change_volume_cL : Str -> Try(U64, [NotChange])
change_volume_cL = |cmd| {
    words = Str.split_on(cmd, " ")
    if Commands.arg(words, 0) == "change" and List.len(words) == 4 {
        tank_cL = Portions.amount(Commands.arg(words, 1), 2)
        cur = Portions.amount(Commands.arg(words, 2), 0)
        tgt = Portions.amount(Commands.arg(words, 3), 0)
        if tank_cL != Portions.invalid and cur != Portions.invalid and tgt != Portions.invalid and cur > 0 and tgt <= cur {
            Ok((tank_cL * (cur - tgt) + cur / 2) / cur)
        } else {
            Err(NotChange)
        }
    } else {
        Err(NotChange)
    }
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        delta = match (ws.slot_a, ws.slot_b) {
            (Pinned(ea), Pinned(eb)) => match (change_volume_cL(ea.input), change_volume_cL(eb.input)) {
                (Ok(va), Ok(vb)) => {
                    diff = if vb >= va { "+${fixed(vb - va, 100)}" } else { "-${fixed(va - vb, 100)}" }
                    " | Delta volume (B - A): ${diff} L"
                }
                _ => ""
            }
            _ => ""
        }
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}${delta}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

## Snapshot: legacy single-calculation and ws1 workspace forms are unchanged
## when no game run exists (calculator snapshots stay byte-compatible).
## A game run (or a non-default difficulty) appends one "game1 ..." line;
## restore strips and validates it, and any malformed part resets to init.
game_snapshot_line : Model -> Str
game_snapshot_line = |m| {
    if m.game_level == 0 and m.game_difficulty == 1 and m.game_status == 0 and m.game_score == 0 and m.game_prev == "" {
        ""
    } else {
        prev = if m.game_prev == "" { "-" } else { m.game_prev }
        "game1 ${m.game_level.to_str()} ${m.game_difficulty.to_str()} ${m.game_status.to_str()} ${m.game_ppm_tenths.to_str()} ${m.game_moves_left.to_str()} ${m.game_water_left_cL.to_str()} ${m.game_score.to_str()} ${m.game_level_start_score.to_str()} ${prev}"
    }
}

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
    game_line = game_snapshot_line(m)
    if game_line == "" {
        base
    } else if base == "" {
        game_line
    } else {
        "${base}\n${game_line}"
    }
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n")
    last = List.last(parts) ?? ""
    if Str.starts_with(last, "game1 ") {
        base_text = Str.join_with(List.sublist(parts, { start: 0, len: List.len(parts) - 1 }), "\n")
        match restore_base(base_text) {
            Ok(base) => match parse_game_line(last) {
                Ok(game) => {
                    restored = {
                    ..base,
                    game_level: game.level,
                    game_difficulty: game.difficulty,
                    game_status: game.status,
                    game_ppm_tenths: game.ppm,
                    game_moves_left: game.moves,
                    game_water_left_cL: game.water,
                    game_score: game.score,
                    game_level_start_score: game.level_start_score,
                    game_prev: game.prev,
                }
                    if game.level > 0 {
                        { ..restored, message: "Restored Tank Rescue L${game.level.to_str()} (${game_status_word(game.status)}), score ${game.score.to_str()}. ${game_help}" }
                    } else {
                        restored
                    }
                }
                Err(_) => init(0)
            }
            Err(_) => init(0)
        }
    } else {
        match restore_base(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    }
}

restore_base : Str -> Try(Model, [BadSnapshot])
restore_base = |text| {
    if text == "" {
        Ok(init(0))
    } else if Str.starts_with(text, "ws1\n") {
        decode_ws_snapshot(text)
    } else if Str.starts_with(text, "change ") or Str.starts_with(text, "mix ") or Str.starts_with(text, "series ") or Str.starts_with(text, "stock ") {
        next = update(init(0), 1, text)
        if next.ok { Ok(next) } else { Err(BadSnapshot) }
    } else {
        Err(BadSnapshot)
    }
}

parse_game_line : Str -> Try({ level : U64, difficulty : U64, status : U64, ppm : U64, moves : U64, water : U64, score : U64, level_start_score : U64, prev : Str }, [BadSnapshot])
parse_game_line = |line| {
    words = Str.split_on(line, " ")
    if List.len(words) != 10 {
        Err(BadSnapshot)
    } else {
        nums = List.map(List.sublist(words, { start: 1, len: 8 }), parse_game_u64)
        prev_raw = Commands.arg(words, 9)
        prev_ok = if prev_raw == "-" {
            Bool.True
        } else {
            prev_parts = Str.split_on(prev_raw, ",")
            List.len(prev_parts) == 6 and List.all(prev_parts, |part| match parse_game_u64(part) { Ok(_) => Bool.True, Err(_) => Bool.False })
        }
        level = num_at(nums, 0)
        difficulty = num_at(nums, 1)
        status = num_at(nums, 2)
        ppm = num_at(nums, 3)
        moves = num_at(nums, 4)
        water = num_at(nums, 5)
        score = num_at(nums, 6)
        level_start_score = num_at(nums, 7)
        all_nums_ok = List.all(nums, |r| match r { Ok(_) => Bool.True, Err(_) => Bool.False })
        if all_nums_ok and prev_ok and level <= 1000 and difficulty <= 2 and status <= 3 and ppm <= 100000 and moves <= 10 and water <= 100000000 and score <= 100000000 and level_start_score <= score {
            Ok({
                level,
                difficulty,
                status,
                ppm,
                moves,
                water,
                score,
                level_start_score,
                prev: if prev_raw == "-" { "" } else { prev_raw },
            })
        } else {
            Err(BadSnapshot)
        }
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
        if b == 27 or b == 13 {
            out
        } else if b == 9 {
            List.append(out, 32)
        } else if b < 32 and b != 10 {
            out
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

wrap_all_lines : List(Str), U64 -> List(Str)
wrap_all_lines = |src, width| List.fold(src, [], |acc, line| List.concat(acc, wrap_one_line(line, width)))

wrap_one_line : Str, U64 -> List(Str)
wrap_one_line = |line, width| {
    if Str.count_utf8_bytes(line) <= width {
        [line]
    } else {
        chunks = wrap_bytes_step(Str.to_utf8(line), width, [])
        List.map(chunks, Str.from_utf8_lossy)
    }
}

wrap_bytes_step : List(U8), U64, List(List(U8)) -> List(List(U8))
wrap_bytes_step = |bytes, width, acc| {
    len = List.len(bytes)
    if len <= width {
        List.append(acc, bytes)
    } else {
        cut = find_break(bytes, width, width)
        head = List.sublist(bytes, { start: 0, len: cut })
        skip = if cut < len and (List.get(bytes, cut) ?? 0) == 32 { cut + 1 } else { cut }
        tail = List.sublist(bytes, { start: skip, len: len - skip })
        wrap_bytes_step(tail, width, List.append(acc, head))
    }
}

find_break : List(U8), U64, U64 -> U64
find_break = |bytes, pos, fallback| {
    if pos == 0 {
        fallback
    } else if (List.get(bytes, pos - 1) ?? 0) == 32 {
        pos - 1
    } else {
        find_break(bytes, pos - 1, fallback)
    }
}

has_no_esc_and_fits_78 : Str -> Bool
has_no_esc_and_fits_78 = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    fits = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= max_view_cols)
    no_esc and fits
}

## 1. Golden hand calculation: (40-20)/40 = 50%; half of 75 L is 37.50 L.
expect lines(update(init(0), 1, "change 75 40 20")) == ["Nitrate reduction: 50%", "Water change: 37.50 L"]
## 2. Example action matches golden calculation.
expect lines(update(init(0), 1, "example")) == ["Nitrate reduction: 50%", "Water change: 37.50 L"]
## 3. Source-water dilution: (40-20)/(40-10) = 67%; 75 * 20/30 = 50.00 L.
expect lines(update(init(0), 1, "mix 75 40 20 10")) == ["Source water: 10 ppm nitrate", "Effective change: 67%", "Water change: 50.00 L"]
## 4. Reject source nitrate >= target nitrate.
expect !update(init(0), 1, "mix 75 40 20 20").ok
## 5. Sequential partial changes: two 50% changes drop 40 ppm to 10.0 ppm.
expect lines(update(init(0), 1, "series 80 40 50 2")) == ["Each change (50%): 40.00 L", "After 2 changes: 10.0 ppm nitrate", "Total water used: 80.00 L"]
## 6. Stocking guideline band: 100 L / 40 cm = 2.5 L/cm (light bioload).
expect lines(update(init(0), 1, "stock 100 40")) == ["Tank: 100.00 L | Fish length: 40 cm", "Water per cm: 2.5 L/cm", "Guideline band: light bioload (>= 2.0 L/cm)."]
## 7. Invalid change inputs fail cleanly and preserve previous state.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "change 0 40 20")
    m3 = update(m1, 1, "change 75 20 40")
    !m2.ok and !m3.ok and snapshot(m2) == snapshot(m1) and snapshot(m3) == snapshot(m1)
}
## 8. Built-in domain presets by number and name.
expect {
    p1 = update(init(0), 1, "preset 1")
    p4 = update(init(0), 1, "preset cichlid")
    pl = update(p4, 1, "presets")
    p1.ok and lines(p1) == ["Nitrate reduction: 50%", "Water change: 10.00 L"] and
        p4.ok and lines(p4) == ["Nitrate reduction: 67%", "Water change: 160.00 L"] and
        pl.ok and Str.contains(pl.message, "nano") and Str.contains(pl.message, "cichlid")
}
## 9. Unknown preset returns error.
expect !update(init(0), 1, "preset nonexistent").ok
## 10. User-saved preset lifecycle: save, load, delete.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "preset save reef")
    m3 = update(m2, 1, "change 20 50 10")
    m4 = update(m3, 1, "preset load reef")
    m5 = update(m4, 1, "preset del reef")
    m2.ok and m4.ok and lines(m4) == lines(m1) and m5.ok and List.is_empty(Workspace.list_presets(m5.workspace))
}
## 11. Undo and redo walk active state without losing history.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "change 120 30 15")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    ue = update(u0, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    re = update(r2, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and !ue.ok and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2) and !re.ok
}
## 12. Bounded history ring shows newest first and clears cleanly.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "change 120 30 15")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and Str.contains(h3.message, "empty")
}
## 13. Pinned side-by-side comparison with delta volume.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "change 100 40 10")
    m4 = update(m3, 1, "pin")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and Str.contains(cmp.message, "37.50 L") and
        Str.contains(cmp.message, "75.00 L") and Str.contains(cmp.message, "+37.50 L")
}
## 14. Pin clear and empty compare report cleanly.
expect {
    m1 = update(update(init(0), 1, "change 75 40 20"), 1, "pin a")
    cleared = update(m1, 1, "pin clear")
    cmp = update(cleared, 1, "compare")
    cleared.ok and !cmp.ok and Str.contains(cmp.message, "Nothing pinned")
}
## 15. Structured exports: json, csv, md, graph match id-utility-kit helpers.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "preset save main")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(js.message, "id.utility-workspace/v1")
}
## 16. Legacy single-calculation snapshot round-trip.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    snapshot(m1) == "change 75.00 40 20" and restore(snapshot(m1)) == m1
}
## 17. Canonical ws1 snapshot round-trip preserves presets, history, and slots.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "preset save main")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "mix 75 40 20 10")
    m5 = update(m4, 1, "pin b")
    snap = snapshot(m5)
    restored = restore(snap)
    Str.starts_with(snap, "ws1\n") and lines(restored) == lines(m5) and restored.workspace == m5.workspace
}
## 18. Malformed snapshots fall back cleanly to init(0).
expect {
    restore("garbage data") == init(0) and
        restore("ws1\nstate\tchange 10 20 5") == init(0) and
        restore("ws1\ncorrupt\tline") == init(0) and
        restore("change 0 40 20") == init(0)
}
## 19. Escape-free ASCII view (no 0x1B, <= 78 cols) across all major views.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "preset 2")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset 4")
    m4 = update(m3, 1, "pin b")
    m_cmp = update(m4, 1, "compare")
    m_hist = update(m4, 1, "history")
    m_pre = update(m4, 1, "presets")
    m_md = update(m4, 1, "export md")
    has_no_esc_and_fits_78(stdio_view(m0)) and
        has_no_esc_and_fits_78(stdio_view(m1)) and
        has_no_esc_and_fits_78(stdio_view(m_cmp)) and
        has_no_esc_and_fits_78(stdio_view(m_hist)) and
        has_no_esc_and_fits_78(stdio_view(m_pre)) and
        has_no_esc_and_fits_78(stdio_view(m_md)) and
        !List.any(Str.to_utf8(view(m_cmp)), |b| b == 27)
}
## 20. Tank Rescue playthrough: L1 pour 50 wins (40 pts + 166 bonus = 206),
## next escalates to L2 (tap 2.0 ppm), hint gives exact pour 59, win = 528.
expect {
    g0 = update(init(0), 1, "play")
    g1 = update(g0, 1, "pour 50")
    g2 = update(g1, 1, "next")
    hint = update(g2, 1, "hint")
    g3 = update(g2, 1, "pour 59")
    g4 = update(g3, 1, "next")
    g0.ok and g0.game_level == 1 and g0.game_ppm_tenths == 400 and
        g1.game_status == 2 and g1.game_score == 206 and
        g2.game_level == 2 and g2.game_ppm_tenths == 450 and g2.game_score == 206 and
        Str.contains(hint.message, "pour 59") and
        g3.game_status == 2 and g3.game_ppm_tenths == 196 and g3.game_score == 528 and
        g4.game_level == 3 and g4.game_status == 1 and g4.game_score == 528
}
## 21. Lose by wasting moves, pour/next rejected, retry restores level+score.
expect {
    g1 = update(update(update(update(init(0), 1, "play"), 1, "pour 10"), 1, "pour 10"), 1, "pour 10")
    blocked_pour = update(g1, 1, "pour 50")
    blocked_next = update(g1, 1, "next")
    retried = update(g1, 1, "retry")
    g1.game_status == 3 and g1.game_score == 21 and g1.game_ppm_tenths == 292 and
        !blocked_pour.ok and !blocked_next.ok and
        retried.ok and retried.game_level == 1 and retried.game_status == 1 and
        retried.game_score == 0 and retried.game_moves_left == 3 and retried.game_ppm_tenths == 400
}
## 22. Hint is exact on L1; alias pour canonicalises; undo refunds the pour.
expect {
    g0 = update(init(0), 1, "play")
    hint = update(g0, 1, "hint")
    via_alias = update(g0, 1, "medium")
    via_canonical = update(g0, 1, "pour 25")
    undone = update(via_alias, 1, "undo")
    undone_again = update(undone, 1, "undo")
    Str.contains(hint.message, "pour 50") and
        snapshot(via_alias) == snapshot(via_canonical) and
        via_alias.game_ppm_tenths == 300 and via_alias.game_score == 20 and
        undone.ok and undone.game_ppm_tenths == 400 and undone.game_score == 0 and
        undone.game_moves_left == 3 and !undone_again.ok
}
## 23. Invalid pours and over-budget pours fail cleanly, state preserved.
expect {
    g0 = update(init(0), 1, "play")
    bad_zero = update(g0, 1, "pour 0")
    bad_big = update(g0, 1, "pour 76")
    bad_word = update(g0, 1, "pour lots")
    tight = restore("game1 6 1 1 213 2 5920 500 206 6,1,550,3,17920,206")
    over_budget = update(tight, 1, "pour 50")
    !bad_zero.ok and !bad_big.ok and !bad_word.ok and
        snapshot(bad_zero) == snapshot(g0) and snapshot(bad_big) == snapshot(g0) and
        tight.game_level == 6 and !over_budget.ok and
        Str.contains(over_budget.message, "max pour 37") and
        snapshot(over_budget) == snapshot(tight)
}
## 24. Game snapshot round-trips; tampered game lines reset to init.
expect {
    g1 = update(update(init(0), 1, "play"), 1, "pour 25")
    snap = snapshot(g1)
    restored = restore(snap)
    Str.contains(snap, "game1 1 1 1 300 2 6120 20 0 ") and
        snapshot(restored) == snap and restored.game_score == 20 and
        restored.game_ppm_tenths == 300 and
        restore("game1 1 9 1 400 3 7620 0 0 -") == init(0) and
        restore("garbage\ngame1 1 1 1 400 3 7620 0 0 -") == init(0) and
        restore("game1 1 1 1 400") == init(0)
}
## 25. Reset clears the run but preserves chosen difficulty.
expect {
    hard = update(init(0), 1, "play hard")
    cleared = update(hard, 1, "reset")
    replayed = update(cleared, 1, "play")
    hard.game_moves_left == 2 and cleared.game_level == 0 and
        cleared.game_difficulty == 2 and lines(cleared) == [] and
        snapshot(cleared) == "game1 0 2 0 0 0 0 0 0 -" and
        replayed.game_difficulty == 2 and replayed.game_moves_left == 2
}
## 26. Button row in text views; live score line when a calculation covers
## the game; calculator records lines unchanged during a run.
expect {
    g0 = update(init(0), 1, "play")
    calc = update(g0, 1, "change 75 40 20")
    Str.contains(stdio_view(g0), button_row) and has_no_esc_and_fits_78(stdio_view(g0)) and
        lines(calc) == ["Nitrate reduction: 50%", "Water change: 37.50 L"] and
        Str.contains(view(calc), button_row) and
        Str.contains(view(calc), "Tank Rescue L1 score 0")
}
## 27. Aliases canonicalise to tape/history keys (wc/start/large).
expect {
    via_alias = update(init(0), 1, "wc 75 40 20")
    started = update(init(0), 1, "start")
    large = update(started, 1, "large")
    snapshot(via_alias) == "change 75.00 40 20" and
        snapshot(started) == snapshot(update(init(0), 1, "play")) and
        large.game_status == 2 and large.game_score == 206
}
## 28. Game verbs guard cleanly before a run starts / on bad difficulty.
expect {
    !update(init(0), 1, "pour 50").ok and
        !update(init(0), 1, "hint").ok and
        !update(init(0), 1, "next").ok and
        !update(init(0), 1, "retry").ok and
        !update(init(0), 1, "play brutal").ok
}
