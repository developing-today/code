import lib.RocNum
import lib.RocJson
import lib.Pointer
import rng.Rng
import midway.HistorySave
import primitives.OptionalCap

# Letter Lattice: a seeded 4x4 grid of letter dice. Players find words of three
# or more letters by chaining dice that touch (sideways or diagonally), using
# each die at most once per word, either by typing the word or by tracing its
# dice. Words score by length against the bundled word list; a round lasts 180
# ticks of one second, and the player wins by reaching the level's goal (a
# rising share of the board's points) before time runs out. Misses cost 3
# seconds and a nudge (hint) costs 5s and up, so spraying the dictionary
# is not free.
# Finding every word ends the round at once as a perfect win; found words
# refund a little clock (more when traced than typed). When a round ends the
# words nobody found are revealed, with a grade (S/A/B/C/D/F) for how far
# past the goal the score got (a loss caps at D, and S needs an unaided,
# debt-free board). Every deal after the first is a FRESH board, so a
# revealed or probed board can never be replayed for its answers: [restart]
# retries the level on a fresh board, [new] advances a level after a win,
# retries the level after a loss, and skips to a harder level mid-round.
# Non-winning deals carry clock debt (a shorter clock, shrinking until a
# board is won) so fishing for an easy board or farming nudges is not free;
# nudges are capped per board and their cost escalates until a win.
# Unrecognized text explains itself instead of failing silently; pointer
# events that are not clicks on a die stay silent so host pointer traffic
# cannot spam the round. The Buttons row is state-aware: the legal dice,
# then only the actions that do something right now.

Command : [
    Reset,
    NewBoard,
    Tick,
    EndRound,
    Enter,
    ClearPath,
    Back,
    Hint,
    Die(U64),
    Guess(Str),
    Help,
    Invalid,
    Ignored,
]

Model : {
    seed : U64,
    puzzle : U64,
    grid : List(U8),
    words : List(Str),
    found : List(Str),
    path : List(U64),
    score : U64,
    seconds : U64,
    misses : U64,
    over : Bool,
    message : Str,
    history : List(Str),
}

Game := {}.{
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

side : U64
side = 4

round_seconds : U64
round_seconds = 180

min_words : U64
min_words = 15

help_line : Str
help_line = "Type a word, or trace one with the dice buttons then [go] (or the last die again). [takeback] undoes a die; [nudge] hints (max 3 a board, cost 5s then 10s, 15s and up, carrying until you win a board); misses cost 3s; found words refund 2s, traced words 3s. [restart] deals a fresh board at this level on a shorter clock; [new] advances after a win, retries the level after a loss, and skips harder mid-round. [?] shows the rules."

intro : Str
intro = "Find words of three or more letters by chaining touching dice, each die once per word. GOAL: reach the goal score before time runs out, then chase a better grade. DANGER: misses cost 3s and retries shrink the clock, and ending a round reveals its words - the next board is always a fresh one, never a replay."

## The declared button row, rebuilt from the state: while playing, every
## die that can legally extend the path (all sixteen on an empty path),
## then only the actions that do something now - [go] once the path can
## submit, [takeback]/[clear] once it holds a die, [nudge] while one is
## left and affordable. Over, only [new] (and [?]) continue. Every token
## is an exact accepted command, so a round can be won (trace words with
## the dice, [go], [end]) or lost ([end]) on buttons alone, and the row
## never names a word or a die that is not a legal next step.
buttons_line : Model -> Str
buttons_line = |model| {
    if model.over {
        "Buttons: [new] [?]"
    } else {
        last = List.last(model.path) ?? 99
        legal = List.keep_if(dice, |die| if List.len(model.path) == 0 { Bool.True } else { !List.contains(model.path, die) and adjacent(last, die) })
        dice_buttons = List.map(legal, |die| "[${lower_ascii(die_name(die))}]")
        submit = if List.len(model.path) >= 3 { ["[go]"] } else { [] }
        edit_path = if List.len(model.path) > 0 { ["[takeback]", "[clear]"] } else { [] }
        nudge = if hint_available(model) { ["[nudge]"] } else { [] }
        actions = List.concat(List.concat(submit, edit_path), List.concat(nudge, ["[end]", "[new]", "[restart]", "[?]"]))
        "Buttons: ${Str.join_with(List.concat(dice_buttons, actions), " ")}"
    }
}

## Letter frequencies for one die face: 64 letters, vowels and common
## consonants weighted up.
bag : List(U8)
bag = Str.to_utf8("EEEEEEEEAAAAAAIIIIIOOOOOTTTTTNNNNRRRRSSSSLLLUUDDGGCCMMPPHHBFYWKV")

dice : List(U64)
dice = List.map_with_index(List.repeat(0, 16), |_zero, i| i)

four : List(U64)
four = [0, 1, 2, 3]

# --- the board -----------------------------------------------------------------

init : U64 -> Model
init = |seed| board_model(seed, seed, intro)

board_model : U64, U64, Str -> Model
board_model = |seed, puzzle, message| {
    dealt = deal(puzzle, 0)
    {
        seed: seed,
        puzzle: dealt.puzzle,
        grid: dealt.grid,
        words: dealt.words,
        found: [],
        path: [],
        score: 0,
        seconds: round_seconds,
        misses: 0,
        over: Bool.False,
        message: message,
        history: [],
    }
}

## Sixteen dice rolled from the board number.
roll : U64 -> List(U8)
roll = |puzzle| {
    rolled = List.fold(dice, { faces: [], r: U64.bitwise_xor(puzzle, 5871781006564002453) }, |acc, _die| {
        r = Rng.step(acc.r)
        { faces: List.append(acc.faces, List.get(bag, r % 64) ?? 69), r: r }
    })
    rolled.faces
}

## The first board along the chain from this number that holds at least
## fifteen words from the list, trying twenty before settling for the
## richest board seen (never a near-empty dead end when a richer roll
## went past). Identical to first-fit whenever any board qualifies.
deal : U64, U64 -> { puzzle : U64, grid : List(U8), words : List(Str) }
deal = |puzzle, tries| {
    grid = roll(puzzle)
    words = List.keep_if(corpus, |w| traceable(grid, Str.to_utf8(w)))
    if List.len(words) >= min_words or tries >= 20 {
        { puzzle: puzzle, grid: grid, words: words }
    } else {
        rest = deal(Rng.step(puzzle), tries + 1)
        if List.len(words) > List.len(rest.words) {
            { puzzle: puzzle, grid: grid, words: words }
        } else {
            rest
        }
    }
}

adjacent : U64, U64 -> Bool
adjacent = |a, b| a != b and RocNum.abs_diff(a % side, b % side) <= 1 and RocNum.abs_diff(a / side, b / side) <= 1

die_bit : U64 -> U64
die_bit = |die| U64.shl_wrap(1, die.to_u8_wrap())

## Whether the word can be traced through touching dice, each used once.
traceable : List(U8), List(U8) -> Bool
traceable = |grid, word| List.any(dice, |die| trace_from(grid, word, 0, die, 0))

trace_from : List(U8), List(U8), U64, U64, U64 -> Bool
trace_from = |grid, word, i, die, used| {
    if (List.get(grid, die) ?? 0) != (List.get(word, i) ?? 1) {
        Bool.False
    } else if i + 1 == List.len(word) {
        Bool.True
    } else {
        now = U64.bitwise_or(used, die_bit(die))
        List.any(dice, |next| U64.bitwise_and(now, die_bit(next)) == 0 and adjacent(die, next) and trace_from(grid, word, i + 1, next, now))
    }
}

points : Str -> U64
points = |word| {
    n = Str.count_utf8_bytes(word)
    if n <= 4 { 1 } else if n == 5 { 2 } else if n == 6 { 3 } else if n == 7 { 5 } else { 11 }
}

plural : U64, Str -> Str
plural = |n, one| if n == 1 { "${n.to_str()} ${one}" } else { "${n.to_str()} ${one}s" }

summary : Model -> Str
summary = |model| "${plural(List.len(model.found), "word")} for ${plural(model.score, "point")}"

# --- levels, goal, verdict ---------------------------------------------------------
# Level is derived from the canonical history, so no new model field is
# needed and legacy snapshots replay to the same hash. The deal tokens say
# how the board was reached: "new" only after a win (level up, debt and
# nudge cost cleared), "forfeit" for a mid-round skip (level up, debt up),
# "onward" after a loss and "reset" for a restart (same level, debt up).
# The goal is a rising share of the board's total points: 25% on level 1,
# +10 points a level, capped at 75% from level 6.

level : Model -> U64
level = |model| 1 + List.fold(model.history, 0, |acc, token| if token == "new" or token == "forfeit" { acc + 1 } else { acc })

## Non-winning deals since the last won board. Each one shortens the next
## board's clock by 15s (floored at 90s), so ending, restarting or
## skipping to fish for an easy board, or to wipe probe and nudge costs,
## is paid for in time until a board is actually won.
debt : Model -> U64
debt = |model| List.fold(model.history, 0, |acc, token| if token == "new" { 0 } else if token == "reset" or token == "onward" or token == "forfeit" { acc + 1 } else { acc })

clock_for_debt : U64 -> U64
clock_for_debt = |d| round_seconds - 15 * (if d > 6 { 6 } else { d })

## The clock this board started with; find bonuses never refill past it.
clock_cap : Model -> U64
clock_cap = |model| clock_for_debt(debt(model))

## Nudges taken since the last won board: the cost escalates with this
## count, so restarting or losing does not reset it to the cheap first
## nudge. Winning a board (the "new" token) clears it.
hints_used : Model -> U64
hints_used = |model| List.fold(model.history, 0, |acc, token| if token == "new" { 0 } else if token == "nudge" { acc + 1 } else { acc })

## Nudges taken on this board, for the per-board cap of three.
hints_on_board : Model -> U64
hints_on_board = |model| List.fold(model.history, 0, |acc, token| if token == "new" or token == "onward" or token == "forfeit" or token == "reset" { 0 } else if token == "nudge" { acc + 1 } else { acc })

## 5s for the first nudge since a win, +5s each, capped at 25s.
hint_cost : Model -> U64
hint_cost = |model| 5 + 5 * (if hints_used(model) > 4 { 4 } else { hints_used(model) })

max_points : Model -> U64
max_points = |model| List.fold(model.words, 0, |acc, w| acc + points(w))

goal_pct : U64 -> U64
goal_pct = |lvl| if lvl >= 6 { 75 } else { 15 + 10 * lvl }

goal_for : U64, U64 -> U64
goal_for = |total, lvl| {
    g = (total * goal_pct(lvl) + 99) / 100
    if g == 0 { 1 } else { g }
}

goal : Model -> U64
goal = |model| goal_for(max_points(model), level(model))

won : Model -> Bool
won = |model| model.over and model.score >= goal(model)

## Grade for the score so far: S/A/B reward clearing most of the board,
## C is a plain win at the goal, D is half the goal, F is short of that.
## A finished loss caps at D however close it got, and S is reserved for
## an unaided board (no nudges on it, no clock debt), so a hinted or
## fished-for perfect board grades A. Derived from score, board and
## history only, so it needs no saved state.
grade : Model -> Str
grade = |model| {
    total = max_points(model)
    if model.over and model.score < goal(model) {
        if model.score * 2 >= goal(model) { "D" } else { "F" }
    } else if total > 0 and model.score * 100 >= total * 90 and (hints_on_board(model) > 0 or debt(model) > 0) {
        "A"
    } else if total > 0 and model.score * 100 >= total * 90 {
        "S"
    } else if total > 0 and model.score * 100 >= total * 75 {
        "A"
    } else if total > 0 and model.score * 100 >= total * 50 {
        "B"
    } else if model.score >= goal(model) {
        "C"
    } else if model.score * 2 >= goal(model) {
        "D"
    } else {
        "F"
    }
}

## Low-clock danger suffix for messages that spend time, so a miss or
## nudge that jumps past a tick warning still warns.
danger_note : Model -> Str
danger_note = |model| {
    g = goal(model)
    if model.over or model.seconds > 30 {
        ""
    } else if model.score >= g {
        " DANGER: ${model.seconds.to_str()}s left (goal already reached, grade ${grade(model)} at stake)."
    } else {
        " DANGER: ${model.seconds.to_str()}s left, need ${(g - model.score).to_str()} more points."
    }
}

verdict : Model, Str -> Str
verdict = |model, prefix| {
    g = goal(model)
    next_lvl = level(model) + 1
    if model.score >= g {
        "${prefix} You win (grade ${grade({ ..model, over: Bool.True })}): ${summary(model)} (goal ${g.to_str()}). Press [new] for level ${next_lvl.to_str()} on a full ${round_seconds.to_str()}s clock."
    } else {
        short = g - model.score
        "${prefix} You lose (grade ${grade({ ..model, over: Bool.True })}): ${summary(model)} (goal ${g.to_str()}, short by ${short.to_str()}). Press [new] for a fresh board at level ${level(model).to_str()} on a ${clock_for_debt(debt(model) + 1).to_str()}s clock."
    }
}

path_word : Model -> Str
path_word = |model| bytes_to_str(List.map(model.path, |die| List.get(model.grid, die) ?? 63), "")

path_message : List(U64), Model -> Str
path_message = |path, model| if List.len(path) == 0 { "Cleared the path." } else { "Path: ${path_word({ ..model, path: path })}." }

# --- commands --------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        { ..next, history: List.append(model.history, canonical(model, command)) }
    }
}

## Scores a word, or counts a miss when it is off the board or not a word.
## A miss costs 3 seconds (and can run the clock out); a find refunds 2
## seconds, or 3 when the word was traced on the dice rather than typed,
## never past the clock the board started with. Finding the last word
## ends the round as a perfect win instead of waiting for the clock.
guess : Model, Str, Bool -> Model
guess = |model, word, traced| {
    base = { ..model, path: [] }
    if List.contains(model.found, word) {
        { ..base, message: "${word} is already found." }
    } else if List.contains(model.words, word) {
        p = points(word)
        bonus = if traced { 3 } else { 2 }
        cap = clock_cap(model)
        seconds = if model.seconds + bonus > cap { cap } else { model.seconds + bonus }
        gained = seconds - model.seconds
        bonus_note = if gained > 0 { " +${gained.to_str()}s clock bonus." } else { "" }
        scored = { ..base, found: List.append(model.found, word), score: model.score + p, seconds: seconds }
        g = goal(model)
        if List.len(scored.found) == List.len(model.words) {
            { ..scored, over: Bool.True, message: "Perfect, every word found! You win (grade ${grade(scored)}): ${summary(scored)} (goal ${g.to_str()}). Press [new] for level ${(level(model) + 1).to_str()} on a full ${round_seconds.to_str()}s clock." }
        } else if model.score < g and scored.score >= g {
            { ..scored, message: "${word} scores ${plural(p, "point")}.${bonus_note} Goal reached (grade ${grade(scored)}), keep going for a better grade!${danger_note(scored)}" }
        } else {
            { ..scored, message: "${word} scores ${plural(p, "point")}.${bonus_note}${danger_note(scored)}" }
        }
    } else {
        why = if List.contains(corpus, word) { "${word} is not on the board." } else { "${word} is not in the word list." }
        missed_model = { ..base, misses: model.misses + 1 }
        if model.seconds <= 3 {
            { ..missed_model, seconds: 0, over: Bool.True, message: "${why} -3s. ${verdict(missed_model, "Time is up -")}" }
        } else {
            spent = { ..missed_model, seconds: model.seconds - 3 }
            { ..spent, message: "${why} -3s.${danger_note(spent)}" }
        }
    }
}

## A nudge names the longest unfound word's first letter, starting die and
## value. At most three a board; the cost escalates with every nudge
## since the last won board (5s, 10s, 15s, 20s, then 25s), so restarting
## or losing cannot farm cheap nudges, and it is refused when the cost
## would run the clock out.
longest_unfound : Model -> Str
longest_unfound = |model| List.fold(List.keep_if(model.words, |w| !List.contains(model.found, w)), "", |acc, w| if Str.count_utf8_bytes(w) > Str.count_utf8_bytes(acc) { w } else { acc })

## Whether a nudge right now would actually be given (and paid for).
## Refused nudges record the "nudge?" tape token instead of "nudge", so
## they replay their refusal message without inflating the cap or cost.
hint_available : Model -> Bool
hint_available = |model| !model.over and longest_unfound(model) != "" and hints_on_board(model) < 3 and model.seconds > hint_cost(model)

hint : Model -> Model
hint = |model| {
    best = longest_unfound(model)
    cost = hint_cost(model)
    if best == "" {
        { ..model, message: "No unfound words left to nudge toward." }
    } else if hints_on_board(model) >= 3 {
        { ..model, message: "No nudges left on this board (max 3); the cost only resets when you win a board." }
    } else if model.seconds <= cost {
        { ..model, message: "Not enough time for a nudge (${cost.to_str()}s)." }
    } else {
        start = List.fold(dice, 99, |acc, die| if acc < 16 { acc } else if trace_from(model.grid, Str.to_utf8(best), 0, die, 0) { die } else { 99 })
        first = bytes_to_str([List.get(Str.to_utf8(best), 0) ?? 63], "?")
        n = Str.count_utf8_bytes(best)
        spent = { ..model, seconds: model.seconds - cost }
        { ..spent, message: "Nudge #${(hints_used(model) + 1).to_str()} (-${cost.to_str()}s): a ${n.to_str()}-letter word starting with ${first} at ${die_name(start)} scores ${plural(points(best), "point")}.${danger_note(spent)}" }
    }
}

short_path : Model -> Model
short_path = |model| {
    n = List.len(model.path)
    if n == 0 {
        { ..model, message: "Trace at least 3 dice, or type a word." }
    } else {
        { ..model, message: "Path needs at least 3 dice (now ${n.to_str()})." }
    }
}

over_note : Model -> Str
over_note = |model| if won(model) {
    "Round is over (won, grade ${grade(model)}): press [new] for level ${(level(model) + 1).to_str()} on a full ${round_seconds.to_str()}s clock."
} else {
    "Round is over (lost, grade ${grade(model)}): press [new] for a fresh board at level ${level(model).to_str()} on a ${clock_for_debt(debt(model) + 1).to_str()}s clock."
}

apply : Model, Command -> Model
apply = |model, command| match command {
    # Restart keeps the level but deals a FRESH board on a debt-shortened
    # clock: the board just probed, nudged or revealed is never replayed,
    # so its answers are worthless. Recorded as "reset" so snapshots
    # replay it; legacy tapes never contain that token (the old reset
    # cleared history instead).
    Reset => {
        dealt = board_model(model.seed, Rng.step(model.puzzle), "")
        secs = clock_for_debt(debt(model) + 1)
        { ..dealt, seconds: secs, message: "Restarted level ${level(model).to_str()} on a fresh board: reach ${goal_for(max_points(dealt), level(model)).to_str()} points in ${secs.to_str()}s (retrying shrinks the clock until you win a board)." }
    }
    # [new] escalates only on a win (full clock, debt and nudge cost
    # cleared) or a mid-round skip (harder goal, debt clock); after a
    # loss it retries the same level on a fresh, debt-clocked board, so
    # losing eases the goal but fishing still costs time.
    NewBoard => {
        dealt = board_model(model.seed, Rng.step(model.puzzle), "")
        if model.over and won(model) {
            lvl = level(model) + 1
            { ..dealt, message: "New board, level ${lvl.to_str()}: reach ${goal_for(max_points(dealt), lvl).to_str()} points in ${round_seconds.to_str()}s." }
        } else if model.over {
            secs = clock_for_debt(debt(model) + 1)
            { ..dealt, seconds: secs, message: "New board, level ${level(model).to_str()} again after the loss: reach ${goal_for(max_points(dealt), level(model)).to_str()} points in ${secs.to_str()}s." }
        } else {
            lvl = level(model) + 1
            secs = clock_for_debt(debt(model) + 1)
            { ..dealt, seconds: secs, message: "Board abandoned. New board, level ${lvl.to_str()}: reach ${goal_for(max_points(dealt), lvl).to_str()} points in ${secs.to_str()}s (skipping shrinks the clock until you win a board)." }
        }
    }
    Help => if model.over { { ..model, message: "${intro} ${over_note(model)}" } } else { { ..model, message: "${intro} ${help_line}" } }
    Invalid => if model.over { { ..model, message: "Not understood. ${over_note(model)}" } } else { { ..model, message: "Not understood. Type one word (3+ letters), one die name, or one button from the Buttons row; extra words change nothing. [?] shows the rules." } }
    Ignored => model
    # Ticks after the round stay silent (hosts keep ticking); every other
    # play command after the verdict explains the way onward.
    _ => if model.over { match command { Tick => model _ => { ..model, message: over_note(model) } } } else { play_move(model, command) }
}

play_move : Model, Command -> Model
play_move = |model, command| match command {
    Tick =>
        if model.seconds <= 1 {
            { ..model, seconds: 0, over: Bool.True, path: [], message: verdict(model, "Time is up -") }
        } else if model.seconds == 31 or model.seconds == 11 or model.seconds == 6 {
            left = model.seconds - 1
            { ..model, seconds: left, message: "Warning: ${left.to_str()} seconds left, score ${model.score.to_str()}/${goal(model).to_str()} goal." }
        } else {
            { ..model, seconds: model.seconds - 1 }
        }
    EndRound => { ..model, over: Bool.True, path: [], message: verdict(model, "Round over -") }
    ClearPath => if List.len(model.path) == 0 { { ..model, message: "Path is already empty." } } else { { ..model, path: [], message: "Cleared the path." } }
    Back =>
        if List.len(model.path) == 0 {
            { ..model, message: "Nothing to take back." }
        } else {
            path = List.drop_last(model.path, 1)
            { ..model, path: path, message: path_message(path, model) }
        }
    Hint => hint(model)
    Enter => if List.len(model.path) >= 3 { guess(model, path_word(model), Bool.True) } else { short_path(model) }
    Die(die) => {
        n = List.len(model.path)
        last = List.last(model.path) ?? 99
        if n > 0 and die == last {
            if n >= 3 { guess(model, path_word(model), Bool.True) } else { short_path(model) }
        } else if List.contains(model.path, die) {
            { ..model, message: "That die is already in the path." }
        } else if n > 0 and !adjacent(last, die) {
            { ..model, message: "Dice must touch the last die in the path." }
        } else {
            path = List.append(model.path, die)
            { ..model, path: path, message: path_message(path, model) }
        }
    }
    Guess(word) => guess(model, word, Bool.False)
    _ => model
}

## The tape token for a command in this state. A deal records how it was
## reached (win, loss or skip) so level, debt and nudge cost all replay
## from the history; typing "onward" or "forfeit" is just an alias for
## [new] and records whatever the state dictates.
canonical : Model, Command -> Str
canonical = |model, command| match command {
    Reset => "reset"
    NewBoard => if model.over and won(model) { "new" } else if model.over { "onward" } else { "forfeit" }
    Tick => "tick"
    EndRound => "end"
    Enter => "enter"
    ClearPath => "clear"
    Back => "back"
    Hint => if hint_available(model) { "nudge" } else { "nudge?" }
    Die(die) => die_name(die)
    Guess(word) => word
    Help => "?"
    Invalid => "!"
    Ignored => ""
}

die_name : U64 -> Str
die_name = |die| {
    letter = bytes_to_str([(die / side + 65).to_u8_wrap()], "?")
    "${letter}${(die % side + 1).to_str()}"
}

## A die name such as b3: row letter a-d, then column 1-4.
parse_die : Str -> U64
parse_die = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 100 and digit >= 49 and digit <= 52 {
        (letter - 97).to_u64() * side + (digit - 49).to_u64()
    } else {
        16
    }
}

## A button label typed with its brackets, such as [go], means the label.
unbracket : Str -> Str
unbracket = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n >= 3 and (List.get(bytes, 0) ?? 0) == 91 and (List.get(bytes, n - 1) ?? 0) == 93 {
        bytes_to_str(List.sublist(bytes, { start: 1, len: n - 2 }), text)
    } else {
        text
    }
}

parse_command : Str -> Command
parse_command = |raw| {
    trimmed = Str.trim(raw)
    if Str.count_utf8_bytes(raw) > 200 {
        # Oversized input changes nothing: a huge pointer payload stays
        # silent like other non-die pointer traffic, other junk explains.
        if Str.starts_with(trimmed, "{") { Ignored } else { Invalid }
    } else if Str.starts_with(trimmed, "{") {
        event(raw)
    } else {
        text = unbracket(lower_ascii(trimmed))
        bytes = Str.to_utf8(text)
        if text == "reset" or text == "restart" or text == "retry" or text == "replay" {
            Reset
        } else if text == "?" or text == "rules" {
            Help
        } else if text == "!" {
            Invalid
        } else if text == "new" or text == "onward" or text == "forfeit" {
            NewBoard
        } else if text == "tick" {
            Tick
        } else if text == "end" {
            EndRound
        } else if text == "enter" or text == "go" {
            Enter
        } else if text == "clear" {
            ClearPath
        } else if text == "back" or text == "takeback" {
            Back
        } else if text == "nudge" or text == "nudge?" {
            Hint
        } else if parse_die(text) < 16 {
            Die(parse_die(text))
        } else if List.len(bytes) >= 3 and List.len(bytes) <= 16 and List.all(bytes, |b| b >= 97 and b <= 122) {
            Guess(bytes_to_str(List.map(bytes, |b| b - 32), ""))
        } else {
            Invalid
        }
    }
}

## A primary click on a die of the text view adds it to the path.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if valid and x >= 2 and y >= 2 and (x - 2) / 4 < side and y - 2 < side {
            Die((y - 2) * side + (x - 2) / 4)
        } else {
            Ignored
        }
    }
    Err(_) => Ignored
}

# --- views and records ---------------------------------------------------------------

die_text : Model, U64 -> Str
die_text = |model, die| {
    face = bytes_to_str([List.get(model.grid, die) ?? 63], "?")
    last = List.last(model.path) ?? 99
    if die == last { "[${face}] " } else if List.contains(model.path, die) { "(${face}) " } else { " ${face}  " }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = "  ${Str.join_with(List.map(four, |c| " ${(c + 1).to_str()}  "), "")}"
    rows = List.map(four, |r| {
        letter = bytes_to_str([(r + 65).to_u8_wrap()], "?")
        "${letter} ${Str.join_with(List.map(four, |c| die_text(model, r * side + c)), "")}"
    })
    List.concat([header], rows)
}

missed : Model -> List(Str)
missed = |model| if model.over { List.keep_if(model.words, |w| !List.contains(model.found, w)) } else { [] }

list_or : List(Str), Str -> Str
list_or = |items, none| if List.len(items) == 0 { none } else { Str.join_with(items, ", ") }

view : Model -> Str
view = |model| {
    state = if won(model) { "won" } else if model.over { "lost" } else { "playing" }
    title = "LETTER LATTICE 4x4  seed=${model.seed.to_str()}  board ${model.puzzle.to_str()}  ${state}"
    danger = if !model.over and model.seconds <= 30 { " · DANGER" } else { "" }
    status = "Level ${level(model).to_str()} · Time ${model.seconds.to_str()}s · Score ${model.score.to_str()}/${goal(model).to_str()} goal · Words ${List.len(model.found).to_str()}/${List.len(model.words).to_str()} · Misses ${model.misses.to_str()} · Nudges ${hints_on_board(model).to_str()}/3${danger}"
    shown_path = if List.len(model.path) == 0 { "none" } else { path_word(model) }
    lines = List.concat(List.concat([title], grid_lines(model)), [status, "Path: ${shown_path}", "Found: ${list_or(model.found, "none")}"])
    reveal = if model.over { ["Missed: ${list_or(missed(model), "none")}"] } else { [] }
    Str.join_with(List.concat(List.concat(lines, reveal), [model.message, help_line, buttons_line(model)]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

## A deterministic digest of the board and the round.
hash : Model -> U64
hash = |model| {
    over_flag = if model.over { 1 } else { 0 }
    found_words = List.fold(model.found, [], |acc, w| List.append(List.concat(acc, List.map(Str.to_utf8(w), |b| b.to_u64())), 0))
    words = List.concat(List.concat(List.concat(List.map(model.grid, |b| b.to_u64()), found_words), List.concat([999], model.path)), [model.score, model.seconds, model.misses, over_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w)))
}

## Public records hold the board and the round; the word list for the board
## appears only once the round is over.
records : Model -> Str
records = |model| {
    outcome = if model.over { "finished" } else { "in_progress" }
    rows = List.map(four, |r| bytes_to_str(List.sublist(model.grid, { start: r * side, len: side }), ""))
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("letter-lattice") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "board", value: RocJson.String(model.puzzle.to_str()) },
        { key: "grid", value: RocJson.from_strings(rows) },
        { key: "path", value: RocJson.String(path_word(model)) },
        { key: "path_cells", value: RocJson.from_strings(List.map(model.path, die_name)) },
        { key: "found", value: RocJson.from_strings(model.found) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "seconds_left", value: RocJson.Number(model.seconds.to_str()) },
        { key: "misses", value: RocJson.Number(model.misses.to_str()) },
        { key: "over", value: RocJson.Bool(model.over) },
        { key: "words_total", value: RocJson.Number(List.len(model.words).to_str()) },
        { key: "level", value: RocJson.Number(level(model).to_str()) },
        { key: "goal", value: RocJson.Number(goal(model).to_str()) },
        { key: "max_score", value: RocJson.Number(max_points(model).to_str()) },
        { key: "goal_reached", value: RocJson.Bool(model.score >= goal(model)) },
        { key: "won", value: RocJson.Bool(won(model)) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "hints_used", value: RocJson.Number(hints_used(model).to_str()) },
        { key: "hints_on_board", value: RocJson.Number(hints_on_board(model).to_str()) },
        { key: "hint_cost", value: RocJson.Number((if hints_on_board(model) >= 3 { 0 } else { hint_cost(model) }).to_str()) },
        { key: "debt", value: RocJson.Number(debt(model).to_str()) },
        { key: "clock_cap", value: RocJson.Number(clock_cap(model).to_str()) },
        { key: "buttons", value: RocJson.String(buttons_line(model)) },
        { key: "missed_words", value: RocJson.from_strings(missed(model)) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "view_grid", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("letter-lattice") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String(summary(model)) },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| HistorySave.write(model.seed, model.history, hash(model))

restore : Str -> Model
restore = |text| HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)

# --- small helpers -------------------------------------------------------------------

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

letters : Model -> Str
letters = |model| bytes_to_str(model.grid, "")

expect {
    m = init(0)
    letters(m) == "EOISAKEEAHFLNPOT" and m.puzzle == 0 and m.words == ["EEL", "ELF", "FEE", "FEEL", "FEES", "FELT", "HEEL", "HOLE", "HOP", "HOT", "LEFT", "LOFT", "LOP", "LOT", "NAP", "OAK", "OFT", "PAN", "POLE", "POT", "SEE", "SEEK", "SELF", "TOP"] and hash(m) == 7173094678567215767
}

expect {
    m = init(7)
    m.puzzle == 7575888327 and letters(m) == "EACSADSDAALOPYGW" and List.len(m.words) == 40
}

# Every dealt word traces on its board, and boards hold at least fifteen.
expect List.all([1, 2, 3, 42], |seed| {
    m = init(seed)
    List.len(m.words) >= 15 and List.all(m.words, |w| traceable(m.grid, Str.to_utf8(w)) and List.contains(corpus, w))
})

expect traceable(Str.to_utf8("EOISAKEEAHFLNPOT"), Str.to_utf8("HOP")) and !traceable(Str.to_utf8("EOISAKEEAHFLNPOT"), Str.to_utf8("HOPE")) and !traceable(Str.to_utf8("EOISAKEEAHFLNPOT"), Str.to_utf8("TOOT"))

expect {
    m = play(0, ["hop", "hop", "eel", "zzz", "rats"])
    m.found == ["HOP", "EEL"] and m.score == 2 and m.misses == 2 and m.seconds == 174 and m.message == "RATS is not on the board. -3s." and m.history == ["HOP", "HOP", "EEL", "ZZZ", "RATS"] and update(m, 0, "hop").message == "HOP is already found."
}

expect {
    m = play(0, ["c2", "d3", "d2", "enter"])
    m.found == ["HOP"] and m.message == "HOP scores 1 point." and m.history == ["C2", "D3", "D2", "enter"] and hash(m) == 13214812895984391387 and hash(play(0, ["c2", "d3", "d2", "d2"])) == hash(m)
}

expect {
    m = play(0, ["c2", "d1", "d2", "c3"])
    m.path == [9, 12, 13, 10] and m.message == "Path: HNPF." and hash(m) == 10400297088312459587 and update(m, 0, "a1").message == "Dice must touch the last die in the path." and update(m, 0, "d1").message == "That die is already in the path." and hash(update(m, 0, "a1")) == hash(m) and (List.get(grid_lines(m), 3) ?? "") == "C  A  (H) [F]  L  "
}

# Finding the last word ends the round at once with the perfect message;
# a further "end" is post-round feedback and replaces that message (it used
# to be a silent no-op), without touching score or hash.
expect {
    done = play(0, List.map(init(0).words, |w| lower_ascii(w)))
    m = update(done, 0, "end")
    done.over and won(done) and done.score == 24 and done.message == "Perfect, every word found! You win (grade S): 24 words for 24 points (goal 6). Press [new] for level 2 on a full 180s clock." and m.over and won(m) and m.score == 24 and m.message == "Round is over (won, grade S): press [new] for level 2 on a full 180s clock." and grade(m) == "S" and hash(done) == 14145550455599293131 and hash(m) == 14145550455599293131 and missed(m) == []
}

expect {
    m = play(0, List.concat(["oak"], List.repeat("tick", 180)))
    m.over and !won(m) and m.seconds == 0 and m.message == "Time is up - You lose (grade F): 1 word for 1 point (goal 6, short by 5). Press [new] for a fresh board at level 1 on a 165s clock." and hash(m) == 9401318893945087626 and List.len(m.history) == 181 and update(m, 0, "tick") == m and update(m, 0, "hop").message == "Round is over (lost, grade F): press [new] for a fresh board at level 1 on a 165s clock."
}

expect {
    m = play(0, ["hop", "end"])
    lines = Str.split_on(view(m), "\n")
    hash(m) == 13214812894918915226 and (List.get(lines, 9) ?? "") == "Missed: EEL, ELF, FEE, FEEL, FEES, FELT, HEEL, HOLE, HOT, LEFT, LOFT, LOP, LOT, NAP, OAK, OFT, PAN, POLE, POT, SEE, SEEK, SELF, TOP" and (List.get(lines, 10) ?? "") == "Round over - You lose (grade F): 1 word for 1 point (goal 6, short by 5). Press [new] for a fresh board at level 1 on a 165s clock." and (List.get(lines, 12) ?? "") == "Buttons: [new] [?]"
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and letters(m) == "TEMOMIPAHYDLSSTL" and List.len(m.words) == 50 and m.seconds == 165 and hash(m) == 5265955324834251532 and m.history == ["forfeit"] and level(m) == 2 and debt(m) == 1 and level(update(m, 0, "reset")) == 2 and update(m, 0, "reset").puzzle != m.puzzle and update(m, 0, "reset").seconds == 150 and update(m, 0, "reset").history == ["forfeit", "reset"]
}

expect {
    m = play(0, ["c2", "d2", "c3"])
    lines = Str.split_on(view(m), "\n")
    lines == ["LETTER LATTICE 4x4  seed=0  board 0  playing", "   1   2   3   4  ", "A  E   O   I   S  ", "B  A   K   E   E  ", "C  A  (H) [F]  L  ", "D  N  (P)  O   T  ", "Level 1 · Time 180s · Score 0/6 goal · Words 0/24 · Misses 0 · Nudges 0/3", "Path: HPF", "Found: none", "Path: HPF.", help_line, "Buttons: [b2] [b3] [b4] [c4] [d3] [d4] [go] [takeback] [clear] [nudge] [end] [new] [restart] [?]"]
}

# Snapshots replay to the same round and refuse tampering.
expect {
    m = play(3, ["a1", "a2", "back", "clear", "end", "new", "b2"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    m.history == ["A1", "A2", "back", "clear", "end", "onward", "B2"] and level(m) == 1 and m.seconds == 165 and m.message == "Path: A." and hash(m) == 2296069936967803472 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Unrecognized text explains itself and records the "!" token so snapshots
# replay the feedback; a non-die pointer event stays exactly silent.
expect {
    m = init(0)
    pointer = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":1,\"y\":3}"
    List.all(["", "e1", "a5", "ab", "a1 b2", "x7y", "fly!", "abcdefghijklmnopq"], |bad| update(m, 0, bad).history == ["!"] and Str.starts_with(update(m, 0, bad).message, "Not understood.")) and update(m, 0, pointer) == m and restore(snapshot(update(m, 0, "a1 b2"))) == update(m, 0, "a1 b2")
}

# Button words are plain aliases canonicalising to the existing tape tokens,
# and corpus words that look like commands (next, hint) stay typed guesses.
expect {
    traced = play(0, ["c2", "d3", "d2", "go"])
    undone = play(0, ["c2", "d3", "takeback"])
    traced == play(0, ["c2", "d3", "d2", "enter"]) and traced.history == ["C2", "D3", "D2", "enter"] and undone == play(0, ["c2", "d3", "back"]) and undone.history == ["C2", "D3", "back"] and play(0, ["hop", "restart"]).found == [] and play(0, ["hop", "restart"]).puzzle == 8748534153485358512 and play(0, ["hop", "restart"]).seconds == 165 and play(0, ["hop", "restart"]).history == ["HOP", "reset"] and play(0, ["next"]).message == "NEXT is not on the board. -3s." and play(0, ["hint"]).message == "HINT is not on the board. -3s."
}

# Empty-path commands explain themselves and record their canonical token.
expect {
    m = init(0)
    update(m, 0, "go").message == "Trace at least 3 dice, or type a word." and update(m, 0, "go").history == ["enter"] and update(m, 0, "takeback").message == "Nothing to take back." and update(m, 0, "clear").message == "Path is already empty." and play(0, ["c2", "go"]).message == "Path needs at least 3 dice (now 1)." and play(0, ["c2", "c2"]).message == "Path needs at least 3 dice (now 1)."
}

# A nudge points at the longest unfound word; the first since a win costs
# 5 seconds and the next 10, and it is refused when it would run the
# clock out.
expect {
    m = play(0, ["nudge"])
    late = play(0, List.concat(List.repeat("tick", 175), ["nudge"]))
    m.seconds == 175 and m.history == ["nudge"] and m.message == "Nudge #1 (-5s): a 4-letter word starting with F at C3 scores 1 point." and hints_used(m) == 1 and play(0, ["nudge", "nudge"]).seconds == 165 and Str.starts_with(play(0, ["nudge", "nudge"]).message, "Nudge #2 (-10s):") and play(0, ["feel", "nudge"]).message == "Nudge #1 (-5s): a 4-letter word starting with F at C3 scores 1 point." and late.seconds == 5 and !late.over and late.message == "Not enough time for a nudge (5s)."
}

# Reaching the goal mid-round is announced; ending at the goal wins, ending
# short of it loses. The goal share escalates with the level.
expect {
    six = play(0, ["hop", "eel", "elf", "fee", "hot", "lot"])
    ended = update(six, 0, "end")
    six.score == 6 and six.message == "LOT scores 1 point. Goal reached (grade C), keep going for a better grade!" and ended.over and won(ended) and grade(ended) == "C" and ended.message == "Round over - You win (grade C): 6 words for 6 points (goal 6). Press [new] for level 2 on a full 180s clock." and goal(init(0)) == 6 and max_points(init(0)) == 24 and goal_pct(1) == 25 and goal_pct(2) == 35 and goal_pct(5) == 65 and goal_pct(6) == 75 and goal_pct(9) == 75 and level(play(0, ["new", "new"])) == 3
}

# Play to completion, then take the next board at the next level.
expect {
    done = play(0, List.map(init(0).words, |w| lower_ascii(w)))
    next = update(done, 0, "new")
    done.over and won(done) and missed(done) == [] and !next.over and next.score == 0 and next.seconds == 180 and level(next) == 2 and goal(next) == goal_for(max_points(next), 2) and next.history == List.append(done.history, "new")
}

# Low-time warnings fire at 30s and 10s; a miss can run the clock out.
expect {
    warned = play(0, List.repeat("tick", 150))
    late = play(0, List.repeat("tick", 170))
    out = play(0, List.concat(List.repeat("tick", 177), ["zzz"]))
    warned.seconds == 30 and warned.message == "Warning: 30 seconds left, score 0/6 goal." and late.message == "Warning: 10 seconds left, score 0/6 goal." and out.over and out.seconds == 0 and out.misses == 1 and out.message == "ZZZ is not in the word list. -3s. Time is up - You lose (grade F): 0 words for 0 points (goal 6, short by 6). Press [new] for a fresh board at level 1 on a 165s clock." and play(0, List.repeat("tick", 175)).message == "Warning: 5 seconds left, score 0/6 goal."
}

# Snapshots roundtrip through aliases, nudges, misses and a loss deal
# (the nudge cost carries across it: the second nudge costs 10s on the
# fresh board), and a legacy snapshot (old hash, old tokens only) still
# restores.
expect {
    m = play(0, ["nudge", "hop", "zzz", "go", "end", "new", "nudge"])
    legacy = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["HOP", "end"]) },
        { key: "hash", value: RocJson.String("13214812894918915226") },
    ]), "{}")
    m.history == ["nudge", "HOP", "ZZZ", "enter", "end", "onward", "nudge"] and level(m) == 1 and m.seconds == 155 and hints_used(m) == 2 and hints_on_board(m) == 1 and restore(snapshot(m)) == m and restore(legacy) == play(0, ["hop", "end"])
}

# Win and lose both offer a way onward that never replays a revealed
# board: after a loss at level 2, restart deals a fresh board at level 2
# on a debt clock, and after a win, new advances. Bracketed labels and
# retry/rules aliases work verbatim, and the tokens snapshot-roundtrip.
expect {
    lost2 = play(0, ["new", "end"])
    retry2 = update(lost2, 0, "[restart]")
    won1 = play(0, ["hop", "eel", "elf", "fee", "hot", "lot", "end"])
    lost2.over and !won(lost2) and level(lost2) == 2 and !retry2.over and level(retry2) == 2 and retry2.puzzle != lost2.puzzle and retry2.seconds == 150 and retry2.score == 0 and retry2.history == ["forfeit", "end", "reset"] and Str.starts_with(retry2.message, "Restarted level 2 on a fresh board:") and won(won1) and level(update(won1, 0, "[new]")) == 2 and update(init(0), 0, "retry").history == ["reset"] and update(init(0), 0, "?").history == ["?"] and Str.starts_with(update(init(0), 0, "rules").message, "Find words") and restore(snapshot(retry2)) == retry2 and restore(snapshot(update(won1, 0, "go"))) == update(won1, 0, "go")
}

# Danger feedback: a miss or nudge that jumps into the last 30 seconds
# warns even though no tick warning fired, and the status line flags it.
expect {
    m = play(0, List.concat(List.repeat("tick", 148), ["zzz"]))
    lines = Str.split_on(view(m), "\n")
    m.seconds == 29 and m.message == "ZZZ is not in the word list. -3s. DANGER: 29s left, need 6 more points." and Str.ends_with(List.get(lines, 6) ?? "", "DANGER")
}

# The Buttons row is state-aware and exact: all sixteen dice and no dead
# actions on an empty path, only legal next dice plus [go] once the path
# can submit, no [nudge] when it is unaffordable, and only [new] over.
# A round is winnable and losable on bracketed button tokens alone.
expect {
    traced = play(0, ["[c2]", "[d3]", "[d2]", "[go]", "[b3]", "[b4]", "[c4]", "[go]", "[b4]", "[c4]", "[c3]", "[go]", "[c2]", "[d3]", "[d4]", "[go]", "[c4]", "[d3]", "[d4]", "[go]", "[c3]", "[b3]", "[b4]", "[go]", "[end]"])
    buttons_line(init(0)) == "Buttons: [a1] [a2] [a3] [a4] [b1] [b2] [b3] [b4] [c1] [c2] [c3] [c4] [d1] [d2] [d3] [d4] [nudge] [end] [new] [restart] [?]" and buttons_line(play(0, ["c2"])) == "Buttons: [b1] [b2] [b3] [c1] [c3] [d1] [d2] [d3] [takeback] [clear] [nudge] [end] [new] [restart] [?]" and buttons_line(play(0, ["c2", "d3", "d2"])) == "Buttons: [c1] [c3] [d1] [go] [takeback] [clear] [nudge] [end] [new] [restart] [?]" and !Str.contains(buttons_line(play(0, List.repeat("tick", 176))), "[nudge]") and buttons_line(play(0, ["end"])) == "Buttons: [new] [?]" and traced.over and won(traced) and traced.score == 6 and grade(traced) == "C" and play(0, ["[end]"]).over and !won(play(0, ["[end]"]))
}

# The reveal/probe oracle is closed: ending to reveal the words, probing
# with misses, or nudging and then restarting all deal a fresh board on a
# debt clock, so the old board's answers cannot be replayed and the costs
# are not wiped.
expect {
    revealed = play(0, ["end", "restart"])
    probed = play(0, ["hop", "zzz", "rats", "restart"])
    nudged = play(0, ["nudge", "restart"])
    revealed.puzzle != 0 and revealed.found == [] and revealed.seconds == 165 and debt(revealed) == 1 and probed.puzzle != 0 and probed.seconds == 165 and probed.misses == 0 and nudged.puzzle != 0 and nudged.seconds == 165 and hints_used(nudged) == 1 and restore(snapshot(revealed)) == revealed
}

# Nudges cap at three a board with escalating cost, the cost survives a
# restart (the fourth nudge since a win costs 20s on the fresh board),
# and winning a board resets it to the cheap first nudge.
expect {
    capped = play(0, ["nudge", "nudge", "nudge", "nudge"])
    farmed = play(0, ["nudge", "nudge", "nudge", "restart", "nudge"])
    reset_by_win = play(0, ["nudge", "hop", "eel", "elf", "fee", "hot", "lot", "end", "new", "nudge"])
    capped.seconds == 150 and hints_on_board(capped) == 3 and capped.history == ["nudge", "nudge", "nudge", "nudge?"] and restore(snapshot(capped)) == capped and capped.message == "No nudges left on this board (max 3); the cost only resets when you win a board." and farmed.seconds == 145 and hints_used(farmed) == 4 and hints_on_board(farmed) == 1 and Str.starts_with(farmed.message, "Nudge #4 (-20s):") and reset_by_win.seconds == 175 and hints_used(reset_by_win) == 1 and Str.starts_with(reset_by_win.message, "Nudge #1 (-5s):") and level(reset_by_win) == 2
}

# Win escalates, loss eases, skipping escalates with debt: a loss retries
# the level on a shrinking clock, a win advances on a full clock, and a
# mid-round skip advances the level but pays the debt clock. Repeated
# losses floor the clock at 90s instead of dead-ending.
expect {
    lost = play(0, ["end", "new"])
    lost_twice = play(0, ["end", "new", "end", "new"])
    won_game = play(0, ["hop", "eel", "elf", "fee", "hot", "lot", "end", "new"])
    skipped = play(0, ["new"])
    floored = play(0, List.concat(List.repeat("end", 1), ["new", "end", "new", "end", "new", "end", "new", "end", "new", "end", "new", "end", "new"]))
    level(lost) == 1 and lost.seconds == 165 and lost.history == ["end", "onward"] and level(lost_twice) == 1 and lost_twice.seconds == 150 and level(won_game) == 2 and won_game.seconds == 180 and debt(won_game) == 0 and level(skipped) == 2 and skipped.seconds == 165 and skipped.history == ["forfeit"] and level(floored) == 1 and floored.seconds == 90 and !floored.over
}

# Every grade is reachable and a loss caps at D: S unaided perfect, A a
# hinted perfect, B past half the board, C a plain goal win, D half the
# goal in a loss (and a close high-level loss that cleared half the
# board), F a short loss.
expect {
    hinted_perfect = play(0, List.concat(["nudge"], List.map(init(0).words, |w| lower_ascii(w))))
    half = List.fold(init(0).words, init(0), |acc, w| if acc.score * 100 < max_points(acc) * 50 { update(acc, 0, lower_ascii(w)) } else { acc })
    close_loss_board = play(0, List.repeat("new", 5))
    close_loss = update(List.fold(close_loss_board.words, close_loss_board, |acc, w| if acc.score * 100 < max_points(acc) * 50 { update(acc, 0, lower_ascii(w)) } else { acc }), 0, "end")
    hinted_perfect.over and won(hinted_perfect) and grade(hinted_perfect) == "A" and Str.contains(hinted_perfect.message, "grade A") and grade(update(half, 0, "end")) == "B" and won(update(half, 0, "end")) and grade(play(0, ["hop", "eel", "elf", "end"])) == "D" and grade(play(0, ["hop", "end"])) == "F" and level(close_loss) == 6 and close_loss.over and !won(close_loss) and close_loss.score * 100 >= max_points(close_loss) * 50 and grade(close_loss) == "D" and Str.contains(close_loss.message, "You lose (grade D)")
}

# Found words refund clock, traced more than typed, never past the clock
# the board started with (so a debt board cannot refill to 180s).
expect {
    typed = play(0, List.concat(List.repeat("tick", 10), ["hop"]))
    traced = play(0, List.concat(List.repeat("tick", 10), ["c2", "d3", "d2", "go"]))
    capped = play(0, ["tick", "hop"])
    debt_board = play(0, ["restart", "tick", "tick", "tick"])
    typed.seconds == 172 and typed.message == "HOP scores 1 point. +2s clock bonus." and traced.seconds == 173 and traced.message == "HOP scores 1 point. +3s clock bonus." and capped.seconds == 180 and capped.message == "HOP scores 1 point. +1s clock bonus." and clock_cap(debt_board) == 165 and debt_board.seconds == 162
}

# Junk and extra arguments change no game state (only the explanatory
# message and its "!" tape token), canonicalisation is exact, and an
# oversized pointer payload is ignored outright.
expect {
    m = play(0, ["hop"])
    huge_pointer = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":3,\"pad\":\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\"}"
    List.all(["hop extra", "new please", "[go] extra", "[[go]]", "hop!", "a1 b2", "restart now", "nudge nudge"], |bad| {
        after = update(m, 0, bad)
        after.puzzle == m.puzzle and after.found == m.found and after.path == m.path and after.score == m.score and after.seconds == m.seconds and after.misses == m.misses and !after.over and after.history == ["HOP", "!"]
    }) and update(m, 0, huge_pointer) == m and play(0, ["  [C2]  "]).path == [9] and play(0, ["HoP"]).found == ["HOP"] and update(init(0), 0, "onward").history == ["forfeit"] and update(play(0, ["end"]), 0, "forfeit").history == ["end", "onward"]
}

# Seeds deal different boards (seed 0 is the legacy board above), and a
# snapshot whose history was extended without the matching hash is
# refused back to init(0) instead of restoring an unearned state.
expect {
    m = play(0, ["hop"])
    tampered = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["HOP", "end"]) },
        { key: "hash", value: RocJson.String(hash(m).to_str()) },
    ]), "{}")
    letters(init(1)) == "EOHEUVGAPONRHOGR" and letters(init(2)) == "EOESLWSYRYPOCNIE" and letters(init(1)) != letters(init(2)) and restore(tampered) == init(0) and restore(snapshot(play(0, ["end", "new", "nudge"]))) == play(0, ["end", "new", "nudge"])
}

## The bundled word list: 3158 common English words of three to seven letters,
## in upper case and sorted. Command words (new, end, back, clear, reset)
## are left out so they never read as guesses.
corpus : List(Str)
corpus = [
    "ABIDE", "ABLE", "ABOUT", "ABOVE", "ABSENT", "ACCENT", "ACCEPT", "ACCESS", "ACE", "ACHE", "ACID", "ACNE",
    "ACORN", "ACRE", "ACROSS", "ACT", "ACTION", "ACTIVE", "ACTOR", "ACTUAL", "ACUTE", "ADAPT", "ADD", "ADEPT",
    "ADJUST", "ADMIRE", "ADMIT", "ADO", "ADOBE", "ADOPT", "ADORE", "ADULT", "ADVENT", "ADVICE", "AFFORD", "AFRAID",
    "AFT", "AFTER", "AGAIN", "AGE", "AGED", "AGENDA", "AGENT", "AGILE", "AGING", "AGLOW", "AGO", "AGREE",
    "AHEAD", "AID", "AIDE", "AIDED", "AIDS", "AIL", "AILS", "AIM", "AIMS", "AIR", "AIRS", "AIRY",
    "AISLE", "AJAR", "AKIN", "ALARM", "ALAS", "ALBUM", "ALE", "ALERT", "ALES", "ALGAE", "ALIEN", "ALIGN",
    "ALIKE", "ALIVE", "ALL", "ALLEY", "ALLOT", "ALLOW", "ALLOY", "ALMOND", "ALMOST", "ALMS", "ALOE", "ALOFT",
    "ALONE", "ALONG", "ALOUD", "ALP", "ALPHA", "ALSO", "ALT", "ALTAR", "ALTER", "ALTO", "ALWAYS", "AMBER",
    "AMEND", "AMISS", "AMONG", "AMOUNT", "AMP", "AMPLE", "ANCHOR", "AND", "ANGEL", "ANGER", "ANGLE", "ANGRY",
    "ANIMAL", "ANKLE", "ANNOY", "ANNUAL", "ANSWER", "ANT", "ANTS", "ANYONE", "ANYWAY", "APART", "APE", "APES",
    "APPEAL", "APPEAR", "APPLE", "APPLY", "APRON", "APT", "ARC", "ARCADE", "ARCH", "ARCTIC", "ARE", "AREA",
    "ARENA", "ARGUE", "ARID", "ARISE", "ARK", "ARM", "ARMOR", "ARMS", "ARMY", "AROMA", "AROSE", "AROUND",
    "ARRAY", "ARRIVE", "ARROW", "ART", "ARTIST", "ARTS", "ASCENT", "ASH", "ASIDE", "ASK", "ASP", "ASPECT",
    "ASSENT", "ASSERT", "ASSET", "ASSIST", "ASSURE", "ATE", "ATLAS", "ATOM", "ATTACH", "ATTAIN", "ATTEND", "ATTIC",
    "AUDIO", "AUDIT", "AUNT", "AURA", "AUTHOR", "AUTO", "AUTUMN", "AVENUE", "AVERT", "AVID", "AVOID", "AWAKE",
    "AWARD", "AWARE", "AWAY", "AWE", "AWED", "AWFUL", "AWL", "AXE", "AXES", "AXIS", "AXLE", "AYE",
    "BABBLE", "BABE", "BABY", "BACKER", "BACON", "BAD", "BADE", "BADGE", "BADGER", "BADLY", "BAG", "BAGEL",
    "BAGS", "BAIL", "BAIT", "BAKE", "BAKER", "BALD", "BALE", "BALL", "BALLAD", "BALM", "BAN", "BANANA",
    "BAND", "BANE", "BANG", "BANK", "BANNER", "BANS", "BAR", "BARE", "BARELY", "BARK", "BARN", "BARREL",
    "BARS", "BASE", "BASH", "BASIC", "BASIN", "BASK", "BASKET", "BASS", "BAT", "BATCH", "BATH", "BATS",
    "BATTLE", "BAY", "BEACH", "BEACON", "BEAD", "BEAK", "BEAKER", "BEAM", "BEAN", "BEAR", "BEARD", "BEAST",
    "BEAT", "BEAUTY", "BECAME", "BECOME", "BED", "BEDS", "BEE", "BEEF", "BEEN", "BEER", "BEES", "BEET",
    "BEFORE", "BEG", "BEGAN", "BEGIN", "BEGUN", "BEHALF", "BEHAVE", "BEHIND", "BEING", "BELL", "BELLY", "BELONG",
    "BELOW", "BELT", "BENCH", "BEND", "BENT", "BERRY", "BEST", "BET", "BETS", "BETTER", "BEYOND", "BIAS",
    "BIB", "BID", "BIDE", "BIG", "BIKE", "BILE", "BILL", "BIN", "BIND", "BINS", "BIRD", "BIRTH",
    "BISHOP", "BIT", "BITE", "BITS", "BITTER", "BLACK", "BLADE", "BLAME", "BLAND", "BLANK", "BLANKET", "BLAST",
    "BLAZE", "BLAZER", "BLEAK", "BLEND", "BLESS", "BLIND", "BLINK", "BLISS", "BLOCK", "BLOND", "BLONDE", "BLOOD",
    "BLOOM", "BLOT", "BLOW", "BLOWN", "BLUE", "BLUES", "BLUNT", "BLUR", "BLURT", "BOA", "BOAR", "BOARD",
    "BOAST", "BOAT", "BOB", "BODE", "BODILY", "BODY", "BOG", "BOIL", "BOLD", "BOLT", "BONE", "BONUS",
    "BOO", "BOOK", "BOOM", "BOON", "BOOST", "BOOT", "BOOTH", "BOP", "BORDER", "BORE", "BORN", "BORROW",
    "BOSS", "BOT", "BOTH", "BOTTLE", "BOTTOM", "BOUGHT", "BOUNCE", "BOUND", "BOUT", "BOW", "BOWL", "BOX",
    "BOY", "BRAG", "BRAIN", "BRAKE", "BRAN", "BRANCH", "BRAND", "BRASS", "BRAT", "BRAVE", "BREAD", "BREAK",
    "BREATH", "BREED", "BREEZE", "BREW", "BRICK", "BRIDE", "BRIDGE", "BRIEF", "BRIGHT", "BRIM", "BRING", "BRINK",
    "BRISK", "BROAD", "BROIL", "BROKE", "BROKEN", "BRONZE", "BROOK", "BROOM", "BROTH", "BROWN", "BRUSH", "BUBBLE",
    "BUCKET", "BUD", "BUDGET", "BUG", "BUILD", "BUILT", "BULB", "BULK", "BULL", "BUMP", "BUN", "BUNCH",
    "BUNDLE", "BUNK", "BUOY", "BURDEN", "BUREAU", "BURN", "BURST", "BUS", "BUSH", "BUST", "BUSY", "BUT",
    "BUTTER", "BUTTON", "BUY", "BUYS", "BYE", "CAB", "CABIN", "CABLE", "CACHE", "CACTUS", "CAD", "CAFE",
    "CAGE", "CAKE", "CALF", "CALL", "CALM", "CAM", "CAME", "CAMEL", "CAMERA", "CAMP", "CAN", "CANAL",
    "CANDLE", "CANDY", "CANE", "CANOE", "CANS", "CANVAS", "CAP", "CAPE", "CAR", "CARBON", "CARD", "CARE",
    "CAREER", "CARGO", "CAROL", "CARPET", "CARROT", "CART", "CARVE", "CASE", "CASH", "CAST", "CASTLE", "CASUAL",
    "CAT", "CATCH", "CATS", "CATTLE", "CAUGHT", "CAUSE", "CAVE", "CAW", "CEASE", "CELERY", "CELL", "CELLAR",
    "CEMENT", "CENT", "CENTER", "CEREAL", "CHAIN", "CHAIR", "CHALK", "CHAMP", "CHANCE", "CHANGE", "CHANT", "CHAOS",
    "CHAPEL", "CHARGE", "CHARM", "CHART", "CHASE", "CHAT", "CHEAP", "CHEAT", "CHECK", "CHEEK", "CHEER", "CHEESE",
    "CHEF", "CHERRY", "CHESS", "CHEST", "CHIEF", "CHILD", "CHILL", "CHIME", "CHIN", "CHIP", "CHOICE", "CHOIR",
    "CHOOSE", "CHOP", "CHORD", "CHORE", "CHOSEN", "CHURCH", "CINDER", "CIRCLE", "CITE", "CITY", "CIVIC", "CLAD",
    "CLAIM", "CLAM", "CLAMP", "CLAN", "CLAP", "CLASH", "CLASP", "CLASS", "CLAW", "CLAY", "CLEAN", "CLERK",
    "CLEVER", "CLICK", "CLIENT", "CLIFF", "CLIMB", "CLING", "CLINIC", "CLIP", "CLOAK", "CLOCK", "CLOD", "CLOG",
    "CLOSE", "CLOSET", "CLOT", "CLOTH", "CLOUD", "CLOWN", "CLUB", "CLUE", "COACH", "COAL", "COAST", "COAT",
    "COB", "COBALT", "COCOA", "COD", "CODE", "COFFEE", "COG", "COIL", "COIN", "COLD", "COLE", "COLLAR",
    "COLON", "COLOR", "COLT", "COLUMN", "COMB", "COMBAT", "COME", "COMEDY", "COMET", "COMIC", "COMMIT", "COMMON",
    "CON", "CONE", "COO", "COOK", "COOKIE", "COOL", "COP", "COPE", "COPPER", "CORAL", "CORD", "CORE",
    "CORK", "CORN", "CORNER", "COST", "COSY", "COT", "COTS", "COTTON", "COUCH", "COUGH", "COULD", "COUNT",
    "COUNTY", "COUPLE", "COURSE", "COURT", "COUSIN", "COVE", "COVER", "COW", "COWS", "COY", "CRAB", "CRACK",
    "CRAFT", "CRANE", "CRASH", "CRATE", "CRAWL", "CRAYON", "CRAZY", "CREAM", "CREATE", "CREDIT", "CREEK", "CREST",
    "CREW", "CRIB", "CRIME", "CRISIS", "CRISP", "CROP", "CROSS", "CROW", "CROWD", "CROWN", "CRUDE", "CRUEL",
    "CRUISE", "CRUMB", "CRUSH", "CRUST", "CRY", "CUB", "CUBE", "CUD", "CUE", "CULT", "CUP", "CUR",
    "CURB", "CURE", "CURL", "CURVE", "CUSTOM", "CUT", "CUTE", "CYCLE", "DAB", "DAD", "DAILY", "DAIRY",
    "DAISY", "DALE", "DAM", "DAMAGE", "DAME", "DAMP", "DANCE", "DANCER", "DANGER", "DARE", "DARING", "DARK",
    "DARN", "DART", "DASH", "DATA", "DATE", "DATED", "DAWN", "DAY", "DAYS", "DEAD", "DEAF", "DEAL",
    "DEALER", "DEALT", "DEAN", "DEAR", "DEATH", "DEBATE", "DEBT", "DEBUT", "DECADE", "DECAL", "DECAY", "DECENT",
    "DECIDE", "DECK", "DECOR", "DECOY", "DECREE", "DEED", "DEEM", "DEEP", "DEER", "DEFEAT", "DEFEND", "DEFINE",
    "DEGREE", "DELAY", "DELTA", "DEMAND", "DEN", "DENSE", "DENT", "DENTAL", "DENY", "DEPART", "DEPEND", "DEPOT",
    "DEPTH", "DESERT", "DESIGN", "DESIRE", "DESK", "DETAIL", "DETECT", "DEVICE", "DEW", "DIAL", "DIARY", "DICE",
    "DID", "DIE", "DIET", "DIG", "DIM", "DIME", "DIN", "DINE", "DINER", "DING", "DINNER", "DIP",
    "DIRE", "DIRECT", "DIRT", "DIRTY", "DISC", "DISH", "DISK", "DITCH", "DIVE", "DIVER", "DIVIDE", "DIZZY",
    "DOCK", "DOCTOR", "DODGE", "DOE", "DOES", "DOG", "DOING", "DOLE", "DOLL", "DOLLAR", "DOMAIN", "DOME",
    "DON", "DONATE", "DONE", "DONOR", "DOOM", "DOOR", "DOSE", "DOT", "DOTS", "DOUBLE", "DOUBT", "DOUGH",
    "DOVE", "DOWN", "DOZE", "DOZEN", "DRAFT", "DRAG", "DRAGON", "DRAIN", "DRAMA", "DRANK", "DRAPE", "DRAW",
    "DRAWER", "DRAWN", "DREAM", "DRESS", "DREW", "DRIED", "DRIFT", "DRILL", "DRINK", "DRIP", "DRIVE", "DRIVER",
    "DRONE", "DROP", "DROVE", "DROWN", "DRUM", "DRY", "DRYER", "DUAL", "DUB", "DUCK", "DUCT", "DUD",
    "DUDE", "DUE", "DUEL", "DUES", "DUET", "DUG", "DULL", "DULY", "DUMB", "DUN", "DUNE", "DUNG",
    "DUO", "DURING", "DUSK", "DUST", "DUTY", "DYE", "EACH", "EAGER", "EAGLE", "EAR", "EARL", "EARLY",
    "EARN", "EARS", "EARTH", "EASE", "EASEL", "EASILY", "EAST", "EASY", "EAT", "EATEN", "EATING", "EATS",
    "EBB", "EBONY", "ECHO", "EDGE", "EDIT", "EDITOR", "EEL", "EELS", "EFFECT", "EFFORT", "EGG", "EGGS",
    "EGO", "EIGHT", "EIGHTY", "EITHER", "ELBOW", "ELDER", "ELECT", "ELEVEN", "ELF", "ELITE", "ELK", "ELM",
    "ELSE", "EMIT", "EMPIRE", "EMPTY", "EMU", "ENABLE", "ENDS", "ENDURE", "ENERGY", "ENGINE", "ENJOY", "ENOUGH",
    "ENSURE", "ENTIRE", "ENTITY", "ENTRY", "ENVY", "EPIC", "EQUAL", "EQUITY", "ERA", "ERE", "ERR", "ERROR",
    "ERUPT", "ESCAPE", "ESSAY", "ESTATE", "EVE", "EVEN", "EVENING", "EVENT", "EVER", "EVERY", "EVIL", "EWE",
    "EXACT", "EXAM", "EXCEED", "EXCEPT", "EXCITE", "EXCUSE", "EXIST", "EXIT", "EXPAND", "EXPECT", "EXPERT", "EXPORT",
    "EXTEND", "EXTRA", "EYE", "EYES", "FABLE", "FABRIC", "FACE", "FACET", "FACIAL", "FACT", "FACTOR", "FAD",
    "FADE", "FAIL", "FAINT", "FAIR", "FAIRLY", "FAIRY", "FAITH", "FAKE", "FALL", "FALLEN", "FALSE", "FAME",
    "FAMILY", "FAMOUS", "FAN", "FANCY", "FANG", "FAR", "FARE", "FARM", "FARMER", "FAST", "FAT", "FATAL",
    "FATE", "FATHER", "FAULT", "FAX", "FEAR", "FEAST", "FEAT", "FED", "FEE", "FEED", "FEEL", "FEES",
    "FEET", "FELL", "FELLOW", "FELT", "FEMALE", "FEN", "FENCE", "FERN", "FERRY", "FETCH", "FEUD", "FEVER",
    "FEW", "FIBER", "FIELD", "FIEND", "FIERCE", "FIFTH", "FIFTY", "FIG", "FIGHT", "FIGURE", "FILE", "FILL",
    "FILM", "FILTER", "FIN", "FINAL", "FIND", "FINE", "FINGER", "FINISH", "FINS", "FIR", "FIRE", "FIRM",
    "FISH", "FIST", "FIT", "FITS", "FIVE", "FIX", "FLAG", "FLAME", "FLANK", "FLAP", "FLARE", "FLASH",
    "FLASK", "FLAT", "FLAVOR", "FLAW", "FLEA", "FLED", "FLEET", "FLESH", "FLEW", "FLICK", "FLIGHT", "FLING",
    "FLINT", "FLIP", "FLIT", "FLOAT", "FLOCK", "FLOG", "FLOOD", "FLOOR", "FLOUR", "FLOW", "FLOWER", "FLU",
    "FLUID", "FLUSH", "FLUTE", "FLY", "FOAM", "FOCUS", "FOE", "FOES", "FOG", "FOLD", "FOLK", "FOLLOW",
    "FOND", "FONT", "FOOD", "FOOL", "FOOT", "FOR", "FORCE", "FORD", "FORE", "FOREST", "FORGE", "FORGET",
    "FORK", "FORM", "FORMAL", "FORMAT", "FORMER", "FORT", "FORTH", "FORTY", "FORUM", "FOSTER", "FOUL", "FOUND",
    "FOUR", "FOURTH", "FOWL", "FOX", "FRAME", "FRANK", "FRAUD", "FREE", "FREELY", "FRESH", "FRIED", "FRIEND",
    "FROG", "FROM", "FRONT", "FROST", "FROZE", "FROZEN", "FRUIT", "FRY", "FUDGE", "FUEL", "FULL", "FUME",
    "FUN", "FUND", "FUNNY", "FUR", "FUSE", "FUTURE", "GAB", "GAG", "GAIN", "GAIT", "GAL", "GALA",
    "GALAXY", "GALE", "GAME", "GANG", "GAP", "GAPE", "GARAGE", "GARDEN", "GARLIC", "GAS", "GASH", "GATE",
    "GATHER", "GAUGE", "GAVE", "GAZE", "GEAR", "GEL", "GEM", "GEMS", "GENDER", "GENE", "GENTLE", "GERM",
    "GET", "GHOST", "GIANT", "GIFT", "GIG", "GILD", "GILT", "GIN", "GINGER", "GIRL", "GIST", "GIVE",
    "GIVEN", "GLAD", "GLANCE", "GLAND", "GLARE", "GLASS", "GLEAM", "GLEE", "GLEN", "GLIDE", "GLOBAL", "GLOBE",
    "GLOOM", "GLORY", "GLOVE", "GLOW", "GLUE", "GNAT", "GNU", "GOAL", "GOAT", "GOB", "GOD", "GOES",
    "GOLD", "GOLDEN", "GOLF", "GONE", "GONG", "GOOD", "GOOSE", "GORE", "GOSPEL", "GOT", "GOVERN", "GOWN",
    "GRAB", "GRACE", "GRADE", "GRAIN", "GRAM", "GRAND", "GRANT", "GRAPE", "GRAPH", "GRASP", "GRASS", "GRASSY",
    "GRATE", "GRAVE", "GRAVEL", "GRAVY", "GRAY", "GREAT", "GREED", "GREEN", "GREET", "GREW", "GRID", "GRIEF",
    "GRILL", "GRIM", "GRIN", "GRIND", "GRIP", "GRIT", "GROAN", "GROOM", "GROUP", "GROVE", "GROW", "GROWN",
    "GRUB", "GUARD", "GUESS", "GUEST", "GUIDE", "GUILD", "GUITAR", "GULF", "GULL", "GUM", "GUN", "GUST",
    "GUT", "GUY", "GYM", "HABIT", "HAD", "HAG", "HAIL", "HAIR", "HALE", "HALF", "HALL", "HALO",
    "HALT", "HAM", "HAMMER", "HAND", "HANDLE", "HANG", "HAPPEN", "HAPPY", "HARBOR", "HARD", "HARDLY", "HARE",
    "HARM", "HARP", "HARSH", "HAS", "HASTE", "HAT", "HATCH", "HATE", "HAUL", "HAUNT", "HAVE", "HAVEN",
    "HAWK", "HAY", "HAZE", "HAZY", "HEAD", "HEAL", "HEALTH", "HEAP", "HEAR", "HEARD", "HEART", "HEAT",
    "HEATER", "HEAVY", "HEDGE", "HEED", "HEEL", "HEIGHT", "HELD", "HELL", "HELLO", "HELM", "HELMET", "HELP",
    "HEM", "HEN", "HENCE", "HENS", "HER", "HERB", "HERBAL", "HERD", "HERE", "HEREBY", "HERO", "HERON",
    "HEW", "HID", "HIDDEN", "HIDE", "HIGH", "HIKE", "HILL", "HILT", "HIM", "HIND", "HINGE", "HINT",
    "HIP", "HIRE", "HIS", "HIT", "HIVE", "HOB", "HOBBY", "HOE", "HOG", "HOLD", "HOLE", "HOLLOW",
    "HOLY", "HOME", "HONE", "HONEST", "HONEY", "HONOR", "HOOD", "HOOF", "HOOK", "HOOP", "HOP", "HOPE",
    "HORN", "HORSE", "HOSE", "HOST", "HOT", "HOTEL", "HOUND", "HOUR", "HOUSE", "HOVER", "HOW", "HUB",
    "HUE", "HUG", "HULK", "HULL", "HUM", "HUMAN", "HUMID", "HUMOR", "HUNG", "HUNGER", "HUNT", "HUNTER",
    "HURL", "HURRY", "HURT", "HUSH", "HUT", "HYMN", "ICE", "ICON", "ICY", "IDEA", "IDEAL", "IDLE",
    "IDOL", "ILL", "IMAGE", "IMP", "IMPACT", "IMPORT", "INCH", "INCOME", "INDEED", "INFORM", "INJURY", "INK",
    "INLET", "INN", "INNER", "INPUT", "INSECT", "INSIDE", "INSIST", "INTEND", "INTO", "INVENT", "ION", "IRE",
    "IRK", "IRON", "IRONY", "ISLAND", "ISLE", "ISSUE", "ITEM", "ITS", "ITSELF", "IVORY", "IVY", "JAB",
    "JACKET", "JADE", "JAIL", "JAM", "JAR", "JARS", "JAW", "JAY", "JAZZ", "JEER", "JELLY", "JERSEY",
    "JEST", "JET", "JEWEL", "JIG", "JOB", "JOBS", "JOG", "JOIN", "JOINT", "JOKE", "JOLT", "JOT",
    "JOY", "JUDGE", "JUG", "JUICE", "JUMBO", "JUNGLE", "JUNIOR", "JUST", "JUT", "KAYAK", "KEEN", "KEEP",
    "KEG", "KELP", "KEN", "KEPT", "KETTLE", "KEY", "KID", "KIDNEY", "KIDS", "KILL", "KILN", "KIN",
    "KIND", "KING", "KISS", "KIT", "KITE", "KITTEN", "KNEE", "KNEW", "KNIFE", "KNIT", "KNOB", "KNOCK",
    "KNOT", "KNOW", "KNOWN", "LAB", "LABEL", "LABOR", "LACE", "LACK", "LACY", "LAD", "LADDER", "LADY",
    "LAG", "LAID", "LAIN", "LAIR", "LAKE", "LAMB", "LAME", "LAMP", "LANCE", "LAND", "LANE", "LAP",
    "LARD", "LARGE", "LARK", "LASER", "LASH", "LAST", "LATE", "LATER", "LAUGH", "LAUNCH", "LAVA", "LAW",
    "LAWN", "LAWS", "LAWYER", "LAY", "LAYER", "LAZY", "LEA", "LEAD", "LEADER", "LEAF", "LEAGUE", "LEAK",
    "LEAN", "LEAP", "LEARN", "LEASE", "LEAST", "LEAVE", "LED", "LEDGE", "LEER", "LEFT", "LEG", "LEGEND",
    "LEMON", "LEND", "LENGTH", "LENS", "LENT", "LESS", "LESSON", "LET", "LETTER", "LEVEL", "LEVER", "LIAR",
    "LICK", "LID", "LIE", "LIED", "LIES", "LIFE", "LIFT", "LIGHT", "LIKE", "LIKELY", "LILT", "LILY",
    "LIMB", "LIME", "LIMIT", "LIMP", "LINE", "LINEAR", "LINEN", "LINER", "LINING", "LINK", "LINT", "LION",
    "LIP", "LIPS", "LIQUID", "LIST", "LISTEN", "LIT", "LITTER", "LITTLE", "LIVE", "LIVELY", "LIVING", "LIZARD",
    "LOAD", "LOAF", "LOAN", "LOBE", "LOCATE", "LOCK", "LOCKER", "LODGE", "LOFT", "LOFTY", "LOG", "LOGIC",
    "LOGO", "LONE", "LONELY", "LONG", "LOOK", "LOOM", "LOOP", "LOOSE", "LOP", "LORE", "LORRY", "LOSE",
    "LOSS", "LOST", "LOT", "LOUD", "LOUT", "LOVE", "LOVELY", "LOVER", "LOW", "LOWER", "LOYAL", "LUCK",
    "LUCKY", "LUG", "LULL", "LUMP", "LUNAR", "LUNCH", "LUNG", "LURE", "LURK", "LUSH", "LUST", "LUXURY",
    "MAD", "MADE", "MAGIC", "MAGNET", "MAID", "MAIL", "MAIN", "MAJOR", "MAKE", "MAKER", "MALE", "MALT",
    "MAN", "MANAGE", "MANE", "MANNER", "MANOR", "MANY", "MAP", "MAPLE", "MAR", "MARBLE", "MARCH", "MARE",
    "MARGIN", "MARINE", "MARK", "MARKET", "MARSH", "MART", "MASH", "MASK", "MAST", "MASTER", "MAT", "MATCH",
    "MATE", "MATTER", "MAW", "MAY", "MAYOR", "MAZE", "MEADOW", "MEAL", "MEAN", "MEANT", "MEAT", "MEDAL",
    "MEDIA", "MEDIUM", "MEEK", "MEET", "MELON", "MELT", "MEMBER", "MEMO", "MEMORY", "MEN", "MEND", "MENTAL",
    "MENU", "MERCY", "MERE", "MERELY", "MERIT", "MESH", "MESS", "MET", "METAL", "METER", "METHOD", "MICE",
    "MID", "MIDDLE", "MIDST", "MIGHT", "MIGHTY", "MILD", "MILE", "MILK", "MILL", "MIME", "MIND", "MINE",
    "MINOR", "MINT", "MINUS", "MINUTE", "MIRE", "MIRROR", "MIRTH", "MISS", "MIST", "MIX", "MOAN", "MOAT",
    "MOB", "MOCK", "MOD", "MODE", "MODEL", "MODERN", "MODEST", "MOIST", "MOLD", "MOLE", "MOMENT", "MONEY",
    "MONK", "MONTH", "MOOD", "MOON", "MOOR", "MOOSE", "MOP", "MORAL", "MORE", "MOSS", "MOST", "MOTH",
    "MOTHER", "MOTION", "MOTOR", "MOTTO", "MOUND", "MOUNT", "MOUSE", "MOUTH", "MOVE", "MOVIE", "MOW", "MUCH",
    "MUD", "MUDDY", "MUG", "MULE", "MUM", "MUSE", "MUSIC", "MUST", "MUTE", "MYSELF", "MYTH", "NAB",
    "NAG", "NAIL", "NAIVE", "NAME", "NAP", "NAPE", "NARROW", "NATION", "NATURE", "NAY", "NEAR", "NEARBY",
    "NEARLY", "NEAT", "NECK", "NEED", "NEEDLE", "NEPHEW", "NERVE", "NEST", "NET", "NETS", "NEVER", "NEWS",
    "NEXT", "NIB", "NICE", "NICKEL", "NIGHT", "NIL", "NINE", "NIP", "NIT", "NOBLE", "NOBODY", "NOD",
    "NODE", "NOISE", "NONE", "NOON", "NOR", "NORM", "NORMAL", "NORTH", "NOSE", "NOT", "NOTCH", "NOTE",
    "NOTICE", "NOUN", "NOVEL", "NOW", "NUDE", "NULL", "NUMBER", "NUN", "NURSE", "NUT", "OAK", "OAR",
    "OASIS", "OAT", "OATH", "OBEY", "OBJECT", "OBTAIN", "OCEAN", "ODD", "ODDS", "ODE", "ODOR", "OFF",
    "OFFER", "OFFICE", "OFT", "OFTEN", "OGRE", "OHM", "OIL", "OILS", "OILY", "OLD", "OLIVE", "OMEN",
    "OMIT", "ONCE", "ONE", "ONES", "ONION", "ONLINE", "ONLY", "ONTO", "OOZE", "OPEN", "OPERA", "OPPOSE",
    "OPT", "OPUS", "ORAL", "ORANGE", "ORB", "ORBIT", "ORBS", "ORDER", "ORE", "ORES", "ORGAN", "ORIGIN",
    "OTHER", "OTTER", "OUGHT", "OUNCE", "OUR", "OUT", "OUTER", "OUTPUT", "OVEN", "OVER", "OWE", "OWED",
    "OWL", "OWLS", "OWN", "OWNER", "OWNS", "OXIDE", "OXYGEN", "PACE", "PACK", "PACKET", "PACT", "PAD",
    "PAGE", "PAID", "PAIL", "PAIN", "PAINT", "PAIR", "PAL", "PALACE", "PALE", "PALM", "PAN", "PANE",
    "PANEL", "PANIC", "PANS", "PANT", "PAPER", "PAR", "PARADE", "PARCEL", "PARE", "PARENT", "PARK", "PARROT",
    "PART", "PARTY", "PASS", "PAST", "PASTE", "PAT", "PATCH", "PATH", "PATROL", "PAUSE", "PAVE", "PAW",
    "PAWN", "PAY", "PEA", "PEACE", "PEACH", "PEAK", "PEAL", "PEAR", "PEARL", "PEAS", "PEAT", "PEBBLE",
    "PECK", "PEDAL", "PEEL", "PEER", "PEG", "PEN", "PENCIL", "PENNY", "PENS", "PEOPLE", "PEP", "PEPPER",
    "PER", "PERCH", "PERIL", "PERIOD", "PERMIT", "PERSON", "PERT", "PEST", "PET", "PETAL", "PETS", "PEW",
    "PHASE", "PHONE", "PHOTO", "PIANO", "PICK", "PICKLE", "PICNIC", "PIE", "PIECE", "PIER", "PIES", "PIG",
    "PIKE", "PILE", "PILL", "PILLOW", "PILOT", "PIN", "PINCH", "PINE", "PINK", "PINS", "PINT", "PIPE",
    "PIT", "PITCH", "PITS", "PITY", "PIVOT", "PIXEL", "PIZZA", "PLACE", "PLAIN", "PLAN", "PLANE", "PLANET",
    "PLANK", "PLANT", "PLATE", "PLAY", "PLAZA", "PLEA", "PLEAD", "PLEAT", "PLENTY", "PLOD", "PLOT", "PLOW",
    "PLOY", "PLUG", "PLUM", "PLUME", "PLUMP", "PLUS", "PLY", "POCKET", "POD", "PODS", "POEM", "POET",
    "POETRY", "POINT", "POLAR", "POLE", "POLICE", "POLICY", "POLITE", "POLL", "POND", "PONY", "POOL", "POOR",
    "POP", "POPE", "PORCH", "PORE", "PORK", "PORT", "POSE", "POST", "POT", "POTATO", "POTS", "POUND",
    "POUR", "POW", "POWDER", "POWER", "PRAY", "PREFER", "PRESS", "PRETTY", "PREY", "PRICE", "PRIDE", "PRIM",
    "PRIME", "PRINT", "PRIOR", "PRIZE", "PRO", "PROBE", "PROD", "PROFIT", "PROMPT", "PRONE", "PROOF", "PROP",
    "PROPER", "PROS", "PROSE", "PROUD", "PROVE", "PRUNE", "PRY", "PUB", "PUBLIC", "PUFF", "PUG", "PULL",
    "PULP", "PULSE", "PUMP", "PUN", "PUNCH", "PUNT", "PUP", "PUPIL", "PUPPY", "PURE", "PURSE", "PUS",
    "PUSH", "PUT", "PUZZLE", "QUIET", "QUILT", "QUIT", "QUITE", "QUOTA", "QUOTE", "RABBIT", "RACE", "RACK",
    "RACKET", "RADAR", "RADIO", "RAFT", "RAG", "RAGE", "RAID", "RAIL", "RAIN", "RAINY", "RAISE", "RAKE",
    "RALLY", "RAM", "RAMP", "RAN", "RANCH", "RANDOM", "RANG", "RANGE", "RANK", "RANT", "RAP", "RAPID",
    "RARE", "RARELY", "RASH", "RAT", "RATE", "RATHER", "RATIO", "RATS", "RAVE", "RAVEN", "RAW", "RAY",
    "RAYS", "REACH", "REACT", "READ", "READER", "READY", "REAL", "REALM", "REAM", "REAP", "REAR", "REASON",
    "REBEL", "RECALL", "RECENT", "RECIPE", "RECORD", "RED", "REDUCE", "REED", "REEF", "REEL", "REFER", "REFORM",
    "REFUSE", "REGARD", "REGION", "REIGN", "RELATE", "RELAX", "RELAY", "RELIEF", "RELY", "REMAIN", "REMIT", "REMOTE",
    "REMOVE", "REND", "RENEW", "RENT", "REPAIR", "REPAY", "REPEAT", "REPLY", "REPORT", "RESCUE", "RESORT", "REST",
    "RESULT", "RETAIL", "RETURN", "REVEAL", "REVIEW", "REWARD", "RHYME", "RIB", "RIBBON", "RICE", "RICH", "RID",
    "RIDDLE", "RIDE", "RIDER", "RIDGE", "RIFE", "RIFLE", "RIFT", "RIG", "RIGHT", "RIGID", "RIM", "RING",
    "RINSE", "RIOT", "RIP", "RIPE", "RIPPLE", "RISE", "RISEN", "RISK", "RISKY", "RITE", "RIVAL", "RIVER",
    "ROAD", "ROAM", "ROAR", "ROAST", "ROB", "ROBE", "ROBIN", "ROBOT", "ROCK", "ROCKET", "ROCKY", "ROD",
    "RODE", "ROE", "ROGUE", "ROLE", "ROLL", "ROOF", "ROOM", "ROOST", "ROOT", "ROPE", "ROSE", "ROSY",
    "ROT", "ROTE", "ROUND", "ROUT", "ROUTE", "ROVE", "ROW", "ROWS", "ROYAL", "RUB", "RUBBER", "RUDE",
    "RUG", "RUIN", "RULE", "RULER", "RUM", "RUMP", "RUN", "RUNE", "RUNG", "RUNS", "RURAL", "RUSE",
    "RUSH", "RUST", "RUT", "RYE", "SACK", "SAD", "SADDLE", "SADLY", "SAFE", "SAFETY", "SAG", "SAGA",
    "SAGE", "SAID", "SAIL", "SAINT", "SAKE", "SALAD", "SALE", "SALMON", "SALON", "SALT", "SAME", "SAMPLE",
    "SAND", "SANDY", "SANE", "SANG", "SANK", "SAP", "SAT", "SAUCE", "SAVE", "SAVING", "SAW", "SAY",
    "SCALE", "SCAN", "SCAR", "SCARE", "SCARF", "SCENE", "SCENT", "SCHEME", "SCHOOL", "SCONE", "SCOOP", "SCOPE",
    "SCORE", "SCOUT", "SCRAP", "SCREEN", "SCRIPT", "SEA", "SEAL", "SEAM", "SEAR", "SEARCH", "SEAS", "SEASON",
    "SEAT", "SECOND", "SECRET", "SECT", "SECURE", "SEE", "SEED", "SEEK", "SEEM", "SEEN", "SEEP", "SEIZE",
    "SELECT", "SELF", "SELL", "SEMI", "SEND", "SENIOR", "SENSE", "SENT", "SERIES", "SERVE", "SET", "SETS",
    "SETTLE", "SETUP", "SEVEN", "SEVERE", "SEW", "SHADE", "SHADOW", "SHADY", "SHAFT", "SHAKE", "SHALL", "SHAME",
    "SHAPE", "SHARE", "SHARK", "SHARP", "SHAVE", "SHAWL", "SHE", "SHED", "SHEEP", "SHEET", "SHELF", "SHELL",
    "SHIELD", "SHIFT", "SHIN", "SHINE", "SHINY", "SHIP", "SHIRT", "SHIVER", "SHOCK", "SHOE", "SHOP", "SHORE",
    "SHORT", "SHOT", "SHOUT", "SHOW", "SHOWN", "SHRUB", "SHUT", "SHY", "SICK", "SIDE", "SIFT", "SIGH",
    "SIGHT", "SIGN", "SIGNAL", "SILENT", "SILK", "SILL", "SILLY", "SILO", "SILT", "SILVER", "SIMPLE", "SIN",
    "SINCE", "SING", "SINGLE", "SINK", "SIP", "SIR", "SIRE", "SIREN", "SISTER", "SIT", "SITE", "SIX",
    "SIXTH", "SIXTY", "SIZE", "SKATE", "SKETCH", "SKI", "SKILL", "SKIN", "SKIP", "SKIRT", "SKULL", "SKY",
    "SLAB", "SLAM", "SLAP", "SLATE", "SLED", "SLEEP", "SLEPT", "SLICE", "SLID", "SLIDE", "SLIGHT", "SLIM",
    "SLIP", "SLIT", "SLOPE", "SLOT", "SLOTH", "SLOW", "SLUG", "SLY", "SMART", "SMELL", "SMILE", "SMOKE",
    "SMOOTH", "SNACK", "SNAIL", "SNAKE", "SNAP", "SNEAK", "SNIP", "SNOW", "SNUG", "SOAK", "SOAP", "SOAR",
    "SOB", "SOCCER", "SOCIAL", "SOCK", "SOD", "SODA", "SODIUM", "SOFA", "SOFT", "SOIL", "SOLAR", "SOLD",
    "SOLE", "SOLID", "SOLO", "SOLVE", "SOME", "SON", "SONG", "SONIC", "SOON", "SOOT", "SOP", "SORE",
    "SORRY", "SORT", "SOUL", "SOUND", "SOUP", "SOUR", "SOUTH", "SOW", "SOWN", "SOY", "SPA", "SPACE",
    "SPADE", "SPAN", "SPAR", "SPARE", "SPARK", "SPEAK", "SPEAR", "SPED", "SPEED", "SPELL", "SPEND", "SPENT",
    "SPICE", "SPICY", "SPIKE", "SPIN", "SPINE", "SPIRIT", "SPIT", "SPLASH", "SPOIL", "SPOKE", "SPOON", "SPORT",
    "SPOT", "SPRAY", "SPREAD", "SPRING", "SPUR", "SPY", "SQUAD", "SQUARE", "STAB", "STABLE", "STACK", "STAFF",
    "STAG", "STAGE", "STAIN", "STAIR", "STAKE", "STALE", "STALK", "STALL", "STAMP", "STAND", "STAR", "STARCH",
    "STARE", "STARK", "START", "STATE", "STAY", "STEADY", "STEAK", "STEAL", "STEAM", "STEEL", "STEEP", "STEER",
    "STEM", "STEP", "STERN", "STEW", "STICK", "STIFF", "STILL", "STING", "STIR", "STOCK", "STOLE", "STOLEN",
    "STONE", "STOOD", "STOOL", "STOP", "STORE", "STORM", "STORY", "STOVE", "STRAIN", "STRAP", "STRAW", "STRAY",
    "STREAM", "STREET", "STRESS", "STRICT", "STRIKE", "STRING", "STRIP", "STRONG", "STUCK", "STUDIO", "STUDY", "STUMP",
    "STUN", "STY", "STYLE", "SUB", "SUBMIT", "SUCH", "SUDDEN", "SUE", "SUFFER", "SUGAR", "SUIT", "SUITE",
    "SUM", "SUMMER", "SUMMIT", "SUN", "SUNG", "SUNK", "SUNNY", "SUP", "SUPER", "SUPPLY", "SURE", "SURELY",
    "SURF", "SURGE", "SURVEY", "SWAMP", "SWAN", "SWAP", "SWARM", "SWAY", "SWEAR", "SWEAT", "SWEEP", "SWEET",
    "SWEPT", "SWIFT", "SWIM", "SWING", "SWITCH", "SWORD", "SYMBOL", "SYSTEM", "TAB", "TABLE", "TABLET", "TACK",
    "TACT", "TAD", "TAG", "TAIL", "TAKE", "TAKEN", "TALE", "TALENT", "TALK", "TALL", "TALLY", "TAME",
    "TAN", "TANGO", "TANK", "TAP", "TAPE", "TAPS", "TAR", "TARE", "TARGET", "TART", "TASK", "TASTE",
    "TAT", "TAUT", "TEA", "TEACH", "TEAL", "TEAM", "TEAR", "TEAS", "TEASE", "TEE", "TEEN", "TEETH",
    "TELL", "TEMPLE", "TEMPO", "TEN", "TEND", "TENDER", "TENNIS", "TENOR", "TENS", "TENSE", "TENT", "TENTH",
    "TERM", "TEST", "TEXT", "THAN", "THANK", "THAT", "THAW", "THE", "THEFT", "THEIR", "THEM", "THEME",
    "THEN", "THERE", "THESE", "THEY", "THICK", "THIEF", "THIGH", "THIN", "THING", "THINK", "THIRD", "THIRTY",
    "THIS", "THOSE", "THREAD", "THREAT", "THREE", "THREW", "THRONE", "THROW", "THUMB", "THUS", "THY", "TICKET",
    "TIDAL", "TIDE", "TIDY", "TIE", "TIED", "TIER", "TIES", "TIGER", "TIGHT", "TILE", "TILL", "TILT",
    "TIMBER", "TIME", "TIMER", "TIN", "TINE", "TINT", "TINY", "TIP", "TIRE", "TIRED", "TISSUE", "TITLE",
    "TOAD", "TOAST", "TODAY", "TOE", "TOES", "TOG", "TOIL", "TOKEN", "TOLD", "TOLL", "TOMB", "TON",
    "TONE", "TONS", "TOO", "TOOK", "TOOL", "TOOTH", "TOP", "TOPIC", "TOPS", "TORCH", "TORE", "TORN",
    "TOSS", "TOT", "TOTAL", "TOUCH", "TOUGH", "TOUR", "TOW", "TOWARD", "TOWEL", "TOWER", "TOWN", "TOXIC",
    "TOY", "TOYS", "TRACE", "TRACK", "TRADE", "TRAIL", "TRAIN", "TRAIT", "TRAM", "TRAP", "TRAVEL", "TRAY",
    "TREAD", "TREAT", "TREATY", "TREE", "TREK", "TREND", "TRIAL", "TRIBE", "TRICK", "TRIED", "TRIM", "TRIO",
    "TRIP", "TROD", "TROOP", "TROUT", "TRUCK", "TRUE", "TRULY", "TRUNK", "TRUST", "TRUTH", "TRY", "TSAR",
    "TUB", "TUBE", "TUCK", "TUG", "TULIP", "TUMOR", "TUNA", "TUNE", "TUNNEL", "TURKEY", "TURN", "TURTLE",
    "TUSK", "TUTOR", "TWELVE", "TWENTY", "TWICE", "TWIG", "TWIN", "TWIST", "TWO", "TYPE", "UGLY", "ULTRA",
    "UNCLE", "UNDER", "UNDO", "UNION", "UNIQUE", "UNIT", "UNITE", "UNITY", "UNLESS", "UNTIL", "UNTO", "UPDATE",
    "UPON", "UPPER", "UPSET", "URBAN", "URGE", "URN", "USAGE", "USE", "USED", "USEFUL", "USER", "USES",
    "USUAL", "UTTER", "VAIN", "VALE", "VALID", "VALLEY", "VALUE", "VALVE", "VAN", "VANE", "VAPOR", "VARY",
    "VASE", "VAST", "VAT", "VAULT", "VEIL", "VEIN", "VELVET", "VENT", "VENUE", "VERB", "VERSE", "VERY",
    "VESSEL", "VEST", "VET", "VETO", "VEX", "VIA", "VICE", "VIDEO", "VIE", "VIEW", "VIGOR", "VILE",
    "VINE", "VINYL", "VIOLA", "VIOLET", "VIPER", "VIRTUE", "VIRUS", "VISA", "VISION", "VISIT", "VITAL", "VIVID",
    "VOCAL", "VOICE", "VOID", "VOLE", "VOLT", "VOLUME", "VOTE", "VOTER", "VOW", "VOYAGE", "WAD", "WADE",
    "WAG", "WAGE", "WAGON", "WAIL", "WAIST", "WAIT", "WAKE", "WALK", "WALL", "WALNUT", "WAND", "WANDER",
    "WANT", "WAR", "WARD", "WARM", "WARMTH", "WARN", "WARP", "WARS", "WART", "WARY", "WAS", "WASH",
    "WASP", "WASTE", "WATCH", "WATER", "WAVE", "WAVY", "WAX", "WAY", "WAYS", "WEAK", "WEALTH", "WEAN",
    "WEAPON", "WEAR", "WEARY", "WEAVE", "WEB", "WED", "WEDGE", "WEED", "WEEK", "WEEKLY", "WEEP", "WEIGH",
    "WEIGHT", "WEIRD", "WELD", "WELL", "WENT", "WERE", "WEST", "WET", "WHALE", "WHAT", "WHEAT", "WHEEL",
    "WHEN", "WHERE", "WHICH", "WHILE", "WHIM", "WHIP", "WHIRL", "WHITE", "WHO", "WHOLE", "WHOM", "WHOSE",
    "WHY", "WICK", "WIDE", "WIDEN", "WIDOW", "WIDTH", "WIELD", "WIFE", "WIG", "WILD", "WILL", "WILT",
    "WILY", "WIN", "WIND", "WINDOW", "WINDY", "WINE", "WING", "WINK", "WINNER", "WINTER", "WIPE", "WIRE",
    "WISDOM", "WISE", "WISH", "WIT", "WITCH", "WITH", "WITHIN", "WOE", "WOK", "WOKE", "WOLF", "WOMAN",
    "WOMB", "WOMEN", "WON", "WONDER", "WOO", "WOOD", "WOODEN", "WOOL", "WORD", "WORE", "WORK", "WORKER",
    "WORLD", "WORM", "WORN", "WORRY", "WORSE", "WORST", "WORTH", "WOULD", "WOUND", "WOVEN", "WOW", "WRAP",
    "WRATH", "WRECK", "WREN", "WRIST", "WRITE", "WRITER", "WRONG", "WROTE", "YACHT", "YAK", "YAM", "YAP",
    "YARD", "YARN", "YAW", "YEA", "YEAR", "YEARN", "YEAST", "YELL", "YELLOW", "YES", "YET", "YEW",
    "YIELD", "YOU", "YOUNG", "YOUR", "YOUTH", "ZAP", "ZEAL", "ZEBRA", "ZERO", "ZEST", "ZINC", "ZIP",
    "ZONE", "ZOO",
]
