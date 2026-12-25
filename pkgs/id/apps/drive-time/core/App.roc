import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import util.WorkspaceView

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
panel = |model| { app_id, title, lines: List.concat(lines(model), [buttons]), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, full_help, { reset: init, example, apply: run_words })

## Challenge commands are matched case-insensitively before the workspace
## and calculator, so arcade play never disturbs a saved calculation.
## Plain numbers are answers only while a challenge is on screen.
run_words : Model, List(Str) -> Model
run_words = |model, raw_words| {
    words = normalize_words(raw_words)
    word = Commands.arg(words, 0)
    single = List.len(words) == 1
    if single and List.contains(challenge_aliases, word) {
        start_challenge(model)
    } else if single and List.contains(next_aliases, word) {
        next_challenge(model)
    } else if single and List.contains(hint_aliases, word) {
        hint_challenge(model)
    } else if single and List.contains(help_aliases, word) {
        { ..model, ok: Bool.True, workspace_view: Calc, message: full_help }
    } else if single and List.contains(reset_aliases, word) {
        init(model.seed)
    } else if single and List.contains(quit_aliases, word) {
        quit_challenge(model)
    } else if single and List.contains(undo_aliases, word) and challenge_undoable(model) {
        undo_challenge(model)
    } else if is_guess(model, words) {
        answer_challenge(model, guess_value(words))
    } else {
        match handle_workspace(model, words) {
            Handled(next) => next
            NotWorkspace => apply(model, words)
        }
    }
}

ViewMode : [Calc, Lines(List(Str))]

ChallengePhase : [Playing, Won, Lost]

ChallengeState : {
    round : U64,
    variant : U64,
    score : I64,
    streak : U64,
    tries : U64,
    answer : U64,
    goal : Str,
    hint : Str,
    hint_used : Bool,
    phase : ChallengePhase,
    grade : Str,
}

Challenge : [Off, On(ChallengeState)]

ChallengeUndo : [NoUndo, UndoTo(Challenge)]

Model : {
    depart : U64,
    miles : U64,
    speed : U64,
    stops : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    seed : U64,
    challenge : Challenge,
    challenge_undo : ChallengeUndo,
}

title = "Drive Time"
app_id = "drive-time"
history_cap = 32
buttons = "[Challenge] [Hint] [Next] [Undo] [Reset] [Help]"
help = "Enter departure, miles, average mph and stop minutes. Try drive 22:15 180 60 30. Or type challenge for arcade mode."
challenge_help = "Challenge: challenge/play starts a round; answer with a plain number (3 tries, correct = 100 + streak bonus, hint = -25); next banks your score into a harder round, undo takes back the last challenge move, reset clears the app, help shows this. Aliases: start/game, skip, clue, back, restart, quit."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
full_help = "Use a 24-hour clock. Round stops to whole minutes and use 0 for a nonstop trip. ${help} ${challenge_help} ${ws_help}"
challenge_aliases = ["challenge", "play", "start", "game", "arcade", "quiz", "race"]
next_aliases = ["next", "skip", "continue"]
hint_aliases = ["hint", "clue"]
undo_aliases = ["undo", "back"]
reset_aliases = ["reset", "restart"]
help_aliases = ["help", "?", "h", "commands", "menu"]
quit_aliases = ["quit", "exit", "stop"]

init : U64 -> Model
init = |seed| {
    depart: 0,
    miles: 0,
    speed: 0,
    stops: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
    seed,
    challenge: Off,
    challenge_undo: NoUndo,
}

lower_word : Str -> Str
lower_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Lowercase only command words; preset names keep their spelling.
normalize_words : List(Str) -> List(Str)
normalize_words = |words| {
    first = lower_word(Commands.arg(words, 0))
    if List.len(words) == 0 {
        words
    } else if List.len(words) >= 2 and List.contains(["preset", "history", "pin", "export"], first) {
        List.concat([first, lower_word(Commands.arg(words, 1))], List.drop_first(words, 2))
    } else {
        List.concat([first], List.drop_first(words, 1))
    }
}

challenge_active : Model -> Bool
challenge_active = |model| match model.challenge {
    On(_) => Bool.True
    Off => Bool.False
}

challenge_undoable : Model -> Bool
challenge_undoable = |model| match model.challenge_undo {
    UndoTo(_) => Bool.True
    NoUndo => Bool.False
}

is_number : Str -> Bool
is_number = |word| word != "" and List.len(Str.to_utf8(word)) <= 9 and List.all(Str.to_utf8(word), |b| b >= 48 and b <= 57)

is_guess : Model, List(Str) -> Bool
is_guess = |model, words|
    challenge_active(model)
    and ((List.len(words) == 1 and is_number(Commands.arg(words, 0)))
        or (List.len(words) == 2 and List.contains(["answer", "guess"], Commands.arg(words, 0)) and is_number(Commands.arg(words, 1))))

guess_value : List(Str) -> U64
guess_value = |words| if List.len(words) == 1 { Portions.amount(Commands.arg(words, 0), 0) } else { Portions.amount(Commands.arg(words, 1), 0) }

## Seeded, deterministic rounds from the app's own math, rotating
## driving minutes -> total minutes -> arrival minute of day. Later
## rounds drive further with longer stops; a retry variant re-rolls
## the numbers so a revealed answer cannot simply be replayed.
make_question : U64, U64, U64, I64, U64 -> ChallengeState
make_question = |seed, round, variant, score, streak| {
    kind = (round - 1) % 3
    spin = seed % 97 + variant * 13
    speed = 30 + 10 * ((spin + round) % 4)
    raw_base = 1 + (round - 1) / 3
    base = if raw_base > 8 { 8 } else { raw_base }
    extra = 10 * ((spin + round * 2) % 4)
    miles = speed * (base + 1) + extra
    driving = (miles * 60 + speed - 1) / speed
    stops = 10 + 5 * ((spin + round) % 4) + 5 * (base - 1)
    depart = ((spin + round * 5) % 24) * 60 + 15 * ((spin + round) % 4)
    total = driving + stops
    answer = if kind == 0 { driving } else if kind == 1 { total } else { (depart + total) % 1440 }
    goal =
        if kind == 0 {
            "Goal: Driving minutes: ${miles.to_str()} miles at ${speed.to_str()} mph. Plain number."
        } else if kind == 1 {
            "Goal: Total minutes: ${miles.to_str()} miles at ${speed.to_str()} mph + ${stops.to_str()} stop min."
        } else {
            "Goal: Arrival minute of day: depart ${time_text(depart)}, ${miles.to_str()} mi, ${speed.to_str()} mph, ${stops.to_str()} stop min."
        }
    low = answer - answer / 4
    high = answer + answer / 4 + 5
    range = "between ${low.to_str()} and ${high.to_str()}"
    hint =
        if kind == 0 {
            "Hint: miles / mph x 60, round up; ${range}."
        } else if kind == 1 {
            "Hint: driving minutes (round up) + stops; ${range}."
        } else {
            "Hint: depart minute + driving + stops, wrap at 1440; ${range}."
        }
    { round, variant, score, streak, tries: 3, answer, goal, hint, hint_used: Bool.False, phase: Playing, grade: "" }
}

with_challenge : Model, Challenge, Str -> Model
with_challenge = |model, next, msg| { ..model, challenge: next, challenge_undo: UndoTo(model.challenge), workspace_view: Calc, ok: Bool.True, message: msg }

start_challenge : Model -> Model
start_challenge = |model| {
    state = make_question(model.seed, 1, 0, 0, 0)
    with_challenge(model, On(state), "Challenge started! Round 1, 3 tries, score 0. Answer with a plain number; hint costs 25.")
}

next_challenge : Model -> Model
next_challenge = |model| match model.challenge {
    Off => start_challenge(model)
    On(state) => match state.phase {
        Won => {
            next_state = make_question(model.seed, state.round + 1, 0, state.score, state.streak)
            with_challenge(model, On(next_state), "Score banked: ${state.score.to_str()}. Round ${next_state.round.to_str()} is harder - 3 tries. Answer with a plain number.")
        }
        Lost => {
            retry = make_question(model.seed, state.round, state.variant + 1, state.score, 0)
            with_challenge(model, On(retry), "Retry round ${state.round.to_str()} with a new question; score kept at ${state.score.to_str()}. 3 tries.")
        }
        Playing => {
            skipped = make_question(model.seed, state.round + 1, 0, state.score, 0)
            with_challenge(model, On(skipped), "Skipped - answer was ${state.answer.to_str()}. Streak reset. Round ${skipped.round.to_str()} is harder - 3 tries.")
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| match model.challenge {
    Off => { ..model, ok: Bool.True, message: "No challenge yet - type challenge to start a round." }
    On(state) => match state.phase {
        Won => { ..model, ok: Bool.True, workspace_view: Calc, message: "Round already won - type next for a harder round." }
        Lost => { ..model, ok: Bool.True, workspace_view: Calc, message: "Round already lost - type next to retry it." }
        Playing =>
            if state.hint_used {
                { ..model, ok: Bool.True, workspace_view: Calc, message: "${state.hint} (already paid for; score ${state.score.to_str()})" }
            } else {
                next_state = { ..state, score: state.score - 25, hint_used: Bool.True }
                with_challenge(model, On(next_state), "${state.hint} (-25) Score: ${next_state.score.to_str()}")
            }
    }
}

win_grade : ChallengeState -> Str
win_grade = |state| if state.tries == 3 and !state.hint_used { "S" } else if state.tries >= 2 { "A" } else { "B" }

lose_grade : ChallengeState -> Str
lose_grade = |state|
    if state.round >= 6 or state.score >= 500 { "B" }
    else if state.round >= 3 or state.score >= 200 { "C" }
    else if state.score > 0 { "D" }
    else { "F" }

answer_challenge : Model, U64 -> Model
answer_challenge = |model, guess| match model.challenge {
    Off => model
    On(state) => match state.phase {
        Won => { ..model, ok: Bool.True, workspace_view: Calc, message: "Round already won - type next for a harder round." }
        Lost => { ..model, ok: Bool.True, workspace_view: Calc, message: "Round already lost - type next to retry it." }
        Playing =>
            if guess == state.answer {
                bonus = state.streak.to_i64_wrap() * 5
                gain = 100 + bonus
                grade = win_grade(state)
                next_state = { ..state, score: state.score + gain, streak: state.streak + 1, phase: Won, grade }
                with_challenge(model, On(next_state), "Correct! +${gain.to_str()} (100 + streak bonus ${bonus.to_str()}). Round ${state.round.to_str()} won - Grade ${grade}. Score banked: ${next_state.score.to_str()}. Type next for a harder round.")
            } else {
                direction = if guess > state.answer { "Too high" } else { "Too low" }
                tries_left = state.tries - 1
                if tries_left == 0 {
                    grade = lose_grade(state)
                    next_state = { ..state, tries: 0, streak: 0, phase: Lost, grade }
                    with_challenge(model, On(next_state), "${direction} - out of tries. Round ${state.round.to_str()} lost - Grade ${grade}. Answer was ${state.answer.to_str()}. Final score: ${state.score.to_str()}. Type next to retry or challenge to restart.")
                } else {
                    danger = if tries_left == 1 { " DANGER: last try!" } else { "" }
                    next_state = { ..state, tries: tries_left, streak: 0 }
                    with_challenge(model, On(next_state), "${direction}. ${tries_left.to_str()} tries left.${danger}")
                }
            }
    }
}

undo_challenge : Model -> Model
undo_challenge = |model| match model.challenge_undo {
    UndoTo(prev) => { ..model, challenge: prev, challenge_undo: NoUndo, workspace_view: Calc, ok: Bool.True, message: "Undone - back to the previous challenge state. Score and tries restored." }
    NoUndo => model
}

quit_challenge : Model -> Model
quit_challenge = |model| match model.challenge {
    Off => { ..model, ok: Bool.True, message: "No challenge running. ${help}" }
    On(state) => with_challenge(model, Off, "Challenge over. Final score: ${state.score.to_str()} after round ${state.round.to_str()}. Calculator unchanged; type challenge to play again.")
}

challenge_lines : ChallengeState -> List(Str)
challenge_lines = |state| {
    phase_text = match state.phase {
        Playing => "Playing"
        Won => "Won"
        Lost => "Lost"
    }
    danger = if state.phase == Playing and state.tries == 1 { "  DANGER: last try!" } else { "" }
    hint_line = if state.hint_used { state.hint } else { "Hint available: type hint (-25 points)." }
    status = match state.phase {
        Playing => "Answer with a plain number, or type next to skip."
        Won => "Won - Grade ${state.grade}. Score banked; type next for harder."
        Lost => "Lost - Grade ${state.grade}. Answer was ${state.answer.to_str()}; type next to retry."
    }
    [
        "Challenge Round ${state.round.to_str()} - ${phase_text}",
        "Challenge Score: ${state.score.to_str()}  Streak: ${state.streak.to_str()}  Tries: ${state.tries.to_str()}/3${danger}",
        state.goal,
        hint_line,
        status,
    ]
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, depart: 0, miles: 0, speed: 0, stops: 0 }

example : Model -> Model
example = |model| apply(model, ["drive", "22:15", "180", "60", "30"])

clock : Str -> U64
clock = |text| {
    parts = Str.split_on(text, ":")
    hh = Commands.arg(parts, 0)
    mm = Commands.arg(parts, 1)
    hour = Portions.amount(hh, 0)
    minute = Portions.amount(mm, 0)
    if List.len(parts) != 2 or Str.count_utf8_bytes(hh) != 2 or Str.count_utf8_bytes(mm) != 2 or hour > 23 or minute > 59 {
        Portions.invalid
    } else {
        hour * 60 + minute
    }
}

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    depart = clock(Commands.arg(words, 1))
    miles = Portions.amount(Commands.arg(words, 2), 2)
    speed = Portions.amount(Commands.arg(words, 3), 2)
    stops = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "drive" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if depart == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a departure time from 00:00 to 23:59." }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "Enter 0.01 to 99999.99 miles." }
    } else if speed < 100 or speed > 99999 {
        { ..model, ok: Bool.False, message: "Enter an average speed from 1 to 999.99 mph." }
    } else if stops > 1440 {
        { ..model, ok: Bool.False, message: "Use whole stop minutes from 0 to 1440." }
    } else {
        { ..model, depart, miles, speed, stops, ok: Bool.True, message: "Rounds up to the next minute. Uses the departure time zone without clock changes." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot_body(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot: snapshot_body, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    base = { ..reset_fields(model), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else {
        loaded = parse_calc(base, Str.split_on(input, " "))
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

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

time_text : U64 -> Str
time_text = |n| "${RocText.zero_pad(n / 60, 2)}:${RocText.zero_pad(n % 60, 2)}"

duration : U64 -> Str
duration = |n| "${(n / 60).to_str()} h ${(n % 60).to_str()} min"

day_text : U64 -> Str
day_text = |n|
    if n == 0 { "same day" }
    else if n == 1 { "next day" }
    else { "${n.to_str()} days later" }

## The distance and speed have the same scale. Count full days before
## taking the clock remainder so trips longer than 24 hours stay clear.
calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.speed == 0 or !m.ok {
        []
    } else {
        driving = (m.miles * 60 + m.speed - 1) / m.speed
        total = driving + m.stops
        arrival = m.depart + total
        [
            "Arrival: ${time_text(arrival % 1440)} ${day_text(arrival / 1440)}",
            "Driving: ${duration(driving)}",
            "Stops: ${m.stops.to_str()} min",
            "Total: ${duration(total)}",
        ]
    }
}

## Challenge status rides above the calculator/workspace lines so the
## score and goal stay visible in view and records while playing.
lines : Model -> List(Str)
lines = |model| {
    base =
        if !model.ok {
            []
        } else {
            match model.workspace_view {
                Lines(extra) => extra
                Calc => calc_lines(model)
            }
        }
    match model.challenge {
        Off => base
        On(state) => List.concat(challenge_lines(state), base)
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |m| if m.speed == 0 { "" } else {
    "drive ${time_text(m.depart)} ${hundredths(m.miles)} ${hundredths(m.speed)} ${m.stops.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "drive ") { update(init(0), 1, text) } else { init(0) }

## Oracles: whole-minute boundary, midnight and multi-day rollover.
expect lines(example(init(0))) == ["Arrival: 01:45 next day", "Driving: 3 h 0 min", "Stops: 30 min", "Total: 3 h 30 min"]
expect lines(restore_body("drive 23:59 0.01 60 0")) == ["Arrival: 00:00 next day", "Driving: 0 h 1 min", "Stops: 0 min", "Total: 0 h 1 min"]
expect lines(restore_body("drive 00:00 24 1 1440")) == ["Arrival: 00:00 2 days later", "Driving: 24 h 0 min", "Stops: 1440 min", "Total: 48 h 0 min"]
expect lines(restore_body("drive 11:00 60.01 60 0")) == ["Arrival: 12:01 same day", "Driving: 1 h 1 min", "Stops: 0 min", "Total: 1 h 1 min"]
expect !restore_body("drive 24:00 1 1 0").ok
expect !restore_body("drive 12:60 1 1 0").ok
expect !restore_body("drive 1:00 1 1 0").ok
expect !restore_body("drive 11:00 0 1 0").ok
expect !restore_body("drive 11:00 100000 1 0").ok
expect !restore_body("drive 11:00 1 0.99 0").ok
expect !restore_body("drive 11:00 1 1000 0").ok
expect !restore_body("drive 11:00 1 1 1441").ok
expect !restore_body("drive 11:00 1 1 0.5").ok
expect !restore_body("drive 11:00 1 1").ok
expect snapshot_body(restore_body("drive 01:23 1 2 3")) == "drive 01:23 1.00 2.00 3"
expect snapshot_body(update(example(init(0)), 1, "drive bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "drive bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("shift 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Drive Time")
expect Str.contains(records(example(init(0))), "01:45")
expect Str.contains(stdio_view(example(init(0))), "next day")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "preset save night run")
    m3 = update(m2, 1, "drive 08:00 120 60 0")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load night run")
    deleted = update(loaded, 1, "preset del night run")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load night run")
    m2.ok
    and Commands.arg(lines(listed), 0) == "night run: drive 22:15 180.00 60.00 30 (Arrival: 01:45 next day)"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "Arrival: 01:45 next day"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "drive 08:00 120 60 0")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 drive 08:00 120.00 60.00 0")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 drive 22:15 180.00 60.00 30")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "drive 08:00 120 60 0")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: drive 22:15 180.00 60.00 30 -> Arrival: 01:45 next day"
    and Commands.arg(lines(cmp), 1) == "Slot B: drive 08:00 120.00 60.00 0 -> Arrival: 10:00 same day"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "drive 08:00 120 60 0")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot_body(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "drive 22:15 180 60 30")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("drive 22:15 180 60 30")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:drive-time:preset:base")
    and Commands.arg(lines(legacy), 0) == "Arrival: 01:45 next day"
    and snapshot_body(legacy) == "drive 22:15 180.00 60.00 30"
}

## Challenge: start shows goal, live score and the button row.
expect {
    m1 = update(init(0), 1, "challenge")
    text = Str.join_with(lines(m1), "\n")
    m1.ok
    and Str.contains(text, "Challenge Round 1 - Playing")
    and Str.contains(text, "Challenge Score: 0  Streak: 0  Tries: 3/3")
    and Str.contains(text, "Goal: Driving minutes: 100 miles at 40 mph")
    and Str.contains(view(m1), buttons)
    and Str.count_utf8_bytes(buttons) <= 78
    and Str.contains(records(m1), "Challenge Score: 0")
    and Str.contains(records(m1), "Goal:")
    and Str.contains(stdio_view(m1), "[Challenge] [Hint] [Next] [Undo] [Reset] [Help]")
}

## Challenge: seeded questions are deterministic per seed.
expect {
    a = update(init(7), 1, "play")
    b = update(init(7), 1, "challenge")
    lines(a) == lines(b)
    and Str.contains(Str.join_with(lines(a), "\n"), "Goal: Driving minutes: 70 miles at 30 mph")
}

## Challenge: correct answers score 100 + streak bonus, win with a
## grade, and next banks the score into a harder round.
expect {
    m1 = update(init(0), 1, "challenge")
    won = update(m1, 1, "150")
    round2 = update(won, 1, "next")
    won2 = update(round2, 1, "140")
    round3 = update(won2, 1, "next")
    Str.contains(won.message, "Correct! +100")
    and Str.contains(won.message, "Grade S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 100  Streak: 1")
    and Str.contains(round2.message, "Score banked: 100")
    and Str.contains(Str.join_with(lines(round2), "\n"), "Goal: Total minutes: 100 miles at 50 mph + 20 stop min")
    and Str.contains(won2.message, "Correct! +105")
    and Str.contains(Str.join_with(lines(won2), "\n"), "Challenge Score: 205  Streak: 2")
    and Str.contains(Str.join_with(lines(round3), "\n"), "Challenge Round 3 - Playing")
    and Str.contains(Str.join_with(lines(round3), "\n"), "Goal: Arrival minute of day: depart 15:45")
    and Str.contains(Str.join_with(lines(round3), "\n"), "Challenge Score: 205")
}

## Challenge: wrong answers say too low/high, warn on the last try,
## lose the round with a grade, and next retries a fresh variant.
expect {
    m1 = update(init(0), 1, "challenge")
    low = update(m1, 1, "10")
    high = update(low, 1, "999")
    lost = update(high, 1, "10")
    retry = update(lost, 1, "next")
    Str.contains(low.message, "Too low")
    and Str.contains(Str.join_with(lines(low), "\n"), "Tries: 2/3")
    and Str.contains(high.message, "Too high")
    and Str.contains(high.message, "DANGER: last try!")
    and Str.contains(Str.join_with(lines(high), "\n"), "DANGER: last try!")
    and Str.contains(lost.message, "Round 1 lost - Grade F")
    and Str.contains(lost.message, "Answer was 150")
    and Str.contains(Str.join_with(lines(lost), "\n"), "Challenge Round 1 - Lost")
    and Str.contains(Str.join_with(lines(retry), "\n"), "Challenge Round 1 - Playing")
    and Str.contains(Str.join_with(lines(retry), "\n"), "Tries: 3/3")
    and lines(retry) != lines(m1)
}

## Challenge: a hint costs 25 once, undo refunds it, and a hinted
## first-try win still scores the 100 minus the hint.
expect {
    m1 = update(init(0), 1, "challenge")
    hinted = update(m1, 1, "hint")
    hinted_again = update(hinted, 1, "clue")
    undone = update(hinted_again, 1, "undo")
    rehinted = update(undone, 1, "hint")
    won = update(rehinted, 1, "150")
    Str.contains(hinted.message, "Hint:")
    and Str.contains(Str.join_with(lines(hinted), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(hinted_again), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(undone), "\n"), "Challenge Score: 0")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
    and Str.contains(won.message, "Grade A")
}

## Challenge: next skips a live round, aliases are case-insensitive,
## undo restores tries, and help/reset behave in any case.
expect {
    m1 = update(init(0), 1, "CHALLENGE")
    skipped = update(m1, 1, "Skip")
    wrong = update(skipped, 1, "1")
    undone = update(wrong, 1, "UNDO")
    helped = update(undone, 1, "HeLp")
    reset = update(helped, 1, "RESET")
    Str.contains(Str.join_with(lines(m1), "\n"), "Challenge Round 1")
    and Str.contains(skipped.message, "Skipped - answer was 150")
    and Str.contains(Str.join_with(lines(skipped), "\n"), "Challenge Round 2")
    and Str.contains(Str.join_with(lines(wrong), "\n"), "Tries: 2/3")
    and Str.contains(Str.join_with(lines(undone), "\n"), "Tries: 3/3")
    and Str.contains(helped.message, "Challenge:")
    and !challenge_active(reset)
    and snapshot_body(reset) == ""
    and lines(reset) == []
}

## Challenge: the calculator and workspace keep working mid-round,
## plain numbers are only answers during a challenge, and legacy
## snapshot restore is unchanged.
expect {
    m1 = update(init(0), 1, "challenge")
    calc = update(m1, 1, "DRIVE 22:15 180 60 30")
    saved = update(calc, 1, "preset save Night Run")
    legacy = restore_body("drive 22:15 180 60 30")
    plain = update(init(0), 1, "150")
    calc.ok
    and Str.contains(Str.join_with(lines(calc), "\n"), "Challenge Score: 0")
    and Str.contains(Str.join_with(lines(calc), "\n"), "Arrival: 01:45 next day")
    and snapshot_body(calc) == "drive 22:15 180.00 60.00 30"
    and saved.ok
    and challenge_active(saved)
    and !challenge_active(legacy)
    and Commands.arg(lines(legacy), 0) == "Arrival: 01:45 next day"
    and snapshot_body(legacy) == "drive 22:15 180.00 60.00 30"
    and restore_body(snapshot_body(legacy)) == legacy
    and !plain.ok
}
