import lib.RocJson

# Four harbor lights. Reflect a beam from the west pier into the eastern
# lamp before the fog budget of flips runs out. The last quay ties
# mirrors in the same row to one tide cable. `base` is the flip count
# when the current harbor was entered (fog = flips - base), `note` is
# a feedback code rendered by note_text, `hints` counts paid hints and
# `level` is the hint depth revealed on the current harbor.
# ABI drift audit (Refs #20792, Refs #20785): `Game.program` 8-callback record
# verified aligned with `pkgs/id/examples/roc-world/platform.roc` and Plaza
# guest ABI v1 (`pkgs/id/examples/roc-world/ABI.md`).
Mirror : { x : U64, y : U64, slash : Bool }
Beam : { path : List(U64), lit : Bool }
Model : {
    stage : U64,
    x : U64,
    y : U64,
    mirrors : List(Mirror),
    flips : U64,
    base : U64,
    note : U64,
    hints : U64,
    level : U64,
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

# Fog budget: flips allowed per harbor (par is 2/3/6/5). Spending the
# last flip without lighting the lamp loses the harbor to the fog.
budget : U64 -> U64
budget = |stage|
    if stage == 1 { 6 } else if stage == 2 { 8 }
    else if stage == 3 { 12 } else { 10 }

left : Model -> U64
left = |m|
    if m.flips - m.base >= budget(m.stage) { 0 }
    else { budget(m.stage) - (m.flips - m.base) }

won : Model -> Bool
won = |m| m.beam.lit

lost : Model -> Bool
lost = |m| !m.beam.lit and m.flips - m.base >= budget(m.stage)

# Trace once per mirror change. Moving the cursor reuses the cached path.
board : U64, U64, U64, List(Mirror), U64, U64, U64, U64, U64 -> Model
board = |stage, x, y, mirrors, flips, base, note, hints, level| {
    stage: stage,
    x: x,
    y: y,
    mirrors: mirrors,
    flips: flips,
    base: base,
    note: note,
    hints: hints,
    level: level,
    beam: trace(mirrors, lamp(stage), 1, 3, "E", []),
}

enter : U64, U64 -> Model
enter = |stage, flips| {
    start = if stage == 1 { 4 } else if stage == 3 { 3 } else { 2 }
    board(stage, start, 3, quay(stage), flips, flips, if stage == 1 { 0 } else { 1 }, 0, 0)
}

init : U64 -> Model
init = |_seed| enter(1, 0)

# Retry the current harbor: mirrors and fog refill, but the flip count
# and paid hints stay as the penalty, so retry cannot farm a rating.
# The hint depth already bought on this harbor stays revealed too:
# retry must not make the player pay again for the same hint.
retry_stage : Model -> Model
retry_stage = |m| {
    fresh = enter(m.stage, m.flips)
    { ..fresh, note: 10, hints: m.hints, level: m.level }
}

turn : Model -> Model
turn = |m|
    if mirror_at(m.mirrors, m.x, m.y) == "" {
        { ..m, note: 2 }
    } else {
        mirrors = List.map(m.mirrors, |p|
            if p.y == m.y and (m.stage == 4 or p.x == m.x) {
                { ..p, slash: !p.slash }
            } else {
                p
            },
        )
        flips = if m.flips >= 9999 { 9999 } else { m.flips + 1 }
        next = board(m.stage, m.x, m.y, mirrors, flips, m.base, 3, m.hints, m.level)
        if next.beam.lit and m.stage < 4 {
            { ..enter(m.stage + 1, flips), hints: m.hints }
        } else if next.beam.lit {
            { ..next, note: 6 }
        } else if lost(next) {
            { ..next, note: 5 }
        } else if left(next) <= 2 {
            { ..next, note: 4 }
        } else {
            next
        }
    }

# Canonical command form: trimmed, lowercased, brackets and sentence
# punctuation treated as spaces, runs of spaces collapsed. The button
# deck sends the bare labels ("w", "hint", ...); the text box and the
# Quake terminal may send "W", "[Hint]" or " FLIP " for the same order.
command_key : Str -> Str
command_key = |raw| {
    bytes = List.map(Str.to_utf8(Str.trim(raw)), |b|
        if b >= 65 and b <= 90 {
            b + 32
        } else if b == 9 or b == 33 or b == 44 or b == 46 or b == 59 or b == 91 or b == 93 {
            32
        } else {
            b
        })
    text = match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
    Str.join_with(List.keep_if(Str.split_on(text, " "), |p| p != ""), " ")
}

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    cmd = command_key(key)
    if cmd == "reset" or cmd == "restart" or cmd == "new" or cmd == "new game" or cmd == "reset game" { init(0) }
    else if cmd == "tick" or cmd == "" { m }
    else if cmd == "help" or cmd == "?" or cmd == "commands" { { ..m, note: 14 } }
    else if cmd == "next" or cmd == "continue" {
        if won(m) { init(0) }
        else if lost(m) { retry_stage(m) }
        else { { ..m, note: 11 } }
    }
    else if cmd == "retry" or cmd == "retry harbor" {
        if won(m) { { ..m, note: 12 } } else { retry_stage(m) }
    }
    else if won(m) or lost(m) { { ..m, note: 12 } }
    else if cmd == "hint" or cmd == "h" or cmd == "clue" {
        if m.level >= 3 { { ..m, note: 15 } }
        else { { ..m, note: 9, level: m.level + 1, hints: m.hints + 1 } }
    }
    else if cmd == "x" or cmd == "flip" or cmd == "turn" or cmd == "toggle" or cmd == "space" { turn(m) }
    else if cmd == "w" or cmd == "up" or cmd == "arrowup" or cmd == "north" or cmd == "move up" or cmd == "go up" {
        if m.y > 1 { { ..m, y: m.y - 1, note: 13 } } else { { ..m, note: 7 } }
    }
    else if cmd == "s" or cmd == "down" or cmd == "arrowdown" or cmd == "south" or cmd == "move down" or cmd == "go down" {
        if m.y < 5 { { ..m, y: m.y + 1, note: 13 } } else { { ..m, note: 7 } }
    }
    else if cmd == "a" or cmd == "left" or cmd == "arrowleft" or cmd == "west" or cmd == "move left" or cmd == "go left" {
        if m.x > 1 { { ..m, x: m.x - 1, note: 13 } } else { { ..m, note: 7 } }
    }
    else if cmd == "d" or cmd == "right" or cmd == "arrowright" or cmd == "east" or cmd == "move right" or cmd == "go right" {
        if m.x < 9 { { ..m, x: m.x + 1, note: 13 } } else { { ..m, note: 7 } }
    }
    else { { ..m, note: 8 } }
}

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

note_text : Model -> Str
note_text = |m|
    if m.note == 1 { "Lamp lit! Next harbor - fog budget refilled." }
    else if m.note == 2 { "No mirror here - move [] onto a mirror, then x." }
    else if m.note == 3 { "Mirror turned - follow the stars." }
    else if m.note == 4 { "DANGER: fog closing - only ${left(m).to_str()} flip(s) left on this harbor!" }
    else if m.note == 5 { "FOG CLOSED - the lamp went dark. next/retry to retry this harbor, reset for a new campaign." }
    else if m.note == 6 { "Four lamps lit! Rating ${rating(m)} (par 16 flips) - next for a new campaign, reset to replay." }
    else if m.note == 7 { "Edge of the quay - cannot move that way." }
    else if m.note == 8 { "Unknown command - try help, or use the buttons below." }
    else if m.note == 9 { "Hint below (each new hint level costs 25 score)." }
    else if m.note == 10 { "Harbor reset - flips kept as penalty, fog budget refilled." }
    else if m.note == 11 { "Next locked - light this lamp first (or retry/reset)." }
    else if m.note == 12 { "This harbor is closed - use next, retry or reset." }
    else if m.note == 13 {
        if mirror_at(m.mirrors, m.x, m.y) != "" {
            "Cursor (${m.x.to_str()},${m.y.to_str()}) on a mirror - x/flip turns it (fog in ${left(m).to_str()})."
        } else {
            "Cursor (${m.x.to_str()},${m.y.to_str()}) - no mirror here; move [] onto one, then x."
        }
    }
    else if m.note == 14 { "Help: wasd/up/down/left/right move [], x/flip/turn mirror, hint (-25), retry harbor, next after win/loss, reset campaign. Light 4/4 before the fog." }
    else if m.note == 15 { "Deepest hint already shown for this harbor - no charge." }
    else { "Goal: route the beam from > to O and light all 4 lamps before the fog." }

# Paid hints deepen per harbor: concept, first move, full route.
hint_text : Model -> Str
hint_text = |m|
    if m.level == 0 {
        if m.stage == 4 { "Tide cable: flipping one mirror flips its whole row." }
        else if m.stage == 3 { "Light beams can cross at +." }
        else if m.stage == 2 { "The beam can dive, cross low, then climb." }
        else { "Route the beam from > to O. hint costs 25 score." }
    } else if m.stage == 1 {
        if m.level == 1 { "Hint: send the beam north, then east into the lamp." }
        else if m.level == 2 { "Hint: turn the mirror under the beam first." }
        else { "Hint: turn both mirrors to / - lower first, then upper." }
    } else if m.stage == 2 {
        if m.level == 1 { "Hint: dive south, cross along the bottom, climb the east side." }
        else if m.level == 2 { "Hint: turn the mirror at the start; leave the low-left mirror alone." }
        else { "Hint: turn start, low-right and upper-right mirrors; leave low-left." }
    } else if m.stage == 3 {
        if m.level == 1 { "Hint: the route loops the harbor and crosses itself." }
        else if m.level == 2 { "Hint: every mirror on this quay turns exactly once." }
        else { "Hint: turn all six mirrors, following the beam around the loop." }
    } else {
        if m.level == 1 { "Hint: think in rows - one flip turns a whole row." }
        else if m.level == 2 { "Hint: each of the five rows flips exactly once." }
        else { "Hint: flip one mirror in rows 3, 5, 1, 4, 2 (from the top)." }
    }

view : Model -> Str
view = |m| {
    grid = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            ch = glyph(m, x, y)
            if m.x == x and m.y == y { "${s}[${ch}]" } else { "${s} ${ch} " }
        })
        "${acc}\n${line}"
    })
    danger = if !won(m) and !lost(m) and left(m) <= 2 { "  DANGER fog in ${left(m).to_str()}" } else { "" }
    "PRISM QUAY  Harbor ${m.stage.to_str()}/4   Lamps ${lamps(m).to_str()}/4   Flips ${m.flips.to_str()} (par ${par_through(lamps(m)).to_str()} through lamp ${lamps(m).to_str()}, 16 total)   Score ${score(m).to_str()}   Fog in ${left(m).to_str()} flips${danger}\nGoal: route > to the O lamp; light 4/4 before the fog budget runs out\n ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~${grid}\n ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~\n${note_text(m)}\n${hint_text(m)}\nButtons: [w] [a] [s] [d] [x] [hint] [retry] [next] [reset]\nwasd/arrows move []   x/flip/turn mirror   hint -25 score   retry this harbor   next after win/loss   reset campaign   help lists commands"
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

# Par (16) is the fewest flips any campaign can take, so S is a
# perfect-par finish; the old S band (<=12) could never be earned.
rating : Model -> Str
rating = |m|
    if !m.beam.lit { "-" }
    else if m.flips <= 16 { "S" }
    else if m.flips <= 20 { "A" }
    else if m.flips <= 28 { "B" }
    else { "C" }

score : Model -> U64
score = |m| {
    earned = lamps(m) * 250
    bonus = if m.beam.lit and m.flips < 20 { (20 - m.flips) * 25 } else { 0 }
    # Past 20 flips the speed bonus is gone; keep charging 10 a flip
    # so retry/brute-force loops cannot farm a flat score forever.
    overrun = if m.flips > 20 { (m.flips - 20) * 10 } else { 0 }
    penalty = m.hints * 25 + overrun
    if earned + bonus >= penalty { earned + bonus - penalty } else { 0 }
}

records : Model -> Str
records = |m| {
    count = lamps(m)
    outcome = if won(m) { "won" } else if lost(m) { "lost" } else { "in_progress" }
    "{\"stage\":${m.stage.to_str()},\"flips\":${m.flips.to_str()},\"fog_left\":${left(m).to_str()},\"hints\":${m.hints.to_str()},\"app_result\":{\"app_id\":\"prism-quay\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${score(m).to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${count.to_str()} of 4 lamps lit, rating ${rating(m)}\"}}"
}

# Store only orientations plus counters. Rebuild geometry and beam
# from the level. v2 adds base/note/hints/level; v1 saves still restore
# (fog attempt rebuilt from the orientations, no hints paid).
snapshot : Model -> Str
snapshot = |m| {
    bits = List.fold(m.mirrors, "", |s, p| if p.slash { "${s}1" } else { "${s}0" })
    "{\"v\":2,\"stage\":${m.stage.to_str()},\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"bits\":\"${bits}\",\"flips\":${m.flips.to_str()},\"base\":${m.base.to_str()},\"note\":${m.note.to_str()},\"hints\":${m.hints.to_str()},\"level\":${m.level.to_str()}}"
}

legacy_snapshot : Model -> Str
legacy_snapshot = |m| {
    bits = List.fold(m.mirrors, "", |s, p| if p.slash { "${s}1" } else { "${s}0" })
    "{\"v\":1,\"stage\":${m.stage.to_str()},\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"bits\":\"${bits}\",\"flips\":${m.flips.to_str()}}"
}

# The two mirrors on a paired row of the final quay always disagree.
linked : List(Mirror) -> Bool
linked = |mirrors|
    List.all(mirrors, |p|
        List.all(mirrors, |q| p.y != q.y or p.x == q.x or p.slash != q.slash),
    )

# Fewest flips that could have produced these orientations from the
# harbor's starting quay. Stages 1-3 flip one mirror at a time; the
# tide cable flips a whole row, so stage 4 counts the rows holding a
# differing mirror. Rows 2 and 3 hold one mirror each, so halving the
# differing count would undercount the five-row solution (all eight
# mirrors differ) as four flips and reject every real finish.
# A snapshot claiming fewer flips than this (or, for v2, an attempt
# whose flip count has the wrong parity for the orientations, or a
# harbor entered before par through the previous lamps) describes a
# state no play can reach, however canonical its JSON spelling is.
distance : U64, List(Mirror) -> U64
distance = |stage, mirrors| {
    changed_rows = List.keep_if(
        List.map_with_index(quay(stage), |p, i|
            match List.get(mirrors, i) {
                Ok(q) => if q.slash != p.slash { p.y } else { 0 }
                Err(_) => 0
            },
        ),
        |row| row != 0,
    )
    if stage == 4 {
        List.len(List.keep_if(rows, |row|
            List.len(List.keep_if(changed_rows, |hit| hit == row)) > 0,
        ))
    } else {
        List.len(changed_rows)
    }
}

restore : Str -> Model
restore = |text|
    if List.len(Str.to_utf8(text)) > 160 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                version = RocJson.get_number_u64_or(doc, "v", 255)
                stage = RocJson.get_number_u64_or(doc, "stage", 255)
                x = RocJson.get_number_u64_or(doc, "x", 255)
                y = RocJson.get_number_u64_or(doc, "y", 255)
                flips = RocJson.get_number_u64_or(doc, "flips", 255)
                bits = Str.to_utf8(RocJson.get_string_or(doc, "bits", ""))
                # v1 saves predate fog/hints. The attempt is rebuilt
                # below from the saved orientations (base = flips -
                # distance), so a legacy game stays playable and its
                # first v2 snapshot restores again instead of looking
                # like a forged attempt.
                base = if version == 1 { flips } else { RocJson.get_number_u64_or(doc, "base", 255) }
                note = if version == 1 { 0 } else { RocJson.get_number_u64_or(doc, "note", 255) }
                hints = if version == 1 { 0 } else { RocJson.get_number_u64_or(doc, "hints", 255) }
                level = if version == 1 { 0 } else { RocJson.get_number_u64_or(doc, "level", 255) }
                if stage < 1 or stage > 4 or x < 1 or x > 9 or y < 1 or y > 5 or flips > 9999 {
                    init(0)
                } else if (version != 1 and version != 2) or base > flips or note > 15 or hints > 99 or level > 3 or level > hints {
                    init(0)
                } else if flips - base > budget(stage) {
                    init(0)
                } else {
                    mirrors = List.map_with_index(quay(stage), |p, i|
                        match List.get(bits, i) {
                            Ok(b) => { ..p, slash: b == 49 }
                            Err(_) => p
                        },
                    )
                    restored = board(stage, x, y, mirrors, flips, base, note, hints, level)
                    # Reachability, not just spelling: entering this
                    # harbor costs at least par through the lamps
                    # before it, and the orientations cost at least
                    # `distance` flips of the current attempt (v2;
                    # v1 has no base, so only the total is checked).
                    attempt = flips - base
                    need = distance(stage, mirrors)
                    reachable = flips >= par_through(stage - 1) + need and (version == 1 or (base >= par_through(stage - 1) and attempt >= need and (attempt - need) % 2 == 0))
                    # Feedback codes must agree with the board: a win
                    # or fog note on an open harbor (or the reverse)
                    # is forged. Help (14) may overlay either end.
                    noted = if restored.beam.lit {
                        version == 1 or note == 6 or note == 12 or note == 14
                    } else if lost(restored) {
                        note == 5 or note == 12 or note == 14
                    } else {
                        note != 5 and note != 6 and (note != 1 or stage > 1) and (note != 4 or left(restored) <= 2)
                    }
                    legal = reachable and noted and (if stage == 4 { linked(mirrors) } else { !restored.beam.lit })
                    canonical = if version == 1 { legacy_snapshot(restored) == text } else { snapshot(restored) == text }
                    if legal and canonical {
                        if version == 1 { { ..restored, base: flips - need } } else { restored }
                    } else {
                        init(0)
                    }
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

# Route from a fresh harbor 1 to the door of harbor 4 (oracle keys).
route_to_fourth : List(Str)
route_to_fourth = [
    "x", "w", "w", "x",
    "x", "s", "s", "d", "d", "d", "d", "d", "x", "w", "w", "w", "x",
    "x", "w", "w", "x", "d", "d", "d", "x", "s", "s", "s", "s", "x",
    "a", "a", "a", "a", "a", "x", "w", "w", "w", "x",
]

# Lose harbor 1 to the fog (budget 6), retry, then win the campaign.
fogged : Model
fogged = play(init(0), List.repeat("x", 6))

recovered : Model
recovered = play(play(play(fogged, ["retry"]), route_to_fourth), last_route)

# Three paid hints on harbor 1, then the oracle route to a win.
hinted : Model
hinted = play(play(play(play(init(0), ["hint", "hint", "hint"]), route_to_fourth), last_route), ["tick"])

# One wasted flip pair on harbor 1, then the oracle route: 18 flips.
wasted : Model
wasted = play(play(play(init(0), ["x", "x"]), route_to_fourth), last_route)

expect second == enter(2, 2) and third == enter(3, 5) and fourth == enter(4, 11)
expect finished.beam.lit and finished.flips == 16
expect Str.contains(records(finished), "\"outcome\":\"won\"")
expect score(finished) == 1100 and rating(finished) == "S" and par_through(4) == 16
expect score(init(0)) == 0 and score(second) == 250 and Str.contains(view(finished), "Rating S")
expect play(finished, ["x", "a", "tick"]).flips == finished.flips and play(finished, ["x"]).note == 12
expect play(finished, ["reset"]) == init(0) and play(finished, ["next"]) == init(0)
expect play(second, ["x", "x"]).mirrors == second.mirrors
expect play(second, ["a", "x", "d", "tick"]).mirrors == second.mirrors and play(second, ["a", "x"]).note == 2
expect play(third, List.repeat("a", 12)).x == 1
expect List.all(["E", "N", "W", "S"], |h| reflect("/", reflect("/", h)) == h and reflect("\\", reflect("\\", h)) == h)
expect restore(snapshot(finished)) == finished
expect restore(snapshot({ ..second, stage: 0 })) == init(0)
expect restore(snapshot({ ..third, x: 10 })) == init(0)
expect restore("bad save") == init(0)
expect List.fold(last_route, fourth, |m, key| restore(snapshot(update(m, 1, key)))) == finished
# Fog loss, DANGER warning, and recovery to a full win.
expect lost(fogged) and fogged.flips == 6 and left(fogged) == 0
expect Str.contains(view(fogged), "FOG CLOSED") and Str.contains(records(fogged), "\"outcome\":\"lost\"")
expect Str.contains(view(play(init(0), List.repeat("x", 4))), "DANGER")
expect play(fogged, ["x", "w", "hint"]).flips == 6 and play(fogged, ["x"]).note == 12
expect play(fogged, ["next"]) == play(fogged, ["retry"]) and play(fogged, ["retry"]).flips == 6
expect recovered.beam.lit and recovered.flips == 22 and score(recovered) == 980 and rating(recovered) == "B"
# Hints deepen, cost score, and still allow a win.
expect play(init(0), ["hint"]).level == 1 and Str.contains(view(play(init(0), ["hint"])), "Hint:")
expect Str.contains(view(play(init(0), ["hint", "hint", "hint"])), "turn both mirrors")
expect play(init(0), ["hint", "hint", "hint", "hint"]).hints == 3
expect hinted.beam.lit and hinted.hints == 3 and score(hinted) == 1025
# Invalid input is answered, never silent; next is gated.
expect play(init(0), ["bogus"]).note == 8 and play(init(0), ["bogus"]).flips == 0
expect play(init(0), ["a", "a", "a", "a"]).x == 1 and play(init(0), ["a", "a", "a", "a"]).note == 7
expect play(init(0), ["next"]).note == 11 and play(init(0), ["next"]).stage == 1
expect play(init(0), ["up"]).y == 2 and play(init(0), ["flip"]).flips == 1
expect Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [hint] [retry] [next] [reset]")
expect Str.contains(view(init(0)), "Goal:") and Str.contains(view(init(0)), "Fog in 6 flips")
# Snapshot v2 round-trips fog/hint state; legacy v1 still restores.
expect restore(snapshot(fogged)) == fogged and restore(snapshot(hinted)) == hinted
expect restore("{\"v\":1,\"stage\":1,\"x\":4,\"y\":3,\"bits\":\"00\",\"flips\":0}") == init(0)
expect restore(legacy_snapshot(second)) == { ..second, note: 0 }
expect restore(snapshot({ ..fogged, base: 99 })) == init(0)

# Case, brackets, padding and aliases drive the same commands as the
# buttons, on the way to both a win (harbor 1) and a fog loss.
expect play(init(0), ["[X]", " ArrowUp ", "W", "TURN"]) == second
expect play(init(0), List.repeat(" FLIP ", 6)) == fogged
expect play(init(0), ["ArrowDown"]).y == 4 and play(init(0), ["east"]).x == 5 and play(init(0), ["move left"]).x == 3
expect play(init(0), ["s"]).y == 4 and play(init(0), ["d"]).x == 5 and play(init(0), ["retry"]).note == 10
# Help is answered mid-harbor and at the end; moves replace stale notes.
expect play(init(0), ["help"]).note == 14 and Str.contains(view(play(init(0), ["?"])), "Help:")
expect play(finished, ["help"]).note == 14 and play(play(finished, ["help"]), ["next"]) == init(0)
expect restore(snapshot(play(finished, ["help"]))) == play(finished, ["help"])
expect play(init(0), ["x", "a"]).note == 13 and Str.contains(view(play(init(0), ["a"])), "Cursor (3,3)")
# Retry keeps the hint depth already paid for; deepest hint is free.
expect play(init(0), ["hint", "hint", "retry"]).level == 2 and play(init(0), ["hint", "hint", "retry"]).hints == 2
expect play(init(0), ["hint", "hint", "hint", "retry", "hint"]).hints == 3
expect play(init(0), ["hint", "hint", "hint", "hint"]).note == 15
# Every rating band is reachable; flips past 20 keep costing score.
expect wasted.beam.lit and wasted.flips == 18 and rating(wasted) == "A" and score(wasted) == 1050
# Forged snapshots: instant win, skipped harbors, wrong parity,
# lying feedback note and unpaid hint depth all fall back to init.
expect restore("{\"v\":2,\"stage\":4,\"x\":2,\"y\":3,\"bits\":\"00101011\",\"flips\":0,\"base\":0,\"note\":6,\"hints\":0,\"level\":0}") == init(0)
expect restore("{\"v\":2,\"stage\":4,\"x\":2,\"y\":3,\"bits\":\"11010100\",\"flips\":0,\"base\":0,\"note\":1,\"hints\":0,\"level\":0}") == init(0)
expect restore("{\"v\":2,\"stage\":1,\"x\":4,\"y\":3,\"bits\":\"10\",\"flips\":2,\"base\":0,\"note\":3,\"hints\":0,\"level\":0}") == init(0)
expect restore("{\"v\":2,\"stage\":1,\"x\":4,\"y\":3,\"bits\":\"00\",\"flips\":0,\"base\":0,\"note\":6,\"hints\":0,\"level\":0}") == init(0)
expect restore("{\"v\":2,\"stage\":1,\"x\":4,\"y\":3,\"bits\":\"00\",\"flips\":0,\"base\":0,\"note\":9,\"hints\":0,\"level\":3}") == init(0)
expect restore("{\"v\":1,\"stage\":4,\"x\":2,\"y\":3,\"bits\":\"00101011\",\"flips\":0}") == init(0)
expect restore(legacy_snapshot(finished)) == { ..finished, note: 0 }
expect restore(snapshot(restore(legacy_snapshot(play(init(0), ["x"]))))) == restore(legacy_snapshot(play(init(0), ["x"])))
