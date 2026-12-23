Hex := { q : I64, r : I64 }.{}

## The board is an axial hexagon of radius three, including the shrine at
## the origin. The third cube coordinate is always s = -q-r.
on_board : Hex -> Bool
on_board = |hex| {
    s = 0 - hex.q - hex.r
    hex.q >= -3 and hex.q <= 3 and hex.r >= -3 and hex.r <= 3 and s >= -3 and s <= 3
}

axial_distance : Hex, Hex -> U64
axial_distance = |left, right| {
    dq = left.q - right.q
    dr = left.r - right.r
    ds = 0 - dq - dr
    q = magnitude(dq)
    r = magnitude(dr)
    s = magnitude(ds)
    if q >= r and q >= s { q.to_u64_wrap() }
    else if r >= s { r.to_u64_wrap() }
    else { s.to_u64_wrap() }
}

magnitude : I64 -> I64
magnitude = |value| if value < 0 { 0 - value } else { value }

## Scenario terrain is a pure function of the seed; regenerating the same
## map never depends on host time or entropy.
terrain : U64, Hex -> Str
terrain = |seed, hex|
    if hex.q == 0 and hex.r == 0 { "shrine" }
    else if hex.q == 1 and hex.r == -1 {
        if seed % 2 == 0 { "hill" } else { "forest" }
    } else if hex.q == -1 and hex.r == 1 {
        if seed % 2 == 0 { "forest" } else { "hill" }
    } else {
        "plain"
    }

move_range : Str -> U64
move_range = |kind|
    if kind == "rider" { 2 } else { 1 }

attack_range : Str, Str -> U64
attack_range = |kind, from_terrain|
    base = if kind == "archer" { 2 } else { 1 }
    if from_terrain == "hill" { base + 1 } else { base }

attack_power : Str, Str -> U64
attack_power = |kind, target_terrain|
    base = if kind == "archer" { 1 } else { 2 }
    defense = if target_terrain == "forest" { 1 } else { 0 }
    if base > defense { base - defense } else { 0 }

contains_hex : List(Hex), Hex -> Bool
contains_hex = |occupied, destination|
    List.any(occupied, |hex| hex.q == destination.q and hex.r == destination.r)

## Movement cannot stay in place, leave the board, exceed unit range or end
## in a cell occupied at the start of the activation.
legal_move : Str, Hex, Hex, List(Hex) -> Bool
legal_move = |kind, from, destination, occupied|
    on_board(from) and on_board(destination) and
        axial_distance(from, destination) > 0 and
        axial_distance(from, destination) <= move_range(kind) and
        !contains_hex(occupied, destination)

legal_attack : Str, Str, Hex, Hex, Str -> Bool
legal_attack = |kind, from_terrain, attacker, target, target_terrain|
    on_board(attacker) and on_board(target) and
        axial_distance(attacker, target) > 0 and
        axial_distance(attacker, target) <= attack_range(kind, from_terrain) and
        attack_power(kind, target_terrain) > 0

## Oracle: axial distance is symmetric and each of the six neighbours is one
## step away. The cube-coordinate rule is checked on a small point corpus.
origin = { q: 0, r: 0 }
neighbors = [
    { q: 1, r: 0 }, { q: 1, r: -1 }, { q: 0, r: -1 },
    { q: -1, r: 0 }, { q: -1, r: 1 }, { q: 0, r: 1 },
]
expect List.all(neighbors, |hex| axial_distance(origin, hex) == 1)
expect List.all([
    { q: -3, r: 2 }, { q: 2, r: -3 }, { q: 1, r: 1 }, { q: -2, r: -1 },
], |left| List.all(neighbors, |step|
    axial_distance(left, step) == axial_distance(step, left)
))

## Oracle: movement/attack ranges and terrain modifiers match the rules in
## the issue summary, and illegal off-board or occupied moves are rejected.
expect move_range("infantry") == 1 and move_range("archer") == 1 and move_range("rider") == 2
expect attack_range("archer", "plain") == 2 and attack_range("archer", "hill") == 3
expect attack_power("infantry", "plain") == 2 and attack_power("infantry", "forest") == 1
expect legal_move("rider", origin, { q: 2, r: -1 }, [])
expect !legal_move("infantry", origin, { q: 2, r: -1 }, [])
expect !legal_move("rider", origin, { q: 1, r: 0 }, [{ q: 1, r: 0 }])
expect !legal_move("rider", origin, { q: 4, r: 0 }, [])
expect legal_attack("archer", "hill", origin, { q: 2, r: -1 }, "forest")
expect !legal_attack("infantry", "plain", origin, { q: 2, r: -1 }, "plain")

## Oracle: the seeded terrain layout repeats exactly; changing the seed flips
## the two terrain variants without changing the shrine or board geometry.
expect terrain(4, origin) == "shrine" and terrain(4, { q: 1, r: -1 }) == "hill"
expect terrain(5, { q: 1, r: -1 }) == "forest" and terrain(5, { q: -1, r: 1 }) == "hill"
expect List.all(neighbors, on_board) and !on_board({ q: 3, r: 1 })
expect terrain(7, { q: 1, r: -1 }) == terrain(9, { q: 1, r: -1 })
