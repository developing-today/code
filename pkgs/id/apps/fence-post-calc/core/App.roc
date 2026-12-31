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
    game_variant : U64,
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
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", button_actions(model))

## One source for the Panel actions and the textual Buttons row, so every
## [label] is a verbatim command that is live in the current state: dead
## actions (answer while idle, play/next/reset mid-job, hint when spent,
## undo with no pick to take back) are omitted, never shown broken.
ButtonAction : { id : Str, action : Str, label : Str }

btn : Str, Str -> ButtonAction
btn = |id, label| { id, action: label, label }

button_actions : Model -> List(ButtonAction)
button_actions = |m| if m.game_status == 1 {
    plus_btns = if m.game_pick < 99 { [btn("plus5", "++"), btn("plus", "+")] } else { [] }
    minus_btns = if m.game_pick > 1 { [btn("minus", "-"), btn("minus5", "--")] } else { [] }
    hint_btn = if m.game_hints < hint_cap(m) { [btn("hint", "hint")] } else { [] }
    undo_btn = if can_undo_pick(m) { [btn("undo", "undo")] } else { [] }
    List.concat(
        List.concat([btn("answer", "answer")], List.concat(plus_btns, minus_btns)),
        List.concat(hint_btn, List.concat(undo_btn, [btn("score", "score"), btn("quit", "quit"), btn("help", "help")])),
    )
} else if m.game_status == 2 or m.game_status == 3 {
    [btn("next", "next"), btn("score", "score"), btn("quit", "quit"), btn("reset", "reset"), btn("help", "help")]
} else {
    [btn("play", "play"), btn("score", "score"), btn("reset", "reset"), btn("help", "help")]
}

button_row : Model -> Str
button_row = |m| "Buttons: ${Str.join_with(List.map(button_actions(m), |a| "[${a.label}]"), " ")}"

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

title = "Fence Post & Railing Spacing Calculator"
app_id = "fence-post-calc"
help = "Goal: clear 8 fence jobs with exact counts. Play with play (answer <n>, ++ / + / - / -- set the pick, hint, undo pick, score, next, quit), or use the calculator: posts 14 2.4 for a fence run, balusters 1800 90 for a railing in millimetres. The Buttons row always shows only commands that work right now."
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "privacy", command: "posts 17 2.4", label: "17 m privacy fence, 2.4 m max bay" },
    { name: "garden", command: "posts 11 1.8 1.0", label: "11 m garden fence with 1.0 m gate" },
    { name: "picket", command: "posts 9.6 1.6 0.9", label: "9.6 m picket run with 0.9 m gate" },
    { name: "deck-rail", command: "balusters 1900 90", label: "1900 mm deck rail, 90 mm balusters" },
    { name: "porch-rail", command: "balusters 1450 38", label: "1450 mm porch rail, 38 mm balusters" },
    { name: "stair-rail", command: "balusters 2300 45", label: "2300 mm stair rail, 45 mm balusters" },
]

init : U64 -> Model
init = |seed| {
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
    game_variant: seed % 3,
}

## game_variant packs layout (seed % 3) and difficulty tier:
## variant = tier * 3 + layout, tier 0..2. Legacy seeds/snapshots carry
## variant 0..2, which is exactly tier 0 on the original layouts.
layout_of : U64 -> U64
layout_of = |variant| (variant % 9) % 3

tier_of : U64 -> U64
tier_of = |variant| (variant % 9) / 3

encode_variant : U64, U64 -> U64
encode_variant = |tier, layout_idx| (if tier > 2 { 2 } else { tier }) * 3 + layout_idx % 3

## The variant after a campaign ends or is forfeited: the layout always
## advances so revealed jobs never replay for free; a win escalates the
## tier (bigger jobs, fewer hints), a loss eases it, quit/reset keep it.
next_variant_after : Model -> U64
next_variant_after = |m| {
    tier = tier_of(m.game_variant)
    next_tier = if m.game_status == 2 {
        if tier >= 2 { 2 } else { tier + 1 }
    } else if m.game_status == 3 {
        if tier == 0 { 0 } else { tier - 1 }
    } else {
        tier
    }
    encode_variant(next_tier, layout_of(m.game_variant) + 1)
}

init_variant : U64 -> Model
init_variant = |variant| { ..init(variant % 3), game_variant: variant % 9 }

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    canonical = canonical_command(raw)
    if canonical == "reset" {
        reset_model(model)
    } else if canonical == "help" or canonical == "?" {
        { ..model, ok: Bool.True, extra_lines: [], message: "${help} ${workspace_help} ${button_row(model)}" }
    } else {
        Commands.dispatch_rows(model, canonical, 400, "Use posts for a fence run or balusters for a railing. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })
    }
}

## The kit matches verbs exactly, so canonicalise the command verb (and a
## known subcommand) to lowercase: button labels, capitals, and shouting
## all drive the same commands. Preset names keep their case. Over-long,
## multi-line, and control-bearing input passes through untouched so the
## kit still refuses it exactly as before.
canonical_command : Str -> Str
canonical_command = |raw| {
    if Str.count_utf8_bytes(raw) > 400 or Str.contains(raw, "\n") or Str.contains(raw, "\r") {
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

## Reset clears the calculation and any campaign but keeps the workspace.
## Resetting mid-campaign or after a finish advances the layout, so hints
## and answers already revealed cannot be replayed for free.
reset_model : Model -> Model
reset_model = |model| {
    variant = if model.game_status != 0 { next_variant_after(model) } else { model.game_variant % 9 }
    base = { ..init_variant(variant), workspace: model.workspace }
    note = if model.game_status != 0 {
        "Reset: campaign and calculation cleared (next play is layout ${(layout_of(variant) + 1).to_str()}/3, tier ${(tier_of(variant) + 1).to_str()}/3 - revealed jobs do not replay); workspace presets and history kept."
    } else {
        "Reset: calculation cleared; workspace presets and history kept."
    }
    { ..base, message: "${note} ${button_row(base)}" }
}

example : Model -> Model
example = |model| if model.game_status == 1 {
    paused(model)
} else {
    base = if model.game_status == 2 or model.game_status == 3 {
        { ..Campaign.cleared(model), game_variant: next_variant_after(model) }
    } else {
        Campaign.cleared(model)
    }
    apply(base, ["posts", "14", "2.4"])
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, extra_lines: [], message: "Paused during job ${model.game_level.to_str()}/8: answer <n>, ++ / + / - / --, hint, undo (pick only), score, or quit first. Calculator and workspace reopen after quit, win, or loss." }

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "templates" => if model.game_status == 1 { paused(model) } else { handle_templates(model, words) }
    "template" => if model.game_status == 1 { paused(model) } else { handle_template(model, words) }
    "preset" => if model.game_status == 1 { paused(model) } else { handle_preset(model, words) }
    "presets" => if model.game_status == 1 { paused(model) } else { handle_presets(model, words) }
    "history" => if model.game_status == 1 { paused(model) } else { handle_history(model, words) }
    "pin" => if model.game_status == 1 { paused(model) } else { handle_pin(model, words) }
    "compare" => if model.game_status == 1 { paused(model) } else { handle_compare(model, words) }
    "undo" => handle_game_or_workspace_undo(model, words)
    "redo" => if model.game_status == 1 { paused(model) } else { handle_redo(model, words) }
    "diagram" => if model.game_status == 1 { paused(model) } else { handle_diagram(model, words) }
    "ascii" => if model.game_status == 1 { paused(model) } else { handle_diagram(model, words) }
    "export" => if model.game_status == 1 { paused(model) } else { handle_export(model, words) }
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => handle_answer(model, enter_words(words))
    "go" => handle_answer(model, enter_words(words))
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "++" => adjust_pick(model, Bool.True, 5, words)
    "+" => adjust_pick(model, Bool.True, 1, words)
    "up" => adjust_pick(model, Bool.True, 1, words)
    "right" => adjust_pick(model, Bool.True, 1, words)
    "more" => adjust_pick(model, Bool.True, 1, words)
    "w" => adjust_pick(model, Bool.True, 1, words)
    "d" => adjust_pick(model, Bool.True, 1, words)
    "--" => adjust_pick(model, Bool.False, 5, words)
    "-" => adjust_pick(model, Bool.False, 1, words)
    "down" => adjust_pick(model, Bool.False, 1, words)
    "left" => adjust_pick(model, Bool.False, 1, words)
    "less" => adjust_pick(model, Bool.False, 1, words)
    "s" => adjust_pick(model, Bool.False, 1, words)
    "a" => adjust_pick(model, Bool.False, 1, words)
    "score" => handle_score(model, words)
    "quit" => quit_game(model, words)
    "stop" => quit_game(model, words)
    "reset" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type reset on its own to clear the calculation and campaign (workspace is kept). Nothing changed." }
    "help" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type help on its own. Nothing changed. ${help}" }
    "example" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type example on its own to load the sample fence. Nothing changed." }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) != Portions.invalid {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}

enter_words : List(Str) -> List(Str)
enter_words = |words| if List.len(words) == 2 {
    ["answer", Commands.arg(words, 1)]
} else if List.len(words) == 1 {
    ["answer"]
} else {
    words
}

handle_score : Model, List(Str) -> Model
handle_score = |model, words| if List.len(words) != 1 {
    { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: use score with no arguments. Nothing changed." }
} else {
    { ..model, ok: Bool.True, extra_lines: [], message: Campaign.score_text(model) }
}

handle_game_or_workspace_undo : Model, List(Str) -> Model
handle_game_or_workspace_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: use undo with no arguments. Nothing changed." }
    } else if model.game_status != 0 {
        game_undo(model)
    } else {
        handle_undo(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        paused(model)
    } else if Commands.arg(words, 0) == "posts" or Commands.arg(words, 0) == "Posts" {
        apply_posts(model, words)
    } else if Commands.arg(words, 0) == "balusters" or Commands.arg(words, 0) == "Balusters" {
        apply_balusters(model, words)
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Unknown command. Try play, posts 14 2.4, or balusters 1800 90. ${help}" }
    }
}

parse_calc_words : List(Str) -> Try(Calc, Str)
parse_calc_words = |words| {
    raw_verb = Commands.arg(words, 0)
    verb = if raw_verb == "Posts" { "posts" } else if raw_verb == "Balusters" { "balusters" } else { raw_verb }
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
        } else if run > 100000 or max_spacing > 100000 {
            Err("Keep the run and maximum spacing at or under 1000 metres.")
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
        } else if width > 1000000 {
            Err("Keep the railing width at or under 1000000 millimetres.")
        } else if baluster == Portions.invalid or baluster < 1 or baluster >= width {
            Err("Enter a baluster width above 0 and below the railing width, whole millimetres only.")
        } else {
            Ok(Balusters({ width, baluster }))
        }
    } else {
        Err("Try posts 14 2.4 or balusters 1800 90.")
    }
}

## Using the calculator after a win/loss consumes that campaign: the
## layout advances (and the tier escalates/eases) exactly as next would,
## so a memorised job set cannot be replayed via the calculator.
consumed_variant : Model -> U64
consumed_variant = |model| if model.game_status == 2 or model.game_status == 3 {
    next_variant_after(model)
} else {
    model.game_variant % 9
}

## Lengths are centimetres (Portions with two places): 12 m is 1200 and a
## 1.8 m maximum spacing is 180. Bays are the ceiling of run / spacing, so
## the even spacing never exceeds the maximum.
apply_posts : Model, List(Str) -> Model
apply_posts = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..Campaign.cleared(model), calc, game_variant: consumed_variant(model), ok: Bool.True, extra_lines: [], message: "Spacing computed." }
        commit_calc(model, next)
    }
}

apply_balusters : Model, List(Str) -> Model
apply_balusters = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..Campaign.cleared(model), calc, game_variant: consumed_variant(model), ok: Bool.True, extra_lines: [], message: "Balusters computed." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next.calc)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

## Workspace entries restore the calculator setup only, never a campaign:
## a preset/history snapshot saved after a finish cannot resurrect that
## campaign (or re-spend its ease/escalation), and the current layout/tier
## is kept - or advanced when this load consumes a finished campaign.
apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    parts = Campaign.split(workspace.active.input)
    split = split_variant(parts.base)
    variant = consumed_variant(model)
    if split.base == "" {
        { ..init_variant(variant), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_calc_words(Str.split_on(split.base, " ")) {
            Ok(calc) => { ..Campaign.cleared(model), calc, game_variant: variant, workspace, ok: Bool.True, extra_lines: [], message: msg }
            Err(_) => { ..init_variant(variant), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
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
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot(model), summary_text(model.calc), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin_history(model, words, snapshot(model), |current| active_entry(model, current, summary_text(model.calc)))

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
compare_delta_lines = |raw_a, raw_b| {
    input_a = split_variant(raw_a).base
    input_b = split_variant(raw_b).base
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

calc_base : Model -> Str
calc_base = |model| match model.calc {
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

## Layout/tier variant rides as a base suffix when nonzero, so the seed
## choice and difficulty survive restore; variant-0 and legacy snapshots
## (no suffix, or variant1/variant2 from before tiers) restore unchanged
## on tier 0. Additive: variant3..variant8 encode tiers 1-2.
snapshot_base : Model -> Str
snapshot_base = |model| {
    base = calc_base(model)
    variant = model.game_variant % 9
    if variant == 0 {
        base
    } else if base == "" {
        "variant${variant.to_str()}"
    } else {
        "${base} variant${variant.to_str()}"
    }
}

split_variant : Str -> { base : Str, variant : U64 }
split_variant = |text| {
    words = Str.split_on(text, " ")
    variant = if List.any(words, |w| w == "variant8") {
        8
    } else if List.any(words, |w| w == "variant7") {
        7
    } else if List.any(words, |w| w == "variant6") {
        6
    } else if List.any(words, |w| w == "variant5") {
        5
    } else if List.any(words, |w| w == "variant4") {
        4
    } else if List.any(words, |w| w == "variant3") {
        3
    } else if List.any(words, |w| w == "variant2") {
        2
    } else if List.any(words, |w| w == "variant1") {
        1
    } else {
        0
    }
    kept = List.keep_if(words, |w| List.all(["variant1", "variant2", "variant3", "variant4", "variant5", "variant6", "variant7", "variant8"], |v| w != v))
    { base: Str.join_with(kept, " "), variant }
}

restore_base : Str -> Model
restore_base = |text| {
    split = split_variant(text)
    if Str.starts_with(split.base, "posts ") or Str.starts_with(split.base, "balusters ") {
        restored = update(init_variant(split.variant), 1, split.base)
        if restored.ok and restored.calc != Empty {
            { ..restored, game_variant: split.variant }
        } else {
            init(0)
        }
    } else if split.base == "" {
        init_variant(split.variant)
    } else {
        init(0)
    }
}

metres_str : U64 -> Str
metres_str = |cm| {
    if cm % 100 == 0 {
        (cm / 100).to_str()
    } else if cm % 10 == 0 {
        "${(cm / 100).to_str()}.${((cm % 100) / 10).to_str()}"
    } else {
        decimal2(cm)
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
## Eight escalating jobs in three seed layouts and three tiers, exact
## answers only: too low falls short, too high overshoots. Three tries per job, three lives
## per campaign, hints shave the award and stay bought, undo only takes
## back a pick (revealed information is never refunded), and losing a
## life does not reveal the exact count. Status: 0 idle, 1 playing,
## 2 won, 3 lost. Calculator and workspace are paused mid-job (quit
## first) so a stale result, diagram, history, or preset can never answer
## or save-scum a job; using the calculator after a win/loss clears the
## campaign. Declared Buttons are verbatim commands, identical in the
## button row, Panel actions, text box, and terminal.

JobSpec : { prompt : Str, answer : U64, unit : Str, hint_a : Str, hint_b : Str, hint_c : Str }

posts_spec : U64, U64, U64, U64, U64 -> JobSpec
posts_spec = |level, base_run, spacing, gate, tier| {
    run = base_run + tier * 300
    m = posts_metrics(run, spacing, gate)
    gate_text = if gate > 0 { ", with a ${metres_str(gate)} m gate" } else { "" }
    {
        prompt: "Job ${level.to_str()}: posts on a ${metres_str(run)} m run, max spacing ${metres_str(spacing)} m${gate_text}. How many posts?",
        answer: m.posts,
        unit: "posts",
        hint_a: if gate > 0 {
            "Deduct the gate first, then bays = ceiling(effective run / max spacing)."
        } else {
            "Bays = ceiling(run / max spacing); posts = bays + 1."
        },
        hint_b: "That rounds up to ${m.bays.to_str()} bays.",
        hint_c: "Add the end post: bays + 1.",
    }
}

balusters_spec : U64, U64, U64, U64 -> JobSpec
balusters_spec = |level, base_width, baluster, tier| {
    width = base_width + tier * 400
    m = baluster_metrics(width, baluster)
    {
        prompt: "Job ${level.to_str()}: balusters in a ${width.to_str()} mm rail, ${baluster.to_str()} mm wide. How many balusters?",
        answer: m.count,
        unit: "balusters",
        hint_a: "Gaps at both ends count, each at most 100 mm.",
        hint_b: "Smallest n with n >= (${width.to_str()} - 100) / (${baluster.to_str()} + 100).",
        hint_c: "Round that quotient up; do not add an end baluster.",
    }
}

## Three seed layouts (layout = seed % 3) at three difficulty tiers;
## layout 0 tier 0 is the original job set, so legacy snapshots and seed-0
## hosts replay identically. Higher tiers lengthen every run/rail (bigger
## counts) and cut the hint allowance. Restart after a win or loss
## advances the layout, so replay is never identical.
job_spec : U64, U64 -> JobSpec
job_spec = |level, variant| {
    v = layout_of(variant)
    tier = tier_of(variant)
    if level == 1 {
        if v == 1 { posts_spec(1, 1500, 180, 0, tier) } else if v == 2 { posts_spec(1, 900, 160, 0, tier) } else { posts_spec(1, 1200, 180, 0, tier) }
    } else if level == 2 {
        if v == 1 { posts_spec(2, 900, 150, 0, tier) } else if v == 2 { posts_spec(2, 1400, 200, 0, tier) } else { posts_spec(2, 1000, 200, 0, tier) }
    } else if level == 3 {
        if v == 1 { balusters_spec(3, 1800, 60, tier) } else if v == 2 { balusters_spec(3, 2200, 38, tier) } else { balusters_spec(3, 2000, 90, tier) }
    } else if level == 4 {
        if v == 1 { posts_spec(4, 2000, 240, 0, tier) } else if v == 2 { posts_spec(4, 1600, 180, 0, tier) } else { posts_spec(4, 1800, 240, 0, tier) }
    } else if level == 5 {
        if v == 1 { posts_spec(5, 1500, 200, 100, tier) } else if v == 2 { posts_spec(5, 1000, 130, 90, tier) } else { posts_spec(5, 1200, 180, 120, tier) }
    } else if level == 6 {
        if v == 1 { balusters_spec(6, 1600, 45, tier) } else if v == 2 { balusters_spec(6, 1400, 90, tier) } else { balusters_spec(6, 1500, 38, tier) }
    } else if level == 7 {
        if v == 1 { posts_spec(7, 2400, 240, 0, tier) } else if v == 2 { posts_spec(7, 3000, 250, 0, tier) } else { posts_spec(7, 2500, 250, 0, tier) }
    } else if level == 8 {
        if v == 1 { balusters_spec(8, 2600, 60, tier) } else if v == 2 { balusters_spec(8, 3000, 38, tier) } else { balusters_spec(8, 2400, 45, tier) }
    } else {
        { prompt: "", answer: 0, unit: "", hint_a: "", hint_b: "", hint_c: "" }
    }
}

spec_of : Model -> JobSpec
spec_of = |m| job_spec(m.game_level, m.game_variant)

## S demands a near-clean clear: three hints on job 1 zero its
## 125-point award (the 140 deduction is floored at the award), capping
## an otherwise perfect clear at 1855, so S starts at 1860. Buying
## every hint on every tier-0 job caps the score at 875 (grade C), and
## an early loss grades F.
grade : U64 -> Str
grade = |score| if score >= 1860 {
    "S"
} else if score >= 1400 {
    "A"
} else if score >= 900 {
    "B"
} else if score >= 500 {
    "C"
} else if score >= 200 {
    "D"
} else {
    "F"
}

## Hints per job shrink as the tier rises: 3 / 2 / 1.
hint_cap : Model -> U64
hint_cap = |m| 3 - tier_of(m.game_variant)

## Cumulative award deduction for hints bought on one job: the stages
## cost 20, then 40, then 80 - the last hint nearly gives the count away,
## so it is priced like it.
hint_cost : U64 -> U64
hint_cost = |hints| if hints >= 3 {
    140
} else if hints == 2 {
    60
} else if hints == 1 {
    20
} else {
    0
}

## Undo only takes back a pick adjustment. A hint, miss, or correct answer
## reveals information, so refunding it would make hints and probing free.
can_undo_pick : Model -> Bool
can_undo_pick = |m| m.has_prev
    and m.game_status == 1
    and m.prev_status == 1
    and m.prev_pick != m.game_pick
    and m.prev_level == m.game_level
    and m.prev_score == m.game_score
    and m.prev_lives == m.game_lives
    and m.prev_tries == m.game_tries
    and m.prev_hints == m.game_hints
    and m.prev_streak == m.game_streak

game_undo : Model -> Model
game_undo = |m| {
    if can_undo_pick(m) {
        back = Campaign.undone(m)
        { ..back, ok: Bool.True, extra_lines: [], message: "Pick back to ${back.game_pick.to_str()}. ${Campaign.score_text(back)}" }
    } else if m.game_status == 1 {
        { ..m, ok: Bool.False, extra_lines: [], message: "Nothing to undo: undo only reverses a + / - pick. Hints and answers reveal information, so they cannot be refunded." }
    } else {
        { ..m, ok: Bool.False, extra_lines: [], message: "The campaign is over; undo cannot resurrect it. Type next for a new layout, quit to leave, or reset to clear." }
    }
}

start_campaign : Model -> Model
start_campaign = |m| {
    variant = if m.game_status == 2 or m.game_status == 3 {
        next_variant_after(m)
    } else {
        m.game_variant % 9
    }
    started = Campaign.started(m)
    tier_note = if tier_of(variant) == 0 {
        "standard jobs, 3 hints per job"
    } else if tier_of(variant) == 1 {
        "longer runs, only 2 hints per job"
    } else {
        "the longest runs, only 1 hint per job"
    }
    { ..started,
        game_variant: variant,
        ok: Bool.True, extra_lines: [],
        message: "Layout ${(layout_of(variant) + 1).to_str()}/3, tier ${(tier_of(variant) + 1).to_str()}/3 (${tier_note}), job 1/8: exact count scores, a miss costs 10 points and a try, hints cut the award. ++ / + / - / -- sets your pick, answer commits it (or answer <n>).",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type play or next on its own to start a campaign. Nothing changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit (quit forfeits to a new layout). Next restarts after a win or loss. Nothing changed." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    { ..m, ok: Bool.False, extra_lines: [], message: "ERROR: use quit with no arguments. Nothing changed." }
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
} else {
    variant = next_variant_after(m)
    cleared = Campaign.cleared(m)
    { ..cleared,
        game_variant: variant,
        ok: Bool.True, extra_lines: [],
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()} (grade ${grade(m.game_score)}). Revealed jobs do not replay: next play is layout ${(layout_of(variant) + 1).to_str()}/3, tier ${(tier_of(variant) + 1).to_str()}/3. Or use the calculator.",
    }
}

adjust_pick : Model, Bool, U64, List(Str) -> Model
adjust_pick = |model, up, step, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: use ++, +, -, or -- on its own to set your pick. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first, then ++ / + / - / -- sets your pick." }
    } else {
        pick = if up {
            if model.game_pick + step >= 99 { 99 } else { model.game_pick + step }
        } else if model.game_pick > step {
            model.game_pick - step
        } else {
            1
        }
        if pick == model.game_pick {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type hint on its own. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= hint_cap(model) {
        { ..model, ok: Bool.False, extra_lines: [], message: "No hints left on this job (${hint_cap(model).to_str()}/${hint_cap(model).to_str()} already bought). Answer, adjust the pick, or quit." }
    } else {
        hints = model.game_hints + 1
        spec = spec_of(model)
        text = if hints == 1 { spec.hint_a } else if hints == 2 { spec.hint_b } else { spec.hint_c }
        stage_cost = hint_cost(hints) - hint_cost(model.game_hints)
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True, extra_lines: [],
            message: "Hint ${hints.to_str()}/${hint_cap(model).to_str()}: ${text} This hint takes ${stage_cost.to_str()} points off this job's award (${hint_cost(hints).to_str()} total) and stays bought even if a life is lost.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: answer 1 to 99: answer <n>, or ++ / + / - / -- then answer. Nothing changed." }
    } else if model.game_level < 1 or model.game_level > 8 or model.game_tries == 0 or model.game_lives == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "That campaign state is inconsistent, so no try was used. Quit or reset to start clean." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: answer 1 to 99: answer <n>, or ++ / + / - / -- then answer. That try was not used." }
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
        gross = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak
        deduction = hint_cost(model.game_hints)
        award = if gross > deduction { gross - deduction } else { 0 }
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
                message: "Exact - ${exact.to_str()} ${spec.unit}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points, grade ${grade(score)}! Type next to escalate (new layout, longer jobs, fewer hints), quit to leave, or reset to clear.",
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
                ok: Bool.True, extra_lines: [],
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8.${danger} Adjust with + / - or answer a new count.",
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
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8; hints already bought stay bought and the exact count stays hidden.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${spec.unit}. GAME OVER on job ${level.to_str()}/8 with ${score.to_str()} points, grade ${grade(score)}. Type next to retry easier on a new layout, or reset to clear.",
            }
        }
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        spec = spec_of(m)
        head = [
            "GOAL: clear all 8 jobs. Job ${m.game_level.to_str()}/8  Layout: ${(layout_of(m.game_variant) + 1).to_str()}/3  Tier: ${(tier_of(m.game_variant) + 1).to_str()}/3  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/${hint_cap(m).to_str()}",
            spec.prompt,
            "Pick: ${m.game_pick.to_str()} ${spec.unit}. Answer the exact count!",
        ]
        with_try = if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else {
            head
        }
        if m.game_lives == 1 {
            List.append(with_try, "DANGER: last life - three misses end the campaign.")
        } else {
            with_try
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}. Grade: ${grade(m.game_score)}.",
            "Type next to escalate (new layout, longer jobs, fewer hints), quit to leave, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}. Grade: ${grade(m.game_score)}.",
            "Type next to retry easier on a new layout, quit to leave, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 fence jobs - exact posts and balusters, no gaps over the limit. Three tries per job, three lives, hints cut the award.",
            "Type play to start the 8-job challenge, or use the calculator.",
        ]
    }
}

## The state-aware Buttons row always shows, under calculator rows,
## workspace lists, and game lines alike.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 and (m.calc != Empty or !List.is_empty(m.extra_lines)) {
    List.append(lines(m), button_row(m))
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

## Tampered snapshots cannot mint score or invent states: fields must be
## mutually consistent and the score reachable at that job. Field checks
## run on the kit-parsed record, so word order stays the kit's business.
## A miss penalty floors the score at 0, so a zero score is reachable
## even when the penalties spent on the current job exceed the highest
## score earnable before it (a first-job miss is the plain case).
game_valid : List(Str) -> Bool
game_valid = |words| if Campaign.valid_words(words, 99) {
    r = Campaign.from_words(init(0), words)
    r.game_status <= 3
        and r.game_level <= 8
        and r.game_lives <= 3
        and r.game_tries <= 3
        and r.game_hints <= 3
        and r.game_streak <= 8
        and r.game_pick >= 1
        and r.game_pick <= 99
        and r.game_score <= 1980
        and (r.game_status != 0 or (r.game_level == 0 and r.game_score == 0 and r.game_lives == 3 and r.game_tries == 3 and r.game_pick == 1 and r.game_hints == 0 and r.game_streak == 0))
        and (r.game_status != 1 or (r.game_level >= 1 and r.game_lives >= 1 and r.game_tries >= 1 and r.game_streak < r.game_level and (r.game_score == 0 or r.game_score + 10 * (3 - r.game_tries) <= max_score_before(r.game_level))))
        and (r.game_status != 2 or (r.game_level == 8 and r.game_lives >= 1 and r.game_tries >= 1 and r.game_streak >= 1 and r.game_score <= 1610 + 250 + 25 * (r.game_tries - 1) + 10 * (r.game_streak - 1) - hint_cost(r.game_hints)))
        and (r.game_status != 3 or (r.game_level >= 1 and r.game_lives == 0 and r.game_tries == 0 and r.game_streak == 0 and r.game_score <= (if max_score_before(r.game_level) >= 90 { max_score_before(r.game_level) - 90 } else { 0 })))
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


expect lines(example(init(0))) == ["Posts: 7", "Bays: 6", "Even spacing: 2.333 m"]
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
expect snapshot(restore("posts 12 1.8")) == "posts 12.00 1.80"
expect snapshot(restore("posts 12 1.8 0")) == "posts 12.00 1.80"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "balusters 2000 90"))) == update(init(0), 1, "balusters 2000 90")
expect restore("garbage") == init(0)
expect restore("posts 0 1.8") == init(0)
expect restore("posts 12 1.8 12") == init(0)
expect restore("balusters 90 90") == init(0)
expect Str.contains(records(update(init(0), 1, "balusters 2000 90")), "Balusters: 10")
expect Str.contains(view(example(init(0))), "Fence Post & Railing Spacing Calculator")

## Oracle: built-in carpentry templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template garden")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot(loaded) == "posts 11.00 1.80 1.00"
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
    m2.ok and m5.ok and snapshot(m5) == "posts 10.00 2.00"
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
    u1.ok and snapshot(u1) == "posts 10.00 2.00"
        and u2.ok and snapshot(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "posts 10.00 2.00"
        and r2.ok and snapshot(r2) == "balusters 2000 90"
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
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and !m4.ok and m4.game_hints == 1 and m4.game_tries == 2
        and Str.contains(view(m1), "Buttons: [answer] [++] [+] [hint] [score] [quit] [help]")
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

## Lose path to completion: nine misses burn three lives; grade and next
## (new layout) follow, and undo cannot resurrect the campaign.
expect {
    lost = update(update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    again = update(lost, 1, "next")
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "Grade:")
        and !update(lost, 1, "undo").ok
        and again.game_status == 1 and again.game_variant == 1 and again.game_level == 1
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Win path carries a grade and next escalates: layout advances and the
## tier rises (variant 4 = tier 1, layout 1), so job 1 is a longer run
## (18 m at 1.8 m spacing = 11 posts) with only 2 hints.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 6"), 1, "answer 10"), 1, "answer 9"), 1, "answer 7"), 1, "answer 11"), 1, "answer 11"), 1, "answer 16")
    again = update(won, 1, "next")
    won.game_score == 1980 and Str.contains(view(won), "Grade: S")
        and again.game_variant == 4
        and update(again, 1, "answer 11").game_level == 2
        and update(update(update(again, 1, "hint"), 1, "hint"), 1, "hint").ok == Bool.False
}

## Seed layouts: seed 1 starts on layout 2, its snapshot marker restores
## the same layout mid-campaign, and idle snapshots stay legacy-shaped.
expect {
    m1 = update(init(1), 1, "play")
    m2 = update(m1, 1, "answer 10")
    restored = restore(snapshot(m2))
    m1.game_variant == 1 and m2.game_level == 2
        and restored.game_variant == 1 and restored.game_level == 2
        and snapshot(update(init(1), 1, "posts 10 2")) == "posts 10.00 2.00 variant1"
        and restore(snapshot(update(init(1), 1, "posts 10 2"))).game_variant == 1
        and snapshot(restore("posts 12 1.8")) == "posts 12.00 1.80"
}

## Undo refunds nothing revealed: pick undo works, miss/hint undo refuse.
## Hints stay bought across a lost life and the exact count stays hidden.
expect {
    m1 = update(init(0), 1, "play")
    picked = update(update(m1, 1, "+"), 1, "+")
    unpicked = update(picked, 1, "undo")
    missed = update(m1, 1, "answer 1")
    hinted = update(m1, 1, "hint")
    drained = update(update(update(hinted, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    picked.game_pick == 3 and unpicked.ok and unpicked.game_pick == 2
        and !update(missed, 1, "undo").ok
        and update(missed, 1, "undo").game_tries == 2
        and !update(hinted, 1, "undo").ok
        and drained.game_lives == 2 and drained.game_hints == 1
        and !Str.contains(drained.message, "exact answer was")
}

## Mid-job pause: calculator, diagram, history, presets, templates, and
## example cannot leak or save-scum; quit reopens the preserved setup.
expect {
    setup = update(init(0), 1, "posts 14 2.4")
    m1 = update(setup, 1, "play")
    m1.game_status == 1
        and !update(m1, 1, "posts 10 2").ok
        and !update(m1, 1, "diagram").ok
        and !update(m1, 1, "history").ok
        and !update(m1, 1, "preset save x").ok
        and !update(m1, 1, "templates").ok
        and !update(m1, 1, "example").ok
        and update(m1, 1, "example").game_status == 1
        and lines(update(m1, 1, "quit")) == ["Posts: 7", "Bays: 6", "Even spacing: 2.333 m"]
}

## Buttons and aliases are verbatim and live: capitals, enter <n>, bare
## numbers, pick-then-answer; stray arguments fail loudly, tries intact.
expect {
    m1 = update(init(0), 1, "Play")
    m2 = update(m1, 1, "enter 8")
    bare = update(update(init(0), 1, "play"), 1, "8")
    picked = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "Answer")
    m1.game_status == 1 and m2.game_level == 2 and bare.game_level == 2
        and picked.game_level == 2
        and !update(m1, 1, "score now").ok
        and !update(m1, 1, "quit now").ok
        and !update(m1, 1, "+ 3").ok
        and !update(m1, 1, "answer 0").ok
        and update(m1, 1, "answer 0").game_tries == 3
        and Str.contains(view(init(0)), "Goal:")
        and Str.contains(view(init(0)), "Buttons: [play]")
}

## Hint cap refuses instead of repeating free, DANGER shows on last try,
## and oversized calculator inputs are rejected before arithmetic.
expect {
    m1 = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint")
    danger = update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "answer 1")
    m1.game_hints == 3 and !update(m1, 1, "hint").ok
        and Str.contains(view(danger), "DANGER: last try")
        and !update(init(0), 1, "posts 1001 1.8").ok
        and !update(init(0), 1, "balusters 1000001 90").ok
        and update(init(0), 1, "Posts 10 2").ok
}

## State-aware Buttons: idle offers no answer/pick/hint, mid-job offers no
## play/next/reset, spent hints and unavailable undo drop out, and a
## finished campaign offers next instead of answer. Help shows the same row.
expect {
    m1 = update(init(0), 1, "play")
    picked = update(m1, 1, "+")
    hinted = update(update(update(m1, 1, "hint"), 1, "hint"), 1, "hint")
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 6"), 1, "answer 10"), 1, "answer 9"), 1, "answer 7"), 1, "answer 11"), 1, "answer 11"), 1, "answer 16")
    Str.contains(view(init(0)), "Buttons: [play] [score] [reset] [help]")
        and !Str.contains(view(init(0)), "[answer]")
        and !Str.contains(view(m1), "[play]")
        and !Str.contains(view(m1), "[reset]")
        and Str.contains(view(picked), "[undo]")
        and Str.contains(view(hinted), "[+] [score]")
        and Str.contains(view(won), "Buttons: [next] [score] [quit] [reset] [help]")
        and !Str.contains(view(won), "[answer]")
        and Str.contains(update(m1, 1, "help").message, "Buttons: [answer]")
        and Str.contains(view(m1), "GOAL: clear all 8 jobs")
}

## Button-only win: only labels from the Buttons row, tapped verbatim
## (play, ++, +, -, answer), clear all 8 jobs.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(update(update(update(m1, 1, "++"), 1, "+"), 1, "+"), 1, "answer")
    m3 = update(update(m2, 1, "++"), 1, "answer")
    m4 = update(update(update(update(m3, 1, "++"), 1, "++"), 1, "-"), 1, "answer")
    m5 = update(update(update(update(m4, 1, "++"), 1, "+"), 1, "+"), 1, "+")
    m6 = update(update(m5, 1, "answer"), 1, "++")
    m7 = update(update(m6, 1, "+"), 1, "answer")
    m8 = update(update(update(m7, 1, "++"), 1, "++"), 1, "answer")
    m9 = update(update(update(m8, 1, "++"), 1, "++"), 1, "answer")
    m10 = update(update(update(update(m9, 1, "++"), 1, "++"), 1, "++"), 1, "answer")
    m2.game_level == 2 and m4.game_level == 4 and m10.game_status == 2
        and m10.game_score == 1980 and Str.contains(view(m10), "Grade: S")
}

## No replaying revealed jobs: quit, reset, calculator-after-win, and
## example-after-loss all advance the layout (win also escalates tier);
## reset keeps the workspace, and a preset saved after a win cannot
## resurrect the finished campaign.
expect {
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    quit = update(hinted, 1, "quit")
    setup = update(update(init(0), 1, "posts 10 2"), 1, "preset save yard")
    reset = update(update(update(setup, 1, "play"), 1, "hint"), 1, "reset")
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 6"), 1, "answer 10"), 1, "answer 9"), 1, "answer 7"), 1, "answer 11"), 1, "answer 11"), 1, "answer 16")
    calc_after = update(won, 1, "posts 10 2")
    saved = update(won, 1, "preset save champ")
    loaded = update(update(update(saved, 1, "next"), 1, "quit"), 1, "preset load champ")
    quit.game_status == 0 and quit.game_variant == 1
        and update(update(quit, 1, "play"), 1, "answer 10").game_level == 2
        and reset.game_status == 0 and reset.game_variant == 1
        and snapshot(reset) == "variant1"
        and List.any(lines(update(reset, 1, "presets")), |l| Str.contains(l, "yard:"))
        and calc_after.game_status == 0 and calc_after.game_variant == 4
        and update(update(calc_after, 1, "play"), 1, "answer 11").game_level == 2
        and loaded.game_status == 0 and loaded.game_variant == 5
}

## Loss eases: a tier-2 campaign (variant6 snapshot) that loses grades F,
## and next retries at tier 1 on a new layout (variant 4), never harder.
## Tier 2 allows a single hint per job.
expect {
    m1 = update(restore("variant6"), 1, "play")
    hinted = update(m1, 1, "hint")
    lost = update(update(update(update(update(update(update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    again = update(lost, 1, "next")
    m1.game_variant == 6 and hinted.ok and !update(hinted, 1, "hint").ok
        and lost.game_status == 3 and Str.contains(view(lost), "Grade: F")
        and again.game_status == 1 and again.game_variant == 4
        and snapshot(restore("variant6")) == "variant6"
}

## Hint pricing: three hints on job 1 cost 20+40+80=140, floored at
## job 1's 125-point gross award, so an otherwise perfect clear scores
## 1980-125=1855 (grade A, not S; S starts at 1860).
expect {
    m1 = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint")
    won = update(update(update(update(update(update(update(update(m1, 1, "answer 8"), 1, "answer 6"), 1, "answer 10"), 1, "answer 9"), 1, "answer 7"), 1, "answer 11"), 1, "answer 11"), 1, "answer 16")
    won.game_status == 2 and won.game_score == 1855
        and Str.contains(view(won), "Grade: A")
}

## Junk and extra-argument input fails loudly with zero game change;
## capitals drive the same commands, preset names keep their case.
expect {
    m1 = update(update(init(0), 1, "PLAY"), 1, "HINT")
    j1 = update(m1, 1, "answer 8 junk")
    j2 = update(m1, 1, "reset junk")
    j3 = update(m1, 1, "help junk")
    j4 = update(m1, 1, "++ junk")
    j5 = update(m1, 1, "quit junk")
    saved = update(update(init(0), 1, "posts 10 2"), 1, "preset save Yard")
    loaded = update(update(saved, 1, "example"), 1, "preset load Yard")
    m1.game_status == 1 and m1.game_hints == 1
        and !j1.ok and !j2.ok and !j3.ok and !j4.ok and !j5.ok
        and j1.game_tries == 3 and j2.game_hints == 1 and j3.game_score == 0
        and j4.game_pick == 1 and j5.game_status == 1
        and Str.contains(j2.message, "ERROR")
        and loaded.ok and snapshot(loaded) == "posts 10.00 2.00"
        and snapshot(update(init(0), 1, "template GARDEN")) == "posts 11.00 1.80 1.00"
        and update(m1, 1, "QUIT").game_status == 0
}

## Pick steps clamp at 1..99 and undo takes back a ++ step.
expect {
    m1 = restore("game 1 0 3 3 98 0 0 1 0 0 0 0 1 0 0 0 0")
    topped = update(m1, 1, "++")
    dropped = update(topped, 1, "--")
    m1.game_status == 1 and topped.game_pick == 99
        and !update(topped, 1, "+").ok and update(topped, 1, "+").game_pick == 99
        and dropped.game_pick == 94 and update(dropped, 1, "undo").game_pick == 99
}

## Forged snapshots with unreachable states are rejected to idle, while a
## reachable mid-campaign snapshot still restores.
expect {
    reachable = restore("game 2 125 3 3 1 0 1 1 1 0 3 3 8 0 0 1 1")
    reachable.game_status == 1 and reachable.game_level == 2 and reachable.game_score == 125
        and restore("game 8 1980 3 1 16 0 8 2 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 8 1980 3 3 1 0 8 0 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 1 500 0 0 1 0 0 3 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("game 1 100 3 2 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("posts 12 1.8").game_variant == 0
}
