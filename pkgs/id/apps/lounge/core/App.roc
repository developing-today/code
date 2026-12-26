import lib.RocJson
import lib.RocCap
import lib.Line
import util.Workspace

## Platform-agnostic Lounge app: presence, chat.say greetings with full UTF-8
## preservation, time.tick -> time.now polling, workspace history/presets/
## comparison/exports/undo/redo, and total JSON snapshot/restore.

ViewMode : [Status, Lines(List(Str))]

Model : {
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
    chal_status : U64,
    chal_round : U64,
    chal_level : U64,
    chal_score : U64,
    chal_lives : U64,
    chal_streak : U64,
    chal_best : U64,
    chal_seed : U64,
    chal_hints : U64,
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
button_row = "[Challenge] [Hint] [Next] [Help]"
ws_help = "Lounge: challenge [seed] arcade (play <seed> also works), answer|guess <number>, hint, next, restart, quit, [play] host-the-shift game ([greet] [serve] [music] [quiet] [hint]), status, example, reset, preset save|load|del <name>, preset defaults, presets, history [clear], pin a|b [seq], pin clear, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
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
    game_seed: 0,
    game_hint: Bool.False,
    chal_status: 0,
    chal_round: 0,
    chal_level: 0,
    chal_score: 0,
    chal_lives: 0,
    chal_streak: 0,
    chal_best: 0,
    chal_seed: 0,
    chal_hints: 0,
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
update = |model, _pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "{") {
        handle_json_event(model, ev)
    } else if trimmed == "" {
        model
    } else {
        handle_text_command(model, trimmed)
    }
}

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
                    workspace_view: Status,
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
                    workspace_view: Status,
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
                        workspace_view: Status,
                    }
                    if ok { next } else { record_state(next, "denied") }
                } else if answered == "time.now" {
                    last_now = if ok { number_field(field(event, "value"), "now") } else { model.last_now }
                    next = {
                        ..model,
                        cap: RocCap.done(model.cap, id),
                        last_now,
                        workspace_view: Status,
                    }
                    if ok { record_state(next, "tick") } else { next }
                } else {
                    model
                }
            } else {
                model
            }
        }
    }
}


## Host-the-shift game: 10 guests arrive one at a time, each wanting one
## of greet / serve / music / quiet (clued by their line). Match it for
## 100 + streak bonus; a miss costs patience (3 misses end the shift
## early). [hint] names the want for 25. Score 600+ wins; [next] is a
## busier 12-guest shift.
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
guest_want = |m| (m.game_seed * 31 + m.game_round * 17 + m.game_round * m.game_round * 7) % 4

guest_name : Model -> Str
guest_name = |m| List.get(guest_names, (m.game_seed + m.game_round * 5) % List.len(guest_names)) ?? "Guest"

game_grade : U64 -> Str
game_grade = |score| if score >= 1200 { "S" } else if score >= 900 { "A" } else if score >= 600 { "B" } else if score >= 350 { "C" } else { "D" }

game_prompt : Model -> Str
game_prompt = |m| {
    clue = List.get(guest_clues, guest_want(m)) ?? ""
    hint = if m.game_hint { " Hint: they want ${List.get(want_names, guest_want(m)) ?? ""}." } else { "" }
    danger = if m.game_patience == 1 { " DANGER: one more miss ends the shift." } else { "" }
    "SHIFT guest ${m.game_round.to_str()}/${m.game_total.to_str()} score ${m.game_score.to_str()} streak ${m.game_streak.to_str()} patience ${m.game_patience.to_str()} (600 wins).\n${guest_name(m)} ${clue}.${hint}${danger}\n[greet] [serve] [music] [quiet] [hint]\n${button_row}"
}

start_game : Model -> Model
start_game = |model| {
    busier = model.game_total >= 10 and model.game_round > model.game_total
    total = if busier { 12 } else { 10 }
    seed = model.game_seed + model.joins + model.game_score + 3
    ready = { ..model, game_round: 1, game_total: total, game_score: 0, game_streak: 0, game_best: 0, game_served: 0, game_patience: 3, game_seed: seed, game_hint: Bool.False, ok: Bool.True }
    { ..ready, workspace_view: Lines([game_prompt(ready)]), message: "Shift started: read each guest and pick what they want." }
}

game_hint_cmd : Model -> Model
game_hint_cmd = |model| {
    if !game_active(model) {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Enter play to start a shift first." }
    } else if model.game_hint {
        { ..model, workspace_view: Lines([game_prompt(model)]), ok: Bool.True, message: "" }
    } else {
        next = { ..model, game_hint: Bool.True, game_score: if model.game_score >= 25 { model.game_score - 25 } else { 0 } }
        { ..next, workspace_view: Lines([game_prompt(next)]), ok: Bool.True, message: "Hint (-25)." }
    }
}

serve_guest : Model, U64 -> Model
serve_guest = |model, action| {
    if !game_active(model) {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Enter play to start a shift first." }
    } else {
        want = guest_want(model)
        hit = action == want
        streak = if hit { model.game_streak + 1 } else { 0 }
        points = if hit { 100 + model.game_streak * 25 } else { 0 }
        patience = if hit { model.game_patience } else if model.game_patience > 0 { model.game_patience - 1 } else { 0 }
        verdict = if hit {
            "${guest_name(model)} is delighted (+${points.to_str()})."
        } else {
            "${guest_name(model)} wanted ${List.get(want_names, want) ?? ""}; patience drops to ${patience.to_str()}."
        }
        advanced = {
            ..model,
            game_score: model.game_score + points,
            game_streak: streak,
            game_best: if streak > model.game_best { streak } else { model.game_best },
            game_served: model.game_served + (if hit { 1 } else { 0 }),
            game_patience: patience,
            game_hint: Bool.False,
            ok: Bool.True,
        }
        if patience == 0 or model.game_round >= model.game_total {
            done = { ..advanced, game_round: model.game_total + 1 }
            result = if done.game_score >= 600 { "SHIFT WON" } else { "SHIFT LOST" }
            { ..done, workspace_view: Lines([verdict, "${result}: score ${done.game_score.to_str()} grade ${game_grade(done.game_score)}, ${done.game_served.to_str()} delighted, best streak ${done.game_best.to_str()}.", "[next] busier shift [play] new shift"]), message: "" }
        } else {
            ready = { ..advanced, game_round: model.game_round + 1 }
            { ..ready, workspace_view: Lines(["${verdict}", game_prompt(ready)]), message: "" }
        }
    }
}

## Arcade challenge: 6 escalating lounge-arithmetic rounds (joins, denied
## greetings, snacks, 5-second clock ticks, hosts, final rush), fully
## deterministic from the seed (default 42). Finish all 6 rounds before
## 3 lives run out to WIN; a wrong answer names both answers, costs a
## life, and advances. Points escalate 100/150/200/250/300/400 plus
## 25 per current streak (perfect run: 1775). Hints escalate in cost
## and detail: 30 (operation), 60 (formula), 120 (answer range).
## chal_status: 0 idle, 1 running, 2 won, 3 game over. [next] after a
## finished run starts the next level (bigger numbers, +50/round);
## [restart] replays the same seed/level; [quit] leaves the challenge.
## Plain [play] stays the host-the-shift game above; [play <seed>] is
## the challenge alias, and hint/next dispatch here only while a
## challenge is running or finished, preserving the shift commands.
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

chal_level_extra : Model -> U64
chal_level_extra = |m| if m.chal_level == 0 { 0 } else { m.chal_level - 1 }

chal_a : Model -> U64
chal_a = |m| 3 + ((m.chal_seed * 7 + m.chal_round * 11 + m.chal_round * m.chal_round * 3 + m.chal_level * 5) % 10) + chal_level_extra(m) * 2

chal_b : Model -> U64
chal_b = |m| 2 + ((m.chal_seed * 3 + m.chal_round * 7 + m.chal_round * m.chal_round * 5 + m.chal_level * 2) % 8) + chal_level_extra(m)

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

chal_prompt : Model -> Str
chal_prompt = |m| {
    danger = if m.chal_lives == 1 { "\nDANGER: one life left - one more wrong answer ends the run!" } else { "" }
    "CHALLENGE level ${m.chal_level.to_str()} round ${m.chal_round.to_str()}/${chal_total.to_str()} score ${m.chal_score.to_str()} lives ${m.chal_lives.to_str()} streak ${m.chal_streak.to_str()}\nGoal: finish ${chal_total.to_str()} rounds before your lives run out.\n${chal_question(m)}${danger}${chal_hint_text(m)}\nanswer <number> (or guess <number>); hint costs 30, then 60, then 120.\n${button_row}"
}

start_challenge : Model, U64, U64 -> Model
start_challenge = |model, seed, level| {
    ready = {
        ..model,
        chal_status: 1,
        chal_round: 1,
        chal_level: if level == 0 { 1 } else { level },
        chal_score: 0,
        chal_lives: 3,
        chal_streak: 0,
        chal_best: 0,
        chal_seed: seed % 100000,
        chal_hints: 0,
        ok: Bool.True,
    }
    { ..ready, workspace_view: Lines([chal_prompt(ready)]), message: "Challenge started: finish ${chal_total.to_str()} rounds before your 3 lives run out." }
}

start_challenge_cmd : Model, Str -> Model
start_challenge_cmd = |model, seed_str| match U64.from_str(seed_str) {
    Ok(seed) => start_challenge(model, seed, 1)
    Err(_) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Use: challenge [seed] with a whole-number seed, like challenge 42." }
}

chal_hint_cmd : Model -> Model
chal_hint_cmd = |model| {
    if model.chal_hints >= 3 {
        { ..model, workspace_view: Lines([chal_prompt(model)]), ok: Bool.True, message: "No more hints this round." }
    } else {
        cost = match model.chal_hints {
            0 => 30
            1 => 60
            _ => 120
        }
        next = { ..model, chal_hints: model.chal_hints + 1, chal_score: if model.chal_score >= cost { model.chal_score - cost } else { 0 } }
        { ..next, workspace_view: Lines([chal_prompt(next)]), ok: Bool.True, message: "Hint ${next.chal_hints.to_str()} (-${cost.to_str()})." }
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

chal_answer_cmd : Model, Str -> Model
chal_answer_cmd = |model, value_str| {
    if model.chal_status != 1 {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "No challenge running. Enter challenge to start one." }
    } else {
        match U64.from_str(value_str) {
            Err(_) => { ..model, workspace_view: Lines([chal_prompt(model)]), ok: Bool.False, message: "Answer with a whole number, like answer 12." }
            Ok(value) => {
                correct = chal_answer_value(model)
                hit = value == correct
                points = if hit { chal_base_points(model.chal_round) + chal_level_extra(model) * 50 + model.chal_streak * 25 } else { 0 }
                streak = if hit { model.chal_streak + 1 } else { 0 }
                lives = if hit { model.chal_lives } else if model.chal_lives > 0 { model.chal_lives - 1 } else { 0 }
                verdict = if hit {
                    "Correct: ${value.to_str()} (+${points.to_str()} points)."
                } else {
                    "Wrong: you answered ${value.to_str()}; correct answer was ${correct.to_str()}. Lives left: ${lives.to_str()}."
                }
                advanced = {
                    ..model,
                    chal_score: model.chal_score + points,
                    chal_lives: lives,
                    chal_streak: streak,
                    chal_best: if streak > model.chal_best { streak } else { model.chal_best },
                    chal_hints: 0,
                    ok: Bool.True,
                }
                if lives == 0 {
                    done = { ..advanced, chal_status: 3 }
                    { ..done, workspace_view: Lines([verdict, "GAME OVER: out of lives on round ${done.chal_round.to_str()}/${chal_total.to_str()}. Final score ${done.chal_score.to_str()}, best streak ${done.chal_best.to_str()}.", "[next] harder level [restart] same seed [quit] leave", button_row]), message: "" }
                } else if model.chal_round >= chal_total {
                    done = { ..advanced, chal_status: 2 }
                    { ..done, workspace_view: Lines([verdict, "WIN: challenge complete! Final score ${done.chal_score.to_str()}, lives left ${done.chal_lives.to_str()}, best streak ${done.chal_best.to_str()}.", "[next] harder level [restart] same seed [quit] leave", button_row]), message: "" }
                } else {
                    ready = { ..advanced, chal_round: model.chal_round + 1 }
                    { ..ready, workspace_view: Lines([verdict, chal_prompt(ready)]), message: "" }
                }
            }
        }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.chal_status == 1 {
        chal_hint_cmd(model)
    } else if model.chal_status != 0 and !game_active(model) {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Challenge finished. Enter next for a harder level, restart, or quit." }
    } else {
        game_hint_cmd(model)
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.chal_status == 2 or model.chal_status == 3 {
        start_challenge(model, model.chal_seed + 101, model.chal_level + 1)
    } else if model.chal_status == 1 {
        { ..model, workspace_view: Lines([chal_prompt(model)]), ok: Bool.False, message: "Finish this challenge first, or quit to leave it." }
    } else if model.game_round > model.game_total and model.game_total > 0 {
        start_game(model)
    } else {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Finish the shift first, or enter play to start one." }
    }
}

restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.chal_status != 0 {
        start_challenge(model, model.chal_seed, model.chal_level)
    } else {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "No challenge to restart. Enter challenge to start one." }
    }
}

quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.chal_status != 0 {
        { ..model, chal_status: 0, chal_round: 0, chal_hints: 0, workspace_view: Status, ok: Bool.True, message: "Left the challenge. Score was ${model.chal_score.to_str()}." }
    } else if game_active(model) {
        { ..model, game_round: model.game_total + 1, workspace_view: Status, ok: Bool.True, message: "Left the shift." }
    } else {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Nothing to quit. Enter challenge or play to start a game." }
    }
}

handle_text_command : Model, Str -> Model
handle_text_command = |model, trimmed| {
    if Str.count_utf8_bytes(trimmed) > 512 {
        { ..model, ok: Bool.False, message: "Command too long (max 512 UTF-8 bytes)." }
    } else if Str.contains(trimmed, "\n") or Str.contains(trimmed, "\r") {
        { ..model, ok: Bool.False, message: "Enter one command per line." }
    } else {
        words = List.drop_if(Str.split_on(trimmed, " "), |w| w == "")
        match words {
            ["challenge"] => start_challenge(model, 42, 1)
            ["challenge", seed_str] => start_challenge_cmd(model, seed_str)
            ["challenge", ..] => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Use: challenge [seed]" }
            ["answer", value_str] => chal_answer_cmd(model, value_str)
            ["guess", value_str] => chal_answer_cmd(model, value_str)
            ["answer", ..] => chal_answer_cmd(model, "")
            ["guess", ..] => chal_answer_cmd(model, "")
            ["restart"] => restart_cmd(model)
            ["quit"] => quit_cmd(model)
            ["play"] => start_game(model)
            ["play", "challenge"] => start_challenge(model, 42, 1)
            ["play", seed_str] => start_challenge_cmd(model, seed_str)
            ["game"] => start_game(model)
            ["greet"] => serve_guest(model, 0)
            ["serve"] => serve_guest(model, 1)
            ["music"] => serve_guest(model, 2)
            ["quiet"] => serve_guest(model, 3)
            ["hint"] => hint_cmd(model)
            ["next"] => next_cmd(model)
            ["help"] => { ..model, workspace_view: Lines([ws_help, button_row]), ok: Bool.True, message: "JSON events: players/joined, time.tick, result." }
            ["status"] => { ..model, workspace_view: Status, ok: Bool.True, message: "" }
            ["reset"] => init(0)
            ["example"] => apply_example(model)
            ["preset", "save", ..] => save_preset(model, join_from(words, 2))
            ["preset", "load", ..] => load_preset(model, join_from(words, 2))
            ["preset", "del", ..] => delete_preset(model, join_from(words, 2))
            ["preset", "defaults"] => load_default_presets(model)
            ["preset", ..] => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Use: preset save|load|del <name> | preset defaults" }
            ["presets"] => show_presets(model)
            ["history"] => show_history(model)
            ["history", "clear"] => { ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." }
            ["history", ..] => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Use: history | history clear" }
            ["pin", "a"] => pin_current(model, SlotA)
            ["pin", "b"] => pin_current(model, SlotB)
            ["pin", "a", seq_str] => pin_by_seq(model, SlotA, seq_str)
            ["pin", "b", seq_str] => pin_by_seq(model, SlotB, seq_str)
            ["pin", "clear"] => { ..model, workspace: Workspace.clear_slots(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared comparison slots." }
            ["pin", ..] => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Use: pin a|b [seq] | pin clear" }
            ["compare"] => show_compare(model)
            ["undo"] => do_undo(model)
            ["redo"] => do_redo(model)
            ["export", "csv"] => export_workspace(model, Csv)
            ["export", "md"] => export_workspace(model, Md)
            ["export", "json"] => export_workspace(model, Json)
            ["export", "graph"] => export_workspace(model, Graph)
            ["export", ..] => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Use: export csv | export md | export json | export graph" }
            _ => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Unknown command. Use help, or play to host a shift." }
        }
    }
}

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

arg : List(Str), U64 -> Str
arg = |parts, index| List.get(parts, index) ?? ""

apply_example : Model -> Model
apply_example = |model| {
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
    { ..model, workspace: next_ws, workspace_view: Lines(rows), ok: Bool.True, message: "Loaded ${List.len(featured_presets).to_str()} featured presets." }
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
    {
        ..model,
        joins: parsed.joins,
        denied: parsed.denied,
        last_now: parsed.last_now,
        workspace: next_ws,
        workspace_view: Status,
        ok: Bool.True,
        message: msg,
    }
}

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    input = status_input(model.joins, model.denied, model.last_now)
    summary = status_summary(model.joins, model.denied, model.last_now)
    match Workspace.save_preset(model.workspace, raw_name, input, summary) {
        Err(EmptyPresetName) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
        Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Lines([]), ok: Bool.True, message: "Saved preset \"${name}\"." }
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Enter a preset name. Try: preset del <name>" }
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Lines([]), ok: Bool.True, message: "Deleted preset \"${name}\"." }
        }
    }
}

show_presets : Model -> Model
show_presets = |model| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name> | preset defaults" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.summary}")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${List.len(saved).to_str()} preset(s)." }
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "History is empty." }
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.summary}")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${count.to_str()} history entry/entries (newest first)." }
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
    { ..model, workspace: next_ws, workspace_view: Lines([]), ok: Bool.True, message: "Pinned slot ${slot_label}: ${summary}." }
}

pin_by_seq : Model, [SlotA, SlotB], Str -> Model
pin_by_seq = |model, slot, seq_str| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match U64.from_str(seq_str) {
        Err(_) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Enter a numeric history sequence, like pin a 1." }
        Ok(seq) => match Workspace.pin_recent(model.workspace, slot, seq) {
            Err(HistoryEntryNotFound) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Lines([]), ok: Bool.True, message: "Pinned history #${seq.to_str()} to slot ${slot_label}." }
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
    (Empty, Empty) => { ..model, workspace_view: Lines([]), ok: Bool.True, message: "Both comparison slots are empty. Use: pin a and pin b" }
    (Pinned(a), Empty) => {
        out = ["Slot A: ${a.summary}", "Slot B: (empty)"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot B with: pin b" }
    }
    (Empty, Pinned(b)) => {
        out = ["Slot A: (empty)", "Slot B: ${b.summary}"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot A with: pin a" }
    }
    (Pinned(a), Pinned(b)) => {
        pa = parse_status_input(a.input)
        pb = parse_status_input(b.input)
        out = [
            "Slot A: ${a.summary}",
            "Slot B: ${b.summary}",
            "Delta (B-A): joins ${signed_delta(pa.joins, pb.joins)} denied ${signed_delta(pa.denied, pb.denied)}",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Comparing slot A and slot B." }
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Undid lounge state.")
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, workspace_view: Lines([]), ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Redid lounge state.")
}

export_workspace : Model, [Csv, Md, Json, Graph] -> Model
export_workspace = |model, format| match format {
    Csv => {
        text = Workspace.to_csv(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as CSV." }
    }
    Md => {
        text = Workspace.to_markdown(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as Markdown." }
    }
    Json => {
        text = Workspace.to_json(model.workspace)
        { ..model, workspace_view: Lines([text]), ok: Bool.True, message: "Exported workspace as JSON." }
    }
    Graph => {
        text = Workspace.to_graph_records(model.workspace, app_id)
        if text == "" {
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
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
            all = List.concat(List.prepend(extra, header), footer)
            to_ascii_view(Str.join_with(all, "\n"), max_ascii_cols)
        }
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    text = view(model)
    if Str.contains(text, button_row) {
        text
    } else {
        "${text}\n${button_row}"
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
    ]),
)

wants : Model -> Str
wants = |model| encode_or_crash(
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
snapshot = |model| encode_or_crash(
    RocJson.Object([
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
        { key: "chal_status", value: RocJson.Number(model.chal_status.to_str()) },
        { key: "chal_round", value: RocJson.Number(model.chal_round.to_str()) },
        { key: "chal_level", value: RocJson.Number(model.chal_level.to_str()) },
        { key: "chal_score", value: RocJson.Number(model.chal_score.to_str()) },
        { key: "chal_lives", value: RocJson.Number(model.chal_lives.to_str()) },
        { key: "chal_streak", value: RocJson.Number(model.chal_streak.to_str()) },
        { key: "chal_best", value: RocJson.Number(model.chal_best.to_str()) },
        { key: "chal_seed", value: RocJson.Number(model.chal_seed.to_str()) },
        { key: "chal_hints", value: RocJson.Number(model.chal_hints.to_str()) },
        { key: "slot_a", value: encode_slot_json(model.workspace.slot_a) },
        { key: "slot_b", value: encode_slot_json(model.workspace.slot_b) },
    ]),
)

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
            {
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
                chal_status: num_of(number_field(doc, "chal_status")),
                chal_round: num_of(number_field(doc, "chal_round")),
                chal_level: num_of(number_field(doc, "chal_level")),
                chal_score: num_of(number_field(doc, "chal_score")),
                chal_lives: num_of(number_field(doc, "chal_lives")),
                chal_streak: num_of(number_field(doc, "chal_streak")),
                chal_best: num_of(number_field(doc, "chal_best")),
                chal_seed: num_of(number_field(doc, "chal_seed")),
                chal_hints: num_of(number_field(doc, "chal_hints")),
            }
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
    and Str.contains(view(m1), "[greet]")
    and Str.contains(view(m1), "SHIFT guest 1/10")
    and !update(init(0), 1, "greet").ok
    and !update(init(0), 1, "bogus-command").ok
}
expect {
    done = List.fold(List.repeat(0, 10), update(init(0), 1, "play"), |m, _x| serve_guest(m, guest_want(m)))
    done.game_served == 10
    and done.game_score >= 600
    and Str.contains(view(done), "SHIFT WON")
    and Str.contains(view(done), "grade")
    and !game_active(done)
    and update(done, 1, "next").game_total == 12
    and restore(snapshot(done)).game_score == done.game_score
}
expect {
    # Three misses exhaust patience and end the shift early.
    miss = |m| serve_guest(m, (guest_want(m) + 1) % 4)
    done = miss(miss(miss(update(init(0), 1, "play"))))
    done.game_patience == 0
    and !game_active(done)
    and Str.contains(view(done), "SHIFT LOST")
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
    and Str.contains(view(m1), "Goal: finish 6 rounds")
    and m7.chal_status == 2
    and m7.chal_score == 1775
    and m7.chal_lives == 3
    and m7.chal_streak == 6
    and m7.chal_best == 6
    and Str.contains(view(m7), "WIN: challenge complete!")
    and Str.contains(view(m7), "Final score 1775")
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
    and Str.contains(view(m4), "correct answer was 48")
}

## Arcade challenge: hints escalate 30, then 60, then 120 (floored at 0).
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
    and Str.contains(view(h3), "Hint 3 (-120): the answer is from 0 to 9")
    and update(h3, 1, "hint").chal_score == 0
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
    and !update(init(0), 1, "restart").ok
    and !update(update(init(0), 1, "challenge"), 1, "next").ok
}

## Arcade challenge: declared button row in layout and in view text.
expect {
    Str.contains(layout(init(0), 80, 24), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(update(init(0), 1, "help")), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(update(init(0), 1, "challenge")), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(layout(update(init(0), 1, "play"), 80, 24), "[Challenge] [Hint] [Next] [Help]")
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
