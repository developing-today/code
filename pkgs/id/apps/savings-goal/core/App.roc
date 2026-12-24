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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
}

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Enter 0 if you are starting from scratch. Use whole weeks and omit currency signs. ${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

Model : {
    goal : U64,
    saved : U64,
    weeks : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Savings Goal"
app_id = "savings-goal"
help = "Enter your goal, current savings and weeks left. Try plan 500 125 8"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| { goal: 0, saved: 0, weeks: 0, message: help, ok: Bool.True, workspace: empty_workspace }

example : Model -> Model
example = |model| apply(model, ["plan", "500", "125", "8"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    goal = Portions.amount(arg(words, 1), 2)
    saved = Portions.amount(arg(words, 2), 2)
    weeks = Portions.amount(arg(words, 3), 0)
    if arg(words, 0) != "plan" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if goal == 0 or goal == Portions.invalid or saved == Portions.invalid {
        { ..model, ok: Bool.False, message: "Use a positive goal and nonnegative savings, up to $999999.99." }
    } else if weeks < 1 or weeks > 5200 {
        { ..model, ok: Bool.False, message: "Choose 1 to 5200 whole weeks." }
    } else {
        base = {
            goal,
            saved,
            weeks,
            ok: Bool.True,
            message: "Assumes no interest or fees.",
            workspace: model.workspace,
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

decimal : U64 -> Str
decimal = |cents| {
    whole = cents / 100
    part = cents % 100
    zero = if part < 10 { "0" } else { "" }
    "${whole.to_str()}.${zero}${part.to_str()}"
}

deposit : U64, U64 -> Str
deposit = |weeks, cents| {
    period = if weeks == 1 { "1 week" } else { "${weeks.to_str()} weeks" }
    "$${decimal(cents)} a week for ${period}"
}

## Each extra penny goes into one of the earliest deposits. This
## reaches the exact amount even when there are more weeks than cents.
lines : Model -> List(Str)
lines = |model| {
    if model.weeks == 0 {
        []
    } else if model.saved >= model.goal {
        ["Goal reached", "$${decimal(model.saved - model.goal)} above your goal"]
    } else {
        remaining = model.goal - model.saved
        each = remaining / model.weeks
        extra = remaining % model.weeks
        amount = "$${decimal(remaining)} left to save"
        if extra == 0 {
            [amount, deposit(model.weeks, each)]
        } else {
            [amount, deposit(extra, each + 1), "Then ${deposit(model.weeks - extra, each)}"]
        }
    }
}

calc_label : Model -> Str
calc_label = |m| "$${decimal(m.goal)} in ${m.weeks.to_str()}w"

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.weeks == 0 { "" } else { "plan ${decimal(m.goal)} ${decimal(m.saved)} ${m.weeks.to_str()}" }

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ goal: 0, saved: 0, weeks: 0, message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        goal = Portions.amount(arg(words, 1), 2)
        saved = Portions.amount(arg(words, 2), 2)
        weeks = Portions.amount(arg(words, 3), 0)
        if arg(words, 0) != "plan" or List.len(words) != 4 or goal == 0 or goal == Portions.invalid or saved == Portions.invalid or weeks < 1 or weeks > 5200 {
            Err(BadState)
        } else {
            Ok({
                goal,
                saved,
                weeks,
                ok: Bool.True,
                message: "Assumes no interest or fees.",
                workspace: model.workspace,
            })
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
    legacy = legacy_snapshot(m)
    if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "plan ") {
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

## Oracles: cents add to target, deadlines include all weeks, round-trip equality.
expect lines(example(init(0))) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"]
expect lines(update(init(0), 1, "plan 10 0 5")) == ["$10.00 left to save", "$2.00 a week for 5 weeks"]
expect lines(update(init(0), 1, "plan 1 0.99 2")) == ["$0.01 left to save", "$0.01 a week for 1 week", "Then $0.00 a week for 1 week"]
expect lines(update(init(0), 1, "plan 10 15 4")) == ["Goal reached", "$5.00 above your goal"]
expect !update(init(0), 1, "plan 0 0 5").ok
expect !update(init(0), 1, "plan 100 0 0").ok
expect !update(init(0), 1, "plan 100 -1 8").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Savings Goal")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot_body(example(init(0))) == "plan 500.00 125.00 8"
expect lines(restore_body("plan 500.00 125.00 8")) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"]
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save trip")
    m3 = update(m2, 1, "plan 1000 200 10")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load trip")
    m6 = update(m5, 1, "preset del trip")
    m2.ok and m4.ok and Str.contains(m4.message, "trip") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 1000 200 10")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "plan 1000 200 10")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "$375.00 left to save") and Str.contains(cmp.message, "$800.00 left to save")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 1000 200 10")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save trip")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:savings-goal:preset:trip\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save trip")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "plan 1000 200 10")
    m5 = update(m4, 1, "pin b")
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
