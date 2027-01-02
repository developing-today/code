import lib.RocJson
import lib.Screen
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Bubble Keep — five-stage Bubble Bobble-inspired single-screen arcade platformer.
#
# Core mechanics (exact I64 fixed-point integers, zero floats, deterministic replay):
#   - Move (a/d or arrows), Jump (w/up/space/k), Blow Bubble (f/z/x/j/bubble).
#   - One-way platforms: jump UP through from below, land solidly on top while falling.
#   - Wrap-around floor/ceiling pits: falling through a bottom gap wraps out the ceiling.
#   - Airflow currents per stage carry floating bubbles across the arena.
#   - Trapping enemies: bubbles trap Hoppers, Spitters, and Divers; jump into or push
#     trapped bubbles to POP them (flood chain-pops adjacent trapped bubbles for 2x/4x/8x!).
#   - Tactical bubble-stepping: falling onto an EMPTY floating bubble bounces you skyward.
#   - Angry breakout: unpopped trapped bubbles turn angry (red) then break out fast.
#   - Hurry-up timer: at T<=25 music speeds up; at T==0 a relentless Ghost chaser spawns.
#   - Specialty bubbles & Candy drops: Speed (S), Long-Range (L), Rapid-Fire (R),
#     Lightning row-bolt (Z), Fire column-scorch (F), plus EXTEND bonus letters (+1 life!).
#   - Stage 5+ Boss: King Slime takes multiple bubble hits or chain-pop blasts!
#   - Goal: clear all five stages to WIN, then [Next] starts a harder loop
#     (angry foes, tougher boss, faster ticks) or [Restart] starts fresh.
#     [Hint] always names the goal or the current DANGER.

Pos : {
    x : I64,
    y : I64,
}

Bubble : {
    x : I64,
    y : I64,
    dir : I64,
    shoot_ticks : U64,
    age : U64,
    trapped : Str,
    angry : Bool,
    special : Str,
}

Enemy : {
    kind : Str,
    x : I64,
    y : I64,
    dir : I64,
    vy : I64,
    angry : Bool,
    telegraph : U64,
    cooldown : U64,
}

Shot : {
    kind : Str,
    x : I64,
    y : I64,
    dir : I64,
    ttl : U64,
}

Pickup : {
    kind : Str,
    x : I64,
    y : I64,
    vx : I64,
    vy : I64,
    pts : U64,
    age : U64,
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
    facing : I64,
    jump_ticks : U64,
    jump_buffer : U64,
    shoot_cd : U64,
    invuln_ticks : U64,
    lives : U64,
    score : U64,
    best_score : U64,
    combo : U64,
    hurry_ticks : U64,
    hurry_warned : Bool,
    ghost_active : Bool,
    ghost_x : I64,
    ghost_y : I64,
    boss_hp : U64,
    boss_max_hp : U64,
    boss_x : I64,
    boss_y : I64,
    boss_dir : I64,
    boss_cd : U64,
    boss_flash : U64,
    speed_ticks : U64,
    long_ticks : U64,
    rapid_ticks : U64,
    special_kind : Str,
    special_shots : U64,
    extend_mask : U64,
    clear_ticks : U64,
    phase : Str,
    paused : Bool,
    show_help : Bool,
    bubbles : List(Bubble),
    enemies : List(Enemy),
    shots : List(Shot),
    pickups : List(Pickup),
    cues : List(Str),
    notice : Str,
    refused_caps : List(Str),
    difficulty : Str,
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

    is_platform : U64, I64, I64 -> Bool
    is_platform = has_platform

    airflow_at : U64, I64, I64 -> Pos
    airflow_at = stage_airflow
}

# --- constants ---------------------------------------------------------------

board_w : I64
board_w = 28

board_h : I64
board_h = 18

screen_w : U64
screen_w = 34

screen_h : U64
screen_h = 24

default_seed : U64
default_seed = 2685821657736338717

hurry_start : U64
hurry_start = 90

hurry_warn_at : U64
hurry_warn_at = 25

angry_at : U64
angry_at = 24

breakout_at : U64
breakout_at = 36

max_bubbles : U64
max_bubbles = 18

max_enemies : U64
max_enemies = 10

max_shots : U64
max_shots = 12

max_pickups : U64
max_pickups = 14

u64_max : U64
u64_max = 18446744073709551615

max_restore_ticks : U64
max_restore_ticks = 999999999

max_cues : U64
max_cues = 8

max_notice_bytes : U64
max_notice_bytes = 64

max_boss_hp : U64
max_boss_hp = 202

# --- Grove-compatible 33-color palette & 8x8 indexed sprites -----------------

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

sprite_defs : List(SpriteDefData)
sprite_defs = [
    {
        name: "hero",
        slot: "hero",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 220,
                pixels: [
                    0, 0, 14, 0, 14, 0, 0, 0,
                    0, 15, 15, 15, 15, 15, 0, 0,
                    0, 15, 15, 7, 1, 15, 0, 0,
                    0, 15, 15, 15, 15, 15, 0, 0,
                    0, 16, 15, 20, 15, 16, 0, 0,
                    0, 16, 15, 15, 15, 0, 0, 0,
                    0, 0, 15, 0, 15, 0, 0, 0,
                    0, 16, 16, 0, 16, 16, 0, 0,
                ],
            },
            {
                ms: 140,
                pixels: [
                    0, 0, 14, 0, 14, 0, 0, 0,
                    0, 15, 15, 15, 15, 15, 0, 0,
                    0, 15, 15, 7, 1, 20, 20, 0,
                    0, 15, 15, 15, 15, 20, 20, 0,
                    0, 16, 15, 20, 15, 0, 0, 0,
                    0, 16, 15, 15, 15, 0, 0, 0,
                    0, 15, 0, 0, 15, 0, 0, 0,
                    16, 16, 0, 0, 0, 16, 0, 0,
                ],
            },
        ],
    },
    {
        name: "bubble",
        slot: "orb",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 260,
                pixels: [
                    0, 0, 20, 20, 20, 20, 0, 0,
                    0, 20, 7, 7, 19, 19, 20, 0,
                    20, 7, 19, 0, 0, 19, 19, 20,
                    20, 19, 0, 0, 0, 0, 19, 20,
                    20, 19, 0, 0, 0, 0, 19, 20,
                    20, 19, 19, 0, 0, 19, 19, 20,
                    0, 20, 19, 19, 19, 19, 20, 0,
                    0, 0, 20, 20, 20, 20, 0, 0,
                ],
            },
            {
                ms: 160,
                pixels: [
                    0, 0, 9, 9, 9, 9, 0, 0,
                    0, 9, 14, 14, 8, 8, 9, 0,
                    9, 14, 8, 14, 1, 8, 8, 9,
                    9, 8, 14, 14, 14, 14, 8, 9,
                    9, 8, 8, 1, 1, 8, 8, 9,
                    9, 8, 14, 14, 14, 14, 8, 9,
                    0, 9, 8, 8, 8, 8, 9, 0,
                    0, 0, 9, 9, 9, 9, 0, 0,
                ],
            },
        ],
    },
    {
        name: "hopper",
        slot: "enemy",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 200,
                pixels: [
                    0, 0, 15, 15, 15, 15, 0, 0,
                    0, 15, 7, 1, 15, 7, 1, 0,
                    0, 15, 15, 15, 15, 15, 15, 0,
                    0, 16, 15, 14, 14, 15, 16, 0,
                    0, 16, 16, 15, 15, 16, 16, 0,
                    0, 0, 17, 0, 0, 17, 0, 0,
                    0, 17, 17, 0, 0, 17, 17, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "spitter",
        slot: "enemy",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 200,
                pixels: [
                    0, 0, 11, 13, 13, 11, 0, 0,
                    0, 11, 14, 1, 11, 14, 1, 0,
                    11, 11, 11, 11, 11, 13, 13, 0,
                    11, 10, 11, 11, 11, 14, 1, 0,
                    0, 10, 11, 11, 11, 10, 0, 0,
                    0, 0, 10, 0, 10, 0, 0, 0,
                    0, 10, 10, 0, 10, 10, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "diver",
        slot: "enemy",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 150,
                pixels: [
                    23, 0, 0, 23, 23, 0, 0, 23,
                    23, 23, 23, 24, 24, 23, 23, 23,
                    0, 23, 7, 1, 24, 7, 1, 0,
                    0, 23, 24, 24, 24, 24, 23, 0,
                    0, 0, 22, 23, 23, 22, 0, 0,
                    0, 0, 0, 22, 22, 0, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "boss",
        slot: "boss",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 280,
                pixels: [
                    0, 14, 0, 14, 14, 0, 14, 0,
                    0, 14, 14, 14, 14, 14, 14, 0,
                    0, 23, 23, 23, 23, 23, 23, 0,
                    23, 23, 7, 1, 23, 7, 1, 23,
                    23, 23, 23, 23, 23, 23, 23, 23,
                    22, 23, 8, 8, 8, 8, 23, 22,
                    22, 22, 23, 23, 23, 23, 22, 22,
                    0, 22, 22, 22, 22, 22, 22, 0,
                ],
            },
        ],
    },
    {
        name: "ghost",
        slot: "hazard",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 180,
                pixels: [
                    0, 0, 7, 7, 7, 7, 0, 0,
                    0, 7, 6, 7, 7, 6, 7, 0,
                    0, 7, 8, 1, 7, 8, 1, 0,
                    0, 7, 7, 7, 7, 7, 7, 0,
                    0, 6, 7, 8, 8, 7, 6, 0,
                    0, 6, 7, 7, 7, 7, 6, 0,
                    0, 6, 0, 6, 0, 6, 0, 0,
                    0, 0, 0, 0, 0, 0, 0, 0,
                ],
            },
        ],
    },
    {
        name: "pickup",
        slot: "item",
        width: 8,
        height: 8,
        frames: [
            {
                ms: 250,
                pixels: [
                    0, 0, 0, 15, 16, 0, 0, 0,
                    0, 0, 15, 16, 0, 0, 0, 0,
                    0, 9, 9, 9, 9, 9, 0, 0,
                    9, 9, 7, 9, 9, 9, 9, 0,
                    9, 9, 9, 9, 9, 9, 9, 0,
                    9, 30, 9, 9, 9, 30, 9, 0,
                    0, 30, 30, 30, 30, 30, 0, 0,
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

# --- stage definitions (5 handcrafted stages + looping) ----------------------

stage_title : U64 -> Str
stage_title = |st|
    if st == 1 { "Sunny Atrium" }
    else if st == 2 { "Twin Vents" }
    else if st == 3 { "Updraft Tower" }
    else if st == 4 { "Cyclone Vault" }
    else { "Slime Citadel" }

stage_color : U64 -> U8
stage_color = |st|
    if st == 1 { 39 }
    else if st == 2 { 178 }
    else if st == 3 { 141 }
    else if st == 4 { 75 }
    else { 167 }

# Floor & ceiling pit openings (columns where floor/ceiling are open for wrap-around).
is_pit_col : U64, I64 -> Bool
is_pit_col = |st, x|
    if st == 2 {
        (x >= 4 and x <= 7) or (x >= 20 and x <= 23)
    } else if st == 4 {
        x >= 10 and x <= 17
    } else {
        x >= 12 and x <= 15
    }

# One-way platform layout per stage (row 17 is bottom floor except pit columns).
has_platform : U64, I64, I64 -> Bool
has_platform = |st, x, y|
    if x < 0 or x >= board_w or y < 0 or y >= board_h {
        Bool.False
    } else if y == board_h - 1 {
        !is_pit_col(st, x)
    } else if st == 1 {
        # Sunny Atrium: 3 classic balanced tiers
        (y == 13 and ((x >= 3 and x <= 10) or (x >= 17 and x <= 24)))
        or (y == 9 and x >= 6 and x <= 21)
        or (y == 5 and ((x >= 2 and x <= 9) or (x >= 18 and x <= 25)))
    } else if st == 2 {
        # Twin Vents: staggered balconies spanning side pits
        (y == 13 and ((x >= 1 and x <= 7) or (x >= 11 and x <= 16) or (x >= 20 and x <= 26)))
        or (y == 9 and ((x >= 5 and x <= 12) or (x >= 15 and x <= 22)))
        or (y == 5 and x >= 9 and x <= 18)
    } else if st == 3 {
        # Updraft Tower: tall side chimneys + central stepping bridges
        (y == 13 and ((x >= 0 and x <= 6) or (x >= 11 and x <= 16) or (x >= 21 and x <= 27)))
        or (y == 10 and ((x >= 4 and x <= 10) or (x >= 17 and x <= 23)))
        or (y == 7 and x >= 9 and x <= 18)
        or (y == 4 and ((x >= 2 and x <= 8) or (x >= 19 and x <= 25)))
    } else if st == 4 {
        # Cyclone Vault: floating island ring around wide central vortex pit
        (y == 13 and ((x >= 2 and x <= 8) or (x >= 19 and x <= 25)))
        or (y == 10 and ((x >= 10 and x <= 17)))
        or (y == 7 and ((x >= 3 and x <= 9) or (x >= 18 and x <= 24)))
        or (y == 4 and x >= 8 and x <= 19)
    } else {
        # Slime Citadel (Boss arena): lower battle deck + upper sniper perches
        (y == 13 and ((x >= 2 and x <= 8) or (x >= 11 and x <= 16) or (x >= 19 and x <= 25)))
        or (y == 9 and ((x >= 4 and x <= 10) or (x >= 17 and x <= 23)))
        or (y == 5 and x >= 7 and x <= 20)
    }

# Per-stage airflow vector carrying floating bubbles.
stage_airflow : U64, I64, I64 -> Pos
stage_airflow = |st, bx, by|
    if st == 1 {
        # Gentle updraft converging toward center-top
        dx = if bx < 12 { 1 } else if bx > 15 { -1 } else { 0 }
        dy = if by > 2 { -1 } else { 0 }
        { x: dx, y: dy }
    } else if st == 2 {
        # Alternating horizontal cross-breeze
        dx = if by >= 10 { 1 } else if by >= 5 { -1 } else { 0 }
        dy = if by > 2 { -1 } else { 0 }
        { x: dx, y: dy }
    } else if st == 3 {
        # Strong diagonal updraft (right below, left above)
        dx = if by >= 9 { 1 } else { -1 }
        dy = if by > 1 { -1 } else { 0 }
        { x: dx, y: dy }
    } else if st == 4 {
        # Counter-clockwise vortex swirling around center (13, 8)
        if by >= 11 and bx < 22 {
            { x: 1, y: 0 }
        } else if bx >= 20 and by > 3 {
            { x: 0, y: -1 }
        } else if by <= 4 and bx > 6 {
            { x: -1, y: 0 }
        } else {
            { x: 0, y: 1 }
        }
    } else {
        # Boss arena: lifts bubbles straight toward King Slime's middle-upper zone
        dx = if bx < 13 { 1 } else if bx > 14 { -1 } else { 0 }
        dy = if by > 4 { -1 } else { 0 }
        { x: dx, y: dy }
    }

initial_enemies : U64, U64 -> List(Enemy)
initial_enemies = |st, lp| {
    fast = lp >= 2
    if st == 1 {
        [
            { kind: "hopper", x: 6, y: 12, dir: 1, vy: 0, angry: fast, telegraph: 0, cooldown: 4 },
            { kind: "hopper", x: 20, y: 12, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 6 },
            { kind: "hopper", x: 13, y: 8, dir: 1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 },
        ]
    } else if st == 2 {
        [
            { kind: "hopper", x: 3, y: 12, dir: 1, vy: 0, angry: fast, telegraph: 0, cooldown: 5 },
            { kind: "hopper", x: 23, y: 12, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 5 },
            { kind: "spitter", x: 14, y: 4, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 6 },
        ]
    } else if st == 3 {
        [
            { kind: "hopper", x: 6, y: 9, dir: 1, vy: 0, angry: fast, telegraph: 0, cooldown: 4 },
            { kind: "spitter", x: 22, y: 3, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 5 },
            { kind: "hopper", x: 14, y: 6, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 4 },
            { kind: "diver", x: 22, y: 12, dir: -1, vy: -1, angry: fast, telegraph: 0, cooldown: 0 },
        ]
    } else if st == 4 {
        [
            { kind: "spitter", x: 5, y: 6, dir: 1, vy: 0, angry: fast, telegraph: 0, cooldown: 5 },
            { kind: "spitter", x: 21, y: 6, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 6 },
            { kind: "hopper", x: 13, y: 9, dir: 1, vy: 0, angry: fast, telegraph: 0, cooldown: 4 },
            { kind: "diver", x: 9, y: 3, dir: 1, vy: 1, angry: fast, telegraph: 0, cooldown: 0 },
            { kind: "diver", x: 18, y: 3, dir: -1, vy: 1, angry: fast, telegraph: 0, cooldown: 0 },
        ]
    } else {
        # Boss stage: King Slime spawns separately + 2 hopper escorts
        [
            { kind: "hopper", x: 5, y: 12, dir: 1, vy: 0, angry: fast, telegraph: 0, cooldown: 5 },
            { kind: "hopper", x: 22, y: 12, dir: -1, vy: 0, angry: fast, telegraph: 0, cooldown: 5 },
        ]
    }
}

boss_hp_for : U64, U64 -> U64
boss_hp_for = |st, lp| if st == 5 { 6 + (lp - 1) * 2 } else { 0 }

# --- helpers -----------------------------------------------------------------

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

clamp_x : I64 -> I64
clamp_x = |x| clamp_i64(x, 0, board_w - 1)

clamp_y : I64 -> I64
clamp_y = |y| clamp_i64(y, 0, board_h - 1)

i64_to_u64 : I64 -> U64
i64_to_u64 = |v|
    if v <= 0 {
        0
    } else {
        match U64.from_str(v.to_str()) {
            Ok(n) => n
            Err(_) => 0
        }
    }

inc_ticks : U64 -> U64
inc_ticks = |t| if t < u64_max { t + 1 } else { u64_max }

is_known_cue : Str -> Bool
is_known_cue = |s|
    s == "jump"
    or s == "bubble"
    or s == "trap"
    or s == "pop"
    or s == "chain"
    or s == "pickup"
    or s == "hurt"
    or s == "hurry"
    or s == "stage_clear"
    or s == "game_over"

is_known_pickup : Str -> Bool
is_known_pickup = |s|
    s == "candy_speed"
    or s == "candy_long"
    or s == "candy_rapid"
    or s == "candy_bolt"
    or s == "candy_fire"
    or s == "extend"
    or s == "crown"
    or s == "emerald"
    or s == "peach"
    or s == "cherry"

trim_utf8_bytes : List(U8), U64 -> List(U8)
trim_utf8_bytes = |bytes, n|
    if n == 0 {
        []
    } else {
        sliced = List.take_first(bytes, n)
        match Str.from_utf8(sliced) {
            Ok(_) => sliced
            Err(_) => trim_utf8_bytes(bytes, n - 1)
        }
    }

cap_notice : Str -> Str
cap_notice = |s| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= max_notice_bytes {
        s
    } else {
        match Str.from_utf8(trim_utf8_bytes(bytes, max_notice_bytes)) {
            Ok(t) => t
            Err(_) => ""
        }
    }
}

push_cue : List(Str), Str -> List(Str)
push_cue = |cues, name|
    if List.any(cues, |c| c == name) { cues } else { List.append(cues, name) }

update_best : Model -> Model
update_best = |m|
    if m.score > m.best_score { { ..m, best_score: m.score } } else { m }

floor_below : U64, I64, I64 -> Bool
floor_below = |st, x, y| has_platform(st, x, y + 1)

# Helper check for bubble stepping (separate pure predicate).
can_step_on_bubble : List(Bubble), I64, I64 -> Bool
can_step_on_bubble = |bubbles, px, py|
    List.any(bubbles, |b| b.trapped == "" and b.shoot_ticks == 0 and b.y == py + 1 and abs_i64(b.x - px) <= 1)

# --- initialization & stage transitions --------------------------------------

start_stage : U64, U64, U64, U64, U64, U64, U64, U64, U64, Str, U64, U64, List(Str), Str -> Model
start_stage = |seed, rng, stage, lp, lives, score, best, ticks, speed_ticks, special_kind, special_shots, extend_mask, cues, notice| {
    bhp = boss_hp_for(stage, lp)
    {
        seed,
        rng,
        stage,
        loop: lp,
        ticks,
        px: 3,
        py: board_h - 2,
        facing: 1,
        jump_ticks: 0,
        jump_buffer: 0,
        shoot_cd: 0,
        invuln_ticks: 6,
        lives,
        score,
        best_score: if score > best { score } else { best },
        combo: 0,
        hurry_ticks: hurry_start,
        hurry_warned: Bool.False,
        ghost_active: Bool.False,
        ghost_x: 13,
        ghost_y: 0,
        boss_hp: bhp,
        boss_max_hp: bhp,
        boss_x: 13,
        boss_y: 4,
        boss_dir: 1,
        boss_cd: 8,
        boss_flash: 0,
        speed_ticks,
        long_ticks: 0,
        rapid_ticks: 0,
        special_kind,
        special_shots,
        extend_mask,
        clear_ticks: 0,
        phase: "playing",
        paused: Bool.False,
        show_help: Bool.False,
        bubbles: [],
        enemies: initial_enemies(stage, lp),
        shots: [],
        pickups: [],
        cues,
        notice,
        refused_caps: [],
        difficulty: "normal",
    }
}

init : U64 -> Model
init = |raw_seed| {
    seed = Rng.initialize(raw_seed)
    start_stage(seed, seed, 1, 1, 3, 0, 0, 0, 0, "normal", 0, 0, [], "Goal: trap+pop all foes!")
}

restart_keeping_best : Model -> Model
restart_keeping_best = |m| {
    best = if m.score > m.best_score { m.score } else { m.best_score }
    seed = Rng.initialize(m.seed)
    start_stage(seed, seed, 1, 1, 3, 0, best, 0, 0, "normal", 0, 0, [], "Fresh run! Best: ${best.to_str()}")
}

# --- M2-compatible MML tracks (strictly t,v,o,l,a-g,r,#,-,digits,<512B) -----

mml_stage_odd : Str
mml_stage_odd = "t144 v12 o4 l8 c e g o5 c o4 g e d f a o5 d o4 a f e g b o5 c r o4 g"

mml_stage_even : Str
mml_stage_even = "t152 v12 o4 l8 d f# a o5 d o4 b g e g o5 c o4 a f# d e g a g f# r"

mml_hurry : Str
mml_hurry = "t192 v14 o4 l16 c e- g o5 c o4 g e- c# f g# o5 c# o4 b- g e- d c r"

mml_boss : Str
mml_boss = "t168 v13 o3 l8 c c g c b- c a- c f g a- g f e- d g"

mml_clear : Str
mml_clear = "t176 v14 o4 l8 c e g o5 c4 o4 g o5 c2 r4"

mml_gameover : Str
mml_gameover = "t116 v11 o4 l8 e-4 d4 c#4 c2 r4"

mml_for : Model -> Str
mml_for = |m|
    if m.phase == "won" {
        mml_clear
    } else if m.phase == "lost" {
        mml_gameover
    } else if m.clear_ticks > 0 {
        mml_clear
    } else if m.hurry_ticks <= hurry_warn_at or m.ghost_active {
        mml_hurry
    } else if m.stage == 5 {
        mml_boss
    } else if (m.stage % 2) == 0 {
        mml_stage_even
    } else {
        mml_stage_odd
    }

intensity_str : Model -> Str
intensity_str = |m| {
    base = 20 + (m.stage - 1) * 12 + (m.loop - 1) * 10
    hurry_boost = if m.ghost_active { 35 } else if m.hurry_ticks <= hurry_warn_at { 20 } else { 0 }
    raw = base + hurry_boost
    clamped = if raw > 100 { 100 } else { raw }
    if clamped == 100 { "1.00" }
    else if clamped < 10 { "0.0${clamped.to_str()}" }
    else { "0.${clamped.to_str()}" }
}

# --- player actions ----------------------------------------------------------

try_walk : Model, I64 -> Model
try_walk = |m, dir| {
    step_count = if m.speed_ticks > 0 { 2 } else { 1 }
    nx = clamp_x(m.px + dir * step_count)
    if nx == m.px {
        { ..m, facing: dir, notice: "Wall! Turn around." }
    } else {
        { ..m, px: nx, facing: dir }
    }
}

try_jump : Model -> Model
try_jump = |m| {
    grounded = floor_below(m.stage, m.px, m.py) or can_step_on_bubble(m.bubbles, m.px, m.py)
    if grounded {
        {
            ..m,
            jump_ticks: 6,
            jump_buffer: 0,
            cues: push_cue(m.cues, "jump"),
        }
    } else {
        { ..m, jump_buffer: 2, notice: "Jump buffered!" }
    }
}

# [Down] / s / Down-arrow: cancel a rise and fast-fall; on the ground it
# explains itself instead of being a dead control.
try_drop : Model -> Model
try_drop = |m|
    if m.jump_ticks >= 3 {
        { ..m, jump_ticks: 2, notice: "Fast fall!" }
    } else if m.jump_ticks > 0 {
        step_player_vertical({ ..m, jump_ticks: 0, notice: "Fast fall!" })
    } else if floor_below(m.stage, m.px, m.py) or can_step_on_bubble(m.bubbles, m.px, m.py) {
        { ..m, notice: "Jump first, then [Down] falls" }
    } else {
        step_player_vertical({ ..m, notice: "Fast fall!" })
    }

try_shoot_bubble : Model -> Model
try_shoot_bubble = |m|
    if m.shoot_cd > 0 {
        { ..m, notice: "Bubble reloading..." }
    } else if List.len(m.bubbles) >= max_bubbles {
        { ..m, notice: "Too many bubbles! Pop one!" }
    } else {
        range_ticks = if m.long_ticks > 0 { 5 } else { 3 }
        cd = if m.rapid_ticks > 0 { 0 } else { 2 }
        spec = if m.special_shots > 0 { m.special_kind } else { "normal" }
        rem_shots = if m.special_shots > 0 { m.special_shots - 1 } else { 0 }
        next_spec = if rem_shots == 0 { "normal" } else { m.special_kind }
        bx = clamp_x(m.px + m.facing)
        nb = {
            x: bx,
            y: m.py,
            dir: m.facing,
            shoot_ticks: range_ticks,
            age: 0,
            trapped: "",
            angry: Bool.False,
            special: spec,
        }
        {
            ..m,
            bubbles: List.append(m.bubbles, nb),
            shoot_cd: cd,
            special_kind: next_spec,
            special_shots: rem_shots,
            cues: push_cue(m.cues, "bubble"),
        }
    }

# --- chain-pop & pickup spawning ---------------------------------------------

combo_mult : U64 -> U64
combo_mult = |n|
    if n >= 4 { 8 }
    else if n == 3 { 4 }
    else if n == 2 { 2 }
    else { 1 }

# Flood-fill BFS collecting indices of connected trapped bubbles within distance <= 2.
chain_pop_split : List(Bubble), List(Bubble), List(Bubble) -> { popped : List(Bubble), keep : List(Bubble) }
chain_pop_split = |seeds, pool, popped_acc|
    if List.is_empty(seeds) {
        { popped: popped_acc, keep: pool }
    } else {
        split = List.fold(pool, { hit: [], rest: [] }, |acc, b|
            if b.trapped != "" and List.any(seeds, |s| abs_i64(s.x - b.x) <= 2 and abs_i64(s.y - b.y) <= 2) {
                { hit: List.append(acc.hit, b), rest: acc.rest }
            } else {
                { hit: acc.hit, rest: List.append(acc.rest, b) }
            }
        )
        chain_pop_split(split.hit, split.rest, List.concat(popped_acc, seeds))
    }

drop_kind_for_roll : U64, U64 -> { kind : Str, pts : U64 }
drop_kind_for_roll = |roll, chain_count|
    if roll % 10 == 0 { { kind: "candy_speed", pts: 150 } }
    else if roll % 10 == 1 { { kind: "candy_long", pts: 150 } }
    else if roll % 10 == 2 { { kind: "candy_rapid", pts: 150 } }
    else if roll % 10 == 3 { { kind: "candy_bolt", pts: 200 } }
    else if roll % 10 == 4 { { kind: "candy_fire", pts: 200 } }
    else if roll % 10 == 5 { { kind: "extend", pts: 250 } }
    else if chain_count >= 3 { { kind: "crown", pts: 800 } }
    else if chain_count == 2 { { kind: "emerald", pts: 400 } }
    else if roll % 2 == 0 { { kind: "peach", pts: 200 } }
    else { { kind: "cherry", pts: 100 } }

spawn_pickups_for_popped : Model, List(Bubble), U64 -> Model
spawn_pickups_for_popped = |m, popped, chain_count|
    List.fold(popped, m, |acc, b|
        if List.len(acc.pickups) >= max_pickups {
            acc
        } else {
            r1 = Rng.step(acc.rng)
            chosen = drop_kind_for_roll(r1, chain_count)
            vx = if (r1 % 2) == 0 { 1 } else { -1 }
            pk = {
                kind: chosen.kind,
                x: b.x,
                y: b.y,
                vx,
                vy: -2,
                pts: chosen.pts,
                age: 0,
            }
            { ..acc, rng: r1, pickups: List.append(acc.pickups, pk) }
        }
    )

trigger_special_pop : Model, Bubble -> Model
trigger_special_pop = |m, b|
    if b.special == "lightning" {
        # Clear every enemy on row b.y (within +-1) and damage boss if aligned!
        res = List.fold(m.enemies, { keep: [], cleared: 0 }, |acc, e|
            if abs_i64(e.y - b.y) <= 1 {
                { keep: acc.keep, cleared: acc.cleared + 1 }
            } else {
                { keep: List.append(acc.keep, e), cleared: acc.cleared }
            }
        )
        boss_hit = m.stage == 5 and m.boss_hp > 0 and abs_i64(m.boss_y - b.y) <= 2
        next_bhp = if boss_hit { if m.boss_hp > 2 { m.boss_hp - 2 } else { 0 } } else { m.boss_hp }
        bonus = res.cleared * 300 + (if boss_hit { 500 } else { 0 })
        shot = { kind: "bolt", x: b.x, y: b.y, dir: b.dir, ttl: 2 }
        {
            ..m,
            enemies: res.keep,
            boss_hp: next_bhp,
            boss_flash: if boss_hit { 3 } else { m.boss_flash },
            score: m.score + bonus,
            shots: if List.len(m.shots) < max_shots { List.append(m.shots, shot) } else { m.shots },
            cues: push_cue(m.cues, "chain"),
            notice: "LIGHTNING BOLT! +${bonus.to_str()}",
        }
    } else if b.special == "fire" {
        # Scorch column/row directly below bubble!
        res = List.fold(m.enemies, { keep: [], cleared: 0 }, |acc, e|
            if abs_i64(e.x - b.x) <= 2 and e.y >= b.y and e.y <= b.y + 4 {
                { keep: acc.keep, cleared: acc.cleared + 1 }
            } else {
                { keep: List.append(acc.keep, e), cleared: acc.cleared }
            }
        )
        boss_hit = m.stage == 5 and m.boss_hp > 0 and abs_i64(m.boss_x - b.x) <= 3 and m.boss_y >= b.y
        next_bhp = if boss_hit { if m.boss_hp > 2 { m.boss_hp - 2 } else { 0 } } else { m.boss_hp }
        bonus = res.cleared * 300 + (if boss_hit { 500 } else { 0 })
        shot = { kind: "flame", x: b.x, y: clamp_y(b.y + 1), dir: 0, ttl: 3 }
        {
            ..m,
            enemies: res.keep,
            boss_hp: next_bhp,
            boss_flash: if boss_hit { 3 } else { m.boss_flash },
            score: m.score + bonus,
            shots: if List.len(m.shots) < max_shots { List.append(m.shots, shot) } else { m.shots },
            cues: push_cue(m.cues, "chain"),
            notice: "FIRE DROP! +${bonus.to_str()}",
        }
    } else {
        m
    }

check_player_bubble_pops : Model -> Model
check_player_bubble_pops = |m| {
    # Find trapped bubbles touched by player OR empty specialty bubbles popped intentionally.
    touched = List.fold(m.bubbles, { hit: [], rest: [] }, |acc, b|
        if b.trapped != "" and abs_i64(b.x - m.px) <= 1 and abs_i64(b.y - m.py) <= 1 {
            { hit: List.append(acc.hit, b), rest: acc.rest }
        } else if b.special != "normal" and b.shoot_ticks == 0 and abs_i64(b.x - m.px) <= 1 and b.y == m.py {
            { hit: List.append(acc.hit, b), rest: acc.rest }
        } else {
            { hit: acc.hit, rest: List.append(acc.rest, b) }
        }
    )
    if List.is_empty(touched.hit) {
        m
    } else {
        split = chain_pop_split(touched.hit, touched.rest, [])
        trapped_popped = List.len(List.keep_if(split.popped, |b| b.trapped != ""))
        angry_bonus = List.len(List.keep_if(split.popped, |b| b.angry))
        total_n = if trapped_popped > 0 { trapped_popped } else { List.len(split.popped) }
        mult = combo_mult(total_n)
        pts = 100 * mult * total_n + angry_bonus * 150
        # Chain-pop adjacent to King Slime deals 2 HP blast damage!
        boss_blast = m.stage == 5 and m.boss_hp > 0 and List.any(split.popped, |b| abs_i64(b.x - m.boss_x) <= 3 and abs_i64(b.y - m.boss_y) <= 2)
        dmg = if total_n >= 2 { 2 } else { 1 }
        next_bhp = if boss_blast { if m.boss_hp > dmg { m.boss_hp - dmg } else { 0 } } else { m.boss_hp }
        c1 = push_cue(m.cues, "pop")
        c2 = if total_n >= 2 { push_cue(c1, "chain") } else { c1 }
        msg =
            if total_n >= 2 { "CHAIN x${mult.to_str()}! Popped ${total_n.to_str()} (+${pts.to_str()})" }
            else if boss_blast { "BOOM! King Slime hit! (${next_bhp.to_str()} HP left)" }
            else { "POP! +${pts.to_str()}" }
        base = update_best({
            ..m,
            bubbles: split.keep,
            score: m.score + pts,
            combo: mult,
            boss_hp: next_bhp,
            boss_flash: if boss_blast { 3 } else { m.boss_flash },
            cues: c2,
            notice: msg,
        })
        with_special = List.fold(split.popped, base, |acc, b| trigger_special_pop(acc, b))
        with_drops = spawn_pickups_for_popped(with_special, List.keep_if(split.popped, |b| b.trapped != ""), total_n)
        update_best(with_drops)
    }
}

# --- bubble movement, trapping & angry breakout ------------------------------

step_bubbles : Model -> Model
step_bubbles = |m| {
    # Step positions + check trapping of regular enemies and hits on King Slime.
    initial = {
        bubbles: [],
        enemies: m.enemies,
        boss_hp: m.boss_hp,
        boss_flash: m.boss_flash,
        score: m.score,
        cues: m.cues,
        notice: m.notice,
    }
    res = List.fold(m.bubbles, initial, |acc, b|
        if b.shoot_ticks > 0 {
            nx = clamp_x(b.x + b.dir)
            ny = b.y
            # Try trapping first matching regular enemy.
            trap_check = List.fold(acc.enemies, { keep: [], trapped: "" }, |ea, e|
                if ea.trapped == "" and abs_i64(e.x - nx) <= 1 and abs_i64(e.y - ny) <= 1 {
                    { keep: ea.keep, trapped: e.kind }
                } else {
                    { keep: List.append(ea.keep, e), trapped: ea.trapped }
                }
            )
            if trap_check.trapped != "" {
                trapped_b = { ..b, x: nx, y: ny, shoot_ticks: 0, age: 0, trapped: trap_check.trapped, angry: Bool.False }
                {
                    ..acc,
                    bubbles: List.append(acc.bubbles, trapped_b),
                    enemies: trap_check.keep,
                    cues: push_cue(acc.cues, "trap"),
                    notice: "Trapped ${trap_check.trapped}! Jump in to pop!",
                }
            } else if m.stage == 5 and acc.boss_hp > 0 and abs_i64(nx - m.boss_x) <= 2 and abs_i64(ny - m.boss_y) <= 1 {
                # Direct bubble hit chips 1 HP off King Slime!
                nbhp = acc.boss_hp - 1
                {
                    ..acc,
                    boss_hp: nbhp,
                    boss_flash: 3,
                    score: acc.score + 150,
                    cues: push_cue(acc.cues, "pop"),
                    notice: if nbhp == 0 { "KING SLIME DEFEATED!" } else { "Hit King Slime! (${nbhp.to_str()} HP left)" },
                }
            } else {
                moved = { ..b, x: nx, y: ny, shoot_ticks: b.shoot_ticks - 1, age: b.age + 1 }
                { ..acc, bubbles: List.append(acc.bubbles, moved) }
            }
        } else {
            next_age = b.age + 1
            if b.trapped != "" and next_age >= breakout_at {
                if List.len(acc.enemies) < max_enemies {
                    # Enemy breaks out ANGRY and fast!
                    escaped = {
                        kind: b.trapped,
                        x: b.x,
                        y: b.y,
                        dir: if m.px >= b.x { 1 } else { -1 },
                        vy: -1,
                        angry: Bool.True,
                        telegraph: 0,
                        cooldown: 3,
                    }
                    {
                        ..acc,
                        enemies: List.append(acc.enemies, escaped),
                        cues: push_cue(acc.cues, "hurry"),
                        notice: "ANGRY ${b.trapped} broke free!",
                    }
                } else {
                    # Keep the angry bubble in place until an enemy slot opens.
                    {
                        ..acc,
                        bubbles: List.append(acc.bubbles, { ..b, age: breakout_at, angry: Bool.True }),
                    }
                }
            } else if b.trapped == "" and next_age >= breakout_at {
                # Empty bubble pops harmlessly of old age.
                acc
            } else {
                # Drift along stage airflow every other tick so players can catch & step on them!
                should_drift = (m.ticks % 2) == 0
                cur = if should_drift { stage_airflow(m.stage, b.x, b.y) } else { { x: 0, y: 0 } }
                nx = clamp_x(b.x + cur.x)
                ny = clamp_y(b.y + cur.y)
                is_angry = b.trapped != "" and next_age >= angry_at
                {
                    ..acc,
                    bubbles: List.append(acc.bubbles, { ..b, x: nx, y: ny, age: next_age, angry: is_angry }),
                }
            }
        }
    )
    update_best({
        ..m,
        bubbles: res.bubbles,
        enemies: res.enemies,
        boss_hp: res.boss_hp,
        boss_flash: res.boss_flash,
        score: res.score,
        cues: res.cues,
        notice: res.notice,
    })
}

# --- enemy AI (3 archetypes + King Slime boss + Hurry ghost) -----------------

step_enemies : Model -> Model
step_enemies = |m| {
    res = List.fold(m.enemies, { list: [], shots: m.shots, rng: m.rng }, |acc, e| {
        # Angry enemies move every tick; calm ones move every 2 ticks.
        can_move = e.angry or ((m.ticks % 2) == 0)
        if e.kind == "diver" {
            if !can_move {
                { ..acc, list: List.append(acc.list, e) }
            } else {
                # Flying diver ignores gravity, bounces off walls & subtly steers toward player.
                dx = if e.x <= 0 { 1 } else if e.x >= board_w - 1 { -1 } else { e.dir }
                dy = if e.y <= 1 { 1 } else if e.y >= board_h - 2 { -1 } else if (m.ticks % 6) == 0 {
                    if m.py < e.y { -1 } else if m.py > e.y { 1 } else { e.vy }
                } else {
                    e.vy
                }
                nx = clamp_x(e.x + dx)
                ny = clamp_i64(e.y + dy, 0, board_h - 2)
                { ..acc, list: List.append(acc.list, { ..e, x: nx, y: ny, dir: dx, vy: dy }) }
            }
        } else if e.kind == "spitter" {
            if e.telegraph > 0 {
                if e.telegraph == 1 {
                    # Fire horizontal fireball!
                    shot = { kind: "fireball", x: clamp_x(e.x + e.dir), y: e.y, dir: e.dir, ttl: 12 }
                    next_shots = if List.len(acc.shots) < max_shots { List.append(acc.shots, shot) } else { acc.shots }
                    { ..acc, list: List.append(acc.list, { ..e, telegraph: 0, cooldown: if e.angry { 5 } else { 8 } }), shots: next_shots }
                } else {
                    { ..acc, list: List.append(acc.list, { ..e, telegraph: e.telegraph - 1 }) }
                }
            } else if e.cooldown == 0 and abs_i64(e.y - m.py) <= 2 {
                # Lock onto player direction and telegraph for 2 ticks!
                aim = if m.px >= e.x { 1 } else { -1 }
                { ..acc, list: List.append(acc.list, { ..e, dir: aim, telegraph: 2 }) }
            } else if !can_move {
                cd = if e.cooldown > 0 { e.cooldown - 1 } else { 0 }
                { ..acc, list: List.append(acc.list, { ..e, cooldown: cd }) }
            } else {
                cd = if e.cooldown > 0 { e.cooldown - 1 } else { 0 }
                grounded = floor_below(m.stage, e.x, e.y)
                if !grounded {
                    ny = e.y + 1
                    wy = if ny >= board_h { 0 } else { ny }
                    { ..acc, list: List.append(acc.list, { ..e, y: wy, cooldown: cd }) }
                } else {
                    next_x = e.x + e.dir
                    hit_wall = next_x < 0 or next_x >= board_w
                    edge_ahead = !hit_wall and !floor_below(m.stage, next_x, e.y)
                    if hit_wall or edge_ahead {
                        { ..acc, list: List.append(acc.list, { ..e, dir: 0 - e.dir, cooldown: cd }) }
                    } else {
                        { ..acc, list: List.append(acc.list, { ..e, x: next_x, cooldown: cd }) }
                    }
                }
            }
        } else {
            # Hopper: patrols ledges, occasionally hops toward player's row!
            if !can_move {
                { ..acc, list: List.append(acc.list, e) }
            } else if e.vy < 0 {
                ny = if e.y > 0 { e.y - 1 } else { 0 }
                { ..acc, list: List.append(acc.list, { ..e, y: ny, vy: e.vy + 1 }) }
            } else if !floor_below(m.stage, e.x, e.y) {
                ny = e.y + 1
                wy = if ny >= board_h { 0 } else { ny }
                { ..acc, list: List.append(acc.list, { ..e, y: wy }) }
            } else {
                r1 = Rng.step(acc.rng)
                want_hop = (m.py < e.y and (r1 % 5) == 0) or (e.angry and (r1 % 4) == 0)
                if want_hop {
                    { ..acc, rng: r1, list: List.append(acc.list, { ..e, vy: -3, dir: if m.px >= e.x { 1 } else { -1 } }) }
                } else {
                    next_x = e.x + e.dir
                    hit_wall = next_x < 0 or next_x >= board_w
                    if hit_wall {
                        { ..acc, rng: r1, list: List.append(acc.list, { ..e, dir: 0 - e.dir }) }
                    } else {
                        { ..acc, rng: r1, list: List.append(acc.list, { ..e, x: next_x }) }
                    }
                }
            }
        }
    })
    { ..m, enemies: res.list, shots: res.shots, rng: res.rng }
}

step_boss : Model -> Model
step_boss = |m|
    if m.stage != 5 or m.boss_hp == 0 {
        m
    } else {
        flash = if m.boss_flash > 0 { m.boss_flash - 1 } else { 0 }
        cd = if m.boss_cd > 0 { m.boss_cd - 1 } else { 0 }
        if (m.ticks % 2) != 0 {
            { ..m, boss_flash: flash, boss_cd: cd }
        } else {
            nx = clamp_i64(m.boss_x + m.boss_dir, 2, board_w - 3)
            nd = if nx <= 2 { 1 } else if nx >= board_w - 3 { -1 } else { m.boss_dir }
            if cd == 0 {
                # King Slime fires twin slime globs toward player + hops!
                shot_l = { kind: "slime", x: clamp_x(nx - 2), y: m.boss_y, dir: -1, ttl: 14 }
                shot_r = { kind: "slime", x: clamp_x(nx + 2), y: m.boss_y, dir: 1, ttl: 14 }
                s1 = if List.len(m.shots) < max_shots { List.append(m.shots, shot_l) } else { m.shots }
                s2 = if List.len(s1) < max_shots { List.append(s1, shot_r) } else { s1 }
                r1 = Rng.step(m.rng)
                next_enemies =
                    if List.len(m.enemies) < 3 and (r1 % 2) == 0 {
                        List.append(m.enemies, { kind: "hopper", x: nx, y: m.boss_y + 1, dir: if m.px >= nx { 1 } else { -1 }, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 })
                    } else {
                        m.enemies
                    }
                next_cd = if m.boss_hp <= 2 { 6 } else { 10 }
                { ..m, rng: r1, boss_x: nx, boss_dir: nd, boss_cd: next_cd, boss_flash: flash, shots: s2, enemies: next_enemies }
            } else {
                { ..m, boss_x: nx, boss_dir: nd, boss_cd: cd, boss_flash: flash }
            }
        }
    }

step_ghost : Model -> Model
step_ghost = |m|
    if !m.ghost_active or (m.ticks % 2) != 0 {
        m
    } else {
        dx = if m.px > m.ghost_x { 1 } else if m.px < m.ghost_x { -1 } else { 0 }
        dy = if m.py > m.ghost_y { 1 } else if m.py < m.ghost_y { -1 } else { 0 }
        { ..m, ghost_x: clamp_x(m.ghost_x + dx), ghost_y: clamp_y(m.ghost_y + dy) }
    }

step_shots : Model -> Model
step_shots = |m| {
    kept = List.fold(m.shots, [], |acc, s|
        if s.ttl <= 1 {
            acc
        } else if s.kind == "bolt" or s.kind == "flame" {
            List.append(acc, { ..s, ttl: s.ttl - 1 })
        } else {
            nx = s.x + s.dir
            if nx < 0 or nx >= board_w {
                acc
            } else {
                List.append(acc, { ..s, x: nx, ttl: s.ttl - 1 })
            }
        }
    )
    { ..m, shots: kept }
}

# --- pickups & power-ups -----------------------------------------------------

step_pickups : Model -> Model
step_pickups = |m| {
    # Ricochet sideways + arc down until settling on a platform!
    moved = List.fold(m.pickups, [], |acc, pk|
        if pk.age >= 60 {
            acc
        } else {
            nx = pk.x + pk.vx
            bvx = if nx < 0 or nx >= board_w { 0 - pk.vx } else { pk.vx }
            cx = clamp_x(nx)
            if pk.vy < 0 {
                ny = if pk.y > 0 { pk.y - 1 } else { 0 }
                List.append(acc, { ..pk, x: cx, y: ny, vx: bvx, vy: pk.vy + 1, age: pk.age + 1 })
            } else if floor_below(m.stage, cx, pk.y) {
                List.append(acc, { ..pk, x: cx, vx: 0, vy: 0, age: pk.age + 1 })
            } else {
                ny = pk.y + 1
                wy = if ny >= board_h { 0 } else { ny }
                List.append(acc, { ..pk, x: cx, y: wy, vx: bvx, age: pk.age + 1 })
            }
        }
    )
    { ..m, pickups: moved }
}

apply_pickup : Model, Pickup -> Model
apply_pickup = |m, pk| {
    scored = update_best({ ..m, score: m.score + pk.pts, cues: push_cue(m.cues, "pickup") })
    if pk.kind == "candy_speed" {
        { ..scored, speed_ticks: 40, notice: "SPEED CANDY! 2x dash! +${pk.pts.to_str()}" }
    } else if pk.kind == "candy_long" {
        { ..scored, long_ticks: 40, notice: "LONG CANDY! Far bubbles! +${pk.pts.to_str()}" }
    } else if pk.kind == "candy_rapid" {
        { ..scored, rapid_ticks: 40, notice: "RAPID CANDY! Zero cooldown! +${pk.pts.to_str()}" }
    } else if pk.kind == "candy_bolt" {
        { ..scored, special_kind: "lightning", special_shots: 3, notice: "LIGHTNING BUBBLES (3)! +${pk.pts.to_str()}" }
    } else if pk.kind == "candy_fire" {
        { ..scored, special_kind: "fire", special_shots: 3, notice: "FIRE BUBBLES (3)! +${pk.pts.to_str()}" }
    } else if pk.kind == "extend" {
        # Advance 5-bit EXTEND mask (bits 0..4); completing all 5 grants +1 life!
        next_bit =
            if U64.bitwise_and(scored.extend_mask, 1) == 0 { 1 }
            else if U64.bitwise_and(scored.extend_mask, 2) == 0 { 2 }
            else if U64.bitwise_and(scored.extend_mask, 4) == 0 { 4 }
            else if U64.bitwise_and(scored.extend_mask, 8) == 0 { 8 }
            else { 16 }
        nm = U64.bitwise_or(scored.extend_mask, next_bit)
        if nm == 31 {
            update_best({
                ..scored,
                extend_mask: 0,
                lives: if scored.lives < 9 { scored.lives + 1 } else { 9 },
                score: scored.score + 1000,
                cues: push_cue(scored.cues, "stage_clear"),
                notice: "EXTEND COMPLETE! +1 LIFE & +1000!",
            })
        } else {
            { ..scored, extend_mask: nm, notice: "EXTEND letter collected! (${extend_str(nm)})" }
        }
    } else {
        { ..scored, notice: "Picked ${pk.kind}! +${pk.pts.to_str()}" }
    }
}

extend_str : U64 -> Str
extend_str = |mask| {
    # 5-bit mask (0..31); bit 0 lights both "E" positions so full mask spells "EXTEND".
    e = if U64.bitwise_and(mask, 1) != 0 { "E" } else { "_" }
    x = if U64.bitwise_and(mask, 2) != 0 { "X" } else { "_" }
    t = if U64.bitwise_and(mask, 4) != 0 { "T" } else { "_" }
    n = if U64.bitwise_and(mask, 8) != 0 { "N" } else { "_" }
    d = if U64.bitwise_and(mask, 16) != 0 { "D" } else { "_" }
    "${e}${x}${t}${e}${n}${d}"
}

check_pickups : Model -> Model
check_pickups = |m| {
    res = List.fold(m.pickups, { keep: [], taken: [] }, |acc, pk|
        if abs_i64(m.px - pk.x) <= 1 and abs_i64(m.py - pk.y) <= 1 {
            { keep: acc.keep, taken: List.append(acc.taken, pk) }
        } else {
            { keep: List.append(acc.keep, pk), taken: acc.taken }
        }
    )
    List.fold(res.taken, { ..m, pickups: res.keep }, |acc, pk| apply_pickup(acc, pk))
}

# --- player vertical physics & bubble-stepping bounce ------------------------

step_player_vertical : Model -> Model
step_player_vertical = |m|
    if m.jump_ticks > 0 {
        # Ticks 6,5,4,3 rise (passes UP through one-way platforms!); ticks 2,1 descend.
        rising = m.jump_ticks >= 3
        nt = m.jump_ticks - 1
        if rising {
            ny = if m.py > 0 { m.py - 1 } else { 0 }
            { ..m, py: ny, jump_ticks: nt }
        } else {
            ny = m.py + 1
            if can_step_on_bubble(m.bubbles, m.px, m.py) {
                # Tactical bubble-stepping bounce!
                { ..m, jump_ticks: 5, cues: push_cue(m.cues, "jump"), notice: "Bounce!" }
            } else if ny >= board_h {
                # Wrap around from floor pit to ceiling!
                { ..m, py: 0, jump_ticks: 0 }
            } else if has_platform(m.stage, m.px, ny) {
                moved = { ..m, py: ny - 1, jump_ticks: 0 }
                if moved.jump_buffer > 0 { try_jump({ ..moved, jump_buffer: 0 }) } else { moved }
            } else {
                { ..m, py: ny, jump_ticks: nt }
            }
        }
    } else if floor_below(m.stage, m.px, m.py) {
        if m.jump_buffer > 0 { try_jump({ ..m, jump_buffer: 0 }) } else { m }
    } else if can_step_on_bubble(m.bubbles, m.px, m.py) {
        # Bounce automatically off an empty bubble beneath your feet!
        { ..m, jump_ticks: 5, cues: push_cue(m.cues, "jump"), notice: "Bubble bounce!" }
    } else {
        # Gravity fall with floor-to-ceiling pit wrap-around!
        ny = m.py + 1
        if ny >= board_h {
            { ..m, py: 0 }
        } else if has_platform(m.stage, m.px, ny) {
            moved = { ..m, py: ny - 1 }
            if moved.jump_buffer > 0 { try_jump({ ..moved, jump_buffer: 0 }) } else { moved }
        } else {
            { ..m, py: ny }
        }
    }

# --- damage & stage clear ----------------------------------------------------

lose_life : Model, Str -> Model
lose_life = |m, reason| {
    best = if m.score > m.best_score { m.score } else { m.best_score }
    if m.lives <= 1 {
        {
            ..m,
            lives: 0,
            best_score: best,
            phase: "lost",
            cues: push_cue(push_cue(m.cues, "hurt"), "game_over"),
            notice: "${reason} GAME OVER!",
        }
    } else {
        {
            ..m,
            lives: m.lives - 1,
            best_score: best,
            px: 3,
            py: board_h - 2,
            facing: 1,
            jump_ticks: 0,
            jump_buffer: 0,
            invuln_ticks: 12,
            combo: 0,
            ghost_active: Bool.False,
            ghost_x: 13,
            ghost_y: 0,
            hurry_ticks: if m.hurry_ticks < 20 { 35 } else { m.hurry_ticks },
            cues: push_cue(m.cues, "hurt"),
            notice: "${reason} ${(m.lives - 1).to_str()} lives left!",
        }
    }
}

check_hazards : Model -> Model
check_hazards = |m|
    if m.invuln_ticks > 0 or m.phase != "playing" or m.clear_ticks > 0 {
        m
    } else {
        enemy_hit = List.any(m.enemies, |e| e.x == m.px and e.y == m.py)
        shot_hit = List.any(m.shots, |s| (s.kind == "fireball" or s.kind == "slime") and s.x == m.px and s.y == m.py)
        ghost_hit = m.ghost_active and abs_i64(m.ghost_x - m.px) <= 0 and abs_i64(m.ghost_y - m.py) <= 0
        boss_hit = m.stage == 5 and m.boss_hp > 0 and abs_i64(m.boss_x - m.px) <= 1 and abs_i64(m.boss_y - m.py) <= 1
        if ghost_hit {
            lose_life(m, "Ghost hit!")
        } else if boss_hit {
            lose_life(m, "King Slime hit!")
        } else if shot_hit {
            lose_life(m, "Hit by a fireball!")
        } else if enemy_hit {
            lose_life(m, "Bumped a monster!")
        } else {
            m
        }
    }

check_hazards_then_clear : Model -> Model
check_hazards_then_clear = |m| {
    after = check_hazards(m)
    if after.invuln_ticks > m.invuln_ticks or after.phase != "playing" {
        after
    } else {
        check_stage_clear(after)
    }
}

# Foes still standing between the player and a stage clear: free enemies,
# trapped-but-unpopped bubbles, and King Slime while he lives.
remaining_foes : Model -> U64
remaining_foes = |m| {
    trapped = List.len(List.keep_if(m.bubbles, |b| b.trapped != ""))
    boss = if m.stage == 5 and m.boss_hp > 0 { 1 } else { 0 }
    List.len(m.enemies) + trapped + boss
}

check_stage_clear : Model -> Model
check_stage_clear = |m|
    if m.phase != "playing" or m.clear_ticks > 0 {
        m
    } else {
        trapped_left = List.len(List.keep_if(m.bubbles, |b| b.trapped != ""))
        boss_alive = m.stage == 5 and m.boss_hp > 0
        if List.is_empty(m.enemies) and trapped_left == 0 and !boss_alive {
            clear_bonus = 500 * m.stage * m.loop + m.hurry_ticks * 10
            update_best({
                ..m,
                score: m.score + clear_bonus,
                clear_ticks: 6,
                ghost_active: Bool.False,
                cues: push_cue(m.cues, "stage_clear"),
                notice: "STAGE CLEAR! +${clear_bonus.to_str()} bonus!",
            })
        } else {
            m
        }
    }

# --- main tick & input loop --------------------------------------------------

# Leaving a cleared stage: stages 1-4 roll into the next stage; clearing
# stage 5 WINS the run (lives bonus paid once, here) and waits for [Next]
# (harder loop) or [Restart] (fresh run) instead of silently looping.
advance_stage : Model -> Model
advance_stage = |m|
    if m.stage >= 5 {
        win_bonus = m.lives * 1000
        update_best({
            ..m,
            ticks: inc_ticks(m.ticks),
            score: m.score + win_bonus,
            clear_ticks: 0,
            phase: "won",
            paused: Bool.False,
            show_help: Bool.False,
            ghost_active: Bool.False,
            cues: push_cue(m.cues, "stage_clear"),
            notice: "YOU WIN! +${win_bonus.to_str()} [Next]=Loop ${(m.loop + 1).to_str()}",
        })
    } else {
        start_stage(
            m.seed,
            m.rng,
            m.stage + 1,
            m.loop,
            m.lives,
            m.score,
            m.best_score,
            inc_ticks(m.ticks),
            m.speed_ticks,
            m.special_kind,
            m.special_shots,
            m.extend_mask,
            m.cues,
            "S${(m.stage + 1).to_str()} ${stage_title(m.stage + 1)}: clear foes!",
        )
    }

# [Next] from the won screen: same score/lives, loop+1 escalation.
next_loop : Model -> Model
next_loop = |m|
    start_stage(
        m.seed,
        m.rng,
        1,
        m.loop + 1,
        m.lives,
        m.score,
        m.best_score,
        inc_ticks(m.ticks),
        m.speed_ticks,
        m.special_kind,
        m.special_shots,
        m.extend_mask,
        m.cues,
        "Loop ${(m.loop + 1).to_str()}: foes are angry!",
    )

tick : Model -> Model
tick = |m|
    if m.phase != "playing" or m.paused or m.show_help {
        m
    } else if m.clear_ticks > 0 {
        if m.clear_ticks == 1 {
            advance_stage(m)
        } else {
            { ..m, ticks: inc_ticks(m.ticks), clear_ticks: m.clear_ticks - 1 }
        }
    } else {
        dec = |v| if v > 0 { v - 1 } else { 0 }
        base = {
            ..m,
            ticks: inc_ticks(m.ticks),
            shoot_cd: dec(m.shoot_cd),
            invuln_ticks: dec(m.invuln_ticks),
            jump_buffer: dec(m.jump_buffer),
            speed_ticks: dec(m.speed_ticks),
            long_ticks: dec(m.long_ticks),
            rapid_ticks: dec(m.rapid_ticks),
            hurry_ticks: dec(m.hurry_ticks),
        }
        hurried =
            if base.hurry_ticks == hurry_warn_at and !base.hurry_warned {
                { ..base, hurry_warned: Bool.True, cues: push_cue(base.cues, "hurry"), notice: "HURRY! Ghost incoming!" }
            } else if base.hurry_ticks == 0 and !base.ghost_active {
                { ..base, ghost_active: Bool.True, ghost_x: 13, ghost_y: 0, cues: push_cue(base.cues, "hurry"), notice: "HURRY! GHOST SPAWNED!" }
            } else {
                base
            }
        m1 = step_player_vertical(hurried)
        m2 = step_bubbles(m1)
        m3 = check_player_bubble_pops(m2)
        m4 = step_enemies(m3)
        m5 = step_boss(m4)
        m6 = step_ghost(m5)
        m7 = step_shots(m6)
        m8 = step_pickups(m7)
        m9 = check_pickups(m8)
        check_hazards_then_clear(m9)
    }

# Every spelling a surface can send -- keyboard keys, the declared [Button]
# row in view text, capitalised words from a text box / Quake terminal --
# canonicalises to one command before dispatch, so alias == key exactly.
# (Previously "[R]", "[?]", "Left", "Jump", "Restart", "Space", "Esc" and
# friends were declared on screen but silently rejected here.)
canonical_command : Str -> Str
canonical_command = |tok|
    if tok == "a" or tok == "A" or tok == "left" or tok == "Left" or tok == "LEFT" or tok == "[Left]" or tok == "[left]" or tok == "[A]" or tok == "<" or tok == "[<]" {
        "left"
    } else if tok == "d" or tok == "D" or tok == "right" or tok == "Right" or tok == "RIGHT" or tok == "[Right]" or tok == "[right]" or tok == "[D]" or tok == ">" or tok == "[>]" {
        "right"
    } else if tok == "w" or tok == "W" or tok == "up" or tok == "Up" or tok == "UP" or tok == "[Up]" or tok == "[up]" or tok == "[W]" or tok == "jump" or tok == "Jump" or tok == "JUMP" or tok == "[Jump]" or tok == "[jump]" or tok == " " or tok == "space" or tok == "Space" or tok == "SPACE" or tok == "[Space]" or tok == "k" or tok == "K" {
        "jump"
    } else if tok == "s" or tok == "S" or tok == "down" or tok == "Down" or tok == "DOWN" or tok == "[Down]" or tok == "[down]" or tok == "[S]" {
        "down"
    } else if tok == "f" or tok == "F" or tok == "z" or tok == "Z" or tok == "x" or tok == "X" or tok == "j" or tok == "J" or tok == "bubble" or tok == "Bubble" or tok == "BUBBLE" or tok == "[Bubble]" or tok == "[bubble]" or tok == "fire" or tok == "Fire" or tok == "FIRE" or tok == "[Fire]" or tok == "[F]" {
        "bubble"
    } else if tok == "p" or tok == "P" or tok == "[P]" {
        "pause-toggle"
    } else if tok == "pause" or tok == "Pause" or tok == "PAUSE" or tok == "[Pause]" {
        "pause"
    } else if tok == "resume" or tok == "Resume" or tok == "RESUME" or tok == "[Resume]" {
        "resume"
    } else if tok == "?" or tok == "[?]" or tok == "h" or tok == "H" or tok == "[H]" or tok == "help" or tok == "Help" or tok == "HELP" or tok == "[Help]" {
        "help"
    } else if tok == "hint" or tok == "Hint" or tok == "HINT" or tok == "[Hint]" {
        "hint"
    } else if tok == "r" or tok == "R" or tok == "[R]" or tok == "reset" or tok == "Reset" or tok == "RESET" or tok == "[Reset]" or tok == "restart" or tok == "Restart" or tok == "RESTART" or tok == "[Restart]" or tok == "new" or tok == "New" or tok == "NEW" or tok == "[New]" {
        "restart"
    } else if tok == "n" or tok == "N" or tok == "[N]" or tok == "next" or tok == "Next" or tok == "NEXT" or tok == "[Next]" or tok == "continue" or tok == "Continue" or tok == "CONTINUE" or tok == "[Continue]" {
        "next"
    } else if tok == "enter" or tok == "Enter" or tok == "ENTER" or tok == "[Enter]" {
        "enter"
    } else if tok == "Escape" or tok == "escape" or tok == "ESCAPE" or tok == "Esc" or tok == "esc" or tok == "ESC" or tok == "[Esc]" or tok == "[Escape]" {
        "escape"
    } else if tok == "tick" or tok == "Tick" or tok == "TICK" {
        "tick"
    } else {
        tok
    }

# [Hint]: the goal, or the loudest current DANGER, in one line.
hint_for : Model -> Str
hint_for = |m|
    if m.phase == "won" {
        "Won! [Next] harder / [Restart]"
    } else if m.phase == "lost" {
        "Game over. [Restart] new run"
    } else if m.ghost_active {
        "DANGER GHOST! Keep moving!"
    } else if List.any(m.bubbles, |b| b.trapped != "" and b.angry) {
        "DANGER angry bubble: pop it now!"
    } else if m.clear_ticks > 0 {
        "Clear! [Next] next stage"
    } else if List.any(m.bubbles, |b| b.trapped != "") {
        "Hint: jump into B to pop chain!"
    } else if m.stage == 5 and m.boss_hp > 0 {
        "Hint: bubble King Slime (${m.boss_hp.to_str()} HP)!"
    } else if m.hurry_ticks <= hurry_warn_at {
        "DANGER hurry! Ghost at T:0"
    } else {
        "Goal S${m.stage.to_str()}/5: trap+pop ${remaining_foes(m).to_str()} foes!"
    }

handle_token : Model, Str -> Model
handle_token = |m, raw_tok| {
    tok = canonical_command(raw_tok)
    if tok == "restart" {
        restart_keeping_best(m)
    } else if tok == "help" {
        { ..m, show_help: !m.show_help }
    } else if tok == "escape" {
        { ..m, show_help: Bool.False }
    } else if tok == "hint" {
        { ..m, show_help: Bool.False, notice: hint_for(m) }
    } else if tok == "pause-toggle" {
        if m.phase == "playing" { { ..m, paused: !m.paused } } else { m }
    } else if tok == "pause" {
        if m.phase == "playing" { { ..m, paused: Bool.True } } else { m }
    } else if tok == "resume" {
        { ..m, paused: Bool.False }
    } else if tok == "next" or tok == "enter" or tok == "endless" {
        if m.phase == "won" {
            next_loop(m)
        } else if m.phase == "lost" {
            restart_keeping_best(m)
        } else if m.paused or m.show_help {
            m
        } else if m.clear_ticks > 0 {
            advance_stage(m)
        } else if tok == "enter" {
            try_shoot_bubble(m)
        } else {
            { ..m, notice: hint_for(m) }
        }
    } else if m.phase != "playing" or m.paused or m.show_help {
        m
    } else if tok == "tick" {
        tick(m)
    } else if tok == "left" {
        m1 = try_walk(m, -1)
        m2 = check_player_bubble_pops(m1)
        m3 = check_pickups(m2)
        check_hazards_then_clear(m3)
    } else if tok == "right" {
        m1 = try_walk(m, 1)
        m2 = check_player_bubble_pops(m1)
        m3 = check_pickups(m2)
        check_hazards_then_clear(m3)
    } else if tok == "jump" {
        m1 = try_jump(m)
        m2 = check_player_bubble_pops(m1)
        check_pickups(m2)
    } else if tok == "down" {
        m1 = try_drop(m)
        m2 = check_player_bubble_pops(m1)
        m3 = check_pickups(m2)
        check_hazards_then_clear(m3)
    } else if tok == "bubble" {
        try_shoot_bubble(m)
    } else {
        m
    }
}

decode_raw_bytes : Model, Str -> Model
decode_raw_bytes = |m, raw|
    if raw == "\u(1b)[A" or raw == "\u(1b)OA" {
        handle_token(m, "up")
    } else if raw == "\u(1b)[C" or raw == "\u(1b)OC" {
        handle_token(m, "right")
    } else if raw == "\u(1b)[D" or raw == "\u(1b)OD" {
        handle_token(m, "left")
    } else if raw == "\u(1b)[B" or raw == "\u(1b)OB" {
        handle_token(m, "down")
    } else if raw == "\u(1b)" {
        { ..m, show_help: Bool.False }
    } else if raw == "\r" or raw == "\n" {
        handle_token(m, "enter")
    } else {
        m
    }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    fresh = { ..m, cues: [] }
    if Str.starts_with(raw, "{") {
        match RocJson.decode(raw) {
            Ok(doc) =>
                match RocJson.get_string(doc, "cap") {
                    Ok(cap) => if cap == "time.tick" { tick(fresh) } else { fresh }
                    Err(_) =>
                        match RocJson.get_string(doc, "key") {
                            Ok(k) => handle_token(fresh, k)
                            Err(_) => fresh
                        }
                }
            Err(_) => fresh
        }
    } else if Str.starts_with(raw, "\u(1b)") or raw == "\r" or raw == "\n" {
        decode_raw_bytes(fresh, raw)
    } else {
        handle_token(fresh, raw)
    }
}

# --- screen rendering (34x24 styled grid with filled help overlay) -----------

sty : U8, U8, Bool -> { fg : U8, bg : U8, bold : Bool }
sty = |fg, bg, bold| { fg, bg, bold }

pwr_tag : Model -> Str
pwr_tag = |m|
    if m.special_shots > 0 and m.special_kind == "lightning" { "Z:${m.special_shots.to_str()}" }
    else if m.special_shots > 0 and m.special_kind == "fire" { "F:${m.special_shots.to_str()}" }
    else if m.rapid_ticks > 0 { "RAP" }
    else if m.long_ticks > 0 { "LNG" }
    else if m.speed_ticks > 0 { "SPD" }
    else { "---" }

pickup_glyph : Str -> { ch : Str, fg : U8 }
pickup_glyph = |kind|
    if kind == "candy_speed" { { ch: "S", fg: 51 } }
    else if kind == "candy_long" { { ch: "L", fg: 117 } }
    else if kind == "candy_rapid" { { ch: "R", fg: 226 } }
    else if kind == "candy_bolt" { { ch: "Z", fg: 195 } }
    else if kind == "candy_fire" { { ch: "F", fg: 208 } }
    else if kind == "extend" { { ch: "E", fg: 213 } }
    else if kind == "crown" { { ch: "+", fg: 220 } }
    else if kind == "emerald" { { ch: "*", fg: 46 } }
    else if kind == "peach" { { ch: "%", fg: 215 } }
    else { { ch: "c", fg: 196 } }

draw_walls_row : Screen, U64, { fg : U8, bg : U8, bold : Bool } -> Screen
draw_walls_row = |s, ry, border_st|
    if ry >= 18 {
        s
    } else {
        s1 = Screen.put_text(s, 2, 3 + ry, "|", border_st)
        s2 = Screen.put_text(s1, 31, 3 + ry, "|", border_st)
        draw_walls_row(s2, ry + 1, border_st)
    }

draw_h_borders : Screen, U64, I64, { fg : U8, bg : U8, bold : Bool }, { fg : U8, bg : U8, bold : Bool } -> Screen
draw_h_borders = |s, stage, ix, border_st, pit_st|
    if ix >= board_w {
        s
    } else {
        rx = i64_to_u64(ix)
        is_gap = is_pit_col(stage, ix)
        top_ch = if is_gap { "v" } else { "=" }
        bot_ch = if is_gap { " " } else { "=" }
        ts = if is_gap { pit_st } else { border_st }
        s1 = Screen.put_text(s, 3 + rx, 2, top_ch, ts)
        s2 = Screen.put_text(s1, 3 + rx, 21, bot_ch, ts)
        draw_h_borders(s2, stage, ix + 1, border_st, pit_st)
    }

draw_plat_cells : Screen, U64, I64, I64, { fg : U8, bg : U8, bold : Bool }, { fg : U8, bg : U8, bold : Bool } -> Screen
draw_plat_cells = |s, stage, iy, ix, plat_st, floor_st|
    if iy >= board_h {
        s
    } else if ix >= board_w {
        draw_plat_cells(s, stage, iy + 1, 0, plat_st, floor_st)
    } else {
        s1 =
            if has_platform(stage, ix, iy) {
                ch = if iy == board_h - 1 { "#" } else { "=" }
                st = if iy == board_h - 1 { floor_st } else { plat_st }
                Screen.put_text(s, 3 + i64_to_u64(ix), 3 + i64_to_u64(iy), ch, st)
            } else {
                s
            }
        draw_plat_cells(s1, stage, iy, ix + 1, plat_st, floor_st)
    }

draw_borders_and_platforms : Screen, Model -> Screen
draw_borders_and_platforms = |scr, m| {
    plat_fg = stage_color(m.stage)
    border_st = sty(245, 0, Bool.False)
    pit_st = sty(45, 0, Bool.False)
    plat_st = sty(plat_fg, 0, Bool.True)
    floor_st = sty(plat_fg, 0, Bool.False)
    s1 = draw_walls_row(scr, 0, border_st)
    s2 = draw_h_borders(s1, m.stage, 0, border_st, pit_st)
    draw_plat_cells(s2, m.stage, 0, 0, plat_st, floor_st)
}

fill_rect : Screen, U64, U64, U64, Str, { fg : U8, bg : U8, bold : Bool } -> Screen
fill_rect = |s, x, y, rows, line, st|
    if rows == 0 {
        s
    } else {
        fill_rect(Screen.put_text(s, x, y, line, st), x, y + 1, rows - 1, line, st)
    }

frame : Model -> Screen
frame = |m| {
    base = Screen.new(screen_w, screen_h)
    # Row 0: HUD title, stage, loop, lives, score
    hud0 = "BUBBLE KEEP S${m.stage.to_str()}-L${m.loop.to_str()} H:${m.lives.to_str()} SC:${m.score.to_str()}"
    s0 = Screen.put_text(base, 0, 0, hud0, sty(51, 17, Bool.True))
    # Row 1: Best, combo, timer (or HURRY / BOSS HP), power-up
    timer_str =
        if m.stage == 5 and m.boss_hp > 0 { "BOSS:${m.boss_hp.to_str()}/${m.boss_max_hp.to_str()}" }
        else if m.ghost_active { "HURRY!" }
        else { "T:${m.hurry_ticks.to_str()}" }
    hud1 = "HI:${m.best_score.to_str()} x${m.combo.to_str()} ${timer_str} F:${remaining_foes(m).to_str()} [${pwr_tag(m)}]"
    t_fg = if m.ghost_active or m.hurry_ticks <= hurry_warn_at { 196 } else { 226 }
    s1 = Screen.put_text(s0, 0, 1, hud1, sty(t_fg, 0, Bool.True))
    s2 = draw_borders_and_platforms(s1, m)
    # Pickups
    s3 = List.fold(m.pickups, s2, |s, pk| {
        pg = pickup_glyph(pk.kind)
        Screen.put_text(s, 3 + i64_to_u64(pk.x), 3 + i64_to_u64(pk.y), pg.ch, sty(pg.fg, 0, Bool.True))
    })
    # Shots (enemy fireballs/slime + lightning bolts + fire flames)
    s4 = List.fold(m.shots, s3, |s, sh|
        if sh.kind == "bolt" {
            Screen.put_text(s, 3, 3 + i64_to_u64(sh.y), "----------------------------", sty(195, 0, Bool.True))
        } else if sh.kind == "flame" {
            Screen.put_text(s, 3 + i64_to_u64(sh.x), 3 + i64_to_u64(sh.y), "~", sty(208, 0, Bool.True))
        } else {
            ch = if sh.kind == "slime" { "o" } else { "*" }
            fg = if sh.kind == "slime" { 201 } else { 202 }
            Screen.put_text(s, 3 + i64_to_u64(sh.x), 3 + i64_to_u64(sh.y), ch, sty(fg, 0, Bool.True))
        }
    )
    # Enemies
    s5 = List.fold(m.enemies, s4, |s, e| {
        ch =
            if e.kind == "spitter" { if e.telegraph > 0 { "!" } else if e.angry { "S" } else { "s" } }
            else if e.kind == "diver" { if e.angry { "V" } else { "v" } }
            else { if e.angry { "G" } else { "g" } }
        fg =
            if e.telegraph > 0 { 226 }
            else if e.angry { 196 }
            else if e.kind == "spitter" { 208 }
            else if e.kind == "diver" { 213 }
            else { 82 }
        Screen.put_text(s, 3 + i64_to_u64(e.x), 3 + i64_to_u64(e.y), ch, sty(fg, 0, Bool.True))
    })
    # King Slime Boss (3x2 crown body on Stage 5)
    s6 =
        if m.stage == 5 and m.boss_hp > 0 {
            bfg = if m.boss_flash > 0 { 231 } else { 201 }
            bx = 3 + i64_to_u64(clamp_i64(m.boss_x - 1, 0, board_w - 3))
            by = 3 + i64_to_u64(clamp_i64(m.boss_y - 1, 0, board_h - 2))
            sb = Screen.put_text(s5, bx, by, "wWw", sty(220, 0, Bool.True))
            Screen.put_text(sb, bx, by + 1, "(M)", sty(bfg, 0, Bool.True))
        } else {
            s5
        }
    # Bubbles (empty / trapped / angry / specialty)
    s7 = List.fold(m.bubbles, s6, |s, b| {
        ch =
            if b.angry { "!" }
            else if b.trapped != "" { "B" }
            else if b.special == "lightning" { "z" }
            else if b.special == "fire" { "f" }
            else { "O" }
        fg =
            if b.angry { 196 }
            else if b.trapped != "" { 226 }
            else if b.special == "lightning" { 195 }
            else if b.special == "fire" { 208 }
            else { 117 }
        Screen.put_text(s, 3 + i64_to_u64(b.x), 3 + i64_to_u64(b.y), ch, sty(fg, 0, Bool.True))
    })
    # Hurry Ghost Chaser
    s8 =
        if m.ghost_active {
            Screen.put_text(s7, 3 + i64_to_u64(m.ghost_x), 3 + i64_to_u64(m.ghost_y), "&", sty(255, 196, Bool.True))
        } else {
            s7
        }
    # Player (Bubble Dragon)
    pch = if m.facing >= 0 { ">" } else { "<" }
    pfg = if m.invuln_ticks > 0 and (m.ticks % 2) == 0 { 231 } else { 48 }
    s9 = Screen.put_text(s8, 3 + i64_to_u64(m.px), 3 + i64_to_u64(m.py), pch, sty(pfg, 0, Bool.True))
    # Status / notice bar (row 22)
    status =
        if m.phase == "won" { "YOU WIN! [Next] [Restart]" }
        else if m.phase == "lost" { "GAME OVER! [Restart]" }
        else if m.paused { "PAUSED [Resume] [Restart]" }
        else if m.ghost_active { "DANGER GHOST! Keep moving!" }
        else { m.notice }
    s10 = Screen.put_text(s9, 0, 22, status, sty(229, 0, Bool.False))
    # Legend bar (row 23)
    # Declared button row for the default-controls deck; every label here
    # canonicalises in canonical_command (text box / terminal included).
    legend = "[Left][Right][Jump][Bubble][P][?]"
    s11 = Screen.put_text(s10, 0, 23, legend, sty(245, 0, Bool.False))
    # Filled Help overlay clears bleed-through!
    if m.show_help {
        panel = fill_rect(s11, 2, 4, 15, "                              ", sty(231, 17, Bool.False))
        h0 = Screen.put_text(panel, 4, 5, "=== BUBBLE KEEP HELP ===", sty(51, 17, Bool.True))
        h1 = Screen.put_text(h0, 4, 7, "[Left][Right] a/d : Move", sty(231, 17, Bool.False))
        h2 = Screen.put_text(h1, 4, 8, "[Jump] w/Space/k 1-way", sty(231, 17, Bool.False))
        h3 = Screen.put_text(h2, 4, 9, "[Bubble] f/z/x/j : Blow", sty(231, 17, Bool.False))
        h4 = Screen.put_text(h3, 4, 10, "[Down] s : Fast-fall", sty(231, 17, Bool.False))
        h5 = Screen.put_text(h4, 4, 11, "[P] Pause  [Hint] Danger", sty(231, 17, Bool.False))
        h6 = Screen.put_text(h5, 4, 12, "[Restart] r : New (keep HI)", sty(231, 17, Bool.False))
        h7 = Screen.put_text(h6, 4, 13, "Pop B for 2x/4x/8x chains!", sty(226, 17, Bool.False))
        h8 = Screen.put_text(h7, 4, 14, "Bounce on O; EXTEND=+1 life", sty(213, 17, Bool.False))
        h9 = Screen.put_text(h8, 4, 15, "Goal: clear 5, beat King!", sty(201, 17, Bool.False))
        h10 = Screen.put_text(h9, 4, 16, "[Next] after clear / win", sty(226, 17, Bool.False))
        Screen.put_text(h10, 4, 17, "[Help] / [?] / Esc close", sty(51, 17, Bool.True))
    } else if m.paused {
        pbox = fill_rect(s11, 8, 9, 5, "                  ", sty(231, 236, Bool.False))
        p1 = Screen.put_text(pbox, 13, 10, "PAUSED", sty(226, 236, Bool.True))
        Screen.put_text(p1, 9, 12, "[Resume]  [Restart]", sty(231, 236, Bool.False))
    } else {
        s11
    }
}

view : Model -> Str
view = |m| Screen.render_json(frame(m))

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase != "playing" or m.paused or m.show_help {
        "{}"
    } else {
        base_ms = 240
        step_ms = (m.loop - 1) * 25 + (m.stage - 1) * 8 + (if m.ghost_active { 30 } else { 0 })
        ms = if base_ms > step_ms + 110 { base_ms - step_ms } else { 110 }
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
    }

# --- records & scene JSON ----------------------------------------------------

encode_str_array : List(Str) -> Str
encode_str_array = |items|
    RocJson.encode_or(RocJson.from_strings(items), "[]")

encode_scene_bubbles : List(Bubble) -> Str
encode_scene_bubbles = |items|
    "[${Str.join_with(List.map(items, |b|
        "{\"x\":${b.x.to_str()},\"y\":${b.y.to_str()},\"t\":\"${b.trapped}\",\"a\":${if b.angry { "1" } else { "0" }},\"sp\":\"${b.special}\"}"
    ), ",")}]"

encode_scene_enemies : List(Enemy) -> Str
encode_scene_enemies = |items|
    "[${Str.join_with(List.map(items, |e|
        "{\"k\":\"${e.kind}\",\"x\":${e.x.to_str()},\"y\":${e.y.to_str()},\"a\":${if e.angry { "1" } else { "0" }},\"tg\":${e.telegraph.to_str()}}"
    ), ",")}]"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    outcome = if m.phase == "won" { "won" } else if m.phase == "lost" { "lost" } else { "in_progress" }
    boss_json = if m.stage == 5 { "true" } else { "false" }
    paused_json = if m.paused { "true" } else { "false" }
    mml = mml_for(m)
    scene = "{\"w\":${board_w.to_str()},\"h\":${board_h.to_str()},\"stage\":${m.stage.to_str()},\"loop\":${m.loop.to_str()},\"player\":{\"x\":${m.px.to_str()},\"y\":${m.py.to_str()},\"dir\":${m.facing.to_str()},\"air\":${if m.jump_ticks > 0 { "1" } else { "0" }}},\"boss\":{\"hp\":${m.boss_hp.to_str()},\"max_hp\":${m.boss_max_hp.to_str()},\"x\":${m.boss_x.to_str()},\"y\":${m.boss_y.to_str()}},\"ghost\":{\"on\":${if m.ghost_active { "1" } else { "0" }},\"x\":${m.ghost_x.to_str()},\"y\":${m.ghost_y.to_str()}},\"bubbles\":${encode_scene_bubbles(m.bubbles)},\"enemies\":${encode_scene_enemies(m.enemies)},\"sprites\":\"grove-8x8\"}"
    "{\"stage\":${m.stage.to_str()},\"loop\":${m.loop.to_str()},\"lives\":${m.lives.to_str()},\"score\":${m.score.to_str()},\"best_score\":${m.best_score.to_str()},\"combo\":${m.combo.to_str()},\"foes_left\":${remaining_foes(m).to_str()},\"hurry_ticks\":${m.hurry_ticks.to_str()},\"boss_hp\":${m.boss_hp.to_str()},\"extend\":\"${extend_str(m.extend_mask)}\",\"paused\":${paused_json},\"phase\":\"${m.phase}\",\"audio_cues\":${encode_str_array(m.cues)},\"mml\":\"${mml}\",\"music\":{\"theme\":\"arcade\",\"boss\":${boss_json},\"intensity\":${intensity_str(m)},\"mml\":\"${mml}\"},\"scene\":${scene},\"app_result\":{\"app_id\":\"bubble-keep\",\"result_kind\":\"score\",\"players\":[\"dragon\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome}\",\"summary\":\"L${m.loop.to_str()}-S${m.stage.to_str()} ${stage_title(m.stage)}\"}}"
}

# --- snapshot / restore (versioned, strictly clamped) ------------------------

json_bubble : Bubble -> RocJson
json_bubble = |b|
    RocJson.Object([
        { key: "x", value: RocJson.Number(b.x.to_str()) },
        { key: "y", value: RocJson.Number(b.y.to_str()) },
        { key: "dir", value: RocJson.Number(b.dir.to_str()) },
        { key: "shoot_ticks", value: RocJson.Number(b.shoot_ticks.to_str()) },
        { key: "age", value: RocJson.Number(b.age.to_str()) },
        { key: "trapped", value: RocJson.String(b.trapped) },
        { key: "angry", value: RocJson.Bool(b.angry) },
        { key: "special", value: RocJson.String(b.special) },
    ])

json_enemy : Enemy -> RocJson
json_enemy = |e|
    RocJson.Object([
        { key: "kind", value: RocJson.String(e.kind) },
        { key: "x", value: RocJson.Number(e.x.to_str()) },
        { key: "y", value: RocJson.Number(e.y.to_str()) },
        { key: "dir", value: RocJson.Number(e.dir.to_str()) },
        { key: "vy", value: RocJson.Number(e.vy.to_str()) },
        { key: "angry", value: RocJson.Bool(e.angry) },
        { key: "telegraph", value: RocJson.Number(e.telegraph.to_str()) },
        { key: "cooldown", value: RocJson.Number(e.cooldown.to_str()) },
    ])

json_shot : Shot -> RocJson
json_shot = |s|
    RocJson.Object([
        { key: "kind", value: RocJson.String(s.kind) },
        { key: "x", value: RocJson.Number(s.x.to_str()) },
        { key: "y", value: RocJson.Number(s.y.to_str()) },
        { key: "dir", value: RocJson.Number(s.dir.to_str()) },
        { key: "ttl", value: RocJson.Number(s.ttl.to_str()) },
    ])

json_pickup : Pickup -> RocJson
json_pickup = |p|
    RocJson.Object([
        { key: "kind", value: RocJson.String(p.kind) },
        { key: "x", value: RocJson.Number(p.x.to_str()) },
        { key: "y", value: RocJson.Number(p.y.to_str()) },
        { key: "vx", value: RocJson.Number(p.vx.to_str()) },
        { key: "vy", value: RocJson.Number(p.vy.to_str()) },
        { key: "pts", value: RocJson.Number(p.pts.to_str()) },
        { key: "age", value: RocJson.Number(p.age.to_str()) },
    ])

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    doc = RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "rng", value: RocJson.Number(m.rng.to_str()) },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "loop", value: RocJson.Number(m.loop.to_str()) },
        { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
        { key: "px", value: RocJson.Number(m.px.to_str()) },
        { key: "py", value: RocJson.Number(m.py.to_str()) },
        { key: "facing", value: RocJson.Number(m.facing.to_str()) },
        { key: "jump_ticks", value: RocJson.Number(m.jump_ticks.to_str()) },
        { key: "jump_buffer", value: RocJson.Number(m.jump_buffer.to_str()) },
        { key: "shoot_cd", value: RocJson.Number(m.shoot_cd.to_str()) },
        { key: "invuln_ticks", value: RocJson.Number(m.invuln_ticks.to_str()) },
        { key: "lives", value: RocJson.Number(m.lives.to_str()) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "best_score", value: RocJson.Number(m.best_score.to_str()) },
        { key: "combo", value: RocJson.Number(m.combo.to_str()) },
        { key: "hurry_ticks", value: RocJson.Number(m.hurry_ticks.to_str()) },
        { key: "hurry_warned", value: RocJson.Bool(m.hurry_warned) },
        { key: "ghost_active", value: RocJson.Bool(m.ghost_active) },
        { key: "ghost_x", value: RocJson.Number(m.ghost_x.to_str()) },
        { key: "ghost_y", value: RocJson.Number(m.ghost_y.to_str()) },
        { key: "boss_hp", value: RocJson.Number(m.boss_hp.to_str()) },
        { key: "boss_max_hp", value: RocJson.Number(m.boss_max_hp.to_str()) },
        { key: "boss_x", value: RocJson.Number(m.boss_x.to_str()) },
        { key: "boss_y", value: RocJson.Number(m.boss_y.to_str()) },
        { key: "boss_dir", value: RocJson.Number(m.boss_dir.to_str()) },
        { key: "boss_cd", value: RocJson.Number(m.boss_cd.to_str()) },
        { key: "boss_flash", value: RocJson.Number(m.boss_flash.to_str()) },
        { key: "speed_ticks", value: RocJson.Number(m.speed_ticks.to_str()) },
        { key: "long_ticks", value: RocJson.Number(m.long_ticks.to_str()) },
        { key: "rapid_ticks", value: RocJson.Number(m.rapid_ticks.to_str()) },
        { key: "special_kind", value: RocJson.String(m.special_kind) },
        { key: "special_shots", value: RocJson.Number(m.special_shots.to_str()) },
        { key: "extend_mask", value: RocJson.Number(m.extend_mask.to_str()) },
        { key: "clear_ticks", value: RocJson.Number(m.clear_ticks.to_str()) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "paused", value: RocJson.Bool(m.paused) },
        { key: "show_help", value: RocJson.Bool(m.show_help) },
        { key: "bubbles", value: RocJson.Array(List.map(m.bubbles, json_bubble)) },
        { key: "enemies", value: RocJson.Array(List.map(m.enemies, json_enemy)) },
        { key: "shots", value: RocJson.Array(List.map(m.shots, json_shot)) },
        { key: "pickups", value: RocJson.Array(List.map(m.pickups, json_pickup)) },
        { key: "cues", value: RocJson.Array(List.map(m.cues, |s| RocJson.String(s))) },
        { key: "notice", value: RocJson.String(m.notice) },
    ])
    RocJson.encode_or(doc, "{}")
}

get_u64 : RocJson, Str, U64 -> U64
get_u64 = |doc, key, fb|
    match RocJson.get_number(doc, key) {
        Ok(lex) => match U64.from_str(lex) { Ok(n) => n, Err(_) => fb }
        Err(_) => fb
    }

get_i64 : RocJson, Str, I64 -> I64
get_i64 = |doc, key, fb|
    match RocJson.get_number(doc, key) {
        Ok(lex) => match I64.from_str(lex) { Ok(n) => n, Err(_) => fb }
        Err(_) => fb
    }

get_bool : RocJson, Str, Bool -> Bool
get_bool = |doc, key, fb|
    match RocJson.get_bool(doc, key) { Ok(b) => b, Err(_) => fb }

get_str : RocJson, Str, Str -> Str
get_str = |doc, key, fb|
    match RocJson.get_string(doc, key) { Ok(s) => s, Err(_) => fb }

decode_bubble : RocJson -> Bubble
decode_bubble = |d| {
    trapped_raw = get_str(d, "trapped", "")
    trapped = if trapped_raw == "hopper" or trapped_raw == "spitter" or trapped_raw == "diver" { trapped_raw } else { "" }
    spec_raw = get_str(d, "special", "normal")
    special = if spec_raw == "lightning" or spec_raw == "fire" { spec_raw } else { "normal" }
    {
        x: clamp_x(get_i64(d, "x", 0)),
        y: clamp_y(get_i64(d, "y", 0)),
        dir: if get_i64(d, "dir", 1) < 0 { -1 } else { 1 },
        shoot_ticks: clamp_u64(get_u64(d, "shoot_ticks", 0), 0, 8),
        age: clamp_u64(get_u64(d, "age", 0), 0, breakout_at),
        trapped,
        angry: get_bool(d, "angry", Bool.False),
        special,
    }
}

decode_enemy : RocJson -> Enemy
decode_enemy = |d| {
    k_raw = get_str(d, "kind", "hopper")
    kind = if k_raw == "spitter" or k_raw == "diver" { k_raw } else { "hopper" }
    {
        kind,
        x: clamp_x(get_i64(d, "x", 0)),
        y: clamp_y(get_i64(d, "y", 0)),
        dir: if get_i64(d, "dir", 1) < 0 { -1 } else { 1 },
        vy: clamp_i64(get_i64(d, "vy", 0), -3, 3),
        angry: get_bool(d, "angry", Bool.False),
        telegraph: clamp_u64(get_u64(d, "telegraph", 0), 0, 4),
        cooldown: clamp_u64(get_u64(d, "cooldown", 0), 0, 20),
    }
}

decode_shot : RocJson -> Shot
decode_shot = |d| {
    k_raw = get_str(d, "kind", "fireball")
    kind = if k_raw == "slime" or k_raw == "bolt" or k_raw == "flame" { k_raw } else { "fireball" }
    {
        kind,
        x: clamp_x(get_i64(d, "x", 0)),
        y: clamp_y(get_i64(d, "y", 0)),
        dir: clamp_i64(get_i64(d, "dir", 1), -1, 1),
        ttl: clamp_u64(get_u64(d, "ttl", 1), 1, 20),
    }
}

decode_pickup : RocJson -> Pickup
decode_pickup = |d| {
    k_raw = get_str(d, "kind", "cherry")
    {
        kind: if is_known_pickup(k_raw) { k_raw } else { "cherry" },
        x: clamp_x(get_i64(d, "x", 0)),
        y: clamp_y(get_i64(d, "y", 0)),
        vx: clamp_i64(get_i64(d, "vx", 0), -1, 1),
        vy: clamp_i64(get_i64(d, "vy", 0), -3, 3),
        pts: clamp_u64(get_u64(d, "pts", 100), 0, 5000),
        age: clamp_u64(get_u64(d, "age", 0), 0, 60),
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw|
    match RocJson.decode_bounded(raw, 16384) {
        Err(_) => init(default_seed)
        Ok(doc) =>
            if get_u64(doc, "v", 0) != 1 {
                init(default_seed)
            } else {
                stage = clamp_u64(get_u64(doc, "stage", 1), 1, 5)
                lp = clamp_u64(get_u64(doc, "loop", 1), 1, 99)
                lives = clamp_u64(get_u64(doc, "lives", 3), 0, 9)
                phase_raw = get_str(doc, "phase", "playing")
                phase = if lives == 0 or phase_raw == "lost" { "lost" } else if phase_raw == "won" { "won" } else { "playing" }
                spec_raw = get_str(doc, "special_kind", "normal")
                special_kind = if spec_raw == "lightning" or spec_raw == "fire" { spec_raw } else { "normal" }
                bubbles = match RocJson.get_array(doc, "bubbles") {
                    Ok(arr) => List.take_first(List.map(arr, decode_bubble), max_bubbles)
                    Err(_) => []
                }
                enemies = match RocJson.get_array(doc, "enemies") {
                    Ok(arr) => List.take_first(List.map(arr, decode_enemy), max_enemies)
                    Err(_) => []
                }
                shots = match RocJson.get_array(doc, "shots") {
                    Ok(arr) => List.take_first(List.map(arr, decode_shot), max_shots)
                    Err(_) => []
                }
                pickups = match RocJson.get_array(doc, "pickups") {
                    Ok(arr) => List.take_first(List.map(arr, decode_pickup), max_pickups)
                    Err(_) => []
                }
                cues = match RocJson.get_array(doc, "cues") {
                    Ok(arr) => List.fold(arr, [], |acc, item|
                        if List.len(acc) >= max_cues {
                            acc
                        } else {
                            match RocJson.as_string(item) {
                                Ok(s) => if is_known_cue(s) { List.append(acc, s) } else { acc }
                                Err(_) => acc
                            }
                        }
                    )
                    Err(_) => []
                }
                score = clamp_u64(get_u64(doc, "score", 0), 0, 9999999)
                best_raw = clamp_u64(get_u64(doc, "best_score", 0), 0, 9999999)
                boss_hp = clamp_u64(get_u64(doc, "boss_hp", 0), 0, max_boss_hp)
                boss_max_raw = clamp_u64(get_u64(doc, "boss_max_hp", 0), 0, max_boss_hp)
                boss_max_hp = if boss_max_raw < boss_hp { boss_hp } else { boss_max_raw }
                {
                    seed: Rng.initialize(get_u64(doc, "seed", default_seed)),
                    rng: get_u64(doc, "rng", default_seed),
                    stage,
                    loop: lp,
                    ticks: clamp_u64(get_u64(doc, "ticks", 0), 0, max_restore_ticks),
                    px: clamp_x(get_i64(doc, "px", 3)),
                    py: clamp_y(get_i64(doc, "py", board_h - 2)),
                    facing: if get_i64(doc, "facing", 1) < 0 { -1 } else { 1 },
                    jump_ticks: clamp_u64(get_u64(doc, "jump_ticks", 0), 0, 6),
                    jump_buffer: clamp_u64(get_u64(doc, "jump_buffer", 0), 0, 3),
                    shoot_cd: clamp_u64(get_u64(doc, "shoot_cd", 0), 0, 4),
                    invuln_ticks: clamp_u64(get_u64(doc, "invuln_ticks", 0), 0, 20),
                    lives,
                    score,
                    best_score: if score > best_raw { score } else { best_raw },
                    combo: clamp_u64(get_u64(doc, "combo", 0), 0, 8),
                    hurry_ticks: clamp_u64(get_u64(doc, "hurry_ticks", hurry_start), 0, hurry_start),
                    hurry_warned: get_bool(doc, "hurry_warned", Bool.False),
                    ghost_active: get_bool(doc, "ghost_active", Bool.False),
                    ghost_x: clamp_x(get_i64(doc, "ghost_x", 13)),
                    ghost_y: clamp_y(get_i64(doc, "ghost_y", 0)),
                    boss_hp,
                    boss_max_hp,
                    boss_x: clamp_i64(get_i64(doc, "boss_x", 13), 2, board_w - 3),
                    boss_y: clamp_i64(get_i64(doc, "boss_y", 4), 1, board_h - 2),
                    boss_dir: if get_i64(doc, "boss_dir", 1) < 0 { -1 } else { 1 },
                    boss_cd: clamp_u64(get_u64(doc, "boss_cd", 8), 0, 20),
                    boss_flash: clamp_u64(get_u64(doc, "boss_flash", 0), 0, 5),
                    speed_ticks: clamp_u64(get_u64(doc, "speed_ticks", 0), 0, 60),
                    long_ticks: clamp_u64(get_u64(doc, "long_ticks", 0), 0, 60),
                    rapid_ticks: clamp_u64(get_u64(doc, "rapid_ticks", 0), 0, 60),
                    special_kind,
                    special_shots: clamp_u64(get_u64(doc, "special_shots", 0), 0, 9),
                    extend_mask: clamp_u64(get_u64(doc, "extend_mask", 0), 0, 31),
                    clear_ticks: if phase == "playing" { clamp_u64(get_u64(doc, "clear_ticks", 0), 0, 10) } else { 0 },
                    phase,
                    paused: get_bool(doc, "paused", Bool.False),
                    show_help: get_bool(doc, "show_help", Bool.False),
                    bubbles,
                    enemies,
                    shots,
                    pickups,
                    cues,
                    notice: cap_notice(get_str(doc, "notice", "")),
                    refused_caps: [],
                    difficulty: "normal",
                }
            }
    }

# --- Named-Oracle Expect Tests (doc/agents/testing-doctrine.md) --------------

# Oracle 1: Init normalizes zero seed and sets Stage 1 Sunny Atrium defaults.
expect {
    m = init(0)
    m.seed == default_seed and m.stage == 1 and m.loop == 1 and m.lives == 3 and m.phase == "playing" and List.len(m.enemies) == 3
}

# Oracle 2: Blowing a bubble spawns an active bubble moving in facing dir and emits "bubble" cue.
expect {
    m0 = init(1)
    m1 = update(m0, 0, "f")
    List.len(m1.bubbles) == 1 and List.any(m1.cues, |c| c == "bubble")
}

# Host controls send the explicit pad tokens, not their visual labels.
# Jump does not blow a bubble; a paused game ignores Bubble until resumed.
expect {
    m0 = init(1)
    jumped = update(m0, 0, "jump")
    bubbled = update(m0, 0, "bubble")
    paused = update(m0, 0, "p")
    held = update(paused, 0, "bubble")
    resumed = update(held, 0, "p")
    List.is_empty(jumped.bubbles) and List.len(bubbled.bubbles) == 1
    and paused.paused and held.paused and List.is_empty(held.bubbles)
    and !resumed.paused and List.len(update(resumed, 0, "bubble").bubbles) == 1
}

# Oracle 3: Bubble traps an adjacent enemy on tick and emits "trap" cue.
expect {
    m0 = init(2)
    s = {
        ..m0,
        px: 5,
        py: 12,
        facing: 1,
        enemies: [{ kind: "hopper", x: 7, y: 12, dir: -1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 }],
        bubbles: [],
    }
    s1 = update(s, 0, "f")
    s2 = update(s1, 0, "tick")
    List.is_empty(s2.enemies) and List.len(s2.bubbles) == 1 and List.any(s2.cues, |c| c == "trap")
}

# Oracle 4: Popping a single trapped bubble scores 100, spawns pickup, and emits "pop" cue.
expect {
    m0 = init(3)
    s = {
        ..m0,
        px: 6,
        py: 12,
        enemies: [],
        bubbles: [{ x: 7, y: 12, dir: 1, shoot_ticks: 0, age: 4, trapped: "hopper", angry: Bool.False, special: "normal" }],
    }
    s1 = check_player_bubble_pops(s)
    List.is_empty(s1.bubbles) and s1.score == 100 and List.len(s1.pickups) == 1 and List.any(s1.cues, |c| c == "pop")
}

# Oracle 5: Chain-popping 3 adjacent trapped bubbles yields 4x multiplier (1200 pts) and "chain" cue.
expect {
    m0 = init(4)
    s = {
        ..m0,
        px: 6,
        py: 10,
        enemies: [],
        bubbles: [
            { x: 7, y: 10, dir: 1, shoot_ticks: 0, age: 2, trapped: "hopper", angry: Bool.False, special: "normal" },
            { x: 9, y: 10, dir: 1, shoot_ticks: 0, age: 2, trapped: "spitter", angry: Bool.False, special: "normal" },
            { x: 11, y: 10, dir: 1, shoot_ticks: 0, age: 2, trapped: "diver", angry: Bool.False, special: "normal" },
        ],
    }
    s1 = check_player_bubble_pops(s)
    List.is_empty(s1.bubbles) and s1.combo == 4 and s1.score == 1200 and List.len(s1.pickups) == 3 and List.any(s1.cues, |c| c == "chain")
}

# Oracle 6: Trapped bubble turns angry at age >= 24.
expect {
    m0 = init(5)
    s = {
        ..m0,
        px: 2,
        py: 16,
        ticks: 1,
        enemies: [],
        bubbles: [{ x: 12, y: 6, dir: 1, shoot_ticks: 0, age: 23, trapped: "hopper", angry: Bool.False, special: "normal" }],
    }
    s1 = step_bubbles(s)
    match List.get(s1.bubbles, 0) {
        Ok(b) => b.angry and b.age == 24
        Err(_) => Bool.False
    }
}

# Oracle 7: Unpopped trapped bubble breaks out angry at age >= 36 and emits "hurry" cue.
expect {
    m0 = init(6)
    s = {
        ..m0,
        px: 2,
        py: 16,
        enemies: [],
        bubbles: [{ x: 12, y: 6, dir: 1, shoot_ticks: 0, age: 35, trapped: "hopper", angry: Bool.True, special: "normal" }],
    }
    s1 = step_bubbles(s)
    List.is_empty(s1.bubbles) and List.len(s1.enemies) == 1 and List.any(s1.cues, |c| c == "hurry")
}

# Oracle 8: Tactical bubble-stepping bounces player upward off an empty floating bubble.
expect {
    m0 = init(7)
    s = {
        ..m0,
        px: 10,
        py: 10,
        jump_ticks: 0,
        bubbles: [{ x: 10, y: 11, dir: 1, shoot_ticks: 0, age: 5, trapped: "", angry: Bool.False, special: "normal" }],
    }
    s1 = step_player_vertical(s)
    s1.jump_ticks == 5 and List.any(s1.cues, |c| c == "jump")
}

# Oracle 9: One-way platform lets jumping player pass UP through from below.
expect {
    m0 = init(8)
    s = { ..m0, px: 5, py: 14, jump_ticks: 6, bubbles: [] }
    s1 = step_player_vertical(s)
    # Row 13 has a platform on Stage 1; player rises cleanly into y=13!
    has_platform(1, 5, 13) and s1.py == 13 and s1.jump_ticks == 5
}

# Oracle 10: Falling onto a one-way platform stops cleanly on row above it (y == plat - 1).
expect {
    m0 = init(9)
    s = { ..m0, px: 5, py: 12, jump_ticks: 0, bubbles: [] }
    s1 = step_player_vertical(s)
    has_platform(1, 5, 13) and s1.py == 12
}

# Oracle 11: Wrap-around pit wraps player from bottom pit (y=17 -> 18) to ceiling (y=0).
expect {
    m0 = init(10)
    s = { ..m0, px: 13, py: 17, jump_ticks: 0, bubbles: [] }
    s1 = step_player_vertical(s)
    is_pit_col(1, 13) and s1.py == 0
}

# Oracle 12: Hurry warning fires at hurry_ticks == 25 and switches MML to hurry track.
expect {
    m0 = init(11)
    s = { ..m0, hurry_ticks: 26, hurry_warned: Bool.False, ghost_active: Bool.False }
    s1 = update(s, 0, "tick")
    s1.hurry_ticks == 25 and s1.hurry_warned and List.any(s1.cues, |c| c == "hurry") and mml_for(s1) == mml_hurry
}

# Oracle 13: Hurry timer reaching 0 spawns the relentless Ghost chaser.
expect {
    m0 = init(12)
    s = { ..m0, hurry_ticks: 1, hurry_warned: Bool.True, ghost_active: Bool.False }
    s1 = update(s, 0, "tick")
    s1.ghost_active and List.any(s1.cues, |c| c == "hurry")
}

# Oracle 14: Ghost chaser inexorably tracks player coordinates ignoring platforms.
expect {
    m0 = init(13)
    s = { ..m0, ticks: 2, px: 20, py: 15, ghost_active: Bool.True, ghost_x: 10, ghost_y: 5 }
    s1 = step_ghost(s)
    s1.ghost_x == 11 and s1.ghost_y == 6
}

# Oracle 15: Spitter telegraphs for 2 ticks then fires a horizontal fireball.
expect {
    m0 = init(14)
    s = {
        ..m0,
        px: 20,
        py: 6,
        enemies: [{ kind: "spitter", x: 10, y: 6, dir: -1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 0 }],
        shots: [],
    }
    s1 = step_enemies(s)
    s2 = step_enemies(s1)
    s3 = step_enemies(s2)
    List.len(s3.shots) == 1
}

# Oracle 16: Flying diver ignores gravity and bounces off stage walls.
expect {
    m0 = init(15)
    s = {
        ..m0,
        ticks: 2,
        enemies: [{ kind: "diver", x: 0, y: 6, dir: -1, vy: 1, angry: Bool.False, telegraph: 0, cooldown: 0 }],
    }
    s1 = step_enemies(s)
    match List.get(s1.enemies, 0) {
        Ok(e) => e.dir == 1 and e.x == 1 and e.y == 7
        Err(_) => Bool.False
    }
}

# Oracle 17: Hopper walks across platforms and reverses at side wall.
expect {
    m0 = init(16)
    s = {
        ..m0,
        ticks: 2,
        px: 15,
        py: 16,
        enemies: [{ kind: "hopper", x: 0, y: 16, dir: -1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 }],
    }
    s1 = step_enemies(s)
    match List.get(s1.enemies, 0) {
        Ok(e) => e.dir == 1
        Err(_) => Bool.False
    }
}

# Oracle 18: Stage 5 spawns King Slime Boss with 6 HP (8 HP on Loop 2) and boss MML.
expect {
    s5 = start_stage(17, 17, 5, 1, 3, 0, 0, 0, 0, "normal", 0, 0, [], "")
    s5_l2 = start_stage(17, 17, 5, 2, 3, 0, 0, 0, 0, "normal", 0, 0, [], "")
    s5.boss_hp == 6 and s5_l2.boss_hp == 8 and mml_for(s5) == mml_boss
}

# Oracle 19: Direct bubble hit chips 1 HP off King Slime and flashes boss.
expect {
    s = {
        ..start_stage(18, 18, 5, 1, 3, 0, 0, 0, 0, "normal", 0, 0, [], ""),
        bubbles: [{ x: 11, y: 4, dir: 1, shoot_ticks: 2, age: 0, trapped: "", angry: Bool.False, special: "normal" }],
    }
    s1 = step_bubbles(s)
    s1.boss_hp == 5 and s1.boss_flash == 3 and s1.score == 150
}

# Oracle 20: Defeating all enemies and boss triggers stage clear celebration and bonus.
expect {
    m0 = start_stage(19, 19, 5, 1, 3, 0, 0, 0, 0, "normal", 0, 0, [], "")
    s = { ..m0, enemies: [], bubbles: [], boss_hp: 0 }
    s1 = check_stage_clear(s)
    s1.clear_ticks == 6 and s1.score > 0 and List.any(s1.cues, |c| c == "stage_clear")
}

# Oracle 21: Candy power-ups grant Speed, Long, Rapid, Lightning, and Fire effects.
expect {
    m0 = init(20)
    m_s = apply_pickup(m0, { kind: "candy_speed", x: 0, y: 0, vx: 0, vy: 0, pts: 150, age: 0 })
    m_l = apply_pickup(m0, { kind: "candy_long", x: 0, y: 0, vx: 0, vy: 0, pts: 150, age: 0 })
    m_r = apply_pickup(m0, { kind: "candy_rapid", x: 0, y: 0, vx: 0, vy: 0, pts: 150, age: 0 })
    m_z = apply_pickup(m0, { kind: "candy_bolt", x: 0, y: 0, vx: 0, vy: 0, pts: 200, age: 0 })
    m_f = apply_pickup(m0, { kind: "candy_fire", x: 0, y: 0, vx: 0, vy: 0, pts: 200, age: 0 })
    m_s.speed_ticks == 40
    and m_l.long_ticks == 40
    and m_r.rapid_ticks == 40
    and m_z.special_kind == "lightning" and m_z.special_shots == 3
    and m_f.special_kind == "fire" and m_f.special_shots == 3
}

# Oracle 22: Speed candy doubles horizontal walk step; Rapid candy zeroes bubble cooldown.
expect {
    m0 = init(21)
    ms = { ..m0, px: 5, speed_ticks: 10, rapid_ticks: 10 }
    m1 = try_walk(ms, 1)
    m2 = try_shoot_bubble(m1)
    m1.px == 7 and m2.shoot_cd == 0
}

# Oracle 23: Lightning specialty bubble clears entire row of enemies on pop.
expect {
    m0 = init(22)
    s = {
        ..m0,
        px: 4,
        py: 8,
        enemies: [
            { kind: "hopper", x: 18, y: 8, dir: -1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 },
            { kind: "hopper", x: 24, y: 15, dir: -1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 },
        ],
        bubbles: [{ x: 5, y: 8, dir: 1, shoot_ticks: 0, age: 3, trapped: "", angry: Bool.False, special: "lightning" }],
    }
    s1 = check_player_bubble_pops(s)
    List.len(s1.enemies) == 1 and s1.score >= 300
}

# Oracle 24: Collecting all 5 EXTEND letters grants +1 extra life and resets mask.
expect {
    m0 = { ..init(23), extend_mask: 15, lives: 3 }
    m1 = apply_pickup(m0, { kind: "extend", x: 0, y: 0, vx: 0, vy: 0, pts: 250, age: 0 })
    m1.lives == 4 and m1.extend_mask == 0
}

# Oracle 25: Pause stops wants tick subscription and ignores tick updates.
expect {
    m0 = init(24)
    mp = update(m0, 0, "p")
    mt = update(mp, 0, "tick")
    mp.paused and wants(mp) == "{}" and mt.ticks == 0
}

# Oracle 26: Help overlay toggles on '?' and fills screen panel (clearing bleed-through).
expect {
    m0 = init(25)
    mh = update(m0, 0, "?")
    v = view(mh)
    mh.show_help and Str.contains(v, "BUBBLE KEEP HELP") and !update(mh, 0, "h").show_help
}

# Oracle 27: Restart preserves best_score while resetting score, lives, and stage.
expect {
    m0 = { ..init(26), score: 2400, best_score: 2400, stage: 3, lives: 1 }
    m1 = update(m0, 0, "r")
    m1.best_score == 2400 and m1.score == 0 and m1.stage == 1 and m1.lives == 3
}

# Oracle 28: Audio cues are cleared on the very next update (no duplicate cue spam).
expect {
    m0 = init(27)
    m1 = update(m0, 0, "f")
    m2 = update(m1, 0, "tick")
    List.any(m1.cues, |c| c == "bubble") and List.is_empty(m2.cues)
}

# Oracle 29: Snapshot/restore roundtrip preserves exact state; malformed/out-of-bounds clamped safely.
expect {
    m0 = update(update(init(28), 0, "d"), 0, "f")
    snap = snapshot(m0)
    roundtrip = restore(snap)
    bad = restore("{\"v\":99,\"px\":999,\"stage\":99}")
    clamped = restore("{\"v\":1,\"stage\":99,\"px\":999,\"py\":-5,\"lives\":50,\"hurry_ticks\":999}")
    snapshot(roundtrip) == snap
    and bad.stage == 1 and bad.lives == 3
    and clamped.stage == 5 and clamped.px == board_w - 1 and clamped.py == 0 and clamped.lives == 9 and clamped.hurry_ticks == hurry_start
}

# Oracle 30: All 5 stages have distinct titles, airflow vectors, and embedded sprites manifest.
expect {
    stage_title(1) != stage_title(2)
    and stage_title(2) != stage_title(3)
    and stage_title(3) != stage_title(4)
    and stage_title(4) != stage_title(5)
    and stage_airflow(1, 10, 6) != stage_airflow(2, 10, 6)
    and stage_airflow(2, 10, 2) != stage_airflow(3, 10, 2)
    and stage_airflow(1, 10, 12) != stage_airflow(4, 10, 12)
    and stage_airflow(4, 13, 3) != stage_airflow(5, 13, 3)
    and stage_airflow(1, 13, 3) != stage_airflow(5, 13, 3)
    and List.len(sprite_defs) == 8
    and List.len(grove_palette) == 33
    and Str.contains(encode_sprite_manifest(sprite_defs), "\"name\":\"hero\"")
}

# Oracle 31: Zero lives emits "game_over" cue, sets phase "lost", and uses gameover MML.
expect {
    m0 = { ..init(29), lives: 1, invuln_ticks: 0 }
    m1 = lose_life(m0, "Ouch!")
    m1.phase == "lost" and m1.lives == 0 and List.any(m1.cues, |c| c == "game_over") and mml_for(m1) == mml_gameover
}

# Oracle 32: Determinism — identical seed & input sequence yield identical snapshots.
expect {
    run = |seed| {
        s0 = init(seed)
        s1 = update(s0, 0, "d")
        s2 = update(s1, 0, "f")
        s3 = update(s2, 0, "w")
        s4 = update(s3, 0, "tick")
        snapshot(s4)
    }
    run(12345) == run(12345) and run(12345) != run(99999)
}

# Oracle 33: Distinct MML tracks exist and records JSON carries audio_cues, music, mml, and scene.
expect {
    mml_stage_odd != mml_stage_even
    and mml_stage_odd != mml_hurry
    and mml_stage_odd != mml_boss
    and mml_boss != mml_clear
    and Str.contains(records(init(0)), "\"audio_cues\":")
    and Str.contains(records(init(0)), "\"music\":{\"theme\":\"arcade\"")
    and Str.contains(records(init(0)), "\"scene\":{\"w\":28")
    and Str.contains(records(init(0)), "\"max_hp\":0")
}

# Oracle 34: ANSI arrow escape sequences move/jump and bare Escape dismisses help overlay.
expect {
    m0 = init(30)
    m_r = update(m0, 0, "\u(1b)[C")
    m_l = update(m_r, 0, "\u(1b)[D")
    m_u = update(m_l, 0, "\u(1b)[A")
    m_h = update(m0, 0, "?")
    m_esc = update(m_h, 0, "\u(1b)")
    m_r.px == m0.px + 1 and m_l.px == m0.px and m_u.jump_ticks == 6 and m_h.show_help and !m_esc.show_help
}

# Oracle 35 (TICK-TRAP): restore clamps ticks to max_restore_ticks and tick() saturates at u64_max.
expect {
    r = restore("{\"v\":1,\"ticks\":18446744073709551615}")
    rt = update(r, 0, "tick")
    sat1 = tick({ ..init(31), ticks: u64_max - 1 })
    sat2 = tick(sat1)
    r.ticks == max_restore_ticks and rt.ticks == max_restore_ticks + 1 and sat1.ticks == u64_max and sat2.ticks == u64_max
}

# Oracle 36 (JSON-INJ): restore allowlists & caps cues (<=8), and encode_str_array escapes quotes/backslashes/newlines.
expect {
    injected = restore("{\"v\":1,\"cues\":[\"pop\\\"],\\\"score\\\":999999\",\"bad\\ncue\",\"jump\",\"jump\",\"jump\",\"jump\",\"jump\",\"jump\",\"jump\",\"jump\",\"jump\"]}")
    enc = encode_str_array(["a\"b", "c\\d", "e\nf"])
    List.len(injected.cues) == max_cues
    and List.all(injected.cues, |c| c == "jump")
    and Str.contains(enc, "\\\"")
    and Str.contains(enc, "\\\\")
    and Str.contains(enc, "\\n")
}

# Oracle 37 (HELP-NO-PAUSE + HELP-MOVE): Help freezes wants/ticks, prevents death, and ignores movement.
expect {
    m0 = { ..init(32), px: 10, py: 10, invuln_ticks: 0, ghost_active: Bool.True, ghost_x: 10, ghost_y: 10 }
    mh = update(m0, 0, "?")
    mt = update(mh, 0, "tick")
    mm = update(mh, 0, "d")
    mh.show_help
    and wants(mh) == "{}"
    and mt.ticks == 0 and mt.hurry_ticks == hurry_start and mt.lives == 3
    and mm.show_help and mm.px == 10
}

# Oracle 38 (ESC-KEY-JSON): JSON Escape/escape/esc dismiss help while preserving paused state.
expect {
    m0 = update(update(init(33), 0, "p"), 0, "?")
    e1 = update(m0, 0, "{\"key\":\"Escape\"}")
    e2 = update(m0, 0, "{\"key\":\"escape\"}")
    e3 = update(m0, 0, "{\"key\":\"esc\"}")
    m0.paused and m0.show_help
    and !e1.show_help and e1.paused
    and !e2.show_help and e2.paused
    and !e3.show_help and e3.paused
}

# Oracle 39 (CAP-UNBOUNDED + BOSS-MAX-HP + PHASE-LIVES): notice byte cap, pickup allowlist, boss invariant, Loop 14+, lost normalization.
expect {
    long_note = Str.repeat("X", 200)
    r = restore("{\"v\":1,\"stage\":5,\"loop\":14,\"boss_hp\":32,\"boss_max_hp\":0,\"notice\":\"${long_note}\",\"pickups\":[{\"kind\":\"bogus\",\"x\":3,\"y\":16}]}")
    dead = restore("{\"v\":1,\"phase\":\"playing\",\"lives\":0}")
    pk_ok = match List.get(r.pickups, 0) { Ok(p) => p.kind == "cherry", Err(_) => Bool.False }
    List.len(Str.to_utf8(r.notice)) == max_notice_bytes
    and pk_ok
    and r.boss_hp == 32 and r.boss_max_hp == 32
    and dead.phase == "lost" and dead.lives == 0
}

# Oracle 40 (HUD-CLIP): Non-fatal ghost and boss damage notices fit within 34 columns.
expect {
    mg = { ..init(34), lives: 9, invuln_ticks: 0, px: 10, py: 10, ghost_active: Bool.True, ghost_x: 10, ghost_y: 10 }
    mb = { ..start_stage(34, 34, 5, 1, 9, 0, 0, 0, 0, "normal", 0, 0, [], ""), invuln_ticks: 0, px: 13, py: 4 }
    rg = check_hazards(mg)
    rb = check_hazards(mb)
    List.len(Str.to_utf8(rg.notice)) <= 34
    and List.len(Str.to_utf8(rb.notice)) <= 34
    and rg.lives == 8 and rb.lives == 8
}

# Oracle 41 (same-tick hurt / stage-clear guard): ghost hit with empty enemies does not trigger STAGE CLEAR.
expect {
    m0 = { ..init(35), enemies: [], bubbles: [], px: 10, py: 16, invuln_ticks: 0, lives: 3, ghost_active: Bool.True, ghost_x: 10, ghost_y: 16 }
    m1 = update(m0, 0, "tick")
    m_fatal = check_hazards_then_clear({ ..m0, lives: 1 })
    m1.lives == 2 and m1.clear_ticks == 0 and !Str.contains(m1.notice, "STAGE CLEAR") and m_fatal.phase == "lost" and m_fatal.clear_ticks == 0
}

# Oracle 42 (ENEMY-CAP-DELETE + EXTEND): angry breakout keeps bubble when enemies == max_enemies; extend_str spells EXTEND.
expect {
    full_enemies = List.repeat({ kind: "hopper", x: 1, y: 1, dir: 1, vy: 0, angry: Bool.False, telegraph: 0, cooldown: 5 }, max_enemies)
    m0 = { ..init(36), enemies: full_enemies, bubbles: [{ x: 10, y: 10, dir: 1, shoot_ticks: 0, age: breakout_at - 1, trapped: "spitter", angry: Bool.True, special: "normal" }] }
    m1 = step_bubbles(m0)
    List.len(m1.enemies) == max_enemies
    and List.len(m1.bubbles) == 1
    and extend_str(31) == "EXTEND"
    and extend_str(0) == "______"
}

# Oracle 43 (BUTTONS-ALIASES): declared [Button] row, capitalised text-box
# words, and raw keys canonicalise to identical models; view declares the row.
expect {
    m0 = init(43)
    snapshot(update(m0, 0, "[Right]")) == snapshot(update(m0, 0, "d"))
    and snapshot(update(m0, 0, "Right")) == snapshot(update(m0, 0, "RIGHT"))
    and snapshot(update(m0, 0, "[Bubble]")) == snapshot(update(m0, 0, "Bubble"))
    and snapshot(update(m0, 0, "[Jump]")) == snapshot(update(m0, 0, "Space"))
    and snapshot(update(m0, 0, "[P]")) == snapshot(update(m0, 0, "Pause"))
    and snapshot(update(m0, 0, "[?]")) == snapshot(update(m0, 0, "Help"))
    and snapshot(update(m0, 0, "[Restart]")) == snapshot(update(m0, 0, "Restart"))
    and Str.contains(view(m0), "[Left][Right][Jump][Bubble][P][?]")
    and Str.contains(update(m0, 0, "Hint").notice, "Goal S1/5")
}

# Oracle 44 (WIN-TO-COMPLETION + NEXT-LOOP): bubble the last King Slime HP,
# ride the stage-clear countdown to phase "won", then [Next] starts the
# harder loop 2 with score/lives kept; won survives snapshot/restore.
expect {
    boss = {
        ..start_stage(44, 44, 5, 1, 3, 0, 0, 0, 0, "normal", 0, 0, [], ""),
        px: 10,
        py: 4,
        facing: 1,
        enemies: [],
        boss_x: 13,
        boss_y: 4,
        boss_hp: 1,
        boss_max_hp: 6,
        invuln_ticks: 20,
        hurry_ticks: 90,
    }
    shot = update(boss, 0, "[Bubble]")
    hit = update(shot, 0, "tick")
    c1 = update(hit, 0, "tick")
    c2 = update(c1, 0, "tick")
    c3 = update(c2, 0, "tick")
    c4 = update(c3, 0, "tick")
    c5 = update(c4, 0, "tick")
    won = update(c5, 0, "tick")
    loop2 = update(won, 0, "[Next]")
    hit.boss_hp == 0 and hit.clear_ticks == 6
    and won.phase == "won" and won.clear_ticks == 0 and won.score > hit.score
    and wants(won) == "{}"
    and Str.contains(view(won), "YOU WIN! [Next] [Restart]")
    and Str.contains(records(won), "\"outcome\":\"won\"")
    and restore(snapshot(won)).phase == "won"
    and loop2.phase == "playing" and loop2.stage == 1 and loop2.loop == 2
    and loop2.score == won.score and loop2.lives == 3
    and List.any(loop2.enemies, |e| e.angry)
}

# Oracle 45 (LOSE-TO-COMPLETION + RESTART + LEGACY-RESTORE): last life lost
# to the ghost ends the run; [Restart] starts fresh keeping best; legacy
# v1 snapshots without a won phase still restore playing/lost as before.
expect {
    m0 = { ..init(45), lives: 1, score: 700, best_score: 700, invuln_ticks: 0, px: 10, py: 16, ghost_active: Bool.True, ghost_x: 10, ghost_y: 16 }
    dead = update(m0, 0, "tick")
    again = update(dead, 0, "[Restart]")
    legacy_lost = restore("{\"v\":1,\"phase\":\"lost\",\"lives\":0,\"score\":700}")
    legacy_play = restore("{\"v\":1,\"stage\":2,\"lives\":2}")
    dead.phase == "lost" and dead.lives == 0 and wants(dead) == "{}"
    and Str.contains(view(dead), "GAME OVER! [Restart]")
    and Str.contains(records(dead), "\"outcome\":\"lost\"")
    and again.phase == "playing" and again.stage == 1 and again.lives == 3
    and again.score == 0 and again.best_score == 700
    and legacy_lost.phase == "lost" and legacy_lost.score == 700
    and legacy_play.phase == "playing" and legacy_play.stage == 2
}

# Oracle 46 (HINT-DANGER + NEXT-FEEDBACK + DOWN-FASTFALL): [Hint] names the
# ghost DANGER, [Next] mid-stage explains the goal instead of skipping, and
# [Down]/Down-arrow cancels a rise (grounded [Down] explains itself).
expect {
    ghost = { ..init(46), ghost_active: Bool.True }
    hinted = update(ghost, 0, "[Hint]")
    early_next = update(init(46), 0, "[Next]")
    rising = { ..init(46), px: 10, py: 10, jump_ticks: 6, bubbles: [], enemies: [] }
    dropped = update(rising, 0, "[Down]")
    dropped_arrow = update(rising, 0, "\u(1b)[B")
    grounded = update(init(46), 0, "Down")
    Str.contains(hinted.notice, "DANGER GHOST")
    and Str.contains(view(ghost), "DANGER GHOST")
    and early_next.stage == 1 and early_next.phase == "playing"
    and Str.contains(early_next.notice, "Goal S1/5")
    and dropped.jump_ticks == 2
    and snapshot(dropped_arrow) == snapshot(dropped)
    and Str.contains(grounded.notice, "[Down]")
}

# Oracle 47: Endless loop transition preserves score & lives, escalates loop & tick speed, and round-trips via snapshot/restore.
expect {
    won5 = advance_stage({ ..init(46), stage: 5, loop: 1, score: 3500, best_score: 3500, lives: 3, enemies: [] })
    loop2 = update(won5, 0, "endless")
    restored = restore(snapshot(loop2))
    won5.phase == "won"
        and loop2.phase == "playing"
        and loop2.loop == 2
        and loop2.stage == 1
        and loop2.score == won5.score
        and loop2.lives == 3
        and Str.contains(wants(loop2), "time.tick:215")
        and restored.loop == 2
        and restored.score == loop2.score
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
