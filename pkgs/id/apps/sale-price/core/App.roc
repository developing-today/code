import kit.Commands
import kit.Panel
import lib.RocJson
import shared.Portions
import util.Workspace
import util.WorkspaceView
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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    buttons = if model.challenge_phase == 1 {
        [
            { id: "hint", action: "hint", label: "Hint" },
            { id: "quit", action: "quit", label: "Quit" },
            { id: "help", action: "help", label: "Help" },
            { id: "reset", action: "reset", label: "Reset" },
        ]
    } else if model.challenge_phase != 0 {
        [
            { id: "next", action: "next", label: "Next" },
            { id: "challenge", action: "challenge", label: "Challenge" },
            { id: "example", action: "example", label: "Example" },
            { id: "help", action: "help", label: "Help" },
            { id: "reset", action: "reset", label: "Reset" },
        ]
    } else {
        [
            { id: "challenge", action: "challenge", label: "Challenge" },
            { id: "example", action: "example", label: "Example" },
            { id: "help", action: "help", label: "Help" },
            { id: "reset", action: "reset", label: "Reset" },
        ]
    }
    guidance = if model.challenge_phase == 1 {
        "Goal: enter the exact total each round before your lives run out. Enter answer <total>; the calculator is locked mid-round."
    } else {
        "Goal: clear all 5 challenge rounds by entering each exact total. Calculator: sale <price> <discount%> <tax%>."
    }
    Panel.render(Panel.append_line(panel(model), guidance), buttons)
}

## Verbatim state-aware command row for the line-based terminal view.
## It lists the exact tokens
## valid right now, including the argument commands answer and sale.
footer : Model -> Str
footer = |model| if model.challenge_phase == 1 {
    "Goal: enter the exact total each round before your lives run out; the calculator is locked mid-round.\nButtons: answer <total> | hint | quit | help | reset"
} else if model.challenge_phase != 0 {
    "Goal: clear all 5 challenge rounds by entering each exact total.\nButtons: next | challenge | sale <price> <discount%> <tax%> | example | help | reset"
} else {
    "Goal: clear all 5 challenge rounds by entering each exact total. Calculator: sale <price> <discount%> <tax%>.\nButtons: challenge | sale <price> <discount%> <tax%> | example | help | reset"
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${footer(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

## Reset is intercepted before the dispatcher builtin (which would rebuild
## from init and wipe the campaign): reset only clears the calculator and
## keeps the challenge, score, hint debt, seed, and workspace setup.
update : Model, U64, Str -> Model
update = |model, _pid, raw| if raw == "reset" or raw == "Reset" or raw == "RESET" {
    reset_model(model)
} else if Str.starts_with(raw, "reset ") or Str.starts_with(raw, "Reset ") or Str.starts_with(raw, "RESET ") {
    error_notice(model, "Enter reset on its own to clear the calculator; your challenge and score are kept.")
} else if Str.starts_with(raw, "example ") or Str.starts_with(raw, "Example ") or Str.starts_with(raw, "EXAMPLE ") {
    error_notice(model, "Enter example on its own.")
} else if Str.starts_with(raw, "help ") or Str.starts_with(raw, "Help ") or Str.starts_with(raw, "HELP ") {
    error_notice(model, "Enter help on its own. ${help}")
} else {
    Commands.dispatch(model, raw, 160, "Tax applies after the discount. Use 25 for 25% and 0 for no tax. ${help} ${ws_help}", { reset: init, example, apply: run_words })
}

notice : Model, Str -> Model
notice = |model, message| { ..model, ok: Bool.True, workspace_view: Calc, message }

## Junk, mistimed, extra-word, and locked-out input is an ERROR and
## changes no game state at all: score, lives, hints, debt, calculator,
## workspace, and even the current workspace view all survive it; only
## ok/message report the rejection.
error_notice : Model, Str -> Model
error_notice = |model, message| { ..model, ok: Bool.False, message: "ERROR: ${message}" }

## Button labels typed with a capital first letter work even if the host
## does not canonicalise case before dispatch.
canonical_verb : List(Str) -> Str
canonical_verb = |words| {
    verb = Commands.arg(words, 0)
    if verb == "Challenge" {
        "challenge"
    } else if verb == "Answer" {
        "answer"
    } else if verb == "Hint" {
        "hint"
    } else if verb == "Next" {
        "next"
    } else if verb == "Quit" {
        "quit"
    } else if verb == "Example" {
        "example"
    } else if verb == "Help" {
        "help"
    } else if verb == "Reset" {
        "reset"
    } else if verb == "Sale" {
        "sale"
    } else {
        verb
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    verb = canonical_verb(words)
    if is_challenge_cmd(words) {
        challenge_cmd(model, words)
    } else if verb == "example" {
        if List.len(words) == 1 {
            example(model)
        } else {
            error_notice(model, "Enter example on its own.")
        }
    } else if verb == "help" {
        if List.len(words) != 1 {
            error_notice(model, "Enter help on its own. ${help}")
        } else if model.challenge_phase == 1 {
            notice(model, "${help} ${challenge_prompt(model)}")
        } else {
            notice(model, help)
        }
    } else if verb == "reset" {
        if List.len(words) == 1 {
            reset_model(model)
        } else {
            error_notice(model, "Enter reset on its own to clear the calculator; your challenge and score are kept.")
        }
    } else if model.challenge_phase == 1 {
        ## The calculator and workspace are an oracle for the exact total,
        ## so both are locked mid-round; every such input gets feedback
        ## and never costs a life.
        if verb == "sale" or verb == "preset" or verb == "presets" or verb == "history" or verb == "pin" or verb == "compare" or verb == "undo" or verb == "redo" or verb == "export" {
            error_notice(model, "Calculator and workspace locked during a challenge round. ${challenge_prompt(model)}")
        } else {
            error_notice(model, "Unknown command. Enter answer <total>, or Buttons: answer <total> | hint | quit | help | reset. ${challenge_prompt(model)}")
        }
    } else if model.challenge_phase != 0 and (verb == "undo" or verb == "redo" or (verb == "preset" and Commands.arg(words, 1) == "load")) {
        error_notice(model, "Undo, redo and preset load are locked while a challenge campaign is active, so score, lives and hints cannot be rewound. ${Commands.arg(challenge_lines(model), 0)}")
    } else if is_workspace_verb(verb) and !workspace_cmd_valid(words) {
        ## Junk workspace shapes (undo extra, export bogus, pin c, ...)
        ## never execute: ERROR with zero state change, instead of
        ## whatever the workspace layer might make of extra words.
        error_notice(model, "Enter a workspace command exactly as shown. ${ws_help}")
    } else {
        match handle_workspace(model, words) {
            Handled(next) => if next.ok or Str.starts_with(next.message, "ERROR:") {
                next
            } else {
                { ..next, message: "ERROR: ${next.message}" }
            }
            NotWorkspace => apply(model, words)
        }
    }
}

is_workspace_verb : Str -> Bool
is_workspace_verb = |verb| verb == "preset" or verb == "presets" or verb == "history" or verb == "pin" or verb == "compare" or verb == "undo" or verb == "redo" or verb == "export"

workspace_cmd_valid : List(Str) -> Bool
workspace_cmd_valid = |words| {
    verb = Commands.arg(words, 0)
    sub = Commands.arg(words, 1)
    if verb == "preset" {
        List.len(words) >= 3 and (sub == "save" or sub == "load" or sub == "del")
    } else if verb == "presets" or verb == "compare" or verb == "undo" or verb == "redo" {
        List.len(words) == 1
    } else if verb == "history" {
        List.len(words) == 1 or (List.len(words) == 2 and sub == "clear")
    } else if verb == "pin" {
        List.len(words) == 2 and (sub == "a" or sub == "b")
    } else if verb == "export" {
        List.len(words) == 2 and (sub == "csv" or sub == "md" or sub == "json" or sub == "graph")
    } else {
        Bool.False
    }
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    cents : U64,
    discount : U64,
    tax : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : U64,
    challenge_lives : U64,
    challenge_phase : U64,
    challenge_streak : U64,
    challenge_banked : U64,
    challenge_hints : U64,
    challenge_debt : U64,
    challenge_seed : U64,
}

title = "Sale Price"
app_id = "sale-price"
history_cap = 32
help = "Enter price, discount % and sales tax %. Try sale 60 10 5. Challenge: challenge, answer <total>, hint (max 2 per set, -25), quit, next. Calculator locked during a challenge round."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |seed| {
    cents: Portions.invalid,
    discount: 0,
    tax: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_lives: 0,
    challenge_phase: 0,
    challenge_streak: 0,
    challenge_banked: 0,
    challenge_hints: 0,
    challenge_debt: 0,
    challenge_seed: seed % 1000,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, cents: Portions.invalid, discount: 0, tax: 0 }

## Reset clears only the calculator; the campaign, banked score, hint
## debt, seed, and workspace all survive it.
reset_model : Model -> Model
reset_model = |model| {
    next = { ..reset_fields(model), ok: Bool.True, workspace_view: Calc }
    if model.challenge_phase == 1 {
        { ..next, message: "Calculator cleared; challenge kept. ${challenge_prompt(next)}" }
    } else if model.challenge_phase != 0 {
        { ..next, message: "Calculator cleared; challenge score kept. ${Commands.arg(challenge_lines(next), 0)}" }
    } else {
        { ..next, message: help }
    }
}

## The example is deliberately not any challenge round, and it is locked
## mid-round so it can neither leak an answer nor clear the campaign.
example : Model -> Model
example = |model| if model.challenge_phase == 1 {
    error_notice(model, "Example locked during a challenge round. ${challenge_prompt(model)}")
} else {
    apply(model, ["sale", "60", "10", "5"])
}

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    cents = Portions.amount(Commands.arg(words, 1), 2)
    discount = Portions.amount(Commands.arg(words, 2), 2)
    tax = Portions.amount(Commands.arg(words, 3), 2)
    if canonical_verb(words) != "sale" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "ERROR: ${help}" }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "ERROR: Enter an original price from 0 to 999999.99." }
    } else if discount > 10000 {
        { ..model, ok: Bool.False, message: "ERROR: Enter a discount from 0 to 100% with up to two decimals." }
    } else if tax > 10000 {
        { ..model, ok: Bool.False, message: "ERROR: Enter sales tax from 0 to 100% with up to two decimals." }
    } else {
        { ..model, cents, discount, tax, ok: Bool.True, message: "The discount applies before sales tax." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| if is_challenge_cmd(words) {
    challenge_cmd(model, words)
} else if model.challenge_phase == 1 {
    error_notice(model, "Calculator locked during a challenge round. ${challenge_prompt(model)}")
} else {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    words = Str.split_on(input, " ")
    base = { ..clear_challenge(reset_fields(model)), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else if has_challenge_suffix(words) {
        offset = if Commands.arg(words, 0) == "sale" { 4 } else { 0 }
        loaded = if offset == 4 {
            parse_calc(base, ["sale", Commands.arg(words, 1), Commands.arg(words, 2), Commands.arg(words, 3)])
        } else {
            base
        }
        if loaded.ok and challenge_suffix_valid(words, offset) {
            restored = with_challenge(loaded, words, offset)
            { ..restored, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    } else {
        loaded = parse_calc(base, words)
        if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    }
}

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
    }
}

## Pad the fraction to exactly the width of the divisor minus one digit.
fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

## Both rates are basis points. Round each line once to the nearest
## cent, halves up. Products fit within 100 million cents x 10000.
portion : U64, U64 -> U64
portion = |cents, rate| (cents * rate + 5000) / 10000

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.cents == Portions.invalid or !model.ok {
        []
    } else {
        saved = portion(model.cents, model.discount)
        subtotal = model.cents - saved
        tax = portion(subtotal, model.tax)
        [
            "Total: $${fixed(subtotal + tax, 100)}",
            "You save $${fixed(saved, 100)}",
            "Sale price: $${fixed(subtotal, 100)}",
            "Sales tax: $${fixed(tax, 100)}",
        ]
    }
}

lines : Model -> List(Str)
lines = |model| {
    if model.challenge_phase == 1 {
        ## Never show a pre-existing calculation mid-round: it could be
        ## the current round's exact total set up before starting.
        challenge_lines(model)
    } else {
        ## An ERROR keeps the workspace view it interrupted; calc_lines
        ## is already empty when ok is False, so nothing stale leaks.
        match model.workspace_view {
            Lines(extra) => extra
            Calc => List.concat(challenge_lines(model), calc_lines(model))
        }
    }
}

## Arcade challenge: phase 0 inactive, 1 playing, 2 won, 3 lost, 4 quit.
## Challenge commands are intercepted before the workspace so they never
## commit a workspace entry; the calculator and workspace are locked
## mid-round so they cannot act as an oracle for the exact total.
ChallengeSpec : {
    cents : U64,
    discount : U64,
    tax : U64,
}

is_challenge_cmd : List(Str) -> Bool
is_challenge_cmd = |words| {
    verb = canonical_verb(words)
    verb == "challenge" or verb == "answer" or verb == "hint" or verb == "next" or verb == "quit"
}

## Clears the campaign but keeps the seed (the player's setup). Used when
## a workspace snapshot without challenge state is loaded from inactive.
clear_challenge : Model -> Model
clear_challenge = |model| {
    ..model,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_lives: 0,
    challenge_phase: 0,
    challenge_streak: 0,
    challenge_banked: 0,
    challenge_hints: 0,
    challenge_debt: 0,
}

## Escalating rounds (price cents, discount bp, tax bp). The seed shifts
## every round so campaigns differ; harder sets lift price, discount, and
## tax without a set cap (rates clamp, price keeps rising), so next never
## replays an identical, memorised set for free score.
challenge_spec : U64, U64, U64 -> ChallengeSpec
challenge_spec = |set_no, round_no, seed| {
    base = match round_no {
        1 => { cents: 8000, discount: 2500, tax: 550 }
        2 => { cents: 12000, discount: 3000, tax: 800 }
        3 => { cents: 4999, discount: 2000, tax: 625 }
        4 => { cents: 19950, discount: 4000, tax: 750 }
        _ => { cents: 7525, discount: 1500, tax: 975 }
    }
    seed_lift = seed % 5
    ## Seeds under 5 keep the original rounds; higher seeds (reached by
    ## restarting a finished campaign, which advances the seed) shift
    ## the board again so a memorised set does not simply replay.
    seed_cycle = (seed / 5) % 7
    discount_raw = base.discount + set_no * 125 + seed_lift * 37 + seed_cycle * 29
    tax_raw = base.tax + set_no * 25 + seed_lift * 13 + seed_cycle * 7
    {
        cents: base.cents + set_no * 1375 + seed_lift * 317 + seed_cycle * 211,
        discount: if discount_raw > 7500 { 7500 } else { discount_raw },
        tax: if tax_raw > 1500 { 1500 } else { tax_raw },
    }
}

challenge_subtotal : ChallengeSpec -> U64
challenge_subtotal = |spec| spec.cents - portion(spec.cents, spec.discount)

challenge_total : ChallengeSpec -> U64
challenge_total = |spec| {
    subtotal = challenge_subtotal(spec)
    subtotal + portion(subtotal, spec.tax)
}

challenge_prompt : Model -> Str
challenge_prompt = |model| {
    spec = challenge_spec(model.challenge_set, model.challenge_round, model.challenge_seed)
    round_no = model.challenge_round
    score = model.challenge_score
    lives = model.challenge_lives
    set_part = if model.challenge_set == 0 {
        ""
    } else {
        set_no = model.challenge_set + 1
        " (set ${set_no.to_str()})"
    }
    debt_part = if model.challenge_debt > 0 {
        debt = model.challenge_debt
        " Debt ${debt.to_str()}"
    } else {
        ""
    }
    danger = if lives == 1 { " DANGER: 1 life left!" } else { "" }
    "Challenge round ${round_no.to_str()}/5${set_part} Score ${score.to_str()} Lives ${lives.to_str()}${debt_part}: $${fixed(spec.cents, 100)} at ${fixed(spec.discount, 100)}% off + ${fixed(spec.tax, 100)}% tax - enter: answer <total>${danger}"
}

## Grade from points earned this set, net of unpaid hint debt. Only a
## flawless, hint-free win earns S; a loss or quit caps at D/F honestly.
challenge_grade : Model -> Str
challenge_grade = |model| {
    earned_raw = if model.challenge_score > model.challenge_banked {
        model.challenge_score - model.challenge_banked
    } else {
        0
    }
    earned = if earned_raw > model.challenge_debt {
        earned_raw - model.challenge_debt
    } else {
        0
    }
    if model.challenge_phase != 2 {
        if earned >= 300 { "D" } else { "F" }
    } else if earned >= 700 and model.challenge_lives == 3 and model.challenge_debt == 0 {
        "S"
    } else if earned >= 660 {
        ## Bands match reachable win totals (about 610..700): A is a
        ## near-clean win, B a hinted or scrappy one, C the floor.
        "A"
    } else if earned >= 630 {
        "B"
    } else {
        "C"
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    score = model.challenge_score
    lives = model.challenge_lives
    round_no = model.challenge_round
    if model.challenge_phase == 1 {
        [
            challenge_prompt(model),
            "Goal: enter the exact total each round; correct +100 plus round/streak bonuses, wrong loses a life, hint -25 (max 2 per set, debt if score is low), quit ends the set.",
        ]
    } else if model.challenge_phase == 2 {
        [
            "=== CHALLENGE WON === Grade ${challenge_grade(model)} Score ${score.to_str()} Lives ${lives.to_str()}",
            "Enter next for a harder set (score banked), or challenge to restart from set 1.",
        ]
    } else if model.challenge_phase == 3 {
        [
            "=== CHALLENGE LOST === Grade ${challenge_grade(model)} Score ${score.to_str()} Round ${round_no.to_str()}/5",
            "Enter next to retry this set (banked score and hint debt kept), or challenge to restart from set 1.",
        ]
    } else if model.challenge_phase == 4 {
        [
            "=== CHALLENGE ENDED === Grade ${challenge_grade(model)} Score ${score.to_str()} Round ${round_no.to_str()}/5",
            "Enter next to retry this set (banked score and hint debt kept), or challenge to restart from set 1.",
        ]
    } else {
        []
    }
}

## Starting a set keeps the seed and any unpaid hint debt, so retrying
## after a loss or quit never refunds a hint; only a fresh challenge
## from a terminal/inactive state (score back to 0) clears the debt.
start_challenge : Model, U64, U64, U64 -> Model
start_challenge = |model, set_no, banked, debt| {
    next = {
        ..model,
        challenge_set: set_no,
        challenge_round: 1,
        challenge_score: banked,
        challenge_lives: 3,
        challenge_phase: 1,
        challenge_streak: 0,
        challenge_banked: banked,
        challenge_hints: 0,
        challenge_debt: debt,
        ok: Bool.True,
        workspace_view: Calc,
    }
    { ..next, message: challenge_prompt(next) }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    verb = canonical_verb(words)
    if verb == "challenge" {
        if List.len(words) != 1 {
            error_notice(model, "Enter challenge on its own to start round 1. ${help}")
        } else if model.challenge_phase == 1 {
            error_notice(model, "Challenge already in play; finish this set or quit first, so lives, score and hints cannot be reset mid-round. ${challenge_prompt(model)}")
        } else if model.challenge_phase != 0 {
            ## Restarting a finished campaign advances the seed so the
            ## memorised board is not replayed verbatim for a fresh S.
            start_challenge({ ..model, challenge_seed: (model.challenge_seed + 1) % 1000 }, 0, 0, 0)
        } else {
            start_challenge(model, 0, 0, 0)
        }
    } else if verb == "next" {
        if List.len(words) != 1 {
            error_notice(model, "Enter next on its own after a win, loss or quit, or challenge to start.")
        } else if model.challenge_phase == 2 {
            start_challenge(model, model.challenge_set + 1, model.challenge_score, model.challenge_debt)
        } else if model.challenge_phase == 3 or model.challenge_phase == 4 {
            start_challenge(model, model.challenge_set, model.challenge_banked, model.challenge_debt)
        } else if model.challenge_phase == 1 {
            error_notice(model, "Finish this round first. ${challenge_prompt(model)}")
        } else {
            error_notice(model, "No set finished yet. Enter challenge to start round 1.")
        }
    } else if verb == "quit" {
        if List.len(words) != 1 {
            error_notice(model, "Enter quit on its own to end this set. ${challenge_prompt(model)}")
        } else if model.challenge_phase != 1 {
            error_notice(model, "No challenge round to quit. Enter challenge to start, or next after a win, loss or quit.")
        } else {
            next = { ..model, challenge_phase: 4, ok: Bool.True, workspace_view: Calc }
            score = model.challenge_score
            {
                ..next,
                message: "Quit. === CHALLENGE ENDED === Grade ${challenge_grade(next)} Score ${score.to_str()}. Enter next to retry this set, or challenge to restart from set 1.",
            }
        }
    } else if verb == "hint" {
        if List.len(words) != 1 {
            error_notice(model, "Enter hint on its own during a challenge round.")
        } else if model.challenge_phase != 1 {
            error_notice(model, "Hints work during a challenge round. Enter challenge to start.")
        } else if model.challenge_hints >= 2 {
            error_notice(model, "No hints left this set (max 2); no charge. ${challenge_prompt(model)}")
        } else {
            ## A hint always costs 25: paid from points earned this set
            ## first, the rest becomes debt that future gains repay, so
            ## it is never free at score 0 and retry cannot refund it.
            spec = challenge_spec(model.challenge_set, model.challenge_round, model.challenge_seed)
            available = if model.challenge_score > model.challenge_banked {
                model.challenge_score - model.challenge_banked
            } else {
                0
            }
            paid = if available >= 25 { 25 } else { available }
            hints = model.challenge_hints + 1
            hints_left = 2 - hints
            next = {
                ..model,
                challenge_score: model.challenge_score - paid,
                challenge_debt: model.challenge_debt + (25 - paid),
                challenge_hints: hints,
                ok: Bool.True,
                workspace_view: Calc,
            }
            {
                ..next,
                message: "Hint (-25): sale price is $${fixed(challenge_subtotal(spec), 100)}; add ${fixed(spec.tax, 100)}% tax on that. Hints left ${hints_left.to_str()}. ${challenge_prompt(next)}",
            }
        }
    } else if verb == "answer" {
        if model.challenge_phase != 1 {
            error_notice(model, "No challenge round in play. Enter challenge to start, or next after a win, loss or quit.")
        } else {
            answer = Portions.amount(Commands.arg(words, 1), 2)
            if List.len(words) != 2 or answer == Portions.invalid {
                error_notice(model, "Enter answer <total>, e.g. answer 56.70. No life lost. ${challenge_prompt(model)}")
            } else {
                spec = challenge_spec(model.challenge_set, model.challenge_round, model.challenge_seed)
                expected = challenge_total(spec)
                if answer == expected {
                    gain = 100 + (model.challenge_round - 1) * 10 + model.challenge_streak * 10
                    paid_debt = if gain >= model.challenge_debt { model.challenge_debt } else { gain }
                    score = model.challenge_score + gain - paid_debt
                    debt = model.challenge_debt - paid_debt
                    streak = model.challenge_streak + 1
                    debt_part = if paid_debt > 0 {
                        ", hint debt paid ${paid_debt.to_str()}"
                    } else {
                        ""
                    }
                    if model.challenge_round >= 5 {
                        next = {
                            ..model,
                            challenge_score: score,
                            challenge_debt: debt,
                            challenge_streak: streak,
                            challenge_phase: 2,
                            ok: Bool.True,
                            workspace_view: Calc,
                        }
                        {
                            ..next,
                            message: "Correct! +${gain.to_str()}${debt_part} === CHALLENGE WON === Grade ${challenge_grade(next)} Score ${score.to_str()}. Enter next for a harder set, or challenge to restart from set 1.",
                        }
                    } else {
                        next = {
                            ..model,
                            challenge_round: model.challenge_round + 1,
                            challenge_score: score,
                            challenge_debt: debt,
                            challenge_streak: streak,
                            ok: Bool.True,
                            workspace_view: Calc,
                        }
                        { ..next, message: "Correct! +${gain.to_str()}${debt_part}. ${challenge_prompt(next)}" }
                    }
                } else {
                    direction = if answer > expected { "too high" } else { "too low" }
                    lives = if model.challenge_lives >= 1 { model.challenge_lives - 1 } else { 0 }
                    if lives == 0 {
                        next = {
                            ..model,
                            challenge_lives: 0,
                            challenge_streak: 0,
                            challenge_phase: 3,
                            ok: Bool.True,
                            workspace_view: Calc,
                        }
                        score = model.challenge_score
                        {
                            ..next,
                            message: "Wrong - ${direction}. === CHALLENGE LOST === Grade ${challenge_grade(next)} Score ${score.to_str()}. Enter next to retry this set, or challenge to restart from set 1.",
                        }
                    } else {
                        next = {
                            ..model,
                            challenge_lives: lives,
                            challenge_streak: 0,
                            ok: Bool.True,
                            workspace_view: Calc,
                        }
                        { ..next, message: "Wrong - ${direction}, you lose a life. ${challenge_prompt(next)}" }
                    }
                }
            }
        }
    } else {
        error_notice(model, "Unknown command. ${help}")
    }
}

parse_count : Str -> U64
parse_count = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

## Suffix formats: legacy "challenge <set> <round> <score> <lives> <phase>
## <streak> <banked>" (8 words, or 12 after a sale) still restores with
## hints/debt/seed defaulted to 0; the current format appends
## "<hints> <debt> <seed>" (11 words, or 15 after a sale).
has_challenge_suffix : List(Str) -> Bool
has_challenge_suffix = |words| ((List.len(words) == 8 or List.len(words) == 11) and Commands.arg(words, 0) == "challenge") or ((List.len(words) == 12 or List.len(words) == 15) and Commands.arg(words, 0) == "sale" and Commands.arg(words, 4) == "challenge")

## Reject forged snapshots that no reachable play can produce: earned
## points are capped by the rounds actually cleared, streak by rounds
## played, banked by sets won, and terminal phases must match lives and
## round. Legacy snapshots keep the looser score check because the old
## hint could deduct below the banked score.
challenge_suffix_valid : List(Str), U64 -> Bool
challenge_suffix_valid = |words, offset| {
    set_no = parse_count(Commands.arg(words, offset + 1))
    round_no = parse_count(Commands.arg(words, offset + 2))
    score = parse_count(Commands.arg(words, offset + 3))
    lives = parse_count(Commands.arg(words, offset + 4))
    phase = parse_count(Commands.arg(words, offset + 5))
    streak = parse_count(Commands.arg(words, offset + 6))
    banked = parse_count(Commands.arg(words, offset + 7))
    legacy = List.len(words) == offset + 8
    hints = if legacy { 0 } else { parse_count(Commands.arg(words, offset + 8)) }
    debt = if legacy { 0 } else { parse_count(Commands.arg(words, offset + 9)) }
    seed = if legacy { 0 } else { parse_count(Commands.arg(words, offset + 10)) }
    earned_cap = if phase == 2 {
        700
    } else {
        match round_no {
            1 => 0
            2 => 100
            3 => 220
            4 => 360
            _ => 520
        }
    }
    streak_cap = if phase == 2 {
        5
    } else if phase == 3 {
        0
    } else if round_no >= 1 {
        round_no - 1
    } else {
        0
    }
    ## Bounds before arithmetic: forged fields can be the invalid
    ## sentinel or near-U64 values, so no addition, subtraction, or
    ## multiplication touches them until they are inside sane caps.
    ## Legacy snapshots get the same round-based earned cap (a legacy
    ## round-1 score of 700 is forged, not an old hint deduction).
    score_ok = if score > 9999999 or banked > 9999999 {
        Bool.False
    } else if legacy {
        score <= banked + earned_cap
    } else {
        score >= banked and score - banked <= earned_cap
    }
    banked_ok = if set_no > 99999 {
        Bool.False
    } else if set_no == 0 {
        banked == 0
    } else {
        banked <= set_no * 700
    }
    set_no != Portions.invalid
    and set_no <= 99999
    and round_no >= 1
    and round_no <= 5
    and score != Portions.invalid
    and score <= 9999999
    and lives != Portions.invalid
    and lives <= 3
    and phase >= 1
    and phase <= 4
    and streak != Portions.invalid
    and streak <= streak_cap
    and banked != Portions.invalid
    and banked <= 9999999
    and hints != Portions.invalid
    and hints <= 2
    and debt != Portions.invalid
    and debt <= 999999
    and seed != Portions.invalid
    and seed <= 999
    and score_ok
    and banked_ok
    and (phase != 3 or lives == 0)
    and (phase == 3 or lives >= 1)
    and (phase != 2 or round_no == 5)
    and (phase != 2 or streak >= 1)
}

with_challenge : Model, List(Str), U64 -> Model
with_challenge = |model, words, offset| {
    legacy = List.len(words) == offset + 8
    next = {
        ..model,
        challenge_set: parse_count(Commands.arg(words, offset + 1)),
        challenge_round: parse_count(Commands.arg(words, offset + 2)),
        challenge_score: parse_count(Commands.arg(words, offset + 3)),
        challenge_lives: parse_count(Commands.arg(words, offset + 4)),
        challenge_phase: parse_count(Commands.arg(words, offset + 5)),
        challenge_streak: parse_count(Commands.arg(words, offset + 6)),
        challenge_banked: parse_count(Commands.arg(words, offset + 7)),
        challenge_hints: if legacy { 0 } else { parse_count(Commands.arg(words, offset + 8)) },
        challenge_debt: if legacy { 0 } else { parse_count(Commands.arg(words, offset + 9)) },
        challenge_seed: if legacy { 0 } else { parse_count(Commands.arg(words, offset + 10)) },
        ok: Bool.True,
        workspace_view: Calc,
    }
    { ..next, message: Commands.arg(challenge_lines(next), 0) }
}

## Store the last valid inputs so a bad edit never overwrites the calculation.
## Inactive challenge keeps the legacy format byte-identical; an active
## challenge appends its state, or stands alone when no calculation exists.
snapshot : Model -> Str
snapshot = |m| if m.challenge_phase == 0 {
    if m.cents == Portions.invalid {
        ""
    } else {
        "sale ${fixed(m.cents, 100)} ${fixed(m.discount, 100)} ${fixed(m.tax, 100)}"
    }
} else {
    set_no = m.challenge_set
    round_no = m.challenge_round
    score = m.challenge_score
    lives = m.challenge_lives
    phase = m.challenge_phase
    streak = m.challenge_streak
    banked = m.challenge_banked
    hints = m.challenge_hints
    debt = m.challenge_debt
    seed = m.challenge_seed
    suffix = "challenge ${set_no.to_str()} ${round_no.to_str()} ${score.to_str()} ${lives.to_str()} ${phase.to_str()} ${streak.to_str()} ${banked.to_str()} ${hints.to_str()} ${debt.to_str()} ${seed.to_str()}"
    if m.cents == Portions.invalid {
        suffix
    } else {
        "sale ${fixed(m.cents, 100)} ${fixed(m.discount, 100)} ${fixed(m.tax, 100)} ${suffix}"
    }
}

restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    if has_challenge_suffix(words) {
        offset = if Commands.arg(words, 0) == "sale" { 4 } else { 0 }
        base = if offset == 4 {
            parse_calc(init(0), ["sale", Commands.arg(words, 1), Commands.arg(words, 2), Commands.arg(words, 3)])
        } else {
            init(0)
        }
        if base.ok and challenge_suffix_valid(words, offset) {
            with_challenge(base, words, offset)
        } else if base.ok {
            base
        } else {
            init(0)
        }
    } else if Str.starts_with(text, "sale ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: a receipt, exact half-cent boundaries, zero and full discounts.
expect lines(example(init(0))) == ["Total: $56.70", "You save $6.00", "Sale price: $54.00", "Sales tax: $2.70"]
expect lines(update(init(0), 1, "sale 0.03 50 50")) == ["Total: $0.02", "You save $0.02", "Sale price: $0.01", "Sales tax: $0.01"]
expect lines(update(init(0), 1, "sale 999999.99 100 100")) == ["Total: $0.00", "You save $999999.99", "Sale price: $0.00", "Sales tax: $0.00"]
expect lines(update(init(0), 1, "sale 999999.99 0 100")) == ["Total: $1999999.98", "You save $0.00", "Sale price: $999999.99", "Sales tax: $999999.99"]
expect !update(init(0), 1, "sale 1 100.01 0").ok
expect !update(init(0), 1, "sale 1 0 100.01").ok
expect !update(init(0), 1, "sale 1.009 10 0").ok
expect !update(init(0), 1, "sale 1 0 -1").ok
expect !update(init(0), 1, "sale 1 0 1.005").ok
expect snapshot(update(example(init(0)), 1, "sale 0")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "sale 0")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("trip 300 30 3.5 2") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
semantic_view_ok : Model, Str -> Bool
semantic_view_ok = |m, expected| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and Str.contains(rendered, expected) and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_view_ok(init(0), "Calculator: sale")
expect semantic_view_ok(example(init(0)), "Goal: clear all 5 challenge rounds")
expect semantic_view_ok(update(init(0), 1, "challenge"), "the calculator is locked mid-round")
expect Str.contains(stdio_view(update(init(0), 1, "challenge")), "Buttons: answer")

expect Str.contains(view(example(init(0))), "Sale Price")
expect Str.contains(records(example(init(0))), "$56.70")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "preset save spring deal")
    m3 = update(m2, 1, "sale 100 10 8")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load spring deal")
    deleted = update(loaded, 1, "preset del spring deal")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load spring deal")
    m2.ok
    and Commands.arg(lines(listed), 0) == "spring deal: sale 80.00 25.00 5.50 (Total: $63.30)"
    and loaded.ok
    and lines(loaded) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "sale 100 10 0")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 sale 100.00 10.00 0.00")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 sale 60.00 10.00 5.00")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "sale 100 10 0")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: sale 80.00 25.00 5.50 -> Total: $63.30"
    and Commands.arg(lines(cmp), 1) == "Slot B: sale 100.00 10.00 0.00 -> Total: $90.00"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "sale 100 10 0")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "sale 80 25 5.5")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore("sale 80 25 5.5")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:sale-price:preset:base")
    and lines(legacy) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
    and snapshot(legacy) == "sale 80.00 25.00 5.50"
}

## Arcade: challenge start prompt, legacy snapshot untouched when inactive.
expect {
    m = update(init(0), 1, "challenge")
    Str.contains(Commands.arg(lines(m), 0), "Challenge round 1/5 Score 0 Lives 3")
    and Str.contains(Commands.arg(lines(m), 0), "$80.00 at 25.00% off + 5.50% tax")
    and Str.contains(m.message, "answer <total>")
    and snapshot(m) == "challenge 0 1 0 3 1 0 0 0 0 0"
    and restore(snapshot(m)) == m
    and snapshot(init(0)) == ""
    and snapshot(example(init(0))) == "sale 60.00 10.00 5.00"
    and lines(example(init(0))) == ["Total: $56.70", "You save $6.00", "Sale price: $54.00", "Sales tax: $2.70"]
}

## Arcade: correct answer scores and advances; invalid answer costs no life.
expect {
    m1 = update(init(0), 1, "challenge")
    bad = update(m1, 1, "answer banana")
    m2 = update(bad, 1, "answer 63.30")
    bad.challenge_lives == 3
    and m2.challenge_round == 2
    and m2.challenge_score == 100
    and Str.contains(m2.message, "Correct! +100")
    and Str.contains(Commands.arg(lines(m2), 0), "Challenge round 2/5 Score 100 Lives 3")
    and Str.contains(Commands.arg(lines(m2), 0), "$120.00 at 30.00% off + 8.00% tax")
}

## Arcade: wrong answers lose lives with too-high/too-low and DANGER feedback.
expect {
    m1 = update(init(0), 1, "challenge")
    high = update(m1, 1, "answer 99")
    low = update(high, 1, "answer 1")
    high.challenge_lives == 2
    and Str.contains(high.message, "too high")
    and low.challenge_lives == 1
    and low.challenge_round == 1
    and Str.contains(low.message, "too low")
    and Str.contains(low.message, "DANGER: 1 life left!")
    and Str.contains(Commands.arg(lines(low), 0), "Lives 1")
}

## Arcade: hint shows the subtotal for -25; at score 0 it becomes debt
## that the next gain repays, never a free hint.
expect {
    m1 = update(init(0), 1, "challenge")
    indebted = update(m1, 1, "hint")
    repaid = update(indebted, 1, "answer 63.30")
    m2 = update(m1, 1, "answer 63.30")
    hinted = update(m2, 1, "hint")
    indebted.challenge_score == 0
    and indebted.challenge_debt == 25
    and indebted.challenge_hints == 1
    and Str.contains(indebted.message, "sale price is $60.00")
    and Str.contains(indebted.message, "Debt 25")
    and repaid.challenge_score == 75
    and repaid.challenge_debt == 0
    and Str.contains(repaid.message, "hint debt paid 25")
    and hinted.challenge_score == 75
    and hinted.challenge_debt == 0
    and Str.contains(hinted.message, "Hint (-25): sale price is $84.00")
    and hinted.challenge_round == 2
}

## Arcade: win path over all five rounds, grade S, next starts a harder set.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 63.30")
    m3 = update(m2, 1, "answer 90.72")
    m4 = update(m3, 1, "answer 42.49")
    m5 = update(m4, 1, "answer 128.68")
    won = update(m5, 1, "answer 70.20")
    harder = update(won, 1, "next")
    advanced = update(harder, 1, "answer 73.12")
    won.challenge_phase == 2
    and won.challenge_score == 700
    and Str.contains(Commands.arg(lines(won), 0), "CHALLENGE WON")
    and Str.contains(Commands.arg(lines(won), 0), "Grade S")
    and harder.challenge_set == 1
    and harder.challenge_round == 1
    and harder.challenge_score == 700
    and harder.challenge_banked == 700
    and Str.contains(Commands.arg(lines(harder), 0), "Challenge round 1/5 (set 2) Score 700 Lives 3")
    and Str.contains(Commands.arg(lines(harder), 0), "$93.75 at 26.25% off + 5.75% tax")
    and advanced.challenge_round == 2
    and advanced.challenge_score == 800
}

## Arcade: lose path on the third wrong answer; next and challenge restart.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    lost = update(m3, 1, "answer 1")
    retried = update(lost, 1, "next")
    restarted = update(lost, 1, "challenge")
    lost.challenge_phase == 3
    and lost.challenge_lives == 0
    and Str.contains(Commands.arg(lines(lost), 0), "CHALLENGE LOST")
    and Str.contains(Commands.arg(lines(lost), 0), "Grade F")
    and retried.challenge_phase == 1
    and retried.challenge_round == 1
    and retried.challenge_lives == 3
    and retried.challenge_score == 0
    and restarted.challenge_phase == 1
    and restarted.challenge_lives == 3
}

## Arcade: state-aware Buttons rows and goal in view; records carry
## score and round, and no round answer appears in the playing view.
expect {
    m = update(init(0), 1, "challenge")
    Str.contains(stdio_view(init(0)), "Buttons: challenge | sale <price> <discount%> <tax%> | example | help | reset")
    and Str.contains(view(init(0)), "Goal: clear all 5 challenge rounds")
    and Str.contains(stdio_view(m), "Buttons: answer <total> | hint | quit | help | reset")
    and Str.contains(view(m), "Challenge round 1/5")
    and !Str.contains(view(m), "63.30")
    and Str.contains(records(m), "Score 0")
    and Str.contains(records(m), "round 1/5")
}

## Arcade: snapshot/restore round-trip mid-challenge, with and without a sale.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 63.30")
    m3 = update(m2, 1, "answer 1")
    restored = restore(snapshot(m3))
    s1 = update(init(0), 1, "sale 80 25 5.5")
    s2 = update(s1, 1, "challenge")
    s3 = update(s2, 1, "answer 63.30")
    s_restored = restore(snapshot(s3))
    snapshot(m3) == "challenge 0 2 100 2 1 0 0 0 0 0"
    and snapshot(restored) == snapshot(m3)
    and lines(restored) == lines(m3)
    and restored.challenge_score == 100
    and restored.challenge_lives == 2
    and snapshot(s3) == "sale 80.00 25.00 5.50 challenge 0 2 100 3 1 1 0 0 0 0"
    and snapshot(s_restored) == snapshot(s3)
    and lines(s_restored) == lines(s3)
}

## Arcade: the calculator oracle is locked mid-round (sale, example, and
## workspace all refused with feedback, no life lost, no total shown),
## and preset load cannot rewind a campaign even at a terminal state.
expect {
    pre = update(init(0), 1, "sale 80 25 5.5")
    m1 = update(pre, 1, "challenge")
    sold = update(m1, 1, "sale 80 25 5.5")
    ex = update(m1, 1, "example")
    hist = update(m1, 1, "history")
    m2 = update(sold, 1, "answer 63.30")
    won2 = update(m2, 1, "answer 90.72")
    won3 = update(won2, 1, "answer 42.49")
    won4 = update(won3, 1, "answer 128.68")
    won = update(won4, 1, "answer 70.20")
    saved = update(won, 1, "preset save game")
    restarted = update(saved, 1, "reset")
    loaded = update(restarted, 1, "preset load game")
    sold.challenge_round == 1
    and sold.challenge_lives == 3
    and Str.contains(sold.message, "locked during a challenge round")
    and Str.contains(ex.message, "Example locked")
    and Str.contains(hist.message, "locked during a challenge round")
    and !Str.contains(Str.join_with(lines(m1), "\n"), "Total:")
    and won.challenge_phase == 2
    and restarted.challenge_phase == 2
    and restarted.challenge_score == 700
    and loaded.challenge_phase == 2
    and loaded.challenge_score == 700
    and Str.contains(loaded.message, "locked while a challenge campaign is active")
}

## Arcade: next during play is a no-op prompt; legacy restore still exact.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "next")
    legacy = restore("sale 80 25 5.5")
    m2.challenge_round == 1
    and m2.challenge_phase == 1
    and Str.contains(m2.message, "Finish this round first")
    and legacy.challenge_phase == 0
    and snapshot(legacy) == "sale 80.00 25.00 5.50"
    and lines(legacy) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
}

## Arcade: every declared Buttons label works typed verbatim, including
## capitalised labels, in the state that declares it.
expect {
    ex = update(init(0), 1, "example")
    helped = update(init(0), 1, "help")
    cleared = update(ex, 1, "reset")
    started = update(init(0), 1, "Challenge")
    hinted = update(started, 1, "Hint")
    ended = update(hinted, 1, "Quit")
    retried = update(ended, 1, "next")
    Commands.arg(lines(ex), 0) == "Total: $56.70"
    and Str.contains(helped.message, "sale 60 10 5")
    and snapshot(cleared) == ""
    and started.challenge_phase == 1
    and hinted.challenge_debt == 25
    and ended.challenge_phase == 4
    and Str.contains(Commands.arg(lines(ended), 0), "CHALLENGE ENDED")
    and Str.contains(Commands.arg(lines(ended), 0), "Grade F")
    and Str.contains(stdio_view(ended), "Buttons: next | challenge | sale <price> <discount%> <tax%> | example | help | reset")
    and retried.challenge_phase == 1
    and retried.challenge_debt == 25
    and retried.challenge_score == 0
}

## Arcade: invalid, mistimed, and extra-word inputs all get explanatory
## feedback and never cost a life, score, or hint.
expect {
    m1 = update(init(0), 1, "challenge")
    extra_answer = update(m1, 1, "answer 63.30 extra")
    extra_hint = update(m1, 1, "hint now")
    extra_next = update(m1, 1, "next please")
    extra_quit = update(m1, 1, "quit now")
    extra_reset = update(m1, 1, "reset now")
    extra_example = update(m1, 1, "example please")
    unknown = update(m1, 1, "frobnicate")
    wrong = update(m1, 1, "answer 1")
    restart_try = update(wrong, 1, "challenge")
    early_next = update(init(0), 1, "next")
    early_quit = update(init(0), 1, "quit")
    early_answer = update(init(0), 1, "answer 1")
    early_hint = update(init(0), 1, "hint")
    bad_sale = update(init(0), 1, "sale 1 2")
    extra_answer.challenge_lives == 3
    and Str.contains(extra_answer.message, "Enter answer <total>")
    and Str.contains(extra_answer.message, "No life lost")
    and extra_hint.challenge_hints == 0
    and extra_hint.challenge_debt == 0
    and Str.contains(extra_hint.message, "Enter hint on its own")
    and Str.contains(extra_next.message, "Enter next on its own")
    and extra_quit.challenge_phase == 1
    and Str.contains(extra_quit.message, "Enter quit on its own")
    and extra_reset.challenge_phase == 1
    and Str.contains(extra_reset.message, "Enter reset on its own")
    and Str.contains(extra_example.message, "Enter example on its own")
    and unknown.challenge_lives == 3
    and Str.contains(unknown.message, "Unknown command")
    and restart_try.challenge_lives == 2
    and restart_try.challenge_round == 1
    and Str.contains(restart_try.message, "already in play")
    and early_next.challenge_phase == 0
    and Str.contains(early_next.message, "No set finished yet")
    and Str.contains(early_quit.message, "No challenge round to quit")
    and Str.contains(early_answer.message, "No challenge round in play")
    and Str.contains(early_hint.message, "Hints work during a challenge round")
    and !bad_sale.ok
    and Str.contains(bad_sale.message, "Try sale 60 10 5")
}

## Arcade: hints cap at 2 per set with no charge past the cap, and quit
## plus retry preserves the debt until gains repay it.
expect {
    m1 = update(init(0), 1, "challenge")
    h1 = update(m1, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    ended = update(h3, 1, "quit")
    retried = update(ended, 1, "next")
    repaid = update(retried, 1, "answer 63.30")
    h2.challenge_debt == 50
    and h2.challenge_hints == 2
    and h3.challenge_debt == 50
    and h3.challenge_hints == 2
    and Str.contains(h3.message, "No hints left")
    and retried.challenge_debt == 50
    and retried.challenge_hints == 0
    and retried.challenge_score == 0
    and repaid.challenge_score == 50
    and repaid.challenge_debt == 0
    and repaid.challenge_round == 2
}

## Arcade: banked score is monotonic across a win, hint debt on the
## harder set, quit, and retry; retry keeps the set and the debt.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 63.30")
    m3 = update(m2, 1, "answer 90.72")
    m4 = update(m3, 1, "answer 42.49")
    m5 = update(m4, 1, "answer 128.68")
    won = update(m5, 1, "answer 70.20")
    harder = update(won, 1, "next")
    hinted = update(harder, 1, "hint")
    ended = update(hinted, 1, "quit")
    retried = update(ended, 1, "next")
    advanced = update(retried, 1, "answer 73.12")
    harder.challenge_set == 1
    and hinted.challenge_score == 700
    and hinted.challenge_debt == 25
    and ended.challenge_score == 700
    and retried.challenge_set == 1
    and retried.challenge_score == 700
    and retried.challenge_banked == 700
    and retried.challenge_debt == 25
    and advanced.challenge_score == 775
    and advanced.challenge_debt == 0
    and advanced.challenge_round == 2
}

## Arcade: legacy snapshots restore (including an old hint deducted
## below banked), while forged unreachable snapshots are rejected.
expect {
    legacy = restore("challenge 0 2 100 2 1 0 0")
    legacy_sale = restore("sale 80.00 25.00 5.50 challenge 0 2 100 3 1 1 0")
    legacy_hinted = restore("challenge 1 2 675 3 1 1 700")
    forged_score = restore("challenge 0 1 9999 3 1 0 0 0 0 0")
    forged_win = restore("challenge 0 1 700 3 2 5 0 0 0 0")
    forged_lives = restore("challenge 0 5 520 0 2 5 0 0 0 0")
    forged_hints = restore("challenge 0 1 0 3 1 0 0 3 0 0")
    legacy.challenge_phase == 1
    and legacy.challenge_round == 2
    and legacy.challenge_score == 100
    and legacy.challenge_lives == 2
    and legacy.challenge_hints == 0
    and legacy.challenge_debt == 0
    and legacy.challenge_seed == 0
    and snapshot(legacy) == "challenge 0 2 100 2 1 0 0 0 0 0"
    and legacy_sale.challenge_round == 2
    and snapshot(legacy_sale) == "sale 80.00 25.00 5.50 challenge 0 2 100 3 1 1 0 0 0 0"
    and legacy_hinted.challenge_score == 675
    and legacy_hinted.challenge_banked == 700
    and forged_score.challenge_phase == 0
    and snapshot(forged_score) == ""
    and forged_win.challenge_phase == 0
    and forged_lives.challenge_phase == 0
    and forged_hints.challenge_phase == 0
}

## Arcade: the seed actually varies the rounds and survives snapshot,
## quit, and retry; seed 0 keeps the original rounds.
expect {
    seeded = update(init(1), 1, "challenge")
    seeded2 = update(init(2), 1, "challenge")
    plain = update(init(0), 1, "challenge")
    ended = update(seeded, 1, "quit")
    retried = update(ended, 1, "next")
    Str.contains(Commands.arg(lines(seeded), 0), "$83.17 at 25.37% off + 5.63% tax")
    and Str.contains(Commands.arg(lines(seeded2), 0), "$86.34 at 25.74% off + 5.76% tax")
    and Str.contains(Commands.arg(lines(plain), 0), "$80.00 at 25.00% off + 5.50% tax")
    and snapshot(seeded) == "challenge 0 1 0 3 1 0 0 0 0 1"
    and restore(snapshot(seeded)) == seeded
    and retried.challenge_seed == 1
    and Str.contains(Commands.arg(lines(retried), 0), "$83.17 at 25.37% off + 5.63% tax")
}

## Arcade: reset, undo, and preset load cannot rewind lives, score, or
## hint debt, mid-round or after quitting.
expect {
    pre = update(init(0), 1, "sale 100 10 0")
    m1 = update(pre, 1, "challenge")
    wrong = update(m1, 1, "answer 1")
    hinted = update(wrong, 1, "hint")
    cleared = update(hinted, 1, "reset")
    undone = update(cleared, 1, "undo")
    ended = update(cleared, 1, "quit")
    undone2 = update(ended, 1, "undo")
    loaded = update(ended, 1, "preset load game")
    retried = update(ended, 1, "next")
    cleared.challenge_phase == 1
    and cleared.challenge_lives == 2
    and cleared.challenge_debt == 25
    and snapshot(cleared) == "challenge 0 1 0 2 1 0 0 1 25 0"
    and Str.contains(cleared.message, "challenge kept")
    and undone.challenge_lives == 2
    and Str.contains(undone.message, "locked during a challenge round")
    and undone2.challenge_phase == 4
    and undone2.challenge_debt == 25
    and Str.contains(undone2.message, "locked while a challenge campaign is active")
    and loaded.challenge_phase == 4
    and Str.contains(loaded.message, "locked while a challenge campaign is active")
    and retried.challenge_debt == 25
    and retried.challenge_lives == 3
}

## Arcade: a twice-hinted win grades B, not S; a late loss grades D with the
## earned score kept honestly.
expect {
    m1 = update(init(0), 1, "challenge")
    h1 = update(m1, 1, "hint")
    h2 = update(h1, 1, "hint")
    w1 = update(h2, 1, "answer 63.30")
    w2 = update(w1, 1, "answer 90.72")
    w3 = update(w2, 1, "answer 42.49")
    w4 = update(w3, 1, "answer 128.68")
    won = update(w4, 1, "answer 70.20")
    l1 = update(m1, 1, "answer 63.30")
    l2 = update(l1, 1, "answer 90.72")
    l3 = update(l2, 1, "answer 42.49")
    l4 = update(l3, 1, "answer 128.68")
    l5 = update(l4, 1, "answer 1")
    l6 = update(l5, 1, "answer 1")
    lost = update(l6, 1, "answer 1")
    won.challenge_phase == 2
    and won.challenge_score == 650
    and Str.contains(Commands.arg(lines(won), 0), "Grade B")
    and lost.challenge_phase == 3
    and lost.challenge_score == 520
    and lost.challenge_round == 5
    and Str.contains(Commands.arg(lines(lost), 0), "Grade D")
}

## Arcade: next keeps escalating past the old set cap instead of
## replaying an identical set for farmed score.
expect {
    won = restore("challenge 4 5 3500 3 2 5 2800 0 0 0")
    harder = update(won, 1, "next")
    won.challenge_phase == 2
    and harder.challenge_set == 5
    and harder.challenge_score == 3500
    and harder.challenge_banked == 3500
    and Str.contains(Commands.arg(lines(harder), 0), "Challenge round 1/5 (set 6) Score 3500 Lives 3")
    and Str.contains(Commands.arg(lines(harder), 0), "$148.75 at 31.25% off + 6.75% tax")
}

## Arcade: junk, mistimed, locked, and malformed workspace input is an
## ERROR with zero game-state change (snapshot byte-identical), and the
## workspace view it interrupted survives.
expect {
    pre = update(init(0), 1, "sale 80 25 5.5")
    saved = update(pre, 1, "preset save deal")
    listed = update(saved, 1, "presets")
    junk_list = update(listed, 1, "frobnicate")
    undo_extra = update(pre, 1, "undo extra")
    export_bogus = update(pre, 1, "export bogus")
    pin_c = update(pre, 1, "pin c")
    history_bogus = update(pre, 1, "history bogus")
    preset_bogus = update(pre, 1, "preset bogus x")
    m1 = update(pre, 1, "challenge")
    unknown = update(m1, 1, "frobnicate")
    locked = update(m1, 1, "sale 80 25 5.5")
    extra = update(m1, 1, "hint now")
    mistimed = update(init(0), 1, "next")
    !junk_list.ok
    and Str.starts_with(junk_list.message, "ERROR:")
    and lines(junk_list) == lines(listed)
    and snapshot(junk_list) == snapshot(listed)
    and !undo_extra.ok and snapshot(undo_extra) == snapshot(pre)
    and !export_bogus.ok and snapshot(export_bogus) == snapshot(pre)
    and !pin_c.ok and snapshot(pin_c) == snapshot(pre)
    and !history_bogus.ok and snapshot(history_bogus) == snapshot(pre)
    and !preset_bogus.ok and snapshot(preset_bogus) == snapshot(pre)
    and !unknown.ok and snapshot(unknown) == snapshot(m1)
    and !locked.ok and snapshot(locked) == snapshot(m1)
    and !extra.ok and snapshot(extra) == snapshot(m1)
    and extra.challenge_hints == 0
    and !mistimed.ok and Str.starts_with(mistimed.message, "ERROR:")
}

## Arcade: the stdio/terminal view carries the same Goal and verbatim
## Buttons row as the deck layout, in every state.
expect {
    m = update(init(0), 1, "challenge")
    ended = update(m, 1, "quit")
    Str.contains(stdio_view(init(0)), "Goal: clear all 5 challenge rounds")
    and Str.contains(stdio_view(init(0)), "Buttons: challenge | sale <price> <discount%> <tax%> | example | help | reset")
    and Str.contains(stdio_view(m), "Buttons: answer <total> | hint | quit | help | reset")
    and Str.contains(stdio_view(ended), "Buttons: next | challenge | sale <price> <discount%> <tax%> | example | help | reset")
    and Str.contains(view(ended), "Goal: clear all 5 challenge rounds")
}

## Arcade: a full loss played to completion, then challenge restart
## advances the seed so the memorised board does not replay verbatim;
## higher seeds shift the board again via the seed cycle.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    lost = update(m3, 1, "answer 1")
    restarted = update(lost, 1, "challenge")
    cycled = update(init(5), 1, "challenge")
    lost.challenge_phase == 3
    and lost.challenge_lives == 0
    and Str.contains(Commands.arg(lines(lost), 0), "Grade F")
    and restarted.challenge_phase == 1
    and restarted.challenge_score == 0
    and restarted.challenge_seed == 1
    and Str.contains(Commands.arg(lines(restarted), 0), "$83.17 at 25.37% off + 5.63% tax")
    and Str.contains(Commands.arg(lines(cycled), 0), "$82.11 at 25.29% off + 5.57% tax")
}

## Arcade: grade bands are reachable -- one hint on a flawless win is
## A (675), and a scrappy hinted win still completes for C.
expect {
    m1 = update(init(0), 1, "challenge")
    h1 = update(m1, 1, "hint")
    w1 = update(h1, 1, "answer 63.30")
    w2 = update(w1, 1, "answer 90.72")
    w3 = update(w2, 1, "answer 42.49")
    w4 = update(w3, 1, "answer 128.68")
    won_a = update(w4, 1, "answer 70.20")
    c1 = update(m1, 1, "hint")
    c2 = update(c1, 1, "hint")
    c3 = update(c2, 1, "answer 63.30")
    c4 = update(c3, 1, "answer 90.72")
    c5 = update(c4, 1, "answer 42.49")
    c6 = update(c5, 1, "answer 128.68")
    c7 = update(c6, 1, "answer 1")
    c8 = update(c7, 1, "answer 1")
    won_c = update(c8, 1, "answer 70.20")
    won_a.challenge_phase == 2
    and won_a.challenge_score == 675
    and Str.contains(Commands.arg(lines(won_a), 0), "Grade A")
    and won_c.challenge_phase == 2
    and won_c.challenge_score == 610
    and won_c.challenge_lives == 1
    and Str.contains(Commands.arg(lines(won_c), 0), "Grade C")
}

## Arcade: forged legacy and oversized snapshots are rejected without
## arithmetic on unbounded values; genuine legacy snapshots still load.
expect {
    forged_legacy = restore("challenge 0 1 700 3 1 0 0")
    forged_huge = restore("challenge 999999999 1 999999999 3 1 0 999999999 0 0 0")
    forged_won_streak = restore("challenge 0 5 700 3 2 0 0 0 0 0")
    genuine_legacy = restore("challenge 1 2 675 3 1 1 700")
    forged_legacy.challenge_phase == 0
    and forged_huge.challenge_phase == 0
    and forged_won_streak.challenge_phase == 0
    and genuine_legacy.challenge_phase == 1
    and genuine_legacy.challenge_score == 675
}
