import lib.RocJson

# Four harbor lights. Reflect a beam from the west pier into the eastern
# lamp. The last quay ties mirrors in the same row to one tide cable.
Mirror : { x : U64, y : U64, slash : Bool }
Beam : { path : List(U64), lit : Bool }
Model : {
    stage : U64,
    x : U64,
    y : U64,
    mirrors : List(Mirror),
    flips : U64,
    beam : Beam,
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


glass : U64, U64, Bool -> Mirror
glass = |x, y, slash| { x: x, y: y, slash: slash }

quay : U64 -> List(Mirror)
quay = |stage|
    if stage == 1 {
        [glass(4, 3, Bool.False), glass(4, 1, Bool.False)]
    } else if stage == 2 {
        [
            glass(2, 3, Bool.True), glass(2, 5, Bool.False),
            glass(7, 5, Bool.False), glass(7, 2, Bool.False),
        ]
    } else if stage == 3 {
        [
            glass(3, 3, Bool.False), glass(3, 1, Bool.False),
            glass(6, 1, Bool.True), glass(6, 5, Bool.False),
            glass(1, 5, Bool.True), glass(1, 2, Bool.False),
        ]
    } else {
        [
            glass(2, 3, Bool.True), glass(2, 5, Bool.True),
            glass(8, 5, Bool.False), glass(8, 1, Bool.True),
            glass(4, 1, Bool.False), glass(4, 4, Bool.True),
            glass(9, 4, Bool.False), glass(9, 2, Bool.False),
        ]
    }

lamp : U64 -> U64
lamp = |stage| if stage == 1 { 1 } else { 2 }

mirror_at : List(Mirror), U64, U64 -> Str
mirror_at = |mirrors, x, y|
    List.fold(mirrors, "", |tile, p|
        if p.x != x or p.y != y { tile }
        else if p.slash { "/" }
        else { "\\" },
    )

reflect : Str, Str -> Str
reflect = |tile, heading|
    if tile == "/" {
        if heading == "E" { "N" } else if heading == "N" { "E" }
        else if heading == "W" { "S" } else { "W" }
    } else if tile == "\\" {
        if heading == "E" { "S" } else if heading == "N" { "W" }
        else if heading == "W" { "N" } else { "E" }
    } else {
        heading
    }

# There are only 9 * 5 * 4 directed interior states. A beam that
# has not left by step 180 is looping. Revisiting a tile in a different
# direction is legal, and the third solution requires such crossings.
trace : List(Mirror), U64, U64, U64, Str, List(U64) -> Beam
trace = |mirrors, target, x, y, heading, path|
    if x == 0 or x == 10 or y == 0 or y == 6 or List.len(path) >= 180 {
        { path: path, lit: x == 10 and y == target }
    } else {
        next = reflect(mirror_at(mirrors, x, y), heading)
        nx = if next == "W" { x - 1 } else if next == "E" { x + 1 } else { x }
        ny = if next == "N" { y - 1 } else if next == "S" { y + 1 } else { y }
        trace(mirrors, target, nx, ny, next, List.append(path, 11 * y + x))
    }

# Trace once per mirror change. Moving the cursor reuses the cached path.
board : U64, U64, U64, List(Mirror), U64 -> Model
board = |stage, x, y, mirrors, flips| {
    stage: stage,
    x: x,
    y: y,
    mirrors: mirrors,
    flips: flips,
    beam: trace(mirrors, lamp(stage), 1, 3, "E", []),
}

enter : U64, U64 -> Model
enter = |stage, flips| {
    start = if stage == 1 { 4 } else if stage == 3 { 3 } else { 2 }
    board(stage, start, 3, quay(stage), flips)
}

init : U64 -> Model
init = |_seed| enter(1, 0)

turn : Model -> Model
turn = |m|
    if mirror_at(m.mirrors, m.x, m.y) == "" {
        m
    } else {
        mirrors = List.map(m.mirrors, |p|
            if p.y == m.y and (m.stage == 4 or p.x == m.x) {
                { ..p, slash: !p.slash }
            } else {
                p
            },
        )
        flips = if m.flips >= 9999 { 9999 } else { m.flips + 1 }
        next = board(m.stage, m.x, m.y, mirrors, flips)
        if next.beam.lit and m.stage < 4 { enter(m.stage + 1, flips) } else { next }
    }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(0) }
    else if m.beam.lit { m }
    else if key == "x" { turn(m) }
    else if key == "w" and m.y > 1 { { ..m, y: m.y - 1 } }
    else if key == "s" and m.y < 5 { { ..m, y: m.y + 1 } }
    else if key == "a" and m.x > 1 { { ..m, x: m.x - 1 } }
    else if key == "d" and m.x < 9 { { ..m, x: m.x + 1 } }
    else { m }

glyph : Model, U64, U64 -> Str
glyph = |m, x, y| {
    tile = mirror_at(m.mirrors, x, y)
    if x == 0 and y == 3 { ">" }
    else if x == 10 and y == lamp(m.stage) {
        if m.beam.lit { "*" } else { "O" }
    } else if x == 0 or x == 10 { "|" }
    else if tile != "" { tile }
    else {
        passes = List.len(List.keep_if(m.beam.path, |n| n == y * 11 + x))
        if passes > 1 { "+" } else if passes == 1 { "*" } else { "." }
    }
}

rows : List(U64)
rows = [1, 2, 3, 4, 5]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]

view : Model -> Str
view = |m| {
    grid = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            ch = glyph(m, x, y)
            if m.x == x and m.y == y { "${s}[${ch}]" } else { "${s} ${ch} " }
        })
        "${acc}\n${line}"
    })
    hint = if m.beam.lit { "Four lamps lit! Rating ${rating(m)} (par 16 flips)  reset to replay" }
        else if m.stage == 4 { "Tide cable: flip a whole row" }
        else if m.stage == 3 { "Light beams can cross at +" }
        else { "Route the beam from > to O" }
    "PRISM QUAY  ${m.stage.to_str()}/4   Flips ${m.flips.to_str()} (par ${par_through(lamps(m)).to_str()} through lamp ${lamps(m).to_str()})   Score ${score(m).to_str()}\n ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~${grid}\n ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~\n${hint}\nwasd move []   x flip mirror"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

lamps : Model -> U64
lamps = |m| if m.beam.lit { 4 } else { m.stage - 1 }

# Cumulative par flips through each lamp; the hand-traced oracle
# route below finishes exactly on par (16).
par_through : U64 -> U64
par_through = |count|
    if count == 1 { 2 } else if count == 2 { 5 } else if count == 3 { 11 } else if count >= 4 { 16 } else { 0 }

rating : Model -> Str
rating = |m|
    if !m.beam.lit { "-" }
    else if m.flips <= 12 { "S" }
    else if m.flips <= 16 { "A" }
    else if m.flips <= 22 { "B" }
    else { "C" }

score : Model -> U64
score = |m| {
    base = lamps(m) * 250
    bonus = if m.beam.lit and m.flips < 20 { (20 - m.flips) * 25 } else { 0 }
    base + bonus
}

records : Model -> Str
records = |m| {
    count = lamps(m)
    outcome = if m.beam.lit { "won" } else { "in_progress" }
    "{\"stage\":${m.stage.to_str()},\"flips\":${m.flips.to_str()},\"app_result\":{\"app_id\":\"prism-quay\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${score(m).to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${count.to_str()} of 4 lamps lit, rating ${rating(m)}\"}}"
}

# Store only orientations. Rebuild geometry and beam from the level.
snapshot : Model -> Str
snapshot = |m| {
    bits = List.fold(m.mirrors, "", |s, p| if p.slash { "${s}1" } else { "${s}0" })
    "{\"v\":1,\"stage\":${m.stage.to_str()},\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"bits\":\"${bits}\",\"flips\":${m.flips.to_str()}}"
}

# The two mirrors on a paired row of the final quay always disagree.
linked : List(Mirror) -> Bool
linked = |mirrors|
    List.all(mirrors, |p|
        List.all(mirrors, |q| p.y != q.y or p.x == q.x or p.slash != q.slash),
    )

restore : Str -> Model
restore = |text|
    if List.len(Str.to_utf8(text)) > 96 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                stage = RocJson.get_number_u64_or(doc, "stage", 255)
                x = RocJson.get_number_u64_or(doc, "x", 255)
                y = RocJson.get_number_u64_or(doc, "y", 255)
                flips = RocJson.get_number_u64_or(doc, "flips", 255)
                bits = Str.to_utf8(RocJson.get_string_or(doc, "bits", ""))
                if stage < 1 or stage > 4 or x < 1 or x > 9 or y < 1 or y > 5 or flips > 9999 {
                    init(0)
                } else {
                    mirrors = List.map_with_index(quay(stage), |p, i|
                        match List.get(bits, i) {
                            Ok(b) => { ..p, slash: b == 49 }
                            Err(_) => p
                        },
                    )
                    restored = board(stage, x, y, mirrors, flips)
                    legal = if stage == 4 { linked(mirrors) } else { !restored.beam.lit }
                    if legal and snapshot(restored) == text { restored } else { init(0) }
                }
            }
        }
    }

## A non-negative integer field; 255 when absent or not a U64.


play : Model, List(Str) -> Model
play = |m, keys| List.fold(keys, m, |state, key| update(state, 1, key))

# Oracle: a hand-traced route per quay, including three beam crossings
# in the third harbor and three coupled rows in the fourth.
second : Model
second = play(init(0), ["x", "w", "w", "x"])

third : Model
third = play(second, ["x", "s", "s", "d", "d", "d", "d", "d", "x", "w", "w", "w", "x"])

fourth : Model
fourth = play(third, [
    "x", "w", "w", "x", "d", "d", "d", "x", "s", "s", "s", "s", "x",
    "a", "a", "a", "a", "a", "x", "w", "w", "w", "x",
])

last_route : List(Str)
last_route = [
    "x", "s", "s", "x", "d", "d", "d", "d", "d", "d", "w", "w", "w", "w", "x",
    "a", "a", "a", "a", "s", "s", "s", "x", "d", "d", "d", "d", "d", "w", "w", "x",
]

finished : Model
finished = play(fourth, last_route)

expect second == enter(2, 2) and third == enter(3, 5) and fourth == enter(4, 11)
expect finished.beam.lit and finished.flips == 16
expect Str.contains(records(finished), "\"outcome\":\"won\"")
expect score(finished) == 1100 and rating(finished) == "A" and par_through(4) == 16
expect score(init(0)) == 0 and score(second) == 250 and Str.contains(view(finished), "Rating A")
expect play(finished, ["x", "a", "tick"]) == finished
expect play(finished, ["reset"]) == init(0)
expect play(second, ["x", "x"]).mirrors == second.mirrors
expect play(second, ["a", "x", "d", "tick"]) == second
expect play(third, List.repeat("a", 12)).x == 1
expect List.all(["E", "N", "W", "S"], |h| reflect("/", reflect("/", h)) == h and reflect("\\", reflect("\\", h)) == h)
expect restore(snapshot(finished)) == finished
expect restore(snapshot({ ..second, stage: 0 })) == init(0)
expect restore(snapshot({ ..third, x: 10 })) == init(0)
expect restore("bad save") == init(0)
expect List.fold(last_route, fourth, |m, key| restore(snapshot(update(m, 1, key)))) == finished
