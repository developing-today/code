import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import lib.RocText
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

## Semantic actions mirror the Buttons row exactly: labels are the
## verbatim commands, and actions invalid in the current phase are
## omitted rather than shown dead.
layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", actions_for(model))

actions_for : Model -> List({ id : Str, action : Str, label : Str })
actions_for = |m| {
    if m.game_status == 1 {
        base = [
            { id: "buy", action: "buy", label: "buy" },
            { id: "plus", action: "+", label: "+" },
            { id: "minus", action: "-", label: "-" },
        ]
        with_hint = if m.game_hints < 3 { List.append(base, { id: "hint", action: "hint", label: "hint" }) } else { base }
        with_undo = if pick_undoable(m) { List.append(with_hint, { id: "undo", action: "undo", label: "undo" }) } else { with_hint }
        List.concat(with_undo, [
            { id: "score", action: "score", label: "score" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "help", action: "help", label: "help" },
        ])
    } else if m.game_status == 2 or m.game_status == 3 {
        [
            { id: "next", action: "next", label: "next" },
            { id: "score", action: "score", label: "score" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "help", action: "help", label: "help" },
            { id: "example", action: "example", label: "example" },
            { id: "reset", action: "reset", label: "reset" },
        ]
    } else {
        [
            { id: "play", action: "play", label: "play" },
            { id: "score", action: "score", label: "score" },
            { id: "help", action: "help", label: "help" },
            { id: "example", action: "example", label: "example" },
            { id: "reset", action: "reset", label: "reset" },
        ]
    }
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    canonical = canonical_command(raw)
    if canonical == "reset" {
        reset_model(model)
    } else {
        Commands.dispatch_rows(model, canonical, 160, "GOAL: clear 8 jobs per round by buying the exact box count. play starts; buy <boxes> (or + / - then buy) commits; hint costs award points and stays bought; undo takes back a pick change only; score shows the live score; next after a win starts a harder round on a new layout with your score carried over, after a loss it retries the same round on a new layout; quit leaves the game. Calculator and workspace are locked mid-round. Calculator: use 0 for no extra material or 10 for 10% extra. Round the extra percent to a whole number. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })
    }
}

## The kit matches verbs exactly, so canonicalise the verb (and a known
## workspace subcommand) to lowercase: capitalised or shouted labels
## drive the same commands as lowercase text. Preset names keep case.
## Over-long, multi-line and control-bearing input passes through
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
                lower_second = verb == "preset" or verb == "history" or verb == "pin" or verb == "export"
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

## Reset clears calculation and campaign (workspace kept). Resetting a
## live or finished campaign advances the layout, so a revealed or
## memorised answer set can never be replayed for free.
reset_model : Model -> Model
reset_model = |model| {
    variant = if model.game_status != 0 { (model.game_variant + 1) % 6 } else { model.game_variant % 6 }
    fresh = { ..init(variant), workspace: model.workspace }
    { ..fresh, message: "Reset: campaign and calculation cleared; workspace kept. Layout ${(variant + 1).to_str()}/6. ${help}" }
}

## Calculator and workspace are locked mid-round: they cannot answer,
## rewind, or save-scum the job in progress.
paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: paused during job ${model.game_level.to_str()}/8 - calculator and workspace are locked so they cannot answer or rewind the job. Nothing changed. Buy, hint, undo a pick, score, or quit first." }

Model : {
    length_ft : U64,
    width_ft : U64,
    coverage : U64,
    price : U64,
    extra : U64,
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
    game_round : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    prev_round : U64,
    has_prev : Bool,
    game_variant : U64,
    game_round_start : U64,
}

title = "Floor Pack"
app_id = "floor-pack"
help = "GOAL: clear 8 jobs per round buying the exact boxes. Play with play (buy <n>, + / -, hint, undo a pick, next, quit), or use the calculator: length and width in feet, sq ft per box, price per box and extra percent. Try floor 15 12 20 36.50 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |seed| {
    length_ft: 0,
    width_ft: 0,
    coverage: 0,
    price: 0,
    extra: 0,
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
    game_round: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    prev_round: 1,
    has_prev: Bool.False,
    game_variant: seed % 6,
    game_round_start: 0,
}

example : Model -> Model
example = |model| apply(model, ["floor", "15", "12", "20", "36.50", "10"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "preset" => if model.game_status == 1 { paused(model) } else { handle_preset(model, words) }
    "presets" => if model.game_status == 1 { paused(model) } else { handle_presets(model, words) }
    "history" => if model.game_status == 1 { paused(model) } else { handle_history(model, words) }
    "pin" => if model.game_status == 1 { paused(model) } else { handle_pin(model, words) }
    "compare" => if model.game_status == 1 { paused(model) } else { handle_compare(model, words) }
    "undo" => handle_undo_cmd(model, words)
    "[undo]" => handle_undo_cmd(model, canon_words(words, "undo"))
    "redo" => if model.game_status == 1 { paused(model) } else { handle_redo(model, words) }
    "export" => if model.game_status == 1 { paused(model) } else { handle_export(model, words) }
    "play" => handle_next(model, words)
    "[play]" => handle_next(model, canon_words(words, "play"))
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "[next]" => handle_next(model, canon_words(words, "next"))
    "again" => handle_next(model, words)
    "restart" => handle_next(model, words)
    "buy" => handle_buy(model, words)
    ## [buy] is a button label, not buy <n>: canon_words would turn
    ## "[buy] 4" into a valid counted buy, so refuse any extra word.
    "[buy]" => if List.len(words) == 1 {
        handle_buy(model, ["buy"])
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type [buy] on its own to commit your pick, or buy <n> for a counted buy. Nothing changed; that try was not used." }
    }
    "guess" => handle_buy(model, words)
    "order" => handle_buy(model, words)
    "enter" => handle_buy(model, canon_words(words, "buy"))
    "go" => handle_buy(model, canon_words(words, "buy"))
    "submit" => handle_buy(model, canon_words(words, "buy"))
    "hint" => handle_hint(model, words)
    "[hint]" => handle_hint(model, canon_words(words, "hint"))
    "clue" => handle_hint(model, words)
    "+" => adjust_cmd(model, words, Bool.True)
    "[+]" => adjust_cmd(model, canon_words(words, "+"), Bool.True)
    "up" => adjust_cmd(model, words, Bool.True)
    "arrowup" => adjust_cmd(model, words, Bool.True)
    "right" => adjust_cmd(model, words, Bool.True)
    "[right]" => adjust_cmd(model, canon_words(words, "right"), Bool.True)
    "arrowright" => adjust_cmd(model, words, Bool.True)
    "more" => adjust_cmd(model, words, Bool.True)
    "w" => adjust_cmd(model, words, Bool.True)
    "d" => adjust_cmd(model, words, Bool.True)
    "-" => adjust_cmd(model, words, Bool.False)
    "[-]" => adjust_cmd(model, canon_words(words, "-"), Bool.False)
    "down" => adjust_cmd(model, words, Bool.False)
    "arrowdown" => adjust_cmd(model, words, Bool.False)
    "left" => adjust_cmd(model, words, Bool.False)
    "[left]" => adjust_cmd(model, canon_words(words, "left"), Bool.False)
    "arrowleft" => adjust_cmd(model, words, Bool.False)
    "less" => adjust_cmd(model, words, Bool.False)
    "s" => adjust_cmd(model, words, Bool.False)
    "a" => adjust_cmd(model, words, Bool.False)
    "score" => handle_score(model, words)
    "[score]" => handle_score(model, canon_words(words, "score"))
    "status" => handle_score(model, words)
    "help" => handle_help(model, words)
    "[help]" => handle_help(model, canon_words(words, "help"))
    "?" => handle_help(model, words)
    "how" => handle_help(model, words)
    "goal" => handle_help(model, words)
    "rules" => handle_help(model, words)
    "quit" => handle_quit(model, words)
    "[quit]" => handle_quit(model, canon_words(words, "quit"))
    "stop" => handle_quit(model, words)
    "exit" => handle_quit(model, words)
    "leave" => handle_quit(model, words)
    "reset" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type reset on its own to clear the campaign and calculation. Nothing changed." }
    "[reset]" => if List.len(words) == 1 { reset_model(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type reset on its own to clear the campaign and calculation. Nothing changed." } }
    "example" => { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type example on its own to load the sample calculation. Nothing changed." }
    "[example]" => if List.len(words) == 1 { example(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type example on its own to load the sample calculation. Nothing changed." } }
    _ => if List.len(words) == 1 and is_number_word(Commands.arg(words, 0)) {
        handle_buy(model, ["buy", Commands.arg(words, 0)])
    } else if Commands.arg(words, 0) == "floor" {
        apply(model, words)
    } else {
        unknown_command(model, words)
    }
}

## Aliases canonicalise to one head word but keep every extra word, so
## junk after a bracketed button label is refused, never silently eaten.
## ([buy] is handled above: buy's optional count would make the kept
## extra word a valid argument instead of junk.)
canon_words : List(Str), Str -> List(Str)
canon_words = |words, head| List.concat([head], List.drop_first(words, 1))

## In a campaign undo only takes back a pick change; a finished
## campaign cannot be resurrected, and mid-round undo never falls
## through to the workspace. Idle undo is the workspace undo.
handle_undo_cmd : Model, List(Str) -> Model
handle_undo_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type undo on its own. Nothing changed." }
    } else if model.game_status == 1 {
        game_undo(model)
    } else if model.game_status == 2 or model.game_status == 3 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: the round is over; undo cannot resurrect it. Nothing changed. Type next, quit, or reset." }
    } else {
        handle_undo(model, words)
    }
}

## Every alias above converges on the same handler before any state,
## snapshot or history record is written, so tapes keep one canonical
## move per action however the player typed or tapped it.
adjust_cmd : Model, List(Str), Bool -> Model
adjust_cmd = |model, words, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type + or - on its own to change your pick, then buy to commit it. Nothing changed." }
    } else {
        adjust_pick(model, up)
    }
}

handle_score : Model, List(Str) -> Model
handle_score = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type score on its own to see the live score. Nothing changed." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], message: score_text(model) }
    }
}

handle_quit : Model, List(Str) -> Model
handle_quit = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type quit on its own to leave the game. Nothing changed." }
    } else {
        quit_game(model)
    }
}

handle_help : Model, List(Str) -> Model
handle_help = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type help on its own for the goal and commands. Nothing changed." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], message: "GOAL: clear 8 jobs per round by buying the exact boxes - no shortage, no waste. play starts, + / - (or left/right) sets your pick, buy <n> commits it, hint helps for award points and stays bought, undo takes back a pick change only, score shows the live score, next after a win starts a harder round on a new layout, after a loss it retries the same round on a new layout, quit leaves. Calculator and workspace are locked mid-round. Calculator: floor 15 12 20 36.50 10" }
    }
}

unknown_command : Model, List(Str) -> Model
unknown_command = |model, words| {
    word = Commands.arg(words, 0)
    if word == "" {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: nothing typed - nothing changed. Type play to start a round, help for commands, or floor 15 12 20 36.50 10 for the calculator." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: unknown command '${word}' - nothing changed. Buy with buy <n> or + / - then buy, or type hint, undo, score, or quit." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: unknown command '${word}' - nothing changed. Type play to start a round, help for commands, or floor 15 12 20 36.50 10 for the calculator." }
    }
}

## Word and key aliases above all canonicalise to the same game moves, so
## the tape/history keys (the legacy "floor ..." snapshot) never change.
## Bare numbers buy that many boxes; anything else is an unknown
## command (Portions.amount's invalid sentinel must not route words
## like "banana" into the buy path).
is_number_word : Str -> Bool
is_number_word = |word| {
    bytes = Str.to_utf8(word)
    !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        paused(model)
    } else {
        apply_calc(model, words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    length_ft = Portions.amount(Commands.arg(words, 1), 2)
    width_ft = Portions.amount(Commands.arg(words, 2), 2)
    coverage = Portions.amount(Commands.arg(words, 3), 2)
    price = Portions.amount(Commands.arg(words, 4), 2)
    extra = Portions.amount(Commands.arg(words, 5), 0)
    if Commands.arg(words, 0) != "floor" or List.len(words) != 6 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if length_ft == 0 or length_ft > 99999 or width_ft == 0 or width_ft > 99999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter each dimension from 0.01 to 999.99 feet." }
    } else if coverage == 0 or coverage > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter 0.01 to 9999.99 square feet per box." }
    } else if price > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter a price between $0 and $9999.99 per box." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole percentage from 0 to 100 for cuts." }
    } else {
        ## Using the calculator after a win/loss clears the finished
        ## campaign (layout and round tier kept), so it can never be
        ## used to pre-solve the next round and then resume it.
        base = if model.game_status == 2 or model.game_status == 3 { clear_game(model) } else { model }
        note = if model.game_status == 2 or model.game_status == 3 { " Campaign cleared; type play to start round ${model.game_round.to_str()}/5 fresh." } else { "" }
        next = { ..base, length_ft, width_ft, coverage, price, extra, ok: Bool.True, extra_lines: [], message: "Extra area includes cuts. Total is before tax.${note}" }
        commit_calc(base, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

## Idle snapshots carry layout/round as a trailing "variant V round R"
## suffix (omitted for the legacy variant-0 round-1 state, so old
## snapshots stay byte-identical). Split it off before parsing.
split_meta : List(Str) -> { words : List(Str), variant : U64, round : U64, ok : Bool }
split_meta = |words| {
    n = List.len(words)
    if n >= 4 and Commands.arg(words, n - 4) == "variant" and Commands.arg(words, n - 2) == "round" {
        variant = Portions.amount(Commands.arg(words, n - 3), 0)
        round = Portions.amount(Commands.arg(words, n - 1), 0)
        ok = is_number_word(Commands.arg(words, n - 3)) and variant <= 5 and is_number_word(Commands.arg(words, n - 1)) and round >= 1 and round <= 5
        { words: List.take_first(words, n - 4), variant, round, ok }
    } else {
        { words, variant: 0, round: 1, ok: Bool.True }
    }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        meta = split_meta(Str.split_on(workspace.active.input, " "))
        words = meta.words
        if !meta.ok {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else if List.is_empty(words) {
            { ..init(meta.variant), workspace, game_round: meta.round, prev_round: meta.round, ok: Bool.True, extra_lines: [], message: msg }
        } else if Commands.arg(words, 0) == "game" {
            if game_valid(words, 0) {
                restored = with_game({ ..init(0), workspace }, words, 0)
                { ..restored, workspace, ok: Bool.True, extra_lines: [], message: msg }
            } else {
                { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
            }
        } else {
            length_ft = Portions.amount(Commands.arg(words, 1), 2)
            width_ft = Portions.amount(Commands.arg(words, 2), 2)
            coverage = Portions.amount(Commands.arg(words, 3), 2)
            price = Portions.amount(Commands.arg(words, 4), 2)
            extra = Portions.amount(Commands.arg(words, 5), 0)
            if Commands.arg(words, 0) == "floor" and length_ft != 0 and length_ft <= 99999 and width_ft != 0 and width_ft <= 99999 and coverage != 0 and coverage <= 999999 and price <= 999999 and extra <= 100 and (List.len(words) == 6 or game_valid(words, 6)) {
                base = { ..model, length_ft, width_ft, coverage, price, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
                if List.len(words) == 6 {
                    cleared = clear_game(base)
                    { ..cleared, game_variant: meta.variant, game_round: meta.round, prev_round: meta.round, message: msg }
                } else {
                    restored = with_game(base, words, 6)
                    { ..restored, workspace, ok: Bool.True, extra_lines: [], message: msg }
                }
            } else {
                { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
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

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

## --- Floor Pack challenge -------------------------------------------------
## Eight escalating jobs per round, five escalating rounds. Buy the
## exact whole-box count (cut allowance included): too few leaves floor
## uncovered, too many wastes money. Tries and lives shrink in later
## rounds, hints shave the award, and a win carries the score upward.
## Status: 0 idle, 1 playing, 2 won, 3 lost.

job_length : U64 -> U64
job_length = |level| if level == 1 { 10 } else if level == 2 { 12 } else if level == 3 { 15 } else if level == 4 { 14 } else if level == 5 { 18 } else if level == 6 { 20 } else if level == 7 { 22 } else { 25 }

job_width : U64 -> U64
job_width = |level| if level == 1 { 8 } else if level == 2 { 10 } else if level == 3 { 12 } else if level == 4 { 11 } else if level == 5 { 13 } else if level == 6 { 14 } else if level == 7 { 16 } else { 18 }

job_coverage : U64 -> U64
job_coverage = |level| if level == 1 { 20 } else if level == 2 { 20 } else if level == 3 { 20 } else if level == 4 { 18 } else if level == 5 { 22 } else if level == 6 { 24 } else if level == 7 { 25 } else { 30 }

## Price per box in cents.
job_price : U64 -> U64
job_price = |level| if level == 1 { 3000 } else if level == 2 { 3500 } else if level == 3 { 3650 } else if level == 4 { 4200 } else if level == 5 { 4800 } else if level == 6 { 5500 } else if level == 7 { 6200 } else { 7500 }

job_extra : U64 -> U64
job_extra = |level| if level == 1 { 0 } else if level == 2 { 10 } else if level == 3 { 10 } else if level == 4 { 15 } else if level == 5 { 10 } else if level == 6 { 15 } else if level == 7 { 20 } else { 20 }

## Area to cover in hundredths of a square foot, cut allowance included.
job_needed : U64 -> U64
job_needed = |level| job_length(level) * job_width(level) * (100 + job_extra(level))

job_boxes : U64 -> U64
job_boxes = |level| {
    per_box = job_coverage(level) * 100
    (job_needed(level) + per_box - 1) / per_box
}

## Rounds 1-5 escalate the same eight jobs so a replay is never the
## memorised answer key: rooms grow, the cut allowance rises 5 points
## per round, boxes get pricier, tries drop to 2 from round 3, lives
## drop to 2 from round 4, and awards (and hint costs) scale with the
## round. Winning a round carries the score into the next, harder one;
## round 5 is the max tier and replays at that difficulty.
eff_round : U64 -> U64
eff_round = |round| if round < 1 { 1 } else if round > 5 { 5 } else { round }

## Six layouts (variant = seed % 6, advancing after a win, loss, quit
## or reset) shift room size and cut allowance per job, so the answer
## set is never a memorised fixed key. Variant 0 is the original job
## set: seed-0 hosts and legacy snapshots replay identically.
job_length_v : U64, U64, U64 -> U64
job_length_v = |level, round, variant| job_length(level) + (eff_round(round) - 1) + (if variant % 6 == 0 { 0 } else { (variant % 6 + level) % 3 })

job_width_v : U64, U64, U64 -> U64
job_width_v = |level, round, variant| job_width(level) + eff_round(round) / 2 + (if variant % 6 == 0 { 0 } else { (variant % 6 * 2 + level) % 2 })

job_coverage_v : U64, U64, U64 -> U64
job_coverage_v = |level, _round, _variant| job_coverage(level)

job_price_v : U64, U64, U64 -> U64
job_price_v = |level, round, _variant| job_price(level) + 250 * (eff_round(round) - 1)

job_extra_v : U64, U64, U64 -> U64
job_extra_v = |level, round, variant| job_extra(level) + 5 * (eff_round(round) - 1) + (if variant % 6 == 0 { 0 } else { 5 * ((variant % 6 + level) % 2) })

job_needed_v : U64, U64, U64 -> U64
job_needed_v = |level, round, variant| job_length_v(level, round, variant) * job_width_v(level, round, variant) * (100 + job_extra_v(level, round, variant))

job_boxes_v : U64, U64, U64 -> U64
job_boxes_v = |level, round, variant| {
    per_box = job_coverage_v(level, round, variant) * 100
    (job_needed_v(level, round, variant) + per_box - 1) / per_box
}


job_boxes_r : U64, U64 -> U64
job_boxes_r = |level, round| job_boxes_v(level, round, 0)

## The budget always covers the exact buy, but its headroom varies by
## zero, one or two whole boxes, so dividing budget by price does not
## reveal the exact count.
job_budget_v : U64, U64, U64 -> U64
job_budget_v = |level, round, variant| {
    slack_boxes = (level + variant % 6 + eff_round(round) + 1) % 3
    (job_boxes_v(level, round, variant) + slack_boxes) * job_price_v(level, round, variant) + 500
}


tries_for_round : U64 -> U64
tries_for_round = |round| if eff_round(round) >= 3 { 2 } else { 3 }

lives_for_round : U64 -> U64
lives_for_round = |round| if eff_round(round) >= 4 { 2 } else { 3 }

hint_cost : U64 -> U64
hint_cost = |round| 15 * eff_round(round)

## Award for buying exact right now, hint costs already deducted and
## never below zero however the state was restored.
award_now : Model -> U64
award_now = |m| {
    spare = if m.game_tries > 0 { m.game_tries - 1 } else { 0 }
    streak = if m.game_streak > 8 { 8 } else { m.game_streak }
    gross = eff_round(m.game_round) * (100 * m.game_level + 25 * spare + 10 * streak)
    penalty = hint_cost(m.game_round) * m.game_hints
    if gross > penalty { gross - penalty } else { 0 }
}

## Grade for the round just played, from the points gained in that
## round (score carried in does not inflate it). A loss is always F;
## a scrappy win can still grade D or F, a clean win grades S.
grade_for : Model -> Str
grade_for = |m| {
    gained = if m.game_score > m.game_round_start { m.game_score - m.game_round_start } else { 0 }
    scale = eff_round(m.game_round)
    if m.game_status == 3 {
        "F"
    } else if gained >= 3600 * scale {
        "S"
    } else if gained >= 3000 * scale {
        "A"
    } else if gained >= 2200 * scale {
        "B"
    } else if gained >= 1400 * scale {
        "C"
    } else if gained >= 700 * scale {
        "D"
    } else {
        "F"
    }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_round.to_str()}/5  Layout: ${(m.game_variant % 6 + 1).to_str()}/6  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Exact now: +${award_now(m).to_str()} pts"
} else if m.game_status == 2 {
    "YOU WIN round ${m.game_round.to_str()}/5! Score: ${m.game_score.to_str()}. Grade: ${grade_for(m)}. Type next for the harder round on a new layout - your score carries over."
} else if m.game_status == 3 {
    "GAME OVER in round ${m.game_round.to_str()}/5. Final score: ${m.game_score.to_str()}. Grade: F. Type next to retry this round on a new layout."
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
    prev_round: m.game_round,
    has_prev: Bool.True,
}

## Undo only takes back a pick adjustment. A hint, miss, exact buy or
## lost life reveals information, so refunding it would make hints and
## probing free; those moves clear the undo state instead. The
## pick-only check also refuses forged or legacy undo states whose
## saved fields differ from the live ones in anything but the pick.
pick_undoable : Model -> Bool
pick_undoable = |m| m.has_prev
    and m.game_status == 1
    and m.prev_status == 1
    and m.prev_level == m.game_level
    and m.prev_score == m.game_score
    and m.prev_lives == m.game_lives
    and m.prev_tries == m.game_tries
    and m.prev_hints == m.game_hints
    and m.prev_streak == m.game_streak
    and m.prev_round == m.game_round

game_undo : Model -> Model
game_undo = |m| {
    if pick_undoable(m) {
        back = { ..m,
            game_pick: m.prev_pick,
            has_prev: Bool.False,
            ok: Bool.True,
            extra_lines: [],
            message: "Pick back to ${m.prev_pick.to_str()}.",
        }
        { ..back, message: "Pick back to ${m.prev_pick.to_str()}. ${score_text(back)}" }
    } else {
        { ..m, ok: Bool.False, extra_lines: [], message: "ERROR: nothing to undo - undo only reverses a + / - pick change. Hints and buys reveal information, so they cannot be refunded. Nothing changed." }
    }
}

start_campaign : Model, U64, Bool -> Model
start_campaign = |m, round, carry| {
    tier = eff_round(round)
    score = if carry { m.game_score } else { 0 }
    ## A fresh round after a win or loss moves to a new layout, so the
    ## finished round's answers never replay; play from idle (seed or
    ## post-quit layout) keeps the layout already chosen.
    variant = if m.game_status == 2 or m.game_status == 3 { (m.game_variant + 1) % 6 } else { m.game_variant % 6 }
    tier_note = if tier == 1 {
        "Job 1/8: buy the exact boxes - no shortage, no waste. + / - sets your pick, buy commits it."
    } else {
        "Round ${tier.to_str()}/5 - harder: bigger rooms, more cut allowance, pricier boxes, ${lives_for_round(tier).to_str()} lives, ${tries_for_round(tier).to_str()} tries per job, hints cost ${hint_cost(tier).to_str()} pts. Job 1/8: buy the exact boxes - no shortage, no waste."
    }
    score_note = if carry and score > 0 { " Score carries over: ${score.to_str()}." } else { "" }
    { ..m,
        game_level: 1,
        game_score: score,
        game_lives: lives_for_round(tier),
        game_tries: tries_for_round(tier),
        game_pick: 1,
        game_hints: 0,
        game_streak: if carry and m.game_streak > 8 { 8 } else if carry { m.game_streak } else { 0 },
        game_status: 1,
        game_round: tier,
        prev_round: tier,
        has_prev: Bool.False,
        game_variant: variant,
        game_round_start: score,
        ok: Bool.True,
        extra_lines: [],
        message: "Layout ${(variant + 1).to_str()}/6. ${tier_note}${score_note}",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type play or next on its own to start a round. Nothing changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: finish job ${model.game_level.to_str()}/8 first: buy, hint, undo a pick, or quit. Nothing changed. Next starts a harder round after a win and retries the same round after a loss." }
    } else if model.game_status == 2 and model.game_round >= 5 {
        started = start_campaign(model, 5, Bool.True)
        { ..started, message: "Max tier - replaying round 5/5 at full difficulty. ${started.message}" }
    } else if model.game_status == 2 {
        start_campaign(model, model.game_round + 1, Bool.True)
    } else {
        start_campaign(model, model.game_round, Bool.False)
    }
}

## Clear the campaign but keep the round tier and layout, like quit.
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
    prev_round: m.game_round,
    has_prev: Bool.False,
    game_round_start: 0,
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "ERROR: no game running - nothing changed. Type play to start the 8-job challenge." }
} else {
    variant = (m.game_variant + 1) % 6
    grade_note = if m.game_status == 2 or m.game_status == 3 { " Grade: ${grade_for(m)}." } else { "" }
    { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        has_prev: Bool.False,
        game_variant: variant,
        game_round_start: 0,
        ok: Bool.True,
        extra_lines: [],
        message: "Left round ${m.game_round.to_str()}/5 at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}.${grade_note} Type play to start that round again on layout ${(variant + 1).to_str()}/6, reset for round 1, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type play first, then + / - sets your pick. Nothing changed." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: pick stays at ${model.game_pick.to_str()} box(es); the pick range is 1 to 99. Nothing changed." }
        } else {
            cost = pick * job_price_v(model.game_level, model.game_round, model.game_variant)
            budget = job_budget_v(model.game_level, model.game_round, model.game_variant)
            warning = if cost > budget { " Warning: that is over the $${hundredths(budget)} budget - trim it with -." } else { "" }
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                extra_lines: [],
                message: "Pick: ${pick.to_str()} box(es) = $${hundredths(cost)} (budget $${hundredths(budget)}). Buy to commit, undo to take the pick back.${warning}",
            }
        }
    }
}

hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    round = m.game_round
    variant = m.game_variant
    area = job_length_v(level, round, variant) * job_width_v(level, round, variant)
    if which == 1 {
        "Hint 1/3: the room is ${job_length_v(level, round, variant).to_str()} x ${job_width_v(level, round, variant).to_str()} = ${area.to_str()} sq ft."
    } else if which == 2 {
        "Hint 2/3: with +${job_extra_v(level, round, variant).to_str()}% for cuts you must cover ${hundredths(job_needed_v(level, round, variant))} sq ft."
    } else {
        "Hint 3/3: divide ${hundredths(job_needed_v(level, round, variant))} sq ft by ${job_coverage_v(level, round, variant).to_str()} sq ft per box and round up."
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type hint on its own. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type play first; hints belong to a running job. Nothing changed." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: no hints left on this job (3/3 already bought). Nothing changed. Buy, adjust the pick, or quit." }
    } else {
        hints = model.game_hints + 1
        { ..model,
            game_hints: hints,
            has_prev: Bool.False,
            ok: Bool.True,
            extra_lines: [],
            message: "${hint_text(model, hints)} Each hint takes ${hint_cost(model.game_round).to_str()} points off this job's award and stays bought.",
        }
    }
}

handle_buy : Model, List(Str) -> Model
handle_buy = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: type play to start a job, then buy the exact box count. Nothing changed." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: buy 1 to 99 boxes: buy <n>, or + / - then buy. Nothing changed; that try was not used." }
    } else if List.len(words) == 2 and !is_number_word(Commands.arg(words, 1)) {
        { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: buy 1 to 99 boxes: buy <n>, or + / - then buy. Nothing changed; that try was not used." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "ERROR: buy 1 to 99 boxes: buy <n>, or + / - then buy. Nothing changed; that try was not used." }
        } else {
            settle_buy(model, pick)
        }
    }
}

settle_buy : Model, U64 -> Model
settle_buy = |model, pick| {
    level = model.game_level
    round = model.game_round
    exact = job_boxes_v(level, round, model.game_variant)
    if pick == exact {
        award = award_now(model)
        score = model.game_score + award
        if level >= 8 {
            next_round = round + 1
            next_note = if round >= 5 {
                "Type next to replay max round 5/5 on a new layout with your score carried over, or reset to clear."
            } else {
                "Type next for harder round ${next_round.to_str()}/5 on a new layout - your score carries over - or reset to clear."
            }
            won = { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: if model.game_streak >= 8 { 8 } else { model.game_streak + 1 },
                game_status: 2,
                has_prev: Bool.False,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} boxes for $${hundredths(exact * job_price_v(level, round, model.game_variant))}! +${award.to_str()} points. YOU WIN round ${round.to_str()}/5 with ${score.to_str()} points!",
            }
            { ..won, message: "${won.message} Grade: ${grade_for(won)}. ${next_note}" }
        } else {
            next_level = level + 1
            { ..model,
                game_level: next_level,
                game_pick: pick,
                game_score: score,
                game_tries: tries_for_round(round),
                game_hints: 0,
                game_streak: if model.game_streak >= 8 { 8 } else { model.game_streak + 1 },
                has_prev: Bool.False,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} boxes for $${hundredths(exact * job_price_v(level, round, model.game_variant))}! +${award.to_str()} points. Job ${next_level.to_str()}/8 is bigger; your pick starts at ${pick.to_str()} - adjust with + / - and check the budget.",
            }
        }
    } else {
        tries = if model.game_tries > 0 { model.game_tries - 1 } else { 0 }
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        ## Direction and rough distance only: an exact shortfall or
        ## waste figure would hand over the exact count after one miss.
        gap = if pick < exact { exact - pick } else { pick - exact }
        closeness = if gap == 1 { "close" } else { "well off" }
        miss = if pick < exact {
            "Too few (${closeness}): floor would stay uncovered."
        } else {
            "Too many (${closeness}): money wasted on boxes you do not need."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            danger = if tries == 1 { " DANGER: last try - a miss costs a life; hint is still available." } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                has_prev: Bool.False,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or buy a new count.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries_for_round(round),
                game_streak: 0,
                game_lives: lives,
                has_prev: Bool.False,
                ok: Bool.True,
                extra_lines: [],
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
                has_prev: Bool.False,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} Out of tries and out of lives - the exact count was ${exact.to_str()}. GAME OVER in round ${round.to_str()}/5 with ${score.to_str()} points. Grade: F. Type next to retry this round on a new layout or reset to clear.",
            }
        }
    }
}

## State-aware Buttons row: every [label] is a command that works
## verbatim when tapped in that state, and actions invalid in the
## current phase are omitted instead of shown dead.
button_row : Model -> Str
button_row = |m| {
    if m.game_status == 1 {
        hint_part = if m.game_hints < 3 { " [hint]" } else { "" }
        undo_part = if pick_undoable(m) { " [undo]" } else { "" }
        "Buttons: [buy] [+] [-]${hint_part}${undo_part} [score] [quit] [help]"
    } else if m.game_status == 2 or m.game_status == 3 {
        "Buttons: [next] [score] [quit] [help] [example] [reset]"
    } else {
        "Buttons: [play] [score] [help] [example] [reset]"
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        round = m.game_round
        variant = m.game_variant
        cost = m.game_pick * job_price_v(level, round, variant)
        budget = job_budget_v(level, round, variant)
        head = [
            "Round ${round.to_str()}/5  Layout ${(variant % 6 + 1).to_str()}/6  Job ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "GOAL: buy the exact boxes - clear 8 jobs. Exact now: +${award_now(m).to_str()} pts.",
            "Room ${job_length_v(level, round, variant).to_str()} x ${job_width_v(level, round, variant).to_str()} ft - ${job_coverage_v(level, round, variant).to_str()} sq ft/box - $${hundredths(job_price_v(level, round, variant))}/box - +${job_extra_v(level, round, variant).to_str()}% cuts",
            "Budget $${hundredths(budget)}. Pick: ${m.game_pick.to_str()} box(es) = $${hundredths(cost)}. Buy the exact count!",
        ]
        with_budget = if cost > budget { List.append(head, "Warning: over budget - trim the pick with -.") } else { head }
        with_try = if m.game_tries == 1 { List.append(with_budget, "DANGER: last try on this job - a miss costs a life.") } else { with_budget }
        if m.game_lives == 1 {
            List.append(with_try, "DANGER: last life - running out of tries ends the round.")
        } else {
            with_try
        }
    } else if m.game_status == 2 {
        next_note = if m.game_round >= 5 {
            "Type next to replay max round 5/5 on a new layout (score carries), reset to clear."
        } else {
            next_round = m.game_round + 1
            "Type next for harder round ${next_round.to_str()}/5 on a new layout (score carries), reset to clear."
        }
        [
            "YOU WIN round ${m.game_round.to_str()}/5! Cleared 8/8 jobs. Score: ${m.game_score.to_str()}. Grade: ${grade_for(m)}.",
            next_note,
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER in round ${m.game_round.to_str()}/5 on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}. Grade: F.",
            "Type next to retry this round on a new layout, or reset to clear back to round 1.",
        ]
    } else if m.game_round > 1 {
        [
            "GOAL: clear 8 jobs - buy the exact boxes, no shortage, no waste.",
            "Round ${m.game_round.to_str()}/5 tier kept, layout ${(m.game_variant % 6 + 1).to_str()}/6. Type play to start it, reset for round 1.",
        ]
    } else {
        [
            "GOAL: clear 8 jobs - buy the exact boxes, no shortage, no waste.",
            "Type play to start layout ${(m.game_variant % 6 + 1).to_str()}/6. Calculator: floor 15 12 20 36.50 10",
        ]
    }
}

## What every host shows: game status, then calculator/workspace rows
## (suppressed mid-round so a stale result cannot answer the job),
## then the state-aware Buttons row every host drives verbatim.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row(m))
}

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

area_text : U64 -> Str
area_text = |n| {
    base = hundredths(n / 100)
    if n % 100 == 0 { base } else { "${base}${RocText.zero_pad(n % 100, 2)}" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.coverage == 0 {
        []
    } else {
        area = m.length_ft * m.width_ft
        per_box = m.coverage * 100
        denominator = per_box * 100
        boxes = (area * (100 + m.extra) + denominator - 1) / denominator
        spare = boxes * per_box - area
        buy = if boxes == 1 { "Buy 1 box" } else { "Buy ${boxes.to_str()} boxes" }
        [
            buy,
            "Total: $${hundredths(boxes * m.price)}",
            "Floor area: ${area_text(area)} sq ft",
            "Extra area: ${area_text(spare)} sq ft",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Retain area in ten-thousandths of a square foot until after the cut allowance.
## Even the maximum price times the most boxes stays below 2e14 cents.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
    }
}

## Legacy snapshots stay exactly "floor ..." (or "" with no calculation
## on the legacy layout/round). A running/finished campaign appends one
## "game ..." record carrying score, lives, tries, pick, hints, streak,
## status and the pick-undo state, so host saves and workspace presets
## restore the whole game. Round, undo-round, layout and round-start
## fields are additive at the end: older records omit them and restore
## as round 1 / layout 1, then re-save in the current form.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag} ${m.game_round.to_str()} ${m.prev_round.to_str()} ${(m.game_variant % 6).to_str()} ${m.game_round_start.to_str()}"
}

game_valid : List(Str), U64 -> Bool
game_valid = |words, start| {
    level = Portions.amount(Commands.arg(words, start + 1), 0)
    score = Portions.amount(Commands.arg(words, start + 2), 0)
    lives = Portions.amount(Commands.arg(words, start + 3), 0)
    tries = Portions.amount(Commands.arg(words, start + 4), 0)
    pick = Portions.amount(Commands.arg(words, start + 5), 0)
    hints = Portions.amount(Commands.arg(words, start + 6), 0)
    streak = Portions.amount(Commands.arg(words, start + 7), 0)
    status = Portions.amount(Commands.arg(words, start + 8), 0)
    prev_level = Portions.amount(Commands.arg(words, start + 9), 0)
    prev_score = Portions.amount(Commands.arg(words, start + 10), 0)
    prev_lives = Portions.amount(Commands.arg(words, start + 11), 0)
    prev_tries = Portions.amount(Commands.arg(words, start + 12), 0)
    prev_pick = Portions.amount(Commands.arg(words, start + 13), 0)
    prev_hints = Portions.amount(Commands.arg(words, start + 14), 0)
    prev_streak = Portions.amount(Commands.arg(words, start + 15), 0)
    prev_status = Portions.amount(Commands.arg(words, start + 16), 0)
    prev_flag = Portions.amount(Commands.arg(words, start + 17), 0)
    round = Portions.amount(Commands.arg(words, start + 18), 0)
    prev_round = Portions.amount(Commands.arg(words, start + 19), 0)
    variant = Portions.amount(Commands.arg(words, start + 20), 0)
    round_start = Portions.amount(Commands.arg(words, start + 21), 0)
    eff = eff_round(round)
    current = List.len(words) == start + 22
    ## Legacy records end at the undo flag (round 1, layout 1); the
    ## rounds form appends round/undo-round; the current form appends
    ## layout and round-start score. All three restore; a current
    ## record must also be a reachable state: lives/tries within the
    ## round's allowance, score gain within what the jobs cleared so
    ## far can pay, and an undo state that is one real move behind.
    (List.len(words) == start + 18
        or (List.len(words) == start + 20 and round >= 1 and round <= 5 and prev_round >= 1 and prev_round <= 5)
        or (current and round >= 1 and round <= 5 and prev_round >= 1 and prev_round <= 5 and variant <= 5 and round_start <= 9999999))
        and Commands.arg(words, start) == "game"
        and level >= 1 and level <= 8 and score <= 9999999
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99
        and hints <= 3 and streak <= 999 and status >= 1 and status <= 3
        and prev_level <= 8 and prev_score <= 9999999
        and prev_lives <= 3 and prev_tries <= 3
        and prev_pick >= 1 and prev_pick <= 99
        and prev_hints <= 3 and prev_streak <= 999
        and prev_status <= 3 and prev_flag <= 1
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or (level == 8 and lives >= 1 and tries >= 1))
        and (status != 3 or (lives == 0 and tries == 0))
        and (prev_flag == 0 or (prev_status == 1 and prev_level >= 1 and prev_lives >= 1 and prev_tries >= 1))
        and (!current or (lives <= lives_for_round(eff) or status == 3))
        and (!current or tries <= tries_for_round(eff) or status == 3)
        and (!current or round_start <= score + 1000)
        and (!current or score <= round_start + eff * (600 * level + 1000))
        and (prev_flag == 0 or prev_score <= score + 10)
        and (prev_flag == 0 or prev_level == level or prev_level + 1 == level)
        and (prev_flag == 0 or prev_lives == lives or prev_lives == lives + 1)
        and (prev_flag == 0 or List.len(words) == start + 18 or prev_round == round)
}

with_game : Model, List(Str), U64 -> Model
with_game = |m, words, start| {
    streak_raw = Portions.amount(Commands.arg(words, start + 7), 0)
    prev_streak_raw = Portions.amount(Commands.arg(words, start + 15), 0)
    applied = { ..m,
        game_level: Portions.amount(Commands.arg(words, start + 1), 0),
        game_score: Portions.amount(Commands.arg(words, start + 2), 0),
        game_lives: Portions.amount(Commands.arg(words, start + 3), 0),
        game_tries: Portions.amount(Commands.arg(words, start + 4), 0),
        game_pick: Portions.amount(Commands.arg(words, start + 5), 0),
        game_hints: Portions.amount(Commands.arg(words, start + 6), 0),
        game_streak: if streak_raw > 8 { 8 } else { streak_raw },
        game_status: Portions.amount(Commands.arg(words, start + 8), 0),
        game_round: if List.len(words) >= start + 20 { Portions.amount(Commands.arg(words, start + 18), 0) } else { 1 },
        prev_level: Portions.amount(Commands.arg(words, start + 9), 0),
        prev_score: Portions.amount(Commands.arg(words, start + 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, start + 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, start + 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, start + 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, start + 14), 0),
        prev_streak: if prev_streak_raw > 8 { 8 } else { prev_streak_raw },
        prev_status: Portions.amount(Commands.arg(words, start + 16), 0),
        prev_round: if List.len(words) >= start + 20 { Portions.amount(Commands.arg(words, start + 19), 0) } else { 1 },
        has_prev: Portions.amount(Commands.arg(words, start + 17), 0) == 1,
        game_variant: if List.len(words) >= start + 22 { Portions.amount(Commands.arg(words, start + 20), 0) } else { 0 },
        game_round_start: if List.len(words) >= start + 22 { Portions.amount(Commands.arg(words, start + 21), 0) } else { 0 },
        ok: Bool.True,
        extra_lines: [],
    }
    { ..applied, message: score_text(applied) }
}

snapshot : Model -> Str
snapshot = |m| {
    base = if m.coverage == 0 { "" } else {
        "floor ${hundredths(m.length_ft)} ${hundredths(m.width_ft)} ${hundredths(m.coverage)} ${hundredths(m.price)} ${m.extra.to_str()}"
    }
    if m.game_status == 0 {
        if m.game_variant % 6 == 0 and m.game_round == 1 {
            base
        } else if base == "" {
            "variant ${(m.game_variant % 6).to_str()} round ${m.game_round.to_str()}"
        } else {
            "${base} variant ${(m.game_variant % 6).to_str()} round ${m.game_round.to_str()}"
        }
    } else if base == "" {
        game_text(m)
    } else {
        "${base} ${game_text(m)}"
    }
}

restore : Str -> Model
restore = |text| {
    meta = split_meta(Str.split_on(text, " "))
    words = meta.words
    base_text = Str.join_with(words, " ")
    if !meta.ok {
        init(0)
    } else if List.is_empty(words) {
        { ..init(meta.variant), game_round: meta.round, prev_round: meta.round }
    } else if Commands.arg(words, 0) == "game" and game_valid(words, 0) {
        with_game(init(0), words, 0)
    } else if Commands.arg(words, 0) == "floor" and game_valid(words, 6) {
        length_ft = Portions.amount(Commands.arg(words, 1), 2)
        width_ft = Portions.amount(Commands.arg(words, 2), 2)
        coverage = Portions.amount(Commands.arg(words, 3), 2)
        price = Portions.amount(Commands.arg(words, 4), 2)
        extra = Portions.amount(Commands.arg(words, 5), 0)
        if length_ft != 0 and length_ft <= 99999 and width_ft != 0 and width_ft <= 99999 and coverage != 0 and coverage <= 999999 and price <= 999999 and extra <= 100 {
            next = { ..init(0), length_ft, width_ft, coverage, price, extra, ok: Bool.True, extra_lines: [], message: "Extra area includes cuts. Total is before tax." }
            with_game(commit_calc(init(0), next), words, 6)
        } else {
            update(init(0), 1, base_text)
        }
    } else if Commands.arg(words, 0) == "floor" {
        restored = update(init(meta.variant), 1, base_text)
        { ..restored, game_variant: meta.variant, game_round: meta.round, prev_round: meta.round }
    } else {
        init(0)
    }
}

## Oracles: whole packages, exact coverage and one fraction past the boundary.
expect lines(example(init(0))) == ["Buy 10 boxes", "Total: $365.00", "Floor area: 180.00 sq ft", "Extra area: 20.00 sq ft"]
expect lines(restore("floor 0.01 0.01 0.01 2 0")) == ["Buy 1 box", "Total: $2.00", "Floor area: 0.0001 sq ft", "Extra area: 0.0099 sq ft"]
expect lines(restore("floor 1 1 1 0 0")) == ["Buy 1 box", "Total: $0.00", "Floor area: 1.00 sq ft", "Extra area: 0.00 sq ft"]
expect lines(restore("floor 1 1 1 2 1")) == ["Buy 2 boxes", "Total: $4.00", "Floor area: 1.00 sq ft", "Extra area: 1.00 sq ft"]
expect lines(restore("floor 1.25 0.80 1.25 2 25")) == ["Buy 1 box", "Total: $2.00", "Floor area: 1.00 sq ft", "Extra area: 0.25 sq ft"]
expect !restore("floor 1 1 0 4 0").ok
expect !restore("floor 1 1 10000 4 0").ok
expect !restore("floor 1 1 1 0.005 0").ok
expect !restore("floor 1 1 1 10000 0").ok
expect !restore("floor 1000 1 1 2 0").ok
expect !restore("floor 1 0 1 2 0").ok
expect !restore("floor 1 1 1 2 101").ok
expect !restore("floor 1 1 1 2 0.5").ok
expect !restore("floor 1 1").ok
expect snapshot(restore("floor 1 2 3 4 5")) == "floor 1.00 2.00 3.00 4.00 5"
expect snapshot(update(example(init(0)), 1, "floor bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "floor bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Floor Pack")
expect Str.contains(records(example(init(0))), "$365.00")
expect Str.contains(stdio_view(example(init(0))), "Buy 10 boxes")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "preset save den")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load den")
    m6 = update(m5, 1, "preset del den")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "floor 10.00 10.00 20.00 30.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "den:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load den").ok
        and restore("floor 15 12 20 36.50 10") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 floor 15.00 12.00 20.00 36.50 10")
        and Str.contains(Commands.arg(lines(h), 1), "#1 floor 10.00 10.00 20.00 30.00 0")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "floor 10.00 10.00 20.00 30.00 0"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "floor 10.00 10.00 20.00 30.00 0"
        and r2.ok and snapshot(r2) == "floor 15.00 12.00 20.00 36.50 10"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save hall")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:floor-pack:preset:hall")
}

## Game oracle: the eight jobs escalate and their exact counts are stable.
expect [job_boxes(1), job_boxes(2), job_boxes(3), job_boxes(4), job_boxes(5), job_boxes(6), job_boxes(7), job_boxes(8)] == [4, 7, 10, 10, 12, 14, 17, 18]

## Game oracle: a clean playthrough wins round 1, then next starts the
## harder round 2 with the score and streak carried over.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 4")
    m3 = update(m2, 1, "buy 7")
    m4 = update(m3, 1, "buy 10")
    m5 = update(m4, 1, "buy 10")
    m6 = update(m5, 1, "buy 12")
    m7 = update(m6, 1, "buy 14")
    m8 = update(m7, 1, "buy 17")
    won = update(m8, 1, "buy 18")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m2.game_score == 150
        and won.game_status == 2 and won.game_score == 4280 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Grade: S")
        and Str.contains(view(won), "Buttons: [next] [score] [quit] [help] [example] [reset]")
        and Str.contains(view(m1), "Buttons: [buy] [+] [-] [hint] [score] [quit] [help]")
        and Str.contains(stdio_view(m1), "Job 1/8")
        and again.game_status == 1 and again.game_level == 1 and again.game_round == 2 and again.game_variant == 1 and again.game_score == 4280 and again.game_lives == 3
}

## Game oracle: nine misses burn three lives and lose; next retries fresh.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "buy 1")
    m2 = update(m1, 1, "buy 1")
    m3 = update(m2, 1, "buy 1")
    m4 = update(m3, 1, "buy 1")
    m5 = update(m4, 1, "buy 1")
    m6 = update(m5, 1, "buy 1")
    m7 = update(m6, 1, "buy 1")
    m8 = update(m7, 1, "buy 1")
    lost = update(m8, 1, "buy 1")
    retry = update(lost, 1, "next")
    m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "Grade: F")
        and retry.game_status == 1 and retry.game_round == 1 and retry.game_variant == 1 and retry.game_lives == 3 and retry.game_score == 0
}

## Game oracle: key/word aliases, pick-only undo (hints and misses are
## never refunded), bare-number buy, refused next mid-job, and invalid
## buys that do not spend a try. Score math: the miss's -10 floors at
## 0, then exact pays 100 + 25 for the one spare try - 15 for the
## bought hint = 110.
expect {
    m1 = update(init(0), 1, "start")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "w")
    m4 = update(m3, 1, "down")
    m5 = update(m4, 1, "d")
    m6 = update(m5, 1, "left")
    m6u = update(m6, 1, "undo")
    m7 = update(m6, 1, "hint")
    m8 = update(m7, 1, "undo")
    m9 = update(m8, 1, "guess 3")
    m10 = update(m9, 1, "undo")
    bad = update(m9, 1, "buy 0")
    bad2 = update(m9, 1, "buy abc")
    refused = update(m9, 1, "next")
    done = update(m9, 1, "4")
    m6.game_pick == 2 and m6u.game_pick == 3
        and m7.game_hints == 1 and Str.contains(m7.message, "80 sq ft")
        and !m8.ok and m8.game_hints == 1 and m8.game_pick == 2
        and m9.game_tries == 2 and Str.contains(m9.message, "Too few (close)")
        and !m10.ok and m10.game_tries == 2 and m10.game_hints == 1
        and !bad.ok and bad.game_tries == 2 and !bad2.ok and bad2.game_tries == 2
        and !refused.ok and refused.game_level == 1
        and done.game_level == 2 and done.game_score == 110
}

## Game oracle: overbuying warns about waste and budget; hints cap at
## three and shave the award (100 + 25 for the spare try - 45 = 80).
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 5")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    m6 = update(m5, 1, "hint")
    done = update(m6, 1, "buy 4")
    m2.game_tries == 2 and Str.contains(m2.message, "Too many (close)")
        and Str.contains(view(m2), "Warning: over budget")
        and m6.game_hints == 3 and !m6.ok and Str.contains(m6.message, "no hints left")
        and done.game_level == 2 and done.game_score == 80
}

## Game oracle: snapshot round-trips game-only and calculator+game states
## (undo state included); corrupt game records and quit fall back cleanly.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "buy 1")
    g_snap = snapshot(g2)
    g_back = restore(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "buy 1")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot(h3)
    h_back = restore(h_snap)
    h_undone = update(h_back, 1, "undo")
    quit = update(h1, 1, "quit")
    Str.starts_with(g_snap, "floor 15.00 12.00 20.00 36.50 10 game 1 ")
        and snapshot(g_back) == g_snap and g_back.game_tries == 2
        and Str.starts_with(h_snap, "game 1 ") and snapshot(h_back) == h_snap
        and h_back.game_hints == 1 and !h_undone.ok and h_undone.game_hints == 1
        and restore("game 9 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and quit.game_status == 0 and snapshot(quit) == "variant 1 round 1"
        and Str.contains(update(quit, 1, "score").message, "No game running")
}

## Game oracle: harder rounds change the exact counts, so a replay is
## never the memorised round-1 answer key.
expect {
    [job_boxes_r(1, 2), job_boxes_r(2, 2), job_boxes_r(3, 2), job_boxes_r(4, 2), job_boxes_r(5, 2), job_boxes_r(6, 2), job_boxes_r(7, 2), job_boxes_r(8, 2)] == [6, 9, 12, 12, 14, 16, 20, 21]
        and [job_boxes_r(1, 5), job_boxes_r(2, 5), job_boxes_r(3, 5), job_boxes_r(4, 5), job_boxes_r(5, 5), job_boxes_r(6, 5), job_boxes_r(7, 5), job_boxes_r(8, 5)] == [9, 13, 18, 18, 20, 22, 27, 28]
}

## Game oracle: winning round 1 and typing next plays round 2 to
## completion on the next layout at double awards (streak capped at
## 8); next then opens round 3 with 2 tries.
expect {
    a1 = update(init(0), 1, "play")
    a2 = update(a1, 1, "buy 4")
    a3 = update(a2, 1, "buy 7")
    a4 = update(a3, 1, "buy 10")
    a5 = update(a4, 1, "buy 10")
    a6 = update(a5, 1, "buy 12")
    a7 = update(a6, 1, "buy 14")
    a8 = update(a7, 1, "buy 17")
    won1 = update(a8, 1, "buy 18")
    b1 = update(won1, 1, "next")
    b2 = update(b1, 1, "buy 7")
    b3 = update(b2, 1, "buy 9")
    b4 = update(b3, 1, "buy 14")
    b5 = update(b4, 1, "buy 15")
    b6 = update(b5, 1, "buy 15")
    b7 = update(b6, 1, "buy 18")
    b8 = update(b7, 1, "buy 23")
    won2 = update(b8, 1, "buy 22")
    c1 = update(won2, 1, "next")
    b1.game_round == 2 and b1.game_variant == 1 and b1.game_score == 4280 and b1.game_streak == 8
        and Str.contains(view(b1), "Round 2/5")
        and b2.game_level == 2 and b2.game_pick == 7 and b2.game_score == 4740
        and Str.contains(view(b2), "Exact now: +660 pts")
        and won2.game_status == 2 and won2.game_score == 13560 and won2.game_streak == 8
        and Str.contains(view(won2), "Grade: S")
        and c1.game_round == 3 and c1.game_variant == 2 and c1.game_tries == 2 and c1.game_lives == 3 and c1.game_score == 13560
}

## Game oracle: losing retries the same round from zero; quitting
## keeps the tier so play restarts that round, not round 1.
expect {
    lost = restore("game 3 500 0 0 1 0 0 3 0 0 0 0 1 0 0 0 0 2 2")
    retry = update(lost, 1, "next")
    playing = restore("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 2 2")
    quit = update(playing, 1, "quit")
    again = update(quit, 1, "play")
    lost.game_status == 3 and lost.game_round == 2
        and retry.game_status == 1 and retry.game_round == 2 and retry.game_level == 1
        and retry.game_score == 0 and retry.game_variant == 1 and retry.game_lives == 3 and retry.game_tries == 3
        and quit.game_status == 0 and quit.game_round == 2 and snapshot(quit) == "variant 1 round 2"
        and again.game_status == 1 and again.game_round == 2 and again.game_variant == 1 and again.game_score == 0
}

## Game oracle: a pre-rounds legacy game record restores as round 1
## (undo state included) and re-saves with the additive fields, while
## a corrupt undo state or round falls back to a fresh model.
expect {
    legacy = restore("game 1 0 3 2 1 0 0 1 1 0 3 3 1 0 0 1 1")
    undone = update(legacy, 1, "undo")
    legacy.game_status == 1 and legacy.game_round == 1 and legacy.game_variant == 0 and legacy.game_tries == 2
        and snapshot(legacy) == "game 1 0 3 2 1 0 0 1 1 0 3 3 1 0 0 1 1 1 1 0 0"
        and !undone.ok and undone.game_tries == 2
        and restore("game 1 0 3 2 1 0 0 1 1 0 3 0 1 0 0 1 1") == init(0)
        and restore("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 9 1") == init(0)
}

## Game oracle: button/arrow aliases drive the same moves, help states
## the goal, and illegal input explains itself without changing state.
expect {
    m1 = update(init(0), 1, "[play]")
    m2 = update(m1, 1, "arrowright")
    m3 = update(m2, 1, "[right]")
    m4 = update(m3, 1, "[left]")
    m5 = update(m4, 1, "[score]")
    help_m = update(m5, 1, "help")
    m1.game_status == 1 and m4.game_pick == 2
        and m5.ok and Str.contains(m5.message, "Exact now: +150 pts")
        and Str.contains(help_m.message, "GOAL:")
}

## Game oracle: unknown/arity/illegal input explains itself.
expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    unknown = update(m5, 1, "banana")
    unknown.ok == Bool.False and unknown.game_pick == 2
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    unknown = update(m5, 1, "banana")
    Str.contains(unknown.message, "ERROR: unknown command 'banana'")
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    unknown = update(m5, 1, "banana")
    unknown.game_score == m5.game_score and unknown.game_tries == m5.game_tries
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    arity = update(m5, 1, "score please")
    arity.ok == Bool.False
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    bare_bad = update(m5, 1, "100")
    bare_bad.ok == Bool.False and bare_bad.game_tries == 3
        and Str.contains(bare_bad.message, "buy 1 to 99")
}

expect {
    idle_bare = update(init(0), 1, "7")
    idle_bare.ok == Bool.False and Str.contains(idle_bare.message, "type play")
}

expect {
    m5 = update(update(init(0), 1, "play"), 1, "right")
    adjust_arity = update(m5, 1, "+ 3")
    adjust_arity.ok == Bool.False and adjust_arity.game_pick == 2
}

## Game oracle: the danger line combines over-budget, last-try and
## last-life warnings, and round-3 hints use the scaled room and cost.
expect {
    danger = restore("game 1 0 1 1 99 0 0 1 0 0 0 0 1 0 0 0 0 3 3")
    hinted = update(danger, 1, "hint")
    Str.contains(view(danger), "Round 3/5")
        and Str.contains(view(danger), "GOAL: buy the exact boxes")
        and Str.contains(view(danger), "Warning: over budget")
        and Str.contains(view(danger), "DANGER: last try")
        and Str.contains(view(danger), "DANGER: last life")
        and hinted.game_hints == 1
        and Str.contains(hinted.message, "12 x 9 = 108 sq ft")
        and Str.contains(hinted.message, "45 points")
}

## Game oracle: winning the max tier replays round 5 at full
## difficulty (2 lives, 2 tries) with score and streak carried over.
expect {
    won5 = restore("game 8 20000 2 2 28 0 40 2 0 0 0 0 1 0 0 0 0 5 5")
    next5 = update(won5, 1, "next")
    won5.game_status == 2 and won5.game_round == 5
        and next5.game_status == 1 and next5.game_round == 5 and next5.game_level == 1
        and next5.game_score == 20000 and next5.game_streak == 8
        and next5.game_lives == 2 and next5.game_tries == 2
        and Str.contains(next5.message, "Max tier")
}

## Game oracle: button-only playthrough wins round 1 using only the
## verbatim [label] commands the Buttons row shows in that state.
expect {
    m01 = update(init(0), 1, "[play]")
    m02 = update(m01, 1, "[+]")
    m03 = update(m02, 1, "[+]")
    m04 = update(m03, 1, "[+]")
    m05 = update(m04, 1, "[buy]")
    m06 = update(m05, 1, "[+]")
    m07 = update(m06, 1, "[+]")
    m08 = update(m07, 1, "[+]")
    m09 = update(m08, 1, "[buy]")
    m10 = update(m09, 1, "[+]")
    m11 = update(m10, 1, "[+]")
    m12 = update(m11, 1, "[+]")
    m13 = update(m12, 1, "[buy]")
    m14 = update(m13, 1, "[buy]")
    m15 = update(m14, 1, "[+]")
    m16 = update(m15, 1, "[+]")
    m17 = update(m16, 1, "[buy]")
    m18 = update(m17, 1, "[+]")
    m19 = update(m18, 1, "[+]")
    m20 = update(m19, 1, "[buy]")
    m21 = update(m20, 1, "[+]")
    m22 = update(m21, 1, "[+]")
    m23 = update(m22, 1, "[+]")
    m24 = update(m23, 1, "[buy]")
    m25 = update(m24, 1, "[+]")
    won = update(m25, 1, "[buy]")
    Str.contains(view(init(0)), "Buttons: [play] [score] [help] [example] [reset]")
        and won.game_status == 2 and won.game_score == 4280
        and Str.contains(view(won), "Grade: S")
}

## Game oracle: button-only losing path grades F; [next] retries the
## same round on a new layout, and capitalised labels also work.
expect {
    m0 = update(init(0), 1, "[Play]")
    m1 = update(m0, 1, "[buy]")
    m2 = update(m1, 1, "[buy]")
    m3 = update(m2, 1, "[buy]")
    m4 = update(m3, 1, "[buy]")
    m5 = update(m4, 1, "[buy]")
    m6 = update(m5, 1, "[buy]")
    m7 = update(m6, 1, "[buy]")
    m8 = update(m7, 1, "[buy]")
    lost = update(m8, 1, "[buy]")
    retry = update(lost, 1, "[next]")
    m0.game_status == 1 and lost.game_status == 3
        and Str.contains(view(lost), "Grade: F")
        and retry.game_status == 1 and retry.game_round == 1 and retry.game_variant == 1
}

## Game oracle: the seed chooses the layout (seed 0 is the legacy set),
## the layout survives snapshot/restore, and quit/reset advance it so a
## revealed set never replays.
expect {
    seeded = update(init(1), 1, "play")
    seeded_back = restore(snapshot(seeded))
    quit = update(seeded, 1, "quit")
    replay = update(quit, 1, "play")
    reset = update(seeded, 1, "reset")
    job_boxes_v(1, 1, 0) == 4 and job_boxes_v(1, 1, 1) == 6
        and seeded.game_variant == 1 and seeded_back.game_variant == 1
        and snapshot(seeded_back) == snapshot(seeded)
        and quit.game_variant == 2 and replay.game_variant == 2
        and job_boxes_v(1, 1, replay.game_variant) != job_boxes_v(1, 1, 1)
        and reset.game_status == 0 and reset.game_variant == 2 and reset.game_round == 1
        and restore("variant 3 round 2").game_variant == 3
        and restore("variant 3 round 2").game_round == 2
        and restore("floor 10.00 10.00 20.00 30.00 0 variant 2 round 3").game_variant == 2
}

## Game oracle: calculator and workspace are locked mid-round, so a
## stale result, history, preset, export or redo can neither answer
## nor rewind the job; every refusal changes nothing.
expect {
    m1 = update(example(init(0)), 1, "play")
    calc = update(m1, 1, "floor 10 8 20 30 0")
    ex = update(m1, 1, "example")
    preset = update(m1, 1, "preset save den")
    hist = update(m1, 1, "history")
    expo = update(m1, 1, "export csv")
    redo = update(m1, 1, "redo")
    pin = update(m1, 1, "pin a")
    cmp = update(m1, 1, "compare")
    !calc.ok and !ex.ok and !preset.ok and !hist.ok and !expo.ok and !redo.ok and !pin.ok and !cmp.ok
        and calc.game_level == 1 and calc.game_tries == 3 and snapshot(calc) == snapshot(m1)
        and snapshot(preset) == snapshot(m1) and snapshot(hist) == snapshot(m1)
        and Str.contains(calc.message, "ERROR:")
}

## Game oracle: junk and extra arguments are loud errors with zero
## state change, including after bracketed button labels.
expect {
    m1 = update(init(0), 1, "play")
    a = update(m1, 1, "[buy] 4")
    b = update(m1, 1, "[reset] now")
    c = update(m1, 1, "reset now")
    d = update(m1, 1, "enter 4 extra")
    e = update(m1, 1, "buy 4.0")
    f = update(m1, 1, "hint please")
    g = update(m1, 1, "[hint] please")
    h = update(m1, 1, "example please")
    !a.ok and !b.ok and !c.ok and !d.ok and !e.ok and !f.ok and !g.ok and !h.ok
        and a.game_tries == 3 and b.game_status == 1 and c.game_status == 1
        and snapshot(a) == snapshot(m1) and snapshot(e) == snapshot(m1)
        and Str.contains(a.message, "ERROR:")
}

## Game oracle: losing a life keeps bought hints, hides the exact
## count, and does not set the pick to it; the budget does not divide
## down to the exact count on every job.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "buy 1")
    m4 = update(m3, 1, "buy 1")
    m5 = update(m4, 1, "buy 1")
    m5.game_lives == 2 and m5.game_tries == 3 and m5.game_hints == 1
        and m5.game_pick == 1 and Str.contains(m5.message, "exact count stays hidden")
        and job_budget_v(2, 1, 0) / job_price_v(2, 1, 0) != job_boxes_v(2, 1, 0)
        and job_budget_v(3, 1, 0) / job_price_v(3, 1, 0) != job_boxes_v(3, 1, 0)
        and job_budget_v(1, 1, 0) >= job_boxes_v(1, 1, 0) * job_price_v(1, 1, 0)
}

## Game oracle: forged current-form snapshots cannot mint score,
## lives or tries beyond the round, and a forged undo state cannot
## refund a hint; legacy forms still restore (covered above).
expect {
    minted = restore("game 1 999999 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 1 1 0 0")
    fat = restore("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 5 5 0 0")
    forged = restore("game 1 0 3 3 1 1 0 1 1 0 3 3 1 0 0 1 1 1 1 0 0")
    undone = update(forged, 1, "undo")
    minted == init(0) and fat == init(0)
        and forged.game_status == 1 and forged.game_hints == 1
        and !undone.ok and undone.game_hints == 1
}

## Game oracle: using the calculator after a win clears the finished
## campaign instead of pre-solving the next round, and it works again
## as a plain tool between campaigns.
expect {
    won = restore("game 8 4280 3 3 18 0 8 2 0 0 0 0 1 0 0 0 0 1 1 0 0")
    calc = update(won, 1, "floor 10 8 20 30 0")
    won.game_status == 2 and Str.contains(view(won), "Grade: S")
        and calc.ok and calc.game_status == 0 and calc.game_score == 0
        and Str.contains(calc.message, "Campaign cleared")
        and lines(calc) == ["Buy 4 boxes", "Total: $120.00", "Floor area: 80.00 sq ft", "Extra area: 0.00 sq ft"]
}
