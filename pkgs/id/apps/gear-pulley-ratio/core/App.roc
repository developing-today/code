import kit.Commands
import kit.Panel
import shared.Portions

status_program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })
safe_program = {
    ..status_program,
    snapshot: |model| (status_program.snapshot)({ ..model, message: snapshot_message(model.message) }),
    restore: |text| {
        restored = (status_program.restore)(text)
        { ..restored, message: snapshot_message(restored.message) }
    },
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
    program = safe_program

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
panel = |model| { app_id, title, lines: panel_lines(model), message: model.message, ok: model.ok }

## Calculator or challenge lines plus the challenge score/goal and the
## state-aware button row, so every surface (view, stdio, records)
## shows them. Challenge lines already carry the score/goal lines, so
## only the buttons are added there.
panel_lines : Model -> List(Str)
panel_lines = |model|
    if model.challenge.status != 0 {
        List.concat(lines(model), [buttons_for(model)])
    } else {
        List.concat(lines(model), [challenge_status_line(model), goal_line(model), buttons_for(model)])
    }

## Guarantee the score, GOAL/DANGER/grade and button lines survive
## panel rendering on every surface.
ensure_challenge_footer : Model, Str -> Str
ensure_challenge_footer = |model, text|
    if Str.contains(text, buttons_for(model)) and Str.contains(text, "Challenge Score:") and Str.contains(text, "GOAL:") {
        text
    } else {
        "${text}\n${challenge_status_line(model)}\n${goal_line(model)}\n${buttons_for(model)}"
    }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| ensure_challenge_footer(model, Panel.with_help(panel(model), "Try challenge, example, or help"))

stdio_view : Model -> Str
stdio_view = |model| ensure_challenge_footer(model, Panel.text(panel(model)))

records : Model -> Str
records = |model| ensure_challenge_footer(model, Panel.records(panel(model)))

## Reset and help are matched case-insensitively here (reset keeps the seed);
## everything else goes through Commands.dispatch exactly as before, with
## `apply` handling the challenge commands and their aliases.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = tokenize(raw)
    head = normalize_head(Commands.arg(words, 0))
    next = if List.len(words) == 1 and List.contains(reset_aliases, head) {
        reset_model(model)
    } else if List.len(words) == 1 and List.contains(help_aliases, head) {
        { ..model, ok: Bool.True, message: full_help }
    } else if List.len(words) > 1 and List.contains(reset_aliases, head) {
        Commands.fail(model, "Usage: reset")
    } else if List.len(words) > 1 and List.contains(help_aliases, head) {
        Commands.fail(model, "Usage: help")
    } else if head == "example" or head == "demo" {
        # Intercepted here (with or without arguments) because
        # Commands.dispatch answers "example" itself, bypassing apply,
        # its usage check and its calculator lock.
        apply(model, words)
    } else {
        Commands.dispatch(model, raw, 160, full_help, { reset: init, example, apply })
    }
    { ..next, message: snapshot_message(next.message) }
}

## `lines` holds the last calculator result and `command` the input that
## made it. The seed is reduced so snapshots stay small and exact.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool, seed : U64, challenge : ChallengeState }

## Arcade challenge state. Status: 0 idle, 1 playing, 2 won, 3 lost.
## Kind: 0 gear teeth, 1 pulley diameters in millimetres, 2/3 the same
## in reverse (find the input RPM). `prev` is a stack
## of encoded states (see encode_state) powering challenge undo.
ChallengeState : {
    status : U64,
    round : U64,
    score : I64,
    streak : U64,
    tries : U64,
    hint_used : Bool,
    kind : U64,
    driver : U64,
    driven : U64,
    input : U64,
    answer : U64,
    goal : U64,
    last_guess : U64,
    prev : List(Str),
}

title = "Gear & Pulley Ratio"
app_id = "gear-pulley-ratio"
help = "Enter the driving and driven gear teeth and the input RPM, like gear 12 36 900. For pulleys, enter the driving and driven diameters in millimetres, the input RPM and optionally the centre distance, like pulley 100 300 1500 500. Or type challenge for arcade rounds."
challenge_help = "Challenge (arcade): challenge/next/hint/undo/reset/help, case-insensitive (aliases play/skip/clue/back/restart); answer with a plain number. 3 tries/lives, correct +100 plus 10 per streak, 10 per unused try and 10 per round past the first (cap +50); hint -25 once per round, skipping a live round -25, goal 300 then +300. Every 4th round is reverse: find the input RPM. The calculator is locked while a round is live, and undo cannot take back a hint, guess or skip. next banks your score into a harder round; challenge after a finished round (or reset mid-challenge) starts fresh rounds, so revealed answers cannot be replayed. Undo is single-step. The Buttons: row only offers moves that work right now, and each label is a verbatim typed command."
full_help = "The first gear or pulley drives the second. Teeth are whole numbers; pulley diameters and the centre distance are millimetres. ${help} ${challenge_help}"

## State-aware button row: every label is an exact typed command that
## works in the current state (no dead Hint/Undo while idle, no Hint
## after the round ends, Undo only when it would actually undo), so
## the deck, text box and terminal all drive the same moves.
buttons_for : Model -> Str
buttons_for = |model| {
    undo = if undo_available(model) { " [undo]" } else { "" }
    if model.challenge.status == 1 {
        "Buttons: [hint] [next]${undo} [help] [reset]"
    } else if model.challenge.status == 0 {
        "Buttons: [challenge] [example]${undo} [help] [reset]"
    } else {
        "Buttons: [next] [challenge] [example]${undo} [help] [reset]"
    }
}

## Undo is offered exactly when undo_challenge would accept it.
undo_available : Model -> Bool
undo_available = |model|
    if List.is_empty(model.challenge.prev) {
        Bool.False
    } else {
        match decode_state(Commands.arg(model.challenge.prev, 0)) {
            Ok(restored) => restored.challenge.status != 1 or model.challenge.status == 2
            Err(_) => Bool.False
        }
    }
locked_message = "Calculator locked while a round is live, so it cannot give the answer away. Answer with a plain number, buy a hint (-25), skip with next (-25), or reset. It unlocks when the round ends."
goal_points = 300
challenge_aliases = ["challenge", "play", "start", "game", "arcade", "quiz"]
next_aliases = ["next", "skip", "continue"]
hint_aliases = ["hint", "clue"]
undo_aliases = ["undo", "back"]
reset_aliases = ["reset", "restart"]
help_aliases = ["help", "?", "h", "commands", "menu"]

idle_challenge : ChallengeState
idle_challenge = { status: 0, round: 0, score: 0, streak: 0, tries: 3, hint_used: Bool.False, kind: 0, driver: 0, driven: 0, input: 0, answer: 0, goal: goal_points, last_guess: 0, prev: [] }

init : U64 -> Model
init = |seed| { lines: [], command: "", message: help, ok: Bool.True, seed: seed % 1000003, challenge: idle_challenge }

example : Model -> Model
example = |model| apply(model, ["gear", "12", "36", "900"])

## Reset clears the challenge and score but keeps the last calculator
## result on screen, so the reset button never wipes the tool out from
## under the player. Resetting mid-challenge also advances the seed:
## the next challenge deals fresh rounds, so an answer revealed by a
## loss, skip or hint cannot be replayed for a free win. A reset with
## no challenge running keeps the seed (and the legacy snapshot).
reset_model : Model -> Model
reset_model = |model| {
    message =
        if model.challenge.status != 0 {
            "Reset - challenge and score cleared, calculator result kept; the next challenge deals fresh rounds. Type challenge to play, or gear/pulley to calculate."
        } else if !List.is_empty(model.lines) {
            "Reset - challenge and score cleared, calculator result kept. Type challenge to play, or gear/pulley to calculate."
        } else {
            help
        }
    seed = if model.challenge.status != 0 { (model.seed + 1) % 1000003 } else { model.seed }
    { ..init(seed), lines: model.lines, command: model.command, message }
}

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

## Challenge commands, their aliases and plain-number answers are matched
## case-insensitively. Gear/pulley calculator commands work whenever no
## round is live; during a round they are locked (see locked_message).
apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = normalize_words(raw_words)
    word = Commands.arg(words, 0)
    count = List.len(words)
    if List.contains(challenge_aliases, word) {
        if count == 1 or (count == 2 and Commands.arg(words, 1) == "start") { start_challenge(model) } else { Commands.fail(model, "Usage: challenge") }
    } else if List.contains(next_aliases, word) {
        if count == 1 { next_challenge(model) } else { Commands.fail(model, "Usage: next") }
    } else if List.contains(hint_aliases, word) {
        if count == 1 { hint_challenge(model) } else { Commands.fail(model, "Usage: hint") }
    } else if List.contains(undo_aliases, word) {
        if count == 1 { undo_challenge(model) } else { Commands.fail(model, "Usage: undo") }
    } else if List.contains(reset_aliases, word) {
        if count == 1 { reset_model(model) } else { Commands.fail(model, "Usage: reset") }
    } else if List.contains(help_aliases, word) {
        if count == 1 { { ..model, ok: Bool.True, message: full_help } } else { Commands.fail(model, "Usage: help") }
    } else if word == "example" or word == "demo" {
        if count != 1 {
            Commands.fail(model, "Usage: example")
        } else if model.challenge.status == 1 {
            Commands.fail(model, locked_message)
        } else {
            example(model)
        }
    } else if word == "gear" or word == "pulley" {
        # The calculator is the answer oracle for the round's own numbers,
        # so it locks while a round is live and unlocks at win/lose.
        if model.challenge.status == 1 {
            Commands.fail(model, locked_message)
        } else if word == "gear" {
            gear(model, words)
        } else {
            pulley(model, words)
        }
    } else if word == "answer" or word == "guess" {
        if count == 2 { guess_challenge(model, Commands.arg(words, 1)) } else { Commands.fail(model, "Usage: guess <plain number>") }
    } else if guess_shape(word) {
        if count == 1 or (count == 2 and Commands.arg(words, 1) == "rpm") {
            guess_challenge(model, word)
        } else {
            Commands.fail(model, "Answer with a plain number, like 450 or 450 rpm.")
        }
    } else if model.challenge.status == 1 and (Str.starts_with(word, "-") or Str.contains(word, "rpm")) {
        Commands.fail(model, "Answer with a plain number, like 450 or 450 rpm. No try used.")
    } else if model.challenge.status == 1 {
        Commands.fail(model, "Answer with a plain number (RPM), or use hint/next/undo/help. The calculator unlocks when the round ends.")
    } else {
        Commands.fail(model, help)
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

## Lowercase a command head and drop button brackets, so [Challenge],
## CHALLENGE and challenge all mean the same thing.
normalize_head : Str -> Str
normalize_head = |word| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(lower_ascii(word)), |b| b != 91 and b != 93))

## Every argument in this app is a number or a keyword, so lowercasing
## all words and dropping button brackets from each is safe and makes
## GEAR / 450 RPM / [gear 12 36 900] work too.
normalize_words : List(Str) -> List(Str)
normalize_words = |words| List.map(words, normalize_head)

is_number : Str -> Bool
is_number = |word| word != "" and List.len(Str.to_utf8(word)) <= 9 and List.all(Str.to_utf8(word), |b| b >= 48 and b <= 57)

## A plain-number answer token: digits, an optional leading +, and an
## optional .0, like 450, +450 or 450.0.
guess_shape : Str -> Bool
guess_shape = |token| {
    plain = if Str.starts_with(token, "+") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(token), 1)) } else { token }
    parts = Str.split_on(plain, ".")
    (List.len(parts) == 1 and is_number(plain))
    or (List.len(parts) == 2 and is_number(Commands.arg(parts, 0)) and is_number(Commands.arg(parts, 1)))
}

parse_guess : Str -> { ok : Bool, value : U64 }
parse_guess = |token| {
    plain = if Str.starts_with(token, "+") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(token), 1)) } else { token }
    parts = Str.split_on(plain, ".")
    value = Portions.amount(Commands.arg(parts, 0), 0)
    whole = List.len(parts) == 1 or (List.len(parts) == 2 and Commands.arg(parts, 1) == "0")
    { ok: whole and value != Portions.invalid and value >= 1 and value <= 999999, value }
}

gear : Model, List(Str) -> Model
gear = |model, words| {
    driver = Portions.amount(Commands.arg(words, 1), 0)
    driven = Portions.amount(Commands.arg(words, 2), 0)
    rpm = Portions.amount(Commands.arg(words, 3), 2)
    if List.len(words) != 4 {
        Commands.fail(model, help)
    } else if !within(driver, 1, 10000) or !within(driven, 1, 10000) {
        Commands.fail(model, "Use whole tooth counts from 1 to 10000.")
    } else if !within(rpm, 1, 99999999) {
        Commands.fail(model, "Use an input speed from 0.01 to 999999.99 RPM.")
    } else {
        done(model, words, drive(driver, driven, rpm), "Gears in mesh turn in opposite directions. Torque ignores friction losses.")
    }
}

pulley : Model, List(Str) -> Model
pulley = |model, words| {
    count = List.len(words)
    driver = Portions.amount(Commands.arg(words, 1), 1)
    driven = Portions.amount(Commands.arg(words, 2), 1)
    rpm = Portions.amount(Commands.arg(words, 3), 2)
    centre = if count == 5 { Portions.amount(Commands.arg(words, 4), 1) } else { 0 }
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(driver, 1, 99999) or !within(driven, 1, 99999) {
        Commands.fail(model, "Use pulley diameters from 0.1 to 9999.9 mm.")
    } else if !within(rpm, 1, 99999999) {
        Commands.fail(model, "Use an input speed from 0.01 to 999999.99 RPM.")
    } else if count == 5 and !within(centre, 1, 99999) {
        Commands.fail(model, "Use a centre distance from 0.1 to 9999.9 mm.")
    } else if count == 5 and 2 * centre <= driver + driven {
        Commands.fail(model, "The centre distance must be more than half of the two diameters added together, or the pulleys overlap.")
    } else {
        belt = if count == 5 { ["Belt length about ${scaled(belt_length(driver, driven, centre), 1)} mm"] } else { [] }
        done(model, words, List.concat(drive(driver, driven, rpm), belt), "Assumes an open belt that does not slip. Torque ignores friction losses.")
    }
}

## A calculator result replaces the old one but keeps the seed and any
## challenge in progress, so the two modes never disturb each other.
done : Model, List(Str), List(Str), Str -> Model
done = |model, words, result, message| { ..model, lines: result, command: Str.join_with(words, " "), ok: Bool.True, message }

## Ratio, output speed and torque for a driver turning a driven gear or
## pulley; `rpm` is in hundredths.
drive : U64, U64, U64 -> List(Str)
drive = |driver, driven, rpm| {
    torque = rounded(driven * 100, driver)
    ratio = if driven > driver {
        "Ratio ${fixed(torque)}:1 reduction"
    } else if driven < driver {
        "Ratio 1:${fixed(rounded(driver * 100, driven))} overdrive"
    } else {
        "Ratio 1.00:1, direct drive"
    }
    [
        ratio,
        "Output ${scaled(rounded(rpm * driver, driven), 2)} RPM from ${scaled(rpm, 2)} RPM",
        "Torque about ${fixed(torque)} times the input, before losses",
    ]
}

## Pi to ten digits, times 10^9.
pi_scaled : U64
pi_scaled = 3141592654

## Open belt length 2C + pi (D1 + D2) / 2 + (D2 - D1)^2 / 4C, in tenths of a
## millimetre, rounded half up once from the exact fraction.
belt_length : U64, U64, U64 -> U64
belt_length = |d1, d2, c| {
    n2 = pi_scaled * (d1 + d2)
    den2 = 2000000000
    diff = if d2 > d1 { d2 - d1 } else { d1 - d2 }
    n3 = diff * diff
    den3 = 4 * c
    carry = (2 * (n2 % den2) * den3 + 2 * (n3 % den3) * den2 + den2 * den3) / (2 * den2 * den3)
    2 * c + n2 / den2 + n3 / den3 + carry
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Hundredths with exactly two decimals, like 3.00.
fixed : U64 -> Str
fixed = |n| {
    cents = n % 100
    padding = if cents < 10 { "0" } else { "" }
    "${(n / 100).to_str()}.${padding}${cents.to_str()}"
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = if places == 1 { 10 } else { 100 }
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else if places == 2 and fraction < 10 {
        "${(n / unit).to_str()}.0${fraction.to_str()}"
    } else if places == 2 and fraction % 10 == 0 {
        "${(n / unit).to_str()}.${(fraction / 10).to_str()}"
    } else {
        "${(n / unit).to_str()}.${fraction.to_str()}"
    }
}

## Arcade challenge. Rounds are seeded and deterministic: the seed and round
## pick a reduced ratio p:q, a common factor for the teeth or diameters and
## a unit speed, so input = q x unit and the exact integer answer is
## p x unit. Later rounds widen p:q and drop the round-number speeds, so
## each next round is harder while the banked score carries over.
capped : U64, U64 -> U64
capped = |value, cap| if value > cap { cap } else { value }

hash_pick : U64, U64, U64, U64 -> U64
hash_pick = |seed, round, salt, span| {
    start = (seed % 1000003 + (round % 100000) * 7919 + salt * 104729) % 1000003
    once = (start * 1103515245 + 12345) % 2147483648
    twice = (once * 1103515245 + 12345) % 2147483648
    twice % span
}

make_round : U64, U64, I64, U64, U64 -> ChallengeState
make_round = |seed, round, score, streak, goal| {
    kind = hash_pick(seed, round, 0, 2)
    span = 3 + capped(round, 10)
    p = 1 + hash_pick(seed, round, 1, span)
    q_raw = 1 + hash_pick(seed, round, 2, span)
    q = if q_raw == p { (q_raw % span) + 1 } else { q_raw }
    common =
        if round == 1 {
            match hash_pick(seed, round, 3, 3) {
                0 => 6
                1 => 10
                _ => 12
            }
        } else if round == 2 {
            6 + hash_pick(seed, round, 3, 6)
        } else if round == 3 {
            5 + hash_pick(seed, round, 3, 6)
        } else {
            4 + hash_pick(seed, round, 3, 6)
        }
    unit =
        if round == 1 {
            50 * (2 + hash_pick(seed, round, 4, 5))
        } else if round == 2 {
            25 * (4 + hash_pick(seed, round, 4, 9))
        } else if round == 3 {
            10 * (9 + hash_pick(seed, round, 4, 24))
        } else if round == 4 {
            5 * (17 + hash_pick(seed, round, 4, 48))
        } else {
            53 + hash_pick(seed, round, 4, 248)
        }
    scale = if kind == 1 { 5 } else { 1 }
    # Every 4th round is reverse: the output speed is given and the input
    # speed is the answer. Kind 2/3 marks reverse gear/pulley; `input`
    # then holds the given output speed.
    reverse = round % 4 == 0
    {
        status: 1,
        round,
        score,
        streak,
        tries: 3,
        hint_used: Bool.False,
        kind: if reverse { kind + 2 } else { kind },
        driver: p * common * scale,
        driven: q * common * scale,
        input: if reverse { p * unit } else { q * unit },
        answer: if reverse { q * unit } else { p * unit },
        goal,
        last_guess: 0,
        prev: [],
    }
}

## Every challenge move first pushes the encoded state it replaces, so undo
## restores score, streak, tries and the calculator result together.
push_prev : Model -> List(Str)
push_prev = |model| List.take_first(List.concat([encode_state(model)], model.challenge.prev), 50)

with_prev : Model, ChallengeState, Str -> Model
with_prev = |model, challenge, message|
    { ..model, challenge: { ..challenge, prev: push_prev(model) }, ok: Bool.True, message }

start_challenge : Model -> Model
start_challenge = |model|
    if model.challenge.status == 1 {
        { ..model, ok: Bool.True, message: "Challenge already running - Round ${model.challenge.round.to_str()}. Answer with a plain number, or type hint/next/undo." }
    } else if model.challenge.status == 0 {
        with_prev(model, make_round(model.seed, 1, 0, 0, goal_points), "Challenge started! Round 1, 3 tries/lives, score 0, goal ${goal_points.to_str()}. Answer with a plain number; hint costs 25 and the calculator is locked until the round ends.")
    } else {
        # Restarting after a finished round advances the seed, so the
        # fresh run deals different rounds: an answer just revealed by
        # the win/loss cannot be replayed. next keeps score and seed.
        seed = (model.seed + 1) % 1000003
        challenge = { ..make_round(seed, 1, 0, 0, goal_points), prev: push_prev(model) }
        { ..model, seed, challenge, ok: Bool.True, message: "Challenge restarted with fresh rounds (score reset to 0, so revealed answers cannot be replayed)! Round 1, 3 tries/lives, goal ${goal_points.to_str()}. Answer with a plain number; hint costs 25." }
    }

next_challenge : Model -> Model
next_challenge = |model| {
    state = model.challenge
    if state.status == 0 {
        start_challenge(model)
    } else if state.status == 1 {
        # Skipping a live round reveals the answer, so it costs like a
        # hint and grades F; advancing after a win or loss is free.
        score = state.score - 25
        next = make_round(model.seed, state.round + 1, score, 0, state.goal)
        with_prev(model, next, "Skipped (-25, grade F) - answer was ${state.answer.to_str()} RPM. Score banked: ${score.to_str()}. Round ${next.round.to_str()} is harder - 3 tries/lives. Answer with a plain number.")
    } else {
        streak = if state.status == 2 { state.streak } else { 0 }
        next = make_round(model.seed, state.round + 1, state.score, streak, state.goal)
        with_prev(model, next, "Score banked: ${state.score.to_str()}. Round ${next.round.to_str()} is harder - 3 tries/lives. Answer with a plain number.")
    }
}

hint_text : ChallengeState -> Str
hint_text = |state| {
    low0 = (state.answer / 100) * 100
    low = if low0 == state.answer and low0 >= 50 { low0 - 50 } else { low0 }
    formula = if state.kind >= 2 { "input = output x driven / driver" } else { "output = input x driver / driven" }
    "Hint: ${formula}; between ${low.to_str()} and ${(low + 100).to_str()} RPM."
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    state = model.challenge
    if state.status == 0 {
        Commands.fail(model, "No challenge yet. Type challenge to start, then hint costs 25.")
    } else if state.status != 1 {
        Commands.fail(model, "Round over. Type next for a harder round, or challenge to restart.")
    } else if state.hint_used {
        { ..model, ok: Bool.True, message: "${hint_text(state)} (already paid for; score ${state.score.to_str()})" }
    } else {
        next = { ..state, score: state.score - 25, hint_used: Bool.True }
        with_prev(model, next, "${hint_text(state)} (-25) Score: ${next.score.to_str()}.")
    }
}

win_grade : ChallengeState -> Str
win_grade = |state|
    if state.tries == 3 and !state.hint_used {
        "S"
    } else if state.tries == 3 {
        "A"
    } else if state.tries == 2 {
        "B"
    } else {
        "C"
    }

## Points for winning from this (live) state.
gain_for : ChallengeState -> I64
gain_for = |state|
    100 + state.streak.to_i64_wrap() * 10
    + (if state.tries == 3 { 20 } else if state.tries == 2 { 10 } else { 0 })
    + capped(state.round - 1, 5).to_i64_wrap() * 10

## Most score a player can carry into this round: every earlier round
## won first-try with the streak and round bonuses maxed.
pre_max_score : U64 -> I64
pre_max_score = |round| {
    n = if round == 0 { 0 } else { round - 1 }
    m = if n == 0 { 0 } else { n - 1 }
    capped_sum = if n <= 6 { n * m / 2 } else { 5 * n - 15 }
    (120 * n + 5 * n * m + 10 * capped_sum).to_i64_wrap()
}

bump_goal : I64, U64 -> U64
bump_goal = |score, goal| if score >= goal.to_i64_wrap() { bump_goal(score, goal + goal_points) } else { goal }

guess_challenge : Model, Str -> Model
guess_challenge = |model, token| {
    state = model.challenge
    guess = parse_guess(token)
    if state.status == 0 {
        Commands.fail(model, "No challenge yet. Type challenge to start, or gear 12 36 900.")
    } else if state.status != 1 {
        Commands.fail(model, "Round over. Type next for a harder round, or challenge to restart.")
    } else if !guess.ok {
        Commands.fail(model, "Answer with a plain whole number above 0, like 450. No try used.")
    } else if guess.value == state.answer {
        bonus = state.streak.to_i64_wrap() * 10
        tries_bonus : I64
        tries_bonus = if state.tries == 3 { 20 } else if state.tries == 2 { 10 } else { 0 }
        round_bonus = capped(state.round - 1, 5).to_i64_wrap() * 10
        gain = gain_for(state)
        score = state.score + gain
        goal = bump_goal(score, state.goal)
        reached = if goal != state.goal { " Goal reached! New goal: ${goal.to_str()}." } else { "" }
        next = { ..state, status: 2, score, streak: state.streak + 1, goal, last_guess: guess.value }
        with_prev(model, next, "Correct! Answer is ${state.answer.to_str()} RPM. +${gain.to_str()} points (100 + streak bonus ${bonus.to_str()} + tries bonus ${tries_bonus.to_str()} + round bonus ${round_bonus.to_str()}). Grade: ${win_grade(state)}. Score: ${score.to_str()}.${reached} Type next for a harder round.")
    } else {
        direction = if guess.value > state.answer { "Too high" } else { "Too low" }
        tries = state.tries - 1
        if tries == 0 {
            next = { ..state, status: 3, streak: 0, tries: 0, last_guess: guess.value }
            with_prev(model, next, "${direction} - out of tries. You lose. Answer was ${state.answer.to_str()} RPM. Grade: F. Score: ${state.score.to_str()}. Type next for a harder round.")
        } else {
            danger = if tries == 1 { " DANGER: last try!" } else { "" }
            next = { ..state, streak: 0, tries, last_guess: guess.value }
            with_prev(model, next, "${direction}. ${tries.to_str()} tries left.${danger}")
        }
    }
}

undo_challenge : Model -> Model
undo_challenge = |model|
    if List.is_empty(model.challenge.prev) {
        Commands.fail(model, "Nothing to undo. Make a challenge move first.")
    } else {
        match decode_state(Commands.arg(model.challenge.prev, 0)) {
            Ok(restored) => {
                # Undo may not erase revealed information: taking back a
                # hint, a wrong guess, a loss or a skip would refund the
                # cost while the player keeps what it revealed. Undoing a
                # win, a start, or a next after win/lose gains nothing, so
                # those stay allowed.
                if restored.challenge.status == 1 and model.challenge.status != 2 {
                    Commands.fail(model, "Undo cannot take back a hint, guess or skip - that information is already revealed. Undo works after a win, a start, or a next.")
                } else {
                    # Single-step only: keeping the rest of the stack
                    # would let a second undo (win -> live -> idle or
                    # the previous round) refund a hint or wrong guess
                    # whose information is already revealed. A calculator
                    # result made since the undone move is kept (hidden
                    # while the restored round is live), not wiped.
                    challenge = { ..restored.challenge, prev: [] }
                    { ..restored, lines: model.lines, command: model.command, challenge, ok: Bool.True, message: "Undone (single-step) - score and tries restored, calculator result kept. Challenge Score: ${challenge.score.to_str()}." }
                }
            }
            Err(_) => Commands.fail(model, "Nothing to undo. Make a challenge move first.")
        }
    }

challenge_status_line : Model -> Str
challenge_status_line = |model| {
    state = model.challenge
    "Challenge Score: ${state.score.to_str()}  Challenge Goal: ${state.goal.to_str()}  Streak: ${state.streak.to_str()}  Tries: ${state.tries.to_str()}/3"
}

## One GOAL/DANGER/grade line for every state, so the stakes are on
## screen before the player commits: points still needed, what loses
## the round (or that challenge would reset the score), and the grade
## at stake or earned.
goal_line : Model -> Str
goal_line = |model| {
    state = model.challenge
    remaining = state.goal.to_i64_wrap() - state.score
    if state.status == 0 {
        "GOAL: ${state.goal.to_str()} pts. DANGER: 3 wrong answers lose a round. Grade: S/A/B/C/F."
    } else if state.status == 1 {
        danger = if state.tries == 1 { "last try - wrong loses" } else { "${state.tries.to_str()} wrong lose" }
        "GOAL: ${state.goal.to_str()} pts (${remaining.to_str()} to go). DANGER: ${danger}. Grade at stake: ${win_grade(state)}."
    } else if state.status == 2 {
        "GOAL: ${state.goal.to_str()} pts (${remaining.to_str()} to go). DANGER: challenge resets score. Grade: ${win_grade(state)}."
    } else {
        "GOAL: ${state.goal.to_str()} pts (${remaining.to_str()} to go). DANGER: challenge resets score. Grade: F."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    state = model.challenge
    phase = if state.status == 2 { "Won" } else if state.status == 3 { "Lost" } else { "Playing" }
    kind_name = if state.kind % 2 == 1 { "pulley" } else { "gear" }
    unit_name = if state.kind % 2 == 1 { "mm" } else { "teeth" }
    prompt =
        if state.kind >= 2 {
            "Goal: input RPM - ${kind_name} driver ${state.driver.to_str()} ${unit_name}, driven ${state.driven.to_str()} ${unit_name}, output ${state.input.to_str()} RPM"
        } else {
            "Goal: output RPM - ${kind_name} driver ${state.driver.to_str()} ${unit_name}, driven ${state.driven.to_str()} ${unit_name}, input ${state.input.to_str()} RPM"
        }
    feedback =
        if state.status == 2 {
            ["Won - Grade ${win_grade(state)}. Correct answer: ${state.answer.to_str()} RPM. Type next for harder."]
        } else if state.status == 3 {
            ["Lost - Grade F. Answer was ${state.answer.to_str()} RPM. Type next for harder."]
        } else if state.last_guess != 0 {
            direction = if state.last_guess > state.answer { "too high" } else { "too low" }
            danger = if state.tries == 1 { " DANGER: last try!" } else { "" }
            ["Last guess ${state.last_guess.to_str()}: ${direction}. Tries left: ${state.tries.to_str()}.${danger}"]
        } else {
            if state.kind >= 2 {
                ["Reverse round - find the input speed. 3 tries/lives."]
            } else {
                ["3 tries/lives. Exact answer banks 100 plus bonuses."]
            }
        }
    hint_line = if state.hint_used { [hint_text(state)] } else { [] }
    base = [
        "Challenge Round ${state.round.to_str()} - ${phase}",
        challenge_status_line(model),
        prompt,
        goal_line(model),
        "Answer with a plain number, or type hint (-25), next (-25 skip), undo.",
    ]
    List.concat(List.concat(base, feedback), hint_line)
}

## Challenge lines ride above the calculator result once the round ends;
## while it is live the old result is hidden, since calculating the
## round's own numbers beforehand would leave the answer on screen.
## With no challenge this is exactly the calculator result as before.
lines : Model -> List(Str)
lines = |model|
    if model.challenge.status == 1 {
        challenge_lines(model)
    } else if model.challenge.status != 0 {
        List.concat(challenge_lines(model), model.lines)
    } else {
        model.lines
    }

## Snapshots: a plain calculator session keeps the legacy form (just the
## gear/pulley command, or empty), so old snapshots restore unchanged. A
## challenge session encodes the whole state, the calculator command, the
## message as byte codes and the undo stack.
snapshot_message_byte : U8 -> U8
snapshot_message_byte = |byte| if byte >= 32 and byte <= 126 { byte } else { 63 }

snapshot_message : Str -> Str
snapshot_message = |message| Str.from_utf8_lossy(List.map(Str.to_utf8(message), snapshot_message_byte))

encode_state : Model -> Str
encode_state = |model| {
    state = model.challenge
    score_sign = if state.score < 0 { 1 } else { 0 }
    score_abs = if state.score < 0 { (0 - state.score).to_u64_wrap() } else { state.score.to_u64_wrap() }
    core = [model.seed, if model.ok { 1 } else { 0 }, state.status, state.round, score_sign, score_abs, state.streak, state.tries, if state.hint_used { 1 } else { 0 }, state.kind, state.driver, state.driven, state.input, state.answer, state.goal, state.last_guess]
    message = Str.join_with(List.map(Str.to_utf8(snapshot_message(model.message)), |b| b.to_str()), ",")
    "${Str.join_with(List.map(core, |n| n.to_str()), ",")};${model.command};${message}"
}

amount_at : List(Str), U64 -> U64
amount_at = |parts, idx| Portions.amount(Commands.arg(parts, idx), 0)

decode_message : Str -> Try(Str, [Bad])
decode_message = |text|
    if text == "" {
        Ok("")
    } else {
        parts = Str.split_on(text, ",")
        if List.len(parts) > 1000 or List.any(parts, |part| amount_at([part], 0) == Portions.invalid or amount_at([part], 0) < 32 or amount_at([part], 0) > 126) {
            Err(Bad)
        } else {
            Ok(Str.from_utf8_lossy(List.map(parts, |part| amount_at([part], 0).to_u8_wrap())))
        }
    }

calc_lines_for : Str -> Try(List(Str), [Bad])
calc_lines_for = |command|
    if command == "" {
        Ok([])
    } else if Str.starts_with(command, "gear ") or Str.starts_with(command, "pulley ") {
        result = apply(init(0), Str.split_on(command, " "))
        if result.ok { Ok(result.lines) } else { Err(Bad) }
    } else {
        Err(Bad)
    }

decode_state : Str -> Try(Model, [Bad])
decode_state = |text| {
    parts = Str.split_on(text, ";")
    core = Str.split_on(Commands.arg(parts, 0), ",")
    if List.len(parts) != 3 or List.len(core) != 16 or List.any(core, |part| amount_at([part], 0) == Portions.invalid) {
        Err(Bad)
    } else {
        seed = amount_at(core, 0)
        ok_num = amount_at(core, 1)
        status = amount_at(core, 2)
        round = amount_at(core, 3)
        score_sign = amount_at(core, 4)
        score_abs = amount_at(core, 5)
        streak = amount_at(core, 6)
        tries = amount_at(core, 7)
        hint_num = amount_at(core, 8)
        kind = amount_at(core, 9)
        driver = amount_at(core, 10)
        driven = amount_at(core, 11)
        input = amount_at(core, 12)
        answer = amount_at(core, 13)
        goal = amount_at(core, 14)
        last_guess = amount_at(core, 15)
        score = if score_sign == 1 { 0 - score_abs.to_i64_wrap() } else { score_abs.to_i64_wrap() }
        ranges = seed < 1000003 and ok_num <= 1 and status <= 3 and round <= 100000 and score_sign <= 1 and score_abs <= 10000000 and streak <= 100000 and tries <= 3 and hint_num <= 1 and kind <= 3 and driver <= 10000 and driven <= 10000 and input <= 1000000 and answer <= 1000000 and goal >= goal_points and goal <= 10000000 and goal % goal_points == 0 and last_guess <= 999999 and score < goal.to_i64_wrap()
        # A live or finished round must be exactly the seeded round for
        # this seed and round number, with a streak and score the game
        # could actually have produced - forged snapshots are rejected.
        expected = make_round(seed, round, 0, 0, goal_points)
        seeded = kind == expected.kind and driver == expected.driver and driven == expected.driven and input == expected.input and answer == expected.answer
        # A wrong guess resets the streak, so a win after one has
        # streak exactly 1 and a live round with tries spent has 0.
        streak_ok =
            if status == 2 {
                streak >= 1 and streak <= round and (tries == 3 or streak == 1)
            } else if status == 3 {
                streak == 0
            } else if status == 1 {
                if tries == 3 { streak < round } else { streak == 0 }
            } else {
                streak == 0
            }
        # Score must be reachable: earlier rounds bank at most
        # pre_max_score (at least -50 each, hint plus skip), this
        # round's hint is already deducted, and a win adds exactly
        # the gain its streak/tries/round earn.
        hint_cost = if hint_num == 1 { 25 } else { 0 }
        pre_max = pre_max_score(round)
        pre_min = if round == 0 { 0 } else { 0 - (50 * (round - 1)).to_i64_wrap() }
        streak_before = if streak == 0 { 0 } else { streak - 1 }
        gain_current = 100 + streak_before.to_i64_wrap() * 10 + (if tries == 3 { 20 } else if tries == 2 { 10 } else { 0 }) + capped(if round == 0 { 0 } else { round - 1 }, 5).to_i64_wrap() * 10
        score_low = if status == 2 { pre_min - hint_cost + gain_current } else { pre_min - hint_cost }
        score_high = if status == 2 { pre_max - hint_cost + gain_current } else { pre_max - hint_cost }
        score_ok = score >= score_low and score <= score_high
        # The goal only rises past a score actually reached.
        historical_max = if status == 2 { score_high } else { pre_max }
        goal_ok = goal >= goal_points and (goal == goal_points or (goal - goal_points).to_i64_wrap() <= historical_max)
        consistent =
            if !ranges {
                Bool.False
            } else if status == 0 {
                round == 0 and score == 0 and streak == 0 and tries == 3 and hint_num == 0 and kind == 0 and driver == 0 and driven == 0 and input == 0 and answer == 0 and goal == goal_points and last_guess == 0
            } else {
                round >= 1 and seeded and streak_ok and score_ok and goal_ok and ((status == 1 and tries >= 1 and last_guess != answer and (tries == 3) == (last_guess == 0)) or (status == 2 and tries >= 1 and last_guess == answer) or (status == 3 and tries == 0 and last_guess >= 1 and last_guess != answer))
            }
        if !consistent {
            Err(Bad)
        } else {
            match decode_message(Commands.arg(parts, 2)) {
                Err(_) => Err(Bad)
                Ok(message) =>
                    match calc_lines_for(Commands.arg(parts, 1)) {
                        Err(_) => Err(Bad)
                        Ok(calc_lines) => Ok({
                            lines: calc_lines,
                            command: Commands.arg(parts, 1),
                            message,
                            ok: ok_num == 1,
                            seed,
                            challenge: { status, round, score, streak, tries, hint_used: hint_num == 1, kind, driver, driven, input, answer, goal, last_guess, prev: [] },
                        })
                    }
            }
        }
    }
}

## One genuine challenge move, older state to newer, on challenge fields
## alone: help, errors and calculator work between moves change only the
## message/command, never these fields. Used to validate the undo stack
## in a restored snapshot, so undo cannot jump to an unrelated state.
valid_step : Model, Model -> Bool
valid_step = |older, newer| {
    o = older.challenge
    n = newer.challenge
    fresh = n.tries == 3 and !n.hint_used and n.last_guess == 0
    start = o.status != 1 and n.status == 1 and n.round == 1 and n.score == 0 and n.streak == 0 and n.goal == goal_points and fresh
    skip = o.status == 1 and n.status == 1 and n.round == o.round + 1 and n.score == o.score - 25 and n.streak == 0 and n.goal == o.goal and fresh
    advance = (o.status == 2 or o.status == 3) and n.status == 1 and n.round == o.round + 1 and n.score == o.score and n.streak == (if o.status == 2 { o.streak } else { 0 }) and n.goal == o.goal and fresh
    hint = o.status == 1 and !o.hint_used and n.status == 1 and n.round == o.round and n.score == o.score - 25 and n.streak == o.streak and n.tries == o.tries and n.hint_used and n.goal == o.goal and n.last_guess == o.last_guess
    wrong = o.status == 1 and o.tries >= 1 and n.round == o.round and n.score == o.score and n.streak == 0 and n.tries == o.tries - 1 and n.hint_used == o.hint_used and n.goal == o.goal and n.last_guess >= 1 and n.last_guess != o.answer and ((n.tries == 0 and n.status == 3) or (n.tries >= 1 and n.status == 1))
    correct = o.status == 1 and n.status == 2 and n.round == o.round and n.tries == o.tries and n.hint_used == o.hint_used and n.streak == o.streak + 1 and n.last_guess == o.answer and n.score == o.score + gain_for(o) and n.goal == bump_goal(n.score, o.goal)
    # Every move keeps the seed except a restart after a finished
    # round, which advances it by exactly one for fresh rounds.
    seed_ok = older.seed == newer.seed or (start and (o.status == 2 or o.status == 3) and newer.seed == (older.seed + 1) % 1000003)
    seed_ok and (start or skip or advance or hint or wrong or correct)
}

valid_chain : Model, List(Str) -> Bool
valid_chain = |newer, entries|
    if List.is_empty(entries) {
        Bool.True
    } else {
        match decode_state(Commands.arg(entries, 0)) {
            Ok(older) => valid_step(older, newer) and valid_chain(older, List.drop_first(entries, 1))
            Err(_) => Bool.False
        }
    }

snapshot : Model -> Str
snapshot = |model|
    if model.ok and model.challenge.status == 0 and model.seed == 0 and List.is_empty(model.challenge.prev) {
        model.command
    } else {
        "challenge1|${encode_state(model)}|${Str.join_with(model.challenge.prev, "~")}"
    }

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "challenge1|") {
        parts = Str.split_on(text, "|")
        if List.len(parts) != 3 {
            init(0)
        } else {
            match decode_state(Commands.arg(parts, 1)) {
                Err(_) => init(0)
                Ok(model) => {
                    prev = if Commands.arg(parts, 2) == "" { [] } else { Str.split_on(Commands.arg(parts, 2), "~") }
                    if List.len(prev) > 50 or !valid_chain(model, prev) {
                        init(0)
                    } else {
                        { ..model, challenge: { ..model.challenge, prev } }
                    }
                }
            }
        }
    } else if Str.starts_with(text, "gear ") or Str.starts_with(text, "pulley ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }

## Hand-checked oracles: 12 teeth driving 36 turn 900 RPM into 900 x 12 / 36
## = 300 RPM at 3x the torque. A 100 mm pulley driving 300 mm on 500 mm
## centres needs 1000 + 100 pi + 200^2 / 2000 = 1648.32 mm of belt.
expect lines(example(init(0))) == ["Ratio 3.00:1 reduction", "Output 300 RPM from 900 RPM", "Torque about 3.00 times the input, before losses"]
expect lines(update(init(0), 1, "gear 36 12 900")) == ["Ratio 1:3.00 overdrive", "Output 2700 RPM from 900 RPM", "Torque about 0.33 times the input, before losses"]
expect lines(update(init(0), 1, "gear 20 20 1750.5")) == ["Ratio 1.00:1, direct drive", "Output 1750.5 RPM from 1750.5 RPM", "Torque about 1.00 times the input, before losses"]
expect lines(update(init(0), 1, "gear 7 22 1000")) == ["Ratio 3.14:1 reduction", "Output 318.18 RPM from 1000 RPM", "Torque about 3.14 times the input, before losses"]
expect lines(update(init(0), 1, "gear 1 10000 0.01")) == ["Ratio 10000.00:1 reduction", "Output 0 RPM from 0.01 RPM", "Torque about 10000.00 times the input, before losses"]
expect List.get(lines(update(init(0), 1, "gear 10000 1 999999.99")), 1) == Ok("Output 9999999900 RPM from 999999.99 RPM")
expect lines(update(init(0), 1, "pulley 100 300 1500 500")) == ["Ratio 3.00:1 reduction", "Output 500 RPM from 1500 RPM", "Torque about 3.00 times the input, before losses", "Belt length about 1648.3 mm"]
expect lines(update(init(0), 1, "pulley 100 300 1500")) == ["Ratio 3.00:1 reduction", "Output 500 RPM from 1500 RPM", "Torque about 3.00 times the input, before losses"]
expect List.get(lines(update(init(0), 1, "pulley 50 50 3000 100.1")), 3) == Ok("Belt length about 357.3 mm")
expect belt_length(1000, 3000, 5000) == 16483 and belt_length(3000, 1000, 5000) == 16483
expect fixed(5) == "0.05" and fixed(1000000) == "10000.00" and scaled(5, 2) == "0.05" and scaled(50, 2) == "0.5" and scaled(16483, 1) == "1648.3"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "gear 0 36 900").ok
expect !update(init(0), 1, "gear 12 10001 900").ok
expect !update(init(0), 1, "gear 12.5 36 900").ok
expect !update(init(0), 1, "gear 12 36 0").ok
expect !update(init(0), 1, "gear 12 36").ok
expect !update(init(0), 1, "gear 12 36 900 1").ok
expect !update(init(0), 1, "pulley 100 300 1500 200").ok
expect !update(init(0), 1, "pulley 100 300 1500 0").ok
expect !update(init(0), 1, "pulley 0 300 1500").ok
expect !update(init(0), 1, "pulley 100 10000 1500").ok
expect !update(init(0), 1, "pulley 100 300 -5").ok
expect !update(init(0), 1, "belt 100 300 1500").ok
expect lines(update(example(init(0)), 1, "gear 12 0 900")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "gear 12 36 900"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "pulley 100 300 1500 500"))) == update(init(0), 1, "pulley 100 300 1500 500")
expect restore("") == init(0) and restore("belt 1") == init(0) and snapshot(init(0)) == ""
expect view(restore("gear 36 12 900")) == view(update(init(0), 1, "gear 36 12 900"))
expect Str.contains(view(example(init(0))), "Gear & Pulley Ratio") and Str.contains(records(example(init(0))), "Ratio 3.00:1 reduction")
expect {
    unsafe_notice = { ..update(init(0), 1, "challenge"), message: "The \u(01)" }
    saved = (safe_program.snapshot)(unsafe_notice)
    Str.contains(saved, "#status 1 The ?")
    and (safe_program.snapshot)((safe_program.restore)(saved)) == saved
}

## Arcade challenge oracles, hand-checked from the seeded rounds: seed 0
## round 1 is a 180 mm pulley driving 240 mm at 600 RPM, so the output is
## 600 x 180 / 240 = 450 RPM. Round 2 is 33 teeth driving 11 at 100 RPM
## (300 RPM) and round 3 is 45 mm driving 90 mm at 640 RPM (320 RPM).
expect {
    start = update(init(0), 1, "challenge")
    start.ok and start.challenge.status == 1 and start.challenge.round == 1 and start.challenge.tries == 3 and start.challenge.answer == 450
    and lines(start) == ["Challenge Round 1 - Playing", "Challenge Score: 0  Challenge Goal: 300  Streak: 0  Tries: 3/3", "Goal: output RPM - pulley driver 180 mm, driven 240 mm, input 600 RPM", "GOAL: 300 pts (300 to go). DANGER: 3 wrong lose. Grade at stake: S.", "Answer with a plain number, or type hint (-25), next (-25 skip), undo.", "3 tries/lives. Exact answer banks 100 plus bonuses."]
    and List.all(lines(start), |line| Str.count_utf8_bytes(line) <= 78)
}
expect {
    start = update(init(0), 1, "challenge")
    won = update(start, 1, "450")
    won.ok and won.challenge.status == 2 and won.challenge.score == 120 and won.challenge.streak == 1
    and Str.contains(won.message, "Correct!") and Str.contains(won.message, "Grade: S")
    and Str.contains(Str.join_with(lines(won), "\n"), "Won - Grade S")
    and !update(won, 1, "450").ok
}
expect {
    start = update(init(0), 1, "challenge")
    high = update(start, 1, "500")
    low = update(high, 1, "100")
    lost = update(low, 1, "999")
    Str.contains(high.message, "Too high") and high.challenge.tries == 2
    and Str.contains(low.message, "Too low") and Str.contains(low.message, "DANGER: last try") and low.challenge.tries == 1
    and lost.challenge.status == 3 and lost.challenge.tries == 0 and lost.challenge.streak == 0 and lost.challenge.score == 0
    and Str.contains(lost.message, "You lose") and Str.contains(lost.message, "Grade: F") and Str.contains(lost.message, "450 RPM")
    and Str.contains(Str.join_with(lines(lost), "\n"), "Lost - Grade F")
}
expect {
    start = update(init(0), 1, "challenge")
    hinted = update(start, 1, "hint")
    again = update(hinted, 1, "hint")
    won = update(hinted, 1, "450.0")
    hinted.challenge.score == -25 and hinted.challenge.hint_used and Str.contains(hinted.message, "between 400 and 500 RPM") and Str.contains(hinted.message, "(-25)")
    and again.challenge.score == -25 and Str.contains(again.message, "already paid")
    and won.challenge.score == 95 and Str.contains(won.message, "Grade: A")
}
expect {
    start = update(init(0), 1, "challenge")
    won = update(start, 1, "450")
    round2 = update(won, 1, "next")
    hinted = update(round2, 1, "hint")
    won2 = update(hinted, 1, "300 rpm")
    round3 = update(won2, 1, "next")
    won3 = update(round3, 1, "320")
    round2.challenge.round == 2 and round2.challenge.score == 120 and round2.challenge.tries == 3 and round2.challenge.answer == 300 and Str.contains(round2.message, "Score banked: 120") and Str.contains(round2.message, "harder")
    and Commands.arg(lines(round2), 2) == "Goal: output RPM - gear driver 33 teeth, driven 11 teeth, input 100 RPM"
    and won2.challenge.score == 235 and won2.challenge.streak == 2
    and round3.challenge.round == 3 and round3.challenge.answer == 320
    and won3.challenge.score == 395 and won3.challenge.goal == 600 and Str.contains(won3.message, "Goal reached")
}
expect {
    start = update(init(0), 1, "challenge")
    skipped = update(start, 1, "next")
    lost = update(update(update(start, 1, "500"), 1, "100"), 1, "999")
    after_lose = update(lost, 1, "next")
    skipped.challenge.round == 2 and skipped.challenge.score == -25 and skipped.challenge.streak == 0 and Str.contains(skipped.message, "Skipped (-25, grade F)") and Str.contains(skipped.message, "450 RPM")
    and after_lose.challenge.round == 2 and after_lose.challenge.status == 1 and after_lose.challenge.tries == 3
    and update(init(0), 1, "next").challenge.round == 1
}
expect {
    # Undo cannot erase revealed information: no hint refund, no try back.
    start = update(init(0), 1, "challenge")
    hinted = update(start, 1, "hint")
    unhinted = update(hinted, 1, "undo")
    wrong = update(start, 1, "500")
    unwrong = update(wrong, 1, "undo")
    lost = update(update(update(start, 1, "500"), 1, "100"), 1, "999")
    unlost = update(lost, 1, "undo")
    skipped = update(start, 1, "next")
    unskipped = update(skipped, 1, "undo")
    !unhinted.ok and unhinted.challenge.score == -25 and unhinted.challenge.hint_used
    and !unwrong.ok and unwrong.challenge.tries == 2 and unwrong.challenge.last_guess == 500
    and !unlost.ok and unlost.challenge.status == 3
    and !unskipped.ok and unskipped.challenge.round == 2 and unskipped.challenge.score == -25
    and Str.contains(unhinted.message, "already revealed")
    and !update(init(0), 1, "undo").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "450").ok
}
expect {
    # Undoing a win or a next gains nothing and stays allowed; re-winning
    # after an undone win banks the same 120 once, never twice.
    start = update(init(0), 1, "challenge")
    won = update(start, 1, "450")
    unwon = update(won, 1, "undo")
    reworn = update(unwon, 1, "450")
    round2 = update(reworn, 1, "next")
    back = update(round2, 1, "undo")
    unwon.challenge.status == 1 and unwon.challenge.score == 0 and unwon.challenge.tries == 3
    and reworn.challenge.score == 120 and back.challenge.status == 2 and back.challenge.score == 120
}
expect {
    start = update(init(0), 1, "CHALLENGE")
    hinted = update(start, 1, "[Hint]")
    won = update(hinted, 1, "guess 450")
    round2 = update(won, 1, "NEXT")
    back = update(round2, 1, "Undo")
    helped = update(back, 1, "HELP")
    reset = update(helped, 1, "RESET")
    start.challenge.status == 1 and hinted.challenge.score == -25 and won.challenge.status == 2
    and round2.challenge.round == 2 and back.challenge.round == 1 and back.challenge.status == 2
    and Str.contains(helped.message, "Challenge (arcade)") and helped.challenge.status == 2
    and reset.challenge.status == 0 and reset.challenge.score == 0 and lines(reset) == []
    and update(init(0), 1, "Play").challenge.status == 1 and update(start, 1, "clue").challenge.score == -25
}
expect {
    # The calculator would answer the round outright, so it locks while a
    # round is live (gear, pulley and example alike) and unlocks at the win.
    start = update(init(0), 1, "challenge")
    locked_gear = update(start, 1, "pulley 180 240 600")
    locked_example = update(start, 1, "example")
    won = update(start, 1, "450")
    calc = update(won, 1, "gear 12 36 900")
    !locked_gear.ok and Str.contains(locked_gear.message, "Calculator locked") and locked_gear.challenge.tries == 3 and locked_gear.challenge.score == 0
    and !locked_example.ok and Str.contains(locked_example.message, "Calculator locked")
    and won.challenge.status == 2 and won.challenge.score == 120
    and calc.ok and Commands.arg(lines(calc), 6) == "Ratio 3.00:1 reduction" and Commands.arg(lines(calc), 7) == "Output 300 RPM from 900 RPM"
    and lines(update(init(0), 1, "GEAR 12 36 900")) == lines(example(init(0)))
    and lines(update(init(0), 1, "Pulley 100 300 1500 500")) == lines(update(init(0), 1, "pulley 100 300 1500 500"))
}
expect {
    start = update(init(0), 1, "challenge")
    Str.count_utf8_bytes(buttons_for(start)) <= 78
    and buttons_for(start) == "Buttons: [hint] [next] [undo] [help] [reset]"
    and Str.contains(view(start), buttons_for(start)) and Str.contains(view(start), "Challenge Score: 0") and Str.contains(view(start), "Challenge Goal: 300")
    and Str.contains(records(start), buttons_for(start)) and Str.contains(records(start), "Challenge Score: 0") and Str.contains(records(start), "Goal: output RPM") and Str.contains(records(start), "GOAL: 300 pts") and Str.contains(records(start), "DANGER:")
    and Str.contains(stdio_view(start), buttons_for(start)) and Str.contains(stdio_view(start), "Grade at stake: S")
    and Str.contains(view(init(0)), "Buttons: [challenge] [example] [help] [reset]") and Str.contains(view(init(0)), "GOAL: 300 pts")
    and Str.contains(records(example(init(0))), "Challenge Score: 0") and Str.contains(records(example(init(0))), buttons_for(example(init(0))))
}
expect {
    start = update(init(0), 1, "challenge")
    invalid = update(start, 1, "abc")
    decimal = update(start, 1, "12.5")
    zero = update(start, 1, "0")
    invalid.challenge.tries == 3 and !invalid.ok and decimal.challenge.tries == 3 and !decimal.ok and zero.challenge.tries == 3 and !zero.ok
    and update(start, 1, "challenge").challenge.round == 1
    and update(init(7), 1, "challenge") == update(init(7), 1, "challenge")
    and update(init(7), 1, "challenge").challenge.answer == 500
    and update(update(init(7), 1, "challenge"), 1, "500").challenge.score == 120
}
expect {
    calc_first = update(init(0), 1, "pulley 100 300 1500 500")
    start = update(calc_first, 1, "challenge")
    hinted = update(start, 1, "hint")
    calc = hinted
    restore(snapshot(start)) == start and restore(snapshot(hinted)) == hinted and restore(snapshot(calc)) == calc
    and view(restore(snapshot(calc))) == view(calc)
    and restore("challenge1|bogus|") == init(0) and restore("challenge1|1,2,3;;|") == init(0)
    and snapshot(example(init(0))) == "gear 12 36 900" and lines(restore("gear 12 36 900")) == lines(example(init(0)))
    and lines(restore("pulley 100 300 1500 500")) == lines(update(init(0), 1, "pulley 100 300 1500 500"))
}

expect {
    # Reset clears the challenge and score but keeps the calculator
    # result (advancing the seed for fresh rounds); a reset with no
    # challenge keeps the legacy snapshot, and errors snapshot exactly.
    calc = update(init(0), 1, "gear 12 36 900")
    playing = update(calc, 1, "challenge")
    reset = update(playing, 1, "RESET")
    idle_reset = update(calc, 1, "[Reset]")
    bad = update(calc, 1, "gear 12 0 900")
    reset.challenge.status == 0 and reset.challenge.score == 0 and lines(reset) == lines(calc)
    and Str.contains(reset.message, "calculator result kept") and reset.seed == 1 and restore(snapshot(reset)) == reset and snapshot(idle_reset) == "gear 12 36 900"
    and lines(idle_reset) == lines(calc) and restore(snapshot(bad)) == bad and !bad.ok
}
expect {
    # Round 4 is reverse: 25 teeth driving 35 with 775 RPM out means
    # 775 x 35 / 25 = 1085 RPM in. Played to completion from seed 0:
    # 120 + 140 + 160 - 25 hint + 180 = 575, goal already raised to 600.
    r1 = update(update(init(0), 1, "challenge"), 1, "450")
    r2 = update(update(r1, 1, "next"), 1, "300")
    r3 = update(update(r2, 1, "next"), 1, "320")
    r4 = update(r3, 1, "next")
    hinted = update(r4, 1, "hint")
    won = update(hinted, 1, "1085")
    r4.challenge.round == 4 and r4.challenge.kind == 2 and r4.challenge.answer == 1085 and r4.challenge.score == 420
    and Commands.arg(lines(r4), 2) == "Goal: input RPM - gear driver 25 teeth, driven 35 teeth, output 775 RPM"
    and Str.contains(hinted.message, "input = output x driven / driver") and Str.contains(hinted.message, "between 1000 and 1100 RPM")
    and won.challenge.status == 2 and won.challenge.score == 575 and won.challenge.goal == 600 and Str.contains(won.message, "Grade: A")
    and restore(snapshot(r4)) == r4 and restore(snapshot(won)) == won
}
expect {
    # Forged snapshots are rejected: a consistent but non-seeded round
    # (90 driving 120 at 600 RPM) and an impossible streak both fail,
    # while the genuine seeded encoding restores.
    genuine = restore("challenge1|0,1,1,1,0,0,0,3,0,1,180,240,600,450,300,0;;|")
    forged_round = restore("challenge1|0,1,1,1,0,0,0,3,0,1,90,120,600,450,300,0;;|")
    forged_streak = restore("challenge1|0,1,1,1,0,299,99,3,0,1,180,240,600,450,300,0;;|")
    genuine.challenge.status == 1 and genuine.challenge.answer == 450
    and forged_round == init(0) and forged_streak == init(0)
}
expect {
    # Every button label is a verbatim valid command, and malformed
    # answers fail loudly without spending a try.
    start = update(init(0), 1, "[Challenge]")
    bad_rpm = update(start, 1, "450rpm")
    bad_neg = update(start, 1, "-450")
    skipped = update(start, 1, "[Next]")
    start.challenge.status == 1 and !bad_rpm.ok and bad_rpm.challenge.tries == 3
    and !bad_neg.ok and bad_neg.challenge.tries == 3 and Str.contains(bad_neg.message, "plain number")
    and skipped.challenge.round == 2 and skipped.challenge.score == -25
    and update(init(0), 1, "[Help]").ok and update(init(0), 1, "[Reset]").ok
}
expect {
    # Undo is single-step: undoing a hinted win cannot be followed by
    # undoing to idle, which would refund the hint with its range known.
    start = update(init(0), 1, "challenge")
    won = update(update(start, 1, "hint"), 1, "450")
    unwon = update(won, 1, "undo")
    again = update(unwon, 1, "undo")
    reworn = update(unwon, 1, "450")
    clean = update(start, 1, "450")
    clean_back = update(clean, 1, "undo")
    clean_again = update(clean_back, 1, "undo")
    unwon.challenge.status == 1 and unwon.challenge.score == -25 and unwon.challenge.hint_used
    and !again.ok and again.challenge.score == -25 and reworn.challenge.score == 95
    and clean_back.challenge.status == 1 and !clean_again.ok
    and update(clean_back, 1, "450").challenge.score == 120
}
expect {
    # A calculator result made before the round is hidden while it is
    # live (it could be the round's own numbers) and returns at the win;
    # "example" with arguments is a usage error, never a lock bypass.
    calc = update(init(0), 1, "pulley 180 240 600")
    playing = update(calc, 1, "challenge")
    bad_example = update(playing, 1, "example 1")
    won = update(playing, 1, "450")
    Str.contains(Str.join_with(lines(calc), "\n"), "Output 450 RPM")
    and !Str.contains(Str.join_with(lines(playing), "\n"), "Output 450 RPM")
    and !bad_example.ok and bad_example.challenge.tries == 3 and bad_example.challenge.score == 0
    and Str.contains(Str.join_with(lines(won), "\n"), "Output 450 RPM")
    and !update(init(0), 1, "example 1").ok and update(init(0), 1, "[Example]").ok
    and restore(snapshot(playing)) == playing
}
expect {
    # Forged scores/streaks/goals/messages beyond what play can reach
    # are rejected; the genuine round-1 win (120) restores.
    genuine = restore("challenge1|0,1,2,1,0,120,1,3,0,1,180,240,600,450,300,450;;|")
    forged_score = restore("challenge1|0,1,2,1,0,175,1,3,0,1,180,240,600,450,300,450;;|")
    forged_live = restore("challenge1|0,1,1,1,0,120,0,3,0,1,180,240,600,450,300,0;;|")
    forged_goal = restore("challenge1|0,1,2,1,0,120,1,3,0,1,180,240,600,450,600,450;;|")
    forged_streak = restore("challenge1|0,1,2,1,0,120,2,2,0,1,180,240,600,450,300,450;;|")
    forged_message = restore("challenge1|0,1,1,1,0,0,0,3,0,1,180,240,600,450,300,0;;65,10,66|")
    genuine.challenge.status == 2 and genuine.challenge.score == 120
    and forged_score == init(0) and forged_live == init(0) and forged_goal == init(0)
    and forged_streak == init(0) and forged_message == init(0)
    and pre_max_score(1) == 0 and pre_max_score(2) == 120 and pre_max_score(4) == 420
}
expect {
    # The undo stack must be a genuine move chain: a win whose stack
    # jumps straight from idle, or an idle state carrying a won stack,
    # is forged, while the real pre-win state restores and undoes once.
    genuine = restore("challenge1|0,1,2,1,0,120,1,3,0,1,180,240,600,450,300,450;;|0,1,1,1,0,0,0,3,0,1,180,240,600,450,300,0;;")
    forged_jump = restore("challenge1|0,1,2,1,0,120,1,3,0,1,180,240,600,450,300,450;;|0,1,0,0,0,0,0,3,0,0,0,0,0,0,300,0;;")
    forged_idle = restore("challenge1|0,1,0,0,0,0,0,3,0,0,0,0,0,0,300,0;;|0,1,2,1,0,120,1,3,0,1,180,240,600,450,300,450;;")
    back = update(genuine, 1, "[Undo]")
    genuine.challenge.status == 2 and forged_jump == init(0) and forged_idle == init(0)
    and back.challenge.status == 1 and back.challenge.score == 0 and !update(back, 1, "undo").ok
}
expect {
    # Win completion through every button verbatim: hinted win banks
    # 95, next round win banks 140 more, undo/re-win banks it once.
    start = update(init(0), 1, "[Challenge]")
    hinted = update(start, 1, "[Hint]")
    won = update(hinted, 1, "450")
    round2 = update(won, 1, "[Next]")
    won2 = update(round2, 1, "300")
    back = update(won2, 1, "[Undo]")
    reworn = update(back, 1, "300")
    helped = update(reworn, 1, "[Help]")
    reset = update(helped, 1, "[Reset]")
    won.challenge.score == 95 and round2.challenge.round == 2 and won2.challenge.score == 235
    and back.challenge.status == 1 and back.challenge.round == 2 and back.challenge.score == 95
    and reworn.challenge.score == 235 and helped.ok and helped.challenge.score == 235
    and reset.challenge.status == 0 and reset.challenge.score == 0
}
expect {
    # Lose completion: three wrong guesses lose round 1, next is a
    # harder round 2 that can also be lost, then challenge restarts
    # on fresh seed-1 rounds (answer 400, not the revealed 450).
    start = update(init(0), 1, "challenge")
    lost = update(update(update(start, 1, "500"), 1, "100"), 1, "999")
    unlost = update(lost, 1, "[Undo]")
    round2 = update(lost, 1, "[Next]")
    lost2 = update(update(update(round2, 1, "1"), 1, "2"), 1, "3")
    restarted = update(lost2, 1, "[Challenge]")
    lost.challenge.status == 3 and lost.challenge.score == 0 and !unlost.ok
    and round2.challenge.round == 2 and round2.challenge.tries == 3 and round2.challenge.answer == 300
    and lost2.challenge.status == 3 and lost2.challenge.tries == 0 and lost2.challenge.streak == 0
    and Str.contains(lost2.message, "Grade: F")
    and restarted.challenge.round == 1 and restarted.challenge.score == 0 and restarted.seed == 1 and restarted.challenge.answer == 400
}
expect {
    # The Buttons: row is state-aware and every label is a verbatim
    # typed command that works in that state: no dead hint/undo while
    # idle, undo disappears once a hint/guess makes it refuse, and the
    # round-over row drops hint (and undo after a loss).
    idle = init(0)
    start = update(idle, 1, "[challenge]")
    hinted = update(start, 1, "[hint]")
    wrong = update(start, 1, "500")
    won = update(start, 1, "450")
    lost = update(update(update(start, 1, "500"), 1, "100"), 1, "999")
    buttons_for(idle) == "Buttons: [challenge] [example] [help] [reset]"
    and buttons_for(start) == "Buttons: [hint] [next] [undo] [help] [reset]"
    and buttons_for(hinted) == "Buttons: [hint] [next] [help] [reset]"
    and buttons_for(wrong) == "Buttons: [hint] [next] [help] [reset]"
    and buttons_for(won) == "Buttons: [next] [challenge] [example] [undo] [help] [reset]"
    and buttons_for(lost) == "Buttons: [next] [challenge] [example] [help] [reset]"
    and update(idle, 1, "[example]").ok and update(idle, 1, "[help]").ok and update(idle, 1, "[reset]").ok
    and update(start, 1, "[next]").ok and update(start, 1, "[undo]").challenge.status == 0
    and update(hinted, 1, "[hint]").ok and update(won, 1, "[undo]").challenge.status == 1
    and Str.contains(goal_line(idle), "GOAL: 300 pts") and Str.contains(goal_line(wrong), "Grade at stake: B")
    and Str.contains(goal_line(won), "Grade: S") and Str.contains(goal_line(lost), "Grade: F")
    and List.all([idle, start, hinted, wrong, won, lost], |m| Str.count_utf8_bytes(buttons_for(m)) <= 78 and Str.count_utf8_bytes(goal_line(m)) <= 78)
}
expect {
    # A revealed answer cannot be replayed: losing round 1 (answer 450
    # shown) then restarting or resetting deals fresh seed-1 rounds
    # (40 teeth driving 10 at 100 RPM, answer 400), never round 1 again.
    lost = update(update(update(update(init(0), 1, "challenge"), 1, "500"), 1, "100"), 1, "999")
    restarted = update(lost, 1, "[challenge]")
    reset = update(lost, 1, "[reset]")
    after_reset = update(reset, 1, "[challenge]")
    won = update(update(init(0), 1, "challenge"), 1, "450")
    won_restart = update(won, 1, "[challenge]")
    Str.contains(lost.message, "450 RPM")
    and restarted.seed == 1 and restarted.challenge.answer == 400 and restarted.challenge.score == 0
    and Commands.arg(lines(restarted), 2) == "Goal: output RPM - gear driver 40 teeth, driven 10 teeth, input 100 RPM"
    and restore(snapshot(restarted)) == restarted and update(restarted, 1, "400").challenge.score == 120
    and reset.seed == 1 and after_reset.challenge.answer == 400
    and won_restart.seed == 1 and won_restart.challenge.answer == 400 and restore(snapshot(won_restart)) == won_restart
    and Str.contains(restarted.message, "fresh rounds")
}
expect {
    # Undoing a win keeps a calculator result made after the win: it is
    # hidden while the restored round is live and returns on the re-win.
    won = update(update(init(0), 1, "challenge"), 1, "450")
    calc = update(won, 1, "gear 12 36 900")
    back = update(calc, 1, "[undo]")
    reworn = update(back, 1, "450")
    back.challenge.status == 1 and back.challenge.score == 0
    and !Str.contains(Str.join_with(lines(back), "\n"), "Output 300 RPM")
    and Str.contains(Str.join_with(lines(reworn), "\n"), "Output 300 RPM")
    and reworn.challenge.score == 120 and restore(snapshot(back)) == back
}
expect {
    # Bracketed multi-word commands are verbatim too, and the idle
    # surfaces carry GOAL/DANGER/grade plus the state-aware row.
    bracketed = update(init(0), 1, "[gear 12 36 900]")
    lines(bracketed) == lines(example(init(0)))
    and Str.contains(view(init(0)), "DANGER: 3 wrong answers lose a round. Grade: S/A/B/C/F.")
    and Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
    and Str.contains(records(init(0)), "GOAL: 300 pts")
}
