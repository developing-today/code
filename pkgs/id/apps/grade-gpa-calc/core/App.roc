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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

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
}

title = "Grade & GPA Calculator"
app_id = "grade-gpa-calc"
help = "Enter needed 82 40 90, gpa A 3 B+ 4, cumul 3.50 60 A 3 B- 3, or target 3.40 60 15 3.50."
workspace_help = "Workspace: presets, preset save|load|del <name>, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    words: [],
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["needed", "82", "40", "90"])

dispatch : Model, List(Str) -> Model
dispatch = |model, words| match Commands.arg(words, 0) {
    "export" => WorkspaceCommands.export(model, words, app_id)
    "history" => WorkspaceCommands.history(model, words)
    "presets" => WorkspaceCommands.presets(model, words)
    "preset" => WorkspaceCommands.preset(model, words, model.workspace.active.input, model.workspace.active.summary, apply_ws)
    "pin" => WorkspaceCommands.pin(model, words, model.workspace.active.input, model.workspace.active.summary)
    "compare" => WorkspaceCommands.compare(model, words)
    "undo" => WorkspaceCommands.undo(model, words, apply_ws)
    "redo" => WorkspaceCommands.redo(model, words, apply_ws)
    _ => apply(model, words)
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
    err = validate(words)
    if err != "" {
        { ..model, ok: Bool.False, extra_lines: [], message: err }
    } else {
        cmd = Str.join_with(words, " ")
        workspace = Workspace.finish_calculation(model.workspace, cmd, { input: cmd, summary: summary_for(words) })
        { words, extra_lines: [], workspace, ok: Bool.True, message: ok_message(Commands.arg(words, 0)) }
    }
}

apply_ws : Model, Workspace.State, Str -> Model
apply_ws = |_model, workspace, msg| load_from_command(workspace.active.input, workspace, msg, Bool.False)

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
snapshot_body = |model|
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
            { words, extra_lines: [], workspace, ok: Bool.True, message: if use_calc_msg { ok_message(Commands.arg(words, 0)) } else { msg } }
        }
    }

restore_body : Str -> Model
restore_body = |text| {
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
