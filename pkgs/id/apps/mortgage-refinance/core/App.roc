import kit.Commands
import kit.Panel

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: view_lines(model), message: model.message, ok: model.ok }

## Calculator or game lines, then the score HUD and the button row the
## player controls deck drives. `lines` alone stays the bare result.
view_lines : Model -> List(Str)
view_lines = |model| List.concat(List.concat(model.lines, hud_lines(model)), [button_row])

button_row = "[Challenge] [Pick 1] [Pick 2] [Pick 3] [Keep] [Hint] [Undo] [Next] [Reset] [Help] [Example]"

hud_lines : Model -> List(Str)
hud_lines = |model| {
    if model.level == 0 {
        []
    } else {
        hud = "Level ${model.level.to_str()} | Score ${model.score.to_str()} | Banked ${model.banked.to_str()} | Moves ${model.moves.to_str()} | Target ${dollars(target_cents(model.level))}/${horizon_years(model.level).to_str()}yr"
        if model.phase == 1 and model.moves == 1 {
            [hud, "DANGER: last chance - one move left!"]
        } else if model.phase == 2 {
            [hud, "Level cleared - type next for a harder level."]
        } else if model.phase == 3 {
            [hud, "Game over - type next to retry, challenge to restart."]
        } else {
            [hud]
        }
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(raw, " "), |word| word != "")
    if List.len(words) == 1 and lower_word(Commands.arg(words, 0)) == "reset" {
        apply(model, ["reset"])
    } else {
        Commands.dispatch(model, raw, 160, "Both loans are fixed-rate with monthly payments of principal and interest; taxes and insurance are left out. ${help}", { reset: init, example, apply })
    }
}

## `lines` holds the last result and `command` the input that made it.
## Challenge state: `phase` is 0 idle, 1 playing, 2 won, 3 lost;
## `history` is the canonical commands played, `undo_stack` the joined
## histories before each of them, so undo and snapshots replay exactly.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    level : U64,
    score : U64,
    banked : U64,
    moves : U64,
    phase : U64,
    hints : U64,
    stake : U64,
    retries : U64,
    history : List(Str),
    undo_stack : List(Str),
}

title = "Mortgage Refinance"
app_id = "mortgage-refinance"
help = "Enter refi 300000 7 6 6000 for a $300,000 balance at 7% refinanced to 6% with $6,000 of closing costs. Add the years left and the new term, like refi 300000 7 6 6000 25 30; both default to 30 years, and the new term defaults to the years left. Or type challenge: pick 1-3 or keep to beat the savings target before moves run out. Hint costs 15, a wrong pick 25, undoing a pick/hint or resetting a level costs 15 (the information stays with you), next goes harder or retries for half award, and a flawless clear grades S."

init : U64 -> Model
init = |_seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    level: 0,
    score: 0,
    banked: 0,
    moves: 0,
    phase: 0,
    hints: 0,
    stake: 0,
    retries: 0,
    history: [],
    undo_stack: [],
}

example : Model -> Model
example = |model| apply(model, ["refi", "300000", "7", "6", "6000"])

## Every successful command is canonicalised (aliases, case, bare pick
## numbers), recorded in `history`, and pushed onto `undo_stack` so undo
## and snapshot restore replay the exact same game. Failed commands are
## not recorded, so a typo never consumes undo or pollutes a snapshot.
apply : Model, List(Str) -> Model
apply = |model, words| {
    canon = canonical_words(words)
    cmd = Str.join_with(canon, " ")
    if cmd == "undo" and !(List.is_empty(model.undo_stack)) {
        base = replay_history(last_or_empty(model.undo_stack))
        fee = undo_fee(last_or_empty(model.history))
        if fee and base.score < 15 {
            { ..Commands.fail(model, "Undoing a pick or hint costs 15 points and you cannot cover it; finish the level or type challenge for a fresh run."), command: model.command }
        } else {
            undo_cmd(model, base, fee)
        }
    } else {
        result = route(model, canon)
        if result.ok {
            {
                ..result,
                command: cmd,
                history: List.append(model.history, cmd),
                undo_stack: List.append(model.undo_stack, Str.join_with(model.history, ";")),
            }
        } else {
            { ..result, command: model.command }
        }
    }
}

## Undoing an information-revealing move costs 15 points, so a hint or
## a probed trap cannot be taken back for free; other undos are free.
undo_fee : Str -> Bool
undo_fee = |undone| undone == "hint" or undone == "keep" or Str.starts_with(undone, "pick ")

route : Model, List(Str) -> Model
route = |model, words| match Commands.arg(words, 0) {
    "refi" => refi(model, words)
    "challenge" => challenge_cmd(model, words)
    "pick" => pick_cmd(model, words)
    "keep" => keep_cmd(model, words)
    "hint" => hint_cmd(model, words)
    "next" => next_cmd(model, words)
    "undo" => undo_fail(model, words)
    "reset" => reset_model(model)
    "help" => { ..model, ok: Bool.True, message: help }
    "example" => refi(model, ["refi", "300000", "7", "6", "6000"])
    _ => Commands.fail(model, "Unknown command. ${help}")
}

canonical_words : List(Str) -> List(Str)
canonical_words = |words| {
    first = clean_word(lower_word(Commands.arg(words, 0)))
    rest = List.map(tail_words(words), |word| clean_word(lower_word(word)))
    if first == "play" or first == "game" or first == "start" or first == "restart" {
        List.concat(["challenge"], rest)
    } else if first == "choose" or first == "take" or first == "select" {
        List.concat(["pick"], rest)
    } else if first == "stay" {
        List.concat(["keep"], rest)
    } else if first == "clue" {
        List.concat(["hint"], rest)
    } else if first == "back" {
        List.concat(["undo"], rest)
    } else if first == "continue" {
        List.concat(["next"], rest)
    } else if first == "refinance" {
        List.concat(["refi"], rest)
    } else if first == "1" or first == "a" {
        List.concat(["pick", "1"], rest)
    } else if first == "2" or first == "b" {
        List.concat(["pick", "2"], rest)
    } else if first == "3" or first == "c" {
        List.concat(["pick", "3"], rest)
    } else if first == "4" or first == "d" {
        List.concat(["pick", "4"], rest)
    } else {
        List.concat([first], rest)
    }
}

tail_words : List(Str) -> List(Str)
tail_words = |words| {
    folded = List.fold(words, { seen: Bool.False, out: [] }, |acc, word| {
        if acc.seen {
            { ..acc, out: List.append(acc.out, word) }
        } else {
            { ..acc, seen: Bool.True }
        }
    })
    folded.out
}

lower_word : Str -> Str
lower_word = |word| {
    bytes = List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(bytes)
}

## Semicolons separate commands in snapshots, so keep them out of history.
clean_word : Str -> Str
clean_word = |word| {
    bytes = List.map(Str.to_utf8(word), |b| if b == 59 { 44 } else { b })
    Str.from_utf8_lossy(bytes)
}

undo_cmd : Model, Model, Bool -> Model
undo_cmd = |model, base, fee| {
    undone = last_or_empty(model.history)
    score = if fee { base.score - 15 } else { base.score }
    fee_text = if fee { " (-15 info fee)" } else { "" }
    message = if base.level == 0 {
        "Undid '${undone}'${fee_text}. Back at the calculator."
    } else {
        "Undid '${undone}'${fee_text}. Level ${base.level.to_str()}, score ${score.to_str()}, ${move_word(base.moves)} left."
    }
    {
        ..base,
        score,
        banked: if base.banked > score { score } else { base.banked },
        command: "undo",
        ok: Bool.True,
        message,
        history: List.append(model.history, "undo"),
        undo_stack: base.undo_stack,
    }
}

## Reset restarts the current level from its starting stake minus the
## 15-point info fee, preserving level and retries; at the calculator
## it simply clears. Challenge remains the fresh-run escape hatch.
reset_model : Model -> Model
reset_model = |model| {
    if model.level == 0 {
        { ..init(0), history: model.history, undo_stack: model.undo_stack }
    } else if model.stake < 15 {
        Commands.fail(model, "Resetting level ${model.level.to_str()} costs 15 points from its ${model.stake.to_str()}-point stake; finish it, retry with next after a loss, or type challenge for a fresh run.")
    } else {
        score = model.stake - 15
        start_level(model, model.level, score, model.retries, "Level ${model.level.to_str()} reset (-15 info fee): score ${score.to_str()}, ${move_word(moves_for(model.level))}. Goal: save at least ${dollars(target_cents(model.level))} over ${horizon_years(model.level).to_str()} years, or keep if no offer can.")
    }
}

undo_fail : Model, List(Str) -> Model
undo_fail = |model, words| {
    if List.len(words) > 1 {
        Commands.fail(model, "Type undo alone to take back the last command.")
    } else {
        Commands.fail(model, "Nothing to undo yet. Type challenge to start a game.")
    }
}

last_or_empty : List(Str) -> Str
last_or_empty = |items| {
    if List.is_empty(items) {
        ""
    } else {
        List.get(items, List.len(items) - 1) ?? ""
    }
}

## Replay canonical commands joined by ";". A leading "v2" segment is
## the snapshot version marker and is skipped.
replay_history : Str -> Model
replay_history = |joined| {
    if joined == "" {
        init(0)
    } else {
        folded = List.fold(Str.split_on(joined, ";"), { model: init(0), first: Bool.True }, |acc, segment| {
            if acc.first and segment == "v2" {
                { ..acc, first: Bool.False }
            } else {
                { model: apply(acc.model, Str.split_on(segment, " ")), first: Bool.False }
            }
        })
        folded.model
    }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if List.len(words) > 1 {
        Commands.fail(model, "Type challenge alone to start a fresh run at level 1.")
    } else {
        start_level(model, 1, 100, 0, "Challenge started with 100 points. Pick the offer that saves at least ${dollars(target_cents(1))} over ${horizon_years(1).to_str()} years, or keep if none can. Hint costs 15 points, a wrong pick 25.")
    }
}

next_cmd : Model, List(Str) -> Model
next_cmd = |model, words| {
    if List.len(words) > 1 {
        Commands.fail(model, "Type next alone to move on after a level ends.")
    } else if model.phase == 2 {
        level = model.level + 1
        start_level(model, level, model.score, 0, "Level ${level.to_str()}: save at least ${dollars(target_cents(level))} over ${horizon_years(level).to_str()} years with ${move_word(moves_for(level))}. Your ${model.score.to_str()} points stay banked; traps get trickier.")
    } else if model.phase == 3 {
        start_level(model, model.level, model.score, model.retries + 1, "Retrying level ${model.level.to_str()} with ${model.score.to_str()} points; the award is halved on a retry. Save at least ${dollars(target_cents(model.level))} over ${horizon_years(model.level).to_str()} years; hint costs 15, a wrong pick 25.")
    } else if model.phase == 1 {
        Commands.fail(model, "Finish level ${model.level.to_str()} first: pick an offer, keep, or take a hint.")
    } else {
        Commands.fail(model, "No challenge yet: type challenge to start level 1.")
    }
}

start_level : Model, U64, U64, U64, Str -> Model
start_level = |model, level, score, retries, message| {
    {
        ..model,
        level,
        score,
        banked: score,
        stake: score,
        retries,
        moves: moves_for(level),
        phase: 1,
        hints: 0,
        lines: game_lines(level, moves_for(level)),
        ok: Bool.True,
        message,
    }
}

hint_cmd : Model, List(Str) -> Model
hint_cmd = |model, words| {
    if List.len(words) > 1 {
        Commands.fail(model, "Type hint alone; it costs 15 points once per level.")
    } else if model.phase != 1 {
        Commands.fail(model, phase_fail(model))
    } else if model.hints == 0 and model.score < 15 {
        Commands.fail(model, "A hint costs 15 points and you have ${model.score.to_str()}; pick without one, reset the level, or type challenge for a fresh run.")
    } else {
        best = best_move(model.level)
        charge = if model.hints == 0 { 15 } else { 0 }
        price = if charge == 15 { "-15 points" } else { "already paid" }
        advice = if best == 4 {
            "no offer beats the ${dollars(target_cents(model.level))} target over ${horizon_years(model.level).to_str()} years. Best move: keep (pick 4)."
        } else {
            "judge total cost over ${horizon_years(model.level).to_str()} years, not the monthly payment. Best move: pick ${best.to_str()}, saving ${dollars(net_of(model.level, best).amount)}."
        }
        {
            ..model,
            score: sub_floor(model.score, charge),
            hints: model.hints + 1,
            lines: game_lines(model.level, model.moves),
            ok: Bool.True,
            message: "Hint (${price}): ${advice}",
        }
    }
}

pick_cmd : Model, List(Str) -> Model
pick_cmd = |model, words| {
    slot = match Commands.arg(words, 1) {
        "1" => 1
        "2" => 2
        "3" => 3
        "4" => 4
        "a" => 1
        "b" => 2
        "c" => 3
        "d" => 4
        _ => 0
    }
    if List.len(words) != 2 or slot == 0 {
        Commands.fail(model, "Pick 1, 2, 3 or 4, like pick 2. Keeping the current loan is pick 4 or keep.")
    } else if model.phase != 1 {
        Commands.fail(model, phase_fail(model))
    } else {
        resolve_pick(model, slot)
    }
}

keep_cmd : Model, List(Str) -> Model
keep_cmd = |model, words| {
    if List.len(words) > 1 {
        Commands.fail(model, "Type keep alone to stay with the current loan.")
    } else if model.phase != 1 {
        Commands.fail(model, phase_fail(model))
    } else {
        resolve_pick(model, 4)
    }
}

phase_fail : Model -> Str
phase_fail = |model| {
    if model.phase == 2 {
        "Level ${model.level.to_str()} is already cleared: type next for a harder level, or challenge for a fresh run."
    } else if model.phase == 3 {
        "Game over on level ${model.level.to_str()}: type next to retry it, or challenge for a fresh run."
    } else if model.phase == 1 {
        "Finish level ${model.level.to_str()} first: pick an offer or keep."
    } else {
        "No challenge yet: type challenge to start level 1."
    }
}

resolve_pick : Model, U64 -> Model
resolve_pick = |model, slot| {
    level = model.level
    moves_after = model.moves - 1
    target = target_cents(level)
    horizon = horizon_years(level)
    net = if slot < 4 { net_of(level, slot) } else { { saves: Bool.False, amount: 0 } }
    offer_won = slot < 4 and net.saves and net.amount >= target
    keep_won = slot == 4 and best_move(level) == 4
    if offer_won or keep_won {
        tier = if net.amount >= target * 2 {
            50
        } else if net.amount * 2 >= target * 3 {
            25
        } else {
            0
        }
        full_award = if keep_won {
            80 + 50 * (level - 1) + 20 * moves_after
        } else {
            100 + 50 * (level - 1) + 20 * moves_after + tier
        }
        award = if model.retries > 0 { full_award / 2 } else { full_award }
        grade = grade_text(model, moves_after)
        score = model.score + award
        verdict = if keep_won {
            "No offer beat the ${dollars(target)} target over ${horizon.to_str()} years; keeping won."
        } else {
            "Pick ${slot.to_str()} saved ${dollars(net.amount)} over ${horizon.to_str()} years (target ${dollars(target)})."
        }
        award_note = if model.retries > 0 {
            "Award +${award.to_str()} points (halved on retry). Score ${score.to_str()}, banked."
        } else {
            "Award +${award.to_str()} points. Score ${score.to_str()}, banked."
        }
        {
            ..model,
            score,
            banked: score,
            moves: moves_after,
            phase: 2,
            lines: [
                "WINNER! Level ${level.to_str()} cleared.",
                verdict,
                award_note,
                "Grade ${grade}. Type next for level ${(level + 1).to_str()}, or challenge for a fresh run.",
            ],
            ok: Bool.True,
            message: "WINNER! ${verdict} Award +${award.to_str()} points; score ${score.to_str()} banked. Grade ${grade}. Type next for level ${(level + 1).to_str()}.",
        }
    } else {
        score = sub_floor(model.score, 25)
        deducted = model.score - score
        reason = if slot == 4 {
            best = best_move(level)
            "Keeping misses the target: pick ${best.to_str()} saves ${dollars(net_of(level, best).amount)} over ${horizon.to_str()} years."
        } else if net.saves {
            "Pick ${slot.to_str()} saves only ${dollars(net.amount)} over ${horizon.to_str()} years, short of the ${dollars(target)} target."
        } else {
            "Pick ${slot.to_str()} costs ${dollars(net.amount)} more than keeping over ${horizon.to_str()} years."
        }
        if moves_after == 0 {
            {
                ..model,
                score,
                moves: 0,
                phase: 3,
                lines: [
                    "GAME OVER on level ${level.to_str()}.",
                    "Best move was ${best_text(level)}.",
                    "Grade F for this attempt. Score ${score.to_str()}.",
                    "Type next to retry level ${level.to_str()} for half award, or challenge for a fresh run.",
                ],
                ok: Bool.True,
                message: "GAME OVER. ${reason} -${deducted.to_str()} points; grade F, best move was ${best_text(level)}. Type next to retry level ${level.to_str()} for half award.",
            }
        } else {
            danger = if moves_after == 1 { " DANGER: last chance!" } else { "" }
            {
                ..model,
                score,
                moves: moves_after,
                lines: game_lines(level, moves_after),
                ok: Bool.True,
                message: "Trap! ${reason} -${deducted.to_str()} points, ${move_word(moves_after)} left.${danger}",
            }
        }
    }
}

sub_floor : U64, U64 -> U64
sub_floor = |score, charge| if score > charge { score - charge } else { 0 }

move_word : U64 -> Str
move_word = |moves| if moves == 1 { "1 move" } else { "${moves.to_str()} moves" }

grade_text : Model, U64 -> Str
grade_text = |model, moves_after| {
    if model.retries > 0 and model.hints == 0 {
        "B (retry)"
    } else if model.retries > 0 {
        "C (retry)"
    } else if model.hints == 0 and moves_after + 1 == moves_for(model.level) {
        "S (flawless)"
    } else if model.hints == 0 {
        "A"
    } else if moves_after > 0 {
        "B"
    } else {
        "C"
    }
}

## Rates are thousandths of a percent and money is cents throughout.
refi : Model, List(Str) -> Model
refi = |model, words| {
    count = List.len(words)
    balance = money(Commands.arg(words, 1))
    old_rate = number(Commands.arg(words, 2), 3)
    new_rate = number(Commands.arg(words, 3), 3)
    costs = money(Commands.arg(words, 4))
    years_left = if count >= 6 { number(Commands.arg(words, 5), 0) } else { 30 }
    new_years = if count == 7 { number(Commands.arg(words, 6), 0) } else { years_left }
    if count < 5 or count > 7 {
        Commands.fail(model, help)
    } else if balance < 100 or balance > 1000000000 {
        Commands.fail(model, "Use a loan balance from $1 to $10,000,000, like 300000 or 300,000.50.")
    } else if old_rate > 25000 or new_rate > 25000 {
        Commands.fail(model, "Use yearly rates from 0 to 25 percent with up to 3 decimals, like 6.125.")
    } else if costs > 100000000 {
        Commands.fail(model, "Use closing costs from $0 to $1,000,000.")
    } else if years_left < 1 or years_left > 50 or new_years < 1 or new_years > 50 {
        Commands.fail(model, "Use whole loan terms from 1 to 50 years.")
    } else {
        {
            ..model,
            lines: compare(balance, old_rate, new_rate, costs, years_left * 12, new_years * 12),
            command: Str.join_with(words, " "),
            ok: Bool.True,
            message: "Payments are principal and interest only, rounded half up to the cent. Totals count every month at that payment.",
        }
    }
}

compare : U64, U64, U64, U64, U64, U64 -> List(Str)
compare = |balance, old_rate, new_rate, costs, old_months, new_months| {
    old_pay = payment(balance, old_rate, old_months)
    new_pay = payment(balance, new_rate, new_months)
    change = if new_pay < old_pay {
        "Saves ${dollars(old_pay - new_pay)} a month"
    } else if new_pay > old_pay {
        "Costs ${dollars(new_pay - old_pay)} more a month"
    } else {
        "The monthly payment stays the same"
    }
    even = if costs == 0 {
        "With no closing costs there is nothing to win back"
    } else if new_pay >= old_pay {
        "The monthly payment never wins back the ${dollars(costs)} of costs"
    } else {
        month = (costs + (old_pay - new_pay) - 1) / (old_pay - new_pay)
        if month > new_months {
            "The savings would need ${month.to_str()} months to cover the ${dollars(costs)} of costs, longer than the new loan"
        } else {
            "Breaks even in month ${month.to_str()}, when the savings first cover the ${dollars(costs)} of costs"
        }
    }
    [
        "Now: ${dollars(old_pay)} a month at ${percent(old_rate)} for ${years(old_months)}",
        "After: ${dollars(new_pay)} a month at ${percent(new_rate)} over ${years(new_months)}",
        change,
        even,
        "All payments: ${dollars(old_pay * old_months)} now, ${dollars(new_pay * new_months + costs)} after, costs included",
    ]
}

## The level monthly payment in cents, rounded half up:
## balance x r / (1 - (1 + r)^-months) with r = rate / 1200000. The factor
## (1 + r)^-months is built month by month in Dec, 18 decimal places.
payment : U64, U64, U64 -> U64
payment = |cents, rate, months| {
    if rate == 0 {
        (2 * cents + months) / (2 * months)
    } else {
        grown = dec(1200000 + rate)
        base = 1200000.0
        left = List.fold(List.repeat(0, months), 1.0, |acc, _z| acc * base / grown)
        exact = dec(cents) * dec(rate) / (base * (1.0 - left))
        whole(exact + 0.5)
    }
}

dec : U64 -> Dec
dec = |n| Dec.from_str(n.to_str()) ?? 0.0

## The whole part of a non-negative Dec.
whole : Dec -> U64
whole = |value| {
    digits = List.fold(Str.to_utf8(Dec.to_str(value)), { n: 0, done: Bool.False }, |acc, b| {
        if acc.done or b < 48 or b > 57 {
            { ..acc, done: Bool.True }
        } else {
            { ..acc, n: acc.n * 10 + (b - 48).to_u64() }
        }
    })
    digits.n
}

## A decimal with at most `places` decimals and 12 whole digits, scaled by
## 10^places, or a value above every limit when it does not parse.
number : Str, U64 -> U64
number = |text, places| {
    parsed = List.fold(Str.to_utf8(text), { value: 0, dot: Bool.False, whole: 0, fraction: 0, ok: Bool.True }, |acc, b| {
        if !acc.ok {
            acc
        } else if b == 46 and !acc.dot and acc.whole > 0 and places > 0 {
            { ..acc, dot: Bool.True }
        } else if b < 48 or b > 57 or (acc.dot and acc.fraction >= places) or (!acc.dot and acc.whole >= 12) {
            { ..acc, ok: Bool.False }
        } else {
            value = acc.value * 10 + (b - 48).to_u64()
            if acc.dot {
                { ..acc, value, fraction: acc.fraction + 1 }
            } else {
                { ..acc, value, whole: acc.whole + 1 }
            }
        }
    })
    if !parsed.ok or parsed.whole == 0 or (parsed.dot and parsed.fraction == 0) {
        invalid
    } else {
        parsed.value * pow10(places - parsed.fraction)
    }
}

invalid : U64
invalid = 1000000000000000000

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Dollars in cents, allowing a leading $ and thousands commas.
money : Str -> U64
money = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b| if b == 36 or b == 44 { acc } else { List.append(acc, b) })
    number(Str.from_utf8_lossy(bytes), 2)
}

## Cents as dollars with thousands commas, like $1,995.91.
dollars : U64 -> Str
dollars = |cents| {
    rest = cents % 100
    padding = if rest < 10 { "0" } else { "" }
    "$${grouped(cents / 100)}.${padding}${rest.to_str()}"
}

grouped : U64 -> Str
grouped = |n| {
    if n < 1000 {
        n.to_str()
    } else {
        rest = n % 1000
        padding = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${grouped(n / 1000)},${padding}${rest.to_str()}"
    }
}

## Thousandths of a percent, dropping trailing zeros, like 7% or 6.125%.
percent : U64 -> Str
percent = |rate| {
    rest = rate % 1000
    if rest == 0 {
        "${(rate / 1000).to_str()}%"
    } else if rest % 100 == 0 {
        "${(rate / 1000).to_str()}.${(rest / 100).to_str()}%"
    } else if rest % 10 == 0 {
        tenths = rest / 10
        padding = if tenths < 10 { "0" } else { "" }
        "${(rate / 1000).to_str()}.${padding}${tenths.to_str()}%"
    } else {
        padding = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${(rate / 1000).to_str()}.${padding}${rest.to_str()}%"
    }
}

years : U64 -> Str
years = |months| if months == 12 { "1 year" } else { "${(months / 12).to_str()} years" }

## Challenge levels are seeded by level alone: the balance and target
## grow, the stay horizon shrinks, and the three offers rotate slots.
## One offer is sound, one hides huge closing costs behind the lowest
## rate, one restarts the term clock; every fourth level none of them
## beats the target and keeping the current loan is the winning move.
## Offers are judged on total cost over the horizon: every payment,
## the closing costs, and the balance still owed at the end.
Offer : { rate : U64, years : U64, costs : U64, kind : U64 }
Net : { saves : Bool, amount : U64 }

capped : U64 -> U64
capped = |level| if level > 10 { 9 } else { level - 1 }

loan_balance : U64 -> U64
loan_balance = |level| (240000 + 30000 * capped(level)) * 100

loan_rate : U64 -> U64
loan_rate = |level| 7000 + 125 * ((level - 1) % 5)

loan_years : U64 -> U64
loan_years = |level| 25 - 5 * ((level - 1) % 3)

horizon_years : U64 -> U64
horizon_years = |level| if level < 4 { 5 } else if level < 7 { 4 } else { 3 }

target_cents : U64 -> U64
target_cents = |level| (6000 + 750 * capped(level)) * 100

moves_for : U64 -> U64
moves_for = |level| if level == 1 { 3 } else { 2 }

offer : U64, U64 -> Offer
offer = |level, slot| {
    kind = (slot - 1 + (level - 1) % 3) % 3
    rate = loan_rate(level)
    term = loan_years(level)
    if kind == 0 and level % 4 == 0 {
        { rate: rate - 375, years: term, costs: 700000, kind }
    } else if kind == 0 {
        { rate: rate - 1250, years: term, costs: 450000, kind }
    } else if kind == 1 {
        { rate: rate - 1750, years: term, costs: 1800000, kind }
    } else {
        { rate: rate - 500, years: 30, costs: 300000, kind }
    }
}

game_lines : U64, U64 -> List(Str)
game_lines = |level, moves| {
    balance = loan_balance(level)
    now = payment(balance, loan_rate(level), loan_years(level) * 12)
    danger = if moves == 1 {
        "DANGER: last chance - one wrong pick ends the level!"
    } else if moves == 2 {
        "DANGER: one trap leaves you on your last chance."
    } else {
        "Traps cost 25 points and a move; hint costs 15."
    }
    [
        "Challenge level ${level.to_str()}: save at least ${dollars(target_cents(level))} over ${horizon_years(level).to_str()} years.",
        "Goal: beat the target, or keep if no offer can. ${move_word(moves)} left.",
        danger,
        "Loan: ${dollars(balance)} at ${percent(loan_rate(level))} with ${loan_years(level).to_str()} years left; now ${dollars(now)}/mo.",
        offer_line(level, 1),
        offer_line(level, 2),
        offer_line(level, 3),
        "4) Keep current loan (pick 4 or keep)",
        "Tap Pick 1, Pick 2, Pick 3 or Keep, or type them. Hint costs 15 points.",
    ]
}

offer_line : U64, U64 -> Str
offer_line = |level, slot| {
    deal = offer(level, slot)
    pay = payment(loan_balance(level), deal.rate, deal.years * 12)
    "${slot.to_str()}) ${percent(deal.rate)} for ${deal.years.to_str()} years, costs ${dollars(deal.costs)}, pays ${dollars(pay)}/mo"
}

## Total cost over the horizon in cents: payments, costs, balance left.
total_cost : U64, U64, U64, U64, U64 -> U64
total_cost = |balance, rate, term_years, costs, horizon_months| {
    pay = payment(balance, rate, term_years * 12)
    pay * horizon_months + costs + remaining(balance, rate, horizon_months, pay)
}

## Balance still owed after `months` payments, rounded half up.
remaining : U64, U64, U64, U64 -> U64
remaining = |balance, rate, months, pay| {
    if rate == 0 {
        if balance > pay * months { balance - pay * months } else { 0 }
    } else {
        grown = dec(1200000 + rate)
        base = 1200000.0
        growth = List.fold(List.repeat(0, months), 1.0, |acc, _z| acc * grown / base)
        value = dec(balance) * growth - dec(pay) * (growth - 1.0) * base / dec(rate)
        if value <= 0.0 { 0 } else { whole(value + 0.5) }
    }
}

keep_cost : U64 -> U64
keep_cost = |level| {
    total_cost(loan_balance(level), loan_rate(level), loan_years(level), 0, horizon_years(level) * 12)
}

offer_cost : U64, U64 -> U64
offer_cost = |level, slot| {
    deal = offer(level, slot)
    total_cost(loan_balance(level), deal.rate, deal.years, deal.costs, horizon_years(level) * 12)
}

net_of : U64, U64 -> Net
net_of = |level, slot| {
    keep = keep_cost(level)
    deal = offer_cost(level, slot)
    if deal < keep {
        { saves: Bool.True, amount: keep - deal }
    } else {
        { saves: Bool.False, amount: deal - keep }
    }
}

offer_wins : U64, U64 -> Bool
offer_wins = |level, slot| {
    net = net_of(level, slot)
    net.saves and net.amount >= target_cents(level)
}

## The winning slot, or 4 when keeping beats every offer's target.
best_move : U64 -> U64
best_move = |level| {
    if offer_wins(level, 1) {
        1
    } else if offer_wins(level, 2) {
        2
    } else if offer_wins(level, 3) {
        3
    } else {
        4
    }
}

best_text : U64 -> Str
best_text = |level| {
    best = best_move(level)
    if best == 4 { "keep (pick 4)" } else { "pick ${best.to_str()}" }
}

lines : Model -> List(Str)
lines = |model| model.lines

## A lone calculator command snapshots exactly as before, so legacy
## snapshots restore unchanged; anything else is versioned history.
snapshot : Model -> Str
snapshot = |model| {
    joined = Str.join_with(model.history, ";")
    if List.is_empty(model.history) {
        ""
    } else if List.len(model.history) == 1 and Str.starts_with(joined, "refi ") {
        joined
    } else {
        "v2;${joined}"
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "v2;") {
        replay_history(text)
    } else if Str.starts_with(text, "refi ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

run_cmds : List(Str) -> Model
run_cmds = |cmds| List.fold(cmds, init(0), |model, cmd| update(model, 1, cmd))

## Hand-checked oracle, from exact fractions: $300,000 over 360 months is
## $1,995.91 at 7% and $1,798.65 at 6%, $197.26 less a month, and
## 6000 / 197.26 = 30.4, so the savings cover the costs in month 31.
expect lines(example(init(0))) == [
    "Now: $1,995.91 a month at 7% for 30 years",
    "After: $1,798.65 a month at 6% over 30 years",
    "Saves $197.26 a month",
    "Breaks even in month 31, when the savings first cover the $6,000.00 of costs",
    "All payments: $718,527.60 now, $653,514.00 after, costs included",
]
expect lines(update(init(0), 1, "refi $300,000 7 6 $6,000")) == lines(example(init(0)))
# 25 years left at 7% is $2,120.34; restarting at 30 years saves $321.69 and
# breaks even in month 19, but pays more in total.
expect lines(update(init(0), 1, "refi 300000 7 6 6000 25 30")) == [
    "Now: $2,120.34 a month at 7% for 25 years",
    "After: $1,798.65 a month at 6% over 30 years",
    "Saves $321.69 a month",
    "Breaks even in month 19, when the savings first cover the $6,000.00 of costs",
    "All payments: $636,102.00 now, $653,514.00 after, costs included",
]
expect List.get(lines(update(init(0), 1, "refi 1000 7 7 6000")), 2) == Ok("The monthly payment stays the same")
expect List.get(lines(update(init(0), 1, "refi 1000 7 7 6000")), 3) == Ok("The monthly payment never wins back the $6,000.00 of costs")
expect List.get(lines(update(init(0), 1, "refi 300000 6 7 0")), 2) == Ok("Costs $197.26 more a month")
expect List.get(lines(update(init(0), 1, "refi 300000 6 7 0")), 3) == Ok("With no closing costs there is nothing to win back")
# At 0% the payment is the balance over the months: 120000 / 120 = 1000.
expect List.get(lines(update(init(0), 1, "refi 120000 0.5 0 100 10")), 1) == Ok("After: $1,000.00 a month at 0% over 10 years")
expect List.get(lines(update(init(0), 1, "refi 100000 6.125 6.1 1000000 1")), 3) == Ok("The savings would need 869566 months to cover the $1,000,000.00 of costs, longer than the new loan")
expect percent(6125) == "6.125%" and percent(6100) == "6.1%" and percent(6050) == "6.05%" and percent(1) == "0.001%" and percent(25000) == "25%"
expect dollars(5) == "$0.05" and dollars(100000000000) == "$1,000,000,000.00" and grouped(1001) == "1,001"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "refi 0.99 7 6 6000").ok
expect !update(init(0), 1, "refi 10000000.01 7 6 6000").ok
expect !update(init(0), 1, "refi 300000 25.001 6 6000").ok
expect !update(init(0), 1, "refi 300000 7 6.0001 6000").ok
expect !update(init(0), 1, "refi 300000 7 6 1000000.01").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 0").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 30 51").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 30.5").ok
expect !update(init(0), 1, "refi 300000 7 6").ok
expect !update(init(0), 1, "refi 300000 7 6 6000 30 30 1").ok
expect !update(init(0), 1, "refi -300000 7 6 6000").ok
expect !update(init(0), 1, "loan 300000 7").ok
expect !update(init(0), 1, "").ok
expect lines(update(example(init(0)), 1, "refi 0 7 6 6000")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "refi 300000 7 6 6000"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "refi 300000 7 6 6000 25 30"))) == update(init(0), 1, "refi 300000 7 6 6000 25 30")
expect restore("") == init(0) and restore("loan 1") == init(0) and snapshot(init(0)) == ""
expect view(restore("refi 450000 6.875 5.99 8500 28 30")) == view(update(init(0), 1, "refi 450000 6.875 5.99 8500 28 30"))
expect Str.contains(view(example(init(0))), "Mortgage Refinance") and Str.contains(records(example(init(0))), "Saves $197.26 a month")

# Challenge mode, hand-traced from the level formulas. Level 1: $240,000
# at 7% with 25 years left, target $6,000 over 5 years, 3 moves, 100
# points. Pick 1 (5.75%, $4,500 costs) saves about $10,421 in total cost
# over the horizon, past 1.5x target, so the award is 100 + 40 + 25.
expect run_cmds(["challenge"]).level == 1 and run_cmds(["challenge"]).score == 100 and run_cmds(["challenge"]).moves == 3 and run_cmds(["challenge"]).phase == 1
expect Str.contains(view(run_cmds(["challenge"])), "Challenge level 1") and Str.contains(view(run_cmds(["challenge"])), "Score 100")
expect Str.contains(view(init(0)), "[Challenge] [Pick 1] [Pick 2] [Pick 3] [Keep] [Hint] [Undo] [Next] [Reset] [Help] [Example]")
expect Str.contains(view(run_cmds(["challenge"])), "[Challenge] [Pick 1] [Pick 2] [Pick 3] [Keep] [Hint] [Undo] [Next] [Reset] [Help] [Example]")
expect run_cmds(["challenge", "pick 1"]).phase == 2 and run_cmds(["challenge", "pick 1"]).score == 265 and run_cmds(["challenge", "pick 1"]).banked == 265 and run_cmds(["challenge", "pick 1"]).moves == 2
expect Str.contains(view(run_cmds(["challenge", "pick 1"])), "WINNER! Level 1 cleared.")
# Next escalates: level 2 target is $6,750, only 2 moves, score banked.
# Its winning offer rotates to pick 3 and saves about $12,001, so the
# award is 150 + 20 + 25 and the score reaches 460.
expect run_cmds(["challenge", "pick 1", "next"]).level == 2 and run_cmds(["challenge", "pick 1", "next"]).moves == 2 and run_cmds(["challenge", "pick 1", "next"]).score == 265
expect Str.contains(view(run_cmds(["challenge", "pick 1", "next"])), "$6,750.00")
expect run_cmds(["challenge", "pick 1", "next", "pick 3"]).phase == 2 and run_cmds(["challenge", "pick 1", "next", "pick 3"]).score == 460
# Both traps and then keeping burn all 3 moves at -25 each: game over,
# and next retries the same level with the remaining 25 points.
expect run_cmds(["challenge", "pick 2"]).score == 75 and run_cmds(["challenge", "pick 2"]).moves == 2 and run_cmds(["challenge", "pick 2"]).phase == 1
expect run_cmds(["challenge", "pick 2", "pick 3"]).score == 50 and run_cmds(["challenge", "pick 2", "pick 3"]).moves == 1
expect Str.contains(view(run_cmds(["challenge", "pick 2", "pick 3"])), "DANGER: last chance")
expect run_cmds(["challenge", "pick 2", "pick 3", "pick 4"]).phase == 3 and run_cmds(["challenge", "pick 2", "pick 3", "pick 4"]).score == 25
expect Str.contains(view(run_cmds(["challenge", "pick 2", "pick 3", "pick 4"])), "GAME OVER on level 1.")
expect run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next"]).phase == 1 and run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next"]).level == 1 and run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next"]).score == 25 and run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next"]).moves == 3
# A hint costs 15 once per level and names the winning move; winning
# after it banks 85 + 165.
expect run_cmds(["challenge", "hint"]).score == 85 and Str.contains(run_cmds(["challenge", "hint"]).message, "pick 1")
expect run_cmds(["challenge", "hint", "hint"]).score == 85
expect run_cmds(["challenge", "hint", "pick 1"]).phase == 2 and run_cmds(["challenge", "hint", "pick 1"]).score == 250
# Undoing a trap pick costs the 15-point info fee, then undoing the
# challenge itself is free.
expect run_cmds(["challenge", "pick 2", "undo"]).score == 85 and run_cmds(["challenge", "pick 2", "undo"]).moves == 3 and run_cmds(["challenge", "pick 2", "undo"]).phase == 1
expect run_cmds(["challenge", "pick 2", "undo", "undo"]).level == 0 and run_cmds(["challenge", "pick 2", "undo", "undo"]).score == 0
expect restore(snapshot(run_cmds(["challenge", "pick 2", "undo"]))) == run_cmds(["challenge", "pick 2", "undo"])
# Illegal moves explain themselves and cost nothing.
expect !run_cmds(["pick 1"]).ok and !run_cmds(["hint"]).ok and !run_cmds(["next"]).ok and !run_cmds(["undo"]).ok
expect !run_cmds(["challenge", "pick 9"]).ok and run_cmds(["challenge", "pick 9"]).moves == 3 and run_cmds(["challenge", "pick 9"]).score == 100
expect !run_cmds(["challenge", "next"]).ok and run_cmds(["challenge", "next"]).phase == 1
expect !run_cmds(["challenge", "pick 1", "pick 2"]).ok and run_cmds(["challenge", "pick 1", "pick 2"]).phase == 2
# Aliases and button-label case canonicalise to the same game.
expect run_cmds(["play", "choose 1", "continue"]).level == 2 and run_cmds(["play", "choose 1", "continue"]).score == 265
expect run_cmds(["Challenge", "Pick 1"]).phase == 2 and run_cmds(["challenge", "clue"]).score == 85
expect run_cmds(["challenge", "1"]).phase == 2 and run_cmds(["challenge", "a"]).phase == 2
# Level 4 is a keep-wins level: awards 165, then 195, then level 3's
# pick 2 saves about $13,162 against a $7,500 target for 245, and
# keeping on level 4 pays 80 + 150 + 20, reaching 955.
expect run_cmds(["challenge", "pick 1", "next", "pick 3", "next", "pick 2", "next", "keep"]).level == 4 and run_cmds(["challenge", "pick 1", "next", "pick 3", "next", "pick 2", "next", "keep"]).phase == 2 and run_cmds(["challenge", "pick 1", "next", "pick 3", "next", "pick 2", "next", "keep"]).score == 955
# Game snapshots are versioned history and restore exactly; legacy
# calculator snapshots still restore and re-snapshot identically.
expect snapshot(run_cmds(["challenge", "pick 1"])) == "v2;challenge;pick 1"
expect restore(snapshot(run_cmds(["challenge", "pick 1"]))) == run_cmds(["challenge", "pick 1"])
expect restore(snapshot(run_cmds(["challenge", "pick 2", "pick 3", "pick 4"]))) == run_cmds(["challenge", "pick 2", "pick 3", "pick 4"])
expect snapshot(restore("refi 300000 7 6 6000 25 30")) == "refi 300000 7 6 6000 25 30"
expect lines(restore("refi 300000 7 6 6000")) == lines(example(init(0)))
# The calculator still works mid-game without disturbing the score.
expect lines(run_cmds(["challenge", "refi 300000 7 6 6000"])) == lines(example(init(0)))
expect run_cmds(["challenge", "refi 300000 7 6 6000"]).score == 100 and run_cmds(["challenge", "refi 300000 7 6 6000"]).level == 1

# Second-pass fixes: info cannot be undone/reset for free, grades,
# retry halving, honest floors, tappable picks, snapshot hygiene.
expect run_cmds(["challenge", "hint", "undo"]).score == 85 and run_cmds(["challenge", "hint", "undo", "pick 1"]).score == 250
expect run_cmds(["challenge", "pick 2", "Reset"]).level == 1 and run_cmds(["challenge", "pick 2", "Reset"]).score == 85 and run_cmds(["challenge", "pick 2", "Reset"]).moves == 3 and run_cmds(["challenge", "pick 2", "reset", "pick 1"]).score == 250
expect run_cmds(["challenge", "pick 1", "reset"]).score == 85 and run_cmds(["challenge", "pick 1", "reset", "pick 1"]).score == 250
expect restore(snapshot(run_cmds(["challenge", "pick 2", "reset"]))) == run_cmds(["challenge", "pick 2", "reset"])
expect run_cmds(["challenge", "pick 2", "reset", "undo"]).score == 75 and run_cmds(["challenge", "pick 2", "reset", "undo"]).moves == 2
expect run_cmds(["reset"]).level == 0 and run_cmds(["reset"]).ok and lines(run_cmds(["example", "reset"])) == []
expect Str.contains(view(run_cmds(["challenge", "pick 1"])), "Grade S (flawless)")
expect Str.contains(view(run_cmds(["challenge", "hint", "pick 1"])), "Grade B")
expect run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next", "pick 1"]).score == 107 and Str.contains(view(run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next", "pick 1"])), "halved on retry")
expect Str.contains(view(run_cmds(["challenge", "pick 2", "pick 3", "pick 4"])), "Grade F")
expect !run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next", "pick 2", "hint"]).ok and run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next", "pick 2"]).score == 0
expect Str.contains(run_cmds(["challenge", "pick 2", "pick 3", "pick 4", "next", "pick 2"]).message, "-25 points")
expect run_cmds(["Challenge", "Pick 1"]).phase == 2 and run_cmds(["challenge", "Keep"]).phase == 1 and run_cmds(["challenge", "pick a"]).phase == 2 and run_cmds(["challenge", "d"]).moves == 2
expect snapshot(run_cmds(["challenge", "pick 9"])) == "v2;challenge"
expect run_cmds(["challenge", "pick 2", "pick 9", "undo"]).score == 85 and run_cmds(["challenge", "pick 2", "pick 9", "undo"]).moves == 3
expect !run_cmds([";challenge"]).ok and snapshot(run_cmds([";challenge"])) == "" and restore(snapshot(run_cmds([";challenge"]))).level == 0
expect Str.contains(view(run_cmds(["challenge", "pick 2"])), "2 moves left") and Str.contains(view(run_cmds(["challenge", "pick 2"])), "DANGER: one trap")
expect run_cmds(["help"]).ok and Str.contains(run_cmds(["help"]).message, "challenge")
