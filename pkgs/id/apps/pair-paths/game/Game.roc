import lib.RocJson

## Pair Paths: join each pair of same-letter endpoints with a path of
## orthogonal steps so that the paths never cross and together fill every
## cell of the grid exactly once (Numberlink rules).
##
## Cells are row-major indices; text commands use 1-based `row,col`
## coordinates. A deal is grown from the seed alone: a Hamiltonian path
## through the grid is shuffled by backbite moves and cut into segments of
## three or more cells, and each segment's two ends become a pair. So every
## deal has at least one full solution. Grids run from 5x5 to 8x8.
##
## A path always starts at one of its pair's endpoints. Drawing a path over
## another colour's path cuts that path back to just before the crossing.
## The game is won when every pair is connected and every cell is covered.
##
## Every move is a pure transition. An illegal move (a bad colour or cell,
## a step that is not orthogonal, a path through another pair's endpoint, a
## repeated cell, a move that changes nothing, or any move after the win)
## returns the state unchanged.

Model : {
    seed : U64,
    size_pref : U64,
    size : U64,
    pairs : U64,
    ends : List(U64),
    routes : List(List(U64)),
    paths : List(List(U64)),
    active : U64,
    history : List(Str),
    won : Bool,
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

letters : List(U8)
letters = Str.to_utf8("ABCDEFGHIJKL")

max_pairs : U64
max_pairs = 12

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(seed, 0)

## Deal a grid of the requested size (0 = 5 to 8, picked by the seed).
deal : U64, U64 -> Model
deal = |seed, pref| {
    n = if pref >= 5 and pref <= 8 { pref } else { 5 + seed % 4 }
    start = xorshift(U64.bitwise_xor(xorshift(U64.bitwise_xor(seed, 11400714819323198485)), n))
    shuffled = List.fold(range(0, 12 * n * n), { path: snake(n), rng: start }, |acc, _| {
        next = xorshift(acc.rng)
        { path: backbite(n, acc.path, next), rng: next }
    })
    routes = cut(n, shuffled.path, xorshift(shuffled.rng))
    ends = List.fold(List.map_with_index(routes, |r, i| { r, color: i + 1 }), List.repeat(0, n * n), |grid, e| {
        a = set_at(grid, List.first(e.r) ?? 0, e.color)
        set_at(a, List.last(e.r) ?? 0, e.color)
    })
    {
        seed,
        size_pref: pref,
        size: n,
        pairs: List.len(routes),
        ends,
        routes,
        paths: List.repeat([], List.len(routes)),
        active: 0,
        history: [],
        won: Bool.False,
    }
}

## The boustrophedon path: left to right on even rows, right to left on odd.
snake : U64 -> List(U64)
snake = |n| List.fold(range(0, n), [], |acc, r| List.concat(acc, List.map(range(0, n), |c| if r % 2 == 0 { r * n + c } else { r * n + n - 1 - c })))

## One backbite move: join an end of the path to one of its other
## neighbours and reverse the loop that makes, so the path stays
## Hamiltonian.
backbite : U64, List(U64), U64 -> List(U64)
backbite = |n, path, rnd| {
    p = if rnd % 2 == 1 { reverse(path) } else { path }
    head = List.first(p) ?? 0
    second = List.get(p, 1) ?? 0
    options = List.keep_if(neighbors(n, head), |x| x != second)
    count = List.len(options)
    if count == 0 {
        path
    } else {
        x = List.get(options, (rnd / 2) % count) ?? 0
        j = index_in(p, x)
        List.concat(reverse(List.take_first(p, j)), List.drop_first(p, j))
    }
}

## Cut the path into segments of three or more cells, at most twelve.
cut : U64, List(U64), U64 -> List(List(U64))
cut = |n, path, seed| {
    done = List.fold(range(0, n * n), { rest: path, segs: [], rng: seed }, |acc, _| {
        left = List.len(acc.rest)
        if left == 0 {
            acc
        } else {
            next = xorshift(acc.rng)
            want = 3 + next % (2 * n - 3)
            take = if left < 6 or List.len(acc.segs) + 1 >= max_pairs { left } else if left - want < 3 { left - 3 } else { want }
            { rest: List.drop_first(acc.rest, take), segs: List.append(acc.segs, List.take_first(acc.rest, take)), rng: next }
        }
    })
    done.segs
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

## ---- grid helpers ----------------------------------------------------------

neighbors : U64, U64 -> List(U64)
neighbors = |n, i| {
    r = i / n
    c = i % n
    up = if r > 0 { [i - n] } else { [] }
    down = if r + 1 < n { [i + n] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c + 1 < n { [i + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(left, right))
}

adjacent : U64, U64, U64 -> Bool
adjacent = |n, a, b| List.contains(neighbors(n, a), b)

value_at : List(U64), U64 -> U64
value_at = |grid, i| List.get(grid, i) ?? 0

path_of : Model, U64 -> List(U64)
path_of = |model, color| if color == 0 { [] } else { List.get(model.paths, color - 1) ?? [] }

## The two endpoints of a colour.
ends_of : Model, U64 -> List(U64)
ends_of = |model, color| List.keep_if(range(0, model.size * model.size), |i| value_at(model.ends, i) == color)

## The colour whose path covers each cell, 0 for none.
owners : Model -> List(U64)
owners = |model| List.fold(range(1, model.pairs + 1), List.repeat(0, model.size * model.size), |grid, color| List.fold(path_of(model, color), grid, |g, i| set_at(g, i, color)))

## A path joins its pair when it runs from one endpoint to the other.
connected : Model, U64 -> Bool
connected = |model, color| {
    path = path_of(model, color)
    first = List.first(path) ?? 0
    last = List.last(path) ?? 0
    List.len(path) >= 2 and value_at(model.ends, first) == color and value_at(model.ends, last) == color and first != last
}

connected_count : Model -> U64
connected_count = |model| List.len(List.keep_if(range(1, model.pairs + 1), |c| connected(model, c)))

filled : Model -> U64
filled = |model| List.len(List.keep_if(owners(model), |v| v > 0))

solved : Model -> Bool
solved = |model| connected_count(model) == model.pairs and filled(model) == model.size * model.size

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = lower(List.get(args, 0) ?? "")
    if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed, model.size_pref) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "0")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, Str.join_with(List.map(args, lower), " "))
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) => match U64.from_str(size_text) {
        Ok(pref) => if pref == 0 or (pref >= 5 and pref <= 8) { deal(seed, pref) } else { model }
        Err(_) => model
    }
    Err(_) => model
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won {
        model
    } else {
        match next_state(model, move) {
            Ok(next) => {
                if next.paths == model.paths {
                    model
                } else {
                    recorded = { ..next, history: List.append(model.history, move) }
                    { ..recorded, won: solved(recorded) }
                }
            }
            Err(_) => model
        }
    }
}

## `draw <colour> <row,col> ...` replaces a colour's path; `clear <colour>`
## removes it.
next_state : Model, Str -> Try(Model, [Illegal])
next_state = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    color = color_arg(List.get(args, 1) ?? "", model.pairs)
    if color == 0 {
        Err(Illegal)
    } else if command == "clear" and List.len(args) == 2 {
        Ok({ ..model, paths: set_path(model.paths, color, []), active: 0 })
    } else if command == "draw" and List.len(args) >= 3 {
        cells = List.map(List.drop_first(args, 2), |text| cell_arg(text, model.size))
        if legal_path(model, color, cells) {
            others = List.map_with_index(model.paths, |path, k| if k + 1 == color { cells } else { cut_at(path, cells) })
            Ok({ ..model, paths: others, active: color })
        } else {
            Err(Illegal)
        }
    } else {
        Err(Illegal)
    }
}

## A legal path starts at one of its colour's endpoints, steps orthogonally,
## never repeats a cell, never enters another pair's endpoint, and stops on
## reaching its own other endpoint.
legal_path : Model, U64, List(U64) -> Bool
legal_path = |model, color, cells| {
    n = model.size
    count = List.len(cells)
    first = List.first(cells) ?? 0
    in_grid = List.all(cells, |i| i < n * n)
    steps = List.all(range(1, count), |k| adjacent(n, List.get(cells, k - 1) ?? 0, List.get(cells, k) ?? 0))
    unique = List.all(range(0, count), |k| index_in(cells, List.get(cells, k) ?? 0) == k)
    own_ends = List.all(cells, |i| value_at(model.ends, i) == 0 or value_at(model.ends, i) == color)
    stops = List.all(range(1, count), |k| {
        i = List.get(cells, k) ?? 0
        value_at(model.ends, i) != color or k + 1 == count
    })
    count >= 1 and in_grid and value_at(model.ends, first) == color and steps and unique and own_ends and stops
}

## The path cut back to just before its first cell in `cells`.
cut_at : List(U64), List(U64) -> List(U64)
cut_at = |path, cells| {
    hit = List.fold(range(0, List.len(path)), List.len(path), |found, k| if found == List.len(path) and List.contains(cells, List.get(path, k) ?? 0) { k } else { found })
    List.take_first(path, hit)
}

set_path : List(List(U64)), U64, List(U64) -> List(List(U64))
set_path = |paths, color, cells| List.map_with_index(paths, |path, k| if k + 1 == color { cells } else { path })

## A colour letter as its number 1 to `pairs`, or 0 when invalid.
color_arg : Str, U64 -> U64
color_arg = |text, pairs| {
    bytes = Str.to_utf8(upper(text))
    if List.len(bytes) != 1 {
        0
    } else {
        b = List.first(bytes) ?? 0
        k = List.fold(range(0, List.len(letters)), max_pairs, |found, j| if found == max_pairs and List.get(letters, j) == Ok(b) { j } else { found })
        if k < pairs { k + 1 } else { 0 }
    }
}

## A 1-based `row,col` as a cell index, or `n * n` when invalid.
cell_arg : Str, U64 -> U64
cell_arg = |text, n| {
    parts = Str.split_on(text, ",")
    r = coord(List.get(parts, 0) ?? "", n)
    c = coord(List.get(parts, 1) ?? "", n)
    if List.len(parts) != 2 or r >= n or c >= n { n * n } else { r * n + c }
}

coord : Str, U64 -> U64
coord = |text, n| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= n { v - 1 } else { n }
    Err(_) => n
}

spot : U64, U64 -> Str
spot = |n, i| "${(i / n + 1).to_str()},${(i % n + 1).to_str()}"

draw_move : U64, U64, List(U64) -> Str
draw_move = |n, color, cells| "draw ${color_name(color)} ${Str.join_with(List.map(cells, |i| spot(n, i)), " ")}"

color_name : U64 -> Str
color_name = |color| lower(letter(color))

letter : U64 -> Str
letter = |color| match Str.from_utf8([if color == 0 { 63 } else { List.get(letters, color - 1) ?? 63 }]) {
    Ok(t) => t
    Err(_) => "?"
}

## A primary click on an endpoint starts that colour's path there. With a
## colour active, a primary click on a cell next to the tip of its path
## extends it, and one on a cell of the path cuts it back to that cell. A
## secondary click clears the path that covers the cell. x is the column
## and y the row, both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        button = string_field(event, "button")
        valid = string_field(event, "type") == "pointer" and string_field(event, "event") == "release" and bool_field(event, "is_click") and has_numeric_field(event, "x") and has_numeric_field(event, "y") and (button == "primary" or button == "secondary")
        x = number_field(event, "x")
        y = number_field(event, "y")
        n = model.size
        if !valid or x >= n or y >= n {
            model
        } else {
            i = y * n + x
            end_color = value_at(model.ends, i)
            path = path_of(model, model.active)
            tip = List.last(path) ?? (n * n)
            if button == "secondary" {
                owner = value_at(owners(model), i)
                if owner == 0 { model } else { apply_move(model, "clear ${color_name(owner)}") }
            } else if end_color > 0 and model.active == end_color and !(List.contains(path, i)) and adjacent(n, tip, i) {
                apply_move(model, draw_move(n, end_color, List.append(path, i)))
            } else if end_color > 0 {
                apply_move(model, draw_move(n, end_color, [i]))
            } else if model.active > 0 and List.contains(path, i) {
                apply_move(model, draw_move(n, model.active, List.take_first(path, index_in(path, i) + 1)))
            } else if model.active > 0 and !(List.is_empty(path)) {
                apply_move(model, draw_move(n, model.active, List.append(path, i)))
            } else {
                model
            }
        }
    }
    Err(_) => model
}

## ---- views -------------------------------------------------------------------

## Endpoints show as capital letters, path cells as small letters, empty
## cells as dots.
cell_char : Model, List(U64), U64 -> Str
cell_char = |model, own, i| {
    e = value_at(model.ends, i)
    o = value_at(own, i)
    if e > 0 { letter(e) } else if o > 0 { color_name(o) } else { "." }
}

grid_rows : Model -> List(Str)
grid_rows = |model| {
    n = model.size
    own = owners(model)
    List.map(range(0, n), |r| Str.join_with(List.map(range(0, n), |c| cell_char(model, own, r * n + c)), ""))
}

view : Model -> Str
view = |model| {
    n = model.size
    own = owners(model)
    numbers = "    ${Str.join_with(List.map(range(0, n), |c| pad_left((c + 1).to_str(), 2)), "")}"
    row_line = |r| "${pad_left((r + 1).to_str(), 2)}  ${Str.join_with(List.map(range(0, n), |c| " ${cell_char(model, own, r * n + c)}"), "")}"
    title = "PAIR PATHS ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()} pairs=${model.pairs.to_str()}"
    active = if model.active > 0 { " - drawing ${letter(model.active)}" } else { "" }
    status = if model.won { "SOLVED: every pair joined and every cell filled" } else { "Joined ${connected_count(model).to_str()}/${model.pairs.to_str()} - filled ${filled(model).to_str()}/${(n * n).to_str()} - moves ${List.len(model.history).to_str()}${active}" }
    help = "draw <letter> <row,col> ..., clear <letter>, reset, new <seed> [5|6|7|8]"
    Str.join_with(List.concat(List.concat([title, numbers], List.map(range(0, n), row_line)), [status, help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: endpoints, the player's own paths and progress.
## The routes the deal was cut from never appear.
records : Model -> Str
records = |model| encode(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("pair-paths") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "pairs", value: RocJson.Number(model.pairs.to_str()) },
        { key: "grid", value: json_strings(grid_rows(model)) },
        { key: "paths", value: json_strings(List.map_with_index(model.paths, |path, k| "${color_name(k + 1)}:${Str.join_with(List.map(path, |i| " ${spot(model.size, i)}"), "")}")) },
        { key: "joined", value: RocJson.Number(connected_count(model).to_str()) },
        { key: "filled", value: RocJson.Number(filled(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("pair-paths") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} in ${List.len(model.history).to_str()} moves") },
            ]),
        },
    ]),
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed and size choice fix the deal, and the
## history replays the moves. The grid is kept as a check on the replay.
snapshot : Model -> Str
snapshot = |model| encode(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size_pref", value: RocJson.Number(model.size_pref.to_str()) },
        { key: "history", value: json_strings(model.history) },
        { key: "grid", value: json_strings(grid_rows(model)) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
)

## Re-deal and replay; any move that does not apply, or a grid or won field
## that disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        pref = number_field(doc, "size_pref")
        well_formed = number_field(doc, "version") == 1 and has_numeric_field(doc, "seed") and has_numeric_field(doc, "size_pref") and (pref == 0 or (pref >= 5 and pref <= 8))
        if !well_formed {
            init(0)
        } else {
            base = deal(number_field(doc, "seed"), pref)
            replayed = List.fold(strings_field(doc, "history"), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and strings_field(doc, "grid") == grid_rows(m) and bool_field(doc, "won") == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

reverse : List(U64) -> List(U64)
reverse = |list| List.fold(list, [], |acc, x| List.prepend(acc, x))

## The index of `x` in the list, or its length when absent.
index_in : List(U64), U64 -> U64
index_in = |list, x| List.fold(range(0, List.len(list)), List.len(list), |found, k| if found == List.len(list) and List.get(list, k) == Ok(x) { k } else { found })

pad_left : Str, U64 -> Str
pad_left = |text, width| {
    len = List.len(Str.to_utf8(text))
    if len >= width { text } else { "${Str.join_with(List.repeat(" ", width - len), "")}${text}" }
}

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

upper : Str -> Str
upper = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |text| RocJson.String(text)))
encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

## ---- deterministic test oracle -------------------------------------------------

## One `draw` per route the deal was cut from.
solving_moves : Model -> List(Str)
solving_moves = |model| List.map_with_index(model.routes, |route, k| draw_move(model.size, k + 1, route))

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

## A hand-made 3x3 board: A joins the top corners, B joins the middle-left
## cell to the bottom-right corner.
##   A . A
##   B . .
##   . . B
tiny : Model
tiny = {
    ..deal(0, 5),
    size: 3,
    pairs: 2,
    ends: [1, 0, 1, 2, 0, 0, 0, 0, 2],
    routes: [[0, 1, 2], [3, 6, 7, 4, 5, 8]],
    paths: [[], []],
}

## Every deal, at every size: the routes cover the grid once, each has at
## least three cells, its ends are the pair's endpoints, and it steps
## orthogonally.
expect List.all([5, 6, 7, 8], |size| List.all(range(0, 4), |seed| {
    g = deal(seed, size)
    n = g.size
    all = List.fold(g.routes, [], |acc, r| List.concat(acc, r))
    n == size
    and g.pairs >= 2 and g.pairs <= max_pairs
    and List.len(all) == n * n
    and List.all(range(0, n * n), |i| List.contains(all, i))
    and List.all(List.map_with_index(g.routes, |r, k| { r, color: k + 1 }), |e| {
        List.len(e.r) >= 3
        and ends_of(g, e.color) == List.keep_if(range(0, n * n), |i| i == (List.first(e.r) ?? 0) or i == (List.last(e.r) ?? 0))
        and List.all(range(1, List.len(e.r)), |k| adjacent(n, List.get(e.r, k - 1) ?? 0, List.get(e.r, k) ?? 0))
    })
}))

## The backbite move keeps a path Hamiltonian.
expect {
    p = List.fold(range(0, 200), snake(5), |path, k| backbite(5, path, xorshift(k + 1)))
    List.len(p) == 25 and List.all(range(0, 25), |i| List.contains(p, i)) and List.all(range(1, 25), |k| adjacent(5, List.get(p, k - 1) ?? 0, List.get(p, k) ?? 0))
}

## Deal determinism: same seed, same deal; size choice honored.
expect deal(11, 0) == deal(11, 0)
expect init(3) == deal(3, 0)
expect deal(4, 5).size == 5 and deal(4, 6).size == 6 and deal(4, 7).size == 7 and deal(4, 8).size == 8
expect List.all(range(0, 4), |s| deal(s, 0).size == 5 + s)
expect deal(1, 6).routes != deal(2, 6).routes

## Colour letters and cells.
expect color_arg("a", 2) == 1 and color_arg("B", 2) == 2 and color_arg("c", 2) == 0 and color_arg("ab", 2) == 0
expect cell_arg("1,1", 3) == 0 and cell_arg("3,2", 3) == 7 and cell_arg("4,1", 3) == 9 and cell_arg("1", 3) == 9 and cell_arg("1,2,3", 3) == 9

## Illegal moves leave the state unchanged.
expect List.all(
    [
        "draw a 1,2",
        "draw a 1,1 2,2",
        "draw a 1,1 1,2 1,1",
        "draw a 1,1 2,1",
        "draw a 1,1 1,2 1,3 2,3",
        "draw c 1,1",
        "draw a 0,1",
        "draw a",
        "clear a",
        "clear z",
        "fly",
        "new x",
        "new 1 9",
        "reset",
        "{\"type\":\"pointer\"}",
    ],
    |bad| update(tiny, 0, bad) == tiny,
)

## Drawing, redrawing and the cut where paths cross.
expect {
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    b = update(a, 0, "draw b 2,1 2,2 1,2")
    a.paths == [[0, 1, 2], []]
    and connected(a, 1)
    and a.active == 1
    and update(a, 0, "draw a 1,1 1,2 1,3") == a
    and b.paths == [[0], [3, 4, 1]]
    and !(connected(b, 1))
    and update(a, 0, "draw a 1,3 1,2").paths == [[2, 1], []]
    and update(a, 0, "clear a").paths == [[], []]
}

## Win: both pairs joined and every cell filled; a full join that leaves a
## cell empty is not a win; no moves after the win.
expect {
    done = play(tiny, solving_moves(tiny))
    gap = play(tiny, ["draw a 1,1 1,2 1,3", "draw b 2,1 2,2 2,3 3,3"])
    done.won
    and connected_count(gap) == 2
    and !(gap.won)
    and update(done, 0, "clear a") == done
    and Str.contains(view(done), "SOLVED")
}

## Pointer: tap an endpoint to start, tap next to the tip to extend, tap a
## path cell to cut back, tap the far endpoint to finish, and a secondary
## tap clears.
expect {
    a = update(tiny, 0, click("primary", 0, 0))
    b = update(a, 0, click("primary", 1, 0))
    c = update(b, 0, click("primary", 2, 0))
    d = update(c, 0, click("primary", 1, 0))
    e = update(d, 0, click("secondary", 1, 0))
    f = update(b, 0, click("primary", 1, 1))
    a.history == ["draw a 1,1"]
    and b.paths == [[0, 1], []]
    and c.paths == [[0, 1, 2], []]
    and connected(c, 1)
    and d.paths == [[0, 1], []]
    and e.paths == [[], []]
    and List.last(e.history) == Ok("clear a")
    and f.paths == [[0, 1, 4], []]
    and update(tiny, 0, click("primary", 1, 1)) == tiny
    and update(tiny, 0, click("middle", 0, 0)) == tiny
    and update(tiny, 0, click("primary", 3, 0)) == tiny
}

## Every size is winnable by its routes, and one route short is not a win.
expect List.all([5, 6, 7, 8], |size| {
    g = deal(9, size)
    moves = solving_moves(g)
    play(g, moves).won and !(play(g, List.drop_last(moves, 1)).won)
})

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 6)
    moves = List.concat(["draw a ${spot(6, List.first(List.get(g.routes, 0) ?? []) ?? 0)}", "clear a"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = deal(21, 7)
    half = play(g, List.take_first(solving_moves(g), 2))
    rest = List.drop_first(solving_moves(g), 2)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, List.first(solving_moves(deal(2, 5))) ?? "")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"won\":false"), "\"won\":true")
    List.len(g.history) == 1 and restore(tampered) == init(0)
}
expect update(update(deal(2, 5), 0, List.first(solving_moves(deal(2, 5))) ?? ""), 0, "reset") == deal(2, 5)
expect update(deal(2, 5), 0, "new 7 8") == deal(7, 8)

## Hidden information: the records show the endpoints and the player's
## paths, never the routes the deal was cut from.
expect {
    g = deal(8, 6)
    steps = List.fold(List.drop_last(solving_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    fresh = records(g)
    List.all(steps, |s| !(Str.contains(records(s), "route")) and Str.contains(records(s), "\"won\":false"))
    and !(List.any(List.drop_first(grid_rows(g), 0), |row| List.any(Str.to_utf8(row), |b| b >= 97 and b <= 122)))
    and Str.contains(fresh, "\"joined\":0")
}
expect Str.contains(records(play(deal(8, 6), solving_moves(deal(8, 6)))), "\"outcome\":\"won\"")
expect Str.contains(view(deal(0, 5)), "PAIR PATHS 5x5 seed=0")
