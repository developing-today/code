import lib.RocNum
import lib.RocJson
import lib.Screen
import lib.Key
import lib.Term
import primitives.OptionalCap
import primitives.Cohort

# Star Swarm — a Galaga-inspired formation shooter in pure Roc.
#
# A single pilot defends a 48x22 deep-space sector against escalating waves of
# Drones (escorts, armored 2 HP on waves 5+, 3 HP on waves 10+), Wasps
# (sine/spiral dive-bombers), and
# Flagship Commanders (2-HP leaders that rally escorts and fire Tractor Beams).
# Getting caught in a Tractor Beam with a reserve ship attaches your ship above
# the Flagship; destroying that Flagship rescues it into Dual-Fighter mode
# (twin parallel lasers, 1.5x score multiplier, wider wingman hitbox).
#
# Wave schedule:
#   - Standard formation waves (1, 2, 5, 7, ...): full 3-tier formation.
#   - Challenge bonus stages (every 3rd wave not a boss: 3, 6, 9, ...):
#     12 fast non-lethal bonus flyers; clearing all 12 pays +1000 PERFECT.
#   - Swarm Queen boss waves (every 4th wave: 4, 8, 12, ...):
#     multi-phase boss with spread/fan volleys and Drone reinforcements.
#
# Goal: clear the Wave 8 Swarm Queen for CAMPAIGN CLEAR (+2000 campaign
# bonus), then [Next] continues into endless escalating waves or [Restart]
# starts a new run keeping best score. Losing the last ship is game over.
#
# Controls (keys, typed words, and the on-screen button row all drive the
# same commands; word commands are case-insensitive and may be bracketed,
# e.g. "Next", "next", and "[Next]" are identical):
#   Left / Right / A / D   Move ship (2 cols per step, clamped in bounds)
#   Space / Up / W / J / Z / F / Shoot
#                          Fire laser (twin lasers in Dual-Fighter mode)
#   X / K / S / Down / EMP Overdrive EMP (clears bullets, damages swoopers)
# Typed words are normalised (case, surrounding spaces/brackets, and one
# trailing ! or . are ignored: " Left ", "[left]", and "fire!" all work),
# and unknown words/phrases never misfire as per-char keys. Imminent
# threats override the status line with a named DANGER warning (tractor
# beam charging/active, incoming fire, diver inbound, last ship).
#   P / Pause              Toggle pause (freezes ticks and clock subscription)
#   H / ? / Help           Toggle full legend and controls overlay
#   I / Hint               Priced tactical hint: cap 3/run, +25 assist
#                          debt each (cap 150, grade-capping, survives
#                          reset/quit/restore, paid down 25/wave clear)
#   C / Challenge          Jump to the next challenge/boss stage (from a
#                          fresh start, a cleared wave, or game over;
#                          fresh/game-over skips cost +25 debt; mid-wave
#                          it only reports where that stage is)
#   Q / Quit               Forfeit the run (+25 debt if it had progress)
#   R / Enter / N / Next   Advance cleared wave or restart keeping best score
#   Restart / Resume       New run keeping best score / leave pause or help
# Mid-run restart/quit with progress costs +25 debt and keeps the hint
# count, so neither farms fresh hints; restart after a real loss is a
# mercy start (extra EMP, pressure eased, grade capped at A). Clearing
# a wave raises pressure (faster/more divers, boss volleys); losing a
# ship eases it. Grade S-F grades net score (score - debt) and wave.
# State-aware verbatim button row (second-to-last frame row), e.g.:
#   Buttons: [Left] [Fire] [Right] [EMP] [Help]   (challenge/no-EMP:
#   [Pause] replaces [EMP]; hint button only while hints remain)
#   won:    Buttons: [Next] [Challenge] [Restart] [Help]
#   lost:   Buttons: [Restart] [Challenge] [Help]
#   paused: Buttons: [Resume] [Hint] [Restart] [Help]
#   help:   Buttons: [Help] [Hint] [Resume] [Restart] (won/lost swap
#           in [Next]/[Challenge]; every offered button is valid now.
#           Dead/junk commands get an ERROR banner, zero gameplay change)

Enemy : {
    id : U64,
    kind : U64,
    hp : U64,
    home_x : U64,
    home_y : U64,
    x : U64,
    y : U64,
    state : U64,
    phase_tick : U64,
    has_captured : Bool,
    dive_dir : U64,
}

Bullet : {
    x : U64,
    y : U64,
    vx : U64,
    from_enemy : Bool,
}

Pickup : {
    x : U64,
    y : U64,
    kind : U64,
}

Spark : {
    x : U64,
    y : U64,
    ttl : U64,
    color : U8,
}

SpriteDef : {
    name : Str,
    slot : Str,
    width : U64,
    height : U64,
    frame_ms : U64,
    pixels : List(U8),
}

Model : {
    phase : Str,
    stage_kind : Str,
    paused : Bool,
    show_help : Bool,
    score : U64,
    best_score : U64,
    lives : U64,
    wave : U64,
    seed : U64,
    ticks : U64,
    rng : U64,
    player_x : U64,
    dual_fighter : Bool,
    captured_active : Bool,
    invuln_ticks : U64,
    shield_ticks : U64,
    rapid_ticks : U64,
    emp_charges : U64,
    emp_flash : U64,
    combo : U64,
    combo_timer : U64,
    kills : U64,
    wave_kills : U64,
    wave_total : U64,
    boss_phase : U64,
    boss_max_hp : U64,
    form_ox : U64,
    form_dir : U64,
    banner : Str,
    banner_ticks : U64,
    assist_debt : U64,
    hints_used : U64,
    pressure : U64,
    runs : U64,
    mercy : Bool,
    enemies : List(Enemy),
    bullets : List(Bullet),
    pickups : List(Pickup),
    sparks : List(Spark),
    cues : List(Str),
    difficulty : Str,
    refused_caps : List(Str),
}

Game := {}.{
    State : Model
    EnemyInfo : Enemy
    BulletInfo : Bullet
    PickupInfo : Pickup
    Sprite : SpriteDef

    sprites : List(SpriteDef)
    sprites = sprite_atlas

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

# --- arena constants ---------------------------------------------------------

field_width : U64
field_width = 48

field_rows : U64
field_rows = 22

player_row : U64
player_row = 20

beam_row : U64
beam_row = 12

beam_duration : U64
beam_duration = 16

frame_height : U64
frame_height = 25

default_rng_seed : U64
default_rng_seed = 11400714819323198485

combo_window : U64
combo_window = 14

max_combo : U64
max_combo = 8

max_emp : U64
max_emp = 3

max_lives : U64
max_lives = 5

max_player_bullets : U64
max_player_bullets = 8

max_enemy_bullets : U64
max_enemy_bullets = 14

max_pickups : U64
max_pickups = 4

max_sparks : U64
max_sparks = 16

max_wave : U64
max_wave = 9999

max_counter : U64
max_counter = 999999999

max_enemy_hp : U64
max_enemy_hp = 1000

max_boss_hp : U64
max_boss_hp = 10000

max_wave_total : U64
max_wave_total = 200

max_enemies_cap : U64
max_enemies_cap = 48

max_bullets_cap : U64
max_bullets_cap = 32

max_pickups_cap : U64
max_pickups_cap = 8

max_cues_cap : U64
max_cues_cap = 8

max_banner_bytes : U64
max_banner_bytes = 96

max_assist_debt : U64
max_assist_debt = 150

hint_cost : U64
hint_cost = 25

max_hints_per_run : U64
max_hints_per_run = 3

forfeit_cost : U64
forfeit_cost = 25

# Enemy kinds
kind_drone : U64
kind_drone = 0

kind_wasp : U64
kind_wasp = 1

kind_flagship : U64
kind_flagship = 2

kind_queen : U64
kind_queen = 3

# Enemy states
st_formation : U64
st_formation = 0

st_dive : U64
st_dive = 1

st_beam : U64
st_beam = 2

st_return : U64
st_return = 3

st_challenge : U64
st_challenge = 4

# Pickup kinds
pickup_rapid : U64
pickup_rapid = 0

pickup_shield : U64
pickup_shield = 1

pickup_emp : U64
pickup_emp = 2

# Bullet vx encodings (offset by 1: 0 = -1 left, 1 = 0 straight, 2 = +1 right)
vx_left : U64
vx_left = 0

vx_straight : U64
vx_straight = 1

vx_right : U64
vx_right = 2

# --- indexed sprite atlas (id-sprites 0..32 palette convention) --------------

sprite_atlas : List(SpriteDef)
sprite_atlas = [
    {
        name: "star-swarm/player",
        slot: "hero",
        width: 8,
        height: 8,
        frame_ms: 160,
        pixels: [
            0, 0, 0, 11, 11, 0, 0, 0,
            0, 0, 0, 12, 12, 0, 0, 0,
            0, 0, 11, 12, 12, 11, 0, 0,
            0, 9, 12, 15, 15, 12, 9, 0,
            11, 12, 12, 15, 15, 12, 12, 11,
            11, 0, 9, 12, 12, 9, 0, 11,
            12, 0, 0, 14, 14, 0, 0, 12,
            0, 0, 0, 13, 13, 0, 0, 0,
        ],
    },
    {
        name: "star-swarm/dual-player",
        slot: "hero",
        width: 12,
        height: 8,
        frame_ms: 140,
        pixels: [
            0, 0, 11, 0, 0, 14, 14, 0, 0, 11, 0, 0,
            0, 11, 12, 11, 0, 14, 14, 0, 11, 12, 11, 0,
            0, 9, 15, 9, 12, 15, 15, 12, 9, 15, 9, 0,
            11, 12, 15, 12, 12, 15, 15, 12, 12, 15, 12, 11,
            11, 12, 12, 12, 9, 12, 12, 9, 12, 12, 12, 11,
            11, 0, 9, 0, 11, 12, 12, 11, 0, 9, 0, 11,
            12, 0, 14, 0, 0, 0, 0, 0, 0, 14, 0, 12,
            0, 0, 13, 0, 0, 0, 0, 0, 0, 13, 0, 0,
        ],
    },
    {
        name: "star-swarm/drone",
        slot: "enemy",
        width: 8,
        height: 8,
        frame_ms: 220,
        pixels: [
            0, 0, 12, 0, 0, 12, 0, 0,
            0, 12, 11, 12, 12, 11, 12, 0,
            12, 11, 15, 11, 11, 15, 11, 12,
            12, 11, 11, 11, 11, 11, 11, 12,
            0, 12, 11, 0, 0, 11, 12, 0,
            0, 12, 0, 12, 12, 0, 12, 0,
            12, 0, 0, 0, 0, 0, 0, 12,
            0, 0, 0, 0, 0, 0, 0, 0,
        ],
    },
    {
        name: "star-swarm/wasp",
        slot: "enemy",
        width: 8,
        height: 8,
        frame_ms: 180,
        pixels: [
            14, 0, 0, 15, 15, 0, 0, 14,
            0, 14, 15, 13, 13, 15, 14, 0,
            0, 15, 13, 14, 14, 13, 15, 0,
            15, 13, 14, 15, 15, 14, 13, 15,
            14, 0, 13, 14, 14, 13, 0, 14,
            0, 14, 0, 13, 13, 0, 14, 0,
            0, 0, 14, 0, 0, 14, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
        ],
    },
    {
        name: "star-swarm/flagship",
        slot: "enemy",
        width: 8,
        height: 8,
        frame_ms: 200,
        pixels: [
            0, 10, 0, 14, 14, 0, 10, 0,
            10, 10, 14, 15, 15, 14, 10, 10,
            10, 14, 10, 14, 14, 10, 14, 10,
            0, 10, 10, 13, 13, 10, 10, 0,
            10, 11, 10, 14, 14, 10, 11, 10,
            11, 0, 10, 10, 10, 10, 0, 11,
            0, 11, 0, 14, 14, 0, 11, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
        ],
    },
    {
        name: "star-swarm/queen",
        slot: "boss",
        width: 12,
        height: 8,
        frame_ms: 160,
        pixels: [
            0, 9, 0, 14, 0, 15, 15, 0, 14, 0, 9, 0,
            9, 13, 9, 14, 13, 15, 15, 13, 14, 9, 13, 9,
            13, 13, 14, 13, 15, 14, 14, 15, 13, 14, 13, 13,
            9, 14, 13, 13, 13, 13, 13, 13, 13, 13, 14, 9,
            0, 9, 13, 15, 13, 14, 14, 13, 15, 13, 9, 0,
            0, 0, 9, 13, 0, 13, 13, 0, 13, 9, 0, 0,
            0, 9, 0, 0, 14, 0, 0, 14, 0, 0, 9, 0,
            9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9,
        ],
    },
    {
        name: "star-swarm/beam",
        slot: "fx",
        width: 8,
        height: 4,
        frame_ms: 100,
        pixels: [
            0, 0, 11, 12, 12, 11, 0, 0,
            0, 11, 0, 15, 15, 0, 11, 0,
            11, 0, 12, 0, 0, 12, 0, 11,
            12, 11, 12, 15, 15, 12, 11, 12,
        ],
    },
    {
        name: "star-swarm/powerup",
        slot: "pickup",
        width: 6,
        height: 6,
        frame_ms: 150,
        pixels: [
            0, 14, 14, 14, 14, 0,
            14, 15, 11, 11, 15, 14,
            14, 11, 15, 15, 11, 14,
            14, 11, 15, 15, 11, 14,
            14, 15, 11, 11, 15, 14,
            0, 14, 14, 14, 14, 0,
        ],
    },
]

# --- stage classification & wave builders ------------------------------------

stage_kind_for_wave : U64 -> Str
stage_kind_for_wave = |wave|
    if wave > 0 and wave % 4 == 0 {
        "boss"
    } else if wave > 0 and wave % 3 == 0 {
        "challenge"
    } else {
        "formation"
    }

make_enemy : U64, U64, U64, U64, U64, U64, U64 -> Enemy
make_enemy = |id, kind, hp, x, y, state, dive_dir| {
    id: id,
    kind: kind,
    hp: hp,
    home_x: x,
    home_y: y,
    x: x,
    y: y,
    state: state,
    phase_tick: 0,
    has_captured: Bool.False,
    dive_dir: dive_dir,
}

build_formation_wave : U64 -> List(Enemy)
build_formation_wave = |wave| {
    drone_hp = if wave >= 10 { 3 } else if wave >= 5 { 2 } else { 1 }
    flagships = [
        make_enemy(1, kind_flagship, 2, 18, 2, st_formation, 0),
        make_enemy(2, kind_flagship, 2, 30, 2, st_formation, 1),
    ]
    wasps = List.map_with_index([9, 15, 21, 27, 33, 39], |hx, idx| {
        make_enemy(10 + idx, kind_wasp, 1, hx, 4, st_formation, idx % 2)
    })
    drones_row1 = List.map_with_index([12, 18, 24, 30, 36], |hx, idx| {
        make_enemy(20 + idx, kind_drone, drone_hp, hx, 6, st_formation, idx % 2)
    })
    drones_row2 = List.map_with_index([12, 18, 24, 30, 36], |hx, idx| {
        make_enemy(30 + idx, kind_drone, 1, hx, 8, st_formation, (idx + 1) % 2)
    })
    List.concat(List.concat(flagships, wasps), List.concat(drones_row1, drones_row2))
}

build_challenge_wave : U64 -> List(Enemy)
build_challenge_wave = |_wave|
    List.map_with_index([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], |_, idx| {
        from_left = idx < 6
        lane = idx % 6
        start_x = if from_left { lane * 3 } else { field_width - 1 - lane * 3 }
        start_y = 2 + (lane % 3) * 2
        ekind = if lane % 2 == 0 { kind_wasp } else { kind_drone }
        make_enemy(100 + idx, ekind, 1, start_x, start_y, st_challenge, if from_left { 1 } else { 0 })
    })

boss_hp_for_wave : U64 -> U64
boss_hp_for_wave = |wave| if 10 + wave * 2 > max_boss_hp { max_boss_hp } else { 10 + wave * 2 }

build_boss_wave : U64 -> List(Enemy)
build_boss_wave = |wave| {
    qhp = boss_hp_for_wave(wave)
    queen = make_enemy(200, kind_queen, qhp, 22, 3, st_formation, 1)
    escorts = [
        make_enemy(201, kind_drone, 1, 12, 6, st_formation, 0),
        make_enemy(202, kind_drone, 1, 18, 6, st_formation, 1),
        make_enemy(203, kind_drone, 1, 28, 6, st_formation, 0),
        make_enemy(204, kind_drone, 1, 34, 6, st_formation, 1),
    ]
    List.concat([queen], escorts)
}

build_wave_enemies : U64 -> List(Enemy)
build_wave_enemies = |wave| {
    kind = stage_kind_for_wave(wave)
    if kind == "boss" {
        build_boss_wave(wave)
    } else if kind == "challenge" {
        build_challenge_wave(wave)
    } else {
        build_formation_wave(wave)
    }
}

# --- lifecycle ---------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { default_rng_seed } else { seed }
    enemies = build_formation_wave(1)
    {
        phase: "playing",
        stage_kind: "formation",
        paused: Bool.False,
        show_help: Bool.False,
        score: 0,
        best_score: 0,
        lives: 3,
        wave: 1,
        seed: seed,
        ticks: 0,
        rng: rng,
        player_x: 24,
        dual_fighter: Bool.False,
        captured_active: Bool.False,
        invuln_ticks: 0,
        shield_ticks: 0,
        rapid_ticks: 0,
        emp_charges: 1,
        emp_flash: 0,
        combo: 0,
        combo_timer: 0,
        kills: 0,
        wave_kills: 0,
        wave_total: List.len(enemies),
        boss_phase: 0,
        boss_max_hp: 0,
        form_ox: 2,
        form_dir: 1,
        banner: "WAVE 1 - SWARM INCOMING",
        banner_ticks: 18,
        assist_debt: 0,
        hints_used: 0,
        pressure: 1,
        runs: 0,
        mercy: Bool.False,
        enemies: enemies,
        bullets: [],
        pickups: [],
        sparks: [],
        cues: [],
        difficulty: "normal",
        refused_caps: [],
    }
}

start_wave : Model, U64, List(Str) -> Model
start_wave = |model, wave, start_cues| {
    kind = stage_kind_for_wave(wave)
    enemies = build_wave_enemies(wave)
    banner = if kind == "boss" {
        "BOSS: SWARM QUEEN (WAVE ${wave.to_str()})"
    } else if kind == "challenge" {
        "CHALLENGE STAGE - BONUS FLY-BY!"
    } else {
        "WAVE ${wave.to_str()} - FORMATION"
    }
    # EMP restock is earned by kills on the previous wave: idling a
    # challenge stage or skipping straight to one grants nothing.
    next_emp = if wave > 1 and model.wave_kills > 0 and model.emp_charges < max_emp { model.emp_charges + 1 } else { model.emp_charges }
    boss_cues = if kind == "boss" { add_cue(start_cues, "boss") } else { start_cues }
    {
        ..model,
        phase: "playing",
        stage_kind: kind,
        paused: Bool.False,
        show_help: Bool.False,
        wave: wave,
        player_x: clamp(model.player_x, player_min_x(model.dual_fighter), player_max_x(model.dual_fighter)),
        captured_active: Bool.False,
        invuln_ticks: 10,
        emp_charges: next_emp,
        emp_flash: 0,
        wave_kills: 0,
        wave_total: List.len(enemies),
        boss_phase: if kind == "boss" { 1 } else { 0 },
        boss_max_hp: if kind == "boss" { boss_hp_for_wave(wave) } else { 0 },
        form_ox: 2,
        form_dir: 1,
        banner: banner,
        banner_ticks: 24,
        enemies: enemies,
        bullets: [],
        pickups: [],
        sparks: [],
        cues: boss_cues,
    }
}

## Net score grades the run: assist debt is subtracted (floored at 0).
net_score : Model -> U64
net_score = |model|
    if model.score > model.assist_debt { model.score - model.assist_debt } else { 0 }

## Grade S(5)-F(0) from net score + wave progress. Any debt caps the
## grade at B, 75+ debt at C, and a mercy (post-loss eased) run at A.
grade_rank : Model -> U64
grade_rank = |model| {
    net = net_score(model)
    base = if (model.wave > 8 or (model.wave == 8 and model.phase == "won")) and net >= 5000 {
        5
    } else if model.wave >= 8 or net >= 4000 {
        4
    } else if model.wave >= 5 or net >= 2000 {
        3
    } else if model.wave >= 3 or net >= 800 {
        2
    } else if model.wave >= 2 or net >= 200 {
        1
    } else {
        0
    }
    mercy_capped = if model.mercy and base > 4 { 4 } else { base }
    if model.assist_debt >= 75 and mercy_capped > 2 {
        2
    } else if model.assist_debt > 0 and mercy_capped > 3 {
        3
    } else {
        mercy_capped
    }
}

grade_letter : Model -> Str
grade_letter = |model|
    if grade_rank(model) == 5 {
        "S"
    } else if grade_rank(model) == 4 {
        "A"
    } else if grade_rank(model) == 3 {
        "B"
    } else if grade_rank(model) == 2 {
        "C"
    } else if grade_rank(model) == 1 {
        "D"
    } else {
        "F"
    }

## Junk/dead command feedback: ERROR banner + cue only, every gameplay
## field (including help/pause state) is preserved exactly.
error_banner : Model, Str -> Model
error_banner = |model, msg|
    { ..model, banner: msg, banner_ticks: 18, cues: add_cue(model.cues, "hit") }

add_debt : U64, U64 -> U64
add_debt = |debt, amount|
    if debt + amount > max_assist_debt { max_assist_debt } else { debt + amount }

paydown_debt : Model -> Model
paydown_debt = |model|
    { ..model, assist_debt: if model.assist_debt > hint_cost { model.assist_debt - hint_cost } else { 0 } }

run_progress : Model -> Bool
run_progress = |model| model.score > 0 or model.kills > 0 or model.wave > 1

inc_cap : U64 -> U64
inc_cap = |value| if value >= max_counter { max_counter } else { value + 1 }

## Restart keeps best (net) score and assist debt. A mid-run restart
## with progress is a forfeit (+25 debt, hint count kept, no mercy
## ease), so reset cannot farm hints or an easier run. Restart after
## a genuine loss is a mercy start: extra EMP, pressure 0, grade cap
## A, hint count refreshed. Each restart shifts the RNG by run count,
## so replays are not identical; run 0 keeps the legacy sequence.
restart_game : Model -> Model
restart_game = |model| {
    fresh = init(model.seed)
    runs = inc_cap(model.runs)
    varied_rng = xorshift(U64.bitwise_xor(fresh.rng, runs * 2654435761 + 97))
    mid_forfeit = (model.phase == "playing" or model.phase == "paused") and run_progress(model)
    mercy = model.phase == "lost" and (run_progress(model) or model.ticks >= 60)
    {
        ..fresh,
        best_score: RocNum.max_u64(model.best_score, net_score(model)),
        rng: varied_rng,
        assist_debt: add_debt(model.assist_debt, if mid_forfeit { forfeit_cost } else { 0 }),
        hints_used: if model.phase == "won" or model.phase == "lost" { 0 } else { model.hints_used },
        pressure: if mercy { 0 } else { 1 },
        runs: runs,
        mercy: mercy,
        emp_charges: if mercy { 2 } else { 1 },
        banner: if mercy {
            "MERCY START - EXTRA EMP, EASED"
        } else if mid_forfeit {
            "FORFEIT +25 DEBT - NEW RUN"
        } else {
            fresh.banner
        },
    }
}

## [Quit]: forfeit the run now. Counts as a loss (restart then gets
## the mercy start if the run had progress); +25 debt with progress.
quit_game : Model -> Model
quit_game = |model|
    if model.phase == "playing" or model.phase == "paused" {
        quit_state = {
            ..model,
            phase: "lost",
            paused: Bool.False,
            show_help: Bool.False,
            assist_debt: add_debt(model.assist_debt, if run_progress(model) { forfeit_cost } else { 0 }),
            cues: add_cue(model.cues, "hurt"),
        }
        {
            ..quit_state,
            banner: "QUIT FORFEIT GRADE:${grade_letter(quit_state)} - [Restart]",
            banner_ticks: 999,
        }
    } else {
        error_banner(model, "ERROR: NOTHING TO QUIT")
    }

# --- update & input handling -------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, banner: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d, banner: "Difficulty: ${d}" }
                Err(_) => m_cap
            }
        } else {
            next = { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
            if next.score > m_cap.score and m_cap.difficulty != "normal" {
                delta = next.score - m_cap.score
                { ..next, score: m_cap.score + Cohort.difficulty_score_bonus(delta, m_cap.difficulty) }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    cleared = { ..model, cues: [] }
    match RocJson.decode(ev) {
        Ok(event) =>
            match RocJson.get(event, "cap") {
                Ok(cap_value) =>
                    match RocJson.as_string(cap_value) {
                        Ok(name) => if name == "time.tick" { tick(cleared) } else { cleared }
                        Err(_) => input(cleared, ev)
                    }

                Err(_) => input(cleared, ev)
            }

        Err(_) => input(cleared, ev)
    }
}

input : Model, Str -> Model
input = |model, ev| {
    # Word commands first, normalised (see normalize_command), so the
    # button deck, text box, and Quake-style terminal all drive the same
    # commands. They must never fall through to per-char key parsing:
    # typed "Next" used to fire the EMP (x), "Help" paused (p), and
    # "fire!"/"move left" restarted the run (r) and fired (space/f).
    cmd = normalize_command(ev)
    if cmd == "left" or cmd == "arrowleft" or cmd == "moveleft" or cmd == "goleft" {
        apply_key(model, Left)
    } else if cmd == "right" or cmd == "arrowright" or cmd == "moveright" or cmd == "goright" {
        apply_key(model, Right)
    } else if cmd == "fire" or cmd == "shoot" or cmd == "laser" or cmd == "space" or cmd == "arrowup" {
        apply_key(model, Up)
    } else if cmd == "emp" or cmd == "bomb" or cmd == "down" or cmd == "arrowdown" {
        trigger_emp(model)
    } else if cmd == "pause" or cmd == "p" {
        toggle_pause(model)
    } else if cmd == "resume" {
        resume_game(model)
    } else if cmd == "help" or cmd == "h" or cmd == "?" {
        toggle_help(model)
    } else if cmd == "hint" or cmd == "tip" {
        show_hint(model)
    } else if cmd == "challenge" {
        challenge_command(model)
    } else if cmd == "quit" {
        quit_game(model)
    } else if cmd == "next" or cmd == "enter" or cmd == "continue" {
        # Mirror the Enter key: from the help overlay mid-wave this
        # closes the overlay instead of silently doing nothing.
        if model.show_help and model.phase != "won" and model.phase != "lost" {
            { ..model, show_help: Bool.False }
        } else if model.phase == "won" or model.phase == "lost" {
            advance_after_end(model)
        } else {
            error_banner(model, "ERROR: [Next] ONLY AFTER A CLEAR")
        }
    } else if cmd == "restart" or cmd == "reset" {
        restart_game(model)
    } else if cmd == "escape" or cmd == "esc" {
        if model.show_help {
            { ..model, show_help: Bool.False }
        } else {
            toggle_pause(model)
        }
    } else if is_word_command(ev) {
        # Unknown typed word/phrase: ERROR, zero gameplay change,
        # instead of misfiring its letters as keys.
        error_banner(model, "ERROR: UNKNOWN COMMAND - TRY [Help]")
    } else {
        keys = Key.parse(ev)
        if List.is_empty(keys) {
            error_banner(model, "ERROR: UNKNOWN COMMAND - TRY [Help]")
        } else {
            List.fold(keys, model, apply_key)
        }
    }
}

## Normalise a typed/button command: lowercase, drop spaces/tabs anywhere
## ("move left" -> "moveleft"), strip one surrounding [] pair ("[Left]"),
## and drop one trailing ! or . ("fire!"). Single keys pass through
## unchanged in effect ("a" -> "a", " " -> "" for Key.parse to fire).
normalize_command : Str -> Str
normalize_command = |ev| {
    lowered = List.map(Str.to_utf8(ev), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    trimmed = List.keep_if(lowered, |b| b != 32 and b != 9)
    unbracketed = if List.len(trimmed) >= 2 and first_byte_is(trimmed, 91) and last_byte_is(trimmed, 93) {
        List.sublist(trimmed, { start: 1, len: List.len(trimmed) - 2 })
    } else {
        trimmed
    }
    core = if last_byte_is(unbracketed, 33) or last_byte_is(unbracketed, 46) {
        List.sublist(unbracketed, { start: 0, len: List.len(unbracketed) - 1 })
    } else {
        unbracketed
    }
    match Str.from_utf8(core) {
        Ok(text) => text
        Err(_) => ""
    }
}

first_byte_is : List(U8), U8 -> Bool
first_byte_is = |bytes, want|
    match List.first(bytes) {
        Ok(b) => b == want
        Err(_) => Bool.False
    }

last_byte_is : List(U8), U8 -> Bool
last_byte_is = |bytes, want|
    match List.last(bytes) {
        Ok(b) => b == want
        Err(_) => Bool.False
    }

## True for a multi-char alphabetic input (a typed word/phrase we do not
## know, punctuation and spaces included), as opposed to a single key or
## a raw escape sequence (first byte ESC) for Key.parse.
is_word_command : Str -> Bool
is_word_command = |ev| {
    bytes = Str.to_utf8(ev)
    List.len(bytes) > 1
    and !first_byte_is(bytes, 27)
    and List.any(bytes, |b| (b >= 65 and b <= 90) or (b >= 97 and b <= 122))
}

resume_game : Model -> Model
resume_game = |model|
    if model.phase == "paused" {
        { ..model, paused: Bool.False, phase: "playing", show_help: Bool.False }
    } else if model.show_help {
        { ..model, show_help: Bool.False }
    } else {
        error_banner(model, "ERROR: NOT PAUSED")
    }

## Next challenge/boss wave strictly after `wave` (specials at 3,4,6,8,9,12..,
## so one of wave+1..wave+3 always qualifies; wave is clamped on restore).
next_special_wave : U64 -> U64
next_special_wave = |wave| {
    wanted = if stage_kind_for_wave(wave + 1) != "formation" {
        wave + 1
    } else if stage_kind_for_wave(wave + 2) != "formation" {
        wave + 2
    } else {
        wave + 3
    }
    if wanted > max_wave { max_wave } else { wanted }
}

## [Challenge]: jump straight to the next challenge/boss stage. From a
## cleared wave it is an earned choice against sequential [Next] (debt
## paid down as on [Next]); from a fresh start or game over it skips
## waves, so it costs +25 assist debt and grants no EMP restock.
## Mid-wave it never skips the fight; it reports where the stage is.
challenge_command : Model -> Model
challenge_command = |model|
    if model.phase == "lost" {
        base = restart_game(model)
        started = start_wave(base, 3, add_cue([], "levelup"))
        { ..started, assist_debt: add_debt(base.assist_debt, forfeit_cost), banner: "CHALLENGE SKIP +25 DEBT - BONUS!", banner_ticks: 24 }
    } else if model.phase == "won" {
        start_wave(paydown_debt(model), next_special_wave(model.wave), add_cue([], "levelup"))
    } else if (model.phase == "playing" or model.phase == "paused") and model.wave == 1 and model.score == 0 and model.kills == 0 {
        started = start_wave(model, 3, add_cue([], "levelup"))
        { ..started, assist_debt: add_debt(model.assist_debt, forfeit_cost), banner: "CHALLENGE SKIP +25 DEBT - BONUS!", banner_ticks: 24 }
    } else {
        error_banner(model, "ERROR: CHALLENGE AT W${next_special_wave(model.wave).to_str()} - CLEAR FIRST")
    }

## [Hint]: state-aware tactical hint in the banner, priced and capped:
## 3 per run, +25 assist debt each. Debt survives reset/quit/restore
## and caps the grade; it is paid down 25 per wave clear. No hints
## between runs (won/lost), so the end screens cannot farm them.
show_hint : Model -> Model
show_hint = |model|
    if model.phase == "won" or model.phase == "lost" {
        error_banner(model, "ERROR: NO HINTS BETWEEN RUNS")
    } else if model.hints_used >= max_hints_per_run {
        error_banner(model, "ERROR: HINTS EXHAUSTED (3/RUN)")
    } else {
        divers = List.len(List.keep_if(model.enemies, |e| e.state == st_dive or e.state == st_beam))
        text = if model.phase == "paused" {
            "HINT: [Resume] TO FLY, [Help] LEGEND (+25)"
        } else if model.captured_active {
            "HINT: SHOOT {V} TO RESCUE DUAL (+25)"
        } else if model.stage_kind == "challenge" {
            "HINT: CLEAR ALL 12 FOR PERFECT +1000 (+25)"
        } else if model.stage_kind == "boss" and model.boss_phase >= 2 {
            "HINT: [EMP] CLEARS QUEEN FAN (+25)"
        } else if model.stage_kind == "boss" {
            "HINT: HIT QUEEN, DODGE, SAVE [EMP] (+25)"
        } else if model.lives <= 1 {
            "HINT: LAST SHIP - DODGE, [EMP] SWARMED (+25)"
        } else if model.emp_charges > 0 and divers >= 2 {
            "HINT: DIVERS INBOUND - [EMP] HITS THEM (+25)"
        } else {
            "HINT: GOAL CLEAR W8 QUEEN (+25)"
        }
        {
            ..model,
            show_help: Bool.False,
            assist_debt: add_debt(model.assist_debt, hint_cost),
            hints_used: model.hints_used + 1,
            banner: text,
            banner_ticks: 36,
            cues: add_cue(model.cues, "pickup"),
        }
    }

toggle_pause : Model -> Model
toggle_pause = |model|
    if model.phase == "playing" {
        { ..model, paused: Bool.True, phase: "paused" }
    } else if model.phase == "paused" {
        { ..model, paused: Bool.False, phase: "playing" }
    } else {
        error_banner(model, "ERROR: PAUSE ONLY WHILE FLYING")
    }

toggle_help : Model -> Model
toggle_help = |model|
    { ..model, show_help: !model.show_help }

apply_key : Model, Key -> Model
apply_key = |model, key|
    match key {
        Char("p") | Char("P") => toggle_pause(model)
        Char("h") | Char("H") | Char("?") => toggle_help(model)
        Char("r") | Char("R") =>
            if model.phase == "won" {
                advance_after_end(model)
            } else {
                restart_game(model)
            }
        Char("c") | Char("C") => challenge_command(model)
        Char("n") | Char("N") =>
            if model.show_help and model.phase != "won" and model.phase != "lost" {
                { ..model, show_help: Bool.False }
            } else if model.phase == "won" or model.phase == "lost" {
                advance_after_end(model)
            } else {
                error_banner(model, "ERROR: [Next] ONLY AFTER A CLEAR")
            }
        Char("i") | Char("I") => show_hint(model)
        Char("q") | Char("Q") => quit_game(model)
        Enter =>
            if model.phase == "won" or model.phase == "lost" {
                advance_after_end(model)
            } else if model.show_help {
                { ..model, show_help: Bool.False }
            } else {
                error_banner(model, "ERROR: NOTHING TO CONFIRM")
            }
        Left | Char("a") | Char("A") =>
            if model.phase == "playing" and !model.paused and !model.show_help {
                move_player(model, 0)
            } else {
                error_banner(model, "ERROR: MOVE ONLY WHILE FLYING")
            }
        Right | Char("d") | Char("D") =>
            if model.phase == "playing" and !model.paused and !model.show_help {
                move_player(model, 1)
            } else {
                error_banner(model, "ERROR: MOVE ONLY WHILE FLYING")
            }
        Up | Char(" ") | Char("w") | Char("W") | Char("j") | Char("J") | Char("z") | Char("Z") | Char("f") | Char("F") => fire(model)
        Char("x") | Char("X") | Char("k") | Char("K") | Char("s") | Char("S") => trigger_emp(model)
        _ => error_banner(model, "ERROR: UNKNOWN KEY - TRY [Help]")
    }

advance_after_end : Model -> Model
advance_after_end = |model|
    if model.phase == "won" {
        start_wave(paydown_debt(model), if model.wave >= max_wave { max_wave } else { model.wave + 1 }, add_cue([], "levelup"))
    } else if model.phase == "lost" {
        restart_game(model)
    } else {
        model
    }

player_min_x : Bool -> U64
player_min_x = |dual| if dual { 3 } else { 2 }

player_max_x : Bool -> U64
player_max_x = |dual| if dual { field_width - 4 } else { field_width - 3 }

move_player : Model, U64 -> Model
move_player = |model, dir| {
    lo = player_min_x(model.dual_fighter)
    hi = player_max_x(model.dual_fighter)
    step = 2
    if dir == 0 and model.player_x <= lo {
        error_banner(model, "ERROR: AT LEFT EDGE")
    } else if dir != 0 and model.player_x >= hi {
        error_banner(model, "ERROR: AT RIGHT EDGE")
    } else {
        next_x = if dir == 0 {
            if model.player_x > lo + step { model.player_x - step } else { lo }
        } else {
            if model.player_x + step < hi { model.player_x + step } else { hi }
        }
        { ..model, player_x: next_x }
    }
}

player_bullet_cap : Model -> U64
player_bullet_cap = |model| {
    base = if model.rapid_ticks > 0 { 4 } else { 2 }
    wanted = if model.dual_fighter { base * 2 } else { base }
    if wanted > max_player_bullets { max_player_bullets } else { wanted }
}

count_player_bullets : List(Bullet) -> U64
count_player_bullets = |bullets|
    List.fold(bullets, 0, |acc, b| if b.from_enemy { acc } else { acc + 1 })

fire : Model -> Model
fire = |model|
    if model.phase != "playing" or model.paused or model.show_help {
        error_banner(model, "ERROR: FIRE ONLY WHILE FLYING")
    } else {
        active = count_player_bullets(model.bullets)
        cap = player_bullet_cap(model)
        if active >= cap {
            # Feedback instead of a silent dead trigger (never clobber a
            # live banner such as a capture warning).
            if model.banner == "" {
                { ..model, banner: "ERROR: LASERS RECHARGING...", banner_ticks: 6 }
            } else {
                model
            }
        } else {
            spawn_y = player_row - 1
            shots = if model.dual_fighter and active + 2 <= cap {
                [
                    { x: model.player_x - 1, y: spawn_y, vx: vx_straight, from_enemy: Bool.False },
                    { x: model.player_x + 1, y: spawn_y, vx: vx_straight, from_enemy: Bool.False },
                ]
            } else {
                [
                    { x: model.player_x, y: spawn_y, vx: vx_straight, from_enemy: Bool.False },
                ]
            }
            with_shots = {
                ..model,
                bullets: List.concat(model.bullets, shots),
                cues: add_cue(model.cues, "shoot"),
            }
            check_wave_end(check_boss_phase(resolve_player_collisions(with_shots)))
        }
    }

trigger_emp : Model -> Model
trigger_emp = |model|
    if model.phase != "playing" or model.paused or model.show_help {
        error_banner(model, "ERROR: EMP ONLY WHILE FLYING")
    } else if model.stage_kind == "challenge" {
        error_banner(model, "ERROR: NO EMP IN BONUS!")
    } else if model.emp_charges == 0 {
        error_banner(model, "ERROR: NO EMP CHARGES - GRAB [E]")
    } else {
        # Keep only player bullets, clear every enemy orb & tractor beam.
        kept_bullets = List.keep_if(model.bullets, |b| !b.from_enemy)
        emp_state = {
            ..model,
            emp_charges: model.emp_charges - 1,
            emp_flash: 6,
            bullets: kept_bullets,
            banner: "EMP OVERDRIVE! ENEMY FIRE CLEARED",
            banner_ticks: 14,
            cues: add_cue(add_cue(model.cues, "explosion"), "dash"),
        }
        damage_swoopers_emp(emp_state)
    }

damage_swoopers_emp : Model -> Model
damage_swoopers_emp = |model| {
    result = List.fold(model.enemies, { state: model, kept: [] }, |acc, enemy| {
        if enemy.state == st_beam {
            { state: acc.state, kept: List.append(acc.kept, { ..enemy, state: st_return, phase_tick: 0 }) }
        } else if enemy.state == st_dive or enemy.kind == kind_queen {
            dmg = if enemy.kind == kind_queen { 2 } else { 1 }
            if enemy.hp <= dmg {
                scored = award_enemy_kill(acc.state, enemy, Bool.True)
                { state: scored, kept: acc.kept }
            } else {
                hit_state = add_spark({ ..acc.state, cues: add_cue(acc.state.cues, "hit") }, enemy.x, enemy.y, 208)
                { state: hit_state, kept: List.append(acc.kept, { ..enemy, hp: enemy.hp - dmg }) }
            }
        } else {
            { state: acc.state, kept: List.append(acc.kept, enemy) }
        }
    })
    check_wave_end(check_boss_phase({ ..result.state, enemies: result.kept }))
}

# --- main simulation tick ----------------------------------------------------

tick : Model -> Model
tick = |model|
    if model.phase != "playing" or model.paused or model.show_help {
        model
    } else {
        s1 = decrement_timers({ ..model, ticks: inc_cap(model.ticks) })
        s2 = advance_bullets(s1)
        if s2.phase != "playing" {
            s2
        } else {
            s3 = sway_formation(s2)
            s4 = advance_enemies(s3)
            if s4.phase != "playing" {
                s4
            } else {
                s5 = maybe_launch_attack(s4)
                s6 = resolve_tractor_beam(s5)
                if s6.phase != "playing" {
                    s6
                } else {
                    s7 = advance_pickups(s6)
                    s8 = check_boss_phase(s7)
                    check_wave_end(s8)
                }
            }
        }
    }

decrement_timers : Model -> Model
decrement_timers = |model| {
    next_combo_timer = if model.combo_timer > 0 { model.combo_timer - 1 } else { 0 }
    next_combo = if next_combo_timer == 0 { 0 } else { model.combo }
    next_banner_ticks = if model.banner_ticks > 0 { model.banner_ticks - 1 } else { 0 }
    next_banner = if next_banner_ticks == 0 { "" } else { model.banner }
    next_sparks = List.keep_if(
        List.map(model.sparks, |sp| { ..sp, ttl: if sp.ttl > 0 { sp.ttl - 1 } else { 0 } }),
        |sp| sp.ttl > 0,
    )
    {
        ..model,
        invuln_ticks: if model.invuln_ticks > 0 { model.invuln_ticks - 1 } else { 0 },
        shield_ticks: if model.shield_ticks > 0 { model.shield_ticks - 1 } else { 0 },
        rapid_ticks: if model.rapid_ticks > 0 { model.rapid_ticks - 1 } else { 0 },
        emp_flash: if model.emp_flash > 0 { model.emp_flash - 1 } else { 0 },
        combo: next_combo,
        combo_timer: next_combo_timer,
        banner: next_banner,
        banner_ticks: next_banner_ticks,
        sparks: next_sparks,
    }
}

# --- bullets & collisions ----------------------------------------------------

advance_bullets : Model -> Model
advance_bullets = |model| {
    # Player bullets climb 2 rows (3 in rapid mode) with sub-step collision checks.
    steps = if model.rapid_ticks > 0 { 3 } else { 2 }
    after_p1 = step_player_bullets(model)
    after_p2 = if steps >= 2 and after_p1.phase == "playing" { step_player_bullets(after_p1) } else { after_p1 }
    after_p3 = if steps >= 3 and after_p2.phase == "playing" { step_player_bullets(after_p2) } else { after_p2 }
    if after_p3.phase != "playing" {
        after_p3
    } else {
        step_enemy_bullets(after_p3)
    }
}

step_player_bullets : Model -> Model
step_player_bullets = |model| {
    moved = List.fold(model.bullets, [], |acc, b| {
        if b.from_enemy {
            List.append(acc, b)
        } else if b.y == 0 {
            acc
        } else {
            List.append(acc, { ..b, y: b.y - 1 })
        }
    })
    resolve_player_collisions({ ..model, bullets: moved })
}

enemy_hit_radius : Enemy -> U64
enemy_hit_radius = |enemy|
    if enemy.kind == kind_queen { 2 } else { 1 }

bullet_hits_enemy : Bullet, Enemy -> Bool
bullet_hits_enemy = |bullet, enemy| {
    rad = enemy_hit_radius(enemy)
    dx = RocNum.abs_diff(bullet.x, enemy.x)
    dy = RocNum.abs_diff(bullet.y, enemy.y)
    dx <= rad and dy == 0
}

resolve_player_collisions : Model -> Model
resolve_player_collisions = |model| {
    # Check each player bullet against current enemies list.
    step = List.fold(model.bullets, { state: model, kept_bullets: [] }, |acc, bullet| {
        if bullet.from_enemy {
            { state: acc.state, kept_bullets: List.append(acc.kept_bullets, bullet) }
        } else {
            hit = find_hit_enemy(bullet, acc.state.enemies)
            match hit {
                Err(_) => { state: acc.state, kept_bullets: List.append(acc.kept_bullets, bullet) }
                Ok(target_id) => {
                    next_state = damage_enemy_by_id(acc.state, target_id)
                    { state: next_state, kept_bullets: acc.kept_bullets }
                }
            }
        }
    })
    { ..step.state, bullets: step.kept_bullets }
}

find_hit_enemy : Bullet, List(Enemy) -> Try(U64, {})
find_hit_enemy = |bullet, enemies|
    List.fold(enemies, Err({}), |acc, enemy| {
        match acc {
            Ok(_) => acc
            Err(_) => if bullet_hits_enemy(bullet, enemy) { Ok(enemy.id) } else { Err({}) }
        }
    })

damage_enemy_by_id : Model, U64 -> Model
damage_enemy_by_id = |model, target_id| {
    res = List.fold(model.enemies, { state: model, kept: [] }, |acc, enemy| {
        if enemy.id != target_id {
            { state: acc.state, kept: List.append(acc.kept, enemy) }
        } else if enemy.hp <= 1 {
            killed_state = award_enemy_kill(acc.state, enemy, Bool.False)
            { state: killed_state, kept: acc.kept }
        } else {
            damaged = { ..enemy, hp: enemy.hp - 1 }
            s = add_spark({ ..acc.state, cues: add_cue(acc.state.cues, "hit") }, enemy.x, enemy.y, 226)
            { state: s, kept: List.append(acc.kept, damaged) }
        }
    })
    { ..res.state, enemies: res.kept }
}

base_points_for_enemy : Enemy -> U64
base_points_for_enemy = |enemy|
    if enemy.kind == kind_queen {
        500
    } else if enemy.kind == kind_flagship {
        if enemy.state == st_dive or enemy.state == st_beam { 250 } else { 150 }
    } else if enemy.kind == kind_wasp {
        if enemy.state == st_dive { 120 } else { 80 }
    } else {
        if enemy.state == st_dive { 80 } else { 50 }
    }

award_enemy_kill : Model, Enemy, Bool -> Model
award_enemy_kill = |model, enemy, via_emp| {
    next_combo = if model.combo < max_combo { model.combo + 1 } else { max_combo }
    base = if model.stage_kind == "challenge" { 100 } else { base_points_for_enemy(enemy) }
    mult = if next_combo > 1 { next_combo } else { 1 }
    dual_scaled = if model.dual_fighter { (base * mult * 3) / 2 } else { base * mult }
    # Rescue bonus if destroying a Flagship holding your captured ship!
    rescued = enemy.has_captured
    rescue_bonus = if rescued {
        if enemy.state == st_dive or enemy.state == st_beam { 500 } else { 300 }
    } else {
        0
    }
    boss_bonus = if enemy.kind == kind_queen { 1000 * RocNum.max_u64(1, model.wave / 4) } else { 0 }
    raw_score = model.score + dual_scaled + rescue_bonus + boss_bonus
    next_score = if raw_score > max_counter { max_counter } else { raw_score }
    net_next = if next_score > model.assist_debt { next_score - model.assist_debt } else { 0 }
    next_best = RocNum.max_u64(model.best_score, net_next)
    next_dual = if rescued { Bool.True } else { model.dual_fighter }
    next_player_x = if rescued {
        clamp(model.player_x, player_min_x(next_dual), player_max_x(next_dual))
    } else {
        model.player_x
    }
    next_captured = if rescued { Bool.False } else { model.captured_active }
    next_banner = if rescued {
        "DUAL FIGHTER RESCUED! +${rescue_bonus.to_str()}"
    } else if enemy.kind == kind_queen {
        "SWARM QUEEN DEFEATED! +${boss_bonus.to_str()}"
    } else {
        model.banner
    }
    next_banner_ticks = if rescued or enemy.kind == kind_queen { 22 } else { model.banner_ticks }
    c1 = add_cue(model.cues, "explosion")
    c2 = if rescued { add_cue(c1, "powerup") } else if next_combo >= 3 { add_cue(c1, "combo") } else { c1 }
    spark_col = if enemy.kind == kind_queen { 196 } else if enemy.kind == kind_flagship { 226 } else { 208 }
    with_spark = add_spark(
        {
            ..model,
            score: next_score,
            best_score: next_best,
            player_x: next_player_x,
            dual_fighter: next_dual,
            captured_active: next_captured,
            combo: next_combo,
            combo_timer: combo_window,
            kills: inc_cap(model.kills),
            wave_kills: inc_cap(model.wave_kills),
            banner: next_banner,
            banner_ticks: next_banner_ticks,
            cues: c2,
        },
        enemy.x,
        enemy.y,
        spark_col,
    )
    if via_emp {
        with_spark
    } else {
        maybe_drop_pickup(with_spark, enemy)
    }
}

maybe_drop_pickup : Model, Enemy -> Model
maybe_drop_pickup = |model, enemy|
    if List.len(model.pickups) >= max_pickups {
        model
    } else {
        rng = xorshift(model.rng)
        drop = enemy.kind == kind_queen or (enemy.state == st_dive and rng % 5 == 0)
        if drop {
            pkind = if enemy.kind == kind_queen { pickup_emp } else { (rng / 16) % 3 }
            {
                ..model,
                rng: rng,
                pickups: List.append(model.pickups, { x: enemy.x, y: enemy.y, kind: pkind }),
            }
        } else {
            { ..model, rng: rng }
        }
    }

step_enemy_bullets : Model -> Model
step_enemy_bullets = |model| {
    moved = List.fold(model.bullets, [], |acc, b| {
        if !b.from_enemy {
            List.append(acc, b)
        } else {
            ny = b.y + 1
            nx = if b.vx == vx_left {
                if b.x > 0 { b.x - 1 } else { 0 }
            } else if b.vx == vx_right {
                if b.x + 1 < field_width { b.x + 1 } else { field_width - 1 }
            } else {
                b.x
            }
            if ny >= field_rows { acc } else { List.append(acc, { ..b, x: nx, y: ny }) }
        }
    })
    hit = List.any(moved, |b| b.from_enemy and b.y == player_row and hits_player_span(b.x, model.player_x, model.dual_fighter))
    if hit and model.stage_kind != "challenge" {
        apply_player_hit({ ..model, bullets: List.keep_if(moved, |b| !(b.from_enemy and b.y == player_row and hits_player_span(b.x, model.player_x, model.dual_fighter))) })
    } else {
        { ..model, bullets: moved }
    }
}

hits_player_span : U64, U64, Bool -> Bool
hits_player_span = |bx, px, dual| {
    rad = if dual { 2 } else { 1 }
    RocNum.abs_diff(bx, px) <= rad
}

apply_player_hit : Model -> Model
apply_player_hit = |model|
    if model.invuln_ticks > 0 {
        model
    } else if model.shield_ticks > 0 {
        add_spark(
            {
                ..model,
                shield_ticks: 0,
                invuln_ticks: 10,
                banner: "SHIELD ABSORBED HIT!",
                banner_ticks: 14,
                cues: add_cue(model.cues, "hit"),
            },
            model.player_x,
            player_row,
            51,
        )
    } else if model.dual_fighter {
        add_spark(
            {
                ..model,
                dual_fighter: Bool.False,
                invuln_ticks: 14,
                combo: 0,
                combo_timer: 0,
                banner: "WINGMAN LOST!",
                banner_ticks: 14,
                cues: add_cue(model.cues, "hurt"),
            },
            model.player_x,
            player_row,
            196,
        )
    } else {
        next_lives = if model.lives > 0 { model.lives - 1 } else { 0 }
        kept_bullets = List.keep_if(model.bullets, |b| !b.from_enemy)
        # Losing a ship eases pressure for the rest of the run.
        hurt_base = {
            ..model,
            lives: next_lives,
            pressure: if model.pressure > 0 { model.pressure - 1 } else { 0 },
            invuln_ticks: 18,
            combo: 0,
            combo_timer: 0,
            bullets: kept_bullets,
            phase: if next_lives == 0 { "lost" } else { model.phase },
            banner_ticks: if next_lives == 0 { 999 } else { 14 },
            cues: add_cue(model.cues, "hurt"),
        }
        hurt_state = add_spark(
            {
                ..hurt_base,
                banner: if next_lives == 0 { "GAME OVER GRADE:${grade_letter(hurt_base)} - [Restart]" } else if next_lives == 1 { "DANGER: LAST SHIP - DODGE OR [EMP]!" } else { "SHIP HIT! PRESSURE EASED" },
            },
            model.player_x,
            player_row,
            196,
        )
        hurt_state
    }

# --- formation sway, swooping AI, boss & challenge curves --------------------

sway_formation : Model -> Model
sway_formation = |model|
    if model.ticks % 2 != 0 {
        model
    } else {
        max_ox = 6
        if model.form_dir == 1 {
            if model.form_ox >= max_ox {
                { ..model, form_ox: max_ox - 1, form_dir: 0 }
            } else {
                { ..model, form_ox: model.form_ox + 1 }
            }
        } else {
            if model.form_ox == 0 {
                { ..model, form_ox: 1, form_dir: 1 }
            } else {
                { ..model, form_ox: model.form_ox - 1 }
            }
        }
    }

## Integer sine-ish lateral offset in [-3, +3] for smooth spiral dive curves.
sine_delta : U64 -> U64
sine_delta = |phase| {
    # Returns (offset_plus_3): 3 = 0, 0 = -3, 6 = +3
    slot = phase % 8
    if slot == 0 { 3 }
    else if slot == 1 { 5 }
    else if slot == 2 { 6 }
    else if slot == 3 { 5 }
    else if slot == 4 { 3 }
    else if slot == 5 { 1 }
    else if slot == 6 { 0 }
    else { 1 }
}

shift_clamped : U64, U64, U64, U64 -> U64
shift_clamped = |base, offset_plus_3, lo, hi| {
    raw = base + offset_plus_3
    shifted = if raw > 3 { raw - 3 } else { 0 }
    clamp(shifted, lo, hi)
}

formation_x : Enemy, U64 -> U64
formation_x = |enemy, form_ox| {
    base = if enemy.home_x >= 2 { enemy.home_x - 2 } else { 0 }
    clamp(base + form_ox, 2, field_width - 3)
}

advance_enemies : Model -> Model
advance_enemies = |model| {
    step = List.fold(model.enemies, { state: model, next_enemies: [] }, |acc, enemy| {
        if acc.state.phase != "playing" {
            { state: acc.state, next_enemies: List.append(acc.next_enemies, enemy) }
        } else {
            res = step_one_enemy(acc.state, enemy)
            match res.enemy {
                Err(_) => { state: res.state, next_enemies: acc.next_enemies }
                Ok(updated) => { state: res.state, next_enemies: List.append(acc.next_enemies, updated) }
            }
        }
    })
    { ..step.state, enemies: step.next_enemies }
}

step_one_enemy : Model, Enemy -> { state : Model, enemy : Try(Enemy, {}) }
step_one_enemy = |model, enemy|
    if enemy.state == st_formation {
        if enemy.kind == kind_queen {
            step_queen(model, enemy)
        } else {
            nx = formation_x(enemy, model.form_ox)
            { state: model, enemy: Ok({ ..enemy, x: nx, y: enemy.home_y }) }
        }
    } else if enemy.state == st_dive {
        step_diving_enemy(model, enemy)
    } else if enemy.state == st_beam {
        next_pt = inc_cap(enemy.phase_tick)
        if next_pt >= beam_duration {
            { state: model, enemy: Ok({ ..enemy, state: st_return, phase_tick: 0 }) }
        } else {
            { state: model, enemy: Ok({ ..enemy, phase_tick: next_pt }) }
        }
    } else if enemy.state == st_return {
        target_x = formation_x(enemy, model.form_ox)
        nx = step_toward(enemy.x, target_x, 2)
        ny = step_toward(enemy.y, enemy.home_y, 2)
        done = nx == target_x and ny == enemy.home_y
        { state: model, enemy: Ok({ ..enemy, x: nx, y: ny, state: if done { st_formation } else { st_return }, phase_tick: 0 }) }
    } else {
        # st_challenge: non-lethal curved fly-by that exits past field bounds (~4.0-5.8s)
        next_pt = inc_cap(enemy.phase_tick)
        ny = shift_clamped(enemy.home_y + next_pt / 4, sine_delta(next_pt), 1, player_row - 2)
        if enemy.dive_dir == 1 {
            if enemy.x + 1 >= field_width {
                { state: model, enemy: Err({}) }
            } else {
                { state: model, enemy: Ok({ ..enemy, x: enemy.x + 1, y: ny, phase_tick: next_pt }) }
            }
        } else {
            if enemy.x == 0 {
                { state: model, enemy: Err({}) }
            } else {
                { state: model, enemy: Ok({ ..enemy, x: enemy.x - 1, y: ny, phase_tick: next_pt }) }
            }
        }
    }

step_queen : Model, Enemy -> { state : Model, enemy : Try(Enemy, {}) }
step_queen = |model, enemy| {
    speed = if model.boss_phase >= 2 { 2 } else { 1 }
    going_right = enemy.dive_dir == 1
    next_x = if going_right {
        if enemy.x + speed >= field_width - 4 { field_width - 4 } else { enemy.x + speed }
    } else {
        if enemy.x <= 3 + speed { 3 } else { enemy.x - speed }
    }
    next_dir = if going_right and next_x >= field_width - 4 {
        0
    } else if !going_right and next_x <= 3 {
        1
    } else {
        enemy.dive_dir
    }
    next_pt = inc_cap(enemy.phase_tick)
    moved = { ..enemy, x: next_x, y: 3, dive_dir: next_dir, phase_tick: next_pt }
    # Boss volley cadence escalates sharply in Phase 2.
    base_cadence = if model.boss_phase >= 2 { 5 } else { 8 }
    fire_cadence = if model.pressure == 0 { base_cadence + 1 } else if model.pressure >= 3 { base_cadence - 1 } else { base_cadence }
    after_fire = if next_pt % fire_cadence == 0 {
        spawn_boss_volley(model, moved)
    } else {
        model
    }
    { state: after_fire, enemy: Ok(moved) }
}

spawn_boss_volley : Model, Enemy -> Model
spawn_boss_volley = |model, queen| {
    enemy_count = List.len(List.keep_if(model.bullets, |b| b.from_enemy))
    if enemy_count + 3 > max_enemy_bullets {
        model
    } else {
        shots = if model.boss_phase >= 2 {
            [
                { x: queen.x - 1, y: queen.y + 1, vx: vx_left, from_enemy: Bool.True },
                { x: queen.x, y: queen.y + 1, vx: vx_straight, from_enemy: Bool.True },
                { x: queen.x + 1, y: queen.y + 1, vx: vx_right, from_enemy: Bool.True },
            ]
        } else {
            [
                { x: queen.x - 1, y: queen.y + 1, vx: vx_left, from_enemy: Bool.True },
                { x: queen.x + 1, y: queen.y + 1, vx: vx_right, from_enemy: Bool.True },
            ]
        }
        { ..model, bullets: List.concat(model.bullets, shots) }
    }
}

step_diving_enemy : Model, Enemy -> { state : Model, enemy : Try(Enemy, {}) }
step_diving_enemy = |model, enemy| {
    next_pt = inc_cap(enemy.phase_tick)
    # Flagships diving without a captured ship pause at beam_row to fire Tractor Beam!
    wants_beam = enemy.kind == kind_flagship and !enemy.has_captured and !model.captured_active and enemy.y >= beam_row and enemy.y <= beam_row + 2 and model.lives > 1 and !model.dual_fighter
    if wants_beam {
        { state: model, enemy: Ok({ ..enemy, state: st_beam, y: beam_row, phase_tick: 0 }) }
    } else {
        ny = enemy.y + 1
        swerve = sine_delta(next_pt)
        drift_base = if enemy.x < model.player_x { enemy.x + 1 } else if enemy.x > model.player_x { enemy.x - 1 } else { enemy.x }
        nx = shift_clamped(drift_base, swerve, 1, field_width - 2)
        if ny >= player_row {
            collided = RocNum.abs_diff(nx, model.player_x) <= (if model.dual_fighter { 2 } else { 1 })
            hit_state = if collided { apply_player_hit(model) } else { model }
            { state: hit_state, enemy: Ok({ ..enemy, x: nx, y: 1, state: st_return, phase_tick: 0 }) }
        } else {
            moved = { ..enemy, x: nx, y: ny, phase_tick: next_pt }
            after_shot = if (enemy.kind == kind_wasp and next_pt % 4 == 2) or (enemy.kind == kind_flagship and next_pt % 5 == 2) {
                spawn_enemy_shot(model, moved)
            } else {
                model
            }
            { state: after_shot, enemy: Ok(moved) }
        }
    }
}

spawn_enemy_shot : Model, Enemy -> Model
spawn_enemy_shot = |model, enemy| {
    enemy_count = List.len(List.keep_if(model.bullets, |b| b.from_enemy))
    if enemy_count >= max_enemy_bullets {
        model
    } else {
        aim_vx = if enemy.x + 2 < model.player_x {
            vx_right
        } else if model.player_x + 2 < enemy.x {
            vx_left
        } else {
            vx_straight
        }
        shot = { x: enemy.x, y: enemy.y + 1, vx: aim_vx, from_enemy: Bool.True }
        { ..model, bullets: List.append(model.bullets, shot) }
    }
}

maybe_launch_attack : Model -> Model
maybe_launch_attack = |model|
    if model.stage_kind == "challenge" {
        model
    } else {
        rng = xorshift(model.rng)
        base_cadence = if model.wave >= 12 { 4 } else if model.wave >= 6 { 5 } else if model.wave >= 3 { 6 } else { 8 }
        # Pressure 1 is neutral (legacy cadence/divers); wave clears
        # raise it, ship losses ease it.
        cadence = if model.pressure == 0 {
            base_cadence + 1
        } else if model.pressure == 2 {
            if base_cadence > 3 { base_cadence - 1 } else { 3 }
        } else if model.pressure >= 3 {
            if base_cadence > 4 { base_cadence - 2 } else { 3 }
        } else {
            base_cadence
        }
        active_divers = List.len(List.keep_if(model.enemies, |e| e.state == st_dive or e.state == st_beam))
        base_divers = if model.wave >= 9 { 5 } else if model.wave >= 5 { 4 } else { 3 }
        max_divers = if model.pressure == 0 {
            base_divers - 1
        } else if model.pressure == 2 {
            base_divers + 1
        } else if model.pressure >= 3 {
            base_divers + 2
        } else {
            base_divers
        }
        if model.ticks % cadence == 0 and active_divers < max_divers {
            pool = List.keep_if(model.enemies, |e| e.state == st_formation and e.kind != kind_queen)
            if List.is_empty(pool) {
                { ..model, rng: rng }
            } else {
                idx = rng % List.len(pool)
                match List.get(pool, idx) {
                    Err(_) => { ..model, rng: rng }
                    Ok(leader) => launch_wing({ ..model, rng: rng }, leader)
                }
            }
        } else {
            { ..model, rng: rng }
        }
    }

## Launch a diver; if it is a Flagship Commander, rally up to 2 nearby Drones as escorts.
launch_wing : Model, Enemy -> Model
launch_wing = |model, leader| {
    is_flag = leader.kind == kind_flagship
    res = List.fold(model.enemies, { escorts: 0, list: [] }, |acc, e| {
        if e.id == leader.id {
            { escorts: acc.escorts, list: List.append(acc.list, { ..e, state: st_dive, phase_tick: 0 }) }
        } else if is_flag and e.kind == kind_drone and e.state == st_formation and acc.escorts < 2 and RocNum.abs_diff(e.home_x, leader.home_x) <= 12 {
            { escorts: acc.escorts + 1, list: List.append(acc.list, { ..e, state: st_dive, phase_tick: 0 }) }
        } else {
            { escorts: acc.escorts, list: List.append(acc.list, e) }
        }
    })
    { ..model, enemies: res.list }
}

# --- tractor-beam capture & rescue -------------------------------------------

resolve_tractor_beam : Model -> Model
resolve_tractor_beam = |model|
    if model.stage_kind == "challenge" or model.dual_fighter or model.captured_active or model.invuln_ticks > 0 {
        model
    } else {
        captor = List.fold(model.enemies, Err({}), |acc, e| {
            match acc {
                Ok(_) => acc
                Err(_) =>
                    if e.state == st_beam and e.phase_tick >= 2 and RocNum.abs_diff(e.x, model.player_x) <= 1 {
                        Ok(e.id)
                    } else {
                        Err({})
                    }
            }
        })
        match captor {
            Err(_) => model
            Ok(captor_id) =>
                if model.shield_ticks > 0 {
                    # Cancelling the beam matters: leaving it live let it
                    # capture anyway once the 10 invuln ticks expired
                    # (the beam runs 16), shield or no shield.
                    cancelled = List.map(model.enemies, |e| {
                        if e.id == captor_id {
                            { ..e, state: st_return, phase_tick: 0 }
                        } else {
                            e
                        }
                    })
                    {
                        ..model,
                        shield_ticks: 0,
                        invuln_ticks: 10,
                        enemies: cancelled,
                        banner: "SHIELD BLOCKED TRACTOR BEAM!",
                        banner_ticks: 14,
                        cues: add_cue(model.cues, "hit"),
                    }
                } else if model.lives <= 1 {
                    apply_player_hit(model)
                } else {
                    updated_enemies = List.map(model.enemies, |e| {
                        if e.id == captor_id {
                            { ..e, has_captured: Bool.True, state: st_return, phase_tick: 0 }
                        } else {
                            e
                        }
                    })
                    {
                        ..model,
                        lives: model.lives - 1,
                        captured_active: Bool.True,
                        invuln_ticks: 18,
                        combo: 0,
                        combo_timer: 0,
                        enemies: updated_enemies,
                        banner: "SHIP CAPTURED! SHOOT FLAGSHIP TO RESCUE",
                        banner_ticks: 24,
                        cues: add_cue(model.cues, "hurt"),
                    }
                }
        }
    }

# --- pickups -----------------------------------------------------------------

advance_pickups : Model -> Model
advance_pickups = |model|
    List.fold(model.pickups, { ..model, pickups: [] }, |acc, p| {
        ny = p.y + 1
        if ny == player_row and hits_player_span(p.x, acc.player_x, acc.dual_fighter) {
            apply_pickup(acc, p.kind)
        } else if ny >= field_rows {
            acc
        } else {
            { ..acc, pickups: List.append(acc.pickups, { ..p, y: ny }) }
        }
    })

apply_pickup : Model, U64 -> Model
apply_pickup = |model, pkind|
    if pkind == pickup_rapid {
        {
            ..model,
            rapid_ticks: 32,
            banner: "RAPID FIRE ONLINE!",
            banner_ticks: 16,
            cues: add_cue(model.cues, "pickup"),
        }
    } else if pkind == pickup_shield {
        {
            ..model,
            shield_ticks: 45,
            banner: "ENERGY SHIELD ACTIVE!",
            banner_ticks: 16,
            cues: add_cue(model.cues, "powerup"),
        }
    } else {
        {
            ..model,
            emp_charges: if model.emp_charges < max_emp { model.emp_charges + 1 } else { max_emp },
            banner: "EMP CHARGE ACQUIRED!",
            banner_ticks: 16,
            cues: add_cue(model.cues, "pickup"),
        }
    }

# --- boss phase & wave progression -------------------------------------------

find_queen : List(Enemy) -> Try(Enemy, {})
find_queen = |enemies|
    List.fold(enemies, Err({}), |acc, e| {
        match acc {
            Ok(_) => acc
            Err(_) => if e.kind == kind_queen { Ok(e) } else { Err({}) }
        }
    })

check_boss_phase : Model -> Model
check_boss_phase = |model|
    if model.stage_kind != "boss" or model.boss_phase >= 2 {
        model
    } else {
        match find_queen(model.enemies) {
            Err(_) => model
            Ok(queen) =>
                if queen.hp * 2 <= model.boss_max_hp {
                    extra_drones = if List.len(model.enemies) <= 2 {
                        [
                            make_enemy(300 + model.ticks, kind_drone, 1, 14, 6, st_dive, 0),
                            make_enemy(301 + model.ticks, kind_drone, 1, 34, 6, st_dive, 1),
                        ]
                    } else {
                        []
                    }
                    {
                        ..model,
                        boss_phase: 2,
                        enemies: List.concat(model.enemies, extra_drones),
                        banner: "DANGER: SWARM QUEEN ENRAGED! PHASE 2",
                        banner_ticks: 22,
                        cues: add_cue(model.cues, "boss"),
                    }
                } else {
                    model
                }
        }
    }

check_wave_end : Model -> Model
check_wave_end = |model|
    if model.phase != "playing" or !List.is_empty(model.enemies) {
        model
    } else {
        # Campaign finish line: clearing the Wave 8 Queen pays a one-off
        # campaign bonus; [Next] then continues into endless waves.
        # Idling a challenge stage until the flyers leave is a miss:
        # no bonus, no EMP restock, pressure eases instead of rising.
        campaign = model.stage_kind == "boss" and model.wave == 8
        missed = model.stage_kind == "challenge" and model.wave_kills == 0
        bonus = if missed {
            0
        } else if model.stage_kind == "challenge" {
            perfect = if model.wave_total > 0 and model.wave_kills >= model.wave_total { 1000 } else { 0 }
            model.wave_kills * 50 + perfect
        } else {
            200 * model.wave + (if campaign { 2000 } else { 0 })
        }
        raw_score = model.score + bonus
        next_score = if raw_score > max_counter { max_counter } else { raw_score }
        net_next = if next_score > model.assist_debt { next_score - model.assist_debt } else { 0 }
        next_lives = if !missed and model.stage_kind != "challenge" and model.lives < max_lives { model.lives + 1 } else { model.lives }
        next_pressure = if missed {
            if model.pressure > 0 { model.pressure - 1 } else { 0 }
        } else if model.pressure >= 3 {
            3
        } else {
            model.pressure + 1
        }
        cleared = {
            ..model,
            phase: "won",
            score: next_score,
            best_score: RocNum.max_u64(model.best_score, net_next),
            lives: next_lives,
            pressure: next_pressure,
            banner_ticks: 999,
            bullets: [],
            pickups: [],
            cues: add_cue(model.cues, "levelup"),
        }
        banner = if campaign {
            "CAMPAIGN CLEAR +${bonus.to_str()} GRADE:${grade_letter(cleared)} NEXT=ENDLESS"
        } else if missed {
            "CHALLENGE MISSED +0 GRADE:${grade_letter(cleared)} - ENTER"
        } else if model.stage_kind == "challenge" and model.wave_total > 0 and model.wave_kills >= model.wave_total {
            "PERFECT CHALLENGE! +${bonus.to_str()} GRADE:${grade_letter(cleared)}"
        } else if model.stage_kind == "challenge" {
            "CHALLENGE DONE! +${bonus.to_str()} GRADE:${grade_letter(cleared)}"
        } else {
            "WAVE ${model.wave.to_str()} CLEAR! +${bonus.to_str()} GRADE:${grade_letter(cleared)}"
        }
        { ..cleared, banner: banner }
    }

# --- adaptive MML music & audio cues -----------------------------------------

music_mml : Model -> Str
music_mml = |model|
    if model.stage_kind == "boss" and model.boss_phase >= 2 {
        "t188 v13 o3 l16 e b e o4 c o3 e b e g e b e o4 c o3 e g# e f c f o4 d- o3 f c f a"
    } else if model.stage_kind == "boss" {
        "t164 v12 o3 l8 e e g e a e g# e e e g e b a g# e f f a- f b- f a f"
    } else if model.stage_kind == "challenge" {
        "t160 v11 o5 l16 c e g c8 o4 b8 o5 c e g o6 c8 o5 g8 e d f# a o6 d8 o5 a8 f# d f# a o6 d8 o5 a8 f#"
    } else {
        "t142 v11 o4 l8 e e r e r c e r g4 r4 o3 g4 r4 o4 c4 r4 o3 g4 r4 e4 r4 a4 b4 b- a4"
    }

intensity_json : Model -> Str
intensity_json = |model|
    if model.stage_kind == "boss" and model.boss_phase >= 2 {
        "0.95"
    } else if model.stage_kind == "boss" {
        "0.80"
    } else if model.stage_kind == "challenge" {
        "0.70"
    } else if model.wave >= 5 or model.combo >= 4 {
        "0.65"
    } else if model.wave >= 2 or model.combo >= 2 {
        "0.45"
    } else {
        "0.30"
    }

# --- rendering ---------------------------------------------------------------

view : Model -> Str
view = |model| Screen.render_json(frame(model))

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

frame : Model -> Screen
frame = |model| {
    blank = Screen.new(field_width, frame_height)
    stars = draw_stars(blank, model.ticks)
    flashed = if model.emp_flash > 0 and model.emp_flash % 2 == 0 {
        Screen.rule(stars, 0, 12, field_width, "~", { fg: 51, bg: 0, bold: Bool.True })
    } else {
        stars
    }
    hud = "SCORE:${model.score.to_str()} BEST:${model.best_score.to_str()} LV:${model.lives.to_str()} W:${model.wave.to_str()} EMP:${model.emp_charges.to_str()} x${RocNum.max_u64(1, model.combo).to_str()} GRADE:${grade_letter(model)}"
    with_hud = Screen.put_text(flashed, 0, 0, hud, { fg: 231, bg: 0, bold: Bool.True })
    status = build_status_line(model)
    status_color = if Str.contains(status, "DANGER") { 196 } else if model.stage_kind == "boss" { 196 } else if model.stage_kind == "challenge" { 226 } else { 45 }
    with_status = Screen.put_text(with_hud, 0, 1, status, { fg: status_color, bg: 0, bold: Bool.True })
    with_beams = List.fold(model.enemies, with_status, draw_tractor_beam)
    with_enemies = List.fold(model.enemies, with_beams, |scr, enemy| draw_enemy(scr, enemy, model.boss_phase >= 2))
    with_pickups = List.fold(model.pickups, with_enemies, draw_pickup)
    with_bullets = List.fold(model.bullets, with_pickups, draw_bullet)
    with_sparks = List.fold(model.sparks, with_bullets, |scr, sp| Screen.put_text(scr, sp.x, 2 + sp.y, "*", { fg: sp.color, bg: 0, bold: Bool.True }))
    with_player = draw_player(with_sparks, model)
    with_buttons = Screen.put_text(with_player, 0, frame_height - 2, button_row(model), { fg: 226, bg: 0, bold: Bool.True })
    legend = "GOAL:W8 A/D Move Spc Fire X EMP I Hint H Help"
    with_legend = Screen.put_text(with_buttons, 0, frame_height - 1, legend, { fg: 245, bg: 0, bold: Bool.False })
    if model.show_help {
        draw_help_overlay(with_legend)
    } else if model.phase == "paused" {
        draw_center_box(with_legend, "PAUSED - P TO RESUME | H:HELP", 226)
    } else if model.phase == "won" {
        draw_center_box(with_legend, "STAGE CLEAR! ENTER/R NEXT WAVE", 46)
    } else if model.phase == "lost" {
        draw_center_box(with_legend, "GAME OVER - ENTER/R TO RETRY", 196)
    } else {
        with_legend
    }
}

## Declared, state-aware verbatim `Buttons:` row for the default-controls
## deck. Every label is also a typed command (see `input`), bracketed
## or not, so the buttons, text box, and Quake-style terminal all drive
## the same actions, and every offered button is valid in its state.
button_row : Model -> Str
button_row = |model|
    if model.show_help {
        # Every offered button must work in this state: [Next] is dead
        # mid-wave, so playing/paused help offers [Resume] (closes the
        # overlay / unpauses) and only won/lost swap in their advance.
        # The priced [Hint] button appears only while hints remain,
        # and never between runs.
        if model.phase == "won" {
            "Buttons: [Help] [Next] [Restart] [Challenge]"
        } else if model.phase == "lost" {
            "Buttons: [Help] [Restart] [Challenge]"
        } else if model.hints_used < max_hints_per_run {
            "Buttons: [Help] [Hint] [Resume] [Restart]"
        } else {
            "Buttons: [Help] [Resume] [Restart]"
        }
    } else if model.phase == "won" {
        "Buttons: [Next] [Challenge] [Restart] [Help]"
    } else if model.phase == "lost" {
        "Buttons: [Restart] [Challenge] [Help]"
    } else if model.phase == "paused" {
        if model.hints_used < max_hints_per_run {
            "Buttons: [Resume] [Hint] [Restart] [Help]"
        } else {
            "Buttons: [Resume] [Restart] [Help]"
        }
    } else if model.stage_kind == "challenge" or model.emp_charges == 0 {
        # EMP cannot fire in a bonus stage or with no charges, so the
        # slot offers [Pause] instead of a dead button.
        "Buttons: [Left] [Fire] [Right] [Pause] [Help]"
    } else {
        "Buttons: [Left] [Fire] [Right] [EMP] [Help]"
    }

## Named imminent-threat warning for the status line, derived purely
## from state (no snapshot change). "" when nothing is about to hit.
danger_warning : Model -> Str
danger_warning = |model|
    if model.phase != "playing" or model.paused or model.show_help or model.stage_kind == "challenge" {
        ""
    } else if !model.dual_fighter and !model.captured_active and List.any(model.enemies, |e| e.state == st_beam and e.phase_tick < 2) {
        "DANGER: TRACTOR BEAM CHARGING - MOVE!"
    } else if !model.dual_fighter and !model.captured_active and List.any(model.enemies, |e| e.state == st_beam and RocNum.abs_diff(e.x, model.player_x) <= 2) {
        "DANGER: TRACTOR BEAM - MOVE OFF BEAM!"
    } else if List.any(model.bullets, |b| b.from_enemy and b.y + 3 >= player_row and b.y <= player_row and hits_player_span(b.x, model.player_x, model.dual_fighter)) {
        "DANGER: INCOMING FIRE - MOVE!"
    } else if List.any(model.enemies, |e| e.state == st_dive and e.y + 4 >= player_row and RocNum.abs_diff(e.x, model.player_x) <= 3) {
        "DANGER: DIVER INBOUND - MOVE OR [EMP]!"
    } else if model.lives <= 1 and List.any(model.enemies, |e| e.state == st_dive or e.state == st_beam) {
        "DANGER: LAST SHIP - DODGE, SAVE [EMP]!"
    } else {
        ""
    }

build_status_line : Model -> Str
build_status_line = |model|
    if danger_warning(model) != "" {
        danger_warning(model)
    } else if model.banner != "" {
        model.banner
    } else {
        flags = Str.concat(
            if model.dual_fighter { "DUAL " } else { "" },
            Str.concat(
                if model.rapid_ticks > 0 { "R:${model.rapid_ticks.to_str()} " } else { "" },
                if model.shield_ticks > 0 { "S:${model.shield_ticks.to_str()} " } else { "" },
            ),
        )
        mode = if model.stage_kind == "boss" {
            match find_queen(model.enemies) {
                Ok(q) => "QUEEN ${q.hp.to_str()}/${model.boss_max_hp.to_str()} P${model.boss_phase.to_str()} GOAL:W8"
                Err(_) => "BOSS STAGE"
            }
        } else if model.stage_kind == "challenge" {
            "CHALLENGE ${model.wave_kills.to_str()}/${model.wave_total.to_str()} GOAL:W8 QUEEN"
        } else {
            "LEFT ${List.len(model.enemies).to_str()} GOAL:CLEAR W8 QUEEN"
        }
        Str.concat(flags, mode)
    }

draw_stars : Screen, U64 -> Screen
draw_stars = |scr, ticks| {
    coords = [
        { x: 4, y: 3 },
        { x: 15, y: 5 },
        { x: 27, y: 2 },
        { x: 39, y: 6 },
        { x: 8, y: 11 },
        { x: 21, y: 9 },
        { x: 33, y: 13 },
        { x: 44, y: 10 },
        { x: 11, y: 17 },
        { x: 25, y: 15 },
        { x: 37, y: 18 },
        { x: 6, y: 20 },
    ]
    List.fold(coords, scr, |acc, s| {
        sy = 2 + ((s.y + ticks / 3) % field_rows)
        ch = if (s.x + ticks) % 5 == 0 { "+" } else { "." }
        col = if (s.x + ticks) % 3 == 0 { 244 } else { 238 }
        Screen.put_text(acc, s.x, sy, ch, { fg: col, bg: 0, bold: Bool.False })
    })
}

draw_tractor_beam : Screen, Enemy -> Screen
draw_tractor_beam = |scr, enemy|
    if enemy.state != st_beam {
        scr
    } else {
        rows = Screen.range(enemy.y + 1, player_row + 1)
        List.fold(rows, scr, |acc, ry| {
            col = if (ry + enemy.phase_tick) % 2 == 0 { 51 } else { 45 }
            Screen.put_text(acc, if enemy.x > 0 { enemy.x - 1 } else { 0 }, 2 + ry, "|:|", { fg: col, bg: 0, bold: Bool.True })
        })
    }

draw_enemy : Screen, Enemy, Bool -> Screen
draw_enemy = |scr, enemy, enraged| {
    sy = 2 + enemy.y
    if enemy.kind == kind_queen {
        col = if enraged { 196 } else { 201 }
        lx = if enemy.x >= 2 { enemy.x - 2 } else { 0 }
        Screen.put_text(scr, lx, sy, "<Q^Q>", { fg: col, bg: 0, bold: Bool.True })
    } else if enemy.kind == kind_flagship {
        with_ship = Screen.put_text(scr, if enemy.x > 0 { enemy.x - 1 } else { 0 }, sy, "{V}", { fg: 226, bg: 0, bold: Bool.True })
        if enemy.has_captured and sy > 2 {
            Screen.put_text(with_ship, if enemy.x > 0 { enemy.x - 1 } else { 0 }, sy - 1, "[A]", { fg: 51, bg: 0, bold: Bool.True })
        } else {
            with_ship
        }
    } else if enemy.kind == kind_wasp {
        Screen.put_text(scr, if enemy.x > 0 { enemy.x - 1 } else { 0 }, sy, "\\W/", { fg: 208, bg: 0, bold: Bool.True })
    } else {
        glyph = if enemy.hp >= 2 { "[=]" } else { "<o>" }
        col = if enemy.hp >= 2 { 118 } else { 46 }
        Screen.put_text(scr, if enemy.x > 0 { enemy.x - 1 } else { 0 }, sy, glyph, { fg: col, bg: 0, bold: Bool.False })
    }
}

draw_pickup : Screen, Pickup -> Screen
draw_pickup = |scr, p| {
    glyph = if p.kind == pickup_rapid { "R" } else if p.kind == pickup_shield { "S" } else { "E" }
    col = if p.kind == pickup_rapid { 226 } else if p.kind == pickup_shield { 51 } else { 201 }
    Screen.put_text(scr, p.x, 2 + p.y, glyph, { fg: col, bg: 0, bold: Bool.True })
}

draw_bullet : Screen, Bullet -> Screen
draw_bullet = |scr, b|
    if b.from_enemy {
        Screen.put_text(scr, b.x, 2 + b.y, "v", { fg: 203, bg: 0, bold: Bool.True })
    } else {
        Screen.put_text(scr, b.x, 2 + b.y, "|", { fg: 231, bg: 0, bold: Bool.True })
    }

draw_player : Screen, Model -> Screen
draw_player = |scr, model| {
    sy = 2 + player_row
    col = if model.shield_ticks > 0 { 118 } else if model.invuln_ticks > 0 and model.ticks % 2 == 0 { 226 } else { 51 }
    if model.dual_fighter {
        lx = if model.player_x >= 2 { model.player_x - 2 } else { 0 }
        Screen.put_text(scr, lx, sy, "/A^A\\", { fg: col, bg: 0, bold: Bool.True })
    } else {
        lx = if model.player_x >= 1 { model.player_x - 1 } else { 0 }
        Screen.put_text(scr, lx, sy, "/A\\", { fg: col, bg: 0, bold: Bool.True })
    }
}

draw_center_box : Screen, Str, U8 -> Screen
draw_center_box = |scr, msg, fg| {
    cleared = Screen.fill(scr, 5, 10, 38, 3, " ", { fg: 0, bg: 0, bold: Bool.False })
    b = Screen.boxed(cleared, 5, 10, 38, 3, " STAR SWARM ")
    Screen.put_text(b, 7, 11, msg, { fg: fg, bg: 0, bold: Bool.True })
}

draw_help_overlay : Screen -> Screen
draw_help_overlay = |scr| {
    cleared = Screen.fill(scr, 3, 5, 42, 13, " ", { fg: 0, bg: 0, bold: Bool.False })
    b = Screen.boxed(cleared, 3, 5, 42, 13, " CONTROLS & LEGEND ")
    c = { fg: 231, bg: 0, bold: Bool.False }
    h = { fg: 226, bg: 0, bold: Bool.True }
    b1 = Screen.put_text(b, 5, 6, "Controls: A/D or Arrows = Move Ship", h)
    b2 = Screen.put_text(b1, 5, 7, "Spc/Up/W/J/Z/F=Fire | X/K/S=EMP", c)
    b3 = Screen.put_text(b2, 5, 8, "P = Pause | H/? = Help | R = Restart", c)
    bg = Screen.put_text(b3, 5, 9, "Goal: clear W8 Queen - Grade S-F net", h)
    b4 = Screen.put_text(bg, 5, 10, "<o> Drone (50) [=] Shield Drone (2HP)", { fg: 46, bg: 0, bold: Bool.False })
    b5 = Screen.put_text(b4, 5, 11, "\\W/ Wasp (80)  {V} Flagship (150)", { fg: 208, bg: 0, bold: Bool.False })
    b6 = Screen.put_text(b5, 5, 12, "<Q^Q> Swarm Queen Boss (Wave 4/8/..)", { fg: 201, bg: 0, bold: Bool.True })
    b7 = Screen.put_text(b6, 5, 13, "|:| Beam captures ship -> kill rescues", { fg: 51, bg: 0, bold: Bool.False })
    b8 = Screen.put_text(b7, 5, 14, "Pickups: [R] Rapid [S] Shield [E] EMP", { fg: 226, bg: 0, bold: Bool.False })
    bb = Screen.put_text(b8, 5, 15, "C=Challenge I=Hint+25 N=Next Q=Quit", c)
    Screen.put_text(bb, 5, 16, "Debt caps grade; H/Enter closes guide", h)
}

# --- records, wants, snapshot/restore ----------------------------------------

result_outcome : Model -> Str
result_outcome = |model|
    if model.phase == "won" and model.stage_kind == "boss" and model.wave == 8 {
        "campaign_clear"
    } else if model.phase == "won" {
        "wave_clear"
    } else if model.phase == "lost" {
        "game_over"
    } else {
        "in_progress"
    }

scene_json : Model -> RocJson
scene_json = |model| {
    capped_enemies = List.sublist(model.enemies, { start: 0, len: 24 })
    entities = List.map(capped_enemies, |e| {
        RocJson.Object([
            { key: "t", value: RocJson.Number(e.kind.to_str()) },
            { key: "x", value: RocJson.Number(e.x.to_str()) },
            { key: "y", value: RocJson.Number(e.y.to_str()) },
            { key: "hp", value: RocJson.Number(e.hp.to_str()) },
            { key: "s", value: RocJson.Number(e.state.to_str()) },
            { key: "cap", value: RocJson.Bool(e.has_captured) },
        ])
    })
    RocJson.Object([
        { key: "w", value: RocJson.Number(field_width.to_str()) },
        { key: "h", value: RocJson.Number(field_rows.to_str()) },
        { key: "stage", value: RocJson.String(model.stage_kind) },
        { key: "px", value: RocJson.Number(model.player_x.to_str()) },
        { key: "dual", value: RocJson.Bool(model.dual_fighter) },
        { key: "shield", value: RocJson.Bool(model.shield_ticks > 0) },
        { key: "entities", value: RocJson.Array(entities) },
    ])
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    mml = music_mml(model)
    is_boss = model.stage_kind == "boss"
    encode_or_crash(
        RocJson.Object([
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "best_score", value: RocJson.Number(model.best_score.to_str()) },
            { key: "lives", value: RocJson.Number(model.lives.to_str()) },
            { key: "wave", value: RocJson.Number(model.wave.to_str()) },
            { key: "stage", value: RocJson.String(model.stage_kind) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "paused", value: RocJson.Bool(model.paused) },
            { key: "enemies_left", value: RocJson.Number(List.len(model.enemies).to_str()) },
            { key: "combo", value: RocJson.Number(model.combo.to_str()) },
            { key: "dual_fighter", value: RocJson.Bool(model.dual_fighter) },
            { key: "emp", value: RocJson.Number(model.emp_charges.to_str()) },
            { key: "boss_phase", value: RocJson.Number(model.boss_phase.to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "ship_x", value: RocJson.Number(model.player_x.to_str()) },
            { key: "grade", value: RocJson.String(grade_letter(model)) },
            { key: "net_score", value: RocJson.Number(net_score(model).to_str()) },
            { key: "assist_debt", value: RocJson.Number(model.assist_debt.to_str()) },
            { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
            { key: "pressure", value: RocJson.Number(model.pressure.to_str()) },
            { key: "runs", value: RocJson.Number(model.runs.to_str()) },
            { key: "mercy", value: RocJson.Bool(model.mercy) },
            { key: "audio_cues", value: RocJson.Array(List.map(model.cues, |c| RocJson.String(c))) },
            { key: "mml", value: RocJson.String(mml) },
            {
                key: "music",
                value: RocJson.Object([
                    { key: "theme", value: RocJson.String("arcade") },
                    { key: "boss", value: RocJson.Bool(is_boss) },
                    { key: "intensity", value: RocJson.Number(intensity_json(model)) },
                    { key: "mml", value: RocJson.String(mml) },
                ]),
            },
            { key: "scene", value: scene_json(model) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("star-swarm") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "score", value: RocJson.Number(model.score.to_str()) },
                    { key: "outcome", value: RocJson.String(result_outcome(model)) },
                    { key: "summary", value: RocJson.String("Star Swarm wave ${model.wave.to_str()} (${model.stage_kind}) score ${model.score.to_str()} grade ${grade_letter(model)}") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

wave_tick_ms : U64 -> U64
wave_tick_ms = |wave| {
    drop = if wave <= 1 { 0 } else { (wave - 1) * 5 }
    if drop >= 55 { 65 } else { 120 - drop }
}

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.phase == "playing" and !model.paused and !model.show_help {
        encode_or_crash(
            RocJson.Object([
                { key: "v", value: RocJson.Number("1") },
                { key: "subscribe", value: RocJson.Array([RocJson.String("time.tick:${wave_tick_ms(model.wave).to_str()}")]) },
                { key: "requests", value: RocJson.Array([]) },
            ]),
        )
    } else {
        encode_or_crash(
            RocJson.Object([
                { key: "v", value: RocJson.Number("1") },
                { key: "subscribe", value: RocJson.Array([]) },
                { key: "requests", value: RocJson.Array([]) },
            ]),
        )
    }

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
id_raw_snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "stage_kind", value: RocJson.String(model.stage_kind) },
        { key: "paused", value: RocJson.Bool(model.paused) },
        { key: "show_help", value: RocJson.Bool(model.show_help) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "best_score", value: RocJson.Number(model.best_score.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "player_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "dual_fighter", value: RocJson.Bool(model.dual_fighter) },
        { key: "captured_active", value: RocJson.Bool(model.captured_active) },
        { key: "invuln_ticks", value: RocJson.Number(model.invuln_ticks.to_str()) },
        { key: "shield_ticks", value: RocJson.Number(model.shield_ticks.to_str()) },
        { key: "rapid_ticks", value: RocJson.Number(model.rapid_ticks.to_str()) },
        { key: "emp_charges", value: RocJson.Number(model.emp_charges.to_str()) },
        { key: "emp_flash", value: RocJson.Number(model.emp_flash.to_str()) },
        { key: "combo", value: RocJson.Number(model.combo.to_str()) },
        { key: "combo_timer", value: RocJson.Number(model.combo_timer.to_str()) },
        { key: "kills", value: RocJson.Number(model.kills.to_str()) },
        { key: "wave_kills", value: RocJson.Number(model.wave_kills.to_str()) },
        { key: "wave_total", value: RocJson.Number(model.wave_total.to_str()) },
        { key: "boss_phase", value: RocJson.Number(model.boss_phase.to_str()) },
        { key: "boss_max_hp", value: RocJson.Number(model.boss_max_hp.to_str()) },
        { key: "form_ox", value: RocJson.Number(model.form_ox.to_str()) },
        { key: "form_dir", value: RocJson.Number(model.form_dir.to_str()) },
        { key: "banner", value: RocJson.String(model.banner) },
        { key: "banner_ticks", value: RocJson.Number(model.banner_ticks.to_str()) },
        { key: "debt", value: RocJson.Number(model.assist_debt.to_str()) },
        { key: "assists", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "pressure", value: RocJson.Number(model.pressure.to_str()) },
        { key: "runs", value: RocJson.Number(model.runs.to_str()) },
        { key: "mercy", value: RocJson.Bool(model.mercy) },
        { key: "seal", value: RocJson.Number(seal_of(model).to_str()) },
        { key: "enemies", value: RocJson.Array(List.map(model.enemies, encode_enemy)) },
        { key: "bullets", value: RocJson.Array(List.map(model.bullets, encode_bullet)) },
        { key: "pickups", value: RocJson.Array(List.map(model.pickups, encode_pickup)) },
        { key: "sparks", value: RocJson.Array(List.map(model.sparks, encode_spark)) },
        { key: "cues", value: RocJson.Array(List.map(model.cues, |c| RocJson.String(c))) },
    ]),
)

encode_enemy : Enemy -> RocJson
encode_enemy = |e|
    RocJson.Array([
        RocJson.Number(e.id.to_str()),
        RocJson.Number(e.kind.to_str()),
        RocJson.Number(e.hp.to_str()),
        RocJson.Number(e.home_x.to_str()),
        RocJson.Number(e.home_y.to_str()),
        RocJson.Number(e.x.to_str()),
        RocJson.Number(e.y.to_str()),
        RocJson.Number(e.state.to_str()),
        RocJson.Number(e.phase_tick.to_str()),
        RocJson.Bool(e.has_captured),
        RocJson.Number(e.dive_dir.to_str()),
    ])

encode_bullet : Bullet -> RocJson
encode_bullet = |b|
    RocJson.Array([
        RocJson.Number(b.x.to_str()),
        RocJson.Number(b.y.to_str()),
        RocJson.Number(b.vx.to_str()),
        RocJson.Bool(b.from_enemy),
    ])

encode_pickup : Pickup -> RocJson
encode_pickup = |p|
    RocJson.Array([
        RocJson.Number(p.x.to_str()),
        RocJson.Number(p.y.to_str()),
        RocJson.Number(p.kind.to_str()),
    ])

encode_spark : Spark -> RocJson
encode_spark = |s|
    RocJson.Array([
        RocJson.Number(s.x.to_str()),
        RocJson.Number(s.y.to_str()),
        RocJson.Number(s.ttl.to_str()),
        RocJson.Number(s.color.to_str()),
    ])

## Tamper-evident seal over every gameplay field of a snapshot (banner
## and cues are cosmetic and excluded). New snapshots carry it; a
## present-but-wrong seal restores to a fresh game instead of the
## forged state. Legacy snapshots without a seal still restore with
## zero debt/hints (inherent to preserving them). The seal is a plain
## checksum, not a secret: it stops casual score/lives editing, and
## restore additionally normalises impossible combinations.
seal_mix : U64, U64 -> U64
seal_mix = |hash, value| (hash * 31 + value % 1000000007) % 1000000007

seal_of : Model -> U64
seal_of = |model| {
    phase_code = if model.phase == "won" { 1 } else if model.phase == "lost" { 2 } else if model.phase == "paused" { 3 } else { 0 }
    stage_code = if model.stage_kind == "boss" { 1 } else if model.stage_kind == "challenge" { 2 } else { 0 }
    scalars = [
        phase_code,
        stage_code,
        if model.paused { 1 } else { 0 },
        if model.show_help { 1 } else { 0 },
        model.score,
        model.best_score,
        model.lives,
        model.wave,
        model.seed,
        model.ticks,
        if model.rng == 0 { default_rng_seed } else { model.rng },
        model.player_x,
        if model.dual_fighter { 1 } else { 0 },
        if model.captured_active { 1 } else { 0 },
        model.invuln_ticks,
        model.shield_ticks,
        model.rapid_ticks,
        model.emp_charges,
        model.emp_flash,
        model.combo,
        model.combo_timer,
        model.kills,
        model.wave_kills,
        model.wave_total,
        model.boss_phase,
        model.boss_max_hp,
        model.form_ox,
        model.form_dir,
        model.banner_ticks,
        model.assist_debt,
        model.hints_used,
        model.pressure,
        model.runs,
        if model.mercy { 1 } else { 0 },
    ]
    h0 = List.fold(scalars, 2166136261 % 1000000007, seal_mix)
    h1 = List.fold(model.enemies, h0, |h, e| {
        seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(seal_mix(h, e.id), e.kind), e.hp), e.home_x), e.home_y), e.x), e.y), e.state), e.phase_tick), if e.has_captured { 1 } else { 0 }), e.dive_dir)
    })
    h2 = List.fold(model.bullets, h1, |h, b| {
        seal_mix(seal_mix(seal_mix(seal_mix(h, b.x), b.y), b.vx), if b.from_enemy { 1 } else { 0 })
    })
    h3 = List.fold(model.pickups, h2, |h, p| {
        seal_mix(seal_mix(seal_mix(h, p.x), p.y), p.kind)
    })
    List.fold(model.sparks, h3, |h, sp| {
        seal_mix(seal_mix(seal_mix(h, sp.x), sp.y), sp.ttl)
    })
}

## Normalise impossible combinations a forged/legacy snapshot can
## carry (legitimate snapshots already satisfy all of these).
normalize_restored : Model -> Model
normalize_restored = |model| {
    boss_max = match find_queen(model.enemies) {
        Ok(q) => if model.stage_kind == "boss" and model.boss_max_hp < q.hp { q.hp } else { model.boss_max_hp }
        Err(_) => model.boss_max_hp
    }
    {
        ..model,
        best_score: RocNum.max_u64(model.best_score, net_score(model)),
        combo: if model.combo_timer == 0 { 0 } else { model.combo },
        captured_active: if model.dual_fighter {
            Bool.False
        } else if model.captured_active and !List.any(model.enemies, |e| e.has_captured) {
            Bool.False
        } else {
            model.captured_active
        },
        phase: if model.phase == "won" and !List.is_empty(model.enemies) { "playing" } else { model.phase },
        boss_max_hp: boss_max,
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if num_field(doc, "v", 0) != 1 {
                init(0)
            } else {
                fresh = init(0)
                phase_raw = string_field(doc, "phase", "playing")
                phase_norm = if phase_raw == "won" or phase_raw == "lost" or phase_raw == "paused" { phase_raw } else { "playing" }
                paused_raw = phase_norm == "paused" or bool_field(doc, "paused", Bool.False)
                lives = clamp(num_field(doc, "lives", 3), 0, max_lives)
                phase = if paused_raw and phase_norm == "playing" {
                    "paused"
                } else if phase_norm == "playing" and lives == 0 {
                    "lost"
                } else {
                    phase_norm
                }
                paused = phase == "paused"
                sk_raw = string_field(doc, "stage_kind", "formation")
                stage_kind = if sk_raw == "boss" or sk_raw == "challenge" { sk_raw } else { "formation" }
                dual = bool_field(doc, "dual_fighter", Bool.False)
                raw_rng = num_field(doc, "rng", fresh.rng)
                raw = {
                    phase: phase,
                    stage_kind: stage_kind,
                    paused: paused,
                    show_help: bool_field(doc, "show_help", Bool.False),
                    score: clamp(num_field(doc, "score", 0), 0, max_counter),
                    best_score: clamp(num_field(doc, "best_score", 0), 0, max_counter),
                    lives: lives,
                    wave: clamp(num_field(doc, "wave", 1), 1, max_wave),
                    seed: num_field(doc, "seed", 0),
                    ticks: clamp(num_field(doc, "ticks", 0), 0, max_counter),
                    rng: if raw_rng == 0 { default_rng_seed } else { raw_rng },
                    player_x: clamp(num_field(doc, "player_x", 24), player_min_x(dual), player_max_x(dual)),
                    dual_fighter: dual,
                    captured_active: bool_field(doc, "captured_active", Bool.False),
                    invuln_ticks: clamp(num_field(doc, "invuln_ticks", 0), 0, 60),
                    shield_ticks: clamp(num_field(doc, "shield_ticks", 0), 0, 120),
                    rapid_ticks: clamp(num_field(doc, "rapid_ticks", 0), 0, 120),
                    emp_charges: clamp(num_field(doc, "emp_charges", 1), 0, max_emp),
                    emp_flash: clamp(num_field(doc, "emp_flash", 0), 0, 20),
                    combo: clamp(num_field(doc, "combo", 0), 0, max_combo),
                    combo_timer: clamp(num_field(doc, "combo_timer", 0), 0, combo_window),
                    kills: clamp(num_field(doc, "kills", 0), 0, max_counter),
                    wave_kills: clamp(num_field(doc, "wave_kills", 0), 0, max_counter),
                    wave_total: clamp(num_field(doc, "wave_total", 18), 0, max_wave_total),
                    boss_phase: if stage_kind == "boss" { clamp(num_field(doc, "boss_phase", 1), 1, 2) } else { 0 },
                    boss_max_hp: clamp(num_field(doc, "boss_max_hp", 0), 0, max_boss_hp),
                    form_ox: clamp(num_field(doc, "form_ox", 2), 0, 6),
                    form_dir: if num_field(doc, "form_dir", 1) == 1 { 1 } else { 0 },
                    banner: truncate_utf8(string_field(doc, "banner", ""), max_banner_bytes),
                    banner_ticks: clamp(num_field(doc, "banner_ticks", 0), 0, 999),
                    assist_debt: clamp(num_field(doc, "debt", 0), 0, max_assist_debt),
                    hints_used: clamp(num_field(doc, "assists", 0), 0, max_hints_per_run),
                    pressure: clamp(num_field(doc, "pressure", 1), 0, 3),
                    runs: clamp(num_field(doc, "runs", 0), 0, max_counter),
                    mercy: bool_field(doc, "mercy", Bool.False),
                    enemies: decode_enemies(doc),
                    bullets: decode_bullets(doc),
                    pickups: decode_pickups(doc),
                    sparks: decode_sparks(doc),
                    cues: decode_strings(doc, "cues"),
                    difficulty: "normal",
                    refused_caps: [],
                }
                seal_present = match RocJson.get(doc, "seal") {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
                if seal_present and num_field(doc, "seal", 0) != seal_of(raw) {
                    init(0)
                } else {
                    normalize_restored(raw)
                }
            }
    }

decode_enemies : RocJson -> List(Enemy)
decode_enemies = |doc|
    match RocJson.get(doc, "enemies") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item| {
                        if List.len(acc) >= max_enemies_cap {
                            acc
                        } else {
                            match RocJson.as_array(item) {
                                Err(_) => acc
                                Ok(arr) =>
                                    if List.len(arr) != 11 {
                                        acc
                                    } else {
                                        ekind = clamp(arr_num(arr, 1, 0), 0, 3)
                                        List.append(
                                            acc,
                                            {
                                                id: arr_num(arr, 0, 0),
                                                kind: ekind,
                                                hp: clamp(arr_num(arr, 2, 1), 1, if ekind == kind_queen { max_boss_hp } else { max_enemy_hp }),
                                                home_x: clamp(arr_num(arr, 3, 24), 0, field_width - 1),
                                                home_y: clamp(arr_num(arr, 4, 2), 0, field_rows - 1),
                                                x: clamp(arr_num(arr, 5, 24), 0, field_width - 1),
                                                y: clamp(arr_num(arr, 6, 2), 0, field_rows - 1),
                                                state: clamp(arr_num(arr, 7, 0), 0, 4),
                                                phase_tick: clamp(arr_num(arr, 8, 0), 0, max_counter),
                                                has_captured: arr_bool(arr, 9, Bool.False),
                                                dive_dir: if arr_num(arr, 10, 0) == 1 { 1 } else { 0 },
                                            },
                                        )
                                    }
                            }
                        }
                    })
            }
    }

decode_bullets : RocJson -> List(Bullet)
decode_bullets = |doc|
    match RocJson.get(doc, "bullets") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item| {
                        if List.len(acc) >= max_bullets_cap {
                            acc
                        } else {
                            match RocJson.as_array(item) {
                                Err(_) => acc
                                Ok(arr) =>
                                    if List.len(arr) != 4 {
                                        acc
                                    } else {
                                        List.append(
                                            acc,
                                            {
                                                x: clamp(arr_num(arr, 0, 0), 0, field_width - 1),
                                                y: clamp(arr_num(arr, 1, 0), 0, field_rows - 1),
                                                vx: clamp(arr_num(arr, 2, vx_straight), 0, 2),
                                                from_enemy: arr_bool(arr, 3, Bool.False),
                                            },
                                        )
                                    }
                            }
                        }
                    })
            }
    }

decode_pickups : RocJson -> List(Pickup)
decode_pickups = |doc|
    match RocJson.get(doc, "pickups") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item| {
                        if List.len(acc) >= max_pickups_cap {
                            acc
                        } else {
                            match RocJson.as_array(item) {
                                Err(_) => acc
                                Ok(arr) =>
                                    if List.len(arr) != 3 {
                                        acc
                                    } else {
                                        List.append(
                                            acc,
                                            {
                                                x: clamp(arr_num(arr, 0, 0), 0, field_width - 1),
                                                y: clamp(arr_num(arr, 1, 0), 0, field_rows - 1),
                                                kind: clamp(arr_num(arr, 2, 0), 0, 2),
                                            },
                                        )
                                    }
                            }
                        }
                    })
            }
    }

decode_sparks : RocJson -> List(Spark)
decode_sparks = |doc|
    match RocJson.get(doc, "sparks") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item| {
                        if List.len(acc) >= max_sparks {
                            acc
                        } else {
                            match RocJson.as_array(item) {
                                Err(_) => acc
                                Ok(arr) =>
                                    if List.len(arr) != 4 {
                                        acc
                                    } else {
                                        List.append(
                                            acc,
                                            {
                                                x: clamp(arr_num(arr, 0, 0), 0, field_width - 1),
                                                y: clamp(arr_num(arr, 1, 0), 0, field_rows - 1),
                                                ttl: clamp(arr_num(arr, 2, 1), 0, 10),
                                                color: clamp_u8(arr_num(arr, 3, 208)),
                                            },
                                        )
                                    }
                            }
                        }
                    })
            }
    }

decode_strings : RocJson, Str -> List(Str)
decode_strings = |doc, key|
    match RocJson.get(doc, key) {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item| {
                        if List.len(acc) >= max_cues_cap {
                            acc
                        } else {
                            match RocJson.as_string(item) {
                                Ok(s) => List.append(acc, s)
                                Err(_) => acc
                            }
                        }
                    })
            }
    }

truncate_utf8 : Str, U64 -> Str
truncate_utf8 = |text, max_bytes| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= max_bytes {
        text
    } else {
        try_prefix = |n| Str.from_utf8(List.sublist(bytes, { start: 0, len: n }))
        match try_prefix(max_bytes) {
            Ok(s) => s
            Err(_) =>
                if max_bytes >= 1 {
                    match try_prefix(max_bytes - 1) {
                        Ok(s) => s
                        Err(_) =>
                            if max_bytes >= 2 {
                                match try_prefix(max_bytes - 2) {
                                    Ok(s) => s
                                    Err(_) =>
                                        if max_bytes >= 3 {
                                            match try_prefix(max_bytes - 3) {
                                                Ok(s) => s
                                                Err(_) => ""
                                            }
                                        } else {
                                            ""
                                        }
                                }
                            } else {
                                ""
                            }
                    }
                } else {
                    ""
                }
        }
    }
}

# --- small pure helpers ------------------------------------------------------

xorshift : U64 -> U64
xorshift = |state| {
    safe = if state == 0 { default_rng_seed } else { state }
    a = U64.bitwise_xor(safe, U64.shl_wrap(safe, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

clamp : U64, U64, U64 -> U64
clamp = |val, lo, hi|
    if val < lo { lo } else if val > hi { hi } else { val }

clamp_u8 : U64 -> U8
clamp_u8 = |val|
    match U8.from_str(clamp(val, 0, 255).to_str()) {
        Ok(n) => n
        Err(_) => 208
    }

step_toward : U64, U64, U64 -> U64
step_toward = |cur, target, max_step|
    if cur == target {
        cur
    } else if cur < target {
        if target - cur <= max_step { target } else { cur + max_step }
    } else {
        if cur - target <= max_step { target } else { cur - max_step }
    }

add_cue : List(Str), Str -> List(Str)
add_cue = |cues, name|
    if List.contains(cues, name) or List.len(cues) >= 8 {
        cues
    } else {
        List.append(cues, name)
    }

add_spark : Model, U64, U64, U8 -> Model
add_spark = |model, x, y, color| {
    trimmed = if List.len(model.sparks) >= max_sparks {
        List.sublist(model.sparks, { start: 1, len: max_sparks - 1 })
    } else {
        model.sparks
    }
    { ..model, sparks: List.append(trimmed, { x: x, y: y, ttl: 3, color: color }) }
}

# --- JSON helpers ------------------------------------------------------------

encode_or_crash : RocJson -> Str
encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "star-swarm attempted to encode invalid or oversized JSON"
}

field : RocJson, Str -> RocJson
field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field : RocJson, Str, Str -> Str
string_field = |value, key, fallback| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => fallback
}

bool_field : RocJson, Str, Bool -> Bool
bool_field = |value, key, fallback| match RocJson.as_bool(field(value, key)) {
    Ok(b) => b
    Err(_) => fallback
}

num_value : RocJson, U64 -> U64
num_value = |value, fallback| match RocJson.as_number(value) {
    Ok(text) =>
        match U64.from_str(text) {
            Ok(n) => n
            Err(_) => fallback
        }

    Err(_) => fallback
}

num_field : RocJson, Str, U64 -> U64
num_field = |value, key, fallback|
    match RocJson.get(value, key) {
        Ok(found) => num_value(found, fallback)
        Err(_) => fallback
    }

arr_num : List(RocJson), U64, U64 -> U64
arr_num = |arr, idx, fallback|
    match List.get(arr, idx) {
        Ok(v) => num_value(v, fallback)
        Err(_) => fallback
    }

arr_bool : List(RocJson), U64, Bool -> Bool
arr_bool = |arr, idx, fallback|
    match List.get(arr, idx) {
        Ok(v) =>
            match RocJson.as_bool(v) {
                Ok(b) => b
                Err(_) => fallback
            }

        Err(_) => fallback
    }

# --- tests (30+ behavioral & invariant expects with named oracles) -----------

tick_ev : Str
tick_ev = "{\"cap\":\"time.tick\",\"interval\":120,\"now\":1}"

# Oracle 1: Initial wave 1 formation invariants (18 enemies: 2 flagships, 6 wasps, 10 drones).
expect {
    m = init(0)
    m.phase == "playing" and m.stage_kind == "formation" and m.lives == 3 and m.wave == 1 and List.len(m.enemies) == 18 and m.emp_charges == 1 and !m.paused
}

# Oracle 2: Sprite atlas defines all 8 core sprites with valid pixel lengths (width * height).
expect {
    List.len(sprite_atlas) == 8 and List.all(sprite_atlas, |s| List.len(s.pixels) == s.width * s.height and s.width > 0 and s.height > 0)
}

# Oracle 3: Player horizontal clamping holds in single mode [2, 45].
expect {
    left_edge = List.fold(List.repeat(Left, 40), init(0), apply_key)
    right_edge = List.fold(List.repeat(Right, 40), init(0), apply_key)
    left_edge.player_x == 2 and right_edge.player_x == field_width - 3
}

# Oracle 4: Player horizontal clamping narrows properly in Dual-Fighter mode [3, 44].
expect {
    dual0 = { ..init(0), dual_fighter: Bool.True }
    left_edge = List.fold(List.repeat(Left, 40), dual0, apply_key)
    right_edge = List.fold(List.repeat(Right, 40), dual0, apply_key)
    left_edge.player_x == 3 and right_edge.player_x == field_width - 4
}

# Oracle 5: Keyboard aliases A/D/Left/Right and friendly commands move identically.
expect {
    m0 = init(0)
    update(m0, 0, "left").player_x == update(m0, 0, "a").player_x
    and update(m0, 0, "right").player_x == update(m0, 0, "d").player_x
    and update(m0, 0, "a").player_x == 22
    and update(m0, 0, "d").player_x == 26
}

# Oracle 6: Single-fighter bullet spawn emits "shoot" cue and enforces 2-salvo cap.
expect {
    f1 = update(init(0), 0, "fire")
    f2 = fire(f1)
    f3 = fire(f2)
    List.len(f1.bullets) == 1 and List.len(f2.bullets) == 2 and List.len(f3.bullets) == 2 and List.contains(f1.cues, "shoot")
}

# Oracle 7: Dual-Fighter fires twin parallel lasers at player_x-1 and player_x+1.
expect {
    dual0 = { ..init(0), dual_fighter: Bool.True, player_x: 24 }
    f1 = fire(dual0)
    xs = List.map(f1.bullets, |b| b.x)
    List.len(f1.bullets) == 2 and List.contains(xs, 23) and List.contains(xs, 25)
}

# Oracle 8: Rapid-fire raises bullet cap to 4 in single mode (8 in dual).
expect {
    rf = { ..init(0), rapid_ticks: 20 }
    f4 = fire(fire(fire(fire(fire(rf)))))
    List.len(f4.bullets) == 4 and player_bullet_cap({ ..rf, dual_fighter: Bool.True }) == max_player_bullets
}

# Oracle 9: Pause freezes state, ticks, and empties wants time.tick subscription.
expect {
    p = update(init(0), 0, "pause")
    p_after = update(update(p, 0, tick_ev), 0, "a")
    resumed = update(p, 0, "p")
    p.paused and p.phase == "paused" and p_after.ticks == 0 and p_after.player_x == p.player_x and !Str.contains(wants(p), "time.tick") and !resumed.paused and Str.contains(wants(resumed), "time.tick:120")
}

# Oracle 10: Help toggle opens/closes boxed controls & legend overlay cleanly.
expect {
    h1 = update(init(0), 0, "h")
    h2 = update(h1, 0, "?")
    h1.show_help and !h2.show_help and Str.contains(view(h1), "CONTROLS")
}

# Oracle 11: Always-visible goal/controls legend appears in row 24 even with help closed.
expect {
    lines = Term.text_lines(frame(init(0)))
    last_line = List.last(lines) ?? ""
    Str.contains(last_line, "GOAL:W8") and Str.contains(last_line, "A/D Move") and Str.contains(last_line, "I Hint")
}

# Oracle 12: Mid-run restart resets wave/score/lives, preserves best_score,
# costs +25 forfeit debt, and shifts the RNG by run count.
expect {
    played = { ..init(7), score: 420, best_score: 420, wave: 3, lives: 1 }
    restarted = update(played, 0, "restart")
    restarted.score == 0 and restarted.best_score == 420 and restarted.wave == 1 and restarted.lives == 3 and restarted.seed == 7 and restarted.assist_debt == 25 and restarted.runs == 1 and restarted.rng != init(7).rng and !restarted.mercy
}

# Oracle 13: Deterministic seed replay produces identical snapshots after identical inputs.
expect {
    script = ["a", " ", tick_ev, tick_ev, "d", " ", tick_ev, tick_ev, tick_ev]
    run_a = List.fold(script, init(42), |m, ev| update(m, 0, ev))
    run_b = List.fold(script, init(42), |m, ev| update(m, 0, ev))
    snapshot(run_a) == snapshot(run_b) and run_a.ticks == 5
}

# Oracle 14: Exact snapshot/restore roundtrip preserves mid-game state including enemies/bullets/pickups.
expect {
    mid = {
        ..init(9),
        score: 350,
        best_score: 500,
        wave: 2,
        dual_fighter: Bool.True,
        shield_ticks: 20,
        rapid_ticks: 15,
        emp_charges: 2,
        combo: 4,
        combo_timer: 14,
        pickups: [{ x: 18, y: 10, kind: pickup_shield }],
        bullets: [{ x: 24, y: 12, vx: vx_straight, from_enemy: Bool.False }],
    }
    snapshot(restore(snapshot(mid))) == snapshot(mid)
}

# Oracle 15: Restore is total and safe on garbage, wrong version, or out-of-bounds fields.
expect {
    r_bad = restore("not json")
    r_ver = restore("{\"v\":99,\"score\":999}")
    r_oob = restore("{\"v\":1,\"player_x\":999,\"lives\":99,\"emp_charges\":99}")
    r_bad.phase == "playing" and r_bad.lives == 3 and r_ver.score == 0 and r_oob.player_x == field_width - 3 and r_oob.lives == max_lives and r_oob.emp_charges == max_emp
}

# Oracle 16: Formation sway stays bounded within [0, 6] and reverses direction at edges.
expect {
    run_sway = |m0, steps| List.fold(List.repeat(0, steps), m0, |m, _| sway_formation({ ..m, ticks: m.ticks + 1 }))
    base = { ..init(0), enemies: [] }
    mid = run_sway(base, 6)
    right_rev = run_sway(base, 10)
    at_left = run_sway(base, 20)
    left_rev = run_sway(base, 22)
    mid.form_ox > 2
    and mid.form_ox <= 6
    and mid.form_dir == 1
    and right_rev.form_ox == 5
    and right_rev.form_dir == 0
    and at_left.form_ox == 0
    and at_left.form_dir == 0
    and left_rev.form_ox == 1
    and left_rev.form_dir == 1
}

# Oracle 17: Bullet hitting a Drone awards points, increments combo, spawns spark, emits explosion cue.
expect {
    target = make_enemy(99, kind_drone, 1, 24, 10, st_formation, 0)
    m = { ..init(0), enemies: [target], bullets: [{ x: 24, y: 10, vx: vx_straight, from_enemy: Bool.False }] }
    res = resolve_player_collisions(m)
    List.is_empty(res.enemies) and res.score == 50 and res.combo == 1 and List.len(res.sparks) == 1 and List.contains(res.cues, "explosion")
}

# Oracle 18: Armored Shield Drone (2 HP on wave 5+) requires two hits to destroy.
expect {
    w5 = build_formation_wave(5)
    shielded = List.keep_if(w5, |e| e.kind == kind_drone and e.hp == 2)
    hit1 = damage_enemy_by_id({ ..init(0), enemies: w5 }, 20)
    remaining = List.keep_if(hit1.enemies, |e| e.id == 20)
    List.len(shielded) == 5 and List.len(remaining) == 1 and List.contains(hit1.cues, "hit")
}

# Oracle 19: Flagship Tractor Beam telegraphs for 2 ticks (phase_tick < 2 safe), then captures at phase_tick >= 2.
expect {
    flag0 = { ..make_enemy(1, kind_flagship, 2, 24, beam_row, st_beam, 0), phase_tick: 0 }
    flag1 = { ..flag0, phase_tick: 1 }
    flag2 = { ..flag0, phase_tick: 2 }
    base = { ..init(0), lives: 3, player_x: 24, invuln_ticks: 0 }
    safe0 = resolve_tractor_beam({ ..base, enemies: [flag0] })
    safe1 = resolve_tractor_beam({ ..base, enemies: [flag1] })
    after = resolve_tractor_beam({ ..base, enemies: [flag2] })
    captor = List.first(after.enemies)
    safe0.lives == 3
    and !safe0.captured_active
    and safe1.lives == 3
    and !safe1.captured_active
    and after.lives == 2
    and after.captured_active
    and match captor {
        Ok(e) => e.has_captured and e.state == st_return
        Err(_) => Bool.False
    }
}

# Oracle 20: Shield blocks an active Tractor Beam capture (phase_tick >= 2) without consuming a life.
expect {
    flag = { ..make_enemy(1, kind_flagship, 2, 24, beam_row, st_beam, 0), phase_tick: 2 }
    m = { ..init(0), lives: 3, player_x: 24, shield_ticks: 10, enemies: [flag], invuln_ticks: 0 }
    after = resolve_tractor_beam(m)
    after.lives == 3 and !after.captured_active and after.shield_ticks == 0
}

# Oracle 21: Destroying a Flagship holding a captured ship rescues it into Dual-Fighter with +500 diving bonus.
expect {
    captor = { ..make_enemy(1, kind_flagship, 1, 24, 12, st_dive, 0), has_captured: Bool.True }
    m = { ..init(0), captured_active: Bool.True, enemies: [captor], dual_fighter: Bool.False }
    after = damage_enemy_by_id(m, 1)
    after.dual_fighter and !after.captured_active and after.score >= 750 and List.contains(after.cues, "powerup")
}

# Oracle 22: Dual-Fighter grants 1.5x score multiplier and reverts to single fighter (not instant death) on hit.
expect {
    target = make_enemy(99, kind_drone, 1, 24, 10, st_formation, 0)
    scored = award_enemy_kill({ ..init(0), dual_fighter: Bool.True }, target, Bool.False)
    hit = apply_player_hit({ ..init(0), lives: 3, dual_fighter: Bool.True, invuln_ticks: 0 })
    scored.score == 75 and hit.lives == 3 and !hit.dual_fighter and hit.invuln_ticks > 0
}

# Oracle 23: EMP Overdrive clears all enemy bullets, cancels tractor beam, damages swoopers, consumes 1 charge.
expect {
    diver = make_enemy(50, kind_drone, 1, 10, 10, st_dive, 0)
    beaming = make_enemy(51, kind_flagship, 2, 24, beam_row, st_beam, 0)
    m = {
        ..init(0),
        emp_charges: 2,
        enemies: [diver, beaming],
        bullets: [
            { x: 24, y: 15, vx: vx_straight, from_enemy: Bool.True },
            { x: 10, y: 12, vx: vx_straight, from_enemy: Bool.False },
        ],
    }
    after = trigger_emp(m)
    enemy_bullets = List.keep_if(after.bullets, |b| b.from_enemy)
    after.emp_charges == 1 and List.is_empty(enemy_bullets) and List.len(after.bullets) == 1 and List.len(after.enemies) == 1 and List.contains(after.cues, "explosion") and List.contains(after.cues, "dash")
}

# Oracle 24: Challenge stage (Wave 3) is non-lethal on enemy bullets and awards +1000 PERFECT bonus when all 12 cleared.
expect {
    c0 = start_wave(init(0), 3, [])
    after_bullet = step_enemy_bullets({ ..c0, bullets: [{ x: 24, y: player_row - 1, vx: vx_straight, from_enemy: Bool.True }] })
    perfect_end = check_wave_end({ ..c0, enemies: [], wave_kills: 12, wave_total: 12 })
    c0.stage_kind == "challenge" and List.len(c0.enemies) == 12 and after_bullet.lives == 3 and perfect_end.phase == "won" and perfect_end.score == 1600
}

# Oracle 25: Swarm Queen boss wave (Wave 4) transitions to Phase 2 at <= 50% HP and spawns reinforcements.
expect {
    b0 = start_wave(init(0), 4, [])
    half_hp = b0.boss_max_hp / 2
    hurt_queen = make_enemy(200, kind_queen, half_hp, 22, 3, st_formation, 1)
    p2 = check_boss_phase({ ..b0, enemies: [hurt_queen] })
    b0.stage_kind == "boss" and List.contains(b0.cues, "boss") and p2.boss_phase == 2 and List.len(p2.enemies) == 3 and List.contains(p2.cues, "boss")
}

# Oracle 26: Defeating Swarm Queen awards boss bonus and advances cleanly to Wave 5.
expect {
    b0 = start_wave(init(0), 4, [])
    weak_q = make_enemy(200, kind_queen, 1, 22, 3, st_formation, 1)
    cleared = check_wave_end(damage_enemy_by_id({ ..b0, enemies: [weak_q] }, 200))
    next_w = advance_after_end(cleared)
    cleared.phase == "won" and cleared.score >= 1500 and next_w.wave == 5 and next_w.stage_kind == "formation"
}

# Oracle 27: Power-up pickups activate Rapid Fire, Shield, and EMP Charge (capped at max_emp).
expect {
    m0 = { ..init(0), emp_charges: 1 }
    p_r = apply_pickup(m0, pickup_rapid)
    p_s = apply_pickup(m0, pickup_shield)
    p_e = apply_pickup(m0, pickup_emp)
    p_e_cap = apply_pickup({ ..m0, emp_charges: max_emp }, pickup_emp)
    p_r.rapid_ticks == 32 and p_s.shield_ticks == 45 and p_e.emp_charges == 2 and p_e_cap.emp_charges == max_emp and List.contains(p_s.cues, "powerup")
}

# Oracle 28: Combo multiplier caps at max_combo and decays to 0 when combo_timer expires.
expect {
    m_hi = { ..init(0), combo: max_combo, combo_timer: 1 }
    target = make_enemy(77, kind_drone, 1, 10, 10, st_formation, 0)
    capped = award_enemy_kill(m_hi, target, Bool.False)
    decayed = decrement_timers(m_hi)
    capped.combo == max_combo and decayed.combo == 0 and decayed.combo_timer == 0
}

# Oracle 29: Losing the final life triggers game_over phase and app_result outcome.
expect {
    last_hit = apply_player_hit({ ..init(0), lives: 1, invuln_ticks: 0 })
    last_hit.phase == "lost" and last_hit.lives == 0 and Str.contains(records(last_hit), "\"outcome\":\"game_over\"")
}

# Oracle 30: Records JSON emits M2-compatible audio_cues, music (theme/boss/intensity/mml), top-level mml, and bounded scene.
expect {
    rec = records(update(start_wave(init(0), 4, []), 0, "fire"))
    Str.contains(rec, "\"audio_cues\":[")
    and Str.contains(rec, "\"music\":{\"theme\":\"arcade\",\"boss\":true,\"intensity\":0.80,\"mml\":\"t164 ")
    and Str.contains(rec, "\"mml\":\"t164 ")
    and Str.contains(rec, "\"scene\":{\"w\":48,\"h\":22,\"stage\":\"boss\"")
    and Str.contains(rec, "\"app_id\":\"star-swarm\"")
    and Str.contains(rec, "\"result_kind\":\"score\"")
}

# Oracle 31: Screen rendering emits valid screen JSON with width 48, height 25, and HUD words in primary ANSI mode.
expect {
    rendered = view(init(0))
    primary = Term.paint_primary_full(frame(init(0)))
    Str.contains(rendered, "\"kind\":\"screen\",\"version\":1,\"width\":48,\"height\":25")
    and Str.contains(primary, "SCORE:")
    and Str.contains(primary, "GRADE:")
    and Str.contains(primary, "EMP")
}

# Oracle 32: Formation wave launches a Flagship escort wing (leader + up to 2 Drones) when Flagship rallies.
expect {
    m0 = init(0)
    leader = make_enemy(1, kind_flagship, 2, 16, 2, st_formation, 0)
    launched = launch_wing(m0, leader)
    divers = List.keep_if(launched.enemies, |e| e.state == st_dive)
    List.len(divers) == 3
}

# Oracle 33: Restore clamps U64::MAX snapshot fields and counters cap, so tick, kill, check_boss_phase, and wave advance never overflow or exceed snapshot clamps.
expect {
    u64_max_str = "18446744073709551615"
    snap = "{\"v\":1,\"stage_kind\":\"boss\",\"score\":${u64_max_str},\"best_score\":${u64_max_str},\"wave\":${u64_max_str},\"ticks\":${u64_max_str},\"kills\":${u64_max_str},\"wave_kills\":${u64_max_str},\"wave_total\":${u64_max_str},\"boss_max_hp\":${u64_max_str},\"enemies\":[[200,3,${u64_max_str},22,3,22,3,0,${u64_max_str},false,1]]}"
    r = restore(snap)
    ticked = tick(r)
    q = List.first(r.enemies)
    q_hp = match q {
        Ok(e) => e.hp
        Err(_) => 0
    }
    q_pt = match q {
        Ok(e) => e.phase_tick
        Err(_) => 0
    }
    killed = award_enemy_kill(r, make_enemy(200, kind_queen, 1, 22, 3, st_formation, 1), Bool.False)
    phased = check_boss_phase(r)
    adv_max = advance_after_end({ ..r, phase: "won" })
    adv_boss = advance_after_end({ ..restore("{\"v\":1,\"phase\":\"won\",\"wave\":18446744073709551611}"), phase: "won" })
    r.wave == max_wave
    and r.score == max_counter
    and r.best_score == max_counter
    and r.ticks == max_counter
    and r.kills == max_counter
    and r.wave_kills == max_counter
    and r.wave_total == max_wave_total
    and r.boss_max_hp == max_boss_hp
    and q_hp == max_boss_hp
    and q_pt == max_counter
    and ticked.ticks == max_counter
    and killed.kills == max_counter
    and killed.score == max_counter
    and phased.boss_phase == 1
    and adv_max.wave == max_wave
    and adv_boss.wave == max_wave
}

# Oracle 34: Restore caps decoded list lengths (enemies<=48, bullets<=32, pickups<=8, sparks<=16, cues<=8) and banner bytes (<=96).
expect {
    enemy_item = "[1,0,1,10,5,10,5,0,0,false,0]"
    bullet_item = "[10,5,1,false]"
    pickup_item = "[10,5,0]"
    spark_item = "[10,5,2,208]"
    cue_item = "\"hit\""
    enemies_json = Str.join_with(List.repeat(enemy_item, 60), ",")
    bullets_json = Str.join_with(List.repeat(bullet_item, 45), ",")
    pickups_json = Str.join_with(List.repeat(pickup_item, 15), ",")
    sparks_json = Str.join_with(List.repeat(spark_item, 25), ",")
    cues_json = Str.join_with(List.repeat(cue_item, 15), ",")
    long_banner = Str.join_with(List.repeat("ABCDEFGH", 20), "")
    snap = "{\"v\":1,\"banner\":\"${long_banner}\",\"enemies\":[${enemies_json}],\"bullets\":[${bullets_json}],\"pickups\":[${pickups_json}],\"sparks\":[${sparks_json}],\"cues\":[${cues_json}]}"
    r = restore(snap)
    utf8_banner = Str.join_with(List.repeat("é", 60), "")
    r_utf8 = restore("{\"v\":1,\"banner\":\"${utf8_banner}\"}")
    List.len(r.enemies) == max_enemies_cap
    and List.len(r.bullets) == max_bullets_cap
    and List.len(r.pickups) == max_pickups_cap
    and List.len(r.sparks) == max_sparks
    and List.len(r.cues) == max_cues_cap
    and List.len(Str.to_utf8(r.banner)) == max_banner_bytes
    and List.len(Str.to_utf8(r_utf8.banner)) <= max_banner_bytes
    and !Str.is_empty(r_utf8.banner)
}

# Oracle 35: Restore normalizes paused/lives invariants and blocks free PERFECT when wave_total == 0.
expect {
    rp = restore("{\"v\":1,\"phase\":\"playing\",\"paused\":true}")
    unpaused = update(rp, 0, "p")
    rl = restore("{\"v\":1,\"phase\":\"playing\",\"lives\":0}")
    rc = restore("{\"v\":1,\"stage_kind\":\"challenge\",\"wave\":3,\"wave_total\":0,\"enemies\":[]}")
    ended = check_wave_end(rc)
    rp.phase == "paused"
    and rp.paused
    and unpaused.phase == "playing"
    and !unpaused.paused
    and rl.phase == "lost"
    and !rl.paused
    and ended.phase == "won"
    and ended.score == 0
    and !Str.contains(ended.banner, "PERFECT")
}

# Oracle 36: Help overlay pauses ticks, drops time.tick in wants, keeps explicit paused independent, and lists F fire alias.
expect {
    h_open = update(init(0), 0, "h")
    h_ticked = update(h_open, 0, tick_ev)
    h_moved = update(update(update(h_open, 0, "a"), 0, "fire"), 0, "emp")
    h_closed = update(h_open, 0, "h")
    p_help = update(update(init(0), 0, "p"), 0, "h")
    p_help_closed = update(p_help, 0, "h")
    help_text = Term.paint_primary_full(frame(h_open))
    h_open.show_help
    and !h_open.paused
    and h_ticked.ticks == 0
    and h_moved.player_x == h_open.player_x
    and List.is_empty(h_moved.bullets)
    and h_moved.emp_charges == h_open.emp_charges
    and !Str.contains(wants(h_open), "time.tick")
    and !h_closed.show_help
    and !h_closed.paused
    and Str.contains(wants(h_closed), "time.tick:120")
    and p_help_closed.paused
    and p_help_closed.phase == "paused"
    and Str.contains(help_text, "J/Z/F")
}

# Oracle 37: Challenge stage blocks EMP without spending charges and gives a ~4-6s fly-by window (> 30 ticks).
expect {
    c0 = start_wave(init(0), 3, [])
    emp_try = trigger_emp({ ..c0, emp_charges: 2 })
    at_30 = List.fold(List.repeat(0, 30), c0, |m, _| advance_enemies({ ..m, ticks: m.ticks + 1 }))
    at_49 = List.fold(List.repeat(0, 49), c0, |m, _| advance_enemies({ ..m, ticks: m.ticks + 1 }))
    emp_try.emp_charges == 2
    and List.len(emp_try.enemies) == 12
    and emp_try.emp_flash == 0
    and Str.contains(emp_try.banner, "ERROR: NO EMP IN BONUS!")
    and !List.is_empty(at_30.enemies)
    and List.is_empty(at_49.enemies)
}

# Oracle 38: Dual-Fighter rescue clamps player_x into [3, 44] from edge positions 2 and 45.
expect {
    captor = { ..make_enemy(1, kind_flagship, 1, 24, 12, st_dive, 0), has_captured: Bool.True }
    left_rescue = award_enemy_kill({ ..init(0), player_x: 2, captured_active: Bool.True, dual_fighter: Bool.False }, captor, Bool.False)
    right_rescue = award_enemy_kill({ ..init(0), player_x: 45, captured_active: Bool.True, dual_fighter: Bool.False }, captor, Bool.False)
    left_rescue.dual_fighter and left_rescue.player_x == 3 and right_rescue.dual_fighter and right_rescue.player_x == field_width - 4
}

# Oracle 39: start_wave resets stale captured_active and sets boss_phase to 0 for non-boss waves.
expect {
    stale = { ..init(0), captured_active: Bool.True, boss_phase: 2 }
    w2 = start_wave(stale, 2, [])
    w3 = start_wave(stale, 3, [])
    w4 = start_wave(stale, 4, [])
    !w2.captured_active and w2.boss_phase == 0 and !w3.captured_active and w3.boss_phase == 0 and !w4.captured_active and w4.boss_phase == 1
}

# Oracle 40: fire() killing last enemy transitions to won immediately; hitting boss to <=50% transitions boss_phase immediately.
expect {
    last_e = make_enemy(99, kind_drone, 1, 24, player_row - 1, st_dive, 0)
    m_win = { ..init(0), player_x: 24, enemies: [last_e] }
    after_win = fire(m_win)
    b0 = start_wave(init(0), 4, [])
    half_plus_one = b0.boss_max_hp / 2 + 1
    q = make_enemy(200, kind_queen, half_plus_one, 24, player_row - 1, st_formation, 1)
    after_p2 = fire({ ..b0, player_x: 24, enemies: [q] })
    after_win.phase == "won" and List.is_empty(after_win.enemies) and after_p2.boss_phase == 2
}

# Oracle 41: Combined boss status line stays <= 48 columns even with all flags active and large HP.
expect {
    q = make_enemy(200, kind_queen, 1000, 22, 3, st_formation, 1)
    m = {
        ..start_wave(init(0), 4, []),
        banner: "",
        dual_fighter: Bool.True,
        rapid_ticks: 120,
        shield_ticks: 120,
        boss_phase: 2,
        boss_max_hp: 10000,
        enemies: [q],
    }
    line = build_status_line(m)
    List.len(Str.to_utf8(line)) <= field_width and Str.contains(line, "DUAL") and Str.contains(line, "P2")
}

# Oracle 42: records() emits boss_phase:0 on non-boss waves (formation & challenge) and 1/2 on boss waves.
expect {
    r1 = records(init(0))
    r3 = records(start_wave(init(0), 3, []))
    r4 = records(start_wave(init(0), 4, []))
    Str.contains(r1, "\"boss_phase\":0")
    and Str.contains(r3, "\"boss_phase\":0")
    and Str.contains(r4, "\"boss_phase\":1")
}

# Oracle 43: Declared verbatim Buttons: row is state-aware, and bracketed labels
# drive exactly the same commands as the typed words.
expect {
    m0 = init(0)
    won = { ..m0, phase: "won" }
    lost = { ..m0, phase: "lost", lives: 0 }
    paused = update(m0, 0, "pause")
    Str.contains(Str.join_with(Term.text_lines(frame(m0)), "\n"), "Buttons: [Left] [Fire] [Right] [EMP] [Help]")
    and Str.contains(Str.join_with(Term.text_lines(frame(won)), "\n"), "Buttons: [Next] [Challenge] [Restart] [Help]")
    and Str.contains(Str.join_with(Term.text_lines(frame(lost)), "\n"), "Buttons: [Restart] [Challenge] [Help]")
    and Str.contains(Str.join_with(Term.text_lines(frame(paused)), "\n"), "Buttons: [Resume] [Hint] [Restart] [Help]")
    and snapshot(update(won, 0, "[Next]")) == snapshot(update(won, 0, "next"))
    and snapshot(update(m0, 0, "[Fire]")) == snapshot(update(m0, 0, "fire"))
    and snapshot(update(paused, 0, "[Resume]")) == snapshot(update(paused, 0, "resume"))
}

# Oracle 44: [Hint] is state-aware and priced (+25 debt, counted), and the
# snapshot carries debt/assists/seal keys but no button labels.
expect {
    h0 = update(init(0), 0, "Hint")
    hc = update(start_wave(init(0), 3, []), 0, "[Hint]")
    cap = update({ ..init(0), captured_active: Bool.True }, 0, "hint")
    Str.contains(h0.banner, "GOAL CLEAR W8 QUEEN")
    and h0.score == 0
    and h0.ticks == 0
    and h0.assist_debt == 25
    and h0.hints_used == 1
    and List.len(h0.enemies) == 18
    and Str.contains(hc.banner, "PERFECT +1000")
    and hc.assist_debt == 25
    and Str.contains(cap.banner, "TO RESCUE DUAL")
    and cap.assist_debt == 25
    and Str.contains(snapshot(init(0)), "\"debt\":0")
    and Str.contains(snapshot(init(0)), "\"seal\":")
    and !Str.contains(snapshot(init(0)), "[Left]")
}

# Oracle 45: [Challenge] jumps to the next challenge/boss stage from a fresh
# start or game over (+25 skip debt, no EMP restock), or a cleared wave
# (keeping score, debt paid down); mid-wave it never skips the fight.
expect {
    fresh = update(init(0), 0, "Challenge")
    mid = update({ ..init(0), wave: 2, score: 500, kills: 3 }, 0, "challenge")
    won1 = update({ ..init(0), phase: "won", score: 900 }, 0, "[Challenge]")
    lost = update({ ..init(0), phase: "lost", lives: 0, score: 900, best_score: 900 }, 0, "challenge")
    fresh.wave == 3
    and fresh.stage_kind == "challenge"
    and List.len(fresh.enemies) == 12
    and fresh.assist_debt == 25
    and fresh.emp_charges == 1
    and mid.wave == 2
    and mid.score == 500
    and Str.contains(mid.banner, "ERROR: CHALLENGE AT W3")
    and won1.wave == 3
    and won1.score == 900
    and won1.phase == "playing"
    and won1.assist_debt == 0
    and lost.wave == 3
    and lost.score == 0
    and lost.lives == 3
    and lost.best_score == 900
    and lost.assist_debt == 25
}

# Oracle 46: Typed words never misfire as per-char keys ("Next" must not EMP,
# "Help" must not pause); unknown words get feedback instead of firing keys.
expect {
    m0 = init(0)
    unknown = update(m0, 0, "xyzzy")
    next_word = update(m0, 0, "Next")
    help_word = update(m0, 0, "Help")
    fire_word = update(m0, 0, "Fire")
    emp_word = update(m0, 0, "[EMP]")
    unknown.emp_charges == 1
    and List.is_empty(unknown.bullets)
    and Str.contains(unknown.banner, "ERROR: UNKNOWN COMMAND")
    and next_word.emp_charges == 1
    and List.is_empty(next_word.bullets)
    and next_word.phase == "playing"
    and help_word.show_help
    and !help_word.paused
    and List.len(fire_word.bullets) == 1
    and emp_word.emp_charges == 0
    and update(m0, 0, "ArrowLeft").player_x == 22
}

# Oracle 47: WIN to completion: final shot on the Wave 8 Queen pays kill +
# boss + campaign bonuses (1000 + 500 + 2000 + 3600 = 7100), [Next] continues
# endless into Wave 9, [Restart] starts a new run keeping the best score.
expect {
    b8 = start_wave({ ..init(0), score: 1000, best_score: 1000 }, 8, [])
    weak_q = make_enemy(200, kind_queen, 1, 24, player_row - 1, st_formation, 1)
    cleared = update({ ..b8, player_x: 24, enemies: [weak_q] }, 0, "Fire")
    endless = update(cleared, 0, "[Next]")
    new_run = update(cleared, 0, "Restart")
    cleared.phase == "won"
    and Str.contains(cleared.banner, "CAMPAIGN CLEAR")
    and Str.contains(cleared.banner, "GRADE:S")
    and grade_letter(cleared) == "S"
    and Str.contains(records(cleared), "\"outcome\":\"campaign_clear\"")
    and Str.contains(records(cleared), "\"grade\":\"S\"")
    and cleared.score == 7100
    and endless.phase == "playing"
    and endless.wave == 9
    and endless.stage_kind == "challenge"
    and endless.score == 7100
    and new_run.phase == "playing"
    and new_run.wave == 1
    and new_run.score == 0
    and new_run.lives == 3
    and new_run.best_score == 7100
    and Str.contains(build_status_line({ ..init(0), banner: "" }), "GOAL:CLEAR W8 QUEEN")
}

# Oracle 48: LOSE to completion: last ship taken by an enemy bullet on a tick
# ends the game with the [Restart]/[Challenge] row; both recover to play.
expect {
    doomed = {
        ..init(0),
        lives: 1,
        score: 700,
        best_score: 700,
        player_x: 24,
        invuln_ticks: 0,
        bullets: [{ x: 24, y: player_row - 1, vx: vx_straight, from_enemy: Bool.True }],
    }
    dead = update(doomed, 0, tick_ev)
    retry = update(dead, 0, "[Restart]")
    bonus = update(dead, 0, "Challenge")
    dead.phase == "lost"
    and dead.lives == 0
    and Str.contains(records(dead), "\"outcome\":\"game_over\"")
    and Str.contains(Str.join_with(Term.text_lines(frame(dead)), "\n"), "Buttons: [Restart] [Challenge] [Help]")
    and retry.phase == "playing"
    and retry.wave == 1
    and retry.lives == 3
    and retry.score == 0
    and retry.best_score == 700
    and retry.mercy
    and retry.emp_charges == 2
    and retry.pressure == 0
    and bonus.phase == "playing"
    and bonus.wave == 3
    and bonus.stage_kind == "challenge"
    and bonus.lives == 3
}

# Oracle 49: Dead inputs give feedback instead of silence: EMP with no charges
# and firing at the laser cap both explain themselves, spending nothing.
expect {
    no_emp = update({ ..init(0), emp_charges: 0 }, 0, "emp")
    capped = fire(fire(fire({ ..init(0), banner: "" })))
    no_emp.emp_charges == 0
    and Str.contains(no_emp.banner, "ERROR: NO EMP CHARGES")
    and List.len(capped.bullets) == 2
    and Str.contains(capped.banner, "ERROR: LASERS RECHARGING")
}

# Oracle 50: Named DANGER warnings override the status line for imminent
# threats (beam charging, incoming fire, diver inbound), stay silent on a
# safe field and in the non-lethal challenge stage, and fit the 48 cols.
expect {
    beam = { ..make_enemy(1, kind_flagship, 2, 24, beam_row, st_beam, 0), phase_tick: 0 }
    charging = build_status_line({ ..init(0), player_x: 24, enemies: [beam] })
    incoming = build_status_line({ ..init(0), player_x: 24, bullets: [{ x: 24, y: player_row - 2, vx: vx_straight, from_enemy: Bool.True }] })
    diver = make_enemy(50, kind_drone, 1, 26, player_row - 3, st_dive, 0)
    inbound = build_status_line({ ..init(0), player_x: 24, enemies: [diver] })
    safe = build_status_line({ ..init(0), banner: "" })
    bonus = danger_warning({ ..start_wave(init(0), 3, []), bullets: [{ x: 24, y: player_row - 1, vx: vx_straight, from_enemy: Bool.True }] })
    Str.contains(charging, "DANGER: TRACTOR BEAM CHARGING")
    and Str.contains(incoming, "DANGER: INCOMING FIRE")
    and Str.contains(inbound, "DANGER: DIVER INBOUND")
    and List.len(Str.to_utf8(charging)) <= field_width
    and List.len(Str.to_utf8(inbound)) <= field_width
    and !Str.contains(safe, "DANGER")
    and Str.contains(safe, "GOAL:CLEAR W8 QUEEN")
    and bonus == ""
}

# Oracle 51: A shield-blocked Tractor Beam is cancelled, so it cannot
# capture anyway once the 10 invulnerability ticks expire (beam runs 16).
expect {
    flag = { ..make_enemy(1, kind_flagship, 2, 24, beam_row, st_beam, 0), phase_tick: 2 }
    blocked = resolve_tractor_beam({ ..init(0), lives: 3, player_x: 24, shield_ticks: 10, invuln_ticks: 0, enemies: [flag] })
    captor = List.first(blocked.enemies)
    after_invuln = resolve_tractor_beam({ ..blocked, invuln_ticks: 0 })
    blocked.lives == 3
    and blocked.shield_ticks == 0
    and Str.contains(blocked.banner, "SHIELD BLOCKED")
    and match captor {
        Ok(e) => e.state == st_return and !e.has_captured
        Err(_) => Bool.False
    }
    and after_invuln.lives == 3
    and !after_invuln.captured_active
}

# Oracle 52: Typed commands are normalised and aliased (" Left ", "[left]",
# "move left", "shoot", "fire!", "help!", W/S, Down) and unknown phrases
# with punctuation/spaces never misfire as keys (no restart/EMP/fire).
expect {
    m0 = init(0)
    played = { ..init(0), score: 500, wave: 2, kills: 3 }
    unknown = update(played, 0, "xyzzy!")
    update(m0, 0, " Left ").player_x == 22
    and update(m0, 0, "[left]").player_x == 22
    and update(m0, 0, "move left").player_x == 22
    and List.len(update(m0, 0, "shoot").bullets) == 1
    and List.len(update(played, 0, "fire!").bullets) == 1
    and update(played, 0, "fire!").score == 500
    and update(played, 0, "fire!").wave == 2
    and update(m0, 0, "help!").show_help
    and !update(m0, 0, "help!").paused
    and snapshot(update(m0, 0, "w")) == snapshot(update(m0, 0, "fire"))
    and snapshot(update(m0, 0, "s")) == snapshot(update(m0, 0, "emp"))
    and update(m0, 0, "down").emp_charges == 0
    and update(m0, 0, "ArrowDown").emp_charges == 0
    and Str.contains(unknown.banner, "ERROR: UNKNOWN COMMAND")
    and unknown.score == 500
    and unknown.emp_charges == 1
    and List.is_empty(unknown.bullets)
}

# Oracle 53: The help-overlay button row offers no dead button: mid-wave
# it is [Help] [Hint] [Resume] [Restart] and [Resume]/typed next close
# the overlay; won/lost help swaps in the working [Next]/[Challenge].
expect {
    h = update(init(0), 0, "h")
    won_help = { ..init(0), phase: "won", show_help: Bool.True }
    lost_help = { ..init(0), phase: "lost", lives: 0, show_help: Bool.True }
    button_row(h) == "Buttons: [Help] [Hint] [Resume] [Restart]"
    and Str.contains(Str.join_with(Term.text_lines(frame(h)), "\n"), "Buttons: [Help] [Hint] [Resume] [Restart]")
    and !update(h, 0, "[Resume]").show_help
    and update(h, 0, "[Resume]").phase == "playing"
    and !update(h, 0, "next").show_help
    and update(h, 0, "next").wave == 1
    and button_row(won_help) == "Buttons: [Help] [Next] [Restart] [Challenge]"
    and update(won_help, 0, "[Next]").wave == 2
    and update(won_help, 0, "[Next]").phase == "playing"
    and button_row(lost_help) == "Buttons: [Help] [Restart] [Challenge]"
    and update(lost_help, 0, "[Challenge]").wave == 3
}

# Oracle 54: Endless escalation keeps rising past the campaign: Wave 10+
# front Drones are 3 HP, Wave 9+ allows 5 simultaneous divers, and the
# Wave 12 launch cadence (4) launches where the old cadence (5) would not.
expect {
    armored10 = List.keep_if(build_formation_wave(10), |e| e.kind == kind_drone and e.hp == 3)
    divers = [
        make_enemy(1, kind_drone, 1, 10, 10, st_dive, 0),
        make_enemy(2, kind_drone, 1, 16, 10, st_dive, 1),
        make_enemy(3, kind_drone, 1, 22, 10, st_dive, 0),
        make_enemy(4, kind_drone, 1, 28, 10, st_dive, 1),
        make_enemy(5, kind_drone, 1, 24, 8, st_formation, 0),
    ]
    launched12 = maybe_launch_attack({ ..init(0), wave: 12, ticks: 12, enemies: divers })
    held8 = maybe_launch_attack({ ..init(0), wave: 8, ticks: 10, enemies: divers })
    List.len(armored10) == 5
    and List.len(List.keep_if(launched12.enemies, |e| e.state == st_dive)) == 5
    and List.len(List.keep_if(held8.enemies, |e| e.state == st_dive)) == 4
}

# Oracle 55: Button labels alone play to WIN and to LOSE completion:
# [Fire] clears the Wave 8 Queen (CAMPAIGN CLEAR) and [Next] continues
# endless; a fatal tick ends the run and [Restart] recovers to Wave 1.
expect {
    b8 = start_wave({ ..init(0), score: 1000, best_score: 1000 }, 8, [])
    weak_q = make_enemy(200, kind_queen, 1, 24, player_row - 1, st_formation, 1)
    cleared = update({ ..b8, player_x: 24, enemies: [weak_q] }, 0, "[Fire]")
    endless = update(cleared, 0, "[Next]")
    doomed = {
        ..init(0),
        lives: 1,
        score: 700,
        best_score: 700,
        player_x: 24,
        invuln_ticks: 0,
        bullets: [{ x: 24, y: player_row - 1, vx: vx_straight, from_enemy: Bool.True }],
    }
    dead = update(doomed, 0, tick_ev)
    retry = update(dead, 0, "[Restart]")
    cleared.phase == "won"
    and Str.contains(cleared.banner, "CAMPAIGN CLEAR")
    and cleared.score == 7100
    and Str.contains(Str.join_with(Term.text_lines(frame(cleared)), "\n"), "SCORE:7100")
    and Str.contains(Str.join_with(Term.text_lines(frame(cleared)), "\n"), "GRADE:S")
    and endless.phase == "playing"
    and endless.wave == 9
    and dead.phase == "lost"
    and dead.lives == 0
    and retry.phase == "playing"
    and retry.wave == 1
    and retry.lives == 3
    and retry.best_score == 700
}

# Oracle 56: Hints are capped at 3/run and the debt survives restart and
# snapshot/restore; a legacy snapshot restores with zero debt.
expect {
    h1 = update(init(0), 0, "hint")
    h2 = update(h1, 0, "hint")
    h3 = update(h2, 0, "hint")
    h4 = update(h3, 0, "hint")
    restarted = update(h3, 0, "restart")
    restored = restore(snapshot(h3))
    legacy = restore("{\"v\":1,\"score\":500,\"best_score\":500}")
    h3.hints_used == 3
    and h3.assist_debt == 75
    and h4.hints_used == 3
    and h4.assist_debt == 75
    and Str.contains(h4.banner, "ERROR: HINTS EXHAUSTED")
    and restarted.hints_used == 3
    and restarted.assist_debt == 75
    and restored.hints_used == 3
    and restored.assist_debt == 75
    and legacy.score == 500
    and legacy.assist_debt == 0
    and legacy.hints_used == 0
}

# Oracle 57: Junk and dead commands are ERROR with zero gameplay change
# (score/wave/enemies/position/charges/help state all preserved).
expect {
    played = { ..init(0), score: 500, wave: 2, kills: 3, show_help: Bool.True }
    junk = update(played, 0, "xyzzy")
    dead_next = update(init(0), 0, "next")
    won = { ..init(0), phase: "won" }
    dead_left = update(won, 0, "left")
    dead_resume = update(init(0), 0, "resume")
    dead_pause = update(won, 0, "pause")
    dead_hint = update(won, 0, "hint")
    junk.score == 500
    and junk.wave == 2
    and junk.show_help
    and List.len(junk.enemies) == 18
    and junk.player_x == played.player_x
    and junk.emp_charges == played.emp_charges
    and Str.contains(junk.banner, "ERROR: UNKNOWN COMMAND")
    and Str.contains(dead_next.banner, "ERROR:")
    and dead_next.wave == 1
    and Str.contains(dead_left.banner, "ERROR:")
    and dead_left.player_x == won.player_x
    and Str.contains(dead_resume.banner, "ERROR: NOT PAUSED")
    and Str.contains(dead_pause.banner, "ERROR:")
    and dead_pause.phase == "won"
    and Str.contains(dead_hint.banner, "ERROR: NO HINTS")
    and dead_hint.assist_debt == 0
}

# Oracle 58: Quit forfeits with debt and earns the mercy restart only with
# progress; a fresh quit/restart farms neither debt-free mercy nor hints.
expect {
    played = { ..init(0), score: 500, wave: 2, kills: 3, hints_used: 2, assist_debt: 50 }
    quit = update(played, 0, "quit")
    mercy = update(quit, 0, "restart")
    fresh_quit = update(init(0), 0, "q")
    fresh_restart = update(fresh_quit, 0, "restart")
    mid_restart = update(played, 0, "restart")
    quit.phase == "lost"
    and quit.assist_debt == 75
    and Str.contains(quit.banner, "QUIT FORFEIT GRADE:")
    and mercy.mercy
    and mercy.emp_charges == 2
    and mercy.pressure == 0
    and mercy.hints_used == 0
    and mercy.assist_debt == 75
    and fresh_quit.assist_debt == 0
    and !fresh_restart.mercy
    and fresh_restart.emp_charges == 1
    and fresh_restart.pressure == 1
    and mid_restart.assist_debt == 75
    and mid_restart.hints_used == 2
    and !mid_restart.mercy
}

# Oracle 59: Grade S-F grades net score; debt caps at B (any) / C (75+)
# and a mercy run caps at A. Records expose grade/net/debt.
expect {
    campaign = { ..init(0), phase: "won", stage_kind: "boss", wave: 8, score: 7100, best_score: 7100 }
    grade_letter(init(0)) == "F"
    and grade_letter(campaign) == "S"
    and grade_letter({ ..campaign, assist_debt: 25 }) == "B"
    and grade_letter({ ..campaign, assist_debt: 75 }) == "C"
    and grade_letter({ ..campaign, mercy: Bool.True }) == "A"
    and net_score({ ..campaign, assist_debt: 100 }) == 7000
    and Str.contains(records({ ..campaign, assist_debt: 25 }), "\"net_score\":7075")
    and Str.contains(records(campaign), "\"assist_debt\":0")
}

# Oracle 60: Sealed snapshots reject tampering (wrong seal restores fresh);
# legacy unsealed snapshots still restore, with impossible combos normalised.
expect {
    m = { ..init(0), score: 500, best_score: 500, assist_debt: 25, hints_used: 1 }
    forged = restore("{\"v\":1,\"score\":999999,\"best_score\":999999,\"seal\":1}")
    legacy = restore("{\"v\":1,\"score\":900,\"best_score\":100,\"phase\":\"won\",\"enemies\":[[1,0,1,10,5,10,5,0,0,false,0]],\"captured_active\":true}")
    restore(snapshot(m)).score == 500
    and restore(snapshot(m)).assist_debt == 25
    and forged.score == 0
    and forged.wave == 1
    and legacy.score == 900
    and legacy.best_score == 900
    and legacy.phase == "playing"
    and !legacy.captured_active
}

# Oracle 61: Clearing a wave escalates pressure and earns the EMP restock;
# losing a ship eases pressure; idling a challenge is a miss (no bonus,
# no restock, pressure eases) instead of a free advance.
expect {
    cleared = check_wave_end({ ..init(0), enemies: [], wave_kills: 18 })
    next_wave = advance_after_end(cleared)
    hit = apply_player_hit({ ..init(0), pressure: 2, lives: 3, invuln_ticks: 0 })
    idle = check_wave_end({ ..start_wave(init(0), 3, []), enemies: [], wave_kills: 0 })
    after_idle = advance_after_end(idle)
    cleared.phase == "won"
    and cleared.pressure == 2
    and next_wave.wave == 2
    and next_wave.pressure == 2
    and next_wave.emp_charges == 2
    and hit.lives == 2
    and hit.pressure == 1
    and idle.phase == "won"
    and idle.score == 0
    and idle.pressure == 0
    and Str.contains(idle.banner, "CHALLENGE MISSED")
    and after_idle.wave == 4
    and after_idle.emp_charges == 1
}

# Oracle 62: Buttons are valid in their state: challenge/no-EMP offers
# [Pause] not a dead [EMP], exhausted hints drop the [Hint] button, and
# every offered label typed verbatim does its action.
expect {
    challenge = start_wave(init(0), 3, [])
    no_emp = { ..init(0), emp_charges: 0 }
    paused_no_hints = { ..update(init(0), 0, "pause"), hints_used: 3 }
    button_row(challenge) == "Buttons: [Left] [Fire] [Right] [Pause] [Help]"
    and button_row(no_emp) == "Buttons: [Left] [Fire] [Right] [Pause] [Help]"
    and button_row(paused_no_hints) == "Buttons: [Resume] [Restart] [Help]"
    and update(challenge, 0, "[Pause]").phase == "paused"
    and update(update(init(0), 0, "pause"), 0, "[Hint]").assist_debt == 25
    and List.len(Str.to_utf8(button_row(init(0)))) <= field_width
    and List.len(Str.to_utf8(button_row({ ..init(0), phase: "won" }))) <= field_width
}

# Oracle 63: Restarts do not replay identically (run-shifted RNG), while a
# snapshot/restore of the same run is exact.
expect {
    played = { ..init(42), score: 500, kills: 3 }
    r1 = update(played, 0, "restart")
    r2 = update(r1, 0, "restart")
    r1.runs == 1
    and r2.runs == 2
    and r1.rng != init(42).rng
    and r2.rng != r1.rng
    and snapshot(restore(snapshot(r1))) == snapshot(r1)
}

# Oracle 64: Debt is paid down 25 on a wave-clear advance (not at the clear
# itself, so the clear banner grade still reflects it), and a challenge
# skip followed by a hint stacks debt instead of resetting it.
expect {
    cleared = check_wave_end({ ..init(0), enemies: [], wave_kills: 18, assist_debt: 50, score: 1000, best_score: 1000 })
    advanced = advance_after_end(cleared)
    skip_hint = update(update(init(0), 0, "challenge"), 0, "hint")
    cleared.assist_debt == 50
    and advanced.assist_debt == 25
    and advanced.wave == 2
    and skip_hint.assist_debt == 50
    and skip_hint.hints_used == 1
}

# Oracle 65: Endless waves past boss wave 8 preserve score & lives while accelerating host tick rate.
expect {
    cleared8 = { ..init(0), phase: "won", stage_kind: "boss", wave: 8, score: 7100, best_score: 7100, lives: 3, enemies: [] }
    w9 = advance_after_end(cleared8)
    w9.phase == "playing"
        and w9.wave == 9
        and w9.score == 7100
        and w9.lives == 3
        and wave_tick_ms(w9.wave) < wave_tick_ms(1)
        and Str.contains(wants(w9), "time.tick:80")
        and restore(snapshot(w9)).wave == 9
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
