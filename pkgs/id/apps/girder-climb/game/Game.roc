import lib.Key
import lib.RocJson
import rng.Rng

# Girder Climb — four-stage arcade ladder-and-barrel platformer.
#
# Inspired by classic arcade construction-site platformers:
#   Stage 1 (Barrel Foundry)   — Sloped girders, solid & broken ladders, smart rolling barrels,
#                                oil drum igniting Spark chasers, 2 grab-and-smash Iron Hammers.
#   Stage 2 (Conveyor Factory) — Alternating conveyor belts, Cement Tubs riding toward the
#                                central oil drum, retracting top ladders, bonus pickups.
#   Stage 3 (Elevator Shafts)  — Dual moving elevator columns over lethal drop pits, parabolic
#                                bouncing Coil Springs across the top girder.
#   Stage 4 (Rivet Summit)     — 8 golden rivets anchoring the Iron Ape boss tower; knock them
#                                all out while dodging Sparks and ground-pounds to drop the Ape
#                                and advance to Loop 2+ at higher speed and aggression.
#
# All coordinates are exact 64-bit signed integers (zero floats) for byte-identical replay.

Pos : {
    x : I64,
    y : I64,
}

Pickup : {
    x : I64,
    y : I64,
    pts : U64,
    label : Str,
}

Hazard : {
    kind : Str,
    x : I64,
    y : I64,
    dir : I64,
    bounce : U64,
    jumped : Bool,
}

Ladder : {
    x : I64,
    top_y : I64,
    bot_y : I64,
    broken : Bool,
    retract_phase : U64,
}

SpriteFrameData : {
    ms : U64,
    pixels : List(U64),
}

SpriteDefData : {
    name : Str,
    slot : Str,
    width : U64,
    height : U64,
    frames : List(SpriteFrameData),
}

Model : {
    seed : U64,
    rng : U64,
    stage : U64,
    loop : U64,
    ticks : U64,
    px : I64,
    py : I64,
    facing : Str,
    jump_ticks : U64,
    coyote_ticks : U64,
    jump_buffer : U64,
    fall_start_y : I64,
    climbing : Bool,
    jump_over_count : U64,
    lives : U64,
    score : U64,
    best_score : U64,
    bonus : U64,
    bonus_tick : U64,
    hammer_ticks : U64,
    hammer_combo : U64,
    phase : Str,
    paused : Bool,
    show_help : Bool,
    ape_tick : U64,
    ape_pound : U64,
    elev_a_y : I64,
    elev_b_y : I64,
    elev_a_dir : I64,
    elev_b_dir : I64,
    hazards : List(Hazard),
    hammers : List(Pos),
    pickups : List(Pickup),
    rivets : List(Pos),
    cues : List(Str),
    notice : Str,
    hint_debt : U64,
    relief : U64,
    run : U64,
}

Game := {}.{
    State : Model
    SpriteFrame : SpriteFrameData
    SpriteDef : SpriteDefData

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

    palette : List(Str)
    palette = grove_palette

    sprites : List(SpriteDefData)
    sprites = sprite_defs

    sprite_manifest_json : Str
    sprite_manifest_json = encode_sprite_manifest(sprite_defs)

    stage_name : U64 -> Str
    stage_name = stage_title

    is_solid : U64, I64, I64, List(Pos) -> Bool
    is_solid = |st, x, y, rv| has_girder(st, x, y, rv)

    ladders_for : U64 -> List(Ladder)
    ladders_for = stage_ladders
}

# --- constants & bounds ------------------------------------------------------

board_w : I64
board_w = 28

board_h : I64
board_h = 23

max_hazards : U64
max_hazards = 12

max_fall_safe : I64
max_fall_safe = 4

hammer_duration : U64
hammer_duration = 28

max_loop : U64
max_loop = 9999

max_ticks : U64
max_ticks = 1_000_000_000

max_score : U64
max_score = 1_000_000_000

# Hint assist debt: each Hint adds 1 (cap below), each point shaves 150 off
# the grade-effective score; stage clears repay 1, loop clears repay 2.
# Debt survives restart/quit/loss and travels in snapshots, so it cannot be
# laundered by resetting. Relief (loss easing, cap 2) likewise survives and
# shaves 400/level off grade-effective score, so farming losses for an
# easier board is never grade-positive.
max_hint_debt : U64
max_hint_debt = 6

max_relief : U64
max_relief = 2

elev_min_y : I64
elev_min_y = 6

elev_max_y : I64
elev_max_y = 20

default_seed : U64
default_seed = 2685821657736338717

# Grove / id-sprites compatible 33-color palette (index 0 is transparent).
grove_palette : List(Str)
grove_palette = [
    "",
    "#181425",
    "#262b44",
    "#3a4466",
    "#5a6988",
    "#8b9bb4",
    "#c0cbdc",
    "#ffffff",
    "#ff0044",
    "#e43b44",
    "#be4a2f",
    "#d77643",
    "#ead4aa",
    "#feae34",
    "#fee761",
    "#63c74d",
    "#3e8948",
    "#265c42",
    "#193c3e",
    "#0099db",
    "#2ce8f5",
    "#124e89",
    "#68386c",
    "#b55088",
    "#f6757a",
    "#733e39",
    "#b86f50",
    "#e8b796",
    "#3e2731",
    "#743f39",
    "#a22633",
    "#ff6b6b",
    "#ffd54f",
]

# Compact 8x8 indexed pixel sprite frames (0 = transparent, 1..32 = grove_palette).
sprite_defs : List(SpriteDefData)
sprite_defs = [
    {
        name: "hero",
        slot: "hero",
        width: 8,
        height: 8,
        frames: [
            {
                # Idle
                ms: 240,
                pixels: [
                    0, 0, 9, 9, 9, 0, 0, 0,
                    0, 9, 9, 9, 9, 9, 0, 0,
                    0, 27, 27, 1, 27, 0, 0, 0,
                    0, 27, 27, 27, 27, 0, 0, 0,
                    0, 19, 9, 9, 19, 0, 0, 0,
                    0, 19, 13, 19, 19, 0, 0, 0,
                    0, 0, 25, 0, 25, 0, 0, 0,
                    0, 25, 25, 0, 25, 25, 0, 0,
                ],
            },
            {
                # Run
                ms: 140,
                pixels: [
                    0, 0, 9, 9, 9, 0, 0, 0,
                    0, 9, 9, 9, 9, 9, 0, 0,
                    0, 27, 27, 1, 27, 0, 0, 0,
                    0, 27, 27, 27, 27, 0, 0, 0,
                    0, 19, 9, 9, 19, 0, 0, 0,
                    0, 19, 13, 19, 0, 0, 0, 0,
                    0, 25, 0, 0, 25, 0, 0, 0,
                    25, 25, 0, 0, 0, 25, 0, 0,
                ],
            },
            {
                # Jump
                ms: 180,
                pixels: [
                    0, 0, 9, 9, 9, 0, 9, 0,
                    0, 9, 9, 9, 9, 9, 27, 0,
                    0, 27, 27, 1, 27, 0, 0, 0,
                    0, 19, 9, 9, 19, 0, 0, 0,
                    0, 19, 13, 19, 0, 0, 0, 0,
                    25, 0, 19, 0, 25, 0, 0, 0,
                    25, 0, 0, 0, 25, 25, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
            {
                # Climb
                ms: 160,
                pixels: [
                    0, 0, 9, 9, 9, 0, 0, 0,
                    0, 9, 9, 9, 9, 9, 0, 0,
                    0, 27, 9, 9, 9, 27, 0, 0,
                    0, 0, 19, 19, 19, 0, 0, 0,
                    0, 0, 19, 13, 19, 0, 0, 0,
                    0, 0, 19, 0, 19, 0, 0, 0,
                    0, 0, 25, 0, 25, 0, 0, 0,
                    0, 0, 0, 0, 25, 0, 0, 0,
                ],
            },
            {
                # Hammer swing
                ms: 120,
                pixels: [
                    0, 0, 9, 9, 9, 0, 13, 13,
                    0, 9, 9, 9, 9, 0, 11, 13,
                    0, 27, 27, 1, 27, 25, 0, 0,
                    0, 19, 9, 9, 25, 0, 0, 0,
                    0, 19, 13, 19, 0, 0, 0, 0,
                    0, 0, 25, 0, 25, 0, 0, 0,
                    0, 25, 25, 0, 25, 25, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "ape",
        slot: "boss",
        width: 8,
        height: 8,
        frames: [
            {
                # Idle
                ms: 300,
                pixels: [
                    0, 25, 25, 25, 25, 25, 0, 0,
                    25, 25, 27, 1, 27, 25, 25, 0,
                    25, 27, 27, 27, 27, 27, 25, 0,
                    25, 25, 26, 26, 26, 25, 25, 0,
                    25, 25, 26, 26, 26, 25, 25, 0,
                    0, 25, 25, 25, 25, 25, 0, 0,
                    0, 25, 0, 0, 0, 25, 0, 0,
                    25, 25, 0, 0, 0, 25, 25, 0,
                ],
            },
            {
                # Ground-pound
                ms: 150,
                pixels: [
                    25, 0, 25, 25, 25, 0, 25, 0,
                    25, 25, 27, 1, 27, 25, 25, 0,
                    25, 27, 7, 1, 7, 27, 25, 0,
                    0, 25, 26, 26, 26, 25, 0, 0,
                    25, 25, 26, 26, 26, 25, 25, 0,
                    25, 25, 25, 25, 25, 25, 25, 0,
                    14, 25, 0, 0, 0, 25, 14, 0,
                    13, 14, 0, 0, 0, 14, 13, 0,
                ],
            },
        ],
    },
    {
        name: "barrel",
        slot: "hazard",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 140,
                pixels: [
                    0, 0, 25, 25, 25, 25, 0, 0,
                    0, 25, 11, 11, 11, 11, 25, 0,
                    25, 4, 4, 4, 4, 4, 4, 25,
                    25, 11, 10, 11, 11, 10, 11, 25,
                    25, 4, 4, 4, 4, 4, 4, 25,
                    25, 11, 11, 10, 10, 11, 11, 25,
                    0, 25, 11, 11, 11, 11, 25, 0,
                    0, 0, 25, 25, 25, 25, 0, 0,
                ],
            },
            {
                ms: 140,
                pixels: [
                    0, 0, 25, 25, 25, 25, 0, 0,
                    0, 25, 10, 11, 11, 10, 25, 0,
                    25, 4, 4, 4, 4, 4, 4, 25,
                    25, 10, 11, 10, 10, 11, 10, 25,
                    25, 4, 4, 4, 4, 4, 4, 25,
                    25, 11, 10, 11, 11, 10, 11, 25,
                    0, 25, 11, 10, 10, 11, 25, 0,
                    0, 0, 25, 25, 25, 25, 0, 0,
                ],
            },
        ],
    },
    {
        name: "spark",
        slot: "enemy",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 120,
                pixels: [
                    0, 0, 0, 14, 0, 0, 0, 0,
                    0, 0, 14, 13, 14, 0, 0, 0,
                    0, 13, 14, 9, 13, 0, 0, 0,
                    0, 9, 7, 1, 7, 9, 0, 0,
                    0, 9, 13, 14, 13, 9, 0, 0,
                    0, 0, 9, 13, 9, 0, 0, 0,
                    0, 19, 0, 9, 0, 19, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "hammer",
        slot: "powerup",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 200,
                pixels: [
                    0, 13, 13, 13, 13, 13, 13, 0,
                    0, 13, 11, 14, 14, 11, 13, 0,
                    0, 13, 13, 13, 13, 13, 13, 0,
                    0, 0, 0, 25, 25, 0, 0, 0,
                    0, 0, 0, 25, 26, 0, 0, 0,
                    0, 0, 0, 25, 26, 0, 0, 0,
                    0, 0, 0, 25, 25, 0, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "rivet",
        slot: "objective",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 300,
                pixels: [
                    0, 0, 14, 14, 14, 14, 0, 0,
                    0, 14, 7, 14, 14, 13, 14, 0,
                    14, 14, 14, 13, 13, 13, 13, 14,
                    0, 13, 13, 11, 11, 11, 13, 0,
                    0, 0, 13, 13, 13, 13, 0, 0,
                    0, 0, 0, 11, 11, 0, 0, 0,
                    0, 0, 0, 13, 13, 0, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
]

encode_sprite_manifest : List(SpriteDefData) -> Str
encode_sprite_manifest = |defs| {
    items = List.map(defs, |d|
        "{\"name\":\"${d.name}\",\"slot\":\"${d.slot}\",\"width\":${d.width.to_str()},\"height\":${d.height.to_str()},\"frames\":${List.len(d.frames).to_str()}}"
    )
    "[${Str.join_with(items, ",")}]"
}

# --- stage metadata & geometry -----------------------------------------------

stage_title : U64 -> Str
stage_title = |st|
    if st == 1 { "Barrel Foundry" }
    else if st == 2 { "Conveyor Factory" }
    else if st == 3 { "Elevator Shafts" }
    else { "Rivet Summit" }

captive_pos : U64 -> Pos
captive_pos = |_st| { x: 12, y: 1 }

ape_pos : U64 -> Pos
ape_pos = |st|
    if st == 1 { { x: 3, y: 5 } }
    else if st == 2 { { x: 3, y: 4 } }
    else if st == 3 { { x: 3, y: 4 } }
    else { { x: 13, y: 4 } }

oil_drum_pos : U64 -> Pos
oil_drum_pos = |st|
    if st == 1 { { x: 2, y: 21 } }
    else if st == 2 { { x: 13, y: 12 } }
    else { { x: -1, y: -1 } }

has_pos : List(Pos), I64, I64 -> Bool
has_pos = |items, x, y|
    List.any(items, |p| p.x == x and p.y == y)

# Returns the solid girder y-coordinate for a given (stage, x, y) check.
# On Stage 4, knocked-out rivets punch a 1-column gap in that girder.
has_girder_raw : U64, I64, I64 -> Bool
has_girder_raw = |st, x, y|
    if x < 0 or x >= board_w or y < 0 or y >= board_h {
        Bool.False
    } else if st == 1 {
        # Sloped girders: zigzag descent toward oil drum at (2, 21).
        (y == (if x <= 13 { 22 } else { 21 }))
            or (x <= 24 and y == (if x <= 12 { 17 } else { 18 }))
            or (x >= 3 and y == (if x <= 15 { 14 } else { 13 }))
            or (x <= 24 and y == (if x <= 12 { 9 } else { 10 }))
            or (x <= 25 and y == 6)
            or (x >= 10 and x <= 17 and y == 2)
    } else if st == 2 {
        # Horizontal conveyor factory decks.
        y == 21
            or y == 17
            or y == 13
            or y == 9
            or (x <= 25 and y == 5)
            or (x >= 10 and x <= 17 and y == 2)
    } else if st == 3 {
        # Elevator Shafts: solid islands separated by shafts at x=7..8 and x=18..19.
        on_island = x <= 5 or (x >= 10 and x <= 16) or x >= 21
        (on_island and (y == 20 or y == 15 or y == 10))
            or (x <= 25 and y == 5)
            or (x >= 10 and x <= 17 and y == 2)
    } else {
        # Stage 4: Rivet Summit symmetric iron tower.
        (x >= 2 and x <= 25 and (y == 20 or y == 15 or y == 10 or y == 5))
            or (x >= 10 and x <= 17 and y == 2)
    }

# Original rivet anchors on Stage 4 (2 per girder tier = 8 total).
initial_rivets : List(Pos)
initial_rivets = [
    { x: 6, y: 20 },
    { x: 21, y: 20 },
    { x: 6, y: 15 },
    { x: 21, y: 15 },
    { x: 6, y: 10 },
    { x: 21, y: 10 },
    { x: 6, y: 5 },
    { x: 21, y: 5 },
]

has_girder : U64, I64, I64, List(Pos) -> Bool
has_girder = |st, x, y, rivets|
    if st == 4 and has_pos(initial_rivets, x, y) and !has_pos(rivets, x, y) {
        Bool.False
    } else {
        has_girder_raw(st, x, y)
    }

# Conveyor push direction on Stage 2 (-1 left, +1 right, 0 static).
conveyor_dir : U64, U64, I64, I64 -> I64
conveyor_dir = |st, ticks, x, y|
    if st != 2 {
        0
    } else if y == 16 {
        1
    } else if y == 12 {
        if x < 13 { 1 } else if x > 13 { -1 } else { 0 }
    } else if y == 8 {
        if (ticks / 32) % 2 == 0 { -1 } else { 1 }
    } else {
        0
    }

# Stage 3 moving elevator car check (each car spans 2 columns).
on_elevator_a : U64, I64, I64, I64 -> Bool
on_elevator_a = |st, elev_a_y, x, y|
    st == 3 and (x == 7 or x == 8) and y == elev_a_y

on_elevator_b : U64, I64, I64, I64 -> Bool
on_elevator_b = |st, elev_b_y, x, y|
    st == 3 and (x == 18 or x == 19) and y == elev_b_y

floor_under : Model, I64, I64 -> Bool
floor_under = |m, x, y|
    has_girder(m.stage, x, y + 1, m.rivets)
        or on_elevator_a(m.stage, m.elev_a_y, x, y + 1)
        or on_elevator_b(m.stage, m.elev_b_y, x, y + 1)

# --- ladders -----------------------------------------------------------------

stage_ladders : U64 -> List(Ladder)
stage_ladders = |st|
    if st == 1 {
        [
            { x: 22, top_y: 17, bot_y: 20, broken: Bool.False, retract_phase: 0 },
            { x: 9, top_y: 16, bot_y: 21, broken: Bool.True, retract_phase: 0 },
            { x: 5, top_y: 13, bot_y: 16, broken: Bool.False, retract_phase: 0 },
            { x: 14, top_y: 13, bot_y: 17, broken: Bool.False, retract_phase: 0 },
            { x: 20, top_y: 12, bot_y: 17, broken: Bool.True, retract_phase: 0 },
            { x: 22, top_y: 9, bot_y: 12, broken: Bool.False, retract_phase: 0 },
            { x: 11, top_y: 8, bot_y: 13, broken: Bool.True, retract_phase: 0 },
            { x: 7, top_y: 5, bot_y: 8, broken: Bool.False, retract_phase: 0 },
            { x: 20, top_y: 5, bot_y: 9, broken: Bool.False, retract_phase: 0 },
            { x: 14, top_y: 1, bot_y: 5, broken: Bool.False, retract_phase: 0 },
        ]
    } else if st == 2 {
        [
            { x: 4, top_y: 16, bot_y: 20, broken: Bool.False, retract_phase: 0 },
            { x: 23, top_y: 16, bot_y: 20, broken: Bool.False, retract_phase: 0 },
            { x: 10, top_y: 12, bot_y: 16, broken: Bool.False, retract_phase: 0 },
            { x: 17, top_y: 12, bot_y: 16, broken: Bool.False, retract_phase: 0 },
            { x: 6, top_y: 8, bot_y: 12, broken: Bool.False, retract_phase: 0 },
            { x: 21, top_y: 8, bot_y: 12, broken: Bool.False, retract_phase: 0 },
            { x: 5, top_y: 4, bot_y: 8, broken: Bool.False, retract_phase: 1 },
            { x: 22, top_y: 4, bot_y: 8, broken: Bool.False, retract_phase: 2 },
            { x: 14, top_y: 1, bot_y: 4, broken: Bool.False, retract_phase: 0 },
        ]
    } else if st == 3 {
        [
            { x: 3, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 13, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 23, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 3, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 13, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 23, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 3, top_y: 4, bot_y: 9, broken: Bool.False, retract_phase: 0 },
            { x: 13, top_y: 4, bot_y: 9, broken: Bool.False, retract_phase: 0 },
            { x: 23, top_y: 4, bot_y: 9, broken: Bool.False, retract_phase: 0 },
            { x: 14, top_y: 1, bot_y: 4, broken: Bool.False, retract_phase: 0 },
        ]
    } else {
        [
            { x: 3, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 11, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 16, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 24, top_y: 14, bot_y: 19, broken: Bool.False, retract_phase: 0 },
            { x: 3, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 10, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 17, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 24, top_y: 9, bot_y: 14, broken: Bool.False, retract_phase: 0 },
            { x: 3, top_y: 4, bot_y: 9, broken: Bool.False, retract_phase: 0 },
            { x: 24, top_y: 4, bot_y: 9, broken: Bool.False, retract_phase: 0 },
            { x: 14, top_y: 1, bot_y: 4, broken: Bool.False, retract_phase: 0 },
        ]
    }

ladder_extended : Ladder, U64 -> Bool
ladder_extended = |lad, ticks|
    if lad.retract_phase == 0 {
        Bool.True
    } else if lad.retract_phase == 1 {
        (ticks % 24) < 15
    } else {
        (ticks % 24) >= 9
    }

is_ladder_gap : Ladder, I64 -> Bool
is_ladder_gap = |lad, y| {
    mid = (lad.top_y + lad.bot_y) / 2
    lad.broken and (y == mid or y == mid + 1)
}

can_climb_up : U64, U64, I64, I64 -> Bool
can_climb_up = |st, ticks, x, y|
    List.any(stage_ladders(st), |lad|
        lad.x == x
            and !lad.broken
            and ladder_extended(lad, ticks)
            and y > lad.top_y
            and y <= lad.bot_y
    )

can_climb_down : U64, U64, I64, I64 -> Bool
can_climb_down = |st, ticks, x, y|
    List.any(stage_ladders(st), |lad|
        lad.x == x
            and !lad.broken
            and ladder_extended(lad, ticks)
            and y >= lad.top_y
            and y < lad.bot_y
    )

ladder_top_for_hazard : U64, U64, I64, I64 -> Bool
ladder_top_for_hazard = |st, ticks, x, y|
    List.any(stage_ladders(st), |lad|
        lad.x == x and ladder_extended(lad, ticks) and y == lad.top_y
    )

# --- stage setup -------------------------------------------------------------

stage_spawn : U64 -> Pos
stage_spawn = |st|
    if st == 1 { { x: 6, y: 21 } }
    else if st == 2 { { x: 14, y: 20 } }
    else if st == 3 { { x: 2, y: 19 } }
    else { { x: 8, y: 19 } }

stage_hammers : U64 -> List(Pos)
stage_hammers = |st|
    if st == 1 { [{ x: 17, y: 16 }, { x: 3, y: 7 }] }
    else if st == 2 { [{ x: 20, y: 15 }, { x: 9, y: 7 }] }
    else if st == 3 { [{ x: 11, y: 13 }] }
    else { [{ x: 13, y: 13 }, { x: 13, y: 8 }] }

stage_pickups : U64 -> List(Pickup)
stage_pickups = |st|
    if st == 1 {
        [
            { x: 12, y: 16, pts: 300, label: "Umbrella" },
            { x: 24, y: 12, pts: 500, label: "Lunchbox" },
        ]
    } else if st == 2 {
        [
            { x: 3, y: 16, pts: 300, label: "Hat" },
            { x: 24, y: 12, pts: 500, label: "Umbrella" },
            { x: 14, y: 8, pts: 800, label: "Lunchbox" },
        ]
    } else if st == 3 {
        [
            { x: 14, y: 14, pts: 400, label: "Hat" },
            { x: 15, y: 9, pts: 600, label: "Umbrella" },
            { x: 24, y: 14, pts: 800, label: "Lunchbox" },
        ]
    } else {
        [
            { x: 13, y: 19, pts: 500, label: "Trophy" },
            { x: 23, y: 9, pts: 700, label: "Star" },
        ]
    }

initial_hazards : U64, U64 -> List(Hazard)
initial_hazards = |st, loop|
    if st == 1 {
        [{ kind: "barrel", x: 5, y: 5, dir: 1, bounce: 0, jumped: Bool.False }]
    } else if st == 2 {
        [
            { kind: "tub", x: 2, y: 12, dir: 1, bounce: 0, jumped: Bool.False },
            { kind: "tub", x: 25, y: 12, dir: -1, bounce: 0, jumped: Bool.False },
        ]
    } else if st == 3 {
        [{ kind: "spring", x: 5, y: 4, dir: 1, bounce: 0, jumped: Bool.False }]
    } else {
        base = [
            { kind: "spark", x: 20, y: 14, dir: -1, bounce: 0, jumped: Bool.False },
            { kind: "spark", x: 5, y: 9, dir: 1, bounce: 0, jumped: Bool.False },
        ]
        if loop >= 2 {
            List.append(base, { kind: "spark", x: 22, y: 9, dir: -1, bounce: 0, jumped: Bool.False })
        } else {
            base
        }
    }

# Bonus clock shrinks each loop (5000 -> 2500 floor) so later loops escalate
# even though the stage layouts repeat.
bonus_for_loop : U64 -> U64
bonus_for_loop = |loop|
    if loop <= 1 { 5000 }
    else if loop == 2 { 4500 }
    else if loop == 3 { 4000 }
    else if loop == 4 { 3500 }
    else if loop == 5 { 3000 }
    else { 2500 }

# S-F run grade from score alone (computed, never stored: snapshot unchanged).
# One clean loop banks roughly 25k+ (stage clears + rivets + pickups), so S
# demands a near-full loop; F is a scoreless/short run.
grade_for_score : U64 -> Str
grade_for_score = |score|
    if score >= 25000 { "S" }
    else if score >= 18000 { "A" }
    else if score >= 12000 { "B" }
    else if score >= 7000 { "C" }
    else if score >= 3000 { "D" }
    else { "F" }

effective_score : Model -> U64
effective_score = |m| {
    penalty = m.hint_debt * 150 + m.relief * 400
    if m.score > penalty { m.score - penalty } else { 0 }
}

grade_for_model : Model -> Str
grade_for_model = |m| grade_for_score(effective_score(m))

start_stage : U64, U64, U64, U64, U64, U64, U64, List(Str), Str -> Model
start_stage = |seed, rng, st, loop, lives, score, ticks, cues, notice| {
    sp = stage_spawn(st)
    {
        seed,
        rng,
        stage: st,
        loop,
        ticks,
        px: sp.x,
        py: sp.y,
        facing: ">",
        jump_ticks: 0,
        coyote_ticks: 0,
        jump_buffer: 0,
        fall_start_y: sp.y,
        climbing: Bool.False,
        jump_over_count: 0,
        lives,
        score,
        best_score: score,
        bonus: bonus_for_loop(loop),
        bonus_tick: 0,
        hammer_ticks: 0,
        hammer_combo: 0,
        phase: "playing",
        paused: Bool.False,
        show_help: Bool.False,
        ape_tick: 0,
        ape_pound: 0,
        elev_a_y: 16,
        elev_b_y: 10,
        elev_a_dir: -1,
        elev_b_dir: 1,
        hazards: initial_hazards(st, loop),
        hammers: stage_hammers(st),
        pickups: stage_pickups(st),
        rivets: if st == 4 { initial_rivets } else { [] },
        cues,
        notice,
        hint_debt: 0,
        relief: 0,
        run: 0,
    }
}

init : U64 -> Model
init = |seed| {
    rng = Rng.initialize(seed)
    start_stage(seed, rng, 1, 1, 3, 0, 0, [], "Climb to the top! Jump barrels or grab an Iron Hammer [T].")
}

# --- audio helpers (M2-compatible MML + event cues) --------------------------

push_cue : List(Str), Str -> List(Str)
push_cue = |cues, cue|
    if List.contains(cues, cue) or List.len(cues) >= 8 { cues }
    else { List.append(cues, cue) }

mml_for : Model -> Str
mml_for = |m|
    if m.phase == "lost" {
        "t120 o4 l8 e-4 d4 c#4 c2 r4"
    } else if m.hammer_ticks > 0 {
        "t184 o4 l8 c8 g8 c8 g8 > c8 < g8 b-8 g8 a8 g8 f8 e8 d8 e8 f8 g8"
    } else if m.stage == 1 {
        "t144 o3 l8 c4 e-8 f8 f#8 g4 r8 c4 e-8 f8 g8 b-8 > c4 < g8 f8 e-8 c8"
    } else if m.stage == 2 {
        "t152 o3 l8 d8 r8 d8 f8 g8 f8 e8 d8 c8 r8 e8 g8 a8 g8 f8 e8"
    } else if m.stage == 3 {
        "t156 o4 l8 c8 e8 g8 > c8 < b8 g8 f8 d8 e8 g8 b-8 a8 g8 f8 e8 d8"
    } else {
        "t172 o3 l8 c8 c#8 d8 e-8 e8 r8 g8 f#8 f8 e8 e-8 d8 c#8 d8 e-8 g8"
    }

intensity_str : Model -> Str
intensity_str = |m| {
    base = 25 + (m.stage - 1) * 15 + (m.loop - 1) * 10
    hammer_boost = if m.hammer_ticks > 0 { 15 } else { 0 }
    raw = base + hammer_boost
    clamped = if raw > 100 { 100 } else { raw }
    if clamped == 100 { "1.00" }
    else if clamped < 10 { "0.0${clamped.to_str()}" }
    else { "0.${clamped.to_str()}" }
}

# --- physics helpers ---------------------------------------------------------

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

clamp_x : I64 -> I64
clamp_x = |x| if x < 0 { 0 } else if x >= board_w { board_w - 1 } else { x }

spawn_interval : Model -> U64
spawn_interval = |m| {
    base = (if m.stage == 1 { 15 } else if m.stage == 2 { 16 } else if m.stage == 3 { 14 } else { 18 }) + m.relief * 2
    drop = (m.loop - 1) * 3
    if base > drop + 6 { base - drop } else { 6 }
}

max_sparks_for : Model -> U64
max_sparks_for = |m| {
    cap = if m.stage == 4 { 3 + m.loop } else { 1 + m.loop }
    if cap > 5 { 5 } else { cap }
}

count_sparks : List(Hazard) -> U64
count_sparks = |hazards|
    List.fold(hazards, 0, |n, h| if h.kind == "spark" { n + 1 } else { n })

# Walkable horizontal move: follows gentle 1-row slopes on Stage 1.
try_walk : Model, I64 -> Model
try_walk = |m, dx| {
    nx = clamp_x(m.px + dx)
    facing = if dx < 0 { "<" } else { ">" }
    if nx == m.px {
        { ..m, notice: "ERROR: Edge of the girder - no further that way." }
    } else if m.climbing {
        # Dismount sideways if a girder is directly underneath.
        if floor_under(m, nx, m.py) {
            { ..m, px: nx, facing, climbing: Bool.False, fall_start_y: m.py, notice: "" }
        } else {
            { ..m, notice: "ERROR: No girder beside the ladder - climb to a deck first." }
        }
    } else if m.jump_ticks > 0 {
        # Horizontal air steering during a jump.
        if !has_girder(m.stage, nx, m.py, m.rivets) or m.py <= 1 {
            { ..m, px: nx, facing, notice: "" }
        } else {
            { ..m, notice: "ERROR: Girder overhead blocks that drift." }
        }
    } else if floor_under(m, nx, m.py) {
        { ..m, px: nx, facing, fall_start_y: m.py, notice: "" }
    } else if floor_under(m, nx, m.py - 1) {
        # Climb 1-row upward girder slope smoothly.
        { ..m, px: nx, py: m.py - 1, facing, fall_start_y: m.py - 1, notice: "" }
    } else if floor_under(m, nx, m.py + 1) {
        # Step 1-row downward girder slope smoothly.
        { ..m, px: nx, py: m.py + 1, facing, fall_start_y: m.py + 1, notice: "" }
    } else if floor_under(m, m.px, m.py) {
        # Walk off ledge: grant coyote time (only from solid ground, so
        # repeated sideways steps cannot re-grant it and walk across a pit).
        { ..m, px: nx, facing, coyote_ticks: 2, fall_start_y: m.py, notice: "" }
    } else {
        # Already airborne: drift one column; gravity in the tick decides.
        { ..m, px: nx, facing, notice: "" }
    }
}

try_jump : Model -> Model
try_jump = |m| {
    grounded = floor_under(m, m.px, m.py)
    if m.climbing {
        { ..m, notice: "ERROR: Can't jump from a ladder - climb to a girder first." }
    } else if m.jump_ticks == 0 and (grounded or m.coyote_ticks > 0) {
        {
            ..m,
            jump_ticks: 4,
            coyote_ticks: 0,
            jump_buffer: 0,
            fall_start_y: m.py,
            jump_over_count: 0,
            cues: push_cue(m.cues, "jump"),
            notice: "",
        }
    } else {
        { ..m, jump_buffer: 2, notice: "Jump buffered - you will hop on landing." }
    }
}

try_climb : Model, I64 -> Model
try_climb = |m, dy|
    if m.hammer_ticks > 0 {
        # Classic arcade risk-reward: cannot climb ladders while wielding a hammer!
        { ..m, notice: "ERROR: Hammer active — ladders locked!" }
    } else if m.jump_ticks > 0 {
        { ..m, notice: "ERROR: Mid-jump - land first, then climb." }
    } else if dy < 0 and can_climb_up(m.stage, m.ticks, m.px, m.py) {
        ny = m.py - 1
        still_on = can_climb_up(m.stage, m.ticks, m.px, ny)
        { ..m, py: ny, climbing: still_on and !floor_under(m, m.px, ny), fall_start_y: ny, notice: "" }
    } else if dy > 0 and can_climb_down(m.stage, m.ticks, m.px, m.py) {
        ny = m.py + 1
        still_on = can_climb_down(m.stage, m.ticks, m.px, ny)
        { ..m, py: ny, climbing: still_on and !floor_under(m, m.px, ny), fall_start_y: ny, notice: "" }
    } else {
        { ..m, notice: "ERROR: No climbable ladder here - find an H ladder (broken : / retracted . won't hold)." }
    }

# --- hazard movement & AI ----------------------------------------------------

spring_y_offset : U64 -> I64
spring_y_offset = |phase| {
    r = phase % 4
    if r == 0 { 0 } else if r == 1 { 1 } else if r == 2 { 2 } else { 1 }
}

move_barrel_or_tub : Model, Hazard -> { hazard : Option(Hazard), rng : U64, spawn_spark : Bool }
move_barrel_or_tub = |m, h| {
    # Oil drum ignition check!
    drum = oil_drum_pos(m.stage)
    if drum.x >= 0 and abs_i64(h.x - drum.x) <= 1 and abs_i64(h.y - drum.y) <= 1 {
        { hazard: None, rng: m.rng, spawn_spark: Bool.True }
    } else if h.kind == "tub" and m.stage == 2 {
        cdir = conveyor_dir(m.stage, m.ticks, h.x, h.y)
        dir = if cdir != 0 { cdir } else { h.dir }
        nx = h.x + dir
        if nx < 0 or nx >= board_w {
            { hazard: None, rng: m.rng, spawn_spark: Bool.False }
        } else if drum.x >= 0 and abs_i64(nx - drum.x) <= 1 and abs_i64(h.y - drum.y) <= 1 {
            { hazard: None, rng: m.rng, spawn_spark: Bool.True }
        } else if has_girder(m.stage, nx, h.y + 1, m.rivets) {
            { hazard: Some({ ..h, x: nx, dir }), rng: m.rng, spawn_spark: Bool.False }
        } else if h.y + 1 >= board_h {
            { hazard: None, rng: m.rng, spawn_spark: Bool.False }
        } else {
            { hazard: Some({ ..h, x: nx, y: h.y + 1, dir }), rng: m.rng, spawn_spark: Bool.False }
        }
    } else {
        # Rolling barrel AI: at ladder tops, probabilistically drop based on RNG + player X alignment.
        r1 = Rng.step(m.rng)
        on_top = ladder_top_for_hazard(m.stage, m.ticks, h.x, h.y) and h.y < board_h - 2
        aligned = m.py > h.y and abs_i64(m.px - h.x) <= 3
        threshold = if aligned { 55 } else { 25 }
        wants_drop = on_top and ((r1 % 100) < threshold)
        if wants_drop {
            { hazard: Some({ ..h, y: h.y + 1 }), rng: r1, spawn_spark: Bool.False }
        } else if !has_girder(m.stage, h.x, h.y + 1, m.rivets) {
            # Falling straight down (edge drop or down a ladder shaft).
            ny = h.y + 1
            if ny >= board_h {
                { hazard: None, rng: r1, spawn_spark: Bool.False }
            } else if has_girder(m.stage, h.x, ny + 1, m.rivets) {
                # Landed on a lower girder: reverse rolling direction!
                { hazard: Some({ ..h, y: ny, dir: 0 - h.dir }), rng: r1, spawn_spark: Bool.False }
            } else {
                { hazard: Some({ ..h, y: ny }), rng: r1, spawn_spark: Bool.False }
            }
        } else {
            nx = h.x + h.dir
            if nx < 0 or nx >= board_w {
                if h.y >= board_h - 2 {
                    { hazard: None, rng: r1, spawn_spark: Bool.False }
                } else {
                    { hazard: Some({ ..h, dir: 0 - h.dir }), rng: r1, spawn_spark: Bool.False }
                }
            } else if has_girder(m.stage, nx, h.y + 1, m.rivets) {
                { hazard: Some({ ..h, x: nx }), rng: r1, spawn_spark: Bool.False }
            } else if has_girder(m.stage, nx, h.y + 2, m.rivets) {
                # Follow gentle downward slope.
                { hazard: Some({ ..h, x: nx, y: h.y + 1 }), rng: r1, spawn_spark: Bool.False }
            } else if has_girder(m.stage, nx, h.y, m.rivets) {
                # Follow gentle upward slope.
                { hazard: Some({ ..h, x: nx, y: h.y - 1 }), rng: r1, spawn_spark: Bool.False }
            } else {
                # Roll off girder edge into free fall.
                { hazard: Some({ ..h, x: nx }), rng: r1, spawn_spark: Bool.False }
            }
        }
    }
}

Option(a) : [Some(a), None]

move_spring : Hazard -> Option(Hazard)
move_spring = |h| {
    nx = h.x + h.dir
    if nx >= 26 {
        ny = h.y + 1
        if ny >= board_h { None } else { Some({ ..h, x: nx, y: ny, dir: 0, bounce: h.bounce + 1 }) }
    } else if h.dir == 0 {
        ny = h.y + 1
        if ny >= board_h { None } else { Some({ ..h, y: ny, bounce: h.bounce + 1 }) }
    } else {
        nb = h.bounce + 1
        ny = 4 - spring_y_offset(nb)
        Some({ ..h, x: nx, y: ny, bounce: nb })
    }
}

move_spark : Model, Hazard -> { hazard : Hazard, rng : U64 }
move_spark = |m, h| {
    r1 = Rng.step(m.rng)
    # Pursue player horizontally and climb ladders when player is on a different tier.
    if m.py < h.y and can_climb_up(m.stage, m.ticks, h.x, h.y) and (r1 % 100) < 75 {
        { hazard: { ..h, y: h.y - 1 }, rng: r1 }
    } else if m.py > h.y and can_climb_down(m.stage, m.ticks, h.x, h.y) and (r1 % 100) < 60 {
        { hazard: { ..h, y: h.y + 1 }, rng: r1 }
    } else {
        target_dir = if m.px < h.x { -1 } else if m.px > h.x { 1 } else { h.dir }
        dir = if (r1 % 100) < (65 + m.loop * 5 - m.relief * 10) { target_dir } else { h.dir }
        nx = h.x + dir
        if nx < 0 or nx >= board_w {
            { hazard: { ..h, dir: 0 - dir }, rng: r1 }
        } else if has_girder(m.stage, nx, h.y + 1, m.rivets) {
            { hazard: { ..h, x: nx, dir }, rng: r1 }
        } else if has_girder(m.stage, nx, h.y + 2, m.rivets) {
            { hazard: { ..h, x: nx, y: h.y + 1, dir }, rng: r1 }
        } else if has_girder(m.stage, nx, h.y, m.rivets) {
            { hazard: { ..h, x: nx, y: h.y - 1, dir }, rng: r1 }
        } else {
            { hazard: { ..h, dir: 0 - dir }, rng: r1 }
        }
    }
}

step_hazards : Model -> Model
step_hazards = |m| {
    # Hazards advance every tick for springs/barrels on faster loops, and every other tick for sparks on Loop 1.
    spark_moves = m.loop >= 2 or (m.ticks % 2 == 0)
    barrel_moves = m.loop >= 2 or (m.ticks % 2 == 0)
    res = List.fold(m.hazards, { list: [], rng: m.rng, new_sparks: 0 }, |acc, h|
        if h.kind == "spring" {
            match move_spring(h) {
                Some(nh) => { ..acc, list: List.append(acc.list, nh) }
                None => acc
            }
        } else if h.kind == "spark" {
            if spark_moves {
                moved = move_spark({ ..m, rng: acc.rng }, h)
                { ..acc, list: List.append(acc.list, moved.hazard), rng: moved.rng }
            } else {
                { ..acc, list: List.append(acc.list, h) }
            }
        } else {
            if barrel_moves {
                moved = move_barrel_or_tub({ ..m, rng: acc.rng }, h)
                next_list = match moved.hazard {
                    Some(nh) => List.append(acc.list, nh)
                    None => acc.list
                }
                sp = if moved.spawn_spark { acc.new_sparks + 1 } else { acc.new_sparks }
                { list: next_list, rng: moved.rng, new_sparks: sp }
            } else {
                { ..acc, list: List.append(acc.list, h) }
            }
        }
    )
    existing_sparks = count_sparks(res.list)
    can_add = max_sparks_for(m)
    drum = oil_drum_pos(m.stage)
    with_sparks =
        if res.new_sparks > 0 and drum.x >= 0 and existing_sparks < can_add and List.len(res.list) < max_hazards {
            List.append(res.list, { kind: "spark", x: drum.x + 1, y: drum.y, dir: 1, bounce: 0, jumped: Bool.False })
        } else {
            res.list
        }
    { ..m, hazards: with_sparks, rng: res.rng }
}

# Ape / Tower periodic hazard spawner.
step_ape : Model -> Model
step_ape = |m| {
    interval = spawn_interval(m)
    next_tick = m.ape_tick + 1
    next_pound = if m.ape_pound > 0 { m.ape_pound - 1 } else { 0 }
    if next_tick < interval {
        { ..m, ape_tick: next_tick, ape_pound: next_pound }
    } else if List.len(m.hazards) >= max_hazards {
        { ..m, ape_tick: 0, ape_pound: 2 }
    } else if m.stage == 1 {
        {
            ..m,
            ape_tick: 0,
            ape_pound: 2,
            hazards: List.append(m.hazards, { kind: "barrel", x: 5, y: 5, dir: 1, bounce: 0, jumped: Bool.False }),
        }
    } else if m.stage == 2 {
        r1 = Rng.step(m.rng)
        side_left = (r1 % 2) == 0
        tub =
            if side_left { { kind: "tub", x: 1, y: 12, dir: 1, bounce: 0, jumped: Bool.False } }
            else { { kind: "tub", x: 26, y: 12, dir: -1, bounce: 0, jumped: Bool.False } }
        { ..m, rng: r1, ape_tick: 0, ape_pound: 2, hazards: List.append(m.hazards, tub) }
    } else if m.stage == 3 {
        {
            ..m,
            ape_tick: 0,
            ape_pound: 2,
            hazards: List.append(m.hazards, { kind: "spring", x: 5, y: 4, dir: 1, bounce: 0, jumped: Bool.False }),
        }
    } else {
        # Stage 4 boss ground-pound sends out a barrel or pursuing spark!
        r1 = Rng.step(m.rng)
        spawn_dir = if (r1 % 2) == 0 { -1 } else { 1 }
        spawn_x = if spawn_dir < 0 { 11 } else { 15 }
        kind = if count_sparks(m.hazards) < max_sparks_for(m) and (r1 % 3) == 0 { "spark" } else { "barrel" }
        {
            ..m,
            rng: r1,
            ape_tick: 0,
            ape_pound: 3,
            cues: push_cue(m.cues, "boss"),
            notice: "Iron Ape pounds the girders!",
            hazards: List.append(m.hazards, { kind, x: spawn_x, y: 4, dir: spawn_dir, bounce: 0, jumped: Bool.False }),
        }
    }
}

# --- collisions, pickups, rivets, jump-over scoring --------------------------

add_score : Model, U64 -> { score : U64, best_score : U64 }
add_score = |m, pts| {
    capped = if m.score < max_score and max_score - m.score > pts {
        m.score + pts
    } else {
        max_score
    }
    best = if capped > m.best_score { capped } else { m.best_score }
    { score: capped, best_score: best }
}

check_pickups_and_hammers : Model -> Model
check_pickups_and_hammers = |m| {
    # Grab Iron Hammer on exact tile match so mandatory ladders/corridors never auto-grab.
    h_res = List.fold(m.hammers, { keep: [], picked: Bool.False }, |acc, hm|
        if !acc.picked and m.px == hm.x and m.py == hm.y {
            { keep: acc.keep, picked: Bool.True }
        } else {
            { ..acc, keep: List.append(acc.keep, hm) }
        }
    )
    with_hammer =
        if h_res.picked {
            {
                ..m,
                hammers: h_res.keep,
                hammer_ticks: hammer_duration,
                hammer_combo: 0,
                climbing: Bool.False,
                cues: push_cue(m.cues, "powerup"),
                notice: "IRON HAMMER! Smash hazards (ladders locked!)",
            }
        } else {
            m
        }
    # Bonus pickup items.
    p_res = List.fold(with_hammer.pickups, { keep: [], gained: 0, label: "" }, |acc, pk|
        if abs_i64(with_hammer.px - pk.x) <= 1 and abs_i64(with_hammer.py - pk.y) <= 1 {
            { keep: acc.keep, gained: acc.gained + pk.pts, label: pk.label }
        } else {
            { ..acc, keep: List.append(acc.keep, pk) }
        }
    )
    if p_res.gained > 0 {
        sc = add_score(with_hammer, p_res.gained)
        {
            ..with_hammer,
            pickups: p_res.keep,
            score: sc.score,
            best_score: sc.best_score,
            cues: push_cue(push_cue(with_hammer.cues, "pickup"), "score"),
            notice: "Picked up ${p_res.label}! +${p_res.gained.to_str()}",
        }
    } else {
        with_hammer
    }
}

check_rivets : Model -> Model
check_rivets = |m|
    if m.stage != 4 or m.climbing or m.jump_ticks > 0 or !floor_under(m, m.px, m.py) {
        m
    } else {
        r_res = List.fold(m.rivets, { keep: [], knocked: 0 }, |acc, rv|
            # Only knock loose a rivet when grounded directly on its own tier (y == rv.y - 1).
            if m.px == rv.x and m.py == rv.y - 1 {
                { keep: acc.keep, knocked: acc.knocked + 1 }
            } else {
                { ..acc, keep: List.append(acc.keep, rv) }
            }
        )
        if r_res.knocked == 0 {
            m
        } else {
            pts = r_res.knocked * 200
            sc = add_score(m, pts)
            left = List.len(r_res.keep)
            c1 = push_cue(push_cue(m.cues, "pickup"), "score")
            c2 = if left <= 2 and left > 0 { push_cue(c1, "boss") } else { c1 }
            {
                ..m,
                rivets: r_res.keep,
                score: sc.score,
                best_score: sc.best_score,
                coyote_ticks: 2,
                fall_start_y: m.py,
                cues: c2,
                notice: if left == 0 {
                    "All rivets pulled! Tower collapsing!"
                } else {
                    "Rivet knocked out! +${pts.to_str()} — step clear! (${left.to_str()} left)"
                },
            }
        }
    }

check_jump_overs : Model -> Model
check_jump_overs = |m|
    if m.jump_ticks == 0 {
        m
    } else {
        res = List.fold(m.hazards, { list: [], newly: 0 }, |acc, h|
            if !h.jumped and h.x == m.px and h.y >= m.py and h.y <= m.py + 3 {
                { list: List.append(acc.list, { ..h, jumped: Bool.True }), newly: acc.newly + 1 }
            } else {
                { ..acc, list: List.append(acc.list, h) }
            }
        )
        if res.newly > 0 {
            { ..m, hazards: res.list, jump_over_count: m.jump_over_count + res.newly }
        } else {
            m
        }
    }

award_landing_jump_bonus : Model -> Model
award_landing_jump_bonus = |m| {
    cleared = List.map(m.hazards, |h| { ..h, jumped: Bool.False })
    if m.jump_over_count == 0 {
        { ..m, hazards: cleared }
    } else {
        pts = if m.jump_over_count == 1 { 100 } else if m.jump_over_count == 2 { 300 } else { 500 }
        sc = add_score(m, pts)
        c1 = push_cue(m.cues, "score")
        c2 = if m.jump_over_count >= 2 { push_cue(c1, "combo") } else { c1 }
        {
            ..m,
            hazards: cleared,
            score: sc.score,
            best_score: sc.best_score,
            jump_over_count: 0,
            cues: c2,
            notice: if m.jump_over_count >= 2 {
                "DOUBLE JUMP! +${pts.to_str()}"
            } else {
                "Jumped barrel! +${pts.to_str()}"
            },
        }
    }
}

lose_life : Model, Str -> Model
lose_life = |m, reason| {
    cues = push_cue(m.cues, "hurt")
    if m.lives <= 1 {
        {
            ..m,
            lives: 0,
            phase: "lost",
            paused: Bool.False,
            hammer_ticks: 0,
            relief: if m.relief < max_relief { m.relief + 1 } else { max_relief },
            cues,
            notice: "${reason} Game over - GRADE:${grade_for_model(m)} - [Next] restarts eased (relief), hint debt kept.",
        }
    } else {
        sp = stage_spawn(m.stage)
        {
            ..m,
            lives: m.lives - 1,
            px: sp.x,
            py: sp.y,
            facing: ">",
            jump_ticks: 0,
            coyote_ticks: 0,
            jump_buffer: 0,
            fall_start_y: sp.y,
            climbing: Bool.False,
            jump_over_count: 0,
            hammer_ticks: 0,
            hammer_combo: 0,
            bonus: bonus_for_loop(m.loop) + m.relief * 500,
            bonus_tick: 0,
            hazards: initial_hazards(m.stage, m.loop),
            cues,
            notice: "${reason} ${(m.lives - 1).to_str()} lives left.",
        }
    }
}

check_hazard_collisions : Model -> Model
check_hazard_collisions = |m| {
    boss_hit = {
        ap = ape_pos(m.stage)
        abs_i64(m.px - ap.x) <= 1 and m.py == ap.y
    }
    if boss_hit {
        # The Iron Ape is too big to smash: a hammer is no shield against it.
        lose_life(m, "Caught by the Iron Ape!")
    } else if m.hammer_ticks > 0 {
        # Smash any hazard within hammer swing reach!
        res = List.fold(m.hazards, { keep: [], smashed: 0 }, |acc, h|
            if abs_i64(m.px - h.x) <= 1 and abs_i64(m.py - h.y) <= 1 {
                { ..acc, smashed: acc.smashed + 1 }
            } else {
                { ..acc, keep: List.append(acc.keep, h) }
            }
        )
        if res.smashed > 0 {
            next_combo = m.hammer_combo + res.smashed
            pts = if next_combo == 1 { 300 } else if next_combo == 2 { 500 } else { 800 }
            sc = add_score(m, pts)
            c1 = push_cue(push_cue(m.cues, "hit"), "score")
            c2 = if next_combo >= 2 { push_cue(c1, "combo") } else { c1 }
            {
                ..m,
                hazards: res.keep,
                hammer_combo: next_combo,
                score: sc.score,
                best_score: sc.best_score,
                cues: c2,
                notice: "SMASH x${next_combo.to_str()}! +${pts.to_str()}",
            }
        } else {
            m
        }
    } else {
        hit = List.any(m.hazards, |h| h.x == m.px and h.y == m.py)
        if hit {
            lose_life(m, "Ouch! Hit a hazard!")
        } else {
            m
        }
    }
}

check_stage_clear : Model -> Model
check_stage_clear = |m|
    if m.phase != "playing" {
        m
    } else if m.stage == 4 {
        if List.is_empty(m.rivets) {
            # Relief bonus is extra time only: clear points cap at the
            # standard loop bonus so easing cannot be farmed for score.
            clear_pts = 1000 * m.loop + (if m.bonus < bonus_for_loop(m.loop) { m.bonus } else { bonus_for_loop(m.loop) })
            sc = add_score(m, clear_pts)
            cues = push_cue(push_cue(push_cue(push_cue(m.cues, "boss"), "explosion"), "levelup"), "score")
            next_loop = if m.loop < max_loop { m.loop + 1 } else { max_loop }
            next_m = start_stage(
                m.seed,
                m.rng,
                1,
                next_loop,
                m.lives,
                sc.score,
                m.ticks,
                cues,
                "Iron Ape defeated! +${clear_pts.to_str()} — Loop ${next_loop.to_str()}! GRADE:${grade_for_score(if sc.score > (if m.hint_debt >= 2 { m.hint_debt - 2 } else { 0 }) * 150 { sc.score - (if m.hint_debt >= 2 { m.hint_debt - 2 } else { 0 }) * 150 } else { 0 })}",
            )
            # Win escalates: relief is spent, hint debt repaid by 2.
            { ..next_m, best_score: sc.best_score, hint_debt: if m.hint_debt >= 2 { m.hint_debt - 2 } else { 0 }, relief: 0, run: m.run }
        } else {
            m
        }
    } else {
        # Reach the captive on the summit deck!
        if m.py == 1 and m.px >= 11 and m.px <= 16 {
            clear_pts = 500 * m.stage + (if m.bonus < bonus_for_loop(m.loop) { m.bonus } else { bonus_for_loop(m.loop) })
            sc = add_score(m, clear_pts)
            cues = push_cue(push_cue(m.cues, "levelup"), "score")
            next_stage = m.stage + 1
            next_m = start_stage(
                m.seed,
                m.rng,
                next_stage,
                m.loop,
                m.lives,
                sc.score,
                m.ticks,
                cues,
                "Stage cleared! +${clear_pts.to_str()} — ${stage_title(next_stage)}!",
            )
            {
                ..next_m,
                best_score: sc.best_score,
                bonus: bonus_for_loop(m.loop) + m.relief * 500,
                hint_debt: if m.hint_debt > 0 { m.hint_debt - 1 } else { 0 },
                relief: m.relief,
                run: m.run,
            }
        } else {
            m
        }
    }

# --- main tick & update ------------------------------------------------------

step_one_elevator : I64, I64 -> { y : I64, dir : I64 }
step_one_elevator = |y, dir|
    if y + dir < elev_min_y {
        { y: elev_min_y + 1, dir: 1 }
    } else if y + dir > elev_max_y {
        { y: elev_max_y - 1, dir: -1 }
    } else {
        { y: y + dir, dir }
    }

step_elevators : Model -> Model
step_elevators = |m|
    if m.stage != 3 or (m.ticks % 2 != 0) {
        m
    } else {
        # Bounce smoothly between y=6 and y=20 (never overlapping the solid y=5 girder or wrapping).
        riding_a = !m.climbing
            and m.jump_ticks == 0
            and on_elevator_a(m.stage, m.elev_a_y, m.px, m.py + 1)
            and !has_girder(m.stage, m.px, m.py + 1, m.rivets)
        riding_b = !m.climbing
            and m.jump_ticks == 0
            and on_elevator_b(m.stage, m.elev_b_y, m.px, m.py + 1)
            and !has_girder(m.stage, m.px, m.py + 1, m.rivets)
        ea = step_one_elevator(m.elev_a_y, m.elev_a_dir)
        eb = step_one_elevator(m.elev_b_y, m.elev_b_dir)
        ny =
            if riding_a { ea.y - 1 }
            else if riding_b { eb.y - 1 }
            else { m.py }
        {
            ..m,
            elev_a_y: ea.y,
            elev_b_y: eb.y,
            elev_a_dir: ea.dir,
            elev_b_dir: eb.dir,
            py: ny,
            fall_start_y: if riding_a or riding_b { ny } else { m.fall_start_y },
        }
    }

step_player_vertical : Model -> Model
step_player_vertical = |m|
    if m.climbing {
        # Verify retracting ladder didn't disappear under the player on Stage 2!
        if !can_climb_up(m.stage, m.ticks, m.px, m.py) and !can_climb_down(m.stage, m.ticks, m.px, m.py) {
            { ..m, climbing: Bool.False, fall_start_y: m.py }
        } else {
            m
        }
    } else if m.jump_ticks > 0 {
        # Jump arc: ticks 4, 3 rise (dy = -1); ticks 2, 1 descend (dy = +1).
        rising = m.jump_ticks >= 3
        ny = if rising {
            if m.py > 0 { m.py - 1 } else { 0 }
        } else {
            m.py + 1
        }
        nt = m.jump_ticks - 1
        landed = !rising and floor_under(m, m.px, ny)
        if landed or nt == 0 {
            moved = { ..m, py: ny, jump_ticks: 0, fall_start_y: if landed { ny } else { m.fall_start_y } }
            if landed { award_landing_jump_bonus(moved) } else { moved }
        } else {
            { ..m, py: ny, jump_ticks: nt }
        }
    } else if floor_under(m, m.px, m.py) {
        buffered = { ..m, coyote_ticks: 0, fall_start_y: m.py }
        if buffered.jump_buffer > 0 {
            try_jump({ ..buffered, jump_buffer: 0 })
        } else {
            buffered
        }
    } else {
        # Gravity fall (brief coyote grace before dropping so rivet pulls and ledges feel fair).
        if m.coyote_ticks > 0 {
            { ..m, coyote_ticks: m.coyote_ticks - 1 }
        } else {
            ny = m.py + 1
            if ny >= board_h {
                lose_life(m, "Fell down the shaft!")
            } else if floor_under(m, m.px, ny) {
                drop = ny - m.fall_start_y
                if drop > max_fall_safe {
                    lose_life(m, "Hard fall!")
                } else {
                    award_landing_jump_bonus({ ..m, py: ny, coyote_ticks: 0, fall_start_y: ny })
                }
            } else {
                { ..m, py: ny }
            }
        }
    }

step_conveyor_drift : Model -> Model
step_conveyor_drift = |m|
    if m.stage != 2 or m.climbing or m.jump_ticks > 0 or (m.ticks % 3 != 0) {
        m
    } else {
        cd = conveyor_dir(m.stage, m.ticks, m.px, m.py)
        if cd != 0 {
            nx = clamp_x(m.px + cd)
            { ..m, px: nx }
        } else {
            m
        }
    }

tick : Model -> Model
tick = |m|
    if m.phase != "playing" or m.paused or m.show_help {
        m
    } else {
        base = {
            ..m,
            ticks: if m.ticks < max_ticks { m.ticks + 1 } else { max_ticks },
            hammer_ticks: if m.hammer_ticks > 0 { m.hammer_ticks - 1 } else { 0 },
            jump_buffer: if m.jump_buffer > 0 { m.jump_buffer - 1 } else { 0 },
        }
        # Bonus timer countdown (drops 100 every 12 ticks).
        timed =
            if base.bonus_tick + 1 >= 12 {
                if base.bonus <= 100 {
                    lose_life({ ..base, bonus: 0, bonus_tick: 0 }, "Out of time!")
                } else {
                    { ..base, bonus: base.bonus - 100, bonus_tick: 0 }
                }
            } else {
                { ..base, bonus_tick: base.bonus_tick + 1 }
            }
        if timed.phase != "playing" {
            timed
        } else {
            m1 = step_elevators(timed)
            m2 = step_conveyor_drift(m1)
            m3 = step_player_vertical(m2)
            if m3.phase != "playing" {
                m3
            } else {
                m4 = check_jump_overs(m3)
                m5 = step_ape(m4)
                m6 = step_hazards(m5)
                m7 = check_pickups_and_hammers(m6)
                m8 = check_rivets(m7)
                m9 = check_hazard_collisions(m8)
                check_stage_clear(m9)
            }
        }
    }

# Named proximity / timer warning shown in view (computed, not stored: snapshot unchanged).
danger_tag : Model -> Str
danger_tag = |m|
    if m.phase != "playing" {
        "  DANGER: run over - [Next] or [Restart] starts a fresh climb (relief eases it, hint debt kept)."
    } else if List.any(m.hazards, |h| abs_i64(m.px - h.x) <= 2 and abs_i64(m.py - h.y) <= 1) {
        "  DANGER: hazard close - Jump, move, or smash it with a hammer!"
    } else if abs_i64(m.px - ape_pos(m.stage).x) <= 2 and m.py == ape_pos(m.stage).y {
        "  DANGER: Iron Ape close - Jump clear, a hammer won't shield you!"
    } else if m.bonus <= 500 {
        "  DANGER: bonus almost out - reach the goal now!"
    } else if m.stage == 4 and m.ape_pound > 0 {
        "  DANGER: Iron Ape is pounding the girders!"
    } else if m.hammer_ticks > 0 and m.hammer_ticks <= 4 {
        "  DANGER: hammer expiring - ladders unlock soon!"
    } else if m.show_help {
        "  DANGER: help open - world frozen; [Next] closes help."
    } else if m.paused {
        "  DANGER: paused - world frozen; [Next] or [Pause] resumes."
    } else {
        "  DANGER: none right now - keep climbing."
    }

goal_line : Model -> Str
goal_line = |m|
    if m.phase == "lost" {
        "GOAL: run over - [Next] or [Restart] starts a fresh climb; final GRADE is in the header."
    } else if m.stage == 4 {
        "GOAL: pull all 8 rivets (R) - ${List.len(m.rivets).to_str()} left - to drop the Iron Ape and win the loop."
    } else {
        "GOAL: climb the H ladders to the captive (&) on the summit deck; dodge or Jump hazards."
    }

# Contextual, non-advancing guidance for the Hint button / word command.
hint_for : Model -> Str
hint_for = |m|
    if m.phase == "lost" {
        "Hint: game over - [Next] or [Restart] starts a fresh climb (best score kept)."
    } else if m.paused {
        "Hint: paused - [Next] or resume continues; [Restart] resets the run."
    } else if m.hammer_ticks > 0 {
        "Hint: hammer active (${m.hammer_ticks.to_str()} ticks) - smash hazards, ladders are locked until it expires."
    } else if m.bonus <= 500 {
        "Hint: DANGER, bonus almost out - ${goal_line(m)}"
    } else if List.any(m.hazards, |h| abs_i64(m.px - h.x) <= 2 and abs_i64(m.py - h.y) <= 1) {
        "Hint: DANGER, hazard close - [Jump] over it (+100/+300/+500) or step away. ${goal_line(m)}"
    } else if m.stage == 4 {
        "Hint: ${goal_line(m)} Step clear after each rivet - the girder gap drops you."
    } else if m.stage == 2 {
        "Hint: ${goal_line(m)} Belts drift you and tubs; top ladders retract, so time [Up]."
    } else if m.stage == 3 {
        "Hint: ${goal_line(m)} Ride elevators (#) over pits; [Next] waits a tick for a car or spring."
    } else {
        "Hint: ${goal_line(m)} Broken ladders (:) cannot be climbed; grab a T hammer to smash barrels."
    }

# A successful move/climb/jump advances the world exactly one tick (hazards,
# bonus clock, hammer, elevators, conveyors), so button/text-only play faces
# the same danger and clock as real-time time.tick play; walking the whole
# stage with the world frozen is not possible. Blocked input (notice only,
# no position/climb/jump change) and a stage/loop clear do not tick.
advance_after_action : Model, Model -> Model
advance_after_action = |before, after| {
    acted = after.px != before.px
        or after.py != before.py
        or after.climbing != before.climbing
        or after.jump_ticks != before.jump_ticks
        or after.jump_buffer != before.jump_buffer
    if acted and after.phase == "playing" and after.stage == before.stage and after.loop == before.loop {
        tick(after)
    } else {
        after
    }
}

step_rng_n : U64, U64 -> U64
step_rng_n = |rng, n|
    if n == 0 { rng } else { step_rng_n(Rng.step(rng), n - 1) }

# Fresh run after restart / loss: best, hint debt and relief survive (no
# laundering), and the run counter reseeds hazard RNG so replaying the same
# seed never deals the identical board twice in a row.
fresh_run : Model -> Model
fresh_run = |m| {
    new_run = if m.run >= 9999 { 1 } else { m.run + 1 }
    base = init(m.seed)
    {
        ..base,
        best_score: m.best_score,
        hint_debt: m.hint_debt,
        relief: m.relief,
        run: new_run,
        rng: step_rng_n(base.rng, (new_run % 97) + 1),
        bonus: bonus_for_loop(1) + m.relief * 500,
        notice: if m.relief > 0 or m.hint_debt > 0 {
            "Run ${new_run.to_str()}: relief ${m.relief.to_str()} eases spawns/clock, hint debt ${m.hint_debt.to_str()}/${max_hint_debt.to_str()} kept. Climb!"
        } else {
            "Run ${new_run.to_str()}: climb to the top! Jump barrels or grab an Iron Hammer [T]."
        },
    }
}

handle_token : Model, Str -> Model
handle_token = |m, tok|
    if tok == "r" or tok == "R" or tok == "reset" or tok == "Reset" or tok == "RESET" or tok == "restart" or tok == "Restart" or tok == "RESTART" or tok == "[Restart]" {
        fresh_run(m)
    } else if tok == "q" or tok == "Q" or tok == "quit" or tok == "Quit" or tok == "QUIT" or tok == "[Quit]" {
        if m.phase == "lost" {
            { ..m, notice: "ERROR: Already game over - [Next] or [Restart] starts a fresh climb." }
        } else {
            {
                ..m,
                lives: 0,
                phase: "lost",
                paused: Bool.False,
                show_help: Bool.False,
                hammer_ticks: 0,
                relief: if m.relief < max_relief { m.relief + 1 } else { max_relief },
                cues: push_cue(m.cues, "hurt"),
                notice: "Quit - run forfeited. Hint debt kept; relief eases the next run but costs grade points.",
            }
        }
    } else if tok == "?" or tok == "h" or tok == "H" or tok == "help" or tok == "Help" or tok == "HELP" or tok == "[Help]" {
        { ..m, show_help: !m.show_help }
    } else if tok == "hint" or tok == "Hint" or tok == "HINT" or tok == "[Hint]" or tok == "goal" or tok == "Goal" or tok == "GOAL" {
        if m.hint_debt >= max_hint_debt {
            { ..m, notice: "ERROR: Hint debt capped at ${max_hint_debt.to_str()} - clear a stage to repay 1 before asking again." }
        } else {
            {
                ..m,
                show_help: Bool.False,
                hint_debt: m.hint_debt + 1,
                notice: "${hint_for(m)} (hint debt ${(m.hint_debt + 1).to_str()}/${max_hint_debt.to_str()}: -150 grade pts each, stage clear repays 1, survives restart)",
            }
        }
    } else if tok == "next" or tok == "Next" or tok == "NEXT" or tok == "[Next]" or tok == "continue" or tok == "Continue" or tok == "CONTINUE" {
        # Continue button: restart after a loss, close help, resume, else wait one tick.
        if m.phase == "lost" {
            fresh_run(m)
        } else if m.show_help {
            { ..m, show_help: Bool.False, notice: "" }
        } else if m.paused {
            { ..m, paused: Bool.False, notice: "Resumed." }
        } else if m.phase == "playing" {
            tick(m)
        } else {
            m
        }
    } else if tok == "p" or tok == "P" or tok == "pause" or tok == "Pause" or tok == "PAUSE" or tok == "[Pause]" {
        # The declared [Pause] button toggles, like p: pressing it again resumes.
        if m.phase == "playing" and !m.show_help {
            if m.paused {
                { ..m, paused: Bool.False, notice: "Resumed." }
            } else {
                { ..m, paused: Bool.True, notice: "Paused - [Pause] or [Next] resumes." }
            }
        } else if m.show_help {
            { ..m, notice: "ERROR: Help is open - [Next] or [Help] closes it first." }
        } else {
            { ..m, notice: "ERROR: Game over - [Next] or [Restart] starts a fresh climb." }
        }
    } else if tok == "resume" or tok == "Resume" or tok == "RESUME" {
        if m.paused or m.show_help {
            { ..m, paused: Bool.False, show_help: Bool.False, notice: "Resumed." }
        } else {
            { ..m, notice: "ERROR: Not paused - nothing to resume." }
        }
    } else if m.phase != "playing" or m.paused or m.show_help {
        if m.phase != "playing" {
            { ..m, notice: "ERROR: Game over - [Next] or [Restart] starts a fresh climb." }
        } else if m.show_help {
            { ..m, notice: "ERROR: Help is open - [Next] or [Help] closes it first." }
        } else {
            { ..m, notice: "ERROR: Paused - [Pause] or [Next] resumes." }
        }
    } else if tok == "tick" or tok == "Tick" or tok == "TICK" or tok == "wait" or tok == "Wait" or tok == "WAIT" {
        tick(m)
    } else if tok == "a" or tok == "A" or tok == "left" or tok == "Left" or tok == "LEFT" or tok == "[Left]" or tok == "ArrowLeft" or tok == "arrowleft" or tok == "west" or tok == "West" or tok == "WEST" {
        m1 = try_walk({ ..m, show_help: Bool.False }, -1)
        m2 = check_pickups_and_hammers(m1)
        m3 = check_rivets(m2)
        m4 = check_hazard_collisions(m3)
        advance_after_action(m, check_stage_clear(m4))
    } else if tok == "d" or tok == "D" or tok == "right" or tok == "Right" or tok == "RIGHT" or tok == "[Right]" or tok == "ArrowRight" or tok == "arrowright" or tok == "east" or tok == "East" or tok == "EAST" {
        m1 = try_walk({ ..m, show_help: Bool.False }, 1)
        m2 = check_pickups_and_hammers(m1)
        m3 = check_rivets(m2)
        m4 = check_hazard_collisions(m3)
        advance_after_action(m, check_stage_clear(m4))
    } else if tok == "w" or tok == "W" or tok == "up" or tok == "Up" or tok == "UP" or tok == "[Up]" or tok == "ArrowUp" or tok == "arrowup" or tok == "climb" or tok == "Climb" or tok == "CLIMB" {
        m1 = try_climb({ ..m, show_help: Bool.False }, -1)
        m2 = check_pickups_and_hammers(m1)
        m3 = check_rivets(m2)
        m4 = check_hazard_collisions(m3)
        advance_after_action(m, check_stage_clear(m4))
    } else if tok == "s" or tok == "S" or tok == "down" or tok == "Down" or tok == "DOWN" or tok == "[Down]" or tok == "ArrowDown" or tok == "arrowdown" {
        m1 = try_climb({ ..m, show_help: Bool.False }, 1)
        m2 = check_pickups_and_hammers(m1)
        m3 = check_rivets(m2)
        m4 = check_hazard_collisions(m3)
        advance_after_action(m, check_stage_clear(m4))
    } else if tok == " " or tok == "space" or tok == "Space" or tok == "SPACE" or tok == "j" or tok == "J" or tok == "z" or tok == "Z" or tok == "jump" or tok == "Jump" or tok == "JUMP" or tok == "[Jump]" or tok == "hop" or tok == "Hop" or tok == "HOP" {
        m1 = try_jump({ ..m, show_help: Bool.False })
        advance_after_action(m, check_pickups_and_hammers(m1))
    } else {
        { ..m, notice: "ERROR: Unknown command - try Left/Right/Up/Down/Jump, [Hint], [Help], or r restart." }
    }

apply_key_events : Model, List(Key) -> Model
apply_key_events = |m, keys|
    List.fold(keys, m, |state, k|
        match k {
            Key.Left => handle_token(state, "left")
            Key.Right => handle_token(state, "right")
            Key.Up => handle_token(state, "up")
            Key.Down => handle_token(state, "down")
            Key.Escape => if state.show_help { { ..state, show_help: Bool.False } } else { state }
            Key.Char(ch) => handle_token(state, ch)
            _ => state
        }
    )

# Bracketed button labels typed in any case resolve to the declared label;
# everything else must match a known token exactly (arity junk like
# "left right" or "left 2" stays an unknown-command ERROR, zero change).
normalize_token : Str -> Str
normalize_token = |raw|
    if raw == "[left]" or raw == "[LEFT]" { "[Left]" }
    else if raw == "[right]" or raw == "[RIGHT]" { "[Right]" }
    else if raw == "[up]" or raw == "[UP]" { "[Up]" }
    else if raw == "[down]" or raw == "[DOWN]" { "[Down]" }
    else if raw == "[jump]" or raw == "[JUMP]" { "[Jump]" }
    else if raw == "[hint]" or raw == "[HINT]" { "[Hint]" }
    else if raw == "[next]" or raw == "[NEXT]" { "[Next]" }
    else if raw == "[pause]" or raw == "[PAUSE]" { "[Pause]" }
    else if raw == "[restart]" or raw == "[RESTART]" { "[Restart]" }
    else if raw == "[help]" or raw == "[HELP]" { "[Help]" }
    else if raw == "[quit]" or raw == "[QUIT]" { "[Quit]" }
    else { raw }

update : Model, U64, Str -> Model
update = |m, _pid, raw_in| {
    raw = normalize_token(raw_in)
    fresh = { ..m, cues: [] }
    if raw == "Escape" or raw == "ESCAPE" or raw == "esc" or raw == "Esc" or raw == "ESC" {
        if fresh.show_help { { ..fresh, show_help: Bool.False } } else { { ..fresh, notice: "ERROR: Nothing to close - [Help] opens help, [Pause] pauses." } }
    } else if raw == "tick" or raw == "Tick" or raw == "TICK" or raw == "wait" or raw == "Wait" or raw == "WAIT"
        or raw == "a" or raw == "A" or raw == "left" or raw == "Left" or raw == "LEFT" or raw == "[Left]" or raw == "ArrowLeft" or raw == "arrowleft" or raw == "west" or raw == "West" or raw == "WEST"
        or raw == "d" or raw == "D" or raw == "right" or raw == "Right" or raw == "RIGHT" or raw == "[Right]" or raw == "ArrowRight" or raw == "arrowright" or raw == "east" or raw == "East" or raw == "EAST"
        or raw == "w" or raw == "W" or raw == "up" or raw == "Up" or raw == "UP" or raw == "[Up]" or raw == "ArrowUp" or raw == "arrowup" or raw == "climb" or raw == "Climb" or raw == "CLIMB"
        or raw == "s" or raw == "S" or raw == "down" or raw == "Down" or raw == "DOWN" or raw == "[Down]" or raw == "ArrowDown" or raw == "arrowdown"
        or raw == " " or raw == "space" or raw == "Space" or raw == "SPACE" or raw == "j" or raw == "J" or raw == "z" or raw == "Z" or raw == "jump" or raw == "Jump" or raw == "JUMP" or raw == "[Jump]" or raw == "hop" or raw == "Hop" or raw == "HOP"
        or raw == "p" or raw == "P" or raw == "pause" or raw == "Pause" or raw == "PAUSE" or raw == "[Pause]"
        or raw == "resume" or raw == "Resume" or raw == "RESUME"
        or raw == "r" or raw == "R" or raw == "reset" or raw == "Reset" or raw == "RESET" or raw == "restart" or raw == "Restart" or raw == "RESTART" or raw == "[Restart]"
        or raw == "?" or raw == "h" or raw == "H" or raw == "help" or raw == "Help" or raw == "HELP" or raw == "[Help]"
        or raw == "hint" or raw == "Hint" or raw == "HINT" or raw == "[Hint]" or raw == "goal" or raw == "Goal" or raw == "GOAL"
        or raw == "next" or raw == "Next" or raw == "NEXT" or raw == "[Next]" or raw == "continue" or raw == "Continue" or raw == "CONTINUE"
        or raw == "q" or raw == "Q" or raw == "quit" or raw == "Quit" or raw == "QUIT" or raw == "[Quit]"
    {
        handle_token(fresh, raw)
    } else if List.len(Str.to_utf8(raw)) <= 512 and Str.starts_with(raw, "{") {
        match RocJson.decode(raw) {
            Ok(doc) =>
                if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                    tick(fresh)
                } else if RocJson.get_string_or(doc, "cap", "") == "" {
                    { ..fresh, notice: "ERROR: Unknown command - try Left/Right/Up/Down/Jump, [Hint], [Help], or r restart." }
                } else {
                    fresh
                }
            Err(_) => { ..fresh, notice: "ERROR: Unknown command - try Left/Right/Up/Down/Jump, [Hint], [Help], or r restart." }
        }
    } else if Str.starts_with(raw, "\u(1b)") or List.len(Str.to_utf8(raw)) == 1 {
        # Arrow/escape sequences and single keys only. Unknown words are ignored
        # whole, never decomposed into single-char commands (e.g. "Right" must
        # not fire R=restart, "Down" must not fire D then W).
        keys = Key.parse(raw)
        if List.is_empty(keys) {
            { ..fresh, notice: "ERROR: Unknown command - try Left/Right/Up/Down/Jump, [Hint], [Help], or r restart." }
        } else {
            apply_key_events(fresh, keys)
        }
    } else if raw == "" {
        { ..fresh, notice: "ERROR: Empty command - try Left/Right/Up/Down/Jump, [Hint], [Help], or r restart." }
    } else {
        # Unknown words are ignored whole (never decomposed) but no longer silent.
        { ..fresh, notice: "ERROR: Unknown command - try Left/Right/Up/Down/Jump, [Hint], [Help], or r restart." }
    }
}

# --- rendering ---------------------------------------------------------------

hazard_glyph : Hazard -> Str
hazard_glyph = |h|
    if h.kind == "barrel" { "O" }
    else if h.kind == "tub" { "C" }
    else if h.kind == "spring" { "S" }
    else { "%" }

ladder_glyph_at : Model, I64, I64 -> Str
ladder_glyph_at = |m, x, y|
    List.fold(stage_ladders(m.stage), "", |acc, lad|
        if acc != "" { acc }
        else if lad.x == x and y >= lad.top_y and y <= lad.bot_y {
            if !ladder_extended(lad, m.ticks) { "." }
            else if is_ladder_gap(lad, y) { " " }
            else if lad.broken { ":" }
            else { "H" }
        } else {
            ""
        }
    )

cell_glyph : Model, I64, I64 -> Str
cell_glyph = |m, x, y| {
    ap = ape_pos(m.stage)
    cp = captive_pos(m.stage)
    dr = oil_drum_pos(m.stage)
    if x == m.px and y == m.py {
        if m.hammer_ticks > 0 { "P" } else { "@" }
    } else if m.hammer_ticks > 0 and m.px + (if m.facing == "<" { -1 } else { 1 }) == x and m.py == y {
        "T"
    } else {
        haz = List.fold(m.hazards, "", |acc, h|
            if acc == "" and h.x == x and h.y == y { hazard_glyph(h) } else { acc }
        )
        if haz != "" {
            haz
        } else if x == cp.x and y == cp.y {
            "&"
        } else if x == ap.x and y == ap.y {
            if m.ape_pound > 0 { "W" } else { "K" }
        } else if dr.x >= 0 and x == dr.x and y == dr.y {
            "U"
        } else if has_pos(m.hammers, x, y) {
            "T"
        } else if List.any(m.pickups, |pk| pk.x == x and pk.y == y) {
            "+"
        } else if m.stage == 4 and has_pos(m.rivets, x, y) {
            "R"
        } else if on_elevator_a(m.stage, m.elev_a_y, x, y) or on_elevator_b(m.stage, m.elev_b_y, x, y) {
            "#"
        } else {
            lad = ladder_glyph_at(m, x, y)
            if lad != "" and lad != " " {
                lad
            } else if has_girder(m.stage, x, y, m.rivets) {
                cd = conveyor_dir(m.stage, m.ticks, x, y - 1)
                if cd > 0 { ">" } else if cd < 0 { "<" } else { "=" }
            } else {
                " "
            }
        }
    }
}

build_rows : Model, I64, Str -> Str
build_rows = |m, y, acc|
    if y >= board_h {
        acc
    } else {
        line = build_cols(m, y, 0, "")
        build_rows(m, y + 1, "${acc}\n|${line}|")
    }

build_cols : Model, I64, I64, Str -> Str
build_cols = |m, y, x, acc|
    if x >= board_w {
        acc
    } else {
        build_cols(m, y, x + 1, "${acc}${cell_glyph(m, x, y)}")
    }

# Verbatim, state-aware button row: every label is exactly a typed command,
# and only buttons that do something in the current state are declared.
buttons_line : Model -> Str
buttons_line = |m| {
    hint_btn = if m.hint_debt < max_hint_debt { "[Hint] " } else { "" }
    if m.phase == "lost" {
        "Buttons: [Next] [Restart] ${hint_btn}[Help]"
    } else if m.show_help {
        "Buttons: [Next] [Help] ${hint_btn}[Restart] [Quit]"
    } else if m.paused {
        "Buttons: [Next] [Pause] ${hint_btn}[Restart] [Help] [Quit]"
    } else {
        # Only live buttons: no [Up]/[Down] without a climbable ladder (or
        # while a hammer locks ladders), no [Left]/[Right] into a dead end,
        # no [Jump] from a ladder, no [Hint] at the debt cap.
        left_btn = if try_walk(m, -1).notice == "" { "[Left] " } else { "" }
        right_btn = if try_walk(m, 1).notice == "" { "[Right] " } else { "" }
        up_btn = if try_climb(m, -1).notice == "" { "[Up] " } else { "" }
        down_btn = if try_climb(m, 1).notice == "" { "[Down] " } else { "" }
        jump_btn = if m.climbing { "" } else { "[Jump] " }
        "Buttons: ${left_btn}${right_btn}${up_btn}${down_btn}${jump_btn}${hint_btn}[Next] [Pause] [Restart] [Help] [Quit]"
    }
}
view : Model -> Str
view = |m| {
    board = build_rows(m, 0, "")
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    hammer_tag = if m.hammer_ticks > 0 { "  HAMMER:${m.hammer_ticks.to_str()}" } else { "" }
    rivet_tag = if m.stage == 4 { "  Rivets:${List.len(m.rivets).to_str()}" } else { "" }
    help_line =
        if m.show_help {
            "\nHelp: ${goal_line(m)} Move a/d or Left/Right, climb H ladders w/s or Up/Down, Jump space/j/z over O barrels (+100/+300/+500). Grab T hammer to smash (locks ladders). Bonus drains - at zero you lose a life; 3 lives, then GAME OVER. Clear stages 1-3 at the captive, pull all 8 R rivets on Stage 4 to drop K Iron Ape and win the loop (faster next loop, relief spent). [Hint] goal tip costs hint debt (-150 grade pts, cap ${max_hint_debt.to_str()}, stage clear repays 1, survives restart/quit); losing/quit grants relief (easier spawns/clock, -400 grade pts/level). [Next] wait/continue, [Pause] p, [Restart] r, [Quit] q forfeits."
        } else {
            ""
        }
    status_line =
        if m.phase == "lost" {
            "GAME OVER  SCORE:${m.score.to_str()}  Best:${m.best_score.to_str()}  GRADE:${grade_for_model(m)}  ${m.notice}"
        } else if m.paused {
            "PAUSED  ${m.notice}"
        } else {
            m.notice
        }
    debt_tag = if m.hint_debt > 0 or m.relief > 0 { "  Debt:${m.hint_debt.to_str()}/${max_hint_debt.to_str()}  Relief:${m.relief.to_str()}" } else { "" }
    "GIRDER CLIMB  L${m.loop.to_str()}-S${m.stage.to_str()} ${stage_title(m.stage)}${paused_tag}\nSCORE:${m.score.to_str()}  Best:${m.best_score.to_str()}  GRADE:${grade_for_model(m)}  Bonus:${m.bonus.to_str()}  Lives:${m.lives.to_str()}${rivet_tag}${hammer_tag}${debt_tag}${danger_tag(m)}\n${goal_line(m)}${board}\n${status_line}${help_line}\n${buttons_line(m)}\nControls: a/d move  w/s climb  space/j/z jump  hint/next words  p pause  ? help  r restart  q quit (each successful move/climb/jump advances the world one tick; blocked input changes nothing but this notice)"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase != "playing" or m.paused or m.show_help {
        "{}"
    } else {
        base_ms = 260 + m.relief * 20
        step_ms = (m.loop - 1) * 30 + (m.stage - 1) * 10
        ms = if base_ms > step_ms + 120 { base_ms - step_ms } else { 120 }
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
    }

encode_str_array : List(Str) -> Str
encode_str_array = |items|
    RocJson.encode_or(RocJson.from_strings(items), "[]")

encode_scene_hazards : List(Hazard) -> Str
encode_scene_hazards = |hazards| {
    items = List.map(hazards, |h|
        "{\"k\":\"${h.kind}\",\"x\":${h.x.to_str()},\"y\":${h.y.to_str()},\"d\":${h.dir.to_str()}}"
    )
    "[${Str.join_with(items, ",")}]"
}

encode_pos_array : List(Pos) -> Str
encode_pos_array = |items| {
    encoded = List.map(items, |p| "{\"x\":${p.x.to_str()},\"y\":${p.y.to_str()}}")
    "[${Str.join_with(encoded, ",")}]"
}

records : Model -> Str
records = |m| {
    outcome = if m.phase == "lost" { "lost" } else { "in_progress" }
    paused_json = if m.paused { "true" } else { "false" }
    boss_json = if m.stage == 4 { "true" } else { "false" }
    mml = mml_for(m)
    ap = ape_pos(m.stage)
    cp = captive_pos(m.stage)
    rivets_left = List.len(m.rivets)
    scene = "{\"w\":${board_w.to_str()},\"h\":${board_h.to_str()},\"stage\":${m.stage.to_str()},\"loop\":${m.loop.to_str()},\"player\":{\"x\":${m.px.to_str()},\"y\":${m.py.to_str()},\"facing\":\"${m.facing}\",\"climbing\":${if m.climbing { "true" } else { "false" }},\"jumping\":${if m.jump_ticks > 0 { "true" } else { "false" }},\"hammer\":${m.hammer_ticks.to_str()}},\"ape\":{\"x\":${ap.x.to_str()},\"y\":${ap.y.to_str()},\"pound\":${m.ape_pound.to_str()}},\"captive\":{\"x\":${cp.x.to_str()},\"y\":${cp.y.to_str()}},\"rivets\":${rivets_left.to_str()},\"elevators\":[${m.elev_a_y.to_str()},${m.elev_b_y.to_str()}],\"hazards\":${encode_scene_hazards(m.hazards)},\"hammers\":${encode_pos_array(m.hammers)},\"sprites\":\"grove-8x8\"}"
    "{\"stage\":${m.stage.to_str()},\"loop\":${m.loop.to_str()},\"lives\":${m.lives.to_str()},\"score\":${m.score.to_str()},\"best_score\":${m.best_score.to_str()},\"grade\":\"${grade_for_model(m)}\",\"hint_debt\":${m.hint_debt.to_str()},\"relief\":${m.relief.to_str()},\"run\":${m.run.to_str()},\"bonus\":${m.bonus.to_str()},\"rivets_left\":${rivets_left.to_str()},\"hammer_ticks\":${m.hammer_ticks.to_str()},\"paused\":${paused_json},\"phase\":\"${m.phase}\",\"audio_cues\":${encode_str_array(m.cues)},\"mml\":\"${mml}\",\"music\":{\"theme\":\"arcade\",\"boss\":${boss_json},\"intensity\":${intensity_str(m)},\"mml\":\"${mml}\"},\"scene\":${scene},\"app_result\":{\"app_id\":\"girder-climb\",\"result_kind\":\"score\",\"players\":[\"climber\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome}\",\"summary\":\"Loop ${m.loop.to_str()} Stage ${m.stage.to_str()} (${stage_title(m.stage)})\"}}"
}

# --- snapshot / restore (strict validated JSON roundtrip) --------------------

to_json_pos : Pos -> RocJson
to_json_pos = |p|
    RocJson.Object([
        { key: "x", value: RocJson.Number(p.x.to_str()) },
        { key: "y", value: RocJson.Number(p.y.to_str()) },
    ])

to_json_pickup : Pickup -> RocJson
to_json_pickup = |pk|
    RocJson.Object([
        { key: "x", value: RocJson.Number(pk.x.to_str()) },
        { key: "y", value: RocJson.Number(pk.y.to_str()) },
        { key: "pts", value: RocJson.Number(pk.pts.to_str()) },
        { key: "label", value: RocJson.String(pk.label) },
    ])

to_json_hazard : Hazard -> RocJson
to_json_hazard = |h|
    RocJson.Object([
        { key: "kind", value: RocJson.String(h.kind) },
        { key: "x", value: RocJson.Number(h.x.to_str()) },
        { key: "y", value: RocJson.Number(h.y.to_str()) },
        { key: "dir", value: RocJson.Number(h.dir.to_str()) },
        { key: "bounce", value: RocJson.Number(h.bounce.to_str()) },
        { key: "jumped", value: RocJson.Bool(h.jumped) },
    ])

snapshot : Model -> Str
snapshot = |m| {
    # Additive fields are omitted at their legacy defaults, so a fresh
    # model's snapshot is byte-identical to a legacy snapshot; restore
    # defaults missing fields to 0 (legacy snapshots preserved).
    extra1 = if m.hint_debt > 0 { [{ key: "hint_debt", value: RocJson.Number(m.hint_debt.to_str()) }] } else { [] }
    extra2 = if m.relief > 0 { [{ key: "relief", value: RocJson.Number(m.relief.to_str()) }] } else { [] }
    extra3 = if m.run > 0 { [{ key: "run", value: RocJson.Number(m.run.to_str()) }] } else { [] }
    doc = RocJson.Object(List.concat(List.concat(List.concat([
        { key: "v", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "rng", value: RocJson.Number(m.rng.to_str()) },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "loop", value: RocJson.Number(m.loop.to_str()) },
        { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
        { key: "px", value: RocJson.Number(m.px.to_str()) },
        { key: "py", value: RocJson.Number(m.py.to_str()) },
        { key: "facing", value: RocJson.String(m.facing) },
        { key: "jump_ticks", value: RocJson.Number(m.jump_ticks.to_str()) },
        { key: "coyote_ticks", value: RocJson.Number(m.coyote_ticks.to_str()) },
        { key: "jump_buffer", value: RocJson.Number(m.jump_buffer.to_str()) },
        { key: "fall_start_y", value: RocJson.Number(m.fall_start_y.to_str()) },
        { key: "climbing", value: RocJson.Bool(m.climbing) },
        { key: "jump_over_count", value: RocJson.Number(m.jump_over_count.to_str()) },
        { key: "lives", value: RocJson.Number(m.lives.to_str()) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "best_score", value: RocJson.Number(m.best_score.to_str()) },
        { key: "bonus", value: RocJson.Number(m.bonus.to_str()) },
        { key: "bonus_tick", value: RocJson.Number(m.bonus_tick.to_str()) },
        { key: "hammer_ticks", value: RocJson.Number(m.hammer_ticks.to_str()) },
        { key: "hammer_combo", value: RocJson.Number(m.hammer_combo.to_str()) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "paused", value: RocJson.Bool(m.paused) },
        { key: "show_help", value: RocJson.Bool(m.show_help) },
        { key: "ape_tick", value: RocJson.Number(m.ape_tick.to_str()) },
        { key: "ape_pound", value: RocJson.Number(m.ape_pound.to_str()) },
        { key: "elev_a_y", value: RocJson.Number(m.elev_a_y.to_str()) },
        { key: "elev_b_y", value: RocJson.Number(m.elev_b_y.to_str()) },
        { key: "elev_a_dir", value: RocJson.Number(m.elev_a_dir.to_str()) },
        { key: "elev_b_dir", value: RocJson.Number(m.elev_b_dir.to_str()) },
        { key: "hazards", value: RocJson.Array(List.map(m.hazards, to_json_hazard)) },
        { key: "hammers", value: RocJson.Array(List.map(m.hammers, to_json_pos)) },
        { key: "pickups", value: RocJson.Array(List.map(m.pickups, to_json_pickup)) },
        { key: "rivets", value: RocJson.Array(List.map(m.rivets, to_json_pos)) },
        { key: "cues", value: RocJson.Array(List.map(m.cues, |s| RocJson.String(s))) },
        { key: "notice", value: RocJson.String(m.notice) },
    ], extra1), extra2), extra3))
    RocJson.encode_or(doc, "{}")
}

is_valid_cue : Str -> Bool
is_valid_cue = |s|
    s == "jump"
        or s == "pickup"
        or s == "powerup"
        or s == "hit"
        or s == "explosion"
        or s == "boss"
        or s == "levelup"
        or s == "hurt"
        or s == "combo"
        or s == "score"

parse_i64_field : RocJson, Str, I64 -> I64
parse_i64_field = |doc, key, fallback|
    match RocJson.get_number(doc, key) {
        Ok(lex) =>
            match I64.from_str(lex) {
                Ok(n) => n
                Err(_) => fallback
            }
        Err(_) => fallback
    }

strict_bool_ok : RocJson, Str -> Bool
strict_bool_ok = |doc, key|
    match RocJson.get_bool(doc, key) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

strict_str_ok : RocJson, Str -> Bool
strict_str_ok = |doc, key|
    match RocJson.get_string(doc, key) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

decode_pos_list : RocJson, Str -> [Ok(List(Pos)), Err]
decode_pos_list = |doc, key|
    match RocJson.get_array(doc, key) {
        Err(_) => Err
        Ok(items) =>
            List.fold(items, Ok([]), |acc, item|
                match acc {
                    Err => Err
                    Ok(list) => {
                        x = parse_i64_field(item, "x", -99)
                        y = parse_i64_field(item, "y", -99)
                        if x >= 0 and x < board_w and y >= 0 and y < board_h {
                            Ok(List.append(list, { x, y }))
                        } else {
                            Err
                        }
                    }
                }
            )
    }

decode_pickup_list : RocJson, Str -> [Ok(List(Pickup)), Err]
decode_pickup_list = |doc, key|
    match RocJson.get_array(doc, key) {
        Err(_) => Err
        Ok(items) =>
            List.fold(items, Ok([]), |acc, item|
                match acc {
                    Err => Err
                    Ok(list) => {
                        x = parse_i64_field(item, "x", -99)
                        y = parse_i64_field(item, "y", -99)
                        pts = RocJson.get_number_u64_or(item, "pts", 0)
                        label = RocJson.get_string_or(item, "label", "")
                        if x >= 0 and x < board_w and y >= 0 and y < board_h and pts > 0 and pts <= 5000 and label != "" and List.len(Str.to_utf8(label)) <= 40 {
                            Ok(List.append(list, { x, y, pts, label }))
                        } else {
                            Err
                        }
                    }
                }
            )
    }

decode_hazard_list : RocJson, Str -> [Ok(List(Hazard)), Err]
decode_hazard_list = |doc, key|
    match RocJson.get_array(doc, key) {
        Err(_) => Err
        Ok(items) =>
            if List.len(items) > max_hazards {
                Err
            } else {
                List.fold(items, Ok([]), |acc, item|
                    match acc {
                        Err => Err
                        Ok(list) => {
                            kind = RocJson.get_string_or(item, "kind", "")
                            x = parse_i64_field(item, "x", -99)
                            y = parse_i64_field(item, "y", -99)
                            dir = parse_i64_field(item, "dir", -99)
                            bounce = RocJson.get_number_u64_or(item, "bounce", max_ticks + 1)
                            kind_ok = kind == "barrel" or kind == "tub" or kind == "spring" or kind == "spark"
                            dir_ok = dir == -1 or dir == 0 or dir == 1
                            if kind_ok and dir_ok and strict_bool_ok(item, "jumped") and bounce <= max_ticks and x >= 0 and x < board_w and y >= 0 and y < board_h {
                                Ok(List.append(list, {
                                    kind,
                                    x,
                                    y,
                                    dir,
                                    bounce,
                                    jumped: RocJson.get_bool_or(item, "jumped", Bool.False),
                                }))
                            } else {
                                Err
                            }
                        }
                    }
                )
            }
    }

decode_str_list : RocJson, Str -> [Ok(List(Str)), Err]
decode_str_list = |doc, key|
    match RocJson.get_array(doc, key) {
        Err(_) => Err
        Ok(items) =>
            if List.len(items) > 8 {
                Err
            } else {
                List.fold(items, Ok([]), |acc, item|
                    match acc {
                        Err => Err
                        Ok(list) =>
                            match RocJson.as_string(item) {
                                Ok(s) =>
                                    if is_valid_cue(s) {
                                        Ok(List.append(list, s))
                                    } else {
                                        Err
                                    }
                                Err(_) => Err
                            }
                    }
                )
            }
    }

valid_rivets : U64, List(Pos) -> Bool
valid_rivets = |stage, rivets|
    if stage != 4 {
        List.is_empty(rivets)
    } else {
        check = List.fold(rivets, { seen: [], ok: Bool.True }, |acc, rv|
            if !acc.ok {
                acc
            } else if !has_pos(initial_rivets, rv.x, rv.y) or has_pos(acc.seen, rv.x, rv.y) {
                { ..acc, ok: Bool.False }
            } else {
                { seen: List.append(acc.seen, rv), ok: Bool.True }
            }
        )
        check.ok
    }

# Snapshot items must be ones the stage actually deals: no forged 5000-pt
# pickups, off-stage hammers, duplicate items, or hazards the stage never
# spawns (springs only Stage 3, tubs only Stage 2, barrels Stages 1/4,
# sparks Stages 1/2/4). Legacy snapshots only ever contain dealt items.
valid_pickups : U64, List(Pickup) -> Bool
valid_pickups = |stage, pickups| {
    dealt = stage_pickups(stage)
    check = List.fold(pickups, { seen: [], ok: Bool.True }, |acc, pk|
        if !acc.ok {
            acc
        } else if !List.any(dealt, |d| d.x == pk.x and d.y == pk.y and d.pts == pk.pts and d.label == pk.label) or has_pos(acc.seen, pk.x, pk.y) {
            { ..acc, ok: Bool.False }
        } else {
            { seen: List.append(acc.seen, { x: pk.x, y: pk.y }), ok: Bool.True }
        }
    )
    check.ok
}

valid_hammers : U64, List(Pos) -> Bool
valid_hammers = |stage, hammers| {
    dealt = stage_hammers(stage)
    check = List.fold(hammers, { seen: [], ok: Bool.True }, |acc, hm|
        if !acc.ok {
            acc
        } else if !has_pos(dealt, hm.x, hm.y) or has_pos(acc.seen, hm.x, hm.y) {
            { ..acc, ok: Bool.False }
        } else {
            { seen: List.append(acc.seen, hm), ok: Bool.True }
        }
    )
    check.ok
}

valid_hazard_kind : U64, Hazard -> Bool
valid_hazard_kind = |stage, h|
    if h.kind == "spring" {
        stage == 3 and (h.dir == 0 or h.dir == 1) and h.bounce <= 40
    } else if h.kind == "tub" {
        stage == 2 and (h.dir == -1 or h.dir == 1) and h.bounce == 0
    } else if h.kind == "barrel" {
        (stage == 1 or stage == 4) and (h.dir == -1 or h.dir == 1) and h.bounce == 0
    } else if h.kind == "spark" {
        stage != 3 and (h.dir == -1 or h.dir == 1) and h.bounce == 0
    } else {
        Bool.False
    }

valid_model : Model -> Bool
valid_model = |m|
    m.stage >= 1 and m.stage <= 4
        and m.loop >= 1 and m.loop <= max_loop
        and m.ticks <= max_ticks
        and m.px >= 0 and m.px < board_w
        and m.py >= 0 and m.py < board_h
        and (m.facing == "<" or m.facing == ">")
        and m.jump_ticks <= 4
        and m.coyote_ticks <= 2
        and m.jump_buffer <= 2
        and m.fall_start_y >= 0 and m.fall_start_y < board_h
        and m.jump_over_count <= max_hazards
        and m.lives <= 3
        and m.score <= max_score
        and m.score <= 100000 * m.loop + 50000
        and m.hint_debt <= max_hint_debt
        and m.relief <= max_relief
        and m.run <= 9999
        and m.best_score <= max_score
        and m.best_score >= m.score
        and m.bonus <= bonus_for_loop(m.loop) + m.relief * 500
        and m.bonus % 100 == 0
        and m.bonus_tick <= 11
        and m.hammer_ticks <= hammer_duration
        and m.hammer_combo <= 64
        and !(m.climbing and m.hammer_ticks > 0)
        and (m.phase == "playing" or m.phase == "lost")
        and (m.phase == "lost") == (m.lives == 0)
        and !(m.paused and m.phase == "lost")
        and !(m.climbing and m.jump_ticks > 0)
        and !(m.stage < 4 and m.py == 1)
        and !(m.stage == 4 and List.is_empty(m.rivets))
        and count_sparks(m.hazards) <= max_sparks_for(m)
        and List.len(List.drop_if(m.hazards, |h| h.kind != "spring")) <= 3
        and List.len(List.drop_if(m.hazards, |h| h.kind != "tub")) <= 4
        and (m.stage == 3 or (m.elev_a_y == 16 and m.elev_b_y == 10 and m.elev_a_dir == -1 and m.elev_b_dir == 1))
        and m.ape_tick <= 18
        and m.ape_pound <= 3
        and m.elev_a_y >= elev_min_y and m.elev_a_y <= elev_max_y
        and m.elev_b_y >= elev_min_y and m.elev_b_y <= elev_max_y
        and (m.elev_a_dir == -1 or m.elev_a_dir == 1)
        and (m.elev_b_dir == -1 or m.elev_b_dir == 1)
        and List.len(m.hazards) <= max_hazards
        and List.all(m.hazards, |h| valid_hazard_kind(m.stage, h))
        and List.len(m.hammers) <= 2
        and valid_hammers(m.stage, m.hammers)
        and List.len(m.pickups) <= 3
        and valid_pickups(m.stage, m.pickups)
        and List.len(m.rivets) <= 8
        and valid_rivets(m.stage, m.rivets)
        and List.len(Str.to_utf8(m.notice)) <= 200

restore : Str -> Model
restore = |text|
    match RocJson.decode_bounded(text, 4096) {
        Err(_) => init(0)
        Ok(doc) => {
            scalars_ok = RocJson.get_number_u64_or(doc, "v", 0) == 1
                and RocJson.has_number_u64(doc, "seed")
                and RocJson.has_number_u64(doc, "rng")
                and strict_bool_ok(doc, "climbing")
                and strict_bool_ok(doc, "paused")
                and strict_bool_ok(doc, "show_help")
                and strict_str_ok(doc, "notice")
                and (!RocJson.has_key(doc, "hint_debt") or RocJson.has_number_u64(doc, "hint_debt"))
                and (!RocJson.has_key(doc, "relief") or RocJson.has_number_u64(doc, "relief"))
                and (!RocJson.has_key(doc, "run") or RocJson.has_number_u64(doc, "run"))
            if !scalars_ok {
                init(0)
            } else {
                match decode_hazard_list(doc, "hazards") {
                    Err => init(0)
                    Ok(hazards) =>
                        match decode_pos_list(doc, "hammers") {
                            Err => init(0)
                            Ok(hammers) =>
                                match decode_pickup_list(doc, "pickups") {
                                    Err => init(0)
                                    Ok(pickups) =>
                                        match decode_pos_list(doc, "rivets") {
                                            Err => init(0)
                                            Ok(rivets) =>
                                                match decode_str_list(doc, "cues") {
                                                    Err => init(0)
                                                    Ok(cues) => {
                                                        m = {
                                                            seed: RocJson.get_number_u64_or(doc, "seed", 0),
                                                            rng: RocJson.get_number_u64_or(doc, "rng", default_seed),
                                                            stage: RocJson.get_number_u64_or(doc, "stage", 0),
                                                            loop: RocJson.get_number_u64_or(doc, "loop", 0),
                                                            ticks: RocJson.get_number_u64_or(doc, "ticks", max_ticks + 1),
                                                            px: parse_i64_field(doc, "px", -99),
                                                            py: parse_i64_field(doc, "py", -99),
                                                            facing: RocJson.get_string_or(doc, "facing", ""),
                                                            jump_ticks: RocJson.get_number_u64_or(doc, "jump_ticks", 99),
                                                            coyote_ticks: RocJson.get_number_u64_or(doc, "coyote_ticks", 99),
                                                            jump_buffer: RocJson.get_number_u64_or(doc, "jump_buffer", 99),
                                                            fall_start_y: parse_i64_field(doc, "fall_start_y", -99),
                                                            climbing: RocJson.get_bool_or(doc, "climbing", Bool.False),
                                                            jump_over_count: RocJson.get_number_u64_or(doc, "jump_over_count", 99),
                                                            lives: RocJson.get_number_u64_or(doc, "lives", 99),
                                                            score: RocJson.get_number_u64_or(doc, "score", max_score + 1),
                                                            best_score: RocJson.get_number_u64_or(doc, "best_score", max_score + 1),
                                                            bonus: RocJson.get_number_u64_or(doc, "bonus", 99999),
                                                            bonus_tick: RocJson.get_number_u64_or(doc, "bonus_tick", 99),
                                                            hammer_ticks: RocJson.get_number_u64_or(doc, "hammer_ticks", 99),
                                                            hammer_combo: RocJson.get_number_u64_or(doc, "hammer_combo", 65),
                                                            phase: RocJson.get_string_or(doc, "phase", ""),
                                                            paused: RocJson.get_bool_or(doc, "paused", Bool.False),
                                                            show_help: RocJson.get_bool_or(doc, "show_help", Bool.False),
                                                            ape_tick: RocJson.get_number_u64_or(doc, "ape_tick", 19),
                                                            ape_pound: RocJson.get_number_u64_or(doc, "ape_pound", 99),
                                                            elev_a_y: parse_i64_field(doc, "elev_a_y", -99),
                                                            elev_b_y: parse_i64_field(doc, "elev_b_y", -99),
                                                            elev_a_dir: parse_i64_field(doc, "elev_a_dir", -99),
                                                            elev_b_dir: parse_i64_field(doc, "elev_b_dir", -99),
                                                            hazards,
                                                            hammers,
                                                            pickups,
                                                            rivets,
                                                            cues,
                                                            notice: RocJson.get_string_or(doc, "notice", ""),
                                                            hint_debt: RocJson.get_number_u64_or(doc, "hint_debt", 0),
                                                            relief: RocJson.get_number_u64_or(doc, "relief", 0),
                                                            run: RocJson.get_number_u64_or(doc, "run", 0),
                                                        }
                                                        if valid_model(m) { m } else { init(0) }
                                                    }
                                                }
                                        }
                                }
                        }
                }
            }
        }
    }

# --- behavior & invariant tests (25+ named-oracle expects) -------------------

play : Model, List(Str) -> Model
play = |m, keys| List.fold(keys, m, |state, key| update(state, 1, key))

# Oracle 1: All 4 stages initialize cleanly with valid spawn standing on solid floor and non-empty hazards.
expect {
    s1 = start_stage(42, 42, 1, 1, 3, 0, 0, [], "")
    s2 = start_stage(42, 42, 2, 1, 3, 0, 0, [], "")
    s3 = start_stage(42, 42, 3, 1, 3, 0, 0, [], "")
    s4 = start_stage(42, 42, 4, 1, 3, 0, 0, [], "")
    floor_under(s1, s1.px, s1.py)
        and floor_under(s2, s2.px, s2.py)
        and floor_under(s3, s3.px, s3.py)
        and floor_under(s4, s4.px, s4.py)
        and List.len(s4.rivets) == 8
        and !List.is_empty(s1.hazards)
        and !List.is_empty(s2.hazards)
        and !List.is_empty(s3.hazards)
        and !List.is_empty(s4.hazards)
}

# Oracle 2: Every stage has a solid ladder reaching the summit captive deck (tier 4 -> tier 5).
expect {
    has_summit_ladder = |st|
        List.any(stage_ladders(st), |l| !l.broken and l.top_y == 1)
    has_summit_ladder(1)
        and has_summit_ladder(2)
        and has_summit_ladder(3)
        and has_summit_ladder(4)
}

# Oracle 3: Every solid ladder on Stage 1 connects a lower floor directly to an upper floor.
expect {
    List.all(stage_ladders(1), |lad|
        lad.broken or (has_girder_raw(1, lad.x, lad.top_y + 1) and has_girder_raw(1, lad.x, lad.bot_y + 1))
    )
}

# Oracle 4: Every solid ladder on Stage 2, 3, 4 connects valid girders at top and bottom.
expect {
    check_stage = |st|
        List.all(stage_ladders(st), |lad|
            has_girder_raw(st, lad.x, lad.top_y + 1) and has_girder_raw(st, lad.x, lad.bot_y + 1)
        )
    check_stage(2) and check_stage(3) and check_stage(4)
}

# Oracle 5: Sloped girder walking on Stage 1 seamlessly steps up 1 row from x=13 (y=21) to x=14 (y=20).
expect {
    m = { ..init(1), px: 13, py: 21, fall_start_y: 21 }
    moved = update(m, 1, "d")
    moved.px == 14 and moved.py == 20 and floor_under(moved, moved.px, moved.py)
}

# Oracle 6: Jump arc rises 2 rows then descends 2 rows and lands cleanly;
# the Jump action itself advances the first arc tick (move = one world tick).
expect {
    m0 = init(1)
    j = update(m0, 1, "space")
    t1 = update(j, 1, "tick")
    t2 = update(t1, 1, "tick")
    t3 = update(t2, 1, "tick")
    t4 = update(t3, 1, "tick")
    j.jump_ticks == 3
        and j.py == m0.py - 1
        and j.ticks == m0.ticks + 1
        and List.contains(j.cues, "jump")
        and t1.py == m0.py - 2
        and t2.py == m0.py - 1
        and t3.py == m0.py
        and t3.jump_ticks == 0
        and t4.py == m0.py
        and t4.jump_ticks == 0
}

# Oracle 7: Jumping over a single barrel awards +100 pts and "score" cue on landing.
expect {
    m = {
        ..init(1),
        px: 6,
        py: 21,
        hazards: [{ kind: "barrel", x: 6, y: 21, dir: 1, bounce: 0, jumped: Bool.False }],
    }
    res = play({ ..m, hazards: [{ kind: "barrel", x: 6, y: 21, dir: -1, bounce: 0, jumped: Bool.False }] }, ["jump", "tick", "tick", "tick", "tick"])
    res.score >= 100 and res.jump_over_count == 0
}

# Oracle 8: Jumping over two barrels simultaneously awards +300 double-jump bonus and "combo" cue on landing.
expect {
    m = {
        ..init(1),
        px: 10,
        py: 19,
        jump_ticks: 2,
        jump_over_count: 2,
        hazards: [
            { kind: "barrel", x: 10, y: 21, dir: 1, bounce: 0, jumped: Bool.True },
            { kind: "barrel", x: 11, y: 21, dir: -1, bounce: 0, jumped: Bool.True },
        ],
    }
    landed = step_player_vertical(step_player_vertical(m))
    landed.py == 21
        and landed.score == 300
        and landed.best_score == 300
        and List.contains(landed.cues, "combo")
        and List.contains(landed.cues, "score")
}

# Oracle 9: Coyote jump works for 1 tick after stepping off a ledge without losing jump responsiveness.
expect {
    m = { ..init(1), stage: 3, px: 5, py: 19, coyote_ticks: 0 }
    off_ledge = update(m, 1, "d")
    jumped = update(off_ledge, 1, "j")
    off_ledge.coyote_ticks == 1 and jumped.jump_ticks == 3 and List.contains(jumped.cues, "jump")
}

# Oracle 10: Hammer pickup grants powerup duration, emits "powerup" cue, and locks ladder climbing while grounded.
expect {
    m = { ..init(1), px: 22, py: 20, hammers: [{ x: 22, y: 20 }], hazards: [] }
    grabbed = check_pickups_and_hammers(m)
    cleared_notice = { ..grabbed, notice: "" }
    climb_attempt = update(cleared_notice, 1, "w")
    grabbed.hammer_ticks == hammer_duration
        and List.contains(grabbed.cues, "powerup")
        and List.is_empty(grabbed.hammers)
        and climb_attempt.jump_ticks == 0
        and climb_attempt.py == grabbed.py
        and !climb_attempt.climbing
        and Str.contains(climb_attempt.notice, "locked")
}

# Oracle 11: Active hammer smashes adjacent hazards for escalating combo points (300 -> 500 -> 800).
expect {
    m = {
        ..init(1),
        px: 10,
        py: 21,
        hammer_ticks: 20,
        hazards: [
            { kind: "barrel", x: 11, y: 21, dir: -1, bounce: 0, jumped: Bool.False },
        ],
    }
    s1 = check_hazard_collisions(m)
    m2 = { ..s1, hazards: [{ kind: "spark", x: 11, y: 21, dir: -1, bounce: 0, jumped: Bool.False }] }
    s2 = check_hazard_collisions(m2)
    m3 = { ..s2, hazards: [{ kind: "barrel", x: 9, y: 21, dir: 1, bounce: 0, jumped: Bool.False }] }
    s3 = check_hazard_collisions(m3)
    s1.score == 300
        and s2.score == 800
        and s3.score == 1600
        and List.is_empty(s3.hazards)
        and List.contains(s1.cues, "hit")
        and List.contains(s2.cues, "combo")
}

# Oracle 12: Hammer expires back to 0 ticks after hammer_duration ticks, unlocking ladders again.
expect {
    m = { ..init(1), px: 22, py: 20, hammer_ticks: 1, hammers: [], hazards: [], bonus: 5000 }
    after = update(m, 1, "tick")
    climbed = update(after, 1, "w")
    after.hammer_ticks == 0 and climbed.py == 19
}

# Oracle 13: Barrel rolls down sloped girder on Stage 1 and follows edge drop reversing direction.
expect {
    edge_b = { kind: "barrel", x: 24, y: 17, dir: 1, bounce: 0, jumped: Bool.False }
    m = { ..init(1), ticks: 2, hazards: [edge_b] }
    s1 = step_hazards(m)
    # Rolls off x=24 -> x=25 (air), then drops and reverses dir upon landing on Tier 0.
    dropped = play(s1, ["tick", "tick", "tick", "tick", "tick", "tick", "tick", "tick"])
    List.any(dropped.hazards, |h| h.y >= 18 and h.dir == -1)
}

# Oracle 14: Barrel reaching the oil drum on Stage 1 ignites and spawns a Spark chaser.
expect {
    b = { kind: "barrel", x: 3, y: 21, dir: -1, bounce: 0, jumped: Bool.False }
    m = { ..init(1), ticks: 1, px: 20, py: 20, hazards: [b] }
    next = update(m, 1, "tick")
    count_sparks(next.hazards) == 1
}

# Oracle 15: Spark chaser moves horizontally toward the player on tick.
expect {
    sp = { kind: "spark", x: 15, y: 20, dir: 1, bounce: 0, jumped: Bool.False }
    m = { ..init(1), ticks: 1, px: 8, py: 21, hazards: [sp] }
    next = update(m, 1, "tick")
    List.any(next.hazards, |h| h.kind == "spark" and h.x < 15)
}

# Oracle 16: Stage 2 conveyor belts drift player horizontally in belt direction.
expect {
    m = { ..start_stage(5, 5, 2, 1, 3, 0, 2, [], ""), px: 10, py: 16, hazards: [] }
    after = update(m, 1, "tick")
    conveyor_dir(2, 3, 10, 16) == 1 and after.px == 11
}

# Oracle 17: Stage 2 retracting top ladders alternate extended/retracted safely over 24-tick cycle.
expect {
    lads = stage_ladders(2)
    lad_a = List.fold(lads, { x: 0, top_y: 0, bot_y: 0, broken: Bool.False, retract_phase: 0 }, |acc, l| if l.x == 5 { l } else { acc })
    lad_b = List.fold(lads, { x: 0, top_y: 0, bot_y: 0, broken: Bool.False, retract_phase: 0 }, |acc, l| if l.x == 22 { l } else { acc })
    ladder_extended(lad_a, 0)
        and !ladder_extended(lad_b, 0)
        and ladder_extended(lad_a, 12)
        and ladder_extended(lad_b, 12)
        and !ladder_extended(lad_a, 20)
        and ladder_extended(lad_b, 20)
}

# Oracle 18: Stage 2 Cement Tub rides split conveyor toward the central oil drum at x=13 and ignites a Spark.
expect {
    tub = { kind: "tub", x: 11, y: 12, dir: -1, bounce: 0, jumped: Bool.False }
    m = { ..start_stage(5, 5, 2, 1, 3, 0, 1, [], ""), px: 14, py: 20, hazards: [tub] }
    s1 = update(m, 1, "tick")
    count_sparks(s1.hazards) == 1
}

# Oracle 19: Stage 3 moving elevators rise/descend in opposite directions and carry standing players.
expect {
    m = { ..start_stage(7, 7, 3, 1, 3, 0, 1, [], ""), px: 7, py: 15, elev_a_y: 16, elev_b_y: 10, hazards: [] }
    after = update(m, 1, "tick")
    after.elev_a_y == 15 and after.elev_b_y == 11 and after.py == 14
}

# Oracle 20: Stage 3 Coil Spring follows parabolic bouncing arc across the top girder (y=4,3,2,3,4).
expect {
    sp0 = { kind: "spring", x: 5, y: 4, dir: 1, bounce: 0, jumped: Bool.False }
    m = { ..start_stage(7, 7, 3, 1, 3, 0, 0, [], ""), hazards: [sp0] }
    s1 = update(m, 1, "tick")
    s2 = update(s1, 1, "tick")
    s3 = update(s2, 1, "tick")
    s4 = update(s3, 1, "tick")
    y_of = |st| List.fold(st.hazards, 99, |acc, h| if h.kind == "spring" { h.y } else { acc })
    y_of(s1) == 3 and y_of(s2) == 2 and y_of(s3) == 3 and y_of(s4) == 4
}

# Oracle 21: Stage 4 golden rivet removal opens a girder gap, awards +200 pts, and grants coyote grace.
expect {
    m = { ..start_stage(9, 9, 4, 1, 3, 0, 0, [], ""), px: 5, py: 19, hazards: [] }
    pulled = update(m, 1, "d")
    List.len(pulled.rivets) == 7
        and pulled.score == 200
        and pulled.coyote_ticks == 1
        and !has_girder(4, 6, 20, pulled.rivets)
        and List.contains(pulled.cues, "pickup")
}

# Oracle 22: Removing the final 8th rivet on Stage 4 defeats the Iron Ape and advances to Loop 2 Stage 1!
expect {
    m = {
        ..start_stage(9, 9, 4, 1, 3, 1400, 10, [], ""),
        px: 5,
        py: 19,
        bonus: 2000,
        rivets: [{ x: 6, y: 20 }],
        hazards: [],
    }
    won = update(m, 1, "d")
    won.loop == 2
        and won.stage == 1
        and won.score == 1400 + 200 + 1000 + 2000
        and won.best_score == won.score
        and List.contains(won.cues, "boss")
        and List.contains(won.cues, "levelup")
        and List.contains(won.cues, "explosion")
}

# Oracle 23: Reaching the captive summit on Stage 1 advances to Stage 2 with bonus points.
expect {
    m = { ..init(1), px: 14, py: 2, climbing: Bool.True, bonus: 3000, hazards: [] }
    cleared = update(m, 1, "w")
    cleared.stage == 2 and cleared.loop == 1 and cleared.score == 3500 and List.contains(cleared.cues, "levelup")
}

# Oracle 24: Excessive free-fall (5+ rows) causes a fatal life loss; 0 lives enters "lost" phase.
expect {
    m_hard = { ..init(1), stage: 3, px: 2, py: 18, elev_a_y: 6, fall_start_y: 12, hazards: [] }
    hard = step_player_vertical(m_hard)
    m_pit = { ..init(1), stage: 3, px: 7, py: 22, elev_a_y: 6, fall_start_y: 18, hazards: [] }
    pit = step_player_vertical(m_pit)
    m_last = { ..init(1), lives: 1, hazards: [{ kind: "barrel", x: 6, y: 21, dir: 1, bounce: 0, jumped: Bool.False }] }
    over = check_hazard_collisions(m_last)
    hard.lives == 2
        and Str.contains(hard.notice, "Hard fall")
        and pit.lives == 2
        and Str.contains(pit.notice, "shaft")
        and over.lives == 0
        and over.phase == "lost"
        and List.contains(over.cues, "hurt")
}

# Oracle 25: Bonus timer drains to 0 and costs a life.
expect {
    m = { ..init(1), bonus: 100, bonus_tick: 11, hazards: [] }
    after = update(m, 1, "tick")
    after.lives == 2 and after.bonus == 5000 and Str.contains(after.notice, "Out of time")
}

# Oracle 26: Pause freezes ticks and movement, drops time.tick wants, and resume restores live play.
expect {
    m0 = init(1)
    p = update(m0, 1, "p")
    frozen_tick = update(p, 1, "tick")
    frozen_move = update(p, 1, "d")
    resumed = update(p, 1, "p")
    p.paused
        and frozen_tick.ticks == p.ticks and frozen_tick.paused and Str.contains(frozen_tick.notice, "Paused")
        and frozen_move.px == p.px and frozen_move.ticks == p.ticks and Str.contains(frozen_move.notice, "Paused")
        and wants(p) == "{}"
        and Str.contains(wants(m0), "time.tick")
        and Str.contains(view(p), "PAUSED")
        and !resumed.paused
}

# Oracle 27: Restart (`r` / `reset`) restores initial stage, score, lives, preserves seed/best, and reseeds hazard RNG per run (no identical replay board).
expect {
    progressed = { ..start_stage(77, 999, 3, 2, 1, 4500, 88, [], "mid"), best_score: 6200, paused: Bool.True }
    r1 = update(progressed, 1, "r")
    r2 = update(progressed, 1, "reset")
    r3 = update(r1, 1, "r")
    r1 == r2
        and r1.stage == 1 and r1.loop == 1 and r1.score == 0 and r1.lives == 3
        and r1.seed == 77 and r1.best_score == 6200 and r1.run == 1
        and r3.run == 2 and r3.rng != r1.rng
}

# Oracle 28: Exact snapshot/restore roundtrip preserves gameplay state, hazards, rivets, pause, and rejects bad JSON.
expect {
    mid = {
        ..start_stage(123, 456, 4, 2, 2, 3200, 40, ["boss"], "Rivet test"),
        px: 12,
        py: 14,
        paused: Bool.True,
        hammer_ticks: 11,
        best_score: 4100,
        rivets: [{ x: 6, y: 20 }, { x: 21, y: 5 }],
    }
    snap = snapshot(mid)
    bad = restore("{\"v\":1,\"paused\":\"nope\"}")
    restore(snap) == mid and bad == init(0)
}

# Oracle 29: Determinism — identical seed and input stream yield identical state and records.
expect {
    seq = ["d", "d", "space", "tick", "tick", "tick", "tick", "a", "tick", "tick"]
    a = play(init(2026), seq)
    b = play(init(2026), seq)
    a == b and records(a) == records(b) and view(a) == view(b)
}

# Oracle 30: Records JSON emits valid audio_cues, music/mml (no doubled ties), scene, and controls legend.
expect {
    m4 = start_stage(1, 1, 4, 1, 3, 200, 5, ["jump"], "")
    rec = records(m4)
    txt = view(m4)
    mml_s1 = mml_for(init(1))
    mml_s4 = mml_for(m4)
    Str.contains(rec, "\"audio_cues\":[\"jump\"]")
        and Str.contains(rec, "\"best_score\":200")
        and Str.contains(rec, "\"theme\":\"arcade\"")
        and Str.contains(rec, "\"boss\":true")
        and Str.contains(rec, "\"scene\":{")
        and Str.contains(rec, "\"app_id\":\"girder-climb\"")
        and !Str.contains(mml_s1, "&&")
        and !Str.contains(mml_s4, "&&")
        and Str.contains(txt, "Best:200")
        and Str.contains(txt, "Controls:")
        and Str.contains(txt, "p pause")
        and Str.contains(txt, "r restart")
}

# Oracle 31: Sprite frames match declared 8x8 pixel footprints and palette has 33 entries (0=transparent).
expect {
    List.len(grove_palette) == 33
        and List.first(grove_palette) == Ok("")
        and List.len(sprite_defs) >= 6
        and List.all(sprite_defs, |d|
            d.width == 8 and d.height == 8
                and List.all(d.frames, |f|
                    List.len(f.pixels) == 64 and List.all(f.pixels, |px| px <= 32)
                )
        )
}

# Oracle 32: ANSI arrow escape keys parse identically to WASD directional tokens.
expect {
    m = init(1)
    update(m, 1, "\u(1b)[C").px == update(m, 1, "d").px
        and update(m, 1, "\u(1b)[D").px == update(m, 1, "a").px
}

# Oracle 33: Stage 4 Ape ground-pound triggers periodically and emits "boss" cue.
expect {
    m = { ..start_stage(3, 3, 4, 1, 3, 0, 0, [], ""), ape_tick: 17, hazards: [] }
    after = step_ape(m)
    after.ape_pound == 3 and List.contains(after.cues, "boss") and List.len(after.hazards) == 1
}

# Oracle 34: Help overlay empties wants(), freezes ticks/gameplay, ignores p toggle, and dismisses on help/Esc/Escape/esc without leaking.
expect {
    m = init(1)
    h = update(m, 1, "?")
    ticked = update(h, 1, "tick")
    jticked = update(h, 1, "{\"cap\":\"time.tick\"}")
    p_in_help = update(h, 1, "p")
    c = update(h, 1, "help")
    esc_byte = update(h, 1, "\u(1b)")
    esc_word = update(h, 1, "Escape")
    on_lad = { ..m, px: 22, py: 17, climbing: Bool.True, hazards: [] }
    lad_h = update(on_lad, 1, "?")
    esc_short = update(lad_h, 1, "esc")
    noop_word = update(on_lad, 1, "Escape")
    noop_short = update(on_lad, 1, "esc")
    paused_help = update(update(m, 1, "p"), 1, "?")
    ph_dismiss = update(paused_help, 1, "\u(1b)")
    h.show_help
        and wants(h) == "{}"
        and Str.contains(view(h), "Help:")
        and h.score == m.score
        and h.lives == m.lives
        and ticked.ticks == h.ticks
        and ticked.bonus_tick == h.bonus_tick
        and ticked.lives == h.lives
        and jticked.ticks == h.ticks
        and !p_in_help.paused
        and p_in_help.show_help
        and !c.show_help
        and !esc_byte.show_help
        and !esc_byte.paused
        and !esc_word.show_help
        and !esc_word.paused
        and !esc_short.show_help
        and !esc_short.paused
        and esc_short.py == 17
        and update(on_lad, 1, "s").py == 18
        and !noop_word.paused
        and noop_short.py == 17
        and !ph_dismiss.show_help
        and ph_dismiss.paused
}

# Oracle 35: restore() rejects U64::MAX and out-of-range loop, ticks, score, and best_score cleanly.
expect {
    base = init(42)
    bad_loop_max = restore(snapshot({ ..base, loop: 18446744073709551615 }))
    bad_loop_hi = restore(snapshot({ ..base, loop: 10000 }))
    bad_ticks_max = restore(snapshot({ ..base, ticks: 18446744073709551615 }))
    bad_score_max = restore(snapshot({ ..base, score: 18446744073709551615, best_score: 18446744073709551615 }))
    bad_best_lt = restore(snapshot({ ..base, score: 500, best_score: 100 }))
    fallback = init(0)
    bad_loop_max == fallback
        and bad_loop_hi == fallback
        and bad_ticks_max == fallback
        and bad_score_max == fallback
        and bad_best_lt == fallback
}

# Oracle 36: restore() enforces phase/lives, climbing/hammer, fall_start_y, bonus_tick, strict numeric types, and rivet validity.
expect {
    base = init(42)
    s4 = start_stage(42, 42, 4, 1, 3, 0, 0, [], "")
    bad_l0_play = restore(snapshot({ ..base, lives: 0, phase: "playing" }))
    bad_l5_lost = restore(snapshot({ ..base, lives: 5, phase: "lost" }))
    bad_climb_ham = restore(snapshot({ ..base, climbing: Bool.True, hammer_ticks: 28 }))
    bad_fall = restore(snapshot({ ..base, fall_start_y: -99999 }))
    bad_btick = restore(snapshot({ ..base, bonus_tick: 13 }))
    bad_dup_rv = restore(snapshot({ ..s4, rivets: [{ x: 6, y: 20 }, { x: 6, y: 20 }] }))
    bad_s1_rv = restore(snapshot({ ..base, rivets: [{ x: 6, y: 20 }] }))
    bad_non_rv = restore(snapshot({ ..s4, rivets: [{ x: 10, y: 20 }] }))
    corrupt_score = restore("{\"v\":1,\"seed\":42,\"rng\":42,\"stage\":1,\"loop\":1,\"ticks\":0,\"px\":6,\"py\":21,\"facing\":\">\",\"jump_ticks\":0,\"coyote_ticks\":0,\"jump_buffer\":0,\"fall_start_y\":21,\"climbing\":false,\"jump_over_count\":0,\"lives\":3,\"score\":\"CORRUPT\",\"best_score\":0,\"bonus\":5000,\"bonus_tick\":0,\"hammer_ticks\":0,\"hammer_combo\":0,\"phase\":\"playing\",\"paused\":false,\"show_help\":false,\"ape_tick\":0,\"ape_pound\":0,\"elev_a_y\":16,\"elev_b_y\":10,\"elev_a_dir\":-1,\"elev_b_dir\":1,\"hazards\":[],\"hammers\":[],\"pickups\":[],\"rivets\":[],\"cues\":[],\"notice\":\"\"}")
    neg_score = restore("{\"v\":1,\"seed\":42,\"rng\":42,\"stage\":1,\"loop\":1,\"ticks\":0,\"px\":6,\"py\":21,\"facing\":\">\",\"jump_ticks\":0,\"coyote_ticks\":0,\"jump_buffer\":0,\"fall_start_y\":21,\"climbing\":false,\"jump_over_count\":0,\"lives\":3,\"score\":-5,\"best_score\":0,\"bonus\":5000,\"bonus_tick\":0,\"hammer_ticks\":0,\"hammer_combo\":0,\"phase\":\"playing\",\"paused\":false,\"show_help\":false,\"ape_tick\":0,\"ape_pound\":0,\"elev_a_y\":16,\"elev_b_y\":10,\"elev_a_dir\":-1,\"elev_b_dir\":1,\"hazards\":[],\"hammers\":[],\"pickups\":[],\"rivets\":[],\"cues\":[],\"notice\":\"\"}")
    fallback = init(0)
    bad_l0_play == fallback
        and bad_l5_lost == fallback
        and bad_climb_ham == fallback
        and bad_fall == fallback
        and bad_btick == fallback
        and bad_dup_rv == fallback
        and bad_s1_rv == fallback
        and bad_non_rv == fallback
        and corrupt_score == fallback
        and neg_score == fallback
}

# Oracle 37: restore() rejects non-allowlisted audio cues AND records() JSON-escapes cue strings cleanly.
expect {
    bad_cue = restore(snapshot({ ..init(42), cues: ["foo\"bar"] }))
    raw_rec = records({ ..init(42), cues: ["foo\"bar\\baz"] })
    bad_cue == init(0)
        and Str.contains(raw_rec, "\"audio_cues\":[\"foo\\\"bar\\\\baz\"]")
        and match RocJson.decode(raw_rec) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
}

# Oracle 38: Stage 3 elevators bounce smoothly within [6, 20] without wrapping or snatching players off the solid y=5 girder.
expect {
    top_a = { ..start_stage(7, 7, 3, 1, 3, 0, 1, [], ""), px: 7, py: 5, elev_a_y: 6, elev_a_dir: -1, elev_b_y: 20, elev_b_dir: 1, hazards: [] }
    bounced_a = update(top_a, 1, "tick")
    bot_b = { ..start_stage(7, 7, 3, 1, 3, 0, 1, [], ""), px: 18, py: 19, elev_a_y: 6, elev_a_dir: -1, elev_b_y: 20, elev_b_dir: 1, hazards: [] }
    bounced_b = update(bot_b, 1, "tick")
    on_solid = { ..start_stage(7, 7, 3, 1, 3, 0, 1, [], ""), px: 7, py: 4, elev_a_y: 5, elev_a_dir: -1, elev_b_y: 10, elev_b_dir: 1, hazards: [] }
    after_solid = step_elevators({ ..on_solid, ticks: 2 })
    bounced_a.elev_a_y == 7
        and bounced_a.elev_a_dir == 1
        and bounced_a.py == 6
        and bounced_b.elev_b_y == 19
        and bounced_b.elev_b_dir == -1
        and bounced_b.py == 18
        and after_solid.py == 4
}

# Oracle 39: Stage 3 Coil Spring falls at dy=1 and hits standing players on odd Y rows (26, 19) and (26, 9).
expect {
    s_hit_19 = {
        ..start_stage(7, 7, 3, 1, 3, 0, 0, [], ""),
        px: 26,
        py: 19,
        hazards: [{ kind: "spring", x: 26, y: 18, dir: 0, bounce: 20, jumped: Bool.False }],
    }
    s_hit_9 = {
        ..start_stage(7, 7, 3, 1, 3, 0, 0, [], ""),
        px: 26,
        py: 9,
        hazards: [{ kind: "spring", x: 26, y: 8, dir: 0, bounce: 10, jumped: Bool.False }],
    }
    after_19 = update(s_hit_19, 1, "tick")
    after_9 = update(s_hit_9, 1, "tick")
    after_19.lives == 2 and after_9.lives == 2
}

# Oracle 40: Mandatory corridors and ladders on Stages 1, 3, and 4 do NOT auto-grab hammers or lock ladders.
expect {
    # Stage 1 walk across Tier 1 from x=22 to x=14 underneath (17, 16) hammer.
    s1_start = { ..start_stage(1, 1, 1, 1, 3, 0, 0, [], ""), px: 22, py: 17, hazards: [] }
    s1_walked = play(s1_start, ["a", "a", "a", "a", "a", "a", "a", "a"])
    # Stage 3 climb center ladder x=13 past (11, 13) hammer.
    s3_start = { ..start_stage(1, 1, 3, 1, 3, 0, 0, [], ""), px: 13, py: 19, hazards: [] }
    s3_climbed = play(s3_start, ["w", "w", "w", "w", "w", "w", "w"])
    # Stage 4 climb left ladder x=3 past (13, 8) hammer.
    s4_start = { ..start_stage(1, 1, 4, 1, 3, 0, 0, [], ""), px: 3, py: 14, hazards: [] }
    s4_climbed = play(s4_start, ["w", "w", "w", "w", "w", "w", "w"])
    s1_walked.hammer_ticks == 0
        and s1_walked.px == 14
        and s3_climbed.hammer_ticks == 0
        and s3_climbed.py == 12
        and s4_climbed.hammer_ticks == 0
        and s4_climbed.py == 7
}

# Oracle 41: Stage 4 falling through a removed (6, 15) rivet does NOT remove the lower (6, 20) rivet mid-air.
expect {
    s4_removed_upper = List.drop_if(initial_rivets, |rv| rv.x == 6 and rv.y == 15)
    falling = {
        ..start_stage(9, 9, 4, 1, 3, 0, 0, [], ""),
        px: 6,
        py: 17,
        fall_start_y: 14,
        rivets: s4_removed_upper,
        hazards: [],
    }
    mid_air = check_rivets({ ..falling, py: 18 })
    has_pos(mid_air.rivets, 6, 20) and List.len(mid_air.rivets) == 7
}

# Oracle 42: Stage 4 rivet pull grants coyote grace (the pulling move's own
# tick consumes one), one more grace tick to step clear, then falls.
expect {
    m = { ..start_stage(9, 9, 4, 1, 3, 0, 0, [], ""), px: 5, py: 19, hazards: [] }
    pulled = update(m, 1, "d")
    t1 = update(pulled, 1, "tick")
    t2 = update(t1, 1, "tick")
    escaped = update(t2, 1, "d")
    dropped = update(t2, 1, "tick")
    pulled.py == 19
        and t1.py == 19
        and t1.lives == 3
        and t2.py == 20
        and t2.lives == 3
        and escaped.px == 7
        and escaped.py == 19
        and escaped.lives == 3
        and dropped.py == 21
}

# Oracle 43: step_player_vertical does NOT award jump_over_count bonus mid-air when nt == 0 over a gap.
expect {
    m = {
        ..start_stage(1, 1, 3, 1, 3, 0, 0, [], ""),
        px: 6,
        py: 18,
        jump_ticks: 1,
        jump_over_count: 2,
        fall_start_y: 19,
        hazards: [],
    }
    airborne = step_player_vertical(m)
    airborne.jump_ticks == 0 and airborne.score == 0 and airborne.jump_over_count == 2
}

# Oracle 44: best_score tracks peak score and survives stage clear and restart.
expect {
    m = { ..init(1), px: 14, py: 2, climbing: Bool.True, bonus: 3000, hazards: [] }
    cleared = update(m, 1, "w")
    restarted = update(cleared, 1, "r")
    cleared.best_score == 3500
        and restarted.score == 0
        and restarted.best_score == 3500
        and restore(snapshot(restarted)) == restarted
}

play_rep : Model, Str, U64 -> Model
play_rep = |m, key, n|
    if n == 0 {
        m
    } else {
        play_rep(update(m, 1, key), key, n - 1)
    }

# Oracle 45: WIN to completion - play Stage 4 by commands alone, pulling all
# 8 rivets tier by tier while spawned Sparks/barrels move on every action
# tick and the bonus clock drains, defeating the Ape and advancing to Loop 2
# with a C grade (7900: rivets + pickups + 1000 + 4100 remaining bonus).
expect {
    s0 = { ..start_stage(9, 9, 4, 1, 3, 0, 0, [], ""), hazards: [] }
    s1 = play_rep(s0, "a", 2)
    s2 = play_rep(s1, "d", 18)
    s3 = play_rep(s2, "w", 5)
    s4 = play_rep(s3, "a", 18)
    s5 = play_rep(s4, "a", 3)
    s6 = play_rep(s5, "w", 5)
    s7 = play_rep(s6, "d", 18)
    s8 = play_rep(s7, "d", 3)
    s9 = play_rep(s8, "w", 5)
    # Top tier: pull the x=21 rivet, drop through its gap to the y=9 tier
    # (dodging the chasing Sparks), cross to the x=3 ladder, climb, and pull
    # the final x=6 rivet.
    won = play(s9, ["a", "a", "a", "tick", "Jump", "Jump", "a", "a", "a", "a", "Jump", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "w", "w", "w", "w", "w", "d", "d", "d"])
    List.len(s1.rivets) == 7
        and s3.py == 14
        and s6.py == 9
        and s9.py == 4
        and s9.px == 24
        and won.loop == 2
        and won.stage == 1
        and won.phase == "playing"
        and won.lives == 3
        and won.score == 7900
        and won.best_score == 7900
        and Str.contains(won.notice, "Iron Ape defeated")
        and Str.contains(won.notice, "GRADE:C")
        and Str.contains(view(won), "Buttons: [Left] [Right] [Jump] [Hint] [Next] [Pause] [Restart] [Help] [Quit]")
}

# Oracle 46: LOSE to completion - bonus timeouts (and any barrel hits) burn
# all 3 lives to the lost phase; [Next] then restarts a fresh run.
expect {
    doomed = { ..init(3), bonus: 100, bonus_tick: 11, hazards: [], score: 700, best_score: 700 }
    lost = play_rep(doomed, "tick", 2000)
    restarted = update(lost, 1, "Next")
    lost.phase == "lost"
        and lost.lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "GRADE:F")
        and Str.contains(view(lost), "Buttons: [Next] [Restart] [Hint] [Help]")
        and wants(lost) == "{}"
        and restarted.phase == "playing"
        and restarted.lives == 3
        and restarted.stage == 1
        and restarted.loop == 1
        and restarted.score == 0
        and restarted.best_score == lost.best_score
        and lost.relief == 1
        and restarted.relief == 1
        and restarted.bonus == 5500
        and restarted.run == 1
}

# Oracle 47: Declared buttons and word aliases drive the same commands as
# keys, and capitalized words never decompose into single-char commands.
expect {
    m = { ..init(1), hazards: [], score: 400, best_score: 400 }
    right = update(m, 1, "Right")
    left = update(right, 1, "Left")
    jumped = update(m, 1, "Jump")
    hinted = update(m, 1, "Hint")
    waited = update(m, 1, "Next")
    helped = update(m, 1, "Help")
    unhelped = update(helped, 1, "Next")
    paused = update(m, 1, "Pause")
    resumed = update(paused, 1, "Next")
    restarted = update(m, 1, "Restart")
    unknown = update(m, 1, "foobar")
    on_ladder = { ..m, px: 22, py: 20 }
    climbed = update(on_ladder, 1, "Up")
    descended = update(climbed, 1, "Down")
    Str.contains(view(m), "Buttons: [Left] [Right] [Jump] [Hint] [Next] [Pause] [Restart] [Help] [Quit]")
        and Str.contains(view(m), "GOAL:")
        and right.px == m.px + 1
        and right.score == 400
        and left.px == m.px
        and jumped.jump_ticks == 3
        and Str.contains(hinted.notice, "Hint:")
        and hinted.hint_debt == 1
        and hinted.ticks == m.ticks
        and hinted.px == m.px
        and waited.ticks == m.ticks + 1
        and helped.show_help
        and !unhelped.show_help
        and paused.paused
        and !resumed.paused
        and restarted.score == 0
        and restarted.best_score == 400
        and unknown.px == m.px
        and unknown.score == 400
        and unknown.phase == "playing"
        and Str.contains(unknown.notice, "Unknown command")
        and climbed.py == 19
        and descended.py == 20
}

# Oracle 48: DANGER warning names close hazards and a dying bonus timer,
# and reads DANGER: none on a safe opening board (labelled every state).
expect {
    safe = { ..init(1), hazards: [] }
    near = { ..safe, hazards: [{ kind: "barrel", x: 8, y: 21, dir: -1, bounce: 0, jumped: Bool.False }] }
    low_bonus = { ..safe, bonus: 400 }
    hinted_near = update(near, 1, "hint")
    Str.contains(view(safe), "DANGER: none")
        and Str.contains(view(near), "DANGER: hazard close")
        and Str.contains(view(low_bonus), "DANGER: bonus almost out")
        and Str.contains(hinted_near.notice, "DANGER")
}

# Oracle 49: No dead/silent controls - bracketed button labels and missing
# case aliases work, [Pause] toggles, blocked/unknown/gated input explains
# itself (and roundtrips), the Ape ignores hammer immunity, and the bonus
# clock shrinks per loop.
expect {
    m = { ..init(1), hazards: [] }
    bracketed = play(m, ["[Right]", "[Left]", "[Jump]"])
    caps = play(m, ["WEST", "East", "GOAL", "HOP"])
    pause_twice = play(m, ["[Pause]", "[Pause]"])
    no_ladder = update(m, 1, "Up")
    edge = update({ ..m, px: 0 }, 1, "Left")
    unknown = update(m, 1, "foobar")
    lost_move = update({ ..m, phase: "lost", lives: 0 }, 1, "Left")
    ape_hammer = check_hazard_collisions({ ..start_stage(1, 1, 4, 1, 3, 0, 0, [], ""), px: 13, py: 4, hammer_ticks: 20, hazards: [] })
    bracketed.px == m.px and bracketed.jump_ticks == 3
        and caps.px == m.px and caps.jump_ticks == 3
        and !pause_twice.paused and Str.contains(pause_twice.notice, "Resumed")
        and no_ladder.py == m.py and Str.contains(no_ladder.notice, "No climbable ladder")
        and edge.px == 0 and Str.contains(edge.notice, "Edge of the girder")
        and Str.contains(unknown.notice, "Unknown command")
        and restore(snapshot(unknown)) == unknown
        and Str.contains(lost_move.notice, "Game over")
        and ape_hammer.lives == 2 and Str.contains(ape_hammer.notice, "Iron Ape")
        and bonus_for_loop(1) == 5000 and bonus_for_loop(2) == 4500 and bonus_for_loop(9) == 2500
        and start_stage(1, 1, 1, 3, 3, 0, 0, [], "").bonus == 4000
}

# Oracle 50: Every successful move/climb/jump advances the world one tick
# (bonus clock included); blocked/unknown/empty input is an ERROR notice
# with zero state change (position, facing, ticks, score all untouched).
expect {
    m = { ..init(1), hazards: [], facing: ">" }
    walked = update(m, 1, "Right")
    blocked = update({ ..m, px: 0 }, 1, "Left")
    no_ladder = update(m, 1, "Up")
    unknown = update(m, 1, "foobar")
    empty = update(m, 1, "")
    resume_noop = update(m, 1, "resume")
    walked.px == m.px + 1
        and walked.ticks == m.ticks + 1
        and walked.bonus_tick == m.bonus_tick + 1
        and blocked.px == 0 and blocked.ticks == m.ticks and blocked.facing == ">"
        and Str.contains(blocked.notice, "ERROR:")
        and no_ladder.py == m.py and no_ladder.ticks == m.ticks
        and Str.contains(no_ladder.notice, "ERROR:")
        and unknown.px == m.px and unknown.ticks == m.ticks and unknown.score == m.score
        and Str.contains(unknown.notice, "ERROR: Unknown command")
        and empty.ticks == m.ticks and Str.contains(empty.notice, "ERROR:")
        and resume_noop.ticks == m.ticks and Str.contains(resume_noop.notice, "ERROR:")
}

# Oracle 51: S-F grade thresholds, state-aware Buttons rows (only live
# buttons declared), and grade in records.
expect {
    m = init(1)
    paused = update(m, 1, "Pause")
    helped = update(m, 1, "Help")
    lost = { ..m, phase: "lost", lives: 0, score: 700, best_score: 700 }
    grade_for_score(25000) == "S"
        and grade_for_score(18000) == "A"
        and grade_for_score(12000) == "B"
        and grade_for_score(7000) == "C"
        and grade_for_score(3000) == "D"
        and grade_for_score(2999) == "F"
        and Str.contains(view(m), "GRADE:F")
        and Str.contains(view(paused), "Buttons: [Next] [Pause] [Hint] [Restart] [Help] [Quit]")
        and !Str.contains(view(paused), "[Left]")
        and Str.contains(view(helped), "Buttons: [Next] [Help] [Hint] [Restart] [Quit]")
        and Str.contains(view(lost), "Buttons: [Next] [Restart] [Hint] [Help]")
        and !Str.contains(view(lost), "[Jump]")
        and Str.contains(records({ ..m, score: 26000, best_score: 26000 }), "\"grade\":\"S\"")
}

# Oracle 52: restore() rejects forged snapshots the game never deals:
# extra lives, bonus above the loop cap, invented pickup points, off-stage
# hammers, and hazards the stage never spawns; dealt items still roundtrip.
expect {
    base = init(42)
    s4 = start_stage(42, 42, 4, 3, 3, 0, 0, [], "")
    bad_lives = restore(snapshot({ ..base, lives: 5 }))
    bad_bonus = restore(snapshot({ ..s4, bonus: 5000 }))
    bad_pickup = restore(snapshot({ ..base, pickups: [{ x: 12, y: 16, pts: 5000, label: "Umbrella" }] }))
    bad_hammer = restore(snapshot({ ..base, hammers: [{ x: 1, y: 1 }] }))
    bad_spring = restore(snapshot({ ..base, hazards: [{ kind: "spring", x: 5, y: 4, dir: 1, bounce: 0, jumped: Bool.False }] }))
    bad_tub = restore(snapshot({ ..base, hazards: [{ kind: "tub", x: 5, y: 4, dir: 1, bounce: 0, jumped: Bool.False }] }))
    dup_pickup = restore(snapshot({ ..base, pickups: [{ x: 12, y: 16, pts: 300, label: "Umbrella" }, { x: 12, y: 16, pts: 300, label: "Umbrella" }] }))
    fallback = init(0)
    bad_lives == fallback
        and bad_bonus == fallback
        and bad_pickup == fallback
        and bad_hammer == fallback
        and bad_spring == fallback
        and bad_tub == fallback
        and dup_pickup == fallback
        and restore(snapshot(base)) == base
        and restore(snapshot(s4)) == s4
}

# Oracle 53: Hint debt accrues per Hint, shaves grade-effective score,
# survives restart/quit/loss-next, caps with an ERROR (button omitted),
# and is repaid by clearing a stage.
expect {
    m = { ..init(1), hazards: [], score: 3150, best_score: 3150 }
    hinted = update(m, 1, "Hint")
    hinted2 = update(hinted, 1, "[hint]")
    restarted = update(hinted2, 1, "Restart")
    quit = update(hinted, 1, "Quit")
    quit_again = update(quit, 1, "Quit")
    after_quit = update(quit, 1, "Next")
    capped = { ..m, hint_debt: 6 }
    refused = update(capped, 1, "Hint")
    clearing = { ..init(1), px: 14, py: 2, climbing: Bool.True, bonus: 3000, hazards: [], hint_debt: 2 }
    cleared = update(clearing, 1, "w")
    hinted.hint_debt == 1
        and hinted2.hint_debt == 2
        and Str.contains(view(hinted2), "SCORE:3150")
        and Str.contains(view(hinted2), "GRADE:F")
        and restarted.hint_debt == 2 and restarted.score == 0 and restarted.run == 1
        and quit.phase == "lost" and quit.hint_debt == 1 and quit.relief == 1
        and quit_again.phase == "lost" and quit_again.relief == 1
        and Str.contains(quit_again.notice, "ERROR:")
        and after_quit.hint_debt == 1 and after_quit.relief == 1 and after_quit.bonus == 5500
        and refused.hint_debt == 6 and refused.ticks == capped.ticks
        and Str.contains(refused.notice, "ERROR:")
        and !Str.contains(view(capped), "[Hint]")
        and restore(snapshot(capped)) == capped
        and cleared.stage == 2 and cleared.hint_debt == 1 and cleared.score == 3500
}

# Oracle 54: Buttons row declares only live buttons - no [Up]/[Down]
# without a climbable ladder or under a hammer, no [Jump] from a ladder,
# no [Left] at the edge; bracket labels work in any case.
expect {
    m = { ..init(1), hazards: [] }
    ladder_foot = { ..m, px: 22, py: 20 }
    climbing = { ..m, px: 22, py: 19, climbing: Bool.True }
    hammered = { ..m, px: 22, py: 20, hammer_ticks: 10 }
    edge = { ..m, px: 0 }
    Str.contains(view(m), "Buttons: [Left] [Right] [Jump] [Hint] [Next] [Pause] [Restart] [Help] [Quit]")
        and Str.contains(view(ladder_foot), "[Up]")
        and !Str.contains(view(ladder_foot), "[Down]")
        and Str.contains(view(climbing), "Buttons: [Up] [Down] [Hint] [Next] [Pause] [Restart] [Help] [Quit]")
        and !Str.contains(view(hammered), "[Up]")
        and Str.contains(view(hammered), "[Jump]")
        and !Str.contains(view(edge), "[Left]")
        and Str.contains(view(edge), "[Right]")
        and update(m, 1, "[right]").px == m.px + 1
        and update(m, 1, "[QUIT]").phase == "lost"
}

# Oracle 55: Junk and arity errors (multi-word, trailing args, malformed
# or cap-less JSON, leading spaces) answer ERROR with zero state change;
# a well-formed non-tick cap event stays silent.
expect {
    m = { ..init(1), hazards: [], score: 400, best_score: 400 }
    junk = List.map(["left right", "left 2", "{not json", "{\"x\":1}", "  left", "hint hint"], |raw| update(m, 1, raw))
    cap_event = update(m, 1, "{\"cap\":\"other\"}")
    List.all(junk, |j|
        j.px == m.px and j.py == m.py and j.ticks == m.ticks
            and j.score == 400 and j.hint_debt == 0 and j.phase == "playing"
            and Str.contains(j.notice, "ERROR:")
    )
        and cap_event.ticks == m.ticks
        and !Str.contains(cap_event.notice, "ERROR:")
}

# Oracle 56: Loss eases (relief slows spawns and the real-time clock,
# extends bonus time) but relief time is not score and relief costs
# grade points; winning the loop spends relief and escalates.
expect {
    eased = { ..init(1), relief: 2 }
    clearing = { ..init(1), px: 14, py: 2, climbing: Bool.True, bonus: 5500, hazards: [], relief: 1 }
    cleared = update(clearing, 1, "w")
    finale = {
        ..start_stage(9, 9, 4, 1, 3, 1400, 10, [], ""),
        px: 5,
        py: 19,
        bonus: 2000,
        rivets: [{ x: 6, y: 20 }],
        hazards: [],
        relief: 2,
        hint_debt: 3,
    }
    won = update(finale, 1, "d")
    spawn_interval(eased) == 19
        and Str.contains(wants(eased), "time.tick:300")
        and cleared.score == 5500
        and cleared.bonus == 5500
        and cleared.relief == 1
        and grade_for_model({ ..init(1), score: 3400, best_score: 3400, relief: 2 }) == "F"
        and won.loop == 2 and won.relief == 0 and won.hint_debt == 1
        and won.bonus == 4500 and won.score == 4600
}

# Oracle 57: Snapshot forgery bounds for the new fields and dealt-state
# invariants; legacy snapshots restore with zero defaults and a fresh
# snapshot omits the additive fields (byte-identical legacy form).
expect {
    base = init(42)
    s3 = start_stage(42, 42, 3, 1, 3, 0, 0, [], "")
    spark = { kind: "spark", x: 10, y: 20, dir: 1, bounce: 0, jumped: Bool.False }
    legacy = restore("{\"v\":1,\"seed\":42,\"rng\":42,\"stage\":1,\"loop\":1,\"ticks\":0,\"px\":6,\"py\":21,\"facing\":\">\",\"jump_ticks\":0,\"coyote_ticks\":0,\"jump_buffer\":0,\"fall_start_y\":21,\"climbing\":false,\"jump_over_count\":0,\"lives\":3,\"score\":0,\"best_score\":0,\"bonus\":5000,\"bonus_tick\":0,\"hammer_ticks\":0,\"hammer_combo\":0,\"phase\":\"playing\",\"paused\":false,\"show_help\":false,\"ape_tick\":0,\"ape_pound\":0,\"elev_a_y\":16,\"elev_b_y\":10,\"elev_a_dir\":-1,\"elev_b_dir\":1,\"hazards\":[],\"hammers\":[],\"pickups\":[],\"rivets\":[],\"cues\":[],\"notice\":\"\"}")
    carried = { ..base, hint_debt: 2, relief: 1, run: 3, bonus: 5500 }
    fallback = init(0)
    restore(snapshot({ ..base, hint_debt: 7 })) == fallback
        and restore(snapshot({ ..base, relief: 3 })) == fallback
        and restore(snapshot({ ..base, run: 10000 })) == fallback
        and restore(snapshot({ ..base, score: 200000, best_score: 200000 })) == fallback
        and restore(snapshot({ ..base, bonus: 5100 })) == fallback
        and restore(snapshot({ ..base, bonus: 5050 })) == fallback
        and restore(snapshot({ ..base, hazards: [spark, spark, spark] })) == fallback
        and restore(snapshot({ ..start_stage(42, 42, 4, 1, 3, 0, 0, [], ""), rivets: [] })) == fallback
        and restore(snapshot({ ..base, py: 1 })) == fallback
        and restore(snapshot({ ..base, phase: "lost", lives: 0, paused: Bool.True })) == fallback
        and restore(snapshot({ ..base, climbing: Bool.True, jump_ticks: 2 })) == fallback
        and restore(snapshot({ ..base, elev_a_y: 7 })) == fallback
        and restore(snapshot({ ..s3, hazards: [{ kind: "spring", x: 5, y: 4, dir: 1, bounce: 41, jumped: Bool.False }] })) == fallback
        and legacy.hint_debt == 0 and legacy.relief == 0 and legacy.run == 0 and legacy.px == 6
        and !Str.contains(snapshot(base), "hint_debt")
        and restore(snapshot(carried)) == carried
}

# Oracle 58: GOAL/DANGER/SCORE/GRADE labelled in every state; quit
# forfeits to a lost run with an F grade at zero score.
expect {
    m = { ..init(1), hazards: [] }
    paused = update(m, 1, "Pause")
    helped = update(m, 1, "Help")
    quit = update(m, 1, "q")
    labelled = |st|
        Str.contains(view(st), "GOAL:")
            and Str.contains(view(st), "DANGER:")
            and Str.contains(view(st), "SCORE:")
            and Str.contains(view(st), "GRADE:")
    labelled(m) and labelled(paused) and labelled(helped) and labelled(quit)
        and quit.phase == "lost" and quit.lives == 0 and quit.relief == 1
        and Str.contains(view(quit), "GRADE:F")
        and Str.contains(view(quit), "Buttons: [Next] [Restart] [Hint] [Help]")
        and wants(quit) == "{}"
}
