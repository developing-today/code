import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "buy", action: "buy", label: "Buy" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "score", action: "score", label: "Score" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Goal: clear 8 jobs per round by buying the exact box count. play starts; buy <boxes> (or + / - then buy) commits; hint costs award points; undo takes back one move; score shows the live score; next after a win starts a harder round with your score carried over, after a loss it retries the round; quit leaves the game. Calculator: use 0 for no extra material or 10 for 10% extra. Round the extra percent to a whole number. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    length_ft : U64,
    width_ft : U64,
    coverage : U64,
    price : U64,
    extra : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_pick : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    game_round : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    prev_round : U64,
    has_prev : Bool,
}

title = "Floor Pack"
app_id = "floor-pack"
help = "Play the 8-job challenge with play, or enter length and width in feet, sq ft per box, price per box and extra percent. Try floor 15 12 20 36.50 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    length_ft: 0,
    width_ft: 0,
    coverage: 0,
    price: 0,
    extra: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    game_round: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    prev_round: 1,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["floor", "15", "12", "20", "36.50", "10"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { handle_undo(model, words) }
    "[undo]" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { handle_undo(model, ["undo"]) }
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    "play" => handle_next(model, words)
    "[play]" => handle_next(model, ["play"])
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "[next]" => handle_next(model, ["next"])
    "again" => handle_next(model, words)
    "restart" => handle_next(model, words)
    "buy" => handle_buy(model, words)
    "[buy]" => handle_buy(model, ["buy"])
    "guess" => handle_buy(model, words)
    "order" => handle_buy(model, words)
    "enter" => handle_buy(model, ["buy"])
    "go" => handle_buy(model, ["buy"])
    "submit" => handle_buy(model, ["buy"])
    "hint" => handle_hint(model, words)
    "[hint]" => handle_hint(model, ["hint"])
    "clue" => handle_hint(model, words)
    "+" => adjust_cmd(model, words, Bool.True)
    "[+]" => adjust_cmd(model, ["+"], Bool.True)
    "up" => adjust_cmd(model, words, Bool.True)
    "arrowup" => adjust_cmd(model, words, Bool.True)
    "right" => adjust_cmd(model, words, Bool.True)
    "[right]" => adjust_cmd(model, ["right"], Bool.True)
    "arrowright" => adjust_cmd(model, words, Bool.True)
    "more" => adjust_cmd(model, words, Bool.True)
    "w" => adjust_cmd(model, words, Bool.True)
    "d" => adjust_cmd(model, words, Bool.True)
    "-" => adjust_cmd(model, words, Bool.False)
    "[-]" => adjust_cmd(model, ["-"], Bool.False)
    "down" => adjust_cmd(model, words, Bool.False)
    "arrowdown" => adjust_cmd(model, words, Bool.False)
    "left" => adjust_cmd(model, words, Bool.False)
    "[left]" => adjust_cmd(model, ["left"], Bool.False)
    "arrowleft" => adjust_cmd(model, words, Bool.False)
    "less" => adjust_cmd(model, words, Bool.False)
    "s" => adjust_cmd(model, words, Bool.False)
    "a" => adjust_cmd(model, words, Bool.False)
    "score" => handle_score(model, words)
    "[score]" => handle_score(model, ["score"])
    "status" => handle_score(model, words)
    "help" => handle_help(model, words)
    "?" => handle_help(model, words)
    "how" => handle_help(model, words)
    "goal" => handle_help(model, words)
    "rules" => handle_help(model, words)
    "quit" => handle_quit(model, words)
    "stop" => handle_quit(model, words)
    "exit" => handle_quit(model, words)
    "leave" => handle_quit(model, words)
    "[reset]" => init(0)
    _ => if List.len(words) == 1 and is_number_word(Commands.arg(words, 0)) {
        handle_buy(model, ["buy", Commands.arg(words, 0)])
    } else if Commands.arg(words, 0) == "floor" {
        apply(model, words)
    } else {
        unknown_command(model, words)
    }
}

## Every alias above converges on the same handler before any state,
## snapshot or history record is written, so tapes keep one canonical
## move per action however the player typed or tapped it.
adjust_cmd : Model, List(Str), Bool -> Model
adjust_cmd = |model, words, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type + or - on its own to change your pick, then buy to commit it." }
    } else {
        adjust_pick(model, up)
    }
}

handle_score : Model, List(Str) -> Model
handle_score = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type score on its own to see the live score." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], message: score_text(model) }
    }
}

handle_quit : Model, List(Str) -> Model
handle_quit = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type quit on its own to leave the game." }
    } else {
        quit_game(model)
    }
}

handle_help : Model, List(Str) -> Model
handle_help = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type help on its own for the goal and commands." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], message: "Goal: clear 8 jobs per round by buying the exact boxes - no shortage, no waste. play starts, + / - (or left/right) sets your pick, buy <n> commits it, hint helps for award points, undo takes back one move, score shows the live score, next after a win starts a harder round, quit leaves. Calculator: floor 15 12 20 36.50 10" }
    }
}

unknown_command : Model, List(Str) -> Model
unknown_command = |model, words| {
    word = Commands.arg(words, 0)
    if word == "" {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing typed. Type play to start a round, help for commands, or floor 15 12 20 36.50 10 for the calculator." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Unknown command '${word}' - nothing changed. Buy with buy <n> or + / - then buy, or type hint, undo, score, or quit." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Unknown command '${word}' - nothing changed. Type play to start a round, help for commands, or floor 15 12 20 36.50 10 for the calculator." }
    }
}

## Word and key aliases above all canonicalise to the same game moves, so
## the tape/history keys (the legacy "floor ..." snapshot) never change.
is_pick_word : Str -> Bool
is_pick_word = |word| {
    n = Portions.amount(word, 0)
    n >= 1 and n <= 99
}

## Bare numbers buy that many boxes; anything else is an unknown
## command (Portions.amount's invalid sentinel must not route words
## like "banana" into the buy path).
is_number_word : Str -> Bool
is_number_word = |word| {
    bytes = Str.to_utf8(word)
    !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - buy, hint, undo, or quit first." }
    } else {
        apply_calc(model, words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    length_ft = Portions.amount(Commands.arg(words, 1), 2)
    width_ft = Portions.amount(Commands.arg(words, 2), 2)
    coverage = Portions.amount(Commands.arg(words, 3), 2)
    price = Portions.amount(Commands.arg(words, 4), 2)
    extra = Portions.amount(Commands.arg(words, 5), 0)
    if Commands.arg(words, 0) != "floor" or List.len(words) != 6 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if length_ft == 0 or length_ft > 99999 or width_ft == 0 or width_ft > 99999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter each dimension from 0.01 to 999.99 feet." }
    } else if coverage == 0 or coverage > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter 0.01 to 9999.99 square feet per box." }
    } else if price > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter a price between $0 and $9999.99 per box." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole percentage from 0 to 100 for cuts." }
    } else {
        next = { ..model, length_ft, width_ft, coverage, price, extra, ok: Bool.True, extra_lines: [], message: "Extra area includes cuts. Total is before tax." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_body(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        if Commands.arg(words, 0) == "game" {
            if game_valid(words, 0) {
                restored = with_game({ ..init(0), workspace }, words, 0)
                { ..restored, workspace, ok: Bool.True, extra_lines: [], message: msg }
            } else {
                { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
            }
        } else {
            length_ft = Portions.amount(Commands.arg(words, 1), 2)
            width_ft = Portions.amount(Commands.arg(words, 2), 2)
            coverage = Portions.amount(Commands.arg(words, 3), 2)
            price = Portions.amount(Commands.arg(words, 4), 2)
            extra = Portions.amount(Commands.arg(words, 5), 0)
            if Commands.arg(words, 0) == "floor" and length_ft != 0 and length_ft <= 99999 and width_ft != 0 and width_ft <= 99999 and coverage != 0 and coverage <= 999999 and price <= 999999 and extra <= 100 and (List.len(words) == 6 or game_valid(words, 6)) {
                base = { ..model, length_ft, width_ft, coverage, price, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
                if List.len(words) == 6 {
                    cleared = clear_game(base)
                    { ..cleared, message: msg }
                } else {
                    restored = with_game(base, words, 6)
                    { ..restored, workspace, ok: Bool.True, extra_lines: [], message: msg }
                }
            } else {
                { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
            }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot_body(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

## --- Floor Pack challenge -------------------------------------------------
## Eight escalating jobs per round, five escalating rounds. Buy the
## exact whole-box count (cut allowance included): too few leaves floor
## uncovered, too many wastes money. Tries and lives shrink in later
## rounds, hints shave the award, and a win carries the score upward.
## Status: 0 idle, 1 playing, 2 won, 3 lost.

job_length : U64 -> U64
job_length = |level| if level == 1 { 10 } else if level == 2 { 12 } else if level == 3 { 15 } else if level == 4 { 14 } else if level == 5 { 18 } else if level == 6 { 20 } else if level == 7 { 22 } else { 25 }

job_width : U64 -> U64
job_width = |level| if level == 1 { 8 } else if level == 2 { 10 } else if level == 3 { 12 } else if level == 4 { 11 } else if level == 5 { 13 } else if level == 6 { 14 } else if level == 7 { 16 } else { 18 }

job_coverage : U64 -> U64
job_coverage = |level| if level == 1 { 20 } else if level == 2 { 20 } else if level == 3 { 20 } else if level == 4 { 18 } else if level == 5 { 22 } else if level == 6 { 24 } else if level == 7 { 25 } else { 30 }

## Price per box in cents.
job_price : U64 -> U64
job_price = |level| if level == 1 { 3000 } else if level == 2 { 3500 } else if level == 3 { 3650 } else if level == 4 { 4200 } else if level == 5 { 4800 } else if level == 6 { 5500 } else if level == 7 { 6200 } else { 7500 }

job_extra : U64 -> U64
job_extra = |level| if level == 1 { 0 } else if level == 2 { 10 } else if level == 3 { 10 } else if level == 4 { 15 } else if level == 5 { 10 } else if level == 6 { 15 } else if level == 7 { 20 } else { 20 }

## Budget in cents: always covers the exact buy, with shrinking slack.
job_budget : U64 -> U64
job_budget = |level| if level == 1 { 13500 } else if level == 2 { 26500 } else if level == 3 { 39000 } else if level == 4 { 44500 } else if level == 5 { 60000 } else if level == 6 { 80000 } else if level == 7 { 108000 } else { 138000 }

## Area to cover in hundredths of a square foot, cut allowance included.
job_needed : U64 -> U64
job_needed = |level| job_length(level) * job_width(level) * (100 + job_extra(level))

job_boxes : U64 -> U64
job_boxes = |level| {
    per_box = job_coverage(level) * 100
    (job_needed(level) + per_box - 1) / per_box
}

## Rounds 1-5 escalate the same eight jobs so a replay is never the
## memorised answer key: rooms grow, the cut allowance rises 5 points
## per round, boxes get pricier, tries drop to 2 from round 3, lives
## drop to 2 from round 4, and awards (and hint costs) scale with the
## round. Winning a round carries the score into the next, harder one;
## round 5 is the max tier and replays at that difficulty.
eff_round : U64 -> U64
eff_round = |round| if round < 1 { 1 } else if round > 5 { 5 } else { round }

job_length_r : U64, U64 -> U64
job_length_r = |level, round| job_length(level) + (eff_round(round) - 1)

job_width_r : U64, U64 -> U64
job_width_r = |level, round| job_width(level) + eff_round(round) / 2

job_coverage_r : U64, U64 -> U64
job_coverage_r = |level, _round| job_coverage(level)

job_price_r : U64, U64 -> U64
job_price_r = |level, round| job_price(level) + 250 * (eff_round(round) - 1)

job_extra_r : U64, U64 -> U64
job_extra_r = |level, round| job_extra(level) + 5 * (eff_round(round) - 1)

job_needed_r : U64, U64 -> U64
job_needed_r = |level, round| job_length_r(level, round) * job_width_r(level, round) * (100 + job_extra_r(level, round))

job_boxes_r : U64, U64 -> U64
job_boxes_r = |level, round| {
    per_box = job_coverage_r(level, round) * 100
    (job_needed_r(level, round) + per_box - 1) / per_box
}

## Round 1 keeps its hand-set budgets; harder rounds budget the exact
## buy plus a slack that shrinks with job and round (always under one
## box's price, so the budget never pays for a wasted box).
job_budget_r : U64, U64 -> U64
job_budget_r = |level, round| {
    if eff_round(round) == 1 {
        job_budget(level)
    } else {
        slack = 1600 - 100 * level - 100 * (eff_round(round) - 1)
        job_boxes_r(level, round) * job_price_r(level, round) + slack
    }
}

tries_for_round : U64 -> U64
tries_for_round = |round| if eff_round(round) >= 3 { 2 } else { 3 }

lives_for_round : U64 -> U64
lives_for_round = |round| if eff_round(round) >= 4 { 2 } else { 3 }

hint_cost : U64 -> U64
hint_cost = |round| 15 * eff_round(round)

## Award for buying exact right now, hint costs already deducted and
## never below zero however the state was restored.
award_now : Model -> U64
award_now = |m| {
    spare = if m.game_tries > 0 { m.game_tries - 1 } else { 0 }
    gross = eff_round(m.game_round) * (100 * m.game_level + 25 * spare + 10 * m.game_streak)
    penalty = hint_cost(m.game_round) * m.game_hints
    if gross > penalty { gross - penalty } else { 0 }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_round.to_str()}/5  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Exact now: +${award_now(m).to_str()} pts"
} else if m.game_status == 2 {
    "YOU WIN round ${m.game_round.to_str()}/5! Score: ${m.game_score.to_str()}. Type next for the harder round - your score carries over."
} else if m.game_status == 3 {
    "GAME OVER in round ${m.game_round.to_str()}/5. Final score: ${m.game_score.to_str()}. Type next to retry this round."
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
    prev_round: m.game_round,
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
        game_round: m.prev_round,
        has_prev: Bool.False,
        ok: Bool.True,
        extra_lines: [],
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

start_campaign : Model, U64, Bool -> Model
start_campaign = |m, round, carry| {
    tier = eff_round(round)
    score = if carry { m.game_score } else { 0 }
    tier_note = if tier == 1 {
        "Job 1/8: buy the exact boxes - no shortage, no waste. + / - sets your pick, buy commits it."
    } else {
        "Round ${tier.to_str()}/5 - harder: bigger rooms, more cut allowance, pricier boxes, ${lives_for_round(tier).to_str()} lives, ${tries_for_round(tier).to_str()} tries per job, hints cost ${hint_cost(tier).to_str()} pts. Job 1/8: buy the exact boxes - no shortage, no waste."
    }
    score_note = if carry and score > 0 { " Score carries over: ${score.to_str()}." } else { "" }
    { ..m,
        game_level: 1,
        game_score: score,
        game_lives: lives_for_round(tier),
        game_tries: tries_for_round(tier),
        game_pick: 1,
        game_hints: 0,
        game_streak: if carry { m.game_streak } else { 0 },
        game_status: 1,
        game_round: tier,
        prev_round: tier,
        has_prev: Bool.False,
        ok: Bool.True,
        extra_lines: [],
        message: "${tier_note}${score_note}",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play or next on its own to start a round." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish job ${model.game_level.to_str()}/8 first: buy, hint, undo, or quit. Next starts a harder round after a win and retries after a loss." }
    } else if model.game_status == 2 and model.game_round >= 5 {
        started = start_campaign(model, 5, Bool.True)
        { ..started, message: "Max tier - replaying round 5/5 at full difficulty. ${started.message}" }
    } else if model.game_status == 2 {
        start_campaign(model, model.game_round + 1, Bool.True)
    } else {
        start_campaign(model, model.game_round, Bool.False)
    }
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
    game_round: 1,
    prev_round: 1,
    has_prev: Bool.False,
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
} else {
    { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        has_prev: Bool.False,
        ok: Bool.True,
        extra_lines: [],
        message: "Left round ${m.game_round.to_str()}/5 at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start that round again, reset for round 1, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()} box(es); the pick range is 1 to 99." }
        } else {
            cost = pick * job_price_r(model.game_level, model.game_round)
            budget = job_budget_r(model.game_level, model.game_round)
            covers = pick * job_coverage_r(model.game_level, model.game_round)
            warning = if cost > budget { " Warning: that is over the $${hundredths(budget)} budget - trim it with -." } else { "" }
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                extra_lines: [],
                message: "Pick: ${pick.to_str()} box(es) covers ${covers.to_str()} sq ft = $${hundredths(cost)} (budget $${hundredths(budget)}). Buy to commit.${warning}",
            }
        }
    }
}

hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    round = m.game_round
    area = job_length_r(level, round) * job_width_r(level, round)
    if which == 1 {
        "Hint 1/3: the room is ${job_length_r(level, round).to_str()} x ${job_width_r(level, round).to_str()} = ${area.to_str()} sq ft."
    } else if which == 2 {
        "Hint 2/3: with +${job_extra_r(level, round).to_str()}% for cuts you must cover ${hundredths(job_needed_r(level, round))} sq ft."
    } else {
        "Hint 3/3: divide ${hundredths(job_needed_r(level, round))} sq ft by ${job_coverage_r(level, round).to_str()} sq ft per box and round up."
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "${hint_text(model, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            extra_lines: [],
            message: "${hint_text(model, hints)} Each hint takes ${hint_cost(model.game_round).to_str()} points off this job's award.",
        }
    }
}

handle_buy : Model, List(Str) -> Model
handle_buy = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play to start a job, then buy the exact box count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Buy 1 to 99 boxes: buy <n>, or + / - then buy." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Buy 1 to 99 boxes: buy <n>, or + / - then buy. That try was not used." }
        } else {
            settle_buy(save_prev(model), pick)
        }
    }
}

settle_buy : Model, U64 -> Model
settle_buy = |model, pick| {
    level = model.game_level
    round = model.game_round
    exact = job_boxes_r(level, round)
    if pick == exact {
        award = award_now(model)
        score = model.game_score + award
        if level >= 8 {
            next_round = round + 1
            next_note = if round >= 5 {
                "Type next to replay max round 5/5 with your score carried over, or reset to clear."
            } else {
                "Type next for harder round ${next_round.to_str()}/5 - your score carries over - or reset to clear."
            }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} boxes for $${hundredths(exact * job_price_r(level, round))}! +${award.to_str()} points. YOU WIN round ${round.to_str()}/5 with ${score.to_str()} points! ${next_note}",
            }
        } else {
            next_level = level + 1
            { ..model,
                game_level: next_level,
                game_pick: pick,
                game_score: score,
                game_tries: tries_for_round(round),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} boxes for $${hundredths(exact * job_price_r(level, round))}! +${award.to_str()} points. Job ${next_level.to_str()}/8 is bigger; your pick starts at ${pick.to_str()} - adjust with + / - and check the budget.",
            }
        }
    } else {
        tries = if model.game_tries > 0 { model.game_tries - 1 } else { 0 }
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        covered = pick * job_coverage_r(level, round) * 100
        miss = if pick < exact {
            "Too few: ${hundredths(job_needed_r(level, round) - covered)} sq ft would stay uncovered."
        } else {
            "Too many: $${hundredths((pick - exact) * job_price_r(level, round))} wasted on boxes you do not need."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            danger = if tries == 1 { " Warning: last try - a miss costs a life; hint is still available." } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or buy a new count.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: exact,
                game_score: score,
                game_tries: tries_for_round(round),
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} Out of tries - the exact count was ${exact.to_str()}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8 - your pick is set to ${exact.to_str()}, buy to confirm it.",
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
                extra_lines: [],
                message: "${miss} Out of tries and out of lives - the exact count was ${exact.to_str()}. GAME OVER in round ${round.to_str()}/5 with ${score.to_str()} points. Type next to retry this round or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Buy] [+] [-] [Hint] [Undo] [Score] [Next] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        round = m.game_round
        cost = m.game_pick * job_price_r(level, round)
        budget = job_budget_r(level, round)
        head = [
            "Round ${round.to_str()}/5  Job ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "Goal: buy the exact boxes - clear 8 jobs. Exact now: +${award_now(m).to_str()} pts.",
            "Room ${job_length_r(level, round).to_str()} x ${job_width_r(level, round).to_str()} ft - ${job_coverage_r(level, round).to_str()} sq ft/box - $${hundredths(job_price_r(level, round))}/box - +${job_extra_r(level, round).to_str()}% cuts",
            "Budget $${hundredths(budget)}. Pick: ${m.game_pick.to_str()} box(es) = $${hundredths(cost)}. Buy the exact count!",
        ]
        warn1 = if cost > budget { ["over budget"] } else { [] }
        warn2 = if m.game_tries == 1 { List.append(warn1, "last try - a miss costs a life") } else { warn1 }
        warn3 = if m.game_lives == 1 { List.append(warn2, "last life") } else { warn2 }
        if List.is_empty(warn3) {
            head
        } else {
            List.append(head, "Warning: ${Str.join_with(warn3, "; ")}.")
        }
    } else if m.game_status == 2 {
        next_note = if m.game_round >= 5 {
            "Type next to replay max round 5/5 (score carries), reset to clear."
        } else {
            next_round = m.game_round + 1
            "Type next for harder round ${next_round.to_str()}/5 (score carries), reset to clear."
        }
        [
            "YOU WIN round ${m.game_round.to_str()}/5! Cleared 8/8 jobs. Score: ${m.game_score.to_str()}.",
            next_note,
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER in round ${m.game_round.to_str()}/5 on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry this round, or reset to clear back to round 1.",
        ]
    } else if m.game_round > 1 {
        [
            "Goal: clear 8 jobs - buy the exact boxes, no shortage, no waste.",
            "Round ${m.game_round.to_str()}/5 tier kept. Type play to start it, reset for round 1.",
        ]
    } else {
        [
            "Goal: clear 8 jobs - buy the exact boxes, no shortage, no waste.",
            "Type play to start. Calculator: floor 15 12 20 36.50 10",
        ]
    }
}

## What every host shows: game status, then calculator/workspace rows
## (suppressed mid-game so a stale result cannot answer the job), then the
## button row the default-controls deck, text box and terminal all drive.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 and List.is_empty(m.extra_lines) { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row)
}

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

area_text : U64 -> Str
area_text = |n| {
    base = hundredths(n / 100)
    if n % 100 == 0 { base } else { "${base}${RocText.zero_pad(n % 100, 2)}" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.coverage == 0 {
        []
    } else {
        area = m.length_ft * m.width_ft
        per_box = m.coverage * 100
        denominator = per_box * 100
        boxes = (area * (100 + m.extra) + denominator - 1) / denominator
        spare = boxes * per_box - area
        buy = if boxes == 1 { "Buy 1 box" } else { "Buy ${boxes.to_str()} boxes" }
        [
            buy,
            "Total: $${hundredths(boxes * m.price)}",
            "Floor area: ${area_text(area)} sq ft",
            "Extra area: ${area_text(spare)} sq ft",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Retain area in ten-thousandths of a square foot until after the cut allowance.
## Even the maximum price times the most boxes stays below 2e14 cents.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
    }
}

## Legacy snapshots stay exactly "floor ..." (or "" with no calculation).
## A running/finished campaign appends one "game ..." record carrying the
## score, lives, tries, pick, hints, streak, status and the one-step undo
## state, so host saves and workspace presets restore the whole game.
## The round and undo-round fields are additive at the end: records
## written before rounds existed omit them and restore as round 1.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag} ${m.game_round.to_str()} ${m.prev_round.to_str()}"
}

game_valid : List(Str), U64 -> Bool
game_valid = |words, start| {
    level = Portions.amount(Commands.arg(words, start + 1), 0)
    score = Portions.amount(Commands.arg(words, start + 2), 0)
    lives = Portions.amount(Commands.arg(words, start + 3), 0)
    tries = Portions.amount(Commands.arg(words, start + 4), 0)
    pick = Portions.amount(Commands.arg(words, start + 5), 0)
    hints = Portions.amount(Commands.arg(words, start + 6), 0)
    streak = Portions.amount(Commands.arg(words, start + 7), 0)
    status = Portions.amount(Commands.arg(words, start + 8), 0)
    prev_level = Portions.amount(Commands.arg(words, start + 9), 0)
    prev_lives = Portions.amount(Commands.arg(words, start + 11), 0)
    prev_tries = Portions.amount(Commands.arg(words, start + 12), 0)
    prev_status = Portions.amount(Commands.arg(words, start + 16), 0)
    prev_flag = Portions.amount(Commands.arg(words, start + 17), 0)
    round = Portions.amount(Commands.arg(words, start + 18), 0)
    prev_round = Portions.amount(Commands.arg(words, start + 19), 0)
    ## Legacy records end at the undo flag (round defaults to 1); current
    ## records append round and undo-round. Streak and score caps cover
    ## a score/streak carried across all five rounds and beyond.
    (List.len(words) == start + 18 or (List.len(words) == start + 20 and round >= 1 and round <= 5 and prev_round >= 1 and prev_round <= 5))
        and Commands.arg(words, start) == "game"
        and level >= 1 and level <= 8 and score <= 9999999
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99
        and hints <= 3 and streak <= 999 and status >= 1 and status <= 3
        and prev_level <= 8
        and Portions.amount(Commands.arg(words, start + 10), 0) <= 9999999
        and prev_lives <= 3 and prev_tries <= 3
        and Portions.amount(Commands.arg(words, start + 13), 0) >= 1
        and Portions.amount(Commands.arg(words, start + 13), 0) <= 99
        and Portions.amount(Commands.arg(words, start + 14), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 15), 0) <= 999
        and prev_status <= 3 and prev_flag <= 1
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or (level == 8 and lives >= 1 and tries >= 1))
        and (status != 3 or (lives == 0 and tries == 0))
        and (prev_flag == 0 or (prev_status == 1 and prev_level >= 1 and prev_lives >= 1 and prev_tries >= 1))
}

with_game : Model, List(Str), U64 -> Model
with_game = |m, words, start| {
    applied = { ..m,
        game_level: Portions.amount(Commands.arg(words, start + 1), 0),
        game_score: Portions.amount(Commands.arg(words, start + 2), 0),
        game_lives: Portions.amount(Commands.arg(words, start + 3), 0),
        game_tries: Portions.amount(Commands.arg(words, start + 4), 0),
        game_pick: Portions.amount(Commands.arg(words, start + 5), 0),
        game_hints: Portions.amount(Commands.arg(words, start + 6), 0),
        game_streak: Portions.amount(Commands.arg(words, start + 7), 0),
        game_status: Portions.amount(Commands.arg(words, start + 8), 0),
        game_round: if List.len(words) >= start + 20 { Portions.amount(Commands.arg(words, start + 18), 0) } else { 1 },
        prev_level: Portions.amount(Commands.arg(words, start + 9), 0),
        prev_score: Portions.amount(Commands.arg(words, start + 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, start + 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, start + 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, start + 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, start + 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, start + 15), 0),
        prev_status: Portions.amount(Commands.arg(words, start + 16), 0),
        prev_round: if List.len(words) >= start + 20 { Portions.amount(Commands.arg(words, start + 19), 0) } else { 1 },
        has_prev: Portions.amount(Commands.arg(words, start + 17), 0) == 1,
        ok: Bool.True,
        extra_lines: [],
    }
    { ..applied, message: score_text(applied) }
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
snapshot_body = |m| {
    base = if m.coverage == 0 { "" } else {
        "floor ${hundredths(m.length_ft)} ${hundredths(m.width_ft)} ${hundredths(m.coverage)} ${hundredths(m.price)} ${m.extra.to_str()}"
    }
    if m.game_status == 0 {
        base
    } else if base == "" {
        game_text(m)
    } else {
        "${base} ${game_text(m)}"
    }
}

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(text, " ")
    if Str.starts_with(text, "game ") and game_valid(words, 0) {
        with_game(init(0), words, 0)
    } else if Str.starts_with(text, "floor ") and game_valid(words, 6) {
        length_ft = Portions.amount(Commands.arg(words, 1), 2)
        width_ft = Portions.amount(Commands.arg(words, 2), 2)
        coverage = Portions.amount(Commands.arg(words, 3), 2)
        price = Portions.amount(Commands.arg(words, 4), 2)
        extra = Portions.amount(Commands.arg(words, 5), 0)
        if length_ft != 0 and length_ft <= 99999 and width_ft != 0 and width_ft <= 99999 and coverage != 0 and coverage <= 999999 and price <= 999999 and extra <= 100 {
            next = { ..init(0), length_ft, width_ft, coverage, price, extra, ok: Bool.True, extra_lines: [], message: "Extra area includes cuts. Total is before tax." }
            with_game(commit_calc(init(0), next), words, 6)
        } else {
            update(init(0), 1, text)
        }
    } else if Str.starts_with(text, "floor ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: whole packages, exact coverage and one fraction past the boundary.
expect lines(example(init(0))) == ["Buy 10 boxes", "Total: $365.00", "Floor area: 180.00 sq ft", "Extra area: 20.00 sq ft"]
expect lines(restore_body("floor 0.01 0.01 0.01 2 0")) == ["Buy 1 box", "Total: $2.00", "Floor area: 0.0001 sq ft", "Extra area: 0.0099 sq ft"]
expect lines(restore_body("floor 1 1 1 0 0")) == ["Buy 1 box", "Total: $0.00", "Floor area: 1.00 sq ft", "Extra area: 0.00 sq ft"]
expect lines(restore_body("floor 1 1 1 2 1")) == ["Buy 2 boxes", "Total: $4.00", "Floor area: 1.00 sq ft", "Extra area: 1.00 sq ft"]
expect lines(restore_body("floor 1.25 0.80 1.25 2 25")) == ["Buy 1 box", "Total: $2.00", "Floor area: 1.00 sq ft", "Extra area: 0.25 sq ft"]
expect !restore_body("floor 1 1 0 4 0").ok
expect !restore_body("floor 1 1 10000 4 0").ok
expect !restore_body("floor 1 1 1 0.005 0").ok
expect !restore_body("floor 1 1 1 10000 0").ok
expect !restore_body("floor 1000 1 1 2 0").ok
expect !restore_body("floor 1 0 1 2 0").ok
expect !restore_body("floor 1 1 1 2 101").ok
expect !restore_body("floor 1 1 1 2 0.5").ok
expect !restore_body("floor 1 1").ok
expect snapshot_body(restore_body("floor 1 2 3 4 5")) == "floor 1.00 2.00 3.00 4.00 5"
expect snapshot_body(update(example(init(0)), 1, "floor bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "floor bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("drive 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Floor Pack")
expect Str.contains(records(example(init(0))), "$365.00")
expect Str.contains(stdio_view(example(init(0))), "Buy 10 boxes")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "preset save den")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load den")
    m6 = update(m5, 1, "preset del den")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "floor 10.00 10.00 20.00 30.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "den:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load den").ok
        and restore_body("floor 15 12 20 36.50 10") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 floor 15.00 12.00 20.00 36.50 10")
        and Str.contains(Commands.arg(lines(h), 1), "#1 floor 10.00 10.00 20.00 30.00 0")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "floor 10.00 10.00 20.00 30.00 0"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "floor 10.00 10.00 20.00 30.00 0"
        and r2.ok and snapshot_body(r2) == "floor 15.00 12.00 20.00 36.50 10"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save hall")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:floor-pack:preset:hall")
}

## Game oracle: the eight jobs escalate and their exact counts are stable.
expect [job_boxes(1), job_boxes(2), job_boxes(3), job_boxes(4), job_boxes(5), job_boxes(6), job_boxes(7), job_boxes(8)] == [4, 7, 10, 10, 12, 14, 17, 18]

## Game oracle: a clean playthrough wins round 1, then next starts the
## harder round 2 with the score and streak carried over.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 4")
    m3 = update(m2, 1, "buy 7")
    m4 = update(m3, 1, "buy 10")
    m5 = update(m4, 1, "buy 10")
    m6 = update(m5, 1, "buy 12")
    m7 = update(m6, 1, "buy 14")
    m8 = update(m7, 1, "buy 17")
    won = update(m8, 1, "buy 18")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m2.game_score == 150
        and won.game_status == 2 and won.game_score == 4280 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(m1), "[Play] [Buy] [+] [-] [Hint] [Undo] [Score] [Next] [Reset]")
        and Str.contains(stdio_view(m1), "Job 1/8")
        and again.game_status == 1 and again.game_level == 1 and again.game_round == 2 and again.game_score == 4280 and again.game_lives == 3
}

## Game oracle: nine misses burn three lives and lose; next retries fresh.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "buy 1")
    m2 = update(m1, 1, "buy 1")
    m3 = update(m2, 1, "buy 1")
    m4 = update(m3, 1, "buy 1")
    m5 = update(m4, 1, "buy 1")
    m6 = update(m5, 1, "buy 1")
    m7 = update(m6, 1, "buy 1")
    m8 = update(m7, 1, "buy 1")
    lost = update(m8, 1, "buy 1")
    retry = update(lost, 1, "next")
    m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}

## Game oracle: key/word aliases, hint, one-step undo, bare-number buy,
## refused next mid-job, and invalid buys that do not spend a try.
expect {
    m1 = update(init(0), 1, "start")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "w")
    m4 = update(m3, 1, "down")
    m5 = update(m4, 1, "d")
    m6 = update(m5, 1, "left")
    m7 = update(m6, 1, "hint")
    m8 = update(m7, 1, "undo")
    m9 = update(m8, 1, "guess 3")
    m10 = update(m9, 1, "undo")
    bad = update(m10, 1, "buy 0")
    bad2 = update(m10, 1, "buy abc")
    refused = update(m10, 1, "next")
    done = update(m10, 1, "4")
    m6.game_pick == 2 and m7.game_hints == 1 and Str.contains(m7.message, "80 sq ft")
        and m8.game_hints == 0 and m8.game_pick == 2
        and m9.game_tries == 2 and Str.contains(m9.message, "20.00 sq ft")
        and m10.game_tries == 3 and m10.game_score == 0
        and !bad.ok and bad.game_tries == 3 and !bad2.ok and bad2.game_tries == 3
        and !refused.ok and refused.game_level == 1
        and done.game_level == 2 and done.game_score == 150
}

## Game oracle: overbuying warns about waste and budget; hints cap at
## three and shave the award (100 + 25 for the spare try - 45 = 80).
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 5")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    m6 = update(m5, 1, "hint")
    done = update(m6, 1, "buy 4")
    m2.game_tries == 2 and Str.contains(m2.message, "$30.00 wasted")
        and Str.contains(view(m2), "Warning: over budget")
        and m6.game_hints == 3 and Str.contains(m6.message, "No hints left")
        and done.game_level == 2 and done.game_score == 80
}

## Game oracle: snapshot round-trips game-only and calculator+game states
## (undo state included); corrupt game records and quit fall back cleanly.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "buy 1")
    g_snap = snapshot_body(g2)
    g_back = restore_body(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "buy 1")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot_body(h3)
    h_back = restore_body(h_snap)
    h_undone = update(h_back, 1, "undo")
    quit = update(h1, 1, "quit")
    Str.starts_with(g_snap, "floor 15.00 12.00 20.00 36.50 10 game 1 ")
        and snapshot_body(g_back) == g_snap and g_back.game_tries == 2
        and Str.starts_with(h_snap, "game 1 ") and snapshot_body(h_back) == h_snap
        and h_back.game_hints == 1 and h_undone.game_hints == 0
        and restore_body("game 9 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and quit.game_status == 0 and snapshot_body(quit) == ""
        and Str.contains(update(quit, 1, "score").message, "No game running")
}

## Game oracle: harder rounds change the exact counts, so a replay is
## never the memorised round-1 answer key.
expect {
    [job_boxes_r(1, 2), job_boxes_r(2, 2), job_boxes_r(3, 2), job_boxes_r(4, 2), job_boxes_r(5, 2), job_boxes_r(6, 2), job_boxes_r(7, 2), job_boxes_r(8, 2)] == [6, 9, 12, 12, 14, 16, 20, 21]
        and [job_boxes_r(1, 5), job_boxes_r(2, 5), job_boxes_r(3, 5), job_boxes_r(4, 5), job_boxes_r(5, 5), job_boxes_r(6, 5), job_boxes_r(7, 5), job_boxes_r(8, 5)] == [9, 13, 18, 18, 20, 22, 27, 28]
}

## Game oracle: winning round 1 and typing next plays round 2 to
## completion at double awards; next then opens round 3 with 2 tries.
expect {
    a1 = update(init(0), 1, "play")
    a2 = update(a1, 1, "buy 4")
    a3 = update(a2, 1, "buy 7")
    a4 = update(a3, 1, "buy 10")
    a5 = update(a4, 1, "buy 10")
    a6 = update(a5, 1, "buy 12")
    a7 = update(a6, 1, "buy 14")
    a8 = update(a7, 1, "buy 17")
    won1 = update(a8, 1, "buy 18")
    b1 = update(won1, 1, "next")
    b2 = update(b1, 1, "buy 6")
    b3 = update(b2, 1, "buy 9")
    b4 = update(b3, 1, "buy 12")
    b5 = update(b4, 1, "buy 12")
    b6 = update(b5, 1, "buy 14")
    b7 = update(b6, 1, "buy 16")
    b8 = update(b7, 1, "buy 20")
    won2 = update(b8, 1, "buy 21")
    c1 = update(won2, 1, "next")
    b1.game_round == 2 and b1.game_score == 4280 and b1.game_streak == 8
        and Str.contains(view(b1), "Round 2/5")
        and b2.game_level == 2 and b2.game_pick == 6 and b2.game_score == 4740
        and Str.contains(view(b2), "Exact now: +680 pts")
        and won2.game_status == 2 and won2.game_score == 14120 and won2.game_streak == 16
        and c1.game_round == 3 and c1.game_tries == 2 and c1.game_lives == 3 and c1.game_score == 14120
}

## Game oracle: losing retries the same round from zero; quitting
## keeps the tier so play restarts that round, not round 1.
expect {
    lost = restore_body("game 3 500 0 0 1 0 0 3 0 0 0 0 1 0 0 0 0 2 2")
    retry = update(lost, 1, "next")
    playing = restore_body("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 2 2")
    quit = update(playing, 1, "quit")
    again = update(quit, 1, "play")
    lost.game_status == 3 and lost.game_round == 2
        and retry.game_status == 1 and retry.game_round == 2 and retry.game_level == 1
        and retry.game_score == 0 and retry.game_lives == 3 and retry.game_tries == 3
        and quit.game_status == 0 and quit.game_round == 2 and snapshot_body(quit) == ""
        and again.game_status == 1 and again.game_round == 2 and again.game_score == 0
}

## Game oracle: a pre-rounds legacy game record restores as round 1
## (undo state included) and re-saves with the additive fields, while
## a corrupt undo state or round falls back to a fresh model.
expect {
    legacy = restore_body("game 1 0 3 2 1 0 0 1 1 0 3 3 1 0 0 1 1")
    undone = update(legacy, 1, "undo")
    legacy.game_status == 1 and legacy.game_round == 1 and legacy.game_tries == 2
        and snapshot_body(legacy) == "game 1 0 3 2 1 0 0 1 1 0 3 3 1 0 0 1 1 1 1"
        and undone.game_tries == 3
        and restore_body("game 1 0 3 2 1 0 0 1 1 0 3 0 1 0 0 1 1") == init(0)
        and restore_body("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 9 1") == init(0)
}

## Game oracle: button/arrow aliases drive the same moves, help states
## the goal, and illegal input explains itself without changing state.
expect {
    m1 = update(init(0), 1, "[play]")
    m2 = update(m1, 1, "arrowright")
    m3 = update(m2, 1, "[right]")
    m4 = update(m3, 1, "[left]")
    m5 = update(m4, 1, "[score]")
    help_m = update(m5, 1, "help")
    m1.game_status == 1 and m4.game_pick == 2
        and m5.ok and Str.contains(m5.message, "Exact now: +150 pts")
        and Str.contains(help_m.message, "Goal:")
}

## Game oracle: unknown/arity/illegal input explains itself.
expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    unknown = update(m5, 1, "banana")
    unknown.ok == Bool.False and unknown.game_pick == 2
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    unknown = update(m5, 1, "banana")
    Str.contains(unknown.message, "Unknown command 'banana'")
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    unknown = update(m5, 1, "banana")
    unknown.game_score == m5.game_score and unknown.game_tries == m5.game_tries
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    arity = update(m5, 1, "score please")
    arity.ok == Bool.False
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    bare_bad = update(m5, 1, "100")
    bare_bad.ok == Bool.False and bare_bad.game_tries == 3
        and Str.contains(bare_bad.message, "Buy 1 to 99")
}

expect {
    idle_bare = update(init(0), 1, "7")
    idle_bare.ok == Bool.False and Str.contains(idle_bare.message, "Type play")
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    adjust_arity = update(m5, 1, "+ 3")
    adjust_arity.ok == Bool.False and adjust_arity.game_pick == 2
}

## Game oracle: the danger line combines over-budget, last-try and
## last-life warnings, and round-3 hints use the scaled room and cost.
expect {
    danger = restore_body("game 1 0 1 1 99 0 0 1 0 0 0 0 1 0 0 0 0 3 3")
    hinted = update(danger, 1, "hint")
    Str.contains(view(danger), "Round 3/5")
        and Str.contains(view(danger), "Goal: buy the exact boxes")
        and Str.contains(view(danger), "Warning: over budget; last try - a miss costs a life; last life.")
        and hinted.game_hints == 1
        and Str.contains(hinted.message, "12 x 9 = 108 sq ft")
        and Str.contains(hinted.message, "45 points")
}

## Game oracle: winning the max tier replays round 5 at full
## difficulty (2 lives, 2 tries) with score and streak carried over.
expect {
    won5 = restore_body("game 8 20000 2 2 28 0 40 2 0 0 0 0 1 0 0 0 0 5 5")
    next5 = update(won5, 1, "next")
    won5.game_status == 2 and won5.game_round == 5
        and next5.game_status == 1 and next5.game_round == 5 and next5.game_level == 1
        and next5.game_score == 20000 and next5.game_streak == 40
        and next5.game_lives == 2 and next5.game_tries == 2
        and Str.contains(next5.message, "Max tier")
}
