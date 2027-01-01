# ABI.md drift-audit note (Run 133, 2026-12-27T18:29:45Z, Refs #20792, Refs #20785).
# Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
# and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
# Scope: pure Roc application core (App.program via Panel.keep_status and App.stdio_program);
# zero low-level FFI exports and zero Roc host ABI shims defined in this module.
# Drift status: none observed at base commit 5573de5ddbcc31c32f4de5697f1e1aaa8762d8d4.
import lib.RocNum
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceLine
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

Mode := [
    None,
    Change({ tank_cL : U64, current_ppm : U64, target_ppm : U64 }),
    SourceMix({ tank_cL : U64, current_ppm : U64, target_ppm : U64, source_ppm : U64 }),
    Series({ tank_cL : U64, current_ppm : U64, pct : U64, steps : U64 }),
    Stock({ tank_cL : U64, fish_cm : U64 }),
].{
    is_eq : Mode, Mode -> Bool
    is_eq = |a, b| match (a, b) {
        (Mode.None, Mode.None) => Bool.True
        (Mode.Change(x), Mode.Change(y)) => x == y
        (Mode.SourceMix(x), Mode.SourceMix(y)) => x == y
        (Mode.Series(x), Mode.Series(y)) => x == y
        (Mode.Stock(x), Mode.Stock(y)) => x == y
        _ => Bool.False
    }
}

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
    ## One-step undo for the last pour:
    ## "level,status,ppm,moves,water,score,debt_paydown" or "" (legacy
    ## snapshots carry the first six fields only, paydown implicitly 0).
    game_prev : Str,
    ## Arcade-quarter state: seed rotates level parameters (0 = legacy),
    ## debt is hint/undo fees owed from future points (survives undo,
    ## retry, play and reset), hints/undos are per-level capped counters,
    ## ease counts loss-easing steps applied to the current level.
    game_seed : U64,
    game_debt : U64,
    game_hints : U64,
    game_undos : U64,
    game_ease : U64,
}

title = "Aquarium Water-Change Calculator"
app_id = "aquarium-stocking"
disclaimer = "Calculation only, not veterinary advice."
help = "Calculation only, not veterinary advice. Try change 75 40 20 (tank L, current ppm, target ppm)."
extra_help = "Also: mix <L> <cur> <tgt> <tap>, series <L> <cur> <pct> <steps>, stock <L> <fish-cm>."
workspace_help = "Workspace: preset <n|name>, preset save|load|del <name>, presets, history [clear], pin [a|b|clear], compare, undo, redo, export csv|md|json|graph."
game_help = "Game: play [easy|normal|hard] starts Tank Rescue; pour <1-75> changes that percent of the tank toward tap-water nitrate. GOAL: reach target ppm before moves/water run out. DANGER: waste raises ppm after each non-winning pour. hint costs debt (max 2/level), undo costs debt (max 1/level, no refund), retry replays, next escalates after a win and eases after a loss. Calculator is locked while playing."
## Share valid commands between semantic actions and the stdio button row.
commands : Model -> List(Str)
commands = |model| {
    if model.game_status == 1 {
        tank_cL = game_tank_cL(model.game_level, model.game_seed)
        max_pct = model.game_water_left_cL * 100 / tank_cL
        pours = List.keep_if([10, 25, 50], |pct| pct <= max_pct)
        pour_labels = if List.is_empty(pours) and max_pct >= 1 {
            ["pour ${max_pct.to_str()}"]
        } else {
            List.map(pours, |pct| "pour ${pct.to_str()}")
        }
        hint_label = if model.game_hints < 2 { ["hint"] } else { [] }
        undo_label = if model.game_prev != "" and model.game_undos < 1 { ["undo"] } else { [] }
        List.concat(pour_labels, List.concat(hint_label, List.concat(undo_label, ["retry", "reset"])))
    } else if model.game_status == 2 or model.game_status == 3 {
        ["next", "retry", "play", "reset"]
    } else {
        ["play", "play easy", "play hard", "change 75 40 20", "reset"]
    }
}

buttons : Model -> Str
buttons = |model| {
    labels = List.map(commands(model), |command| "[${command}]")
    "Buttons: ${Str.join_with(labels, " ")}"
}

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
init = |seed| {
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
    game_seed: seed % 1000003,
    game_debt: 0,
    game_hints: 0,
    game_undos: 0,
    game_ease: 0,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: sanitize_ascii(model.message), ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    actions = List.map(commands(model), |command| {
        label = match command {
            "play" => "Play Tank Rescue"
            "play easy" => "Tank Rescue (easy)"
            "play hard" => "Tank Rescue (hard)"
            "change 75 40 20" => "Try 75 L example"
            "reset" => if model.game_level > 0 { "Return to calculator" } else { "Reset calculator" }
            "next" => "Next level"
            "retry" => "Retry level"
            "hint" => "Hint (+debt)"
            "undo" => "Undo (+debt)"
            _ => "Pour ${List.last(Str.split_on(command, " ")) ?? ""}%"
        }
        { id: command, action: command, label }
    })
    data = panel(model)
    Panel.render(Panel.with_lines(data, List.concat(data.lines, score_lines(model))), actions)
}

## Keep the score visible over a calculation without changing records.
score_lines : Model -> List(Str)
score_lines = |model| {
    if model.game_level > 0 {
        match model.mode {
            Mode.None => []
            _ => ["Tank Rescue L${model.game_level.to_str()} score ${model.game_score.to_str()} | ${game_status_word(model.game_status)} | moves ${model.game_moves_left.to_str()}"]
        }
    } else {
        []
    }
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
    Str.join_with(List.concat(wrapped, List.append(score_lines(model), buttons(model))), "\n")
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    normalized = normalize_input(raw)
    result = if normalized == "reset" {
        ## Setup-preserving reset: difficulty, seed and outstanding hint/
        ## undo debt survive, so reset cannot wipe setup or farm hints.
        { ..init(model.game_seed), game_difficulty: model.game_difficulty, game_debt: model.game_debt, message: "NOTICE: reset. Difficulty, seed and debt ${model.game_debt.to_str()} kept. ${help}" }
    } else if normalized == "example" and model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Calculator locked while Tank Rescue is playing (no oracle). Finish, retry or reset first." }
    } else {
        Commands.dispatch(model, normalized, 160, "${help} ${extra_help} ${game_help} ${workspace_help}", { reset: init, example: |m| apply(m, ["change", "75", "40", "20"]), apply: route })
    }
    ## Every refusal is a loud ERROR and consumes nothing (state, moves,
    ## water, score and debt are exactly as before the refused command).
    if !result.ok and !Str.starts_with(result.message, "ERROR:") {
        { ..result, message: "ERROR: ${result.message}" }
    } else {
        result
    }
}

## Canonicalisation: button brackets, stray punctuation and case are
## stripped/lowered, so "[POUR 50]", "Pour 50" and "pour 50" are the
## same command in the text box, terminal and button deck alike.
normalize_input : Str -> Str
normalize_input = |raw| {
    spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b == 9 { 32 } else { b }))
    tokens = List.keep_if(Str.split_on(spaced, " "), |t| Str.trim(t) != "")
    cleaned = List.map(tokens, |t| lower_ascii(strip_token(t)))
    Str.join_with(List.keep_if(cleaned, |t| t != ""), " ")
}

strip_token : Str -> Str
strip_token = |token| {
    bytes = List.keep_if(Str.to_utf8(Str.trim(token)), |b| b != 91 and b != 93 and b != 40 and b != 41 and b != 44 and b != 59)
    Str.from_utf8_lossy(bytes)
}

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Game verbs and pour-undo first, then workspace, then calculator verbs.
route : Model, List(Str) -> Model
route = |model, raw_words| {
    words = canonical_words(raw_words)
    verb = Commands.arg(words, 0)
    if model.game_status == 1 and (verb == "change" or verb == "mix" or verb == "series" or verb == "stock" or verb == "preset" or verb == "example" or verb == "history" or verb == "presets" or verb == "pin" or verb == "compare" or verb == "redo" or verb == "export" or (verb == "undo" and model.game_prev == "")) {
        ## The calculator is an exact-pour oracle, so it is locked
        ## mid-round; the refusal consumes no move, water or debt.
        { ..model, ok: Bool.False, message: "Calculator locked while Tank Rescue is playing (no oracle). Finish, retry or reset first." }
    } else if verb == "play" or verb == "pour" or verb == "hint" or verb == "retry" or verb == "next" {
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
    if verb == "game" or verb == "start" or verb == "new" {
        List.concat(["play"], rest)
    } else if verb == "restart" or verb == "again" {
        ["retry"]
    } else if verb == "continue" {
        ["next"]
    } else if verb == "tip" {
        ["hint"]
    } else if verb == "back" {
        ["undo"]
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

## Seed 0 is the legacy parameter set. Any other seed rotates tank,
## start ppm and tap ppm deterministically per level, so a memorised
## pour does not farm every run and next levels re-rotate.
game_tank_cL : U64, U64 -> U64
game_tank_cL = |level, seed| (40 + 20 * level) * 100 + (if seed == 0 { 0 } else { ((seed + level) % 3) * 1000 })

game_start_tenths : U64, U64 -> U64
game_start_tenths = |level, seed| 350 + 50 * RocNum.min_u64(level, 4) + (if seed == 0 { 0 } else { ((seed + level * 7) % 5) * 25 })

game_target_tenths : U64
game_target_tenths = 200

game_source_tenths : U64, U64 -> U64
game_source_tenths = |level, seed| if level == 0 { 0 } else { RocNum.min_u64((level - 1) * 20, 100) + (if seed == 0 { 0 } else { ((seed + level) % 3) * 10 }) }

## Waste drift after a non-winning pour (tenths of ppm): the DANGER
## that makes dithering with small pours lose at higher levels.
game_drift_tenths : U64 -> U64
game_drift_tenths = |level| RocNum.min_u64(if level == 0 { 0 } else { level - 1 }, 4) * 2

game_budget_eased_cL : U64, U64, U64, U64 -> U64
game_budget_eased_cL = |level, difficulty, seed, ease| game_budget_cL(level, difficulty, seed) * (100 + 20 * ease) / 100

game_moves_eased : U64, U64 -> U64
game_moves_eased = |difficulty, ease| game_moves_total(difficulty) + ease

## Points first pay outstanding hint/undo debt; only the remainder
## lands in the score. Fees only ever add debt, never refund.
award_points : Model, U64 -> Model
award_points = |model, points| {
    paid = RocNum.min_u64(model.game_debt, points)
    { ..model, game_score: model.game_score + (points - paid), game_debt: model.game_debt - paid }
}

game_grade : Model -> Str
game_grade = |model| {
    if model.game_status == 2 {
        if model.game_hints == 0 and model.game_debt == 0 and model.game_undos == 0 and model.game_moves_left >= 1 {
            "S"
        } else if model.game_debt == 0 and model.game_hints <= 1 {
            "A"
        } else if model.game_debt <= 25 {
            "B"
        } else if model.game_debt <= 75 {
            "C"
        } else {
            "D"
        }
    } else if model.game_status == 3 {
        if model.game_ppm_tenths <= 260 { "E" } else { "F" }
    } else {
        "-"
    }
}

game_moves_total : U64 -> U64
game_moves_total = |difficulty| if difficulty == 0 { 4 } else if difficulty == 2 { 2 } else { 3 }

game_budget_cL : U64, U64, U64 -> U64
game_budget_cL = |level, difficulty, seed| {
    pct = 130 - 3 * RocNum.min_u64(level, 10)
    base = game_tank_cL(level, seed) * pct / 100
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
            "Won! Grade ${game_grade(model)}. next escalates, retry beats score."
        } else if model.game_status == 3 {
            "Lost. Grade ${game_grade(model)}. next eases this level, retry replays."
        } else {
            "pour <1-75>; hint costs debt (max 2), undo costs debt (max 1)."
        }
        [
            "Tank Rescue L${model.game_level.to_str()}: ${fixed(model.game_ppm_tenths, 10)} -> target ${fixed(game_target_tenths, 10)} ppm (tap ${fixed(game_source_tenths(model.game_level, model.game_seed), 10)} ppm)",
            "GOAL: <= ${fixed(game_target_tenths, 10)} ppm before moves/water end.",
            "DANGER: waste +${fixed(game_drift_tenths(model.game_level), 10)} ppm after each non-winning pour.",
            "Moves: ${model.game_moves_left.to_str()} | Water: ${fixed(model.game_water_left_cL, 100)} L | Score: ${model.game_score.to_str()} | Debt: ${model.game_debt.to_str()}",
            status_line,
        ]
    }
}

start_level : Model, U64, U64, U64, Str, U64 -> Model
start_level = |model, level, difficulty, score, verb_word, ease| {
    tank_cL = game_tank_cL(level, model.game_seed)
    budget_cL = game_budget_eased_cL(level, difficulty, model.game_seed, ease)
    moves = game_moves_eased(difficulty, ease)
    {
        ..model,
        mode: Mode.None,
        ok: Bool.True,
        game_level: level,
        game_difficulty: difficulty,
        game_status: 1,
        game_ppm_tenths: game_start_tenths(level, model.game_seed),
        game_moves_left: moves,
        game_water_left_cL: budget_cL,
        game_score: score,
        game_level_start_score: score,
        game_prev: "",
        game_hints: 0,
        game_undos: 0,
        game_ease: ease,
        message: "${verb_word} Tank Rescue L${level.to_str()} (${game_difficulty_word(difficulty)}): ${fixed(tank_cL, 100)} L tank at ${fixed(game_start_tenths(level, model.game_seed), 10)} ppm, tap ${fixed(game_source_tenths(level, model.game_seed), 10)} ppm. GOAL <= ${fixed(game_target_tenths, 10)} ppm in ${moves.to_str()} pours with ${fixed(budget_cL, 100)} L. DANGER waste +${fixed(game_drift_tenths(level), 10)} ppm per non-winning pour. Debt owed: ${model.game_debt.to_str()}.",
    }
}

apply_game : Model, List(Str) -> Model
apply_game = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "play" {
        arg = Commands.arg(words, 1)
        if List.len(words) == 1 {
            start_level(model, 1, model.game_difficulty, 0, "New run:", 0)
        } else if List.len(words) == 2 and arg == "easy" {
            start_level(model, 1, 0, 0, "New run:", 0)
        } else if List.len(words) == 2 and arg == "normal" {
            start_level(model, 1, 1, 0, "New run:", 0)
        } else if List.len(words) == 2 and arg == "hard" {
            start_level(model, 1, 2, 0, "New run:", 0)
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
            start_level(model, model.game_level, model.game_difficulty, model.game_level_start_score, "Retry (debt kept):", model.game_ease)
        }
    } else if verb == "next" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use next with no arguments." }
        } else if model.game_level == 0 {
            { ..model, ok: Bool.False, message: "No Tank Rescue run yet. Type play to start level 1." }
        } else if model.game_status == 3 {
            ## Loss does not dead-end: next retries the same level eased
            ## (+1 move, +20% water per ease, max 3), score rewound to
            ## the level start, debt kept.
            ease = RocNum.min_u64(model.game_ease + 1, 3)
            start_level(model, model.game_level, model.game_difficulty, model.game_level_start_score, "Eased retry (ease ${ease.to_str()}):", ease)
        } else if model.game_status != 2 {
            { ..model, ok: Bool.False, message: "Win this level first (reach <= ${fixed(game_target_tenths, 10)} ppm), then type next." }
        } else {
            start_level(model, model.game_level + 1, model.game_difficulty, model.game_score, "Next level (harder):", 0)
        }
    } else {
        { ..model, ok: Bool.False, message: game_help }
    }
}

## Smallest whole percent pour that reaches the target in one pour.
game_needed_pct : Model -> U64
game_needed_pct = |model| {
    cur = model.game_ppm_tenths
    source = game_source_tenths(model.game_level, model.game_seed)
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
        { ..model, ok: Bool.True, message: "Already won (grade ${game_grade(model)}). Type next to escalate, or retry to beat your score." }
    } else if model.game_status == 3 {
        { ..model, ok: Bool.True, message: "Level lost (grade ${game_grade(model)}). Type next to ease it or retry to replay; hints are sold only while playing." }
    } else if model.game_hints >= 2 {
        { ..model, ok: Bool.False, message: "Hint cap reached for this level (2). No debt charged; pour, undo or retry." }
    } else {
        ## Costed, capped oracle: first hint 25 debt, second 50. Debt
        ## is paid from future points and survives undo/retry/play/reset.
        cost = if model.game_hints == 0 { 25 } else { 50 }
        charged = { ..model, game_hints: model.game_hints + 1, game_debt: model.game_debt + cost }
        needed = game_needed_pct(model)
        max_pct = model.game_water_left_cL * 100 / game_tank_cL(model.game_level, model.game_seed)
        msg = if needed > 75 {
            "NOTICE: hint bought for ${cost.to_str()} debt (owed ${charged.game_debt.to_str()}). Even pour 75 cannot reach ${fixed(game_target_tenths, 10)} ppm in one pour; pour 75 now. Moves left: ${model.game_moves_left.to_str()}."
        } else if needed > max_pct {
            "NOTICE: hint bought for ${cost.to_str()} debt (owed ${charged.game_debt.to_str()}). Winning needs pour ${needed.to_str()}, but only ${fixed(model.game_water_left_cL, 100)} L left (max pour ${max_pct.to_str()}). undo (debt fee) or retry."
        } else if model.game_moves_left == 1 {
            "NOTICE: hint bought for ${cost.to_str()} debt (owed ${charged.game_debt.to_str()}). Last move - pour ${needed.to_str()} exactly reaches the target; smaller loses, bigger wastes water bonus."
        } else {
            "NOTICE: hint bought for ${cost.to_str()} debt (owed ${charged.game_debt.to_str()}). pour ${needed.to_str()} reaches <= ${fixed(game_target_tenths, 10)} ppm in one pour. A smaller pour now can still win and may save water, but waste adds +${fixed(game_drift_tenths(model.game_level), 10)} ppm."
        }
        { ..charged, ok: Bool.True, message: msg }
    }
}

## The trailing field is how much of the pour's points (plus win bonus,
## on a winning pour) went to paying down debt instead of score. Undo
## rewinds score, so it must also reverse that paydown -- otherwise a
## hint's debt could be farmed away by pouring and undoing the pour.
encode_game_prev : Model, U64 -> Str
encode_game_prev = |model, debt_paydown| "${model.game_level.to_str()},${model.game_status.to_str()},${model.game_ppm_tenths.to_str()},${model.game_moves_left.to_str()},${model.game_water_left_cL.to_str()},${model.game_score.to_str()},${debt_paydown.to_str()}"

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
    if (List.len(parts) == 6 or List.len(parts) == 7) and List.all(parsed, |r| match r { Ok(_) => Bool.True, Err(_) => Bool.False }) {
        level = num_at(parsed, 0)
        status = num_at(parsed, 1)
        ppm = num_at(parsed, 2)
        moves = num_at(parsed, 3)
        water = num_at(parsed, 4)
        score = num_at(parsed, 5)
        ## Reverse the undone pour's debt paydown (its points are being
        ## rewound with the score), then add the 15 undo fee. Fees
        ## charged after the pour stay in model.game_debt untouched.
        debt_paydown = if List.len(parts) == 7 { num_at(parsed, 6) } else { 0 }
        debt_after = model.game_debt + debt_paydown + 15
        if model.game_undos >= 1 {
            { ..model, ok: Bool.False, message: "Undo cap reached for this level (1). No debt charged." }
        } else {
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
                game_undos: model.game_undos + 1,
                game_debt: debt_after,
                message: "NOTICE: undid last pour for 15 debt (owed ${debt_after.to_str()}, no refund of hint debt): back to ${fixed(ppm, 10)} ppm, score ${score.to_str()}, ${moves.to_str()} moves and ${fixed(water, 100)} L left.",
            }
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
    tank_cL = game_tank_cL(model.game_level, model.game_seed)
    if model.game_level == 0 {
        { ..model, ok: Bool.False, message: "No Tank Rescue run yet. Type play to start level 1, then pour <1-75>." }
    } else if model.game_status == 2 {
        { ..model, ok: Bool.False, message: "Level already won. Type next for level ${(model.game_level + 1).to_str()}, or retry to beat your score." }
    } else if model.game_status == 3 {
        { ..model, ok: Bool.False, message: "Level lost. Type retry to replay it at score ${model.game_level_start_score.to_str()}, or play for a new run." }
    } else if List.len(words) != 2 or pct == Portions.invalid or pct == 0 or pct > 75 {
        { ..model, ok: Bool.False, message: "Use pour <1-75>: percent of the tank to change, e.g. pour 25. Nothing consumed." }
    } else {
        used_cL = tank_cL * pct / 100
        if used_cL > model.game_water_left_cL {
            max_pct = model.game_water_left_cL * 100 / tank_cL
            { ..model, ok: Bool.False, message: "Not enough water left: ${fixed(model.game_water_left_cL, 100)} L (max pour ${max_pct.to_str()}). Nothing consumed. Try pour ${max_pct.to_str()}, hint (debt), or undo (debt)." }
        } else {
            source = game_source_tenths(model.game_level, model.game_seed)
            cur = model.game_ppm_tenths
            next_ppm = source + ((cur - source) * (100 - pct) + 50) / 100
            reduction = cur - next_ppm
            mult = game_score_mult(model.game_difficulty)
            points = reduction / 5 * mult
            moves_after = model.game_moves_left - 1
            water_after = model.game_water_left_cL - used_cL
            awarded = award_points(model, points)
            score_after = awarded.game_score
            drifted_ppm = if next_ppm <= game_target_tenths { next_ppm } else { next_ppm + game_drift_tenths(model.game_level) }
            base = {
                ..awarded,
                mode: Mode.None,
                ok: Bool.True,
                game_ppm_tenths: drifted_ppm,
                game_moves_left: moves_after,
                game_water_left_cL: water_after,
                game_prev: encode_game_prev(model, model.game_debt - awarded.game_debt),
            }
            if next_ppm <= game_target_tenths {
                bonus = (100 * model.game_level + moves_after * 10 + water_after / 100) * mult
                win_awarded = award_points(base, bonus)
                overshoot = if next_ppm + 50 < game_target_tenths {
                    " Overshot well below target: a smaller pour keeps more water bonus."
                } else {
                    ""
                }
                ## Win bonus pays debt too, so the undo record carries
                ## the pour's total paydown (points + bonus).
                won = { ..win_awarded, game_status: 2, game_prev: encode_game_prev(model, model.game_debt - win_awarded.game_debt) }
                {
                    ..won,
                    message: "Won L${model.game_level.to_str()}! Grade ${game_grade(won)}. Poured ${pct.to_str()}%: ${fixed(cur, 10)} -> ${fixed(next_ppm, 10)} ppm (target ${fixed(game_target_tenths, 10)}). +${points.to_str()} pts, win bonus +${bonus.to_str()} (debt paid first, owed ${won.game_debt.to_str()}). Score ${won.game_score.to_str()}.${overshoot} Type next to escalate to level ${(model.game_level + 1).to_str()}.",
                }
            } else if moves_after == 0 or water_after < tank_cL / 100 {
                lost = { ..base, game_status: 3, game_score: score_after }
                {
                    ..lost,
                    message: "Lost L${model.game_level.to_str()}. Grade ${game_grade(lost)}: poured ${pct.to_str()}% to ${fixed(drifted_ppm, 10)} ppm, still above ${fixed(game_target_tenths, 10)} ppm with no moves/water left. Score ${score_after.to_str()}, debt owed ${lost.game_debt.to_str()}. Type next to ease this level or retry (score back to ${model.game_level_start_score.to_str()}, debt kept).",
                }
            } else {
                warning = if moves_after == 1 {
                    " Last move: a hint (debt) can name the winning pour."
                } else {
                    ""
                }
                {
                    ..base,
                    game_status: 1,
                    game_score: score_after,
                    message: "Poured ${pct.to_str()}%: ${fixed(cur, 10)} -> ${fixed(drifted_ppm, 10)} ppm (target ${fixed(game_target_tenths, 10)}, waste included). +${points.to_str()} pts (debt paid first, owed ${base.game_debt.to_str()}), score ${score_after.to_str()}. Moves ${moves_after.to_str()}, water ${fixed(water_after, 100)} L left.${warning}",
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
                game_seed: model.game_seed,
                game_debt: model.game_debt,
                game_hints: model.game_hints,
                game_undos: model.game_undos,
                game_ease: model.game_ease,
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
    match WorkspaceLine.pin_auto(model.workspace, List.len(words), slot, active_entry(model)) {
        Cleared(workspace) => { ..model, workspace, ok: Bool.True, message: "Cleared comparison slots." }
        BadArguments => { ..model, ok: Bool.False, message: "Use pin, pin a, pin b, or pin clear." }
        MissingActive => { ..model, ok: Bool.False, message: "Run a calculation before pinning a slot." }
        Placed(workspace, label, entry) => { ..model, workspace, ok: Bool.True, message: "Pinned slot ${label}: ${entry.input} (${entry.summary})." }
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
## A game run (or non-default difficulty/seed/debt) appends one "game2 ..."
## line; legacy "game1 ..." lines still restore (seed/debt/hints/undos/
## ease default to 0). Restore validates reachable state, so forged
## scores, impossible ppm/moves/water, inconsistent undo records and
## status/ppm contradictions reset to init instead of loading.
game_snapshot_line : Model -> Str
game_snapshot_line = |m| {
    if m.game_level == 0 and m.game_difficulty == 1 and m.game_status == 0 and m.game_score == 0 and m.game_prev == "" and m.game_seed == 0 and m.game_debt == 0 {
        ""
    } else {
        prev = if m.game_prev == "" { "-" } else { m.game_prev }
        "game2 ${m.game_level.to_str()} ${m.game_difficulty.to_str()} ${m.game_status.to_str()} ${m.game_ppm_tenths.to_str()} ${m.game_moves_left.to_str()} ${m.game_water_left_cL.to_str()} ${m.game_score.to_str()} ${m.game_level_start_score.to_str()} ${prev} ${m.game_seed.to_str()} ${m.game_debt.to_str()} ${m.game_hints.to_str()} ${m.game_undos.to_str()} ${m.game_ease.to_str()}"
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
    if Str.starts_with(last, "game1 ") or Str.starts_with(last, "game2 ") {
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
                    game_seed: game.seed,
                    game_debt: game.debt,
                    game_hints: game.hints,
                    game_undos: game.undos,
                    game_ease: game.ease,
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

GameSnapshot : { level : U64, difficulty : U64, status : U64, ppm : U64, moves : U64, water : U64, score : U64, level_start_score : U64, prev : Str, seed : U64, debt : U64, hints : U64, undos : U64, ease : U64 }

parse_game_line : Str -> Try(GameSnapshot, [BadSnapshot])
parse_game_line = |line| {
    words = Str.split_on(line, " ")
    is_v2 = Commands.arg(words, 0) == "game2"
    if (is_v2 and List.len(words) != 15) or (!is_v2 and List.len(words) != 10) {
        Err(BadSnapshot)
    } else {
        nums = List.map(List.sublist(words, { start: 1, len: 8 }), parse_game_u64)
        extra = if is_v2 { List.map(List.sublist(words, { start: 10, len: 5 }), parse_game_u64) } else { [Ok(0), Ok(0), Ok(0), Ok(0), Ok(0)] }
        prev_raw = Commands.arg(words, 9)
        game = {
            level: num_at(nums, 0),
            difficulty: num_at(nums, 1),
            status: num_at(nums, 2),
            ppm: num_at(nums, 3),
            moves: num_at(nums, 4),
            water: num_at(nums, 5),
            score: num_at(nums, 6),
            level_start_score: num_at(nums, 7),
            prev: if prev_raw == "-" { "" } else { prev_raw },
            seed: num_at(extra, 0),
            debt: num_at(extra, 1),
            hints: num_at(extra, 2),
            undos: num_at(extra, 3),
            ease: num_at(extra, 4),
        }
        all_nums_ok = List.all(List.concat(nums, extra), |r| match r { Ok(_) => Bool.True, Err(_) => Bool.False })
        if all_nums_ok and game_snapshot_reachable(game) {
            Ok(game)
        } else {
            Err(BadSnapshot)
        }
    }
}

## Reachable-state validation: every field must be producible by play.
game_snapshot_reachable : GameSnapshot -> Bool
game_snapshot_reachable = |g| {
    basics = g.level <= 1000 and g.difficulty <= 2 and g.status <= 3 and g.seed < 1000003 and g.debt <= 100000 and g.hints <= 2 and g.undos <= 1 and g.ease <= 3 and g.level_start_score <= g.score
    if !basics {
        Bool.False
    } else if g.level == 0 {
        g.status == 0 and g.ppm == 0 and g.moves == 0 and g.water == 0 and g.score == 0 and g.level_start_score == 0 and g.prev == "" and g.hints == 0 and g.undos == 0 and g.ease == 0
    } else {
        tank_cL = game_tank_cL(g.level, g.seed)
        budget = game_budget_eased_cL(g.level, g.difficulty, g.seed, g.ease)
        moves_total = game_moves_eased(g.difficulty, g.ease)
        start_ppm = game_start_tenths(g.level, g.seed)
        source = game_source_tenths(g.level, g.seed)
        mult = game_score_mult(g.difficulty)
        max_gain = (start_ppm - source) / 5 * mult + (100 * g.level + moves_total * 10 + budget / 100) * mult + 10
        ppm_ok = g.ppm >= source and g.ppm <= start_ppm + game_drift_tenths(g.level) * moves_total
        status_ok = if g.status == 2 {
            g.ppm <= game_target_tenths
        } else if g.status == 3 {
            g.ppm > game_target_tenths and (g.moves == 0 or g.water < tank_cL / 100)
        } else if g.status == 1 {
            g.ppm > game_target_tenths and g.moves >= 1 and g.water >= tank_cL / 100
        } else {
            Bool.False
        }
        prev_ok = if g.prev == "" {
            Bool.True
        } else {
            parts = Str.split_on(g.prev, ",")
            parsed = List.map(parts, parse_game_u64)
            if (List.len(parts) == 6 or List.len(parts) == 7) and List.all(parsed, |r| match r { Ok(_) => Bool.True, Err(_) => Bool.False }) {
                used = if num_at(parsed, 4) > g.water { num_at(parsed, 4) - g.water } else { 0 }
                ## A pour cannot pay down more debt than the points and
                ## bonus it could possibly have earned.
                debt_paydown = if List.len(parts) == 7 { num_at(parsed, 6) } else { 0 }
                num_at(parsed, 0) == g.level and num_at(parsed, 1) == 1 and
                    num_at(parsed, 2) >= source and num_at(parsed, 2) <= start_ppm + game_drift_tenths(g.level) * moves_total and
                    num_at(parsed, 2) > game_target_tenths and
                    num_at(parsed, 3) == g.moves + 1 and num_at(parsed, 3) <= moves_total and
                    num_at(parsed, 4) <= budget and used >= tank_cL / 100 and used * 100 <= tank_cL * 75 and
                    num_at(parsed, 5) >= g.level_start_score and num_at(parsed, 5) <= g.score and
                    debt_paydown <= max_gain
            } else {
                Bool.False
            }
        }
        status_ok and ppm_ok and prev_ok and g.moves <= moves_total and g.water <= budget and
            g.score - g.level_start_score <= max_gain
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
        Str.contains(hint.message, "pour 59") and hint.game_debt == 25 and hint.game_hints == 1 and
        g3.game_status == 2 and g3.game_ppm_tenths == 196 and g3.game_score == 528 and
        g4.game_level == 3 and g4.game_status == 1 and g4.game_score == 528
}
## 21. Lose by wasting moves; pour refused, next eases, retry restores.
expect {
    g1 = update(update(update(update(init(0), 1, "play"), 1, "pour 10"), 1, "pour 10"), 1, "pour 10")
    blocked_pour = update(g1, 1, "pour 50")
    eased_next = update(g1, 1, "next")
    retried = update(g1, 1, "retry")
    g1.game_status == 3 and g1.game_score == 21 and g1.game_ppm_tenths == 292 and
        !blocked_pour.ok and Str.starts_with(blocked_pour.message, "ERROR:") and
        eased_next.ok and eased_next.game_level == 1 and eased_next.game_status == 1 and
        eased_next.game_ease == 1 and eased_next.game_moves_left == 4 and eased_next.game_score == 0 and
        retried.ok and retried.game_level == 1 and retried.game_status == 1 and
        retried.game_score == 0 and retried.game_moves_left == 3 and retried.game_ppm_tenths == 400
}
## 22. Hint is exact but debt-costed; alias canonicalises; undo fees debt.
expect {
    g0 = update(init(0), 1, "play")
    hint = update(g0, 1, "hint")
    via_alias = update(g0, 1, "medium")
    via_canonical = update(g0, 1, "pour 25")
    undone = update(via_alias, 1, "undo")
    undone_again = update(undone, 1, "undo")
    Str.contains(hint.message, "pour 50") and hint.game_debt == 25 and
        snapshot(via_alias) == snapshot(via_canonical) and
        via_alias.game_ppm_tenths == 300 and via_alias.game_score == 20 and
        undone.ok and undone.game_ppm_tenths == 400 and undone.game_score == 0 and
        undone.game_debt == 15 and undone.game_undos == 1 and
        undone.game_moves_left == 3 and !undone_again.ok
}
## 23. Invalid pours and over-budget pours fail cleanly, state preserved.
expect {
    g0 = update(init(0), 1, "play")
    bad_zero = update(g0, 1, "pour 0")
    bad_big = update(g0, 1, "pour 76")
    bad_word = update(g0, 1, "pour lots")
    tight = restore("game1 6 1 1 221 2 5920 271 206 6,1,550,3,17920,206")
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
    Str.contains(snap, "game2 1 1 1 300 2 6120 20 0 1,1,400,3,7620,0,0 0 0 0 0 0") and
        snapshot(restored) == snap and restored.game_score == 20 and
        restored.game_ppm_tenths == 300 and
        restore("game1 1 9 1 400 3 7620 0 0 -") == init(0) and
        restore("garbage\ngame1 1 1 1 400 3 7620 0 0 -") == init(0) and
        restore("game1 1 1 1 400") == init(0) and
        restore("game1 1 1 1 400 3 7620 0 0 -").game_ppm_tenths == 400 and
        restore("game2 1 1 2 400 3 7620 9999 0 - 0 0 0 0 0") == init(0) and
        restore("game2 1 1 1 100 3 7620 0 0 - 0 0 0 0 0") == init(0) and
        restore("game2 1 1 1 300 2 6120 20 0 1,1,400,2,7620,0 0 0 0 0 0") == init(0) and
        restore("game2 1 1 1 300 2 6120 20 0 - 0 0 9 0 0") == init(0)
}
## 25. Reset clears the run but preserves chosen difficulty.
expect {
    hard = update(init(0), 1, "play hard")
    cleared = update(hard, 1, "reset")
    replayed = update(cleared, 1, "play")
    hard.game_moves_left == 2 and cleared.game_level == 0 and
        cleared.game_difficulty == 2 and lines(cleared) == [] and
        snapshot(cleared) == "game2 0 2 0 0 0 0 0 0 - 0 0 0 0 0" and
        replayed.game_difficulty == 2 and replayed.game_moves_left == 2
}
## 26. State-aware verbatim Buttons; calculator oracle locked mid-round
## (refusal consumes nothing); records stay calculator-shaped when idle.
expect {
    idle = init(0)
    g0 = update(idle, 1, "play")
    calc = update(g0, 1, "change 75 40 20")
    oracle = update(g0, 1, "mix 60 40 20 0")
    Str.contains(stdio_view(idle), "Buttons: [play] [play easy] [play hard]") and
        Str.contains(stdio_view(g0), "Buttons: [pour 10] [pour 25] [pour 50] [hint] [retry] [reset]") and
        has_no_esc_and_fits_78(stdio_view(g0)) and
        !calc.ok and !oracle.ok and Str.starts_with(calc.message, "ERROR:") and
        snapshot(calc) == snapshot(g0) and snapshot(oracle) == snapshot(g0) and
        Str.contains(view(g0), "GOAL:") and Str.contains(view(g0), "DANGER:")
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
## 29. Button-label commands verbatim (brackets/case canonicalised) win
## to completion with grade S; invalid input is a loud ERROR, no consume.
expect {
    g0 = update(init(0), 1, "[play]")
    bad = update(g0, 1, "[pour lots]")
    g1 = update(g0, 1, "[POUR 50]")
    g0.ok and g0.game_status == 1 and !bad.ok and
        Str.starts_with(bad.message, "ERROR:") and snapshot(bad) == snapshot(g0) and
        g1.game_status == 2 and g1.game_score == 206 and game_grade(g1) == "S" and
        Str.contains(g1.message, "Grade S") and
        Str.contains(stdio_view(g1), "Buttons: [next] [retry] [play] [reset]")
}
## 30. Lose to completion via buttons, grade F, next eases (not dead-end),
## and the eased level is then winnable.
expect {
    g0 = update(init(0), 1, "[play]")
    g1 = update(update(update(g0, 1, "[pour 10]"), 1, "[pour 10]"), 1, "[pour 10]")
    eased = update(g1, 1, "[next]")
    won = update(eased, 1, "[pour 50]")
    g1.game_status == 3 and game_grade(g1) == "F" and
        Str.contains(stdio_view(g1), "Buttons: [next] [retry] [play] [reset]") and
        eased.game_status == 1 and eased.game_moves_left == 4 and
        eased.game_water_left_cL > g0.game_water_left_cL and
        won.game_status == 2
}
## 31. Hint cap + escalating debt; debt survives retry, play and reset,
## and future points pay it before scoring.
expect {
    g0 = update(init(0), 1, "play")
    h1 = update(g0, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    retried = update(h2, 1, "retry")
    replayed = update(h2, 1, "play")
    cleared = update(h2, 1, "reset")
    won = update(h2, 1, "pour 50")
    h1.game_debt == 25 and h2.game_debt == 75 and !h3.ok and h3.game_debt == 75 and
        retried.game_debt == 75 and replayed.game_debt == 75 and cleared.game_debt == 75 and
        cleared.game_level == 0 and won.game_status == 2 and won.game_debt == 0 and
        won.game_score == 206 - 75
}
## 32. Undo is capped and non-refunding: hint debt stays, fee is added,
## and a second undo in the level is refused without charge. Arithmetic:
## hint debt 25; pour 25 earns 20 pts, paying debt down to 5; undo
## reverses that paydown and adds its 15 fee (25 + 15 = 40, not 20);
## pouring 25 again earns 20 pts paying debt to 20; the refused second
## undo consumes nothing, so debt and snapshot stay exactly as poured2.
expect {
    g0 = update(init(0), 1, "play")
    h1 = update(g0, 1, "hint")
    poured = update(h1, 1, "pour 25")
    undone = update(poured, 1, "undo")
    poured2 = update(undone, 1, "pour 25")
    undone2 = update(poured2, 1, "undo")
    undone.ok and undone.game_ppm_tenths == 400 and undone.game_score == 0 and
        undone.game_debt == 40 and undone.game_hints == 1 and
        poured2.game_debt == 20 and
        !undone2.ok and undone2.game_debt == 20 and snapshot(undone2) == snapshot(poured2)
}
## 33. Seed rotation: seed 0 is the legacy level, other seeds rotate
## start/tap/tank deterministically and survive snapshot + reset.
expect {
    legacy = update(init(0), 1, "play")
    seeded = update(init(7), 1, "play")
    seeded2 = update(init(7), 1, "play")
    restored = restore(snapshot(seeded))
    cleared = update(seeded, 1, "reset")
    legacy.game_ppm_tenths == 400 and seeded.game_seed == 7 and
        seeded.game_ppm_tenths != 400 and snapshot(seeded) == snapshot(seeded2) and
        snapshot(restored) == snapshot(seeded) and cleared.game_seed == 7 and
        update(cleared, 1, "play").game_ppm_tenths == seeded.game_ppm_tenths
}
## 34. Waste drift punishes dithering past L1; calculator works again
## once the round is over.
expect {
    g0 = update(update(init(0), 1, "play"), 1, "pour 50")
    l2 = update(g0, 1, "next")
    small = update(l2, 1, "pour 10")
    calc_after = update(g0, 1, "change 75 40 20")
    l2.game_ppm_tenths == 450 and small.game_ppm_tenths == 409 and
        calc_after.ok and lines(calc_after) == ["Nitrate reduction: 50%", "Water change: 37.50 L"]
}


## Automatic pin fills A then B; bad input leaves both slots unchanged.
expect {
    ready = update(init(0), 1, "change 75 40 20")
    first = update(ready, 1, "pin")
    second = update(first, 1, "pin")
    bad = update(second, 1, "pin invalid")
    Str.starts_with(first.message, "Pinned slot A:") and
        Str.starts_with(second.message, "Pinned slot B:") and
        Workspace.has_comparison(second.workspace) and
        !bad.ok and bad.workspace == second.workspace
}
