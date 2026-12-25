import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands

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

Calc : [
    Empty,
    Posts({ run : U64, max_spacing : U64, gate : U64 }),
    Balusters({ width : U64, baluster : U64 }),
]

Model : {
    calc : Calc,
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

Template : {
    name : Str,
    command : Str,
    label : Str,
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

records : Model -> Str
records = |model| Panel.records(panel(model))

title = "Fence Post & Railing Spacing Calculator"
app_id = "fence-post-calc"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter posts 12 1.8 for fence posts on a run, or balusters 2000 90 for railing balusters in millimetres."
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "privacy", command: "posts 18 2.4", label: "18 m privacy fence, 2.4 m max bay" },
    { name: "garden", command: "posts 12 1.8 1.2", label: "12 m garden fence with 1.2 m gate" },
    { name: "picket", command: "posts 9.6 1.6 0.9", label: "9.6 m picket run with 0.9 m gate" },
    { name: "deck-rail", command: "balusters 2000 90", label: "2000 mm deck rail, 90 mm balusters" },
    { name: "porch-rail", command: "balusters 1500 38", label: "1500 mm porch rail, 38 mm balusters" },
    { name: "stair-rail", command: "balusters 2400 45", label: "2400 mm stair rail, 45 mm balusters" },
]

init : U64 -> Model
init = |_seed| {
    calc: Empty,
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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 400, "Use posts for a fence run or balusters for a railing. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

example : Model -> Model
example = |model| apply(clear_game(model), ["posts", "12", "1.8"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "templates" => handle_templates(model, words)
    "template" => handle_template(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { handle_undo(model, words) }
    "redo" => handle_redo(model, words)
    "diagram" => handle_diagram(model, words)
    "ascii" => handle_diagram(model, words)
    "export" => handle_export(model, words)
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
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
    } else if Commands.arg(words, 0) == "posts" {
        apply_posts(model, words)
    } else if Commands.arg(words, 0) == "balusters" {
        apply_balusters(model, words)
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Try posts 12 1.8 or balusters 2000 90." }
    }
}

parse_calc_words : List(Str) -> Try(Calc, Str)
parse_calc_words = |words| {
    verb = Commands.arg(words, 0)
    if verb == "posts" {
        run = Portions.amount(Commands.arg(words, 1), 2)
        max_spacing = Portions.amount(Commands.arg(words, 2), 2)
        gate = if List.len(words) == 4 { Portions.amount(Commands.arg(words, 3), 2) } else { 0 }
        if List.len(words) != 3 and List.len(words) != 4 {
            Err("Enter posts, then run and maximum spacing in metres, plus an optional gate width.")
        } else if run == Portions.invalid or run < 1 {
            Err("Enter a run above 0 metres with up to two decimal places.")
        } else if max_spacing == Portions.invalid or max_spacing < 1 {
            Err("Enter a maximum spacing above 0 metres with up to two decimal places.")
        } else if gate == Portions.invalid or gate >= run {
            Err("Enter a gate width below the run, in metres with up to two decimal places.")
        } else {
            Ok(Posts({ run, max_spacing, gate }))
        }
    } else if verb == "balusters" {
        width = Portions.amount(Commands.arg(words, 1), 0)
        baluster = Portions.amount(Commands.arg(words, 2), 0)
        if List.len(words) != 3 {
            Err("Enter balusters, then the railing width and baluster width in millimetres.")
        } else if width == Portions.invalid or width < 1 {
            Err("Enter a railing width above 0 millimetres, whole numbers only.")
        } else if baluster == Portions.invalid or baluster < 1 or baluster >= width {
            Err("Enter a baluster width above 0 and below the railing width, whole millimetres only.")
        } else {
            Ok(Balusters({ width, baluster }))
        }
    } else {
        Err("Try posts 12 1.8 or balusters 2000 90.")
    }
}

## Lengths are centimetres (Portions with two places): 12 m is 1200 and a
## 1.8 m maximum spacing is 180. Bays are the ceiling of run / spacing, so
## the even spacing never exceeds the maximum.
apply_posts : Model, List(Str) -> Model
apply_posts = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..clear_game(model), calc, ok: Bool.True, extra_lines: [], message: "Spacing computed." }
        commit_calc(model, next)
    }
}

apply_balusters : Model, List(Str) -> Model
apply_balusters = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..clear_game(model), calc, ok: Bool.True, extra_lines: [], message: "Balusters computed." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_body(next)
    summary = summary_text(next.calc)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    parts = split_game(workspace.active.input)
    base = if parts.base == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_calc_words(Str.split_on(parts.base, " ")) {
            Ok(calc) => { ..clear_game(model), calc, workspace, ok: Bool.True, extra_lines: [], message: msg }
            Err(_) => { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
    if !List.is_empty(parts.game_words) and game_valid(parts.game_words) {
        restored = with_game(base, parts.game_words)
        { ..restored, workspace, message: msg }
    } else {
        base
    }
}

handle_templates : Model, List(Str) -> Model
handle_templates = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use templates with no arguments." }
    } else {
        rows = List.map(templates, |t| "${t.name}: ${t.command} (${t.label})")
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use template <name> to load a built-in carpentry preset." }
    }
}

find_template : Str -> Try(Template, [NotFound])
find_template = |name|
    List.fold(templates, Err(NotFound), |acc, t| match acc {
        Ok(found) => Ok(found)
        Err(_) => if t.name == name { Ok(t) } else { Err(NotFound) }
    })

handle_template : Model, List(Str) -> Model
handle_template = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Usage: template <name> (see templates)." }
    } else {
        name = Commands.arg(words, 1)
        match find_template(name) {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown template: ${name}. Run templates to list options." }
            Ok(t) => apply(model, Str.split_on(t.command, " "))
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model.calc), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        workspace = Workspace.clear_slots(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared comparison slots A and B." }
    } else if List.len(words) == 3 and (slot == "a" or slot == "b") {
        seq = Portions.amount(Commands.arg(words, 2), 0)
        if seq == Portions.invalid or seq == 0 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Enter a valid positive history sequence number." }
        } else {
            side = if slot == "a" { SlotA } else { SlotB }
            label = if slot == "a" { "A" } else { "B" }
            match Workspace.pin_recent(model.workspace, side, seq) {
                Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "History entry #${U64.to_str(seq)} not found." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned #${U64.to_str(seq)} to slot ${label}." }
            }
        }
    } else if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a, pin b, pin a <seq>, pin b <seq>, or pin clear." }
    } else {
        current = snapshot_body(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }
        } else {
            entry = active_entry(model, current, summary_text(model.calc))
            if slot == "a" {
                workspace = Workspace.pin_slot_a(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }
            } else {
                workspace = Workspace.pin_slot_b(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }
            }
        }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| Workspace.format_slot(label, slot)

signed_delta : U64, U64 -> Str
signed_delta = |a, b| {
    if b > a {
        "+${(b - a).to_str()}"
    } else if a > b {
        "-${(a - b).to_str()}"
    } else {
        "0"
    }
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Comparison: Same input"]
    } else {
        match (parse_calc_words(Str.split_on(input_a, " ")), parse_calc_words(Str.split_on(input_b, " "))) {
            (Ok(Posts(pa)), Ok(Posts(pb))) => {
                ma = posts_metrics(pa.run, pa.max_spacing, pa.gate)
                mb = posts_metrics(pb.run, pb.max_spacing, pb.gate)
                [
                    "Comparison: Different fence runs (B - A)",
                    "Delta posts: ${signed_delta(ma.posts, mb.posts)} (${ma.posts.to_str()} -> ${mb.posts.to_str()})",
                    "Delta bays: ${signed_delta(ma.bays, mb.bays)} (${ma.bays.to_str()} -> ${mb.bays.to_str()})",
                    "Delta spacing: ${signed_delta_mm(ma.spacing_mm, mb.spacing_mm)} m",
                ]
            }
            (Ok(Balusters(ba)), Ok(Balusters(bb))) => {
                ma = baluster_metrics(ba.width, ba.baluster)
                mb = baluster_metrics(bb.width, bb.baluster)
                [
                    "Comparison: Different railings (B - A)",
                    "Delta balusters: ${signed_delta(ma.count, mb.count)} (${ma.count.to_str()} -> ${mb.count.to_str()})",
                    "Delta gap: ${signed_delta(ma.gap, mb.gap)} mm (${ma.gap.to_str()} -> ${mb.gap.to_str()})",
                ]
            }
            _ => ["Comparison: Different inputs (fence posts vs balusters)"]
        }
    }
}

signed_delta_mm : U64, U64 -> Str
signed_delta_mm = |a, b| {
    if b > a {
        "+${decimal3(b - a)}"
    } else if a > b {
        "-${decimal3(a - b)}"
    } else {
        "0.000"
    }
}

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
    } else {
        ws = model.workspace
        row_a = format_slot("A", ws.slot_a)
        row_b = format_slot("B", ws.slot_b)
        if Workspace.has_comparison(ws) {
            deltas = match (ws.slot_a, ws.slot_b) {
                (Pinned(a), Pinned(b)) => compare_delta_lines(a.input, b.input)
                _ => ["Comparison: Incomplete"]
            }
            { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], deltas), message: "Comparing pinned slots A and B." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_diagram : Model, List(Str) -> Model
handle_diagram = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use diagram with no arguments." }
    } else if model.calc == Empty {
        { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before rendering a diagram." }
    } else {
        { ..model, ok: Bool.True, extra_lines: diagram_lines(model.calc), message: "ASCII elevation diagram." }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

decimal3 : U64 -> Str
decimal3 = |thousandths| {
    part = thousandths % 1000
    zero = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(thousandths / 1000).to_str()}.${zero}${part.to_str()}"
}

posts_metrics : U64, U64, U64 -> { bays : U64, posts : U64, spacing_mm : U64, effective : U64 }
posts_metrics = |run, max_spacing, gate| {
    effective = run - gate
    bays = (effective + max_spacing - 1) / max_spacing
    spacing_mm = (effective * 10 + bays / 2) / bays
    { bays, posts: bays + 1, spacing_mm, effective }
}

## The smallest baluster count whose n + 1 gaps (both ends included) each
## stay at or under 100 mm: n >= (width - 100) / (baluster + 100).
baluster_count : U64, U64 -> U64
baluster_count = |width, baluster| {
    if width <= 100 {
        0
    } else {
        (width - 100 + baluster + 99) / (baluster + 100)
    }
}

baluster_metrics : U64, U64 -> { count : U64, gaps : U64, gap : U64, clear : U64 }
baluster_metrics = |width, baluster| {
    count = baluster_count(width, baluster)
    clear = width - count * baluster
    gaps = count + 1
    gap = (clear + gaps / 2) / gaps
    { count, gaps, gap, clear }
}

calc_lines : Calc -> List(Str)
calc_lines = |calc| match calc {
    Empty => []
    Posts(p) => {
        m = posts_metrics(p.run, p.max_spacing, p.gate)
        base = ["Posts: ${m.posts.to_str()}", "Bays: ${m.bays.to_str()}", "Even spacing: ${decimal3(m.spacing_mm)} m"]
        if p.gate > 0 {
            List.append(base, "Gate opening deducted: ${decimal2(p.gate)} m; add one post at each side of the gate.")
        } else {
            base
        }
    }
    Balusters(b) => {
        m = baluster_metrics(b.width, b.baluster)
        [
            "Balusters: ${m.count.to_str()}",
            "Even gap: ${m.gap.to_str()} mm",
            "Meets the 100 mm maximum-gap rule.",
        ]
    }
}

summary_text : Calc -> Str
summary_text = |calc| Str.join_with(calc_lines(calc), " | ")

lines : Model -> List(Str)
lines = |model| {
    if model.ok and !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model.calc)
    }
}

repeat_str : Str, U64 -> Str
repeat_str = |unit, count| repeat_step(unit, count, "")

repeat_step : Str, U64, Str -> Str
repeat_step = |unit, remaining, acc| {
    if remaining == 0 {
        acc
    } else {
        repeat_step(unit, remaining - 1, "${acc}${unit}")
    }
}

diagram_lines : Calc -> List(Str)
diagram_lines = |calc| match calc {
    Empty => []
    Posts(p) => {
        m = posts_metrics(p.run, p.max_spacing, p.gate)
        shown_bays = if m.bays > 8 { 8 } else { m.bays }
        bay_w = if shown_bays <= 4 { 8 } else { 5 }
        rail_row = repeat_str("+${repeat_str("=", bay_w)}", shown_bays)
        post_row = repeat_str("|${repeat_str(" ", bay_w)}", shown_bays)
        gate_cap = if p.gate > 0 { "[GATE]" } else { "" }
        top = "${rail_row}+${gate_cap}"
        mid = "${post_row}|${gate_cap}"
        note = if m.bays > shown_bays {
            "Showing ${shown_bays.to_str()} of ${m.bays.to_str()} bays (${m.posts.to_str()} posts total)"
        } else {
            "${m.posts.to_str()} posts, ${m.bays.to_str()} even bays at ${decimal3(m.spacing_mm)} m"
        }
        base = [
            "Fence Elevation (${decimal2(p.run)} m run, max ${decimal2(p.max_spacing)} m):",
            top,
            mid,
            top,
            mid,
            note,
        ]
        if p.gate > 0 {
            List.append(base, "Gate: ${decimal2(p.gate)} m opening (add 1 post on each side)")
        } else {
            base
        }
    }
    Balusters(b) => {
        m = baluster_metrics(b.width, b.baluster)
        shown = if m.count > 12 { 12 } else { m.count }
        gap_w = if shown <= 6 { 4 } else { 2 }
        span = repeat_str("${repeat_str("-", gap_w)}+", shown)
        bars = repeat_str("${repeat_str(" ", gap_w)}|", shown)
        rail = "H+${span}${repeat_str("-", gap_w)}+H"
        body = "H ${bars}${repeat_str(" ", gap_w)} H"
        note = if m.count > shown {
            "Showing ${shown.to_str()} of ${m.count.to_str()} balusters (${m.gaps.to_str()} gaps)"
        } else {
            "${m.count.to_str()} balusters, ${m.gaps.to_str()} gaps at ${m.gap.to_str()} mm"
        }
        [
            "Railing Elevation (${b.width.to_str()} mm width, ${b.baluster.to_str()} mm bar):",
            rail,
            body,
            body,
            rail,
            note,
            "Max-gap check: ${m.gap.to_str()} mm <= 100 mm OK",
        ]
    }
}

snapshot_base : Model -> Str
snapshot_base = |model| match model.calc {
    Empty => ""
    Posts(p) => {
        if p.gate > 0 {
            "posts ${decimal2(p.run)} ${decimal2(p.max_spacing)} ${decimal2(p.gate)}"
        } else {
            "posts ${decimal2(p.run)} ${decimal2(p.max_spacing)}"
        }
    }
    Balusters(b) => "balusters ${b.width.to_str()} ${b.baluster.to_str()}"
}

restore_base : Str -> Model
restore_base = |text| {
    if Str.starts_with(text, "posts ") or Str.starts_with(text, "balusters ") {
        restored = update(init(0), 1, text)
        if restored.ok and restored.calc != Empty { restored } else { init(0) }
    } else {
        init(0)
    }
}

ascii_clean_line : Str -> Bool
ascii_clean_line = |line| {
    bytes = Str.to_utf8(line)
    List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
}

## Oracles: hand division. 12 m at a 1.8 m maximum: ceil(1200 / 180) = 7
## bays, 8 posts, 12000 mm / 7 = 1714 mm even spacing. A 2000 mm railing
## with 90 mm balusters needs 10 balusters: 1100 mm of clear space over
## 11 gaps is exactly 100 mm per gap.

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award, undo takes back one move. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Button row + Panel actions drive the same commands as
## the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: posts on a 12 m run, max spacing 1.8 m. How many posts?" } else if level == 2 { "Job 2: posts on a 10 m run, max spacing 2 m. How many posts?" } else if level == 3 { "Job 3: balusters in a 2000 mm rail, 90 mm wide. How many balusters?" } else if level == 4 { "Job 4: posts on an 18 m run, max spacing 2.4 m. How many posts?" } else if level == 5 { "Job 5: posts on a 12 m run, max 1.8 m, with a 1.2 m gate. Posts?" } else if level == 6 { "Job 6: balusters in a 1500 mm rail, 38 mm wide. How many balusters?" } else if level == 7 { "Job 7: posts on a 25 m run, max spacing 2.5 m. How many posts?" } else if level == 8 { "Job 8: balusters in a 2400 mm rail, 45 mm wide. How many balusters?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 8 } else if level == 2 { 6 } else if level == 3 { 10 } else if level == 4 { 9 } else if level == 5 { 7 } else if level == 6 { 11 } else if level == 7 { 11 } else if level == 8 { 16 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "posts" } else if level == 2 { "posts" } else if level == 3 { "balusters" } else if level == 4 { "posts" } else if level == 5 { "posts" } else if level == 6 { "balusters" } else if level == 7 { "posts" } else if level == 8 { "balusters" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Bays = ceiling(run / max spacing); posts = bays + 1." } else if level == 2 { "10 / 2 is exactly 5 bays." } else if level == 3 { "Gaps at both ends count, each at most 100 mm." } else if level == 4 { "18 / 2.4 = 7.5, so bays round up." } else if level == 5 { "Deduct the gate first: 12 - 1.2 = 10.8 m of fence." } else if level == 6 { "Each gap must stay at or under 100 mm." } else if level == 7 { "25 / 2.5 is exactly 10 bays." } else if level == 8 { "Each gap must stay at or under 100 mm." } else { "" }
} else if which == 2 {
    if level == 1 { "12 / 1.8 rounds up to 7 bays." } else if level == 2 { "Even spacing is exactly the maximum." } else if level == 3 { "n balusters leave 2000 - 90n mm over n + 1 gaps." } else if level == 4 { "That is 8 bays." } else if level == 5 { "10.8 / 1.8 is exactly 6 bays." } else if level == 6 { "n >= (1500 - 100) / (38 + 100)." } else if level == 7 { "Even spacing equals the maximum." } else if level == 8 { "n >= (2400 - 100) / (45 + 100)." } else { "" }
} else {
    if level == 1 { "Add the end post: 7 + 1." } else if level == 2 { "Posts = bays + 1." } else if level == 3 { "Try n so (2000 - 90n) / (n + 1) is at most 100, smallest n." } else if level == 4 { "Posts = bays + 1." } else if level == 5 { "Posts = bays + 1 (gate side posts are extra in real life)." } else if level == 6 { "1400 / 138 rounds up." } else if level == 7 { "Posts = bays + 1." } else if level == 8 { "2300 / 145 rounds up." } else { "" }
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
        if pick == model.game_pick or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 99: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 99: answer <n>, or + / - then answer. That try was not used." }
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
            "Goal: clear 8 fence jobs - exact posts and balusters, no gaps over the limit.",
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
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 99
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


expect lines(example(init(0))) == ["Posts: 8", "Bays: 7", "Even spacing: 1.714 m"]
expect lines(update(init(0), 1, "posts 10 2")) == ["Posts: 6", "Bays: 5", "Even spacing: 2.000 m"]
expect lines(update(init(0), 1, "posts 12 1.8 3")) == ["Posts: 6", "Bays: 5", "Even spacing: 1.800 m", "Gate opening deducted: 3.00 m; add one post at each side of the gate."]
expect lines(update(init(0), 1, "balusters 2000 90")) == ["Balusters: 10", "Even gap: 100 mm", "Meets the 100 mm maximum-gap rule."]
expect lines(update(init(0), 1, "balusters 1000 90")) == ["Balusters: 5", "Even gap: 92 mm", "Meets the 100 mm maximum-gap rule."]
expect lines(update(init(0), 1, "balusters 80 10")) == ["Balusters: 0", "Even gap: 80 mm", "Meets the 100 mm maximum-gap rule."]
expect !update(init(0), 1, "posts 0 1.8").ok
expect !update(init(0), 1, "posts 12 0").ok
expect !update(init(0), 1, "posts 12 1.8 12").ok
expect !update(init(0), 1, "balusters 90 90").ok
expect !update(init(0), 1, "balusters 2000.5 90").ok
expect !update(init(0), 1, "unknown 1 2").ok
expect snapshot_body(restore_body("posts 12 1.8")) == "posts 12.00 1.80"
expect snapshot_body(restore_body("posts 12 1.8 0")) == "posts 12.00 1.80"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "balusters 2000 90"))) == update(init(0), 1, "balusters 2000 90")
expect restore_body("garbage") == init(0)
expect restore_body("posts 0 1.8") == init(0)
expect restore_body("posts 12 1.8 12") == init(0)
expect restore_body("balusters 90 90") == init(0)
expect Str.contains(records(update(init(0), 1, "balusters 2000 90")), "Balusters: 10")
expect Str.contains(view(example(init(0))), "Fence Post & Railing Spacing Calculator")

## Oracle: built-in carpentry templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template garden")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot_body(loaded) == "posts 12.00 1.80 1.20"
        and !update(loaded, 1, "template nonexistent").ok
}

## Workspace oracle: presets save/load/list/del and overwrite semantics.
expect {
    m1 = update(init(0), 1, "posts 10 2")
    m2 = update(m1, 1, "preset save yard")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load yard")
    m6 = update(m5, 1, "preset del yard")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "posts 10.00 2.00"
        and List.any(lines(m4), |l| Str.contains(l, "yard:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load yard").ok
}

## Workspace oracle: history newest-first, clear, stable-seq pin, and compare deltas.
expect {
    m1 = update(init(0), 1, "posts 10 2")
    m2 = update(m1, 1, "posts 12 1.8")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 posts 12.00 1.80")
        and Str.contains(Commands.arg(lines(h), 1), "#1 posts 10.00 2.00")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta posts: +2"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
        and Workspace.has_comparison(cleared.workspace)
        and !update(cleared, 1, "pin a 99").ok
}

## Workspace oracle: undo/redo restores typed state and handles empty stacks.
expect {
    m1 = update(init(0), 1, "posts 10 2")
    m2 = update(m1, 1, "balusters 2000 90")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "posts 10.00 2.00"
        and u2.ok and snapshot_body(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "posts 10.00 2.00"
        and r2.ok and snapshot_body(r2) == "balusters 2000 90"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save back")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:fence-post-calc:preset:back")
}

## Diagram oracle: escape-free ASCII elevation fits within 78 columns for both modes.
expect {
    d_posts = update(update(init(0), 1, "posts 20 1.8 2.0"), 1, "diagram")
    d_bal = update(update(init(0), 1, "balusters 3000 45"), 1, "ascii")
    d_empty = update(init(0), 1, "diagram")
    d_posts.ok and List.all(lines(d_posts), ascii_clean_line)
        and List.any(lines(d_posts), |l| Str.contains(l, "[GATE]"))
        and d_bal.ok and List.all(lines(d_bal), ascii_clean_line)
        and List.any(lines(d_bal), |l| Str.contains(l, "Max-gap check:"))
        and !d_empty.ok
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 6"), 1, "answer 10"), 1, "answer 9"), 1, "answer 7"), 1, "answer 11"), 1, "answer 11"), 1, "answer 16")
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
