import lib.Key
import lib.RocGrid
import lib.RocJson
import lib.Screen

# Territory: 8-player territory capture on a 16x8 grid (marks A..H).
#
# Players join via the `players` subscription (up to 8 seats; 9th+ spectate).
# First claim may go anywhere empty; subsequent claims must be 4-adjacent to
# existing territory. Leaving preserves owned cells; rejoining with the same
# name reclaims the seat. Supports both JSON `{"kind":"Claim","x":..,"y":..}`
# commands and interactive cursor keys (`hjkl`/arrows + Enter/Space).

grid_w : U64
grid_w = 16

grid_h : U64
grid_h = 8

max_seats : U64
max_seats = 8

empty : U8
empty = 46 # '.'

Seat : {
    mark : U8,
    pid : U64,
    name : Str,
    x : U64,
    y : U64,
    online : Bool,
}

Model : {
    grid : RocGrid,
    seats : List(Seat),
    outcome : Str,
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
}

init : U64 -> Model
init = |_seed| {
    grid: RocGrid.new(grid_w, grid_h, empty),
    seats: [],
    outcome: "",
}

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        presence(model, ev)
    } else {
        match RocJson.decode(ev) {
            Ok(cmd) => apply_json_cmd(model, pid, cmd)
            Err(_) => List.fold(Key.parse(ev), model, |m, key| act_key(m, pid, key))
        }
    }

apply_json_cmd : Model, U64, RocJson -> Model
apply_json_cmd = |model, pid, cmd| {
    kind = string_field(cmd, "kind")
    if kind == "Claim" {
        match read_coords(cmd) {
            Err(_) => { ..model, outcome: "refused-oob" }
            Ok(pt) => {
                seated = ensure_seat(model, pid)
                match find_seat(seated.seats, |s| s.pid == pid and s.online) {
                    Err(_) => { ..seated, outcome: "refused-spectator" }
                    Ok(seat) => claim_at(seated, seat, pt.x, pt.y)
                }
            }
        }
    } else if kind == "Reset" {
        init(0)
    } else {
        { ..model, outcome: "refused" }
    }
}

read_coords : RocJson -> Try({ x : U64, y : U64 }, {})
read_coords = |cmd|
    match opt_i64_field(cmd, "x") {
        Err(_) => Err({})
        Ok(xi) =>
            match opt_i64_field(cmd, "y") {
                Err(_) => Err({})
                Ok(yi) =>
                    if xi >= 0 and xi < 16 and yi >= 0 and yi < 8 {
                        Ok({ x: xi.to_u64_wrap(), y: yi.to_u64_wrap() })
                    } else {
                        Err({})
                    }
            }
    }

# --- presence --------------------------------------------------------------

presence : Model, Str -> Model
presence = |model, ev|
    match RocJson.decode(ev) {
        Err(_) => model
        Ok(event) => {
            cap = string_field(event, "cap")
            if cap != "" and cap != "players" {
                model
            } else {
                event_name = string_field(event, "event")
                part = field(event, "participant")
                pid = num_field(part, "id", 0)
                name = sanitize(string_field(part, "name"))
                if event_name == "joined" {
                    join(model, pid, name)
                } else if event_name == "left" {
                    leave(model, pid)
                } else {
                    model
                }
            }
        }
    }

join : Model, U64, Str -> Model
join = |model, pid, name|
    if pid == 0 {
        model
    } else {
        shown = if name == "" { "p${pid.to_str()}" } else { name }
        match find_seat(model.seats, |seat| seat.pid == pid) {
            Ok(seat) => set_seat(model, { ..seat, name: shown, online: Bool.True })
            Err(_) =>
                match find_seat(model.seats, |seat| !seat.online and seat.name == shown) {
                    Ok(seat) => set_seat(model, { ..seat, pid: pid, online: Bool.True })
                    Err(_) => add_seat(model, pid, shown)
                }
        }
    }

leave : Model, U64 -> Model
leave = |model, pid|
    if pid == 0 {
        model
    } else {
        match find_seat(model.seats, |seat| seat.pid == pid) {
            Ok(seat) => set_seat(model, { ..seat, pid: 0, online: Bool.False })
            Err(_) => model
        }
    }

add_seat : Model, U64, Str -> Model
add_seat = |model, pid, name|
    if List.len(model.seats) < max_seats {
        seat = { mark: mark_for(List.len(model.seats)), pid: pid, name: name, x: 0, y: 0, online: Bool.True }
        { ..model, seats: List.append(model.seats, seat) }
    } else {
        model
    }

ensure_seat : Model, U64 -> Model
ensure_seat = |model, pid|
    match find_seat(model.seats, |seat| seat.pid == pid) {
        Ok(_) => model
        Err(_) => add_seat(model, pid, "p${pid.to_str()}")
    }

# --- play ------------------------------------------------------------------

act_key : Model, U64, Key -> Model
act_key = |model, pid, key| {
    seated = ensure_seat(model, pid)
    match find_seat(seated.seats, |seat| seat.pid == pid and seat.online) {
        Ok(seat) => step_key(seated, seat, key)
        Err(_) => seated
    }
}

step_key : Model, Seat, Key -> Model
step_key = |model, seat, key|
    match key {
        Left | Char("h") => if seat.x > 0 { go(model, seat, seat.x - 1, seat.y) } else { model }
        Right | Char("l") => go(model, seat, seat.x + 1, seat.y)
        Up | Char("k") => if seat.y > 0 { go(model, seat, seat.x, seat.y - 1) } else { model }
        Down | Char("j") => go(model, seat, seat.x, seat.y + 1)
        Enter | Char(" ") => claim_at(model, seat, seat.x, seat.y)
        _ => model
    }

go : Model, Seat, U64, U64 -> Model
go = |model, seat, x, y|
    if x < grid_w and y < grid_h {
        { ..model, seats: set_seat_list(model.seats, { ..seat, x: x, y: y }) }
    } else {
        model
    }

claim_at : Model, Seat, U64, U64 -> Model
claim_at = |model, seat, x, y|
    if x >= grid_w or y >= grid_h {
        { ..model, outcome: "refused-oob" }
    } else if RocGrid.get(model.grid, x, y, empty) != empty {
        { ..model, outcome: "refused-occupied" }
    } else if RocGrid.count(model.grid, seat.mark) > 0 and !touches_at(model.grid, seat.mark, x, y) {
        { ..model, outcome: "refused-nonadjacent" }
    } else {
        {
            grid: RocGrid.set(model.grid, x, y, seat.mark),
            seats: set_seat_list(model.seats, { ..seat, x: x, y: y }),
            outcome: "claimed",
        }
    }

touches_at : RocGrid, U8, U64, U64 -> Bool
touches_at = |grid, mark, x, y|
    List.fold(RocGrid.neighbors4(grid, x, y), Bool.False, |found, cell|
        found or RocGrid.get(grid, cell.x, cell.y, empty) == mark)

# --- view ------------------------------------------------------------------

view : Model -> Str
view = |model| {
    plain = { fg: 0, bg: 0, bold: Bool.False }
    edge = [{ text: Screen.box_edge(18, "territory"), style: plain }]
    bottom = [{ text: Screen.box_edge(18, ""), style: plain }]
    grid_rows = List.map(row_indices, |y| grid_row(model, y))
    free = RocGrid.count(model.grid, empty)
    status = [{ text: "free=${free.to_str()} [hjkl/space]", style: plain }]
    scores = List.map(model.seats, |seat| [{ text: seat_line(model, seat), style: mark_style(seat.mark) }])
    rows = List.concat(List.concat([edge], grid_rows), List.concat([bottom, status], scores))
    Screen.render_rows_json(24, 19, rows)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

grid_row : Model, U64 -> List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })
grid_row = |model, y| {
    plain = { fg: 0, bg: 0, bold: Bool.False }
    bytes = List.map(column_indices, |x| cell_byte(model, x, y))
    List.concat([{ text: "|", style: plain }], List.append(style_runs(bytes), { text: "|", style: plain }))
}

style_runs : List(U8) -> List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })
style_runs = |bytes| {
    start = { runs: [], run: [], style: { fg: 0, bg: 0, bold: Bool.False } }
    done = List.fold(bytes, start, |acc, b| {
        style = style_for_cell(b)
        if List.is_empty(acc.run) or same_style(style, acc.style) {
            { runs: acc.runs, run: List.append(acc.run, b), style: style }
        } else {
            { runs: List.append(acc.runs, { text: bytes_to_str(acc.run), style: acc.style }), run: [b], style: style }
        }
    })
    if List.is_empty(done.run) { done.runs } else { List.append(done.runs, { text: bytes_to_str(done.run), style: done.style }) }
}

same_style : { fg : U8, bg : U8, bold : Bool }, { fg : U8, bg : U8, bold : Bool } -> Bool
same_style = |a, b| a.fg == b.fg and a.bg == b.bg and a.bold == b.bold

cursor_at : List(Seat), U64, U64 -> U8
cursor_at = |seats, x, y|
    List.fold(seats, 0, |found, seat|
        if found == 0 and seat.online and seat.x == x and seat.y == y { seat.mark + 32 } else { found })

cell_byte : Model, U64, U64 -> U8
cell_byte = |model, x, y| {
    cursor = cursor_at(model.seats, x, y)
    if cursor == 0 { RocGrid.get(model.grid, x, y, empty) } else { cursor }
}

seat_line : Model, Seat -> Str
seat_line = |model, seat| {
    status = if seat.online { "on" } else { "away" }
    short_name = Screen.fit(seat.name, 10).text
    "${bytes_to_str([seat.mark])} ${short_name} ${RocGrid.count(model.grid, seat.mark).to_str()} ${status}"
}

# --- records, wants, snapshot ----------------------------------------------

leader_info : Model -> { name : Str, cells : U64 }
leader_info = |model|
    List.fold(model.seats, { name: "none", cells: 0 }, |acc, s| {
        c = RocGrid.count(model.grid, s.mark)
        if c > acc.cells { { name: s.name, cells: c } } else { acc }
    })

records : Model -> Str
records = |model| {
    grid_str = bytes_to_str(RocGrid.bytes(model.grid))
    seats_json = List.map(model.seats, |s| seat_record_json(model, s))
    players_json = List.map(model.seats, |s| RocJson.String(s.name))
    leader = leader_info(model)
    free = RocGrid.count(model.grid, empty)
    res_outcome = if free == 0 { leader.name } else { "in_progress" }
    encode_or_crash(
        RocJson.Object([
            { key: "width", value: RocJson.Number(grid_w.to_str()) },
            { key: "height", value: RocJson.Number(grid_h.to_str()) },
            { key: "grid", value: RocJson.String(grid_str) },
            { key: "cells", value: RocJson.String(grid_str) },
            { key: "outcome", value: RocJson.String(model.outcome) },
            { key: "seats", value: RocJson.Array(seats_json) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("territory") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array(players_json) },
                    { key: "score", value: RocJson.Number(leader.cells.to_str()) },
                    { key: "outcome", value: RocJson.String(res_outcome) },
                    { key: "summary", value: RocJson.String("Territory: ${List.len(model.seats).to_str()} seats, ${free.to_str()} free cells") },
                ]),
            },
        ]),
    )
}

seat_record_json : Model, Seat -> RocJson
seat_record_json = |model, seat| RocJson.Object([
    { key: "mark", value: RocJson.String(bytes_to_str([seat.mark])) },
    { key: "name", value: RocJson.String(seat.name) },
    { key: "cells", value: RocJson.Number(RocGrid.count(model.grid, seat.mark).to_str()) },
    { key: "online", value: RocJson.Bool(seat.online) },
    { key: "x", value: RocJson.Number(seat.x.to_str()) },
    { key: "y", value: RocJson.Number(seat.y.to_str()) },
])

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "grid", value: RocJson.String(bytes_to_str(RocGrid.bytes(model.grid))) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "seats", value: RocJson.Array(List.map(model.seats, seat_snap_json)) },
    ]),
)

seat_snap_json : Seat -> RocJson
seat_snap_json = |seat| RocJson.Object([
    { key: "mark", value: RocJson.Number(seat.mark.to_str()) },
    { key: "pid", value: RocJson.Number(seat.pid.to_str()) },
    { key: "name", value: RocJson.String(seat.name) },
    { key: "x", value: RocJson.Number(seat.x.to_str()) },
    { key: "y", value: RocJson.Number(seat.y.to_str()) },
    { key: "online", value: RocJson.Bool(seat.online) },
])

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if num_field(doc, "v", 0) != 1 {
                init(0)
            } else {
                raw_grid = string_field(doc, "grid")
                grid_bytes = Str.to_utf8(raw_grid)
                board =
                    if List.len(grid_bytes) == grid_w * grid_h {
                        RocGrid.from_cells(grid_w, grid_h, grid_bytes, empty)
                    } else {
                        RocGrid.new(grid_w, grid_h, empty)
                    }
                seats = List.fold(array_field(doc, "seats"), [], |acc, item|
                    if List.len(acc) < max_seats {
                        idx = List.len(acc)
                        List.append(acc, {
                            mark: mark_for(idx),
                            pid: num_field(item, "pid", 0),
                            name: sanitize(string_field(item, "name")),
                            x: clamp(num_field(item, "x", 0), 0, grid_w - 1),
                            y: clamp(num_field(item, "y", 0), 0, grid_h - 1),
                            online: bool_field(item, "online", Bool.False),
                        })
                    } else {
                        acc
                    })
                {
                    grid: board,
                    seats: seats,
                    outcome: string_field(doc, "outcome"),
                }
            }
    }

# --- helpers ---------------------------------------------------------------

find_seat = |seats, pred| List.first(List.keep_if(seats, pred))

row_indices : List(U64)
row_indices = [0, 1, 2, 3, 4, 5, 6, 7]

column_indices : List(U64)
column_indices = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]

set_seat : Model, Seat -> Model
set_seat = |model, seat| { ..model, seats: set_seat_list(model.seats, seat) }

set_seat_list : List(Seat), Seat -> List(Seat)
set_seat_list = |seats, seat| List.map(seats, |other| if other.mark == seat.mark { seat } else { other })

mark_for : U64 -> U8
mark_for = |n|
    if n < 8 { 65 + n.to_u8_wrap() } else { 63 }

mark_style : U8 -> { fg : U8, bg : U8, bold : Bool }
mark_style = |mark|
    match mark {
        65 => { fg: 10, bg: 0, bold: Bool.True }
        66 => { fg: 12, bg: 0, bold: Bool.True }
        67 => { fg: 11, bg: 0, bold: Bool.True }
        68 => { fg: 13, bg: 0, bold: Bool.True }
        69 => { fg: 14, bg: 0, bold: Bool.True }
        70 => { fg: 9, bg: 0, bold: Bool.True }
        71 => { fg: 15, bg: 0, bold: Bool.True }
        72 => { fg: 8, bg: 0, bold: Bool.True }
        _ => { fg: 0, bg: 0, bold: Bool.False }
    }

cursor_style : U8 -> { fg : U8, bg : U8, bold : Bool }
cursor_style = |cursor_mark|
    match cursor_mark {
        97 => { fg: 0, bg: 10, bold: Bool.True }
        98 => { fg: 0, bg: 12, bold: Bool.True }
        99 => { fg: 0, bg: 11, bold: Bool.True }
        100 => { fg: 0, bg: 13, bold: Bool.True }
        101 => { fg: 0, bg: 14, bold: Bool.True }
        102 => { fg: 0, bg: 9, bold: Bool.True }
        103 => { fg: 0, bg: 15, bold: Bool.True }
        104 => { fg: 15, bg: 8, bold: Bool.True }
        _ => { fg: 0, bg: 7, bold: Bool.True }
    }

style_for_cell : U8 -> { fg : U8, bg : U8, bold : Bool }
style_for_cell = |b|
    if b >= 97 and b <= 104 {
        cursor_style(b)
    } else if b >= 65 and b <= 72 {
        mark_style(b)
    } else {
        { fg: 8, bg: 0, bold: Bool.False }
    }

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes|
    match Str.from_utf8(bytes) {
        Ok(text) => text
        Err(_) => ""
    }

sanitize : Str -> Str
sanitize = |name| {
    filtered = List.keep_if(Str.to_utf8(name), |b| b >= 32 and b != 127)
    match Str.from_utf8(filtered) {
        Ok(text) => Screen.fit(text, 64).text
        Err(_) => ""
    }
}

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "territory attempted to encode an invalid JSON value"
    }

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

array_field = |value, key|
    match RocJson.as_array(field(value, key)) {
        Ok(items) => items
        Err(_) => []
    }

bool_field : RocJson, Str, Bool -> Bool
bool_field = |value, key, fallback|
    match RocJson.as_bool(field(value, key)) {
        Ok(b) => b
        Err(_) => fallback
    }

num_field : RocJson, Str, U64 -> U64
num_field = |value, key, fallback|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(text) =>
                    match U64.from_str(text) {
                        Ok(n) => n
                        Err(_) => fallback
                    }

                Err(_) => fallback
            }

        Err(_) => fallback
    }

opt_i64_field : RocJson, Str -> Try(I64, {})
opt_i64_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(text) =>
                    match I64.from_str(text) {
                        Ok(n) => Ok(n)
                        Err(_) => Err({})
                    }

                Err(_) => Err({})
            }

        Err(_) => Err({})
    }

# --- tests -----------------------------------------------------------------

join_ev : U64, Str -> Str
join_ev = |pid, name| "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"${name}\"}}"

leave_ev : U64 -> Str
leave_ev = |pid| "{\"cap\":\"players\",\"event\":\"left\",\"participant\":{\"id\":${pid.to_str()}}}"

t1 = update(init(1), 0, join_ev(1, "Alice"))
t2 = update(t1, 1, "{\"kind\":\"Claim\",\"x\":3,\"y\":2}")
t3 = update(t2, 1, "{\"kind\":\"Claim\",\"x\":4,\"y\":2}")
t_nonadj = update(t2, 1, "{\"kind\":\"Claim\",\"x\":10,\"y\":5}")

expect t2.outcome == "claimed" and t3.outcome == "claimed"
expect RocGrid.count(t3.grid, 65) == 2
expect t_nonadj.outcome == "refused-nonadjacent" and RocGrid.count(t_nonadj.grid, 65) == 1
expect snapshot(restore(snapshot(t3))) == snapshot(t3)
expect snapshot(restore("<<<bad>>>")) == snapshot(init(0))

# Seat leave and reclaim by same name preserves cells
t_left = update(t2, 0, leave_ev(1))
t_rejoin = update(t_left, 0, join_ev(42, "Alice"))
expect (List.first(t_left.seats) ?? { mark: 0, pid: 0, name: "", x: 0, y: 0, online: Bool.True }).online == Bool.False
expect (List.first(t_rejoin.seats) ?? { mark: 0, pid: 0, name: "", x: 0, y: 0, online: Bool.False }).online == Bool.True
expect RocGrid.count(t_rejoin.grid, 65) == 1
