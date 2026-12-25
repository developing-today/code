import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import graph.Graph
import graph.Backup
import lib.RocJson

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
stdio_view = |model| Panel.text(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 400, "Use needed, gpa, cumul or target. ${help} ${workspace_help}", { reset: init, example, apply: dispatch })

Model : {
    words : List(Str),
    extra_lines : List(Str),
    workspace : Workspace.State,
    message : Str,
    ok : Bool,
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

title = "Grade & GPA Calculator"
app_id = "grade-gpa-calc"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter needed 82 40 90, gpa A 3 B+ 4, cumul 3.50 60 A 3 B- 3, or target 3.40 60 15 3.50."
workspace_help = "Workspace: presets, preset save|load|del <name>, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    words: [],
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    message: help,
    ok: Bool.True,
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
example = |model| apply(clear_game(model), ["needed", "82", "40", "90"])

dispatch : Model, List(Str) -> Model
dispatch = |model, words| match Commands.arg(words, 0) {
    "export" => WorkspaceCommands.export(model, words, app_id)
    "history" => WorkspaceCommands.history(model, words)
    "presets" => WorkspaceCommands.presets(model, words)
    "preset" => WorkspaceCommands.preset(model, words, model.workspace.active.input, model.workspace.active.summary, apply_ws)
    "pin" => WorkspaceCommands.pin(model, words, model.workspace.active.input, model.workspace.active.summary)
    "compare" => WorkspaceCommands.compare(model, words)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { WorkspaceCommands.undo(model, words, apply_ws) }
    "redo" => WorkspaceCommands.redo(model, words, apply_ws)
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => handle_answer(model, ["answer"])
    "go" => handle_answer(model, ["answer"])
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True)
    "up" => adjust_pick(model, Bool.True)
    "right" => adjust_pick(model, Bool.True)
    "more" => adjust_pick(model, Bool.True)
    "w" => adjust_pick(model, Bool.True)
    "d" => adjust_pick(model, Bool.True)
    "-" => adjust_pick(model, Bool.False)
    "down" => adjust_pick(model, Bool.False)
    "left" => adjust_pick(model, Bool.False)
    "less" => adjust_pick(model, Bool.False)
    "s" => adjust_pick(model, Bool.False)
    "a" => adjust_pick(model, Bool.False)
    "score" => { ..model, ok: Bool.True, extra_lines: [], message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}

summary_for : List(Str) -> Str
summary_for = |words|
    if List.is_empty(words) {
        ""
    } else {
        head = Commands.arg(words, 0)
        idx = if head == "gpa" or head == "cumul" { 2 } else { 0 }
        List.get(calc_lines(words), idx) ?? ""
    }

num_at : List(Str), U64, U64 -> U64
num_at = |words, i, places| Portions.amount(Commands.arg(words, i), places)

bad_num : U64, U64, U64 -> Bool
bad_num = |v, lo, hi| v == Portions.invalid or v < lo or v > hi

bad_at : List(Str), U64, U64, U64, U64 -> Bool
bad_at = |words, i, places, lo, hi| bad_num(num_at(words, i, places), lo, hi)

bad_prior : List(Str) -> Str
bad_prior = |words|
    if bad_at(words, 1, 2, 0, 400) {
        "Enter a prior GPA from 0.00 to 4.00 with up to two decimal places."
    } else if bad_at(words, 2, 0, 1, 500) {
        "Enter prior credits as a whole number from 1 to 500."
    } else {
        ""
    }

bad_pairs_msg = "Use grades A+, A, A-, B+, B, B-, C+, C, C-, D+, D, D-, F and whole credits from 1 to 30."

validate : List(Str) -> Str
validate = |words| {
    head = Commands.arg(words, 0)
    n = List.len(words)
    if head == "needed" {
        if n != 4 {
            "Enter needed, then current grade, final weight and target grade."
        } else if bad_at(words, 1, 1, 0, 1000) {
            "Enter a current grade from 0 to 100 with up to one decimal place."
        } else if bad_at(words, 2, 1, 1, 1000) {
            "Enter a final-exam weight above 0 and at most 100."
        } else if bad_at(words, 3, 1, 0, 1000) {
            "Enter a target grade from 0 to 100 with up to one decimal place."
        } else {
            ""
        }
    } else if head == "gpa" {
        if n < 3 or n % 2 == 0 {
            "Enter gpa followed by grade and credit pairs, like gpa A 3 B+ 4."
        } else if !valid_pairs(List.drop_first(words, 1)) {
            bad_pairs_msg
        } else {
            ""
        }
    } else if head == "cumul" {
        if n < 5 or n % 2 == 0 {
            "Enter cumul <prior_gpa> <prior_credits> followed by grade and credit pairs."
        } else {
            p_err = bad_prior(words)
            if p_err != "" { p_err }
            else if !valid_pairs(List.drop_first(words, 3)) { bad_pairs_msg }
            else { "" }
        }
    } else if head == "target" {
        if n != 5 {
            "Enter target <prior_gpa> <prior_credits> <term_credits> <target_gpa>."
        } else {
            p_err = bad_prior(words)
            if p_err != "" { p_err }
            else if bad_at(words, 3, 0, 1, 60) {
                "Enter term credits as a whole number from 1 to 60."
            } else if bad_at(words, 4, 2, 0, 400) {
                "Enter a target GPA from 0.00 to 4.00 with up to two decimal places."
            } else {
                ""
            }
        }
    } else {
        "Try needed 82 40 90, gpa A 3 B 4, cumul 3.50 60 A 3, or target 3.40 60 15 3.50."
    }
}

ok_message : Str -> Str
ok_message = |head| match head {
    "needed" => "Final-exam requirement computed."
    "gpa" => "GPA computed."
    "cumul" => "Cumulative GPA computed."
    _ => "Target cumulative GPA solved."
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
    } else {
    err = validate(words)
    if err != "" {
        { ..model, ok: Bool.False, extra_lines: [], message: err }
    } else {
        cmd = Str.join_with(words, " ")
        workspace = Workspace.finish_calculation(model.workspace, cmd, { input: cmd, summary: summary_for(words) })
        { ..clear_game(model), words, extra_lines: [], workspace, ok: Bool.True, message: ok_message(Commands.arg(words, 0)) }
    }
    }
}

apply_ws : Model, Workspace.State, Str -> Model
apply_ws = |_model, workspace, msg| {
    parts = split_game(workspace.active.input)
    base = load_from_command(parts.base, workspace, msg, Bool.False)
    if !List.is_empty(parts.game_words) and game_valid(parts.game_words) {
        restored = with_game(base, parts.game_words)
        { ..restored, workspace, message: msg }
    } else {
        base
    }
}

valid_pairs : List(Str) -> Bool
valid_pairs = |pairs| match pairs {
    [] => Bool.True
    [grade, credits, .. as rest] => points(grade) != 100 and !bad_num(Portions.amount(credits, 0), 1, 30) and valid_pairs(rest)
    _ => Bool.False
}

## Grade points in tenths supporting standard plus/minus scale:
## A+/A = 4.0, A- = 3.7, B+ = 3.3, B = 3.0, B- = 2.7, C+ = 2.3, C = 2.0,
## C- = 1.7, D+ = 1.3, D = 1.0, D- = 0.7, F = 0.0.
points : Str -> U64
points = |grade| match grade {
    "A+" => 40
    "A" => 40
    "A-" => 37
    "B+" => 33
    "B" => 30
    "B-" => 27
    "C+" => 23
    "C" => 20
    "C-" => 17
    "D+" => 13
    "D" => 10
    "D-" => 7
    "F" => 0
    _ => 100
}

lines : Model -> List(Str)
lines = |model|
    if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else if List.is_empty(model.words) {
        []
    } else {
        calc_lines(model.words)
    }

calc_lines : List(Str) -> List(Str)
calc_lines = |words| {
    head = Commands.arg(words, 0)
    if head == "needed" {
        current = num_at(words, 1, 1)
        weight = num_at(words, 2, 1)
        target = num_at(words, 3, 1)
        secured = current * (1000 - weight)
        goal = 1000 * target
        if goal <= secured {
            ["Needed on final: 0.0%", "The target is already secured without the final."]
        } else {
            needed = (goal - secured + weight / 2) / weight
            first = "Needed on final: ${decimal1(needed)}%"
            if needed > 1000 {
                [first, "Above 100%: the target is out of reach even with a perfect final."]
            } else {
                [first]
            }
        }
    } else if head == "target" {
        prior_gpa = num_at(words, 1, 2)
        prior_credits = num_at(words, 2, 0)
        term_credits = num_at(words, 3, 0)
        goal_gpa = num_at(words, 4, 2)
        total_credits = prior_credits + term_credits
        prior_qp_h = prior_gpa * prior_credits
        goal_qp_h = goal_gpa * total_credits
        if goal_qp_h <= prior_qp_h {
            ["Required term GPA: 0.00", "Status: Already secured"]
        } else {
            needed_h = (goal_qp_h - prior_qp_h + term_credits / 2) / term_credits
            status = if needed_h > 400 { "Status: Out of reach (above 4.00)" } else { "Status: Achievable" }
            ["Required term GPA: ${decimal2(needed_h)}", status, "Total credits after term: ${total_credits.to_str()}"]
        }
    } else if head == "cumul" {
        prior_gpa = num_at(words, 1, 2)
        prior_credits = num_at(words, 2, 0)
        term = sum_pairs(List.drop_first(words, 3), 0, 0)
        term_h = (term.quality * 10 + term.credits / 2) / term.credits
        total_credits = prior_credits + term.credits
        cumul_h = (prior_gpa * prior_credits + term.quality * 10 + total_credits / 2) / total_credits
        [
            "Term GPA: ${decimal2(term_h)} (${term.credits.to_str()} cr)",
            "Total credits: ${total_credits.to_str()}",
            "Cumulative GPA: ${decimal2(cumul_h)}",
        ]
    } else {
        totals = sum_pairs(List.drop_first(words, 1), 0, 0)
        hundredths = (totals.quality * 10 + totals.credits / 2) / totals.credits
        [
            "Credits: ${totals.credits.to_str()}",
            "Quality points: ${decimal1(totals.quality)}",
            "GPA: ${decimal2(hundredths)}",
        ]
    }
}

sum_pairs : List(Str), U64, U64 -> { quality : U64, credits : U64 }
sum_pairs = |pairs, quality, credits| match pairs {
    [grade, cr_text, .. as rest] => {
        cr = Portions.amount(cr_text, 0)
        sum_pairs(rest, quality + points(grade) * cr, credits + cr)
    }
    _ => { quality, credits }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

rev_of : Workspace.State -> U64
rev_of = |ws| if ws.next_seq > 0 { ws.next_seq - 1 } else { 0 }

records : Model -> Str
records = |model| {
    snap = snapshot_body(model)
    presets = List.map(Workspace.list_presets(model.workspace), |p| { name: p.name, command: p.input })
    pinned = Workspace.has_comparison(model.workspace)
    hint = if pinned { "pin" } else { "local" }
    rev = rev_of(model.workspace)
    gp = Graph.workspace_proposal({ app_id, snapshot: snap, persistence_hint: hint, rev, pinned, presets })
    backup_json = Backup.manifest_json(app_id, "${app_id}-rev-${rev.to_str()}", [
        Backup.artifact("instances/${app_id}/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/${app_id}/workspace.txt", "text/plain", snap),
    ])
    line_json = "[${Str.join_with(List.map(lines(model), RocJson.quote), ",")}]"
    Str.join_with([
        "{\"app_id\":\"${app_id}\"",
        "\"message\":${RocJson.quote(model.message)}",
        "\"ok\":${if model.ok { "true" } else { "false" }}",
        "\"lines\":${line_json}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":\"${hint}\"",
        "\"rev\":${rev.to_str()}",
        "\"graph_proposal\":${RocJson.quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

snapshot_base : Model -> Str
snapshot_base = |model|
    if List.is_empty(model.words) and Workspace.is_pristine(model.workspace) {
        ""
    } else {
        cmd = if List.is_empty(model.words) { "" } else { model.workspace.active.input }
        Workspace.encode_lines(cmd, model.workspace)
    }

load_from_command : Str, Workspace.State, Str, Bool -> Model
load_from_command = |cmd, workspace, msg, use_calc_msg|
    if cmd == "" {
        { ..init(0), workspace, message: msg, ok: Bool.True }
    } else {
        words = Str.split_on(cmd, " ")
        if validate(words) != "" {
            { ..init(0), workspace, message: msg, ok: Bool.True }
        } else {
            { ..init(0), words, extra_lines: [], workspace, ok: Bool.True, message: if use_calc_msg { ok_message(Commands.arg(words, 0)) } else { msg } }
        }
    }

restore_base : Str -> Model
restore_base = |text| {
    if text == "" {
        init(0)
    } else if Str.starts_with(text, "ws1\n") {
        match Workspace.decode_lines(text, Workspace.initial(Workspace.default_history_cap)) {
            Err(_) => init(0)
            Ok(decoded) => load_from_command(decoded.command, decoded.state, help, Bool.True)
        }
    } else {
        m = apply(init(0), Str.split_on(Str.trim(text), " "))
        if m.ok { m } else { init(0) }
    }
}

## Oracles: existing hand-solved final-exam and GPA arithmetic preserved
## verbatim, plus plus/minus grades, cumulative combiner, target solver,
## workspace commands, and id-graph / id.backup/v2 records.

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award, undo takes back one move. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Button row + Panel actions drive the same commands as
## the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: current 95, final worth 20%, target 90. Needed on final (%)?" } else if level == 2 { "Job 2: current 82, final worth 40%, target 86. Needed on final (%)?" } else if level == 3 { "Job 3: gpa A 3cr B 4cr. Answer GPA x 100 (3.43 is 343)." } else if level == 4 { "Job 4: current 80, final worth 50%, target 85. Needed on final (%)?" } else if level == 5 { "Job 5: cumul 3.50 over 60cr, then A 3cr B+ 3cr. Cumulative GPA x 100?" } else if level == 6 { "Job 6: target 3.50 from 3.40/60cr with 15cr term. Required term GPA x 100?" } else if level == 7 { "Job 7: gpa A- 3cr B+ 3cr B- 4cr. Answer GPA x 100." } else if level == 8 { "Job 8: current 70, final worth 40%, target 82. Needed on final (%)?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 70 } else if level == 2 { 92 } else if level == 3 { 343 } else if level == 4 { 90 } else if level == 5 { 351 } else if level == 6 { 390 } else if level == 7 { 318 } else if level == 8 { 100 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "%" } else if level == 2 { "%" } else if level == 3 { "GPA hundredths" } else if level == 4 { "%" } else if level == 5 { "GPA hundredths" } else if level == 6 { "GPA hundredths" } else if level == 7 { "GPA hundredths" } else if level == 8 { "%" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Secured: 95 x 80% of the grade." } else if level == 2 { "Secured: 82 x 60% of the grade." } else if level == 3 { "Quality points: A=4.0 x 3, B=3.0 x 4." } else if level == 4 { "Secured: 80 x 50% = 40 points." } else if level == 5 { "Prior quality: 3.50 x 60 = 210.00." } else if level == 6 { "Goal quality: 3.50 x 75cr = 262.50; prior is 3.40 x 60 = 204." } else if level == 7 { "Quality: A- 3.7x3 + B+ 3.3x3 + B- 2.7x4." } else if level == 8 { "Secured: 70 x 60% = 42 points." } else { "" }
} else if which == 2 {
    if level == 1 { "You need 90 - 76 = 14 points from the final 20%." } else if level == 2 { "You need 86 - 49.2 = 36.8 points from 40%." } else if level == 3 { "That is 24.0 points over 7 credits." } else if level == 4 { "You need 85 - 40 = 45 from the final half." } else if level == 5 { "Term adds A 3cr + B+ 3cr = 21.90; total 231.90 over 66cr." } else if level == 6 { "The term must add 58.50 quality points over 15 credits." } else if level == 7 { "That is 31.8 points over 10 credits." } else if level == 8 { "You need 82 - 42 = 40 points from the final 40%." } else { "" }
} else {
    if level == 1 { "14 / 0.20 is the needed percent." } else if level == 2 { "36.8 / 0.40 is the needed percent." } else if level == 3 { "24 / 7 = 3.43, so answer 343." } else if level == 4 { "45 / 0.50 is the needed percent." } else if level == 5 { "231.90 / 66 = 3.51, so answer 351." } else if level == 6 { "58.50 / 15 = 3.90, so answer 390." } else if level == 7 { "31.8 / 10 = 3.18, so answer 318." } else if level == 8 { "40 / 0.40 - a perfect final, exactly." } else { "" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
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
        ok: Bool.True, extra_lines: [],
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
    ok: Bool.True, extra_lines: [],
    message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True, extra_lines: [],
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True, extra_lines: [],
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True, extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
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
                ok: Bool.True, extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True, extra_lines: [],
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
                ok: Bool.True, extra_lines: [],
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
                ok: Bool.True, extra_lines: [],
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
                ok: Bool.True, extra_lines: [],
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
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 grade jobs - exact percents and GPA hundredths.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator rows untouched while idle (records stay
## exact), game rows plus the button row during/after a campaign.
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
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 999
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
        ok: Bool.True, extra_lines: [],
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

restore_body : Str -> Model
restore_body = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}


expect lines(example(init(0))) == ["Needed on final: 102.0%", "Above 100%: the target is out of reach even with a perfect final."]
expect lines(update(init(0), 1, "needed 82 40 86")) == ["Needed on final: 92.0%"]
expect lines(update(init(0), 1, "needed 95 20 90")) == ["Needed on final: 70.0%"]
expect lines(update(init(0), 1, "gpa A 3 B 4")) == ["Credits: 7", "Quality points: 24.0", "GPA: 3.43"]
expect lines(update(init(0), 1, "gpa A 4")) == ["Credits: 4", "Quality points: 16.0", "GPA: 4.00"]
expect !update(init(0), 1, "needed 82 0 90").ok
expect !update(init(0), 1, "needed 82 40 101").ok
expect !update(init(0), 1, "gpa E 3").ok
expect !update(init(0), 1, "gpa A 0").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "gpa A 3 B 4"))) == update(init(0), 1, "gpa A 3 B 4")
expect Str.contains(records(update(init(0), 1, "gpa A 3 B 4")), "GPA: 3.43")
expect Str.contains(view(example(init(0))), "Grade & GPA Calculator")

# Plus/minus grading scale (exact integer tenths).
expect lines(update(init(0), 1, "gpa A- 3 B+ 3 B- 4")) == [
    "Credits: 10",
    "Quality points: 31.8",
    "GPA: 3.18",
]

# Cumulative GPA combiner: 3.50 over 60 cr (=210.00) + A(3)+B+(3) (=21.90) => 231.90 / 66 = 3.51.
expect lines(update(init(0), 1, "cumul 3.50 60 A 3 B+ 3")) == [
    "Term GPA: 3.65 (6 cr)",
    "Total credits: 66",
    "Cumulative GPA: 3.51",
]

# Target cumulative GPA solver: achievable, already secured, and out of reach.
expect {
    t_ok = lines(update(init(0), 1, "target 3.40 60 15 3.50"))
    t_done = lines(update(init(0), 1, "target 3.80 60 15 3.00"))
    t_high = lines(update(init(0), 1, "target 3.00 90 15 3.30"))
    t_ok == ["Required term GPA: 3.90", "Status: Achievable", "Total credits after term: 75"]
        and t_done == ["Required term GPA: 0.00", "Status: Already secured"]
        and t_high == ["Required term GPA: 5.10", "Status: Out of reach (above 4.00)", "Total credits after term: 105"]
        and !update(init(0), 1, "target 4.50 60 15 3.50").ok
}

# Workspace commands: preset, pin, compare, undo, redo, export, ws1 roundtrip & id.backup/v2.
expect {
    m0 = update(init(0), 1, "gpa A 3 B 4")
    m1 = update(m0, 1, "preset save spring")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "cumul 3.50 60 A 3 B+ 3")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    undone = update(m4, 1, "undo")
    redone = update(undone, 1, "redo")
    exp = update(m4, 1, "export graph")
    rec = records(m4)
    List.any(cmp.extra_lines, |l| l == "Comparison: Different inputs")
        and Commands.arg(undone.words, 0) == "gpa"
        and Commands.arg(redone.words, 0) == "cumul"
        and exp.ok
        and Str.contains(rec, "\"id.backup/v2\"")
        and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
        and restore_body(snapshot_body(m4)).words == m4.words
        and restore_body(snapshot_body(m4)).workspace == m4.workspace
        and !List.any(Str.to_utf8(stdio_view(m4)), |b| b == 27)
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 70"), 1, "answer 92"), 1, "answer 343"), 1, "answer 90"), 1, "answer 351"), 1, "answer 390"), 1, "answer 318"), 1, "answer 100")
    won.game_status == 2 and won.game_level == 8 and won.game_score > 0
        and Str.contains(view(won), "YOU WIN")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and Str.contains(view(m1), "[Answer]")
        and snapshot_body(restore_body(snapshot_body(m2))) == snapshot_body(m2)
        and update(m1, 1, "quit").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
}
