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

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    data = panel(model)
    shown = if model.game_status == 0 {
        Panel.append_line(data, "Goal: clear all 8 challenge jobs with exact answers.")
    } else {
        data
    }
    Panel.render(shown, actions_for(model))
}

## Use the same verbatim commands as stdio, but emit them once as
## semantic buttons and only when they work in the current state.
## [+] is only offered while the next grid pick fits the answer cap.
can_up : Model -> Bool
can_up = |model| ((model.game_pick / job_step(model.game_level)) + 1) * job_step(model.game_level) <= 99999

actions_for : Model -> List({ id : Str, action : Str, label : Str })
actions_for = |model| {
    act = |cmd| { id: cmd, action: cmd, label: cmd }
    if model.game_status == 1 {
        plus = if can_up(model) { [act("+")] } else { [] }
        minus = if model.game_pick > job_step(model.game_level) { [act("-")] } else { [] }
        hint = if model.game_hints < 3 { [act("hint")] } else { [] }
        undo = if model.has_prev and model.game_last == 1 { [act("undo")] } else { [] }
        List.concat(plus, List.concat(minus, List.concat([act("answer")], List.concat(hint, List.concat(undo, [act("quit"), act("help")])))))
    } else if model.game_status == 0 {
        [act("challenge"), act("example"), act("help"), act("reset")]
    } else {
        [act("next"), act("challenge"), act("quit"), act("help"), act("reset")]
    }
}

## State-aware verbatim button row: every bracketed label is a complete
## command the default-controls deck, text box or Quake terminal can
## send as-is, and each one works (not an error) in the state shown.
buttons_line : Model -> Str
buttons_line = |model| {
    if model.game_status == 1 {
        plus = if can_up(model) { " [+]" } else { "" }
        minus = if model.game_pick > job_step(model.game_level) { " [-]" } else { "" }
        hint = if model.game_hints < 3 { " [hint]" } else { "" }
        undo = if model.has_prev and model.game_last == 1 { " [undo]" } else { "" }
        "Buttons:${plus}${minus} [answer]${hint}${undo} [quit] [help]"
    } else if model.game_status == 0 {
        "Buttons: [challenge] [example] [help] [reset]"
    } else {
        "Buttons: [next] [challenge] [quit] [help] [reset]"
    }
}

stdio_view : Model -> Str
stdio_view = |model| "${ascii_view(model)}\n${buttons_line(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

signed_u64 : U64, U64 -> Str
signed_u64 = |a, b| if a >= b { "+${(a - b).to_str()}" } else { "-${(b - a).to_str()}" }

signed1 : U64, U64 -> Str
signed1 = |a, b| if a >= b { "+${decimal1(a - b)}" } else { "-${decimal1(b - a)}" }

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

## reset/help/example are intercepted before the row dispatcher: reset
## must not wipe the calculator/workspace setup (it only clears the
## challenge and re-deals the seed variant), example must not run the
## job-1 calculation mid-job (an oracle leak that also wiped the
## campaign), help must not disturb a running job, and extra words
## (`reset now`) are an error, never a trigger.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(raw, " "), |word| word != "")
    first = lower_ascii(Commands.arg(words, 0))
    single = !Str.contains(raw, "\n")
    if single and (first == "reset" or first == "help" or first == "example") and List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use ${first} with no arguments." }
    } else if single and first == "reset" {
        reset_model(model)
    } else if single and first == "help" {
        { ..model, ok: Bool.True, message: "${help} ${workspace_help}" }
    } else if single and first == "example" and model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
    } else if single and first == "example" {
        example(model)
    } else {
        Commands.dispatch_rows(model, raw, 200, "Use yield, size or flush. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })
    }
}

reset_model : Model -> Model
reset_model = |model| {
    cleared = clear_game(abandon(model))
    seed = if model.game_status != 0 { advance_seed(model.game_seed) } else { model.game_seed }
    { ..cleared,
        game_seed: seed,
        ok: Bool.True,
        message: "Reset: challenge cleared; calculator result and workspace kept. Type challenge for a freshly dealt set of jobs, or keep calculating.",
    }
}

Model : {
    words : List(Str),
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
    game_set : U64,
    game_banked : U64,
    game_seed : U64,
    game_last : U64,
    game_debt : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    prev_set : U64,
    prev_banked : U64,
    prev_last : U64,
    prev_debt : U64,
    has_prev : Bool,
}

title = "Rainwater Harvesting Calculator"
app_id = "rain-harvest-calc"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter yield 40 15 80 for a catchment yield, size 80 10 for storage, or flush 40 for a first-flush volume."
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare, undo, redo, export csv|md|json|graph."

builtin_samples : List({ name : Str, cmd : Str, note : Str })
builtin_samples = [
    { name: "shed", cmd: "yield 25 15 85", note: "Garden shed catchment yield" },
    { name: "house", cmd: "yield 120 25 90", note: "House roof storm yield" },
    { name: "dry-spell", cmd: "size 100 14", note: "Two-week garden storage target" },
    { name: "diverter", cmd: "flush 50", note: "First-flush volume for 50 m2" },
]

## The seed deals one of 12 job variants (seed 0 is the original fixed
## set, so legacy play is unchanged); restarting, retrying, quitting or
## resetting advances it so answers cannot simply be memorised.
advance_seed : U64 -> U64
advance_seed = |seed| (seed + 1) % 12

init : U64 -> Model
init = |seed| {
    words: [],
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
    game_set: 0,
    game_banked: 0,
    game_seed: seed % 12,
    game_last: 0,
    game_debt: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    prev_set: 0,
    prev_banked: 0,
    prev_last: 0,
    prev_debt: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| {
    cleared = clear_game(model)
    seed = if model.game_status >= 2 { advance_seed(model.game_seed) } else { model.game_seed }
    apply({ ..cleared, game_seed: seed }, ["yield", "50", "20", "90"])
}

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match dispatch_game(model, words) {
    Handled(next) => next
    NotGame => {
        ## Using the calculator after a win/loss clears the campaign and
        ## re-deals, so the finished jobs cannot be replayed from memory.
        cleared = clear_game(model)
        seed = if model.game_status >= 2 { advance_seed(model.game_seed) } else { model.game_seed }
        result = dispatch_calc({ ..cleared, game_seed: seed }, words)
        ## Junk/invalid input is a loud error with zero state change:
        ## it must not destroy a finished campaign. Only a calculator
        ## or workspace command that actually succeeds clears it.
        if !result.ok and model.game_status >= 2 {
            { ..model, ok: Bool.False, message: result.message }
        } else {
            result
        }
    }
}

## Game commands first; calculator/workspace paused mid-job, and using
## them after a win/loss clears the campaign (lane UA).
dispatch_game : Model, List(Str) -> [Handled(Model), NotGame]
dispatch_game = |model, words| match Commands.arg(words, 0) {
    "challenge" => Handled(handle_challenge(model, words))
    "play" => Handled(handle_next(model, words))
    "start" => Handled(handle_next(model, words))
    "begin" => Handled(handle_next(model, words))
    "next" => Handled(handle_next(model, words))
    "again" => Handled(handle_next(model, words))
    "answer" => Handled(handle_answer(model, words))
    "guess" => Handled(handle_answer(model, words))
    "submit" => Handled(handle_answer(model, words))
    "hint" => Handled(handle_hint(model, words))
    "clue" => Handled(handle_hint(model, words))
    "+" => Handled(adjust_pick(model, Bool.True, words))
    "up" => Handled(adjust_pick(model, Bool.True, words))
    "right" => Handled(adjust_pick(model, Bool.True, words))
    "more" => Handled(adjust_pick(model, Bool.True, words))
    "w" => Handled(adjust_pick(model, Bool.True, words))
    "d" => Handled(adjust_pick(model, Bool.True, words))
    "-" => Handled(adjust_pick(model, Bool.False, words))
    "down" => Handled(adjust_pick(model, Bool.False, words))
    "left" => Handled(adjust_pick(model, Bool.False, words))
    "less" => Handled(adjust_pick(model, Bool.False, words))
    "s" => Handled(adjust_pick(model, Bool.False, words))
    "a" => Handled(adjust_pick(model, Bool.False, words))
    "score" => Handled(if List.len(words) == 1 { { ..model, ok: Bool.True, message: score_text(model) } } else { { ..model, ok: Bool.False, message: "Type score on its own." } })
    "quit" => Handled(handle_quit(model, words))
    "off" => Handled(handle_quit(model, words))
    "stop" => Handled(handle_quit(model, words))
    "undo" => if model.game_status != 0 {
        ## Undo only takes back a pick adjustment. Undoing an answer or
        ## hint would refund its cost while keeping the knowledge it
        ## revealed (too low/high, the hint text, even the exact answer
        ## shown on a loss), so those moves are final.
        if model.has_prev and model.game_last == 1 and List.len(words) == 1 {
            Handled(game_undo(model))
        } else if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Type undo on its own." })
        } else if model.game_last == 2 {
            Handled({ ..model, ok: Bool.False, message: "Answers and hints cannot be undone - only a + / - pick adjustment can." })
        } else {
            Handled({ ..model, ok: Bool.False, message: "Nothing to undo." })
        }
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled({ ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." })
    } else {
        NotGame
    }
}

dispatch_calc : Model, List(Str) -> Model
dispatch_calc = |model, words| match Commands.arg(words, 0) {
    "samples" => handle_samples(model, words)
    "sample" => handle_sample(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => apply(model, words)
}

parse_rain_words : List(Str) -> Try({ canon : List(Str), msg : Str }, Str)
parse_rain_words = |words| {
    if Commands.arg(words, 0) == "yield" {
        area = Portions.amount(Commands.arg(words, 1), 1)
        rain = Portions.amount(Commands.arg(words, 2), 1)
        efficiency = Portions.amount(Commands.arg(words, 3), 0)
        if List.len(words) != 4 {
            Err("Enter yield, then roof area in m2, rainfall in mm and efficiency percent.")
        } else if area == Portions.invalid or area < 1 {
            Err("Enter a roof area above 0 m2 with up to one decimal place.")
        } else if rain == Portions.invalid or rain < 1 {
            Err("Enter rainfall above 0 mm with up to one decimal place.")
        } else if efficiency == Portions.invalid or efficiency < 1 or efficiency > 100 {
            Err("Enter a whole efficiency percentage from 1 to 100.")
        } else {
            Ok({ canon: ["yield", decimal1(area), decimal1(rain), efficiency.to_str()], msg: "Catchment yield computed." })
        }
    } else if Commands.arg(words, 0) == "size" {
        daily = Portions.amount(Commands.arg(words, 1), 0)
        days = Portions.amount(Commands.arg(words, 2), 0)
        if List.len(words) != 3 {
            Err("Enter size, then daily use in litres and dry days to cover.")
        } else if daily == Portions.invalid or daily < 1 or daily > 100000 {
            Err("Enter daily use from 1 to 100000 litres.")
        } else if days == Portions.invalid or days < 1 or days > 365 {
            Err("Enter a dry spell from 1 to 365 days.")
        } else {
            Ok({ canon: ["size", daily.to_str(), days.to_str()], msg: "Storage sized." })
        }
    } else if Commands.arg(words, 0) == "flush" {
        area = Portions.amount(Commands.arg(words, 1), 1)
        if List.len(words) != 2 {
            Err("Enter flush, then roof area in m2.")
        } else if area == Portions.invalid or area < 1 {
            Err("Enter a roof area above 0 m2 with up to one decimal place.")
        } else {
            Ok({ canon: ["flush", decimal1(area)], msg: "First-flush volume computed." })
        }
    } else {
        Err("Try yield 40 15 80, size 80 10 or flush 40.")
    }
}

## Areas and rainfall are fixed point tenths (Portions, one decimal
## place). One millimetre of rain on one square metre is one litre, so
## the yield in tenths of a litre is area * rain * efficiency / 1000.
apply : Model, List(Str) -> Model
apply = |model, words| match parse_rain_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(parsed) => {
        next = { ..model, words: parsed.canon, ok: Bool.True, extra_lines: [], message: parsed.msg }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    ws = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace: ws, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, game_seed: model.game_seed, game_debt: model.game_debt, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_rain_words(Str.split_on(workspace.active.input, " ")) {
            Ok(parsed) => { ..model, words: parsed.canon, workspace, ok: Bool.True, extra_lines: [], message: msg }
            Err(_) => { ..init(0), workspace, game_seed: model.game_seed, game_debt: model.game_debt, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_samples : Model, List(Str) -> Model
handle_samples = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use samples with no arguments." }
    } else {
        rows = List.map(builtin_samples, |s| "${s.name}: ${s.cmd} (${s.note})")
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use sample <name> to load a featured preset." }
    }
}

handle_sample : Model, List(Str) -> Model
handle_sample = |model, words| {
    target = Commands.arg(words, 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use sample shed|house|dry-spell|diverter." }
    } else {
        found = List.fold(builtin_samples, Err(NotFound), |acc, s| match acc {
            Ok(v) => Ok(v)
            Err(_) => if s.name == target { Ok(s) } else { Err(NotFound) }
        })
        match found {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown sample: ${target}. Try samples." }
            Ok(s) => {
                updated = apply(model, Str.split_on(s.cmd, " "))
                { ..updated, message: "Loaded sample ${s.name}: ${s.note}." }
            }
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

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
    } else {
        ws = model.workspace
        row_a = format_slot("A", ws.slot_a)
        row_b = format_slot("B", ws.slot_b)
        if Workspace.has_comparison(ws) {
            diff_lines = match (ws.slot_a, ws.slot_b) {
                (Pinned(a), Pinned(b)) => compare_delta_lines(a.input, b.input)
                _ => ["Delta: Incomplete"]
            }
            { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], diff_lines), message: "Comparing pinned slots A and B." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
        }
    }
}

yield_tenths : List(Str) -> U64
yield_tenths = |words| {
    area = Portions.amount(Commands.arg(words, 1), 1)
    rain = Portions.amount(Commands.arg(words, 2), 1)
    efficiency = Portions.amount(Commands.arg(words, 3), 0)
    (area * rain * efficiency + 500) / 1000
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Delta: Same input"]
    } else {
        wa = Str.split_on(input_a, " ")
        wb = Str.split_on(input_b, " ")
        va = Commands.arg(wa, 0)
        vb = Commands.arg(wb, 0)
        if va != vb {
            ["Delta: Different modes (${va} vs ${vb})"]
        } else if va == "yield" {
            ["Delta (B - A): Yield ${signed1(yield_tenths(wb), yield_tenths(wa))} litres"]
        } else if va == "size" {
            need_a = Portions.amount(Commands.arg(wa, 1), 0) * Portions.amount(Commands.arg(wa, 2), 0)
            need_b = Portions.amount(Commands.arg(wb, 1), 0) * Portions.amount(Commands.arg(wb, 2), 0)
            bar_a = (need_a + 199) / 200
            bar_b = (need_b + 199) / 200
            ["Delta (B - A): Storage ${signed_u64(need_b, need_a)} litres, Barrels ${signed_u64(bar_b, bar_a)}"]
        } else if va == "flush" {
            fa = Portions.amount(Commands.arg(wa, 1), 1) / 2
            fb = Portions.amount(Commands.arg(wb, 1), 1) / 2
            ["Delta (B - A): First-flush ${signed1(fb, fa)} litres"]
        } else {
            ["Delta: Different inputs"]
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "yield" {
        ["Catchment yield: ${decimal1(yield_tenths(model.words))} litres"]
    } else if Commands.arg(model.words, 0) == "size" {
        daily = Portions.amount(Commands.arg(model.words, 1), 0)
        days = Portions.amount(Commands.arg(model.words, 2), 0)
        needed = daily * days
        barrels = (needed + 199) / 200
        ["Storage needed: ${needed.to_str()} litres", "200-litre barrels: ${barrels.to_str()}"]
    } else {
        area = Portions.amount(Commands.arg(model.words, 1), 1)
        ["First-flush diversion: ${decimal1(area / 2)} litres"]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model)
    }
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    cleaned = sanitize_bytes(Str.to_utf8(text), Bool.False, [])
    match Str.from_utf8(cleaned) {
        Ok(s) => s
        Err(_) => ""
    }
}

sanitize_bytes : List(U8), Bool, List(U8) -> List(U8)
sanitize_bytes = |bytes, in_csi, out| match List.first(bytes) {
    Err(_) => out
    Ok(b) => {
        rest = List.drop_first(bytes, 1)
        if in_csi {
            if b >= 64 and b <= 126 {
                sanitize_bytes(rest, Bool.False, out)
            } else {
                sanitize_bytes(rest, Bool.True, out)
            }
        } else if b == 27 {
            match List.first(rest) {
                Ok(91) => sanitize_bytes(List.drop_first(rest, 1), Bool.True, out)
                _ => sanitize_bytes(rest, Bool.False, out)
            }
        } else if b >= 32 and b <= 126 {
            sanitize_bytes(rest, Bool.False, List.append(out, b))
        } else if b == 9 {
            sanitize_bytes(rest, Bool.False, List.append(out, 32))
        } else if b >= 192 {
            sanitize_bytes(rest, Bool.False, List.append(out, 63))
        } else {
            sanitize_bytes(rest, Bool.False, out)
        }
    }
}

split_chunks : List(U8), U64, List(Str) -> List(Str)
split_chunks = |bytes, width, acc| {
    len = List.len(bytes)
    if len == 0 {
        acc
    } else if len <= width {
        chunk = match Str.from_utf8(bytes) {
            Ok(s) => s
            Err(_) => ""
        }
        List.append(acc, chunk)
    } else {
        head = List.sublist(bytes, { start: 0, len: width })
        tail = List.sublist(bytes, { start: width, len: len - width })
        chunk = match Str.from_utf8(head) {
            Ok(s) => s
            Err(_) => ""
        }
        split_chunks(tail, width, List.append(acc, chunk))
    }
}

wrap_step : List(Str), Str, List(Str), U64 -> List(Str)
wrap_step = |words, current, acc, width| match List.first(words) {
    Err(_) => if current == "" { acc } else { List.append(acc, current) }
    Ok(word) => {
        rest = List.drop_first(words, 1)
        wlen = Str.count_utf8_bytes(word)
        if wlen > width {
            flushed = if current == "" { acc } else { List.append(acc, current) }
            chunks = split_chunks(Str.to_utf8(word), width, [])
            wrap_step(rest, "", List.concat(flushed, chunks), width)
        } else if current == "" {
            wrap_step(rest, word, acc, width)
        } else if Str.count_utf8_bytes(current) + 1 + wlen <= width {
            wrap_step(rest, "${current} ${word}", acc, width)
        } else {
            wrap_step(rest, word, List.append(acc, current), width)
        }
    }
}

wrap_line : Str, U64 -> List(Str)
wrap_line = |raw, width| {
    clean = sanitize_ascii(raw)
    if clean == "" {
        [""]
    } else if Str.count_utf8_bytes(clean) <= width {
        [clean]
    } else {
        wrap_step(Str.split_on(clean, " "), "", [], width)
    }
}

wrap_all : List(Str), U64 -> List(Str)
wrap_all = |rows, width|
    List.fold(rows, [], |acc, row| List.concat(acc, wrap_line(row, width)))

ascii_view : Model -> Str
ascii_view = |model| {
    body = if model.ok {
        List.concat([title], List.concat(display_lines(model), Str.split_on(model.message, "\n")))
    } else {
        prev = calc_lines(model)
        header = [title, "Error: ${model.message}"]
        if List.is_empty(prev) {
            header
        } else {
            List.concat(header, List.concat(["Previous result"], prev))
        }
    }
    Str.join_with(wrap_all(body, 78), "\n")
}

is_clean_ascii_78 : Str -> Bool
is_clean_ascii_78 = |text| {
    rows = Str.split_on(text, "\n")
    List.all(rows, |row| {
        bytes = Str.to_utf8(row)
        List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
    })
}

snapshot_base : Model -> Str
snapshot_base = |model| Str.join_with(model.words, " ")

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "yield ") or Str.starts_with(text, "size ") or Str.starts_with(text, "flush ") { update(init(0), 1, text) } else { init(0) }


## --- Arcade challenge --------------------------------------------------
## Eight escalating exact-answer jobs over the calculator's own maths:
## too low falls short, too high overshoots. Three tries per job, three
## lives per campaign, staged hints shave 15 points each off the job's
## award (never free, even at score 0), streak bonuses, and undo takes
## back only a pick adjustment. Unpaid hint/miss charges (floored at
## score 0, or hints outstanding when quitting/resetting mid-job)
## become debt, capped at 180, that survives quit/reset/restore and
## is taken from later awards, so they cannot be laundered by
## restarting; losing a life also caps the grade below S. `challenge`
## (or play) starts set 1; `next` after a win banks the score into a
## harder set (inputs lifted, capped at set 41's lift, seed variant
## re-dealt) and after a loss eases back one set (banked score capped
## to that set) with fresh inputs;
## quit/off returns to the calculator. Losing a life re-deals the
## inputs instead of revealing the exact answer for the retry.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator/workspace is
## paused mid-job so a stale result can never answer a job; using it
## after a win/loss clears the campaign. The state-aware Buttons row
## and Panel actions drive the same verbatim commands as the text box.

## Job inputs: primary is roof m2 (yield/flush) or litres/day
## (size/barrels); secondary is rainfall in tenths of a mm (yield) or
## dry days (size/barrels); efficiency is a whole percent (yield).
## Harder sets and the seed variant lift the primary input only, by
## steps (50/40 on jobs 2/4, whose coarser +/- grid needs them;
## job 8 answers are multiples of 30, so its step is 30)
## that keep every answer an exact integer (and a multiple of
## the job's +/- pick step, so button-only play can reach it) from
## the calculator formulas: yield litres =
## area * rain_tenths * efficiency / 1000 (1 mm on 1 m2 is 1 litre),
## storage = daily * days, barrels = ceil(storage / 200), first-flush
## = area / 2 (the first 0.5 mm). Seed 0 deals the original inputs.
job_lift : U64 -> U64
job_lift = |set_no| if set_no > 40 { 40 } else { set_no }

job_primary : U64, U64, U64 -> U64
job_primary = |set_no, level, seed| {
    lift = job_lift(set_no)
    v = seed % 12
    if level == 1 { 50 + 10 * lift + 10 * v } else if level == 2 { 100 + 50 * lift + 50 * v } else if level == 3 { 50 + 10 * lift + 10 * v } else if level == 4 { 120 + 40 * lift + 40 * v } else if level == 5 { 80 + 10 * lift + 10 * v } else if level == 6 { 40 + 8 * lift + 8 * v } else if level == 7 { 250 + 50 * lift + 50 * v } else if level == 8 { 200 + 20 * lift + 20 * v } else { 0 }
}

job_secondary : U64 -> U64
job_secondary = |level| if level == 1 { 200 } else if level == 2 { 14 } else if level == 4 { 250 } else if level == 5 { 21 } else if level == 6 { 125 } else if level == 7 { 30 } else if level == 8 { 300 } else { 0 }

job_efficiency : U64 -> U64
job_efficiency = |level| if level == 1 { 90 } else if level == 4 { 90 } else if level == 6 { 80 } else if level == 8 { 95 } else { 0 }

job_is_yield : U64 -> Bool
job_is_yield = |level| level == 1 or level == 4 or level == 6 or level == 8

rain_text : U64 -> Str
rain_text = |tenths| if tenths % 10 == 0 { (tenths / 10).to_str() } else { decimal1(tenths) }

job_prompt : U64, U64, U64 -> Str
job_prompt = |set_no, level, seed| {
    primary = job_primary(set_no, level, seed)
    secondary = job_secondary(level)
    if job_is_yield(level) {
        "Job ${level.to_str()}: yield from ${primary.to_str()} m2, ${rain_text(secondary)} mm rain, ${job_efficiency(level).to_str()}% efficiency. Litres?"
    } else if level == 2 or level == 7 {
        "Job ${level.to_str()}: storage for ${primary.to_str()} litres/day over ${secondary.to_str()} dry days. Litres?"
    } else if level == 5 {
        "Job 5: 200-litre barrels for ${primary.to_str()} litres/day over ${secondary.to_str()} dry days. Barrels?"
    } else if level == 3 {
        "Job 3: first-flush volume for a ${primary.to_str()} m2 roof. Litres?"
    } else {
        ""
    }
}

job_answer : U64, U64, U64 -> U64
job_answer = |set_no, level, seed| {
    primary = job_primary(set_no, level, seed)
    secondary = job_secondary(level)
    if job_is_yield(level) {
        primary * secondary * job_efficiency(level) / 1000
    } else if level == 2 or level == 7 {
        primary * secondary
    } else if level == 5 {
        (primary * secondary + 199) / 200
    } else if level == 3 {
        primary / 2
    } else {
        0
    }
}

job_unit : U64 -> Str
job_unit = |level| if level == 5 { "barrels" } else if level >= 1 and level <= 8 { "litres" } else { "" }

job_step : U64 -> U64
job_step = |level| if level == 1 { 10 } else if level == 2 { 100 } else if level == 3 { 1 } else if level == 4 { 100 } else if level == 5 { 1 } else if level == 6 { 10 } else if level == 7 { 100 } else if level == 8 { 30 } else { 1 }

job_hint : U64, U64, U64, U64 -> Str
job_hint = |set_no, level, seed, which| {
    primary = job_primary(set_no, level, seed)
    secondary = job_secondary(level)
    if which == 1 {
        if job_is_yield(level) { "1 mm on 1 m2 is 1 litre; apply efficiency." } else if level == 3 { "First flush diverts the first 0.5 mm." } else if level == 5 { "First find litres, then divide by 200 rounding up." } else { "Storage is daily use x dry days." }
    } else if which == 2 {
        if job_is_yield(level) {
            "${primary.to_str()} x ${rain_text(secondary)} = ${(primary * secondary / 10).to_str()} litres before efficiency."
        } else if level == 3 {
            "0.5 mm over ${primary.to_str()} m2 is half of ${primary.to_str()} litres."
        } else if level == 5 {
            "${primary.to_str()} x ${secondary.to_str()} = ${(primary * secondary).to_str()} litres to store."
        } else {
            "${primary.to_str()} x ${secondary.to_str()} is the storage target."
        }
    } else {
        if job_is_yield(level) {
            "Take ${job_efficiency(level).to_str()}% of ${(primary * secondary / 10).to_str()}."
        } else if level == 3 {
            "That half is the answer."
        } else if level == 5 {
            "${(primary * secondary).to_str()} / 200 rounds up."
        } else {
            "No rounding needed."
        }
    }
}

grade_for : U64 -> Str
## Perfect set earns 1980; S demands near-perfection (at most two
## hints and no misses), A/B stay reachable with a life lost.
grade_for = |score| if score >= 1950 { "S" } else if score >= 1700 { "A" } else if score >= 1300 { "B" } else if score >= 1000 { "C" } else if score >= 700 { "D" } else { "F" }

## A loss is always grade F however much was earned before it; a win
## after losing a life caps at A (hint/miss charges floored at score
## 0 and re-dealt cannot launder a perfect S), and unpaid debt caps
## at B.
grade_display : Model -> Str
grade_display = |m| if m.game_status == 3 { "F" } else if m.game_debt > 0 and earned(m) >= 1700 { "B" } else if m.game_lives < 3 and earned(m) >= 1950 { "A" } else { grade_for(earned(m)) }

## Grade judges this set's earnings, not the banked total carried in.
earned : Model -> U64
earned = |m| if m.game_score > m.game_banked { m.game_score - m.game_banked } else { 0 }

grade_at : U64, U64, U64, U64 -> Str
grade_at = |score, banked, lives, debt| {
    points = if score > banked { score - banked } else { 0 }
    if debt > 0 and points >= 1700 { "B" } else if lives < 3 and points >= 1950 { "A" } else { grade_for(points) }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Set: ${(m.game_set + 1).to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "=== CHALLENGE WON === YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_display(m)}). Type next for a harder set (score banked), or challenge to restart."
} else if m.game_status == 3 {
    "=== CHALLENGE LOST === GAME OVER. Final score: ${m.game_score.to_str()} (grade F). Type next to retry an easier set, or challenge to restart."
} else {
    "No challenge running. Type challenge to start the 8-job challenge."
}

## kind: 1 = pick adjustment (undoable), 2 = answer/hint (final).
save_prev : Model, U64 -> Model
save_prev = |m, kind| { ..m,
    game_last: kind,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    prev_set: m.game_set,
    prev_banked: m.game_banked,
    prev_last: m.game_last,
    prev_debt: m.game_debt,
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
        game_set: m.prev_set,
        game_banked: m.prev_banked,
        game_last: m.prev_last,
        game_debt: m.prev_debt,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the pick adjustment.",
    }
    { ..back, message: "Undid the pick adjustment. ${score_text(back)}" }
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
    game_set: 0,
    game_banked: 0,
    game_last: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    prev_set: 0,
    prev_banked: 0,
    prev_last: 0,
    prev_debt: 0,
    has_prev: Bool.False,
}

## Debt is deliberately not cleared by clear_game: it survives quit,
## reset, example and calculator use, and is repaid from awards.
add_debt : U64, U64 -> U64
add_debt = |debt, amount| if debt + amount > 180 { 180 } else { debt + amount }

## Abandoning a running job (quit/reset) charges its outstanding
## hints as debt instead of letting them be forgotten.
abandon : Model -> Model
abandon = |m| if m.game_status == 1 { { ..m, game_debt: add_debt(m.game_debt, 15 * m.game_hints) } } else { m }

start_campaign : Model, U64, U64, U64 -> Model
start_campaign = |m, set_no, banked, seed| {
    debt_note = if m.game_debt > 0 { " Debt: ${m.game_debt.to_str()} points will be taken from awards." } else { "" }
    { ..m,
        game_level: 1,
        game_score: banked,
        game_lives: 3,
        game_tries: 3,
        game_pick: job_step(1),
        game_hints: 0,
        game_streak: 0,
        game_status: 1,
        game_set: set_no,
        game_banked: banked,
        game_seed: seed % 12,
        game_last: 0,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 0,
        prev_tries: 0,
        prev_pick: 1,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        prev_set: set_no,
        prev_banked: banked,
        prev_last: 0,
        prev_debt: m.game_debt,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Challenge set ${(set_no + 1).to_str()}, job 1/8: answer exactly - no shortage, no overshoot. The pick starts at ${job_step(1).to_str()} and + / - moves it by ${job_step(1).to_str()}; answer commits it, or type answer <n>. Goal: clear all 8 jobs.${debt_note}",
    }
}

handle_challenge : Model, List(Str) -> Model
handle_challenge = |model, words| {
    if List.len(words) == 2 and (Commands.arg(words, 1) == "off" or Commands.arg(words, 1) == "quit" or Commands.arg(words, 1) == "stop") {
        quit_game(model)
    } else if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type challenge to start, or challenge off to quit." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit/off." }
    } else if model.game_status >= 2 {
        start_campaign(model, 0, 0, advance_seed(model.game_seed))
    } else {
        start_campaign(model, 0, 0, model.game_seed)
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type challenge or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit/off. Next is for after a win or loss." }
    } else if model.game_status == 2 {
        start_campaign(model, model.game_set + 1, model.game_score, advance_seed(model.game_seed))
    } else if model.game_status == 3 {
        ## A loss eases: drop one set, with the banked score capped to
        ## what that set could hold, so easing cannot farm banked
        ## points by replaying an easier set at a higher total.
        eased = if model.game_set > 0 { model.game_set - 1 } else { 0 }
        banked = if model.game_banked > 1980 * eased { 1980 * eased } else { model.game_banked }
        start_campaign(model, eased, banked, advance_seed(model.game_seed))
    } else {
        start_campaign(model, 0, 0, model.game_seed)
    }
}

handle_quit : Model, List(Str) -> Model
handle_quit = |model, words| if List.len(words) != 1 {
    { ..model, ok: Bool.False, message: "Type quit on its own to leave the challenge." }
} else {
    quit_game(model)
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No challenge running. Type challenge to start the 8-job challenge." }
} else {
    cleared = clear_game(abandon(m))
    { ..cleared,
        game_seed: advance_seed(m.game_seed),
        ok: Bool.True,
        message: "Left the challenge at set ${(m.game_set + 1).to_str()}, job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type challenge to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool, List(Str) -> Model
adjust_pick = |model, up, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type + or - on its own to move the pick." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type challenge first, then + / - sets your pick." }
    } else {
        step = job_step(model.game_level)
        ## The pick moves on the step grid (starting at one step), so
        ## every exact answer - all step multiples, in every seed/set
        ## variant - is reachable with the + / - buttons alone. An
        ## off-grid pick (typed miss, restored record) snaps to the
        ## neighbouring grid point instead of staying unreachable.
        pick = if up { ((model.game_pick / step) + 1) * step } else if model.game_pick > step { ((model.game_pick - 1) / step) * step } else { model.game_pick }
        if pick == model.game_pick or pick > 99999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; + / - moves it by ${step.to_str()} between ${step.to_str()} and 99999." }
        } else {
            base = save_prev(model, 1)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type challenge first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.False, message: "No hints left on this job (3/3 used)." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model, 2)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3 (-15 from this job's award): ${job_hint(model.game_set, model.game_level, model.game_seed, hints)}",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type challenge to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model, 2), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(model.game_set, level, model.game_seed)
    if pick == exact {
        tries_bonus = if model.game_tries >= 1 { 25 * (model.game_tries - 1) } else { 0 }
        gross = 50 + 25 * level + tries_bonus + 10 * model.game_streak - 15 * model.game_hints
        repay = if model.game_debt < gross { model.game_debt } else { gross }
        award = gross - repay
        debt = model.game_debt - repay
        debt_note = if repay > 0 { " (${repay.to_str()} repaid hint/miss debt)" } else { "" }
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                game_debt: debt,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points${debt_note}. === CHALLENGE WON === YOU WIN with ${score.to_str()} points (grade ${grade_at(score, model.game_banked, model.game_lives, debt)})! Type next for a harder set (score banked), challenge to restart, or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: job_step(level + 1),
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                game_debt: debt,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points${debt_note}. Job ${(level + 1).to_str()}/8 is harder.",
            }
        }
    } else {
        tries = if model.game_tries >= 1 { model.game_tries - 1 } else { 0 }
        penalty_paid = if model.game_score >= 10 { 10 } else { model.game_score }
        score = model.game_score - penalty_paid
        debt_miss = add_debt(model.game_debt, 10 - penalty_paid)
        hint_paid = if score >= 15 * model.game_hints { 15 * model.game_hints } else { score }
        charged = score - hint_paid
        debt_final = add_debt(debt_miss, 15 * model.game_hints - hint_paid)
        step = job_step(level)
        snapped_pick = if pick > step { (pick / step) * step } else { step }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        danger_try = if tries == 1 { " DANGER: last try on this job - a miss costs a life." } else if model.game_lives == 1 { " DANGER: last life!" } else { "" }
        danger_life = if model.game_lives == 2 { " DANGER: last life - three misses end the challenge." } else { "" }
        if tries > 0 {
            { ..model,
                game_pick: snapped_pick,
                game_score: score,
                game_tries: tries,
                game_debt: debt_miss,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8.${danger_try} Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: job_step(level),
                game_score: charged,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                game_debt: debt_final,
                game_seed: advance_seed(model.game_seed),
                ok: Bool.True,
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left.${danger_life} The job inputs are re-dealt, so retry job ${level.to_str()}/8 from the new prompt.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: charged,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                game_debt: debt_final,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. === CHALLENGE LOST === GAME OVER with ${charged.to_str()} points (grade F). Type next to retry an easier set with fresh inputs, challenge to restart, or reset to clear.",
            }
        }
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Challenge set ${(m.game_set + 1).to_str()}  Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_set, m.game_level, m.game_seed),
            "Goal: clear all 8 jobs. Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)} (+ / - moves ${job_step(m.game_level).to_str()}). Answer the exact count (answer <n> or a bare number); each hint shaves 15 off the award.",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the challenge.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "=== CHALLENGE WON === YOU WIN! Cleared 8/8 jobs on set ${(m.game_set + 1).to_str()}. Final score: ${m.game_score.to_str()} (grade ${grade_display(m)}).",
            "Type next for a harder set (score banked), challenge to restart, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "=== CHALLENGE LOST === GAME OVER on set ${(m.game_set + 1).to_str()}, job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} (grade F).",
            "Type next to retry an easier set, challenge to restart, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 rain jobs - exact litres and barrels for the dry spell.",
            "Type challenge to start the 8-job challenge.",
        ]
    }
}

## Calculator rows untouched while idle (records stay exact); game rows
## during/after a campaign. The plaintext Buttons row is stdio-only.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    game_lines(m)
}

## Legacy snapshots stay exactly the calculator command (or ""), so a
## legacy restore is challenge-off. A running/finished campaign appends
## one "game ..." record carrying the level, score, lives, tries, pick,
## hints, streak, status, the one-step undo state, the set and banked
## score, then (additive) the seed variant and last-move kind, and
## finally (additive) the hint/miss debt, so host saves restore the
## whole game including debt. The older 18-word record (no
## set/banked), 20-word record (no seed/last) and 22-word record (no
## debt) still restore as set 1 / seed 0 / debt 0 with undo
## unavailable, exactly as dealt then.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag} ${m.game_set.to_str()} ${m.game_banked.to_str()} ${m.game_seed.to_str()} ${m.game_last.to_str()} ${m.game_debt.to_str()}"
}

## Portions.amount rejects "0"; snapshot counts may legitimately be zero.
parse_count : Str -> U64
parse_count = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

## Most a set can have earned after clearing `cleared` jobs with no
## misses or hints: sum over levels of 90 + 35 * level (1980 for 8).
max_earned : U64 -> U64
max_earned = |cleared| 90 * cleared + 35 * cleared * (cleared + 1) / 2

## Restore only states reachable in play, so a forged record cannot
## mint a won campaign or an arbitrary banked score: status pins
## lives/tries/streak, the score is bounded by what the cleared jobs
## could have earned on top of a banked total bounded by the set, a
## win's pick is the exact final answer, and the undo state (when
## present) is itself a reachable mid-job state. An undoable prev
## state is only one pick step away (same job/score/lives/tries/
## hints/streak), so a forged record cannot teleport via undo to a
## later job with its score. The idle (status 0) record only carries
## the re-dealt seed and debt, so quit/reset followed by save/restore
## cannot replay the same variant or shed debt; clean idle snapshots
## stay exactly the legacy calculator command.
game_valid : List(Str) -> Bool
game_valid = |words| {
    level = parse_count(Commands.arg(words, 1))
    score = parse_count(Commands.arg(words, 2))
    lives = parse_count(Commands.arg(words, 3))
    tries = parse_count(Commands.arg(words, 4))
    pick = parse_count(Commands.arg(words, 5))
    hints = parse_count(Commands.arg(words, 6))
    streak = parse_count(Commands.arg(words, 7))
    status = parse_count(Commands.arg(words, 8))
    prev_level = parse_count(Commands.arg(words, 9))
    prev_score = parse_count(Commands.arg(words, 10))
    prev_pick = parse_count(Commands.arg(words, 13))
    has_prev = parse_count(Commands.arg(words, 17)) == 1
    set_no = if List.len(words) >= 20 { parse_count(Commands.arg(words, 18)) } else { 0 }
    banked = if List.len(words) >= 20 { parse_count(Commands.arg(words, 19)) } else { 0 }
    seed = if List.len(words) >= 22 { parse_count(Commands.arg(words, 20)) } else { 0 }
    last = if List.len(words) >= 22 { parse_count(Commands.arg(words, 21)) } else { 0 }
    debt = if List.len(words) == 23 { parse_count(Commands.arg(words, 22)) } else { 0 }
    cleared = if status == 2 { 8 } else if level >= 1 { level - 1 } else { 0 }
    (List.len(words) == 18 or List.len(words) == 20 or List.len(words) == 22 or List.len(words) == 23)
        and Commands.arg(words, 0) == "game"
        and ((status == 0 and level == 0) or (status >= 1 and level >= 1 and level <= 8))
        and pick >= 1 and pick <= 99999 and hints <= 3
        and status <= 3
        and set_no <= 9999 and banked <= 1980 * set_no
        and score <= banked + max_earned(cleared)
        and seed <= 11 and last <= 2 and debt <= 180 and (last != 1 or has_prev)
        and parse_count(Commands.arg(words, 17)) <= 1
        and (if status == 0 {
            score == 0 and lives == 3 and tries == 3 and pick == 1 and hints == 0
                and streak == 0 and set_no == 0 and banked == 0 and last == 0 and !has_prev
                and prev_level == 0 and prev_score == 0 and prev_pick == 1
        } else if status == 1 {
            lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak <= level - 1
                and (lives < 3 or streak == level - 1)
        } else if status == 2 {
            level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3
                and streak >= 1 and streak <= 8 and pick == job_answer(set_no, 8, seed)
                and (lives < 3 or streak == 8)
        } else {
            lives == 0 and tries == 0 and streak == 0 and pick != job_answer(set_no, level, seed)
        })
        and (!has_prev or (
            prev_level >= 1 and prev_level <= 8
            and prev_score <= banked + max_earned(prev_level - 1)
            and parse_count(Commands.arg(words, 11)) >= 1 and parse_count(Commands.arg(words, 11)) <= 3
            and parse_count(Commands.arg(words, 12)) >= 1 and parse_count(Commands.arg(words, 12)) <= 3
            and parse_count(Commands.arg(words, 13)) >= 1 and parse_count(Commands.arg(words, 13)) <= 99999
            and parse_count(Commands.arg(words, 14)) <= 3
            and parse_count(Commands.arg(words, 15)) <= prev_level - 1
            and parse_count(Commands.arg(words, 16)) == 1
        ))
        and (last != 1 or (
            status == 1 and prev_level == level and prev_score == score
            and parse_count(Commands.arg(words, 11)) == lives
            and parse_count(Commands.arg(words, 12)) == tries
            and prev_pick >= 1 and prev_pick <= 99999
            and (prev_pick == pick + job_step(level) or pick == prev_pick + job_step(level))
            and parse_count(Commands.arg(words, 14)) == hints
            and parse_count(Commands.arg(words, 15)) == streak
            and parse_count(Commands.arg(words, 16)) == 1
        ))
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    set_no = if List.len(words) >= 20 { parse_count(Commands.arg(words, 18)) } else { 0 }
    banked = if List.len(words) >= 20 { parse_count(Commands.arg(words, 19)) } else { 0 }
    seed = if List.len(words) >= 22 { parse_count(Commands.arg(words, 20)) } else { 0 }
    last = if List.len(words) >= 22 { parse_count(Commands.arg(words, 21)) } else { 0 }
    debt = if List.len(words) == 23 { parse_count(Commands.arg(words, 22)) } else { 0 }
    restored = { ..m,
        game_level: parse_count(Commands.arg(words, 1)),
        game_score: parse_count(Commands.arg(words, 2)),
        game_lives: parse_count(Commands.arg(words, 3)),
        game_tries: parse_count(Commands.arg(words, 4)),
        game_pick: parse_count(Commands.arg(words, 5)),
        game_hints: parse_count(Commands.arg(words, 6)),
        game_streak: parse_count(Commands.arg(words, 7)),
        game_status: parse_count(Commands.arg(words, 8)),
        prev_level: parse_count(Commands.arg(words, 9)),
        prev_score: parse_count(Commands.arg(words, 10)),
        prev_lives: parse_count(Commands.arg(words, 11)),
        prev_tries: parse_count(Commands.arg(words, 12)),
        prev_pick: parse_count(Commands.arg(words, 13)),
        prev_hints: parse_count(Commands.arg(words, 14)),
        prev_streak: parse_count(Commands.arg(words, 15)),
        prev_status: parse_count(Commands.arg(words, 16)),
        has_prev: parse_count(Commands.arg(words, 17)) == 1,
        game_set: set_no,
        game_banked: banked,
        game_seed: seed,
        game_last: last,
        game_debt: debt,
        prev_set: set_no,
        prev_banked: banked,
        prev_last: 0,
        prev_debt: debt,
        ok: Bool.True,
    }
    { ..restored, message: score_text(restored) }
}

snapshot : Model -> Str
snapshot = |model| {
    base = snapshot_base(model)
    if model.game_status == 0 and model.game_seed == 0 and model.game_debt == 0 {
        base
    } else if base == "" {
        game_text(model)
    } else if Str.contains(base, "\n") {
        "${base}\n${game_text(model)}"
    } else {
        "${base} ${game_text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    parts = Campaign.split(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}


## Test helper: press one verbatim button command n times.
press : Model, Str, U64 -> Model
press = |model, cmd, n| if n == 0 { model } else { press(update(model, 1, cmd), cmd, n - 1) }

## Oracles: hand-computed catchment arithmetic (50 m2 * 20 mm * 90% =
## 900 litres; the first 0.5 mm over 50 m2 is 25 litres) and a 14-day
## garden target (100 litres a day needs 1400 litres, seven 200-litre
## barrels), plus round-trip equality.
expect lines(example(init(0))) == ["Catchment yield: 900.0 litres"]
expect lines(update(init(0), 1, "yield 100 10 100")) == ["Catchment yield: 1000.0 litres"]
expect lines(update(init(0), 1, "size 100 14")) == ["Storage needed: 1400 litres", "200-litre barrels: 7"]
expect lines(update(init(0), 1, "size 50 3")) == ["Storage needed: 150 litres", "200-litre barrels: 1"]
expect lines(update(init(0), 1, "flush 50")) == ["First-flush diversion: 25.0 litres"]
expect !update(init(0), 1, "yield 0 20 90").ok
expect !update(init(0), 1, "yield 50 20 0").ok
expect !update(init(0), 1, "size 100 366").ok
expect !update(init(0), 1, "flush 0").ok
expect snapshot(restore("yield 50 20 90")) == "yield 50.0 20.0 90"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "size 100 14"))) == update(init(0), 1, "size 100 14")
expect restore("unknown cmd") == init(0)
expect restore("") == init(0)
expect Str.contains(records(update(init(0), 1, "size 100 14")), "1400 litres")
expect Str.contains(view(example(init(0))), "Rainwater Harvesting Calculator")
expect Str.contains(stdio_view(example(init(0))), "900.0 litres")

## Workspace oracle: built-in featured samples and custom presets save/load/list/del.
expect {
    s0 = update(init(0), 1, "samples")
    s1 = update(s0, 1, "sample house")
    m1 = update(s1, 1, "preset save house")
    m2 = update(m1, 1, "size 100 14")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load house")
    m5 = update(m4, 1, "preset del house")
    m6 = update(m5, 1, "presets")
    List.len(lines(s0)) == 4
        and s1.ok and snapshot(s1) == "yield 120.0 25.0 90"
        and !update(s1, 1, "sample unknown").ok
        and m1.ok and m4.ok and snapshot(m4) == "yield 120.0 25.0 90"
        and List.any(lines(m3), |l| Str.contains(l, "house:"))
        and m5.ok and lines(m6) == ["No saved presets."]
        and !update(m5, 1, "preset load house").ok
}

## Workspace oracle: history newest-first, clear, pin by seq, A/B compare with deltas.
expect {
    m1 = update(init(0), 1, "yield 50 20 90")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "yield 100 20 90")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    m5 = update(m4, 1, "size 100 14")
    m6 = update(m5, 1, "pin b")
    cmp_mixed = update(m6, 1, "compare")
    cleared = update(m6, 1, "history clear")
    pin_gone = update(cleared, 1, "pin a 1")
    unpinned = update(cleared, 1, "pin clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 yield 100.0 20.0 90")
        and Str.contains(Commands.arg(lines(h), 1), "#1 yield 50.0 20.0 90")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta (B - A): Yield +900.0 litres"))
        and List.any(lines(cmp_mixed), |l| Str.contains(l, "Different modes (yield vs size)"))
        and cleared.ok and !pin_gone.ok
        and unpinned.ok and !Workspace.has_comparison(unpinned.workspace)
}

## Workspace oracle: undo/redo restores active calculation and handles empty stacks.
expect {
    m1 = update(init(0), 1, "size 100 14")
    m2 = update(m1, 1, "flush 50")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "size 100 14"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "size 100 14"
        and r2.ok and snapshot(r2) == "flush 50.0"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save roof")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:rain-harvest-calc:preset:roof")
}

## ASCII view oracle: escape-free printable ASCII wrapped to <= 78 columns across views.
expect {
    m1 = update(example(init(0)), 1, "preset save roof")
    m_err = update(m1, 1, "yield 0 20 90")
    m_js = update(m1, 1, "export json")
    m_gr = update(m1, 1, "export graph")
    is_clean_ascii_78(stdio_view(init(0)))
        and is_clean_ascii_78(stdio_view(m1))
        and is_clean_ascii_78(stdio_view(m_err))
        and is_clean_ascii_78(stdio_view(m_js))
        and is_clean_ascii_78(stdio_view(m_gr))
        and sanitize_ascii("ok\u(001b)[31m!\t€") == "ok! ?"
}

## Arcade challenge: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980, grade S); next banks the
## score into a harder, re-dealt set (set 2, seed 1) whose inputs give
## exact answers 1260/2800/35/4500/11/560/10500/6840, and the set
## after that (set 3, seed 2) opens at 90 m2 x 20 mm x 90% = 1620.
## The calculator clears a finished campaign when used again.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 900")
    m3 = update(m2, 1, "answer 1400")
    m4 = update(m3, 1, "answer 25")
    m5 = update(m4, 1, "answer 2700")
    m6 = update(m5, 1, "answer 9")
    m7 = update(m6, 1, "answer 400")
    m8 = update(m7, 1, "answer 7500")
    won = update(m8, 1, "answer 5700")
    harder = update(won, 1, "next")
    h2 = update(harder, 1, "answer 1260")
    h3 = update(h2, 1, "answer 2800")
    h4 = update(h3, 1, "answer 35")
    h5 = update(h4, 1, "answer 4500")
    h6 = update(h5, 1, "answer 11")
    h7 = update(h6, 1, "answer 560")
    h8 = update(h7, 1, "answer 10500")
    won2 = update(h8, 1, "answer 6840")
    third = update(won2, 1, "next")
    t2 = update(third, 1, "answer 1620")
    m1.game_status == 1 and m1.game_set == 0
        and Str.contains(stdio_view(m1), "Buttons: [+] [answer] [hint] [quit] [help]")
        and Str.contains(view(init(0)), "Goal: clear all 8 challenge jobs")
        and Str.contains(view(m1), "Goal: clear all 8 jobs")
        and Str.contains(Commands.arg(display_lines(m1), 1), "yield from 50 m2, 20 mm rain, 90% efficiency")
        and m3.game_score == 285 and m3.game_streak == 2
        and won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "=== CHALLENGE WON ===")
        and Str.contains(view(won), "grade S")
        and snapshot(won) == "game 8 1980 3 3 5700 0 8 2 8 1610 3 3 30 0 7 1 1 0 0 0 2 0"
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and harder.game_status == 1 and harder.game_set == 1
        and harder.game_score == 1980 and harder.game_banked == 1980 and harder.game_lives == 3
        and Str.contains(Commands.arg(display_lines(harder), 1), "yield from 70 m2")
        and Str.contains(stdio_view(won), "Buttons: [next] [challenge] [quit] [help] [reset]")
        and won2.game_status == 2 and won2.game_score == 3960
        and Str.contains(view(won2), "grade S")
        and third.game_set == 2 and third.game_banked == 3960
        and t2.game_level == 2 and t2.game_score == 4085
        and update(won, 1, "yield 50 20 90").game_status == 0
        and is_clean_ascii_78(stdio_view(m1))
        and is_clean_ascii_78(stdio_view(won))
}

## Arcade challenge: nine misses (3 tries x 3 lives) lose the campaign,
## with DANGER on the last life and last try; each lost life re-deals
## the inputs (seed advances, no exact answer revealed for the retry),
## next retries an easier set (already set 1) with fresh inputs,
## and challenge restarts from set 1.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "answer 1")
    m6 = update(m5, 1, "answer 1")
    m7 = update(m6, 1, "answer 1")
    m8 = update(m7, 1, "answer 1")
    m9 = update(m8, 1, "answer 1")
    lost = update(m9, 1, "answer 1")
    retried = update(lost, 1, "next")
    restarted = update(lost, 1, "challenge")
    m3.game_tries == 1 and Str.contains(view(m3), "DANGER: last try")
    and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
    and m4.game_seed == 1 and !Str.contains(m4.message, "900")
    and Str.contains(Commands.arg(display_lines(m4), 1), "yield from 60 m2")
    and m7.game_lives == 1 and Str.contains(view(m7), "DANGER: last life")
    and m9.game_lives == 1 and m9.game_tries == 1
    and Str.contains(m9.message, "DANGER: last try")
    and lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0
    and Str.contains(view(lost), "=== CHALLENGE LOST ===")
    and Str.contains(view(lost), "grade F")
    and snapshot(restore(snapshot(lost))) == snapshot(lost)
    and retried.game_status == 1 and retried.game_set == 0 and retried.game_level == 1
    and retried.game_lives == 3 and retried.game_score == 0 and retried.game_banked == 0
    and retried.game_seed == 3 and restarted.game_seed == 3
    and Str.contains(stdio_view(lost), "Buttons: [next] [challenge] [quit] [help] [reset]")
    and !update(lost, 1, "undo").ok and update(lost, 1, "undo").game_status == 3
    and restarted.game_status == 1 and restarted.game_lives == 3
}

## Arcade challenge: a bare number answers; hints shave 15 each off
## the job award (never free at score 0) and cannot be undone, nor
## can an answer; invalid answers cost no try, next/challenge mid-job
## are refused, the calculator is paused mid-job, and quit/off/
## challenge off all leave the challenge.
expect {
    m1 = update(init(0), 1, "challenge")
    hinted_first = update(m1, 1, "hint")
    paid = update(hinted_first, 1, "answer 900")
    bad = update(m1, 1, "answer banana")
    m2 = update(m1, 1, "900")
    hinted = update(m2, 1, "hint")
    hinted2 = update(hinted, 1, "hint")
    undone = update(hinted2, 1, "undo")
    hinted_first.game_score == 0 and hinted_first.game_hints == 1
        and paid.game_score == 110 and paid.game_level == 2
        and bad.game_tries == 3 and !bad.ok
        and m2.game_level == 2 and m2.game_score == 125 and m2.game_streak == 1
        and hinted.game_score == 125 and hinted.game_hints == 1
        and Str.contains(hinted.message, "Hint 1/3 (-15 from this job's award)")
        and hinted2.game_score == 125 and Str.contains(hinted2.message, "100 x 14")
        and !undone.ok and undone.game_score == 125 and undone.game_hints == 2
        and snapshot(hinted) == "game 2 125 3 3 100 1 1 1 2 125 3 3 100 0 1 1 1 0 0 0 2 0"
        and snapshot(restore(snapshot(hinted))) == snapshot(hinted)
        and restore(snapshot(hinted)).game_score == 125
        and !update(m1, 1, "next").ok and update(m1, 1, "next").game_level == 1
        and !update(m1, 1, "challenge").ok
        and !update(m1, 1, "yield 50 20 90").ok
        and update(m1, 1, "quit").game_status == 0
        and update(m1, 1, "off").game_status == 0
        and update(m1, 1, "challenge off").game_status == 0
        and snapshot(update(m1, 1, "off")) == "game 0 0 3 3 1 0 0 0 0 0 0 0 1 0 0 0 0 0 0 1 0 0"
}

## Arcade challenge: idle snapshot/records stay the legacy calculator
## form, legacy snapshots restore challenge-off, a calculator result
## plus a running challenge round-trips through the snapshot suffix,
## and the older 18-word game record still restores (set 1, banked 0).
expect {
    legacy = restore("yield 50 20 90")
    calc_game = update(update(example(init(0)), 1, "challenge"), 1, "answer 900")
    restored = restore(snapshot(calc_game))
    old_record = restore("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0")
    snapshot(init(0)) == ""
        and snapshot(example(init(0))) == "yield 50.0 20.0 90"
        and lines(example(init(0))) == ["Catchment yield: 900.0 litres"]
        and Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
        and legacy.game_status == 0 and legacy.game_set == 0
        and snapshot(legacy) == "yield 50.0 20.0 90"
        and lines(legacy) == ["Catchment yield: 900.0 litres"]
        and restore("") == init(0)
        and snapshot(calc_game) == "yield 50.0 20.0 90 game 2 125 3 3 100 0 1 1 1 0 3 3 10 0 0 1 1 0 0 0 2 0"
        and snapshot(restored) == snapshot(calc_game)
        and restored.game_level == 2 and restored.game_score == 125
        and display_lines(restored) == display_lines(calc_game)
        and old_record.game_status == 1 and old_record.game_set == 0 and old_record.game_banked == 0
        and snapshot(old_record) == "game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 0 0 0 0 0"
}

## Button-only play: the pick starts on the step grid, so + presses
## plus [answer] clear all 8 jobs (89/13/24/26/8/39/74/189 presses),
## and [answer] alone nine times loses. Every label in every state's
## Buttons row is a verbatim command that works in that state.
expect {
    start = update(init(0), 1, "challenge")
    bumped = update(start, 1, "+")
    j2 = update(press(start, "+", 89), 1, "answer")
    j3 = update(press(j2, "+", 13), 1, "answer")
    j4 = update(press(j3, "+", 24), 1, "answer")
    j5 = update(press(j4, "+", 26), 1, "answer")
    j6 = update(press(j5, "+", 8), 1, "answer")
    j7 = update(press(j6, "+", 39), 1, "answer")
    j8 = update(press(j7, "+", 74), 1, "answer")
    won = update(press(j8, "+", 189), 1, "answer")
    lost = press(start, "answer", 9)
    start.game_pick == 10 and bumped.game_pick == 20
        and Str.contains(stdio_view(bumped), "Buttons: [+] [-] [answer] [hint] [undo] [quit] [help]")
        and update(bumped, 1, "-").game_pick == 10
        and j2.game_level == 2 and j2.game_score == 125
        and won.game_status == 2 and won.game_score == 1980
        and Str.contains(view(won), "grade S")
        and lost.game_status == 3 and lost.game_lives == 0
        and update(init(0), 1, "challenge").ok and update(init(0), 1, "example").ok
        and update(init(0), 1, "help").ok and update(init(0), 1, "reset").ok
        and update(bumped, 1, "+").ok and update(bumped, 1, "-").ok
        and update(bumped, 1, "answer").ok and update(bumped, 1, "hint").ok
        and update(bumped, 1, "undo").ok and update(bumped, 1, "quit").ok
        and update(bumped, 1, "help").ok
        and update(won, 1, "next").ok and update(won, 1, "challenge").ok
        and update(won, 1, "quit").ok and update(won, 1, "help").ok
        and update(won, 1, "reset").ok and update(lost, 1, "next").ok
        and is_clean_ascii_78(stdio_view(bumped))
        and is_clean_ascii_78(stdio_view(won))
}

## Seed, reset and snapshot integrity: a nonzero seed deals different
## inputs, example/help cannot leak or wipe a running job, reset keeps
## the calculator setup while re-dealing, extra words never trigger
## reset/quit, and forged game records restore to the initial state
## while a genuine legacy 20-word win still restores.
expect {
    seeded = update(init(1), 1, "challenge")
    seeded13 = update(init(13), 1, "challenge")
    calc = example(init(0))
    playing = update(update(calc, 1, "challenge"), 1, "answer 900")
    leaked = update(playing, 1, "example")
    helped = update(playing, 1, "help")
    reset = update(playing, 1, "reset")
    redealt = update(reset, 1, "challenge")
    legacy_won = restore("game 8 1980 3 3 5700 0 8 2 8 1610 3 3 1 0 7 1 1 0 0")
    Str.contains(Commands.arg(display_lines(seeded), 1), "yield from 60 m2")
        and update(seeded, 1, "answer 1080").game_level == 2
        and seeded13.game_seed == 1
        and !leaked.ok and leaked.game_status == 1 and leaked.game_level == 2
        and helped.ok and helped.game_status == 1 and helped.game_level == 2
        and reset.ok and reset.game_status == 0
        and snapshot(reset) == "yield 50.0 20.0 90 game 0 0 3 3 1 0 0 0 0 0 0 0 1 0 0 0 0 0 0 1 0 0"
        and lines(reset) == ["Catchment yield: 900.0 litres"]
        and Str.contains(Commands.arg(display_lines(redealt), 1), "yield from 60 m2")
        and !update(playing, 1, "reset now").ok
        and update(playing, 1, "reset now").game_status == 1
        and !update(playing, 1, "quit now").ok
        and !update(playing, 1, "score now").ok
        and !update(playing, 1, "+ now").ok
        and legacy_won.game_status == 2 and legacy_won.game_score == 1980
        and restore("game 8 999999 3 3 5700 0 8 2 0 0 0 0 1 0 0 0 0 0 0 0 2") == init(0)
        and restore("game 8 9999 3 3 5700 0 8 2 0 0 0 0 1 0 0 0 0 0 9999 0 2") == init(0)
        and restore("game 3 1980 3 3 25 0 2 2 0 0 0 0 1 0 0 0 0 0 0 0 2") == init(0)
        and restore("game 1 500 3 3 10 0 0 1 0 0 0 0 1 0 0 0 0 0 0 0 0") == init(0)
        and grade_for(1980) == "S" and grade_for(1949) == "A"
        and grade_for(1700) == "A" and grade_for(1300) == "B" and grade_for(1299) == "C"
        and grade_for(999) == "D" and grade_for(699) == "F"
}

## Undo and invalid input: undo takes back one pick adjustment only,
## a miss or hint is final, the fourth hint is refused (and leaves
## the Buttons row), and out-of-range or stray commands cost no try.
expect {
    start = update(init(0), 1, "challenge")
    bumped = update(update(start, 1, "+"), 1, "+")
    undone = update(bumped, 1, "undo")
    missed = update(start, 1, "answer 1")
    hinted = press(start, "hint", 3)
    bumped.game_pick == 30 and undone.ok and undone.game_pick == 20
        and !update(undone, 1, "undo").ok
        and !Str.contains(stdio_view(undone), "[undo]")
        and missed.game_tries == 2 and !update(missed, 1, "undo").ok
        and update(missed, 1, "undo").game_tries == 2
        and hinted.game_hints == 3 and !update(hinted, 1, "hint").ok
        and !Str.contains(stdio_view(hinted), "[hint]")
        and !update(start, 1, "answer 0").ok
        and update(start, 1, "answer 0").game_tries == 3
        and !update(start, 1, "100000").ok
        and !update(start, 1, "enter").ok
        and update(start, 1, "enter").game_tries == 3
}

## Second pass: hint/miss debt cannot be laundered by quitting or by
## the score floor, a typed off-grid miss snaps the pick back to the
## button grid, and seed-variant answers stay on that grid (job 2 of
## seed 1 is 150 x 14 = 2100, reachable from pick 100 by 20 presses).
expect {
    start = update(init(0), 1, "challenge")
    hinted = press(start, "hint", 3)
    quit = update(hinted, 1, "quit")
    restarted = update(quit, 1, "challenge")
    repaid = update(restarted, 1, "answer 1080")
    missed_first = update(start, 1, "answer 1")
    recovered = update(missed_first, 1, "answer 900")
    offgrid = update(start, 1, "answer 901")
    variant = update(init(1), 1, "challenge")
    v2 = update(variant, 1, "answer 1080")
    v3 = update(press(v2, "+", 20), 1, "answer")
    quit.game_status == 0 and quit.game_debt == 45
        and restarted.game_debt == 45 and restarted.game_seed == 1
        and snapshot(restarted) == "game 1 0 3 3 10 0 0 1 0 0 0 0 1 0 0 0 0 0 0 1 0 45"
        and restore(snapshot(restarted)).game_debt == 45
        and restore(snapshot(quit)).game_debt == 45
        and repaid.game_level == 2 and repaid.game_score == 80 and repaid.game_debt == 0
        and missed_first.game_debt == 10 and missed_first.game_pick == 10
        and recovered.game_level == 2 and recovered.game_score == 90 and recovered.game_debt == 0
        and offgrid.game_pick == 900 and update(offgrid, 1, "answer").game_level == 2
        and v3.game_level == 3 and v3.game_score == 285
}

## Second pass: junk after a win destroys nothing, a forged undo-prev
## record cannot teleport to job 8, an inconsistent streak/lives
## record is rejected, a loss eases one set with the banked score
## capped, and winning after losing a life caps at grade A (1950
## points after repaying 30 of miss debt, never S).
expect {
    m1 = update(init(0), 1, "challenge")
    won = update(update(update(update(update(update(update(update(m1, 1, "answer 900"), 1, "answer 1400"), 1, "answer 25"), 1, "answer 2700"), 1, "answer 9"), 1, "answer 400"), 1, "answer 7500"), 1, "answer 5700")
    junk = update(won, 1, "banana")
    bad_calc = update(won, 1, "yield 0 20 90")
    forged_prev = restore("game 1 0 3 3 20 0 0 1 8 1610 3 3 100 0 7 1 1 0 0 0 1 0")
    forged_streak = restore("game 8 1610 3 3 100 0 0 1 0 0 0 0 1 0 0 0 0 0 0 0 0 0")
    lost_hard = restore("game 8 1980 0 0 1 0 0 3 8 1980 1 1 100 0 0 1 1 1 1980 0 2 0")
    eased = update(lost_hard, 1, "next")
    capped_start = press(m1, "answer", 3)
    # Losing a life changes the deal, not the set: the last roof is
    # 220 m2 at 30 mm and 95%, not the harder set's 240 m2 roof.
    capped = update(update(update(update(update(update(update(update(capped_start, 1, "answer 1080"), 1, "answer 2100"), 1, "answer 30"), 1, "answer 3600"), 1, "answer 10"), 1, "answer 480"), 1, "answer 9000"), 1, "answer 6270")
    won.game_status == 2 and !junk.ok and junk.game_status == 2 and junk.game_score == 1980
        and !bad_calc.ok and bad_calc.game_status == 2 and bad_calc.game_score == 1980
        and forged_prev == init(0) and forged_streak == init(0)
        and lost_hard.game_status == 3 and Str.contains(view(lost_hard), "grade F")
        and eased.game_status == 1 and eased.game_set == 0 and eased.game_banked == 0
        and eased.game_score == 0 and eased.game_seed == 1
        and capped.game_status == 2 and capped.game_lives == 2 and capped.game_score == 1950
        and Str.contains(view(capped), "grade A") and !Str.contains(view(capped), "grade S")
}
