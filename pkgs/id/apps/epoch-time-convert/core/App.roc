import kit.Commands
import kit.Panel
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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

## State-aware button row: every label is a verbatim valid command in
## that state, so a host that sends the label text (default-controls)
## and a player typing it get the same move. Locked or dead commands
## (example/reset mid-round, hint/next in the lab) are not offered.
buttons : Model -> Str
buttons = |model| match model.game {
    1 => "Buttons: [hint] [help] [lab]"
    2 => "Buttons: [next] [help] [lab]"
    3 => "Buttons: [next] [help] [lab]"
    4 => "Buttons: [next] [challenge] [example] [lab] [reset] [help]"
    5 => "Buttons: [next] [challenge] [example] [lab] [reset] [help]"
    _ => "Buttons: [example] [challenge] [help] [reset]"
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    prompt = if in_challenge(model) { "Answer the round" } else if model.game == 4 or model.game == 5 { "Play again with next" } else { "Try an example" }
    "${Panel.with_help(panel(model), prompt)}\n${buttons(model)}"
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${buttons(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

full_help = "Epochs count seconds from 1970-01-01T00:00:00Z. ${help} Arcade: challenge (or play), answer <text> (or guess), hint (-25, or clue), next after a round or a win/loss; goal 400 in 5 rounds, 3 attempts in rounds 1-3 and 2 in pressure rounds 4-5; no undo or free skip, challenge cannot restart mid-game, the converter, example and reset are locked during a challenge, and challenge off or lab quits and forfeits the score. Commands ignore case; reset keeps the seed and question rotation."

## Mid-round help is masked: no converter examples, so help cannot
## label a question value or otherwise act as an oracle.
challenge_help = "GOAL: reach 400 in 5 rounds (3 attempts in rounds 1-3, 2 in pressure rounds 4-5; DANGER on the last attempt). Commands: answer <text>, hint (-25, once per round), next after the round resolves, help, lab to quit and forfeit the score. The converter, example and reset are locked until the game ends; no undo, skip or restart."

help_text : Model -> Str
help_text = |model| if in_challenge(model) { challenge_help } else { full_help }

update : Model, U64, Str -> Model
update = |model, _pid, raw| dispatch_line(model, raw, Bool.False)

## `restoring` is true only for snapshot replay inside `restore`, which is
## the one path allowed to apply a canonical `game ...` segment. A player
## typing that segment is refused, so score, tries and hints cannot be
## forged. Reset preserves the seed offset and games played instead of
## wiping rotation back to the first question set; single-word reset, help
## and example are matched case-insensitively (brackets included) here,
## everything else goes through Commands.dispatch for its length and
## multiline guards.
dispatch_line : Model, Str, Bool -> Model
dispatch_line = |model, raw, restoring| {
    words = tokenize(raw)
    head = normalize_head(Commands.arg(words, 0))
    bounded = Str.count_utf8_bytes(raw) <= 160 and !Str.contains(Str.trim(raw), "\n") and !Str.contains(Str.trim(raw), "\r")
    if bounded and List.len(words) == 1 and (head == "reset" or head == "restart") {
        reset_model(model)
    } else if bounded and List.len(words) == 1 and (head == "help" or head == "?" or head == "commands") {
        { ..model, ok: Bool.True, message: help_text(model) }
    } else if bounded and List.len(words) == 1 and (head == "example" or head == "demo") {
        example(model)
    } else {
        Commands.dispatch(model, raw, 160, help_text(model), { reset: |_seed| reset_model(model), example, apply: |m, submitted| apply(m, submitted, restoring) })
    }
}

tokenize : Str -> List(Str)
tokenize = |raw| {
    bytes = List.map(Str.to_utf8(raw), |b| if b == 9 or b == 10 or b == 13 { 32 } else { b })
    parts = Str.split_on(Str.from_utf8_lossy(bytes), " ")
    List.fold(parts, [], |acc, part| if Str.is_empty(part) { acc } else { List.append(acc, part) })
}

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Lowercase a command head and drop button brackets, so [challenge],
## CHALLENGE and challenge all mean the same thing.
normalize_head : Str -> Str
normalize_head = |word| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(lower_ascii(word)), |b| b != 91 and b != 93))

## Every argument in this app is a number, a keyword, an ISO stamp or an
## answer, and all of those parsers accept lowercase, so lowercasing every
## word is safe and makes EPOCH, duration 1D 1H and zone UTC work too.
normalize_words : List(Str) -> List(Str)
normalize_words = |words|
    if List.is_empty(words) {
        words
    } else {
        List.concat([normalize_head(Commands.arg(words, 0))], List.map(List.drop_first(words, 1), lower_ascii))
    }

## `mode` is 0 before any conversion, 1 for an instant and 2 for a duration.
## An instant's `value` is epoch milliseconds; a duration's is seconds.
## The display offset is `offset` minutes east of UTC, or west when `east`
## is false. A zero offset is always stored as east.
## Arcade state: `game` is 0 off, 1 playing, 2 solved, 3 missed, 4 won and
## 5 lost. `round_no` runs 1 to 5 in a game, `tries` counts attempts left
## in the round, `qbase` is the rotating question offset and `plays` counts
## games started (kept when the arcade is off so questions keep rotating).
## `seed` is the host seed reduced to a question offset (0 to 7), kept in
## `qbase` while the arcade is off so snapshots preserve it. Every other
## arcade field is cleared while `game` is 0.
Model : { mode : U64, value : U64, east : Bool, offset : U64, message : Str, ok : Bool, game : U64, round_no : U64, score : I64, streak : U64, tries : U64, hinted : Bool, qbase : U64, plays : U64, seed : U64 }

title = "Epoch & Duration Converter"
app_id = "epoch-time-convert"
help = "Try epoch 0, millis 1500, iso 2024-01-15T12:30:00Z, duration 90061 or duration 1d 1h. Enter zone +05:30 to also show that offset, or challenge for arcade rounds (goal 400)."

day : U64
day = 86400

## Days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar.
epoch_days : U64
epoch_days = 719468

## 9999-12-31T23:59:59Z, the last second with a four-digit year.
max_seconds : U64
max_seconds = 253402300799

max_millis : U64
max_millis = max_seconds * 1000 + 999

## Durations stay under a million days.
max_span : U64
max_span = 1000000 * day

## UTC offsets in use run from -12:00 to +14:00; accept up to 14 hours either way.
max_offset : U64
max_offset = 14 * 60

init : U64 -> Model
init = |seed| { mode: 0, value: 0, east: Bool.True, offset: 0, message: help, ok: Bool.True, game: 0, round_no: 0, score: 0, streak: 0, tries: 0, hinted: Bool.False, qbase: seed % 8, plays: 0, seed: seed % 8 }

## A challenge in progress (playing, solved or missed, before the next
## round) locks the converter, example and reset: the converter would
## answer most questions outright, and reset would be a silent forfeit.
## Lab is the one documented way out, and it forfeits the score.
in_challenge : Model -> Bool
in_challenge = |model| model.game >= 1 and model.game <= 3

locked : Model -> Model
locked = |model| Commands.fail(model, "Locked during a challenge: answer, hint, next after the round, or lab to quit and forfeit the score.")

## Reset clears the conversion, but keeps the seed offset and games
## played so it cannot reroll the question rotation.
reset_model : Model -> Model
reset_model = |model| if in_challenge(model) { locked(model) } else { { ..init(model.seed), plays: model.plays } }

example : Model -> Model
example = |model| if in_challenge(model) { locked(model) } else { apply(model, ["epoch", "0"], Bool.False) }

## Every accepted command leaves a message that depends only on the state,
## so a restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = if model.game != 0 {
        game_message(model)
    } else {
        match model.mode {
            1 => "Times use the Gregorian calendar and ignore leap seconds."
            2 => "A day is counted as exactly 24 hours."
            _ => if model.offset == 0 { help } else { "Times will also show at ${zone_text(model.east, model.offset)}." }
        }
    }
    { ..model, ok: Bool.True, message }
}

apply : Model, List(Str), Bool -> Model
apply = |model, raw_words, restoring| {
    words = normalize_words(raw_words)
    command = Commands.arg(words, 0)
    count = List.len(words)
    if List.contains(["challenge", "play", "start"], command) and count == 1 {
        start_game(model)
    } else if command == "challenge" and count == 2 and Commands.arg(words, 1) == "off" {
        exit_game(model)
    } else if List.contains(["lab", "quit", "exit"], command) and count == 1 {
        exit_game(model)
    } else if List.contains(["answer", "guess"], command) and count >= 2 {
        answer_game(model, List.drop_first(words, 1))
    } else if List.contains(["hint", "clue"], command) and count == 1 {
        hint_game(model)
    } else if List.contains(["next", "continue"], command) and count == 1 {
        next_game(model)
    } else if command == "game" and count == 9 and restoring {
        restore_game(model, words)
    } else if command == "game" {
        Commands.fail(model, "Challenge state is restored from a snapshot, not typed: enter challenge to play.")
    } else if in_challenge(model) and List.contains(["epoch", "seconds", "millis", "milliseconds", "ms", "iso", "duration", "span", "zone", "offset"], command) {
        locked(model)
    } else if List.contains(["epoch", "seconds"], command) and count == 2 {
        instant(model, digits(Str.to_utf8(Commands.arg(words, 1)), 12), 1000)
    } else if List.contains(["millis", "milliseconds", "ms"], command) and count == 2 {
        instant(model, digits(Str.to_utf8(Commands.arg(words, 1)), 15), 1)
    } else if command == "iso" and count == 2 {
        parsed = parse_iso(Commands.arg(words, 1))
        if parsed.ok { settle({ ..model, mode: 1, value: parsed.value }) } else { Commands.fail(model, parsed.why) }
    } else if List.contains(["duration", "span"], command) and count >= 2 and count <= 5 {
        span = parse_span(List.drop_first(words, 1))
        if !span.ok {
            Commands.fail(model, "Write a duration as whole seconds, like 90061, or as parts like 1d 1h 1m 1s.")
        } else if span.value >= max_span {
            Commands.fail(model, "Choose a duration under 1000000 days.")
        } else {
            settle({ ..model, mode: 2, value: span.value })
        }
    } else if List.contains(["zone", "offset"], command) and count == 2 {
        zone = parse_zone(Commands.arg(words, 1))
        if zone.ok { settle({ ..model, east: zone.east, offset: zone.offset }) } else { Commands.fail(model, "Write an offset like +05:30, -08:00 or Z, at most 14 hours from UTC.") }
    } else {
        usage_fail(model, command)
    }
}

## Invalid input says what was wrong instead of silently repeating the
## converter help; undo and skip are refused by name because attempts,
## paid hints and rounds are final.
usage_fail : Model, Str -> Model
usage_fail = |model, command| {
    message = if command == "" {
        "Enter a command: epoch 0, duration 90061, challenge, or help."
    } else if List.contains(["challenge", "play", "start"], command) {
        "Usage: challenge (or challenge off to quit and forfeit the score)."
    } else if List.contains(["answer", "guess"], command) {
        "Usage: answer <text> (a weekday, month, year, unit or number)."
    } else if List.contains(["hint", "clue"], command) {
        "Usage: hint (costs 25, once per round)."
    } else if List.contains(["next", "continue"], command) {
        "Usage: next (after a round is solved or missed, or after a win or loss)."
    } else if List.contains(["lab", "quit", "exit"], command) {
        "Usage: lab (quits the challenge and forfeits the score)."
    } else if List.contains(["epoch", "seconds"], command) {
        "Usage: epoch <seconds>, like epoch 1700000000."
    } else if List.contains(["millis", "milliseconds", "ms"], command) {
        "Usage: millis <milliseconds>, like millis 1500."
    } else if command == "iso" {
        "Usage: iso <rfc3339>, like iso 2024-02-29T12:30:00Z."
    } else if List.contains(["duration", "span"], command) {
        "Usage: duration <seconds> or duration <parts...>, like duration 1d 1h."
    } else if List.contains(["zone", "offset"], command) {
        "Usage: zone <offset>, like zone +05:30 or zone Z."
    } else if List.contains(["example", "demo"], command) {
        "Usage: example"
    } else if List.contains(["reset", "restart"], command) {
        "Usage: reset"
    } else if List.contains(["help", "?", "commands"], command) {
        "Usage: help"
    } else if List.contains(["undo", "back"], command) {
        "No undo: attempts and paid hints are final. Enter next after the round, or lab to quit."
    } else if command == "skip" {
        "No free skip: finish the round, or lab to quit and forfeit the score."
    } else {
        "Unknown command \"${command}\". Enter help, epoch 0, duration 90061, or challenge."
    }
    Commands.fail(model, message)
}

instant : Model, { ok : Bool, value : U64 }, U64 -> Model
instant = |model, parsed, scale| {
    if !parsed.ok {
        Commands.fail(model, "Enter whole seconds or milliseconds, without signs, commas or a decimal point.")
    } else if parsed.value * scale > max_millis {
        Commands.fail(model, "Choose a time from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z.")
    } else {
        settle({ ..model, mode: 1, value: parsed.value * scale })
    }
}

## Arcade challenge: 5 rounds from a rotating set of 8 questions. Attempts
## taper as the rounds escalate: 3 in rounds 1-3, then 2 in pressure
## rounds 4-5. A solve scores 100/60/30 by wrong attempts used, plus a
## streak bonus of 10 per prior consecutive solve (at most 40). A hint
## costs 25, once a round; re-reading a paid hint is free, but there is no
## undo, no free skip and no mid-game restart. Reaching 400 wins (grade S
## in 4 rounds; in 5, A from 450, B from 425, otherwise C; perfect play
## is 460 in 4, and solving every round on the second attempt is
## exactly 400); finishing round 5 below 400 loses (grade D from 300,
## E from 150, otherwise F).
## The seed offsets the question rotation and each new game advances it.
## Answers ignore case, spaces, commas and underscores,
## so "answer Tue", "answer 946,684,800" and "answer 366 days" all count;
## weekday/month abbreviations and ms/ns unit short forms are accepted too.
## Verified answers: 1700000000 is 2023-11-14 (Tuesday), 2000-01-01 midnight
## UTC is 946684800, 1700000000000 has 13 digits (milliseconds), 2000-01-01
## to 2001-01-01 spans 366 days (leap year), 4102444800 is 2100-01-01,
## 2024-02-29 midnight UTC is 1709164800, 1000000000 is in September 2001,
## and 1700000000000000000 has 19 digits (nanoseconds).
q_index : Model -> U64
q_index = |model| (model.qbase + model.round_no - 1) % 8

question_prompt : U64 -> Str
question_prompt = |idx| match idx {
    0 => "Q: Epoch 1700000000 UTC falls on which weekday?"
    1 => "Q: Epoch seconds for 2000-01-01 at midnight UTC?"
    2 => "Q: Is 1700000000000 seconds, milliseconds, or nanoseconds?"
    3 => "Q: Days between epoch 946684800 and 978307200?"
    4 => "Q: Epoch 4102444800 UTC falls in which year?"
    5 => "Q: Epoch seconds for 2024-02-29 at midnight UTC?"
    6 => "Q: Epoch 1000000000 UTC falls in which month?"
    _ => "Q: Is 1700000000000000000 seconds, milliseconds, or nanoseconds?"
}

question_hint : U64 -> Str
question_hint = |idx| match idx {
    0 => "Hint: November 2023; 2023-11-01 was a Wednesday."
    1 => "Hint: 9 digits, starting 9466."
    2 => "Hint: Count the digits: 13; epoch seconds have 10."
    3 => "Hint: One calendar year, and 2000 was a leap year."
    4 => "Hint: January 1 of a century year, 2000 plus 100."
    5 => "Hint: 2024-01-01 was 1704067200; add 59 days."
    6 => "Hint: 2001, the ninth month of the year."
    _ => "Hint: Count the digits: 19."
}

question_reveal : U64 -> Str
question_reveal = |idx| match idx {
    0 => "Tuesday (2023-11-14)"
    1 => "946684800"
    2 => "milliseconds"
    3 => "366 days"
    4 => "2100"
    5 => "1709164800"
    6 => "September"
    _ => "nanoseconds"
}

answer_ok : U64, Str -> Bool
answer_ok = |idx, given| {
    accepted = match idx {
        0 => ["tuesday", "tue", "tues"]
        1 => ["946684800"]
        2 => ["milliseconds", "millisecond", "millis", "ms"]
        3 => ["366", "366days"]
        4 => ["2100"]
        5 => ["1709164800"]
        6 => ["september", "sept", "sep", "9", "09"]
        _ => ["nanoseconds", "nanosecond", "nanos", "ns"]
    }
    List.contains(accepted, given)
}

## Lowercase ASCII and drop everything that is not a letter or digit.
normalize_answer : Str -> Str
normalize_answer = |text| {
    lowered = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    kept = List.keep_if(lowered, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57))
    Str.from_utf8_lossy(kept)
}

goal_points : I64
goal_points = 400

## Attempts a round starts with: pressure rounds 4-5 allow only 2.
max_tries : U64 -> U64
max_tries = |round_no| if round_no >= 4 { 2 } else { 3 }

## Points a solve earns from this state: 100/60/30 by wrong attempts used
## this round, plus the streak bonus. On a solved round `streak` already
## counts this solve, so the bonus is 10 per streak step before it.
gain_for : Model -> U64
gain_for = |model| {
    wrongs = if model.tries >= max_tries(model.round_no) { 0 } else { max_tries(model.round_no) - model.tries }
    base_points = match wrongs {
        0 => 100
        1 => 60
        _ => 30
    }
    bonus_steps = if model.streak == 0 { 0 } else if model.streak - 1 > 4 { 4 } else { model.streak - 1 }
    base_points + bonus_steps * 10
}

grade_text : Model -> Str
grade_text = |model| if model.round_no <= 4 { "S" } else if model.score >= 450 { "A" } else if model.score >= 425 { "B" } else { "C" }

lose_grade_text : Model -> Str
lose_grade_text = |model| if model.score >= 300 { "D" } else if model.score >= 150 { "E" } else { "F" }

## The arcade message depends only on the arcade fields, so a restored
## snapshot reads exactly like the session that made it.
game_message : Model -> Str
game_message = |model| match model.game {
    1 => if model.tries == 1 {
        hint_part = if model.hinted { "${question_hint(q_index(model))} " } else { "" }
        "DANGER: last attempt! ${hint_part}Answer with answer <text>."
    } else if model.hinted {
        "${question_hint(q_index(model))} (hint paid -25; ${model.tries.to_str()} attempts left; answer <text>.)"
    } else if model.tries < max_tries(model.round_no) {
        "Not quite: ${model.tries.to_str()} attempts left. Try answer <text>, or hint (-25)."
    } else {
        "Answer with answer <text> (${max_tries(model.round_no).to_str()} attempts this round; goal 400); hint costs 25, next after the round."
    }
    2 => "Correct: ${question_reveal(q_index(model))}. +${gain_for(model).to_str()} pts (streak ${model.streak.to_str()}). Enter next."
    3 => "Out of attempts: the answer was ${question_reveal(q_index(model))}. Enter next."
    4 => "WIN! ${model.score.to_str()} pts in ${model.round_no.to_str()} rounds: grade ${grade_text(model)}. Enter challenge to play again, or lab to exit."
    5 => "LOSE: ${model.score.to_str()} pts after 5 rounds (goal 400), grade ${lose_grade_text(model)}. The answer was ${question_reveal(q_index(model))}. Enter challenge to retry, or lab to exit."
    _ => help
}

## Starting is refused mid-game so a bad round cannot be rerolled for
## free; quitting through lab first forfeits the score and still advances
## the rotation. `plays` is capped so snapshots stay replayable.
start_game : Model -> Model
start_game = |model| {
    if model.game == 1 or model.game == 2 or model.game == 3 {
        Commands.fail(model, "A challenge is already running: finish it, or lab to quit and forfeit the score.")
    } else {
        fresh = { ..model, game: 1, round_no: 1, score: 0, streak: 0, tries: max_tries(1), hinted: Bool.False, qbase: (model.seed + (model.plays % 8) * 5) % 8, plays: if model.plays >= 999999999 { model.plays } else { model.plays + 1 } }
        { ..fresh, ok: Bool.True, message: game_message(fresh) }
    }
}

exit_game : Model -> Model
exit_game = |model|
    if model.game == 0 {
        Commands.fail(model, "No challenge is running: enter challenge to start.")
    } else {
        settle({ ..model, game: 0, round_no: 0, score: 0, streak: 0, tries: 0, hinted: Bool.False, qbase: model.seed })
    }

answer_game : Model, List(Str) -> Model
answer_game = |model, words| {
    given = normalize_answer(Str.join_with(words, ""))
    if model.game != 1 {
        Commands.fail(model, "No round is waiting: enter challenge to start, or next after a finished round.")
    } else if given == "" {
        Commands.fail(model, "Answer with answer <text> (a weekday, month, year, unit or number).")
    } else if answer_ok(q_index(model), given) {
        solved = { ..model, streak: model.streak + 1 }
        total = model.score + U64.to_i64_wrap(gain_for(solved))
        phase = if total >= goal_points { 4 } else if model.round_no == 5 { 5 } else { 2 }
        done = { ..solved, game: phase, score: total }
        { ..done, ok: Bool.True, message: game_message(done) }
    } else {
        left = model.tries - 1
        phase = if left > 0 { 1 } else if model.round_no == 5 { 5 } else { 3 }
        done = { ..model, game: phase, tries: left, streak: if left > 0 { model.streak } else { 0 } }
        { ..done, ok: Bool.True, message: game_message(done) }
    }
}

hint_game : Model -> Model
hint_game = |model| {
    if model.game != 1 {
        Commands.fail(model, "Hints work during a challenge round: enter challenge to start.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: game_message(model) }
    } else {
        done = { ..model, score: model.score - 25, hinted: Bool.True }
        { ..done, ok: Bool.True, message: game_message(done) }
    }
}

next_game : Model -> Model
next_game = |model| {
    if model.game == 2 or model.game == 3 {
        fresh = { ..model, game: 1, round_no: model.round_no + 1, tries: max_tries(model.round_no + 1), hinted: Bool.False }
        { ..fresh, ok: Bool.True, message: game_message(fresh) }
    } else if model.game == 4 or model.game == 5 {
        start_game(model)
    } else {
        Commands.fail(model, "Next works after a round is solved or missed; enter challenge to start.")
    }
}

## Best score reachable on entering a round: perfect play through the
## earlier rounds, except entering round 5 caps at 395 because 400
## would already have won (a hinted second-attempt solve in round 4
## after perfect early rounds reaches exactly 395).
entering_cap : U64 -> I64
entering_cap = |round_no| match round_no {
    2 => 100
    3 => 210
    4 => 330
    5 => 395
    _ => 0
}

cumulative_cap : U64 -> I64
cumulative_cap = |round_no| match round_no {
    1 => 100
    2 => 210
    3 => 330
    4 => 460
    _ => 535
}

## Perfect gains for a run of consecutive solves starting a fresh streak.
streak_gain : U64 -> I64
streak_gain = |streak| if streak == 0 { 0 } else { U64.to_i64_wrap(streak * 100 + 5 * streak * (streak - 1)) }

## Best score on entering `round_no` carrying `streak` consecutive solves:
## a shorter streak means the round before the run was missed, which
## caps what the rounds before that miss could have banked.
prior_cap : U64, U64 -> I64
prior_cap = |round_no, streak|
    if streak + 1 >= round_no {
        entering_cap(round_no)
    } else {
        entering_cap(round_no - streak - 1) + streak_gain(streak)
    }

## Canonical snapshot segment, replayed by restore: phase, round, score
## biased by 10000 so it stays unsigned, streak, tries, hinted, question
## offset and games played. Ranges and phase consistency are checked, so a
## malformed segment fails and restore falls back to a fresh session.
restore_game : Model, List(Str) -> Model
restore_game = |model, words| {
    phase = digits(Str.to_utf8(Commands.arg(words, 1)), 1)
    round_no = digits(Str.to_utf8(Commands.arg(words, 2)), 1)
    biased = digits(Str.to_utf8(Commands.arg(words, 3)), 5)
    streak = digits(Str.to_utf8(Commands.arg(words, 4)), 1)
    tries = digits(Str.to_utf8(Commands.arg(words, 5)), 1)
    hinted = digits(Str.to_utf8(Commands.arg(words, 6)), 1)
    qbase = digits(Str.to_utf8(Commands.arg(words, 7)), 1)
    plays = digits(Str.to_utf8(Commands.arg(words, 8)), 9)
    score = U64.to_i64_wrap(biased.value) - 10000
    parsed = phase.ok and round_no.ok and biased.ok and streak.ok and tries.ok and hinted.ok and qbase.ok and plays.ok
    ranged = phase.value <= 5 and round_no.value <= 5 and biased.value >= 9000 and biased.value <= 11000 and streak.value <= 5 and tries.value <= 3 and hinted.value <= 1 and qbase.value <= 7 and score % 5 == 0
    ## Reachable states only: tries never exceed the round's allowance,
    ## and the score never exceeds what the rounds, streak, tries and
    ## paid hint so far could have banked (nor undercuts hinting and
    ## missing every earlier round). The win threshold accepts 300 so a
    ## legacy snapshot of a game won under the old goal still restores
    ## as a win, and a legacy off state carries qbase 0 (seed offset 0).
    hint_cost = if hinted.value == 1 { 25 } else { 0 }
    wrongs = if tries.value >= max_tries(round_no.value) { 0 } else { max_tries(round_no.value) - tries.value }
    base_points = match wrongs {
        0 => 100
        1 => 60
        _ => 30
    }
    bonus_steps = if streak.value == 0 { 0 } else if streak.value - 1 > 4 { 4 } else { streak.value - 1 }
    gain = U64.to_i64_wrap(base_points + bonus_steps * 10)
    prior_streak = if streak.value == 0 { 0 } else { streak.value - 1 }
    floor_score = -25 * (U64.to_i64_wrap(round_no.value) - 1) - hint_cost
    shaped = match phase.value {
        0 => round_no.value == 0 and score == 0 and streak.value == 0 and tries.value == 0 and hinted.value == 0
        1 => plays.value >= 1 and round_no.value >= 1 and tries.value >= 1 and tries.value <= max_tries(round_no.value) and streak.value < round_no.value and score < goal_points and score <= prior_cap(round_no.value, streak.value) - hint_cost and score >= floor_score
        2 => plays.value >= 1 and round_no.value >= 1 and round_no.value < 5 and streak.value >= 1 and streak.value <= round_no.value and tries.value >= 1 and tries.value <= max_tries(round_no.value) and score < goal_points and score <= cumulative_cap(round_no.value) and score - gain <= prior_cap(round_no.value, prior_streak) - hint_cost and score - gain >= floor_score
        3 => plays.value >= 1 and round_no.value >= 1 and round_no.value < 5 and streak.value == 0 and tries.value == 0 and score < goal_points and score <= entering_cap(round_no.value) - hint_cost and score >= floor_score
        4 => plays.value >= 1 and round_no.value >= 3 and streak.value >= 1 and streak.value <= round_no.value and tries.value >= 1 and tries.value <= max_tries(round_no.value) and score >= 300 and score <= cumulative_cap(round_no.value) and score - gain <= prior_cap(round_no.value, prior_streak) - hint_cost and score - gain >= floor_score
        _ => plays.value >= 1 and round_no.value == 5 and score < goal_points and tries.value <= 2 and ((tries.value == 0 and streak.value == 0 and score <= entering_cap(5) - hint_cost and score >= floor_score) or (tries.value >= 1 and streak.value >= 1 and score - gain <= prior_cap(5, prior_streak) - hint_cost and score - gain >= floor_score))
    }
    ## Recover the seed offset: off states store it in qbase, in-game
    ## states encode it through qbase and the games already started.
    seed = if phase.value == 0 or plays.value == 0 { qbase.value } else { (qbase.value + 40 - ((plays.value - 1) % 8 * 5) % 8) % 8 }
    if !parsed or !ranged or !shaped {
        Commands.fail(model, "That challenge state is not valid.")
    } else {
        restored = { ..model, game: phase.value, round_no: round_no.value, score, streak: streak.value, tries: tries.value, hinted: hinted.value == 1, qbase: qbase.value, plays: plays.value, seed }
        if phase.value == 0 { settle(restored) } else { { ..restored, ok: Bool.True, message: game_message(restored) } }
    }
}

## ASCII digits only, at least one and at most `most` of them.
digits : List(U8), U64 -> { ok : Bool, value : U64 }
digits = |bytes, most| {
    if List.is_empty(bytes) or List.len(bytes) > most {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

number_at : List(U8), U64, U64 -> { ok : Bool, value : U64 }
number_at = |bytes, start, len| {
    if start + len > List.len(bytes) { { ok: Bool.False, value: 0 } } else { digits(List.sublist(bytes, { start, len }), len) }
}

parse_zone : Str -> { ok : Bool, east : Bool, offset : U64 }
parse_zone = |text| {
    bytes = Str.to_utf8(text)
    if text == "Z" or text == "z" or text == "UTC" or text == "utc" {
        { ok: Bool.True, east: Bool.True, offset: 0 }
    } else {
        sign = RocText.byte_at(bytes, 0)
        hours = number_at(bytes, 1, 2)
        minutes = number_at(bytes, 4, 2)
        offset = hours.value * 60 + minutes.value
        if List.len(bytes) != 6 or (sign != 43 and sign != 45) or RocText.byte_at(bytes, 3) != 58 or !hours.ok or !minutes.ok or minutes.value > 59 or offset > max_offset {
            { ok: Bool.False, east: Bool.True, offset: 0 }
        } else {
            { ok: Bool.True, east: sign == 43 or offset == 0, offset }
        }
    }
}

zone_text : Bool, U64 -> Str
zone_text = |east, offset| {
    if offset == 0 {
        "Z"
    } else {
        sign = if east { "+" } else { "-" }
        "${sign}${two(offset / 60)}:${two(offset % 60)}"
    }
}

leap : U64 -> Bool
leap = |year| (year % 4 == 0 and year % 100 != 0) or year % 400 == 0

days_in_month : U64, U64 -> U64
days_in_month = |year, month| match month {
    2 => if leap(year) { 29 } else { 28 }
    4 => 30
    6 => 30
    9 => 30
    11 => 30
    _ => 31
}

## Days since 0000-03-01 for a date from year 1 on (Howard Hinnant's
## days_from_civil, shifted so every value stays unsigned).
days_from_civil : U64, U64, U64 -> U64
days_from_civil = |year, month, date| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + date - 1
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
}

## The inverse of days_from_civil.
civil_from_days : U64 -> { year : U64, month : U64, date : U64 }
civil_from_days = |z| {
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    date = doy - (153 * mp + 2) / 5 + 1
    month = if mp < 10 { mp + 3 } else { mp - 9 }
    year = if month <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }
    { year, month, date }
}

## The fraction's digits, up to the first byte that is not a digit.
fraction_digits : List(U8) -> U64
fraction_digits = |bytes| {
    counted = List.fold(bytes, { count: 0, done: Bool.False }, |acc, b| {
        if acc.done or b < 48 or b > 57 { { ..acc, done: Bool.True } } else { { ..acc, count: acc.count + 1 } }
    })
    counted.count
}

## RFC 3339 date-times: 2024-02-29T12:30:00Z, with an optional fraction of
## one to three digits and a Z or a +HH:MM / -HH:MM offset.
parse_iso : Str -> { ok : Bool, value : U64, why : Str }
parse_iso = |text| {
    bytes = Str.to_utf8(text)
    year = number_at(bytes, 0, 4)
    month = number_at(bytes, 5, 2)
    date = number_at(bytes, 8, 2)
    hour = number_at(bytes, 11, 2)
    minute = number_at(bytes, 14, 2)
    second = number_at(bytes, 17, 2)
    t = RocText.byte_at(bytes, 10)
    has_fraction = RocText.byte_at(bytes, 19) == 46
    places = if has_fraction { fraction_digits(List.drop_first(bytes, 20)) } else { 0 }
    fraction = number_at(bytes, 20, places)
    zone_start = if has_fraction { 20 + places } else { 19 }
    zone = parse_zone(Str.from_utf8_lossy(List.drop_first(bytes, zone_start)))
    millis = match places {
        1 => fraction.value * 100
        2 => fraction.value * 10
        3 => fraction.value
        _ => 0
    }
    shaped = List.len(bytes) >= 20 and RocText.byte_at(bytes, 4) == 45 and RocText.byte_at(bytes, 7) == 45 and (t == 84 or t == 116) and RocText.byte_at(bytes, 13) == 58 and RocText.byte_at(bytes, 16) == 58
    fields = year.ok and month.ok and date.ok and hour.ok and minute.ok and second.ok and (!has_fraction or (places >= 1 and places <= 3 and fraction.ok))
    if !shaped or !fields or !zone.ok {
        { ok: Bool.False, value: 0, why: "Write a time like 2024-02-29T12:30:00Z or 2024-02-29T12:30:00.250+05:30." }
    } else if year.value == 0 or month.value < 1 or month.value > 12 or date.value < 1 or date.value > days_in_month(year.value, month.value) {
        { ok: Bool.False, value: 0, why: "That calendar date does not exist." }
    } else if hour.value > 23 or minute.value > 59 or second.value > 59 {
        { ok: Bool.False, value: 0, why: "Use hours 00 to 23 and minutes and seconds 00 to 59." }
    } else {
        local = days_from_civil(year.value, month.value, date.value) * day + hour.value * 3600 + minute.value * 60 + second.value
        shift = zone.offset * 60
        utc = if zone.east { local - shift } else { local + shift }
        start = epoch_days * day
        if utc < start or utc - start > max_seconds {
            { ok: Bool.False, value: 0, why: "Choose a time from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z." }
        } else {
            { ok: Bool.True, value: (utc - start) * 1000 + millis, why: "" }
        }
    }
}

two : U64 -> Str
two = |n| RocText.zero_pad(n, 2)

three : U64 -> Str
three = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

## `seconds` counts from 0000-03-01; years shown here are always 1969 or later.
stamp : U64, U64, Str -> Str
stamp = |seconds, millis, suffix| {
    civil = civil_from_days(seconds / day)
    clock = seconds % day
    fraction = if millis == 0 { "" } else { ".${three(millis)}" }
    "${civil.year.to_str()}-${two(civil.month)}-${two(civil.date)}T${two(clock / 3600)}:${two(clock % 3600 / 60)}:${two(clock % 60)}${fraction}${suffix}"
}

span_text : U64 -> Str
span_text = |total| {
    parts = [
        { count: total / day, unit: "d" },
        { count: total % day / 3600, unit: "h" },
        { count: total % 3600 / 60, unit: "m" },
        { count: total % 60, unit: "s" },
    ]
    kept = List.keep_if(parts, |part| part.count > 0)
    if List.is_empty(kept) { "0s" } else { Str.join_with(List.map(kept, |part| "${part.count.to_str()}${part.unit}"), " ") }
}

## Whole seconds, or parts like 1d 1h 1m 1s with each unit at most once.
parse_span : List(Str) -> { ok : Bool, value : U64 }
parse_span = |words| {
    whole = digits(Str.to_utf8(Commands.arg(words, 0)), 12)
    if List.len(words) == 1 and whole.ok {
        whole
    } else {
        folded = List.fold(words, { ok: Bool.True, value: 0, seen: [] }, |acc, word| {
            bytes = Str.to_utf8(word)
            unit = List.last(bytes) ?? 0
            count = digits(List.drop_last(bytes, 1), 9)
            size = match unit {
                100 => day
                104 => 3600
                109 => 60
                115 => 1
                _ => 0
            }
            if !acc.ok or !count.ok or size == 0 or List.contains(acc.seen, unit) {
                { ..acc, ok: Bool.False }
            } else {
                { ok: Bool.True, value: acc.value + count.value * size, seen: List.append(acc.seen, unit) }
            }
        })
        { ok: folded.ok and !List.is_empty(words), value: folded.value }
    }
}

lines : Model -> List(Str)
lines = |model| {
    shown = match model.mode {
        1 => instant_lines(model)
        2 => [
            "Duration: ${span_text(model.value)}",
            "Seconds: ${model.value.to_str()}",
            "Milliseconds: ${(model.value * 1000).to_str()}",
        ]
        _ => []
    }
    ## A conversion made before the challenge stays hidden until the
    ## game ends, so it cannot sit on screen answering a round.
    if model.game == 0 {
        shown
    } else if in_challenge(model) {
        game_lines(model)
    } else {
        List.concat(shown, game_lines(model))
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    danger = if model.game == 1 and model.tries == 1 { " - DANGER: last attempt!" } else { "" }
    pressure = if model.round_no >= 4 { " - pressure round (2 attempts max)" } else { "" }
    head = [
        "GOAL: reach 400 | Challenge: score ${model.score.to_str()} | round ${model.round_no.to_str()}/5 | streak ${model.streak.to_str()}",
        question_prompt(q_index(model)),
        "Attempts left: ${model.tries.to_str()}${danger}${pressure}",
    ]
    if model.hinted { List.append(head, question_hint(q_index(model))) } else { head }
}

instant_lines : Model -> List(Str)
instant_lines = |model| {
    seconds = model.value / 1000
    millis = model.value % 1000
    absolute = epoch_days * day + seconds
    seconds_text = if millis == 0 { seconds.to_str() } else { "${seconds.to_str()}.${three(millis)}" }
    shown = [
        "UTC: ${stamp(absolute, millis, "Z")}",
        "Epoch seconds: ${seconds_text}",
        "Epoch milliseconds: ${model.value.to_str()}",
    ]
    if model.offset == 0 {
        shown
    } else {
        zone = zone_text(model.east, model.offset)
        local = if model.east { absolute + model.offset * 60 } else { absolute - model.offset * 60 }
        List.append(shown, "At ${zone}: ${stamp(local, millis, zone)}")
    }
}

snapshot : Model -> Str
snapshot = |m| {
    zone = if m.offset == 0 { [] } else { ["zone ${zone_text(m.east, m.offset)}"] }
    shown = match m.mode {
        1 => ["millis ${m.value.to_str()}"]
        2 => ["duration ${m.value.to_str()}"]
        _ => []
    }
    hinted = if m.hinted { "1" } else { "0" }
    arcade = if m.game == 0 and m.plays == 0 and m.qbase == 0 { [] } else { ["game ${m.game.to_str()} ${m.round_no.to_str()} ${I64.to_u64_wrap(m.score + 10000).to_str()} ${m.streak.to_str()} ${m.tries.to_str()} ${hinted} ${m.qbase.to_str()} ${m.plays.to_str()}"] }
    Str.join_with(List.concat(List.concat(zone, shown), arcade), "; ")
}

restore : Str -> Model
restore = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, "; ") }
    ## Only the canonical segment order snapshot writes: an optional
    ## zone, an optional shown conversion, an optional game segment.
    ## Duplicates and a conversion replayed after the game segment
    ## (which would unlock the converter mid-round) are refused.
    kinds = List.map(parts, |part| if Str.starts_with(part, "zone ") { "zone" } else if Str.starts_with(part, "millis ") { "millis" } else if Str.starts_with(part, "duration ") { "duration" } else if Str.starts_with(part, "game ") { "game" } else { "other" })
    canonical = List.contains(
        [
            [], ["zone"], ["millis"], ["duration"], ["game"],
            ["zone", "millis"], ["zone", "duration"], ["zone", "game"],
            ["millis", "game"], ["duration", "game"],
            ["zone", "millis", "game"], ["zone", "duration", "game"],
        ],
        kinds)
    replayed = List.fold(parts, { model: init(0), good: canonical }, |acc, part| {
        next = dispatch_line(acc.model, part, Bool.True)
        { model: next, good: acc.good and next.ok }
    })
    if replayed.good { replayed.model } else { init(0) }
}

## Oracles from published references: 1970-01-01 is epoch 0, 2000-01-01 is
## 946684800, 1700000000 is 2023-11-14T22:13:20Z, 9999-12-31T23:59:59Z is
## 253402300799, and 90061 = 86400 + 3600 + 60 + 1.
expect lines(example(init(0))) == ["UTC: 1970-01-01T00:00:00Z", "Epoch seconds: 0", "Epoch milliseconds: 0"]
expect lines(update(init(0), 1, "duration 90061")) == ["Duration: 1d 1h 1m 1s", "Seconds: 90061", "Milliseconds: 90061000"]
expect lines(update(init(0), 1, "duration 1d 1h 1m 1s")) == lines(update(init(0), 1, "duration 90061"))
expect lines(update(init(0), 1, "duration 1s 1m")) == ["Duration: 1m 1s", "Seconds: 61", "Milliseconds: 61000"]
expect lines(update(init(0), 1, "duration 0")) == ["Duration: 0s", "Seconds: 0", "Milliseconds: 0"]
expect lines(update(init(0), 1, "duration 2d")) == ["Duration: 2d", "Seconds: 172800", "Milliseconds: 172800000"]
expect List.first(lines(update(init(0), 1, "epoch 1700000000"))) == Ok("UTC: 2023-11-14T22:13:20Z")
expect lines(update(init(0), 1, "iso 2000-01-01T00:00:00Z")) == ["UTC: 2000-01-01T00:00:00Z", "Epoch seconds: 946684800", "Epoch milliseconds: 946684800000"]
expect lines(update(init(0), 1, "iso 2024-02-29T12:30:00.250+05:30")) == ["UTC: 2024-02-29T07:00:00.250Z", "Epoch seconds: 1709190000.250", "Epoch milliseconds: 1709190000250"]
expect lines(update(init(0), 1, "iso 2024-02-29t12:30:00.25z")) == ["UTC: 2024-02-29T12:30:00.250Z", "Epoch seconds: 1709209800.250", "Epoch milliseconds: 1709209800250"]
expect lines(update(init(0), 1, "iso 1969-12-31T19:00:00-05:00")) == lines(example(init(0)))
expect lines(update(init(0), 1, "millis 1500")) == ["UTC: 1970-01-01T00:00:01.500Z", "Epoch seconds: 1.500", "Epoch milliseconds: 1500"]
expect List.first(lines(update(init(0), 1, "epoch 253402300799"))) == Ok("UTC: 9999-12-31T23:59:59Z")
expect List.first(lines(update(init(0), 1, "millis 253402300799999"))) == Ok("UTC: 9999-12-31T23:59:59.999Z")
expect List.first(lines(update(init(0), 1, "epoch 951782400"))) == Ok("UTC: 2000-02-29T00:00:00Z")
expect List.first(lines(update(init(0), 1, "epoch 4107542400"))) == Ok("UTC: 2100-03-01T00:00:00Z")
# A chosen offset adds a local line, including one that falls in 1969.
expect List.last(lines(update(update(init(0), 1, "zone -05:00"), 1, "epoch 0"))) == Ok("At -05:00: 1969-12-31T19:00:00-05:00")
expect List.last(lines(update(update(init(0), 1, "epoch 1700000000"), 1, "zone +14:00"))) == Ok("At +14:00: 2023-11-15T12:13:20+14:00")
expect lines(update(update(update(init(0), 1, "zone +05:30"), 1, "zone Z"), 1, "epoch 0")) == lines(example(init(0)))
expect update(update(init(0), 1, "zone -00:00"), 1, "epoch 0") == example(init(0))
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "epoch 253402300800").ok
expect !update(init(0), 1, "millis 253402300800000").ok
expect !update(init(0), 1, "epoch -1").ok
expect !update(init(0), 1, "epoch 1.5").ok
expect !update(init(0), 1, "epoch 1,000").ok
expect !update(init(0), 1, "epoch").ok
expect update(init(0), 1, "iso 2023-02-29T00:00:00Z").message == "That calendar date does not exist."
expect update(init(0), 1, "iso 1969-12-31T23:59:59Z").message == "Choose a time from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z."
expect !update(init(0), 1, "iso 1970-01-01T05:00:00+05:30").ok
expect !update(init(0), 1, "iso 2024-01-01T24:00:00Z").ok
expect !update(init(0), 1, "iso 2024-01-01T23:59:60Z").ok
expect !update(init(0), 1, "iso 2024-01-01T00:00:00").ok
expect !update(init(0), 1, "iso 2024-01-01T00:00:00.1234Z").ok
expect !update(init(0), 1, "iso 2024-01-01T00:00:00.Z").ok
expect !update(init(0), 1, "iso 2024-01-01 00:00:00Z").ok
expect !update(init(0), 1, "iso 2024-1-01T00:00:00Z").ok
expect !update(init(0), 1, "duration 1x").ok
expect !update(init(0), 1, "duration 1d 1d").ok
expect !update(init(0), 1, "duration d").ok
expect !update(init(0), 1, "duration 1000000d").ok
expect !update(init(0), 1, "zone +14:01").ok
expect !update(init(0), 1, "zone 05:30").ok
expect !update(init(0), 1, "zone +5:30").ok
expect !update(init(0), 1, "convert 0").ok
expect lines(update(example(init(0)), 1, "epoch nope")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "millis 0"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(update(init(0), 1, "zone +05:30"), 1, "duration 61")) == "zone +05:30; duration 61"
expect restore("zone +05:30; duration 61") == update(update(init(0), 1, "zone +05:30"), 1, "duration 61")
expect restore(snapshot(update(init(0), 1, "zone -08:00"))) == update(init(0), 1, "zone -08:00")
expect restore("") == init(0) and snapshot(init(0)) == ""
expect restore("epoch 0") == init(0) and restore("millis 0; nope 1") == init(0) and restore("millis -1") == init(0)
expect view(restore(snapshot(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "Epoch & Duration Converter") and Str.contains(records(example(init(0))), "UTC: 1970-01-01T00:00:00Z")
expect Str.contains(stdio_view(update(init(0), 1, "duration 90061")), "Duration: 1d 1h 1m 1s")
# Arcade challenge: start, wrong, correct, hint, danger and next.
expect lines(update(init(0), 1, "challenge")) == ["GOAL: reach 400 | Challenge: score 0 | round 1/5 | streak 0", "Q: Epoch 1700000000 UTC falls on which weekday?", "Attempts left: 3"]
expect update(init(0), 1, "challenge").message == "Answer with answer <text> (3 attempts this round; goal 400); hint costs 25, next after the round."
expect update(update(init(0), 1, "challenge"), 1, "answer monday").message == "Not quite: 2 attempts left. Try answer <text>, or hint (-25)."
expect update(update(update(init(0), 1, "challenge"), 1, "answer monday"), 1, "answer TUE").score == 60
expect update(update(update(init(0), 1, "challenge"), 1, "answer monday"), 1, "answer TUE").message == "Correct: Tuesday (2023-11-14). +60 pts (streak 1). Enter next."
expect update(update(init(0), 1, "challenge"), 1, "hint").score == -25
expect update(update(init(0), 1, "challenge"), 1, "hint").message == "Hint: November 2023; 2023-11-01 was a Wednesday. (hint paid -25; 3 attempts left; answer <text>.)"
expect update(update(update(init(0), 1, "challenge"), 1, "hint"), 1, "hint").score == -25
expect update(update(update(init(0), 1, "challenge"), 1, "answer monday"), 1, "answer friday").message == "DANGER: last attempt! Answer with answer <text>."
expect List.last(lines(update(update(update(init(0), 1, "challenge"), 1, "answer monday"), 1, "answer friday"))) == Ok("Attempts left: 1 - DANGER: last attempt!")
expect List.fold(["challenge", "answer monday", "answer tue", "next", "answer 946,684,800"], init(0), |m, c| update(m, 1, c)).message == "Correct: 946684800. +110 pts (streak 2). Enter next."
expect List.fold(["challenge", "answer monday", "answer tue", "next", "answer 946,684,800"], init(0), |m, c| update(m, 1, c)).score == 170
expect List.fold(["challenge", "answer nope", "answer nope", "answer nope"], init(0), |m, c| update(m, 1, c)).message == "Out of attempts: the answer was Tuesday (2023-11-14). Enter next."
expect List.fold(["challenge", "answer nope", "answer nope", "answer nope", "next"], init(0), |m, c| update(m, 1, c)).round_no == 2
# Perfect play reaches 330 after 3 rounds and wins in 4 with grade S;
# solving every round on the second attempt wins in 5 with exactly 400
# and grade C, which also proves the 366-days and year-2100 answers.
expect List.fold(["challenge", "answer tuesday", "next", "answer 946684800", "next", "answer milliseconds"], init(0), |m, c| update(m, 1, c)).message == "Correct: milliseconds. +120 pts (streak 3). Enter next."
expect List.fold(["challenge", "answer tuesday", "next", "answer 946684800", "next", "answer milliseconds", "next", "answer 366 days"], init(0), |m, c| update(m, 1, c)).message == "WIN! 460 pts in 4 rounds: grade S. Enter challenge to play again, or lab to exit."
expect List.fold(["challenge", "answer tuesday", "next", "answer 946684800", "next", "answer milliseconds", "next", "answer 366 days"], init(0), |m, c| update(m, 1, c)).game == 4
expect List.fold(["challenge", "answer nope", "answer tue", "next", "answer nope", "answer 946684800", "next", "answer nope", "answer ms", "next", "answer nope", "answer 366 days", "next", "answer nope", "answer 2100"], init(0), |m, c| update(m, 1, c)).message == "WIN! 400 pts in 5 rounds: grade C. Enter challenge to play again, or lab to exit."
# Hinting every early round still wins in 5, with grade A at 500.
expect List.fold(["challenge", "hint", "answer tue", "next", "hint", "answer 946684800", "next", "hint", "answer ms", "next", "hint", "answer 366 days", "next", "answer 2100"], init(0), |m, c| update(m, 1, c)).message == "WIN! 500 pts in 5 rounds: grade A. Enter challenge to play again, or lab to exit."
# Last-attempt solves early, then perfect pressure rounds, fall 10 short.
expect List.fold(["challenge", "answer nope", "answer nope", "answer tue", "next", "answer nope", "answer nope", "answer 946684800", "next", "answer nope", "answer nope", "answer ms", "next", "answer 366 days", "next", "answer 2100"], init(0), |m, c| update(m, 1, c)).message == "LOSE: 390 pts after 5 rounds (goal 400), grade D. The answer was 2100. Enter challenge to retry, or lab to exit."
# Missing every round loses (pressure rounds 4-5 allow only 2 attempts);
# the next game rotates to later questions, proving the leap-day epoch,
# month and nanoseconds answers.
expect List.fold(["challenge", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "next", "answer nope", "answer nope"], init(0), |m, c| update(m, 1, c)).message == "LOSE: 0 pts after 5 rounds (goal 400), grade F. The answer was 2100. Enter challenge to retry, or lab to exit."
expect List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next"], init(0), |m, c| update(m, 1, c)).tries == 2
expect List.last(lines(List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next"], init(0), |m, c| update(m, 1, c)))) == Ok("Attempts left: 2 - pressure round (2 attempts max)")
expect List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next", "answer nope"], init(0), |m, c| update(m, 1, c)).message == "DANGER: last attempt! Answer with answer <text>."
expect List.fold(["challenge", "lab", "challenge"], init(0), |m, c| update(m, 1, c)).qbase == 5
expect List.contains(lines(List.fold(["challenge", "lab", "challenge"], init(0), |m, c| update(m, 1, c))), "Q: Epoch seconds for 2024-02-29 at midnight UTC?")
expect List.fold(["challenge", "lab", "challenge", "answer 1709164800", "next", "answer September", "next", "answer ns", "next", "answer tuesday"], init(0), |m, c| update(m, 1, c)).message == "WIN! 460 pts in 4 rounds: grade S. Enter challenge to play again, or lab to exit."
# Exiting, invalid arcade commands and the locked converter mid-game.
expect update(update(init(0), 1, "challenge"), 1, "challenge off").game == 0 and lines(update(update(init(0), 1, "challenge"), 1, "lab")) == []
expect snapshot(update(update(init(0), 1, "challenge"), 1, "lab")) == "game 0 0 10000 0 0 0 0 1"
expect !update(init(0), 1, "answer tuesday").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect !update(update(init(0), 1, "challenge"), 1, "next").ok
expect !update(update(init(0), 1, "challenge"), 1, "epoch 0").ok
expect update(update(init(0), 1, "challenge"), 1, "epoch 0").game == 1
expect Str.contains(view(init(0)), "Buttons: [example] [challenge] [help] [reset]")
expect Str.contains(stdio_view(update(init(0), 1, "challenge")), "GOAL: reach 400 | Challenge: score 0 | round 1/5 | streak 0")
# Arcade snapshots round-trip exactly; legacy snapshots restore arcade-off.
expect snapshot(List.fold(["challenge", "hint", "answer monday"], init(0), |m, c| update(m, 1, c))) == "game 1 1 9975 0 2 1 0 1"
expect restore(snapshot(List.fold(["challenge", "hint", "answer monday"], init(0), |m, c| update(m, 1, c)))) == List.fold(["challenge", "hint", "answer monday"], init(0), |m, c| update(m, 1, c))
expect snapshot(List.fold(["zone +05:30", "epoch 0", "challenge", "answer tuesday"], init(0), |m, c| update(m, 1, c))) == "zone +05:30; millis 0; game 2 1 10100 1 3 0 0 1"
expect restore(snapshot(List.fold(["zone +05:30", "epoch 0", "challenge", "answer tuesday"], init(0), |m, c| update(m, 1, c)))) == List.fold(["zone +05:30", "epoch 0", "challenge", "answer tuesday"], init(0), |m, c| update(m, 1, c))
expect restore(snapshot(update(update(init(0), 1, "challenge"), 1, "lab"))) == update(update(init(0), 1, "challenge"), 1, "lab")
expect restore("millis 0").game == 0 and restore("zone +05:30; duration 61").game == 0 and restore("").plays == 0
expect restore("game 9 1 10000 0 3 0 0 1") == init(0) and restore("game 1 1 10000 0 3 0 0") == init(0)

# Buttons are verbatim commands; case, brackets and word aliases work on
# the text box and terminal alike, including converter commands.
expect update(init(0), 1, "[example]").ok and update(init(0), 1, "[challenge]").game == 1 and update(init(0), 1, "[help]").ok and lines(update(init(0), 1, "[reset]")) == []
expect update(update(init(0), 1, "challenge"), 1, "[hint]").score == -25
expect List.fold(["challenge", "answer tue", "[next]"], init(0), |m, c| update(m, 1, c)).round_no == 2
expect update(init(0), 1, "CHALLENGE").game == 1 and update(update(init(0), 1, "challenge"), 1, "ANSWER TUE").score == 100
expect lines(update(init(0), 1, "EPOCH 0")) == lines(example(init(0)))
expect lines(update(init(0), 1, "duration 1D 1H")) == lines(update(init(0), 1, "duration 1d 1h"))
expect update(update(init(0), 1, "zone +05:30"), 1, "zone UTC") == init(0)
expect update(init(0), 1, "play").game == 1 and update(update(init(0), 1, "challenge"), 1, "clue").score == -25
expect update(update(init(0), 1, "challenge"), 1, "guess tue").score == 100
expect Str.contains(update(init(0), 1, "HELP").message, "goal 400") and update(init(0), 1, "RESET").ok
# No free restart, skip, undo or forged snapshot state; invalid input is
# answered specifically and leaves the round untouched.
expect !List.fold(["challenge", "answer nope", "challenge"], init(0), |m, c| update(m, 1, c)).ok
expect List.fold(["challenge", "answer nope", "challenge"], init(0), |m, c| update(m, 1, c)).tries == 2
expect !update(init(0), 1, "game 4 1 10460 4 2 0 0 1").ok and update(init(0), 1, "game 4 1 10460 4 2 0 0 1").game == 0
expect List.fold(["challenge", "hint", "answer nope", "game 1 1 10000 0 3 0 0 1"], init(0), |m, c| update(m, 1, c)).score == -25
expect List.fold(["challenge", "hint", "answer nope", "game 1 1 10000 0 3 0 0 1"], init(0), |m, c| update(m, 1, c)).tries == 2
expect Str.contains(update(update(init(0), 1, "challenge"), 1, "skip").message, "No free skip")
expect Str.contains(update(update(init(0), 1, "challenge"), 1, "undo").message, "No undo")
expect !update(init(0), 1, "lab").ok and !update(init(0), 1, "").ok
expect update(init(0), 1, "challenge extra").message == "Usage: challenge (or challenge off to quit and forfeit the score)."
expect update(init(0), 1, "answer").message == "Usage: answer <text> (a weekday, month, year, unit or number)."
expect Str.contains(update(init(0), 1, "frobnicate").message, "Unknown command")
expect List.fold(["challenge", "answer tue", "lab"], init(0), |m, c| update(m, 1, c)).score == 0
# The seed offsets the rotation, reset keeps seed and plays, and next
# after a win starts the rotated next game.
expect update(init(3), 1, "challenge").qbase == 3 and update(init(11), 1, "challenge").qbase == 3
expect List.contains(lines(update(init(3), 1, "challenge")), "Q: Days between epoch 946684800 and 978307200?")
expect List.fold(["challenge", "lab", "reset"], init(0), |m, c| update(m, 1, c)).plays == 1
expect List.fold(["challenge", "lab", "reset", "challenge"], init(0), |m, c| update(m, 1, c)).qbase == 5
expect List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next", "answer 366 days", "next"], init(0), |m, c| update(m, 1, c)).round_no == 1
expect List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next", "answer 366 days", "next"], init(0), |m, c| update(m, 1, c)).qbase == 5
# Snapshots preserve the seed offset; legacy wins still restore, and
# impossible arcade states fall back to a fresh session.
expect snapshot(init(3)) == "game 0 0 10000 0 0 0 3 0" and restore(snapshot(init(3))) == init(3)
expect restore(snapshot(update(init(3), 1, "challenge"))) == update(init(3), 1, "challenge")
expect restore("game 4 3 10330 3 3 0 0 1").game == 4
expect restore("game 4 3 10330 3 3 0 0 1").message == "WIN! 330 pts in 3 rounds: grade S. Enter challenge to play again, or lab to exit."
expect restore("game 1 1 10400 0 3 0 0 1") == init(0) and restore("game 2 1 10100 5 3 0 0 1") == init(0)
expect restore("game 5 5 10000 0 2 0 0 1") == init(0)

# The converter, example and reset are locked during a challenge, so a
# round cannot be answered by converting it, a conversion made before
# the challenge cannot sit on screen, and reset is no silent forfeit.
# Locked attempts cost no tries or points; lab is the way out.
expect !update(update(init(0), 1, "challenge"), 1, "iso 2000-01-01T00:00:00Z").ok
expect List.fold(["challenge", "epoch 1700000000", "duration 31622400", "zone +05:30", "example", "reset"], init(0), |m, c| update(m, 1, c)).tries == 3
expect List.fold(["challenge", "epoch 1700000000", "duration 31622400", "zone +05:30", "example", "reset"], init(0), |m, c| update(m, 1, c)).score == 0
expect lines(List.fold(["epoch 946684800", "challenge"], init(0), |m, c| update(m, 1, c))) == lines(update(init(0), 1, "challenge"))
expect List.first(lines(List.fold(["epoch 946684800", "challenge", "lab"], init(0), |m, c| update(m, 1, c)))) == Ok("UTC: 2000-01-01T00:00:00Z")
expect !List.fold(["challenge", "answer tue", "iso 2000-01-01T00:00:00Z"], init(0), |m, c| update(m, 1, c)).ok
expect !List.fold(["challenge", "answer tue", "next", "epoch 946684800"], init(0), |m, c| update(m, 1, c)).ok
expect !update(update(init(0), 1, "challenge"), 1, "[RESET]").ok and !update(update(init(0), 1, "challenge"), 1, "[Example]").ok
expect update(update(init(0), 1, "challenge"), 1, "[help]").ok
expect Str.contains(update(update(init(0), 1, "challenge"), 1, "epoch 1700000000").message, "Locked during a challenge")
# Win and lose played to completion with locked converter, example and
# reset attempts interleaved; both unlock the converter afterwards.
expect List.fold(["challenge", "epoch 1700000000", "answer tue", "next", "iso 2000-01-01T00:00:00Z", "answer 946684800", "next", "millis 1700000000000", "answer ms", "next", "duration 31622400", "answer 366 days"], init(0), |m, c| update(m, 1, c)).message == "WIN! 460 pts in 4 rounds: grade S. Enter challenge to play again, or lab to exit."
expect List.first(lines(List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next", "answer 366 days", "epoch 0"], init(0), |m, c| update(m, 1, c)))) == Ok("UTC: 1970-01-01T00:00:00Z")
expect List.fold(["challenge", "reset", "example", "answer nope", "answer nope", "answer nope", "next", "epoch 0", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "next", "answer nope", "answer nope"], init(0), |m, c| update(m, 1, c)).message == "LOSE: 0 pts after 5 rounds (goal 400), grade F. The answer was 2100. Enter challenge to retry, or lab to exit."
expect List.fold(["challenge", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "next", "answer nope", "answer nope", "next"], init(0), |m, c| update(m, 1, c)).round_no == 1
# Snapshot states no real game can reach are refused: banked points
# the rounds and streak cannot explain, extra pressure-round tries,
# a win before round 3, duplicate segments and a conversion replayed
# after the game segment. Tight but reachable states still restore.
expect restore("game 1 1 10395 0 3 0 0 1") == init(0) and restore("game 1 2 10100 0 3 0 0 1") == init(0)
expect restore("game 2 2 10210 1 3 0 0 1") == init(0) and restore("game 1 5 10000 0 3 0 0 1") == init(0)
expect restore("game 4 1 10460 1 3 0 0 1") == init(0) and restore("game 1 1 10001 0 3 0 0 1") == init(0)
expect restore("millis 0; millis 1") == init(0) and restore("zone +05:30; zone +01:00") == init(0)
expect restore("game 1 1 10000 0 3 0 0 1; millis 946684800000") == init(0)
expect restore("game 1 1 10000 0 3 0 0 1; game 4 4 10460 4 2 0 0 1") == init(0)
expect restore("game 1 5 10395 4 2 0 0 1").score == 395 and restore("game 5 5 10395 0 0 0 0 1").game == 5

# State-aware Buttons row: only commands valid in that state are offered,
# and a full win and a full loss are playable by button labels alone
# (answers still typed, as they need text).
expect Str.contains(view(update(init(0), 1, "challenge")), "Buttons: [hint] [help] [lab]") and !Str.contains(view(update(init(0), 1, "challenge")), "[example]")
expect Str.contains(view(List.fold(["challenge", "answer tue"], init(0), |m, c| update(m, 1, c))), "Buttons: [next] [help] [lab]")
expect Str.contains(view(List.fold(["[challenge]", "answer tue", "[next]", "answer 946684800", "[next]", "answer ms", "[next]", "answer 366 days"], init(0), |m, c| update(m, 1, c))), "Buttons: [next] [challenge] [example] [lab] [reset] [help]")
expect List.fold(["[challenge]", "answer tue", "[next]", "answer 946684800", "[next]", "answer ms", "[next]", "answer 366 days"], init(0), |m, c| update(m, 1, c)).game == 4
expect Str.contains(List.fold(["[challenge]", "answer nope", "answer nope", "answer nope", "[next]", "answer nope", "answer nope", "answer nope", "[next]", "answer nope", "answer nope", "answer nope", "[next]", "answer nope", "answer nope", "[next]", "answer nope", "answer nope"], init(0), |m, c| update(m, 1, c)).message, "LOSE:")
expect update(update(init(0), 1, "challenge"), 1, "[lab]").game == 0
# Help and usage errors are masked mid-round: no converter examples and
# no example answers, whichever question is live (seed 2 opens on the
# magnitude question).
expect Str.contains(update(update(init(0), 1, "challenge"), 1, "help").message, "GOAL: reach 400")
expect !Str.contains(update(update(init(2), 1, "challenge"), 1, "[help]").message, "1700000000000") and !Str.contains(update(update(init(2), 1, "challenge"), 1, "help").message, "millis")
expect !Str.contains(update(update(init(0), 1, "challenge"), 1, "answer").message, "tuesday") and !Str.contains(update(update(init(0), 1, "challenge"), 1, "answer !!!").message, "946684800")
expect update(update(init(0), 1, "challenge"), 1, "help").tries == 3 and update(update(init(0), 1, "challenge"), 1, "answer").tries == 3
# Remaining grade bands: perfect early rounds, a missed pressure round
# and a clean final solve win with 430 (grade B); two clean solves then
# three misses lose with 210 (grade E).
expect Str.contains(List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer ms", "next", "answer nope", "answer nope", "next", "answer 2100"], init(0), |m, c| update(m, 1, c)).message, "WIN! 430 pts in 5 rounds: grade B.")
expect Str.contains(List.fold(["challenge", "answer tue", "next", "answer 946684800", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "next", "answer nope", "answer nope"], init(0), |m, c| update(m, 1, c)).message, "LOSE: 210 pts after 5 rounds (goal 400), grade E.")
