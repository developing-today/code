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

Frame : {
    art_w : U64,
    art_h : U64,
    frame_w : U64,
    mat : U64,
}

Model : {
    art_w : U64,
    art_h : U64,
    frame_w : U64,
    mat : U64,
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

title = "Frame & Mitre Calculator"
app_id = "frame-mitre-calc"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter artwork width and height, frame width and mat border in cm. Try frame 30 40 3 5"
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "photo", command: "frame 10 15 2 2.5", label: "10x15 cm photo, 2 cm frame, 2.5 cm mat" },
    { name: "poster", command: "frame 50 70 3 5", label: "50x70 cm poster, 3 cm frame, 5 cm mat" },
    { name: "gallery", command: "frame 30 40 3 5", label: "30x40 cm print, 3 cm frame, 5 cm mat" },
    { name: "square", command: "frame 25 25 2.5 4", label: "25x25 cm square, 2.5 cm frame, 4 cm mat" },
    { name: "canvas", command: "frame 60 80 4 0", label: "60x80 cm canvas, 4 cm frame, no mat" },
    { name: "pano", command: "frame 90 30 3 3.5", label: "90x30 cm panorama, 3 cm frame, 3.5 cm mat" },
]

init : U64 -> Model
init = |_seed| {
    art_w: Portions.invalid,
    art_h: 0,
    frame_w: 0,
    mat: 0,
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
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "All sizes are centimetres. The mat borders the artwork on every side and the frame borders the mat. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

example : Model -> Model
example = |model| apply(clear_game(model), ["frame", "30", "40", "3", "5"])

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
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}

parse_frame_words : List(Str) -> Try(Frame, Str)
parse_frame_words = |words| {
    art_w = Portions.amount(Commands.arg(words, 1), 2)
    art_h = Portions.amount(Commands.arg(words, 2), 2)
    frame_w = Portions.amount(Commands.arg(words, 3), 2)
    mat = Portions.amount(Commands.arg(words, 4), 2)
    if Commands.arg(words, 0) != "frame" or List.len(words) != 5 {
        Err(help)
    } else if art_w == Portions.invalid or art_w == 0 or art_w > 999999 {
        Err("Enter an artwork width above 0 and at most 9999.99 cm.")
    } else if art_h == Portions.invalid or art_h == 0 or art_h > 999999 {
        Err("Enter an artwork height above 0 and at most 9999.99 cm.")
    } else if frame_w == Portions.invalid or frame_w == 0 or frame_w > 999999 {
        Err("Enter a frame width above 0 and at most 9999.99 cm.")
    } else if mat == Portions.invalid or mat > 999999 {
        Err("Enter a mat border from 0 to 9999.99 cm.")
    } else {
        Ok({ art_w, art_h, frame_w, mat })
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| if model.game_status == 1 {
    { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
} else match parse_frame_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(f) => {
        next = {
            ..clear_game(model),
            art_w: f.art_w,
            art_h: f.art_h,
            frame_w: f.frame_w,
            mat: f.mat,
            ok: Bool.True,
            extra_lines: [],
            message: "Rails are cut at 45 degrees; lengths are the long (outer) edge of each rail.",
        }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_body(next)
    summary = summary_text(next)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    parts = split_game(workspace.active.input)
    base = if parts.base == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_frame_words(Str.split_on(parts.base, " ")) {
            Ok(f) => {
                ..clear_game(model),
                art_w: f.art_w,
                art_h: f.art_h,
                frame_w: f.frame_w,
                mat: f.mat,
                workspace,
                ok: Bool.True,
                extra_lines: [],
                message: msg,
            }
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
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use template <name> to load a built-in frame preset." }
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
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model), apply_workspace_snapshot)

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
            entry = active_entry(model, current, summary_text(model))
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

signed_delta_cm : U64, U64 -> Str
signed_delta_cm = |a, b| {
    if b > a {
        "+${fixed(b - a)}"
    } else if a > b {
        "-${fixed(a - b)}"
    } else {
        "0.00"
    }
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Comparison: Same input"]
    } else {
        match (parse_frame_words(Str.split_on(input_a, " ")), parse_frame_words(Str.split_on(input_b, " "))) {
            (Ok(fa), Ok(fb)) => {
                ow_a = frame_outer_w(fa)
                ow_b = frame_outer_w(fb)
                oh_a = frame_outer_h(fa)
                oh_b = frame_outer_h(fb)
                stock_a = frame_stock(fa)
                stock_b = frame_stock(fb)
                [
                    "Comparison: Different frames (B - A)",
                    "Delta outer W: ${signed_delta_cm(ow_a, ow_b)} cm (${fixed(ow_a)} -> ${fixed(ow_b)})",
                    "Delta outer H: ${signed_delta_cm(oh_a, oh_b)} cm (${fixed(oh_a)} -> ${fixed(oh_b)})",
                    "Delta total stock: ${signed_delta_cm(stock_a, stock_b)} cm",
                ]
            }
            _ => ["Comparison: Different inputs"]
        }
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
    } else if model.art_w == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before rendering a diagram." }
    } else {
        f = { art_w: model.art_w, art_h: model.art_h, frame_w: model.frame_w, mat: model.mat }
        { ..model, ok: Bool.True, extra_lines: diagram_lines(f), message: "ASCII mitred frame diagram." }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

## Pad the fraction to exactly two digits (inputs are hundredths).
fixed : U64 -> Str
fixed = |value| {
    whole = value / 100
    tail = 100 + value % 100
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

## Outer edge lengths in hundredths of a centimetre. The long rails
## span the full outer height, the short rails the full outer width.
frame_outer_w : Frame -> U64
frame_outer_w = |f| f.art_w + 2 * f.mat + 2 * f.frame_w

frame_outer_h : Frame -> U64
frame_outer_h = |f| f.art_h + 2 * f.mat + 2 * f.frame_w

frame_stock : Frame -> U64
frame_stock = |f| 2 * (frame_outer_w(f) + frame_outer_h(f))

outer_w : Model -> U64
outer_w = |m| m.art_w + 2 * m.mat + 2 * m.frame_w

outer_h : Model -> U64
outer_h = |m| m.art_h + 2 * m.mat + 2 * m.frame_w

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.art_w == Portions.invalid {
        []
    } else {
        [
            "Long rails: 2 x ${fixed(outer_h(model))} cm",
            "Short rails: 2 x ${fixed(outer_w(model))} cm",
            "Mitre angle: 45 degrees",
            "Total stock: ${fixed(2 * (outer_w(model) + outer_h(model)))} cm",
        ]
    }
}

summary_text : Model -> Str
summary_text = |model| Str.join_with(calc_lines(model), " | ")

lines : Model -> List(Str)
lines = |model| {
    if model.ok and !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model)
    }
}

center_in_box : Str, U64 -> Str
center_in_box = |text, width| {
    len = Str.count_utf8_bytes(text)
    if len >= width {
        Str.from_utf8_lossy(List.take_first(Str.to_utf8(text), width))
    } else {
        pad_total = width - len
        left = pad_total / 2
        right = pad_total - left
        "${repeat_str(" ", left)}${text}${repeat_str(" ", right)}"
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

diagram_lines : Frame -> List(Str)
diagram_lines = |f| {
    ow = frame_outer_w(f)
    oh = frame_outer_h(f)
    mat_label = if f.mat == 0 { "no mat" } else { "mat ${fixed(f.mat)} cm" }
    art_label = "${fixed(f.art_w)}x${fixed(f.art_h)} cm"
    open_label = "${fixed(f.art_w + 2 * f.mat)}x${fixed(f.art_h + 2 * f.mat)} cm"
    [
        "Mitred Frame Plan (45-deg corners, outer edges shown):",
        "   \\================== ${fixed(ow)} cm ==================/" ,
        "   | +----------------------------------------+ |",
        "   | |${center_in_box(mat_label, 40)}| |",
        "   | |   +--------------------------------+   | |",
        "   | |   |${center_in_box(art_label, 32)}|   | | ${fixed(oh)} cm",
        "   | |   +--------------------------------+   | |",
        "   | |${center_in_box("opening: ${open_label}", 40)}| |",
        "   | +----------------------------------------+ |",
        "   /================== frame ${fixed(f.frame_w)} cm ==============\\",
        "Cut: 2x ${fixed(oh)} cm long, 2x ${fixed(ow)} cm short, ${fixed(frame_stock(f))} cm total",
    ]
}

## Store the last valid inputs so a bad edit never overwrites the calculation.
snapshot_base : Model -> Str
snapshot_base = |m| if m.art_w == Portions.invalid { "" } else {
    "frame ${fixed(m.art_w)} ${fixed(m.art_h)} ${fixed(m.frame_w)} ${fixed(m.mat)}"
}

restore_base : Str -> Model
restore_base = |text| {
    if Str.starts_with(text, "frame ") {
        restored = update(init(0), 1, text)
        if restored.ok and restored.art_w != Portions.invalid { restored } else { init(0) }
    } else {
        init(0)
    }
}

ascii_clean_line : Str -> Bool
ascii_clean_line = |line| {
    bytes = Str.to_utf8(line)
    List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
}

## Oracles: the worked example (30x40 artwork, 3 cm frame, 5 cm mat:
## opening 40x50, outer 46x56, stock 204), a no-mat frame, and errors.

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award, undo takes back one move. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Button row + Panel actions drive the same commands as
## the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: artwork 30x40 cm, frame 3 cm, mat 5 cm. Total stock in cm?" } else if level == 2 { "Job 2: artwork 10x15 cm, frame 2 cm, mat 2.5 cm. Total stock in cm?" } else if level == 3 { "Job 3: artwork 25x25 cm, frame 2.5 cm, mat 4 cm. Total stock in cm?" } else if level == 4 { "Job 4: artwork 50x70 cm, frame 3 cm, mat 5 cm. Total stock in cm?" } else if level == 5 { "Job 5: artwork 20x30 cm, frame 2 cm, no mat. Total stock in cm?" } else if level == 6 { "Job 6: artwork 35x45 cm, frame 3.5 cm, mat 4 cm. Total stock in cm?" } else if level == 7 { "Job 7: artwork 60x80 cm, frame 4 cm, no mat. Total stock in cm?" } else if level == 8 { "Job 8: artwork 90x30 cm, frame 3 cm, mat 3.5 cm. Total stock in cm?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 204 } else if level == 2 { 86 } else if level == 3 { 152 } else if level == 4 { 280 } else if level == 5 { 116 } else if level == 6 { 220 } else if level == 7 { 312 } else if level == 8 { 292 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "cm of stock" } else if level == 2 { "cm of stock" } else if level == 3 { "cm of stock" } else if level == 4 { "cm of stock" } else if level == 5 { "cm of stock" } else if level == 6 { "cm of stock" } else if level == 7 { "cm of stock" } else if level == 8 { "cm of stock" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Outer size adds mat and frame on both sides." } else if level == 2 { "Outer width: 10 + 2x2.5 + 2x2." } else if level == 3 { "Outer side: 25 + 2x4 + 2x2.5." } else if level == 4 { "Outer width: 50 + 2x5 + 2x3." } else if level == 5 { "No mat: outer adds only the frame, both sides." } else if level == 6 { "Outer width: 35 + 2x4 + 2x3.5." } else if level == 7 { "No mat: outer adds 4 cm frame on both sides." } else if level == 8 { "Outer width: 90 + 2x3.5 + 2x3." } else { "" }
} else if which == 2 {
    if level == 1 { "Outer is 46 x 56 cm." } else if level == 2 { "Outer is 19 x 24 cm." } else if level == 3 { "Outer is 38 x 38 cm." } else if level == 4 { "Outer is 60 x 80 cm." } else if level == 5 { "Outer is 24 x 34 cm." } else if level == 6 { "Outer is 50 x 60 cm." } else if level == 7 { "Outer is 68 x 88 cm." } else if level == 8 { "Outer is 103 x 43 cm." } else { "" }
} else {
    if level == 1 { "Stock = 2 x (46 + 56)." } else if level == 2 { "Stock = 2 x (19 + 24)." } else if level == 3 { "Stock = 2 x (38 + 38)." } else if level == 4 { "Stock = 2 x (60 + 80)." } else if level == 5 { "Stock = 2 x (24 + 34)." } else if level == 6 { "Stock = 2 x (50 + 60)." } else if level == 7 { "Stock = 2 x (68 + 88)." } else if level == 8 { "Stock = 2 x (103 + 43)." } else { "" }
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
            "Goal: clear 8 frames - exact total stock in cm, no short rails.",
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


expect lines(example(init(0))) == ["Long rails: 2 x 56.00 cm", "Short rails: 2 x 46.00 cm", "Mitre angle: 45 degrees", "Total stock: 204.00 cm"]
expect lines(update(init(0), 1, "frame 10 10 2 0")) == ["Long rails: 2 x 14.00 cm", "Short rails: 2 x 14.00 cm", "Mitre angle: 45 degrees", "Total stock: 56.00 cm"]
expect lines(update(init(0), 1, "frame 20.5 10.25 1.5 2.5")) == ["Long rails: 2 x 18.25 cm", "Short rails: 2 x 28.50 cm", "Mitre angle: 45 degrees", "Total stock: 93.50 cm"]
expect lines(update(init(0), 1, "frame 9999.99 9999.99 9999.99 9999.99")) == ["Long rails: 2 x 49999.95 cm", "Short rails: 2 x 49999.95 cm", "Mitre angle: 45 degrees", "Total stock: 199999.80 cm"]
expect !update(init(0), 1, "frame 0 40 3 5").ok
expect !update(init(0), 1, "frame 30 40 0 5").ok
expect !update(init(0), 1, "frame 30 40 3 -1").ok
expect !update(init(0), 1, "frame 30 40 3").ok
expect !update(init(0), 1, "frame 30.005 40 3 5").ok
expect !update(init(0), 1, "frame 10000 40 3 5").ok
expect snapshot_body(update(example(init(0)), 1, "frame 0")) == snapshot_body(example(init(0)))
expect snapshot_body(restore_body("frame 30 40 3 5")) == "frame 30.00 40.00 3.00 5.00"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("sale 80 25 5.5") == init(0)
expect restore_body("frame 0 40 3 5") == init(0)
expect restore_body("frame 30 40 3") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Frame & Mitre Calculator")
expect Str.contains(records(example(init(0))), "204.00")

## Oracle: built-in frame templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template poster")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot_body(loaded) == "frame 50.00 70.00 3.00 5.00"
        and !update(loaded, 1, "template unknown").ok
}

## Workspace oracle: presets save/load/list/del and error cases.
expect {
    m1 = update(init(0), 1, "frame 10 15 2 2.5")
    m2 = update(m1, 1, "preset save desk")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load desk")
    m6 = update(m5, 1, "preset del desk")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "frame 10.00 15.00 2.00 2.50"
        and List.any(lines(m4), |l| Str.contains(l, "desk:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load desk").ok
}

## Workspace oracle: history newest-first, clear, stable-seq pin, and compare deltas.
expect {
    m1 = update(init(0), 1, "frame 10 10 2 0")
    m2 = update(m1, 1, "frame 30 40 3 5")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 frame 30.00 40.00 3.00 5.00")
        and Str.contains(Commands.arg(lines(h), 1), "#1 frame 10.00 10.00 2.00 0.00")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta outer W: +32.00 cm"))
        and List.any(lines(cmp), |l| Str.contains(l, "Delta total stock: +148.00 cm"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
        and Workspace.has_comparison(cleared.workspace)
}

## Workspace oracle: undo/redo restores typed dimensions and guards empty stacks.
expect {
    m1 = update(init(0), 1, "frame 10 10 2 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "frame 10.00 10.00 2.00 0.00"
        and u2.ok and snapshot_body(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "frame 10.00 10.00 2.00 0.00"
        and r2.ok and snapshot_body(r2) == "frame 30.00 40.00 3.00 5.00"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save studio")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:frame-mitre-calc:preset:studio")
}

## Diagram oracle: escape-free ASCII mitred frame fits within 78 columns.
expect {
    d1 = update(example(init(0)), 1, "diagram")
    d2 = update(update(init(0), 1, "frame 60 80 4 0"), 1, "ascii")
    d_empty = update(init(0), 1, "diagram")
    d1.ok and List.all(lines(d1), ascii_clean_line)
        and List.any(lines(d1), |l| Str.contains(l, "46.00 cm"))
        and d2.ok and List.all(lines(d2), ascii_clean_line)
        and List.any(lines(d2), |l| Str.contains(l, "no mat"))
        and !d_empty.ok
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 204"), 1, "answer 86"), 1, "answer 152"), 1, "answer 280"), 1, "answer 116"), 1, "answer 220"), 1, "answer 312"), 1, "answer 292")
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
