import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## whiteboard: a shared board of sticky notes, frames and labelled links.
##
## Everyday utility suite (#23164). Pure and deterministic: nothing reads a
## clock or a random source.
##
## - Every participant places notes and frames, links them, moves, edits,
##   recolours and deletes them. The host's participant id is the author.
## - A participant can lock an element; while it is locked, only they can
##   change it, and only they can unlock it.
## - Each participant has five dots to vote with, one per element; voting
##   again on the same element takes the dot back.
## - Every change is an operation stamped with a Lamport clock and the
##   author's id. The board is the operations replayed in (clock, author)
##   order, so replicas that `ingest` each other's operations in any order,
##   any number of times, reach the same board. An operation that a later
##   arrival makes invalid (an edit of a note deleted first) stays in the log
##   and is skipped on every replica alike.
## - Cursors are presence only: they are shared live but are not operations.
## - `challenge` starts a local arcade quiz over those board rules: six
##   multiple-choice rounds, three lives, streak scoring and a score goal.
##   Like a cursor it is not an operation, so it never enters the log,
##   records or ingest; it only rides along in snapshots.

Element : {
    id : Str,
    kind : Str,
    x : I64,
    y : I64,
    w : I64,
    h : I64,
    text : Str,
    color : Str,
    author : U64,
    src : Str,
    dst : Str,
    locked_by : U64,
}

Vote : { pid : U64, id : Str }

Op : { clock : U64, pid : U64, line : Str }

Cursor : { pid : U64, x : I64, y : I64 }

Board : { elements : List(Element), votes : List(Vote) }

Outcome : { board : Board, note : Str, error : Str }

Model : {
    ops : List(Op),
    clock : U64,
    elements : List(Element),
    votes : List(Vote),
    cursors : List(Cursor),
    me : U64,
    last_msg : Str,
    steps : U64,
    ## Arcade challenge state, "" when idle; see `parse_game`. Local only:
    ## never an operation, never in records, never ingested.
    game : Str,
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
        init: init,
        update: stdio_update,
        view: stdio_view,
    }
}

colors : List(Str)
colors = ["yellow", "blue", "green", "pink", "orange", "purple", "gray"]

dot_budget : U64
dot_budget = 5

max_ops : U64
max_ops = 500

max_text : U64
max_text = 120

coord_limit : I64
coord_limit = 10000

size_limit : I64
size_limit = 2000

max_id : U64
max_id = 1000000000

init : U64 -> Model
init = |_seed| {
    ops: [],
    clock: 0,
    elements: [],
    votes: [],
    cursors: [],
    me: 1,
    last_msg: "READY whiteboard",
    steps: 0,
    game: "",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

words : Str -> List(Str)
words = |raw| List.keep_if(Str.split_on(raw, " "), |w| w != "")

rest_text : List(Str), U64 -> Str
rest_text = |ws, k| Str.join_with(List.drop_first(ws, k), " ")

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    cmd = Line.parse_line(raw)
    name = cmd.command
    ws = List.prepend(List.drop_first(words(cmd.raw), 1), name)
    next = if name == "" {
        model
    } else if pid == 0 or pid >= max_id {
        { ..model, last_msg: "ERROR: no_participant" }
    } else if name == "help" {
        { ..model, last_msg: help_text }
    } else if name == "quit" {
        { ..model, last_msg: "BYE whiteboard" }
    } else if name == "challenge" {
        handle_challenge(model, ws)
    } else if name == "answer" {
        handle_answer(model, rest_text(ws, 1))
    } else if name == "hint" {
        handle_hint(model)
    } else if name == "next" {
        handle_next(model)
    } else if is_choice(name) and (parse_game(model.game)).phase == "live" {
        ## A bare 1-4 answers the live round; with no live challenge it
        ## falls through and stays the unknown command it always was.
        handle_answer(model, name)
    } else if name == "cursor" {
        handle_cursor(model, pid, ws)
    } else if name == "ingest" {
        handle_ingest(model, ws)
    } else {
        local_op(model, pid, ws)
    }
    if name == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: note <x> <y> <color> <text> | frame <x> <y> <w> <h> <title> | link <from> <to> [label] | move <id> <x> <y> | edit <id> <text> | color <id> <color> | delete <id> | lock <id> | unlock <id> | vote <id> | cursor <x> <y> | ingest <clock> <author> <operation> | challenge (arcade quiz: 6 rounds, 3 lives, goal 700) | answer <1-4> (or bare 1-4 while live) | hint (-25, once per round) | next (new challenge, only when finished) | challenge off | as <n> (stdio) | quit. Colors: yellow blue green pink orange purple gray."

stdio_update : Model, Str -> Model
stdio_update = |model, raw| {
    cmd = Line.parse_line(raw)
    if cmd.command == "as" {
        n = RocText.digits_u64_or(arg(words(cmd.raw), 1), 12, 0)
        if n >= 1 and n <= 99 {
            { ..model, me: n, steps: model.steps + 1, last_msg: "VIEWER p${U64.to_str(n)}" }
        } else {
            { ..model, steps: model.steps + 1, last_msg: "ERROR: invalid_viewer use 1 to 99" }
        }
    } else {
        update(model, model.me, raw)
    }
}

board_of : Model -> Board
board_of = |model| { elements: model.elements, votes: model.votes }

op_key : Op -> Str
op_key = |op| "${U64.to_str(op.clock)}.${U64.to_str(op.pid)}"

## Run a new operation from this replica: it takes the next clock tick.
local_op : Model, U64, List(Str) -> Model
local_op = |model, pid, ws| {
    if List.len(model.ops) >= max_ops {
        { ..model, last_msg: "ERROR: board_full ${U64.to_str(max_ops)} operations" }
    } else {
        clock = model.clock + 1
        out = exec(board_of(model), clock, pid, ws)
        if out.error != "" {
            { ..model, last_msg: "ERROR: ${out.error}" }
        } else {
            op = { clock: clock, pid: pid, line: Str.join_with(ws, " ") }
            {
                ..model,
                ops: List.append(model.ops, op),
                clock: clock,
                elements: out.board.elements,
                votes: out.board.votes,
                last_msg: "${shout(arg(ws, 0))} ${out.note}",
            }
        }
    }
}

## Take an operation from another replica, in any order and any number of
## times, and rebuild the board from the whole log.
handle_ingest : Model, List(Str) -> Model
handle_ingest = |model, ws| {
    clock = RocText.digits_u64_or(arg(ws, 1), 12, 0)
    pid = RocText.digits_u64_or(arg(ws, 2), 12, 0)
    line = rest_text(ws, 3)
    op = { clock: clock, pid: pid, line: line }
    if !op_ok(clock, pid, line) {
        { ..model, last_msg: "ERROR: invalid_ingest use ingest <clock> <author> <operation>" }
    } else if List.any(model.ops, |o| o.clock == clock and o.pid == pid) {
        { ..model, last_msg: "SKIP already_have ${op_key(op)}" }
    } else if List.len(model.ops) >= max_ops {
        { ..model, last_msg: "ERROR: board_full ${U64.to_str(max_ops)} operations" }
    } else {
        ops = insert_op(model.ops, op)
        rebuilt = replay(ops)
        verdict = if holds_str(rebuilt.refused, op_key(op)) { "skipped" } else { "applied" }
        {
            ..model,
            ops: ops,
            clock: if clock > model.clock { clock } else { model.clock },
            elements: rebuilt.board.elements,
            votes: rebuilt.board.votes,
            last_msg: "INGEST ${op_key(op)} ${verdict}",
        }
    }
}

## The operations a log may hold: a known command, at most 200 bytes.
op_names : List(Str)
op_names = ["note", "frame", "link", "move", "edit", "color", "delete", "lock", "unlock", "vote"]

op_ok : U64, U64, Str -> Bool
op_ok = |clock, pid, line| {
    clock > 0 and clock < max_id and pid > 0 and pid < max_id and List.len(Str.to_utf8(line)) <= 200 and holds_str(op_names, arg(words(line), 0))
}

earlier_than : Op, Op -> Bool
earlier_than = |a, b| a.clock < b.clock or (a.clock == b.clock and a.pid < b.pid)

insert_op : List(Op), Op -> List(Op)
insert_op = |ops, op| {
    earlier = List.keep_if(ops, |o| earlier_than(o, op))
    later = List.keep_if(ops, |o| earlier_than(op, o))
    List.concat(List.append(earlier, op), later)
}

## The board that a log of operations makes, and the keys of those skipped.
replay : List(Op) -> { board : Board, refused : List(Str) }
replay = |ops| List.fold(ops, { board: { elements: [], votes: [] }, refused: [] }, |acc, op| {
    out = exec(acc.board, op.clock, op.pid, words(op.line))
    if out.error == "" {
        { board: out.board, refused: acc.refused }
    } else {
        { board: acc.board, refused: List.append(acc.refused, op_key(op)) }
    }
})

handle_cursor : Model, U64, List(Str) -> Model
handle_cursor = |model, pid, ws| {
    x = parse_int(arg(ws, 1))
    y = parse_int(arg(ws, 2))
    if !x.ok or !y.ok or !in_bounds(x.value) or !in_bounds(y.value) {
        { ..model, last_msg: "ERROR: invalid_point" }
    } else {
        others = List.keep_if(model.cursors, |c| c.pid != pid)
        { ..model, cursors: List.append(others, { pid: pid, x: x.value, y: y.value }), last_msg: "CURSOR p${U64.to_str(pid)} ${I64.to_str(x.value)},${I64.to_str(y.value)}" }
    }
}

# --- Arcade challenge ------------------------------------------------------------
#
# A six-round multiple-choice quiz over the board rules above. It is local
# state only: answering never appends an operation, ticks the clock, or
# touches the board, and `challenge`/`answer`/`hint`/`next` are not in
# `op_names`, so they cannot be ingested either. The whole game is the one
# `game` string on the model, "" when idle, otherwise
# `phase:round:score:lives:streak:best:hint_used:correct` with phase
# live, won or lost. Snapshots carry it; records do not.

Game : {
    phase : Str,
    round : U64,
    score : I64,
    lives : U64,
    streak : U64,
    best : U64,
    hint_used : U64,
    correct : U64,
}

challenge_rounds : U64
challenge_rounds = 6

challenge_lives : U64
challenge_lives = 3

challenge_goal : I64
challenge_goal = 700

hint_cost : I64
hint_cost = 25

idle_game : Game
idle_game = { phase: "idle", round: 0, score: 0, lives: 0, streak: 0, best: 0, hint_used: 0, correct: 0 }

all_digits : Str -> Bool
all_digits = |text| text != "" and List.all(Str.to_utf8(text), |b| b >= 48 and b <= 57)

## Anything malformed reads as idle, so a legacy snapshot without a
## `game` field (or a tampered one) simply has no challenge running.
parse_game : Str -> Game
parse_game = |raw| {
    parts = Str.split_on(raw, ":")
    phase = arg(parts, 0)
    score = parse_int(arg(parts, 2))
    game = {
        phase: phase,
        round: RocText.digits_u64_or(arg(parts, 1), 12, 0),
        score: score.value,
        lives: RocText.digits_u64_or(arg(parts, 3), 12, 0),
        streak: RocText.digits_u64_or(arg(parts, 4), 12, 0),
        best: RocText.digits_u64_or(arg(parts, 5), 12, 0),
        hint_used: RocText.digits_u64_or(arg(parts, 6), 12, 0),
        correct: RocText.digits_u64_or(arg(parts, 7), 12, 0),
    }
    valid =
        List.len(parts) == 8
        and (phase == "live" or phase == "won" or phase == "lost")
        and all_digits(arg(parts, 1)) and all_digits(arg(parts, 3)) and all_digits(arg(parts, 4))
        and all_digits(arg(parts, 5)) and all_digits(arg(parts, 6)) and all_digits(arg(parts, 7))
        and score.ok and score.value >= -1000 and score.value <= 10000
        and game.round >= 1 and game.round <= challenge_rounds
        and game.lives <= challenge_lives
        and game.streak <= challenge_rounds and game.best <= challenge_rounds
        and game.hint_used <= 1 and game.correct <= challenge_rounds
        and (phase != "live" or game.lives >= 1)
    if valid { game } else { idle_game }
}

format_game : Game -> Str
format_game = |game|
    if game.phase == "idle" {
        ""
    } else {
        "${game.phase}:${U64.to_str(game.round)}:${I64.to_str(game.score)}:${U64.to_str(game.lives)}:${U64.to_str(game.streak)}:${U64.to_str(game.best)}:${U64.to_str(game.hint_used)}:${U64.to_str(game.correct)}"
    }

## The six rounds, worth more as they go: dots, lock ownership, the
## delete cascade, Lamport ingest, cursors, then the placement limits.
challenge_question : U64 -> { prompt : Str, options : List(Str), answer : U64, hint : Str, points : U64 }
challenge_question = |round|
    if round == 1 {
        {
            prompt: "How many voting dots does each participant get?",
            options: ["3 dots", "5 dots", "7 dots", "10 dots"],
            answer: 2,
            hint: "One dot per element, voting again takes it back — count the fingers on one hand.",
            points: 100,
        }
    } else if round == 2 {
        {
            prompt: "p2 locks a note that p1 wrote. Who can move, edit, delete or unlock it now?",
            options: ["p1, as its author", "Anyone on the board", "Only p2, the lock holder", "Nobody, until the board resets"],
            answer: 3,
            hint: "While a lock holds, authorship stops mattering; the lock names who may change it.",
            points: 125,
        }
    } else if round == 3 {
        {
            prompt: "You delete a note that has a link ending at it and two dots on it. What else goes?",
            options: ["Nothing else", "The link, but the dots stay", "The link and the dots on the removed elements", "Every element by the same author"],
            answer: 3,
            hint: "Deleting cascades along the links that touch the element, and votes on removed elements go too.",
            points: 150,
        }
    } else if round == 4 {
        {
            prompt: "The same operation is ingested twice, and others arrive out of order. How do replicas converge?",
            options: ["Arrival order wins on each replica", "Duplicates are skipped and the log replays in clock-then-author order", "The highest clock overwrites the whole board", "Out-of-order operations are refused"],
            answer: 2,
            hint: "Every operation carries a Lamport stamp; a stamp already in the log is already_have.",
            points: 175,
        }
    } else if round == 5 {
        {
            prompt: "What does cursor 7 -3 do to the operation log and the clock?",
            options: ["Nothing: presence only, no operation and no clock tick", "It appends a cursor operation", "It ticks the clock but logs nothing", "It replaces your last operation"],
            answer: 1,
            hint: "Cursors are shared live but are not operations, so ingest refuses them.",
            points: 200,
        }
    } else {
        {
            prompt: "Which of these is accepted exactly as written?",
            options: ["note 10001 0 yellow edge", "note 0 0 teal edge", "frame 0 0 2001 10 Edge", "note -10000 10000 purple edge"],
            answer: 4,
            hint: "Coordinates run -10000 to 10000, a frame side is at most 2000, and teal is not a board colour.",
            points: 250,
        }
    }

challenge_grade : I64 -> Str
challenge_grade = |score|
    if score >= 1200 {
        "S"
    } else if score >= 1000 {
        "A"
    } else if score >= 850 {
        "B"
    } else if score >= challenge_goal {
        "C"
    } else {
        "D"
    }

game_status : Game -> Str
game_status = |game| {
    danger = if game.phase == "live" and game.lives == 1 { " DANGER one life left" } else { "" }
    "score=${I64.to_str(game.score)} lives=${U64.to_str(game.lives)} streak=${U64.to_str(game.streak)} best_streak=${U64.to_str(game.best)} correct=${U64.to_str(game.correct)}/${U64.to_str(challenge_rounds)} goal=${I64.to_str(challenge_goal)}${danger}"
}

question_text : Game -> Str
question_text = |game| {
    q = challenge_question(game.round)
    bonus = 25 * game.streak
    "Round ${U64.to_str(game.round)}/${U64.to_str(challenge_rounds)} for ${U64.to_str(q.points)} points (+${U64.to_str(bonus)} streak bonus): ${q.prompt} 1) ${arg(q.options, 0)} 2) ${arg(q.options, 1)} 3) ${arg(q.options, 2)} 4) ${arg(q.options, 3)} | answer <1-4> or bare 1-4, hint costs ${I64.to_str(hint_cost)}"
}

start_challenge : Model -> Model
start_challenge = |model| {
    game = { phase: "live", round: 1, score: 0, lives: challenge_lives, streak: 0, best: 0, hint_used: 0, correct: 0 }
    { ..model, game: format_game(game), last_msg: "CHALLENGE START ${U64.to_str(challenge_rounds)} rounds, ${U64.to_str(challenge_lives)} lives, goal ${I64.to_str(challenge_goal)}. Wrong answers cost a life; each streak link adds 25. | ${question_text(game)}" }
}

handle_challenge : Model, List(Str) -> Model
handle_challenge = |model, ws| {
    game = parse_game(model.game)
    if arg(ws, 1) == "off" {
        if game.phase == "idle" {
            { ..model, game: "", last_msg: "CHALLENGE already off" }
        } else {
            { ..model, game: "", last_msg: "CHALLENGE OFF ${game_status(game)}" }
        }
    } else if arg(ws, 1) != "" {
        { ..model, last_msg: "ERROR: invalid_challenge use challenge or challenge off" }
    } else if game.phase == "live" {
        { ..model, last_msg: "CHALLENGE already live | ${game_status(game)} | ${question_text(game)}" }
    } else {
        start_challenge(model)
    }
}

## `next` only deals a fresh challenge once the current one is finished.
handle_next : Model -> Model
handle_next = |model| {
    game = parse_game(model.game)
    if game.phase == "won" or game.phase == "lost" {
        start_challenge(model)
    } else {
        { ..model, last_msg: "ERROR: next_only_when_finished finish the challenge first (challenge starts one)" }
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    game = parse_game(model.game)
    if game.phase != "live" {
        { ..model, last_msg: "ERROR: no_live_challenge start one with challenge" }
    } else if game.hint_used == 1 {
        { ..model, last_msg: "ERROR: hint_already_used_this_round ${game_status(game)}" }
    } else {
        next = { ..game, score: game.score - hint_cost, hint_used: 1 }
        q = challenge_question(game.round)
        { ..model, game: format_game(next), last_msg: "HINT -${I64.to_str(hint_cost)} ${game_status(next)}: ${q.hint} | ${question_text(next)}" }
    }
}

is_choice : Str -> Bool
is_choice = |text| text == "1" or text == "2" or text == "3" or text == "4"

choice_value : Str -> U64
choice_value = |text|
    if text == "1" {
        1
    } else if text == "2" {
        2
    } else if text == "3" {
        3
    } else if text == "4" {
        4
    } else {
        0
    }

## A correct answer banks the round's points plus 25 per streak link
## already held; a wrong one costs a life and breaks the streak. Either
## way the round advances, so the four options cannot be brute-forced.
## Finishing with a life spare and the goal reached is a WIN.
handle_answer : Model, Str -> Model
handle_answer = |model, text| {
    game = parse_game(model.game)
    choice = choice_value(text)
    q = challenge_question(game.round)
    if game.phase != "live" {
        { ..model, last_msg: "ERROR: no_live_challenge start one with challenge" }
    } else if choice == 0 {
        { ..model, last_msg: "ERROR: invalid_answer use answer <1-4> or bare 1-4" }
    } else if choice == q.answer {
        gained = q.points.to_i64_wrap() + (25 * game.streak).to_i64_wrap()
        streak = game.streak + 1
        scored = {
            ..game,
            score: game.score + gained,
            streak: streak,
            best: if streak > game.best { streak } else { game.best },
            correct: game.correct + 1,
        }
        if game.round >= challenge_rounds {
            phase = if scored.score >= challenge_goal { "won" } else { "lost" }
            done = { ..scored, phase: phase }
            verdict = if phase == "won" { "WIN" } else { "LOSE short of the goal" }
            { ..model, game: format_game(done), last_msg: "CORRECT +${I64.to_str(gained)} | ${verdict} grade=${challenge_grade(done.score)} ${game_status(done)} | next starts a new challenge, challenge off closes it" }
        } else {
            next = { ..scored, round: game.round + 1, hint_used: 0 }
            { ..model, game: format_game(next), last_msg: "CORRECT +${I64.to_str(gained)} | ${game_status(next)} | ${question_text(next)}" }
        }
    } else {
        revealed = "WRONG the answer was ${U64.to_str(q.answer)}) ${arg(q.options, q.answer - 1)}"
        lives = game.lives - 1
        hurt = { ..game, lives: lives, streak: 0 }
        if lives == 0 {
            done = { ..hurt, phase: "lost" }
            { ..model, game: format_game(done), last_msg: "${revealed} | LOSE out of lives grade=${challenge_grade(done.score)} ${game_status(done)} | next starts a new challenge, challenge off closes it" }
        } else if game.round >= challenge_rounds {
            phase = if game.score >= challenge_goal { "won" } else { "lost" }
            done = { ..hurt, phase: phase }
            verdict = if phase == "won" { "WIN" } else { "LOSE short of the goal" }
            { ..model, game: format_game(done), last_msg: "${revealed} | ${verdict} grade=${challenge_grade(done.score)} ${game_status(done)} | next starts a new challenge, challenge off closes it" }
        } else {
            next = { ..hurt, round: game.round + 1, hint_used: 0 }
            { ..model, game: format_game(next), last_msg: "${revealed} | ${game_status(next)} | ${question_text(next)}" }
        }
    }
}

## The challenge as view lines, button row included, in every phase.
challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    game = parse_game(model.game)
    buttons = "[Challenge] [Hint] [Next] [Help]"
    if game.phase == "idle" {
        [
            "Arcade challenge: ${U64.to_str(challenge_rounds)} rounds over the board rules, ${U64.to_str(challenge_lives)} lives, streak scoring, goal ${I64.to_str(challenge_goal)}. Type challenge to start.",
            buttons,
        ]
    } else if game.phase == "live" {
        q = challenge_question(game.round)
        hint_note = if game.hint_used == 1 { "hint used this round" } else { "hint costs ${I64.to_str(hint_cost)}, once per round" }
        List.concat(
            List.concat(
                [
                    "CHALLENGE round ${U64.to_str(game.round)}/${U64.to_str(challenge_rounds)} for ${U64.to_str(q.points)} points | ${game_status(game)}",
                    q.prompt,
                ],
                [
                    "1) ${arg(q.options, 0)}",
                    "2) ${arg(q.options, 1)}",
                    "3) ${arg(q.options, 2)}",
                    "4) ${arg(q.options, 3)}",
                ],
            ),
            ["Answer with answer <1-4> or a bare 1-4; ${hint_note}.", buttons],
        )
    } else {
        verdict = if game.phase == "won" { "WIN" } else { "LOSE" }
        [
            "CHALLENGE ${verdict} grade=${challenge_grade(game.score)} ${game_status(game)}",
            "Type next for a new challenge, or challenge off to close.",
            buttons,
        ]
    }
}

# --- Operations ------------------------------------------------------------------

blank : Element
blank = {
    id: "",
    kind: "",
    x: 0,
    y: 0,
    w: 0,
    h: 0,
    text: "",
    color: "",
    author: 0,
    src: "",
    dst: "",
    locked_by: 0,
}

find_el : Board, Str -> Element
find_el = |board, id| List.first(List.keep_if(board.elements, |e| e.id == id)) ?? blank

put_el : Board, Element -> Board
put_el = |board, el| { ..board, elements: List.map(board.elements, |e| if e.id == el.id { el } else { e }) }

refuse : Board, Str -> Outcome
refuse = |board, reason| { board: board, note: "", error: reason }

ok_with : Board, Str -> Outcome
ok_with = |board, note| { board: board, note: note, error: "" }

who : U64 -> Str
who = |pid| "p${U64.to_str(pid)}"

in_bounds : I64 -> Bool
in_bounds = |v| v >= 0 - coord_limit and v <= coord_limit

text_ok : Str -> Bool
text_ok = |text| text != "" and List.len(Str.to_utf8(text)) <= max_text

## The element is `id` or a link that ends at it.
touches : Element, Str -> Bool
touches = |e, id| e.id == id or e.src == id or e.dst == id

dots_on : List(Vote), Str -> U64
dots_on = |votes, id| List.count_if(votes, |v| v.id == id)

## Check that `pid` may change the element `id`, then run `change` on it.
guarded : Board, U64, Str, (Element -> Outcome) -> Outcome
guarded = |board, pid, id, change| {
    el = find_el(board, id)
    if el.id == "" {
        refuse(board, "no_such_element ${id}")
    } else if el.locked_by != 0 and el.locked_by != pid {
        refuse(board, "locked_by ${who(el.locked_by)}")
    } else {
        change(el)
    }
}

## Apply one operation by `pid` at `clock` to the board.
exec : Board, U64, U64, List(Str) -> Outcome
exec = |board, clock, pid, ws| {
    op = arg(ws, 0)
    new_id = "${U64.to_str(clock)}.${U64.to_str(pid)}"
    if op == "note" {
        x = parse_int(arg(ws, 1))
        y = parse_int(arg(ws, 2))
        color = arg(ws, 3)
        text = rest_text(ws, 4)
        if !x.ok or !y.ok or !in_bounds(x.value) or !in_bounds(y.value) {
            refuse(board, "invalid_point")
        } else if !List.any(colors, |c| c == color) {
            refuse(board, "invalid_color")
        } else if !text_ok(text) {
            refuse(board, "invalid_text 1 to ${U64.to_str(max_text)} bytes")
        } else {
            el = { ..blank, id: new_id, kind: "note", x: x.value, y: y.value, w: 4, h: 2, text: text, color: color, author: pid }
            ok_with({ ..board, elements: List.append(board.elements, el) }, "${new_id} by ${who(pid)}")
        }
    } else if op == "frame" {
        x = parse_int(arg(ws, 1))
        y = parse_int(arg(ws, 2))
        w = parse_int(arg(ws, 3))
        h = parse_int(arg(ws, 4))
        text = rest_text(ws, 5)
        if !x.ok or !y.ok or !in_bounds(x.value) or !in_bounds(y.value) {
            refuse(board, "invalid_point")
        } else if !w.ok or !h.ok or w.value < 1 or h.value < 1 or w.value > size_limit or h.value > size_limit {
            refuse(board, "invalid_size 1 to ${I64.to_str(size_limit)}")
        } else if !text_ok(text) {
            refuse(board, "invalid_text 1 to ${U64.to_str(max_text)} bytes")
        } else {
            el = { ..blank, id: new_id, kind: "frame", x: x.value, y: y.value, w: w.value, h: h.value, text: text, color: "gray", author: pid }
            ok_with({ ..board, elements: List.append(board.elements, el) }, "${new_id} by ${who(pid)}")
        }
    } else if op == "link" {
        a = find_el(board, arg(ws, 1))
        b = find_el(board, arg(ws, 2))
        label = rest_text(ws, 3)
        if a.id == "" or b.id == "" {
            refuse(board, "no_such_element")
        } else if a.kind == "link" or b.kind == "link" {
            refuse(board, "cannot_link_a_link")
        } else if a.id == b.id {
            refuse(board, "cannot_link_to_itself")
        } else if List.len(Str.to_utf8(label)) > max_text {
            refuse(board, "invalid_text 1 to ${U64.to_str(max_text)} bytes")
        } else {
            el = { ..blank, id: new_id, kind: "link", text: label, author: pid, src: a.id, dst: b.id }
            ok_with({ ..board, elements: List.append(board.elements, el) }, "${new_id} ${a.id} -> ${b.id}")
        }
    } else if op == "move" {
        x = parse_int(arg(ws, 2))
        y = parse_int(arg(ws, 3))
        guarded(board, pid, arg(ws, 1), |el| {
            if el.kind == "link" {
                refuse(board, "links_follow_their_ends")
            } else if !x.ok or !y.ok or !in_bounds(x.value) or !in_bounds(y.value) {
                refuse(board, "invalid_point")
            } else {
                ok_with(put_el(board, { ..el, x: x.value, y: y.value }), "${el.id} to ${I64.to_str(x.value)},${I64.to_str(y.value)}")
            }
        })
    } else if op == "edit" {
        text = rest_text(ws, 2)
        guarded(board, pid, arg(ws, 1), |el| {
            if !text_ok(text) {
                refuse(board, "invalid_text 1 to ${U64.to_str(max_text)} bytes")
            } else {
                ok_with(put_el(board, { ..el, text: text }), el.id)
            }
        })
    } else if op == "color" {
        color = arg(ws, 2)
        guarded(board, pid, arg(ws, 1), |el| {
            if el.kind == "link" {
                refuse(board, "links_have_no_color")
            } else if !List.any(colors, |c| c == color) {
                refuse(board, "invalid_color")
            } else {
                ok_with(put_el(board, { ..el, color: color }), "${el.id} ${color}")
            }
        })
    } else if op == "delete" {
        guarded(board, pid, arg(ws, 1), |el| {
            removed = List.keep_if(board.elements, |e| touches(e, el.id))
            kept = List.keep_if(board.elements, |e| !touches(e, el.id))
            ids = List.map(removed, |e| e.id)
            votes = List.keep_if(board.votes, |v| !holds_str(ids, v.id))
            ok_with({ elements: kept, votes: votes }, Str.join_with(ids, " "))
        })
    } else if op == "lock" {
        el = find_el(board, arg(ws, 1))
        if el.id == "" {
            refuse(board, "no_such_element ${arg(ws, 1)}")
        } else if el.locked_by == pid {
            refuse(board, "already_locked")
        } else if el.locked_by != 0 {
            refuse(board, "locked_by ${who(el.locked_by)}")
        } else {
            ok_with(put_el(board, { ..el, locked_by: pid }), "${el.id} by ${who(pid)}")
        }
    } else if op == "unlock" {
        el = find_el(board, arg(ws, 1))
        if el.id == "" {
            refuse(board, "no_such_element ${arg(ws, 1)}")
        } else if el.locked_by == 0 {
            refuse(board, "not_locked")
        } else if el.locked_by != pid {
            refuse(board, "locked_by ${who(el.locked_by)}")
        } else {
            ok_with(put_el(board, { ..el, locked_by: 0 }), el.id)
        }
    } else if op == "vote" {
        el = find_el(board, arg(ws, 1))
        mine = List.keep_if(board.votes, |v| v.pid == pid)
        if el.id == "" {
            refuse(board, "no_such_element ${arg(ws, 1)}")
        } else if el.kind == "link" {
            refuse(board, "cannot_vote_on_a_link")
        } else if List.any(mine, |v| v.id == el.id) {
            votes = List.keep_if(board.votes, |v| v.pid != pid or v.id != el.id)
            ok_with({ ..board, votes: votes }, "${el.id} taken back, ${U64.to_str(dots_on(votes, el.id))} dots")
        } else if List.len(mine) >= dot_budget {
            refuse(board, "no_dots_left ${U64.to_str(dot_budget)} used")
        } else {
            votes = List.append(board.votes, { pid: pid, id: el.id })
            ok_with({ ..board, votes: votes }, "${el.id} ${U64.to_str(dots_on(votes, el.id))} dots")
        }
    } else {
        refuse(board, "unknown_command ${Line.format_line(op)}")
    }
}

# --- Projection -----------------------------------------------------------------

element_line : Board, Element -> Str
element_line = |board, el| {
    lock = if el.locked_by == 0 { "" } else { ", locked by ${who(el.locked_by)}" }
    dots = dots_on(board.votes, el.id)
    dot_text = if dots == 0 { "" } else if dots == 1 { ", 1 dot" } else { ", ${U64.to_str(dots)} dots" }
    if el.kind == "link" {
        label = if el.text == "" { "" } else { ": ${el.text}" }
        "${el.id} link ${el.src} -> ${el.dst} by ${who(el.author)}${label}"
    } else if el.kind == "frame" {
        "${el.id} frame at ${I64.to_str(el.x)},${I64.to_str(el.y)} size ${I64.to_str(el.w)}x${I64.to_str(el.h)} by ${who(el.author)}${dot_text}${lock}: ${el.text}"
    } else {
        "${el.id} note at ${I64.to_str(el.x)},${I64.to_str(el.y)} ${el.color} by ${who(el.author)}${dot_text}${lock}: ${el.text}"
    }
}

## The board as one participant sees it: every element, the most-voted
## element, the viewer's remaining dots and where everyone's cursor is.
projection : Model, U64 -> List(Str)
projection = |model, viewer| {
    board = board_of(model)
    lines = if List.is_empty(model.elements) { ["(the board is empty)"] } else { List.map(model.elements, |e| element_line(board, e)) }
    top = List.fold(model.elements, { id: "", dots: 0 }, |acc, e| {
        n = dots_on(model.votes, e.id)
        if n > acc.dots { { id: e.id, dots: n } } else { acc }
    })
    top_line = if top.dots == 0 { [] } else { ["most dots: ${top.id} with ${U64.to_str(top.dots)}"] }
    used = List.count_if(model.votes, |v| v.pid == viewer)
    left = if used >= dot_budget { 0 } else { dot_budget - used }
    cursors = List.map(model.cursors, |c| "${who(c.pid)} cursor at ${I64.to_str(c.x)},${I64.to_str(c.y)}")
    List.concat(List.concat(List.concat(lines, top_line), ["${who(viewer)} has ${U64.to_str(left)} of ${U64.to_str(dot_budget)} dots left"]), cursors)
}

status_line : Model -> Str
status_line = |model| {
    notes = List.count_if(model.elements, |e| e.kind == "note")
    frames = List.count_if(model.elements, |e| e.kind == "frame")
    links = List.count_if(model.elements, |e| e.kind == "link")
    "WHITEBOARD viewer=${who(model.me)} notes=${U64.to_str(notes)} frames=${U64.to_str(frames)} links=${U64.to_str(links)} ops=${U64.to_str(List.len(model.ops))} clock=${U64.to_str(model.clock)}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    root = Ui.document([
        Ui.page("Whiteboard", [
            Ui.heading(1, "Whiteboard as seen by ${who(model.me)}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Board", [Ui.list("unordered", List.map(projection(model, model.me), Ui.item_text))]),
            Ui.panel("Challenge", [Ui.list("unordered", List.map(challenge_lines(model), Ui.item_text))]),
            Ui.status_bar_text("whiteboard", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Whiteboard", root, [
        Ui.action("challenge", "challenge", "Challenge"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Next"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(List.concat(projection(model, model.me), challenge_lines(model)), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

op_text : Op -> Str
op_text = |op| "${U64.to_str(op.clock)} ${U64.to_str(op.pid)} ${op.line}"

int_json : I64 -> RocJson
int_json = |n| RocJson.Number(I64.to_str(n))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## Records carry the whole operation log, so another replica can ingest it.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("whiteboard") },
    { key: "clock", value: num(model.clock) },
    { key: "ops", value: RocJson.Array(List.map(model.ops, |o| RocJson.String(op_text(o)))) },
    {
        key: "elements",
        value: RocJson.Array(List.map(model.elements, |e| RocJson.Object([
            { key: "id", value: RocJson.String(e.id) },
            { key: "kind", value: RocJson.String(e.kind) },
            { key: "x", value: int_json(e.x) },
            { key: "y", value: int_json(e.y) },
            { key: "w", value: int_json(e.w) },
            { key: "h", value: int_json(e.h) },
            { key: "text", value: RocJson.String(e.text) },
            { key: "color", value: RocJson.String(e.color) },
            { key: "author", value: num(e.author) },
            { key: "from", value: RocJson.String(e.src) },
            { key: "to", value: RocJson.String(e.dst) },
            { key: "locked_by", value: num(e.locked_by) },
            { key: "dots", value: num(dots_on(model.votes, e.id)) },
        ]))),
    },
    { key: "cursors", value: RocJson.Array(List.map(model.cursors, |c| RocJson.String("${U64.to_str(c.pid)} ${I64.to_str(c.x)} ${I64.to_str(c.y)}"))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("WHITEBOARD1") },
    { key: "ops", value: RocJson.Array(List.map(model.ops, |o| RocJson.String(op_text(o)))) },
    { key: "clock", value: num(model.clock) },
    { key: "me", value: num(model.me) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "game", value: RocJson.String(model.game) },
]), "{}")

## Parse one logged operation, `<clock> <author> <operation>`.
parse_op : Str -> { ok : Bool, op : Op }
parse_op = |text| {
    ws = words(Line.format_line(text))
    clock = RocText.digits_u64_or(arg(ws, 0), 12, 0)
    pid = RocText.digits_u64_or(arg(ws, 1), 12, 0)
    line = rest_text(ws, 2)
    { ok: op_ok(clock, pid, line), op: { clock: clock, pid: pid, line: line } }
}

## A restore replays the operation log, so the board is always one that the
## operations make; malformed and repeated entries are dropped.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "WHITEBOARD1" {
            init(0)
        } else {
            parsed = List.map(RocJson.get_array_or(obj, "ops", []), |v| parse_op(json_as_str(v)))
            ops = List.fold(parsed, [], |acc, p| {
                if !p.ok or List.len(acc) >= max_ops or List.any(acc, |o| o.clock == p.op.clock and o.pid == p.op.pid) {
                    acc
                } else {
                    insert_op(acc, p.op)
                }
            })
            rebuilt = replay(ops)
            top = List.fold(ops, 0, |acc, o| if o.clock > acc { o.clock } else { acc })
            saved_clock = RocJson.get_u64_or(obj, "clock", 0)
            me = RocJson.get_u64_or(obj, "me", 1)
            base = init(0)
            {
                ..base,
                ops: ops,
                clock: if saved_clock > top and saved_clock < max_id { saved_clock } else { top },
                elements: rebuilt.board.elements,
                votes: rebuilt.board.votes,
                me: if me >= 1 and me <= 99 { me } else { 1 },
                steps: RocJson.get_u64_or(obj, "steps", 0),
                last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY whiteboard")),
                ## Absent in legacy snapshots: defaults to "" (idle), and
                ## anything malformed normalises to idle via `parse_game`.
                game: format_game(parse_game(RocJson.get_string_or(obj, "game", ""))),
            }
        }
}

# --- Helpers -------------------------------------------------------------------

shout : Str -> Str
shout = |word| RocText.text_of(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

holds_str : List(Str), Str -> Bool
holds_str = |list, x| List.any(list, |y| y == x)

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

## A whole number of at most six digits, with an optional minus sign.
parse_int : Str -> { ok : Bool, value : I64 }
parse_int = |text| {
    bytes = Str.to_utf8(text)
    neg = (List.first(bytes) ?? 0) == 45
    body = if neg { List.drop_first(bytes, 1) } else { bytes }
    n = List.len(body)
    parsed = digits(body, 0, n)
    if n == 0 or n > 6 or !parsed.ok {
        { ok: Bool.False, value: 0 }
    } else {
        mag = parsed.value.to_i64_wrap()
        { ok: Bool.True, value: if neg { 0 - mag } else { mag } }
    }
}

json_as_str : RocJson -> Str
json_as_str = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => ""
}

# --- Tests ---------------------------------------------------------------------

## Lines from one participant, as the host would deliver them.
play : Model, U64, List(Str) -> Model
play = |model, pid, lines| List.fold(lines, model, |m, line| update(m, pid, line))

## Replay another replica's log here, in the order given.
sync : Model, List(Op) -> Model
sync = |model, ops| List.fold(ops, model, |m, o| update(m, 1, "ingest ${op_text(o)}"))

reversed : List(Op) -> List(Op)
reversed = |ops| List.fold(ops, [], |acc, o| List.prepend(acc, o))

same_board : Model, Model -> Bool
same_board = |a, b| a.elements == b.elements and a.votes == b.votes and a.ops == b.ops

expect parse_int("-120").value == -120 and parse_int("42").ok and !parse_int("4x").ok and !parse_int("-").ok and !parse_int("1234567").ok

# Notes, frames and links get ids from the clock and the author.
expect {
    m = play(init(0), 1, ["note 10 20 yellow buy milk", "frame 0 0 40 20 Sprint goals", "link 1.1 2.1 belongs to"])
    List.map(m.elements, |e| e.id) == ["1.1", "2.1", "3.1"]
    and (find_el(board_of(m), "3.1")).src == "1.1"
    and m.last_msg == "LINK 3.1 1.1 -> 2.1"
    and List.len(m.ops) == 3
    and m.clock == 3
}

# Text keeps every word, including ones that look like key=value pairs.
expect {
    m = play(init(0), 1, ["note 1 1 blue x=1 and  y=2"])
    (find_el(board_of(m), "1.1")).text == "x=1 and y=2"
}

# Bad operations are refused and leave no trace in the log.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "frame 5 5 10 10 F", "link 1.1 2.1"])
    play(m, 1, ["note 0 0 teal hi"]).last_msg == "ERROR: invalid_color"
    and play(m, 1, ["note 99999 0 blue hi"]).last_msg == "ERROR: invalid_point"
    and Str.starts_with(play(m, 1, ["note 0 0 blue"]).last_msg, "ERROR: invalid_text")
    and play(m, 1, ["link 1.1 1.1"]).last_msg == "ERROR: cannot_link_to_itself"
    and play(m, 1, ["link 1.1 3.1"]).last_msg == "ERROR: cannot_link_a_link"
    and play(m, 1, ["link 1.1 9.9"]).last_msg == "ERROR: no_such_element"
    and play(m, 1, ["move 3.1 1 1"]).last_msg == "ERROR: links_follow_their_ends"
    and play(m, 1, ["frame 0 0 0 5 F"]).last_msg == "ERROR: invalid_size 1 to 2000"
    and Str.starts_with(play(m, 1, ["paint 1.1"]).last_msg, "ERROR: unknown_command")
    and List.len(play(m, 1, ["note 0 0 teal hi", "paint 1.1"]).ops) == 3
    and play(m, 0, ["note 0 0 blue hi"]).last_msg == "ERROR: no_participant"
}

# A lock keeps everyone but its holder from changing the element.
expect {
    m = play(play(init(0), 1, ["note 0 0 yellow plan"]), 2, ["lock 1.1"])
    play(m, 1, ["move 1.1 5 5"]).last_msg == "ERROR: locked_by p2"
    and play(m, 1, ["unlock 1.1"]).last_msg == "ERROR: locked_by p2"
    and play(m, 1, ["delete 1.1"]).last_msg == "ERROR: locked_by p2"
    and play(m, 2, ["lock 1.1"]).last_msg == "ERROR: already_locked"
    and (find_el(board_of(play(m, 2, ["edit 1.1 new plan"])), "1.1")).text == "new plan"
    and (find_el(board_of(play(play(m, 2, ["unlock 1.1"]), 1, ["move 1.1 5 5"])), "1.1")).x == 5
}

# Dots: one per element per person, taken back by voting again, five each.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "note 0 0 yellow b", "note 0 0 yellow c", "note 0 0 yellow d", "note 0 0 yellow e", "note 0 0 yellow f", "link 1.1 2.1"])
    voted = play(m, 2, ["vote 1.1", "vote 2.1", "vote 3.1", "vote 4.1", "vote 5.1"])
    dots_on(voted.votes, "1.1") == 1
    and play(voted, 2, ["vote 6.1"]).last_msg == "ERROR: no_dots_left 5 used"
    and dots_on(play(voted, 2, ["vote 1.1"]).votes, "1.1") == 0
    and play(voted, 2, ["vote 7.1"]).last_msg == "ERROR: cannot_vote_on_a_link"
    and List.any(projection(play(voted, 1, ["vote 3.1"]), 2), |l| l == "most dots: 3.1 with 2")
    and List.any(projection(voted, 2), |l| l == "p2 has 0 of 5 dots left")
}

# Deleting an element takes its links and dots with it.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "note 5 5 blue b", "link 1.1 2.1", "vote 1.1", "delete 1.1"])
    List.map(m.elements, |e| e.id) == ["2.1"]
    and List.is_empty(m.votes)
    and m.last_msg == "DELETE 1.1 3.1"
}

# Two replicas that change the same note at once converge after swapping
# operations: the earlier stamp wins, and the later edit of a deleted note is
# skipped on both.
expect {
    base = play(init(0), 1, ["note 0 0 yellow shared"])
    a0 = base
    b0 = sync(init(0), base.ops)
    a = play(a0, 1, ["delete 1.1"])
    b = play(b0, 2, ["edit 1.1 changed", "note 3 3 pink mine"])
    a2 = sync(a, b.ops)
    b2 = sync(b, a.ops)
    same_board(a2, b2)
    and List.map(a2.elements, |e| e.id) == ["3.2"]
    and List.any(b2.ops, |o| o.clock == 2 and o.pid == 2)
}

# Ingesting in any order, and more than once, gives the same board.
expect {
    a = play(init(0), 1, ["note 0 0 yellow a", "move 1.1 4 4", "lock 1.1"])
    b = play(sync(init(0), List.take_first(a.ops, 1)), 2, ["move 1.1 9 9", "vote 1.1"])
    all = List.concat(a.ops, List.drop_first(b.ops, 1))
    forward = sync(init(0), all)
    backward = sync(init(0), reversed(all))
    twice = sync(forward, all)
    same_board(forward, backward)
    and same_board(forward, twice)
    and twice.last_msg == "SKIP already_have 3.2"
    and List.len(forward.ops) == 5
}

# Only known operations of a sane size are ingested.
expect {
    m = init(0)
    update(m, 1, "ingest 3 2 cursor 1 1").last_msg == "ERROR: invalid_ingest use ingest <clock> <author> <operation>"
    and update(m, 1, "ingest 3 2 ingest 4 4 note 0 0 blue x").last_msg == "ERROR: invalid_ingest use ingest <clock> <author> <operation>"
    and update(m, 1, "ingest 0 2 note 0 0 blue x").last_msg == "ERROR: invalid_ingest use ingest <clock> <author> <operation>"
    and update(m, 1, "ingest 3 2 note 0 0 blue x").last_msg == "INGEST 3.2 applied"
    and List.is_empty(restore("{\"v\":\"WHITEBOARD1\",\"ops\":[\"1 1 help\"]}").ops)
}

# Cursors are presence only and never enter the log.
expect {
    m = play(play(init(0), 1, ["note 0 0 yellow a"]), 2, ["cursor 7 -3"])
    List.len(m.ops) == 1
    and List.any(projection(m, 1), |l| l == "p2 cursor at 7,-3")
}

# Snapshots replay the log; junk and malformed entries are dropped.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "frame 0 0 9 9 F", "link 1.1 2.1 x", "vote 2.1"])
    back = restore(snapshot(m))
    same_board(back, m)
    and back.clock == m.clock
    and restore("junk").ops == []
    and List.len(restore("{\"v\":\"WHITEBOARD1\",\"ops\":[\"0 1 note 0 0 yellow a\",\"2 1 note 0 0 blue b\",\"2 1 note 0 0 blue dup\"]}").elements) == 1
}

# The stdio adapter switches participants with `as`.
expect {
    m = stdio_update(stdio_update(init(0), "as 3"), "note 1 2 green hello")
    m.me == 3
    and (find_el(board_of(m), "1.3")).author == 3
    and stdio_update(m, "as 0").last_msg == "ERROR: invalid_viewer use 1 to 99"
}

# A perfect challenge run wins with streak scoring, and never touches the
# operation log, the clock or records; `next` then deals a fresh game.
expect {
    m = play(init(0), 1, ["challenge", "2", "answer 3", "3", "answer 2", "1", "answer 4"])
    m.game == "won:6:1375:3:6:6:0:6"
    and Str.contains(m.last_msg, "WIN grade=S")
    and List.is_empty(m.ops)
    and m.clock == 0
    and !Str.contains(records(m), "won:6")
    and Str.contains(view(m), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(help_text, "challenge off")
    and play(m, 1, ["next"]).game == "live:1:0:3:0:0:0:0"
    and play(m, 1, ["challenge off"]).game == ""
}

# Three wrong answers spend the three lives (DANGER at one), and finishing
# under the goal loses too, even with a life to spare.
expect {
    hurt = play(init(0), 1, ["challenge", "1", "1"])
    lost = play(hurt, 1, ["1"])
    short = play(init(0), 1, ["challenge", "hint", "answer 2", "3", "3", "2", "2", "1"])
    Str.contains(hurt.last_msg, "DANGER")
    and lost.game == "lost:3:0:0:0:0:0:0"
    and Str.contains(lost.last_msg, "LOSE out of lives grade=D")
    and play(lost, 1, ["next"]).game == "live:1:0:3:0:0:0:0"
    and short.game == "lost:6:675:1:0:4:0:4"
    and Str.contains(short.last_msg, "LOSE short of the goal")
}

# A hint costs 25 once per round, then the next round may hint again.
expect {
    hinted = play(init(0), 1, ["challenge", "hint"])
    again = play(hinted, 1, ["hint"])
    answered = play(again, 1, ["answer 2", "hint"])
    hinted.game == "live:1:-25:3:0:0:1:0"
    and Str.starts_with(hinted.last_msg, "HINT -25")
    and Str.starts_with(again.last_msg, "ERROR: hint_already_used_this_round")
    and again.game == hinted.game
    and answered.game == "live:2:50:3:1:1:1:1"
}

# Challenge commands are local only: gated when idle or live, refused by
# ingest, and the board and its log are exactly as they were.
expect {
    board = play(init(0), 1, ["note 0 0 yellow a"])
    live = play(board, 1, ["challenge", "answer 2"])
    Str.starts_with(play(init(0), 1, ["answer 2"]).last_msg, "ERROR: no_live_challenge")
    and Str.starts_with(play(init(0), 1, ["hint"]).last_msg, "ERROR: no_live_challenge")
    and Str.starts_with(play(init(0), 1, ["next"]).last_msg, "ERROR: next_only_when_finished")
    and Str.starts_with(play(live, 1, ["next"]).last_msg, "ERROR: next_only_when_finished")
    and Str.starts_with(play(init(0), 1, ["2"]).last_msg, "ERROR: unknown_command")
    and Str.starts_with(play(live, 1, ["answer 9"]).last_msg, "ERROR: invalid_answer")
    and play(live, 1, ["challenge"]).game == live.game
    and Str.starts_with(update(board, 1, "ingest 3 2 challenge").last_msg, "ERROR: invalid_ingest")
    and live.ops == board.ops
    and live.clock == board.clock
    and live.elements == board.elements
}

# Snapshots carry the game mid-round; legacy snapshots without one, and
# malformed game strings, restore idle with the board intact.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "challenge", "hint", "answer 2"])
    back = restore(snapshot(m))
    legacy = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[\"1 1 note 0 0 yellow a\"]}")
    m.game == "live:2:75:3:1:1:0:1"
    and back.game == m.game
    and same_board(back, m)
    and Str.contains(snapshot(m), "\"game\":\"live:2:75:3:1:1:0:1\"")
    and !Str.contains(records(m), "live:2")
    and legacy.game == ""
    and List.len(legacy.elements) == 1
    and restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"game\":\"bogus\"}").game == ""
    and restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"game\":\"live:3:225:2:2:2:1:2\"}").game == "live:3:225:2:2:2:1:2"
}
