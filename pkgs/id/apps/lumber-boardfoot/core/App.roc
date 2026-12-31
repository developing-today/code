import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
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
panel = |model| {
    message = if model.game_status == 0 { "${model.message} ${button_row(model)}" } else { model.message }
    { app_id, title, lines: display_lines(model), message, ok: model.ok }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "example", [
    { id: "play", action: "play", label: "play" },
    { id: "answer", action: "answer", label: "answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "plusplus", action: "++", label: "++" },
    { id: "minusminus", action: "--", label: "--" },
    { id: "hint", action: "hint", label: "hint" },
    { id: "undo", action: "undo", label: "undo" },
    { id: "next", action: "next", label: "next" },
    { id: "quit", action: "quit", label: "quit" },
    { id: "help", action: "help", label: "help" },
    { id: "score", action: "score", label: "score" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## Junk is an ERROR with zero state change: oversized, multi-line and
## empty input are refused here before any dispatcher can touch the
## model, and every other rejection goes through `fail`, which only
## replaces the message and clears `ok` (snapshot unchanged).
## reset/help/example are intercepted before the row dispatcher so
## extra words cannot wipe a campaign (`reset now`) and example
## cannot act as a mid-job calculator escape hatch.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    trimmed = lower_ascii(Str.trim(raw))
    first = Commands.arg(Str.split_on(trimmed, " "), 0)
    if List.len(Str.to_utf8(raw)) > 160 or Str.contains(raw, "\n") {
        fail(model, "one command per line, at most 160 bytes; nothing changed.")
    } else if trimmed == "" {
        fail(model, "type a command: play, board 2 4 9, deck 5 2.9 140 5, or help; nothing changed.")
    } else if first == "reset" or first == "help" or first == "example" {
        dispatch_submit(model, List.keep_if(Str.split_on(trimmed, " "), |w| w != ""))
    } else {
        Commands.dispatch(model, lower_ascii(raw), 160, "Board sizes are nominal inches and feet, so a 2x6 is 2 by 6. Deck sizes are metres, and board width and gap are whole millimetres. ${help}", { reset: reset_model, example, apply: dispatch_submit })
    }
}

## The one rejection shape: ERROR, zero game/calculator change.
fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message: "ERROR: ${message}" }

## Commands are case-insensitive: canonicalize before dispatch so the
## text box, terminal and buttons all drive the same lowercase tape.
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) ?? text

reset_model : U64 -> Model
reset_model = |seed| { ..init(seed), message: "Reset - calculator and campaign cleared. ${help}" }

## Reset clears the calculator and campaign but never the ledger:
## mid-job it forfeits like quit (fee plus unpaid hints become debt,
## the salt re-deals, tier unchanged); after a win/loss it applies
## the tier step; while idle it preserves tier, salt and debt, so
## reset can neither erase hint debt nor shop for an easier deal.
reset_preserving : Model -> Model
reset_preserving = |model| {
    exited = exit_meta(model)
    note = if model.game_status == 1 {
        "Forfeit at job ${model.game_level.to_str()}/8: debt is now ${exited.debt.to_str()} (cap 600), salt re-dealt to ${exited.salt.to_str()}, tier ${exited.tier.to_str()}/3 kept."
    } else if model.game_status == 2 or model.game_status == 3 {
        "Finished campaign cleared; next tier ${exited.tier.to_str()}/3, salt ${exited.salt.to_str()}, debt ${exited.debt.to_str()}."
    } else {
        "Tier ${exited.tier.to_str()}/3, salt ${exited.salt.to_str()} and debt ${exited.debt.to_str()} kept."
    }
    { ..init_variant(model.variant), tier: exited.tier, salt: exited.salt, debt: exited.debt, message: "Reset - calculator and campaign cleared. ${note} ${help}" }
}

## `lines` holds the last result and `command` the input that made it.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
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
    variant : U64,
    tier : U64,
    salt : U64,
    debt : U64,
}

title = "Lumber Board-Foot"
app_id = "lumber-boardfoot"
help = "GOAL: clear 8 escalating lumber jobs with exact answers; awards grow each job and with tier (a flawless tier-0 run scores 1980). SCORE and GRADE: S at 1800, A 1500, B 1100, C 700; DANGER lines flag the last try/life. The Buttons row lists the exact lowercase commands for the current state - type them verbatim in the deck, text box or terminal. play starts; answer <n> commits (or +/-/++/-- set a pick, then answer); hint costs 15 off the award, even at score 0, and unpaid hints become debt if you quit, reset or lose before clearing the job; quit/reset mid-job also forfeit 25 + 25 per job reached into debt (cap 600), paid out of later awards, and the salt re-deals new numbers. A win raises the tier, a loss eases it. undo only takes back a pick change. Calculator (paused mid-job): board thickness and width in inches, length in feet, optionally count and price per board foot, like board 2 4 9 10 4.50; deck length and width in metres, then board width and gap in millimetres, like deck 5 2.9 140 5."

## The seed picks the starting tier 0-3 (the legacy job set, kept as
## `variant` for old snapshots); salt 0 deals exactly the legacy
## numbers for that tier, later salts re-deal each job's size, and
## debt starts at 0. Legacy snapshots restore as that same state.
init : U64 -> Model
init = |seed| init_variant(seed % 4)

init_variant : U64 -> Model
init_variant = |variant| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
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
    variant: variant % 4,
    tier: variant % 4,
    salt: 0,
    debt: 0,
}

example : Model -> Model
example = |model| if model.game_status == 1 {
    fail(model, "Example is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.")
} else {
    apply(model, ["board", "2", "4", "9"])
}

## Calculator/example after a win/loss is an exit like quit/next:
## the tier step and salt re-deal apply, debt carries over.
done : Model, List(Str), List(Str), Str -> Model
done = |model, words, result, message| {
    exited = exit_meta(model)
    note = if model.game_status == 2 or model.game_status == 3 {
        " Campaign cleared (SCORE: ${model.game_score.to_str()} GRADE: ${grade(model.game_score)}); type play for tier ${exited.tier.to_str()}/3, salt ${exited.salt.to_str()}, debt ${exited.debt.to_str()}, with new numbers."
    } else {
        ""
    }
    { ..Campaign.cleared(exited), lines: result, command: Str.join_with(words, " "), ok: Bool.True, message: "${message}${note}" }
}

## A whole number of at most six digits, or `Portions.invalid`.
whole : Str -> U64
whole = |text| Portions.amount(text, 0)

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "" {
        fail(model, "Type a command: play, board 2 4 9, deck 5 2.9 140 5, or help.")
    } else if is_single(verb) and List.len(words) != 1 {
        fail(model, "'${verb}' takes no extra words - type it on its own.")
    } else match verb {
        "reset" => reset_preserving(model)
        "help" => { ..model, ok: Bool.True, message: help }
        "example" => example(model)
        "play" => handle_next(model, words)
        "start" => handle_next(model, words)
        "begin" => handle_next(model, words)
        "next" => handle_next(model, words)
        "again" => handle_next(model, words)
        "answer" => handle_answer(model, words)
        "guess" => handle_answer(model, words)
        "submit" => handle_answer(model, words)
        "enter" => handle_answer(model, words)
        "go" => handle_answer(model, words)
        "hint" => handle_hint(model, words)
        "clue" => handle_hint(model, words)
        "+" => adjust_pick(model, 1, Bool.True)
        "++" => adjust_pick(model, 10, Bool.True)
        "up" => adjust_pick(model, 1, Bool.True)
        "right" => adjust_pick(model, 1, Bool.True)
        "more" => adjust_pick(model, 1, Bool.True)
        "w" => adjust_pick(model, 1, Bool.True)
        "d" => adjust_pick(model, 1, Bool.True)
        "-" => adjust_pick(model, 1, Bool.False)
        "--" => adjust_pick(model, 10, Bool.False)
        "down" => adjust_pick(model, 1, Bool.False)
        "left" => adjust_pick(model, 1, Bool.False)
        "less" => adjust_pick(model, 1, Bool.False)
        "s" => adjust_pick(model, 1, Bool.False)
        "a" => adjust_pick(model, 1, Bool.False)
        "score" => { ..model, ok: Bool.True, message: score_text(model) }
        "quit" => quit_game(model)
        "stop" => quit_game(model)
        "undo" => handle_undo(model)
        _ => if List.len(words) == 1 and Portions.amount(verb, 0) >= 1 and Portions.amount(verb, 0) <= 999 {
            if model.game_status == 1 {
                handle_answer(model, ["answer", verb])
            } else {
                fail(model, "Type play to start a job, then a bare number answers it.")
            }
        } else {
            apply(model, words)
        }
    }
}

## Verbs that stand alone; extra words are refused, never silently acted on.
is_single : Str -> Bool
is_single = |verb| verb == "reset" or verb == "help" or verb == "example" or verb == "play" or verb == "start" or verb == "begin" or verb == "next" or verb == "again" or verb == "hint" or verb == "clue" or verb == "+" or verb == "++" or verb == "-" or verb == "--" or verb == "up" or verb == "down" or verb == "right" or verb == "left" or verb == "more" or verb == "less" or verb == "w" or verb == "s" or verb == "d" or verb == "a" or verb == "score" or verb == "quit" or verb == "stop" or verb == "undo"

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "board" => if model.game_status == 1 { fail(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.") } else { board(model, words) }
    "deck" => if model.game_status == 1 { fail(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.") } else { deck(model, words) }
    _ => fail(model, "Unknown command '${Commands.arg(words, 0)}'. ${help}")
}

board : Model, List(Str) -> Model
board = |model, words| {
    count = List.len(words)
    thick = Portions.amount(Commands.arg(words, 1), 2)
    wide = Portions.amount(Commands.arg(words, 2), 2)
    long = Portions.amount(Commands.arg(words, 3), 2)
    pieces = if count >= 5 { whole(Commands.arg(words, 4)) } else { 1 }
    price = if count == 6 { Portions.amount(Commands.arg(words, 5), 2) } else { 0 }
    if count < 4 or count > 6 {
        fail(model, "Board needs thickness width length, optionally count and price, like board 2 4 9 10 4.50. ${help}")
    } else if !within(thick, 1, 2400) {
        fail(model, "Use a thickness from 0.01 to 24 inches.")
    } else if !within(wide, 1, 4800) {
        fail(model, "Use a width from 0.01 to 48 inches.")
    } else if !within(long, 1, 10000) {
        fail(model, "Use a length from 0.01 to 100 feet.")
    } else if !within(pieces, 1, 10000) {
        fail(model, "Use a whole count of boards from 1 to 10000.")
    } else if count == 6 and !within(price, 1, 100000) {
        fail(model, "Use a plain-decimal price from 0.01 to 1000 per board foot, with no $ or commas.")
    } else {
        product = thick * wide * long
        each = rounded(product, 120000)
        total = rounded(product * pieces, 120000)
        first = "${scaled(each, 2)} ${plural(each, "board foot", "board feet")} per board"
        totals = if count >= 5 { ["${pieces.to_str()} ${plural(pieces * 100, "board", "boards")}: ${scaled(total, 2)} ${plural(total, "board foot", "board feet")}"] } else { [] }
        costs = if count == 6 { ["At ${money(price)} per board foot: ${money(rounded(total * price, 100))}"] } else { [] }
        done(model, words, List.concat(List.concat([first], totals), costs), "Board feet are thickness times width in inches times length in feet, over 12. Use nominal sizes, as yards price them.")
    }
}

deck : Model, List(Str) -> Model
deck = |model, words| {
    long = Portions.amount(Commands.arg(words, 1), 2)
    wide = Portions.amount(Commands.arg(words, 2), 2)
    face = whole(Commands.arg(words, 3))
    gap = whole(Commands.arg(words, 4))
    if List.len(words) != 5 {
        fail(model, "Deck needs length width board_width_mm gap_mm, like deck 5 2.9 140 5. ${help}")
    } else if !within(long, 1, 99999) or !within(wide, 1, 99999) {
        fail(model, "Use a deck length and width from 0.01 to 999.99 metres.")
    } else if !within(face, 1, 1000) {
        fail(model, "Use a board width from 1 to 1000 millimetres.")
    } else if !within(gap, 0, 100) {
        fail(model, "Use a gap from 0 to 100 millimetres.")
    } else {
        span = wide * 10
        boards = (span + face + gap - 1) / (face + gap)
        covered = boards * face + (boards - 1) * gap
        last = if covered == span {
            "The boards fit the width exactly"
        } else if covered > span {
            "They cover ${scaled(covered, 3)} m, so trim ${(covered - span).to_str()} mm off the last board"
        } else {
            "They cover ${scaled(covered, 3)} m, leaving a ${(span - covered).to_str()} mm gap at the edge"
        }
        done(
            model,
            words,
            [
                "${boards.to_str()} ${plural(boards * 100, "board", "boards")} across ${scaled(wide, 2)} m, each ${scaled(long, 2)} m long",
                "${scaled(boards * long * 10, 3)} m of decking in total",
                last,
            ],
            "Boards run along the deck's length. Allow extra for waste and joins.",
        )
    }
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Picks a word for a quantity in hundredths.
plural : U64, Str, Str -> Str
plural = |hundredths, one, many| if hundredths == 100 { one } else { many }

money : U64 -> Str
money = |cents| {
    pennies = cents % 100
    padding = if pennies < 10 { "0" } else { "" }
    "$${commas((cents / 100).to_str())}.${padding}${pennies.to_str()}"
}

## Groups the digits of a whole number in threes.
commas : Str -> Str
commas = |number| {
    bytes = Str.to_utf8(number)
    size = List.len(bytes)
    grouped = List.fold_with_index(bytes, [], |acc, b, i| if i > 0 and (size - i) % 3 == 0 { List.concat(acc, [44, b]) } else { List.append(acc, b) })
    Str.from_utf8(grouped) ?? number
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = power(places)
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else {
        "${(n / unit).to_str()}.${digits(fraction, places)}"
    }
}

power : U64 -> U64
power = |places| match places {
    1 => 10
    2 => 100
    _ => 1000
}

## The fraction's digits, padded with leading zeros to `places`, trailing zeros dropped.
digits : U64, U64 -> Str
digits = |fraction, places| if fraction % 10 == 0 { digits(fraction / 10, places - 1) } else { pad(fraction.to_str(), places) }

pad : Str, U64 -> Str
pad = |text, width| if List.len(Str.to_utf8(text)) >= width { text } else { pad("0${text}", width) }

lines : Model -> List(Str)
lines = |model| model.lines

snapshot_base : Model -> Str
snapshot_base = |model| model.command

restore_base_meta : U64, U64, U64, U64, Str -> Model
restore_base_meta = |variant, tier, salt, debt, text| {
    base = { ..init_variant(variant), tier, salt, debt }
    if Str.starts_with(lower_ascii(text), "board ") or Str.starts_with(lower_ascii(text), "deck ") { update(base, 1, text) } else { base }
}

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign.
## Hints shave the award (even at score 0, spent across a lost life);
## unpaid hints become debt on quit/reset/loss, quit/reset mid-job
## forfeit into the same debt (cap 600), and debt is paid out of
## later awards (each clear still keeps at least 10), so no exit
## erases it. A win raises the tier, a loss eases it, quit/reset keep
## it; every exit increments the attempt salt, which re-deals each
## job's size, so a memorized tape does not replay. Undo only takes
## back a pick change. Losing a life never reveals the exact answer.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator is paused
## mid-job (quit first) so it cannot answer a job; using it after a
## win/loss is an exit (tier step + re-deal). The lowercase Buttons
## row and Panel actions drive the same commands as text/terminal.

## Deal: salt 0 is the legacy deal (every job sized by tier, which
## starts as the seeded variant). Later salts add a hashed 0-2 size
## jitter per job on top of the tier, so dimensions grow with tier
## and change every attempt; job 7 caps at size 3 so its answer
## stays in the 1-999 pick range, all other answers stay whole too.
deal : U64, U64, U64 -> U64
deal = |level, tier, salt| {
    jitter = if salt == 0 { 0 } else { ((salt * salt * 12345 + salt * level * 6789 + level * level * 101) / 256) % 3 }
    raw = tier + jitter
    if level == 7 and raw > 3 { 3 } else { raw }
}

cap_debt : U64 -> U64
cap_debt = |debt| if debt > 600 { 600 } else { debt }

next_salt : U64 -> U64
next_salt = |salt| if salt >= 999 { 1 } else { salt + 1 }

## The ledger step for leaving a campaign, applied exactly once per
## exit (next/play, quit, reset, calculator/example after a finish):
## mid-job forfeits 25 + 25 per job reached plus unpaid hints into
## debt and keeps the tier; a win escalates the tier; a loss eases
## it; idle is unchanged. Every non-idle exit re-deals the salt.
exit_meta : Model -> Model
exit_meta = |m| if m.game_status == 1 {
    { ..m, salt: next_salt(m.salt), debt: cap_debt(m.debt + 25 + 25 * m.game_level + 15 * m.game_hints) }
} else if m.game_status == 2 {
    { ..m, tier: if m.tier >= 3 { 3 } else { m.tier + 1 }, salt: next_salt(m.salt) }
} else if m.game_status == 3 {
    { ..m, tier: if m.tier == 0 { 0 } else { m.tier - 1 }, salt: next_salt(m.salt) }
} else {
    m
}

score_text : Model -> Str
score_text = |m| "SCORE: ${m.game_score.to_str()} GRADE: ${grade(m.game_score)} TIER: ${m.tier.to_str()}/3 SALT: ${m.salt.to_str()} DEBT: ${m.debt.to_str()} job ${m.game_level.to_str()}/8 lives ${m.game_lives.to_str()} tries ${m.game_tries.to_str()} streak ${m.game_streak.to_str()} hints ${m.game_hints.to_str()}/3"

job_prompt : U64, U64 -> Str
job_prompt = |level, v| if level == 1 { "Job 1: one 2x6 board, ${(8 + 2 * v).to_str()} feet long. How many board feet?" } else if level == 2 { "Job 2: one 2x8 board, ${(12 + 3 * v).to_str()} feet long. How many board feet?" } else if level == 3 { "Job 3: ${(10 + 2 * v).to_str()} boards, each 2x6 and 8 feet long. Total board feet?" } else if level == 4 { "Job 4: ${(10 + 2 * v).to_str()} boards 2x6, 8 feet, at $4.50 per board foot. Cost in dollars?" } else if level == 5 { "Job 5: deck 4 m long, ${scaled(300 + 29 * v, 2)} m wide, 140 mm boards, 5 mm gaps. How many boards?" } else if level == 6 { "Job 6: deck 5 m long, ${scaled(435 + 29 * v, 2)} m wide, 140 mm boards, 5 mm gaps. Total metres of decking?" } else if level == 7 { "Job 7: 12 boards 4x6, ${(10 + v).to_str()} feet, at $3 per board foot. Cost in dollars?" } else if level == 8 { "Job 8: deck 6 m long, ${scaled(590 + 20 * v, 2)} m wide, 190 mm boards, 10 mm gaps. Total metres of decking?" } else { "" }

job_answer : U64, U64 -> U64
job_answer = |level, v| if level == 1 { 8 + 2 * v } else if level == 2 { 16 + 4 * v } else if level == 3 { 80 + 16 * v } else if level == 4 { 360 + 72 * v } else if level == 5 { 21 + 2 * v } else if level == 6 { 150 + 10 * v } else if level == 7 { 720 + 72 * v } else if level == 8 { 180 + 6 * v } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "board feet" } else if level == 2 { "board feet" } else if level == 3 { "board feet" } else if level == 4 { "dollars" } else if level == 5 { "boards" } else if level == 6 { "metres" } else if level == 7 { "dollars" } else if level == 8 { "metres" } else { "" }

job_hint : U64, U64, U64 -> Str
job_hint = |level, which, v| if which == 1 {
    if level == 1 { "Board feet = thickness x width x length / 12." } else if level == 2 { "Same formula: thickness x width x length / 12." } else if level == 3 { "Work out one board first, then multiply by the count." } else if level == 4 { "Total board feet first, then multiply by the price." } else if level == 5 { "Each board plus its gap takes 140 + 5 mm across the ${scaled(300 + 29 * v, 2)} m width." } else if level == 6 { "Boards across first: width ${scaled(435 + 29 * v, 2)} m, pitch 140 + 5 mm." } else if level == 7 { "One board: 4 x 6 x ${(10 + v).to_str()} / 12 board feet." } else if level == 8 { "Pitch is 190 + 10 mm across a ${scaled(590 + 20 * v, 2)} m width; then total length." } else { "" }
} else if which == 2 {
    if level == 1 { "That is 2 x 6 x ${(8 + 2 * v).to_str()} / 12." } else if level == 2 { "That is 2 x 8 x ${(12 + 3 * v).to_str()} / 12." } else if level == 3 { "One board is 8 board feet; there are ${(10 + 2 * v).to_str()}." } else if level == 4 { "The order is ${(80 + 16 * v).to_str()} board feet at $4.50 each." } else if level == 5 { "${(3000 + 290 * v).to_str()} mm / 145 mm is a bit over ${(20 + 2 * v).to_str()} - part boards still count." } else if level == 6 { "${(4350 + 290 * v).to_str()} / 145 = ${(30 + 2 * v).to_str()} boards, each 5 m long." } else if level == 7 { "That is ${(20 + 2 * v).to_str()} each, ${(240 + 24 * v).to_str()} board feet for 12, at $3 each." } else if level == 8 { "${(5900 + 200 * v).to_str()} / 200 = ${scaled(295 + 10 * v, 1)}, so round up the board count; each is 6 m." } else { "" }
} else {
    if level == 1 { "${(96 + 24 * v).to_str()} / 12 - no rounding needed." } else if level == 2 { "${(192 + 48 * v).to_str()} / 12." } else if level == 3 { "Multiply 8 by ${(10 + 2 * v).to_str()}." } else if level == 4 { "${(80 + 16 * v).to_str()} x 4.5 dollars." } else if level == 5 { "Round ${(3000 + 290 * v).to_str()} / 145 up to the next whole board." } else if level == 6 { "Multiply the board count by 5 m." } else if level == 7 { "Multiply ${(240 + 24 * v).to_str()} by 3 dollars." } else if level == 8 { "Board count rounded up, times 6 m." } else { "" }
}

## Undo is pick-only: the undo slot must differ solely in the pick, so
## it can never refund a hint or a miss, or resurrect a win/loss.
can_undo : Model -> Bool
can_undo = |m| m.has_prev and m.game_status == 1 and m.prev_status == 1
    and m.prev_level == m.game_level and m.prev_score == m.game_score
    and m.prev_lives == m.game_lives and m.prev_tries == m.game_tries
    and m.prev_hints == m.game_hints and m.prev_streak == m.game_streak
    and m.prev_pick != m.game_pick

handle_undo : Model -> Model
handle_undo = |m| {
    if can_undo(m) {
        back = Campaign.undone(m)
        { ..back, ok: Bool.True, message: "Pick back to ${back.game_pick.to_str()} ${job_unit(back.game_level)}. ${score_text(back)}" }
    } else if m.game_status == 2 or m.game_status == 3 {
        fail(m, "That campaign is finished - undo cannot resurrect it. Type next to play again or reset to clear.")
    } else if m.has_prev {
        fail(m, "Undo only takes back a pick change (+ / - / ++ / --); answers and hints stand.")
    } else {
        fail(m, "Nothing to undo.")
    }
}

grade : U64 -> Str
grade = |score| if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1100 { "B" } else if score >= 700 { "C" } else { "D" }

start_campaign : Model -> Model
start_campaign = |m| {
    base = exit_meta(m)
    started = Campaign.started(base)
    { ..started,
        ok: Bool.True,
        message: "TIER: ${base.tier.to_str()}/3 SALT: ${base.salt.to_str()} DEBT: ${base.debt.to_str()} - job 1/8: answer exactly, no shortage, no overshoot. Jobs and awards grow each round and with tier; GRADE: S at 1800. + / - / ++ / -- set your pick, answer commits it (or answer <n>).",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        fail(model, "Type play or next on its own to start a campaign.")
    } else if model.game_status == 1 {
        fail(model, "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss.")
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    fail(m, "no game running; type play to start the 8-job challenge. Nothing changed.")
} else {
    exited = exit_meta(m)
    cleared = Campaign.cleared(exited)
    note = if m.game_status == 1 {
        "Forfeit at job ${m.game_level.to_str()}/8 (SCORE: ${m.game_score.to_str()} given up): debt is now ${exited.debt.to_str()} (cap 600), paid out of later awards; tier ${exited.tier.to_str()}/3 kept, salt re-dealt to ${exited.salt.to_str()}."
    } else {
        "Cleared the finished campaign (SCORE: ${m.game_score.to_str()} GRADE: ${grade(m.game_score)}); next tier ${exited.tier.to_str()}/3, salt ${exited.salt.to_str()}, debt ${exited.debt.to_str()}."
    }
    { ..cleared, ok: Bool.True, message: "${note} Type play for new numbers, or use the calculator." }
}

adjust_pick : Model, U64, Bool -> Model
adjust_pick = |model, step, up| {
    if model.game_status != 1 {
        fail(model, "Type play first, then + / - / ++ / -- set your pick.")
    } else {
        pick = if up {
            if model.game_pick + step > 999 { 999 } else { model.game_pick + step }
        } else if model.game_pick > step {
            model.game_pick - step
        } else {
            1
        }
        if pick == model.game_pick {
            fail(model, "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999.")
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it, undo to take the pick back.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        fail(model, "Type hint on its own.")
    } else if model.game_status != 1 {
        fail(model, "Type play first; hints belong to a running job.")
    } else if model.game_hints >= 3 {
        fail(model, "Hint 3/3: ${job_hint(model.game_level, 3, deal(model.game_level, model.tier, model.salt))} No hints left on this job - answer, or quit.")
    } else {
        hints = model.game_hints + 1
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints, deal(model.game_level, model.tier, model.salt))} Each hint takes 15 points off this job's award, even at score 0, stays spent if a life is lost, and becomes debt (now ${model.debt.to_str()} owed plus unpaid hints) if you quit, reset or lose before clearing the job.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        fail(model, "Type play to start a job, then answer exactly.")
    } else if model.game_level < 1 or model.game_level > 8 or model.game_tries < 1 or model.game_tries > 3 or model.game_lives < 1 or model.game_lives > 3 or model.tier > 3 or model.salt > 999 or model.debt > 600 {
        fail(model, "That campaign state is not playable - type next to restart it or reset to clear.")
    } else if List.len(words) > 2 {
        fail(model, "Answer 1 to 999: answer <n>, or + / - then answer.")
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            fail(model, "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used.")
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, deal(level, model.tier, model.salt))
    if pick == exact {
        gross = 50 + 25 * level + 10 * model.tier + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        paid = if model.debt < gross - 10 { model.debt } else { gross - 10 }
        award = gross - paid
        debt = model.debt - paid
        score = model.game_score + award
        debt_note = if paid > 0 { " Debt paid ${paid.to_str()}, ${debt.to_str()} still owed." } else { "" }
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                debt,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points.${debt_note} YOU WIN SCORE: ${score.to_str()} GRADE: ${grade(score)}! Type next to escalate the tier with a re-dealt salt, or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                debt,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points.${debt_note} SCORE: ${score.to_str()} GRADE: ${grade(score)} so far. Job ${(level + 1).to_str()}/8 is harder.",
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
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new number.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. The exact answer stays in the yard: retry job ${level.to_str()}/8 from the too-low/too-high clues, hints already bought stay spent, streak reset.",
            }
        } else {
            debt = cap_debt(model.debt + 15 * model.game_hints)
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                debt,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives. GAME OVER SCORE: ${score.to_str()} GRADE: ${grade(score)} DEBT: ${debt.to_str()} (unpaid hints included). Type next for an eased tier with a re-dealt salt, or reset to clear.",
            }
        }
    }
}

## Declared verbatim and state-aware: lowercase labels are the exact
## typed commands for the state that shows them (deck, text box and
## terminal alike); hint/undo drop out when they would only error.
button_row : Model -> Str
button_row = |m| if m.game_status == 1 {
    hint = if m.game_hints < 3 { " [hint]" } else { "" }
    undo = if can_undo(m) { " [undo]" } else { "" }
    "Buttons: [answer] [+] [-] [++] [--]${hint}${undo} [help] [score] [quit] [reset]"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [next] [quit] [example] [help] [score] [reset]"
} else {
    "Buttons: [play] [example] [help] [score] [reset]"
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "GOAL: clear 8/8 exact answers at TIER: ${m.tier.to_str()}/3 SALT: ${m.salt.to_str()} - jobs and awards grow each round; GRADE: S at 1800.",
            "SCORE: ${m.game_score.to_str()} GRADE: ${grade(m.game_score)} so far DEBT: ${m.debt.to_str()} Job ${m.game_level.to_str()}/8 Lives: ${m.game_lives.to_str()} Tries: ${m.game_tries.to_str()} Streak: ${m.game_streak.to_str()} Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level, deal(m.game_level, m.tier, m.salt)),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer exactly!",
        ]
        hinted = if m.game_hints > 0 {
            List.append(head, "Hint ${m.game_hints.to_str()}/3: ${job_hint(m.game_level, m.game_hints, deal(m.game_level, m.tier, m.salt))}")
        } else {
            head
        }
        danger = if m.game_tries == 1 and m.game_lives == 1 {
            "DANGER: last try on your last life - a miss ends the campaign and unpaid hints become debt."
        } else if m.game_tries == 1 {
            "DANGER: last try on this job - a miss costs a life; hints stay spent."
        } else if m.game_lives == 1 {
            "DANGER: last life - three misses end the campaign."
        } else {
            "DANGER: none yet - a miss costs 10 points and a try; quit/reset forfeit into debt."
        }
        List.append(hinted, danger)
    } else if m.game_status == 2 {
        [
            "GOAL: cleared 8/8 jobs at TIER: ${m.tier.to_str()}/3 SALT: ${m.salt.to_str()}.",
            "YOU WIN! SCORE: ${m.game_score.to_str()} GRADE: ${grade(m.game_score)} DEBT: ${m.debt.to_str()}.",
            "DANGER: none (campaign over). Type next to escalate the tier with a re-dealt salt, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GOAL: clear 8/8 jobs - stopped on job ${m.game_level.to_str()}/8 at TIER: ${m.tier.to_str()}/3 SALT: ${m.salt.to_str()}.",
            "GAME OVER SCORE: ${m.game_score.to_str()} GRADE: ${grade(m.game_score)} DEBT: ${m.debt.to_str()}.",
            "DANGER: none (campaign over). Type next for an eased tier with a re-dealt salt, or reset to clear.",
        ]
    } else {
        [
            "GOAL: clear 8 lumber jobs - exact board feet, dollars, boards and metres.",
            "SCORE: ${m.game_score.to_str()} GRADE: ${grade(m.game_score)} TIER: ${m.tier.to_str()}/3 SALT: ${m.salt.to_str()} DEBT: ${m.debt.to_str()}.",
            "DANGER: none while idle. Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator rows untouched while idle (records stay
## exact), game rows plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row(m))
}

## Beyond the kit ranges, only states this campaign can actually
## reach restore. A playing score cannot exceed the flawless prefix
## before its job at its tier (misses only subtract, hints shave the
## award); while debt is still owed every clear kept exactly 10, so
## the score is at most 10 per cleared job, and the debt itself is
## capped by 600 minus the minimum debt payments those clears must
## have made. A win has no debt left, its pick is the dealt job-8
## answer, and its score is bounded by tries/hints/streak/tier. A
## loss has paid at least nine miss penalties from the prefix (or
## kept only 10s while in debt) and its debt includes the unpaid
## final hints. Salt 0 is the first deal: tier is the seeded variant
## and debt is 0 except on a loss. Tampered lines fall back instead
## of being trusted; a flawless-looking win is the bound, since it
## is a reachable state and cannot be told from a genuine save.
max_before : U64, U64 -> U64
max_before = |level, tier| {
    base = if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else if level == 8 { 1610 } else { 0 }
    if level >= 2 and level <= 8 { base + 10 * tier * (level - 1) } else { base }
}

min_paid_before : U64, U64 -> U64
min_paid_before = |level, tier| {
    base = if level == 2 { 20 } else if level == 3 { 65 } else if level == 4 { 135 } else if level == 5 { 230 } else if level == 6 { 350 } else if level == 7 { 495 } else if level == 8 { 665 } else { 0 }
    if level >= 2 and level <= 8 { base + 10 * tier * (level - 1) } else { base }
}

debt_cap_before : U64, U64 -> U64
debt_cap_before = |level, tier| if min_paid_before(level, tier) >= 600 { 0 } else { 600 - min_paid_before(level, tier) }

kept_tens : U64 -> U64
kept_tens = |level| if level >= 1 and level <= 8 { 10 * (level - 1) } else { 0 }

game_valid : U64, U64, U64, U64, List(Str) -> Bool
game_valid = |variant, tier, salt, debt, words| {
    n = |i| Portions.amount(Commands.arg(words, i), 0)
    meta_ok = tier <= 3 and salt <= 999 and debt <= 600
        and (salt > 0 or tier == variant)
        and (salt > 0 or debt == 0 or n(8) == 3)
    status_ok = if n(8) == 1 {
        n(1) >= 1 and n(1) <= 8
            and n(2) <= (if debt > 0 { kept_tens(n(1)) } else { max_before(n(1), tier) })
            and debt <= debt_cap_before(n(1), tier)
            and n(3) >= 1 and n(3) <= 3 and n(4) >= 1 and n(4) <= 3
            and n(5) >= 1 and n(5) <= 999 and n(6) <= 3 and n(7) < n(1)
    } else if n(8) == 2 {
        n(1) == 8 and debt == 0 and n(3) >= 1 and n(3) <= 3 and n(4) >= 1 and n(4) <= 3
            and n(5) == job_answer(8, deal(8, tier, salt))
            and n(6) <= 3 and n(7) >= 1 and n(7) <= 8
            and n(2) <= (if n(4) <= 3 and n(6) <= 3 and n(7) <= 8 { 1980 + 80 * tier - 25 * (3 - n(4)) - 15 * n(6) - 10 * (8 - n(7)) } else { 0 })
    } else if n(8) == 3 {
        n(1) >= 1 and n(1) <= 8 and n(3) == 0 and n(4) == 0
            and n(5) >= 1 and n(5) <= 999 and n(6) <= 3 and n(7) == 0
            and debt >= 15 * n(6)
            and debt <= cap_debt(debt_cap_before(n(1), tier) + 15 * n(6))
            and n(2) <= (if debt > 15 * n(6) { kept_tens(n(1)) } else if max_before(n(1), tier) >= 90 { max_before(n(1), tier) - 90 } else { 0 })
    } else {
        Bool.False
    }
    prev_ok = if n(17) == 1 {
        n(9) >= 1 and n(9) <= 8 and n(10) <= max_before(n(9), tier)
            and n(11) >= 1 and n(11) <= 3 and n(12) >= 1 and n(12) <= 3
            and n(13) >= 1 and n(13) <= 999 and n(14) <= 3
            and n(15) < n(9) and n(16) == 1
    } else {
        n(17) == 0
    }
    Campaign.valid_words(words, 999) and meta_ok and status_ok and prev_ok
}

with_game : U64, U64, U64, U64, Model, List(Str) -> Model
with_game = |variant, tier, salt, debt, m, words| {
    read = Campaign.from_words(m, words)
    applied = { ..read, variant, tier, salt, debt }
    { ..applied, ok: Bool.True, message: score_text(applied) }
}

## Legacy snapshots are byte-identical: variant 0 at tier 0, salt 0,
## debt 0 emits exactly the old string, and a seeded variant emits
## only the old `variant <n>` record. Any other ledger state appends
## one additive `meta <tier> <salt> <debt>` record (tier 0-3, salt
## 0-999, debt 0-600; out-of-range records are rejected on restore).
snapshot : Model -> Str
snapshot = |model| {
    base = Campaign.attach(snapshot_base(model), model)
    variant_part = if model.variant == 0 { "" } else { "variant ${model.variant.to_str()}" }
    meta_part = if model.tier == model.variant and model.salt == 0 and model.debt == 0 { "" } else { "meta ${model.tier.to_str()} ${model.salt.to_str()} ${model.debt.to_str()}" }
    suffix = if variant_part != "" and meta_part != "" { "${variant_part} ${meta_part}" } else { "${variant_part}${meta_part}" }
    if base == "" { suffix } else if suffix == "" { base } else { "${base} ${suffix}" }
}

restore : Str -> Model
restore = |text| {
    lower = lower_ascii(Str.trim(text))
    if Str.contains(lower, " meta ") {
        parts = Str.split_on(lower, " meta ")
        words = Str.split_on(Commands.arg(parts, 1), " ")
        tier = whole(Commands.arg(words, 0))
        salt = whole(Commands.arg(words, 1))
        debt = whole(Commands.arg(words, 2))
        if List.len(parts) == 2 and List.len(words) == 3 and tier <= 3 and salt <= 999 and debt <= 600 {
            restore_prefix(Commands.arg(parts, 0), tier, salt, debt, Bool.True)
        } else {
            init(0)
        }
    } else if Str.starts_with(lower, "meta ") {
        words = Str.split_on(lower, " ")
        tier = whole(Commands.arg(words, 1))
        salt = whole(Commands.arg(words, 2))
        debt = whole(Commands.arg(words, 3))
        if List.len(words) == 4 and tier <= 3 and salt <= 999 and debt <= 600 {
            restore_prefix("", tier, salt, debt, Bool.True)
        } else {
            init(0)
        }
    } else {
        restore_prefix(lower, 0, 0, 0, Bool.False)
    }
}

restore_prefix : Str, U64, U64, U64, Bool -> Model
restore_prefix = |prefix, tier, salt, debt, has_meta| {
    parts = Str.split_on(prefix, " variant ")
    if List.len(parts) == 2 {
        variant = whole(Commands.arg(parts, 1))
        if variant <= 3 {
            restore_meta(Commands.arg(parts, 0), variant, if has_meta { tier } else { variant }, salt, debt)
        } else {
            init(0)
        }
    } else if Str.starts_with(prefix, "variant ") {
        words = Str.split_on(prefix, " ")
        variant = whole(Commands.arg(words, 1))
        if List.len(words) == 2 and variant <= 3 {
            restore_meta("", variant, if has_meta { tier } else { variant }, salt, debt)
        } else {
            init(0)
        }
    } else if List.len(parts) == 1 {
        restore_meta(prefix, 0, tier, salt, debt)
    } else {
        init(0)
    }
}

restore_meta : Str, U64, U64, U64, U64 -> Model
restore_meta = |base_text, variant, tier, salt, debt| {
    idle_ok = salt > 0 or (tier == variant and debt == 0)
    has_game = Str.starts_with(base_text, "game ") or Str.contains(base_text, " game ")
    if !has_game and !idle_ok {
        init(0)
    } else if base_text == "" {
        { ..init_variant(variant), tier, salt, debt }
    } else {
        Campaign.restore(base_text, |t| restore_base_meta(variant, tier, salt, debt, t), |w| game_valid(variant, tier, salt, debt, w), |m, w| with_game(variant, tier, salt, debt, m, w), { ..init_variant(variant), tier, salt, debt })
    }
}

## Hand-checked oracles: 2 x 6 x 8 / 12 = 8 board feet; ten of them at $4.50
## cost $360. A 3 m wide deck of 140 mm boards with 5 mm gaps takes
## ceil(3000 / 145) = 21 boards, covering 21 x 140 + 20 x 5 = 3040 mm.
expect lines(example(init(0))) == ["6 board feet per board"]
expect lines(update(init(0), 1, "board 2 6 8 10 4.50")) == ["8 board feet per board", "10 boards: 80 board feet", "At $4.50 per board foot: $360.00"]
expect lines(update(init(0), 1, "board 1 12 1")) == ["1 board foot per board"]
expect lines(update(init(0), 1, "board 1 12 1 1")) == ["1 board foot per board", "1 board: 1 board foot"]
expect lines(update(init(0), 1, "board 1.25 5.5 10")) == ["5.73 board feet per board"]
expect lines(update(init(0), 1, "board 1.25 5.5 10 3")) == ["5.73 board feet per board", "3 boards: 17.19 board feet"]
expect lines(update(init(0), 1, "board 24 48 100 10000 1000")) == ["9600 board feet per board", "10000 boards: 96000000 board feet", "At $1,000.00 per board foot: $96,000,000,000.00"]
expect lines(update(init(0), 1, "board 0.01 0.01 0.01")) == ["0 board feet per board"]
expect lines(update(init(0), 1, "deck 4 3 140 5")) == ["21 boards across 3 m, each 4 m long", "84 m of decking in total", "They cover 3.04 m, so trim 40 mm off the last board"]
expect lines(update(init(0), 1, "deck 2.5 1.45 140 5")) == ["10 boards across 1.45 m, each 2.5 m long", "25 m of decking in total", "They cover 1.445 m, leaving a 5 mm gap at the edge"]
expect lines(update(init(0), 1, "deck 2 0.7 140 0")) == ["5 boards across 0.7 m, each 2 m long", "10 m of decking in total", "The boards fit the width exactly"]
expect lines(update(init(0), 1, "deck 1 0.01 1000 100")) == ["1 board across 0.01 m, each 1 m long", "1 m of decking in total", "They cover 1 m, so trim 990 mm off the last board"]
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "board 0 6 8").ok
expect !update(init(0), 1, "board 2 48.01 8").ok
expect !update(init(0), 1, "board 2 6 100.01").ok
expect !update(init(0), 1, "board 2 6 8 0").ok
expect !update(init(0), 1, "board 2 6 8 1.5").ok
expect !update(init(0), 1, "board 2 6 8 1 0").ok
expect !update(init(0), 1, "board 2 6").ok
expect !update(init(0), 1, "board 2 6 8 1 1 1").ok
expect !update(init(0), 1, "deck 4 3 140").ok
expect !update(init(0), 1, "deck 4 3 0 5").ok
expect !update(init(0), 1, "deck 4 3 140 101").ok
expect !update(init(0), 1, "deck 4 3 14.5 5").ok
expect !update(init(0), 1, "deck 4 3,5 140 5").ok
expect !update(init(0), 1, "plank 2 6 8").ok
expect lines(update(example(init(0)), 1, "board 2 6 -8")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
expect commas("1") == "1" and commas("1000") == "1,000" and commas("123456789") == "123,456,789"
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "board 2 4 9"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "deck 4 3 140 5"))) == update(init(0), 1, "deck 4 3 140 5")
expect restore("") == init(0) and restore("plank 1") == init(0) and snapshot(init(0)) == ""
expect view(restore("board 2 6 8 10 4.50")) == view(update(init(0), 1, "board 2 6 8 10 4.50"))
expect Str.contains(view(example(init(0))), "Lumber Board-Foot") and Str.contains(records(example(init(0))), "6 board feet per board")

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 first-try, no hints); misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 16"), 1, "answer 80"), 1, "answer 360"), 1, "answer 21"), 1, "answer 150"), 1, "answer 720"), 1, "answer 180")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Buttons: [next] [quit] [example] [help] [score] [reset]")
        and update(won, 1, "next").tier == 1 and update(won, 1, "next").salt == 1
        and Str.contains(view(won), "GRADE: S") and Str.contains(view(won), "SCORE: 1980")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and update(won, 1, "board 2 6 8").game_status == 0 and update(won, 1, "board 2 6 8").tier == 1 and update(won, 1, "board 2 6 8").salt == 1
        and lines(update(won, 1, "board 2 6 8")) == ["8 board feet per board"]
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2 and !m4.ok
        and Str.contains(view(m1), "[answer]")
        and Str.contains(view(m1), "Job 1: one 2x6 board")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0 and update(m1, 1, "quit").debt == 50 and update(m1, 1, "quit").salt == 1
        and !update(m1, 1, "board 2 6 8").ok
        and update(m1, 1, "board 2 6 8").game_status == 1
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    over = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and Str.contains(view(m3), "DANGER: last try")
        and over.game_status == 3 and over.game_lives == 0
        and Str.contains(view(over), "GAME OVER")
}
expect {
    m1 = update(init(0), 1, "play")
    picked = update(update(update(m1, 1, "+"), 1, "+"), 1, "-")
    picked.game_pick == 2
        and update(m1, 1, "8").game_level == 2
        and update(update(m1, 1, "+"), 1, "answer").game_tries == 2
        and snapshot(restore(snapshot(picked))) == snapshot(picked)
}

## Second pass: case-insensitive tape, enter keeps its number, extra
## words and unknown/empty commands are refused with a notice, example
## cannot clear or answer a running job, ++/-- step the pick by ten.
expect {
    m1 = update(init(0), 1, "PLAY")
    m1.game_status == 1
        and update(m1, 1, "Answer 8").game_level == 2
        and lines(update(init(0), 1, "BOARD 2 6 8")) == ["8 board feet per board"]
        and update(m1, 1, "enter 8").game_level == 2
        and !update(m1, 1, "quit now").ok and update(m1, 1, "quit now").game_status == 1
        and !update(m1, 1, "score please").ok
        and !update(m1, 1, "xyzzy").ok and !update(init(0), 1, "").ok
        and !update(m1, 1, "example").ok and update(m1, 1, "example").game_status == 1
        and update(m1, 1, "++").game_pick == 11
        and update(update(m1, 1, "++"), 1, "--").game_pick == 1
        and Str.contains(view(m1), "GOAL: clear 8/8") and Str.contains(view(m1), "DANGER:") and Str.contains(view(m1), "SCORE: 0 GRADE: D")
        and Str.contains(view(init(0)), "Buttons: [play] [example] [help] [score] [reset]")
        and Str.contains(view(m1), "Buttons: [answer] [+] [-] [++] [--] [hint] [help] [score] [quit] [reset]")
        and !Str.contains(view(m1), "[play]")
}
## Undo is pick-only: a miss, a hint and a finished campaign all stand;
## hints stay spent when a life is lost; tampered saves are rejected
## while a legacy-shaped save still restores.
expect {
    m1 = update(init(0), 1, "play")
    picked = update(m1, 1, "++")
    missed = update(m1, 1, "answer 1")
    hinted = update(m1, 1, "hint")
    drained = update(update(update(hinted, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    over = update(update(update(update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    over2 = update(update(update(over, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    update(picked, 1, "undo").game_pick == 1
        and !update(missed, 1, "undo").ok and update(missed, 1, "undo").game_tries == 2
        and !update(hinted, 1, "undo").ok and update(hinted, 1, "undo").game_hints == 1
        and drained.game_lives == 2 and drained.game_hints == 1
        and over2.game_status == 3 and !update(over2, 1, "undo").ok
        and update(over2, 1, "undo").game_status == 3
        and Str.contains(view(over2), "GRADE: D")
        and restore("game 1 99999 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 3 0 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 3 3 1 0 0 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("board 2 6 8 game 2 125 3 3 1 0 1 1 1 0 3 3 8 0 0 1 1").game_level == 2
        and restore("BOARD 2 6 8") == update(init(0), 1, "board 2 6 8")
}

## Third pass: the seed picks the starting tier (legacy job set),
## reset/help/example with extra words change nothing, a lost life
## reveals no answer, hints are award debt at score 0, forged scores
## beyond the reachable prefix are rejected, and a button-only path
## clears job 1. Quit/reset now forfeit into debt and re-deal.
expect {
    seeded = update(init(1), 1, "play")
    seeded.variant == 1
        and Str.contains(view(seeded), "Job 1: one 2x6 board, 10 feet long")
        and update(seeded, 1, "answer 10").game_level == 2
        and restore(snapshot(update(seeded, 1, "answer 10"))).variant == 1
        and snapshot(restore(snapshot(update(seeded, 1, "answer 10")))) == snapshot(update(seeded, 1, "answer 10"))
        and restore("variant 2").variant == 2
        and restore("variant 9") == init(0)
        and update(seeded, 1, "quit").tier == 1 and update(seeded, 1, "quit").salt == 1 and update(seeded, 1, "quit").debt == 50
        and update(update(seeded, 1, "reset"), 1, "play").tier == 1 and update(update(seeded, 1, "reset"), 1, "play").debt == 50
        and !update(seeded, 1, "reset now").ok and update(seeded, 1, "reset now").game_status == 1
        and !update(seeded, 1, "help please").ok and update(seeded, 1, "help").game_status == 1
        and !update(seeded, 1, "example now").ok
}
expect {
    m1 = update(init(0), 1, "Play")
    buttons = update(update(update(update(update(m1, 1, "++"), 1, "-"), 1, "-"), 1, "-"), 1, "Answer")
    hinted = update(update(update(m1, 1, "Hint"), 1, "hint"), 1, "hint")
    drained = update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m1.game_status == 1 and buttons.game_level == 2 and buttons.game_score == 125
        and update(hinted, 1, "answer 8").game_score == 80
        and Str.contains(update(m1, 1, "hint").message, "even at score 0")
        and drained.game_lives == 2 and !Str.contains(drained.message, "exact answer was")
        and !update(m1, 1, "answer 0").ok and update(m1, 1, "answer 0").game_tries == 3
        and !update(m1, 1, "answer 1000").ok and update(m1, 1, "answer 1000").game_tries == 3
        and restore("game 1 100 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 8 1980 3 1 180 0 8 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 100 0 0 1 0 0 3 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 2 125 3 3 1 0 1 1 1 100 3 3 8 0 0 1 1") == init(0)
        and restore("game 8 1980 3 3 180 0 8 2 0 0 0 0 1 0 0 0 0").game_status == 2
}

## Fourth pass: junk is ERROR with zero state change (snapshot and
## every game field preserved), hint debt survives quit/reset/restore
## and is paid from the next award, forfeits scale with the job
## reached, a win escalates the tier while a loss eases it, the salt
## re-deals job sizes, and forged ledger records hit their caps.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "++")
    junk = update(m1, 1, "xyzzy")
    extra = update(m1, 1, "quit now")
    empty = update(m1, 1, "")
    multi = update(m1, 1, "play\nquit")
    huge = update(m1, 1, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
    calc = update(init(0), 1, "board 2 6 8")
    bad_calc = update(calc, 1, "board 0 6 8")
    !junk.ok and Str.starts_with(junk.message, "ERROR:")
        and snapshot(junk) == snapshot(m1) and junk.game_pick == m1.game_pick and junk.debt == m1.debt
        and snapshot(extra) == snapshot(m1) and snapshot(empty) == snapshot(m1)
        and snapshot(multi) == snapshot(m1) and snapshot(huge) == snapshot(m1)
        and Str.starts_with(extra.message, "ERROR:") and Str.starts_with(huge.message, "ERROR:")
        and snapshot(bad_calc) == snapshot(calc) and lines(bad_calc) == lines(calc)
        and Str.contains(view(m1), "[undo]")
}
expect {
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    quit = update(hinted, 1, "quit")
    reset = update(hinted, 1, "reset")
    repaid = update(update(quit, 1, "play"), 1, "answer 8")
    quit.debt == 65 and quit.salt == 1 and quit.tier == 0
        and Str.contains(snapshot(quit), "meta 0 1 65")
        and restore(snapshot(quit)).debt == 65 and snapshot(restore(snapshot(quit))) == snapshot(quit)
        and reset.debt == 65 and update(reset, 1, "reset").debt == 65 and update(reset, 1, "reset").salt == 1
        and repaid.game_level == 2 and repaid.game_score == 60 and repaid.debt == 0
        and update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "quit").debt == 75
        and !update(quit, 1, "quit").ok and snapshot(update(quit, 1, "quit")) == snapshot(quit)
}
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 16"), 1, "answer 80"), 1, "answer 360"), 1, "answer 21"), 1, "answer 150"), 1, "answer 720"), 1, "answer 180")
    escalated = update(won, 1, "next")
    job3 = update(update(escalated, 1, "answer 10"), 1, "answer 20")
    seeded = update(init(2), 1, "play")
    lost = update(update(update(update(update(update(update(update(update(seeded, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    eased = update(lost, 1, "next")
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    hint_lost = update(update(update(update(update(update(update(update(update(hinted, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    escalated.tier == 1 and escalated.salt == 1 and escalated.debt == 0
        and Str.contains(view(job3), "Job 3: 16 boards")
        and lost.game_status == 3 and eased.tier == 1 and eased.salt == 1
        and hint_lost.game_status == 3 and hint_lost.debt == 15
        and snapshot(restore(snapshot(hint_lost))) == snapshot(hint_lost)
        and update(update(hint_lost, 1, "next"), 1, "answer 8").game_score == 110
        and Str.contains(view(lost), "GAME OVER SCORE:") and Str.contains(view(lost), "DANGER: none")
}
expect {
    hinted = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint")
    restore("meta 0 1 601") == init(0)
        and restore("meta 4 1 0") == init(0)
        and restore("meta 0 1000 0") == init(0)
        and restore("meta 0 0 10") == init(0)
        and restore("game 8 1980 3 3 186 0 8 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 0 0 1 3 0 3 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 2 125 3 3 1 0 1 1 1 0 3 3 8 0 0 1 1 meta 0 1 10").game_status == 0
        and restore("game 2 125 3 3 1 0 1 1 1 0 3 3 8 0 0 1 1 meta 0 1 10").debt == 10
        and restore("game 6 50 3 3 1 0 5 1 0 0 0 0 1 0 0 0 0 meta 0 1 300").game_status == 0
        and restore("game 8 1980 3 3 180 0 8 2 0 0 0 0 1 0 0 0 0 meta 0 1 10").game_status == 0
        and !Str.contains(view(hinted), "[hint]")
        and Str.contains(view(update(hinted, 1, "++")), "[undo]")
}
