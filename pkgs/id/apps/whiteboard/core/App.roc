import lib.Ui
import lib.Line
import lib.RocJson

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
help_text = "COMMANDS: note <x> <y> <color> <text> | frame <x> <y> <w> <h> <title> | link <from> <to> [label] | move <id> <x> <y> | edit <id> <text> | color <id> <color> | delete <id> | lock <id> | unlock <id> | vote <id> | cursor <x> <y> | ingest <clock> <author> <operation> | as <n> (stdio) | quit. Colors: yellow blue green pink orange purple gray."

stdio_update : Model, Str -> Model
stdio_update = |model, raw| {
    cmd = Line.parse_line(raw)
    if cmd.command == "as" {
        n = parse_u64_or(arg(words(cmd.raw), 1), 0)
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
    clock = parse_u64_or(arg(ws, 1), 0)
    pid = parse_u64_or(arg(ws, 2), 0)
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
            Ui.status_bar_text("whiteboard", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Whiteboard", root, [
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.me), |l| "  ${l}")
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
records = |model| encode_json_safe(RocJson.Object([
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
]))

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("WHITEBOARD1") },
    { key: "ops", value: RocJson.Array(List.map(model.ops, |o| RocJson.String(op_text(o)))) },
    { key: "clock", value: num(model.clock) },
    { key: "me", value: num(model.me) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## Parse one logged operation, `<clock> <author> <operation>`.
parse_op : Str -> { ok : Bool, op : Op }
parse_op = |text| {
    ws = words(Line.format_line(text))
    clock = parse_u64_or(arg(ws, 0), 0)
    pid = parse_u64_or(arg(ws, 1), 0)
    line = rest_text(ws, 2)
    { ok: op_ok(clock, pid, line), op: { clock: clock, pid: pid, line: line } }
}

## A restore replays the operation log, so the board is always one that the
## operations make; malformed and repeated entries are dropped.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "WHITEBOARD1" {
            init(0)
        } else {
            parsed = List.map(json_array(obj, "ops"), |v| parse_op(json_as_str(v)))
            ops = List.fold(parsed, [], |acc, p| {
                if !p.ok or List.len(acc) >= max_ops or List.any(acc, |o| o.clock == p.op.clock and o.pid == p.op.pid) {
                    acc
                } else {
                    insert_op(acc, p.op)
                }
            })
            rebuilt = replay(ops)
            top = List.fold(ops, 0, |acc, o| if o.clock > acc { o.clock } else { acc })
            saved_clock = json_u64_or(obj, "clock", 0)
            me = json_u64_or(obj, "me", 1)
            base = init(0)
            {
                ..base,
                ops: ops,
                clock: if saved_clock > top and saved_clock < max_id { saved_clock } else { top },
                elements: rebuilt.board.elements,
                votes: rebuilt.board.votes,
                me: if me >= 1 and me <= 99 { me } else { 1 },
                steps: json_u64_or(obj, "steps", 0),
                last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY whiteboard")),
            }
        }
}

# --- Helpers -------------------------------------------------------------------

shout : Str -> Str
shout = |word| bytes_to_str(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

holds_str : List(Str), Str -> Bool
holds_str = |list, x| List.any(list, |y| y == x)

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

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

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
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

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_as_str : RocJson -> Str
json_as_str = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => ""
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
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
