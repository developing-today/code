import primitives.Primitives
import lib.RocJson
import lib.RocCap
import lib.Line
import util.Workspace
import primitives.OptionalCap

## Platform-agnostic Lounge app: presence, chat.say greetings with full UTF-8
## preservation, time.tick -> time.now polling, workspace history/presets/
## comparison/exports/undo/redo, and total JSON snapshot/restore.

ViewMode : [Status, Lines(List(Str))]

Model : {
    local_only : Bool,
    refused_caps : List(Str),
    joins : U64,
    denied : U64,
    cap : RocCap,
    last_now : Str,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    message : Str,
    ok : Bool,
    game_round : U64,
    game_total : U64,
    game_score : U64,
    game_streak : U64,
    game_best : U64,
    game_served : U64,
    game_patience : U64,
    game_seed : U64,
    game_hint : Bool,
    game_debt : U64,
    game_assisted : Bool,
    chal_status : U64,
    chal_round : U64,
    chal_level : U64,
    chal_score : U64,
    chal_lives : U64,
    chal_streak : U64,
    chal_best : U64,
    chal_seed : U64,
    chal_hints : U64,
    chal_debt : U64,
    chal_assisted : Bool,
    last_game : U64,
}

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
        init,
        update: |model, line| update(model, 1, line),
        view: |model| to_ascii_view(view(model), max_ascii_cols),
    }
}

app_id = "lounge"
history_cap = 32
max_ascii_cols = 78
button_row = "Buttons: [challenge] [play] [help] [status]"
ws_help = "Lounge: challenge (optional seed) arcade, play (optional seed) also starts the challenge, answer or guess NUMBER, hint, next, restart, quit, plain play hosts a shift (greet, serve, music, quiet, hint), status, example, reset, preset save/load/del NAME, preset defaults, presets, history (optional clear), pin a/b (optional seq), pin clear, compare, undo, redo, export csv/md/json/graph. Buttons rows list exact commands you can type or tap."

offline_seed : U64
offline_seed = 18446744073709551615

init : U64 -> Model
init = |seed| {
    local_only: seed == offline_seed,
    refused_caps: [],
    joins: 0,
    denied: 0,
    cap: RocCap.empty,
    last_now: "",
    workspace: Workspace.initial(history_cap),
    workspace_view: Status,
    message: "",
    ok: Bool.True,
    game_round: 0,
    game_total: 0,
    game_score: 0,
    game_streak: 0,
    game_best: 0,
    game_served: 0,
    game_patience: 0,
    game_seed: if seed == offline_seed { 0 } else { seed % 100000 },
    game_hint: Bool.False,
    game_debt: 0,
    game_assisted: Bool.False,
    chal_status: 0,
    chal_round: 0,
    chal_level: 0,
    chal_score: 0,
    chal_lives: 0,
    chal_streak: 0,
    chal_best: 0,
    chal_seed: if seed == 0 or seed == offline_seed { 42 } else { seed % 100000 },
    chal_hints: 0,
    chal_debt: 0,
    chal_assisted: Bool.False,
    last_game: 0,
}

## Small numeric helpers (U64 subtraction must never underflow).
min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

## A replayed run (restart after seeing answers/wants) cannot grade
## above C, so revealing an answer then restarting cannot farm an S.
cap_grade : Str, Bool -> Str
cap_grade = |grade, assisted|
    if assisted and (grade == "S" or grade == "A" or grade == "B") { "C" } else { grade }

game_finished : Model -> Bool
game_finished = |m| m.game_total > 0 and m.game_round > m.game_total

game_abandoned : Model -> Bool
game_abandoned = |m| m.game_total > 0 and m.game_round == 0

chal_finished : Model -> Bool
chal_finished = |m| m.chal_status == 2 or m.chal_status == 3

## State-aware button row. Every label is verbatim a typed command, so
## the default-controls deck, the text box, and the Quake terminal all
## drive the same commands, and button-only play can finish a game:
## the challenge offers three answer buttons (one correct), the shift
## offers the four guest actions.
buttons_line : Model -> Str
buttons_line = |m| {
    if m.chal_status == 1 {
        chal_choices_line(m)
    } else if game_active(m) {
        "Buttons: [greet] [serve] [music] [quiet] [hint] [restart] [quit]"
    } else if chal_finished(m) and (m.last_game == 2 or !game_finished(m)) {
        "Buttons: [next] [restart] [quit] [play] [help]"
    } else if game_finished(m) {
        "Buttons: [next] [play] [challenge] [quit] [help]"
    } else if m.chal_level > 0 and m.last_game == 2 {
        "Buttons: [challenge] [restart] [play] [help]"
    } else if game_abandoned(m) {
        "Buttons: [restart] [play] [challenge] [help]"
    } else {
        button_row
    }
}

## Share the model update across workspace tools and game feedback.
show_lines : Model, List(Str), Bool, Str -> Model
show_lines = |model, lines, ok, message|
    { ..model, workspace_view: Lines(lines), ok, message }

workspace_result : Model, Workspace.State, List(Str), Str -> Model
workspace_result = |model, workspace, lines, message|
    { ..model, workspace, workspace_view: Lines(lines), ok: Bool.True, message }

## Refusal feedback that keeps the current game prompt (and, via view,
## the button row) on screen instead of silently dropping the player.
refuse : Model, Str -> Model
refuse = |model, msg| {
    lines = if model.chal_status == 1 {
        [chal_prompt(model)]
    } else if game_active(model) {
        [game_prompt(model)]
    } else {
        []
    }
    show_lines(model, lines, Bool.False, msg)
}

status_input : U64, U64, Str -> Str
status_input = |joins, denied, last_now| "state ${joins.to_str()} ${denied.to_str()} ${last_now}"

status_summary : U64, U64, Str -> Str
status_summary = |joins, denied, last_now| "joins=${joins.to_str()} denied=${denied.to_str()} last=${last_now}"

record_state : Model, Str -> Model
record_state = |m, label| {
    input = status_input(m.joins, m.denied, m.last_now)
    summary = status_summary(m.joins, m.denied, m.last_now)
    next_ws = Workspace.finish_calculation(m.workspace, label, { input, summary })
    { ..m, workspace: next_ws }
}

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    trimmed = Str.trim(ev)
    host_event = Str.starts_with(trimmed, "{")
    if model.local_only and (pid == 0 or host_event) {
        model
    } else if host_event {
        handle_json_event(model, ev)
    } else if trimmed == "" {
        refuse(model, "Enter a command, like challenge, play, or help.")
    } else {
        handle_text_command(model, trimmed)
    }
}

## Host events must not erase an in-progress game screen.
keep_view : Model -> ViewMode
keep_view = |model|
    if model.chal_status == 1 or game_active(model) { model.workspace_view } else { Status }

handle_json_event : Model, Str -> Model
handle_json_event = |model, ev| {
    match RocJson.decode(ev) {
        Err(_) => model
        Ok(event) => {
            cap = string_field(event, "cap")
            event_name = string_field(event, "event")
            if cap == "players" and event_name == "joined" {
                name = Line.sanitize(string_field(field(event, "participant"), "name"))
                issued = RocCap.issue(model.cap, "chat.say")
                request = RocCap.chat_request(issued.id, Str.concat("Welcome, ", Str.concat(name, "!")))
                next = {
                    ..model,
                    joins: model.joins + 1,
                    cap: RocCap.attach(issued.session, issued.id, request),
                    workspace_view: keep_view(model),
                    ok: Bool.True,
                    message: "",
                }
                record_state(next, "join")
            } else if cap == "time.tick" {
                issued = RocCap.issue(model.cap, "time.now")
                request = RocCap.now_request(issued.id)
                {
                    ..model,
                    cap: RocCap.attach(issued.session, issued.id, request),
                    workspace_view: keep_view(model),
                }
            } else if cap == "result" {
                id = string_field(event, "id")
                answered = RocCap.answered(model.cap, id)
                ok = bool_field(event, "ok")
                if answered == "chat.say" {
                    denied = if ok { model.denied } else { model.denied + 1 }
                    next = {
                        ..model,
                        denied,
                        cap: RocCap.done(model.cap, id),
                        workspace_view: keep_view(model),
                    }
                    if ok { next } else { record_state(next, "denied") }
                } else if answered == "time.now" {
                    last_now = if ok { number_field(field(event, "value"), "now") } else { model.last_now }
                    next = {
                        ..model,
                        cap: RocCap.done(model.cap, id),
                        last_now,
                        workspace_view: keep_view(model),
                    }
                    if ok { record_state(next, "tick") } else { next }
                } else {
                    cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
                    if cap_res.handled {
                        { ..model, refused_caps: cap_res.refused_caps, message: cap_res.notice }
                    } else if cap_res.refused_caps != model.refused_caps {
                        { ..model, refused_caps: cap_res.refused_caps }
                    } else {
                        model
                    }
                }
            } else {
                cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
                if cap_res.handled {
                    { ..model, refused_caps: cap_res.refused_caps, message: cap_res.notice }
                } else if cap_res.refused_caps != model.refused_caps {
                    { ..model, refused_caps: cap_res.refused_caps }
                } else {
                    model
                }
            }
        }
    }
}


## Host-the-shift game: guests arrive one at a time, each wanting one
## of greet / serve / music / quiet (clued by their line). Match it for
## 100 + streak bonus; a miss costs patience (3 misses end the shift
## early). hint names the want for 25 (unpaid cost becomes hint debt,
## never free). Scoring 60+ per guest wins, S-F grade; next escalates
## 10 -> 12 -> 14 -> 16 guests with the target rising to match.
guest_names : List(Str)
guest_names = ["Ada", "Bo", "Cy", "Dee", "Eli", "Fay", "Gil", "Hal", "Ida", "Jay", "Kim", "Lou"]

guest_clues : List(Str)
guest_clues = [
    "hovers by the door, hoping someone says hello",
    "keeps glancing at the empty snack table",
    "taps a foot, listening for a tune",
    "winces at every loud laugh, book in hand",
]

want_names : List(Str)
want_names = ["greet", "serve", "music", "quiet"]

game_active : Model -> Bool
game_active = |m| m.game_round >= 1 and m.game_round <= m.game_total

guest_want : Model -> U64
guest_want = |m| ((m.game_seed % 100000) * 31 + m.game_round * 17 + m.game_round * m.game_round * 7) % 4

guest_name : Model -> Str
guest_name = |m| List.get(guest_names, ((m.game_seed % 100000) + m.game_round * 5) % List.len(guest_names)) ?? "Guest"

game_target : U64 -> U64
game_target = |total| total * 60

game_max_score : U64 -> U64
game_max_score = |total| total * 100 + 25 * total * (if total == 0 { 0 } else { total - 1 }) / 2

game_grade : U64, U64, Bool -> Str
game_grade = |score, total, assisted| {
    grade = if score >= total * 120 {
        "S"
    } else if score >= total * 90 {
        "A"
    } else if score >= total * 60 {
        "B"
    } else if score >= total * 35 {
        "C"
    } else if score >= total * 20 {
        "D"
    } else {
        "F"
    }
    cap_grade(grade, assisted)
}

game_final_line : Model -> Str
game_final_line = |m| {
    result = if m.game_score >= game_target(m.game_total) { "SHIFT WON" } else { "SHIFT LOST" }
    replay = if m.game_assisted { " Replay: grade capped at C." } else { "" }
    "${result}: score ${m.game_score.to_str()} grade ${game_grade(m.game_score, m.game_total, m.game_assisted)}, ${m.game_served.to_str()} delighted, best streak ${m.game_best.to_str()}.${replay}"
}

game_prompt : Model -> Str
game_prompt = |m| {
    clue = List.get(guest_clues, guest_want(m)) ?? ""
    hint = if m.game_hint { " Hint: they want ${List.get(want_names, guest_want(m)) ?? ""}." } else { "" }
    danger = if m.game_patience == 1 {
        "DANGER: one more miss ends the shift now!"
    } else {
        "DANGER: a miss costs 1 patience; at 0 the shift ends early."
    }
    debt = if m.game_debt > 0 { " hint-debt ${m.game_debt.to_str()}" } else { "" }
    "SHIFT guest ${m.game_round.to_str()}/${m.game_total.to_str()} score ${m.game_score.to_str()} streak ${m.game_streak.to_str()} patience ${m.game_patience.to_str()}${debt}\nGOAL: score ${game_target(m.game_total).to_str()}+ by matching each guest's want.\n${danger}\n${guest_name(m)} ${clue}.${hint}\n${buttons_line(m)}"
}

start_game : Model, U64, U64, Bool -> Model
start_game = |model, total, seed, assisted| {
    ready = { ..model, game_round: 1, game_total: total, game_score: 0, game_streak: 0, game_best: 0, game_served: 0, game_patience: 3, game_seed: seed % 100000, game_hint: Bool.False, game_debt: 0, game_assisted: assisted, last_game: 1, ok: Bool.True }
    show_lines(ready, [game_prompt(ready)], Bool.True, "Shift started: ${total.to_str()} guests, score ${game_target(total).to_str()}+ to win. Read each guest and pick what they want.")
}

game_seed_next : Model, U64 -> U64
game_seed_next = |model, salt|
    (model.game_seed % 100000 + model.joins % 100000 + model.game_score % 100000 + salt) % 100000

play_cmd : Model -> Model
play_cmd = |model| {
    if model.chal_status == 1 {
        refuse(model, "A challenge is running. Answer it, or quit before hosting a shift.")
    } else if game_active(model) {
        refuse(model, "A shift is already running. Serve the guest, restart it, or quit first.")
    } else {
        start_game(model, 10, game_seed_next(model, 3), Bool.False)
    }
}

game_progress : Model -> Bool
game_progress = |m|
    m.game_round > 1 or m.game_served > 0 or m.game_patience < 3 or m.game_debt > 0 or m.game_hint or game_finished(m)

restart_game : Model -> Model
restart_game = |model|
    start_game(model, model.game_total, model.game_seed, model.game_assisted or game_progress(model))

game_hint_cmd : Model -> Model
game_hint_cmd = |model| {
    if !game_active(model) {
        refuse(model, "No shift running. Enter play to host one, or challenge for the arcade run.")
    } else if model.game_hint {
        show_lines(model, [game_prompt(model)], Bool.True, "Hint already shown for this guest (no extra charge).")
    } else {
        # Hints are never free: any part the score cannot pay becomes
        # hint debt, repaid out of the next points earned.
        paid = min_u64(model.game_score, 25)
        unpaid = 25 - paid
        next = { ..model, game_hint: Bool.True, game_score: model.game_score - paid, game_debt: model.game_debt + unpaid }
        note = if unpaid > 0 { " (${unpaid.to_str()} added to hint debt)" } else { "" }
        show_lines(next, [game_prompt(next)], Bool.True, "Hint (-25)${note}.")
    }
}

serve_guest : Model, U64 -> Model
serve_guest = |model, action| {
    if !game_active(model) {
        if model.chal_status == 1 {
            refuse(model, "A challenge is running: answer with a number, or quit before hosting a shift.")
        } else {
            refuse(model, "No shift running. Enter play to host one first.")
        }
    } else {
        want = guest_want(model)
        hit = action == want
        streak = if hit { model.game_streak + 1 } else { 0 }
        points = if hit { 100 + model.game_streak * 25 } else { 0 }
        repay = min_u64(model.game_debt, points)
        patience = if hit { model.game_patience } else if model.game_patience > 0 { model.game_patience - 1 } else { 0 }
        verdict = if hit {
            repaid = if repay > 0 { " (hint debt repaid ${repay.to_str()})" } else { "" }
            "${guest_name(model)} is delighted (+${points.to_str()})${repaid}."
        } else {
            "${guest_name(model)} wanted ${List.get(want_names, want) ?? ""}; patience drops to ${patience.to_str()}."
        }
        finished = patience == 0 or model.game_round >= model.game_total
        advanced = {
            ..model,
            game_round: if finished { model.game_total + 1 } else { model.game_round + 1 },
            last_game: if finished { 1 } else { model.last_game },
            game_score: model.game_score + points - repay,
            game_debt: model.game_debt - repay,
            game_streak: streak,
            game_best: if streak > model.game_best { streak } else { model.game_best },
            game_served: model.game_served + (if hit { 1 } else { 0 }),
            game_patience: patience,
            game_hint: Bool.False,
            ok: Bool.True,
        }
        lines = if finished {
            [verdict, game_final_line(advanced), buttons_line(advanced)]
        } else {
            [verdict, game_prompt(advanced)]
        }
        show_lines(advanced, lines, Bool.True, "")
    }
}

## Arcade challenge: 6 escalating lounge-arithmetic rounds (joins, denied
## greetings, snacks, 5-second clock ticks, hosts, final rush), fully
## deterministic from the seed (host/init seed, else 42). Finish all 6
## rounds before 3 lives run out to WIN; a wrong answer names both
## answers, costs a life, and advances. Points escalate by round plus
## 25 per current streak; final S-F grade. Hints escalate in cost and
## detail (operation, formula, answer range) and are never free:
## unpaid cost becomes hint debt repaid from later points.
## chal_status: 0 idle, 1 running, 2 won, 3 game over. next after a
## finished run starts the next level (bigger numbers, +50/round, cap
## level 20); restart replays the same seed/level but a replay after
## seeing answers grades at most C; quit leaves, preserving setup for
## restart. Plain play stays the host-the-shift game; play with a seed
## is the challenge alias. The two games refuse to start over each
## other, and every screen carries a state-aware Buttons row whose
## labels are exactly typed commands.
chal_total : U64
chal_total = 6

chal_ops : List(Str)
chal_ops = [
    "add the guests already here to the new joins",
    "subtract the denied greetings from everyone who arrived",
    "multiply tables by snacks per table",
    "five seconds per tick, then add the extra seconds",
    "hosts plus hosts times newcomers each",
    "guests times snacks each, plus the staff snacks",
]

chal_max_level : U64
chal_max_level = 20

chal_level_extra : Model -> U64
chal_level_extra = |m| if m.chal_level == 0 { 0 } else { min_u64(m.chal_level, chal_max_level) - 1 }

chal_a : Model -> U64
chal_a = |m| 3 + (((m.chal_seed % 100000) * 7 + m.chal_round * 11 + m.chal_round * m.chal_round * 3 + m.chal_level * 5) % 10) + chal_level_extra(m) * 2

chal_b : Model -> U64
chal_b = |m| 2 + (((m.chal_seed % 100000) * 3 + m.chal_round * 7 + m.chal_round * m.chal_round * 5 + m.chal_level * 2) % 8) + chal_level_extra(m)

chal_answer_value : Model -> U64
chal_answer_value = |m| {
    a = chal_a(m)
    b = chal_b(m)
    match m.chal_round {
        1 => a + b
        2 => a
        3 => a * b
        4 => a * 5 + b
        5 => a * b + a
        _ => (a + b) * b + a
    }
}

chal_question : Model -> Str
chal_question = |m| {
    a = chal_a(m)
    b = chal_b(m)
    total = a + b
    match m.chal_round {
        1 => "${a.to_str()} guests are here and ${b.to_str()} more join. How many joins in total?"
        2 => "${total.to_str()} guests arrived, ${b.to_str()} greetings denied. How many were greeted?"
        3 => "${a.to_str()} tables each need ${b.to_str()} snacks. How many snacks in total?"
        4 => "Ticks land every 5 seconds: ${a.to_str()} ticks plus ${b.to_str()} seconds. Total seconds?"
        5 => "${a.to_str()} hosts each welcome ${b.to_str()} newcomers. Counting hosts, how many people?"
        _ => "Final rush: ${total.to_str()} guests x ${b.to_str()} snacks, plus ${a.to_str()} for staff. Total?"
    }
}

chal_formula : Model -> Str
chal_formula = |m| {
    a = chal_a(m)
    b = chal_b(m)
    match m.chal_round {
        1 => "${a.to_str()} + ${b.to_str()}"
        2 => "(${a.to_str()} + ${b.to_str()}) - ${b.to_str()}"
        3 => "${a.to_str()} * ${b.to_str()}"
        4 => "${a.to_str()} * 5 + ${b.to_str()}"
        5 => "${a.to_str()} + ${a.to_str()} * ${b.to_str()}"
        _ => "(${a.to_str()} + ${b.to_str()}) * ${b.to_str()} + ${a.to_str()}"
    }
}

chal_hint_text : Model -> Str
chal_hint_text = |m| {
    if m.chal_hints == 0 {
        ""
    } else if m.chal_hints == 1 {
        idx = if m.chal_round == 0 { 0 } else { m.chal_round - 1 }
        "\nHint 1 (-30): ${List.get(chal_ops, idx) ?? ""}."
    } else if m.chal_hints == 2 {
        "\nHint 2 (-60): work out ${chal_formula(m)}."
    } else {
        ans = chal_answer_value(m)
        low = (ans / 10) * 10
        "\nHint 3 (-120): the answer is from ${low.to_str()} to ${(low + 9).to_str()}."
    }
}

chal_max_score : U64 -> U64
chal_max_score = |level|
    if level == 0 { 0 } else { 1775 + (min_u64(level, chal_max_level) - 1) * 300 }

chal_grade : U64, U64, Bool -> Str
chal_grade = |score, level, assisted| {
    best = chal_max_score(level)
    grade = if best > 0 and score * 100 >= best * 90 {
        "S"
    } else if best > 0 and score * 100 >= best * 75 {
        "A"
    } else if best > 0 and score * 100 >= best * 60 {
        "B"
    } else if best > 0 and score * 100 >= best * 45 {
        "C"
    } else if best > 0 and score * 100 >= best * 30 {
        "D"
    } else {
        "F"
    }
    cap_grade(grade, assisted)
}

chal_final_line : Model -> Str
chal_final_line = |m| {
    replay = if m.chal_assisted { " Replay: grade capped at C." } else { "" }
    grade = chal_grade(m.chal_score, m.chal_level, m.chal_assisted)
    if m.chal_status == 2 {
        "WIN: challenge complete! Final score ${m.chal_score.to_str()} grade ${grade}, lives left ${m.chal_lives.to_str()}, best streak ${m.chal_best.to_str()}.${replay}"
    } else {
        "GAME OVER: out of lives on round ${m.chal_round.to_str()}/${chal_total.to_str()}. Final score ${m.chal_score.to_str()} grade ${grade}, best streak ${m.chal_best.to_str()}.${replay}"
    }
}

## Three answer buttons for button-only play: the correct answer plus
## two near misses, rotated by seed/round so the slot is not fixed.
chal_choices_line : Model -> Str
chal_choices_line = |m| {
    ans = chal_answer_value(m)
    delta = 1 + (((m.chal_seed % 100000) * 3 + m.chal_round * 7) % 9)
    low = if ans > delta { ans - delta } else { ans + delta + 3 }
    high = ans + delta + 2
    match ((m.chal_seed % 100000) + m.chal_round) % 3 {
        0 => "Buttons: [answer ${ans.to_str()}] [answer ${low.to_str()}] [answer ${high.to_str()}] [hint] [restart] [quit]"
        1 => "Buttons: [answer ${low.to_str()}] [answer ${ans.to_str()}] [answer ${high.to_str()}] [hint] [restart] [quit]"
        _ => "Buttons: [answer ${low.to_str()}] [answer ${high.to_str()}] [answer ${ans.to_str()}] [hint] [restart] [quit]"
    }
}

chal_prompt : Model -> Str
chal_prompt = |m| {
    danger = if m.chal_lives == 1 {
        "DANGER: one life left - one more wrong answer ends the run!"
    } else {
        "DANGER: a wrong answer costs 1 of your 3 lives."
    }
    debt = if m.chal_debt > 0 { " hint-debt ${m.chal_debt.to_str()}" } else { "" }
    "CHALLENGE level ${m.chal_level.to_str()} round ${m.chal_round.to_str()}/${chal_total.to_str()} score ${m.chal_score.to_str()} lives ${m.chal_lives.to_str()} streak ${m.chal_streak.to_str()}${debt}\nGOAL: finish ${chal_total.to_str()} rounds before your lives run out.\n${danger}\n${chal_question(m)}${chal_hint_text(m)}\nanswer <number> or guess <number>; hint costs 30, then 60, then 120.\n${buttons_line(m)}"
}

start_challenge : Model, U64, U64, Bool -> Model
start_challenge = |model, seed, level, assisted| {
    capped_level = clamp_u64(level, 1, chal_max_level)
    ready = {
        ..model,
        chal_status: 1,
        chal_round: 1,
        chal_level: capped_level,
        chal_score: 0,
        chal_lives: 3,
        chal_streak: 0,
        chal_best: 0,
        chal_seed: seed % 100000,
        chal_hints: 0,
        chal_debt: 0,
        chal_assisted: assisted,
        last_game: 2,
        ok: Bool.True,
    }
    max_note = if level > chal_max_level { " Max level reached: same size, new seed." } else { "" }
    show_lines(ready, [chal_prompt(ready)], Bool.True, "Challenge started (seed ${ready.chal_seed.to_str()}, level ${capped_level.to_str()}): finish ${chal_total.to_str()} rounds before your 3 lives run out.${max_note}")
}

challenge_guard : Model -> [Clear, Blocked(Model)]
challenge_guard = |model| {
    if model.chal_status == 1 {
        Blocked(refuse(model, "A challenge is already running. Answer it, restart it, or quit first."))
    } else if game_active(model) {
        Blocked(refuse(model, "A shift is running. Serve the guest, or quit before starting a challenge."))
    } else {
        Clear
    }
}

challenge_default_cmd : Model -> Model
challenge_default_cmd = |model| match challenge_guard(model) {
    Blocked(blocked) => blocked
    Clear => {
        # First run uses the host/init seed (42 when none was given);
        # a fresh challenge after a run gets a new seed so memorised
        # answers cannot be farmed at level 1. Use next to escalate,
        # or restart to replay the same seed/level as a capped replay.
        seed = if model.chal_level == 0 {
            if model.chal_seed == 0 { 42 } else { model.chal_seed }
        } else {
            (model.chal_seed + 101) % 100000
        }
        start_challenge(model, seed, 1, Bool.False)
    }
}

start_challenge_cmd : Model, Str -> Model
start_challenge_cmd = |model, seed_str| match challenge_guard(model) {
    Blocked(blocked) => blocked
    Clear => match U64.from_str(seed_str) {
        Ok(seed) => start_challenge(model, seed, 1, Bool.False)
        Err(_) => refuse(model, "Use: challenge with an optional whole-number seed, like challenge 42.")
    }
}

chal_hint_cmd : Model -> Model
chal_hint_cmd = |model| {
    if model.chal_hints >= 3 {
        refuse(model, "No more hints this round. Pick an answer button or type answer <number>.")
    } else {
        cost = match model.chal_hints {
            0 => 30
            1 => 60
            _ => 120
        }
        # Never free: unpaid hint cost becomes debt repaid from points.
        paid = min_u64(model.chal_score, cost)
        unpaid = cost - paid
        next = { ..model, chal_hints: model.chal_hints + 1, chal_score: model.chal_score - paid, chal_debt: model.chal_debt + unpaid }
        note = if unpaid > 0 { " (${unpaid.to_str()} added to hint debt)" } else { "" }
        show_lines(next, [chal_prompt(next)], Bool.True, "Hint ${next.chal_hints.to_str()} (-${cost.to_str()})${note}.")
    }
}

chal_base_points : U64 -> U64
chal_base_points = |round| match round {
    1 => 100
    2 => 150
    3 => 200
    4 => 250
    5 => 300
    _ => 400
}

chal_answer_usage : Model -> Model
chal_answer_usage = |model|
    refuse(model, "Use: answer <number> with one whole number, like answer 12.")

chal_answer_cmd : Model, Str -> Model
chal_answer_cmd = |model, value_str| {
    if model.chal_status != 1 {
        if game_active(model) {
            refuse(model, "A shift is running: pick greet, serve, music, or quiet, or quit first.")
        } else if chal_finished(model) {
            refuse(model, "That challenge is finished. Enter next for a harder level, restart to replay it, or quit.")
        } else {
            refuse(model, "No challenge running. Enter challenge to start one.")
        }
    } else {
        match U64.from_str(value_str) {
            Err(_) => refuse(model, "Answer with one whole number (0 or more), like answer 12. No life lost.")
            Ok(value) => {
                correct = chal_answer_value(model)
                hit = value == correct
                points = if hit { chal_base_points(model.chal_round) + chal_level_extra(model) * 50 + model.chal_streak * 25 } else { 0 }
                repay = min_u64(model.chal_debt, points)
                streak = if hit { model.chal_streak + 1 } else { 0 }
                lives = if hit { model.chal_lives } else if model.chal_lives > 0 { model.chal_lives - 1 } else { 0 }
                verdict = if hit {
                    repaid = if repay > 0 { " (hint debt repaid ${repay.to_str()})" } else { "" }
                    "Correct: ${value.to_str()} (+${points.to_str()} points)${repaid}."
                } else {
                    "Wrong: you answered ${value.to_str()}; correct answer was ${correct.to_str()}. Lives left: ${lives.to_str()}."
                }
                finished = lives == 0 or model.chal_round >= chal_total
                advanced = {
                    ..model,
                    chal_status: if lives == 0 { 3 } else if finished { 2 } else { 1 },
                    chal_round: if finished { model.chal_round } else { model.chal_round + 1 },
                    last_game: if finished { 2 } else { model.last_game },
                    chal_score: model.chal_score + points - repay,
                    chal_debt: model.chal_debt - repay,
                    chal_lives: lives,
                    chal_streak: streak,
                    chal_best: if streak > model.chal_best { streak } else { model.chal_best },
                    chal_hints: 0,
                    ok: Bool.True,
                }
                lines = if finished {
                    [verdict, chal_final_line(advanced), buttons_line(advanced)]
                } else {
                    [verdict, chal_prompt(advanced)]
                }
                show_lines(advanced, lines, Bool.True, "")
            }
        }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.chal_status == 1 {
        chal_hint_cmd(model)
    } else if game_active(model) {
        game_hint_cmd(model)
    } else if chal_finished(model) {
        refuse(model, "Challenge finished. Enter next for a harder level, restart to replay, or quit.")
    } else if game_finished(model) or game_abandoned(model) {
        refuse(model, "Shift over. Enter next for a busier shift, restart to replay, or play for a fresh one.")
    } else {
        refuse(model, "Nothing to hint yet. Enter challenge or play to start a game.")
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.chal_status == 1 {
        refuse(model, "Finish this challenge first, or quit to leave it.")
    } else if game_active(model) {
        refuse(model, "Finish this shift first, or quit to leave it.")
    } else if chal_finished(model) and (model.last_game == 2 or !game_finished(model)) {
        start_challenge(model, model.chal_seed + 101, model.chal_level + 1, Bool.False)
    } else if game_finished(model) {
        # Escalate: 10 -> 12 -> 14 -> 16 guests, target rises with size.
        start_game(model, min_u64(model.game_total + 2, 16), game_seed_next(model, 7), Bool.False)
    } else if game_abandoned(model) {
        refuse(model, "That shift was left unfinished. Enter restart to replay it or play for a fresh shift.")
    } else {
        refuse(model, "Nothing to advance yet. Enter challenge or play to start a game.")
    }
}

chal_progress : Model -> Bool
chal_progress = |m|
    m.chal_round > 1 or m.chal_score > 0 or m.chal_lives < 3 or m.chal_hints > 0 or m.chal_debt > 0 or chal_finished(m)

restart_challenge : Model -> Model
restart_challenge = |model|
    start_challenge(model, model.chal_seed, model.chal_level, model.chal_assisted or chal_progress(model))

restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.chal_status == 1 {
        restart_challenge(model)
    } else if game_active(model) {
        restart_game(model)
    } else if model.last_game == 2 and model.chal_level > 0 {
        restart_challenge(model)
    } else if model.last_game == 1 and model.game_total > 0 {
        restart_game(model)
    } else if model.chal_level > 0 {
        restart_challenge(model)
    } else if model.game_total > 0 {
        restart_game(model)
    } else {
        refuse(model, "Nothing to restart. Enter challenge or play to start a game.")
    }
}

quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.chal_status == 1 {
        { ..model, chal_status: 0, chal_round: 0, chal_hints: 0, chal_assisted: model.chal_assisted or chal_progress(model), workspace_view: Lines([]), ok: Bool.True, message: "Left the challenge. Score was ${model.chal_score.to_str()}. Restart replays seed ${model.chal_seed.to_str()} level ${model.chal_level.to_str()}." }
    } else if game_active(model) {
        { ..model, game_round: 0, game_hint: Bool.False, game_assisted: model.game_assisted or game_progress(model), workspace_view: Lines([]), ok: Bool.True, message: "Left the shift. Score was ${model.game_score.to_str()}. Restart replays the same shift; play starts a fresh one." }
    } else if chal_finished(model) and (model.last_game == 2 or !game_finished(model)) {
        { ..model, chal_status: 0, chal_round: 0, chal_hints: 0, chal_debt: 0, workspace_view: Lines([]), ok: Bool.True, message: "Left the finished challenge. Restart replays seed ${model.chal_seed.to_str()} level ${model.chal_level.to_str()}." }
    } else if game_finished(model) or game_abandoned(model) {
        { ..model, game_round: 0, game_total: 0, game_score: 0, game_streak: 0, game_best: 0, game_served: 0, game_patience: 0, game_hint: Bool.False, game_debt: 0, game_assisted: Bool.False, workspace_view: Lines([]), ok: Bool.True, message: "Left the shift. Enter play for a fresh shift or challenge for the arcade run." }
    } else {
        refuse(model, "Nothing to quit. Enter challenge or play to start a game.")
    }
}

reset_cmd : Model -> Model
reset_cmd = |model| {
    if model.chal_status == 1 or game_active(model) {
        refuse(model, "A game is running. Quit it before reset, so progress is not wiped by accident.")
    } else {
        { ..init(0), local_only: model.local_only }
    }
}

status_cmd : Model -> Model
status_cmd = |model|
    { ..model, workspace_view: status_view(model), ok: Bool.True, message: "" }

help_cmd : Model -> Model
help_cmd = |model| {
    lines = if model.chal_status == 1 {
        [ws_help, chal_prompt(model)]
    } else if game_active(model) {
        [ws_help, game_prompt(model)]
    } else {
        [ws_help, buttons_line(model)]
    }
    show_lines(model, lines, Bool.True, "JSON events: players/joined, time.tick, result.")
}

## Typed commands are forgiving about case and copied button brackets:
## "Challenge", "ANSWER 12", and "[answer 12]" all mean the same as the
## exact button labels. Only the first two words are normalised, so
## preset names keep their case.
lower_ascii : Str -> Str
lower_ascii = |text|
    Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

norm_word : Str -> Str
norm_word = |word|
    lower_ascii(Str.join_with(Str.split_on(Str.join_with(Str.split_on(word, "["), ""), "]"), ""))

## Decode each command word once. Avoid matching the entire string list
## separately for every verb and every invalid argument count in Wasm.
handle_text_command : Model, Str -> Model
handle_text_command = |model, trimmed| {
    if Str.count_utf8_bytes(trimmed) > 512 {
        refuse(model, "Command too long (max 512 UTF-8 bytes).")
    } else if Str.contains(trimmed, "\n") or Str.contains(trimmed, "\r") {
        refuse(model, "Enter one command per line.")
    } else {
        words = List.drop_if(Str.split_on(trimmed, " "), |w| w == "")
        count = List.len(words)
        verb = norm_word(arg(words, 0))
        value = norm_word(arg(words, 1))
        if verb == "challenge" or verb == "play" {
            if count == 1 and verb == "play" {
                play_cmd(model)
            } else if count == 1 or (count == 2 and verb == "play" and value == "challenge") {
                challenge_default_cmd(model)
            } else if count == 2 {
                start_challenge_cmd(model, value)
            } else {
                refuse(model, "Use: ${verb} with an optional seed (no extra words).")
            }
        } else if verb == "answer" or verb == "guess" {
            if count == 2 { chal_answer_cmd(model, value) } else { chal_answer_usage(model) }
        } else if verb == "preset" {
            name = Str.join_with(List.drop_first(words, 2), " ")
            match value {
                "save" => save_preset(model, name)
                "load" => load_preset(model, name)
                "del" => delete_preset(model, name)
                "defaults" if count == 2 => load_default_presets(model)
                _ => refuse(model, "Use: preset save, load, or del plus a name, or preset defaults.")
            }
        } else if verb == "history" {
            if count == 1 {
                show_history(model)
            } else if count == 2 and value == "clear" {
                workspace_result(model, Workspace.clear_history(model.workspace), [], "Cleared history.")
            } else {
                refuse(model, "Use: history, or history clear.")
            }
        } else if verb == "pin" {
            if count == 2 and value == "clear" {
                workspace_result(model, Workspace.clear_slots(model.workspace), [], "Cleared comparison slots.")
            } else if (count == 2 or count == 3) and (value == "a" or value == "b") {
                slot = if value == "a" { SlotA } else { SlotB }
                if count == 2 { pin_current(model, slot) } else { pin_by_seq(model, slot, arg(words, 2)) }
            } else {
                refuse(model, "Use: pin a or pin b with an optional sequence, or pin clear.")
            }
        } else if verb == "export" {
            format = if count == 2 { value } else { "" }
            match format {
                "csv" => export_workspace(model, Csv)
                "md" => export_workspace(model, Md)
                "json" => export_workspace(model, Json)
                "graph" => export_workspace(model, Graph)
                _ => refuse(model, "Use: export csv, export md, export json, or export graph.")
            }
        } else {
            action = match verb {
                "restart" => Restart
                "quit" => Quit
                "game" => Play
                "greet" => Serve(0.U64)
                "serve" => Serve(1.U64)
                "music" => Serve(2.U64)
                "quiet" => Serve(3.U64)
                "hint" => Hint
                "next" => Next
                "help" => Help
                "status" => Status
                "reset" => Reset
                "example" => Example
                "presets" => Presets
                "compare" => Compare
                "undo" => Undo
                "redo" => Redo
                _ => Unknown
            }
            match action {
                Unknown => refuse(model, "Unknown command \"${verb}\". Use help, challenge, or play.")
                _ if count != 1 => refuse(model, "Use: ${verb} (no extra words).")
                Restart => restart_cmd(model)
                Quit => quit_cmd(model)
                Play => play_cmd(model)
                Serve(choice) => serve_guest(model, choice)
                Hint => hint_cmd(model)
                Next => next_cmd(model)
                Help => help_cmd(model)
                Status => status_cmd(model)
                Reset => reset_cmd(model)
                Example => apply_example(model)
                Presets => show_presets(model)
                Compare => show_compare(model)
                Undo => do_undo(model)
                Redo => do_redo(model)
            }
        }
    }
}

arg : List(Str), U64 -> Str
arg = |parts, index| List.get(parts, index) ?? ""

apply_example : Model -> Model
apply_example = |model| {
    if model.chal_status == 1 or game_active(model) {
        refuse(model, "A game is running. Quit it before running the example demo.")
    } else {
        apply_example_events(model)
    }
}

apply_example_events : Model -> Model
apply_example_events = |model| {
    m1 = handle_json_event(model, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice\"}}")
    m2 = handle_json_event(m1, "{\"cap\":\"result\",\"id\":\"r0\",\"ok\":true}")
    m3 = handle_json_event(m2, "{\"cap\":\"time.tick\",\"now\":5000,\"interval\":5000}")
    handle_json_event(m3, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true,\"value\":{\"now\":5000}}")
}

featured_presets : List({ name : Str, joins : U64, denied : U64, last_now : Str })
featured_presets = [
    { name: "quiet-room", joins: 2, denied: 0, last_now: "5000" },
    { name: "busy-hour", joins: 25, denied: 1, last_now: "60000" },
    { name: "evening-shift", joins: 12, denied: 0, last_now: "180000" },
]

load_default_presets : Model -> Model
load_default_presets = |model| {
    next_ws = List.fold(featured_presets, model.workspace, |ws, item| {
        input = status_input(item.joins, item.denied, item.last_now)
        summary = status_summary(item.joins, item.denied, item.last_now)
        match Workspace.save_preset(ws, item.name, input, summary) {
            Ok(updated) => updated
            Err(_) => ws
        }
    })
    rows = List.map(Workspace.list_presets(next_ws), |p| "${p.name}: ${p.summary}")
    workspace_result(model, next_ws, rows, "Loaded ${List.len(featured_presets).to_str()} featured presets.")
}

parse_status_input : Str -> { joins : U64, denied : U64, last_now : Str }
parse_status_input = |text| {
    parts = Str.split_on(text, " ")
    if arg(parts, 0) == "state" {
        {
            joins: num_of(arg(parts, 1)),
            denied: num_of(arg(parts, 2)),
            last_now: Line.sanitize(arg(parts, 3)),
        }
    } else {
        { joins: 0, denied: 0, last_now: "" }
    }
}

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    parsed = parse_status_input(input)
    in_game = model.chal_status == 1 or game_active(model)
    {
        ..model,
        joins: parsed.joins,
        denied: parsed.denied,
        last_now: parsed.last_now,
        workspace: next_ws,
        workspace_view: if model.chal_status == 1 {
            Lines([chal_prompt(model)])
        } else if game_active(model) {
            Lines([game_prompt(model)])
        } else {
            Status
        },
        ok: Bool.True,
        message: if in_game { "${msg} (game unchanged)" } else { msg },
    }
}

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    input = status_input(model.joins, model.denied, model.last_now)
    summary = status_summary(model.joins, model.denied, model.last_now)
    match Workspace.save_preset(model.workspace, raw_name, input, summary) {
        Err(EmptyPresetName) => show_lines(model, [], Bool.False, "Enter a preset name. Try: preset save <name>")
        Ok(next_ws) => workspace_result(model, next_ws, [], "Saved preset \"${name}\".")
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        show_lines(model, [], Bool.False, "Enter a preset name. Try: preset load <name>")
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => show_lines(model, [], Bool.False, "Preset not found: ${name}.")
            Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        show_lines(model, [], Bool.False, "Enter a preset name. Try: preset del <name>")
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => show_lines(model, [], Bool.False, "Preset not found: ${name}.")
            Ok(next_ws) => workspace_result(model, next_ws, [], "Deleted preset \"${name}\".")
        }
    }
}

show_presets : Model -> Model
show_presets = |model| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        show_lines(model, [], Bool.True, "No saved presets. Use: preset save <name> | preset defaults")
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.summary}")
        show_lines(model, rows, Bool.True, "${List.len(saved).to_str()} preset(s).")
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        show_lines(model, [], Bool.True, "History is empty.")
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.summary}")
        show_lines(model, rows, Bool.True, "${count.to_str()} history entry/entries (newest first).")
    }
}

pin_current : Model, [SlotA, SlotB] -> Model
pin_current = |model, slot| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    input = status_input(model.joins, model.denied, model.last_now)
    summary = status_summary(model.joins, model.denied, model.last_now)
    entry = match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == input => latest
        _ => { seq: 0, label: "pin", input, summary }
    }
    next_ws = match slot {
        SlotA => Workspace.pin_slot_a(model.workspace, entry)
        SlotB => Workspace.pin_slot_b(model.workspace, entry)
    }
    workspace_result(model, next_ws, [], "Pinned slot ${slot_label}: ${summary}.")
}

pin_by_seq : Model, [SlotA, SlotB], Str -> Model
pin_by_seq = |model, slot, seq_str| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match U64.from_str(seq_str) {
        Err(_) => show_lines(model, [], Bool.False, "Enter a numeric history sequence, like pin a 1.")
        Ok(seq) => match Workspace.pin_recent(model.workspace, slot, seq) {
            Err(HistoryEntryNotFound) => show_lines(model, [], Bool.False, "History entry #${seq.to_str()} not found.")
            Ok(next_ws) => workspace_result(model, next_ws, [], "Pinned history #${seq.to_str()} to slot ${slot_label}.")
        }
    }
}

signed_delta : U64, U64 -> Str
signed_delta = |a, b| {
    if b >= a {
        "+${(b - a).to_str()}"
    } else {
        "-${(a - b).to_str()}"
    }
}

show_compare : Model -> Model
show_compare = |model| match (model.workspace.slot_a, model.workspace.slot_b) {
    (Empty, Empty) => show_lines(model, [], Bool.True, "Both comparison slots are empty. Use: pin a and pin b")
    (Pinned(a), Empty) => {
        out = ["Slot A: ${a.summary}", "Slot B: (empty)"]
        show_lines(model, out, Bool.True, "Pin slot B with: pin b")
    }
    (Empty, Pinned(b)) => {
        out = ["Slot A: (empty)", "Slot B: ${b.summary}"]
        show_lines(model, out, Bool.True, "Pin slot A with: pin a")
    }
    (Pinned(a), Pinned(b)) => {
        pa = parse_status_input(a.input)
        pb = parse_status_input(b.input)
        out = [
            "Slot A: ${a.summary}",
            "Slot B: ${b.summary}",
            "Delta (B-A): joins ${signed_delta(pa.joins, pb.joins)} denied ${signed_delta(pa.denied, pb.denied)}",
        ]
        show_lines(model, out, Bool.True, "Comparing slot A and slot B.")
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => show_lines(model, [], Bool.False, "Nothing to undo.")
    Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Undid lounge state.")
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => show_lines(model, [], Bool.False, "Nothing to redo.")
    Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Redid lounge state.")
}

export_workspace : Model, [Csv, Md, Json, Graph] -> Model
export_workspace = |model, format| match format {
    Csv => {
        text = Workspace.to_csv(model.workspace)
        show_lines(model, Str.split_on(text, "\n"), Bool.True, "Exported workspace as CSV.")
    }
    Md => {
        text = Workspace.to_markdown(model.workspace)
        show_lines(model, Str.split_on(text, "\n"), Bool.True, "Exported workspace as Markdown.")
    }
    Json => {
        text = Workspace.to_json(model.workspace)
        show_lines(model, [text], Bool.True, "Exported workspace as JSON.")
    }
    Graph => {
        text = Workspace.to_graph_records(model.workspace, app_id)
        if text == "" {
            show_lines(model, [], Bool.True, "No graph records yet.")
        } else {
            show_lines(model, Str.split_on(text, "\n"), Bool.True, "Exported workspace as ID-graph records.")
        }
    }
}

view : Model -> Str
view = |model| {
    header = "lounge joins=${model.joins.to_str()} denied=${model.denied.to_str()} last=${model.last_now}"
    match model.workspace_view {
        Status => header
        Lines(extra) => {
            footer = if model.message == "" {
                []
            } else if model.ok {
                [model.message]
            } else {
                ["Error: ${model.message}"]
            }
            body = List.concat(List.prepend(extra, header), footer)
            # Every line view ends with the state-aware button row
            # unless the prompt already carries it, so a refusal or a
            # workspace screen never strands button-only players.
            all = if Str.contains(Str.join_with(body, "\n"), "\nButtons:") {
                body
            } else {
                List.append(body, buttons_line(model))
            }
            to_ascii_view(Str.join_with(all, "\n"), max_ascii_cols)
        }
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    text = view(model)
    if Str.contains(text, "\nButtons:") {
        text
    } else {
        "${text}\n${buttons_line(model)}"
    }
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "joins", value: RocJson.Number(model.joins.to_str()) },
        { key: "denied", value: RocJson.Number(model.denied.to_str()) },
        { key: "last_now", value: RocJson.Number(num_of(model.last_now).to_str()) },
        { key: "game_score", value: RocJson.Number(model.game_score.to_str()) },
        { key: "game_served", value: RocJson.Number(model.game_served.to_str()) },
        { key: "game_round", value: RocJson.Number(model.game_round.to_str()) },
        { key: "chal_status", value: RocJson.Number(model.chal_status.to_str()) },
        { key: "chal_round", value: RocJson.Number(model.chal_round.to_str()) },
        { key: "chal_score", value: RocJson.Number(model.chal_score.to_str()) },
    ]),
)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        encode_or_crash(
            RocJson.Object([
                { key: "v", value: RocJson.Number("1") },
                {
                    key: "subscribe",
                    value: RocJson.Array([
                        RocJson.String("players"),
                        RocJson.String("time.tick:5000"),
                    ]),
                },
                { key: "requests", value: RocJson.Array(RocCap.requests(model.cap)) },
            ]),
        )
    }

encode_entry_json : Workspace.Entry -> RocJson
encode_entry_json = |e|
    RocJson.Object([
        { key: "seq", value: RocJson.Number(e.seq.to_str()) },
        { key: "label", value: RocJson.String(e.label) },
        { key: "input", value: RocJson.String(e.input) },
        { key: "summary", value: RocJson.String(e.summary) },
    ])

encode_slot_json : Workspace.Slot -> RocJson
encode_slot_json = |slot| match slot {
    Empty => RocJson.Null
    Pinned(e) => encode_entry_json(e)
}

snapshot : Model -> Str
snapshot = |model| {
    fields = [
        { key: "schema", value: RocJson.String("id.lounge-snapshot/v1") },
        { key: "joins", value: RocJson.Number(model.joins.to_str()) },
        { key: "denied", value: RocJson.Number(model.denied.to_str()) },
        { key: "counter", value: RocJson.Number(RocCap.counter(model.cap).to_str()) },
        { key: "last_now", value: RocJson.String(model.last_now) },
        { key: "requests", value: RocJson.Array(RocCap.requests(model.cap)) },
        {
            key: "presets",
            value: RocJson.Array(
                List.map(Workspace.list_presets(model.workspace), |p|
                    RocJson.Object([
                        { key: "name", value: RocJson.String(p.name) },
                        { key: "input", value: RocJson.String(p.input) },
                        { key: "summary", value: RocJson.String(p.summary) },
                    ])),
            ),
        },
        { key: "game_round", value: RocJson.Number(model.game_round.to_str()) },
        { key: "game_total", value: RocJson.Number(model.game_total.to_str()) },
        { key: "game_score", value: RocJson.Number(model.game_score.to_str()) },
        { key: "game_streak", value: RocJson.Number(model.game_streak.to_str()) },
        { key: "game_best", value: RocJson.Number(model.game_best.to_str()) },
        { key: "game_served", value: RocJson.Number(model.game_served.to_str()) },
        { key: "game_patience", value: RocJson.Number(model.game_patience.to_str()) },
        { key: "game_seed", value: RocJson.Number(model.game_seed.to_str()) },
        { key: "game_hint", value: RocJson.Bool(model.game_hint) },
        { key: "game_debt", value: RocJson.Number(model.game_debt.to_str()) },
        { key: "game_assisted", value: RocJson.Bool(model.game_assisted) },
        { key: "chal_status", value: RocJson.Number(model.chal_status.to_str()) },
        { key: "chal_round", value: RocJson.Number(model.chal_round.to_str()) },
        { key: "chal_level", value: RocJson.Number(model.chal_level.to_str()) },
        { key: "chal_score", value: RocJson.Number(model.chal_score.to_str()) },
        { key: "chal_lives", value: RocJson.Number(model.chal_lives.to_str()) },
        { key: "chal_streak", value: RocJson.Number(model.chal_streak.to_str()) },
        { key: "chal_best", value: RocJson.Number(model.chal_best.to_str()) },
        { key: "chal_seed", value: RocJson.Number(model.chal_seed.to_str()) },
        { key: "chal_hints", value: RocJson.Number(model.chal_hints.to_str()) },
        { key: "chal_debt", value: RocJson.Number(model.chal_debt.to_str()) },
        { key: "chal_assisted", value: RocJson.Bool(model.chal_assisted) },
        { key: "last_game", value: RocJson.Number(model.last_game.to_str()) },
        { key: "slot_a", value: encode_slot_json(model.workspace.slot_a) },
        { key: "slot_b", value: encode_slot_json(model.workspace.slot_b) },
    ]
    saved = if model.local_only {
        List.append(fields, { key: "local_only", value: RocJson.Bool(Bool.True) })
    } else { fields }
    encode_or_crash(RocJson.Object(saved))
}

decode_entry_json : RocJson -> Try(Workspace.Entry, [Invalid])
decode_entry_json = |val| match val {
    RocJson.Object(_) => Ok({
        seq: num_of(number_field(val, "seq")),
        label: Line.sanitize(string_field(val, "label")),
        input: Line.sanitize(string_field(val, "input")),
        summary: Line.sanitize(string_field(val, "summary")),
    })
    _ => Err(Invalid)
}

## Bound a restored model to states reachable by playing. Legacy
## snapshots (no game/chal fields, or only the first-pass fields)
## restore exactly as before; forged values are clamped to the
## nearest reachable state instead of minting score, lives, patience,
## rounds, or levels, and an unknown chal_status idles the challenge.
sanitize_restored : Model -> Model
sanitize_restored = |m| {
    chal_ok = m.chal_status <= 3
    chal_status0 = if chal_ok { m.chal_status } else { 0 }
    chal_level0 = if !chal_ok {
        0
    } else if chal_status0 != 0 and m.chal_level == 0 {
        1
    } else {
        clamp_u64(m.chal_level, 0, chal_max_level)
    }
    chal_round0 = match chal_status0 {
        0 => 0
        2 => chal_total
        _ => clamp_u64(m.chal_round, 1, chal_total)
    }
    chal_lives0 = match chal_status0 {
        3 => 0
        0 => clamp_u64(m.chal_lives, 0, 3)
        _ => clamp_u64(m.chal_lives, 1, 3)
    }
    chal_streak0 = match chal_status0 {
        1 => min_u64(m.chal_streak, chal_round0 - 1)
        2 => clamp_u64(m.chal_streak, 1, chal_total)
        3 => 0
        _ => min_u64(m.chal_streak, chal_total)
    }
    chal_best_bound = if chal_status0 == 1 { chal_round0 - 1 } else { chal_total }
    game_total0 = if m.game_total == 0 {
        0
    } else if m.game_total <= 10 {
        10
    } else if m.game_total <= 12 {
        12
    } else if m.game_total <= 14 {
        14
    } else {
        16
    }
    game_round0 = if game_total0 == 0 { 0 } else { min_u64(m.game_round, game_total0 + 1) }
    game_active0 = game_round0 >= 1 and game_round0 <= game_total0
    served_bound = if game_round0 == 0 or game_round0 > game_total0 {
        game_total0
    } else {
        game_round0 - 1
    }
    game_served0 = min_u64(m.game_served, served_bound)
    game_streak0 = min_u64(m.game_streak, game_served0)
    # Both games active at once is unreachable (starting one refuses
    # while the other runs); keep the most recently played one.
    both_active = chal_status0 == 1 and game_active0
    keep_chal = both_active and m.last_game != 1
    chal_status = if both_active and !keep_chal { 0 } else { chal_status0 }
    game_round = if keep_chal { 0 } else { game_round0 }
    last_game = if chal_status == 1 {
        2
    } else if game_round >= 1 and game_round <= game_total0 {
        1
    } else if m.last_game == 1 or m.last_game == 2 {
        m.last_game
    } else if chal_status == 2 or chal_status == 3 {
        2
    } else if game_total0 > 0 and game_round > game_total0 {
        1
    } else {
        0
    }
    {
        ..m,
        game_round,
        game_total: game_total0,
        game_score: min_u64(m.game_score, game_max_score(game_total0)),
        game_streak: game_streak0,
        game_best: clamp_u64(m.game_best, game_streak0, game_served0),
        game_served: game_served0,
        game_patience: if game_total0 == 0 {
            0
        } else if game_active0 {
            clamp_u64(m.game_patience, 1, 3)
        } else {
            clamp_u64(m.game_patience, 0, 3)
        },
        game_seed: m.game_seed % 100000,
        game_hint: m.game_hint and game_active0 and !keep_chal,
        game_debt: min_u64(m.game_debt, game_total0 * 25),
        chal_status,
        chal_round: if chal_status == 0 { 0 } else { chal_round0 },
        chal_level: chal_level0,
        chal_score: if chal_ok { min_u64(m.chal_score, chal_max_score(chal_level0)) } else { 0 },
        chal_lives: if chal_ok { chal_lives0 } else { 0 },
        chal_streak: if chal_ok { chal_streak0 } else { 0 },
        chal_best: if chal_ok { clamp_u64(m.chal_best, chal_streak0, chal_best_bound) } else { 0 },
        chal_seed: if chal_ok { m.chal_seed % 100000 } else { 0 },
        chal_hints: if chal_status == 1 { clamp_u64(m.chal_hints, 0, 3) } else { 0 },
        chal_debt: if chal_ok { min_u64(m.chal_debt, 1260) } else { 0 },
        chal_assisted: m.chal_assisted and chal_ok,
        last_game,
    }
}

## Both status and restore show the prompt/final line immediately instead of
## a bare header; a legacy snapshot with no game keeps the exact
## legacy status view.
status_view : Model -> ViewMode
status_view = |m| {
    if m.chal_status == 1 {
        Lines([chal_prompt(m)])
    } else if game_active(m) {
        Lines([game_prompt(m)])
    } else if chal_finished(m) and (m.last_game == 2 or !game_finished(m)) {
        Lines([chal_final_line(m), buttons_line(m)])
    } else if game_finished(m) {
        Lines([game_final_line(m), buttons_line(m)])
    } else {
        Status
    }
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => match doc {
        RocJson.Object(_) => {
            joins = num_of(number_field(doc, "joins"))
            denied = num_of(number_field(doc, "denied"))
            counter = num_of(number_field(doc, "counter"))
            last_now = Line.sanitize(string_field(doc, "last_now"))
            reqs = match RocJson.as_array(field(doc, "requests")) {
                Ok(items) => items
                Err(_) => []
            }
            ws0 = Workspace.with_caps(
                { input: status_input(joins, denied, last_now), summary: status_summary(joins, denied, last_now) },
                history_cap,
                64,
            )
            ws1 = match RocJson.as_array(field(doc, "presets")) {
                Err(_) => ws0
                Ok(items) => List.fold(items, ws0, |ws, p| {
                    name = string_field(p, "name")
                    input = string_field(p, "input")
                    summary = string_field(p, "summary")
                    match Workspace.save_preset(ws, name, input, summary) {
                        Ok(updated) => updated
                        Err(_) => ws
                    }
                })
            }
            ws2 = match decode_entry_json(field(doc, "slot_a")) {
                Ok(e) => Workspace.pin_slot_a(ws1, e)
                Err(_) => ws1
            }
            ws3 = match decode_entry_json(field(doc, "slot_b")) {
                Ok(e) => Workspace.pin_slot_b(ws2, e)
                Err(_) => ws2
            }
            raw = {
                local_only: bool_field(doc, "local_only"),
                refused_caps: [],
                joins,
                denied,
                cap: RocCap.from_pending(counter, reqs),
                last_now,
                workspace: ws3,
                workspace_view: Status,
                message: "",
                ok: Bool.True,
                game_round: num_of(number_field(doc, "game_round")),
                game_total: num_of(number_field(doc, "game_total")),
                game_score: num_of(number_field(doc, "game_score")),
                game_streak: num_of(number_field(doc, "game_streak")),
                game_best: num_of(number_field(doc, "game_best")),
                game_served: num_of(number_field(doc, "game_served")),
                game_patience: num_of(number_field(doc, "game_patience")),
                game_seed: num_of(number_field(doc, "game_seed")),
                game_hint: bool_field(doc, "game_hint"),
                game_debt: num_of(number_field(doc, "game_debt")),
                game_assisted: bool_field(doc, "game_assisted"),
                chal_status: num_of(number_field(doc, "chal_status")),
                chal_round: num_of(number_field(doc, "chal_round")),
                chal_level: num_of(number_field(doc, "chal_level")),
                chal_score: num_of(number_field(doc, "chal_score")),
                chal_lives: num_of(number_field(doc, "chal_lives")),
                chal_streak: num_of(number_field(doc, "chal_streak")),
                chal_best: num_of(number_field(doc, "chal_best")),
                chal_seed: num_of(number_field(doc, "chal_seed")),
                chal_hints: num_of(number_field(doc, "chal_hints")),
                chal_debt: num_of(number_field(doc, "chal_debt")),
                chal_assisted: bool_field(doc, "chal_assisted"),
                last_game: num_of(number_field(doc, "last_game")),
            }
            clean = sanitize_restored(raw)
            { ..clean, workspace_view: status_view(clean) }
        }
        _ => init(0)
    }
}

## Strip ANSI escape sequences, convert non-ASCII bytes to '?', and wrap
## every line to at most max_cols printable ASCII characters.
to_ascii_view : Str, U64 -> Str
to_ascii_view = |text, max_cols| {
    wrapped = List.fold(Str.split_on(text, "\n"), [], |acc, line| {
        List.concat(acc, wrap_ascii_line(line, max_cols))
    })
    Str.join_with(wrapped, "\n")
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |line, max_cols| {
    sanitized = strip_esc_and_ascii(line)
    len = List.len(sanitized)
    if len == 0 {
        [""]
    } else {
        chunk_bytes(sanitized, 0, len, max_cols, [])
    }
}

strip_esc_and_ascii : Str -> List(U8)
strip_esc_and_ascii = |text| {
    res = List.fold(Str.to_utf8(text), { out: [], mode: Normal }, |acc, b| match acc.mode {
        Normal =>
            if b == 27 {
                { out: acc.out, mode: Esc }
            } else if b == 9 {
                { out: List.append(acc.out, 32), mode: Normal }
            } else if b == 13 {
                acc
            } else if b >= 32 and b <= 126 {
                { out: List.append(acc.out, b), mode: Normal }
            } else if b >= 192 {
                { out: List.append(acc.out, 63), mode: Normal }
            } else if b >= 128 {
                acc
            } else {
                { out: List.append(acc.out, 63), mode: Normal }
            }
        Esc =>
            if b == 91 {
                { out: acc.out, mode: Csi }
            } else {
                { out: acc.out, mode: Normal }
            }
        Csi =>
            if b >= 64 and b <= 126 {
                { out: acc.out, mode: Normal }
            } else {
                acc
            }
    })
    res.out
}

chunk_bytes : List(U8), U64, U64, U64, List(Str) -> List(Str)
chunk_bytes = |bytes, start, len, width, acc| {
    if start >= len {
        acc
    } else {
        rem = len - start
        take = if rem > width { width } else { rem }
        piece = Str.from_utf8_lossy(List.sublist(bytes, { start, len: take }))
        chunk_bytes(bytes, start + take, len, width, List.append(acc, piece))
    }
}

is_escape_free_ascii_78 : Str -> Bool
is_escape_free_ascii_78 = |text| {
    List.all(Str.split_on(text, "\n"), |line| {
        bytes = Str.to_utf8(line)
        List.len(bytes) <= max_ascii_cols and List.all(bytes, |b| b >= 32 and b <= 126)
    })
}

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "lounge attempted to encode an invalid JSON value"
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field = |value, key| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

number_field = |value, key| match RocJson.as_number(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

bool_field = |value, key| match RocJson.as_bool(field(value, key)) {
    Ok(boolean) => boolean
    Err(_) => Bool.False
}

num_of = |text| match U64.from_str(text) {
    Ok(value) => value
    Err(_) => 0
}

## Original oracles: status view, UTF-8 chat.say greeting, tick/time.now, malformed restore.
expect view(init(0)) == "lounge joins=0 denied=0 last="
expect {
    m1 = update(init(0), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice-Café-東京-🚀\"}}")
    m1.joins == 1 and Str.contains(wants(m1), "Alice-Café-東京-🚀")
}
expect {
    m1 = update(init(0), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice\"}}")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"r0\",\"ok\":true}")
    m3 = update(m2, 0, "{\"cap\":\"time.tick\",\"now\":5000,\"interval\":5000}")
    m4 = update(m3, 0, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true,\"value\":{\"now\":5000}}")
    view(m4) == "lounge joins=1 denied=0 last=5000" and view(restore(snapshot(m4))) == view(m4)
}
expect view(restore("{{bad")) == "lounge joins=0 denied=0 last="

## Malformed JSON event and non-object snapshot fallback.
expect view(update(init(0), 0, "{{bad")) == "lounge joins=0 denied=0 last="
expect view(restore("[1,2,3]")) == "lounge joins=0 denied=0 last="
expect view(restore("42")) == "lounge joins=0 denied=0 last="

## Legacy 5-field snapshot still restores cleanly.
expect {
    legacy = restore("{\"joins\":3,\"denied\":1,\"counter\":4,\"last_now\":\"9000\",\"requests\":[]}")
    view(legacy) == "lounge joins=3 denied=1 last=9000"
}

## Denied chat.say increments denied counter and records history.
expect {
    m1 = update(init(0), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Bob\"}}")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"r0\",\"ok\":false}")
    m2.joins == 1 and m2.denied == 1 and List.len(Workspace.recent_entries(m2.workspace)) == 2
}

## Example and reset commands.
expect {
    ex = update(init(0), 1, "example")
    rs = update(ex, 1, "reset")
    view(ex) == "lounge joins=1 denied=0 last=5000" and view(rs) == "lounge joins=0 denied=0 last="
}

## Workspace: presets save, list, load, delete, defaults, and missing error.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "preset save opening")
    m3 = update(m2, 1, "preset defaults")
    m4 = update(m3, 1, "preset load quiet-room")
    m5 = update(m4, 1, "preset del opening")
    missing = update(m5, 1, "preset load opening")
    listed = update(m5, 1, "presets")
    m2.ok
    and m3.ok
    and view(m4) == "lounge joins=2 denied=0 last=5000"
    and m5.ok
    and !missing.ok
    and Str.contains(view(listed), "quiet-room")
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    hist = update(m1, 1, "history")
    cleared = update(hist, 1, "history clear")
    List.len(Workspace.recent_entries(m1.workspace)) == 2
    and Str.contains(view(hist), "#2 [tick]")
    and cleared.ok
    and List.len(Workspace.recent_entries(cleared.workspace)) == 0
}

## Workspace: pin A/B current and by seq, compare deltas, clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset defaults")
    m4 = update(m3, 1, "preset load busy-hour")
    m5 = update(m4, 1, "pin b")
    cmp = update(m5, 1, "compare")
    bad_seq = update(m5, 1, "pin a 999")
    cleared = update(m5, 1, "pin clear")
    Workspace.has_comparison(m5.workspace)
    and Str.contains(view(cmp), "joins +24 denied +1")
    and !bad_seq.ok
    and !Workspace.has_comparison(cleared.workspace)
}

## Workspace: undo and redo across state changes and empty boundary.
expect {
    m1 = update(init(0), 1, "example")
    u1 = update(m1, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    u1.joins == 1 and u1.last_now == ""
    and u2.joins == 0 and u2.last_now == ""
    and !u3.ok
    and r1.joins == 1
    and r2.joins == 1 and r2.last_now == "5000"
    and !r3.ok
}

## Workspace: canonical snapshot/restore preserves presets and pinned comparison slots.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "preset save rush")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "pin b")
    restored = restore(snapshot(m4))
    view(restored) == view(update(m4, 1, "status"))
    and List.len(Workspace.list_presets(restored.workspace)) == 1
    and Workspace.has_comparison(restored.workspace)
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "preset save base")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    json = update(m2, 1, "export json")
    graph = update(m2, 1, "export graph")
    Str.contains(view(csv), "kind,seq,name_or_label,input,summary")
    and Str.contains(view(md), "## Presets")
    and Str.contains(view(json), "id.utility-workspace/v1")
    and Str.contains(view(graph), "id.utility/v1:lounge:preset:base")
}

## Escape-free ASCII view stays <= 78 columns even for JSON export and ANSI preset names.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "preset save \u(001b)[31mred\u(001b)[0m-café")
    json = update(m2, 1, "export json")
    is_escape_free_ascii_78(view(m1))
    and is_escape_free_ascii_78(view(json))
    and is_escape_free_ascii_78(view(update(m2, 1, "help")))
    and !Str.contains(view(json), "\u(001b)")
}

## Host-the-shift game: play to completion, patience, hint, snapshot.
expect {
    m1 = update(init(0), 1, "play")
    game_active(m1) and m1.game_total == 10 and m1.game_patience == 3
    and Str.contains(view(m1), "Buttons: [greet] [serve] [music] [quiet] [hint] [restart] [quit]")
    and Str.contains(view(m1), "GOAL: score 600+")
    and Str.contains(view(m1), "DANGER: a miss costs 1 patience")
    and Str.contains(view(m1), "SHIFT guest 1/10")
    and !update(init(0), 1, "greet").ok
    and !update(init(0), 1, "bogus-command").ok
}
expect {
    done = List.fold(List.repeat(0, 10), update(init(0), 1, "play"), |m, _x| serve_guest(m, guest_want(m)))
    done.game_served == 10
    and done.game_score == 2125
    and Str.contains(view(done), "SHIFT WON")
    and Str.contains(view(done), "grade S")
    and Str.contains(view(done), "Buttons: [next] [play] [challenge] [quit] [help]")
    and !game_active(done)
    and update(done, 1, "next").game_total == 12
    and Str.contains(view(update(done, 1, "next")), "GOAL: score 720+")
    and restore(snapshot(done)).game_score == done.game_score
}
expect {
    # Three misses exhaust patience and end the shift early.
    miss = |m| serve_guest(m, (guest_want(m) + 1) % 4)
    done = miss(miss(miss(update(init(0), 1, "play"))))
    done.game_patience == 0
    and !game_active(done)
    and Str.contains(view(done), "SHIFT LOST")
    and Str.contains(view(done), "grade F")
    and Str.contains(view(miss(miss(update(init(0), 1, "play")))), "DANGER: one more miss ends the shift now!")
    and update(update(init(0), 1, "play"), 1, "hint").game_hint
}

## Arcade challenge: perfect default-seed (42) run wins with exact score.
## Answers 12, 6, 48, 26, 36, 118; points 100+175+250+325+400+525 = 1775.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 12")
    m3 = update(m2, 1, "guess 6")
    m4 = update(m3, 1, "answer 48")
    m5 = update(m4, 1, "answer 26")
    m6 = update(m5, 1, "answer 36")
    m7 = update(m6, 1, "answer 118")
    m1.chal_status == 1
    and m1.chal_seed == 42
    and Str.contains(view(m1), "CHALLENGE level 1 round 1/6")
    and Str.contains(view(m1), "GOAL: finish 6 rounds")
    and Str.contains(view(m1), "DANGER: a wrong answer costs 1 of your 3 lives.")
    and Str.contains(view(m1), "[answer 12]")
    and Str.contains(view(m1), "[hint] [restart] [quit]")
    and m7.chal_status == 2
    and m7.chal_score == 1775
    and m7.chal_lives == 3
    and m7.chal_streak == 6
    and m7.chal_best == 6
    and Str.contains(view(m7), "WIN: challenge complete!")
    and Str.contains(view(m7), "Final score 1775 grade S")
    and Str.contains(view(m7), "Buttons: [next] [restart] [quit] [play] [help]")
}

## Arcade challenge: three wrong answers lose, DANGER at one life,
## and the feedback names both the given and correct answers.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 999")
    m3 = update(m2, 1, "answer 999")
    m4 = update(m3, 1, "answer 999")
    m2.chal_lives == 2
    and Str.contains(view(m2), "you answered 999; correct answer was 12")
    and m3.chal_lives == 1
    and Str.contains(view(m3), "DANGER: one life left")
    and m4.chal_status == 3
    and m4.chal_lives == 0
    and m4.chal_score == 0
    and Str.contains(view(m4), "GAME OVER: out of lives on round 3/6")
    and Str.contains(view(m4), "grade F")
    and Str.contains(view(m4), "correct answer was 48")
}

## Arcade challenge: hints escalate 30, then 60, then 120; unpaid cost
## becomes hint debt repaid from the next points, never free.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 12")
    h1 = update(m1, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    m1.chal_score == 100
    and h1.chal_score == 70
    and Str.contains(view(h1), "Hint 1 (-30)")
    and h2.chal_score == 10
    and Str.contains(view(h2), "Hint 2 (-60): work out (6 + 4) - 4")
    and h3.chal_score == 0
    and h3.chal_hints == 3
    and h3.chal_debt == 110
    and Str.contains(view(h3), "Hint 3 (-120): the answer is from 0 to 9")
    and Str.contains(view(h3), "hint-debt 110")
    and !update(h3, 1, "hint").ok
    and update(h3, 1, "answer 6").chal_score == 65
    and update(h3, 1, "answer 6").chal_debt == 0
}

## Arcade challenge: next after game over starts a harder level;
## restart replays the same seed and level from round 1.
expect {
    lost = update(update(update(update(init(0), 1, "challenge"), 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    nxt = update(lost, 1, "next")
    again = update(update(nxt, 1, "answer 999"), 1, "restart")
    mid = update(update(update(init(0), 1, "challenge"), 1, "answer 12"), 1, "restart")
    nxt.chal_status == 1
    and nxt.chal_level == 2
    and nxt.chal_seed == 143
    and nxt.chal_round == 1
    and nxt.chal_score == 0
    and nxt.chal_lives == 3
    and again.chal_level == 2
    and again.chal_seed == 143
    and again.chal_round == 1
    and again.chal_lives == 3
    and mid.chal_round == 1
    and mid.chal_score == 0
    and mid.chal_seed == 42
    and mid.chal_assisted
    and again.chal_assisted
    and !update(init(0), 1, "restart").ok
    and !update(update(init(0), 1, "challenge"), 1, "next").ok
}

## Buttons row is verbatim, state-aware, and labels are exact typed
## commands (no capitalised or dead buttons) in view and layout.
expect {
    Str.contains(layout(init(0), 80, 24), "Buttons: [challenge] [play] [help] [status]")
    and Str.contains(view(update(init(0), 1, "help")), "Buttons: [challenge] [play] [help] [status]")
    and Str.contains(view(update(init(0), 1, "challenge")), "Buttons: [answer")
    and Str.contains(layout(update(init(0), 1, "play"), 80, 24), "Buttons: [greet] [serve] [music] [quiet] [hint] [restart] [quit]")
    and !Str.contains(layout(update(init(0), 1, "challenge"), 80, 24), "[Challenge]")
    and is_escape_free_ascii_78(view(update(init(0), 1, "challenge")))
    and is_escape_free_ascii_78(view(update(init(0), 1, "play")))
}

## Arcade challenge: legacy snapshot (no chal_* fields) restores idle;
## a mid-challenge snapshot round-trips the challenge state.
expect {
    legacy = restore("{\"joins\":3,\"denied\":1,\"counter\":4,\"last_now\":\"9000\",\"requests\":[]}")
    mid = update(update(init(0), 1, "challenge"), 1, "answer 12")
    restored = restore(snapshot(mid))
    legacy.chal_status == 0
    and legacy.chal_round == 0
    and view(legacy) == "lounge joins=3 denied=1 last=9000"
    and update(legacy, 1, "challenge").chal_status == 1
    and restored.chal_status == 1
    and restored.chal_round == 2
    and restored.chal_score == 100
    and restored.chal_seed == 42
    and Str.contains(view(restored), "CHALLENGE level 1 round 2/6")
    and Str.contains(view(restored), "[answer 6]")
    and update(restored, 1, "answer 6").chal_score == 275
}

## Arcade challenge: idle answer/guess error without underflow, quit
## leaves the challenge, and normal commands work afterwards.
expect {
    idle = update(init(0), 1, "answer 12")
    idle_guess = update(init(0), 1, "guess 12")
    quit = update(update(init(0), 1, "challenge"), 1, "quit")
    after = update(quit, 1, "example")
    !idle.ok
    and idle.chal_status == 0
    and idle.chal_round == 0
    and !idle_guess.ok
    and quit.ok
    and quit.chal_status == 0
    and quit.chal_round == 0
    and Str.contains(view(quit), "Left the challenge.")
    and Str.contains(view(quit), "Buttons: [challenge] [restart] [play] [help]")
    and update(quit, 1, "restart").chal_seed == 42
    and view(update(quit, 1, "status")) == "lounge joins=0 denied=0 last="
    and after.joins == 1
    and !update(init(0), 1, "quit").ok
}

## Arcade challenge: play <seed> alias is deterministic, a bad seed or
## a non-numeric answer is an error that costs no life.
expect {
    via_play = update(init(0), 1, "play 7")
    via_challenge = update(init(0), 1, "challenge 7")
    bad_answer = update(via_challenge, 1, "answer soon")
    view(via_play) == view(via_challenge)
    and via_play.chal_seed == 7
    and update(via_play, 1, "answer 16").chal_score == 100
    and !update(init(0), 1, "challenge soon").ok
    and !bad_answer.ok
    and bad_answer.chal_lives == 3
    and bad_answer.chal_round == 1
}

## Button-only play: shift won and lost using only button labels.
expect {
    win = List.fold(["serve", "quiet", "quiet", "serve", "serve", "quiet", "quiet", "serve", "serve", "quiet"], update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    lose = List.fold(["greet", "greet", "greet"], update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    win.game_served == 10
    and Str.contains(view(win), "SHIFT WON")
    and Str.contains(view(win), "grade S")
    and lose.game_patience == 0
    and Str.contains(view(lose), "SHIFT LOST")
    and Str.contains(view(lose), "grade F")
}

## Button-only play: challenge won by tapping the correct answer
## button each round (each label is present before it is used), and
## lost by tapping a wrong answer button three times.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 12")
    m3 = update(m2, 1, "answer 6")
    m4 = update(m3, 1, "answer 48")
    m5 = update(m4, 1, "answer 26")
    m6 = update(m5, 1, "answer 36")
    m7 = update(m6, 1, "answer 118")
    wrong1 = if Str.contains(view(m1), "[answer 4]") { "answer 4" } else { "answer 999" }
    l1 = update(m1, 1, wrong1)
    l2 = update(l1, 1, "answer 999")
    l3 = update(l2, 1, "answer 999")
    Str.contains(view(m1), "[answer 12]")
    and Str.contains(view(m2), "[answer 6]")
    and Str.contains(view(m3), "[answer 48]")
    and Str.contains(view(m4), "[answer 26]")
    and Str.contains(view(m5), "[answer 36]")
    and Str.contains(view(m6), "[answer 118]")
    and m7.chal_status == 2
    and Str.contains(view(m7), "grade S")
    and l1.chal_lives == 2
    and l3.chal_status == 3
    and Str.contains(view(l3), "GAME OVER")
}

## Hints are never free in the shift either: at score 0 the cost is
## debt, repaid from the first points earned.
expect {
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    served = update(hinted, 1, "serve")
    hinted.game_hint
    and hinted.game_score == 0
    and hinted.game_debt == 25
    and Str.contains(view(hinted), "hint-debt 25")
    and served.game_score == 75
    and served.game_debt == 0
    and update(hinted, 1, "hint").game_debt == 25
}

## Games refuse to hijack each other; reset/example refuse mid-game;
## refusals keep the prompt and buttons on screen.
expect {
    chal = update(init(0), 1, "challenge")
    shift = update(init(0), 1, "play")
    !update(chal, 1, "play").ok
    and !update(chal, 1, "challenge").ok
    and !update(chal, 1, "challenge 7").ok
    and update(chal, 1, "challenge").chal_lives == 3
    and !update(shift, 1, "challenge").ok
    and !update(shift, 1, "play").ok
    and !update(chal, 1, "reset").ok
    and !update(shift, 1, "example").ok
    and Str.contains(view(update(chal, 1, "play")), "Buttons: [answer")
    and Str.contains(view(update(shift, 1, "bogus")), "Buttons: [greet]")
    and Str.contains(view(update(chal, 1, "status")), "CHALLENGE level 1 round 1/6")
    and Str.contains(view(update(chal, 1, "help")), "Buttons: [answer")
    and Str.contains(view(update(chal, 0, "{\"cap\":\"time.tick\"}")), "Buttons: [answer")
}

## Case, copied brackets, empty and extra-word inputs all get feedback
## or work; extra words never cost a life.
expect {
    caps = update(init(0), 1, "Challenge")
    bracketed = update(caps, 1, "[answer 12]")
    extra = update(caps, 1, "answer 12 please")
    empty = update(caps, 1, "")
    caps.chal_status == 1
    and bracketed.chal_score == 100
    and bracketed.chal_round == 2
    and !extra.ok
    and extra.chal_lives == 3
    and extra.chal_round == 1
    and !empty.ok
    and Str.contains(view(empty), "Enter a command")
    and update(init(0), 1, "PLAY").game_total == 10
    and !update(init(0), 1, "hint now").ok
}

## Restart after seeing answers replays the same setup but grades at
## most C; quit preserves the setup for restart in both games.
expect {
    lost = update(update(update(update(init(0), 1, "challenge"), 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    replay = List.fold(["answer 12", "answer 6", "answer 48", "answer 26", "answer 36", "answer 118"], update(lost, 1, "restart"), |m, cmd| update(m, 1, cmd))
    quit_shift = update(update(update(init(0), 1, "play"), 1, "serve"), 1, "quit")
    resumed = update(quit_shift, 1, "restart")
    replay.chal_status == 2
    and replay.chal_score == 1775
    and replay.chal_assisted
    and Str.contains(view(replay), "grade C")
    and Str.contains(view(replay), "Replay: grade capped at C.")
    and Str.contains(view(quit_shift), "Buttons: [restart] [play] [challenge] [help]")
    and resumed.game_total == 10
    and resumed.game_round == 1
    and resumed.game_seed == 3
    and resumed.game_assisted
}

## Escalation: shift next keeps growing (12 then 14 guests, target
## rising); challenge level caps at 20 with a notice; init seed is used.
expect {
    shift10 = List.fold(List.repeat(0, 10), update(init(0), 1, "play"), |m, _x| serve_guest(m, guest_want(m)))
    shift12 = List.fold(List.repeat(0, 12), update(shift10, 1, "next"), |m, _x| serve_guest(m, guest_want(m)))
    shift14 = update(shift12, 1, "next")
    capped = update(restore("{\"chal_status\":2,\"chal_round\":6,\"chal_level\":20,\"chal_score\":0,\"chal_lives\":3,\"chal_streak\":1,\"chal_best\":1,\"chal_seed\":10,\"last_game\":2}"), 1, "next")
    shift12.game_total == 12
    and shift14.game_total == 14
    and Str.contains(view(shift14), "GOAL: score 840+")
    and capped.chal_level == 20
    and capped.chal_seed == 111
    and Str.contains(view(capped), "Max level reached")
    and update(init(7), 1, "challenge").chal_seed == 7
    and update(init(7), 1, "play").game_seed == 10
    and update(init(0), 1, "play").game_seed == 3
}

## Forged snapshots are bounded to reachable states: no minted lives,
## score, rounds, levels, patience, or guests; unknown status idles.
expect {
    forged_chal = restore("{\"chal_status\":1,\"chal_round\":99,\"chal_level\":999,\"chal_score\":999999,\"chal_lives\":99,\"chal_streak\":99,\"chal_best\":99,\"chal_seed\":999999999,\"chal_hints\":99,\"chal_debt\":999999,\"last_game\":2}")
    forged_win = restore("{\"chal_status\":2,\"chal_round\":1,\"chal_level\":1,\"chal_score\":999999,\"chal_lives\":0,\"chal_streak\":0,\"chal_best\":0,\"chal_seed\":42,\"last_game\":2}")
    forged_game = restore("{\"game_round\":999,\"game_total\":999,\"game_score\":999999,\"game_streak\":99,\"game_best\":99,\"game_served\":99,\"game_patience\":99,\"game_seed\":999999999,\"game_debt\":999999,\"last_game\":1}")
    bogus = restore("{\"chal_status\":99,\"chal_round\":6,\"chal_level\":20,\"chal_score\":7475,\"chal_lives\":3,\"chal_seed\":42}")
    both = restore("{\"game_round\":1,\"game_total\":10,\"game_patience\":3,\"game_seed\":3,\"chal_status\":1,\"chal_round\":1,\"chal_level\":1,\"chal_lives\":3,\"chal_seed\":42,\"last_game\":2}")
    forged_chal.chal_level == 20
    and forged_chal.chal_round == 6
    and forged_chal.chal_lives == 3
    and forged_chal.chal_score == 7475
    and forged_chal.chal_seed == 99999
    and forged_chal.chal_hints == 3
    and forged_chal.chal_debt == 1260
    and forged_chal.chal_streak == 5
    and Str.contains(view(forged_chal), "Buttons: [answer")
    and forged_win.chal_round == 6
    and forged_win.chal_lives == 1
    and forged_win.chal_score == 1775
    and Str.contains(view(forged_win), "WIN: challenge complete!")
    and forged_game.game_total == 16
    and forged_game.game_round == 17
    and forged_game.game_score == 4600
    and forged_game.game_patience == 3
    and forged_game.game_served == 16
    and forged_game.game_debt == 400
    and bogus.chal_status == 0
    and bogus.chal_score == 0
    and both.chal_status == 1
    and !game_active(both)
}

## Additive snapshot fields round-trip debt/assisted/setup, and a
## first-pass snapshot without them still restores the run.
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    restored = restore(snapshot(hinted))
    first_pass = restore("{\"chal_status\":1,\"chal_round\":2,\"chal_level\":1,\"chal_score\":100,\"chal_lives\":3,\"chal_streak\":1,\"chal_best\":1,\"chal_seed\":42,\"chal_hints\":0}")
    hinted.chal_debt == 30
    and restored.chal_debt == 30
    and restored.chal_hints == 1
    and Str.contains(view(restored), "hint-debt 30")
    and first_pass.chal_status == 1
    and first_pass.chal_debt == 0
    and update(first_pass, 1, "answer 6").chal_score == 275
    and Str.contains(snapshot(hinted), "\"chal_debt\"")
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "challenge")
    saved = snapshot(played)
    loaded = restore(saved)
    initial = snapshot(local_start)
    host_join = update(local_start, 0, join_event)
    participant_join = update(local_start, 1, join_event)
    initial == snapshot({ ..live_start, local_only: Bool.True })
    and view(local_start) == view(live_start)
    and Str.contains(wants(live_start), "time.tick:5000")
    and Str.contains(wants(live_start), "players")
    and update(live_start, 0, join_event).joins == 1
    and snapshot(participant_join) == initial and view(participant_join) == view(local_start)
    and update(local_start, 1, "reset").local_only
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and snapshot(host_join) == initial and view(host_join) == view(local_start)
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and loaded.chal_status == 1 and loaded.chal_seed == 42
}

# Every one-word action rejects trailing arguments without touching play.
expect {
    active = update(init(0), 1, "play")
    verbs = ["restart", "quit", "game", "greet", "serve", "music", "quiet", "hint", "next", "help", "status", "reset", "example", "presets", "compare", "undo", "redo"]
    List.all(verbs, |verb| {
        result = update(active, 1, Str.concat(verb, " extra"))
        !result.ok and Str.contains(result.message, "no extra words") and snapshot(result) == snapshot(active)
    })
    and !update(active, 1, "pin a 1 extra").ok
    and !update(active, 1, "export md extra").ok
    and !update(active, 1, "preset defaults extra").ok
    and !update(active, 1, "history clear extra").ok
}

# --- Shared Primitives integration ------------------------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("lounge", "room", id)

expect {
    u = canonical_item_uri("main")
    u == "id.lounge/v1:room:main"
        and Primitives.normalize_slug_or("lounge item", "fallback") == "lounge-item"
}

# Oracle (R4.10): OptionalCap runtime refusal suppresses refused subscriptions in wants without crashing.
expect {
    m0 = init(1)
    m1 = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:5000\",\"ok\":false,\"error\":\"cap_denied\"}")
    m2 = update(m1, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    Str.contains(wants(m0), "time.tick")
        and !Str.contains(wants(m1), "time.tick")
        and Str.contains(wants(m1), "\"players\"")
        and wants(m2) == "{}"
        and view(m2) != ""
}
