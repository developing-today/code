import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import graph.Graph
import graph.Backup
import lib.RocJson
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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", panel_actions(model))

## Panel actions mirror the Buttons row exactly: only actions that work
## verbatim in the current state are offered (no dead Play mid-job, no
## Answer while idle, no Undo with nothing to take back, no minus at
## pick 1, no plus at pick 999).
panel_actions = |model| if model.game_status == 1 {
    List.concat(
        List.concat(
            [{ id: "answer", action: "answer", label: "Answer" }],
            if model.game_pick < 999 {
                [{ id: "plus", action: "+", label: "+" }, { id: "plus10", action: "+10", label: "+10" }, { id: "plus100", action: "+100", label: "+100" }]
            } else {
                []
            },
        ),
        List.concat(
            if model.game_pick > 1 {
                [{ id: "minus", action: "-", label: "-" }, { id: "minus10", action: "-10", label: "-10" }, { id: "minus100", action: "-100", label: "-100" }]
            } else {
                []
            },
            List.concat(
                [{ id: "hint", action: "hint", label: "Hint" }],
                List.concat(
                    if model.has_prev { [{ id: "undo", action: "undo", label: "Undo" }] } else { [] },
                    [{ id: "quit", action: "quit", label: "Quit" }, { id: "reset", action: "reset", label: "Reset" }, { id: "help", action: "help", label: "Help" }],
                ),
            ),
        ),
    )
} else if model.game_status == 2 or model.game_status == 3 {
    [
        { id: "next", action: "next", label: "Next" },
        { id: "quit", action: "quit", label: "Quit" },
        { id: "reset", action: "reset", label: "Reset" },
        { id: "example", action: "example", label: "Example" },
        { id: "help", action: "help", label: "Help" },
    ]
} else {
    [
        { id: "play", action: "play", label: "Play" },
        { id: "example", action: "example", label: "Example" },
        { id: "reset", action: "reset", label: "Reset" },
        { id: "help", action: "help", label: "Help" },
    ]
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    folded = lower_word(Str.trim(raw))
    if folded == "reset" {
        reset_model(model)
    } else if folded == "example" {
        example(model)
    } else if folded == "help" or folded == "?" or folded == "how to use" {
        { ..model, ok: Bool.True, message: "${help} ${workspace_help}" }
    } else {
        Commands.dispatch_rows(model, canon_raw(raw), 400, "Use needed, gpa, cumul or target. ${help} ${workspace_help}", { reset: init, example, apply: dispatch })
    }
}

## Resetting mid-campaign (or after a win/loss) advances the layout, so
## a revealed answer cannot be replayed for free on the same job set.
## Resetting while idle keeps the current layout (seed 0 stays legacy).
reset_model : Model -> Model
reset_model = |model| if model.game_status == 0 {
    init(model.game_variant)
} else {
    init((model.game_variant + 1) % 4)
}

## Button labels are capitalised ("Play", "Reset", "How to use" sends
## "help"); typing a label verbatim must work, so whole-line host
## commands and the command head are case-folded, grade letters are
## upper-cased, and preset names keep their case.
canon_raw : Str -> Str
canon_raw = |raw| {
    folded = lower_word(Str.trim(raw))
    if folded == "reset" or folded == "example" or folded == "help" or folded == "?" { folded } else { raw }
}

lower_word : Str -> Str
lower_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper_word : Str -> Str
upper_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

canon_words : List(Str) -> List(Str)
canon_words = |words| canon_from(words, 0, lower_word(Commands.arg(words, 0)))

canon_from : List(Str), U64, Str -> List(Str)
canon_from = |words, index, head| match words {
    [] => []
    [word, .. as rest] => {
        canon = if index == 0 {
            head
        } else if (head == "gpa" and index % 2 == 1) or (head == "cumul" and index >= 3 and index % 2 == 1) {
            upper_word(word)
        } else if index == 1 and (head == "preset" or head == "pin" or head == "export" or head == "history") {
            lower_word(word)
        } else {
            word
        }
        List.prepend(canon_from(rest, index + 1, head), canon)
    }
}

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
    game_variant : U64,
}

title = "Grade & GPA Calculator"
app_id = "grade-gpa-calc"
help = "GOAL: clear 8 grade jobs (exact percents and GPA hundredths, grade S at 1800+). Play with play (answer <n>, + / +10 / +100, hint, undo, next, quit), or use the calculator. Enter needed 78 30 85, gpa B 3 C+ 4, cumul 3.10 40 B 3, or target 3.00 40 12 3.10."
workspace_help = "Workspace: presets, preset save|load|del <name>, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |seed| {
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
    game_variant: seed % 4,
}

example : Model -> Model
example = |model| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: "ERROR: example is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first, so it cannot leak or wipe the job." }
} else {
    apply(model, ["needed", "82", "40", "90"])
}

dispatch : Model, List(Str) -> Model
dispatch = |model, raw_words| {
    words = canon_words(raw_words)
    head = Commands.arg(words, 0)
    if model.game_status == 1 and (head == "export" or head == "history" or head == "presets" or head == "preset" or head == "pin" or head == "compare" or head == "redo") {
        { ..model, ok: Bool.False, message: "ERROR: workspace commands are paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first, so the campaign cannot be rewound or wiped." }
    } else {
        dispatch_canon(model, words)
    }
}

dispatch_canon : Model, List(Str) -> Model
dispatch_canon = |model, words| match Commands.arg(words, 0) {
    "export" => WorkspaceCommands.export(model, words, app_id)
    "history" => WorkspaceCommands.history(model, words)
    "presets" => WorkspaceCommands.presets(model, words)
    "preset" => WorkspaceCommands.preset(model, words, model.workspace.active.input, model.workspace.active.summary, apply_ws)
    "pin" => WorkspaceCommands.pin(model, words, model.workspace.active.input, model.workspace.active.summary)
    "compare" => WorkspaceCommands.compare(model, words)
    "undo" => if model.game_status == 1 and List.len(words) == 1 {
        if model.has_prev { game_undo(model) } else { { ..model, ok: Bool.False, message: "ERROR: nothing to undo on this job yet; undo only takes back your pick." } }
    } else if model.game_status != 0 and List.len(words) == 1 {
        { ..model, ok: Bool.False, message: "ERROR: the campaign is finished; undo cannot resurrect it. Type next to play again or reset to clear." }
    } else { WorkspaceCommands.undo(model, words, apply_ws) }
    "redo" => WorkspaceCommands.redo(model, words, apply_ws)
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => handle_answer(model, List.concat(["answer"], List.drop_first(words, 1)))
    "go" => handle_answer(model, List.concat(["answer"], List.drop_first(words, 1)))
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, words, 1, Bool.True)
    "+10" => adjust_pick(model, words, 10, Bool.True)
    "+100" => adjust_pick(model, words, 100, Bool.True)
    "up" => adjust_pick(model, words, 1, Bool.True)
    "right" => adjust_pick(model, words, 1, Bool.True)
    "more" => adjust_pick(model, words, 1, Bool.True)
    "w" => adjust_pick(model, words, 1, Bool.True)
    "d" => adjust_pick(model, words, 1, Bool.True)
    "-" => adjust_pick(model, words, 1, Bool.False)
    "-10" => adjust_pick(model, words, 10, Bool.False)
    "-100" => adjust_pick(model, words, 100, Bool.False)
    "down" => adjust_pick(model, words, 1, Bool.False)
    "left" => adjust_pick(model, words, 1, Bool.False)
    "less" => adjust_pick(model, words, 1, Bool.False)
    "s" => adjust_pick(model, words, 1, Bool.False)
    "a" => adjust_pick(model, words, 1, Bool.False)
    "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, extra_lines: [], message: "${Campaign.score_text(model)} Grade: ${grade_of(model)} (S at 1800, A 1500, B 1100, C 700, D 350)." } } else { { ..model, ok: Bool.False, message: "ERROR: type score on its own; nothing changed." } }
    "quit" => quit_game(model, words)
    "stop" => quit_game(model, words)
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
        "Try needed 78 30 85, gpa B 3 C+ 4, cumul 3.10 40 B 3, or target 3.00 40 12 3.10."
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
        { ..model, ok: Bool.False, message: "ERROR: the calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first, so it cannot answer the job." }
    } else {
    err = validate(words)
    if err != "" {
        { ..model, ok: Bool.False, message: "ERROR: ${err} Nothing changed." }
    } else {
        cmd = Str.join_with(words, " ")
        workspace = Workspace.finish_calculation(model.workspace, cmd, { input: cmd, summary: summary_for(words) })
        cleared = Campaign.cleared(model)
        base = if model.game_status == 2 or model.game_status == 3 {
            { ..cleared, game_variant: (model.game_variant + 1) % 4 }
        } else {
            cleared
        }
        { ..base, words, extra_lines: [], workspace, ok: Bool.True, message: ok_message(Commands.arg(words, 0)) }
    }
    }
}

apply_ws : Model, Workspace.State, Str -> Model
apply_ws = |model, workspace, msg| {
    parts = Campaign.split(workspace.active.input)
    variant = if model.game_status == 2 or model.game_status == 3 {
        (model.game_variant + 1) % 4
    } else {
        model.game_variant
    }
    base = load_from_command(parts.base, workspace, msg, Bool.False, variant)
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
    snap = snapshot(model)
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

## Layout variant (seed % 4) rides as a trailing marker line when
## nonzero, so the seed choice survives restore; variant-0 and legacy
## snapshots (no marker) stay byte-identical on the original layout.
snapshot_base : Model -> Str
snapshot_base = |model| {
    base = if List.is_empty(model.words) and Workspace.is_pristine(model.workspace) {
        ""
    } else {
        cmd = if List.is_empty(model.words) { "" } else { model.workspace.active.input }
        Workspace.encode_lines(cmd, model.workspace)
    }
    variant = model.game_variant % 4
    if variant == 0 {
        base
    } else if base == "" {
        "grade-variant-${variant.to_str()}"
    } else {
        "${base}\ngrade-variant-${variant.to_str()}"
    }
}

drop_last_strs : List(Str) -> List(Str)
drop_last_strs = |xs| match xs {
    [] => []
    [x, .. as rest] => if List.is_empty(rest) { [] } else { List.prepend(drop_last_strs(rest), x) }
}

split_variant : Str -> { base : Str, variant : U64 }
split_variant = |text| {
    split_lines = Str.split_on(text, "\n")
    last = if List.is_empty(split_lines) { "" } else { Commands.arg(split_lines, List.len(split_lines) - 1) }
    variant = if last == "grade-variant-1" {
        1
    } else if last == "grade-variant-2" {
        2
    } else if last == "grade-variant-3" {
        3
    } else {
        0
    }
    if variant == 0 {
        { base: text, variant: 0 }
    } else {
        { base: Str.join_with(drop_last_strs(split_lines), "\n"), variant }
    }
}

load_from_command : Str, Workspace.State, Str, Bool, U64 -> Model
load_from_command = |cmd, workspace, msg, use_calc_msg, variant|
    if cmd == "" {
        { ..init(variant), workspace, message: msg, ok: Bool.True }
    } else {
        words = canon_words(Str.split_on(cmd, " "))
        if validate(words) != "" {
            { ..init(variant), workspace, message: msg, ok: Bool.True }
        } else {
            { ..init(variant), words, extra_lines: [], workspace, ok: Bool.True, message: if use_calc_msg { ok_message(Commands.arg(words, 0)) } else { msg } }
        }
    }

restore_base : Str -> Model
restore_base = |text| {
    split = split_variant(text)
    if split.base == "" {
        init(split.variant)
    } else if Str.starts_with(split.base, "ws1\n") {
        match Workspace.decode_lines(split.base, Workspace.initial(Workspace.default_history_cap)) {
            Err(_) => init(0)
            Ok(decoded) => load_from_command(decoded.command, decoded.state, help, Bool.True, split.variant)
        }
    } else {
        m = apply(init(split.variant), Str.split_on(Str.trim(split.base), " "))
        if m.ok { m } else { init(0) }
    }
}

## Oracles: existing hand-solved final-exam and GPA arithmetic preserved
## verbatim, plus plus/minus grades, cumulative combiner, target solver,
## workspace commands, and id-graph / id.backup/v2 records.

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs in four seed layouts (variant = seed % 4;
## layout 0 is the original job set, so seed-0 hosts and legacy
## snapshots replay identically), exact answers only: too low falls
## short, too high overshoots. Three tries per job, hints shave the
## award and stay bought across a lost life (the exact answer is never
## revealed on a retry), undo takes back only the pick. Winning
## escalates the next campaign to a new layout with 2 lives; losing
## eases the retry to a new layout with 4 lives; quit, reset,
## calculator and example after a finished campaign also advance the
## layout, so revealed answers cannot be replayed for free. Status:
## 0 idle, 1 playing, 2 won, 3 lost. The calculator, example and
## workspace are paused mid-job (quit first) so a stale result can
## never answer a job. The state-aware Buttons row + Panel actions
## drive the same verbatim commands as the text box and terminal.

JobSpec : { prompt : Str, answer : U64, unit : Str, hint1 : Str, hint2 : Str, hint3 : Str }

## Four layouts, same job types per level. Answers are exact percents
## or GPA hundredths under the calculator's own rounding; hint 3 gives
## the final division, never the answer itself.
job_spec : U64, U64 -> JobSpec
job_spec = |level, variant| {
    v = variant % 4
    if level == 1 {
        if v == 1 {
            { prompt: "Job 1: current 90, final worth 25%, target 84. Needed on final (%)?", answer: 66, unit: "%", hint1: "Secured: 90 x 75% of the grade.", hint2: "You need 84 - 67.5 = 16.5 points from the final 25%.", hint3: "16.5 / 0.25 is the needed percent." }
        } else if v == 2 {
            { prompt: "Job 1: current 88, final worth 20%, target 86. Needed on final (%)?", answer: 78, unit: "%", hint1: "Secured: 88 x 80% of the grade.", hint2: "You need 86 - 70.4 = 15.6 points from the final 20%.", hint3: "15.6 / 0.20 is the needed percent." }
        } else if v == 3 {
            { prompt: "Job 1: current 92, final worth 40%, target 90. Needed on final (%)?", answer: 87, unit: "%", hint1: "Secured: 92 x 60% of the grade.", hint2: "You need 90 - 55.2 = 34.8 points from the final 40%.", hint3: "34.8 / 0.40 is the needed percent." }
        } else {
            { prompt: "Job 1: current 95, final worth 20%, target 90. Needed on final (%)?", answer: 70, unit: "%", hint1: "Secured: 95 x 80% of the grade.", hint2: "You need 90 - 76 = 14 points from the final 20%.", hint3: "14 / 0.20 is the needed percent." }
        }
    } else if level == 2 {
        if v == 1 {
            { prompt: "Job 2: current 75, final worth 40%, target 83. Needed on final (%)?", answer: 95, unit: "%", hint1: "Secured: 75 x 60% of the grade.", hint2: "You need 83 - 45 = 38 points from the final 40%.", hint3: "38 / 0.40 is the needed percent." }
        } else if v == 2 {
            { prompt: "Job 2: current 70, final worth 50%, target 80. Needed on final (%)?", answer: 90, unit: "%", hint1: "Secured: 70 x 50% of the grade.", hint2: "You need 80 - 35 = 45 points from the final 50%.", hint3: "45 / 0.50 is the needed percent." }
        } else if v == 3 {
            { prompt: "Job 2: current 78, final worth 30%, target 84. Needed on final (%)?", answer: 98, unit: "%", hint1: "Secured: 78 x 70% of the grade.", hint2: "You need 84 - 54.6 = 29.4 points from the final 30%.", hint3: "29.4 / 0.30 is the needed percent." }
        } else {
            { prompt: "Job 2: current 82, final worth 40%, target 86. Needed on final (%)?", answer: 92, unit: "%", hint1: "Secured: 82 x 60% of the grade.", hint2: "You need 86 - 49.2 = 36.8 points from the final 40%.", hint3: "36.8 / 0.40 is the needed percent." }
        }
    } else if level == 3 {
        if v == 1 {
            { prompt: "Job 3: gpa B+ 3cr A- 3cr. Answer GPA x 100 (3.43 is 343).", answer: 350, unit: "GPA hundredths", hint1: "Quality points: B+=3.3 x 3, A-=3.7 x 3.", hint2: "That is 21.0 points over 6 credits.", hint3: "21.0 / 6, x 100 and rounded." }
        } else if v == 2 {
            { prompt: "Job 3: gpa A- 4cr B+ 2cr. Answer GPA x 100 (3.43 is 343).", answer: 357, unit: "GPA hundredths", hint1: "Quality points: A-=3.7 x 4, B+=3.3 x 2.", hint2: "That is 21.4 points over 6 credits.", hint3: "21.4 / 6, x 100 and rounded." }
        } else if v == 3 {
            { prompt: "Job 3: gpa B- 3cr C+ 4cr. Answer GPA x 100 (3.43 is 343).", answer: 247, unit: "GPA hundredths", hint1: "Quality points: B-=2.7 x 3, C+=2.3 x 4.", hint2: "That is 17.3 points over 7 credits.", hint3: "17.3 / 7, x 100 and rounded." }
        } else {
            { prompt: "Job 3: gpa A 3cr B 4cr. Answer GPA x 100 (3.43 is 343).", answer: 343, unit: "GPA hundredths", hint1: "Quality points: A=4.0 x 3, B=3.0 x 4.", hint2: "That is 24.0 points over 7 credits.", hint3: "24.0 / 7, x 100 and rounded." }
        }
    } else if level == 4 {
        if v == 1 {
            { prompt: "Job 4: current 84, final worth 50%, target 88. Needed on final (%)?", answer: 92, unit: "%", hint1: "Secured: 84 x 50% = 42 points.", hint2: "You need 88 - 42 = 46 from the final half.", hint3: "46 / 0.50 is the needed percent." }
        } else if v == 2 {
            { prompt: "Job 4: current 60, final worth 40%, target 74. Needed on final (%)?", answer: 95, unit: "%", hint1: "Secured: 60 x 60% of the grade.", hint2: "You need 74 - 36 = 38 points from the final 40%.", hint3: "38 / 0.40 is the needed percent." }
        } else if v == 3 {
            { prompt: "Job 4: current 72, final worth 60%, target 78. Needed on final (%)?", answer: 82, unit: "%", hint1: "Secured: 72 x 40% of the grade.", hint2: "You need 78 - 28.8 = 49.2 points from the final 60%.", hint3: "49.2 / 0.60 is the needed percent." }
        } else {
            { prompt: "Job 4: current 80, final worth 50%, target 85. Needed on final (%)?", answer: 90, unit: "%", hint1: "Secured: 80 x 50% = 40 points.", hint2: "You need 85 - 40 = 45 from the final half.", hint3: "45 / 0.50 is the needed percent." }
        }
    } else if level == 5 {
        if v == 1 {
            { prompt: "Job 5: cumul 3.20 over 45cr, then A 4cr B 3cr. Cumulative GPA x 100?", answer: 325, unit: "GPA hundredths", hint1: "Prior quality: 3.20 x 45 = 144.00.", hint2: "Term adds A 4cr + B 3cr = 25.00; total 169.00 over 52cr.", hint3: "169.00 / 52, x 100 and rounded." }
        } else if v == 2 {
            { prompt: "Job 5: cumul 2.80 over 30cr, then B+ 3cr A- 3cr. Cumulative GPA x 100?", answer: 292, unit: "GPA hundredths", hint1: "Prior quality: 2.80 x 30 = 84.00.", hint2: "Term adds B+ 3cr + A- 3cr = 21.00; total 105.00 over 36cr.", hint3: "105.00 / 36, x 100 and rounded." }
        } else if v == 3 {
            { prompt: "Job 5: cumul 3.60 over 90cr, then B 3cr A- 3cr. Cumulative GPA x 100?", answer: 358, unit: "GPA hundredths", hint1: "Prior quality: 3.60 x 90 = 324.00.", hint2: "Term adds B 3cr + A- 3cr = 20.10; total 344.10 over 96cr.", hint3: "344.10 / 96, x 100 and rounded." }
        } else {
            { prompt: "Job 5: cumul 3.50 over 60cr, then A 3cr B+ 3cr. Cumulative GPA x 100?", answer: 351, unit: "GPA hundredths", hint1: "Prior quality: 3.50 x 60 = 210.00.", hint2: "Term adds A 3cr + B+ 3cr = 21.90; total 231.90 over 66cr.", hint3: "231.90 / 66, x 100 and rounded." }
        }
    } else if level == 6 {
        if v == 1 {
            { prompt: "Job 6: target 3.20 from 3.10/50cr with 12cr term. Required term GPA x 100?", answer: 362, unit: "GPA hundredths", hint1: "Goal quality: 3.20 x 62cr = 198.40; prior is 3.10 x 50 = 155.", hint2: "The term must add 43.40 quality points over 12 credits.", hint3: "43.40 / 12, x 100 and rounded." }
        } else if v == 2 {
            { prompt: "Job 6: target 3.00 from 2.90/40cr with 15cr term. Required term GPA x 100?", answer: 327, unit: "GPA hundredths", hint1: "Goal quality: 3.00 x 55cr = 165.00; prior is 2.90 x 40 = 116.", hint2: "The term must add 49.00 quality points over 15 credits.", hint3: "49.00 / 15, x 100 and rounded." }
        } else if v == 3 {
            { prompt: "Job 6: target 3.38 from 3.30/75cr with 12cr term. Required term GPA x 100?", answer: 388, unit: "GPA hundredths", hint1: "Goal quality: 3.38 x 87cr = 294.06; prior is 3.30 x 75 = 247.50.", hint2: "The term must add 46.56 quality points over 12 credits.", hint3: "46.56 / 12, x 100 and rounded." }
        } else {
            { prompt: "Job 6: target 3.50 from 3.40/60cr with 15cr term. Required term GPA x 100?", answer: 390, unit: "GPA hundredths", hint1: "Goal quality: 3.50 x 75cr = 262.50; prior is 3.40 x 60 = 204.", hint2: "The term must add 58.50 quality points over 15 credits.", hint3: "58.50 / 15, x 100 and rounded." }
        }
    } else if level == 7 {
        if v == 1 {
            { prompt: "Job 7: gpa B 4cr C+ 3cr A- 2cr. Answer GPA x 100.", answer: 292, unit: "GPA hundredths", hint1: "Quality: B 3.0x4 + C+ 2.3x3 + A- 3.7x2.", hint2: "That is 26.3 points over 9 credits.", hint3: "26.3 / 9, x 100 and rounded." }
        } else if v == 2 {
            { prompt: "Job 7: gpa C+ 3cr B- 3cr A 3cr. Answer GPA x 100.", answer: 300, unit: "GPA hundredths", hint1: "Quality: C+ 2.3x3 + B- 2.7x3 + A 4.0x3.", hint2: "That is 27.0 points over 9 credits.", hint3: "27.0 / 9, x 100 and rounded." }
        } else if v == 3 {
            { prompt: "Job 7: gpa A 2cr B- 4cr C 3cr. Answer GPA x 100.", answer: 276, unit: "GPA hundredths", hint1: "Quality: A 4.0x2 + B- 2.7x4 + C 2.0x3.", hint2: "That is 24.8 points over 9 credits.", hint3: "24.8 / 9, x 100 and rounded." }
        } else {
            { prompt: "Job 7: gpa A- 3cr B+ 3cr B- 4cr. Answer GPA x 100.", answer: 318, unit: "GPA hundredths", hint1: "Quality: A- 3.7x3 + B+ 3.3x3 + B- 2.7x4.", hint2: "That is 31.8 points over 10 credits.", hint3: "31.8 / 10, x 100 and rounded." }
        }
    } else if level == 8 {
        if v == 1 {
            { prompt: "Job 8: current 76, final worth 30%, target 82. Needed on final (%)?", answer: 96, unit: "%", hint1: "Secured: 76 x 70% of the grade.", hint2: "You need 82 - 53.2 = 28.8 points from the final 30%.", hint3: "28.8 / 0.30 is the needed percent." }
        } else if v == 2 {
            { prompt: "Job 8: current 68, final worth 20%, target 74. Needed on final (%)?", answer: 98, unit: "%", hint1: "Secured: 68 x 80% of the grade.", hint2: "You need 74 - 54.4 = 19.6 points from the final 20%.", hint3: "19.6 / 0.20 is the needed percent." }
        } else if v == 3 {
            { prompt: "Job 8: current 68, final worth 50%, target 80. Needed on final (%)?", answer: 92, unit: "%", hint1: "Secured: 68 x 50% = 34 points.", hint2: "You need 80 - 34 = 46 from the final half.", hint3: "46 / 0.50 is the needed percent." }
        } else {
            { prompt: "Job 8: current 70, final worth 40%, target 82. Needed on final (%)?", answer: 100, unit: "%", hint1: "Secured: 70 x 60% = 42 points.", hint2: "You need 82 - 42 = 40 points from the final 40%.", hint3: "40 / 0.40 is the needed percent." }
        }
    } else {
        { prompt: "", answer: 0, unit: "", hint1: "", hint2: "", hint3: "" }
    }
}

spec_of : Model -> JobSpec
spec_of = |m| job_spec(m.game_level, m.game_variant)

## Undo takes back only the pick. Tries, lives, hints, score and streak
## already spent stay spent, so a wrong answer or a paid hint cannot be
## refunded after seeing what it revealed.
game_undo : Model -> Model
game_undo = |m| {
    back = { ..m, game_pick: m.prev_pick, has_prev: Bool.False }
    { ..back, ok: Bool.True, extra_lines: [], message: "Pick back to ${back.game_pick.to_str()}; tries, lives, hints and score already spent stand. ${Campaign.score_text(back)}" }
}

## Perfect campaign scores 1980. S/A/B/C/D are all reachable on a win
## (hints and misses shave the total); a loss grades F however much
## score was banked before the last life went.
grade_text : U64 -> Str
grade_text = |score| if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1100 { "B" } else if score >= 700 { "C" } else if score >= 350 { "D" } else { "F" }

grade_of : Model -> Str
grade_of = |m| if m.game_status == 3 { "F" } else { grade_text(m.game_score) }

start_campaign : Model -> Model
start_campaign = |m| {
    variant = if m.game_status == 2 or m.game_status == 3 {
        (m.game_variant + 1) % 4
    } else {
        m.game_variant % 4
    }
    lives = if m.game_status == 2 {
        2
    } else if m.game_status == 3 {
        4
    } else {
        3
    }
    note = if m.game_status == 2 {
        " Champion handicap: 2 lives."
    } else if m.game_status == 3 {
        " Mercy retry: 4 lives."
    } else {
        ""
    }
    started = Campaign.started(m)
    { ..started,
        game_variant: variant,
        game_lives: lives,
        ok: Bool.True, extra_lines: [],
        message: "Layout ${(variant + 1).to_str()}/4, job 1/8: GOAL answer exactly - no shortage, no overshoot. + / +10 / +100 sets your pick, answer commits it (or answer <n>).${note}",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play or next on its own to start a campaign; nothing changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "ERROR: finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss; nothing changed." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    { ..m, ok: Bool.False, message: "ERROR: type quit on its own; nothing changed." }
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "ERROR: no game running. Type play to start the 8-job challenge." }
} else {
    cleared = Campaign.cleared(m)
    variant = (m.game_variant + 1) % 4
    { ..cleared,
        game_variant: variant,
        ok: Bool.True, extra_lines: [],
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()} (grade F - abandoned). Next play uses layout ${(variant + 1).to_str()}/4, or use the calculator.",
    }
}

adjust_pick : Model, List(Str), U64, Bool -> Model
adjust_pick = |model, words, delta, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type +, +10, +100, -, -10 or -100 on its own to set your pick; nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play first, then + / - sets your pick; nothing changed." }
    } else {
        pick = if up {
            if model.game_pick + delta > 999 { 999 } else { model.game_pick + delta }
        } else if model.game_pick > delta {
            model.game_pick - delta
        } else {
            1
        }
        if pick == model.game_pick {
            { ..model, ok: Bool.False, message: "ERROR: pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999; nothing changed." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True, extra_lines: [],
                message: "Pick: ${pick.to_str()} ${spec_of(model).unit}. Answer to commit it, undo to take it back.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type hint on its own; nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play first; hints belong to a running job; nothing changed." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "NOTICE: hint 3/3: ${spec_of(model).hint3} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        spec = spec_of(model)
        text = if hints == 1 { spec.hint1 } else if hints == 2 { spec.hint2 } else { spec.hint3 }
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True, extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${text} Each hint takes 15 points off this job's award and stays bought even if a life is lost.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play to start a job, then answer the exact count; nothing changed." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "ERROR: answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
    } else if model.game_level < 1 or model.game_level > 8 or model.game_tries == 0 or model.game_lives == 0 {
        { ..model, ok: Bool.False, message: "ERROR: that campaign state is inconsistent, so no try was used. Quit or reset to start clean." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "ERROR: answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    spec = spec_of(model)
    exact = spec.answer
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        uncapped = model.game_score + award
        score = if uncapped > 1980 { 1980 } else { uncapped }
        streak = if model.game_streak >= 8 { 8 } else { model.game_streak + 1 }
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: streak,
                game_status: 2,
                ok: Bool.True, extra_lines: [],
                message: "Exact - ${exact.to_str()} ${spec.unit}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_text(score)})! Type next for a new layout with 2 lives, quit to leave, or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: streak,
                ok: Bool.True, extra_lines: [],
                message: "Exact - ${exact.to_str()} ${spec.unit}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder; streak ${streak.to_str()}.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${spec.unit} falls short."
        } else {
            "Too high: ${pick.to_str()} ${spec.unit} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            danger = if tries == 1 { " DANGER: last try - a miss costs a life." } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                game_streak: 0,
                ok: Bool.True, extra_lines: [],
                message: "${miss} -10 points, streak lost, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8.${danger} Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True, extra_lines: [],
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8; hints already bought stay bought and the exact answer stays hidden.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${spec.unit}. GAME OVER with ${score.to_str()} points (grade F). Type next to retry a new layout with 4 lives, quit to leave, or reset to clear.",
            }
        }
    }
}

## State-aware Buttons row: every [label] is a command that works
## verbatim when tapped in that state; actions invalid in the current
## phase (Play/Next mid-job, Answer/Hint while idle, Undo with nothing
## to take back, minus at pick 1, plus at pick 999) are omitted.
button_row : Model -> Str
button_row = |m| if m.game_status == 1 {
    plus = if m.game_pick < 999 { " [+] [+10] [+100]" } else { "" }
    minus = if m.game_pick > 1 { " [-] [-10] [-100]" } else { "" }
    undo = if m.has_prev { " [Undo]" } else { "" }
    "Buttons: [Answer]${plus}${minus} [Hint]${undo} [Quit] [Reset] [Help]"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [Next] [Quit] [Reset] [Example] [Help]"
} else {
    "Buttons: [Play] [Example] [Reset] [Help]"
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        spec = spec_of(m)
        head = [
            "Job ${m.game_level.to_str()}/8  Layout: ${(m.game_variant % 4 + 1).to_str()}/4  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "GOAL: exact ${spec.unit} clears job ${m.game_level.to_str()}/8; clear 8/8 to win. Grade S needs 1800+ points.",
            spec.prompt,
            "Pick: ${m.game_pick.to_str()} ${spec.unit}. Answer the exact count!",
            "Grade so far: ${grade_text(m.game_score)} (S 1800, A 1500, B 1100, C 700, D 350).",
        ]
        with_try = if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else {
            head
        }
        if m.game_lives == 1 {
            List.append(with_try, "DANGER: last life - a lost job ends the campaign.")
        } else {
            with_try
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Grade: ${grade_text(m.game_score)}",
            "Type next for a new layout with 2 lives (champion handicap), quit to leave, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Grade: F",
            "Type next to retry a new layout with 4 lives (mercy retry), quit to leave, or reset to clear.",
        ]
    } else {
        [
            "GOAL: clear 8 grade jobs - exact percents and GPA hundredths. Grade S needs 1800+ points.",
            "Type play to start the 8-job challenge, or use the calculator.",
        ]
    }
}

## What hosts show: calculator rows untouched while idle (records stay
## exact), game rows plus the state-aware button row during/after a
## campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    List.append(List.append(lines(m), "GOAL: clear 8 grade jobs (layout ${(m.game_variant % 4 + 1).to_str()}/4) - type play, or use the calculator. Grade S needs 1800+."), button_row(m))
} else {
    List.append(game_lines(m), button_row(m))
}

## Highest score reachable before each job (perfect awards, no misses):
## a restored score above this was minted, not earned.
max_score_before : U64 -> U64
max_score_before = |level| if level <= 1 {
    0
} else if level == 2 {
    125
} else if level == 3 {
    285
} else if level == 4 {
    480
} else if level == 5 {
    710
} else if level == 6 {
    975
} else if level == 7 {
    1275
} else {
    1610
}

## Beyond the kit ranges, a restored campaign must be a state play can
## reach: status/level/lives/tries/hints/streak/pick in range, score a
## multiple of 5 no higher than perfect play could have banked by that
## job (1980 for a win), a loss with no lives/tries/streak, a win on
## job 8, and an armed undo slot saved mid-job on this or the previous
## job with a reachable score. Legacy snapshots satisfy all of this.
game_valid : List(Str) -> Bool
game_valid = |words| if Campaign.valid_words(words, 999) {
    r = Campaign.from_words(init(0), words)
    r.game_status >= 1
        and r.game_status <= 3
        and r.game_level >= 1
        and r.game_level <= 8
        and r.game_lives <= 4
        and r.game_tries <= 3
        and r.game_hints <= 3
        and r.game_streak <= 8
        and r.game_pick >= 1
        and r.game_pick <= 999
        and r.game_score <= 1980
        and r.game_score % 5 == 0
        and (r.game_status != 1 or (r.game_lives >= 1 and r.game_tries >= 1 and r.game_streak < r.game_level and r.game_score <= max_score_before(r.game_level)))
        and (r.game_status != 2 or (r.game_level == 8 and r.game_lives >= 1 and r.game_tries >= 1 and r.game_streak >= 1))
        and (r.game_status != 3 or (r.game_lives == 0 and r.game_tries == 0 and r.game_streak == 0 and r.game_score <= max_score_before(r.game_level)))
        and (!r.has_prev or (r.prev_status == 1 and r.prev_level >= 1 and r.prev_level <= r.game_level and r.prev_level + 1 >= r.game_level and r.prev_lives >= 1 and r.prev_lives <= 4 and r.prev_tries >= 1 and r.prev_tries <= 3 and r.prev_hints <= 3 and r.prev_streak <= 8 and r.prev_pick >= 1 and r.prev_pick <= 999 and r.prev_score % 5 == 0 and r.prev_score <= max_score_before(r.prev_level)))
} else {
    Bool.False
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, extra_lines: [], message: Campaign.score_text(read) }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(text, restore_base, game_valid, with_game, init(0))


expect lines(example(init(0))) == ["Needed on final: 102.0%", "Above 100%: the target is out of reach even with a perfect final."]
expect lines(update(init(0), 1, "needed 82 40 86")) == ["Needed on final: 92.0%"]
expect lines(update(init(0), 1, "needed 95 20 90")) == ["Needed on final: 70.0%"]
expect lines(update(init(0), 1, "gpa A 3 B 4")) == ["Credits: 7", "Quality points: 24.0", "GPA: 3.43"]
expect lines(update(init(0), 1, "gpa A 4")) == ["Credits: 4", "Quality points: 16.0", "GPA: 4.00"]
expect !update(init(0), 1, "needed 82 0 90").ok
expect !update(init(0), 1, "needed 82 40 101").ok
expect !update(init(0), 1, "gpa E 3").ok
expect !update(init(0), 1, "gpa A 0").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "gpa A 3 B 4"))) == update(init(0), 1, "gpa A 3 B 4")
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
        and restore(snapshot(m4)).words == m4.words
        and restore(snapshot(m4)).workspace == m4.workspace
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
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2
        and Str.contains(view(m1), "[Answer]")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
}

# Second pass: capitalised button labels verbatim, enter <n> keeps its
# argument, lowercase grades, undo never refunds tries/hints, workspace
# commands cannot wipe a running campaign, tampered snapshots rejected.
expect {
    m1 = update(init(0), 1, "Play")
    m2 = update(m1, 1, "Answer 1")
    m3 = update(m2, 1, "Hint")
    m4 = update(m3, 1, "Undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2 and m4.game_pick == 1
        and update(m1, 1, "enter 70").game_level == 2
        and update(m1, 1, "go 70").game_level == 2
        and !update(m1, 1, "redo").ok and update(m1, 1, "redo").game_status == 1
        and !update(m1, 1, "preset load spring").ok
        and lines(update(init(0), 1, "GPA a 3 b 4")) == ["Credits: 7", "Quality points: 24.0", "GPA: 3.43"]
        and Str.contains(view(init(0)), "Buttons: [Play] [Example] [Reset] [Help]")
        and update(update(init(0), 1, "gpa A 3"), 1, "Reset").words == []
        and restore("game 1 0 3 0 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 3 9999 3 3 1 0 0 2 0 0 0 0 1 0 0 0 0").game_status == 0
}

# Lose to completion: nine misses spend three lives; undo cannot
# resurrect the loss, next restarts preserving the calculator setup.
expect {
    setup = update(init(0), 1, "gpa A 4")
    lost = update(update(update(update(update(update(update(update(update(update(setup, 1, "play"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0
        and Str.contains(view(lost), "GAME OVER") and Str.contains(view(lost), "grade")
        and update(lost, 1, "undo").game_status == 3
        and update(lost, 1, "Next").game_status == 1
        and update(lost, 1, "next").words == setup.words
}

## Arcade second pass: state-aware verbatim buttons, seed layouts,
## win escalates / loss eases, hint/quit/reset/example farming closed,
## junk input is a loud zero-change error, forged snapshots bounded.

press_n : Model, Str, U64 -> Model
press_n = |model, label, n| if n == 0 {
    model
} else {
    press_n(update(model, 1, label), label, n - 1)
}

# Button-only win on the legacy layout: Play, +100/+10/+ taps, Answer.
# Perfect score 1980 grades S; next escalates to layout 2 with 2 lives.
expect {
    m0 = update(init(0), 1, "Play")
    a1 = update(press_n(press_n(m0, "+10", 6), "+", 9), 1, "Answer")
    a2 = update(press_n(press_n(a1, "+10", 9), "+", 1), 1, "Answer")
    a3 = update(press_n(press_n(press_n(a2, "+100", 3), "+10", 4), "+", 2), 1, "Answer")
    a4 = update(press_n(press_n(a3, "+10", 8), "+", 9), 1, "Answer")
    a5 = update(press_n(press_n(a4, "+100", 3), "+10", 5), 1, "Answer")
    a6 = update(press_n(press_n(press_n(a5, "+100", 3), "+10", 8), "+", 9), 1, "Answer")
    a7 = update(press_n(press_n(press_n(a6, "+100", 3), "+10", 1), "+", 7), 1, "Answer")
    won = update(press_n(press_n(a7, "+10", 9), "+", 9), 1, "Answer")
    again = update(won, 1, "Next")
    won.game_status == 2 and won.game_score == 1980
        and Str.contains(view(won), "Grade: S")
        and Str.contains(view(won), "Buttons: [Next] [Quit] [Reset] [Example] [Help]")
        and !Str.contains(view(won), "[Answer]")
        and again.game_status == 1 and again.game_variant == 1 and again.game_lives == 2
        and update(again, 1, "answer 66").game_level == 2
}

# Seed layouts 2-4 are each playable to a win; seed 4 wraps to legacy.
expect {
    w1 = update(update(update(update(update(update(update(update(update(init(1), 1, "play"), 1, "answer 66"), 1, "answer 95"), 1, "answer 350"), 1, "answer 92"), 1, "answer 325"), 1, "answer 362"), 1, "answer 292"), 1, "answer 96")
    w2 = update(update(update(update(update(update(update(update(update(init(2), 1, "play"), 1, "answer 78"), 1, "answer 90"), 1, "answer 357"), 1, "answer 95"), 1, "answer 292"), 1, "answer 327"), 1, "answer 300"), 1, "answer 98")
    w3 = update(update(update(update(update(update(update(update(update(init(3), 1, "play"), 1, "answer 87"), 1, "answer 98"), 1, "answer 247"), 1, "answer 82"), 1, "answer 358"), 1, "answer 388"), 1, "answer 276"), 1, "answer 92")
    w1.game_status == 2 and w2.game_status == 2 and w3.game_status == 2
        and update(update(init(4), 1, "play"), 1, "answer 70").game_level == 2
        and restore(snapshot(update(init(1), 1, "play"))).game_variant == 1
        and snapshot(restore(snapshot(w1))) == snapshot(w1)
        and restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1").game_variant == 0
        and update(restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1"), 1, "answer 92").game_level == 3
}

# Loss grades F, eases to a new layout with 4 lives; calculator or
# example after the loss also advances the layout (no free replay).
expect {
    lost = update(update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    again = update(lost, 1, "next")
    via_calc = update(update(lost, 1, "gpa A 4"), 1, "play")
    via_example = update(update(lost, 1, "Example"), 1, "play")
    lost.game_status == 3 and Str.contains(view(lost), "Grade: F")
        and again.game_variant == 1 and again.game_lives == 4
        and update(again, 1, "answer 70").game_tries == 2
        and update(again, 1, "answer 66").game_level == 2
        and via_calc.game_variant == 1 and via_example.game_variant == 1
}

# Hint farming closed: hints stay bought across a lost life, the exact
# answer is not revealed on retry, and quit/reset change the layout.
expect {
    m1 = update(init(0), 1, "play")
    hinted = update(update(update(m1, 1, "hint"), 1, "hint"), 1, "hint")
    drained = update(update(update(hinted, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    cleared = update(drained, 1, "answer 70")
    quit = update(update(hinted, 1, "Quit"), 1, "Play")
    reset = update(update(hinted, 1, "Reset"), 1, "Play")
    drained.game_lives == 2 and drained.game_hints == 3
        and !Str.contains(drained.message, "exact answer was")
        and cleared.game_level == 2 and cleared.game_score == 80
        and quit.game_variant == 1 and update(quit, 1, "answer 70").game_tries == 2
        and reset.game_variant == 1 and update(reset, 1, "answer 66").game_level == 2
        and !update(m1, 1, "Example").ok and update(m1, 1, "Example").game_status == 1
        and update(m1, 1, "Help").ok and update(m1, 1, "Help").game_status == 1
}

# State-aware buttons and junk input: no dead labels, extra arguments
# and oracle commands mid-job are loud errors that change nothing.
expect {
    m1 = update(init(0), 1, "Play")
    picked = update(m1, 1, "+10")
    !Str.contains(view(init(0)), "[Answer]")
        and Str.contains(view(m1), "Buttons: [Answer] [+] [+10] [+100] [Hint] [Quit] [Reset] [Help]")
        and !Str.contains(view(m1), "[Play]") and !Str.contains(view(m1), "[-]")
        and Str.contains(view(picked), "[-]") and Str.contains(view(picked), "[Undo]")
        and update(picked, 1, "Undo").game_pick == 1
        and !update(m1, 1, "answer 70 junk").ok and update(m1, 1, "answer 70 junk").game_tries == 3
        and !update(m1, 1, "hint junk").ok and update(m1, 1, "hint junk").game_hints == 0
        and !update(m1, 1, "play junk").ok and update(m1, 1, "play junk").game_status == 1
        and !update(m1, 1, "+ junk").ok and update(m1, 1, "+ junk").game_pick == 1
        and !update(m1, 1, "quit junk").ok and update(m1, 1, "quit junk").game_status == 1
        and !update(m1, 1, "needed 95 20 90").ok and update(m1, 1, "needed 95 20 90").game_tries == 3
        and Str.contains(update(m1, 1, "answer 70 junk").message, "ERROR:")
        and Str.contains(view(m1), "GOAL:") and Str.contains(view(m1), "Grade so far:")
}

# Forged snapshots cannot mint score or invent reachable states.
expect {
    restore("game 8 1985 3 3 100 0 8 2 8 1610 3 3 1 0 7 1 1").game_status == 0
        and restore("game 1 125 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 8 1615 0 0 1 0 0 3 8 1610 1 1 1 0 0 1 1").game_status == 0
        and restore("game 2 125 3 3 1 0 1 1 5 0 3 3 1 0 0 1 1").game_status == 0
        and restore("game 0 0 3 3 1 0 0 0 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 2 127 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1").game_status == 0
}
