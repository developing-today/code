import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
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
    game_variant : U64,
    game_tier : U64,
    game_ease : U64,
}

Template : {
    name : Str,
    command : Str,
    label : Str,
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", panel_actions(model))

## Panel actions mirror the state-aware Buttons row: every action shown
## works in the current phase, invalid ones are omitted, not dead.
panel_actions : Model -> List({ id : Str, action : Str, label : Str })
panel_actions = |model| {
    help_action = { id: "help", action: "help", label: "Help" }
    reset_action = { id: "reset", action: "reset", label: "Reset" }
    if model.game_status == 1 {
        nudges = List.concat(
            if model.game_pick < 999 { [{ id: "plus", action: "+", label: "+" }] } else { [] },
            if model.game_pick > 1 { [{ id: "minus", action: "-", label: "-" }] } else { [] },
        )
        hints = if model.game_hints < 3 { [{ id: "hint", action: "hint", label: "Hint" }] } else { [] }
        undos = if pick_only_prev(model) { [{ id: "undo", action: "undo", label: "Undo" }] } else { [] }
        List.concat(
            List.concat([{ id: "answer", action: "answer", label: "Answer" }], nudges),
            List.concat(hints, List.concat(undos, [
                { id: "skip", action: "skip", label: "Skip" },
                { id: "quit", action: "quit", label: "Quit" },
                reset_action,
                help_action,
            ])),
        )
    } else if model.game_status == 2 or model.game_status == 3 {
        [
            { id: "next", action: "next", label: "Next" },
            { id: "quit", action: "quit", label: "Quit" },
            reset_action,
            help_action,
        ]
    } else {
        [
            { id: "play", action: "play", label: "Play" },
            { id: "example", action: "example", label: "Example" },
            reset_action,
            help_action,
        ]
    }
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

title = "Frame & Mitre Calculator"
app_id = "frame-mitre-calc"
help = "GOAL: clear 8 frame jobs with exact total stock. Play with play (pick <n> or +/-, answer <n>, hint, undo a pick, skip, next, quit; answers and hints are final), or use the calculator. Enter artwork width and height, frame width and mat border in cm. Try example, or frame 28 38 3 4 (a calculator sample, never a job)."
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "photo", command: "frame 10 15 2 2", label: "10x15 cm photo, 2 cm frame, 2 cm mat" },
    { name: "poster", command: "frame 50 70 4 5", label: "50x70 cm poster, 4 cm frame, 5 cm mat" },
    { name: "gallery", command: "frame 28 38 3 4", label: "28x38 cm print, 3 cm frame, 4 cm mat" },
    { name: "square", command: "frame 24 24 2.5 3.5", label: "24x24 cm square, 2.5 cm frame, 3.5 cm mat" },
    { name: "canvas", command: "frame 55 75 4 0", label: "55x75 cm canvas, 4 cm frame, no mat" },
    { name: "pano", command: "frame 85 28 3 3", label: "85x28 cm panorama, 3 cm frame, 3 cm mat" },
]

init : U64 -> Model
init = |seed| {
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
    game_variant: seed % 3,
    game_tier: 1,
    game_ease: 0,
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
    variant = if model.game_status != 0 { (model.game_variant % 3 + 1) % 3 } else { model.game_variant % 3 }
    { ..init(variant), workspace: model.workspace, message: "${note} ${help}" }
}

example : Model -> Model
example = |model| if model.game_status == 1 {
    paused_notice(model)
} else {
    result = apply(cleared_pending(model), ["frame", "28", "38", "3", "4"])
    if model.game_status != 0 {
        { ..result, message: "${result.message} Campaign cleared." }
    } else {
        result
    }
}

## Calculator and workspace are locked mid-job: they cannot answer the job
## (diagram/preset/history would leak or rewind it), so refuse with a notice.
paused_notice : Model -> Model
paused_notice = |model| { ..model, ok: Bool.False, extra_lines: [], message: "NOTICE: paused during job ${model.game_level.to_str()}/8: calculator and workspace are locked so they cannot answer or rewind the job. Answer, hint, pick, undo a pick, skip, or quit first." }

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "reset" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type reset on its own to clear the calculation and campaign (workspace is kept)." }
    "example" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type example on its own to load the sample frame." }
    "help" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type help on its own. ${help}" }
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
    "enter" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type enter on its own to commit the pick, or answer <n>. That try was not used." } }
    "go" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type go on its own to commit the pick, or answer <n>. That try was not used." } }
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
    "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, extra_lines: [], message: score_text(model) } } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type score on its own." } }
    "quit" => if List.len(words) == 1 { quit_game(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type quit on its own to leave the game." } }
    "stop" => if List.len(words) == 1 { quit_game(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type stop on its own to leave the game." } }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "NOTICE: campaign finished - ${what} does nothing now. Type next to play again, quit to leave, reset to clear, or use the calculator (that clears the campaign)." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "NOTICE: no game running. Type play to start the 8-job challenge." }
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
    Err(msg) => {
        verb = Commands.arg(words, 0)
        note = if verb == "frame" {
            "ERROR: ${msg} Nothing changed."
        } else {
            "ERROR: unknown command \"${verb}\" - nothing changed. Type help, play, example, or frame <art w> <art h> <frame> <mat>."
        }
        { ..model, ok: Bool.False, extra_lines: [], message: note }
    }
    Ok(f) => {
        next = {
            ..cleared_pending(model),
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
    split = split_suffix(parts.base)
    variant = if split.variant != 0 { split.variant } else { model.game_variant % 3 }
    tier = if split.tier > 1 { split.tier } else { clamp_tier(model.game_tier) }
    ease = if split.ease != 0 { split.ease } else { model.game_ease }
    raw_base = if split.base == "" {
        { ..init(variant), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_frame_words(Str.split_on(split.base, " ")) {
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
            Err(_) => { ..init(variant), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
    base = { ..raw_base, game_variant: variant, game_tier: tier, game_ease: ease }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: use templates with no arguments; nothing changed." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: usage: template <name> (see templates); nothing changed." }
    } else {
        name = Commands.arg(words, 1)
        match find_template(name) {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: unknown template: ${name}. Run templates to list options." }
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
compare_delta_lines = |raw_a, raw_b| {
    input_a = split_suffix(raw_a).base
    input_b = split_suffix(raw_b).base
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: use compare with no arguments; nothing changed." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: use diagram with no arguments; nothing changed." }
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
## Layout (seed % 3), tier and pending ease ride as base suffix words when
## non-default, so they survive restore; variant-0/tier-1/no-ease and
## legacy snapshots (no suffix) stay byte-identical on the original layout.
snapshot_base : Model -> Str
snapshot_base = |m| {
    base = if m.art_w == Portions.invalid { "" } else {
        "frame ${fixed(m.art_w)} ${fixed(m.art_h)} ${fixed(m.frame_w)} ${fixed(m.mat)}"
    }
    variant = m.game_variant % 3
    tier = clamp_tier(m.game_tier)
    with_variant = if variant == 0 { base } else if base == "" { "variant${variant.to_str()}" } else { "${base} variant${variant.to_str()}" }
    with_tier = if tier <= 1 { with_variant } else if with_variant == "" { "tier${tier.to_str()}" } else { "${with_variant} tier${tier.to_str()}" }
    if m.game_ease == 0 { with_tier } else if with_tier == "" { "ease1" } else { "${with_tier} ease1" }
}

split_suffix : Str -> { base : Str, variant : U64, tier : U64, ease : U64 }
split_suffix = |text| {
    words = Str.split_on(text, " ")
    variant = if List.any(words, |w| w == "variant2") { 2 } else if List.any(words, |w| w == "variant1") { 1 } else { 0 }
    tier = if List.any(words, |w| w == "tier3") { 3 } else if List.any(words, |w| w == "tier2") { 2 } else { 1 }
    ease = if List.any(words, |w| w == "ease1") { 1 } else { 0 }
    kept = List.keep_if(words, |w| w != "variant1" and w != "variant2" and w != "tier2" and w != "tier3" and w != "ease1")
    { base: Str.join_with(List.keep_if(kept, |w| w != ""), " "), variant, tier, ease }
}

restore_base : Str -> Model
restore_base = |text| {
    split = split_suffix(text)
    if Str.starts_with(split.base, "frame ") {
        restored = update(init(split.variant), 1, split.base)
        if restored.ok and restored.art_w != Portions.invalid {
            { ..restored, game_variant: split.variant, game_tier: split.tier, game_ease: split.ease }
        } else {
            init(0)
        }
    } else if split.base == "" {
        { ..init(split.variant), game_tier: split.tier, game_ease: split.ease }
    } else {
        init(0)
    }
}

ascii_clean_line : Str -> Bool
ascii_clean_line = |line| {
    bytes = Str.to_utf8(line)
    List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
}

## Oracles: the worked example (28x38 artwork, 3 cm frame, 4 cm mat:
## opening 36x46, outer 42x52, stock 188; never a job), a no-mat frame,
## and errors.

## --- Challenge campaign ---------------------------------------------------
## Eight jobs per layout (three seed layouts) with growing awards,
## exact answers only: too low falls
## short, too high overshoots. Tries/lives/hint prices depend on tier
## and ease (below), hints stay bought through retries and skips, skip
## and out-of-tries retries never reveal the answer, and undo takes
## back a pick change only (answers, hints and skips commit).
## Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Button row + Panel actions drive the same commands as
## the text box and terminal.

## Three seed layouts (variant = seed % 3); layout 0 is the original job
## set (with job 4 corrected: 50x70, frame 3, mat 5 has outer 66x86, so
## stock is 304, not the old 280 its hint wrongly implied), so legacy
## snapshots and seed-0 hosts replay it. No job in any layout matches the
## example or a built-in template, so those cannot answer a job. Dims are
## hundredths of a centimetre; every answer is a whole centimetre count.
job_spec : U64, U64 -> Frame
job_spec = |level, variant| {
    v = variant % 3
    if level == 1 {
        if v == 1 { { art_w: 2400, art_h: 3200, frame_w: 250, mat: 350 } } else if v == 2 { { art_w: 2600, art_h: 3600, frame_w: 350, mat: 400 } } else { { art_w: 3000, art_h: 4000, frame_w: 300, mat: 500 } }
    } else if level == 2 {
        if v == 1 { { art_w: 1200, art_h: 1800, frame_w: 200, mat: 200 } } else if v == 2 { { art_w: 1400, art_h: 2000, frame_w: 250, mat: 300 } } else { { art_w: 1000, art_h: 1500, frame_w: 200, mat: 250 } }
    } else if level == 3 {
        if v == 1 { { art_w: 2750, art_h: 2750, frame_w: 250, mat: 300 } } else if v == 2 { { art_w: 2000, art_h: 2000, frame_w: 200, mat: 350 } } else { { art_w: 2500, art_h: 2500, frame_w: 250, mat: 400 } }
    } else if level == 4 {
        if v == 1 { { art_w: 4500, art_h: 6500, frame_w: 350, mat: 450 } } else if v == 2 { { art_w: 4800, art_h: 6800, frame_w: 250, mat: 600 } } else { { art_w: 5000, art_h: 7000, frame_w: 300, mat: 500 } }
    } else if level == 5 {
        if v == 1 { { art_w: 1800, art_h: 2400, frame_w: 150, mat: 0 } } else if v == 2 { { art_w: 2200, art_h: 2800, frame_w: 250, mat: 0 } } else { { art_w: 2000, art_h: 3000, frame_w: 200, mat: 0 } }
    } else if level == 6 {
        if v == 1 { { art_w: 3200, art_h: 4200, frame_w: 300, mat: 500 } } else if v == 2 { { art_w: 3800, art_h: 4800, frame_w: 400, mat: 300 } } else { { art_w: 3500, art_h: 4500, frame_w: 350, mat: 400 } }
    } else if level == 7 {
        if v == 1 { { art_w: 5500, art_h: 7500, frame_w: 350, mat: 0 } } else if v == 2 { { art_w: 6500, art_h: 8500, frame_w: 450, mat: 0 } } else { { art_w: 6000, art_h: 8000, frame_w: 400, mat: 0 } }
    } else if level == 8 {
        if v == 1 { { art_w: 8000, art_h: 3500, frame_w: 250, mat: 400 } } else if v == 2 { { art_w: 9500, art_h: 3200, frame_w: 350, mat: 250 } } else { { art_w: 9000, art_h: 3000, frame_w: 300, mat: 350 } }
    } else {
        { art_w: 0, art_h: 0, frame_w: 0, mat: 0 }
    }
}

dim_str : U64 -> Str
dim_str = |value| {
    if value % 100 == 0 {
        (value / 100).to_str()
    } else if value % 10 == 0 {
        "${(value / 100).to_str()}.${((value % 100) / 10).to_str()}"
    } else {
        fixed(value)
    }
}

job_prompt : U64, U64 -> Str
job_prompt = |level, variant| {
    f = job_spec(level, variant)
    mat_note = if f.mat == 0 { "no mat" } else { "mat ${dim_str(f.mat)} cm" }
    "Job ${level.to_str()}: artwork ${dim_str(f.art_w)}x${dim_str(f.art_h)} cm, frame ${dim_str(f.frame_w)} cm, ${mat_note}. Total stock in cm?"
}

job_answer : U64, U64 -> U64
job_answer = |level, variant| frame_stock(job_spec(level, variant)) / 100

job_unit : U64 -> Str
job_unit = |_level| "cm of stock"

job_hint : U64, U64, U64 -> Str
job_hint = |level, variant, which| {
    f = job_spec(level, variant)
    if which == 1 {
        "Outer width: ${dim_str(f.art_w)} + 2x${dim_str(f.mat)} + 2x${dim_str(f.frame_w)} (mat and frame on both sides)."
    } else if which == 2 {
        "Outer is ${dim_str(frame_outer_w(f))} x ${dim_str(frame_outer_h(f))} cm."
    } else {
        "Stock = 2 x (${dim_str(frame_outer_w(f))} + ${dim_str(frame_outer_h(f))})."
    }
}

clamp_tier : U64 -> U64
clamp_tier = |tier| if tier < 1 { 1 } else if tier > 3 { 3 } else { tier }

## Win escalates the tier: fewer tries and pricier hints. Loss never
## raises the tier; it eases the retry with a fourth life instead.
tries_for_tier : U64 -> U64
tries_for_tier = |tier| if clamp_tier(tier) >= 2 { 2 } else { 3 }

hint_shave : U64 -> U64
hint_shave = |tier| 10 + 5 * clamp_tier(tier)

award_now : Model -> U64
award_now = |m| {
    tries_bonus = if m.game_tries > 1 { 25 * (m.game_tries - 1) } else { 0 }
    gross = 50 + 25 * m.game_level + tries_bonus + 10 * m.game_streak
    shave = hint_shave(m.game_tier) * m.game_hints
    if gross > shave { gross - shave } else { 0 }
}

## Leaving a finished campaign (quit, calculator, example) banks the
## pending transition so it cannot be dodged: a win advances the layout
## and raises the tier, a loss advances the layout and banks an ease
## life, quitting mid-job advances the layout so bought hints and probed
## answers cannot be replayed on the same jobs. Idle keeps its pending
## layout/tier/ease untouched.
cleared_pending : Model -> Model
cleared_pending = |m| {
    cleared = Campaign.cleared(m)
    if m.game_status == 2 {
        { ..cleared, game_variant: (m.game_variant % 3 + 1) % 3, game_tier: clamp_tier(clamp_tier(m.game_tier) + 1), game_ease: 0 }
    } else if m.game_status == 3 {
        { ..cleared, game_variant: (m.game_variant % 3 + 1) % 3, game_tier: clamp_tier(m.game_tier), game_ease: 1 }
    } else if m.game_status == 1 {
        { ..cleared, game_variant: (m.game_variant % 3 + 1) % 3, game_tier: clamp_tier(m.game_tier), game_ease: 0 }
    } else {
        { ..cleared, game_variant: m.game_variant % 3, game_tier: clamp_tier(m.game_tier), game_ease: m.game_ease }
    }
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
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type undo on its own to take back a pick change." }
        } else if pick_only_prev(model) {
            back = Campaign.undone(model)
            { ..back, ok: Bool.True, extra_lines: [], message: "Undid the pick change. Pick: ${back.game_pick.to_str()} ${job_unit(back.game_level)}. Answers and hints are final. ${Campaign.score_text(back)}" }
        } else {
            { ..model, ok: Bool.False, extra_lines: [], message: "NOTICE: nothing to undo: only a pick change can be taken back - answers, hints and skips are final and keep their tries, lives and points." }
        }
    } else if model.game_status == 2 or model.game_status == 3 {
        finished_notice(model, "undo")
    } else {
        handle_undo(model, words)
    }
}

grade_for : U64 -> Str
grade_for = |score| if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1200 { "B" } else if score >= 900 { "C" } else if score >= 600 { "D" } else { "F" }

## A loss grades F unless most jobs were cleared, then D; a win grades
## S-F by score, so every grade is reachable.
final_grade : Model -> Str
final_grade = |m| if m.game_status == 3 {
    if m.game_level >= 7 { "D" } else { "F" }
} else {
    grade_for(m.game_score)
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "${Campaign.score_text(m)}  GOAL: clear 8/8 jobs on layout ${(m.game_variant % 3 + 1).to_str()}/3, tier ${clamp_tier(m.game_tier).to_str()}; each hint shaves ${hint_shave(m.game_tier).to_str()} off the job award."
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${final_grade(m)}). Type next for the harder tier on a new layout."
} else if m.game_status == 3 {
    "GAME OVER on job ${m.game_level.to_str()}/8 (${(m.game_level - 1).to_str()}/8 jobs cleared). Final score: ${m.game_score.to_str()} (grade ${final_grade(m)}). Type next to retry eased: new layout, same tier, 4 lives."
} else {
    Campaign.score_text(m)
}

## Next after a win escalates (new layout, tier up: 2 tries, pricier
## hints); next after a loss eases (new layout, same tier, 4 lives);
## restart mid-job advances the layout so revealed hints/probes cannot
## be replayed for a fresh score; play from idle uses the pending
## layout/tier/ease banked by quit or the calculator.
start_campaign : Model -> Model
start_campaign = |m| {
    variant = if m.game_status != 0 { (m.game_variant % 3 + 1) % 3 } else { m.game_variant % 3 }
    tier = if m.game_status == 2 { clamp_tier(clamp_tier(m.game_tier) + 1) } else { clamp_tier(m.game_tier) }
    lives = if m.game_status == 3 or (m.game_status == 0 and m.game_ease != 0) { 4 } else { 3 }
    started = Campaign.started(m)
    { ..started,
        game_variant: variant,
        game_tier: tier,
        game_ease: 0,
        game_lives: lives,
        game_tries: tries_for_tier(tier),
        ok: Bool.True, extra_lines: [],
        message: "GOAL: clear 8/8 frame jobs on layout ${(variant + 1).to_str()}/3, tier ${tier.to_str()} (${tries_for_tier(tier).to_str()} tries per job, ${lives.to_str()} lives, hints shave ${hint_shave(tier).to_str()}). Job 1/8: answer exactly - no shortage, no overshoot. Pick <n> or + / - sets your pick, answer commits it (or answer <n>); awards grow each job. Calculator and workspace pause mid-job; your calculation is kept.",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "NOTICE: finish job ${model.game_level.to_str()}/8 first: answer, hint, skip, restart, or quit. Next starts a fresh campaign after a win or loss." }
    } else {
        start_campaign(model)
    }
}

handle_restart : Model, List(Str) -> Model
handle_restart = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type restart on its own to start the campaign over." }
    } else {
        started = start_campaign(model)
        if model.game_status == 0 {
            started
        } else {
            { ..started, message: "Campaign restarted from job 1/8 on a new layout (score reset, so hints and probes cannot be replayed; calculation and workspace kept). ${started.message}" }
        }
    }
}

## Skip forfeits the job for a life without revealing the answer, then
## retries the same job; on the last life it ends the campaign.
handle_skip : Model, List(Str) -> Model
handle_skip = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type skip on its own to forfeit this job for a life." }
    } else if model.game_status != 1 {
        finished_notice(model, "skip")
    } else if model.game_lives > 1 {
        lives = model.game_lives - 1
        { ..model,
            game_pick: 1, game_tries: tries_for_tier(model.game_tier), game_streak: 0,
            game_lives: lives, has_prev: Bool.False,
            ok: Bool.True, extra_lines: [],
            message: "Skipped job ${model.game_level.to_str()}/8 - no answer revealed, that costs a life; ${lives.to_str()} left. Retry job ${model.game_level.to_str()}/8 with ${tries_for_tier(model.game_tier).to_str()} tries; hints already bought stay bought.",
        }
    } else {
        lost = { ..model, game_tries: 0, game_streak: 0, game_lives: 0, game_status: 3, has_prev: Bool.False }
        { ..lost,
            ok: Bool.True, extra_lines: [],
            message: "Skipped job ${model.game_level.to_str()}/8 on your last life - no answer revealed. GAME OVER with ${model.game_score.to_str()} points, grade ${final_grade(lost)} (${(model.game_level - 1).to_str()}/8 jobs cleared). Type next to retry eased (new layout, 4 lives) or reset to clear.",
        }
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "NOTICE: no game running. Type play to start the 8-job challenge." }
} else {
    cleared = cleared_pending(m)
    { ..cleared,
        ok: Bool.True, extra_lines: [],
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again on the next layout (tier ${clamp_tier(cleared.game_tier).to_str()}${if cleared.game_ease != 0 { ", eased with 4 lives" } else { "" }}), or use the calculator (your calculation was kept).",
    }
}

handle_pick : Model, List(Str) -> Model
handle_pick = |model, words| {
    if model.game_status != 1 {
        finished_notice(model, "pick")
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: pick 1 to 999: pick <n>, or + / - to nudge it. Your pick is unchanged." }
    } else {
        pick = Portions.amount(Commands.arg(words, 1), 0)
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: pick 1 to 999: pick <n>. Your pick stays at ${model.game_pick.to_str()}." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type + or - on its own, or + <step> / - <step> with a step of 1 to 100. Your pick is unchanged." }
    } else {
        step = if List.len(words) == 1 { 1 } else { Portions.amount(Commands.arg(words, 1), 0) }
        if step < 1 or step > 100 {
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: step 1 to 100: + <step> or - <step>. Your pick stays at ${model.game_pick.to_str()}." }
        } else {
            pick = if up { model.game_pick + step } else if model.game_pick > step { model.game_pick - step } else { 1 }
            if pick == model.game_pick or pick > 999 {
                { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type hint on its own." }
    } else if model.game_status != 1 {
        finished_notice(model, "hint")
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint 3/3: ${job_hint(model.game_level, model.game_variant, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        { ..model,
            game_hints: hints, has_prev: Bool.False,
            ok: Bool.True, extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_variant, hints)} Each hint takes ${hint_shave(model.game_tier).to_str()} points off this job's award, stays bought through retries and skips, and cannot be undone.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        finished_notice(model, "answer")
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: answer 1 to 999: answer <n>, or pick <n> then answer. That try was not used." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: answer 1 to 999: answer <n>, or pick <n> then answer. That try was not used." }
        } else {
            settle_answer({ ..model, has_prev: Bool.False }, pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_variant)
    if pick == exact {
        award = award_now(model)
        score = model.game_score + award
        if level >= 8 {
            won = { ..model, game_pick: pick, game_score: score, game_streak: model.game_streak + 1, game_status: 2 }
            { ..won,
                ok: Bool.True, extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${final_grade(won)})! Type next for the harder tier on a new layout, or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for_tier(model.game_tier),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True, extra_lines: [],
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points, streak ${(model.game_streak + 1).to_str()}. Job ${(level + 1).to_str()}/8 next; awards grow each job.",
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
                game_tries: tries_for_tier(model.game_tier),
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True, extra_lines: [],
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8; the exact count stays hidden and hints already bought stay bought, so the retry cannot replay a revealed answer for free.",
            }
        } else {
            lost = { ..model, game_pick: pick, game_score: score, game_tries: 0, game_streak: 0, game_lives: 0, game_status: 3 }
            { ..lost,
                ok: Bool.True, extra_lines: [],
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points, grade ${final_grade(lost)} (${(level - 1).to_str()}/8 jobs cleared). Type next to retry eased (new layout, same tier, 4 lives) or reset to clear.",
            }
        }
    }
}

## State-aware Buttons row: every [label] is a command that works
## verbatim when tapped in that state (the default-controls deck sends
## the label text; canonical_command lowercases the verb). Actions that
## are invalid in the current phase are omitted, never dead: no Play or
## Next mid-job, no Answer/Hint/Skip after the campaign ends, Undo only
## when a pick change can actually be taken back, no nudge past the
## pick range, no Hint once all three are bought.
button_row : Model -> Str
button_row = |m| {
    if m.game_status == 1 {
        nudges = "${if m.game_pick < 999 { " [+]" } else { "" }}${if m.game_pick > 1 { " [-]" } else { "" }}"
        hint = if m.game_hints < 3 { " [Hint]" } else { "" }
        undo = if pick_only_prev(m) { " [Undo]" } else { "" }
        "Buttons: [Answer]${nudges}${hint}${undo} [Skip] [Quit] [Reset] [Help]"
    } else if m.game_status == 2 or m.game_status == 3 {
        "Buttons: [Next] [Quit] [Reset] [Help]"
    } else {
        "Buttons: [Play] [Example] [Reset] [Help]"
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "GOAL: clear 8/8 jobs - layout ${(m.game_variant % 3 + 1).to_str()}/3, tier ${clamp_tier(m.game_tier).to_str()}, exact total stock in cm.",
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3  Exact now: +${award_now(m).to_str()} pts",
            job_prompt(m.game_level, m.game_variant),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try on your last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - running out of tries ends the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${final_grade(m)}).",
            "Type next for the harder tier on a new layout, quit to leave, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8 (${(m.game_level - 1).to_str()}/8 jobs cleared). Final score: ${m.game_score.to_str()} (grade ${final_grade(m)}).",
            "Type next to retry eased (new layout, same tier, 4 lives), quit to leave, or reset to clear.",
        ]
    } else {
        [
            "GOAL: clear 8 frames - exact total stock in cm, no short rails. Layout ${(m.game_variant % 3 + 1).to_str()}/3, tier ${clamp_tier(m.game_tier).to_str()}${if m.game_ease != 0 { ", eased with 4 lives" } else { "" }}.",
            "Type play to start the 8-job challenge, or use the calculator.",
        ]
    }
}

## What hosts show: calculator/workspace rows stay exact while idle with
## a result showing (records stay exact); an empty idle screen shows the
## goal and buttons instead of nothing, and a campaign always shows its
## game rows plus the state-aware button row.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 and (m.art_w != Portions.invalid or !List.is_empty(m.extra_lines)) {
    lines(m)
} else if m.game_status != 0 and m.ok and !List.is_empty(m.extra_lines) {
    List.concat(m.extra_lines, [button_row(m)])
} else {
    List.append(game_lines(m), button_row(m))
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
    Campaign.valid_words(words, 999) and n(1) >= 1 and n(1) <= 8
        and n(3) <= 4 and n(4) <= 3 and n(6) <= 3 and n(7) <= 8
        and (
            (n(8) == 1 and n(3) >= 1 and n(4) >= 1 and n(7) < n(1) and n(2) <= max_score_before(n(1)))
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


expect lines(example(init(0))) == ["Long rails: 2 x 52.00 cm", "Short rails: 2 x 42.00 cm", "Mitre angle: 45 degrees", "Total stock: 188.00 cm"]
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
expect Str.contains(records(example(init(0))), "188.00")

## Oracle: built-in frame templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template poster")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot(loaded) == "frame 50.00 70.00 4.00 5.00"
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
        and r2.ok and snapshot(r2) == "frame 28.00 38.00 3.00 4.00"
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
        and List.any(lines(d1), |l| Str.contains(l, "42.00 cm"))
        and d2.ok and List.all(lines(d2), ascii_clean_line)
        and List.any(lines(d2), |l| Str.contains(l, "no mat"))
        and !d_empty.ok
}

## Challenge campaign: exact answers clear all 8 jobs and win with a
## grade; misses cost tries then lives down to a loss; hint/next/quit and
## snapshot restore work; the calculator is paused mid-job and clears the
## campaign after. Undo takes back a pick only, never an answer or hint.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 204"), 1, "answer 86"), 1, "answer 152"), 1, "answer 304"), 1, "answer 116"), 1, "answer 220"), 1, "answer 312"), 1, "answer 292")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "grade S")
        and Str.contains(view(won), "Buttons: [Next] [Quit] [Reset] [Help]")
        and !Str.contains(view(won), "[Answer]")
        and update(won, 1, "next").game_status == 1
        and update(won, 1, "next").game_variant == 1
        and update(won, 1, "next").game_tier == 2
        and update(won, 1, "next").game_tries == 2
        and update(won, 1, "next").game_lives == 3
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and !m4.ok and m4.game_hints == 1 and m4.game_tries == 2
        and Str.contains(view(m1), "Buttons: [Answer] [+] [Hint] [Skip] [Quit] [Reset] [Help]") and Str.contains(view(m1), "GOAL:")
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
        and Str.contains(view(lost), "grade F")
        and Str.contains(view(lost), "Buttons: [Next] [Quit] [Reset] [Help]")
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0
        and again.game_variant == 1 and again.game_tier == 1 and again.game_lives == 4
        and Str.contains(snapshot(again), "frame 28.00 38.00 3.00 4.00 variant1")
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
        and !update(m1, 1, "Next").ok and update(m1, 1, "Next").game_status == 1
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
        and m3.game_status == 1 and m3.game_level == 1 and m3.game_score == 0 and m3.game_variant == 1
        and Str.contains(snapshot(m3), "frame 28.00 38.00 3.00 4.00 variant1")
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
        and restore("game 1 0 5 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 3 3 1 0 7 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 2 125 3 3 1 0 2 1 0 0 0 0 1 0 0 0 0") == init(0)
}

## Seed layouts: seed 0 is the legacy set, seeds 1/2 deal different jobs
## (job 4 on layout 1 is the corrected 304), the layout rides the
## snapshot suffix, and legacy snapshots restore on layout 1.
expect {
    a1 = update(init(1), 1, "play")
    a2 = update(a1, 1, "answer 160")
    b1 = update(init(2), 1, "play")
    b2 = update(b1, 1, "answer 184")
    a1.game_variant == 1 and a2.game_level == 2 and b1.game_variant == 2 and b2.game_level == 2
        and job_answer(4, 0) == 304 and job_answer(1, 0) == 204
        and snapshot(update(init(1), 1, "frame 10 10 2 0")) == "frame 10.00 10.00 2.00 0.00 variant1"
        and restore(snapshot(a2)).game_variant == 1
        and snapshot(restore(snapshot(a2))) == snapshot(a2)
        and restore("variant2").game_variant == 2
        and restore("frame 28.00 38.00 3.00 4.00 tier2 ease1").game_tier == 2
        and restore("frame 28.00 38.00 3.00 4.00 tier2 ease1").game_ease == 1
}

## Button-only path: idle offers Play/Example/Reset/Help, playing omits
## Play/Next/Undo until a pick change exists, and tapping Answer alone
## (pick 1) burns tries and lives to a grade-F loss, then Next eases.
expect {
    idle = init(0)
    m1 = update(idle, 1, "Play")
    m2 = update(m1, 1, "+")
    lost = update(update(update(update(update(update(update(update(update(m1, 1, "Answer"), 1, "Answer"), 1, "Answer"), 1, "Answer"), 1, "Answer"), 1, "Answer"), 1, "Answer"), 1, "Answer"), 1, "Answer")
    Str.contains(view(idle), "GOAL:") and Str.contains(view(idle), "Buttons: [Play] [Example] [Reset] [Help]")
        and !Str.contains(view(m1), "[Play]") and !Str.contains(view(m1), "[Next]") and !Str.contains(view(m1), "[Undo]")
        and Str.contains(view(m2), "[Undo]") and update(m2, 1, "Undo").game_pick == 1
        and lost.game_status == 3 and Str.contains(view(lost), "grade F")
        and update(lost, 1, "Next").game_lives == 4
        and update(lost, 1, "Next").game_variant == 1
}

## No hint/answer farming: hints stay bought through a life-loss retry
## and a skip, the retry never reveals the exact count, and quit or
## restart after buying hints advances the layout instead of replaying.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "hint")
    m2 = update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m3 = update(m1, 1, "skip")
    m2.game_lives == 2 and m2.game_hints == 1 and !Str.contains(m2.message, "204")
        and m3.game_lives == 2 and m3.game_hints == 1
        and update(m1, 1, "quit").game_variant == 1
        and update(update(m1, 1, "quit"), 1, "play").game_variant == 1
        and update(m1, 1, "restart").game_variant == 1
        and update(m1, 1, "reset").game_variant == 1
}

## Junk and extra arguments are loud and change nothing: unknown verbs,
## stray words and bad numbers keep the exact snapshot, mid-job or idle.
expect {
    m1 = update(init(0), 1, "play")
    junk = update(m1, 1, "frobnicate 204")
    idle = example(init(0))
    !junk.ok and Str.contains(junk.message, "NOTICE:") and snapshot(junk) == snapshot(m1)
        and !update(m1, 1, "answer 204 extra").ok and snapshot(update(m1, 1, "answer 204 extra")) == snapshot(m1)
        and !update(m1, 1, "hint please").ok and snapshot(update(m1, 1, "hint please")) == snapshot(m1)
        and !update(m1, 1, "-5").ok and update(m1, 1, "-5").game_tries == 3
        and !update(idle, 1, "frobnicate").ok and Str.contains(update(idle, 1, "frobnicate").message, "ERROR:")
        and snapshot(update(idle, 1, "frobnicate")) == snapshot(idle)
        and snapshot(update(idle, 1, "frame 1 2 3 4 5")) == snapshot(idle)
}

## Grades S-F are all reachable by score, a late loss grades D, and the
## calculator/example/help/templates never leak a job: the sample frame
## matches no job in any layout.
expect {
    grade_for(1980) == "S" and grade_for(1500) == "A" and grade_for(1200) == "B"
        and grade_for(900) == "C" and grade_for(600) == "D" and grade_for(599) == "F"
        and !Str.contains(help, "30 40")
        and snapshot(example(init(0))) == "frame 28.00 38.00 3.00 4.00"
        and List.all(templates, |t| t.command != "frame 30 40 3 5" and t.command != "frame 50 70 3 5")
        and job_answer(1, 1) != 188 and job_answer(1, 2) != 188
}
