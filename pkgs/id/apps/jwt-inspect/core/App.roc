import kit.Commands
import kit.Panel
import encoding.Base64
import json.JsonText
import graph.Graph
import lib.Line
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

Preset : { name : Str, command : Str }

## `token` is the last token that decoded, `now` the moment that expiry is
## checked against, in Unix seconds, and `lines` the decoded view of both.
Model : {
    token : Str,
    now : [Unset, At(U64)],
    leeway : U64,
    lines : List(Str),
    warnings : List(Str),
    message : Str,
    ok : Bool,
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
    ch_on : Bool,
    ch_round : U64,
    ch_score : U64,
    ch_streak : U64,
    ch_tries : U64,
    ch_done : Bool,
    ch_over : Bool,
    ch_won : Bool,
    ch_hint : Bool,
    seed : U64,
    ch_seed : U64,
    ch_level : U64,
    ch_debt : U64,
    ch_wins : U64,
    ch_losses : U64,
    ch_quits : U64,
    ch_relief : Bool,
    setup_leeway : U64,
}

title = "JWT Structure Inspector"
app_id = "jwt-inspect"
help = "Commands are case-insensitive; bracketed labels work as typed. Enter decode and a JWT to see its header and payload as JSON and what each claim means. Enter now, leeway <0..3600>, lint, audit, diff <jwtA> <jwtB>, save <name>, load <name>, presets, unsave <name>, history, pin or unpin. Signatures are never verified. Arcade: challenge (alias play) starts a 5-round game at your level (level 1: finish all 5 rounds with 400+ points to win; winning raises the goal and cuts tries next game, losing eases the next game a level (floor 1) with an extra round-1 try; grades run S/A/B/C/D/F); answer <text> (alias a), hint (+25 pts hint debt, deducted from awards, once per round, refused at 100 owed), next, quit (abandon, recorded) or lab to exit. Lab commands are locked during a game; reset preserves presets, pin, leeway, level and record. Invalid input is an ERROR and changes nothing."

limit : U64
limit = 8192

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

## Button labels are verbatim commands: the deck sends the label as-is,
## and the text box / Quake terminal accepts the same commands. The row
## is state-aware: only actions available right now are declared.
buttons : Model -> Str
buttons = |model| {
    if !model.ch_on {
        "[example] [challenge] [help] [reset]"
    } else if model.ch_over {
        "[challenge] [next] [lab] [help] [reset]"
    } else if model.ch_done {
        "[next] [quit] [help] [reset]"
    } else if model.ch_hint or model.ch_debt < 100 {
        "[hint] [quit] [help] [reset]"
    } else {
        "[quit] [help] [reset]"
    }
}

hud : Model -> Str
hud = |model| {
    goal = goal_for(model.ch_level)
    if model.ch_on {
        base = "\nGOAL: finish 5 rounds with ${goal.to_str()}+ pts (level ${model.ch_level.to_str()}) | Round ${model.ch_round.to_str()}/5 | SCORE: ${model.ch_score.to_str()} | GRADE: ${grade_of(model.ch_score, goal)} | Streak: ${model.ch_streak.to_str()} | Tries left: ${model.ch_tries.to_str()} | Hint debt: ${model.ch_debt.to_str()}"
        rounds_left = if model.ch_round >= 5 { if model.ch_done { 0 } else { 1 } } else { 5 - model.ch_round + (if model.ch_done { 0 } else { 1 }) }
        danger = if model.ch_over {
            "none - game over, grade banked"
        } else if !model.ch_done and model.ch_tries == 1 {
            "last attempt - one wrong answer ends this round!"
        } else if model.ch_score + rounds_left * 140 < goal {
            "the goal is out of reach - play for grade and record!"
        } else {
            "none"
        }
        "${base}\nDANGER: ${danger}"
    } else {
        "\nGOAL: enter challenge - finish 5 rounds with ${goal.to_str()}+ pts (level ${model.ch_level.to_str()}) | SCORE: 0 | GRADE: - | Record: ${model.ch_wins.to_str()} wins, ${model.ch_losses.to_str()} losses, ${model.ch_quits.to_str()} quits | Hint debt: ${model.ch_debt.to_str()}\nDANGER: signatures are never verified - a decoded token is a claim, not a fact"
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.text(panel(model))}${hud(model)}\nButtons: ${buttons(model)}"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}${hud(model)}\nButtons: ${buttons(model)}"

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |seed| {
    token: "",
    now: Unset,
    leeway: 0,
    lines: [],
    warnings: [],
    message: help,
    ok: Bool.True,
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
    ch_on: Bool.False,
    ch_round: 0,
    ch_score: 0,
    ch_streak: 0,
    ch_tries: 0,
    ch_done: Bool.False,
    ch_over: Bool.False,
    ch_won: Bool.False,
    ch_hint: Bool.False,
    seed: seed % 1000000,
    ch_seed: 0,
    ch_level: 1,
    ch_debt: 0,
    ch_wins: 0,
    ch_losses: 0,
    ch_quits: 0,
    ch_relief: Bool.False,
    setup_leeway: 0,
}

has_ws : Model -> Bool
has_ws = |model| model.leeway > 0 or !List.is_empty(model.presets) or model.pinned or model.ws_rev > 0 or !List.is_empty(model.ws_history) or model.ch_on or model.seed > 0 or model.ch_level > 1 or model.ch_debt > 0 or model.ch_wins > 0 or model.ch_losses > 0 or model.ch_quits > 0 or model.ch_relief

push_history : List(Str), Str -> List(Str)
push_history = |hist, entry| {
    if entry == "" {
        hist
    } else {
        appended = List.append(hist, entry)
        len = List.len(appended)
        if len > max_history { List.drop_first(appended, len - max_history) } else { appended }
    }
}

bump_ws : Model, Str -> Model
bump_ws = |model, cmd| {
    ..model,
    ws_rev: model.ws_rev + 1,
    ws_history: push_history(model.ws_history, cmd),
}

## Every rejection is a loud ERROR: ok off, message prefixed, and no
## state change beyond the error message itself (no ws_rev/history
## bump, no score/tries/debt/level/record movement).
notice : Model, Str -> Model
notice = |model, message| Commands.fail(model, "ERROR: ${message}")

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= 40 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
}

## The fixture token: HS256, sub 1234567890, issued 2018-01-18, expiring
## at the start of 2030.
sample = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyLCJleHAiOjE4OTM0NTYwMDB9.oK1nM9o8WfLxfojNxqW5jOgIUWW6XjhdXDzHgq7TyaA"

## ---- Arcade challenge mode -------------------------------------------------
## Five built-in tokens at a fixed now (2026-12-15), rotated by seed so
## round order varies by seed and by game. Finish all five rounds at or
## over the level goal to win (400/475/525 for levels 1/2/3; no early
## exit at the goal). Tries shrink by round and level (level 1:
## 3/3/2/2/1); 100/60/30 for a correct answer on try 1/2/3, plus a
## streak bonus of 20 per consecutive correct round before this one
## (capped at 40); any wrong answer resets the streak. A hint adds
## 25 pts of hint debt, once per round, deducted from later awards, so
## it is never free at score 0 or on a failed round; unpaid debt
## carries across rounds and games, capped at 100 owed. Winning
## escalates the next game a level; losing eases a level (floor 1)
## plus an extra round-1 try, quitting keeps the level (no relief).
## Only the header/payload JSON is shown, never the Claims verdict
## lines or lint warnings, which would spell out the answers; lab
## commands are locked while a game is on so now/leeway/decode cannot
## move the goalposts. Canonical challenge commands ("challenge",
## "answer <normalised>", "hint", "next", "quit", "lab") are recorded
## in the workspace history tape via bump_ws, and the ch_*/seed fields
## ride in the JSON snapshot, so a game survives snapshot/restore.

challenge_now : U64
challenge_now = 1797292800

## Winning escalates: the next game raises the goal and cuts tries
## (level caps at 3); losing eases, quitting keeps the level.
goal_for : U64 -> U64
goal_for = |level| match level {
    1 => 400
    2 => 475
    _ => 525
}

## Escalation: later rounds allow fewer attempts; round 5 is sudden death.
tries_for_round : U64, U64 -> U64
tries_for_round = |level, rnd| {
    if level >= 3 {
        if rnd == 1 { 2 } else { 1 }
    } else if level == 2 {
        if rnd <= 3 { 2 } else { 1 }
    } else if rnd <= 2 {
        3
    } else if rnd <= 4 {
        2
    } else {
        1
    }
}

## Tries a round starts with, including the extra round-1 try a loss
## grants the next game (relief; quitting that game consumes it).
allowance_for : Model -> U64
allowance_for = |model| tries_for_round(model.ch_level, model.ch_round) + (if model.ch_relief and model.ch_round == 1 { 1 } else { 0 })

## Highest score reachable before a round starts (perfect play so far);
## used to reject crafted snapshots claiming an impossible score.
score_cap_before : U64 -> U64
score_cap_before = |rnd| match rnd {
    1 => 0
    2 => 100
    3 => 220
    4 => 360
    _ => 500
}

ChallengeSpec : { token : Str, question : Str, clue : Str, reveal : Str, answers : List(Str) }

challenge_spec : U64 -> ChallengeSpec
challenge_spec = |rnd| match rnd {
    1 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJhbGljZSIsImlhdCI6MTY5MDAwMDAwMCwiZXhwIjoxNzAwMDAwMDAwfQ.Y2hhbGxlbmdlLXNpZ25hdHVyZQ",
        question: "At now=1797292800 (2026-12-15), expired or valid?",
        clue: "Compare the expiry claim with now.",
        reveal: "expired (exp 1700000000 is before now)",
        answers: ["expired", "it is expired", "token expired", "has expired"],
    }
    2 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJib2IiLCJuYmYiOjE4OTM0NTYwMDAsImV4cCI6MTkyNDk5MjAwMH0.Y2hhbGxlbmdlLXNpZ25hdHVyZQ",
        question: "At now=1797292800, valid or not yet valid?",
        clue: "Compare the not-before claim with now.",
        reveal: "not yet valid (nbf 1893456000 is after now)",
        answers: ["not yet valid", "not valid yet", "not valid", "nbf in future"],
    }
    3 => {
        token: "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJtYWxsb3J5Iiwicm9sZSI6ImFkbWluIiwiZXhwIjoxODkzNDU2MDAwfQ.",
        question: "Which alg value makes this token dangerous?",
        clue: "Inspect the header algorithm value and the signature part.",
        reveal: "alg none (unsigned, anyone could forge it)",
        answers: ["none", "alg none", "alg is none", "unsigned"],
    }
    4 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJjYXJvbCIsImlhdCI6MTc5MDAwMDAwMH0.Y2hhbGxlbmdlLXNpZ25hdHVyZQ",
        question: "Which expiry claim is missing from the payload?",
        clue: "Compare the payload claims with the registered time claims.",
        reveal: "exp is missing, so it never expires",
        answers: ["exp", "expiry", "expiration", "exp claim", "expiry claim"],
    }
    5 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJkYXZlIiwicm9sZSI6ImFkbWluIiwiZXhwIjoxODkzNDU2MDAwfQ.Y2hhbGxlbmdlLXNpZ25hdHVyZQ",
        question: "What is the sub (subject) claim value?",
        clue: "Find the subject claim in the payload.",
        reveal: "sub is dave",
        answers: ["dave", "sub dave", "subject dave"],
    }
    6 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJlcmluIiwiaWF0IjoxNzAwMDAwMDAwLCJleHAiOjE4OTM0NTYwMDB9.c2ln",
        question: "At now=1797292800 (2026-12-15), expired or valid?",
        clue: "Compare the expiry claim with now.",
        reveal: "valid (exp 1893456000 is after now)",
        answers: ["valid", "not expired", "still valid", "unexpired"],
    }
    7 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJlcmluIiwibmJmIjoxNzAwMDAwMDAwLCJleHAiOjE4OTM0NTYwMDB9.c2ln",
        question: "At now=1797292800, valid or not yet valid?",
        clue: "Compare the not-before claim with now.",
        reveal: "valid (nbf 1700000000 is before now)",
        answers: ["valid", "already valid", "valid already"],
    }
    8 => {
        token: "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJlcmluIiwiZXhwIjoxODkzNDU2MDAwfQ.c2ln",
        question: "Which alg value does this token use?",
        clue: "Inspect the header algorithm value.",
        reveal: "alg RS256",
        answers: ["rs256", "alg rs256", "alg is rs256"],
    }
    9 => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJleHAiOjE4OTM0NTYwMDAsImlhdCI6MTcwMDAwMDAwMH0.c2ln",
        question: "Which subject claim is missing from the payload?",
        clue: "Compare the payload claims with the registered identity claims.",
        reveal: "sub is missing, so it names no subject",
        answers: ["sub", "subject", "sub claim", "subject claim"],
    }
    _ => {
        token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJjYXJvbCIsImV4cCI6MTg5MzQ1NjAwMH0.c2ln",
        question: "What is the sub (subject) claim value?",
        clue: "Find the subject claim in the payload.",
        reveal: "sub is carol",
        answers: ["carol", "sub carol", "subject carol"],
    }
}

## The seed rotates which built-in token each round position gets and
## picks one of two question sets (variant (seed / 5) % 2), so rounds
## and answers vary by seed and by game (wins/losses/quits shift the
## next game's seed); variant 0 (seeds 0-4) is the legacy set, and
## seed 0 keeps the original order.
spec_for : U64, U64 -> ChallengeSpec
spec_for = |seed, rnd| if rnd == 0 { challenge_spec(1) } else { challenge_spec((rnd - 1 + seed % 5) % 5 + (seed / 5) % 2 * 5 + 1) }

grade_of : U64, U64 -> Str
grade_of = |score, goal| if score >= goal + 100 { "S" } else if score >= goal + 50 { "A" } else if score >= goal { "B" } else if score * 4 >= goal * 3 { "C" } else if score * 2 >= goal { "D" } else { "F" }

end_lines : Bool, U64, U64 -> List(Str)
end_lines = |won, score, level| {
    goal = goal_for(level)
    banner = if won { "*** WIN! Goal of ${goal.to_str()} reached ***" } else { "*** GAME OVER - goal of ${goal.to_str()} not reached ***" }
    follow = if won and level < 3 { "Enter next for the harder level ${(level + 1).to_str()} game, or lab to exit." } else if won { "Enter next to defend level 3, or lab to exit." } else if level > 1 { "Enter next for the easier level ${(level - 1).to_str()} game with an extra round-1 try, or lab to exit." } else { "Enter next to retry level 1 with an extra round-1 try, or lab to exit." }
    [banner, "Final score: ${score.to_str()} pts - Grade: ${grade_of(score, goal)}", follow]
}

token_chunks : List(U8) -> List(Str)
token_chunks = |bytes| {
    if List.len(bytes) <= 64 {
        [Str.from_utf8_lossy(bytes)]
    } else {
        List.prepend(token_chunks(List.drop_first(bytes, 64)), Str.from_utf8_lossy(List.take_first(bytes, 64)))
    }
}

present_round : Model, U64, U64, U64, U64, Bool -> Model
present_round = |model, rnd, score, streak, tries, hint_used| {
    spec = spec_for(model.ch_seed, rnd)
    goal = goal_for(model.ch_level)
    decoded = match decode_parts(spec.token) {
        Ok(parts) => {
            lines: List.concat(List.prepend(parts.header.lines, "Header"), List.prepend(parts.payload.lines, "Payload")),
            warnings: [],
        }
        Err(_) => { lines: [], warnings: [] }
    }
    header = [
        "CHALLENGE MODE (level ${model.ch_level.to_str()}): finish 5 rounds with ${goal.to_str()}+ pts to win!",
        "Round ${rnd.to_str()}/5: ${spec.question}",
        "Answer with: answer <text> (${tries.to_str()} ${if tries == 1 { "try" } else { "tries" }}; hint adds 25 pts hint debt, deducted from awards)",
        "JWT:",
    ]
    {
        ..model,
        token: spec.token,
        now: At(challenge_now),
        leeway: 0,
        lines: List.concat(List.concat(header, token_chunks(Str.to_utf8(spec.token))), decoded.lines),
        warnings: decoded.warnings,
        ok: Bool.True,
        message: "Round ${rnd.to_str()}/5: ${spec.question} Score ${score.to_str()}/${goal.to_str()}, tries left ${tries.to_str()}, hint debt ${model.ch_debt.to_str()}.",
        ch_on: Bool.True,
        ch_round: rnd,
        ch_score: score,
        ch_streak: streak,
        ch_tries: tries,
        ch_done: Bool.False,
        ch_over: Bool.False,
        ch_won: Bool.False,
        ch_hint: hint_used,
        ch_relief: model.ch_relief and rnd == 1,
    }
}

## Start a fresh game at the model's level. The game seed derives from
## the host seed plus the recorded game count, so replays rotate rounds.
start_game : Model -> Model
start_game = |model| {
    seeded = { ..model, setup_leeway: if model.ch_on { model.setup_leeway } else { model.leeway }, ch_seed: (model.seed + model.ch_wins + model.ch_losses + model.ch_quits + (model.ch_level - 1) * 7) % 1000000 }
    bump_ws(present_round(seeded, 1, 0, 0, tries_for_round(seeded.ch_level, 1) + (if seeded.ch_relief { 1 } else { 0 }), Bool.False), "challenge")
}

## Level for the game after a finished one: up after a win; a loss
## eases a level (floor 1) and grants an extra round-1 try (relief).
## Quitting a live game never eases - it keeps the level, no relief.
adjusted : Model -> Model
adjusted = |model| if model.ch_won { { ..model, ch_level: if model.ch_level < 3 { model.ch_level + 1 } else { 3 }, ch_relief: Bool.False } } else if model.ch_over { { ..model, ch_level: if model.ch_level > 1 { model.ch_level - 1 } else { 1 }, ch_relief: Bool.True } } else { model }

run_challenge : Model, List(Str) -> Model
run_challenge = |model, words| {
    if List.len(words) == 2 and lower_ascii(Commands.arg(words, 1)) == "off" {
        run_exit(model, Bool.False)
    } else if List.len(words) != 1 {
        notice(model, "Enter challenge on its own, or challenge off to exit.")
    } else if model.ch_on and !model.ch_over and !model.ch_done {
        notice(model, "Round ${model.ch_round.to_str()} is live (tries left ${model.ch_tries.to_str()}): answer <text>, hint, or quit to abandon.")
    } else if model.ch_on and !model.ch_over and model.ch_done {
        bump_ws(present_round(model, model.ch_round + 1, model.ch_score, model.ch_streak, tries_for_round(model.ch_level, model.ch_round + 1), Bool.False), "next")
    } else if model.ch_on and model.ch_over {
        start_game(adjusted(model))
    } else {
        start_game(model)
    }
}

run_next : Model, List(Str) -> Model
run_next = |model, words| {
    if List.len(words) != 1 {
        notice(model, "Enter next on its own.")
    } else if !model.ch_on {
        notice(model, "No challenge running. Enter challenge to start round 1.")
    } else if model.ch_over {
        start_game(adjusted(model))
    } else if !model.ch_done {
        notice(model, "Round ${model.ch_round.to_str()} is live: answer <text> or hint first (tries left ${model.ch_tries.to_str()}).")
    } else {
        bump_ws(present_round(model, model.ch_round + 1, model.ch_score, model.ch_streak, tries_for_round(model.ch_level, model.ch_round + 1), Bool.False), "next")
    }
}

## Clear the per-game fields; level, hint debt and record persist.
cleared : Model -> Model
cleared = |model| { ..model, ch_on: Bool.False, ch_round: 0, ch_score: 0, ch_streak: 0, ch_tries: 0, ch_done: Bool.False, ch_over: Bool.False, ch_won: Bool.False, ch_hint: Bool.False }

## lab / challenge off / quit. Leaving a live game abandons it: the quit
## is recorded, the level is unchanged and hint debt carries over.
## Leaving a finished game banks the win's escalation. A finished game
## mints nothing here: wins/losses were recorded when it ended.
run_exit : Model, Bool -> Model
run_exit = |model, via_quit| {
    if !model.ch_on {
        notice(model, if via_quit { "No challenge to quit. Enter challenge to play." } else { "Already in the lab. Enter challenge to play, or decode <jwt>." })
    } else if !model.ch_over {
        quits = model.ch_quits + 1
        goal = goal_for(model.ch_level)
        bump_ws({ ..cleared(model), leeway: model.setup_leeway, ch_quits: quits, ch_relief: Bool.False, lines: ["Challenge abandoned at round ${model.ch_round.to_str()}/5, score ${model.ch_score.to_str()}/${goal.to_str()} - recorded as quit #${quits.to_str()}.", "Hint debt ${model.ch_debt.to_str()} pts carries into the next game; level ${model.ch_level.to_str()} unchanged.", "Lab mode: decode <jwt>, now <date>, lint, diff <a> <b>."], warnings: [], ok: Bool.True, message: "Abandoned and recorded as quit #${quits.to_str()}. Back in the lab: decode a token or enter challenge to retry level ${model.ch_level.to_str()}." }, "quit")
    } else {
        next_model = { ..cleared(adjusted(model)), leeway: model.setup_leeway }
        bump_ws({ ..next_model, lines: ["Lab mode: decode <jwt>, now <date>, lint, diff <a> <b>."], warnings: [], ok: Bool.True, message: "Challenge closed. Next game is level ${next_model.ch_level.to_str()} (goal ${goal_for(next_model.ch_level).to_str()}). Back in the lab." }, "lab")
    }
}

## Reset preserves setup (presets, pin, leeway, seed, level, hint debt,
## record) and clears only the token/view; resetting a live game
## abandons it and records the quit, so reset is not a free escape.
run_reset : Model -> Model
run_reset = |model| {
    abandoned = model.ch_on and !model.ch_over
    quits = if abandoned { model.ch_quits + 1 } else { model.ch_quits }
    base = { ..init(model.seed), leeway: if model.ch_on { model.setup_leeway } else { model.leeway }, setup_leeway: if model.ch_on { model.setup_leeway } else { model.leeway }, presets: model.presets, pinned: model.pinned, ws_rev: model.ws_rev, ws_history: model.ws_history, ch_seed: model.ch_seed, ch_level: if model.ch_on and model.ch_over and model.ch_won and model.ch_level < 3 { model.ch_level + 1 } else if model.ch_on and model.ch_over and !model.ch_won and model.ch_level > 1 { model.ch_level - 1 } else { model.ch_level }, ch_relief: if model.ch_on and model.ch_over { !model.ch_won } else if model.ch_on { Bool.False } else { model.ch_relief }, ch_debt: model.ch_debt, ch_wins: model.ch_wins, ch_losses: model.ch_losses, ch_quits: quits, ok: Bool.True, message: if abandoned { "Reset: challenge abandoned and recorded as quit #${quits.to_str()}; presets, pin, leeway, level and record preserved." } else { "Reset: token cleared; presets, pin, leeway, level and record preserved." } }
    if has_ws(model) or model.token != "" {
        bump_ws(base, "reset")
    } else {
        base
    }
}

normalize_answer : Str -> Str
normalize_answer = |text| {
    folded = List.fold(Str.to_utf8(text), [], |acc, b| {
        c = if b >= 65 and b <= 90 { b + 32 } else if b == 45 or b == 95 { 32 } else { b }
        if (c >= 97 and c <= 122) or (c >= 48 and c <= 57) {
            List.append(acc, c)
        } else if c == 32 and !List.is_empty(acc) and List.last(acc) != Ok(32) {
            List.append(acc, c)
        } else {
            acc
        }
    })
    Str.trim(Str.from_utf8_lossy(folded))
}

run_answer : Model, List(Str) -> Model
run_answer = |model, words| {
    given = normalize_answer(Str.join_with(List.drop_first(words, 1), " "))
    canon = "answer ${Str.from_utf8_lossy(List.take_first(Str.to_utf8(given), 40))}"
    spec = spec_for(model.ch_seed, model.ch_round)
    goal = goal_for(model.ch_level)
    if !model.ch_on {
        notice(model, "No challenge running. Enter challenge to start round 1.")
    } else if model.ch_over {
        notice(model, "The game is over. Enter next or challenge to play again, or lab to exit.")
    } else if model.ch_done {
        notice(model, "Round ${model.ch_round.to_str()} is finished and mints nothing more. Enter next to continue.")
    } else if given == "" {
        notice(model, "Use answer <text>.")
    } else if List.contains(spec.answers, given) {
        attempt = if allowance_for(model) >= model.ch_tries { allowance_for(model) - model.ch_tries + 1 } else { 1 }
        base_pts = if attempt == 1 { 100 } else if attempt == 2 { 60 } else { 30 }
        bonus = if model.ch_streak * 20 > 40 { 40 } else { model.ch_streak * 20 }
        total = model.ch_score + base_pts + bonus
        debt_paid = if model.ch_debt > total { total } else { model.ch_debt }
        debt2 = model.ch_debt - debt_paid
        score2 = total - debt_paid
        gained_str = if score2 >= model.ch_score { "+${(score2 - model.ch_score).to_str()}" } else { "-${(model.ch_score - score2).to_str()}" }
        over = model.ch_round >= 5
        won = over and score2 >= goal
        tail = if over {
            end_lines(won, score2, model.ch_level)
        } else if score2 >= goal {
            ["Goal reached! Finish the remaining rounds to bank the win and chase a grade.", "Enter next for round ${(model.ch_round + 1).to_str()}."]
        } else {
            ["Enter next for round ${(model.ch_round + 1).to_str()}."]
        }
        result = List.concat(["Correct! Answer: ${spec.reveal}.", "${gained_str} pts (${base_pts.to_str()} + streak bonus ${bonus.to_str()} - hint debt ${debt_paid.to_str()}). Score ${score2.to_str()}/${goal.to_str()}. Hint debt left ${debt2.to_str()}."], tail)
        suffix = if over and won { " WIN! Grade ${grade_of(score2, goal)}." } else if over { " GAME OVER. Grade ${grade_of(score2, goal)}." } else { " Enter next." }
        bump_ws({ ..model, lines: List.concat(model.lines, result), ok: Bool.True, message: "Correct! ${gained_str} pts. Score ${score2.to_str()}/${goal.to_str()}.${suffix}", ch_score: score2, ch_streak: model.ch_streak + 1, ch_done: Bool.True, ch_over: over, ch_won: won, ch_debt: debt2, ch_wins: model.ch_wins + (if won { 1 } else { 0 }), ch_losses: model.ch_losses + (if over and !won { 1 } else { 0 }) }, canon)
    } else {
        tries2 = if model.ch_tries > 0 { model.ch_tries - 1 } else { 0 }
        failed = tries2 == 0
        over = failed and model.ch_round >= 5
        won = over and model.ch_score >= goal
        debt_note = if model.ch_debt > 0 { " Hint debt ${model.ch_debt.to_str()} pts still owed." } else { "" }
        head = if failed {
            ["Wrong answer - no tries left. Answer: ${spec.reveal}.", "Score ${model.ch_score.to_str()}/${goal.to_str()}. Streak reset.${debt_note}"]
        } else if tries2 == 1 {
            ["Wrong answer. Tries left: 1.", "DANGER: last attempt - one wrong answer ends this round!"]
        } else {
            ["Wrong answer. Tries left: ${tries2.to_str()}."]
        }
        tail = if over { end_lines(won, model.ch_score, model.ch_level) } else if failed { ["Enter next for round ${(model.ch_round + 1).to_str()}."] } else { [] }
        msg = if over and won {
            "Wrong, but the goal was already banked. WIN! Final score ${model.ch_score.to_str()}/${goal.to_str()}. Grade ${grade_of(model.ch_score, goal)}."
        } else if over {
            "Wrong. GAME OVER. Final score ${model.ch_score.to_str()}/${goal.to_str()}. Grade ${grade_of(model.ch_score, goal)}."
        } else if failed {
            "Wrong - round failed. Answer: ${spec.reveal}. Enter next."
        } else if tries2 == 1 {
            "Wrong. DANGER: last attempt!"
        } else {
            "Wrong answer. Tries left: ${tries2.to_str()}."
        }
        bump_ws({ ..model, lines: List.concat(model.lines, List.concat(head, tail)), ok: Bool.False, message: msg, ch_tries: tries2, ch_streak: 0, ch_done: failed, ch_over: over, ch_won: won, ch_wins: model.ch_wins + (if won { 1 } else { 0 }), ch_losses: model.ch_losses + (if over and !won { 1 } else { 0 }) }, canon)
    }
}

## Hint: once per round, +25 pts of hint debt (never free, even at
## score 0 or on a round that then fails; unpaid debt carries across
## rounds and games until awards pay it down). Refused at the debt cap.
run_hint : Model, List(Str) -> Model
run_hint = |model, words| {
    spec = spec_for(model.ch_seed, model.ch_round)
    if List.len(words) != 1 {
        notice(model, "Enter hint on its own.")
    } else if !model.ch_on {
        notice(model, "No challenge running. Enter challenge to start round 1.")
    } else if model.ch_over or model.ch_done {
        notice(model, "No live round to hint. Enter next, challenge, or lab.")
    } else if model.ch_hint {
        { ..model, ok: Bool.True, message: "Hint already used this round (no extra cost): ${spec.clue}" }
    } else if model.ch_debt >= 100 {
        notice(model, "Hint debt cap reached (${model.ch_debt.to_str()} pts owed). Earn points to pay it down before another hint.")
    } else {
        debt = model.ch_debt + 25
        bump_ws({ ..model, lines: List.append(model.lines, "Hint (+25 pts hint debt, now ${debt.to_str()}; deducted from awards): ${spec.clue}"), ok: Bool.True, message: "Hint (+25 pts hint debt, now ${debt.to_str()}): ${spec.clue}", ch_hint: Bool.True, ch_debt: debt }, "hint")
    }
}

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper_ascii : Str -> Str
upper_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

## Canonical command word: case-insensitive, [bracketed] labels typed
## verbatim work, and aliases fold to the declared token. Arguments are
## never folded here (tokens and preset names are case-sensitive).
canon_cmd : Str -> Str
canon_cmd = |word| {
    bare = lower_ascii(Str.replace_each(Str.replace_each(word, "[", ""), "]", ""))
    match bare {
        "play" | "start" | "game" => "challenge"
        "a" | "guess" => "answer"
        "h" => "hint"
        "continue" | "advance" => "next"
        "abandon" | "giveup" | "give-up" | "exit" | "stop" => "quit"
        "restart" => "reset"
        "?" => "help"
        _ => bare
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => notice(model, "Use at most 8192 bytes. Enter help for an example.")
    Multiline => notice(model, "Paste the token on one line.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => run_reset(model)
    Example => if model.ch_on { notice(model, "Lab is locked during a challenge: answer <text>, hint, next, quit, or reset.") } else { show({ ..model, now: At(1797292800), token: sample }, model, Bool.False, "", "") }
    Submit(words) => apply(model, words)
}

Action : [
    Ready(Model),
    Refresh({ next : Model, force_ws : Bool, ws_cmd : Str, msg_prefix : Str }),
]

apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = if List.is_empty(raw_words) { raw_words } else { List.prepend(List.drop_first(raw_words, 1), canon_cmd(Commands.arg(raw_words, 0))) }
    if List.is_empty(words) {
        notice(model, "Enter a command, like challenge or decode <jwt>. Enter help for the list.")
    } else if model.ch_on and !List.contains(["challenge", "next", "answer", "hint", "lab", "quit", "help", "reset", "example"], Commands.arg(words, 0)) {
        notice(model, "Lab is locked during a challenge: answer <text>, hint, next, quit, or reset.")
    } else {
    action : Action
    action = match Commands.arg(words, 0) {
        "decode" => {
            token = if lower_ascii(Commands.arg(words, 1)) == "bearer" { Commands.arg(words, 2) } else { Commands.arg(words, 1) }
            extra = if lower_ascii(Commands.arg(words, 1)) == "bearer" { 3 } else { 2 }
            if token == "" {
                Ready(notice(model, "Enter decode and the token, like decode ${sample}."))
            } else if List.len(words) > extra {
                Ready(notice(model, "A JWT has no spaces: paste it as one word."))
            } else {
                Refresh({ next: { ..model, token }, force_ws: Bool.False, ws_cmd: "", msg_prefix: "" })
            }
        }
        "now" => match moment(upper_ascii(Commands.arg(words, 1))) {
            Ok(seconds) => if List.len(words) > 2 {
                Ready(notice(model, "Give now one date, like now 2026-12-15."))
            } else {
                Refresh({ next: { ..model, now: At(seconds) }, force_ws: Bool.False, ws_cmd: "", msg_prefix: "" })
            }
            Err(_) => Ready(notice(model, "Give now a date from 1970 to 9999 as 2026-12-15 or 2026-12-15T08:30:00Z, or Unix seconds like 1797292800."))
        }
        "leeway" => {
            if List.len(words) != 2 {
                Ready(notice(model, "Use leeway <seconds> from 0 to 3600."))
            } else {
                match number(Str.to_utf8(Commands.arg(words, 1))) {
                    Ok(secs) if secs <= 3600 => Refresh({ next: { ..model, leeway: secs }, force_ws: Bool.True, ws_cmd: "leeway ${secs.to_str()}", msg_prefix: "" })
                    _ => Ready(notice(model, "Give leeway as whole seconds from 0 to 3600."))
                }
            }
        }
        "lint" | "audit" => Ready(run_lint(model, words))
        "diff" => Ready(run_diff(model, words))
        "save" => {
            pname = Commands.arg(words, 1)
            if List.len(words) != 2 or !is_valid_name(pname) {
                Ready(notice(model, "Use save <name> with 1 to 40 letters, digits, -, _ or .."))
            } else if model.token == "" {
                Ready(notice(model, "Decode a token before saving a preset."))
            } else if !List.any(model.presets, |p| p.name == pname) and List.len(model.presets) >= max_presets {
                Ready(notice(model, "At most 16 presets can be saved. Use unsave <name> first."))
            } else {
                presets = if List.any(model.presets, |p| p.name == pname) {
                    List.map(model.presets, |p| if p.name == pname { { name: pname, command: model.token } } else { p })
                } else {
                    List.append(model.presets, { name: pname, command: model.token })
                }
                Ready(bump_ws({ ..model, presets, ok: Bool.True, message: "Saved JWT preset '${pname}'." }, "save ${pname}"))
            }
        }
        "load" => {
            pname = Commands.arg(words, 1)
            if List.len(words) != 2 {
                Ready(notice(model, "Use load <name> to load a saved JWT preset."))
            } else {
                match List.find_first(model.presets, |p| p.name == pname) {
                    Err(_) => Ready(notice(model, "No saved preset named '${pname}'."))
                    Ok(found) => Refresh({ next: { ..model, token: found.command }, force_ws: Bool.True, ws_cmd: "load ${pname}", msg_prefix: "Loaded preset '${pname}': " })
                }
            }
        }
        "presets" => {
            if List.len(words) != 1 {
                Ready(notice(model, "Enter presets on its own."))
            } else if List.is_empty(model.presets) {
                Ready({ ..model, lines: ["No saved presets."], ok: Bool.True, message: "No saved presets yet. Use save <name>." })
            } else {
                rows = List.map(model.presets, |p| "${p.name}: ${Str.from_utf8_lossy(List.take_first(Str.to_utf8(p.command), 32))}...")
                Ready({ ..model, lines: rows, ok: Bool.True, message: "Listing ${List.len(model.presets).to_str()} saved preset(s)." })
            }
        }
        "unsave" => {
            pname = Commands.arg(words, 1)
            if List.len(words) != 2 {
                Ready(notice(model, "Use unsave <name> to remove a preset."))
            } else if !List.any(model.presets, |p| p.name == pname) {
                Ready(notice(model, "No saved preset named '${pname}'."))
            } else {
                next_presets = List.keep_if(model.presets, |p| p.name != pname)
                Ready(bump_ws({ ..model, presets: next_presets, ok: Bool.True, message: "Removed preset '${pname}'." }, "unsave ${pname}"))
            }
        }
        "history" => {
            if List.len(words) != 1 {
                Ready(notice(model, "Enter history on its own."))
            } else {
                hist = effective_history(model)
                if List.is_empty(hist) {
                    Ready({ ..model, lines: ["No command history yet."], ok: Bool.True, message: "No commands recorded yet." })
                } else {
                    rows = List.map_with_index(hist, |entry, i| "${(i + 1).to_str()}. ${entry}")
                    Ready({ ..model, lines: rows, ok: Bool.True, message: "Showing ${List.len(hist).to_str()} history entries." })
                }
            }
        }
        "challenge" => Ready(run_challenge(model, words))
        "next" => Ready(run_next(model, words))
        "answer" => Ready(run_answer(model, words))
        "hint" => Ready(run_hint(model, words))
        "lab" => Ready(if List.len(words) == 1 { run_exit(model, Bool.False) } else { notice(model, "Enter lab on its own.") })
        "quit" => Ready(if List.len(words) == 1 { run_exit(model, Bool.True) } else { notice(model, "Enter quit on its own.") })
        "help" => Ready(if List.len(words) == 1 { { ..model, ok: Bool.True, message: help } } else { notice(model, "Enter help on its own.") })
        "reset" => Ready(if List.len(words) == 1 { run_reset(model) } else { notice(model, "Enter reset on its own.") })
        "example" => Ready(if List.len(words) != 1 { notice(model, "Enter example on its own.") } else if model.ch_on { notice(model, "Lab is locked during a challenge: answer <text>, hint, next, quit, or reset.") } else { show({ ..model, now: At(1797292800), token: sample }, model, Bool.False, "", "") })
        "pin" => Ready(if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.True, ok: Bool.True, message: "Workspace pinned for permanent backup." }, "pin") } else { notice(model, "Enter pin on its own.") })
        "unpin" => Ready(if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.False, ok: Bool.True, message: "Workspace unpinned (auto_saved)." }, "unpin") } else { notice(model, "Enter unpin on its own.") })
        _ => Ready(notice(model, "Unknown command '${Commands.arg(raw_words, 0)}'. Enter help for the command list."))
    }
    match action {
        Ready(m) => m
        Refresh(r) => show(r.next, model, r.force_ws, r.ws_cmd, r.msg_prefix)
    }
    }
}

## Decode `next.token` against `next.now` and `next.leeway`, or keep `before` and explain.
show : Model, Model, Bool, Str, Str -> Model
show = |next, before, force_ws, ws_cmd, msg_prefix| {
    if next.token == "" {
        msg = if force_ws { "Clock-skew leeway set to ${next.leeway.to_str()}s." } else { "Now is ${date_time(now_seconds(next.now))}. Enter decode and a token to check it." }
        base = { ..next, lines: [], warnings: [], ok: Bool.True, message: msg }
        if force_ws { bump_ws(base, ws_cmd) } else { base }
    } else {
        match inspect(next.token, next.now, next.leeway) {
            Ok(view_of) => {
                updated = { ..next, lines: view_of.lines, warnings: view_of.warnings, ok: Bool.True, message: "${msg_prefix}${view_of.message}" }
                if force_ws {
                    bump_ws(updated, ws_cmd)
                } else if has_ws(before) {
                    bump_ws(updated, "decode ${Str.from_utf8_lossy(List.take_first(Str.to_utf8(next.token), 24))}")
                } else {
                    updated
                }
            }
            Err(message) => notice(before, message)
        }
    }
}

now_seconds : [Unset, At(U64)] -> U64
now_seconds = |now| match now {
    At(seconds) => seconds
    Unset => 0
}

decode_parts_loop : List({ seg : Str, label : Str, idx : U64, start : U64 }), U64, List(Part) -> Try(List(Part), Str)
decode_parts_loop = |items, i, acc| match List.get(items, i) {
    Err(_) => Ok(acc)
    Ok(it) => match part(it.seg, it.label, it.idx, it.start) {
        Err(e) => Err(e)
        Ok(p) => decode_parts_loop(items, i + 1, List.append(acc, p))
    }
}

decode_parts : Str -> Try({ header : Part, payload : Part, sig_len : U64 }, Str)
decode_parts = |token| {
    parts = Str.split_on(token, ".")
    match parts {
        [head, body, signature] => {
            body_start = Str.count_utf8_bytes(head) + 2
            sig_start = body_start + Str.count_utf8_bytes(body) + 1
            specs = [
                { seg: head, label: "header", idx: 1, start: 1 },
                { seg: body, label: "payload", idx: 2, start: body_start },
            ]
            match decode_parts_loop(specs, 0, []) {
                Err(message) => Err(message)
                Ok([header, payload]) => match Base64.decode_url(signature) {
                    Err(problem) => Err(base64_problem("signature", 3, sig_start, signature, problem))
                    Ok(sig_bytes) => Ok({ header, payload, sig_len: List.len(sig_bytes) })
                }
                Ok(_) => Err("A JWT has three parts separated by dots, header.payload.signature.")
            }
        }
        _ => Err("A JWT has three parts separated by dots, header.payload.signature; this has ${List.len(parts).to_str()}.")
    }
}

inspect : Str, [Unset, At(U64)], U64 -> Try({ lines : List(Str), warnings : List(Str), message : Str }, Str)
inspect = |token, now, leeway| match decode_parts(token) {
    Err(e) => Err(e)
    Ok(p) => {
        d = describe(p.header, p.payload, p.sig_len, now, leeway)
        ws = audit_warnings(p.header, p.payload, p.sig_len, now, leeway)
        Ok({ lines: d.lines, warnings: ws, message: d.message })
    }
}

## Security audit checks (does not verify cryptographic signatures).
audit_warnings : Part, Part, U64, [Unset, At(U64)], U64 -> List(Str)
audit_warnings = |header, payload, sig_len, now, leeway| {
    alg = JsonText.plain(value_of(header.members, "alg") ?? "")
    is_none = alg == "none" or alg == "None" or alg == "NONE"
    w0 = if is_none { ["CRITICAL: alg is none (unsigned token)"] } else if alg == "" { ["HIGH: missing alg header"] } else { [] }
    w1 = if is_none and sig_len > 0 { List.append(w0, "HIGH: non-empty signature present with alg none") } else if !is_none and alg != "" and sig_len == 0 { List.append(w0, "CRITICAL: empty signature with non-none alg ${alg}") } else { w0 }
    w2 = match value_of(header.members, "crit") {
        Ok(_) => List.append(w1, "WARN: crit header extension present (RFC 7515 section 4.1.11)")
        Err(_) => w1
    }
    exp_num = match value_of(payload.members, "exp") {
        Ok(raw) => number(Str.to_utf8(raw))
        Err(_) => Err(Invalid)
    }
    w3 = match value_of(payload.members, "exp") {
        Err(_) => List.append(w2, "HIGH: missing exp (expiry) claim")
        Ok(_) => match (exp_num, now) {
            (Ok(exp), At(secs)) if secs >= exp + leeway => List.append(w2, "HIGH: token expired (leeway ${leeway.to_str()}s)")
            _ => w2
        }
    }
    w4 = match (value_of(payload.members, "nbf"), now) {
        (Ok(raw), At(secs)) => match number(Str.to_utf8(raw)) {
            Ok(nbf) if secs + leeway < nbf => List.append(w3, "WARN: token not yet valid (nbf in future beyond leeway ${leeway.to_str()}s)")
            _ => w3
        }
        _ => w3
    }
    iat_num = match value_of(payload.members, "iat") {
        Ok(raw) => number(Str.to_utf8(raw))
        Err(_) => Err(Invalid)
    }
    w5 = match (iat_num, now) {
        (Ok(iat), At(secs)) if iat > secs + leeway => List.append(w4, "WARN: iat is in the future beyond leeway ${leeway.to_str()}s")
        _ => w4
    }
    match (exp_num, iat_num) {
        (Ok(exp), Ok(iat)) if exp > iat and exp - iat > 2592000 => List.append(w5, "WARN: long token lifetime (>30 days: ${((exp - iat) / 86400).to_str()} days)")
        _ => w5
    }
}

run_lint : Model, List(Str) -> Model
run_lint = |model, words| {
    if List.len(words) != 1 {
        notice(model, "Enter lint or audit on its own after decoding a token.")
    } else if model.token == "" {
        notice(model, "Decode a token first before running lint.")
    } else {
        ws = model.warnings
        out = if List.is_empty(ws) {
            ["Lint: 0 security warnings (leeway ${model.leeway.to_str()}s; signature not verified)."]
        } else {
            List.prepend(ws, "Lint: ${List.len(ws).to_str()} warning(s) (leeway ${model.leeway.to_str()}s; signature not verified):")
        }
        bump_ws({ ..model, lines: out, ok: Bool.True, message: "Security lint found ${List.len(ws).to_str()} warning(s)." }, "lint")
    }
}

diff_members : Str, List({ key : Str, value : Str }), List({ key : Str, value : Str }) -> List(Str)
diff_members = |section, a, b| {
    keys = List.fold(List.concat(List.map(a, |m| m.key), List.map(b, |m| m.key)), [], |acc, k| if List.any(acc, |x| x == k) { acc } else { List.append(acc, k) })
    List.fold(keys, [], |acc, k| match (value_of(a, k), value_of(b, k)) {
        (Ok(va), Err(_)) => List.append(acc, "${section}.${k}: removed (${va})")
        (Err(_), Ok(vb)) => List.append(acc, "${section}.${k}: added (${vb})")
        (Ok(va), Ok(vb)) if va != vb => List.append(acc, "${section}.${k}: ${va} -> ${vb}")
        _ => acc
    })
}

decode_pair_loop : List(Str), U64, List({ header : Part, payload : Part, sig_len : U64 }) -> Try(List({ header : Part, payload : Part, sig_len : U64 }), Str)
decode_pair_loop = |toks, i, acc| match List.get(toks, i) {
    Err(_) => Ok(acc)
    Ok(tok) => match decode_parts(tok) {
        Err(e) => Err("Token ${(i + 1).to_str()} error: ${e}")
        Ok(p) => decode_pair_loop(toks, i + 1, List.append(acc, p))
    }
}

run_diff : Model, List(Str) -> Model
run_diff = |model, words| {
    if List.len(words) != 3 {
        notice(model, "Use diff <jwtA> <jwtB> to compare two JWTs.")
    } else {
        match decode_pair_loop([Commands.arg(words, 1), Commands.arg(words, 2)], 0, []) {
            Err(e) => notice(model, e)
            Ok([pa, pb]) => {
                hd = diff_members("header", pa.header.members, pb.header.members)
                pd = diff_members("payload", pa.payload.members, pb.payload.members)
                all_diffs = List.concat(hd, pd)
                out = if List.is_empty(all_diffs) {
                    ["JWT diff: header and payload claims are identical."]
                } else {
                    List.prepend(all_diffs, "JWT diff: ${List.len(all_diffs).to_str()} difference(s):")
                }
                bump_ws({ ..model, lines: out, ok: Bool.True, message: "Compared two JWTs (${List.len(all_diffs).to_str()} diff(s))." }, "diff")
            }
            Ok(_) => notice(model, "Use diff <jwtA> <jwtB> to compare two JWTs.")
        }
    }
}

## A decoded part: its JSON text, pretty lines and members.
Part : { lines : List(Str), members : List({ key : Str, value : Str }) }

part : Str, Str, U64, U64 -> Try(Part, Str)
part = |segment, label, index, start| match Base64.decode_url(segment) {
    Err(problem) => Err(base64_problem(label, index, start, segment, problem))
    Ok(bytes) => match Str.from_utf8(bytes) {
        Err(_) => Err("The ${label} (part ${index.to_str()}) decodes to bytes that are not UTF-8 text.")
        Ok(text) => match JsonText.format(text) {
            Err(e) => Err("The ${label} (part ${index.to_str()}) is not JSON: ${e.why} at position ${e.at.to_str()} of its decoded text.")
            Ok(pretty) => {
                found = JsonText.members(text)
                if List.first(pretty) == Ok("{") or List.first(pretty) == Ok("{}") {
                    Ok({ lines: pretty, members: found })
                } else {
                    Err("The ${label} (part ${index.to_str()}) is JSON but not an object.")
                }
            }
        }
    }
}

base64_problem : Str, U64, U64, Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits] -> Str
base64_problem = |label, index, start, segment, problem| {
    name = "The ${label} (part ${index.to_str()})"
    match problem {
        InvalidChar(offset) => {
            bytes = Str.to_utf8(segment)
            c = List.get(bytes, offset) ?? 0
            place = List.len(List.keep_if(List.take_first(bytes, offset), |b| b < 128 or b >= 192)) + 1
            shown = if c >= 33 and c < 127 { "'${Str.from_utf8_lossy([c])}'" } else { "a character outside base64url" }
            "${name} is not base64url: it cannot contain ${shown} at position ${place.to_str()} (character ${(start + place - 1).to_str()} of the token)."
        }
        BadLength => "${name} has ${count(Str.count_utf8_bytes(segment), "character")}, which cannot be whole bytes in base64url: one is missing or extra."
        BadPadding => "${name} has = padding that does not fit, which a JWT should not have."
        TrailingBits => "${name} ends in a character whose unused bits are not zero, so it is not base64url of any bytes."
    }
}

value_of : List({ key : Str, value : Str }), Str -> Try(Str, [Missing])
value_of = |members, key| match List.find_first(members, |m| m.key == key) {
    Ok(m) => Ok(m.value)
    Err(_) => Err(Missing)
}

describe : Part, Part, U64, [Unset, At(U64)], U64 -> { lines : List(Str), message : Str }
describe = |header, payload, sig_len, now, leeway| {
    alg = JsonText.plain(value_of(header.members, "alg") ?? "\"(none given)\"")
    unsigned = alg == "none"
    signature_line = if sig_len == 0 { "Signature: none" } else { "Signature: ${sig_len.to_str()} bytes, NOT verified" }
    claim_lines = List.fold(claims, [], |acc, claim| match value_of(payload.members, claim.key) {
        Ok(value) => List.append(acc, claim_line(claim.key, claim.meaning, value, now, leeway))
        Err(_) => acc
    })
    shown = List.concat(List.concat(List.prepend(header.lines, "Header"), List.prepend(payload.lines, "Payload")), List.concat(List.prepend(claim_lines, "Claims"), [signature_line]))
    expired = match (value_of(payload.members, "exp"), now) {
        (Ok(exp), At(seconds)) => match number(Str.to_utf8(exp)) {
            Ok(limit_at) => seconds >= limit_at + leeway
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
    base = if unsigned { "Decoded. This token is unsigned (alg none), so anyone could have made it." } else { "Decoded. The ${alg} signature is NOT verified: anyone can make a token that decodes like this." }
    status = if expired { " It has expired." } else { "" }
    clock = if now == Unset { " Enter now and a date, like now 2026-12-15, to check expiry." } else { "" }
    { lines: shown, message: "${base}${status}${clock}" }
}

claims : List({ key : Str, meaning : Str })
claims = [
    { key: "iss", meaning: "issuer" },
    { key: "sub", meaning: "subject" },
    { key: "aud", meaning: "audience" },
    { key: "exp", meaning: "expiry" },
    { key: "nbf", meaning: "not before" },
    { key: "iat", meaning: "issued at" },
    { key: "jti", meaning: "token ID" },
]

claim_line : Str, Str, Str, [Unset, At(U64)], U64 -> Str
claim_line = |key, meaning, value, now, leeway| {
    label = "${key} (${meaning})"
    if key == "exp" or key == "nbf" or key == "iat" {
        match number(Str.to_utf8(value)) {
            Ok(stamp) if stamp < 253402300800 => "${label}: ${timing(key, stamp, now, leeway)}"
            _ => "${label}: ${value}, which is not whole Unix seconds up to the year 9999"
        }
    } else {
        "${label}: ${JsonText.plain(value)}"
    }
}

## What a time claim means at `now`. A token is expired at its exp second
## and later (RFC 7519 section 4.1.4), and valid from its nbf second.
timing : Str, U64, [Unset, At(U64)], U64 -> Str
timing = |key, stamp, now, leeway| {
    day = date(stamp)
    clock = "at ${time(stamp)} UTC"
    match now {
        Unset => match key {
            "exp" => "expires ${day} ${clock}; set now to check it"
            "nbf" => "valid from ${day} ${clock}; set now to check it"
            _ => "issued ${day} ${clock}"
        }
        At(seconds) => {
            gap = span(stamp, seconds)
            match key {
                "exp" => if seconds >= stamp + leeway {
                    "expired ${day}, ${gap} ago; ${clock}"
                } else if seconds >= stamp {
                    "within ${leeway.to_str()}s leeway of expiry ${day}; ${clock}"
                } else {
                    "expires ${day}, not yet expired; ${clock}, in ${gap}"
                }
                "nbf" => if seconds >= stamp {
                    "valid from ${day}, already valid; ${clock}"
                } else if seconds + leeway >= stamp {
                    "valid from ${day} within ${leeway.to_str()}s leeway; ${clock}"
                } else {
                    "valid from ${day}, not yet valid; ${clock}, in ${gap}"
                }
                _ => if stamp > seconds + leeway { "issued ${day}, which is after now; ${clock}" } else { "issued ${day}, ${gap} ago; ${clock}" }
            }
        }
    }
}

## The distance between two moments in its largest whole unit.
span : U64, U64 -> Str
span = |a, b| {
    gap = if a > b { a - b } else { b - a }
    if gap >= 86400 {
        count(gap / 86400, "day")
    } else if gap >= 3600 {
        count(gap / 3600, "hour")
    } else if gap >= 60 {
        count(gap / 60, "minute")
    } else {
        count(gap, "second")
    }
}

count : U64, Str -> Str
count = |n, unit| if n == 1 { "1 ${unit}" } else { "${n.to_str()} ${unit}s" }

## Civil date from Unix seconds (Howard Hinnant's days-to-civil algorithm).
civil : U64 -> { year : U64, month : U64, day : U64 }
civil = |seconds| {
    z = seconds / 86400 + 719468
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    d = doy - (153 * mp + 2) / 5 + 1
    m = if mp < 10 { mp + 3 } else { mp - 9 }
    y = yoe + era * 400
    { year: if m <= 2 { y + 1 } else { y }, month: m, day: d }
}

## Days since 1970-01-01 for a civil date in 1970 or later.
days_from : U64, U64, U64 -> U64
days_from = |year, month, day| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + day - 1
    doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
    era * 146097 + doe - 719468
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

date : U64 -> Str
date = |seconds| {
    c = civil(seconds)
    "${c.year.to_str()}-${pad2(c.month)}-${pad2(c.day)}"
}

time : U64 -> Str
time = |seconds| {
    s = seconds % 86400
    "${pad2(s / 3600)}:${pad2(s % 3600 / 60)}:${pad2(s % 60)}"
}

date_time : U64 -> Str
date_time = |seconds| "${date(seconds)} ${time(seconds)} UTC"

## Unix seconds from 1797292800, 2026-12-15 or 2026-12-15T08:30[:00][Z].
moment : Str -> Try(U64, [Invalid])
moment = |text| {
    bytes = Str.to_utf8(text)
    if !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57) {
        match number(bytes) {
            Ok(seconds) if seconds < 253402300800 and List.len(bytes) <= 12 => Ok(seconds)
            _ => Err(Invalid)
        }
    } else {
        no_zone = if List.last(bytes) == Ok(90) { List.drop_last(bytes, 1) } else { bytes }
        day_part = List.take_first(no_zone, 10)
        clock_part = List.drop_first(no_zone, 11)
        has_clock = List.len(no_zone) > 10
        if List.len(day_part) != 10 or at(day_part, 4) != 45 or at(day_part, 7) != 45 or (has_clock and at(no_zone, 10) != 84) {
            Err(Invalid)
        } else {
            match (number(List.take_first(day_part, 4)), number(List.sublist(day_part, { start: 5, len: 2 })), number(List.sublist(day_part, { start: 8, len: 2 }))) {
                (Ok(year), Ok(month), Ok(day)) if year >= 1970 and month >= 1 and month <= 12 and day >= 1 and day <= month_days(year, month) => {
                    match clock_of(clock_part, has_clock) {
                        Ok(extra) => Ok(days_from(year, month, day) * 86400 + extra)
                        Err(_) => Err(Invalid)
                    }
                }
                _ => Err(Invalid)
            }
        }
    }
}

at : List(U8), U64 -> U8
at = |bytes, i| List.get(bytes, i) ?? 0

number : List(U8) -> Try(U64, [Invalid])
number = |bytes| if !List.is_empty(bytes) and List.len(bytes) <= 18 and List.all(bytes, |b| b >= 48 and b <= 57) { Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())) } else { Err(Invalid) }

## Seconds into the day from HH:MM or HH:MM:SS.
clock_of : List(U8), Bool -> Try(U64, [Invalid])
clock_of = |bytes, has_clock| {
    if !has_clock {
        Ok(0)
    } else if (List.len(bytes) == 5 or List.len(bytes) == 8) and at(bytes, 2) == 58 and (List.len(bytes) == 5 or at(bytes, 5) == 58) {
        seconds_part = if List.len(bytes) == 8 { number(List.sublist(bytes, { start: 6, len: 2 })) } else { Ok(0) }
        match (number(List.take_first(bytes, 2)), number(List.sublist(bytes, { start: 3, len: 2 })), seconds_part) {
            (Ok(h), Ok(m), Ok(s)) if h < 24 and m < 60 and s < 60 => Ok(h * 3600 + m * 60 + s)
            _ => Err(Invalid)
        }
    } else {
        Err(Invalid)
    }
}

month_days : U64, U64 -> U64
month_days = |year, month| {
    leap = (year % 4 == 0 and year % 100 != 0) or year % 400 == 0
    if month == 2 {
        if leap { 29 } else { 28 }
    } else if month == 4 or month == 6 or month == 9 or month == 11 {
        30
    } else {
        31
    }
}

## ---- Records, Graph Plan & Lean JsonText Snapshots --------------------------

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

json_str_list : List(Str) -> Str
json_str_list = |items| "[${Str.join_with(List.map(items, Line.json_quote), ",")}]"

json_presets : List(Preset) -> Str
json_presets = |presets| "[${Str.join_with(List.map(presets, |p| "{\"name\":${Line.json_quote(p.name)},\"command\":${Line.json_quote(p.command)}}"), ",")}]"

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else if model.token != "" or model.now != Unset { 1 } else { 0 }

effective_history : Model -> List(Str)
effective_history = |model| {
    if !List.is_empty(model.ws_history) {
        model.ws_history
    } else if model.token != "" {
        ["decode ${Str.from_utf8_lossy(List.take_first(Str.to_utf8(model.token), 24))}"]
    } else {
        []
    }
}

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.token == "" and model.now == Unset and List.is_empty(model.presets) and List.is_empty(model.ws_history) and model.leeway == 0 and !model.ch_on and model.ch_debt == 0 and model.ch_wins == 0 and model.ch_losses == 0 and model.ch_quits == 0 and model.ch_level == 1 and !model.ch_relief {
        "ephemeral"
    } else {
        "auto_saved"
    }
}

workspace_export_str : Model -> Str
workspace_export_str = |model| {
    hist = effective_history(model)
    "{\"schema\":\"id.workspace/v1\",\"app_id\":${Line.json_quote(app_id)},\"rev\":${effective_rev(model).to_str()},\"pinned\":${json_bool_str(model.pinned)},\"preset_count\":${List.len(model.presets).to_str()},\"history_count\":${List.len(hist).to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(hist)}}"
}

graph_proposal_str : Model -> Str
graph_proposal_str = |model|
    Graph.workspace_proposal({ app_id, snapshot: snapshot(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

records : Model -> Str
records = |model| {
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(model.lines)},\"lint_warnings\":${json_str_list(model.warnings)},\"challenge\":{\"on\":${json_bool_str(model.ch_on)},\"round\":${model.ch_round.to_str()},\"score\":${model.ch_score.to_str()},\"grade\":${Line.json_quote(if model.ch_on { grade_of(model.ch_score, goal_for(model.ch_level)) } else { "-" })},\"goal\":${goal_for(model.ch_level).to_str()},\"level\":${model.ch_level.to_str()},\"debt\":${model.ch_debt.to_str()},\"wins\":${model.ch_wins.to_str()},\"losses\":${model.ch_losses.to_str()},\"quits\":${model.ch_quits.to_str()},\"buttons\":${Line.json_quote(buttons(model))},\"streak\":${model.ch_streak.to_str()},\"tries\":${model.ch_tries.to_str()},\"done\":${json_bool_str(model.ch_done)},\"over\":${json_bool_str(model.ch_over)},\"won\":${json_bool_str(model.ch_won)},\"relief\":${json_bool_str(model.ch_relief)}},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}}"
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| {
    now_line = match model.now {
        At(seconds) => "now ${seconds.to_str()}"
        Unset => "now unset"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    Str.join_with(["jwt-inspect 1", now_line, "token ${model.token}", ok_line, "message ${model.message}"], "\n")
}

snapshot : Model -> Str
snapshot = |model| {
    if !has_ws(model) {
        legacy_snapshot(model)
    } else {
        now_val = match model.now {
            At(seconds) => seconds.to_str()
            Unset => "unset"
        }
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"now\":${Line.json_quote(now_val)},\"token\":${Line.json_quote(model.token)},\"leeway\":${model.leeway.to_str()},\"lines\":${json_str_list(model.lines)},\"warnings\":${json_str_list(model.warnings)},\"ok\":${json_bool_str(model.ok)},\"message\":${Line.json_quote(model.message)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)},\"ch_on\":${json_bool_str(model.ch_on)},\"ch_round\":${model.ch_round.to_str()},\"ch_score\":${model.ch_score.to_str()},\"ch_streak\":${model.ch_streak.to_str()},\"ch_tries\":${model.ch_tries.to_str()},\"ch_done\":${json_bool_str(model.ch_done)},\"ch_over\":${json_bool_str(model.ch_over)},\"ch_won\":${json_bool_str(model.ch_won)},\"ch_hint\":${json_bool_str(model.ch_hint)},\"seed\":${model.seed.to_str()},\"ch_seed\":${model.ch_seed.to_str()},\"ch_level\":${model.ch_level.to_str()},\"ch_debt\":${model.ch_debt.to_str()},\"ch_wins\":${model.ch_wins.to_str()},\"ch_losses\":${model.ch_losses.to_str()},\"ch_quits\":${model.ch_quits.to_str()},\"ch_relief\":${json_bool_str(model.ch_relief)},\"setup_leeway\":${model.setup_leeway.to_str()}}"
    }
}

## Lean top-level JSON array splitter reusing already-imported JsonText for elements.
split_json_arr : Str -> List(Str)
split_json_arr = |raw| {
    bs = Str.to_utf8(raw)
    len = List.len(bs)
    if len < 2 or at(bs, 0) != 91 or at(bs, len - 1) != 93 {
        []
    } else {
        arr_walk(bs, 1, len - 1, 1, 0, Bool.False, Bool.False, [])
    }
}

arr_walk : List(U8), U64, U64, U64, U64, Bool, Bool, List(Str) -> List(Str)
arr_walk = |bs, i, stop, start, depth, in_str, esc, acc| {
    if i >= stop {
        tail = Str.trim(Str.from_utf8_lossy(List.sublist(bs, { start, len: stop - start })))
        if tail == "" { acc } else { List.append(acc, tail) }
    } else {
        c = at(bs, i)
        if in_str {
            if esc {
                arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.False, acc)
            } else if c == 92 {
                arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.True, acc)
            } else if c == 34 {
                arr_walk(bs, i + 1, stop, start, depth, Bool.False, Bool.False, acc)
            } else {
                arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.False, acc)
            }
        } else if c == 34 {
            arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.False, acc)
        } else if c == 123 or c == 91 {
            arr_walk(bs, i + 1, stop, start, depth + 1, Bool.False, Bool.False, acc)
        } else if (c == 125 or c == 93) and depth > 0 {
            arr_walk(bs, i + 1, stop, start, depth - 1, Bool.False, Bool.False, acc)
        } else if c == 44 and depth == 0 {
            elem = Str.trim(Str.from_utf8_lossy(List.sublist(bs, { start, len: i - start })))
            next_acc = if elem == "" { acc } else { List.append(acc, elem) }
            arr_walk(bs, i + 1, stop, i + 1, 0, Bool.False, Bool.False, next_acc)
        } else {
            arr_walk(bs, i + 1, stop, start, depth, Bool.False, Bool.False, acc)
        }
    }
}

restore_json : Str -> Model
restore_json = |text| {
    ms = JsonText.members(text)
    if List.is_empty(ms) or JsonText.plain(value_of(ms, "schema") ?? "") != "id.workspace/v1" or JsonText.plain(value_of(ms, "app_id") ?? "") != app_id {
        init(0)
    } else {
        now_s = JsonText.plain(value_of(ms, "now") ?? "unset")
        now_val = if now_s == "" or now_s == "unset" {
            Ok(Unset)
        } else {
            match moment(now_s) {
                Ok(secs) => Ok(At(secs))
                Err(_) => Err(Invalid)
            }
        }
        leeway_val = match number(Str.to_utf8(value_of(ms, "leeway") ?? "0")) {
            Ok(n) if n <= 3600 => Ok(n)
            _ => Err(Invalid)
        }
        match (now_val, leeway_val) {
            (Ok(now), Ok(leeway)) => {
                token = JsonText.plain(value_of(ms, "token") ?? "")
                msg = JsonText.plain(value_of(ms, "message") ?? "")
                ok_val = (value_of(ms, "ok") ?? "true") != "false"
                pinned = (value_of(ms, "pinned") ?? "false") == "true"
                ws_rev = number(Str.to_utf8(value_of(ms, "ws_rev") ?? "0")) ?? 0
                restored_lines = List.map(List.take_first(split_json_arr(value_of(ms, "lines") ?? "[]"), 64), JsonText.plain)
                warnings = List.map(List.take_first(split_json_arr(value_of(ms, "warnings") ?? "[]"), 16), JsonText.plain)
                ws_history = List.map(List.take_first(split_json_arr(value_of(ms, "history") ?? "[]"), max_history), JsonText.plain)
                # Challenge fields are optional/additive: snapshots from
                # before challenge mode (or before seed/level/debt/record)
                # restore with defaults. A legacy hint already taken
                # implies its 25-pt debt unless an award already paid it.
                ch_round_raw = number(Str.to_utf8(value_of(ms, "ch_round") ?? "0")) ?? 0
                ch_score_raw = number(Str.to_utf8(value_of(ms, "ch_score") ?? "0")) ?? 0
                ch_streak_raw = number(Str.to_utf8(value_of(ms, "ch_streak") ?? "0")) ?? 0
                ch_tries_raw = number(Str.to_utf8(value_of(ms, "ch_tries") ?? "0")) ?? 0
                ch_done_raw = (value_of(ms, "ch_done") ?? "false") == "true"
                ch_over_raw = (value_of(ms, "ch_over") ?? "false") == "true"
                ch_won_raw = (value_of(ms, "ch_won") ?? "false") == "true"
                ch_hint_raw = (value_of(ms, "ch_hint") ?? "false") == "true"
                ch_claimed_on = (value_of(ms, "ch_on") ?? "false") == "true"
                seed_raw = number(Str.to_utf8(value_of(ms, "seed") ?? "0")) ?? 0
                ch_seed_raw = number(Str.to_utf8(value_of(ms, "ch_seed") ?? "0")) ?? 0
                ch_level_raw = number(Str.to_utf8(value_of(ms, "ch_level") ?? "1")) ?? 1
                ch_debt_parsed = number(Str.to_utf8(value_of(ms, "ch_debt") ?? "0")) ?? 0
                ch_debt_raw = if ch_debt_parsed == 0 and ch_hint_raw and (!ch_done_raw or ch_tries_raw == 0) { 25 } else { ch_debt_parsed }
                ch_wins_raw = number(Str.to_utf8(value_of(ms, "ch_wins") ?? "0")) ?? 0
                ch_losses_raw = number(Str.to_utf8(value_of(ms, "ch_losses") ?? "0")) ?? 0
                ch_quits_raw = number(Str.to_utf8(value_of(ms, "ch_quits") ?? "0")) ?? 0
                ch_relief_raw = (value_of(ms, "ch_relief") ?? "false") == "true"
                ch_seed_present = match value_of(ms, "ch_seed") { Ok(_) => Bool.True Err(_) => Bool.False }
                setup_leeway_parsed = number(Str.to_utf8(value_of(ms, "setup_leeway") ?? "9999")) ?? 9999
                setup_leeway_raw = if setup_leeway_parsed <= 3600 { setup_leeway_parsed } else if ch_claimed_on { 0 } else { leeway }
                allowance = tries_for_round(ch_level_raw, ch_round_raw) + (if ch_relief_raw and ch_round_raw == 1 { 1 } else { 0 })
                capped_wins = if ch_wins_raw > 9999 { 9999 } else { ch_wins_raw }
                capped_losses = if ch_losses_raw > 9999 { 9999 } else { ch_losses_raw }
                capped_quits = if ch_quits_raw > 9999 { 9999 } else { ch_quits_raw }
                seed_base = (seed_raw % 1000000 + capped_wins + capped_losses + capped_quits + (if ch_level_raw >= 2 and ch_level_raw <= 3 { (ch_level_raw - 1) * 7 } else { 0 })) % 1000000
                expected_ch_seed = if ch_over_raw { if seed_base == 0 { 999999 } else { seed_base - 1 } } else { seed_base }
                attempt_cap = if allowance >= ch_tries_raw { allowance - ch_tries_raw + 1 } else { 1 }
                base_cap = if attempt_cap == 1 { 100 } else if attempt_cap == 2 { 60 } else { 30 }
                bonus_cap = if ch_streak_raw == 0 { 0 } else if ch_streak_raw >= 3 { 40 } else { (ch_streak_raw - 1) * 20 }
                score_cap = score_cap_before(ch_round_raw) + (if ch_done_raw and ch_tries_raw > 0 { base_cap + bonus_cap - (if ch_hint_raw { 25 } else { 0 }) } else { 0 })
                # A claimed game must be a state play can reach: right
                # token for its seed/round, fixed clock, tries/streak/
                # score within what the rounds so far could pay, hint
                # debt present while unpaid, and done/over/won in
                # agreement with the level goal. A game claimed off
                # must carry cleared per-game fields (no stale win in
                # records). Anything else restores game-off with the
                # per-game fields zeroed; the game seed must match the
                # seed/record/level it was derived from (no seed-picking),
                # a hinted correct round scores at most its award minus
                # the 25-pt debt (no debt erasure), and relief needs a
                # recorded loss. Lab state, level, debt and
                # record are kept but clamped to their caps.
                ch_consistent = if ch_claimed_on {
                    ch_round_raw >= 1 and ch_round_raw <= 5
                    and ch_level_raw >= 1 and ch_level_raw <= 3
                    and ch_tries_raw <= allowance
                    and ch_streak_raw <= (if ch_done_raw or ch_round_raw == 0 { ch_round_raw } else { ch_round_raw - 1 })
                    and (ch_done_raw or ch_tries_raw == allowance or ch_streak_raw == 0)
                    and (!ch_done_raw or (if ch_tries_raw == 0 { ch_streak_raw == 0 } else { ch_streak_raw >= 1 }))
                    and ch_score_raw <= score_cap
                    and (!ch_seed_present or ch_seed_raw == expected_ch_seed)
                    and (!ch_relief_raw or ch_round_raw == 1)
                    and (!ch_over_raw or capped_wins + capped_losses >= 1)
                    and token == spec_for(ch_seed_raw, ch_round_raw).token
                    and now == At(challenge_now) and leeway == 0
                    and (!ch_hint_raw or ch_done_raw and ch_tries_raw > 0 or ch_debt_raw >= 25)
                    and (if ch_done_raw { ch_round_raw < 5 or ch_over_raw } else { !ch_over_raw and ch_tries_raw >= 1 })
                    and (if ch_over_raw { ch_round_raw == 5 and ch_done_raw and (if ch_won_raw { ch_score_raw >= goal_for(ch_level_raw) } else { ch_score_raw < goal_for(ch_level_raw) }) } else { !ch_won_raw })
                } else {
                    ch_round_raw == 0 and ch_score_raw == 0 and ch_streak_raw == 0 and ch_tries_raw == 0 and !ch_done_raw and !ch_over_raw and !ch_won_raw and !ch_hint_raw
                }
                ch_valid = ch_consistent and ch_score_raw <= 640 and ch_debt_raw <= 124 and ch_wins_raw <= 9999 and ch_losses_raw <= 9999 and ch_quits_raw <= 9999 and seed_raw <= 999999 and ch_seed_raw <= 999999 and ch_level_raw >= 1 and ch_level_raw <= 3 and (!ch_relief_raw or ch_losses_raw >= 1)
                ch_on = ch_valid and ch_claimed_on
                presets = List.fold(List.take_first(split_json_arr(value_of(ms, "presets") ?? "[]"), max_presets), [], |acc, raw_p| {
                    pm = JsonText.members(raw_p)
                    pname = JsonText.plain(value_of(pm, "name") ?? "")
                    pcmd = JsonText.plain(value_of(pm, "command") ?? "")
                    if is_valid_name(pname) and pcmd != "" and Str.count_utf8_bytes(pcmd) <= limit and !List.any(acc, |p| p.name == pname) {
                        List.append(acc, { name: pname, command: pcmd })
                    } else {
                        acc
                    }
                })
                {
                    token,
                    now,
                    leeway,
                    lines: restored_lines,
                    warnings,
                    ok: ok_val,
                    message: if msg == "" { help } else { msg },
                    presets,
                    pinned,
                    ws_rev: if ws_rev > 1000000 { 1000000 } else { ws_rev },
                    ws_history,
                    ch_on,
                    ch_round: if ch_valid { ch_round_raw } else { 0 },
                    ch_score: if ch_valid { ch_score_raw } else { 0 },
                    ch_streak: if ch_valid { ch_streak_raw } else { 0 },
                    ch_tries: if ch_valid { ch_tries_raw } else { 0 },
                    ch_done: ch_valid and ch_done_raw,
                    ch_over: ch_valid and ch_over_raw,
                    ch_won: ch_valid and ch_won_raw,
                    ch_hint: ch_valid and ch_hint_raw,
                    seed: seed_raw % 1000000,
                    ch_seed: ch_seed_raw % 1000000,
                    ch_level: if ch_level_raw >= 1 and ch_level_raw <= 3 { ch_level_raw } else { 1 },
                    ch_debt: if ch_debt_raw > 124 { 124 } else { ch_debt_raw },
                    ch_wins: if ch_wins_raw > 9999 { 9999 } else { ch_wins_raw },
                    ch_losses: if ch_losses_raw > 9999 { 9999 } else { ch_losses_raw },
                    ch_quits: if ch_quits_raw > 9999 { 9999 } else { ch_quits_raw },
                    ch_relief: ch_valid and ch_relief_raw,
                    setup_leeway: setup_leeway_raw,
                }
            }
            _ => init(0)
        }
    }
}

restore : Str -> Model
restore = |text| {
    if text == "" or Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else if Str.starts_with(text, "{") {
        restore_json(text)
    } else {
        rows = Str.split_on(text, "\n")
        rebuilt = match rows {
            ["jwt-inspect 1", now_line, token_line, ok_line, message_line] => {
                with_now = if now_line == "now unset" { Ok(init(0)) } else {
                    match moment(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(now_line), 4))) {
                        Ok(seconds) if Str.starts_with(now_line, "now ") => Ok({ ..init(0), now: At(seconds) })
                        _ => Err(Invalid)
                    }
                }
                token = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(token_line), 6))
                match with_now {
                    Ok(clocked) if Str.starts_with(token_line, "token ") and Str.starts_with(message_line, "message ") and (ok_line == "ok 1" or ok_line == "ok 0") => {
                        decoded = if token == "" { Ok(clocked) } else {
                            match inspect(token, clocked.now, 0) {
                                Ok(view_of) => Ok({ ..clocked, token, lines: view_of.lines, warnings: view_of.warnings })
                                Err(_) => Err(Invalid)
                            }
                        }
                        match decoded {
                            Ok(state) => Ok({ ..state, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)) })
                            Err(_) => Err(Invalid)
                        }
                    }
                    _ => Err(Invalid)
                }
            }
            _ => Err(Invalid)
        }
        match rebuilt {
            Ok(state) if legacy_snapshot(state) == text => state
            _ => init(0)
        }
    }
}

## The decoded fixture token. A function, not a top-level value: with the
## pinned Roc nightly a cached top-level value went stale after other apps
## were checked, and five expects saw the wrong model (#29667).
fixture : {} -> Model
fixture = |_| update(update(init(0), 1, "now 2026-12-15"), 1, "decode ${sample}")

# The issue's worked example: exp 1893456000 seen on 2026-12-15.
expect {
    shown = lines(fixture({}))
    List.contains(shown, "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days")
    and fixture({}).ok
    and fixture({}).message == "Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this."
}

expect lines(fixture({})) == [
    "Header",
    "{",
    "  \"alg\": \"HS256\",",
    "  \"typ\": \"JWT\"",
    "}",
    "Payload",
    "{",
    "  \"sub\": \"1234567890\",",
    "  \"name\": \"John Doe\",",
    "  \"iat\": 1516239022,",
    "  \"exp\": 1893456000",
    "}",
    "Claims",
    "sub (subject): 1234567890",
    "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days",
    "iat (issued at): issued 2018-01-18, 3252 days ago; at 01:30:22 UTC",
    "Signature: 32 bytes, NOT verified",
]

expect lines(update(init(0), 1, "example")) == lines(fixture({}))

# Expiry is on or after the exp second.
expect {
    at_exp = update(fixture({}), 1, "now 1893456000")
    List.contains(lines(at_exp), "exp (expiry): expired 2030-01-01, 0 seconds ago; at 00:00:00 UTC")
    and at_exp.message == "Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this. It has expired."
}
expect List.contains(lines(update(fixture({}), 1, "now 1893455999")), "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1 second")
expect List.contains(lines(update(fixture({}), 1, "now 2029-12-31T23:00Z")), "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1 hour")

# Without a clock the times are shown and expiry is left open.
expect {
    loose = update(init(0), 1, "decode Bearer ${sample}")
    List.contains(lines(loose), "exp (expiry): expires 2030-01-01 at 00:00:00 UTC; set now to check it")
    and loose.message == "Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this. Enter now and a date, like now 2026-12-15, to check expiry."
}

# A malformed payload names its first bad character, in the part and in
# the whole token, and keeps the previous view.
expect {
    broken = update(fixture({}), 1, "decode eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIi*iIxMjM0NTY3ODkwIn0.sig")
    !broken.ok and lines(broken) == lines(fixture({}))
    and broken.message == "ERROR: The payload (part 2) is not base64url: it cannot contain '*' at position 9 (character 46 of the token)."
}
expect update(init(0), 1, "decode abc.def").message == "ERROR: A JWT has three parts separated by dots, header.payload.signature; this has 2."
expect update(init(0), 1, "decode e30.eyJhIjo.x").message == "ERROR: The payload (part 2) is not JSON: unexpected end at position 6 of its decoded text."
expect update(init(0), 1, "decode WzFd.e30.").message == "ERROR: The header (part 1) is JSON but not an object."
expect update(init(0), 1, "decode e30.e30.a").message == "ERROR: The signature (part 3) has 1 character, which cannot be whole bytes in base64url: one is missing or extra."

# alg none: an unsigned token.
expect {
    unsigned = update(init(0), 1, "decode eyJhbGciOiJub25lIn0.eyJpc3MiOiJtZSIsImF1ZCI6WyJhIiwiYiJdfQ.")
    unsigned.message == "Decoded. This token is unsigned (alg none), so anyone could have made it. Enter now and a date, like now 2026-12-15, to check expiry."
    and List.contains(lines(unsigned), "iss (issuer): me")
    and List.contains(lines(unsigned), "aud (audience): [\"a\",\"b\"]")
    and List.contains(lines(unsigned), "Signature: none")
}

expect List.all(["now 2026-13-01", "now 2026-02-29", "now 1969-12-31", "now 2026-12-15T24:00", "now 12:00", "now", "now 2026-12-15 extra", "decode", "decode a b", "verify x"], |command| !update(fixture({}), 1, command).ok and lines(update(fixture({}), 1, command)) == lines(fixture({})))
expect moment("2024-02-29T12:00:30Z") == Ok(1709208030)
expect moment("1970-01-01") == Ok(0)
expect date(253402300799) == "9999-12-31" and time(253402300799) == "23:59:59"

# Snapshots restore the same state and view.
expect restore(snapshot(fixture({}))) == fixture({})
expect {
    failed = update(fixture({}), 1, "decode abc")
    restore(snapshot(failed)) == failed
}
expect restore(snapshot(update(init(0), 1, "now 2026-12-15"))) == update(init(0), 1, "now 2026-12-15")
expect restore("jwt-inspect 1\nnow unset\ntoken abc\nok 1\nmessage hi") == init(0)

# M4 Hardened Oracles: leeway, lint/audit, diff, presets/pin, Graph.plan, Dual-Mode snapshot.
expect {
    at_exp = update(fixture({}), 1, "now 1893456000")
    with_leeway = update(at_exp, 1, "leeway 60")
    with_leeway.ok and List.contains(lines(with_leeway), "exp (expiry): within 60s leeway of expiry 2030-01-01; at 00:00:00 UTC")
}

expect {
    unsigned = update(init(0), 1, "decode eyJhbGciOiJub25lIn0.eyJzdWIiOiJ1MSJ9.")
    audited = update(unsigned, 1, "lint")
    rec = records(unsigned)
    audited.ok
    and List.contains(lines(audited), "CRITICAL: alg is none (unsigned token)")
    and List.contains(lines(audited), "HIGH: missing exp (expiry) claim")
    and Str.contains(rec, "\"lint_warnings\":[")
    and Str.contains(rec, "CRITICAL: alg is none")
}

expect {
    d = update(init(0), 1, "diff ${sample} eyJhbGciOiJub25lIn0.eyJzdWIiOiJ1MSJ9.")
    d.ok and List.contains(lines(d), "header.alg: \"HS256\" -> \"none\"")
}

expect {
    m1 = update(fixture({}), 1, "save prod")
    m2 = update(m1, 1, "pin")
    snap = snapshot(m2)
    restored = restore(snap)
    rec = records(m2)
    Str.starts_with(snapshot(fixture({})), "jwt-inspect 1\n")
    and Str.starts_with(snap, "{")
    and restored == m2
    and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and restore("{broken") == init(0)
}

# Regression (N2): mixed-case alg "None" with non-empty signature triggers both CRITICAL and HIGH warnings.
expect {
    m = update(init(0), 1, "decode eyJhbGciOiJOb25lIn0.eyJzdWIiOiJ1MSJ9.c2ln")
    audited = update(m, 1, "lint")
    audited.ok
    and List.contains(lines(audited), "CRITICAL: alg is none (unsigned token)")
    and List.contains(lines(audited), "HIGH: non-empty signature present with alg none")
}

# Arcade challenge mode.
challenge_play : List(Str) -> Model
challenge_play = |cmds| List.fold(cmds, init(0), |m, cmd| update(m, 1, cmd))

expect {
    m = challenge_play(["challenge"])
    m.ch_on and m.ch_round == 1 and m.ch_score == 0 and m.ch_tries == 3 and !m.ch_done
    and List.contains(lines(m), "Round 1/5: At now=1797292800 (2026-12-15), expired or valid?")
    and Str.contains(view(m), "GOAL: finish 5 rounds with 400+ pts (level 1) | Round 1/5 | SCORE: 0 | GRADE: F")
    and Str.contains(view(m), "Buttons: [hint] [quit] [help] [reset]")
}

expect {
    m1 = challenge_play(["challenge", "answer valid"])
    m2 = update(m1, 1, "next")
    m3 = update(m1, 1, "answer valid")
    !m1.ok and m1.ch_tries == 2 and m1.ch_score == 0
    and !m2.ok and m2.ch_round == 1 and Str.contains(m2.message, "is live")
    and m3.ch_tries == 1 and Str.contains(view(m3), "DANGER: last attempt")
}

expect {
    m1 = challenge_play(["challenge", "answer valid", "answer EXPIRED."])
    m2 = update(m1, 1, "next")
    m1.ok and m1.ch_done and m1.ch_score == 60 and m1.ch_streak == 1
    and m2.ch_round == 2 and m2.ch_tries == 3 and !m2.ch_done
    and List.contains(lines(m2), "Round 2/5: At now=1797292800, valid or not yet valid?")
}

expect {
    m1 = challenge_play(["challenge", "answer expired", "next", "hint"])
    m2 = update(m1, 1, "hint")
    m1.ch_score == 100 and m1.ch_hint
    and List.contains(lines(m1), "Hint (+25 pts hint debt, now 25; deducted from awards): Compare the not-before claim with now.")
    and m2.ch_score == 100
    and update(m1, 1, "answer not yet valid").ch_score == 195
}

expect {
    early = challenge_play(["challenge", "answer expired", "next", "answer not-yet-valid", "next", "answer alg none"])
    m = challenge_play(["challenge", "answer expired", "next", "answer not-yet-valid", "next", "answer alg none", "next", "answer exp", "next", "answer dave"])
    !early.ch_over and early.ch_score == 360
    and m.ch_over and m.ch_won and m.ch_score == 640 and m.ch_streak == 5 and m.ch_round == 5
    and List.contains(lines(m), "*** WIN! Goal of 400 reached ***")
    and List.contains(lines(m), "Final score: 640 pts - Grade: S")
    and update(m, 1, "challenge").ch_round == 1
}

expect {
    m = challenge_play(["challenge", "answer valid", "answer valid", "answer valid", "next", "answer valid", "answer valid", "answer valid", "next", "answer hs256", "answer hs256", "next", "answer sub", "answer sub", "next", "answer alice"])
    m.ch_over and !m.ch_won and m.ch_round == 5 and m.ch_score == 0
    and List.contains(lines(m), "*** GAME OVER - goal of 400 not reached ***")
    and List.contains(lines(m), "Final score: 0 pts - Grade: F")
}

expect {
    m = challenge_play(["challenge", "answer valid", "hint"])
    restore(snapshot(m)) == m
    and Str.contains(snapshot(m), "\"ch_on\":true")
    and Str.contains(snapshot(m), "\"ch_tries\":2")
    and restore(snapshot(challenge_play(["challenge", "answer expired", "next"]))) == challenge_play(["challenge", "answer expired", "next"])
}

expect {
    legacy_text = restore("jwt-inspect 1\nnow 1797292800\ntoken ${sample}\nok 1\nmessage Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this.")
    legacy_json = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"unset\",\"token\":\"\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[\"pin\"]}")
    !legacy_text.ch_on and legacy_text.token == sample
    and !legacy_json.ch_on and legacy_json.ch_round == 0 and legacy_json.message == "hi"
}

expect {
    advanced = challenge_play(["challenge", "answer expired", "challenge"])
    exited = update(advanced, 1, "lab")
    off = challenge_play(["challenge", "challenge off"])
    advanced.ch_round == 2
    and !exited.ch_on and !off.ch_on
    and !update(init(0), 1, "answer expired").ok
    and !update(init(0), 1, "hint").ok
}

# No answer leakage and no lab interference while a game is on: the
# Claims verdict lines and lint warnings are withheld, and lab/example
# commands fail without moving round, score, tries or the shown token.
expect {
    m = challenge_play(["challenge"])
    locked = List.map(["decode ${sample}", "now 1970-01-01", "leeway 3600", "lint", "example", "save x", "challenge"], |cmd| update(m, 1, cmd))
    !List.contains(lines(m), "Claims")
    and List.is_empty(m.warnings)
    and List.all(locked, |x| !x.ok and x.ch_on and x.ch_round == 1 and x.ch_score == 0 and x.ch_tries == 3 and lines(x) == lines(m))
    and !update(m, 1, "lab").ch_on
}

# A round-1 hint is not free at score 0: it comes out of the award.
expect {
    m = challenge_play(["challenge", "hint", "answer expired"])
    m.ch_score == 75 and m.ch_done
    and List.contains(lines(m), "+75 pts (100 + streak bonus 0 - hint debt 25). Score 75/400. Hint debt left 0.")
}

# Escalation: round 5 is sudden death (one try, DANGER from the start).
# Failing it still banks a win when the goal was already reached.
expect {
    m = challenge_play(["challenge", "answer expired", "next", "answer not yet valid", "next", "answer none", "next", "answer exp", "next"])
    lost = update(m, 1, "answer alice")
    m.ch_round == 5 and m.ch_tries == 1 and m.ch_score == 500
    and Str.contains(view(m), "DANGER: last attempt")
    and lost.ch_over and lost.ch_won and lost.ch_score == 500
    and List.contains(lines(lost), "*** WIN! Goal of 400 reached ***")
}

# Crafted snapshots cannot claim an impossible game: an inflated score
# or a live round with no tries restores with the game off (lab kept),
# while a real mid-game snapshot still restores exactly.
expect {
    mk = |score, tries| "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"1797292800\",\"token\":\"${challenge_spec(1).token}\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"ch_on\":true,\"ch_round\":1,\"ch_score\":${score},\"ch_streak\":0,\"ch_tries\":${tries},\"ch_done\":false,\"ch_over\":false,\"ch_won\":false,\"ch_hint\":false}"
    inflated = restore(mk("640", "3"))
    no_tries = restore(mk("0", "0"))
    real = challenge_play(["challenge", "answer expired"])
    !inflated.ch_on and inflated.message == "hi"
    and !no_tries.ch_on
    and restore(snapshot(real)) == real
}

# State-aware Buttons row, GOAL/DANGER/grade HUD in every state.
expect {
    lab = init(0)
    live = challenge_play(["challenge"])
    done = challenge_play(["challenge", "answer expired"])
    over = challenge_play(["challenge", "answer valid", "answer valid", "answer valid", "next", "answer valid", "answer valid", "answer valid", "next", "answer hs256", "answer hs256", "next", "answer sub", "answer sub", "next", "answer alice"])
    Str.contains(view(lab), "Buttons: [example] [challenge] [help] [reset]")
    and Str.contains(view(lab), "GOAL: enter challenge")
    and Str.contains(view(done), "Buttons: [next] [quit] [help] [reset]")
    and Str.contains(view(over), "Buttons: [challenge] [next] [lab] [help] [reset]")
    and Str.contains(view(live), "GRADE: F")
    and over.ch_losses == 1 and over.ch_wins == 0
}

# Case-insensitive commands, bracketed labels and aliases drive the
# same game; unknown and empty input are ERRORs that change nothing.
expect {
    m = challenge_play(["[PLAY]", "A EXPIRED", "[next]", "H", "guess not yet valid"])
    unknown = update(init(0), 1, "frobnicate x")
    empty = update(init(0), 1, "")
    m.ch_round == 2 and m.ch_done and m.ch_score == 195 and m.ch_debt == 0
    and !unknown.ok and Str.starts_with(unknown.message, "ERROR: Unknown command 'frobnicate'")
    and !empty.ok and Str.starts_with(empty.message, "ERROR: Enter a command")
    and update(init(0), 1, "DECODE bearer ${sample}").ok
    and !update(challenge_play(["challenge"]), 1, "DECODE ${sample}").ok
}

# The seed rotates rounds and picks a question set; variant 0
# (seeds 0-4, and 10-14) is the legacy set, seed 0 the original order.
expect {
    seeded = update(init(1), 1, "challenge")
    seeded.ch_round == 1 and seeded.ch_seed == 1
    and List.contains(lines(seeded), "Round 1/5: At now=1797292800, valid or not yet valid?")
    and update(seeded, 1, "answer not yet valid").ch_score == 100
    and List.contains(lines(update(init(5), 1, "challenge")), "Round 1/5: At now=1797292800 (2026-12-15), expired or valid?")
    and update(update(init(5), 1, "challenge"), 1, "answer valid").ch_score == 100
    and update(update(init(10), 1, "challenge"), 1, "answer expired").ch_score == 100
    and restore(snapshot(seeded)) == seeded
}

# Hint debt is never free: failing the hinted round keeps the debt,
# and the next award pays it down. The debt cap refuses more hints.
expect {
    m = challenge_play(["challenge", "hint", "answer valid", "answer valid", "answer valid"])
    m2 = challenge_play(["challenge", "hint", "answer valid", "answer valid", "answer valid", "next", "answer not yet valid"])
    capped = update({ ..challenge_play(["challenge"]), ch_debt: 100 }, 1, "hint")
    m.ch_done and m.ch_score == 0 and m.ch_debt == 25
    and m2.ch_score == 75 and m2.ch_debt == 0
    and !capped.ok and Str.contains(capped.message, "ERROR: Hint debt cap")
}

# Quit/abandon is recorded, keeps level and debt, and a finished
# round mints nothing from further answers or hints.
expect {
    m = challenge_play(["challenge", "hint", "quit"])
    done = challenge_play(["challenge", "answer expired"])
    again = update(update(done, 1, "answer expired"), 1, "hint")
    !m.ch_on and m.ch_quits == 1 and m.ch_debt == 25 and m.ch_level == 1 and m.ch_score == 0
    and Str.contains(m.message, "recorded as quit #1")
    and !again.ok and again.ch_score == 100 and again.ch_debt == 0
    and !update(init(0), 1, "quit").ok
}

# Reset preserves setup and record; resetting a live game records a quit.
expect {
    setup = challenge_play(["example", "save prod", "pin", "leeway 60"])
    live = update(setup, 1, "challenge")
    reset = update(live, 1, "RESET")
    !reset.ch_on and reset.ch_quits == 1 and reset.pinned and reset.leeway == 60
    and List.len(reset.presets) == 1 and reset.token == ""
    and Str.contains(reset.message, "recorded as quit #1")
    and restore(snapshot(reset)) == reset
}

# Next escalates only after a win; after a loss it eases (extra try).
expect {
    won = challenge_play(["challenge", "answer expired", "next", "answer not yet valid", "next", "answer none", "next", "answer exp", "next", "answer dave"])
    harder = update(won, 1, "next")
    lost = challenge_play(["challenge", "answer valid", "answer valid", "answer valid", "next", "answer valid", "answer valid", "answer valid", "next", "answer hs256", "answer hs256", "next", "answer sub", "answer sub", "next", "answer alice"])
    retry = update(lost, 1, "next")
    won.ch_wins == 1 and harder.ch_level == 2 and harder.ch_round == 1 and harder.ch_tries == 2
    and Str.contains(view(harder), "GOAL: finish 5 rounds with 475+ pts (level 2)")
    and lost.ch_losses == 1 and retry.ch_level == 1 and retry.ch_round == 1 and retry.ch_tries == 4 and retry.ch_relief
}

# Forged snapshots are clamped: a claimed win under the goal, and a
# stale win with the game off, both restore with no game and no win.
expect {
    forged_win = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"1797292800\",\"token\":\"${spec_for(0, 5).token}\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"ch_on\":true,\"ch_round\":5,\"ch_score\":350,\"ch_streak\":5,\"ch_tries\":1,\"ch_done\":true,\"ch_over\":true,\"ch_won\":true,\"ch_hint\":false}")
    stale_win = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"unset\",\"token\":\"\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"ch_on\":false,\"ch_round\":5,\"ch_score\":640,\"ch_streak\":5,\"ch_tries\":1,\"ch_done\":true,\"ch_over\":true,\"ch_won\":true,\"ch_hint\":false}")
    !forged_win.ch_on and !forged_win.ch_won and forged_win.ch_score == 0
    and !stale_win.ch_on and !stale_win.ch_won and stale_win.ch_score == 0 and stale_win.message == "hi"
}

# A mid-game snapshot in the previous format (no seed/level/debt/
# record fields) restores additively, hint debt inferred.
expect {
    legacy = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"1797292800\",\"token\":\"${challenge_spec(1).token}\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":2,\"presets\":[],\"history\":[\"challenge\",\"hint\"],\"ch_on\":true,\"ch_round\":1,\"ch_score\":0,\"ch_streak\":0,\"ch_tries\":3,\"ch_done\":false,\"ch_over\":false,\"ch_won\":false,\"ch_hint\":true}")
    legacy.ch_on and legacy.ch_round == 1 and legacy.ch_level == 1 and legacy.ch_debt == 25
    and update(legacy, 1, "answer expired").ch_score == 75
}

# Junk/invalid input is a loud ERROR with zero state change (ws_rev,
# history, lines, tries, score, debt all unmoved), in lab and in game;
# every view carries GOAL/SCORE/GRADE/DANGER and a Buttons row whose
# labels are accepted in that state (no [hint] at the debt cap).
expect {
    live = challenge_play(["challenge", "hint"])
    junk = List.map(["frobnicate", "answer", "hint extra", "decode x", "next", "challenge", "", "now 1970-01-01"], |cmd| update(live, 1, cmd))
    capped = { ..challenge_play(["challenge"]), ch_debt: 100 }
    views = [view(init(0)), view(live), view(challenge_play(["challenge", "answer expired"])), view(capped)]
    List.all(junk, |x| !x.ok and Str.starts_with(x.message, "ERROR:") and x.ws_rev == live.ws_rev and x.ws_history == live.ws_history and lines(x) == lines(live) and x.ch_tries == live.ch_tries and x.ch_score == live.ch_score and x.ch_debt == live.ch_debt and x.token == live.token)
    and List.all(views, |v| Str.contains(v, "GOAL:") and Str.contains(v, "SCORE:") and Str.contains(v, "GRADE:") and Str.contains(v, "DANGER:") and Str.contains(v, "Buttons: ["))
    and Str.contains(view(capped), "Buttons: [quit] [help] [reset]")
    and !Str.contains(view(capped), "[hint]")
    and update(live, 1, "hint").ch_debt == 25
}

# Grades run S-F; a loss eases (level down, relief try, snapshot-safe),
# quitting never eases and consumes relief.
expect {
    won = challenge_play(["challenge", "answer expired", "next", "answer not yet valid", "next", "answer none", "next", "answer exp", "next", "answer dave"])
    harder = update(won, 1, "next")
    lost2 = List.fold(["answer zzz", "answer zzz", "next", "answer zzz", "answer zzz", "next", "answer zzz", "answer zzz", "next", "answer zzz", "next", "answer zzz"], harder, |m, cmd| update(m, 1, cmd))
    eased = update(lost2, 1, "next")
    quit_harder = update(harder, 1, "quit")
    quit_eased = update(eased, 1, "quit")
    grade_of(0, 400) == "F" and grade_of(200, 400) == "D" and grade_of(300, 400) == "C" and grade_of(400, 400) == "B" and grade_of(450, 400) == "A" and grade_of(500, 400) == "S"
    and lost2.ch_over and !lost2.ch_won and lost2.ch_level == 2
    and eased.ch_level == 1 and eased.ch_relief and eased.ch_tries == 4
    and restore(snapshot(eased)) == eased
    and update(lost2, 1, "lab").ch_relief
    and quit_harder.ch_level == 2 and !quit_harder.ch_relief
    and !quit_eased.ch_relief and update(quit_eased, 1, "challenge").ch_tries == 3
}

# Variant set B (seed 5) plays to a win with its own answers, and to a
# loss with wrong ones; the legacy answers do not carry over.
expect {
    play5 = |cmds| List.fold(cmds, init(5), |m, cmd| update(m, 1, cmd))
    won5 = play5(["challenge", "answer valid", "next", "answer valid", "next", "answer rs256", "next", "answer sub", "next", "answer carol"])
    lost5 = play5(["challenge", "answer expired", "answer expired", "answer expired", "next", "answer not yet valid", "answer not yet valid", "answer not yet valid", "next", "answer none", "answer none", "next", "answer exp", "answer exp", "next", "answer dave"])
    won5.ch_over and won5.ch_won and won5.ch_score == 640
    and List.contains(lines(won5), "Final score: 640 pts - Grade: S")
    and lost5.ch_over and !lost5.ch_won and lost5.ch_score == 0
    and List.contains(lines(lost5), "Final score: 0 pts - Grade: F")
}

# Snapshot forgery: seed-picking a variant and erasing hint debt with
# an over-cap hinted score both restore with the game off.
expect {
    seed_pick = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"1797292800\",\"token\":\"${spec_for(5, 1).token}\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"ch_on\":true,\"ch_round\":1,\"ch_score\":0,\"ch_streak\":0,\"ch_tries\":3,\"ch_done\":false,\"ch_over\":false,\"ch_won\":false,\"ch_hint\":false,\"seed\":0,\"ch_seed\":5,\"ch_level\":1,\"ch_debt\":0,\"ch_wins\":0,\"ch_losses\":0,\"ch_quits\":0}")
    debt_erased = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"jwt-inspect\",\"now\":\"1797292800\",\"token\":\"${challenge_spec(1).token}\",\"leeway\":0,\"lines\":[],\"warnings\":[],\"ok\":true,\"message\":\"hi\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"ch_on\":true,\"ch_round\":1,\"ch_score\":100,\"ch_streak\":1,\"ch_tries\":3,\"ch_done\":true,\"ch_over\":false,\"ch_won\":false,\"ch_hint\":true,\"seed\":0,\"ch_seed\":0,\"ch_level\":1,\"ch_debt\":0,\"ch_wins\":0,\"ch_losses\":0,\"ch_quits\":0}")
    legit = challenge_play(["challenge", "hint", "answer expired"])
    !seed_pick.ch_on and seed_pick.message == "hi"
    and !debt_erased.ch_on and debt_erased.ch_score == 0
    and restore(snapshot(legit)) == legit and legit.ch_score == 75
}
