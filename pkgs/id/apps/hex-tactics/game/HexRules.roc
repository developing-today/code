## Pure rules for Hex Tactics: an axial hexagon board of radius three,
## seeded terrain, unit ranges and legal moves and attacks.
Hex : { q : I64, r : I64 }

HexRules := {}.{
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

    ## Escalating stage name for the 3-stage campaign skirmish.
    stage_label : U64 -> Str
    stage_label = |stage|
        if stage <= 1 { "Twin Pass" }
        else if stage == 2 { "Highland Ridge" }
        else { "Citadel Grove" }

    ## Escalating map terrain. Stage 1 matches `terrain(seed, hex)` exactly
    ## so canonical seed tests stay unchanged. Stage 2 adds a diagonal hill
    ## ridge with flanking cover; Stage 3 surrounds the shrine with cover.
    stage_terrain : U64, U64, Hex -> Str
    stage_terrain = |stage, seed, hex|
        if hex.q == 0 and hex.r == 0 {
            "shrine"
        } else if stage <= 1 {
            terrain(seed, hex)
        } else if stage == 2 {
            even = seed % 2 == 0
            if (hex.q == 1 and hex.r == -1) or (hex.q == -1 and hex.r == 1) {
                "hill"
            } else if (hex.q == 1 and hex.r == 0) or (hex.q == -1 and hex.r == 0) {
                if even { "hill" } else { "forest" }
            } else if (hex.q == 2 and hex.r == -2) or (hex.q == -2 and hex.r == 2) {
                "forest"
            } else {
                "plain"
            }
        } else {
            if (hex.q == 2 and hex.r == -2) or (hex.q == -2 and hex.r == 2) or (hex.q == 1 and hex.r == -1) or (hex.q == -1 and hex.r == 1) {
                if (seed % 2 == 0) and ((hex.q == 1 and hex.r == -1) or (hex.q == -1 and hex.r == 1)) { "hill" } else { "forest" }
            } else if (hex.q == 0 and hex.r == 1) or (hex.q == 0 and hex.r == -1) {
                "forest"
            } else if (hex.q == 2 and hex.r == -1) or (hex.q == -2 and hex.r == 1) {
                "hill"
            } else {
                "plain"
            }
        }

    move_range : Str -> U64
    move_range = |kind|
        if kind == "rider" { 2 } else { 1 }

    attack_range : Str, Str -> U64
    attack_range = |kind, from_terrain| {
        base = if kind == "archer" { 2 } else { 1 }
        if from_terrain == "hill" { base + 1 } else { base }
    }

    ## Forest takes one point off a hit, but every hit in range lands for at
    ## least one.
    attack_power : Str, Str -> U64
    attack_power = |kind, target_terrain| {
        base = if kind == "archer" { 1 } else { 2 }
        defense = if target_terrain == "forest" { 1 } else { 0 }
        if base > defense { base - defense } else { 1 }
    }

    ## A target is flanked when another living ally (not the attacker) is
    ## adjacent to it.
    is_flanking : Hex, Hex, List(Hex) -> Bool
    is_flanking = |attacker, target, ally_hexes|
        List.any(ally_hexes, |ally|
            !(ally.q == attacker.q and ally.r == attacker.r) and
                axial_distance(ally, target) == 1)

    ## Flanking adds +1 bonus damage on top of terrain-adjusted attack power.
    flank_damage : Str, Str, Bool -> U64
    flank_damage = |kind, target_terrain, flanked|
        attack_power(kind, target_terrain) + (if flanked { 1 } else { 0 })

    ## Injective pointy-top projection from radius-3 axial hexes onto a
    ## compact 15x15 declarative tile grid (`x` in `1..13`, `y` in `1..13`).
    axial_to_grid : Hex -> { x : U64, y : U64 }
    axial_to_grid = |hex| {
        gx_i = 2 * hex.q + hex.r + 7
        gy_i = 2 * hex.r + 7
        gx = if gx_i < 0 { 0 } else if gx_i > 14 { 14 } else { gx_i.to_u64_wrap() }
        gy = if gy_i < 0 { 0 } else if gy_i > 14 { 14 } else { gy_i.to_u64_wrap() }
        { x: gx, y: gy }
    }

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
}

## Oracle: axial distance is symmetric and each of the six neighbours is one
## step away. The cube-coordinate rule is checked on a small point corpus.
origin = { q: 0, r: 0 }
neighbors = [
    { q: 1, r: 0 }, { q: 1, r: -1 }, { q: 0, r: -1 },
    { q: -1, r: 0 }, { q: -1, r: 1 }, { q: 0, r: 1 },
]
expect List.all(neighbors, |hex| HexRules.axial_distance(origin, hex) == 1)
expect List.all([
    { q: -3, r: 2 }, { q: 2, r: -3 }, { q: 1, r: 1 }, { q: -2, r: -1 },
], |left| List.all(neighbors, |step|
    HexRules.axial_distance(left, step) == HexRules.axial_distance(step, left)
))

## Oracle: movement/attack ranges and terrain modifiers match the rules in
## the issue summary, and illegal off-board or occupied moves are rejected.
expect HexRules.move_range("infantry") == 1 and HexRules.move_range("archer") == 1 and HexRules.move_range("rider") == 2
expect HexRules.attack_range("archer", "plain") == 2 and HexRules.attack_range("archer", "hill") == 3
expect HexRules.attack_power("infantry", "plain") == 2 and HexRules.attack_power("infantry", "forest") == 1
expect HexRules.attack_power("archer", "plain") == 1 and HexRules.attack_power("archer", "forest") == 1
expect HexRules.legal_move("rider", origin, { q: 2, r: -1 }, [])
expect !HexRules.legal_move("infantry", origin, { q: 2, r: -1 }, [])
expect !HexRules.legal_move("rider", origin, { q: 1, r: 0 }, [{ q: 1, r: 0 }])
expect !HexRules.legal_move("rider", origin, { q: 4, r: 0 }, [])
expect HexRules.legal_attack("archer", "hill", origin, { q: 2, r: -1 }, "forest")
expect !HexRules.legal_attack("infantry", "plain", origin, { q: 2, r: -1 }, "plain")

## Oracle: the seeded terrain layout repeats exactly; changing the seed flips
## the two terrain variants without changing the shrine or board geometry.
expect HexRules.terrain(4, origin) == "shrine" and HexRules.terrain(4, { q: 1, r: -1 }) == "hill"
expect HexRules.terrain(5, { q: 1, r: -1 }) == "forest" and HexRules.terrain(5, { q: -1, r: 1 }) == "hill"
expect List.all(neighbors, HexRules.on_board) and !HexRules.on_board({ q: 3, r: 1 })
expect HexRules.terrain(7, { q: 1, r: -1 }) == HexRules.terrain(9, { q: 1, r: -1 })

## Oracle: escalating stages preserve Stage 1 parity, add Highland Ridge hills
## (Stage 2) and Citadel Grove shrine cover (Stage 3).
expect HexRules.stage_label(1) == "Twin Pass" and HexRules.stage_label(2) == "Highland Ridge" and HexRules.stage_label(3) == "Citadel Grove"
expect HexRules.stage_terrain(1, 4, { q: 1, r: -1 }) == HexRules.terrain(4, { q: 1, r: -1 })
expect HexRules.stage_terrain(2, 4, { q: 1, r: -1 }) == "hill" and HexRules.stage_terrain(2, 4, { q: -1, r: 1 }) == "hill"
expect HexRules.stage_terrain(2, 4, { q: 2, r: -2 }) == "forest"
expect HexRules.stage_terrain(3, 4, { q: 0, r: 1 }) == "forest" and HexRules.stage_terrain(3, 4, { q: 2, r: -1 }) == "hill"
expect HexRules.stage_terrain(3, 5, origin) == "shrine"

## Oracle: flanking requires a distinct living ally adjacent to target and adds +1 damage.
expect HexRules.is_flanking({ q: 0, r: 1 }, origin, [{ q: 0, r: 1 }, { q: 1, r: 0 }])
expect !HexRules.is_flanking({ q: 0, r: 1 }, origin, [{ q: 0, r: 1 }, { q: 2, r: 0 }])
expect HexRules.flank_damage("infantry", "forest", Bool.True) == 2
expect HexRules.flank_damage("archer", "plain", Bool.False) == 1

## Oracle: axial_to_grid maps the center shrine to (7,7) and keeps all corners in bounds.
expect HexRules.axial_to_grid(origin) == { x: 7, y: 7 }
expect HexRules.axial_to_grid({ q: -3, r: 0 }).x == 1 and HexRules.axial_to_grid({ q: 3, r: 0 }).x == 13
expect HexRules.axial_to_grid({ q: 0, r: -3 }).y == 1 and HexRules.axial_to_grid({ q: 0, r: 3 }).y == 13

