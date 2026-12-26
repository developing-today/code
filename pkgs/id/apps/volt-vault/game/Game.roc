import lib.RocNum
import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Record
import kit.Tape

# Volt Vault — arcade precision platformer with reactive AI enemies.
#
# Three classic vault towers (1-3) plus bonus Tower 4: Overload Core.
# Classic Tower 1-3 walkthrough wins with phase "won" (100% compatible with
# VV1 replay snapshots and midway playthroughs). Press N after winning or
# C from start/end to challenge Tower 4: Overload Core!
#
# AI Enemies:
#   ! / o  Vertical Sentry (col 9) — patrols heights by difficulty, telegraphs next y.
#   d / q  Spark-Drone AI — patrols -> alerts on prism/proximity -> chases player x!
#          Also responds to Overload mode and waiting (locks on when player lingers).
#   T / t  Arc-Turret AI (Towers 3-4) — charges, telegraphs, and fires vertical arc
#          beams at col 16 unless stunned by EMP pulse (X) or disabled via Breaker (=).
#   C      Volt Core Boss (Tower 4) — 3 HP; damage via Breaker Switches (=) or EMP (X).
#
# Tactics:
#   X Pulse (EMP stun or mid-air Pulse Jump), Q Phase Shield (parries 1 hit!),
#   E Overload (2x pickup bonus, riskier AI & faster clock), B Breaker Switch.

Model : {
    seed : U64,
    difficulty : U64,
    stage : U64,
    x : U64,
    left : Bool,
    frame : U64,
    lives : U64,
    prism : Bool,
    spark : Bool,
    bank : U64,
    pulse : Bool,
    stun : U64,
    turns : U64,
    phase : Str,
    path : Str,
    notice : Str,
    combo : U64,
    paused : Bool,
    show_help : Bool,
    drone_x : U64,
    drone_y : U64,
    drone_dir : Bool,
    drone_mode : U64,
    turret_cd : U64,
    circuit_open : Bool,
    breaker_hits : U64,
    boss_hp : U64,
    shield_ready : Bool,
    shield_on : Bool,
    overload : Bool,
    parries : U64,
    best_score : U64,
    cues : List(Str),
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

max_counter : U64
max_counter = 999999

max_notice_bytes : U64
max_notice_bytes = 80

max_cues_cap : U64
max_cues_cap = 8

max_path_bytes : U64
max_path_bytes = 120

max_turns_for_stage : U64 -> U64
max_turns_for_stage = |stage| if stage >= 4 { 140 } else { 100 }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| {
    # Escalation: each tower beats 60 ms faster; Overload shaves another 40 ms.
    # Freeze completely when paused, help is open, idle, or finished.
    base = if m.difficulty == 1 { 600 } else if m.difficulty == 3 { 300 } else { 420 }
    stage_drop = (clamp_u64(m.stage, 1, 4) - 1) * 60
    ov_drop = if m.overload { 40 } else { 0 }
    raw_ms = if base > stage_drop + ov_drop + 120 { base - stage_drop - ov_drop } else { 120 }
    active = m.turns > 0 and m.phase == "in_progress" and !m.paused and !m.show_help
    RocCap.beat_subscription(active, raw_ms)
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

stage_theme : U64 -> Str
stage_theme = |stage|
    if stage >= 4 {
        "ember"
    } else if stage == 3 {
        "moon"
    } else if stage == 2 {
        "frost"
    } else {
        "grove"
    }

stage_name : U64 -> Str
stage_name = |stage|
    if stage >= 4 {
        "Overload Core"
    } else if stage == 3 {
        "Arc Spire"
    } else if stage == 2 {
        "Relay Hall"
    } else {
        "Entry Vault"
    }

# Canonical key normalization; aliases never pollute VV1 replay snapshots.
norm : Str -> Str
norm = |raw| {
    key = RocText.trim(raw)
    lo = RocText.lowercase(key)
    if lo == "left" or key == "A" {
        "a"
    } else if lo == "right" or key == "D" {
        "d"
    } else if lo == "jump" or lo == "up" or key == "W" or lo == "space" {
        "w"
    } else if lo == "wait" or lo == "down" or key == "S" {
        "s"
    } else if lo == "pulse" or lo == "fire" or key == "X" {
        "x"
    } else if lo == "skill" or lo == "difficulty" or key == "V" {
        "v"
    } else if lo == "restart" or lo == "reset" or lo == "[restart]" or key == "R" {
        "reset"
    } else if lo == "pause" or lo == "[pause]" or key == "P" {
        "p"
    } else if lo == "resume" or lo == "[resume]" {
        "resume"
    } else if lo == "help" or lo == "[help]" or key == "H" {
        "h"
    } else if lo == "escape" or lo == "esc" {
        "esc"
    } else if lo == "shield" or lo == "[shield]" or key == "Q" {
        "q"
    } else if lo == "overload" or lo == "[overload]" or key == "E" {
        "e"
    } else if lo == "breaker" or lo == "[breaker]" or key == "B" {
        "b"
    } else if lo == "hint" or lo == "[hint]" or key == "I" {
        "i"
    } else if lo == "challenge" or lo == "[challenge]" or key == "C" {
        "c"
    } else if lo == "next" or lo == "[next]" or lo == "enter" or key == "N" {
        "n"
    } else {
        key
    }
}

drone_spawn : U64 -> { x : U64, y : U64 }
drone_spawn = |stage|
    if stage >= 4 {
        { x: 13, y: 2 }
    } else if stage == 3 {
        { x: 14, y: 2 }
    } else if stage == 2 {
        { x: 13, y: 2 }
    } else {
        { x: 15, y: 2 }
    }

breaker_col : U64 -> U64
breaker_col = |stage|
    if stage >= 4 {
        7
    } else if stage == 3 {
        11
    } else if stage == 2 {
        10
    } else {
        1
    }

has_breaker : U64 -> Bool
has_breaker = |stage| stage >= 2

has_turret : U64 -> Bool
has_turret = |stage| stage >= 3

init_stage_4 : Model -> Model
init_stage_4 = |m| {
    sp = drone_spawn(4)
    {
        ..init(m.seed),
        difficulty: m.difficulty,
        stage: 4,
        best_score: RocNum.max_u64(m.best_score, score(m)),
        drone_x: sp.x,
        drone_y: sp.y,
        drone_mode: 1,
        turret_cd: 2,
        boss_hp: 3,
        notice: "OVERLOAD CORE! Flip = (B) or EMP (X) to crack Core!",
        cues: add_cue([], "boss"),
    }
}

hint_text : Model -> Str
hint_text = |m|
    if m.paused {
        "Paused — press P or Esc to resume."
    } else if m.phase == "won" and m.stage < 4 {
        "Won! Press N or C for Tower 4: Overload Core!"
    } else if m.phase != "in_progress" {
        "Press R to retry or C for Tower 4 Core."
    } else if m.stage >= 4 and m.boss_hp > 0 {
        "Core HP ${m.boss_hp.to_str()}: hit B at = (col 7) or fire X near Core!"
    } else if !m.prism {
        "Jump 1 cell before ~ to grab *, opening exit H."
    } else if has_turret(m.stage) and !m.circuit_open and m.stun == 0 {
        "X stuns Sentry, Drone & Turret; B on = opens circuit!"
    } else {
        "Reach H! Q arms Phase Shield; E toggles Overload (2x)."
    }

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    raw = if List.len(Str.to_utf8(ev)) <= 512 { ev } else { "" }
    k = norm(raw)
    cleared = { ..m, cues: [] }
    if k == "reset" {
        fresh = { ..init(m.seed), difficulty: m.difficulty, best_score: RocNum.max_u64(m.best_score, score(m)) }
        { ..fresh, cues: add_cue([], "menu") }
    } else if k == "h" or k == "?" {
        { ..cleared, show_help: !m.show_help, cues: add_cue([], "click") }
    } else if k == "esc" {
        if m.show_help {
            { ..cleared, show_help: Bool.False, cues: add_cue([], "click") }
        } else if m.phase == "in_progress" {
            next_p = !m.paused
            { ..cleared, paused: next_p, notice: if next_p { "PAUSED — P or Esc to resume" } else { "RESUMED" }, cues: add_cue([], "menu") }
        } else {
            cleared
        }
    } else if k == "p" {
        if m.phase == "in_progress" {
            next_p = !m.paused
            { ..cleared, paused: next_p, show_help: Bool.False, notice: if next_p { "PAUSED — P or Esc to resume" } else { "RESUMED" }, cues: add_cue([], "menu") }
        } else {
            cleared
        }
    } else if k == "resume" {
        if m.paused or m.show_help {
            { ..cleared, paused: Bool.False, show_help: Bool.False, notice: "RESUMED", cues: add_cue([], "menu") }
        } else {
            cleared
        }
    } else if k == "i" {
        { ..cleared, notice: hint_text(m), cues: add_cue([], "click") }
    } else if m.show_help or m.paused {
        cleared
    } else if k == "c" and (m.phase != "in_progress" or m.turns == 0) {
        init_stage_4(cleared)
    } else if k == "n" and m.phase == "won" and m.stage < 4 {
        init_stage_4(cleared)
    } else if m.phase != "in_progress" {
        cleared
    } else if m.turns > 0 and RocCap.is_beat(raw) {
        step(cleared, if m.frame == 0 { "s" } else if m.left { "a" } else { "d" })
    } else if k == "v" and m.path == "" {
        { ..cleared, difficulty: 1 + m.difficulty % 3, cues: add_cue([], "click") }
    } else if k == "q" {
        if m.shield_ready and !m.shield_on {
            { ..cleared, shield_ready: Bool.False, shield_on: Bool.True, notice: "Phase Shield ARMED! Next hit parried.", cues: add_cue([], "powerup") }
        } else if m.shield_on {
            { ..cleared, notice: "Phase Shield already active.", cues: add_cue([], "click") }
        } else {
            { ..cleared, notice: "Phase Shield spent (recharge with + or pulse saved).", cues: add_cue([], "invalid") }
        }
    } else if k == "e" {
        next_ov = !m.overload
        {
            ..cleared,
            overload: next_ov,
            drone_mode: if next_ov { 2 } else { m.drone_mode },
            notice: if next_ov { "OVERLOAD ON: 2x pickup bonus, Drone hunting!" } else { "Overload OFF: standard clock." },
            cues: add_cue([], if next_ov { "alarm" } else { "click" }),
        }
    } else if k == "b" {
        if has_breaker(m.stage) and !m.circuit_open and m.frame == 0 and m.x >= breaker_col(m.stage) - 1 and m.x <= breaker_col(m.stage) + 1 {
            dmg = if m.stage >= 4 and m.boss_hp > 0 { 1 } else { 0 }
            next_boss = m.boss_hp - dmg
            msg =
                if dmg > 0 and next_boss == 0 {
                    "CORE CRACKED! Exit H unlocked!"
                } else if dmg > 0 {
                    "BREAKER FLIPPED! Core HP ${next_boss.to_str()}/3"
                } else {
                    "BREAKER FLIPPED! Turret & Drone offline +40"
                }
            {
                ..cleared,
                circuit_open: Bool.True,
                breaker_hits: m.breaker_hits + 1,
                boss_hp: next_boss,
                drone_mode: 0,
                turret_cd: 0,
                bank: m.bank + 40,
                notice: msg,
                cues: add_cue([], "powerup"),
            }
        } else {
            { ..cleared, notice: "Stand on = (breaker) and press B.", cues: add_cue([], "invalid") }
        }
    } else {
        step(cleared, k)
    }
}

# --- adaptive music & declarative scene --------------------------------------

music_mml : Model -> Str
music_mml = |m|
    if m.stage >= 4 and m.boss_hp > 0 {
        "t182 v12 o3 l16 e b e o4 c o3 e b e g e b e o4 c o3 e g# e f c f o4 d- o3 f c f a"
    } else if m.overload {
        "t168 v12 o4 l16 c g o5 c o4 g e g o5 c o4 g d a o5 d o4 a f# a o5 d o4 a"
    } else if m.stage == 3 {
        "t154 v11 o4 l8 a e b e o5 c o4 b a g f c a g e b g e"
    } else if m.stage == 2 {
        "t142 v11 o4 l8 d f# a o5 d o4 b g d g c e g o5 c o4 a f# d f#"
    } else {
        "t130 v11 o4 l8 c e g e a e g e f a o5 c o4 a g b g e"
    }

intensity_json : Model -> Str
intensity_json = |m|
    if m.stage >= 4 and m.boss_hp > 0 {
        "0.92"
    } else if m.overload or m.lives <= 1 {
        "0.80"
    } else if m.stage == 3 {
        "0.68"
    } else if m.stage == 2 {
        "0.48"
    } else if m.turns > 0 {
        "0.32"
    } else {
        "0.16"
    }

scene_row : Model, U64 -> Str
scene_row = |m, y| {
    cells = List.map_with_index(List.repeat("", 18), |_z, x|
        if y == 0 {
            if pit(m.stage, x) {
                "~"
            } else if has_breaker(m.stage) and x == breaker_col(m.stage) {
                if m.circuit_open { "." } else { "=" }
            } else {
                "#"
            }
        } else if x == 17 and y == 1 {
            if exit_open(m) { "H" } else { "h" }
        } else {
            " "
        })
    Str.join_with(cells, "")
}

scene_json : Model -> RocJson
scene_json = |m| {
    # 18x5 grid matching the board: screen row r = 4 - world y.
    rows = List.map_with_index(List.repeat("", 5), |_z, r| scene_row(m, 4 - r))
    colors = RocJson.Object([
        { key: "#", value: RocJson.String("#494265") },
        { key: "~", value: RocJson.String("#ff725c") },
        { key: "=", value: RocJson.String("#5bbaf8") },
        { key: ".", value: RocJson.String("#35d6bd") },
        { key: "h", value: RocJson.String("#837a9c") },
        { key: "H", value: RocJson.String("#6ab844") },
    ])
    layer = RocJson.Object([
        { key: "name", value: RocJson.String("vault") },
        { key: "w", value: RocJson.Number("18") },
        { key: "h", value: RocJson.Number("5") },
        { key: "cells", value: RocJson.Array(List.map(rows, |r| RocJson.String(r))) },
        { key: "tileColors", value: colors },
    ])
    py = 4 - height(m.frame)
    player_ent = RocJson.Object([
        { key: "id", value: RocJson.String("player") },
        { key: "kind", value: RocJson.String("player") },
        { key: "role", value: RocJson.String("player") },
        { key: "x", value: RocJson.Number(m.x.to_str()) },
        { key: "y", value: RocJson.Number(py.to_str()) },
        { key: "dir", value: RocJson.Number(if m.left { "-1" } else { "1" }) },
        { key: "shield", value: RocJson.Bool(m.shield_on) },
        { key: "tint", value: RocJson.String(if m.overload { "#ff8837" } else { "#5bbaf8" }) },
    ])
    sentry_y = 4 - clamp_u64(sentry(m, m.turns), 0, 4)
    sentry_ent = RocJson.Object([
        { key: "id", value: RocJson.String("sentry") },
        { key: "kind", value: RocJson.String("wasp") },
        { key: "role", value: RocJson.String("hazard") },
        { key: "x", value: RocJson.Number("9") },
        { key: "y", value: RocJson.Number(sentry_y.to_str()) },
        { key: "telegraph", value: RocJson.Number(if m.stun == 0 { "1" } else { "0" }) },
        { key: "tint", value: RocJson.String(if m.stun > 0 { "#5bbaf8" } else { "#ff725c" }) },
    ])
    drone_ent = RocJson.Object([
        { key: "id", value: RocJson.String("spark-drone") },
        { key: "kind", value: RocJson.String("drone") },
        { key: "role", value: RocJson.String("enemy") },
        { key: "x", value: RocJson.Number(m.drone_x.to_str()) },
        { key: "y", value: RocJson.Number((4 - clamp_u64(m.drone_y, 1, 4)).to_str()) },
        { key: "angry", value: RocJson.Bool(m.drone_mode >= 2 and !m.circuit_open and m.stun == 0) },
        { key: "telegraph", value: RocJson.Number(if m.drone_mode >= 1 and !m.circuit_open and m.stun == 0 { "1" } else { "0" }) },
        { key: "tint", value: RocJson.String(if m.stun > 0 or m.circuit_open { "#9dacc2" } else if m.drone_mode >= 2 { "#ff7ca6" } else { "#ffc94c" }) },
    ])
    pick_prism =
        if !m.prism {
            [RocJson.Object([
                { key: "id", value: RocJson.String("prism") },
                { key: "kind", value: RocJson.String("pickup") },
                { key: "role", value: RocJson.String("pickup") },
                { key: "x", value: RocJson.Number((first_gap(m.stage) + 1).to_str()) },
                { key: "y", value: RocJson.Number("0") },
                { key: "tint", value: RocJson.String("#ffc94c") },
            ])]
        } else {
            []
        }
    pick_spark =
        if !m.spark {
            [RocJson.Object([
                { key: "id", value: RocJson.String("spark") },
                { key: "kind", value: RocJson.String("pickup") },
                { key: "role", value: RocJson.String("pickup") },
                { key: "x", value: RocJson.Number((last_gap(m.stage) + 1).to_str()) },
                { key: "y", value: RocJson.Number("0") },
                { key: "tint", value: RocJson.String("#fff191") },
            ])]
        } else {
            []
        }
    turret_ents =
        if has_turret(m.stage) {
            [RocJson.Object([
                { key: "id", value: RocJson.String("arc-turret") },
                { key: "kind", value: RocJson.String("flagship") },
                { key: "role", value: RocJson.String("enemy") },
                { key: "x", value: RocJson.Number("16") },
                { key: "y", value: RocJson.Number("1") },
                { key: "telegraph", value: RocJson.Number(if m.turret_cd == 1 and !m.circuit_open and m.stun == 0 { "1" } else { "0" }) },
                { key: "tint", value: RocJson.String(if m.stun > 0 or m.circuit_open { "#9dacc2" } else { "#d497ff" }) },
            ])]
        } else {
            []
        }
    boss_ents =
        if m.stage >= 4 and m.boss_hp > 0 {
            [RocJson.Object([
                { key: "id", value: RocJson.String("volt-core") },
                { key: "kind", value: RocJson.String("boss") },
                { key: "role", value: RocJson.String("boss") },
                { key: "x", value: RocJson.Number("15") },
                { key: "y", value: RocJson.Number("1") },
                { key: "w", value: RocJson.Number("1.6") },
                { key: "h", value: RocJson.Number("1.6") },
                { key: "hp", value: RocJson.Number(m.boss_hp.to_str()) },
                { key: "maxHp", value: RocJson.Number("3") },
                { key: "angry", value: RocJson.Bool(m.boss_hp <= 1) },
            ])]
        } else {
            []
        }
    all_entities = List.concat(
        List.concat([player_ent, sentry_ent, drone_ent], List.concat(pick_prism, pick_spark)),
        List.concat(turret_ents, boss_ents),
    )
    emp_beams =
        if m.stun > 0 {
            [RocJson.Object([
                { key: "x", value: RocJson.Number("0") },
                { key: "y", value: RocJson.Number("0") },
                { key: "w", value: RocJson.Number("18") },
                { key: "h", value: RocJson.Number("5") },
                { key: "color", value: RocJson.String("#35d6bd") },
                { key: "alpha", value: RocJson.Number("0.18") },
                { key: "kind", value: RocJson.String("glow") },
            ])]
        } else if has_turret(m.stage) and m.turret_cd == 2 and !m.circuit_open {
            [RocJson.Object([
                { key: "x", value: RocJson.Number("16") },
                { key: "y", value: RocJson.Number("1") },
                { key: "w", value: RocJson.Number("0.8") },
                { key: "h", value: RocJson.Number("3") },
                { key: "color", value: RocJson.String("#ff7ca6") },
                { key: "alpha", value: RocJson.Number("0.55") },
                { key: "kind", value: RocJson.String("beam") },
            ])]
        } else {
            []
        }
    hud_fields =
        if m.stage >= 4 and m.boss_hp > 0 {
            [
                { key: "bossHp", value: RocJson.Number(m.boss_hp.to_str()) },
                { key: "bossMaxHp", value: RocJson.Number("3") },
                { key: "bossLabel", value: RocJson.String("VOLT CORE") },
            ]
        } else {
            []
        }
    RocJson.Object([
        { key: "w", value: RocJson.Number("18") },
        { key: "h", value: RocJson.Number("5") },
        { key: "stage", value: RocJson.String(stage_name(m.stage)) },
        { key: "theme", value: RocJson.String(stage_theme(m.stage)) },
        { key: "layers", value: RocJson.Array([layer]) },
        { key: "entities", value: RocJson.Array(all_entities) },
        { key: "beams", value: RocJson.Array(emp_beams) },
        { key: "hud", value: RocJson.Object(hud_fields) },
    ])
}

records : Model -> Str
records = |m| {
    pts = score(m)
    mml = music_mml(m)
    is_boss = m.stage >= 4 and m.boss_hp > 0
    cues_json = RocJson.Array(List.map(m.cues, |c| RocJson.String(sanitize_str(c, 24))))
    summary = sanitize_str("Volt Vault ${m.phase} on ${level(m)}, ${pts.to_str()} points", 120)
    encode_or_fallback(
        RocJson.Object([
            { key: "seat", value: RocJson.Number("1") },
            { key: "humans", value: RocJson.Number("1") },
            { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
            { key: "cpu", value: RocJson.Bool(Bool.False) },
            { key: "score", value: RocJson.Number(pts.to_str()) },
            { key: "p1", value: RocJson.Number(pts.to_str()) },
            { key: "turns", value: RocJson.Number(m.turns.to_str()) },
            { key: "stage", value: RocJson.Number(m.stage.to_str()) },
            { key: "combo", value: RocJson.Number(m.combo.to_str()) },
            { key: "lives", value: RocJson.Number(m.lives.to_str()) },
            { key: "paused", value: RocJson.Bool(m.paused) },
            { key: "help", value: RocJson.Bool(m.show_help) },
            { key: "phase", value: RocJson.String(if m.paused { "paused" } else { m.phase }) },
            { key: "boss", value: RocJson.Bool(is_boss) },
            { key: "overload", value: RocJson.Bool(m.overload) },
            { key: "shield", value: RocJson.Bool(m.shield_on) },
            { key: "circuit_open", value: RocJson.Bool(m.circuit_open) },
            { key: "audio_cues", value: cues_json },
            { key: "cues", value: cues_json },
            { key: "mml", value: RocJson.String(mml) },
            {
                key: "music",
                value: RocJson.Object([
                    { key: "theme", value: RocJson.String("arcade") },
                    { key: "boss", value: RocJson.Bool(is_boss) },
                    { key: "intensity", value: RocJson.Number(intensity_json(m)) },
                    { key: "mml", value: RocJson.String(mml) },
                ]),
            },
            { key: "scene", value: scene_json(m) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("volt-vault") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
                    { key: "score", value: RocJson.Number(pts.to_str()) },
                    { key: "outcome", value: RocJson.String(m.phase) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
        "{\"seat\":1,\"p1\":0,\"score\":0}",
    )
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# --- snapshot & hardened overflow-safe restore -------------------------------

snapshot_body : Model -> Str
snapshot_body = |m|
    if m.stage <= 3 and !m.paused and !m.show_help and !m.overload and !m.shield_on and m.shield_ready and !m.circuit_open and m.parries == 0 and m.breaker_hits == 0 and m.best_score == 0 {
        # Compact canonical VV1 replay snapshot for classic runs.
        "VV1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"
    } else {
        encode_or_fallback(
            RocJson.Object([
                { key: "v", value: RocJson.Number("1") },
                { key: "seed", value: RocJson.Number(m.seed.to_str()) },
                { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
                { key: "stage", value: RocJson.Number(m.stage.to_str()) },
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "left", value: RocJson.Bool(m.left) },
                { key: "frame", value: RocJson.Number(m.frame.to_str()) },
                { key: "lives", value: RocJson.Number(m.lives.to_str()) },
                { key: "prism", value: RocJson.Bool(m.prism) },
                { key: "spark", value: RocJson.Bool(m.spark) },
                { key: "bank", value: RocJson.Number(m.bank.to_str()) },
                { key: "pulse", value: RocJson.Bool(m.pulse) },
                { key: "stun", value: RocJson.Number(m.stun.to_str()) },
                { key: "turns", value: RocJson.Number(m.turns.to_str()) },
                { key: "phase", value: RocJson.String(sanitize_str(m.phase, 16)) },
                { key: "path", value: RocJson.String(sanitize_str(m.path, max_path_bytes)) },
                { key: "notice", value: RocJson.String(sanitize_str(m.notice, max_notice_bytes)) },
                { key: "combo", value: RocJson.Number(m.combo.to_str()) },
                { key: "paused", value: RocJson.Bool(m.paused) },
                { key: "show_help", value: RocJson.Bool(m.show_help) },
                { key: "drone_x", value: RocJson.Number(m.drone_x.to_str()) },
                { key: "drone_y", value: RocJson.Number(m.drone_y.to_str()) },
                { key: "drone_dir", value: RocJson.Bool(m.drone_dir) },
                { key: "drone_mode", value: RocJson.Number(m.drone_mode.to_str()) },
                { key: "turret_cd", value: RocJson.Number(m.turret_cd.to_str()) },
                { key: "circuit_open", value: RocJson.Bool(m.circuit_open) },
                { key: "breaker_hits", value: RocJson.Number(m.breaker_hits.to_str()) },
                { key: "boss_hp", value: RocJson.Number(m.boss_hp.to_str()) },
                { key: "shield_ready", value: RocJson.Bool(m.shield_ready) },
                { key: "shield_on", value: RocJson.Bool(m.shield_on) },
                { key: "overload", value: RocJson.Bool(m.overload) },
                { key: "parries", value: RocJson.Number(m.parries.to_str()) },
                { key: "best_score", value: RocJson.Number(m.best_score.to_str()) },
            ]),
            "",
        )
    }

digit : List(U8), U64 -> U64
digit = |bytes, offset| {
    b = RocText.byte_at(bytes, offset)
    if b >= 48 and b <= 57 { b.to_u64() - 48 } else { 0 }
}

restore_json : Str -> Model
restore_json = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if safe_num_field(doc, "v", 0) != 1 {
                init(0)
            } else {
                stage = clamp_u64(safe_num_field(doc, "stage", 1), 1, 4)
                lives = clamp_u64(safe_num_field(doc, "lives", 3), 0, 5)
                turns_cap = max_turns_for_stage(stage)
                turns = clamp_u64(safe_num_field(doc, "turns", 0), 0, turns_cap)
                raw_phase = RocJson.get_string_or(doc, "phase", "in_progress")
                phase_norm =
                    if raw_phase == "won" or raw_phase == "lost" {
                        raw_phase
                    } else {
                        "in_progress"
                    }
                # Enforce lives == 0 or turns >= cap never stays in playing state.
                phase =
                    if lives == 0 or (phase_norm == "in_progress" and turns >= turns_cap) {
                        "lost"
                    } else {
                        phase_norm
                    }
                paused = if phase == "in_progress" { RocJson.get_bool_or(doc, "paused", Bool.False) } else { Bool.False }
                {
                    seed: safe_num_field(doc, "seed", 0) % 8,
                    difficulty: clamp_u64(safe_num_field(doc, "difficulty", 2), 1, 3),
                    stage: stage,
                    x: clamp_u64(safe_num_field(doc, "x", 0), 0, 17),
                    left: RocJson.get_bool_or(doc, "left", Bool.False),
                    frame: clamp_u64(safe_num_field(doc, "frame", 0), 0, 3),
                    lives: lives,
                    prism: RocJson.get_bool_or(doc, "prism", Bool.False),
                    spark: RocJson.get_bool_or(doc, "spark", Bool.False),
                    bank: clamp_u64(safe_num_field(doc, "bank", 0), 0, max_counter),
                    pulse: RocJson.get_bool_or(doc, "pulse", Bool.True),
                    stun: clamp_u64(safe_num_field(doc, "stun", 0), 0, 3),
                    turns: turns,
                    phase: phase,
                    path: sanitize_str(RocJson.get_string_or(doc, "path", ""), max_path_bytes),
                    notice: sanitize_str(RocJson.get_string_or(doc, "notice", ""), max_notice_bytes),
                    combo: clamp_u64(safe_num_field(doc, "combo", 0), 0, 64),
                    paused: paused,
                    show_help: RocJson.get_bool_or(doc, "show_help", Bool.False),
                    drone_x: clamp_u64(safe_num_field(doc, "drone_x", 15), 10, 16),
                    drone_y: clamp_u64(safe_num_field(doc, "drone_y", 2), 1, 4),
                    drone_dir: RocJson.get_bool_or(doc, "drone_dir", Bool.True),
                    drone_mode: clamp_u64(safe_num_field(doc, "drone_mode", 0), 0, 2),
                    turret_cd: clamp_u64(safe_num_field(doc, "turret_cd", 0), 0, 2),
                    circuit_open: RocJson.get_bool_or(doc, "circuit_open", Bool.False),
                    breaker_hits: clamp_u64(safe_num_field(doc, "breaker_hits", 0), 0, 10),
                    boss_hp: clamp_u64(safe_num_field(doc, "boss_hp", if stage >= 4 { 3 } else { 0 }), 0, 3),
                    shield_ready: RocJson.get_bool_or(doc, "shield_ready", Bool.True),
                    shield_on: RocJson.get_bool_or(doc, "shield_on", Bool.False),
                    overload: RocJson.get_bool_or(doc, "overload", Bool.False),
                    parries: clamp_u64(safe_num_field(doc, "parries", 0), 0, max_counter),
                    best_score: clamp_u64(safe_num_field(doc, "best_score", 0), 0, max_counter),
                    cues: [],
                }
            }
    }

restore_body : Str -> Model
restore_body = |text|
    if Str.starts_with(text, "{") {
        restore_json(text)
    } else {
        bytes = Str.to_utf8(text)
        if List.len(bytes) < 5 or List.len(bytes) > 105 or RocText.byte_at(bytes, 0) != 86 or RocText.byte_at(bytes, 1) != 86 or RocText.byte_at(bytes, 2) != 49 {
            init(0)
        } else {
            s_byte = RocText.byte_at(bytes, 3)
            d_byte = RocText.byte_at(bytes, 4)
            if s_byte < 48 or s_byte > 55 or d_byte < 49 or d_byte > 51 {
                init(0)
            } else {
                start = init(digit(bytes, 3))
                difficulty = digit(bytes, 4)
                replay = play({ ..start, difficulty: difficulty }, RocText.text_of(List.drop_first(bytes, 5)))
                canon = { ..replay, cues: [] }
                legacy_vv1 = "VV1${canon.seed.to_str()}${canon.difficulty.to_str()}${canon.path}"
                if legacy_vv1 == text { canon } else { init(0) }
            }
        }
    }

## The last frame's audio cues ride along in the snapshot, so a world host
## that restores the snapshot publishes the same records (#32066). Older
## snapshots without them restore as before.
snapshot : Model -> Str
snapshot = |model| RocJson.with_field(snapshot_body(model), "audio_cues", RocJson.from_strings(model.cues))

restore : Str -> Model
restore = |text| {
    model = restore_body(text)
    kept = match RocJson.decode(text) {
        Ok(doc) => RocJson.get_strings_or(doc, "audio_cues", model.cues)
        Err(_) => model.cues
    }
    restored = { ..model, cues: kept }
    # A refused snapshot restores the fresh game as it is.
    if snapshot(restored) == text { restored } else { model }
}


# --- core world & AI state machines ------------------------------------------

init : U64 -> Model
init = |seed| {
    sp = drone_spawn(1)
    {
        seed: seed % 8,
        difficulty: 2,
        stage: 1,
        x: 0,
        left: Bool.False,
        frame: 0,
        lives: 3,
        prism: Bool.False,
        spark: Bool.False,
        bank: 0,
        pulse: Bool.True,
        stun: 0,
        turns: 0,
        phase: "in_progress",
        path: "",
        notice: "",
        combo: 0,
        paused: Bool.False,
        show_help: Bool.False,
        drone_x: sp.x,
        drone_y: sp.y,
        drone_dir: Bool.True,
        drone_mode: 0,
        turret_cd: 0,
        circuit_open: Bool.False,
        breaker_hits: 0,
        boss_hp: 0,
        shield_ready: Bool.True,
        shield_on: Bool.False,
        overload: Bool.False,
        parries: 0,
        best_score: 0,
        cues: [],
    }
}

first_gap : U64 -> U64
first_gap = |stage| if stage == 1 { 3 } else if stage == 2 { 4 } else if stage >= 4 { 3 } else { 2 }

last_gap : U64 -> U64
last_gap = |stage| if stage == 2 { 11 } else { 12 }

pit : U64, U64 -> Bool
pit = |stage, x| {
    a = first_gap(stage)
    b = last_gap(stage)
    width = if stage == 1 { 2 } else { 3 }
    (x >= a and x < a + width) or (x >= b and x < b + width)
}

exit_open : Model -> Bool
exit_open = |m| m.prism and (m.stage < 4 or m.boss_hp == 0)

height : U64 -> U64
height = |frame| if frame == 0 { 1 } else if frame == 2 { 4 } else { 3 }

# Easy spends six beats above the floor. Hard repeatedly sweeps the lower two.
sentry : Model, U64 -> U64
sentry = |m, t| {
    now = t + m.seed + m.stage
    p = now % 8
    if m.difficulty == 1 {
        if p < 4 { p + 1 } else { 8 - p }
    } else if m.difficulty == 2 {
        if now % 4 == 3 { 2 } else { 1 + now % 4 }
    } else {
        1 + now % 2
    }
}

# Spark-Drone AI:
#   mode 0 = patrol (sweeps cols 11..16 at y=2)
#   mode 1 = alert  (triggered by prism, Overload, or x >= 9)
#   mode 2 = chase  (tracks player x horizontally and swoops down to y=1)
step_drone_ai : Model, U64, Bool, U64, U64 -> { x : U64, y : U64, dir : Bool, mode : U64 }
step_drone_ai = |m, player_x, has_prism, next_stun, next_turns|
    if next_stun > 0 or m.circuit_open {
        { x: m.drone_x, y: m.drone_y, dir: m.drone_dir, mode: 0 }
    } else {
        next_mode =
            if m.overload or m.stage >= 4 or (m.stage >= 2 and has_prism and player_x >= 10 and m.difficulty == 3) {
                2
            } else if has_prism or player_x >= 9 or m.stage >= 2 {
                1
            } else {
                0
            }
        min_x = if next_mode == 2 { 10 } else { 11 }
        max_x = 16
        move_now = next_mode == 2 or next_turns % 2 == 0
        next_x =
            if !move_now {
                m.drone_x
            } else if next_mode == 2 {
                if player_x < m.drone_x and m.drone_x > min_x {
                    m.drone_x - 1
                } else if player_x > m.drone_x and m.drone_x < max_x {
                    m.drone_x + 1
                } else {
                    m.drone_x
                }
            } else if m.drone_dir {
                if m.drone_x > min_x { m.drone_x - 1 } else { m.drone_x + 1 }
            } else {
                if m.drone_x < max_x { m.drone_x + 1 } else { m.drone_x - 1 }
            }
        next_dir =
            if next_x <= min_x {
                Bool.False
            } else if next_x >= max_x {
                Bool.True
            } else {
                m.drone_dir
            }
        # Hover at y=2 in patrol/alert (duck under or vault over); swoop to y=1 in chase mode!
        next_y =
            if next_mode == 2 and next_turns % 2 == 1 and RocNum.abs_diff(next_x, player_x) <= 2 {
                1
            } else {
                2
            }
        { x: next_x, y: next_y, dir: next_dir, mode: next_mode }
    }

step_turret_ai : Model, U64, Bool -> U64
step_turret_ai = |m, next_stun, has_prism|
    if !has_turret(m.stage) or next_stun > 0 or m.circuit_open {
        0
    } else if has_prism or m.overload or m.stage >= 4 {
        # Cycles 0 (idle) -> 1 (telegraph) -> 2 (beam active)
        (m.turret_cd + 1) % 3
    } else {
        (m.turret_cd + 1) % 4
    }

reenter : Model -> Model
reenter = |m| {
    sp = drone_spawn(m.stage)
    {
        ..m,
        x: 0,
        frame: 0,
        left: Bool.False,
        prism: Bool.False,
        spark: Bool.False,
        pulse: Bool.True,
        stun: 0,
        drone_x: sp.x,
        drone_y: sp.y,
        drone_dir: Bool.True,
        drone_mode: if m.stage >= 4 or m.overload { 2 } else { 0 },
        turret_cd: 0,
        circuit_open: Bool.False,
        shield_on: Bool.False,
    }
}

advance : Model, Str -> Model
advance = |m, key| {
    walk = key == "a" or key == "d" or key == "w"
    left = if key == "a" { Bool.True } else if key == "d" { Bool.False } else { m.left }
    x =
        if !walk {
            m.x
        } else if left and m.x > 0 {
            m.x - 1
        } else if !left and m.x < 17 {
            m.x + 1
        } else {
            m.x
        }
    frame = if key == "w" or (key == "x" and m.frame != 0) { 1 } else if m.frame == 0 { 0 } else { (m.frame + 1) % 4 }
    y = height(frame)
    turns = m.turns + 1
    stun_pre = if key == "x" { 3 } else { m.stun }
    next_stun = if stun_pre > 0 { stun_pre - 1 } else { 0 }
    # Tower 4: firing EMP pulse while near Core (x >= 11) damages Volt Core!
    core_hit_pulse = key == "x" and m.stage >= 4 and m.boss_hp > 0 and x >= 11
    next_boss_hp = if core_hit_pulse { m.boss_hp - 1 } else { m.boss_hp }
    # Tower 4: ambient Core power recharges EMP capacitor once the stun window clears.
    emp_recharged = m.stage >= 4 and next_boss_hp > 0 and stun_pre == 1 and !m.pulse and key != "x"
    pulse_after = (m.pulse and key != "x") or emp_recharged
    got_prism = !m.prism and x == first_gap(m.stage) + 1 and y == 4
    got_spark = !m.spark and x == last_gap(m.stage) + 1 and y == 4
    prism = m.prism or got_prism
    spark = m.spark or got_spark
    # Advance AI agents
    d_next = step_drone_ai(m, x, prism, stun_pre, turns)
    t_next = step_turret_ai(m, stun_pre, prism)
    # Hazards
    hit_sentry = x == 9 and stun_pre == 0 and (y == sentry(m, m.turns) or y == sentry(m, turns))
    hit_drone = stun_pre == 0 and !m.circuit_open and x == d_next.x and y == d_next.y
    hit_turret = has_turret(m.stage) and stun_pre == 0 and !m.circuit_open and t_next == 2 and x == 16 and y <= 3 and y >= 1
    hit_enemy = hit_sentry or hit_drone or hit_turret
    fell = frame == 0 and pit(m.stage, x)
    # Phase Shield parries one enemy zap (sentry/drone/turret), never a pit!
    parried = hit_enemy and !fell and m.shield_on
    shield_after = if parried { Bool.False } else { m.shield_on }
    shield_recharge = if got_spark { Bool.True } else { m.shield_ready }
    # Combo & Overload 2x pickup bonus
    picked = (if got_prism { 1 } else { 0 }) + (if got_spark { 1 } else { 0 })
    combo = m.combo + picked
    mult = if m.overload { 2 } else { 1 }
    bonus = (if picked == 0 { 0 } else { 25 * combo * mult }) + (if parried { 35 } else { 0 })
    # Audio cues
    c0 = []
    c1 = if key == "w" { add_cue(c0, "jump") } else { c0 }
    c2 = if key == "x" { add_cue(c1, "laser") } else { c1 }
    c3 = if got_prism { add_cue(c2, "pickup") } else { c2 }
    c4 = if got_spark { add_cue(c3, "coin") } else { c3 }
    c5 = if parried { add_cue(c4, "parry") } else { c4 }
    c6 = if core_hit_pulse { add_cue(c5, "hit") } else { c5 }
    c7 = if emp_recharged { add_cue(c6, "powerup") } else { c6 }
    notice =
        if parried {
            "PHASE PARRY! +35 pts, shield blocked zap!"
        } else if core_hit_pulse and next_boss_hp == 0 {
            "VOLT CORE SHATTERED! Exit H open!"
        } else if core_hit_pulse {
            "EMP HIT CORE! HP ${next_boss_hp.to_str()}/3"
        } else if got_prism {
            "Prism! Combo x${combo.to_str()} +${bonus.to_str()}"
        } else if got_spark {
            "Spark! Combo x${combo.to_str()} +${bonus.to_str()}"
        } else if emp_recharged {
            "EMP RECHARGED! Fire X near Core!"
        } else if key == "x" and m.frame != 0 {
            "Pulse jump! Sentry stunned!"
        } else if key == "x" {
            "Pulse fired: sentry stunned!"
        } else if x == 17 and frame == 0 and !prism {
            "Exit locked: fetch the prism * first!"
        } else if x == 17 and frame == 0 and m.stage >= 4 and next_boss_hp > 0 {
            "Exit locked: crack the Volt Core (${next_boss_hp.to_str()} HP)!"
        } else if key == "s" {
            m.notice
        } else {
            ""
        }
    moved = {
        ..m,
        x: x,
        left: left,
        frame: frame,
        prism: prism,
        spark: spark,
        turns: turns,
        path: if List.len(Str.to_utf8(m.path)) < max_path_bytes { "${m.path}${key}" } else { m.path },
        pulse: pulse_after,
        stun: next_stun,
        bank: m.bank + bonus,
        combo: combo,
        notice: notice,
        drone_x: d_next.x,
        drone_y: d_next.y,
        drone_dir: d_next.dir,
        drone_mode: d_next.mode,
        turret_cd: t_next,
        boss_hp: next_boss_hp,
        shield_on: shield_after,
        shield_ready: shield_recharge,
        parries: m.parries + (if parried { 1 } else { 0 }),
        cues: c7,
    }
    if fell or (hit_enemy and !parried) {
        lives = m.lives - 1
        why =
            if fell {
                "You fell in the pit!"
            } else if hit_drone {
                "Spark-Drone caught you!"
            } else if hit_turret {
                "Arc-Turret beamed you!"
            } else {
                "Sentry zapped you!"
            }
        retry = {
            ..moved,
            lives: lives,
            combo: 0,
            notice: "${why} Combo lost.",
            cues: add_cue(c7, if lives == 0 { "loss" } else { "hurt" }),
        }
        if lives == 0 {
            { ..retry, phase: "lost", best_score: RocNum.max_u64(m.best_score, score(retry)) }
        } else {
            reenter(retry)
        }
    } else if x == 17 and frame == 0 and prism and (m.stage < 4 or next_boss_hp == 0) {
        base_award = 100 + 50 * m.stage + (if spark { 50 } else { 0 }) + (if moved.pulse { 25 } else { 0 })
        core_bonus = if m.stage >= 4 { 500 } else { 0 }
        award = base_award + core_bonus
        saved = if moved.pulse { " pulse saved!" } else { "" }
        charged = {
            ..moved,
            bank: moved.bank + award,
            shield_ready: if moved.pulse { Bool.True } else { moved.shield_ready },
            notice: "Tower ${m.stage.to_str()} charged! +${award.to_str()}${saved}",
            cues: add_cue(c7, if m.stage == 3 or m.stage >= 4 { "win" } else { "levelup" }),
        }
        if m.stage == 3 or m.stage >= 4 {
            { ..charged, phase: "won", best_score: RocNum.max_u64(m.best_score, score(charged)) }
        } else {
            reenter({ ..charged, stage: m.stage + 1 })
        }
    } else {
        moved
    }
}

step : Model, Str -> Model
step = |m, key|
    if key == "a" or key == "d" or key == "s" or (key == "w" and m.frame == 0) or (key == "x" and m.pulse) {
        next = advance(m, key)
        if next.turns >= max_turns_for_stage(next.stage) and next.phase == "in_progress" {
            { ..next, phase: "lost", best_score: RocNum.max_u64(next.best_score, score(next)), cues: add_cue(next.cues, "loss") }
        } else {
            next
        }
    } else {
        m
    }

score : Model -> U64
score = |m|
    if m.phase == "won" {
        cap = max_turns_for_stage(m.stage)
        time_bonus = if cap > m.turns { cap - m.turns } else { 0 }
        m.bank + 100 + m.lives * 10 + time_bonus
    } else {
        m.bank
    }

tile : Model, U64, U64 -> Str
tile = |m, x, y|
    if x == m.x and y == height(m.frame) {
        "@"
    } else if y == 0 {
        if pit(m.stage, x) {
            "~"
        } else if has_breaker(m.stage) and x == breaker_col(m.stage) and !m.circuit_open {
            "="
        } else {
            "#"
        }
    } else if x == 9 and y == sentry(m, m.turns) {
        if m.stun > 0 { "o" } else { "!" }
    } else if has_turret(m.stage) and x == 16 and y == 3 {
        if m.stun > 0 or m.circuit_open { "t" } else { "T" }
    } else if m.stage >= 4 and m.boss_hp > 0 and x == 15 and y == 2 {
        "C"
    } else if x == m.drone_x and y == m.drone_y {
        if m.stun > 0 or m.circuit_open { "q" } else { "d" }
    } else if x == 17 and y == 1 {
        if exit_open(m) { "H" } else { "h" }
    } else if !m.prism and x == first_gap(m.stage) + 1 and y == 4 {
        "*"
    } else if !m.spark and x == last_gap(m.stage) + 1 and y == 4 {
        "+"
    } else {
        " "
    }

help_view : Model -> Str
help_view = |m|
    Str.join_with([
        "VOLT VAULT — CONTROLS & LEGEND",
        "Tower ${m.stage.to_str()} (${stage_name(m.stage)}) | Skill: ${level(m)}",
        "Goal: grab * to open H, charge all 3 towers (N/C -> Tower 4 Core!)",
        "Controls: A/D Move | W Jump | S Wait | X Pulse/EMP",
        "  Q Phase Shield (blocks 1 zap) | E Overload (2x pts, angry AI)",
        "  B Breaker Switch (at =) | I Hint | V Skill (before start)",
        "  P/Esc Pause | H/? Help | R Restart | N/C Tower 4 Core",
        "Legend: @ You  # Floor  ~ Pit  * Prism  + Spark  = Breaker",
        "  h Locked  H Open  !/o Sentry  d/q Spark-Drone  T/t Turret  C Core",
        "Tactics: X in mid-air is a Pulse Jump; saving X earns +25.",
        "  Flip = (B) to shut down Drone/Turret (+40) & crack Core!",
        "Buttons: [Resume] [Hint] [Restart] [Help]",
        "Press H, ?, or Esc to close help.",
    ], "\n")

view : Model -> Str
view = |m|
    if m.show_help {
        help_view(m)
    } else {
        rows = List.map_with_index(List.repeat("", 5), |_z, row| {
            cells = List.map_with_index(List.repeat("", 18), |_v, x| tile(m, x, 4 - row))
            Str.join_with(cells, "")
        })
        board = Str.join_with(rows, "\n")
        aim = if m.left { "Left" } else { "Right" }
        pulse = if m.pulse { "ready" } else if m.stun > 0 { "stun ${m.stun.to_str()} left" } else { "spent" }
        prism = if m.prism { "yes" } else { "no" }
        spark = if m.spark { "yes" } else { "no" }
        sh = if m.shield_on { "ON" } else if m.shield_ready { "ready" } else { "spent" }
        ov = if m.overload { " ON" } else { "" }
        drone_lbl =
            if m.stun > 0 or m.circuit_open {
                "off"
            } else if m.drone_mode >= 2 {
                "CHASE"
            } else if m.drone_mode == 1 {
                "alert"
            } else {
                "patrol"
            }
        turns_cap = max_turns_for_stage(m.stage)
        time_left = if turns_cap > m.turns { turns_cap - m.turns } else { 0 }
        hint =
            if m.paused {
                "PAUSED — Press P or Esc to resume | H Help"
            } else if m.notice != "" and m.phase == "in_progress" {
                m.notice
            } else if m.phase == "won" and m.stage >= 4 {
                "CORE CLEARED! Score ${score(m).to_str()} Combo x${m.combo.to_str()} [R Restart]"
            } else if m.phase == "won" {
                "WIN! Three towers charged. Score ${score(m).to_str()}  Combo x${m.combo.to_str()}  [N Core]"
            } else if m.phase == "lost" and m.turns >= turns_cap {
                "Out of time on tower ${m.stage.to_str()}. Bank ${m.bank.to_str()} pts."
            } else if m.phase == "lost" {
                "Blackout on tower ${m.stage.to_str()}. Bank ${m.bank.to_str()} pts."
            } else if m.turns == 0 and m.stage >= 4 {
                "Goal: grab * & crack Volt Core (3 HP) in 140 turns; EMP recharges."
            } else if m.turns == 0 {
                "Goal: grab * to open H, charge all 3 towers in 100 turns."
            } else if m.prism {
                "Reach H. Catch + for 50 extra."
            } else if m.x > first_gap(m.stage) + 1 {
                "Prism missed: head back and jump the first gap."
            } else {
                "Jump one step before ~ for *."
            }
        buttons =
            if m.paused {
                "Buttons: [Resume] [Hint] [Restart] [Help]"
            } else if m.phase != "in_progress" {
                if m.phase == "won" and m.stage < 4 {
                    "Buttons: [N Next] [R Restart] [H Help]"
                } else {
                    "Buttons: [R Restart]"
                }
            } else if m.path == "" {
                "Buttons: [A Left] [D Right] [W Jump] [S Wait] [X Pulse] [V Skill] [P Pause] [H Help] [R Restart]"
            } else {
                "Buttons: [A Left] [D Right] [W Jump] [S Wait] [X Pulse] [P Pause] [H Help] [R Restart]"
            }
        stage_lbl = if m.stage >= 4 { "4/4 CORE" } else { "${m.stage.to_str()}/3" }
        core_lbl = if m.stage >= 4 and m.boss_hp > 0 { "  Core ${m.boss_hp.to_str()}/3" } else { "" }
        "VOLT VAULT  Tower ${stage_lbl}  ${level(m)}${ov}  ${score(m).to_str()} pts\n${board}\nLives ${m.lives.to_str()}  Time ${time_left.to_str()}  Aim ${aim}  Combo x${m.combo.to_str()}  Shield ${sh}${core_lbl}\nPrism ${prism}  Spark ${spark}  Pulse ${pulse}  Sentry ${sentry(m, m.turns).to_str()}->${sentry(m, m.turns + 1).to_str()}  Drone ${drone_lbl}\n${hint}\n${buttons}\nText: left right jump wait pulse shield overload breaker hint skill pause help restart"
    }

# --- small pure helpers ------------------------------------------------------

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |val, lo, hi| if val < lo { lo } else if val > hi { hi } else { val }

safe_num_val : RocJson, U64 -> U64
safe_num_val = |value, fallback|
    match RocJson.as_number(value) {
        Err(_) => fallback
        Ok(text) => RocText.digits_u64_or(text, 19, fallback)
    }

safe_num_field : RocJson, Str, U64 -> U64
safe_num_field = |value, key, fallback|
    match RocJson.get(value, key) {
        Ok(found) => safe_num_val(found, fallback)
        Err(_) => fallback
    }

add_cue : List(Str), Str -> List(Str)
add_cue = |cues, name|
    if List.contains(cues, name) or List.len(cues) >= max_cues_cap {
        cues
    } else {
        List.append(cues, name)
    }

sanitize_str : Str, U64 -> Str
sanitize_str = |text, max_bytes| {
    kept = List.fold(Str.to_utf8(text), [], |acc, b|
        if List.len(acc) >= max_bytes {
            acc
        } else if b >= 32 and b != 127 {
            List.append(acc, b)
        } else {
            acc
        })
    match Str.from_utf8(kept) {
        Ok(s) => s
        Err(_) => clean_utf8_prefix(kept, List.len(kept))
    }
}

clean_utf8_prefix : List(U8), U64 -> Str
clean_utf8_prefix = |bytes, n|
    if n == 0 {
        ""
    } else {
        match Str.from_utf8(List.sublist(bytes, { start: 0, len: n })) {
            Ok(s) => s
            Err(_) => clean_utf8_prefix(bytes, n - 1)
        }
    }

encode_or_fallback : RocJson, Str -> Str
encode_or_fallback = |value, fallback|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => fallback
    }

# --- oracles (classic + M8b AI/UX/music/scene/restore) -----------------------

tower_one : Model
tower_one = play(init(0), "ddwdddddxdddwddddd")
tower_two : Model
tower_two = play(tower_one, "dddwddddxddwdddddd")
finish : Model
finish = play(tower_two, "dwddddddxdddwddddd")

expect tower_one.stage == 2 and tower_one.bank == 275 and tower_one.turns == 18 and tower_one.pulse and tower_one.combo == 2
expect tower_two.stage == 3 and tower_two.bank == 700 and tower_two.turns == 36 and tower_two.combo == 4
expect finish.turns == 54 and finish.lives == 3 and finish.phase == "won" and finish.combo == 6 and score(finish) == 1451
expect play(init(0), "ddw").frame == 1 and play(init(0), "ddww").frame == 1 and play(init(0), "ddww").x == play(init(0), "ddw").x and play(init(0), "ddww").turns == play(init(0), "ddw").turns
expect play(init(0), "ddwd").prism and play(init(0), "ddwddd").x == 6
expect play(init(0), "ddwdddaw").left and play(init(0), "ddwdddaw").x == 4
expect play(init(0), "ddd").lives == 2 and play(init(0), "ddd").x == 0
expect play(init(0), "ddddddddd").phase == "lost"
expect play(init(0), "xx").x == play(init(0), "x").x and play(init(0), "xx").pulse == play(init(0), "x").pulse
expect play(init(0), "xss").stun == 0 and !play(init(0), "xss").pulse
expect play(init(0), "vddwdddddd").lives == 2
expect play(init(0), "vddwdddddd").prism == Bool.False
expect play(init(0), "vddwdddddxdd").lives == 3
expect sentry(play(init(0), "vv"), 2) == 4 and sentry(play(init(0), "v"), 2) == 2
expect play(init(0), "dv").difficulty == play(init(0), "d").difficulty
expect restore(snapshot(tower_two)).bank == tower_two.bank and restore(snapshot(tower_two)).stage == tower_two.stage
expect {
    out = List.fold(List.repeat("s", 100), init(1), |m, key| update(m, 1, key))
    out.phase == "lost" and out.lives == 3 and restore(snapshot(out)).phase == "lost"
}
expect tile(init(0), 3, 0) == "~" and tile(init(0), 4, 4) == "*" and tile(init(0), 13, 4) == "+"

# Oracle: UI, difficulty ring, records, and canonical VV1 snapshot.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvv?").difficulty == 2
expect update(init(0), 0, "tick").turns == 0
expect update(finish, 1, "reset").stage == 1 and update(finish, 1, "reset").phase == "in_progress"
expect play(finish, "vwasdx").phase == "won"
expect restore(snapshot(finish)).phase == "won" and restore(snapshot(play(init(5), "vv"))).difficulty == 1
expect restore("${snapshot(finish)}x") == init(0)
expect restore("VV104") == init(0) and restore("VV152?") == init(0)
expect restore("VV102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect (wants(init(0)) == "{}")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

# Oracle: Feedback notices and reset keeps difficulty.
expect Str.contains(play(init(0), "ddd").notice, "pit")
expect Str.contains(play(init(0), "vddwdddddd").notice, "zapped")
expect Str.contains(play(init(0), "ddwd").notice, "Prism! Combo x1 +25")
expect play(init(0), "vddwdddddd").combo == 0
expect update(play(init(0), "v"), 1, "reset").difficulty == 3

# Oracle: Pulse jump, saved-pulse bonus, locked exit, aliases, escalation.
expect play(init(0), "wdddd").lives == 2
expect play(init(0), "wddx").frame == 1 and play(init(0), "wddx").stun == 2
expect Str.contains(play(init(0), "wddx").notice, "Pulse jump")
expect play(init(0), "wddxddd").lives == 3 and play(init(0), "wddxddd").prism and play(init(0), "wddxddd").x == 6
expect play(init(0), "ddwddddddddwddddd").stage == 2 and play(init(0), "ddwddddddddwddddd").bank == 300
expect Str.contains(play(init(0), "ddwddddddddwddddd").notice, "pulse saved")
expect Str.contains(tower_one.notice, "Tower 1 charged! +200")
expect play(init(0), "wdxdddddddddwddddd").x == 17 and play(init(0), "wdxdddddddddwddddd").phase == "in_progress"
expect Str.contains(play(init(0), "wdxdddddddddwddddd").notice, "Exit locked")
expect tile(init(0), 17, 1) == "h" and tile(play(init(0), "ddwd"), 17, 1) == "H"
expect Str.contains(play(init(0), "ddwds").notice, "Prism! Combo x1")
expect play(init(0), "ddwdsd").notice == ""
expect update(init(0), 1, "right").x == play(init(0), "d").x and update(init(0), 1, "D").x == play(init(0), "d").x
expect update(play(init(0), "dd"), 1, "jump").frame == play(init(0), "ddw").frame
expect update(init(0), 1, "skill").difficulty == 3 and update(init(0), 1, "V").difficulty == 3
expect update(finish, 1, "restart").stage == 1 and update(finish, 1, "R").stage == 1
expect snapshot(update(init(0), 1, "right")) == snapshot(play(init(0), "d"))
expect Str.contains(view(init(0)), "[V Skill]") and Str.contains(view(init(0)), "[X Pulse]")
expect !Str.contains(view(play(init(0), "d")), "[V Skill]") and Str.contains(view(play(init(0), "d")), "[R Restart]")
expect Str.contains(view(init(0)), "Prism no") and Str.contains(view(init(0)), "Sentry 2->3")
expect Str.contains(view(play(init(0), "ddwd")), "Prism yes")
expect Str.contains(view(init(0)), "Goal: grab * to open H")
expect wants({ ..play(init(0), "d"), stage: 2 }) != wants(play(init(0), "d"))
expect wants({ ..play(init(0), "d"), stage: 3 }) != wants({ ..play(init(0), "d"), stage: 2 })
expect play(init(0), "ddddddddd").lives == 0 and Str.contains(view(play(init(0), "ddddddddd")), "Blackout on tower 1")
expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.phase == "lost" and Str.contains(view(out), "Out of time")
}

# Oracle M8b-1: Spark-Drone AI escalates from patrol (0) -> alert (1) -> chase (2) in Overload.
expect {
    m0 = init(0)
    m_alert = { ..m0, prism: Bool.True }
    d_patrol = step_drone_ai(m0, 2, Bool.False, 0, 2)
    d_alert = step_drone_ai(m_alert, 10, Bool.True, 0, 2)
    ov = update(m0, 1, "e")
    d_chase = step_drone_ai(ov, 11, Bool.False, 0, 3)
    d_patrol.mode == 0 and d_alert.mode == 1 and ov.overload and d_chase.mode == 2
}

# Oracle M8b-2: Phase Shield parries a sentry zap and awards +35 without losing a life.
expect {
    armed = update(play(init(0), "v"), 1, "q")
    after = play(armed, "ddwdddddd")
    armed.shield_on and after.lives == 3 and after.parries == 1 and after.bank >= 35
}

# Oracle M8b-3: Overload doubles pickup bonus (25 -> 50 for prism combo x1).
expect {
    ov = update(init(0), 1, "e")
    picked = play(ov, "ddwd")
    picked.prism and picked.bank == 50
}

# Oracle M8b-4: Tower 4 Overload Core boss, Breaker Switch damage, and EMP damage.
expect {
    c4 = update(init(0), 1, "c")
    near_b = { ..c4, x: 7 }
    after_b = update(near_b, 1, "b")
    after_x = update({ ..after_b, x: 12 }, 1, "x")
    c4.stage == 4 and c4.boss_hp == 3 and after_b.circuit_open and after_b.boss_hp == 2 and after_x.boss_hp == 1
}

# Oracle M8b-5: Pause, Help, and Esc freeze ticks AND empty wants().
expect {
    started = play(init(0), "d")
    p = update(started, 1, "p")
    p_tick = update(p, 1, "tick")
    h = update(started, 1, "?")
    h_tick = update(h, 1, "tick")
    esc1 = update(h, 1, "Escape")
    esc2 = update(esc1, 1, "esc")
    p.paused and p_tick.turns == started.turns and (wants(p) == "{}")
    and h.show_help and h_tick.turns == started.turns and (wants(h) == "{}")
    and !esc1.show_help and !esc1.paused and esc2.paused
}

# Oracle M8b-6: Overflow-safe JSON restore clamps huge/negative values & enforces lives==0 -> lost.
expect {
    evil = "{\"v\":1,\"stage\":99,\"lives\":0,\"turns\":99999999999999999999,\"bank\":-5,\"phase\":\"in_progress\",\"x\":500,\"notice\":\"ok\\u0007\\nbad\"}"
    r = restore(evil)
    r.stage == 4 and r.lives == 0 and r.phase == "lost" and r.x == 17 and r.bank == 0 and !Str.contains(r.notice, "\n")
}

# Oracle M8b-7: records() emits valid JSON with arcade theme, MML, cues, and declarative scene.
expect {
    m = update(init(0), 1, "c")
    rec = records(m)
    match RocJson.decode(rec) {
        Ok(doc) =>
            RocJson.get_string_or(doc, "mml", "") != ""
            and match RocJson.get(doc, "music") {
                Ok(mus) => RocJson.get_string_or(mus, "theme", "") == "arcade" and RocJson.get_bool_or(mus, "boss", Bool.False)
                Err(_) => Bool.False
            }
            and match RocJson.get(doc, "scene") {
                Ok(sc) =>
                    RocJson.get_string_or(sc, "theme", "") == "ember"
                    and match RocJson.get(sc, "hud") {
                        Ok(hud) =>
                            RocJson.get_string_or(hud, "bossLabel", "") == "VOLT CORE"
                            and safe_num_field(hud, "bossHp", 0) == 3
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}

# Oracle M8b-8: JSON snapshot round-trips Tower 4 boss/overload/shield state cleanly.
expect {
    c4 = update(update(init(0), 1, "c"), 1, "q")
    r = restore(snapshot(c4))
    r.stage == 4 and r.boss_hp == 3 and r.shield_on and r.difficulty == c4.difficulty
}

# Oracle M8b-9: Literal legacy VV1 won & scored-loss replays restore accurately (never wiped to init(0)).
expect {
    vv_won = restore("VV102ddwdddddxdddwddddddddwddddxddwdddddddwddddddxdddwddddd")
    vv_won.phase == "won" and score(vv_won) == 1451 and vv_won.lives == 3
}
expect {
    vv_lost_bank = restore("VV102ddwdaddddddd")
    vv_lost_bank.phase == "lost" and score(vv_lost_bank) == 25 and vv_lost_bank.lives == 0
}
expect {
    vv_timeout = restore("VV102ddwd${RocText.text_of(List.repeat(115, 96))}")
    vv_timeout.phase == "lost" and vv_timeout.turns == 100 and score(vv_timeout) == 25
}
expect restore("{\"v\":1,\"stage\":1,\"lives\":3}").drone_y == 2
expect restore("VV102ddwdaddddddddd") == init(0)

# Oracle M8b-10: Tower 4 Volt Core boss is winnable with 0 deaths (lives == 3) via Breaker + EMP recharge.
expect {
    c4 = update(init(0), 1, "c")
    won_c4 = play(c4, "ddwdddbddxdddxwdddxdd")
    won_c4.stage == 4 and won_c4.phase == "won" and won_c4.lives == 3 and won_c4.boss_hp == 0
    and won_c4.prism and won_c4.spark
}
