import primitives.Primitives
import transclude.Transclude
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
## - Challenge mode (`play`): six escalating copy-the-target rounds built
##   with the board's own commands, checked with `check`. It is local to
##   this replica -- never an operation, never ingested -- and while it is
##   off the board, records and snapshot are exactly as before.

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

## Challenge state. `phase` is 0 off, 1 playing, 2 won, 3 lost, 4 quit.
## `base_ids` are the elements that existed when the round began; only
## elements placed since then count towards the round's target.
## `debt` is the restart penalty banked by quitting/losing: it survives
## quit, loss and participant switches and is charged to the next run's
## starting score, so a run cannot be reset for free. `level` rises after
## a win (fewer tries/lives, pricier hints). `runs` counts starts and,
## with the seed, picks the target variant so targets are not memorisable
## from one run to the next.
Challenge : {
    phase : U64,
    round_no : U64,
    score : I64,
    lives : U64,
    streak : U64,
    tries : U64,
    hints : U64,
    cleared : Bool,
    owner : U64,
    base_ids : List(Str),
    debt : I64,
    level : U64,
    runs : U64,
    variant : U64,
}

Model : {
    ops : List(Op),
    clock : U64,
    elements : List(Element),
    votes : List(Vote),
    cursors : List(Cursor),
    me : U64,
    last_msg : Str,
    steps : U64,
    challenge : Challenge,
    seed : U64,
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

ch_rounds : U64
ch_rounds = 6

## Hint price by level: 15 at level 1, +5 per level, capped at 25.
ch_hint_cost : U64 -> I64
ch_hint_cost = |level| if level <= 1 { 15 } else if level == 2 { 20 } else { 25 }

## At most two hints a round: the second is already the full recipe, so
## further hints would only drain score.
ch_max_hints : U64
ch_max_hints = 2

ch_quit_debt : I64
ch_quit_debt = 50

ch_lose_debt : I64
ch_lose_debt = 75

ch_off : Challenge
ch_off = {
    phase: 0,
    round_no: 0,
    score: 0,
    lives: 0,
    streak: 0,
    tries: 0,
    hints: 0,
    cleared: Bool.False,
    owner: 0,
    base_ids: [],
    debt: 0,
    level: 1,
    runs: 0,
    variant: 0,
}

init : U64 -> Model
init = |seed| {
    ops: [],
    clock: 0,
    elements: [],
    votes: [],
    cursors: [],
    me: 1,
    last_msg: "READY whiteboard",
    steps: 0,
    challenge: ch_off,
    seed: seed % max_id,
}

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

words : Str -> List(Str)
words = |raw| List.keep_if(Str.split_on(raw, " "), |w| w != "")

rest_text : List(Str), U64 -> Str
rest_text = |ws, k| Str.join_with(List.drop_first(ws, k), " ")

## Fixed-arity commands take no extra words: junk arguments are a loud
## error and change nothing, rather than being silently ignored while the
## command still fires. (Text-taking commands -- note/frame/link/edit --
## keep every word as their text, as before.)
no_args : List(Str) -> Bool
no_args = |ws| List.len(ws) == 1

extra_args : Model, Str -> Model
extra_args = |model, name| { ..model, last_msg: "ERROR: extra_args ${name} takes no arguments" }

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
        if no_args(ws) { { ..model, last_msg: help_text } } else { extra_args(model, name) }
    } else if name == "quit" {
        if !no_args(ws) {
            extra_args(model, name)
        } else if model.challenge.phase == 1 {
            ch_quit(model, pid)
        } else {
            { ..model, last_msg: "BYE whiteboard" }
        }
    } else if name == "play" {
        if no_args(ws) { ch_start(model, pid) } else { extra_args(model, name) }
    } else if name == "challenge" {
        ch_command(model, pid, ws)
    } else if name == "check" or name == "answer" or name == "guess" {
        if no_args(ws) { ch_check(model, pid) } else { extra_args(model, name) }
    } else if name == "hint" {
        if no_args(ws) { ch_hint(model, pid) } else { extra_args(model, name) }
    } else if name == "next" {
        if no_args(ws) { ch_next(model, pid) } else { extra_args(model, name) }
    } else if name == "cursor" {
        handle_cursor(model, pid, ws)
    } else if name == "ingest" {
        handle_ingest(model, ws)
    } else {
        local_op(model, pid, ws)
    }
    # A refused command is not a step: junk input changes nothing at all
    # beyond the error message itself.
    if name == "" or Str.starts_with(next.last_msg, "ERROR:") { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: play (challenge: build the target, check/answer, hint costs points, next, quit ends it and banks restart debt) | note <x> <y> <color> <text> | frame <x> <y> <w> <h> <title> | link <from> <to> [label] | move <id> <x> <y> | edit <id> <text> | color <id> <color> | delete <id> | lock <id> | unlock <id> | vote <id> | cursor <x> <y> | ingest <clock> <author> <operation> | as <n> (stdio) | quit. Colors: yellow blue green pink orange purple gray."

stdio_update : Model, Str -> Model
stdio_update = |model, raw| {
    cmd = Line.parse_line(raw)
    if cmd.command == "as" {
        n = RocText.digits_u64_or(arg(words(cmd.raw), 1), 12, 0)
        if List.len(words(cmd.raw)) != 2 {
            { ..model, last_msg: "ERROR: extra_args as takes exactly one argument" }
        } else if n >= 1 and n <= 99 {
            { ..model, me: n, steps: model.steps + 1, last_msg: "VIEWER p${U64.to_str(n)}" }
        } else {
            { ..model, steps: model.steps + 1, last_msg: "ERROR: invalid_viewer use 1 to 99" }
        }
    } else if cmd.command == "reset" or cmd.command == "clear" {
        { ..init(0), me: model.me, last_msg: "OK reset" }
    } else {
        update(model, model.me, raw)
    }
}

board_of : Model -> Board
board_of = |model| { elements: model.elements, votes: model.votes }

op_key : Op -> Str
op_key = |op| "${U64.to_str(op.clock)}.${U64.to_str(op.pid)}"

## Arity of the fixed-shape board operations, checked on local input and
## on ingest. Replay does not re-check it, so a log written before this
## rule still replays exactly as it did.
op_arity_ok : List(Str) -> Bool
op_arity_ok = |ws| {
    op = arg(ws, 0)
    n = List.len(ws)
    if op == "move" {
        n == 4
    } else if op == "color" {
        n == 3
    } else if op == "delete" or op == "lock" or op == "unlock" or op == "vote" {
        n == 2
    } else {
        Bool.True
    }
}

## Run a new operation from this replica: it takes the next clock tick.
local_op : Model, U64, List(Str) -> Model
local_op = |model, pid, ws| {
    if !op_arity_ok(ws) {
        { ..model, last_msg: "ERROR: extra_args ${arg(ws, 0)} takes no extra arguments" }
    } else if List.len(model.ops) >= max_ops {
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
    if !op_ok(clock, pid, line) or !op_arity_ok(words(line)) {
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
    if List.len(ws) != 3 {
        { ..model, last_msg: "ERROR: extra_args cursor takes exactly <x> <y>" }
    } else if !x.ok or !y.ok or !in_bounds(x.value) or !in_bounds(y.value) {
        { ..model, last_msg: "ERROR: invalid_point" }
    } else {
        others = List.keep_if(model.cursors, |c| c.pid != pid)
        { ..model, cursors: List.append(others, { pid: pid, x: x.value, y: y.value }), last_msg: "CURSOR p${U64.to_str(pid)} ${I64.to_str(x.value)},${I64.to_str(y.value)}" }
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

# --- Challenge mode --------------------------------------------------------------
#
# Six copy-the-target rounds over the board's own commands. `play` starts,
# the player builds with note/frame/link/move/lock/vote as usual, `check`
# (or `answer`/`guess`) judges the round, `hint` costs points, `next`
# advances a cleared round and `quit` abandons the run. Only elements
# placed since the round began count, so a board that already holds the
# answer does not clear the round. The challenge belongs to the participant
# who started it; anyone may still build on the board. It is never an
# operation, so replicas sync the board and not the game.

## One round's target pieces. Three variants rotate by seed+run so the
## answers cannot simply be memorised between runs; variant 0 is the
## original set. `a`/`b` are the two notes a round may want, `frame` its
## frame title, and `tx,ty` round 5's move destination.
ChSpec : {
    a_color : Str,
    a_text : Str,
    b_color : Str,
    b_text : Str,
    frame : Str,
    tx : I64,
    ty : I64,
}

ch_spec : U64, U64 -> ChSpec
ch_spec = |round_no, variant| {
    v = variant % 3
    if round_no == 1 {
        if v == 1 {
            { a_color: "blue", a_text: "focus", b_color: "", b_text: "", frame: "", tx: 0, ty: 0 }
        } else if v == 2 {
            { a_color: "green", a_text: "retro", b_color: "", b_text: "", frame: "", tx: 0, ty: 0 }
        } else {
            { a_color: "yellow", a_text: "sprint", b_color: "", b_text: "", frame: "", tx: 0, ty: 0 }
        }
    } else if round_no == 2 {
        if v == 1 {
            { a_color: "pink", a_text: "draft", b_color: "orange", b_text: "outline", frame: "", tx: 0, ty: 0 }
        } else if v == 2 {
            { a_color: "yellow", a_text: "sketch", b_color: "purple", b_text: "roadmap", frame: "", tx: 0, ty: 0 }
        } else {
            { a_color: "blue", a_text: "idea", b_color: "green", b_text: "plan", frame: "", tx: 0, ty: 0 }
        }
    } else if round_no == 3 {
        if v == 1 {
            { a_color: "green", a_text: "step", b_color: "", b_text: "", frame: "Plan", tx: 0, ty: 0 }
        } else if v == 2 {
            { a_color: "blue", a_text: "card", b_color: "", b_text: "", frame: "Vision", tx: 0, ty: 0 }
        } else {
            { a_color: "pink", a_text: "task", b_color: "", b_text: "", frame: "Goals", tx: 0, ty: 0 }
        }
    } else if round_no == 4 {
        if v == 1 {
            { a_color: "purple", a_text: "alert", b_color: "", b_text: "", frame: "", tx: 0, ty: 0 }
        } else if v == 2 {
            { a_color: "pink", a_text: "blocker", b_color: "", b_text: "", frame: "", tx: 0, ty: 0 }
        } else {
            { a_color: "orange", a_text: "urgent", b_color: "", b_text: "", frame: "", tx: 0, ty: 0 }
        }
    } else if round_no == 5 {
        if v == 1 {
            { a_color: "orange", a_text: "checklist", b_color: "", b_text: "", frame: "", tx: 12, ty: 18 }
        } else if v == 2 {
            { a_color: "blue", a_text: "summary", b_color: "", b_text: "", frame: "", tx: 45, ty: 15 }
        } else {
            { a_color: "purple", a_text: "review", b_color: "", b_text: "", frame: "", tx: 30, ty: 40 }
        }
    } else {
        if v == 1 {
            { a_color: "blue", a_text: "go", b_color: "green", b_text: "ready", frame: "Launch", tx: 0, ty: 0 }
        } else if v == 2 {
            { a_color: "orange", a_text: "deploy", b_color: "pink", b_text: "celebrate", frame: "Release", tx: 0, ty: 0 }
        } else {
            { a_color: "purple", a_text: "ship", b_color: "yellow", b_text: "done", frame: "Finale", tx: 0, ty: 0 }
        }
    }
}

ch_target : U64, U64 -> Str
ch_target = |round_no, variant| {
    sp = ch_spec(round_no, variant)
    if round_no == 1 {
        "Place a NEW ${sp.a_color} note saying ${sp.a_text}."
    } else if round_no == 2 {
        "Place a NEW ${sp.a_color} note ${sp.a_text} and a NEW ${sp.b_color} note ${sp.b_text}, then link them."
    } else if round_no == 3 {
        "Place a NEW frame titled ${sp.frame} at least 20x10, with a NEW ${sp.a_color} note ${sp.a_text} inside it."
    } else if round_no == 4 {
        "Place a NEW ${sp.a_color} note ${sp.a_text}, lock it, and put a dot on it (vote)."
    } else if round_no == 5 {
        "Place a NEW ${sp.a_color} note ${sp.a_text}, then move it to exactly ${I64.to_str(sp.tx)},${I64.to_str(sp.ty)}."
    } else {
        "Finale: a NEW frame ${sp.frame} at least 10x5 holding a ${sp.a_color} ${sp.a_text} note and a ${sp.b_color} ${sp.b_text} note inside it; link ${sp.a_text} to ${sp.b_text}, vote on ${sp.a_text}, lock ${sp.b_text}."
    }
}

ch_hint_text : U64, U64, U64 -> Str
ch_hint_text = |round_no, variant, level| {
    sp = ch_spec(round_no, variant)
    if round_no == 1 {
        if level == 0 { "Notes are: note <x> <y> <color> <text>. The text must be exactly ${sp.a_text}." } else { "Try: note 0 0 ${sp.a_color} ${sp.a_text} -- then check." }
    } else if round_no == 2 {
        if level == 0 { "Two notes and a link between their ids (ids look like 2.1, shown on the board)." } else { "note 0 5 ${sp.a_color} ${sp.a_text}, note 10 5 ${sp.b_color} ${sp.b_text}, link <${sp.a_text}-id> <${sp.b_text}-id> -- then check." }
    } else if round_no == 3 {
        if level == 0 { "frame <x> <y> <w> <h> <title>; the note's x,y must fall inside the frame's rectangle." } else { "frame 20 0 30 15 ${sp.frame}, then note 25 5 ${sp.a_color} ${sp.a_text} -- then check." }
    } else if round_no == 4 {
        if level == 0 { "lock <id> holds the note; vote <id> puts your dot on it." } else { "note 0 20 ${sp.a_color} ${sp.a_text}, then lock <id> and vote <id> -- then check." }
    } else if round_no == 5 {
        if level == 0 { "Placing it at ${I64.to_str(sp.tx)},${I64.to_str(sp.ty)} is not enough: the round wants a move operation in the log." } else { "note 0 30 ${sp.a_color} ${sp.a_text}, then move <id> ${I64.to_str(sp.tx)} ${I64.to_str(sp.ty)} -- then check." }
    } else {
        if level == 0 { "Combine everything: frame, two notes inside, a link, a vote and a lock." } else { "frame 50 50 40 20 ${sp.frame}; note 55 55 ${sp.a_color} ${sp.a_text}; note 65 55 ${sp.b_color} ${sp.b_text}; link <${sp.a_text}-id> <${sp.b_text}-id>; vote <${sp.a_text}-id>; lock <${sp.b_text}-id> -- then check." }
    }
}

## S-F over the whole run; a clean first-try run scores 1965.
ch_grade : I64 -> Str
ch_grade = |score|
    if score >= 1700 { "S" } else if score >= 1400 { "A" } else if score >= 1100 { "B" } else if score >= 800 { "C" } else if score >= 400 { "D" } else { "F" }

ch_owned_error : Model, U64 -> Str
ch_owned_error = |model, pid|
    if model.challenge.phase == 1 and model.challenge.owner != pid {
        "ERROR: challenge_owned_by ${who(model.challenge.owner)}"
    } else {
        ""
    }

ch_no_game : Model -> Str
ch_no_game = |model|
    if model.challenge.phase == 0 {
        "ERROR: no_challenge type play to start the challenge"
    } else {
        "ERROR: challenge_over type play to run it again"
    }

## Tries/lives a fresh run at this level gets, before loss-easing.
ch_base_tries : U64 -> U64
ch_base_tries = |level| if level <= 1 { 3 } else { 2 }

ch_base_lives : U64 -> U64
ch_base_lives = |level| if level <= 2 { 3 } else { 2 }

ch_start : Model, U64 -> Model
ch_start = |model, pid| {
    prev = model.challenge
    owned = ch_owned_error(model, pid)
    if owned != "" {
        { ..model, last_msg: owned }
    } else if prev.phase == 1 {
        # Restarting mid-run used to wipe tries, lives, hint costs and
        # score for free; a run in progress must be quit (banking debt)
        # or finished first.
        { ..model, last_msg: "ERROR: already_playing finish or quit this run first (quit banks ${I64.to_str(ch_quit_debt)} restart debt)" }
    } else {
        level = if prev.phase == 2 { prev.level + 1 } else { prev.level }
        # Losing eases the retry (+1 life, +1 try) but the banked debt is
        # charged to the starting score either way; winning clears debt
        # and raises the level instead.
        eased = prev.phase == 3
        lives = ch_base_lives(level) + (if eased { 1 } else { 0 })
        tries = ch_base_tries(level) + (if eased { 1 } else { 0 })
        debt = if prev.phase == 2 { 0 } else { prev.debt }
        runs = prev.runs + 1
        variant = (model.seed + prev.runs) % 3
        game = {
            phase: 1,
            round_no: 1,
            score: 0 - debt,
            lives: lives,
            streak: 0,
            tries: tries,
            hints: 0,
            cleared: Bool.False,
            owner: pid,
            base_ids: List.map(model.elements, |e| e.id),
            debt: debt,
            level: level,
            runs: runs,
            variant: variant,
        }
        ease_text = if eased { " Eased retry after the loss: +1 life, +1 try." } else { "" }
        debt_text = if debt > 0 { " Restart debt -${I64.to_str(debt)} charged to your score." } else { "" }
        { ..model, challenge: game, last_msg: "CHALLENGE START level ${U64.to_str(level)} round 1/${U64.to_str(ch_rounds)}: ${ch_target(1, variant)} Build it on the board, then check. ${U64.to_str(tries)} tries a round, ${U64.to_str(lives)} lives.${ease_text}${debt_text}" }
    }
}

## `challenge` with a subcommand: start, check, hint, next or quit.
ch_command : Model, U64, List(Str) -> Model
ch_command = |model, pid, ws| {
    sub = arg(ws, 1)
    if List.len(ws) > 2 {
        { ..model, last_msg: "ERROR: extra_args challenge takes at most one subcommand" }
    } else if sub == "" or sub == "start" or sub == "play" {
        ch_start(model, pid)
    } else if sub == "check" or sub == "answer" or sub == "guess" {
        ch_check(model, pid)
    } else if sub == "hint" {
        ch_hint(model, pid)
    } else if sub == "next" {
        ch_next(model, pid)
    } else if sub == "quit" {
        ch_quit(model, pid)
    } else {
        { ..model, last_msg: "ERROR: unknown_challenge_command use challenge start|check|hint|next|quit" }
    }
}

## An element placed since this round began.
ch_fresh : Model, Element -> Bool
ch_fresh = |model, el| !holds_str(model.challenge.base_ids, el.id)

## Any fresh element matching, so a second copy can satisfy a round even
## when the first copy does not.
ch_any : Model, (Element -> Bool) -> Bool
ch_any = |model, keep| List.any(model.elements, |e| ch_fresh(model, e) and keep(e))

ch_note_is : Element, Str, Str -> Bool
ch_note_is = |el, color, text| el.kind == "note" and el.color == color and el.text == text

ch_inside : Element, Element -> Bool
ch_inside = |frame, note|
    frame.id != "" and note.id != ""
    and note.x >= frame.x and note.x <= frame.x + frame.w
    and note.y >= frame.y and note.y <= frame.y + frame.h

## A fresh link between a fresh note of one kind and a fresh note of
## another, in either direction.
ch_pair_linked : Model, Str, Str, Str, Str -> Bool
ch_pair_linked = |model, color_a, text_a, color_b, text_b| {
    matches = |id, color, text| {
        el = find_el(board_of(model), id)
        ch_fresh(model, el) and ch_note_is(el, color, text)
    }
    List.any(model.elements, |e|
        ch_fresh(model, e) and e.kind == "link"
        and ((matches(e.src, color_a, text_a) and matches(e.dst, color_b, text_b))
            or (matches(e.src, color_b, text_b) and matches(e.dst, color_a, text_a))))
}

ch_need : List(Str), Bool, Str -> List(Str)
ch_need = |missing, ok, text| if ok { missing } else { List.append(missing, text) }

## What the current round is still missing, in plain words.
ch_missing : Model -> List(Str)
ch_missing = |model| {
    round_no = model.challenge.round_no
    sp = ch_spec(round_no, model.challenge.variant)
    if round_no == 1 {
        ch_need([], ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text)), "a new ${sp.a_color} note saying ${sp.a_text}")
    } else if round_no == 2 {
        m1 = ch_need([], ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text)), "a new ${sp.a_color} note ${sp.a_text}")
        m2 = ch_need(m1, ch_any(model, |e| ch_note_is(e, sp.b_color, sp.b_text)), "a new ${sp.b_color} note ${sp.b_text}")
        ch_need(m2, ch_pair_linked(model, sp.a_color, sp.a_text, sp.b_color, sp.b_text), "a link between ${sp.a_text} and ${sp.b_text}")
    } else if round_no == 3 {
        goals = ch_any(model, |e| e.kind == "frame" and e.text == sp.frame and e.w >= 20 and e.h >= 10)
        task = ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text))
        inside = List.any(model.elements, |f|
            ch_fresh(model, f) and f.kind == "frame" and f.text == sp.frame and f.w >= 20 and f.h >= 10
            and List.any(model.elements, |n| ch_fresh(model, n) and ch_note_is(n, sp.a_color, sp.a_text) and ch_inside(f, n)))
        m1 = ch_need([], goals, "a new frame ${sp.frame} at least 20x10")
        m2 = ch_need(m1, task, "a new ${sp.a_color} note ${sp.a_text}")
        ch_need(m2, inside, "the ${sp.a_text} note inside the ${sp.frame} frame")
    } else if round_no == 4 {
        m1 = ch_need([], ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text)), "a new ${sp.a_color} note ${sp.a_text}")
        m2 = ch_need(m1, ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and e.locked_by != 0), "the ${sp.a_text} note locked")
        ch_need(m2, ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and dots_on(model.votes, e.id) >= 1), "a dot on the ${sp.a_text} note")
    } else if round_no == 5 {
        at_pos = ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and e.x == sp.tx and e.y == sp.ty)
        moved = ch_any(model, |e|
            ch_note_is(e, sp.a_color, sp.a_text) and e.x == sp.tx and e.y == sp.ty
            and List.any(model.ops, |o| Str.starts_with(o.line, "move ${e.id} ")))
        m1 = ch_need([], ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text)), "a new ${sp.a_color} note ${sp.a_text}")
        m2 = ch_need(m1, at_pos, "the ${sp.a_text} note at ${I64.to_str(sp.tx)},${I64.to_str(sp.ty)}")
        ch_need(m2, moved, "a move operation that put it there")
    } else {
        finale = ch_any(model, |e| e.kind == "frame" and e.text == sp.frame and e.w >= 10 and e.h >= 5)
        inside = List.any(model.elements, |f|
            ch_fresh(model, f) and f.kind == "frame" and f.text == sp.frame and f.w >= 10 and f.h >= 5
            and List.any(model.elements, |n| ch_fresh(model, n) and ch_note_is(n, sp.a_color, sp.a_text) and ch_inside(f, n))
            and List.any(model.elements, |n| ch_fresh(model, n) and ch_note_is(n, sp.b_color, sp.b_text) and ch_inside(f, n)))
        m1 = ch_need([], finale, "a new frame ${sp.frame} at least 10x5")
        m2 = ch_need(m1, ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text)), "a new ${sp.a_color} note ${sp.a_text}")
        m3 = ch_need(m2, ch_any(model, |e| ch_note_is(e, sp.b_color, sp.b_text)), "a new ${sp.b_color} note ${sp.b_text}")
        m4 = ch_need(m3, inside, "${sp.a_text} and ${sp.b_text} inside the ${sp.frame} frame")
        m5 = ch_need(m4, ch_pair_linked(model, sp.a_color, sp.a_text, sp.b_color, sp.b_text), "a link between ${sp.a_text} and ${sp.b_text}")
        m6 = ch_need(m5, ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and dots_on(model.votes, e.id) >= 1), "a dot on ${sp.a_text}")
        ch_need(m6, ch_any(model, |e| ch_note_is(e, sp.b_color, sp.b_text) and e.locked_by != 0), "the ${sp.b_text} note locked")
    }
}

ch_check : Model, U64 -> Model
ch_check = |model, pid| {
    game = model.challenge
    owned = ch_owned_error(model, pid)
    if game.phase != 1 {
        { ..model, last_msg: ch_no_game(model) }
    } else if owned != "" {
        { ..model, last_msg: owned }
    } else if game.cleared {
        { ..model, last_msg: "ROUND ALREADY CLEAR: press next to continue." }
    } else {
        missing = ch_missing(model)
        if List.is_empty(missing) {
            base_points = 100 + (game.round_no - 1) * 50
            # Capped so an eased retry's extra try cannot farm bonus.
            tries_bonus = (if game.tries > 3 { 2 } else { game.tries - 1 }) * 20
            streak_bonus = game.streak * 25
            points = base_points + tries_bonus + streak_bonus
            score = game.score + points.to_i64_wrap()
            next_game = { ..game, score: score, streak: game.streak + 1, cleared: Bool.True }
            tail = if game.round_no >= ch_rounds { "Final round clear -- press next for your grade!" } else { "Press next for round ${U64.to_str(game.round_no + 1)}." }
            { ..model, challenge: next_game, last_msg: "ROUND ${U64.to_str(game.round_no)} CLEAR! +${U64.to_str(points)} points (base ${U64.to_str(base_points)} + tries bonus ${U64.to_str(tries_bonus)} + streak bonus ${U64.to_str(streak_bonus)}). Score ${I64.to_str(score)}, streak ${U64.to_str(next_game.streak)}, lives ${U64.to_str(game.lives)}. ${tail}" }
        } else if game.tries > 1 {
            tries_left = game.tries - 1
            danger = if tries_left == 1 { " DANGER: last try this round -- a miss costs a life!" } else { "" }
            { ..model, challenge: { ..game, tries: tries_left, streak: 0 }, last_msg: "NOT YET: missing ${Str.join_with(missing, "; ")}. Tries left ${U64.to_str(tries_left)}.${danger}" }
        } else if game.lives > 1 {
            lives_left = game.lives - 1
            tries_reset = ch_base_tries(game.level)
            danger = if lives_left == 1 { " DANGER: last life!" } else { "" }
            { ..model, challenge: { ..game, lives: lives_left, tries: tries_reset, streak: 0 }, last_msg: "OUT OF TRIES: life lost. Missing ${Str.join_with(missing, "; ")}. Lives left ${U64.to_str(lives_left)}, tries reset to ${U64.to_str(tries_reset)} -- fix the board and check again.${danger}" }
        } else {
            debt = if game.debt + ch_lose_debt > 10000 { 10000 } else { game.debt + ch_lose_debt }
            { ..model, challenge: { ..game, phase: 3, lives: 0, tries: 0, streak: 0, debt: debt }, last_msg: "*** CHALLENGE LOST *** Grade ${ch_grade(game.score)} -- out of lives on round ${U64.to_str(game.round_no)}. Final score ${I64.to_str(game.score)}. Restart debt ${I64.to_str(debt)} banked, but the retry is eased (+1 life, +1 try): play to retry." }
        }
    }
}

ch_hint : Model, U64 -> Model
ch_hint = |model, pid| {
    game = model.challenge
    owned = ch_owned_error(model, pid)
    if game.phase != 1 {
        { ..model, last_msg: ch_no_game(model) }
    } else if owned != "" {
        { ..model, last_msg: owned }
    } else if game.cleared {
        { ..model, last_msg: "ROUND ALREADY CLEAR: no hint needed, press next." }
    } else if game.hints >= ch_max_hints {
        { ..model, last_msg: "ERROR: no_hints_left ${U64.to_str(ch_max_hints)} hints a round is the limit" }
    } else {
        cost = ch_hint_cost(game.level)
        score = game.score - cost
        text = ch_hint_text(game.round_no, game.variant, game.hints)
        { ..model, challenge: { ..game, score: score, hints: game.hints + 1 }, last_msg: "HINT (-${I64.to_str(cost)} points, score ${I64.to_str(score)}): ${text}" }
    }
}

ch_next : Model, U64 -> Model
ch_next = |model, pid| {
    game = model.challenge
    owned = ch_owned_error(model, pid)
    if game.phase != 1 {
        { ..model, last_msg: ch_no_game(model) }
    } else if owned != "" {
        { ..model, last_msg: owned }
    } else if !game.cleared {
        { ..model, last_msg: "ERROR: round_not_clear build the target and check first" }
    } else if game.round_no >= ch_rounds {
        { ..model, challenge: { ..game, phase: 2, cleared: Bool.False, debt: 0 }, last_msg: "*** CHALLENGE WON *** Grade ${ch_grade(game.score)} -- final score ${I64.to_str(game.score)}, lives left ${U64.to_str(game.lives)}, streak ${U64.to_str(game.streak)}. Debt cleared; play to run level ${U64.to_str(game.level + 1)} (harder)." }
    } else {
        round_no = game.round_no + 1
        next_game = { ..game, round_no: round_no, tries: ch_base_tries(game.level), hints: 0, cleared: Bool.False, base_ids: List.map(model.elements, |e| e.id) }
        { ..model, challenge: next_game, last_msg: "ROUND ${U64.to_str(round_no)}/${U64.to_str(ch_rounds)}: ${ch_target(round_no, game.variant)} Score ${I64.to_str(game.score)}, lives ${U64.to_str(game.lives)}, streak ${U64.to_str(game.streak)}." }
    }
}

ch_quit : Model, U64 -> Model
ch_quit = |model, pid| {
    game = model.challenge
    owned = ch_owned_error(model, pid)
    if game.phase != 1 {
        { ..model, last_msg: ch_no_game(model) }
    } else if owned != "" {
        { ..model, last_msg: owned }
    } else {
        debt = if game.debt + ch_quit_debt > 10000 { 10000 } else { game.debt + ch_quit_debt }
        { ..model, challenge: { ..game, phase: 4, cleared: Bool.False, debt: debt }, last_msg: "CHALLENGE QUIT at round ${U64.to_str(game.round_no)}. Grade ${ch_grade(game.score)}, final score ${I64.to_str(game.score)}. Restart debt ${I64.to_str(debt)} banked against the next run -- play to start again." }
    }
}

ch_summary : Model -> Str
ch_summary = |model| {
    game = model.challenge
    "phase=${U64.to_str(game.phase)} round=${U64.to_str(game.round_no)}/${U64.to_str(ch_rounds)} score=${I64.to_str(game.score)} lives=${U64.to_str(game.lives)} streak=${U64.to_str(game.streak)} tries=${U64.to_str(game.tries)} owner=${who(game.owner)} level=${U64.to_str(game.level)} debt=${I64.to_str(game.debt)}"
}

## First fresh element matching, or blank.
ch_find : Model, (Element -> Bool) -> Element
ch_find = |model, keep| List.first(List.keep_if(model.elements, |e| ch_fresh(model, e) and keep(e))) ?? blank

clamp_coord : I64 -> I64
clamp_coord = |v| if v > coord_limit { coord_limit } else if v < 0 - coord_limit { 0 - coord_limit } else { v }

## The exact next building command for the current round, or "" when the
## target is fully built and only `check` remains. This is what makes a
## button-only win possible: each press builds one more piece, with the
## real ids of the pieces already placed.
ch_build_button : Model -> Str
ch_build_button = |model| {
    game = model.challenge
    sp = ch_spec(game.round_no, game.variant)
    a_el = ch_find(model, |e| ch_note_is(e, sp.a_color, sp.a_text))
    b_el = ch_find(model, |e| ch_note_is(e, sp.b_color, sp.b_text))
    if game.round_no == 1 {
        if a_el.id == "" { "note 0 0 ${sp.a_color} ${sp.a_text}" } else { "" }
    } else if game.round_no == 2 {
        if a_el.id == "" {
            "note 0 5 ${sp.a_color} ${sp.a_text}"
        } else if b_el.id == "" {
            "note 10 5 ${sp.b_color} ${sp.b_text}"
        } else if !ch_pair_linked(model, sp.a_color, sp.a_text, sp.b_color, sp.b_text) {
            "link ${a_el.id} ${b_el.id}"
        } else {
            ""
        }
    } else if game.round_no == 3 {
        frame_el = ch_find(model, |e| e.kind == "frame" and e.text == sp.frame and e.w >= 20 and e.h >= 10)
        inside = List.any(model.elements, |f|
            ch_fresh(model, f) and f.kind == "frame" and f.text == sp.frame and f.w >= 20 and f.h >= 10
            and List.any(model.elements, |n| ch_fresh(model, n) and ch_note_is(n, sp.a_color, sp.a_text) and ch_inside(f, n)))
        if frame_el.id == "" {
            "frame 20 0 30 15 ${sp.frame}"
        } else if a_el.id == "" {
            "note ${I64.to_str(clamp_coord(frame_el.x + 5))} ${I64.to_str(clamp_coord(frame_el.y + 5))} ${sp.a_color} ${sp.a_text}"
        } else if !inside {
            "move ${a_el.id} ${I64.to_str(clamp_coord(frame_el.x + 5))} ${I64.to_str(clamp_coord(frame_el.y + 5))}"
        } else {
            ""
        }
    } else if game.round_no == 4 {
        locked_el = ch_find(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and e.locked_by != 0)
        dotted_el = ch_find(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and dots_on(model.votes, e.id) >= 1)
        if a_el.id == "" {
            "note 0 20 ${sp.a_color} ${sp.a_text}"
        } else if locked_el.id == "" {
            "lock ${if dotted_el.id != "" { dotted_el.id } else { a_el.id }}"
        } else if dotted_el.id == "" {
            "vote ${locked_el.id}"
        } else {
            ""
        }
    } else if game.round_no == 5 {
        moved = ch_any(model, |e|
            ch_note_is(e, sp.a_color, sp.a_text) and e.x == sp.tx and e.y == sp.ty
            and List.any(model.ops, |o| Str.starts_with(o.line, "move ${e.id} ")))
        if a_el.id == "" {
            "note 0 30 ${sp.a_color} ${sp.a_text}"
        } else if !moved {
            "move ${a_el.id} ${I64.to_str(sp.tx)} ${I64.to_str(sp.ty)}"
        } else {
            ""
        }
    } else {
        frame_el = ch_find(model, |e| e.kind == "frame" and e.text == sp.frame and e.w >= 10 and e.h >= 5)
        inside = List.any(model.elements, |f|
            ch_fresh(model, f) and f.kind == "frame" and f.text == sp.frame and f.w >= 10 and f.h >= 5
            and List.any(model.elements, |n| ch_fresh(model, n) and ch_note_is(n, sp.a_color, sp.a_text) and ch_inside(f, n))
            and List.any(model.elements, |n| ch_fresh(model, n) and ch_note_is(n, sp.b_color, sp.b_text) and ch_inside(f, n)))
        if frame_el.id == "" {
            "frame 50 50 40 20 ${sp.frame}"
        } else if a_el.id == "" {
            "note ${I64.to_str(clamp_coord(frame_el.x + 5))} ${I64.to_str(clamp_coord(frame_el.y + 5))} ${sp.a_color} ${sp.a_text}"
        } else if b_el.id == "" {
            "note ${I64.to_str(clamp_coord(frame_el.x + 15))} ${I64.to_str(clamp_coord(frame_el.y + 5))} ${sp.b_color} ${sp.b_text}"
        } else if !inside {
            if !ch_inside(frame_el, a_el) {
                "move ${a_el.id} ${I64.to_str(clamp_coord(frame_el.x + 5))} ${I64.to_str(clamp_coord(frame_el.y + 5))}"
            } else {
                "move ${b_el.id} ${I64.to_str(clamp_coord(frame_el.x + 15))} ${I64.to_str(clamp_coord(frame_el.y + 5))}"
            }
        } else if !ch_pair_linked(model, sp.a_color, sp.a_text, sp.b_color, sp.b_text) {
            "link ${a_el.id} ${b_el.id}"
        } else if !ch_any(model, |e| ch_note_is(e, sp.a_color, sp.a_text) and dots_on(model.votes, e.id) >= 1) {
            "vote ${a_el.id}"
        } else if !ch_any(model, |e| ch_note_is(e, sp.b_color, sp.b_text) and e.locked_by != 0) {
            "lock ${b_el.id}"
        } else {
            ""
        }
    }
}

## The buttons for the current phase. Every label is a verbatim command
## the parser accepts, and only legal/useful actions are offered: the
## next build step, check, hint while hints remain, quit, help while
## playing; next once cleared; play/help otherwise. Pressing the first
## button repeatedly wins a clean run; pressing check repeatedly loses.
ch_buttons : Model -> List(Str)
ch_buttons = |model| {
    game = model.challenge
    if game.phase == 1 and game.cleared {
        ["next", "quit", "help"]
    } else if game.phase == 1 {
        build = ch_build_button(model)
        build_part = if build == "" { [] } else { [build] }
        hint_part = if game.hints < ch_max_hints { ["hint"] } else { [] }
        List.concat(List.concat(build_part, ["check"]), List.concat(hint_part, ["quit", "help"]))
    } else {
        ["play", "help"]
    }
}

ch_button_row : Model -> Str
ch_button_row = |model| "Buttons: ${Str.join_with(List.map(ch_buttons(model), |c| "[${c}]"), " ")}"

## The challenge as view lines, button row last, in every phase.
ch_lines : Model -> List(Str)
ch_lines = |model| {
    game = model.challenge
    if game.phase == 0 {
        [
            "GOAL: six copy-the-target rounds built with the board's own commands -- type play to start (3 tries a round, 3 lives).",
            "DANGER: a failed check spends a try, running out of tries costs a life, and quitting banks restart debt against the next run.",
            ch_button_row(model),
        ]
    } else if game.phase == 1 {
        prompt = if game.cleared { "Round clear -- press next." } else { "Build it with note/frame/link/move/lock/vote, then check. Hint costs ${I64.to_str(ch_hint_cost(game.level))} points, ${U64.to_str(if game.hints >= ch_max_hints { 0 } else { ch_max_hints - game.hints })} left this round." }
        danger = if game.lives == 1 {
            "DANGER: last life -- one more lost round ends the challenge!"
        } else if !game.cleared and game.tries == 1 {
            "DANGER: last try this round -- a miss costs a life!"
        } else {
            "DANGER: a failed check spends a try; running out costs a life. Quit banks ${I64.to_str(ch_quit_debt)} restart debt."
        }
        [
            "CHALLENGE level=${U64.to_str(game.level)} round ${U64.to_str(game.round_no)}/${U64.to_str(ch_rounds)} score=${I64.to_str(game.score)} lives=${U64.to_str(game.lives)} streak=${U64.to_str(game.streak)} tries=${U64.to_str(game.tries)} debt=${I64.to_str(game.debt)} owner=${who(game.owner)}",
            "GOAL: ${ch_target(game.round_no, game.variant)}",
            prompt,
            danger,
            ch_button_row(model),
        ]
    } else if game.phase == 2 {
        [
            "*** CHALLENGE WON *** grade ${ch_grade(game.score)} score=${I64.to_str(game.score)} lives left=${U64.to_str(game.lives)} streak=${U64.to_str(game.streak)} -- play to run level ${U64.to_str(game.level + 1)} (harder: fewer tries/lives, pricier hints).",
            ch_button_row(model),
        ]
    } else if game.phase == 3 {
        [
            "*** CHALLENGE LOST *** grade ${ch_grade(game.score)} out of lives on round ${U64.to_str(game.round_no)}, final score=${I64.to_str(game.score)}, restart debt=${I64.to_str(game.debt)} -- play for an eased retry (+1 life, +1 try, debt charged).",
            ch_button_row(model),
        ]
    } else {
        [
            "CHALLENGE QUIT grade ${ch_grade(game.score)} at round ${U64.to_str(game.round_no)}, final score=${I64.to_str(game.score)}, restart debt=${I64.to_str(game.debt)} -- play to start again (debt charged).",
            ch_button_row(model),
        ]
    }
}

## Challenge state as one snapshot string:
## phase|round|score|lives|streak|tries|hints|cleared|owner|base-id,...
## then |debt|level|runs|variant. The last four are additive: a legacy
## ten-field string still restores, with debt 0, level 1, variant 0.
ch_encode : Challenge -> Str
ch_encode = |game| {
    cleared_text = if game.cleared { "1" } else { "0" }
    Str.join_with([
        U64.to_str(game.phase),
        U64.to_str(game.round_no),
        I64.to_str(game.score),
        U64.to_str(game.lives),
        U64.to_str(game.streak),
        U64.to_str(game.tries),
        U64.to_str(game.hints),
        cleared_text,
        U64.to_str(game.owner),
        Str.join_with(game.base_ids, ","),
        I64.to_str(game.debt),
        U64.to_str(game.level),
        U64.to_str(game.runs),
        U64.to_str(game.variant),
    ], "|")
}

## Best score reachable after clearing rounds 1..n first-try with a full
## streak: base 100..350, +40 tries bonus, +25 per streak step.
ch_max_score : U64 -> I64
ch_max_score = |n|
    if n == 0 {
        0
    } else {
        ch_max_score(n - 1) + (100 + (n - 1) * 50 + 40 + (n - 1) * 25).to_i64_wrap()
    }

## A base id has the shape every element id has: <clock>.<author>.
ch_id_ok : Str -> Bool
ch_id_ok = |id| {
    parts = Str.split_on(id, ".")
    List.len(parts) == 2
    and RocText.digits_u64_or(arg(parts, 0), 12, 0) >= 1
    and RocText.digits_u64_or(arg(parts, 1), 12, 0) >= 1
    and List.len(Str.to_utf8(id)) <= 25
}

## A malformed or unreachable challenge restores as off; the board is
## unaffected either way. A legacy snapshot has no such field at all.
## Bounds are the reachable-state envelope: score cannot exceed a clean
## run to that round, streak cannot exceed rounds cleared, lives/tries
## must match the phase (lost is 0/0, playing is at least 1/1), cleared
## only while playing, base ids must look like element ids. Values a
## legacy run could legitimately hold past today's caps (hint spam)
## are clamped, not rejected.
ch_decode : Str -> Challenge
ch_decode = |text| {
    parts = Str.split_on(text, "|")
    if text == "" or (List.len(parts) != 10 and List.len(parts) != 14) {
        ch_off
    } else {
        phase = RocText.digits_u64_or(arg(parts, 0), 12, 0)
        round_no = RocText.digits_u64_or(arg(parts, 1), 12, 0)
        score = parse_int(arg(parts, 2))
        lives = RocText.digits_u64_or(arg(parts, 3), 12, 0)
        streak = RocText.digits_u64_or(arg(parts, 4), 12, 0)
        tries = RocText.digits_u64_or(arg(parts, 5), 12, 0)
        hints_raw = RocText.digits_u64_or(arg(parts, 6), 12, 0)
        cleared = arg(parts, 7) == "1"
        owner = RocText.digits_u64_or(arg(parts, 8), 12, 0)
        base_ids = List.keep_if(Str.split_on(arg(parts, 9), ","), |id| id != "")
        debt_parsed = if List.len(parts) == 14 { parse_int(arg(parts, 10)) } else { { ok: Bool.True, value: 0 } }
        debt = if debt_parsed.value < 0 { 0 } else if debt_parsed.value > 10000 { 10000 } else { debt_parsed.value }
        level_raw = if List.len(parts) == 14 { RocText.digits_u64_or(arg(parts, 11), 12, 0) } else { 1 }
        level = if level_raw < 1 { 1 } else if level_raw > 99 { 99 } else { level_raw }
        runs_raw = if List.len(parts) == 14 { RocText.digits_u64_or(arg(parts, 12), 12, 0) } else { 0 }
        runs = if runs_raw > 9999 { 9999 } else { runs_raw }
        variant_raw = if List.len(parts) == 14 { RocText.digits_u64_or(arg(parts, 13), 12, 0) } else { 0 }
        variant = variant_raw % 3
        rounds_cleared = if cleared or phase == 2 or phase == 4 { round_no } else if round_no > 0 { round_no - 1 } else { 0 }
        max_score = ch_max_score(rounds_cleared)
        # Worst reachable score: debt charged plus every hint bought
        # (2 a round at up to 25). Legacy hint spam clamps to this floor.
        min_score = 0 - debt - 300
        clamped_score = if score.value < min_score { min_score } else { score.value }
        phase_shape = if phase == 1 {
            lives >= 1 and lives <= 4 and tries >= 1 and tries <= 4
        } else if phase == 2 {
            round_no == ch_rounds and lives >= 1 and lives <= 4 and tries >= 1 and tries <= 4 and !cleared
        } else if phase == 3 {
            lives == 0 and tries == 0 and !cleared and streak == 0
        } else if phase == 4 {
            lives >= 1 and lives <= 4 and tries >= 1 and tries <= 4 and !cleared
        } else {
            Bool.False
        }
        sane = phase >= 1 and phase <= 4
            and round_no >= 1 and round_no <= ch_rounds
            and score.ok and score.value <= max_score
            and streak <= rounds_cleared
            and owner >= 1 and owner < max_id
            and List.len(base_ids) <= max_ops
            and List.all(base_ids, ch_id_ok)
            and debt_parsed.ok
            and phase_shape
        if sane {
            {
                phase: phase,
                round_no: round_no,
                score: clamped_score,
                lives: lives,
                streak: streak,
                tries: tries,
                hints: if hints_raw > ch_max_hints { ch_max_hints } else { hints_raw },
                cleared: cleared,
                owner: owner,
                base_ids: base_ids,
                debt: debt,
                level: level,
                runs: runs,
                variant: variant,
            }
        } else {
            ch_off
        }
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
            Ui.panel("Challenge", [Ui.list("unordered", List.map(ch_lines(model), Ui.item_text))]),
            Ui.status_bar_text("whiteboard", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Whiteboard", root, List.map(ch_buttons(model), |c| Ui.action(c, c, c))))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.me), |l| "  ${l}")
    game = List.map(ch_lines(model), |l| "  ${l}")
    Line.format_lines(List.append(List.concat(List.prepend(body, status_line(model)), game), model.last_msg))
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
records = |model| {
    entries = [
        { key: "app_id", value: RocJson.String("whiteboard") },
        { key: "clock", value: num(model.clock) },
        { key: "transclude_refs", value: RocJson.Array(List.map(whiteboard_transclude_refs(model), |s| RocJson.String(s))) },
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
    ]
    all = if model.challenge.phase == 0 {
        entries
    } else {
        List.append(entries, { key: "challenge", value: RocJson.String(ch_summary(model)) })
    }
    RocJson.encode_or(RocJson.Object(all), "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    entries = [
        { key: "v", value: RocJson.String("WHITEBOARD1") },
        { key: "ops", value: RocJson.Array(List.map(model.ops, |o| RocJson.String(op_text(o)))) },
        { key: "clock", value: num(model.clock) },
        { key: "me", value: num(model.me) },
        { key: "steps", value: num(model.steps) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    seeded = if model.seed == 0 {
        entries
    } else {
        List.append(entries, { key: "seed", value: num(model.seed) })
    }
    all = if model.challenge.phase == 0 {
        seeded
    } else {
        List.append(seeded, { key: "challenge", value: RocJson.String(ch_encode(model.challenge)) })
    }
    RocJson.encode_or(RocJson.Object(all), "{}")
}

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
            saved_seed = RocJson.get_u64_or(obj, "seed", 0)
            base = init(if saved_seed < max_id { saved_seed } else { 0 })
            decoded = ch_decode(RocJson.get_string_or(obj, "challenge", ""))
            restored = {
                ..base,
                ops: ops,
                clock: if saved_clock > top and saved_clock < max_id { saved_clock } else { top },
                elements: rebuilt.board.elements,
                votes: rebuilt.board.votes,
                me: if me >= 1 and me <= 99 { me } else { 1 },
                steps: RocJson.get_u64_or(obj, "steps", 0),
                last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY whiteboard")),
                challenge: decoded,
            }
            # A forged "cleared" flag does not survive restore: the round
            # must actually be built on the restored board.
            if decoded.phase == 1 and decoded.cleared and !List.is_empty(ch_missing(restored)) {
                { ..restored, challenge: { ..decoded, cleared: Bool.False } }
            } else {
                restored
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

## Press the first offered button until the run is won or fuel runs out:
## the build/check/next ordering makes this a button-only win.
press_first : Model, U64 -> Model
press_first = |model, fuel|
    if fuel == 0 or model.challenge.phase == 2 {
        model
    } else {
        press_first(update(model, 1, List.first(ch_buttons(model)) ?? "help"), fuel - 1)
    }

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

# Challenge: a clean run through all six rounds wins with grade S.
# Points per round are base 100..350, +40 for clearing on the first try,
# +25 per streak step: 140+215+290+365+440+515 = 1965.
expect {
    r1 = play(init(0), 1, ["play", "note 0 0 yellow sprint", "check"])
    won = play(r1, 1, [
        "next",
        "note 0 5 blue idea", "note 10 5 green plan", "link 2.1 3.1", "check", "next",
        "frame 20 0 30 15 Goals", "note 25 5 pink task", "check", "next",
        "note 0 20 orange urgent", "lock 7.1", "vote 7.1", "check", "next",
        "note 0 30 purple review", "move 10.1 30 40", "check", "next",
        "frame 50 50 40 20 Finale", "note 55 55 purple ship", "note 65 55 yellow done",
        "link 13.1 14.1", "vote 13.1", "lock 14.1", "check", "next",
    ])
    r1.challenge.cleared
    and r1.challenge.score == 140
    and won.challenge.phase == 2
    and won.challenge.score == 1965
    and won.challenge.lives == 3
    and Str.starts_with(won.last_msg, "*** CHALLENGE WON *** Grade S")
    and List.len(won.ops) == 17
}

# Challenge: nine failed checks burn three tries three times and lose,
# with a DANGER warning once one life is left.
expect {
    started = play(init(0), 1, ["challenge start", "guess", "check", "check"])
    danger = play(started, 1, ["check", "check", "check"])
    lost = play(danger, 1, ["check", "check", "check"])
    started.challenge.lives == 2
    and started.challenge.tries == 3
    and danger.challenge.lives == 1
    and List.any(ch_lines(danger), |l| Str.starts_with(l, "DANGER"))
    and lost.challenge.phase == 3
    and lost.challenge.lives == 0
    and Str.starts_with(lost.last_msg, "*** CHALLENGE LOST ***")
    and play(lost, 1, ["check"]).last_msg == "ERROR: challenge_over type play to run it again"
}

# Challenge: hints cost points, next refuses an uncleared round, quit
# abandons the run and leaves the board alone.
expect {
    m = play(init(0), 1, ["play", "next"])
    hinted = play(m, 1, ["hint", "hint"])
    quit = play(hinted, 1, ["quit"])
    m.last_msg == "ERROR: round_not_clear build the target and check first"
    and m.challenge.tries == 3
    and hinted.challenge.score == -30
    and hinted.challenge.hints == 2
    and Str.starts_with(hinted.last_msg, "HINT (-15 points, score -30)")
    and quit.challenge.phase == 4
    and Str.starts_with(quit.last_msg, "CHALLENGE QUIT at round 1")
    and List.is_empty(quit.ops)
    and play(quit, 1, ["quit"]).last_msg == "BYE whiteboard"
}

# Challenge: only elements placed since the round began count, the owner
# alone drives check/hint/next/quit, but anyone may build.
expect {
    m = play(init(0), 1, ["note 0 0 yellow sprint", "play", "answer"])
    helped = play(m, 2, ["note 5 5 yellow sprint"])
    m.challenge.tries == 2
    and !m.challenge.cleared
    and play(m, 2, ["check"]).last_msg == "ERROR: challenge_owned_by p1"
    and play(m, 2, ["hint"]).challenge.score == 0
    and play(helped, 1, ["answer"]).challenge.cleared
}

# Challenge: state round-trips through a snapshot mid-run; a legacy
# snapshot restores with the challenge off, and junk challenge data is
# dropped without touching the board.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "play", "hint"])
    back = restore(snapshot(m))
    legacy = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[\"1 1 note 0 0 yellow a\"],\"clock\":1,\"me\":1,\"steps\":1,\"last_msg\":\"NOTE 1.1 by p1\"}")
    junk = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[\"1 1 note 0 0 yellow a\"],\"challenge\":\"1|9|0|3|0|3|0|0|1|\"}")
    back.challenge == m.challenge
    and same_board(back, m)
    and play(back, 1, ["note 1 1 yellow sprint", "check"]).challenge.score == 125
    and legacy.challenge.phase == 0
    and snapshot(restore(snapshot(legacy))) == snapshot(legacy)
    and junk.challenge.phase == 0
    and List.len(junk.elements) == 1
}

# With no challenge running the tool behaves exactly as before, apart
# from the new commands answering for themselves.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a"])
    play(m, 1, ["hint"]).last_msg == "ERROR: no_challenge type play to start the challenge"
    and play(m, 1, ["next"]).last_msg == "ERROR: no_challenge type play to start the challenge"
    and play(m, 1, ["check"]).last_msg == "ERROR: no_challenge type play to start the challenge"
    and play(m, 1, ["quit"]).last_msg == "BYE whiteboard"
    and Str.starts_with(play(m, 1, ["paint 1.1"]).last_msg, "ERROR: unknown_command")
    and List.any(ch_lines(m), |l| l == "Buttons: [play] [help]")
    and m.challenge.phase == 0
}

# Buttons are verbatim commands, state-aware, and enough on their own:
# pressing the first button wins a clean run, pressing check loses one.
expect {
    started = play(init(0), 1, ["play"])
    cleared = play(started, 1, ["note 0 0 yellow sprint", "check"])
    won = press_first(started, 60)
    lost = play(started, 1, ["check", "check", "check", "check", "check", "check", "check", "check", "check"])
    ch_buttons(init(0)) == ["play", "help"]
    and ch_buttons(started) == ["note 0 0 yellow sprint", "check", "hint", "quit", "help"]
    and ch_buttons(cleared) == ["next", "quit", "help"]
    and List.any(ch_lines(started), |l| Str.starts_with(l, "GOAL:"))
    and List.any(ch_lines(started), |l| Str.starts_with(l, "DANGER:"))
    and won.challenge.phase == 2
    and won.challenge.score == 1965
    and ch_grade(won.challenge.score) == "S"
    and lost.challenge.phase == 3
    and ch_grade(lost.challenge.score) == "F"
    and ch_buttons(won) == ["play", "help"]
}

# Restart farming is closed: play mid-run refuses instead of resetting
# tries/hints/score, and quit debt is charged to the next run whoever
# starts it, with the target variant rotated so it cannot be memorised.
expect {
    m = play(init(0), 1, ["play", "hint", "check"])
    refused = play(m, 1, ["play"])
    quit = play(refused, 1, ["quit"])
    again = play(quit, 2, ["play"])
    Str.starts_with(refused.last_msg, "ERROR: already_playing")
    and refused.challenge.score == -15
    and refused.challenge.tries == 2
    and quit.challenge.debt == 50
    and again.challenge.score == -50
    and again.challenge.owner == 2
    and again.challenge.variant == 1
    and (List.first(ch_buttons(again)) ?? "") == "note 0 0 blue focus"
}

# Hints cap at two a round, and junk/extra-arg input is a loud error
# that changes nothing: no ops, no challenge change, not even a step.
expect {
    m = play(init(0), 1, ["note 0 0 yellow a", "play", "hint", "hint"])
    junk = play(m, 1, ["hint"])
    Str.starts_with(junk.last_msg, "ERROR: no_hints_left")
    and junk.challenge.score == -30
    and Str.starts_with(play(m, 1, ["check junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(play(m, 1, ["play junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(play(m, 1, ["challenge start junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(play(m, 1, ["quit junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(play(m, 1, ["delete 1.1 junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(play(m, 1, ["vote 1.1 junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(play(m, 1, ["cursor 1 1 junk"]).last_msg, "ERROR: extra_args")
    and Str.starts_with(stdio_update(m, "as 2 junk").last_msg, "ERROR: extra_args")
    and play(m, 1, ["check junk", "delete 1.1 junk", "hint junk"]).challenge == m.challenge
    and play(m, 1, ["check junk", "delete 1.1 junk"]).ops == m.ops
    and play(m, 1, ["check junk", "delete 1.1 junk"]).steps == m.steps
    and List.len(play(m, 1, ["delete 1.1 junk"]).elements) == 1
}

# Forged snapshots are bounded to reachable state: impossible score or
# streak, a lost run with lives left, and a cleared flag with nothing
# built all fail or are stripped, while legacy strings still restore
# (hint spam clamped, ten-field challenge accepted).
expect {
    forged_score = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"challenge\":\"1|6|9999|3|6|3|0|1|1|\"}")
    forged_streak = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"challenge\":\"1|2|0|3|9|3|0|0|1|\"}")
    forged_lost = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"challenge\":\"3|1|0|3|0|3|0|0|1|\"}")
    forged_cleared = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"challenge\":\"1|1|140|3|1|3|0|1|1|\"}")
    legacy = restore("{\"v\":\"WHITEBOARD1\",\"ops\":[],\"challenge\":\"1|1|-500|3|0|3|9|0|1|\"}")
    forged_score.challenge.phase == 0
    and forged_streak.challenge.phase == 0
    and forged_lost.challenge.phase == 0
    and forged_cleared.challenge.phase == 1
    and !forged_cleared.challenge.cleared
    and legacy.challenge.phase == 1
    and legacy.challenge.hints == 2
    and legacy.challenge.score == -300
    and legacy.challenge.level == 1
    and legacy.challenge.debt == 0
}

# Losing eases the retry but banks debt; winning escalates the level.
expect {
    lost = play(init(0), 1, ["play", "check", "check", "check", "check", "check", "check", "check", "check", "check"])
    retry = play(lost, 1, ["play"])
    won = press_first(play(init(0), 1, ["play"]), 60)
    harder = play(won, 1, ["play"])
    lost.challenge.debt == 75
    and retry.challenge.lives == 4
    and retry.challenge.tries == 4
    and retry.challenge.score == -75
    and harder.challenge.level == 2
    and harder.challenge.tries == 2
    and harder.challenge.lives == 3
    and harder.challenge.score == 0
    and play(harder, 1, ["hint"]).challenge.score == -20
}

# The seed picks the target variant, so a seeded run is not the
# memorised default set.
expect {
    seeded = play(init(1), 1, ["play"])
    cleared = play(seeded, 1, ["note 0 0 blue focus", "check"])
    seeded.challenge.variant == 1
    and (List.first(ch_buttons(seeded)) ?? "") == "note 0 0 blue focus"
    and cleared.challenge.cleared
    and cleared.challenge.score == 140
    and play(init(2), 1, ["play"]).challenge.variant == 2
    and restore(snapshot(seeded)).seed == 1
    and restore(snapshot(seeded)).challenge == seeded.challenge
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("whiteboard", "board", id)

expect {
    u = canonical_item_uri("b-1")
    u == "id.whiteboard/v1:board:b-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
        and stdio_update(init(0), "reset").last_msg == "OK reset"
        and stdio_update(init(0), "clear").last_msg == "OK reset"
}

whiteboard_transclude_refs : Model -> List(Str)
whiteboard_transclude_refs = |model|
    List.fold(model.elements, [], |acc, e| {
        match Transclude.parse_directives(e.text) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"transclude_refs\":")
