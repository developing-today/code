import kit.Campaign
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
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "skip", action: "skip", label: "Skip" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

title = "Frame & Mitre Calculator"
app_id = "frame-mitre-calc"
help = "Play the 8-job challenge with play (pick <n> or +/-, answer <n>, hint, undo a pick, skip, next, quit; answers and hints are final), or use the calculator. Enter artwork width and height, frame width and mat border in cm. Try frame 30 40 3 5"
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
update = |model, _pid, raw| {
    canonical = canonical_command(raw)
    if canonical == "reset" {
        reset_model(model)
    } else {
        Commands.dispatch_rows(model, canonical, 160, "All sizes are centimetres. The mat borders the artwork on every side and the frame borders the mat. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })
    }
}

## The kit matches verbs exactly, so canonicalise the command verb (and a
## known subcommand) to lowercase here: the Buttons row labels (Play,
## Answer, Hint, Undo, Skip, Next, Quit, Reset), Help/Example and shouting
## all drive the same commands as lowercase text. Preset names keep their
## case. Over-long, multi-line and control-bearing input is passed through
## untouched so the kit still refuses it exactly as before.
canonical_command : Str -> Str
canonical_command = |raw| {
    if Str.count_utf8_bytes(raw) > 160 or Str.contains(raw, "\n") or Str.contains(raw, "\r") {
        raw
    } else {
        bytes = Str.to_utf8(raw)
        if List.any(bytes, |b| (b < 32 and b != 9) or b == 127) {
            raw
        } else {
            spaced = Str.from_utf8_lossy(List.map(bytes, |b| if b == 9 { 32 } else { b }))
            words = List.keep_if(Str.split_on(spaced, " "), |word| word != "")
            if List.is_empty(words) {
                raw
            } else {
                verb = ascii_lower(Commands.arg(words, 0))
                lower_second = verb == "preset" or verb == "history" or verb == "pin" or verb == "export" or verb == "template"
                rest = if lower_second and List.len(words) > 1 {
                    List.concat([ascii_lower(Commands.arg(words, 1))], List.drop_first(words, 2))
                } else {
                    List.drop_first(words, 1)
                }
                Str.join_with(List.concat([verb], rest), " ")
            }
        }
    }
}

ascii_lower : Str -> Str
ascii_lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Reset clears the calculation and any campaign but keeps the workspace
## setup (saved presets, history, pins) instead of dropping it.
reset_model : Model -> Model
reset_model = |model| {
    note = if model.game_status != 0 {
        "Reset: campaign and calculation cleared; workspace presets and history kept."
    } else {
        "Reset: calculation cleared; workspace presets and history kept."
    }
    { ..init(0), workspace: model.workspace, message: "${note} ${help}" }
}

example : Model -> Model
example = |model| if model.game_status == 1 {
    paused_notice(model)
} else {
    result = apply(Campaign.cleared(model), ["frame", "30", "40", "3", "5"])
    if model.game_status != 0 {
        { ..result, message: "${result.message} Campaign cleared." }
    } else {
        result
    }
}

## Calculator and workspace are locked mid-job: they cannot answer the job
## (diagram/preset/history would leak or rewind it), so refuse with a notice.
paused_notice : Model -> Model
paused_notice = |model| { ..model, ok: Bool.False, extra_lines: [], message: "Paused during job ${model.game_level.to_str()}/8: calculator and workspace are locked so they cannot answer or rewind the job. Answer, hint, pick, undo a pick, skip, or quit first." }

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "reset" => { ..model, ok: Bool.False, extra_lines: [], message: "Type reset on its own to clear the calculation and campaign (workspace is kept)." }
    "example" => { ..model, ok: Bool.False, extra_lines: [], message: "Type example on its own to load the sample frame." }
    "help" => { ..model, ok: Bool.False, extra_lines: [], message: "Type help on its own. ${help}" }
    "templates" => if model.game_status == 1 { paused_notice(model) } else { handle_templates(model, words) }
    "template" => if model.game_status == 1 { paused_notice(model) } else { handle_template(model, words) }
    "preset" => if model.game_status == 1 { paused_notice(model) } else { handle_preset(model, words) }
    "presets" => if model.game_status == 1 { paused_notice(model) } else { handle_presets(model, words) }
    "history" => if model.game_status == 1 { paused_notice(model) } else { handle_history(model, words) }
    "pin" => if model.game_status == 1 { paused_notice(model) } else { handle_pin(model, words) }
    "compare" => if model.game_status == 1 { paused_notice(model) } else { handle_compare(model, words) }
    "undo" => handle_game_undo(model, words)
    "redo" => if model.game_status != 0 { finished_notice(model, "redo") } else { handle_redo(model, words) }
    "diagram" => if model.game_status == 1 { paused_notice(model) } else { handle_diagram(model, words) }
    "ascii" => if model.game_status == 1 { paused_notice(model) } else { handle_diagram(model, words) }
    "export" => if model.game_status == 1 { paused_notice(model) } else { handle_export(model, words) }
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "restart" => handle_restart(model, words)
    "retry" => handle_restart(model, words)
    "skip" => handle_skip(model, words)
    "forfeit" => handle_skip(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Type enter on its own to commit the pick, or answer <n>. That try was not used." } }
    "go" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Type go on its own to commit the pick, or answer <n>. That try was not used." } }
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "pick" => handle_pick(model, words)
    "choose" => handle_pick(model, words)
    "+" => adjust_pick(model, Bool.True, words)
    "up" => adjust_pick(model, Bool.True, words)
    "right" => adjust_pick(model, Bool.True, words)
    "more" => adjust_pick(model, Bool.True, words)
    "w" => adjust_pick(model, Bool.True, words)
    "d" => adjust_pick(model, Bool.True, words)
    "-" => adjust_pick(model, Bool.False, words)
    "down" => adjust_pick(model, Bool.False, words)
    "left" => adjust_pick(model, Bool.False, words)
    "less" => adjust_pick(model, Bool.False, words)
    "s" => adjust_pick(model, Bool.False, words)
    "a" => adjust_pick(model, Bool.False, words)
    "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, extra_lines: [], message: score_text(model) } } else { { ..model, ok: Bool.False, extra_lines: [], message: "Type score on its own." } }
    "quit" => if List.len(words) == 1 { quit_game(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Type quit on its own to leave the game." } }
    "stop" => if List.len(words) == 1 { quit_game(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Type stop on its own to leave the game." } }
    _ => if model.game_status == 1 and List.len(words) == 1 and starts_with_digit(Commands.arg(words, 0)) {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if (model.game_status == 2 or model.game_status == 3) and List.len(words) == 1 and starts_with_digit(Commands.arg(words, 0)) {
        finished_notice(model, "answer")
    } else {
        apply(model, words)
    }
}

starts_with_digit : Str -> Bool
starts_with_digit = |word| {
    bytes = Str.to_utf8(word)
    !List.is_empty(bytes) and List.all(List.take_first(bytes, 1), |b| b >= 48 and b <= 57)
}

finished_notice : Model, Str -> Model
finished_notice = |model, what| {
    if model.game_status == 1 {
        paused_notice(model)
    } else if model.game_status == 2 or model.game_status == 3 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Campaign finished - ${what} does nothing now. Type next to play again, quit to leave, reset to clear, or use the calculator (that clears the campaign)." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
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
    paused_notice(model)
} else match parse_frame_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(f) => {
        next = {
            ..Campaign.cleared(model),
            art_w: f.art_w,
            art_h: f.art_h,
            frame_w: f.frame_w,
            mat: f.mat,
            ok: Bool.True,
            extra_lines: [],
            message: if model.game_status != 0 {
                "Rails are cut at 45 degrees; lengths are the long (outer) edge of each rail. Campaign cleared - type play to challenge again."
            } else {
                "Rails are cut at 45 degrees; lengths are the long (outer) edge of each rail. Type play for the 8-job challenge."
            },
        }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    parts = Campaign.split(workspace.active.input)
    base = if parts.base == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_frame_words(Str.split_on(parts.base, " ")) {
            Ok(f) => {
                ..Campaign.cleared(model),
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
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin_history(model, words, snapshot(model), |current| active_entry(model, current, summary_text(model)))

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
## Eight jobs with growing awards, exact answers only: too low falls
## short, too high overshoots. Three tries per job, three lives per
## campaign, hints shave the award, skip forfeits a life without revealing
## the answer, and undo takes back a pick change only (answers, hints and
## skips commit). Status: 0 idle, 1 playing,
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

## Undo takes back a pick change only. Answers, hints and skips commit
## (has_prev cleared), so undo can never refund a try, a life, the -10
## miss penalty or a hint's award shave, nor resurrect a finished game.
pick_only_prev : Model -> Bool
pick_only_prev = |m| m.has_prev and m.game_status == 1 and m.prev_status == 1
    and m.prev_level == m.game_level and m.prev_score == m.game_score
    and m.prev_lives == m.game_lives and m.prev_tries == m.game_tries
    and m.prev_hints == m.game_hints and m.prev_streak == m.game_streak
    and m.prev_pick != m.game_pick

handle_game_undo : Model, List(Str) -> Model
handle_game_undo = |model, words| {
    if model.game_status == 1 {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Type undo on its own to take back a pick change." }
        } else if pick_only_prev(model) {
            back = Campaign.undone(model)
            { ..back, ok: Bool.True, extra_lines: [], message: "Undid the pick change. Pick: ${back.game_pick.to_str()} ${job_unit(back.game_level)}. Answers and hints are final. ${Campaign.score_text(back)}" }
        } else {
            { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to undo: only a pick change can be taken back - answers, hints and skips are final and keep their tries, lives and points." }
        }
    } else if model.game_status == 2 or model.game_status == 3 {
        finished_notice(model, "undo")
    } else {
        handle_undo(model, words)
    }
}

grade_for : U64 -> Str
grade_for = |score| if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1200 { "B" } else if score >= 900 { "C" } else { "D" }

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "${Campaign.score_text(m)}  Goal: clear 8/8 jobs; each hint shaves 15 off the job award."
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score)}). Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER on job ${m.game_level.to_str()}/8 (${(m.game_level - 1).to_str()}/8 jobs cleared). Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    Campaign.score_text(m)
}

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    { ..started,
        ok: Bool.True, extra_lines: [],
        message: "Goal: clear 8/8 frame jobs. Job 1/8: answer exactly - no shortage, no overshoot. Pick <n> or + / - sets your pick, answer commits it (or answer <n>); hints shave the award, awards grow each job. Calculator and workspace pause mid-job; your calculation is kept.",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, skip, restart, or quit. Next starts a fresh campaign after a win or loss." }
    } else {
        start_campaign(model)
    }
}

handle_restart : Model, List(Str) -> Model
handle_restart = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type restart on its own to start the campaign over." }
    } else {
        started = start_campaign(model)
        if model.game_status == 0 {
            started
        } else {
            { ..started, message: "Campaign restarted from job 1/8 (score reset; calculation and workspace kept). ${started.message}" }
        }
    }
}

## Skip forfeits the job for a life without revealing the answer, then
## retries the same job; on the last life it ends the campaign.
handle_skip : Model, List(Str) -> Model
handle_skip = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type skip on its own to forfeit this job for a life." }
    } else if model.game_status != 1 {
        finished_notice(model, "skip")
    } else if model.game_lives > 1 {
        lives = model.game_lives - 1
        { ..model,
            game_pick: 1, game_tries: 3, game_hints: 0, game_streak: 0,
            game_lives: lives, has_prev: Bool.False,
            ok: Bool.True, extra_lines: [],
            message: "Skipped job ${model.game_level.to_str()}/8 - no answer revealed, that costs a life; ${lives.to_str()} left. Retry job ${model.game_level.to_str()}/8 with 3 tries.",
        }
    } else {
        { ..model,
            game_tries: 0, game_streak: 0, game_lives: 0, game_status: 3,
            has_prev: Bool.False,
            ok: Bool.True, extra_lines: [],
            message: "Skipped job ${model.game_level.to_str()}/8 on your last life - no answer revealed. GAME OVER with ${model.game_score.to_str()} points (${(model.game_level - 1).to_str()}/8 jobs cleared). Type next to retry or reset to clear.",
        }
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = Campaign.cleared(m)
    { ..cleared,
        ok: Bool.True, extra_lines: [],
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator (your calculation was kept).",
    }
}

handle_pick : Model, List(Str) -> Model
handle_pick = |model, words| {
    if model.game_status != 1 {
        finished_notice(model, "pick")
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Pick 1 to 999: pick <n>, or + / - to nudge it. Your pick is unchanged." }
    } else {
        pick = Portions.amount(Commands.arg(words, 1), 0)
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick 1 to 999: pick <n>. Your pick stays at ${model.game_pick.to_str()}." }
        } else if pick == model.game_pick {
            { ..model, ok: Bool.True, extra_lines: [], message: "Pick already ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True, extra_lines: [],
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it, undo to take the pick back.",
            }
        }
    }
}

adjust_pick : Model, Bool, List(Str) -> Model
adjust_pick = |model, up, words| {
    if model.game_status != 1 {
        finished_notice(model, "+ / -")
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type + or - on its own, or + <step> / - <step> with a step of 1 to 100. Your pick is unchanged." }
    } else {
        step = if List.len(words) == 1 { 1 } else { Portions.amount(Commands.arg(words, 1), 0) }
        if step < 1 or step > 100 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Step 1 to 100: + <step> or - <step>. Your pick stays at ${model.game_pick.to_str()}." }
        } else {
            pick = if up { model.game_pick + step } else if model.game_pick > step { model.game_pick - step } else { 1 }
            if pick == model.game_pick or pick > 999 {
                { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
            } else {
                base = Campaign.save_prev(model)
                { ..base,
                    game_pick: pick,
                    ok: Bool.True, extra_lines: [],
                    message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it, undo to take the pick back.",
                }
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type hint on its own." }
    } else if model.game_status != 1 {
        finished_notice(model, "hint")
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        { ..model,
            game_hints: hints, has_prev: Bool.False,
            ok: Bool.True, extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award and cannot be undone.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        finished_notice(model, "answer")
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 999: answer <n>, or pick <n> then answer. That try was not used." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 999: answer <n>, or pick <n> then answer. That try was not used." }
        } else {
            settle_answer({ ..model, has_prev: Bool.False }, pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    if pick == exact {
        tries_bonus = if model.game_tries > 1 { 25 * (model.game_tries - 1) } else { 0 }
        gross = 50 + 25 * level + tries_bonus + 10 * model.game_streak
        shave = 15 * model.game_hints
        award = if gross > shave { gross - shave } else { 0 }
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True, extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_for(score)})! Type next to play again or reset to clear.",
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
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 next; awards grow each job.",
            }
        }
    } else {
        tries = if model.game_tries > 0 { model.game_tries - 1 } else { 0 }
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            danger = if tries == 1 { " DANGER: last try - a miss costs a life." } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True, extra_lines: [],
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8.${danger} Adjust the pick or answer a new count; that answer cannot be undone.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points (${(level - 1).to_str()}/8 jobs cleared). Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "Buttons: [Play] [Answer] [+] [-] [Hint] [Undo] [Skip] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try on your last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score)}).",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8 (${(m.game_level - 1).to_str()}/8 jobs cleared). Final score: ${m.game_score.to_str()}.",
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
} else if m.ok and !List.is_empty(m.extra_lines) {
    List.concat(m.extra_lines, [button_row])
} else {
    List.append(game_lines(m), button_row)
}

## Kit ranges plus this app's reachable states: a playing job always has
## lives and tries left, a win is job 8 with a streak, a loss has neither
## lives nor tries, and the score never exceeds the awards bankable by
## that job (max award on job L is 90 + 35L). Tampered saves fall back.
max_score_before : U64 -> U64
max_score_before = |level| if level <= 1 { 0 } else if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else { 1610 }

game_valid : List(Str) -> Bool
game_valid = |words| {
    n = |i| Portions.amount(Commands.arg(words, i), 0)
    Campaign.valid_words(words, 999) and (
        (n(8) == 1 and n(3) >= 1 and n(4) >= 1 and n(7) <= 7 and n(2) <= max_score_before(n(1)))
        or (n(8) == 2 and n(1) == 8 and n(3) >= 1 and n(4) >= 1 and n(7) >= 1 and n(2) <= 1980)
        or (n(8) == 3 and n(3) == 0 and n(4) == 0 and n(7) == 0 and n(2) <= max_score_before(n(1)))
    )
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    ## Legacy saves may carry a pre-answer/pre-hint undo slot; keep the
    ## campaign and calculation, drop only that refundable undo.
    kept = if read.has_prev and !pick_only_prev(read) { { ..read, has_prev: Bool.False } } else { read }
    { ..kept, ok: Bool.True, extra_lines: [], message: score_text(kept) }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(text, restore_base, game_valid, with_game, init(0))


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
expect snapshot(update(example(init(0)), 1, "frame 0")) == snapshot(example(init(0)))
expect snapshot(restore("frame 30 40 3 5")) == "frame 30.00 40.00 3.00 5.00"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("sale 80 25 5.5") == init(0)
expect restore("frame 0 40 3 5") == init(0)
expect restore("frame 30 40 3") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Frame & Mitre Calculator")
expect Str.contains(records(example(init(0))), "204.00")

## Oracle: built-in frame templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template poster")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot(loaded) == "frame 50.00 70.00 3.00 5.00"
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
    m2.ok and m5.ok and snapshot(m5) == "frame 10.00 15.00 2.00 2.50"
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
    u1.ok and snapshot(u1) == "frame 10.00 10.00 2.00 0.00"
        and u2.ok and snapshot(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "frame 10.00 10.00 2.00 0.00"
        and r2.ok and snapshot(r2) == "frame 30.00 40.00 3.00 5.00"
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

## Challenge campaign: exact answers clear all 8 jobs and win with a
## grade; misses cost tries then lives down to a loss; hint/next/quit and
## snapshot restore work; the calculator is paused mid-job and clears the
## campaign after. Undo takes back a pick only, never an answer or hint.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 204"), 1, "answer 86"), 1, "answer 152"), 1, "answer 280"), 1, "answer 116"), 1, "answer 220"), 1, "answer 312"), 1, "answer 292")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "grade S")
        and Str.contains(view(won), "Buttons: [Play]")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and !m4.ok and m4.game_hints == 1 and m4.game_tries == 2
        and Str.contains(view(m1), "Buttons: [Play] [Answer]")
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

## Loss to completion: nine misses burn 3 tries x 3 lives; undo cannot
## resurrect the campaign, answer/hint after the loss only point at next,
## and next restarts while keeping the calculation.
expect {
    m0 = update(example(init(0)), 1, "play")
    lost = update(update(update(update(update(update(update(update(update(m0, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    again = update(lost, 1, "next")
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0
        and Str.contains(view(lost), "GAME OVER")
        and !update(lost, 1, "undo").ok and update(lost, 1, "undo").game_status == 3
        and !update(lost, 1, "answer 204").ok and !update(lost, 1, "hint").ok
        and !update(lost, 1, "204").ok
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0
        and Str.contains(snapshot(again), "frame 30.00 40.00 3.00 5.00")
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Buttons row labels verbatim and capitalised aliases drive the same
## commands; preset names keep their case.
expect {
    m1 = update(init(0), 1, "Play")
    m2 = update(m1, 1, "Pick 204")
    m3 = update(m2, 1, "Undo")
    m4 = update(m3, 1, "Hint")
    m5 = update(m4, 1, "Quit")
    m6 = update(init(0), 1, "FRAME 10 15 2 2.5")
    m7 = update(m6, 1, "Preset SAVE Desk")
    m1.game_status == 1 and m2.game_pick == 204 and m3.game_pick == 1
        and m4.game_hints == 1 and m5.game_status == 0
        and m6.ok and snapshot(m6) == "frame 10.00 15.00 2.00 2.50"
        and update(m7, 1, "preset load Desk").ok
        and !update(m7, 1, "preset load desk").ok
        and update(m1, 1, "Next").game_status == 1
        and snapshot(update(m6, 1, "Reset")) == ""
}

## Mid-job lock: calculator, example and workspace cannot answer or
## rewind the job; invalid answers and stray arguments use no try.
expect {
    m1 = update(update(init(0), 1, "preset save desk"), 1, "play")
    m2 = update(m1, 1, "example")
    m3 = update(m1, 1, "diagram")
    m4 = update(m1, 1, "preset load desk")
    m5 = update(m1, 1, "history clear")
    m1.game_status == 1
        and !m2.ok and m2.game_status == 1 and !m3.ok and !m4.ok and !m5.ok
        and !update(m1, 1, "frame 30 40 3 5").ok
        and update(m1, 1, "answer 0").game_tries == 3
        and update(m1, 1, "answer 1000").game_tries == 3
        and update(m1, 1, "0").game_tries == 3
        and update(m1, 1, "enter 204").game_tries == 3
        and update(m1, 1, "quit now").game_status == 1
        and !update(m1, 1, "reset now").ok and update(m1, 1, "reset now").game_status == 1
        and update(m1, 1, "+ 0").game_pick == 1
        and update(m1, 1, "+ 25").game_pick == 26
        and update(update(m1, 1, "+ 25"), 1, "undo").game_pick == 1
}

## Skip forfeits a life without revealing the answer; restart resets the
## score but keeps the calculation; reset keeps workspace presets.
expect {
    m1 = update(example(init(0)), 1, "play")
    m2 = update(m1, 1, "skip")
    m3 = update(update(m2, 1, "answer 204"), 1, "restart")
    r1 = update(update(example(init(0)), 1, "preset save desk"), 1, "reset")
    m2.game_lives == 2 and m2.game_level == 1 and m2.game_tries == 3
        and !Str.contains(m2.message, "204")
        and m3.game_status == 1 and m3.game_level == 1 and m3.game_score == 0
        and Str.contains(snapshot(m3), "frame 30.00 40.00 3.00 5.00")
        and snapshot(r1) == ""
        and List.any(lines(update(r1, 1, "presets")), |l| Str.contains(l, "desk:"))
}

## Snapshot tampering: impossible playing/win states fall back, and a
## legacy pre-hint undo slot restores the campaign without the refund.
expect {
    legacy = restore("game 1 0 3 2 1 1 0 1 1 0 3 2 1 0 0 1 1")
    restore("game 1 0 0 0 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 8 100000 3 3 292 0 8 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 500 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and legacy.game_status == 1 and legacy.game_hints == 1 and !legacy.has_prev
        and !update(legacy, 1, "undo").ok
}
