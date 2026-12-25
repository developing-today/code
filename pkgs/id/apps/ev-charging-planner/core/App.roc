import kit.Commands
import kit.Panel
import shared.Portions
import circuits.Runtime
import util.Workspace
import util.WorkspaceModes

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

ViewMode : [
    Calc,
    Ascii,
    Circuit,
    Presets,
    History,
    Compare,
    Challenge,
    Export([Csv, Md, Json, Graph]),
]

## Arcade challenge state. Status: 0 idle, 1 playing, 2 won, 3 lost.
## Kind: 0 charge time (minutes), 1 charge cost (cents), 2 range added (km).
## Score is kept as points minus debt so a hint can take the live score
## below zero without signed arithmetic; prev is a stack of encoded states
## (see encode_challenge) powering challenge undo.
ChallengeState : {
    status : U64,
    round : U64,
    score_points : U64,
    score_debt : U64,
    streak : U64,
    tries : U64,
    hint_used : Bool,
    kind : U64,
    scenario : U64,
    answer : U64,
    grade : Str,
    prev : List(Str),
    ## Difficulty easing earned by losses: the effective difficulty
    ## round is round - ease, so a loss holds the level steady on a
    ## fresh board while a win advances it (and burns ease faster).
    ease : U64,
}

ChargeParams : {
    battery : U64,
    from_pct : U64,
    to_pct : U64,
    kw : U64,
    tariff : U64,
    efficiency : U64,
}

## challenge_last records whether the last mutating move was a challenge
## move, so undo takes back the thing the player just did (challenge move
## vs calculator/workspace move) instead of always hijacking workspace undo.
Model : {
    params : Try(ChargeParams, [Empty]),
    circuit_lines : List(Str),
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
    seed : U64,
    challenge : ChallengeState,
    challenge_last : Bool,
}

title = "EV Charging Time & Cost Planner"
app_id = "ev-charging-planner"
help = "Enter charge 60 20 80 7.4 30 5 for battery kWh, from and to percent, charger kW, tariff cents per kWh and efficiency in km per kWh."
workspace_help = "Workspace: preset save/load/del/defaults, presets, history [clear], pin a|b [seq], pins clear, compare, undo, redo, ascii, need <min> <kw> [eff], charger <kwh> <min> [eff], export csv|md|json|graph."
challenge_help = "Challenge (arcade): challenge/next/hint/undo/reset/help plus restart/quit, case-insensitive; the Buttons row is state-aware and every label works typed verbatim, e.g. [Hint]. challenge/restart start a fresh seeded game (calculator kept but paused during play so it cannot reveal the answer), reset clears the game preserving the calculator (reset all clears everything), answer with a plain number to the nearest minute/cent/km or guess <number> [matching unit]. 3 tries/lives, correct +100 plus 10 per streak (bonus capped at +50), hint -25 once per round, skipping mid-round -25, net debt (capped at 100) carries into a fresh game across reset/quit/restart/restore so it cannot be laundered, goal 300 completes the campaign; a win escalates the level and a loss eases it on a fresh board; grades run S/A/B/C/D with F on a loss; undo reverses navigation only and never refunds a guess, hint, win, or loss; levels rise every 3 rounds with less round numbers."

## State-aware button row: every label shown works typed verbatim
## (brackets included) or as the plain command. Undo is only offered
## when it would reverse navigation, never when it would refund a
## guess/hint/win/loss, and Next becomes Skip while a round is live.
button_row : Model -> Str
button_row = |model| {
    undo_part = if challenge_undo_available(model) { " [Undo]" } else { "" }
    if model.challenge.status == 1 {
        hint_part = if model.challenge.hint_used { "" } else { " [Hint]" }
        "Buttons:${hint_part} [Skip]${undo_part} [Reset] [Help]"
    } else if model.challenge.status == 2 or model.challenge.status == 3 {
        "Buttons: [Next] [Restart] [Reset] [Help]"
    } else if List.is_empty(model.challenge.prev) {
        "Buttons: [Challenge] [Help]"
    } else {
        "Buttons: [Challenge]${undo_part} [Reset] [Help]"
    }
}

challenge_goal : U64
challenge_goal = 300

## Net hint/skip debt carried into a fresh game, capped so a deep
## hole is bounded but reset/quit/restart can never launder it away.
challenge_debt_cap : U64
challenge_debt_cap = 100

carried_debt : ChallengeState -> U64
carried_debt = |c|
    if c.score_debt > c.score_points {
        net = c.score_debt - c.score_points
        if net > challenge_debt_cap { challenge_debt_cap } else { net }
    } else {
        0
    }

debt_note : U64 -> Str
debt_note = |carried|
    if carried > 0 { "; debt of ${carried.to_str()} pts carries into the next game" } else { "" }

effective_round : ChallengeState -> U64
effective_round = |c|
    if c.round > c.ease { c.round - c.ease } else { 1 }

## Undo history is bounded; the oldest navigation steps fall off.
push_prev : List(Str), Str -> List(Str)
push_prev = |prev, encoded| {
    next = List.append(prev, encoded)
    if List.len(next) > 64 { List.drop_first(next, List.len(next) - 64) } else { next }
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: panel_lines(model), message: model.message, ok: model.ok }

## Lines plus the button row, so every surface (view, stdio, records)
## shows it; with no challenge live the score/goal line is added too
## (live challenge lines already carry it).
panel_lines : Model -> List(Str)
panel_lines = |model|
    if model.challenge.status == 0 {
        List.concat(lines(model), [challenge_status_line(model), button_row(model)])
    } else {
        List.concat(lines(model), [button_row(model)])
    }

## Guarantee the score/goal line and button row survive panel rendering.
ensure_challenge_footer : Model, Str -> Str
ensure_challenge_footer = |model, text|
    if Str.contains(text, button_row(model)) and Str.contains(text, "Challenge Score:") {
        text
    } else if Str.contains(text, button_row(model)) {
        "${text}\n${challenge_status_line(model)}"
    } else if Str.contains(text, "Challenge Score:") {
        "${text}\n${button_row(model)}"
    } else {
        "${text}\n${challenge_status_line(model)}\n${button_row(model)}"
    }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| ensure_challenge_footer(model, Panel.with_help(panel(model), "Try an example, challenge, or help (presets, history, compare, undo/redo, ascii, export)"))

stdio_view : Model -> Str
stdio_view = |model| sanitize_ascii_lines(ensure_challenge_footer(model, Panel.text(panel(model))), 78)

records : Model -> Str
records = |model| ensure_challenge_footer(model, Panel.records(panel(model)))

idle_challenge : ChallengeState
idle_challenge = {
    status: 0,
    round: 0,
    score_points: 0,
    score_debt: 0,
    streak: 0,
    tries: 3,
    hint_used: Bool.False,
    kind: 0,
    scenario: 0,
    answer: 0,
    grade: "-",
    prev: [],
    ease: 0,
}

init : U64 -> Model
init = |seed| {
    params: Err(Empty),
    circuit_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: "${help} Type challenge for arcade mode.",
    ok: Bool.True,
    seed,
    challenge: idle_challenge,
    challenge_last: Bool.False,
}

help_text : Str
help_text = "Use charge for a charging session. ${help} ${workspace_help} ${challenge_help}"

## Challenge commands, their aliases, plain-number answers, and the
## case-insensitive heads of existing commands are handled here; everything
## else goes to Commands.dispatch exactly as before.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = tokenize(raw)
    head = strip_button_brackets(lower_ascii(Commands.arg(words, 0)))
    count = List.len(words)
    playing = model.challenge.status == 1
    round_over = model.challenge.status == 2 or model.challenge.status == 3
    if count == 0 {
        if round_over {
            { ..model, ok: Bool.False, message: "ERROR: round over. Type next for another round, restart for a fresh game, or help." }
        } else if playing {
            { ..model, ok: Bool.False, message: "Answer with a plain number (${challenge_unit(model.challenge.kind)}), or use hint/next/undo/help." }
        } else {
            Commands.dispatch(model, raw, 400, help_text, { reset: init, example, apply })
        }
    } else if head == "challenge" or head == "play" or head == "game" or head == "arcade" or head == "start" or head == "quiz" or head == "race" {
        if count == 1 or (count == 2 and lower_ascii(Commands.arg(words, 1)) == "start") {
            challenge_start(model)
        } else if count == 2 and lower_ascii(Commands.arg(words, 1)) == "help" {
            { ..model, ok: Bool.True, message: challenge_help }
        } else {
            { ..model, ok: Bool.False, message: "Usage: challenge" }
        }
    } else if head == "next" or head == "skip" or head == "continue" {
        if count == 1 { challenge_next(model) } else { { ..model, ok: Bool.False, message: "Usage: next" } }
    } else if head == "hint" or head == "clue" {
        if count == 1 { challenge_hint(model) } else { { ..model, ok: Bool.False, message: "Usage: hint" } }
    } else if head == "undo" or head == "back" {
        if count != 1 {
            { ..model, ok: Bool.False, message: "Usage: undo" }
        } else if !List.is_empty(model.challenge.prev) and (model.challenge_last or !Workspace.can_undo(model.workspace)) {
            challenge_undo(model)
        } else if model.challenge.status != 0 {
            { ..model, ok: Bool.False, message: "Nothing to undo here: undo reverses navigation only and never refunds a guess, hint, win, or loss. Use skip/next, reset, or restart." }
        } else {
            dispatched = Commands.dispatch(model, canonical_command(words, head), 400, help_text, { reset: init, example, apply })
            { ..dispatched, challenge_last: Bool.False }
        }
    } else if head == "reset" {
        if count == 2 and lower_ascii(Commands.arg(words, 1)) == "all" {
            played = model.challenge.status != 0 or !List.is_empty(model.challenge.prev) or model.challenge.score_debt > 0
            fresh_seed = if played { hash_mix(model.seed, model.challenge.round + List.len(model.challenge.prev) + model.challenge.score_points + model.challenge.score_debt, 31) + 1 } else { model.seed }
            carried = carried_debt(model.challenge)
            cleared = init(fresh_seed)
            { ..cleared, challenge: { ..idle_challenge, score_debt: carried }, message: "Full reset: calculator and workspace cleared${debt_note(carried)}. Type challenge for arcade mode." }
        } else if count != 1 {
            { ..model, ok: Bool.False, message: "Usage: reset [all]" }
        } else if model.challenge.status != 0 {
            challenge_reset(model)
        } else {
            challenge_reset_idle(model)
        }
    } else if head == "restart" {
        if count == 1 { challenge_start(model) } else { { ..model, ok: Bool.False, message: "Usage: restart" } }
    } else if head == "quit" or head == "exit" or head == "stop" {
        if count == 1 { challenge_quit(model) } else { { ..model, ok: Bool.False, message: "Usage: quit" } }
    } else if head == "help" or head == "?" or head == "h" or head == "commands" or head == "menu" {
        if count == 1 {
            { ..model, ok: Bool.True, message: help_text }
        } else if count == 2 and lower_ascii(Commands.arg(words, 1)) == "challenge" {
            { ..model, ok: Bool.True, message: challenge_help }
        } else {
            { ..model, ok: Bool.False, message: "Usage: help" }
        }
    } else if head == "guess" or head == "answer" {
        guess_shaped = count == 2 or (count == 3 and is_unit_word(lower_ascii(Commands.arg(words, 2))))
        if !guess_shaped {
            { ..model, ok: Bool.False, message: "Usage: guess <plain number> [matching unit]; no try used." }
        } else if playing {
            challenge_guess(model, Commands.arg(words, 1), if count == 3 { lower_ascii(Commands.arg(words, 2)) } else { "" })
        } else if model.challenge.status == 0 {
            { ..model, ok: Bool.False, message: "No challenge yet. Type challenge to start." }
        } else {
            { ..model, ok: Bool.False, message: "Round over. Type next for a harder round." }
        }
    } else if count == 1 and is_plain_number(Commands.arg(words, 0)) {
        if playing {
            challenge_guess(model, Commands.arg(words, 0), "")
        } else if round_over {
            { ..model, ok: Bool.False, message: "ERROR: round over. Type next for another round." }
        } else {
            Commands.dispatch(model, raw, 400, help_text, { reset: init, example, apply })
        }
    } else if count == 2 and is_plain_number(Commands.arg(words, 0)) and is_unit_word(lower_ascii(Commands.arg(words, 1))) {
        if playing {
            challenge_guess(model, Commands.arg(words, 0), lower_ascii(Commands.arg(words, 1)))
        } else if round_over {
            { ..model, ok: Bool.False, message: "ERROR: round over. Type next for another round." }
        } else {
            Commands.dispatch(model, raw, 400, help_text, { reset: init, example, apply })
        }
    } else if is_known_head(head) {
        if model.challenge.status != 0 {
            { ..model, ok: Bool.False, message: "Calculator paused during the challenge so it cannot reveal the answer (no try used). Finish, skip, quit, or reset first; your calculator setup is preserved." }
        } else {
            dispatched = Commands.dispatch(model, canonical_command(words, head), 400, help_text, { reset: init, example, apply })
            if is_mutating_head(head) or (head == "history" and count == 2 and lower_ascii(Commands.arg(words, 1)) == "clear") { { ..dispatched, challenge_last: Bool.False } } else { dispatched }
        }
    } else if playing {
        { ..model, ok: Bool.False, message: "Answer with a plain number (${challenge_unit(model.challenge.kind)}), or use hint/next/undo/help." }
    } else if round_over {
        { ..model, ok: Bool.False, message: "Round over. Type next for a harder round, restart for a fresh game, or help." }
    } else {
        Commands.dispatch(model, raw, 400, help_text, { reset: init, example, apply })
    }
}

is_known_head : Str -> Bool
is_known_head = |head|
    head == "charge" or head == "need" or head == "charger" or head == "preset" or head == "presets" or head == "history" or head == "pin" or head == "pins" or head == "compare" or head == "undo" or head == "redo" or head == "ascii" or head == "export" or head == "example"

## Heads that mutate calculator/workspace state; view-only heads
## (presets/history/compare/ascii/export) leave undo precedence alone.
is_mutating_head : Str -> Bool
is_mutating_head = |head|
    head == "charge" or head == "need" or head == "charger" or head == "preset" or head == "pin" or head == "pins" or head == "redo" or head == "example"

is_unit_word : Str -> Bool
is_unit_word = |word|
    word == "min" or word == "mins" or word == "minute" or word == "minutes" or word == "cent" or word == "cents" or word == "km" or word == "kilometres" or word == "kilometers"

## Lowercase the command head (and a known subcommand word) while preserving
## argument case, e.g. preset names.
canonical_command : List(Str), Str -> Str
canonical_command = |words, head| {
    subcommand_heads = head == "preset" or head == "history" or head == "pin" or head == "pins" or head == "export"
    if subcommand_heads and List.len(words) >= 2 {
        Str.join_with(List.concat([head, lower_ascii(Commands.arg(words, 1))], List.drop_first(words, 2)), " ")
    } else {
        Str.join_with(List.concat([head], List.drop_first(words, 1)), " ")
    }
}

tokenize : Str -> List(Str)
tokenize = |raw| {
    bytes = List.map(Str.to_utf8(raw), |b| if b == 9 or b == 10 or b == 13 { 32 } else { b })
    parts = Str.split_on(Str.from_utf8_lossy(bytes), " ")
    List.fold(parts, [], |acc, part| if Str.is_empty(part) { acc } else { List.append(acc, part) })
}

lower_ascii : Str -> Str
lower_ascii = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(bytes)
}

## Button labels typed verbatim, e.g. [Hint], drive the same command
## as the plain word.
strip_button_brackets : Str -> Str
strip_button_brackets = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) > 2 and Str.starts_with(text, "[") and (List.get(bytes, List.len(bytes) - 1) ?? 0) == 93 {
        Str.from_utf8_lossy(List.take_first(List.drop_first(bytes, 1), List.len(bytes) - 2))
    } else {
        text
    }
}

## An explicit unit must match the round kind; a mismatched unit is
## explained and never consumes a try.
unit_matches : U64, Str -> Bool
unit_matches = |kind, unit|
    if Str.is_empty(unit) {
        Bool.True
    } else if kind == 0 {
        unit == "min" or unit == "mins" or unit == "minute" or unit == "minutes"
    } else if kind == 1 {
        unit == "cent" or unit == "cents"
    } else {
        unit == "km" or unit == "kilometres" or unit == "kilometers"
    }

## Plain numbers: digits with at most one decimal point and one decimal
## digit, e.g. 240 or 240.0 (an optional leading + is allowed).
is_plain_number : Str -> Bool
is_plain_number = |token| {
    bytes = Str.to_utf8(token)
    List.len(bytes) <= 18 and plain_number_bytes(bytes, 0, 0, 0, 0)
}

plain_number_bytes : List(U8), U64, U64, U64, U64 -> Bool
plain_number_bytes = |bytes, idx, digits, dots, frac_digits|
    if idx >= List.len(bytes) {
        digits > 0 and (dots == 0 or frac_digits == 1)
    } else {
        b = List.get(bytes, idx) ?? 0
        if idx == 0 and b == 43 {
            plain_number_bytes(bytes, idx + 1, digits, dots, frac_digits)
        } else if b >= 48 and b <= 57 {
            if dots == 0 {
                plain_number_bytes(bytes, idx + 1, digits + 1, dots, frac_digits)
            } else {
                plain_number_bytes(bytes, idx + 1, digits + 1, dots, frac_digits + 1)
            }
        } else if b == 46 and dots == 0 and digits > 0 {
            plain_number_bytes(bytes, idx + 1, digits, 1, frac_digits)
        } else {
            Bool.False
        }
    }

example : Model -> Model
example = |model| apply(model, ["charge", "60", "20", "80", "7.4", "30", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => match Commands.arg(words, 0) {
        "charge" => apply_charge(model, words)
        "need" => apply_need(model, words)
        "charger" => apply_charger(model, words)
        _ => { ..model, ok: Bool.False, message: "Try charge 60 20 80 7.4 30 5." }
    }
}

parse_charge : List(Str) -> Try(ChargeParams, Str)
parse_charge = |words| {
    battery = Portions.amount(Commands.arg(words, 1), 1)
    from_pct = Portions.amount(Commands.arg(words, 2), 0)
    to_pct = Portions.amount(Commands.arg(words, 3), 0)
    kw = Portions.amount(Commands.arg(words, 4), 1)
    tariff = Portions.amount(Commands.arg(words, 5), 0)
    efficiency = Portions.amount(Commands.arg(words, 6), 1)
    if Commands.arg(words, 0) != "charge" or List.len(words) != 7 {
        Err("Enter charge, then battery kWh, from and to percent, charger kW, tariff cents per kWh and km per kWh.")
    } else if battery == Portions.invalid or battery < 1 or battery > 10000 {
        Err("Enter a battery size above 0 and at most 1000 kWh, up to one decimal place.")
    } else if from_pct == Portions.invalid or from_pct > 100 or to_pct == Portions.invalid or to_pct > 100 or from_pct >= to_pct {
        Err("Enter a from percent below the to percent, both from 0 to 100, whole numbers only.")
    } else if kw == Portions.invalid or kw < 1 {
        Err("Enter a charger power above 0 kW, up to one decimal place.")
    } else if tariff == Portions.invalid or tariff > 10000 {
        Err("Enter a tariff from 0 to 10000 cents per kWh, whole numbers only.")
    } else if efficiency == Portions.invalid or efficiency < 1 {
        Err("Enter an efficiency above 0 km per kWh, up to one decimal place.")
    } else {
        Ok({ battery, from_pct, to_pct, kw, tariff, efficiency })
    }
}

format_charge_cmd : ChargeParams -> Str
format_charge_cmd = |p|
    "charge ${decimal1(p.battery)} ${p.from_pct.to_str()} ${p.to_pct.to_str()} ${decimal1(p.kw)} ${p.tariff.to_str()} ${decimal1(p.efficiency)}"

apply_charge : Model, List(Str) -> Model
apply_charge = |model, words| match parse_charge(words) {
    Err(msg) => { ..model, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_charge_cmd(p)
        summary = compact_summary(p)
        ws = Workspace.finish_calculation(model.workspace, "charge", { input, summary })
        {
            ..model,
            params: Ok(p),
            workspace: ws,
            mode: Calc,
            ok: Bool.True,
            message: "Charge plan computed.",
        }
    }
}

## --- Arcade challenge mode -------------------------------------------------
## Seeded, escalating rounds built from the calculator's own math: charge
## time (minutes), charge cost (cents), and range added (km) rotate from a
## seed-chosen starting kind, the scenario table progresses by round, and a
## seed/round hash jitters battery, charger, tariff, and efficiency so no
## seed shares another seed's answers and no round repeats verbatim when
## the table wraps. Levels rise every 3 rounds (tier capped at 5), widening
## the jitter and lifting battery/tariff. Answers are whole numbers to the
## nearest minute/cent/km. 3 tries/lives per round; a correct answer scores
## 100 plus 10 per current streak (bonus capped at +50), a hint costs 25
## from the live score, and next banks the score into the next round. The
## calculator/workspace is paused while a game is live so it cannot be used
## as an oracle, and undo reverses navigation only, never a guess or hint.

scenario_params : U64 -> ChargeParams
scenario_params = |idx|
    if idx == 0 {
        { battery: 600, from_pct: 20, to_pct: 80, kw: 90, tariff: 30, efficiency: 50 }
    } else if idx == 1 {
        { battery: 480, from_pct: 25, to_pct: 75, kw: 60, tariff: 29, efficiency: 65 }
    } else if idx == 2 {
        { battery: 750, from_pct: 10, to_pct: 70, kw: 90, tariff: 24, efficiency: 56 }
    } else if idx == 3 {
        { battery: 550, from_pct: 20, to_pct: 90, kw: 77, tariff: 18, efficiency: 60 }
    } else if idx == 4 {
        { battery: 640, from_pct: 15, to_pct: 85, kw: 112, tariff: 25, efficiency: 50 }
    } else if idx == 5 {
        { battery: 820, from_pct: 20, to_pct: 80, kw: 82, tariff: 35, efficiency: 50 }
    } else if idx == 6 {
        { battery: 720, from_pct: 10, to_pct: 85, kw: 108, tariff: 31, efficiency: 55 }
    } else if idx == 7 {
        { battery: 900, from_pct: 10, to_pct: 90, kw: 144, tariff: 42, efficiency: 45 }
    } else if idx == 8 {
        { battery: 880, from_pct: 15, to_pct: 90, kw: 132, tariff: 38, efficiency: 45 }
    } else if idx == 9 {
        { battery: 1000, from_pct: 5, to_pct: 85, kw: 160, tariff: 33, efficiency: 48 }
    } else if idx == 10 {
        { battery: 960, from_pct: 20, to_pct: 95, kw: 120, tariff: 45, efficiency: 50 }
    } else {
        { battery: 1100, from_pct: 10, to_pct: 80, kw: 154, tariff: 49, efficiency: 40 }
    }

## Bounded hash mixing: inputs are reduced first so every product stays
## far inside U64 for any seed/round a snapshot could carry.
hash_mix : U64, U64, U64 -> U64
hash_mix = |seed, round, salt| {
    seed_mod = seed % 999983
    round_mod = round % 99991
    salt_mod = salt % 99991
    (seed_mod * 48271 + round_mod * 69621 + salt_mod * 40503 + seed_mod * round_mod * 97 + round_mod * round_mod * 31) % 999983
}

hash_step : U64, U64 -> U64
hash_step = |value, salt| (value * 48271 + salt * 40503 + 12345) % 999983

challenge_tier : U64 -> U64
challenge_tier = |round| {
    tier = if round <= 1 { 0 } else { (round - 1) / 3 }
    if tier > 5 { 5 } else { tier }
}

## Scenario code packs the table index (round progression) with the
## seed/round jitter hash, so a stored state can be re-derived and
## checked exactly when a snapshot is restored.
scenario_code_for : U64, U64 -> U64
scenario_code_for = |seed, round|
    if round == 0 { 0 } else { (round - 1) % 12 + 12 * hash_mix(seed, round, 17) }

kind_for : U64, U64 -> U64
kind_for = |seed, round|
    if round == 0 { 0 } else { (hash_mix(seed, 0, 5) % 3 + round - 1) % 3 }

jitter_value : U64, U64, U64 -> U64
jitter_value = |base, hash, half| {
    delta = hash % (2 * half + 1)
    if delta >= half {
        base + delta - half
    } else if base > half - delta {
        base - (half - delta)
    } else {
        1
    }
}

jitter_stepped : U64, U64, U64, U64 -> U64
jitter_stepped = |base, hash, half, step| {
    delta = hash % (2 * half + 1)
    if delta >= half {
        base + (delta - half) * step
    } else {
        base - (half - delta) * step
    }
}

challenge_params_for : U64, U64 -> ChargeParams
challenge_params_for = |scenario, round| {
    base = scenario_params(scenario % 12)
    tier = challenge_tier(round)
    h1 = hash_step(scenario / 12, 11)
    h2 = hash_step(h1, 13)
    h3 = hash_step(h2, 19)
    h4 = hash_step(h3, 23)
    {
        battery: jitter_stepped(base.battery + 20 * tier, h1, 2 + tier, 20),
        from_pct: base.from_pct,
        to_pct: base.to_pct,
        kw: jitter_value(base.kw, h2, 8 + 6 * tier),
        tariff: jitter_value(base.tariff + 2 * tier, h3, 4 + 2 * tier),
        efficiency: jitter_value(base.efficiency, h4, 4 + 2 * tier),
    }
}

challenge_params : ChallengeState -> ChargeParams
challenge_params = |c| challenge_params_for(c.scenario, effective_round(c))

challenge_kind_title : U64 -> Str
challenge_kind_title = |kind|
    if kind == 0 { "Charge Time" } else if kind == 1 { "Charge Cost" } else { "Range Added" }

challenge_unit : U64 -> Str
challenge_unit = |kind|
    if kind == 0 { "minutes" } else if kind == 1 { "cents" } else { "km" }

challenge_answer_for : ChargeParams, U64 -> U64
challenge_answer_for = |p, kind| {
    m = metrics_for(p)
    if kind == 0 {
        m.minutes
    } else if kind == 1 {
        m.cost_cents
    } else {
        (m.energy_tenths * p.efficiency + 50) / 100
    }
}

challenge_prompt_lines : ChallengeState -> List(Str)
challenge_prompt_lines = |c| {
    p = challenge_params(c)
    window = "${p.from_pct.to_str()}% -> ${p.to_pct.to_str()}%"
    if c.kind == 0 {
        [
            "Goal: A ${decimal1(p.battery)} kWh battery charges ${window} at ${decimal1(p.kw)} kW.",
            "How many minutes to charge, to the nearest minute? Plain number (minutes).",
        ]
    } else if c.kind == 1 {
        [
            "Goal: A ${decimal1(p.battery)} kWh battery charges ${window} at ${p.tariff.to_str()}c/kWh.",
            "What is the charge cost, to the nearest cent? Plain number (cents).",
        ]
    } else {
        [
            "Goal: A ${decimal1(p.battery)} kWh battery charges ${window}; car ${decimal1(p.efficiency)} km/kWh.",
            "How much range is added, to the nearest km? Plain number (km).",
        ]
    }
}

challenge_hint_text : ChallengeState -> Str
challenge_hint_text = |c| {
    p = challenge_params(c)
    energy = decimal1(metrics_for(p).energy_tenths)
    if c.kind == 0 {
        "Hint (-25 pts): energy ${energy} kWh; minutes = kWh / kW x 60, nearest minute."
    } else if c.kind == 1 {
        "Hint (-25 pts): energy ${energy} kWh; cents = kWh x tariff, nearest cent."
    } else {
        "Hint (-25 pts): energy ${energy} kWh; km = kWh x km/kWh, nearest km."
    }
}

challenge_score_str : ChallengeState -> Str
challenge_score_str = |c|
    if c.score_points >= c.score_debt {
        (c.score_points - c.score_debt).to_str()
    } else {
        "-${(c.score_debt - c.score_points).to_str()}"
    }

challenge_status_line : Model -> Str
challenge_status_line = |model| {
    c = model.challenge
    round_str = if c.round == 0 { "-" } else { c.round.to_str() }
    danger = if c.status == 1 and c.tries == 1 { "DANGER! last try" } else { "none" }
    goal = if c.status != 0 and c.score_points >= c.score_debt + challenge_goal { " GOAL!" } else { "" }
    level = if c.status == 0 { "" } else { " | Level: ${(challenge_tier(effective_round(c)) + 1).to_str()}" }
    "Challenge Score: ${challenge_score_str(c)} | Goal: ${challenge_goal.to_str()}${goal} | Grade: ${c.grade} | Danger: ${danger} | Round: ${round_str} | Lives: ${c.tries.to_str()} | Streak: ${c.streak.to_str()}${level}"
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    if c.status == 0 {
        ["No challenge yet. Type challenge to start a round."]
    } else {
        prompt = challenge_prompt_lines(c)
        hint_line = if c.hint_used {
            challenge_hint_text(c)
        } else if c.status == 1 {
            "Hint available: type hint (-25 pts). Win: +100 +10/streak (bonus capped +50)."
        } else if c.status == 2 and c.score_points >= c.score_debt + challenge_goal {
            "Campaign complete! Type next to keep going or restart for a fresh game."
        } else {
            "Type next for a harder round, or restart for a fresh game."
        }
        danger_line = if c.status == 1 and c.tries == 1 {
            ["DANGER: last try! One wrong answer loses the round."]
        } else {
            []
        }
        List.concat(
            List.concat(
                [
                    "Challenge Round ${c.round.to_str()} (Level ${(challenge_tier(effective_round(c)) + 1).to_str()}): ${challenge_kind_title(c.kind)} | Tries/Lives: ${c.tries.to_str()} | Streak: ${c.streak.to_str()} | Grade: ${c.grade}",
                ],
                prompt,
            ),
            List.concat(danger_line, [challenge_status_line(model), hint_line]),
        )
    }
}

challenge_prompt_message : Model -> Str
challenge_prompt_message = |model| {
    c = model.challenge
    prompt = challenge_prompt_lines(c)
    "Round ${c.round.to_str()} (${challenge_kind_title(c.kind)}): ${Commands.arg(prompt, 0)} ${Commands.arg(prompt, 1)} Tries/Lives: ${c.tries.to_str()}. ${challenge_status_line(model)}"
}

## Start a round with the given banked score/streak, pushing the encoded
## prior state (supplied by the caller, so a fresh game can advance the
## seed while undo still restores the exact prior game) onto the stack.
challenge_begin_round : Model, Str, U64, U64, U64, U64, U64 -> Model
challenge_begin_round = |model, prev_encoded, round, streak, score_points, score_debt, ease| {
    scenario = scenario_code_for(model.seed, round)
    kind = kind_for(model.seed, round)
    c = {
        status: 1,
        round,
        score_points,
        score_debt,
        streak,
        tries: 3,
        hint_used: Bool.False,
        kind,
        scenario,
        answer: challenge_answer_for(challenge_params_for(scenario, if round > ease { round - ease } else { 1 }), kind),
        grade: "-",
        prev: push_prev(model.challenge.prev, prev_encoded),
        ease,
    }
    next = { ..model, challenge: c, mode: Challenge, ok: Bool.True, message: "", challenge_last: Bool.True }
    { ..next, message: challenge_prompt_message(next) }
}

## Challenge always starts a fresh game at round 1. Restarting over a
## live or finished game advances the seed so the memorised sequence
## cannot simply be replayed for score; undo restores the prior game.
challenge_start : Model -> Model
challenge_start = |model| {
    first_game = model.challenge.status == 0 and List.is_empty(model.challenge.prev)
    fresh_seed = if first_game {
        model.seed
    } else {
        hash_mix(model.seed, model.challenge.round + List.len(model.challenge.prev) + model.challenge.score_points + model.challenge.score_debt, 29) + 1
    }
    carried = carried_debt(model.challenge)
    next = challenge_begin_round({ ..model, seed: fresh_seed }, encode_challenge(model), 1, 0, 0, carried, 0)
    if first_game {
        { ..next, message: "Challenge started! ${next.message} Hint costs 25." }
    } else if model.challenge.status == 0 {
        { ..next, message: "Fresh game started with a new seeded sequence; calculator kept (undo returns to before)${debt_note(carried)}. ${next.message} Hint costs 25." }
    } else {
        { ..next, message: "Fresh game started with a new seeded sequence; previous score ${challenge_score_str(model.challenge)} after round ${model.challenge.round.to_str()} discarded (undo restores it)${debt_note(carried)}. ${next.message} Hint costs 25." }
    }
}

challenge_next : Model -> Model
challenge_next = |model|
    if model.challenge.status == 0 {
        challenge_start(model)
    } else if model.challenge.status == 1 {
        skipped = model.challenge
        next = challenge_begin_round(model, encode_challenge(model), skipped.round + 1, 0, skipped.score_points, skipped.score_debt + 25, skipped.ease)
        {
            ..next,
            message: "Skipped round ${skipped.round.to_str()} (-25 pts, answer hidden); score banked, streak reset. ${next.message}",
        }
    } else {
        c = model.challenge
        next_ease = if c.status == 3 { c.ease + 1 } else if c.ease > 0 { c.ease - 1 } else { 0 }
        next = challenge_begin_round(model, encode_challenge(model), c.round + 1, c.streak, c.score_points, c.score_debt, next_ease)
        goal_note = if c.score_points >= c.score_debt + challenge_goal {
            " Campaign complete - playing on for a higher score."
        } else {
            ""
        }
        pace_note = if c.status == 3 { " Loss eases the level on a fresh board." } else { " Win escalates the level." }
        { ..next, message: "Score banked: ${challenge_score_str(c)}.${goal_note}${pace_note} ${next.message}" }
    }

challenge_quit : Model -> Model
challenge_quit = |model|
    if model.challenge.status == 0 {
        { ..model, ok: Bool.False, message: "ERROR: no challenge running. Type challenge to start." }
    } else {
        c = model.challenge
        {
            ..model,
            challenge: { ..idle_challenge, score_debt: carried_debt(c), prev: push_prev(c.prev, encode_challenge(model)) },
            mode: Calc,
            ok: Bool.True,
            message: "Challenge over. Final score: ${challenge_score_str(c)} after round ${c.round.to_str()}${debt_note(carried_debt(c))}. Calculator unchanged; undo resumes the game, challenge starts a fresh one.",
            challenge_last: Bool.True,
        }
    }

## Reset while a game is live clears only the game (calculator, presets,
## and history are kept, and undo resumes it). Plain reset never wipes
## the calculator setup; only the explicit reset all does that.
challenge_reset : Model -> Model
challenge_reset = |model| {
    c = model.challenge
    {
        ..model,
        challenge: { ..idle_challenge, score_debt: carried_debt(c), prev: push_prev(c.prev, encode_challenge(model)) },
        mode: Calc,
        ok: Bool.True,
        message: "Challenge reset. Score was ${challenge_score_str(c)} after round ${c.round.to_str()}${debt_note(carried_debt(c))}. Calculator and workspace unchanged; undo resumes the game, challenge starts a fresh one.",
        challenge_last: Bool.True,
    }
}

## Idle reset clears any resumable challenge history and preserves the
## calculator/workspace setup.
challenge_reset_idle : Model -> Model
challenge_reset_idle = |model| {
    had_history = !List.is_empty(model.challenge.prev)
    ## Clearing history must not enable replaying the memorised board
    ## (seed advances) nor launder carried debt (it is retained).
    fresh_seed = if had_history { hash_mix(model.seed, model.challenge.score_debt + List.len(model.challenge.prev), 37) + 1 } else { model.seed }
    {
        ..model,
        seed: fresh_seed,
        challenge: { ..idle_challenge, score_debt: carried_debt(model.challenge) },
        mode: if model.mode == Challenge { Calc } else { model.mode },
        ok: Bool.True,
        message: if had_history {
            "Challenge history cleared. Calculator and workspace preserved; reset all clears everything."
        } else {
            "No challenge to reset. Calculator and workspace preserved; reset all clears everything."
        },
        challenge_last: Bool.True,
    }
}

challenge_hint : Model -> Model
challenge_hint = |model|
    if model.challenge.status == 0 {
        { ..model, ok: Bool.False, message: "ERROR: no challenge yet - type challenge to start a round." }
    } else if model.challenge.status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: round over. Type next for another round." }
    } else if model.challenge.hint_used {
        { ..model, mode: Challenge, ok: Bool.True, message: "${challenge_hint_text(model.challenge)} (already paid for) ${challenge_status_line(model)}" }
    } else {
        challenge_apply_hint(model)
    }

challenge_apply_hint : Model -> Model
challenge_apply_hint = |model| {
    c = model.challenge
    prev = push_prev(c.prev, encode_challenge(model))
    next = {
        ..model,
        challenge: { ..c, hint_used: Bool.True, score_debt: c.score_debt + 25, prev },
        mode: Challenge,
        ok: Bool.True,
        message: "",
        challenge_last: Bool.True,
    }
    { ..next, message: "${challenge_hint_text(c)} ${challenge_status_line(next)}" }
}

challenge_grade_for : U64, Bool -> Str
challenge_grade_for = |tries_left, hint_used|
    if tries_left >= 3 and !hint_used {
        "S"
    } else if tries_left >= 3 or (tries_left == 2 and !hint_used) {
        "A"
    } else if tries_left == 2 {
        "B"
    } else if tries_left == 1 and !hint_used {
        "C"
    } else {
        "D"
    }

challenge_guess : Model, Str, Str -> Model
challenge_guess = |model, token, unit|
    if !is_plain_number(token) {
        { ..model, ok: Bool.False, message: "Enter a plain number (${challenge_unit(model.challenge.kind)}); no try used." }
    } else if !unit_matches(model.challenge.kind, unit) {
        { ..model, ok: Bool.False, message: "That unit does not match this round: answer in ${challenge_unit(model.challenge.kind)}; no try used." }
    } else if Portions.amount(strip_plus(token), 1) == Portions.invalid or Portions.amount(strip_plus(token), 1) > 100000 {
        { ..model, ok: Bool.False, message: "That number is far outside any reachable answer (${challenge_unit(model.challenge.kind)}); no try used." }
    } else {
        c = model.challenge
        guess_tenths = Portions.amount(strip_plus(token), 1)
        answer_tenths = c.answer * 10
        prev = push_prev(c.prev, encode_challenge(model))
        if guess_tenths == answer_tenths {
            streak_bonus = if c.streak > 5 { 50 } else { 10 * c.streak }
            award = 100 + streak_bonus
            grade = challenge_grade_for(c.tries, c.hint_used)
            won = {
                ..model,
                challenge: {
                    ..c,
                    status: 2,
                    score_points: c.score_points + award,
                    streak: c.streak + 1,
                    grade,
                    prev,
                },
                mode: Challenge,
                ok: Bool.True,
                message: "",
                challenge_last: Bool.True,
            }
            goal_note = if won.challenge.score_points >= won.challenge.score_debt + challenge_goal and c.score_points < c.score_debt + challenge_goal {
                " Goal reached - campaign complete! Next keeps going for a higher score, restart starts fresh."
            } else if won.challenge.score_points >= won.challenge.score_debt + challenge_goal {
                " Goal already reached (campaign complete)."
            } else {
                ""
            }
            {
                ..won,
                message: "Correct! +${award.to_str()} pts (100 + streak bonus, capped at +50). Grade: ${grade}.${goal_note} ${challenge_status_line(won)} Type next for a harder round.",
            }
        } else if c.tries <= 1 {
            lost = {
                ..model,
                challenge: { ..c, status: 3, tries: 0, streak: 0, grade: "F", prev },
                mode: Challenge,
                ok: Bool.True,
                message: "",
                challenge_last: Bool.True,
            }
            direction = if guess_tenths > answer_tenths { "Too high." } else { "Too low." }
            {
                ..lost,
                message: "${direction} Out of tries - you lose round ${c.round.to_str()}. Answer was ${c.answer.to_str()} ${challenge_unit(c.kind)}. Grade: F. ${challenge_status_line(lost)} Type next to try a harder round, or restart for a fresh game.",
            }
        } else {
            tries = c.tries - 1
            next = {
                ..model,
                challenge: { ..c, tries, streak: 0, prev },
                mode: Challenge,
                ok: Bool.True,
                message: "",
                challenge_last: Bool.True,
            }
            direction = if guess_tenths > answer_tenths { "Too high." } else { "Too low." }
            danger = if tries == 1 { " DANGER: last try!" } else { "" }
            {
                ..next,
                message: "${direction} Tries/Lives left: ${tries.to_str()}.${danger} ${challenge_status_line(next)}",
            }
        }
    }

## Undoing into the same round after a guess, hint, win, or loss would
## refund tries/score (and, after a loss, replay a revealed answer), so
## it is refused; undo only reverses navigation such as start, skip,
## next, quit, reset, and restart.
undo_is_refund : Model, ChallengeState -> Bool
undo_is_refund = |model, prev_c|
    prev_c.status == 1 and
        model.challenge.round == prev_c.round and
        model.challenge.scenario == prev_c.scenario and
        (model.challenge.status == 2 or
            model.challenge.status == 3 or
            model.challenge.tries < prev_c.tries or
            (model.challenge.hint_used and !prev_c.hint_used))

challenge_undo_available : Model -> Bool
challenge_undo_available = |model| {
    prev = model.challenge.prev
    if List.is_empty(prev) {
        Bool.False
    } else {
        match decode_challenge(List.get(prev, List.len(prev) - 1) ?? "") {
            Err(_) => Bool.False
            Ok(decoded) => !undo_is_refund(model, decoded.challenge)
        }
    }
}

challenge_undo : Model -> Model
challenge_undo = |model| {
    prev = model.challenge.prev
    encoded = List.get(prev, List.len(prev) - 1) ?? ""
    match decode_challenge(encoded) {
        Err(_) => { ..model, ok: Bool.False, message: "Nothing to undo." }
        Ok(decoded) =>
            if undo_is_refund(model, decoded.challenge) {
                { ..model, ok: Bool.False, message: "Undo cannot refund a guess, hint, win, or loss. Use skip/next, reset, or restart." }
            } else {
            restored = {
                ..model,
                seed: if decoded.challenge.status == 0 and model.challenge.status != 0 { hash_mix(decoded.seed, model.challenge.round + model.challenge.score_debt, 41) + 1 } else { decoded.seed },
                challenge: { ..decoded.challenge, prev: List.take_first(prev, List.len(prev) - 1) },
                mode: if decoded.challenge.status == 0 { Calc } else { Challenge },
                ok: Bool.True,
                message: "",
                challenge_last: Bool.True,
            }
            detail = if decoded.challenge.status == 1 {
                challenge_prompt_message(restored)
            } else if decoded.challenge.status == 0 {
                "Challenge cleared. ${challenge_status_line(restored)}"
            } else {
                challenge_status_line(restored)
            }
            { ..restored, message: "Undid last challenge move. ${detail}" }
            }
    }
}

strip_plus : Str -> Str
strip_plus = |token|
    if Str.starts_with(token, "+") {
        Str.from_utf8_lossy(List.drop_first(Str.to_utf8(token), 1))
    } else {
        token
    }

encode_challenge : Model -> Str
encode_challenge = |model| {
    c = model.challenge
    hint = if c.hint_used { "1" } else { "0" }
    ease_part = if c.ease > 0 { ",${c.ease.to_str()}" } else { "" }
    "${model.seed.to_str()},${c.status.to_str()},${c.round.to_str()},${c.score_points.to_str()},${c.score_debt.to_str()},${c.streak.to_str()},${c.tries.to_str()},${hint},${c.kind.to_str()},${c.scenario.to_str()},${c.answer.to_str()},${c.grade}${ease_part}"
}

## Most points `wins` consecutive wins can have awarded, with the
## streak bonus capped at +50 from the sixth win on.
challenge_max_points : U64 -> U64
challenge_max_points = |wins|
    if wins == 0 {
        0
    } else if wins <= 6 {
        100 * wins + 5 * wins * (wins - 1)
    } else {
        150 * wins - 150
    }

## Portions.amount parses calculator-sized inputs and rejects the
## multi-million scenario code (and any large host seed) that
## encode_challenge writes, so those two fields get a dedicated
## overflow-checked natural parser; the remaining fields are small
## bounded values Portions.amount already handles.
parse_nat : Str -> Try(U64, [Bad])
parse_nat = |text| parse_nat_bytes(Str.to_utf8(text), 0, 0)

parse_nat_bytes : List(U8), U64, U64 -> Try(U64, [Bad])
parse_nat_bytes = |bytes, idx, acc|
    if idx >= List.len(bytes) {
        if idx == 0 { Err(Bad) } else { Ok(acc) }
    } else {
        b = List.get(bytes, idx) ?? 0
        if b < 48 or b > 57 {
            Err(Bad)
        } else {
            digit = if b == 48 {
                0
            } else if b == 49 {
                1
            } else if b == 50 {
                2
            } else if b == 51 {
                3
            } else if b == 52 {
                4
            } else if b == 53 {
                5
            } else if b == 54 {
                6
            } else if b == 55 {
                7
            } else if b == 56 {
                8
            } else {
                9
            }
            if acc > 1844674407370955161 or (acc == 1844674407370955161 and digit > 5) {
                Err(Bad)
            } else {
                parse_nat_bytes(bytes, idx + 1, acc * 10 + digit)
            }
        }
    }

nat_value : Try(U64, [Bad]) -> U64
nat_value = |parsed| match parsed {
    Ok(value) => value
    Err(_) => 0
}

nat_ok : Try(U64, [Bad]) -> Bool
nat_ok = |parsed| match parsed {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

decode_challenge : Str -> Try({ seed : U64, challenge : ChallengeState }, [Bad])
decode_challenge = |text| {
    fields = Str.split_on(text, ",")
    seed_parsed = parse_nat(Commands.arg(fields, 0))
    seed = nat_value(seed_parsed)
    status = Portions.amount(Commands.arg(fields, 1), 0)
    round = Portions.amount(Commands.arg(fields, 2), 0)
    score_points = Portions.amount(Commands.arg(fields, 3), 0)
    score_debt = Portions.amount(Commands.arg(fields, 4), 0)
    streak = Portions.amount(Commands.arg(fields, 5), 0)
    tries = Portions.amount(Commands.arg(fields, 6), 0)
    hint = Portions.amount(Commands.arg(fields, 7), 0)
    kind = Portions.amount(Commands.arg(fields, 8), 0)
    scenario_parsed = parse_nat(Commands.arg(fields, 9))
    scenario = nat_value(scenario_parsed)
    answer = Portions.amount(Commands.arg(fields, 10), 0)
    grade = Commands.arg(fields, 11)
    ease = if List.len(fields) == 13 { Portions.amount(Commands.arg(fields, 12), 0) } else { 0 }
    valid_grade = grade == "-" or grade == "S" or grade == "A" or grade == "B" or grade == "C" or grade == "D" or grade == "F"
    invalid = ease == Portions.invalid or !nat_ok(seed_parsed) or status == Portions.invalid or round == Portions.invalid or score_points == Portions.invalid or score_debt == Portions.invalid or streak == Portions.invalid or tries == Portions.invalid or hint == Portions.invalid or kind == Portions.invalid or !nat_ok(scenario_parsed) or answer == Portions.invalid
    ## Reachable-state check: a forged encoding must still be a state
    ## real play can produce. Idle is canonical; a live/finished round
    ## must re-derive its scenario, kind, and answer from seed+round,
    ## carry a grade consistent with tries/hint/status, and stay within
    ## the score/debt/streak bounds capped awards and 25-pt costs allow.
    idle_reachable = status == 0 and round == 0 and score_points == 0 and score_debt <= challenge_debt_cap and streak == 0 and tries == 3 and hint == 0 and kind == 0 and scenario == 0 and answer == 0 and grade == "-" and ease == 0
    ## Clamp forged magnitudes before re-deriving anything, so the
    ## reachable check itself cannot overflow; the bounds in the final
    ## test below still reject the unclamped values.
    round_b = if round > 100000 { 100001 } else { round }
    scenario_b = if scenario > 12000000 { 0 } else { scenario }
    wins = if status == 2 { round_b } else if round_b >= 1 { round_b - 1 } else { 0 }
    debt_ok = if round_b >= 1 { score_debt <= challenge_debt_cap + 50 * round_b - 25 } else { Bool.False }
    round_reachable = status != 0 and round >= 1 and ease < round and scenario == scenario_code_for(seed, round_b) and kind == kind_for(seed, round_b) and answer == challenge_answer_for(challenge_params_for(scenario_b, if round_b > ease { round_b - ease } else { 1 }), kind) and score_points <= challenge_max_points(wins) and debt_ok and streak <= round
    status_reachable = if status == 1 {
        tries >= 1 and grade == "-" and (tries == 3 or streak == 0)
    } else if status == 2 {
        tries >= 1 and streak >= 1 and (tries == 3 or streak == 1) and grade == challenge_grade_for(tries, hint == 1)
    } else if status == 3 {
        tries == 0 and streak == 0 and grade == "F"
    } else {
        Bool.True
    }
    reachable = (idle_reachable or round_reachable) and status_reachable
    if (List.len(fields) != 12 and List.len(fields) != 13) or invalid or status > 3 or round > 100000 or tries > 3 or hint > 1 or kind > 2 or !valid_grade or !reachable {
        Err(Bad)
    } else {
        Ok({
            seed,
            challenge: {
                status,
                round,
                score_points,
                score_debt,
                streak,
                tries,
                hint_used: hint == 1,
                kind,
                scenario,
                answer,
                grade,
                prev: [],
                ease,
            },
        })
    }
}

## Circuit-model helper: energy drawn (via id-circuits Runtime.energy_for) for a time window.
apply_need : Model, List(Str) -> Model
apply_need = |model, words| {
    count = List.len(words)
    mins = Portions.amount(Commands.arg(words, 1), 0)
    kw = Portions.amount(Commands.arg(words, 2), 1)
    eff = if count == 4 { Portions.amount(Commands.arg(words, 3), 0) } else { 100 }
    if count < 3 or count > 4 {
        { ..model, ok: Bool.False, message: "Usage: need <minutes> <kw> [eff_pct]" }
    } else if mins == Portions.invalid or mins == 0 or mins > 1000000 {
        { ..model, ok: Bool.False, message: "Enter minutes from 1 to 1000000." }
    } else if kw == Portions.invalid or kw < 1 or kw > 10000 {
        { ..model, ok: Bool.False, message: "Enter charger power from 0.1 to 1000.0 kW." }
    } else if eff == Portions.invalid or eff == 0 or eff > 100 {
        { ..model, ok: Bool.False, message: "Enter efficiency from 1 to 100 percent." }
    } else {
        match Runtime.energy_for(mins, kw * 100000, eff * 100) {
            Err(_) => { ..model, ok: Bool.False, message: "Window exceeds circuit model energy limits." }
            Ok(energy_mwh) => {
                delivered_mwh = energy_mwh * eff / 100
                out = [
                    "Window: ${duration_str(mins)} at ${decimal1(kw)} kW (${eff.to_str()}% eff)",
                    "Grid energy (ceil): ${mwh_to_kwh(energy_mwh)} kWh",
                    "Approx pack energy: ${mwh_to_kwh(delivered_mwh)} kWh",
                    "Model: id-circuits Runtime.energy_for (ideal constant power)",
                ]
                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "Charging window energy computed." }
            }
        }
    }
}

## Circuit-model helper: ideal constant charger power (via id-circuits Runtime.load_for).
apply_charger : Model, List(Str) -> Model
apply_charger = |model, words| {
    count = List.len(words)
    kwh = Portions.amount(Commands.arg(words, 1), 1)
    mins = Portions.amount(Commands.arg(words, 2), 0)
    eff = if count == 4 { Portions.amount(Commands.arg(words, 3), 0) } else { 100 }
    if count < 3 or count > 4 {
        { ..model, ok: Bool.False, message: "Usage: charger <kwh> <minutes> [eff_pct]" }
    } else if kwh == Portions.invalid or kwh < 1 or kwh > 10000 {
        { ..model, ok: Bool.False, message: "Enter energy from 0.1 to 1000.0 kWh." }
    } else if mins == Portions.invalid or mins == 0 or mins > 1000000 {
        { ..model, ok: Bool.False, message: "Enter minutes from 1 to 1000000." }
    } else if eff == Portions.invalid or eff == 0 or eff > 100 {
        { ..model, ok: Bool.False, message: "Enter efficiency from 1 to 100 percent." }
    } else {
        match Runtime.load_for(kwh * 100000, mins, eff * 100) {
            Err(_) => { ..model, ok: Bool.False, message: "Target exceeds circuit model limits." }
            Ok(load_mw) => {
                kw_tenths = load_mw / 100000
                out = [
                    "Target: ${decimal1(kwh)} kWh in ${duration_str(mins)} (${eff.to_str()}% eff)",
                    "Ideal max load (floor): ${decimal1(kw_tenths)} kW (${load_mw.to_str()} mW)",
                    "Note: real chargers taper near 80%-100% SoC.",
                    "Model: id-circuits Runtime.load_for (ideal constant power)",
                ]
                { ..model, circuit_lines: out, mode: Circuit, ok: Bool.True, message: "Circuit load sizing computed." }
            }
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, params: Err(Empty), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_charge(Str.split_on(ws.active.input, " ")) {
            Ok(p) => { ..model, params: Ok(p), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| match Commands.arg(words, 0) {
    "preset" => Ok(handle_preset(model, words))
    "presets" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Presets, ok: Bool.True, message: presets_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: presets" })
        }
    "history" => Ok(handle_history(model, words))
    "pin" => Ok(handle_pin(model, words))
    "pins" =>
        if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
            Ok({ ..model, workspace: Workspace.clear_slots(model.workspace), mode: Compare, ok: Bool.True, message: "Cleared pinned comparison slots A and B." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: pins clear" })
        }
    "compare" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Compare, ok: Bool.True, message: compare_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: compare" })
        }
    "undo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.undo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to undo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Undid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Undid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: undo" })
        }
    "redo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.redo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to redo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Redid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Redid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: redo" })
        }
    "ascii" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Ascii, ok: Bool.True, message: "ASCII view ready (<= 78 cols)." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: ascii" })
        }
    "export" => Ok(handle_export(model, words))
    _ => Err(NotWorkspace)
}

seed_default_presets : Workspace.State -> Workspace.State
seed_default_presets = |ws| {
    defaults = [
        ("home-l2", { battery: 600, from_pct: 20, to_pct: 80, kw: 74, tariff: 16, efficiency: 55 }),
        ("garage-11kw", { battery: 750, from_pct: 10, to_pct: 80, kw: 110, tariff: 14, efficiency: 60 }),
        ("dc-fast", { battery: 820, from_pct: 10, to_pct: 80, kw: 1500, tariff: 42, efficiency: 52 }),
    ]
    List.fold(defaults, ws, |acc, pair| {
        (name, p) = pair
        match Workspace.save_preset(acc, name, format_charge_cmd(p), compact_summary(p)) {
            Ok(next) => next
            Err(_) => acc
        }
    })
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words|
    match Commands.arg(words, 1) {
        "defaults" =>
            if List.len(words) == 2 {
                ws = seed_default_presets(model.workspace)
                { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Loaded featured presets: home-l2, garage-11kw, dc-fast." }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        _ => WorkspaceModes.preset_with(model, words, "Run a charge calculation", load_active_fields, "Usage: preset save|load|del <name> | preset defaults")
    }

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceModes.history(model, words)

active_entry_for_pin : Workspace.State -> Try(Workspace.Entry, [NoActive])
active_entry_for_pin = |ws| WorkspaceModes.active_entry(ws)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    count = List.len(words)
    if (count != 2 and count != 3) or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a [seq] | pin b [seq]" }
    } else if count == 3 {
        seq = Portions.amount(Commands.arg(words, 2), 0)
        if seq == Portions.invalid or seq == 0 {
            { ..model, ok: Bool.False, message: "Enter a positive history sequence number." }
        } else {
            side = if slot == "a" { SlotA } else { SlotB }
            match Workspace.pin_recent(model.workspace, side, seq) {
                Err(_) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
                Ok(ws) => { ..model, workspace: ws, ok: Bool.True, message: "Pinned #${seq.to_str()} to slot ${if slot == "a" { "A" } else { "B" }}." }
            }
        }
    } else {
        match active_entry_for_pin(model.workspace) {
            Err(_) => { ..model, ok: Bool.False, message: "Run a charge calculation before pinning slot ${slot}." }
            Ok(entry) =>
                if slot == "a" {
                    { ..model, workspace: Workspace.pin_slot_a(model.workspace, entry), ok: Bool.True, message: "Pinned slot A: ${entry.input}" }
                } else {
                    { ..model, workspace: Workspace.pin_slot_b(model.workspace, entry), ok: Bool.True, message: "Pinned slot B: ${entry.input}" }
                }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceModes.export(model, words)

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved. Try preset defaults or preset save <name>." } else { "Showing ${count.to_str()} saved preset(s)." }
}

compare_message : Workspace.State -> Str
compare_message = |ws| WorkspaceModes.compare_message(ws)

metrics_for : ChargeParams -> { energy_tenths : U64, minutes : U64, time_tenths : U64, cost_cents : U64, per100_tenths : U64, per100_cents : U64 }
metrics_for = |p| {
    energy_tenths = p.battery * (p.to_pct - p.from_pct) / 100
    minutes = (energy_tenths * 600 + p.kw * 5) / (p.kw * 10)
    time_tenths = (minutes * 10 + 30) / 60
    cost_cents = (energy_tenths * p.tariff + 5) / 10
    per100_tenths = 10000 / p.efficiency
    per100_cents = (per100_tenths * p.tariff + 5) / 10
    { energy_tenths, minutes, time_tenths, cost_cents, per100_tenths, per100_cents }
}

compact_summary : ChargeParams -> Str
compact_summary = |p| {
    m = metrics_for(p)
    "${decimal1(m.energy_tenths)} kWh | ${duration_str(m.minutes)} | ${money(m.cost_cents)} | ${money(m.per100_cents)}/100km"
}

signed_diff : U64, U64 -> Str
signed_diff = |b, a|
    if b >= a { "+${(b - a).to_str()}" } else { "-${(a - b).to_str()}" }

signed_money_diff : U64, U64 -> Str
signed_money_diff = |b, a|
    if b >= a { "+${money(b - a)}" } else { "-${money(a - b)}" }

signed_dec1_diff : U64, U64 -> Str
signed_dec1_diff = |b, a|
    if b >= a { "+${decimal1(b - a)}" } else { "-${decimal1(a - b)}" }

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_charge(Str.split_on(a.input, " ")), parse_charge(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    ma = metrics_for(pa)
                    mb = metrics_for(pb)
                    [
                        slot_a_line,
                        "  A: ${compact_summary(pa)}",
                        slot_b_line,
                        "  B: ${compact_summary(pb)}",
                        "Delta (B-A): ${signed_dec1_diff(mb.energy_tenths, ma.energy_tenths)} kWh | ${signed_diff(mb.minutes, ma.minutes)} min",
                        "Cost delta:  ${signed_money_diff(mb.cost_cents, ma.cost_cents)} session | ${signed_money_diff(mb.per100_cents, ma.per100_cents)} /100km",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

charge_lines_for : ChargeParams -> List(Str)
charge_lines_for = |p| {
    m = metrics_for(p)
    base = [
        "Energy needed: ${decimal1(m.energy_tenths)} kWh",
        "Charge time: ${decimal1(m.time_tenths)} h (${(m.minutes / 60).to_str()} h ${(m.minutes % 60).to_str()} min at full power)",
        "Charge cost: ${money(m.cost_cents)}",
        "Energy per 100 km: ${decimal1(m.per100_tenths)} kWh",
        "Cost per 100 km: ${money(m.per100_cents)}",
    ]
    if p.to_pct >= 80 {
        List.append(base, "Taper note: at and above 80% most chargers slow down, so real time may be longer.")
    } else {
        base
    }
}

## Escape-free ASCII panel strictly <= 78 columns per line.
ascii_lines : Model -> List(Str)
ascii_lines = |model| match model.params {
    Err(Empty) => [
        "+-- EV Charging Time & Cost Planner ----------------------------------------+",
        "| No active charge plan. Try: example  or  charge 60 20 80 7.4 30 5         |",
        "+---------------------------------------------------------------------------+",
    ]
    Ok(p) => {
        m = metrics_for(p)
        bar = soc_bar(p.from_pct, p.to_pct, 25)
        floor_line = if p.kw <= 10000 {
            match Runtime.minutes(m.energy_tenths * 100000, p.kw * 100000, 10000) {
                Ok(fl) => "Circuit floor: ${duration_str(fl)} (id-circuits ideal constant power)"
                Err(_) => "Circuit floor: n/a (outside id-circuits range)"
            }
        } else {
            "Circuit floor: n/a (charger above 1000 kW model cap)"
        }
        taper = if p.to_pct >= 80 { "Taper: yes (above 80% real charging slows down)" } else { "Taper: low (target below 80% SoC)" }
        [
            "EV Charge Session | ${decimal1(p.battery)} kWh | ${decimal1(p.kw)} kW | ${p.tariff.to_str()}c/kWh",
            "SoC: [${bar}] ${p.from_pct.to_str()}% -> ${p.to_pct.to_str()}%",
            "Energy needed: ${decimal1(m.energy_tenths)} kWh | Time: ${duration_str(m.minutes)}",
            floor_line,
            "Cost: ${money(m.cost_cents)} | Per 100 km: ${decimal1(m.per100_tenths)} kWh (${money(m.per100_cents)})",
            taper,
            "History: ${List.len(model.workspace.history).to_str()} | Presets: ${List.len(model.workspace.presets).to_str()} | Undo:${yesno(Workspace.can_undo(model.workspace))} Redo:${yesno(Workspace.can_redo(model.workspace))}",
        ]
    }
}

soc_bar : U64, U64, U64 -> Str
soc_bar = |from_pct, to_pct, width| {
    start_cell = from_pct * width / 100
    end_cell = to_pct * width / 100
    Str.from_utf8_lossy(build_soc_bar(0, width, start_cell, end_cell, []))
}

build_soc_bar : U64, U64, U64, U64, List(U8) -> List(U8)
build_soc_bar = |idx, width, start_cell, end_cell, acc|
    if idx >= width {
        acc
    } else {
        ch = if idx >= start_cell and idx < end_cell {
            61 # '='
        } else if idx < start_cell {
            35 # '#'
        } else {
            46 # '.'
        }
        build_soc_bar(idx + 1, width, start_cell, end_cell, List.append(acc, ch))
    }

yesno : Bool -> Str
yesno = |flag| if flag { "Y" } else { "N" }

base_lines : Model -> List(Str)
base_lines = |m| match m.mode {
    Calc => match m.params {
        Err(Empty) => []
        Ok(p) => charge_lines_for(p)
    }
    Ascii => ascii_lines(m)
    Circuit => m.circuit_lines
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name> or preset defaults."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(m.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(m.workspace)
    Challenge => challenge_lines(m)
    Export(Csv) => Str.split_on(Workspace.to_csv(m.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(m.workspace), "\n")
    Export(Json) => [Workspace.to_json(m.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(m.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

## While a challenge is live its score/goal lines ride above the
## calculator/workspace lines, so using the calculator mid-round never
## hides the round. With no challenge, lines are exactly as before.
lines : Model -> List(Str)
lines = |m|
    if m.challenge.status != 0 and m.mode != Challenge and !is_export_mode(m.mode) {
        List.concat(challenge_lines(m), base_lines(m))
    } else {
        base_lines(m)
    }

is_export_mode : ViewMode -> Bool
is_export_mode = |mode| match mode {
    Export(_) => Bool.True
    _ => Bool.False
}

## Snapshots are additive over the legacy format: the canonical charge
## command (or empty), plus an "|ev1:..." suffix carrying seed+challenge
## only when a game is live or the seed is non-zero, so legacy snapshots
## restore exactly as before (seed 0, no challenge). The undo stack is
## never persisted. A suffix that does not decode to a reachable state
## is dropped (calculator kept, ok=False) instead of being trusted.
snapshot : Model -> Str
snapshot = |m| {
    base = match m.params {
        Err(Empty) => ""
        Ok(p) => format_charge_cmd(p)
    }
    if m.seed == 0 and m.challenge.status == 0 and m.challenge.score_debt == 0 {
        base
    } else if Str.is_empty(base) {
        "|ev1:${encode_challenge(m)}"
    } else {
        "${base}|ev1:${encode_challenge(m)}"
    }
}

restore_charge : Str, U64 -> Try(Model, [Bad])
restore_charge = |text, seed|
    if List.is_empty(tokenize(text)) {
        Ok(init(seed))
    } else if lower_ascii(Commands.arg(tokenize(text), 0)) == "charge" {
        restored = update(init(seed), 1, text)
        if restored.ok { Ok(restored) } else { Err(Bad) }
    } else {
        Err(Bad)
    }

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "|")
    if Str.count_utf8_bytes(text) > 512 or List.len(parts) > 2 {
        init(0)
    } else if List.len(parts) == 2 {
        restore_with_suffix(Commands.arg(parts, 0), Commands.arg(parts, 1))
    } else {
        match restore_charge(text, 0) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    }
}

restore_with_suffix : Str, Str -> Model
restore_with_suffix = |charge_text, suffix| {
    suffix_token = Commands.arg(tokenize(suffix), 0)
    decoded = if List.len(tokenize(suffix)) == 1 and Str.starts_with(suffix_token, "ev1:") {
        decode_challenge(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(suffix_token), 4)))
    } else {
        Err(Bad)
    }
    match decoded {
        Err(_) =>
            match restore_charge(charge_text, 0) {
                Ok(base) => { ..base, ok: Bool.False, message: "Snapshot challenge data was invalid and was dropped; calculator restored." }
                Err(_) => init(0)
            }
        Ok(state) =>
            match restore_charge(charge_text, state.seed) {
                Err(_) => init(0)
                Ok(base) => {
                    applied = {
                        ..base,
                        challenge: state.challenge,
                        mode: if state.challenge.status == 0 { Calc } else { Challenge },
                        ok: Bool.True,
                        message: "",
                        challenge_last: state.challenge.status != 0,
                    }
                    if state.challenge.status == 0 {
                        { ..applied, message: "Snapshot restored." }
                    } else {
                        { ..applied, message: "Snapshot restored. ${challenge_prompt_message(applied)}" }
                    }
                }
            }
    }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

mwh_to_kwh : U64 -> Str
mwh_to_kwh = |mwh| {
    whole = mwh / 1000000
    rem = (mwh % 1000000) / 1000
    pad = if rem < 10 { "00" } else if rem < 100 { "0" } else { "" }
    "${whole.to_str()}.${pad}${rem.to_str()}"
}

duration_str : U64 -> Str
duration_str = |mins| {
    h = mins / 60
    r = mins % 60
    if mins == 0 {
        "0 min"
    } else if h == 0 {
        "${r.to_str()} min"
    } else if r == 0 {
        "${h.to_str()} h"
    } else {
        "${h.to_str()} h ${r.to_str()} min"
    }
}

money : U64 -> Str
money = |cents| "$${decimal2(cents)}"

## Wrap each line to <= max_cols and strip any non-printable / escape bytes.
sanitize_ascii_lines : Str, U64 -> Str
sanitize_ascii_lines = |text, max_cols| {
    raw_lines = Str.split_on(text, "\n")
    wrapped = List.fold(raw_lines, [], |acc, line|
        List.concat(acc, wrap_ascii(clean_ascii(line), max_cols)))
    Str.join_with(wrapped, "\n")
}

clean_ascii : Str -> Str
clean_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b|
        if b >= 32 and b <= 126 { List.append(acc, b) } else { acc })
    Str.from_utf8_lossy(bytes)
}

wrap_ascii : Str, U64 -> List(Str)
wrap_ascii = |text, max_cols| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= max_cols {
        [text]
    } else {
        chunk = Str.from_utf8_lossy(List.take_first(bytes, max_cols))
        rest = Str.from_utf8_lossy(List.drop_first(bytes, max_cols))
        List.concat([chunk], wrap_ascii(rest, max_cols))
    }
}

is_escape_free_ascii_within : Str, U64 -> Bool
is_escape_free_ascii_within = |text, max_cols| {
    bytes_ok = List.all(Str.to_utf8(text), |b| b == 10 or (b >= 32 and b <= 126))
    cols_ok = List.all(Str.split_on(text, "\n"), |l| Str.count_utf8_bytes(l) <= max_cols)
    bytes_ok and cols_ok
}

## Oracles: hand arithmetic. 20% to 80% of 60 kWh is 36.0 kWh; at
## 7.4 kW that is 36 / 7.4 = 4.86 hours, displayed 4.9 h (292 minutes,
## 4 h 52 min). At 30 cents per kWh the charge costs 36 x 30 = 1080
## cents. At 5 km per kWh, 100 km takes 20.0 kWh and costs 600 cents.
expect lines(example(init(0))) == ["Energy needed: 36.0 kWh", "Charge time: 4.9 h (4 h 52 min at full power)", "Charge cost: $10.80", "Energy per 100 km: 20.0 kWh", "Cost per 100 km: $6.00", "Taper note: at and above 80% most chargers slow down, so real time may be longer."]
expect lines(update(init(0), 1, "charge 60 20 50 7.4 30 5")) == ["Energy needed: 18.0 kWh", "Charge time: 2.4 h (2 h 26 min at full power)", "Charge cost: $5.40", "Energy per 100 km: 20.0 kWh", "Cost per 100 km: $6.00"]
expect lines(update(init(0), 1, "charge 40 0 100 11 25 4")) == ["Energy needed: 40.0 kWh", "Charge time: 3.6 h (3 h 38 min at full power)", "Charge cost: $10.00", "Energy per 100 km: 25.0 kWh", "Cost per 100 km: $6.25", "Taper note: at and above 80% most chargers slow down, so real time may be longer."]
expect !update(init(0), 1, "charge 60 80 20 7.4 30 5").ok
expect !update(init(0), 1, "charge 60 20 101 7.4 30 5").ok
expect !update(init(0), 1, "charge 60 20 80 0 30 5").ok
expect !update(init(0), 1, "charge 60 20 80 7.4 30").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Charge cost: $10.80")
expect Str.contains(view(example(init(0))), "EV Charging Time & Cost Planner")

## Snapshot oracle: canonical format and malformed fallback.
expect snapshot(init(0)) == ""
expect snapshot(example(init(0))) == "charge 60.0 20 80 7.4 30 5.0"
expect restore("") == init(0) and restore("charge bad") == init(0) and restore("charge 60 90 20 7.4 30 5") == init(0) and restore("plan 40 5") == init(0)

## Error oracle: rejected command leaves active plan unchanged.
expect snapshot(update(example(init(0)), 1, "charge 60 20 80 0 30 5")) == "charge 60.0 20 80 7.4 30 5.0"

## Preset oracle: save, list, load, delete, and featured defaults.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save commute")
    m2 = update(m1, 1, "charge 75 10 90 11 20 6")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load commute")
    m5 = update(m4, 1, "preset del commute")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "commute: charge 60.0 20 80 7.4 30 5.0")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load commute").ok
}
expect {
    m1 = update(init(0), 1, "preset defaults")
    m2 = update(m1, 1, "preset load dc-fast")
    m1.ok and
        m2.ok and
        List.len(Workspace.list_presets(m1.workspace)) == 3 and
        snapshot(m2) == "charge 82.0 10 80 150.0 42 5.2"
}

## History oracle: newest-first ordering and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save home")
    m4 = update(m3, 1, "charge 40 20 80 11 25 5")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 ") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 ") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Compare oracle: pin by active and by sequence shows side-by-side deltas.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "charge 40 20 80 11 25 5")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    cmp = update(m4, 1, "compare")
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(lines(cmp), |l| Str.contains(l, "Delta (B-A): -12.0 kWh")) and
        List.any(lines(cmp), |l| Str.contains(l, "Cost delta:  -$4.80 session"))
}

## Undo/redo oracle: restores active state without growing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "charge 40 20 80 11 25 5")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "charge 60.0 20 80 7.4 30 5.0" and
        snapshot(m4) == "charge 40.0 20 80 11.0 25 5.0" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Export oracle: csv, md, json, and graph formats emit expected headers/markers.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "daily") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:ev-charging-planner:preset:daily")
}

## Circuit helper oracle: id-circuits Runtime.energy_for and Runtime.load_for.
expect {
    need = update(init(0), 1, "need 60 7.4 100")
    need.ok and List.any(lines(need), |l| Str.contains(l, "Grid energy (ceil): 7.400 kWh"))
}
expect {
    chg = update(init(0), 1, "charger 36 240 100")
    chg.ok and List.any(lines(chg), |l| Str.contains(l, "Ideal max load (floor): 9.0 kW"))
}

## ASCII view oracle: escape-free printable ASCII and <= 78 cols per line.
expect {
    m = update(example(init(0)), 1, "ascii")
    rendered = Str.join_with(lines(m), "\n")
    m.ok and
        is_escape_free_ascii_within(rendered, 78) and
        is_escape_free_ascii_within(stdio_view(m), 78) and
        Str.contains(rendered, "Circuit floor: 4 h 51 min") and
        Str.contains(rendered, "SoC: [")
}
expect is_escape_free_ascii_within(Str.join_with(lines(update(init(0), 1, "ascii")), "\n"), 78)

## Challenge oracle: seeded round 1 (seed 0) is charge time for the
## jittered 58.0 kWh 20% -> 80% scenario at 8.7 kW: 34.8 kWh / 8.7 kW
## = 240 minutes. State-aware Buttons and score/goal show in view and
## records within 78 columns.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and
        m.mode == Challenge and
        m.challenge.round == 1 and
        m.challenge.tries == 3 and
        List.any(lines(m), |l| Str.contains(l, "How many minutes to charge, to the nearest minute?")) and
        Str.contains(view(m), "Buttons: [Hint] [Skip] [Undo] [Reset] [Help]") and
        Str.contains(records(m), "Challenge Score: 0") and
        Str.contains(records(m), "Goal: 300") and
        Str.count_utf8_bytes(button_row(m)) <= 78 and
        is_escape_free_ascii_within(stdio_view(m), 78)
}

## Challenge oracle: plain-number correct answer scores 100, grade S, and
## next banks the score into a harder cost round (jittered 44.0 kWh
## 25% -> 75% is 22.0 kWh at 26c = 572 cents); hint takes the live score
## down 25 and the
## streak makes the next win worth 110.
expect {
    m1 = update(init(0), 1, "CHALLENGE")
    m2 = update(m1, 1, "240")
    m3 = update(m2, 1, "Next")
    m4 = update(m3, 1, "HINT")
    m5 = update(m4, 1, "572")
    m2.ok and
        Str.contains(m2.message, "Correct! +100 pts") and
        Str.contains(m2.message, "Grade: S") and
        m3.ok and
        m3.challenge.round == 2 and
        List.any(lines(m3), |l| Str.contains(l, "Plain number (cents)")) and
        Str.contains(view(m3), "Challenge Score: 100") and
        m4.ok and
        Str.contains(view(m4), "Challenge Score: 75") and
        Str.contains(m4.message, "Hint (-25 pts)") and
        m5.ok and
        Str.contains(m5.message, "Correct! +110 pts") and
        Str.contains(view(m5), "Challenge Score: 185")
}

## Challenge oracle: too low / too high feedback, danger on the last try,
## losing after 3 tries reveals the answer with grade F; undo cannot
## refund the loss to replay the revealed answer, next moves on.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "100")
    m3 = update(m2, 1, "999")
    m4 = update(m3, 1, "100")
    m5 = update(m4, 1, "undo")
    m6 = update(m5, 1, "next")
    m2.ok and
        Str.contains(m2.message, "Too low.") and
        m3.ok and
        Str.contains(m3.message, "Too high.") and
        Str.contains(m3.message, "DANGER: last try!") and
        List.any(lines(m3), |l| Str.contains(l, "DANGER: last try!")) and
        m4.ok and
        m4.challenge.status == 3 and
        Str.contains(m4.message, "you lose") and
        Str.contains(m4.message, "Answer was 240 minutes") and
        Str.contains(m4.message, "Grade: F") and
        !m5.ok and
        m5.challenge.status == 3 and
        m5.challenge.tries == 0 and
        Str.contains(m5.message, "Undo cannot refund") and
        m6.ok and
        m6.challenge.status == 1 and
        m6.challenge.round == 2
}

## Challenge oracle: undo cannot refund a hint (the hint was seen), but
## undoing the round start itself is navigation; reset/help aliases are
## case-insensitive.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "Undo")
    m4 = update(m1, 1, "undo")
    m5 = update(m2, 1, "RESET")
    m6 = update(m1, 1, "Help")
    Str.contains(view(m2), "Challenge Score: -25") and
        !m3.ok and
        Str.contains(view(m3), "Challenge Score: -25") and
        m3.challenge.hint_used and
        Str.contains(m3.message, "Undo cannot refund") and
        m4.ok and
        m4.challenge.status == 0 and
        m5.ok and
        m5.challenge.status == 0 and
        Str.starts_with(snapshot(m5), "|ev1:") and
        Str.contains(view(m5), "Challenge Score: -25") and
        m6.ok and
        Str.contains(m6.message, "challenge/next/hint/undo/reset/help")
}

## Challenge oracle: the calculator is paused mid-challenge so it cannot
## act as an oracle for the answer (no try used, setup preserved; the
## snapshot is the live-challenge suffix over an empty calculator), and a
## plain number afterwards still answers the round; range rounds rotate in.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "charge 58 20 80 8.7 30 5")
    m3 = update(m2, 1, "240")
    m4 = update(m3, 1, "next")
    m5 = update(m4, 1, "572")
    m6 = update(m5, 1, "next")
    !m2.ok and
        Str.contains(m2.message, "Calculator paused") and
        m2.challenge.tries == 3 and
        Str.starts_with(snapshot(m2), "|ev1:") and
        !List.any(lines(m2), |l| Str.contains(l, "Charge cost:")) and
        m3.ok and
        m3.challenge.status == 2 and
        m6.challenge.round == 3 and
        List.any(lines(m6), |l| Str.contains(l, "Plain number (km)"))
}

## Challenge snapshot oracle: legacy snapshots restore unchanged with no
## challenge; a live game adds an ev1 suffix over the legacy charge
## command and restores the round (undo stack not persisted).
expect {
    legacy = restore("charge 60 20 80 7.4 30 5")
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "hint")
    restored = restore(snapshot(m2))
    snapshot(legacy) == "charge 60.0 20 80 7.4 30 5.0" and
        legacy.challenge.status == 0 and
        Str.starts_with(snapshot(m2), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        restored.ok and
        restored.challenge.status == 1 and
        restored.challenge.hint_used and
        List.is_empty(restored.challenge.prev) and
        snapshot(restored) == snapshot(m2) and
        restore(snapshot(legacy)) == legacy
}

## Challenge oracle (second pass): playing to the goal completes the
## campaign. Seed 0: round 1 time 240 (+100), round 2 cost 572 (+110),
## round 3 range 239 km (45.0 kWh x 5.3 km/kWh = 238.5, nearest 239,
## +120) reaches 330 >= 300; next banks it and round 4 (level 2, time
## 275 minutes) can still be lost outright.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "240")
    m3 = update(m2, 1, "next")
    m4 = update(m3, 1, "572")
    m5 = update(m4, 1, "next")
    m6 = update(m5, 1, "239")
    m7 = update(m6, 1, "next")
    m8 = update(m7, 1, "100")
    m9 = update(m8, 1, "999")
    m10 = update(m9, 1, "100")
    m6.ok and
        Str.contains(m6.message, "Correct! +120 pts") and
        Str.contains(m6.message, "Goal reached - campaign complete!") and
        Str.contains(view(m6), "Challenge Score: 330") and
        Str.contains(view(m6), "GOAL!") and
        List.any(lines(m6), |l| Str.contains(l, "Campaign complete!")) and
        m7.ok and
        m7.challenge.round == 4 and
        Str.contains(m7.message, "Score banked: 330.") and
        Str.contains(m7.message, "Campaign complete") and
        Str.contains(m9.message, "DANGER: last try!") and
        m10.ok and
        m10.challenge.status == 3 and
        Str.contains(m10.message, "Answer was 275 minutes") and
        Str.contains(view(m10), "Challenge Score: 330")
}

## Challenge oracle (second pass): skipping mid-round costs 25 and never
## reveals the answer, so undo cannot turn a skip into a free win; the
## round can then still be lost to completion. Unit answers and
## guess-with-unit parse as answers.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "next")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "100 minutes")
    m5 = update(m4, 1, "guess 999 minutes")
    m6 = update(m5, 1, "100")
    n1 = update(init(0), 1, "challenge")
    n2 = update(n1, 1, "100")
    n3 = update(n2, 1, "999")
    n4 = update(n3, 1, "next")
    m2.ok and
        m2.challenge.round == 2 and
        Str.contains(m2.message, "Skipped round 1 (-25 pts, answer hidden)") and
        !Str.contains(m2.message, "240") and
        Str.contains(view(m2), "Challenge Score: -25") and
        m3.ok and
        m3.challenge.round == 1 and
        m3.challenge.tries == 3 and
        Str.contains(view(m3), "Challenge Score: 0") and
        Str.contains(m4.message, "Too low.") and
        Str.contains(m5.message, "Too high.") and
        Str.contains(m5.message, "DANGER: last try!") and
        m6.challenge.status == 3 and
        Str.contains(m6.message, "Answer was 240 minutes") and
        n3.challenge.tries == 1 and
        n4.ok and
        n4.challenge.status == 1 and
        n4.challenge.round == 2 and
        Str.contains(view(n4), "Challenge Score: -25")
}

## Challenge oracle: reset during a game clears only the game
## (calculator, presets, history kept; undo resumes it), restart starts
## a fresh seeded game keeping the calculator, plain idle reset still
## preserves the setup, and only reset all clears everything.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save home")
    m3 = update(m2, 1, "challenge")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "reset")
    m6 = update(m5, 1, "undo")
    m7 = update(m6, 1, "restart")
    m8 = update(m7, 1, "reset")
    m9 = update(m8, 1, "reset")
    m10 = update(m9, 1, "reset all")
    m5.ok and
        m5.challenge.status == 0 and
        Str.starts_with(snapshot(m5), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        List.len(Workspace.list_presets(m5.workspace)) == 1 and
        Str.contains(m5.message, "Calculator and workspace unchanged") and
        m6.ok and
        m6.challenge.status == 1 and
        m6.challenge.hint_used and
        Str.contains(view(m6), "Challenge Score: -25") and
        Str.starts_with(snapshot(m6), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        m7.ok and
        m7.challenge.status == 1 and
        m7.challenge.round == 1 and
        m7.seed != m6.seed and
        Str.contains(view(m7), "Challenge Score: -25") and
        Str.starts_with(snapshot(m7), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        m8.challenge.status == 0 and
        Str.starts_with(snapshot(m8), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        m9.challenge.status == 0 and
        Str.starts_with(snapshot(m9), "charge 60.0 20 80 7.4 30 5.0") and
        List.len(Workspace.list_presets(m9.workspace)) == 1 and
        Str.contains(m9.message, "preserved") and
        m10.challenge.status == 0 and
        Str.starts_with(snapshot(m10), "|ev1:") and
        List.is_empty(Workspace.list_presets(m10.workspace))
}

## Challenge oracle: calculator/workspace commands are paused while a
## game is live, so undo there is challenge navigation; quit resumes the
## calculator and undo after quit resumes the game.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "charge 60 20 80 7.4 30 5")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "charge 60 20 80 7.4 30 5")
    n1 = example(init(0))
    n2 = update(n1, 1, "challenge")
    n3 = update(n2, 1, "quit")
    n4 = update(n3, 1, "undo")
    k1 = update(example(init(0)), 1, "challenge")
    k2 = update(k1, 1, "presets")
    k3 = update(k2, 1, "undo")
    !m2.ok and
        m3.ok and
        m3.challenge.status == 0 and
        Str.starts_with(snapshot(m3), "|ev1:") and
        m4.ok and
        Str.starts_with(snapshot(m4), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        n3.challenge.status == 0 and
        n4.ok and
        n4.challenge.status == 1 and
        Str.starts_with(snapshot(n4), "charge 60.0 20 80 7.4 30 5.0|ev1:") and
        !k2.ok and
        k3.ok and
        k3.challenge.status == 0 and
        Str.starts_with(snapshot(k3), "charge 60.0 20 80 7.4 30 5.0|ev1:")
}

## Challenge oracle (second pass): starting a fresh game over a banked
## score says so, and undo restores the discarded game.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "240")
    m3 = update(m2, 1, "challenge")
    m4 = update(m3, 1, "undo")
    m3.ok and
        m3.challenge.round == 1 and
        m3.challenge.status == 1 and
        Str.contains(m3.message, "previous score 100 after round 1 discarded") and
        Str.contains(view(m3), "Challenge Score: 0") and
        m4.ok and
        m4.challenge.status == 2 and
        Str.contains(view(m4), "Challenge Score: 100")
}

## Challenge oracle: export is paused mid-challenge like the rest of
## the calculator/workspace (its summaries could reveal the answer),
## while the rendered view still carries score/goal and one button row;
## after quit the export is machine-readable again.
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "export csv")
    m3 = update(m2, 1, "quit")
    m4 = update(m3, 1, "export csv")
    exported = Str.join_with(lines(m4), "\n")
    !m2.ok and
        Str.contains(m2.message, "Calculator paused") and
        Str.contains(view(m2), "Challenge Score: 0") and
        Str.contains(view(m2), "Goal: 300") and
        List.len(Str.split_on(view(m2), button_row(m2))) == 2 and
        m4.ok and
        Str.starts_with(exported, "kind,seq,name_or_label,input,summary") and
        !Str.contains(exported, "Challenge Score:") and
        !Str.contains(exported, "Buttons:")
}

## Challenge oracle (second pass): empty/unknown input mid-round and after
## a round guides instead of consuming a try or falling into legacy errors;
## help topics resolve; legacy snapshots restore through surrounding
## whitespace/newlines and head case, format unchanged.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "")
    m3 = update(m2, 1, "frobnicate")
    m4 = update(m3, 1, "240")
    m5 = update(m4, 1, "frobnicate")
    m6 = update(m5, 1, "240 minutes")
    m7 = update(m6, 1, "help challenge")
    m8 = update(m7, 1, "challenge help")
    !m2.ok and
        m2.challenge.tries == 3 and
        Str.contains(m2.message, "plain number (minutes)") and
        !m3.ok and
        m3.challenge.tries == 3 and
        m4.ok and
        m4.challenge.status == 2 and
        !m5.ok and
        Str.contains(m5.message, "Round over.") and
        !m6.ok and
        Str.contains(m6.message, "round over") and
        m7.ok and
        Str.contains(m7.message, "restart/quit") and
        m8.ok and
        Str.contains(m8.message, "restart/quit") and
        snapshot(restore("  CHARGE 60 20 80 7.4 30 5\n")) == "charge 60.0 20 80 7.4 30 5.0" and
        restore("charge 60 20 80 7.4 30 5") == restore("\ncharge 60 20 80 7.4 30 5  ")
}

## Challenge oracle: button labels typed verbatim drive the game. Win
## path uses only [Challenge]/[Next] plus plain-number answers to the
## goal; lose path uses [Challenge]/[Next]/[Reset] around wrong answers.
## The row is state-aware: no [Undo] once a hint/guess would be refunded.
expect {
    w1 = update(init(0), 1, "[Challenge]")
    w2 = update(w1, 1, "240")
    w3 = update(w2, 1, "[Next]")
    w4 = update(w3, 1, "572")
    w5 = update(w4, 1, "[next]")
    w6 = update(w5, 1, "239")
    l1 = update(init(0), 1, "[challenge]")
    l2 = update(l1, 1, "[Hint]")
    l3 = update(l2, 1, "100")
    l4 = update(l3, 1, "999")
    l5 = update(l4, 1, "100")
    l6 = update(l5, 1, "[Next]")
    l7 = update(l6, 1, "[Reset]")
    w1.ok and
        Str.contains(view(w1), "Buttons: [Hint] [Skip] [Undo] [Reset] [Help]") and
        w6.challenge.status == 2 and
        Str.contains(view(w6), "Challenge Score: 330") and
        Str.contains(view(w6), "Buttons: [Next] [Restart] [Reset] [Help]") and
        l2.ok and
        Str.contains(view(l2), "Buttons: [Skip] [Reset] [Help]") and
        l5.challenge.status == 3 and
        Str.contains(l5.message, "Grade: F") and
        l6.ok and
        l6.challenge.round == 2 and
        l7.ok and
        l7.challenge.status == 0 and
        Str.contains(view(l7), "Buttons: [Challenge] [Undo] [Reset] [Help]")
}

## Challenge oracle: invalid input never consumes a try or points:
## mismatched unit, absurd magnitude, negative guess, unknown words, and
## paused calculator/example/workspace commands all explain themselves.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "240 cents")
    m3 = update(m2, 1, "999999999")
    m4 = update(m3, 1, "guess -5")
    m5 = update(m4, 1, "example")
    m6 = update(m5, 1, "presets")
    m7 = update(m6, 1, "240 minutes")
    !m2.ok and
        Str.contains(m2.message, "does not match") and
        !m3.ok and
        Str.contains(m3.message, "far outside") and
        !m4.ok and
        !m5.ok and
        Str.contains(m5.message, "Calculator paused") and
        !m6.ok and
        m6.challenge.tries == 3 and
        Str.contains(view(m6), "Challenge Score: 0") and
        m7.ok and
        m7.challenge.status == 2 and
        Str.contains(m7.message, "Grade: S")
}

## Challenge oracle: undo cannot farm tries, hint cost, or a win. A
## wrong guess and a hint stick, the eventual win is graded for both,
## and undoing the win is refused before next banks the score.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "100")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "undo")
    m6 = update(m5, 1, "240")
    m7 = update(m6, 1, "undo")
    m8 = update(m7, 1, "next")
    !m3.ok and
        m3.challenge.tries == 2 and
        !m5.ok and
        m5.challenge.hint_used and
        Str.contains(view(m5), "Challenge Score: -25") and
        m6.ok and
        Str.contains(m6.message, "Grade: B") and
        Str.contains(view(m6), "Challenge Score: 75") and
        !m7.ok and
        m7.challenge.status == 2 and
        m8.ok and
        m8.challenge.round == 2 and
        Str.contains(view(m8), "Challenge Score: 75")
}

## Challenge oracle: the seed actually matters (seed 1 opens on cost
## 1114 cents, seed 2 on range 168 km, seed 0 on time 240 minutes) and
## skipping to round 13 reaches level 5 at -25 per skip, so the table
## wrap is a harder, differently-jittered round, not a repeat.
expect {
    a1 = update(init(1), 1, "challenge")
    a2 = update(a1, 1, "1114")
    b1 = update(init(2), 1, "challenge")
    b2 = update(b1, 1, "168")
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "skip")
    s3 = update(s2, 1, "skip")
    s4 = update(s3, 1, "skip")
    s5 = update(s4, 1, "skip")
    s6 = update(s5, 1, "skip")
    s7 = update(s6, 1, "skip")
    s8 = update(s7, 1, "skip")
    s9 = update(s8, 1, "skip")
    s10 = update(s9, 1, "skip")
    s11 = update(s10, 1, "skip")
    s12 = update(s11, 1, "skip")
    s13 = update(s12, 1, "skip")
    a2.ok and
        a2.challenge.status == 2 and
        b2.ok and
        b2.challenge.status == 2 and
        s13.ok and
        s13.challenge.round == 13 and
        Str.contains(view(s13), "Challenge Score: -300") and
        List.any(lines(s13), |l| Str.contains(l, "Level 5"))
}

## Challenge oracle: forged snapshot suffixes are dropped, not trusted
## (inflated score / wrong scenario), the calculator survives, and a
## non-zero seed is preserved additively over the legacy format.
expect {
    forged = restore("charge 60 20 80 7.4 30 5|ev1:0,1,1,99999,0,0,3,0,0,0,240,-")
    seeded = restore(snapshot(example(init(42))))
    !forged.ok and
        forged.challenge.status == 0 and
        snapshot(forged) == "charge 60.0 20 80 7.4 30 5.0" and
        Str.contains(forged.message, "was dropped") and
        seeded.ok and
        seeded.seed == 42 and
        seeded.challenge.status == 0 and
        snapshot(seeded) == snapshot(example(init(42)))
}

## Challenge oracle: seven straight wins (seed 0 answers 240, 572, 239,
## 275, 1176, 271, 399) show the streak bonus capping at +50: awards
## 100+110+120+130+140+150+150 = 900, not an uncapped 910.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "240")
    m3 = update(update(m2, 1, "next"), 1, "572")
    m4 = update(update(m3, 1, "next"), 1, "239")
    m5 = update(update(m4, 1, "next"), 1, "275")
    m6 = update(update(m5, 1, "next"), 1, "1176")
    m7 = update(update(m6, 1, "next"), 1, "271")
    m8 = update(update(m7, 1, "next"), 1, "399")
    m8.ok and
        m8.challenge.round == 7 and
        m8.challenge.streak == 7 and
        Str.contains(m8.message, "Correct! +150 pts") and
        Str.contains(view(m8), "Challenge Score: 900")
}

## Challenge oracle (JG): hint debt cannot be laundered through reset,
## restart, quit, double reset, or reset all; carried debt is capped.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "hint")
    m2 = update(update(m1, 1, "reset"), 1, "challenge")
    m3 = update(m2, 1, "restart")
    m4 = update(update(m3, 1, "quit"), 1, "challenge")
    m5 = update(update(update(m4, 1, "reset"), 1, "reset"), 1, "challenge")
    m6 = update(update(m5, 1, "reset all"), 1, "challenge")
    c1 = update(update(init(0), 1, "challenge"), 1, "hint")
    c2 = update(update(c1, 1, "skip"), 1, "hint")
    c3 = update(update(c2, 1, "skip"), 1, "hint")
    c4 = update(c3, 1, "restart")
    Str.contains(view(m2), "Challenge Score: -25") and
        Str.contains(view(m3), "Challenge Score: -25") and
        Str.contains(view(m4), "Challenge Score: -25") and
        Str.contains(view(m5), "Challenge Score: -25") and
        m5.seed != m4.seed and
        Str.contains(view(m6), "Challenge Score: -25") and
        Str.contains(view(c3), "Challenge Score: -125") and
        Str.contains(view(c4), "Challenge Score: -100")
}

## Challenge oracle (JG): grade D is reachable (hint plus last try), a
## loss eases the next round on a fresh board, the following win burns
## the ease and escalates again, and SCORE/GOAL/GRADE/DANGER labels
## show in idle, playing, danger, and won states.
expect {
    d1 = update(update(init(0), 1, "challenge"), 1, "hint")
    d2 = update(update(d1, 1, "100"), 1, "999")
    d3 = update(d2, 1, "240")
    e1 = update(update(update(update(init(0), 1, "challenge"), 1, "100"), 1, "999"), 1, "100")
    e2 = update(e1, 1, "next")
    e3 = update(e2, 1, "572")
    e4 = update(e3, 1, "next")
    Str.contains(d3.message, "Grade: D") and
        Str.contains(view(d3), "Challenge Score: 75") and
        e1.challenge.status == 3 and
        Str.contains(e1.message, "Grade: F") and
        e2.challenge.round == 2 and
        e2.challenge.ease == 1 and
        Str.contains(e2.message, "Loss eases") and
        e3.ok and
        e3.challenge.status == 2 and
        e4.challenge.round == 3 and
        e4.challenge.ease == 0 and
        Str.contains(e4.message, "Win escalates") and
        Str.contains(view(init(0)), "Challenge Score: 0") and
        Str.contains(view(init(0)), "Goal: 300") and
        Str.contains(view(init(0)), "Grade: -") and
        Str.contains(view(init(0)), "Danger: none") and
        Str.contains(view(init(0)), "Buttons: [Challenge] [Help]") and
        Str.contains(view(d2), "Danger: DANGER! last try") and
        Str.contains(view(d3), "Grade: D")
}

## Challenge oracle (JG): junk and wrong-arity input is an ERROR with
## zero state change in every state, never a notice that mutates.
expect {
    m1 = update(init(0), 1, "challenge")
    j1 = update(m1, 1, "frobnicate")
    j2 = update(m1, 1, "hint extra")
    j3 = update(m1, 1, "guess")
    j4 = update(m1, 1, "")
    w1 = update(m1, 1, "240")
    w2 = update(w1, 1, "240")
    w3 = update(w1, 1, "hint")
    w4 = update(w1, 1, "")
    !j1.ok and !j2.ok and !j3.ok and !j4.ok and
        j1.challenge == m1.challenge and
        j2.challenge == m1.challenge and
        j3.challenge == m1.challenge and
        j4.challenge == m1.challenge and
        !update(init(0), 1, "hint").ok and
        !update(init(0), 1, "quit").ok and
        !w2.ok and !w3.ok and !w4.ok and
        w2.challenge == w1.challenge and
        Str.contains(view(w1), "Challenge Score: 100")
}

## Challenge oracle (JG): carried debt survives snapshot restore,
## forged idle debt / ease / suffix junk is dropped, and neither
## undo-to-idle nor clearing history replays the memorised board.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "hint")
    m2 = update(m1, 1, "reset")
    restored = restore(snapshot(m2))
    m3 = update(restored, 1, "challenge")
    forged_debt = restore("|ev1:0,0,0,0,999,0,3,0,0,0,0,-")
    forged_ease = restore("${snapshot(update(init(0), 1, "challenge"))},5")
    suffix_junk = restore("${snapshot(update(init(0), 1, "challenge"))} junk")
    u1 = update(init(0), 1, "challenge")
    u2 = update(update(u1, 1, "undo"), 1, "challenge")
    r1 = update(init(0), 1, "challenge")
    r2 = update(update(update(r1, 1, "reset"), 1, "reset"), 1, "challenge")
    restored.ok and
        restored.challenge.status == 0 and
        restored.challenge.score_debt == 25 and
        Str.contains(view(m3), "Challenge Score: -25") and
        !forged_debt.ok and
        forged_debt.challenge.status == 0 and
        snapshot(forged_debt) == "" and
        !forged_ease.ok and
        forged_ease.challenge.status == 0 and
        !suffix_junk.ok and
        suffix_junk.challenge.status == 0 and
        u2.seed != u1.seed and
        r2.seed != r1.seed
}
