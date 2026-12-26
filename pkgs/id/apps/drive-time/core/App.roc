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
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(lines(model), [buttons_for(model)]), message: model.message, ok: model.ok }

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
## A hint, wrong guess or skip reveals information, so those moves lock
## challenge undo instead of letting the player erase what they learned
## and replay the round for a clean grade. Undo still reverses start,
## a win, and next after a finished round, but never quit. While a
## challenge is on the calculator and workspace are locked (no oracle)
## and earlier calculation lines stay hidden. A later calculation or
## mutating workspace command clears challenge undo, so undo then means
## the workspace undo for that most recent action.
run_words : Model, List(Str) -> Model
run_words = |model, raw_words| {
    words = normalize_words(raw_words)
    word = Commands.arg(words, 0)
    single = List.len(words) == 1
    if single and List.contains(challenge_aliases, word) {
        start_challenge(model)
    } else if single and word == "restart" and challenge_active(model) {
        start_challenge(model)
    } else if single and List.contains(next_aliases, word) {
        next_challenge(model)
    } else if single and List.contains(hint_aliases, word) {
        hint_challenge(model)
    } else if single and List.contains(help_aliases, word) {
        { ..model, ok: Bool.True, workspace_view: Calc, message: full_help }
    } else if single and List.contains(reset_aliases, word) {
        reset_model(model)
    } else if single and List.contains(quit_aliases, word) {
        quit_challenge(model)
    } else if single and List.contains(undo_aliases, word) and challenge_undoable(model) {
        undo_challenge(model)
    } else if single and List.contains(undo_aliases, word) and (challenge_locked(model) or challenge_active(model)) {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Nothing to undo in this challenge state - a hint, wrong guess, skip or quit cannot be taken back." }
    } else if is_guess(model, words) {
        answer_challenge(model, guess_value(words))
    } else if is_guess_attempt(model, words) {
        { ..model, ok: Bool.True, message: "Answer with a plain whole number (for example 150), or type hint, next, quit or help. No try used." }
    } else if List.contains(["answer", "guess"], word) {
        { ..model, ok: Bool.True, message: "No challenge yet - type challenge to start a round." }
    } else if List.len(words) > 1 and List.contains(command_aliases, word) {
        { ..model, ok: Bool.True, message: "Type just ${word} on its own, or type help for the commands." }
    } else if single and word == "example" {
        example(model)
    } else if challenge_active(model) and List.contains(known_first_words, word) {
        { ..model, ok: Bool.True, workspace_view: Calc, message: oracle_lock }
    } else if challenge_active(model) and !List.contains(known_first_words, word) {
        { ..model, ok: Bool.True, message: "Not a challenge move. Answer with a plain number, or type hint, next, quit or help. Calculator and workspace are locked during a challenge." }
    } else if List.len(words) == 0 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: full_help }
    } else if !List.contains(known_first_words, word) {
        { ..model, ok: Bool.False, message: "Unknown command '${word}'. Type help for the commands, drive for a calculation, or challenge to play." }
    } else if !workspace_shape_ok(words) {
        { ..model, ok: Bool.False, message: "That workspace command is not in a valid form. Type help for preset, history, pin, compare, undo, redo and export forms." }
    } else {
        match handle_workspace(model, words) {
            Handled(next) =>
                if mutating_workspace(words) and next.ok {
                    { ..next, challenge_undo: NoUndo }
                } else {
                    next
                }
            NotWorkspace => apply(model, words)
        }
    }
}

## Calculator/workspace first words: locked while a challenge is on.
known_first_words = ["drive", "example", "preset", "presets", "history", "pin", "compare", "undo", "redo", "export"]

## Reject malformed workspace forms here instead of letting stray
## words fall through to a calculator error or a silent no-op.
## Preset names may still be several words.
workspace_shape_ok : List(Str) -> Bool
workspace_shape_ok = |words| {
    first = Commands.arg(words, 0)
    second = Commands.arg(words, 1)
    if List.contains(["presets", "compare", "redo"], first) {
        List.len(words) == 1
    } else if first == "history" {
        List.len(words) == 1 or (List.len(words) == 2 and second == "clear")
    } else if first == "pin" {
        List.len(words) == 2 and List.contains(["a", "b"], second)
    } else if first == "export" {
        List.len(words) == 2 and List.contains(["csv", "md", "json", "graph"], second)
    } else if first == "preset" {
        List.len(words) >= 3 and List.contains(["save", "load", "del"], second)
    } else {
        Bool.True
    }
}

mutating_workspace : List(Str) -> Bool
mutating_workspace = |words| {
    first = Commands.arg(words, 0)
    second = Commands.arg(words, 1)
    first == "pin"
    or first == "redo"
    or (first == "preset" and List.contains(["save", "load", "del"], second))
    or (first == "history" and second == "clear")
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

ChallengeUndo : [NoUndo, UndoTo(Challenge), Locked]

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
    runs : U64,
    debt : I64,
}

title = "Drive Time"
app_id = "drive-time"
history_cap = 32
oracle_lock = "Calculator and workspace are locked during a challenge, so they cannot be used as an answer oracle. Finish the round, or type quit, restart or reset. No try used."

## Declared verbatim, state-aware button row for the default-controls
## deck: every label works exactly as typed in the state shown, and
## undo is only offered when a challenge move can really be undone.
buttons_for : Model -> Str
buttons_for = |model| match model.challenge {
    Off => "Buttons: challenge example reset help"
    On(state) => {
        undo_part = if challenge_undoable(model) { " undo" } else { "" }
        match state.phase {
            Playing => "Buttons: hint next${undo_part} quit restart reset help"
            Won => "Buttons: next${undo_part} quit restart reset help"
            Lost => "Buttons: next${undo_part} quit restart reset help"
        }
    }
}
help = "Enter departure, miles, average mph and stop minutes. Try drive 22:15 180 60 30. Or type challenge for arcade mode."
challenge_help = "Challenge: challenge/play starts, restart re-rolls while playing, reset clears to the calculator keeping seed and any negative-score debt; answer a plain whole number (arrival = minute of day 0-1439; 3 tries, correct = 100 + streak bonus up to 50, hint/skip = -25 carried through quit/reset); next advances a win, retries a loss, or skips live play; calculator and workspace are locked while a challenge is on; undo reverses start/win/next/restart, not a hint, wrong guess or skip, and not quit, which is final and grades the run. Aliases: start/game, continue, clue, back, exit/stop."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
full_help = "Use a 24-hour clock. Round stops to whole minutes and use 0 for a nonstop trip. ${help} ${challenge_help} ${ws_help}"
challenge_aliases = ["challenge", "play", "start", "game", "arcade", "quiz", "race"]
next_aliases = ["next", "skip", "continue"]
hint_aliases = ["hint", "clue"]
undo_aliases = ["undo", "back"]
reset_aliases = ["reset", "restart"]
help_aliases = ["help", "?", "h", "commands", "menu"]
quit_aliases = ["quit", "exit", "stop"]
command_aliases = List.concat(challenge_aliases, List.concat(next_aliases, List.concat(hint_aliases, List.concat(undo_aliases, List.concat(reset_aliases, List.concat(quit_aliases, List.concat(help_aliases, ["example"])))))))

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
    runs: 0,
    debt: 0,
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
    Locked => Bool.False
}

challenge_locked : Model -> Bool
challenge_locked = |model| match model.challenge_undo {
    Locked => Bool.True
    NoUndo => Bool.False
    UndoTo(_) => Bool.False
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

## A malformed answer (negative, decimal, over-long, or answer/guess
## with no usable number) gets guidance and costs no try, instead of
## falling through to the calculator help with ok cleared.
looks_numeric : Str -> Bool
looks_numeric = |word|
    word != ""
    and List.any(Str.to_utf8(word), |b| b >= 48 and b <= 57)
    and List.all(Str.to_utf8(word), |b| (b >= 48 and b <= 57) or b == 46 or b == 45 or b == 43)

is_guess_attempt : Model, List(Str) -> Bool
is_guess_attempt = |model, words|
    challenge_active(model)
    and ((List.len(words) == 1 and looks_numeric(Commands.arg(words, 0)))
        or List.contains(["answer", "guess"], Commands.arg(words, 0)))

## Seeded, deterministic rounds from the app's own math (a quadratic
## spin term widens seed variation beyond the mod-4 speed cycle),
## rotating driving minutes -> total minutes -> arrival minute of day. Later
## rounds drive further with longer stops; past round 22, where the
## base distance caps, a late term keeps miles and stops growing so
## escalation does not plateau into a repeating cycle. A retry
## variant re-rolls the numbers so a revealed answer cannot simply
## be replayed.
make_question : U64, U64, U64, I64, U64 -> ChallengeState
make_question = |seed, round, variant, score, streak| {
    kind = (round - 1) % 3
    spin = seed % 97 + variant * 13
    speed = 30 + 10 * ((spin + round) % 4)
    raw_base = 1 + (round - 1) / 3
    base = if raw_base > 8 { 8 } else { raw_base }
    raw_late = if round > 22 { round - 22 } else { 0 }
    late = if raw_late > 40 { 40 } else { raw_late }
    extra = 10 * ((spin + round * 2) % 4)
    wide = (spin * spin + spin) % 7
    miles = speed * (base + 1) + extra + 10 * late + 10 * wide
    driving = (miles * 60 + speed - 1) / speed
    stops = 10 + 5 * ((spin + round) % 4) + 5 * (base - 1) + 5 * late + wide
    depart = ((spin + round * 5) % 24) * 60 + 15 * ((spin + round) % 4) + 5 * wide
    total = driving + stops
    answer = if kind == 0 { driving } else if kind == 1 { total } else { (depart + total) % 1440 }
    goal =
        if kind == 0 {
            "Goal: Driving minutes: ${miles.to_str()} miles at ${speed.to_str()} mph. Plain number."
        } else if kind == 1 {
            "Goal: Total minutes: ${miles.to_str()} miles at ${speed.to_str()} mph + ${stops.to_str()} stop min. Plain number."
        } else {
            "Goal: Arrival minute of day: depart ${time_text(depart)}, ${miles.to_str()} mi, ${speed.to_str()} mph, ${stops.to_str()} stop min. Answer 0-1439."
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

## Information-revealing moves (hint, wrong guess, skip) lock undo:
## the player has seen something they cannot unsee.
with_challenge_locked : Model, Challenge, Str -> Model
with_challenge_locked = |model, next, msg| { ..model, challenge: next, challenge_undo: Locked, workspace_view: Calc, ok: Bool.True, message: msg }

## Negative score is debt: hint and skip costs survive quit, reset,
## restart and undo, and are carried into the next run's score.
## Positive score is never carried, so restarting cannot farm it.
debt_owed : Model -> I64
debt_owed = |model| match model.challenge {
    On(state) => if state.score < 0 { 0 - state.score } else { 0 }
    Off => model.debt
}

## Reset clears calculator, workspace and challenge but preserves
## the setup: seed, run count (so questions re-roll) and debt.
reset_model : Model -> Model
reset_model = |model| {
    owed = debt_owed(model)
    { ..init(model.seed), runs: model.runs, debt: owed, message: "Reset - calculator cleared. Seed kept; challenge debt ${owed.to_str()} carried into the next run. Type challenge to play or drive for a calculation." }
}

## Each start uses the run count as its variant and increments it,
## so quit-then-calculate-then-restart (or undoing a start) can
## never replay the exact question that was just seen.
start_challenge : Model -> Model
start_challenge = |model| {
    owed = debt_owed(model)
    state = make_question(model.seed, 1, model.runs, 0 - owed, 0)
    runs = if model.runs >= 9999 { 9999 } else { model.runs + 1 }
    base = { ..model, runs, debt: owed }
    debt_note = if owed > 0 { " Debt ${owed.to_str()} carried in." } else { "" }
    match model.challenge {
        Off => with_challenge(base, On(state), "Challenge started! Round 1, 3 tries, score ${state.score.to_str()}.${debt_note} Answer with a plain number; hint costs 25.")
        On(prev) => with_challenge(base, On(state), "Challenge restarted! Previous score ${prev.score.to_str()} discarded - undo restores it. Round 1, 3 tries, score ${state.score.to_str()}.${debt_note}")
    }
}

next_challenge : Model -> Model
next_challenge = |model| match model.challenge {
    Off => { ..model, ok: Bool.True, message: "No challenge yet - type challenge to start a round." }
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
            skipped = make_question(model.seed, state.round + 1, 0, state.score - 25, 0)
            with_challenge_locked(model, On(skipped), "Skipped (-25) - answer was ${state.answer.to_str()}. Streak reset. Round ${skipped.round.to_str()} is harder - 3 tries. Score: ${skipped.score.to_str()}")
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
                { ..model, ok: Bool.True, workspace_view: Calc, challenge_undo: Locked, message: "${state.hint} (already paid for; score ${state.score.to_str()})" }
            } else {
                next_state = { ..state, score: state.score - 25, hint_used: Bool.True }
                with_challenge_locked(model, On(next_state), "${state.hint} (-25) Score: ${next_state.score.to_str()}")
            }
    }
}

win_grade : ChallengeState -> Str
win_grade = |state| if state.tries == 3 and !state.hint_used { "S" } else if state.tries >= 2 { "A" } else { "B" }

## Depth alone earns nothing: skipping deep into negative score
## must not farm a B, so round and score thresholds both apply.
lose_grade : ChallengeState -> Str
lose_grade = |state|
    if state.round >= 6 and state.score >= 500 { "B" }
    else if state.round >= 3 and state.score >= 200 { "C" }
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
                bonus_streak = if state.streak > 10 { 10 } else { state.streak }
                bonus = bonus_streak.to_i64_wrap() * 5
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
                    with_challenge_locked(model, On(next_state), "${direction} - out of tries. Round ${state.round.to_str()} lost - Grade ${grade}. Answer was ${state.answer.to_str()}. Score: ${state.score.to_str()}. Type next to retry or challenge to restart.")
                } else {
                    danger = if tries_left == 1 { " DANGER: last try!" } else { "" }
                    next_state = { ..state, tries: tries_left, streak: 0 }
                    with_challenge_locked(model, On(next_state), "${direction}. ${tries_left.to_str()} tries left.${danger}")
                }
            }
    }
}

undo_challenge : Model -> Model
undo_challenge = |model| match model.challenge_undo {
    UndoTo(prev) => { ..model, challenge: prev, challenge_undo: NoUndo, workspace_view: Calc, ok: Bool.True, message: "Undone - back to the previous challenge state. Score and tries restored." }
    NoUndo => model
    Locked => model
}

quit_challenge : Model -> Model
quit_challenge = |model| match model.challenge {
    Off => { ..model, ok: Bool.True, message: "No challenge running. ${help}" }
    On(state) => {
        grade = if state.grade == "" { lose_grade(state) } else { state.grade }
        owed = debt_owed(model)
        debt_note = if owed > 0 { " Debt ${owed.to_str()} carried into the next run." } else { "" }
        { ..model, challenge: Off, challenge_undo: Locked, debt: owed, workspace_view: Calc, ok: Bool.True, message: "Challenge over - Grade ${grade}. Final score: ${state.score.to_str()} after round ${state.round.to_str()}.${debt_note} Quit is final; calculator unlocked, type challenge to play again." }
    }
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
        Playing => "Answer with a plain number, or type next to skip (-25)."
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
example = |model|
    if challenge_active(model) {
        { ..model, ok: Bool.True, workspace_view: Calc, message: oracle_lock }
    } else {
        apply(model, ["drive", "22:15", "180", "60", "30"])
    }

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
        cmd = calc_snapshot(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc, challenge_undo: NoUndo }
    }
}

## Workspace entries keep the legacy calculator-only snapshot, so a
## preset or history entry saved mid-round still loads as a plain
## drive command; only the program snapshot carries challenge state.
handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot: calc_snapshot, summary: summary_line, entry: current_entry, restore: apply_snapshot })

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

## While a challenge is on, only challenge lines show: a calculation
## made before the round (or a workspace listing) stays hidden so it
## cannot serve as an oracle, and returns when the challenge ends.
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
        On(state) => challenge_lines(state)
    }
}

calc_snapshot : Model -> Str
calc_snapshot = |m| if m.speed == 0 { "" } else {
    "drive ${time_text(m.depart)} ${hundredths(m.miles)} ${hundredths(m.speed)} ${m.stops.to_str()}"
}

phase_word : ChallengePhase -> Str
phase_word = |phase| match phase {
    Playing => "playing"
    Won => "won"
    Lost => "lost"
}

score_word : I64 -> Str
score_word = |score| if score < 0 { "m${(0 - score).to_str()}" } else { score.to_str() }

## The program snapshot appends challenge state to the legacy drive
## command (or stands alone with no calculation), so a saved session
## resumes the round instead of silently dropping score, tries and
## seed. Only seed % 97 is stored: that is all make_question uses, so
## the restored questions are identical. The question itself is
## regenerated from seed/round/variant; undo does not cross a restore.
## Run count and debt ride along (a bare session suffix when no
## challenge is on) so restoring cannot refund debt or re-roll back
## to a seen question. With no runs and no debt the snapshot is the
## legacy drive command byte for byte.
snapshot : Model -> Str
snapshot = |m| {
    calc = calc_snapshot(m)
    match m.challenge {
        Off =>
            if m.runs == 0 and m.debt == 0 {
                calc
            } else {
                suffix = "session ${(m.seed % 97).to_str()} ${m.runs.to_str()} ${m.debt.to_str()}"
                if calc == "" { suffix } else { "${calc} ${suffix}" }
            }
        On(state) => {
            grade = if state.grade == "" { "-" } else { state.grade }
            hint_used = if state.hint_used { "1" } else { "0" }
            suffix = "challenge ${(m.seed % 97).to_str()} ${state.round.to_str()} ${state.variant.to_str()} ${score_word(state.score)} ${state.streak.to_str()} ${state.tries.to_str()} ${hint_used} ${phase_word(state.phase)} ${grade} ${m.runs.to_str()} ${m.debt.to_str()}"
            if calc == "" { suffix } else { "${calc} ${suffix}" }
        }
    }
}

snapshot_field : List(Str), U64 -> U64
snapshot_field = |words, idx| {
    word = Commands.arg(words, idx)
    if is_number(word) { Portions.amount(word, 0) } else { Portions.invalid }
}

snapshot_score : Str -> I64
snapshot_score = |word|
    if Str.starts_with(word, "m") {
        rest = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(word), 1))
        if is_number(rest) { 0 - Portions.amount(rest, 0).to_i64_wrap() } else { 0 }
    } else if is_number(word) {
        Portions.amount(word, 0).to_i64_wrap()
    } else {
        0
    }

snapshot_score_valid : Str -> Bool
snapshot_score_valid = |word|
    if Str.starts_with(word, "m") {
        is_number(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(word), 1)))
    } else {
        is_number(word)
    }

## Legacy forms still restore: the plain drive command, and the
## earlier challenge suffix without runs/debt (10 or 15 words).
restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    len = List.len(words)
    if (len == 10 or len == 12) and Commands.arg(words, 0) == "challenge" {
        restore_challenge(words, 0)
    } else if (len == 15 or len == 17) and Commands.arg(words, 5) == "challenge" {
        restore_challenge(words, 5)
    } else if len == 4 and Commands.arg(words, 0) == "session" {
        restore_session(words, 0)
    } else if len == 9 and Commands.arg(words, 5) == "session" {
        restore_session(words, 5)
    } else if Str.starts_with(text, "drive ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

clamp_u64 : U64, U64 -> U64
clamp_u64 = |n, cap| if n > cap { cap } else { n }

restore_session : List(Str), U64 -> Model
restore_session = |words, offset| {
    seed = snapshot_field(words, offset + 1)
    runs = snapshot_field(words, offset + 2)
    debt = snapshot_field(words, offset + 3)
    valid =
        seed != Portions.invalid and seed < 97
        and runs != Portions.invalid
        and debt != Portions.invalid
    if !valid {
        init(0)
    } else {
        base =
            if offset == 5 {
                update(init(seed), 1, Str.join_with(List.take_first(words, 5), " "))
            } else {
                init(seed)
            }
        if offset == 5 and !base.ok {
            base
        } else {
            { ..base, runs: clamp_u64(runs, 9999), debt: clamp_u64(debt, 100000).to_i64_wrap(), workspace_view: Calc, ok: Bool.True, message: "Session restored - seed kept, challenge debt ${clamp_u64(debt, 100000).to_str()} carried into the next run." }
        }
    }
}

restore_challenge : List(Str), U64 -> Model
restore_challenge = |words, offset| {
    seed = snapshot_field(words, offset + 1)
    round = snapshot_field(words, offset + 2)
    variant = snapshot_field(words, offset + 3)
    score_word_in = Commands.arg(words, offset + 4)
    streak = snapshot_field(words, offset + 5)
    tries = snapshot_field(words, offset + 6)
    hint_word = Commands.arg(words, offset + 7)
    phase_in = Commands.arg(words, offset + 8)
    grade_word = Commands.arg(words, offset + 9)
    phase = if phase_in == "won" { Won } else if phase_in == "lost" { Lost } else { Playing }
    has_session = List.len(words) == offset + 12
    runs_in = if has_session { snapshot_field(words, offset + 10) } else if variant == Portions.invalid { 0 } else { variant + 1 }
    debt_in = if has_session { snapshot_field(words, offset + 11) } else { 0 }
    valid =
        seed != Portions.invalid and seed < 97
        and round != Portions.invalid and round >= 1 and round <= 9999
        and variant != Portions.invalid and variant <= 9999
        and snapshot_score_valid(score_word_in)
        and streak != Portions.invalid and streak <= 9999
        and tries != Portions.invalid and tries <= 3
        and List.contains(["0", "1"], hint_word)
        and List.contains(["playing", "won", "lost"], phase_in)
        and List.contains(["-", "S", "A", "B", "C", "D", "F"], grade_word)
        and (phase_in != "lost" or tries == 0)
        and (phase_in == "lost" or tries >= 1)
        and runs_in != Portions.invalid
        and debt_in != Portions.invalid
    if !valid {
        init(0)
    } else {
        base =
            if offset == 5 {
                update(init(seed), 1, Str.join_with(List.take_first(words, 5), " "))
            } else {
                init(seed)
            }
        if offset == 5 and !base.ok {
            base
        } else {
            raw_score = snapshot_score(score_word_in)
            max_score = (round * 150).to_i64_wrap()
            score = if raw_score > max_score { max_score } else if raw_score < -100000 { -100000 } else { raw_score }
            made = make_question(seed, round, variant, score, clamp_u64(streak, round))
            ungraded = { ..made, tries, hint_used: hint_word == "1", phase, grade: "" }
            grade = match phase {
                Playing => ""
                Won => win_grade(ungraded)
                Lost => lose_grade(ungraded)
            }
            state = { ..ungraded, grade }
            owed = if score < 0 { 0 - score } else { 0 }
            debt = if clamp_u64(debt_in, 100000).to_i64_wrap() > owed { clamp_u64(debt_in, 100000).to_i64_wrap() } else { owed }
            { ..base, challenge: On(state), challenge_undo: Locked, runs: clamp_u64(runs_in, 9999), debt, workspace_view: Calc, ok: Bool.True, message: "Challenge restored - Round ${round.to_str()}, score ${state.score.to_str()}, ${tries.to_str()} tries left." }
        }
    }
}

## Oracles: whole-minute boundary, midnight and multi-day rollover.
expect lines(example(init(0))) == ["Arrival: 01:45 next day", "Driving: 3 h 0 min", "Stops: 30 min", "Total: 3 h 30 min"]
expect lines(restore("drive 23:59 0.01 60 0")) == ["Arrival: 00:00 next day", "Driving: 0 h 1 min", "Stops: 0 min", "Total: 0 h 1 min"]
expect lines(restore("drive 00:00 24 1 1440")) == ["Arrival: 00:00 2 days later", "Driving: 24 h 0 min", "Stops: 1440 min", "Total: 48 h 0 min"]
expect lines(restore("drive 11:00 60.01 60 0")) == ["Arrival: 12:01 same day", "Driving: 1 h 1 min", "Stops: 0 min", "Total: 1 h 1 min"]
expect !restore("drive 24:00 1 1 0").ok
expect !restore("drive 12:60 1 1 0").ok
expect !restore("drive 1:00 1 1 0").ok
expect !restore("drive 11:00 0 1 0").ok
expect !restore("drive 11:00 100000 1 0").ok
expect !restore("drive 11:00 1 0.99 0").ok
expect !restore("drive 11:00 1 1000 0").ok
expect !restore("drive 11:00 1 1 1441").ok
expect !restore("drive 11:00 1 1 0.5").ok
expect !restore("drive 11:00 1 1").ok
expect snapshot(restore("drive 01:23 1 2 3")) == "drive 01:23 1.00 2.00 3"
expect snapshot(update(example(init(0)), 1, "drive bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "drive bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("shift 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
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
    and snapshot(u2) == ""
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
    legacy = restore("drive 22:15 180 60 30")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:drive-time:preset:base")
    and Commands.arg(lines(legacy), 0) == "Arrival: 01:45 next day"
    and snapshot(legacy) == "drive 22:15 180.00 60.00 30"
}

## Challenge: start shows goal, live score and the button row.
expect {
    m1 = update(init(0), 1, "challenge")
    text = Str.join_with(lines(m1), "\n")
    m1.ok
    and Str.contains(text, "Challenge Round 1 - Playing")
    and Str.contains(text, "Challenge Score: 0  Streak: 0  Tries: 3/3")
    and Str.contains(text, "Goal: Driving minutes: 100 miles at 40 mph")
    and buttons_for(m1) == "Buttons: hint next undo quit restart reset help"
    and Str.contains(view(m1), buttons_for(m1))
    and Str.count_utf8_bytes(buttons_for(m1)) <= 78
    and Str.contains(records(m1), "Challenge Score: 0")
    and Str.contains(records(m1), "Goal:")
    and Str.contains(stdio_view(m1), "Buttons: hint next undo quit restart reset help")
    and buttons_for(init(0)) == "Buttons: challenge example reset help"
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

## Challenge: a hint costs 25 once and cannot be undone for a refund
## (the hint has been seen), and a hinted first-try win still scores
## the 100 minus the hint.
expect {
    m1 = update(init(0), 1, "challenge")
    hinted = update(m1, 1, "hint")
    hinted_again = update(hinted, 1, "clue")
    undo_attempt = update(hinted_again, 1, "undo")
    won = update(undo_attempt, 1, "150")
    Str.contains(hinted.message, "Hint:")
    and Str.contains(Str.join_with(lines(hinted), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(hinted_again), "\n"), "Challenge Score: -25")
    and Str.contains(undo_attempt.message, "cannot be taken back")
    and Str.contains(Str.join_with(lines(undo_attempt), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
    and Str.contains(won.message, "Grade A")
}

## Challenge: next skips a live round for -25, aliases are
## case-insensitive, a wrong guess cannot be undone to restore
## tries, and help/reset behave in any case.
expect {
    m1 = update(init(0), 1, "CHALLENGE")
    skipped = update(m1, 1, "Skip")
    wrong = update(skipped, 1, "1")
    undo_attempt = update(wrong, 1, "UNDO")
    helped = update(undo_attempt, 1, "HeLp")
    reset = update(helped, 1, "RESET")
    restarted = update(reset, 1, "challenge")
    Str.contains(Str.join_with(lines(m1), "\n"), "Challenge Round 1")
    and Str.contains(skipped.message, "Skipped (-25) - answer was 150")
    and Str.contains(Str.join_with(lines(skipped), "\n"), "Challenge Round 2")
    and Str.contains(Str.join_with(lines(skipped), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(wrong), "\n"), "Tries: 2/3")
    and Str.contains(undo_attempt.message, "cannot be taken back")
    and Str.contains(Str.join_with(lines(undo_attempt), "\n"), "Tries: 2/3")
    and Str.contains(helped.message, "Challenge:")
    and Str.contains(helped.message, "not a hint, wrong guess or skip")
    and !challenge_active(reset)
    and snapshot(reset) == "session 0 1 25"
    and lines(reset) == []
    and Str.contains(Str.join_with(lines(restarted), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(restarted), "\n"), "Goal: Driving minutes: 130 miles at 50 mph")
}

## Challenge: calculator, example and workspace are locked while a
## challenge is on (no answer oracle), a calculation made before
## the round stays hidden until quit, plain numbers are only
## answers during a challenge, and legacy restore is unchanged.
expect {
    before = update(init(0), 1, "example")
    m1 = update(before, 1, "challenge")
    calc = update(m1, 1, "DRIVE 22:15 180 60 30")
    sampled = update(calc, 1, "example")
    saved = update(sampled, 1, "preset save Night Run")
    listed = update(saved, 1, "history")
    quit = update(listed, 1, "quit")
    legacy = restore("drive 22:15 180 60 30")
    plain = update(init(0), 1, "150")
    calc.ok and sampled.ok and saved.ok and listed.ok
    and Str.contains(calc.message, "locked during a challenge")
    and Str.contains(sampled.message, "locked during a challenge")
    and Str.contains(saved.message, "locked during a challenge")
    and Str.contains(listed.message, "locked during a challenge")
    and Str.contains(Str.join_with(lines(listed), "\n"), "Challenge Score: 0")
    and Str.contains(Str.join_with(lines(listed), "\n"), "Tries: 3/3")
    and !Str.contains(Str.join_with(lines(listed), "\n"), "Arrival:")
    and snapshot(m1) == "drive 22:15 180.00 60.00 30 challenge 0 1 0 0 0 3 0 playing - 1 0"
    and calc_snapshot(m1) == "drive 22:15 180.00 60.00 30"
    and challenge_active(restore(snapshot(m1)))
    and !Str.contains(Str.join_with(lines(restore(snapshot(m1))), "\n"), "Arrival:")
    and Str.contains(Str.join_with(lines(quit), "\n"), "Arrival: 01:45 next day")
    and snapshot(quit) == "drive 22:15 180.00 60.00 30 session 0 1 0"
    and !challenge_active(restore(snapshot(quit)))
    and Str.contains(Str.join_with(lines(restore(snapshot(quit))), "\n"), "Arrival: 01:45 next day")
    and !challenge_active(legacy)
    and Commands.arg(lines(legacy), 0) == "Arrival: 01:45 next day"
    and snapshot(legacy) == "drive 22:15 180.00 60.00 30"
    and restore(snapshot(legacy)) == legacy
    and !plain.ok
}

## Challenge snapshot: a hinted, partly-tried round survives
## snapshot/restore with seed, score, tries and hint intact, and the
## restored round can be won.
expect {
    m1 = update(init(7), 1, "challenge")
    hinted = update(m1, 1, "hint")
    wrong = update(hinted, 1, "1")
    restored = restore(snapshot(wrong))
    won = update(restored, 1, "140")
    snapshot(wrong) == "challenge 7 1 0 m25 0 2 1 playing - 1 0"
    and Str.contains(restored.message, "Challenge restored - Round 1")
    and Str.contains(Str.join_with(lines(restored), "\n"), "Challenge Score: -25  Streak: 0  Tries: 2/3")
    and Str.contains(Str.join_with(lines(restored), "\n"), "Goal: Driving minutes: 70 miles at 30 mph")
    and Str.contains(won.message, "Correct! +100")
    and Str.contains(won.message, "Grade A")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
}

## Challenge snapshot: the same restored round can be lost, undo
## cannot resurrect it after the answer is revealed, and next
## retries a fresh variant that can be won.
expect {
    restored = restore("challenge 7 1 0 m25 0 2 1 playing -")
    danger = update(restored, 1, "1")
    lost = update(danger, 1, "2")
    undo_attempt = update(lost, 1, "undo")
    retry = update(undo_attempt, 1, "next")
    won = update(retry, 1, "150")
    Str.contains(danger.message, "DANGER: last try!")
    and Str.contains(lost.message, "Round 1 lost - Grade F")
    and Str.contains(lost.message, "Answer was 140")
    and Str.contains(undo_attempt.message, "cannot be taken back")
    and Str.contains(Str.join_with(lines(undo_attempt), "\n"), "Challenge Round 1 - Lost")
    and Str.contains(Str.join_with(lines(retry), "\n"), "Goal: Driving minutes: 100 miles at 40 mph")
    and Str.contains(won.message, "Grade S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
    and !challenge_active(restore("challenge 0 1 0 0 0 9 0 playing -"))
    and !challenge_active(restore("challenge 99 1 0 0 0 3 0 playing -"))
    and lines(restore("challenge 0 1 0 0 0 9 0 playing -")) == []
}

## Challenge parsing: malformed answers and stray words get guidance
## with no try used, then the round can still be won cleanly.
expect {
    m1 = update(init(0), 1, "challenge")
    calc = update(m1, 1, "drive 22:15 180 60 30")
    negative = update(calc, 1, "-5")
    decimal = update(negative, 1, "150.0")
    bare = update(decimal, 1, "answer")
    wordy = update(bare, 1, "answer abc")
    extra = update(wordy, 1, "hint please")
    unknown = update(extra, 1, "frobnicate")
    helped = update(unknown, 1, "help")
    help_junk = update(helped, 1, "help challenge")
    won = update(help_junk, 1, "answer 150")
    negative.ok and decimal.ok and bare.ok and wordy.ok and extra.ok and unknown.ok
    and Str.contains(negative.message, "No try used")
    and Str.contains(extra.message, "Type just hint on its own")
    and Str.contains(unknown.message, "Not a challenge move")
    and Str.contains(Str.join_with(lines(unknown), "\n"), "Tries: 3/3")
    and !Str.contains(Str.join_with(lines(unknown), "\n"), "Arrival:")
    and Str.contains(helped.message, "arrival = minute of day 0-1439")
    and Str.contains(help_junk.message, "Type just help on its own")
    and Str.contains(won.message, "Grade S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 100")
    and Str.contains(update(init(0), 1, "answer 150").message, "No challenge yet")
    and !challenge_active(update(init(0), 1, "challenge now"))
}

## Challenge parsing: an over-long number is guidance, not a try,
## and three real wrong guesses still lose the round.
expect {
    m1 = update(init(0), 1, "challenge")
    overlong = update(m1, 1, "9999999999")
    low1 = update(overlong, 1, "1")
    low2 = update(low1, 1, "2")
    lost = update(low2, 1, "3")
    overlong.ok
    and Str.contains(Str.join_with(lines(overlong), "\n"), "Tries: 3/3")
    and Str.contains(low2.message, "DANGER: last try!")
    and Str.contains(lost.message, "Round 1 lost - Grade F")
    and Str.contains(lost.message, "Answer was 150")
}

## Challenge undo chronology: a locked calculation attempt does not
## replace the start as the undoable move, undoing the start ends
## the challenge, and starting again re-rolls the question so the
## seen answer cannot simply be replayed.
expect {
    m1 = update(init(0), 1, "challenge")
    calc = update(m1, 1, "drive 22:15 180 60 30")
    undone = update(calc, 1, "undo")
    restarted = update(undone, 1, "challenge")
    won = update(restarted, 1, "156")
    Str.contains(calc.message, "locked during a challenge")
    and !challenge_active(undone)
    and Str.contains(Str.join_with(lines(restarted), "\n"), "Goal: Driving minutes: 130 miles at 50 mph")
    and Str.contains(won.message, "Grade S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 100")
}

## Challenge quit/restart: quit grades the run and is final (undo
## cannot resume it after calculator access returns, and the next
## start re-rolls); restarting discards the score but undo
## restores the won round, which then advances and wins again.
expect {
    m1 = update(init(0), 1, "challenge")
    quit = update(m1, 1, "quit")
    undo_attempt = update(quit, 1, "undo")
    again = update(undo_attempt, 1, "challenge")
    won_again = update(again, 1, "156")
    won = update(update(init(0), 1, "challenge"), 1, "150")
    restarted = update(won, 1, "restart")
    restored_win = update(restarted, 1, "undo")
    round2 = update(restored_win, 1, "next")
    won2 = update(round2, 1, "140")
    !challenge_active(quit)
    and Str.contains(quit.message, "Challenge over - Grade F")
    and Str.contains(quit.message, "Final score: 0")
    and !challenge_active(undo_attempt)
    and Str.contains(undo_attempt.message, "cannot be taken back")
    and Str.contains(Str.join_with(lines(again), "\n"), "Goal: Driving minutes: 130 miles at 50 mph")
    and Str.contains(won_again.message, "Grade S")
    and Str.contains(restarted.message, "Previous score 100 discarded")
    and Str.contains(Str.join_with(lines(restarted), "\n"), "Challenge Round 1 - Playing")
    and Str.contains(Str.join_with(lines(restarted), "\n"), "Challenge Score: 0")
    and Str.contains(Str.join_with(lines(restored_win), "\n"), "Challenge Round 1 - Won")
    and Str.contains(Str.join_with(lines(restored_win), "\n"), "Challenge Score: 100")
    and Str.contains(won2.message, "Correct! +105")
    and Str.contains(Str.join_with(lines(won2), "\n"), "Challenge Score: 205")
}

## Challenge skip: skipping costs 25, locks undo, and the harder
## round can still be won.
expect {
    m1 = update(init(0), 1, "challenge")
    skipped = update(m1, 1, "next")
    undo_attempt = update(skipped, 1, "undo")
    won = update(undo_attempt, 1, "140")
    Str.contains(skipped.message, "Skipped (-25) - answer was 150")
    and Str.contains(undo_attempt.message, "cannot be taken back")
    and Str.contains(Str.join_with(lines(undo_attempt), "\n"), "Challenge Round 2 - Playing")
    and Str.contains(won.message, "Grade S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
}

## Challenge escalation: past the round-22 distance cap the late
## term keeps rounds growing, the streak bonus caps at 50, and a
## late round can be won.
expect {
    restored = restore("challenge 0 23 0 500 20 3 0 playing -")
    won = update(restored, 1, "635")
    Str.contains(Str.join_with(lines(restored), "\n"), "Goal: Total minutes: 570 miles at 60 mph + 65 stop min")
    and Str.contains(won.message, "Correct! +150 (100 + streak bonus 50)")
    and Str.contains(won.message, "Grade S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 650")
}

## Challenge escalation: the same late round can be lost; depth
## without score earns no grade, so a scoreless deep run is an F.
expect {
    restored = restore("challenge 0 23 0 0 0 3 0 playing -")
    lost = update(update(update(restored, 1, "1"), 1, "2"), 1, "3")
    Str.contains(lost.message, "Round 23 lost - Grade F")
    and Str.contains(lost.message, "Answer was 635")
    and Str.contains(Str.join_with(lines(lost), "\n"), "Challenge Round 23 - Lost")
}

## Buttons: the declared row is state-aware, undo is only offered
## when it can really undo, and every label works verbatim typed.
expect {
    started = update(init(0), 1, "challenge")
    hinted = update(started, 1, "hint")
    won = update(started, 1, "150")
    lost = update(update(update(started, 1, "1"), 1, "2"), 1, "3")
    buttons_for(hinted) == "Buttons: hint next quit restart reset help"
    and buttons_for(won) == "Buttons: next undo quit restart reset help"
    and buttons_for(lost) == "Buttons: next quit restart reset help"
    and challenge_active(update(init(0), 1, "challenge"))
    and Str.contains(Str.join_with(lines(update(init(0), 1, "example")), "\n"), "Arrival:")
    and lines(update(init(0), 1, "reset")) == []
    and Str.contains(update(init(0), 1, "help").message, "Challenge:")
    and Str.contains(Str.join_with(lines(update(hinted, 1, "hint")), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(update(hinted, 1, "next")), "\n"), "Challenge Round 2")
    and !challenge_active(update(hinted, 1, "quit"))
    and Str.contains(Str.join_with(lines(update(hinted, 1, "restart")), "\n"), "Challenge Score: -25")
    and snapshot(update(hinted, 1, "reset")) == "session 0 1 25"
    and Str.contains(update(hinted, 1, "help").message, "Challenge:")
    and Str.contains(Str.join_with(lines(update(won, 1, "next")), "\n"), "Challenge Round 2")
    and Str.contains(Str.join_with(lines(update(won, 1, "undo")), "\n"), "Challenge Round 1 - Playing")
    and !challenge_active(update(won, 1, "quit"))
    and Str.contains(Str.join_with(lines(update(won, 1, "restart")), "\n"), "Challenge Round 1 - Playing")
    and !challenge_active(update(won, 1, "reset"))
    and Str.contains(Str.join_with(lines(update(lost, 1, "next")), "\n"), "Challenge Round 1 - Playing")
}

## Parsing: extra words and malformed forms are rejected with a
## notice and never act on stray arguments (reset junk does not
## wipe the calculation); aliases are case-insensitive.
expect {
    calc = update(init(0), 1, "example")
    reset_junk = update(calc, 1, "reset junk")
    started = update(init(0), 1, "ChAlLeNgE")
    hinted = update(started, 1, "HINT")
    won = update(hinted, 1, "AnSwEr 150")
    Str.contains(reset_junk.message, "Type just reset on its own")
    and Str.contains(Str.join_with(lines(reset_junk), "\n"), "Arrival: 01:45 next day")
    and Str.contains(update(calc, 1, "challenge junk").message, "Type just challenge on its own")
    and !challenge_active(update(calc, 1, "challenge junk"))
    and Str.contains(update(calc, 1, "example junk").message, "Type just example on its own")
    and Str.contains(update(init(0), 1, "next").message, "No challenge yet")
    and Str.contains(update(init(0), 1, "hint").message, "No challenge yet")
    and !update(init(0), 1, "frobnicate").ok
    and Str.contains(update(init(0), 1, "frobnicate").message, "Unknown command 'frobnicate'")
    and !update(calc, 1, "pin c").ok
    and !update(calc, 1, "export junk").ok
    and !update(calc, 1, "presets junk").ok
    and !update(calc, 1, "history junk").ok
    and !update(calc, 1, "preset save").ok
    and Str.contains(update(calc, 1, "pin c").message, "not in a valid form")
    and !update(calc, 1, "drive 22:15 180 60 30 99").ok
    and Str.contains(Str.join_with(lines(hinted), "\n"), "Challenge Score: -25")
    and Str.contains(won.message, "Grade A")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
}

## Debt: hint cost survives quit into the next run, is settled by
## winning it back, and restart cannot refund it either.
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    quit = update(hinted, 1, "quit")
    again = update(quit, 1, "challenge")
    won = update(again, 1, "156")
    quit2 = update(won, 1, "quit")
    third = update(quit2, 1, "challenge")
    won3 = update(third, 1, "140")
    Str.contains(quit.message, "Debt 25 carried")
    and snapshot(quit) == "session 0 1 25"
    and Str.contains(Str.join_with(lines(again), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(again), "\n"), "Goal: Driving minutes: 130 miles at 50 mph")
    and Str.contains(Str.join_with(lines(won), "\n"), "Challenge Score: 75")
    and Str.contains(Str.join_with(lines(third), "\n"), "Challenge Score: 0")
    and Str.contains(Str.join_with(lines(third), "\n"), "Goal: Driving minutes: 140 miles at 60 mph")
    and Str.contains(Str.join_with(lines(won3), "\n"), "Challenge Score: 100")
    and Str.contains(Str.join_with(lines(update(hinted, 1, "restart")), "\n"), "Challenge Score: -25")
}

## Seeds really vary round 1 (and it is not the calculator example),
## and reset preserves the seed while carrying debt.
expect {
    s1 = update(init(1), 1, "challenge")
    s3 = update(init(3), 1, "challenge")
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    again7 = update(reset7, 1, "challenge")
    won7 = update(again7, 1, "150")
    Str.contains(Str.join_with(lines(s1), "\n"), "Goal: Driving minutes: 150 miles at 50 mph")
    and Str.contains(update(s1, 1, "180").message, "Grade S")
    and Str.contains(Str.join_with(lines(s3), "\n"), "Goal: Driving minutes: 120 miles at 30 mph")
    and Str.contains(update(s3, 1, "240").message, "Grade S")
    and lines(s1) != lines(s3)
    and snapshot(reset7) == "session 7 1 25"
    and Str.contains(Str.join_with(lines(again7), "\n"), "Goal: Driving minutes: 100 miles at 40 mph")
    and Str.contains(Str.join_with(lines(again7), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(won7), "\n"), "Challenge Score: 75")
}

## Snapshots: forged challenge/session state is clamped to
## reachable values, and the earlier suffix form with a legacy
## drive command still restores.
expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    session = restore("session 7 2 25")
    session_started = update(session, 1, "challenge")
    legacy = restore("drive 22:15 180 60 30 challenge 0 1 0 0 0 3 0 playing -")
    Str.contains(Str.join_with(lines(forged), "\n"), "Challenge Score: 150  Streak: 1")
    and Str.contains(Str.join_with(lines(forged), "\n"), "Won - Grade S")
    and snapshot(forged) == "challenge 0 1 0 150 1 3 0 won S 9999 100000"
    and snapshot(session) == "session 7 2 25"
    and Str.contains(Str.join_with(lines(session_started), "\n"), "Challenge Score: -25")
    and Str.contains(Str.join_with(lines(session_started), "\n"), "Goal: Driving minutes: 150 miles at 50 mph")
    and challenge_active(legacy)
    and snapshot(legacy) == "drive 22:15 180.00 60.00 30 challenge 0 1 0 0 0 3 0 playing - 1 0"
}

## No grade farming: skipping deep into negative score and then
## losing earns an F, not a depth grade.
expect {
    m1 = update(init(0), 1, "challenge")
    skipped = update(update(update(update(update(m1, 1, "next"), 1, "next"), 1, "next"), 1, "next"), 1, "next")
    lost = update(update(update(skipped, 1, "1"), 1, "2"), 1, "3")
    Str.contains(Str.join_with(lines(skipped), "\n"), "Challenge Round 6 - Playing")
    and Str.contains(Str.join_with(lines(skipped), "\n"), "Challenge Score: -125")
    and Str.contains(lost.message, "Round 6 lost - Grade F")
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    reset7.runs == 0
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    reset7.runs == 2
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    reset7.debt == 0
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    reset7.debt == 25
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    snapshot(reset7) == "session 7 0 0"
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    snapshot(reset7) == "session 7 2 25"
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    Str.contains(Str.join_with(lines(hinted7), "\n"), "Challenge Score: -25")
}

expect {
    hinted7 = update(update(init(7), 1, "challenge"), 1, "hint")
    reset7 = update(hinted7, 1, "reset")
    Str.contains(reset7.message, "debt 25 carried")
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    forged.runs == 9999
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    forged.debt == 100000
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    forged.debt == 99999
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    forged.runs == 99999
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    Str.contains(Str.join_with(lines(forged), "\n"), "Challenge Score: 150")
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    Str.contains(Str.join_with(lines(forged), "\n"), "Streak: 1")
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    Str.contains(Str.join_with(lines(forged), "\n"), "Won - Grade S")
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    snapshot(forged) == "challenge 0 1 0 150 1 3 0 won S 99999 100000"
}

expect {
    forged = restore("challenge 0 1 0 999999 99 3 0 won B 99999 999999999")
    snapshot(forged) == "challenge 0 1 0 150 1 3 0 won S 9999 99999"
}
