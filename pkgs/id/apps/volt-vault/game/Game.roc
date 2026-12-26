import lib.RocNum
import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Record
import kit.Tape
import kit.HistorySave

# Volt Vault — arcade precision platformer with reactive AI enemies.
#
# Three classic vault towers (1-3) plus bonus Tower 4: Overload Core.
# Classic Tower 1-3 walkthrough wins with phase "won" (100% compatible with
# VV1 replay snapshots and midway playthroughs). Press N after winning or
# C from start/end to challenge Tower 4: Overload Core!
#
# Buttons row labels are verbatim parser commands (e.g. [left] [jump]).
# Hints, overload toggles, restarts mid-run and skipping to Tower 4 accrue
# debt that survives restart and is deducted from score; grade runs S-F.
#
# AI Enemies:
#   ! / o  Vertical Sentry — patrols heights by difficulty, telegraphs next y.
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
    debt : U64,
    prism_banked : Bool,
    spark_banked : Bool,
    breaker_banked : Bool,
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

max_debt : U64
max_debt = 400

# Reachable-state cap for snapshot restore (see restore_json).
max_bank : U64
max_bank = 3000

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a > b { a - b } else { 0 }

add_debt : U64, U64 -> U64
add_debt = |debt, amt| clamp_u64(debt + amt, 0, max_debt)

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
# Bracketed labels are the verbatim Buttons row commands.
norm : Str -> Str
norm = |raw| {
    key = RocText.trim(raw)
    lo = RocText.lowercase(key)
    if lo == "quit" or lo == "[quit]" {
        "quit"
    } else if lo == "left" or lo == "[left]" or key == "A" {
        "a"
    } else if lo == "right" or lo == "[right]" or key == "D" {
        "d"
    } else if lo == "jump" or lo == "[jump]" or lo == "up" or key == "W" or lo == "space" {
        "w"
    } else if lo == "wait" or lo == "[wait]" or lo == "down" or key == "S" {
        "s"
    } else if lo == "pulse" or lo == "[pulse]" or lo == "fire" or key == "X" {
        "x"
    } else if lo == "skill" or lo == "[skill]" or lo == "difficulty" or key == "V" {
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
        debt: m.debt,
        best_score: RocNum.max_u64(m.best_score, score(m)),
        drone_x: sp.x,
        drone_y: sp.y,
        drone_mode: 1,
        turret_cd: 2,
        boss_hp: 3,
        notice: "OVERLOAD CORE! Flip = (breaker) or pulse to crack Core!",
        cues: add_cue([], "boss"),
    }
}

hint_text : Model -> Str
hint_text = |m|
    if m.paused {
        "Paused — resume to continue."
    } else if m.phase == "won" and m.stage < 4 {
        "Won! Next escalates to Tower 4: Overload Core!"
    } else if m.phase != "in_progress" {
        "Restart retries easier (debt kept); challenge skips to Tower 4 at a debt cost."
    } else if m.stage >= 4 and m.boss_hp > 0 {
        "Core HP ${m.boss_hp.to_str()}: flip the breaker = or fire pulse near the Core!"
    } else if !m.prism {
        "Leap the first pit at its edge to grab *, opening exit H."
    } else if has_turret(m.stage) and !m.circuit_open and m.stun == 0 {
        "Pulse stuns Sentry, Drone & Turret; breaker on = opens circuit!"
    } else {
        "Reach H! Shield parries one zap; Overload doubles pickups."
    }

err_notice : Model, Str -> Model
err_notice = |m, msg| { ..m, cues: add_cue([], "invalid"), notice: "ERROR: ${msg} No move made." }

known_key : Str -> Bool
known_key = |k|
    k == "a" or k == "d" or k == "w" or k == "s" or k == "x" or k == "q"
    or k == "e" or k == "b" or k == "v" or k == "i" or k == "p" or k == "h"
    or k == "?" or k == "esc" or k == "resume" or k == "reset" or k == "c"
    or k == "n" or k == "quit"

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    raw = if List.len(Str.to_utf8(ev)) <= 512 { ev } else { "" }
    trimmed = RocText.trim(raw)
    k = norm(raw)
    cleared = { ..m, cues: [] }
    if RocCap.is_beat(raw) {
        # Clock beat: auto-step only while actively playing; never an error.
        if m.turns > 0 and m.phase == "in_progress" and !m.paused and !m.show_help {
            step(cleared, if m.frame == 0 { "s" } else if m.left { "a" } else { "d" })
        } else {
            cleared
        }
    } else if trimmed == "" or Str.contains(trimmed, " ") or Str.contains(trimmed, "\t") or !known_key(k) {
        # Junk / extra-arg input: loud error, zero game-state change.
        err_notice(cleared, "unknown command \"${sanitize_str(trimmed, 24)}\" — try help.")
    } else if k == "reset" {
        # Debt survives restart; abandoning a started/finished run adds more.
        # Restarting after a loss eases difficulty one step (min Easy).
        extra = if m.turns > 0 or m.bank > 0 or m.phase != "in_progress" { 50 } else { 0 }
        eased = if m.phase == "lost" and m.difficulty > 1 { m.difficulty - 1 } else { m.difficulty }
        fresh = {
            ..init(m.seed),
            difficulty: eased,
            debt: add_debt(m.debt, extra),
            best_score: RocNum.max_u64(m.best_score, score(m)),
        }
        note =
            if m.phase == "lost" and eased < m.difficulty {
                "RETRY eased to ${level(fresh)}. Debt ${fresh.debt.to_str()} kept."
            } else if fresh.debt > 0 {
                "RESTART. Debt ${fresh.debt.to_str()} kept against score."
            } else {
                "RESTART."
            }
        { ..fresh, notice: note, cues: add_cue([], "menu") }
    } else if k == "h" or k == "?" {
        { ..cleared, show_help: !m.show_help, cues: add_cue([], "click") }
    } else if k == "esc" {
        if m.show_help {
            { ..cleared, show_help: Bool.False, cues: add_cue([], "click") }
        } else if m.phase == "in_progress" {
            next_p = !m.paused
            { ..cleared, paused: next_p, notice: if next_p { "PAUSED — resume to continue" } else { "RESUMED" }, cues: add_cue([], "menu") }
        } else {
            err_notice(cleared, "nothing to pause or close now.")
        }
    } else if k == "p" {
        if m.phase == "in_progress" {
            next_p = !m.paused
            { ..cleared, paused: next_p, show_help: Bool.False, notice: if next_p { "PAUSED — resume to continue" } else { "RESUMED" }, cues: add_cue([], "menu") }
        } else {
            err_notice(cleared, "pause only works during a run.")
        }
    } else if k == "resume" {
        if m.paused or m.show_help {
            { ..cleared, paused: Bool.False, show_help: Bool.False, notice: "RESUMED", cues: add_cue([], "menu") }
        } else {
            err_notice(cleared, "not paused; nothing to resume.")
        }
    } else if k == "i" and m.show_help {
        err_notice(cleared, "help is open — resume first.")
    } else if k == "i" {
        # Hints are not free mid-run: +10 debt each, kept across restarts.
        cost = if m.phase == "in_progress" and !m.paused and !m.show_help { 10 } else { 0 }
        suffix = if cost > 0 { " (hint debt +10)" } else { "" }
        { ..cleared, debt: add_debt(m.debt, cost), notice: "${hint_text(m)}${suffix}", cues: add_cue([], "click") }
    } else if k == "quit" {
        if m.phase == "in_progress" {
            forfeit = { ..cleared, phase: "lost", lives: 0, paused: Bool.False, show_help: Bool.False, notice: "FORFEIT. Grade ${grade(cleared)} — restart retries easier, debt kept.", cues: add_cue([], "loss") }
            { ..forfeit, best_score: RocNum.max_u64(m.best_score, score(forfeit)) }
        } else {
            err_notice(cleared, "run is already over.")
        }
    } else if m.show_help or m.paused {
        err_notice(cleared, "paused/help open — resume first.")
    } else if k == "c" {
        if m.phase == "won" and m.stage < 4 {
            init_stage_4(cleared)
        } else if m.phase != "in_progress" or m.turns == 0 {
            # Skipping straight to the boss is allowed but priced: +300 debt,
            # so it cannot farm best score / grade over a classic clear.
            boss = init_stage_4({ ..cleared, debt: add_debt(m.debt, 300) })
            { ..boss, notice: "OVERLOAD CORE skip! +300 debt (total ${boss.debt.to_str()})." }
        } else {
            err_notice(cleared, "challenge is only offered before a run or after it ends.")
        }
    } else if k == "n" {
        if m.phase == "won" and m.stage < 4 {
            init_stage_4(cleared)
        } else if m.phase == "won" {
            # Win escalates: Tower 4 rematch one skill harder; at Hard the
            # rematch starts in Overload with the drone already hunting.
            harder = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
            rematch = init_stage_4({ ..cleared, difficulty: harder })
            if m.difficulty >= 3 {
                { ..rematch, overload: Bool.True, drone_mode: 2, notice: "REMATCH: Hard + Overload from the start!" }
            } else {
                { ..rematch, notice: "REMATCH escalated to ${level(rematch)}!" }
            }
        } else {
            err_notice(cleared, "next is only offered after a win.")
        }
    } else if m.phase != "in_progress" {
        err_notice(cleared, "run is over — restart, next, or challenge.")
    } else if k == "v" {
        if m.path == "" and m.turns == 0 {
            { ..cleared, difficulty: 1 + m.difficulty % 3, cues: add_cue([], "click") }
        } else {
            err_notice(cleared, "skill can only change before the first move.")
        }
    } else if k == "q" {
        if m.shield_ready and !m.shield_on {
            { ..cleared, shield_ready: Bool.False, shield_on: Bool.True, notice: "Phase Shield ARMED! Next hit parried.", cues: add_cue([], "powerup") }
        } else if m.shield_on {
            err_notice(cleared, "Phase Shield already active.")
        } else {
            err_notice(cleared, "Phase Shield spent (recharge with + or a pulse-saved clear).")
        }
    } else if k == "e" {
        # Each toggle costs 25 debt, so flipping Overload on only for a
        # pickup and straight off again nets nothing; keeping it on (and
        # hunted) is where the 2x pays.
        next_ov = !m.overload
        {
            ..cleared,
            overload: next_ov,
            debt: add_debt(m.debt, 25),
            drone_mode: if next_ov { 2 } else { m.drone_mode },
            notice: if next_ov { "OVERLOAD ON: 2x pickup bonus, Drone hunting! (debt +25)" } else { "Overload OFF: standard clock. (debt +25)" },
            cues: add_cue([], if next_ov { "alarm" } else { "click" }),
        }
    } else if k == "b" {
        if has_breaker(m.stage) and !m.circuit_open and m.frame == 0 and m.x >= breaker_col(m.stage) - 1 and m.x <= breaker_col(m.stage) + 1 {
            # Points and Core damage only on the first flip per tower:
            # dying to re-flip the breaker farms nothing.
            first_flip = !m.breaker_banked
            dmg = if first_flip and m.stage >= 4 and m.boss_hp > 0 { 1 } else { 0 }
            next_boss = m.boss_hp - dmg
            msg =
                if dmg > 0 and next_boss == 0 {
                    "CORE CRACKED! Exit H unlocked!"
                } else if dmg > 0 {
                    "BREAKER FLIPPED! Core HP ${next_boss.to_str()}/3"
                } else if first_flip {
                    "BREAKER FLIPPED! Turret & Drone offline +40"
                } else {
                    "BREAKER re-flipped: circuit open, already banked (no points)."
                }
            {
                ..cleared,
                circuit_open: Bool.True,
                breaker_hits: m.breaker_hits + 1,
                breaker_banked: Bool.True,
                boss_hp: next_boss,
                drone_mode: 0,
                turret_cd: 0,
                bank: m.bank + (if first_flip { 40 } else { 0 }),
                notice: msg,
                cues: add_cue([], "powerup"),
            }
        } else {
            err_notice(cleared, "stand on = (breaker) and press breaker.")
        }
    } else if k == "w" and m.frame != 0 {
        err_notice(cleared, "already airborne; jump needs the floor.")
    } else if k == "x" and !m.pulse {
        err_notice(cleared, "pulse spent.")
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
            { key: "grade", value: RocJson.String(grade(m)) },
            { key: "debt", value: RocJson.Number(m.debt.to_str()) },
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
    if m.stage <= 3 and !m.paused and !m.show_help and !m.overload and !m.shield_on and m.shield_ready and !m.circuit_open and m.parries == 0 and m.breaker_hits == 0 and m.best_score == 0 and m.debt == 0 {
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
                { key: "debt", value: RocJson.Number(m.debt.to_str()) },
                { key: "prism_banked", value: RocJson.Bool(m.prism_banked) },
                { key: "spark_banked", value: RocJson.Bool(m.spark_banked) },
                { key: "breaker_banked", value: RocJson.Bool(m.breaker_banked) },
            ]),
            "",
        )
    }

digit : List(U8), U64 -> U64
digit = |bytes, offset| {
    b = RocText.byte_at(bytes, offset)
    if b >= 48 and b <= 57 { b.to_u64() - 48 } else { 0 }
}

# JSON restore is clamped to reachable states, not just field ranges:
# lives/bank/combo/parries/breaker hits are capped at what a real run can
# hold, boss/circuit/turret state only exists on its own towers, a win
# needs the exit cell + prism + a plausible turn count, turns cannot run
# ahead of the recorded path, and a fresh (0-turn) state cannot carry
# bank/pickups/position. Legacy snapshots (no debt/banked fields) default
# those to 0/false and restore as before.
restore_json : Str -> Model
restore_json = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if safe_num_field(doc, "v", 0) != 1 {
                init(0)
            } else {
                stage = clamp_u64(safe_num_field(doc, "stage", 1), 1, 4)
                lives = clamp_u64(safe_num_field(doc, "lives", 3), 0, 3)
                turns_cap = max_turns_for_stage(stage)
                raw_path = sanitize_str(RocJson.get_string_or(doc, "path", ""), max_path_bytes)
                path_bytes = List.fold(Str.to_utf8(raw_path), [], |acc, b|
                    if b == 97 or b == 100 or b == 119 or b == 115 or b == 120 {
                        List.append(acc, b)
                    } else {
                        acc
                    })
                path_len = List.len(path_bytes)
                claimed_turns = clamp_u64(safe_num_field(doc, "turns", 0), 0, turns_cap)
                # Every turn appends one path key (until the 120 cap), so
                # turns beyond the recorded path are forged: roll back.
                turns = if path_len < 120 and claimed_turns > path_len { path_len } else { claimed_turns }
                path =
                    match Str.from_utf8(List.sublist(path_bytes, { start: 0, len: if path_len > turns { turns } else { path_len } })) {
                        Ok(t) => t
                        Err(_) => ""
                    }
                raw_phase = RocJson.get_string_or(doc, "phase", "in_progress")
                prism_raw = RocJson.get_bool_or(doc, "prism", Bool.False)
                boss_hp = if stage >= 4 { clamp_u64(safe_num_field(doc, "boss_hp", 3), 0, 3) } else { 0 }
                x_raw = clamp_u64(safe_num_field(doc, "x", 0), 0, 17)
                frame = clamp_u64(safe_num_field(doc, "frame", 0), 0, 3)
                # A real win stands on the open exit after a plausible run:
                # >=51 turns for three towers, >=17 for a Tower 4 clear.
                win_plausible =
                    raw_phase == "won" and lives > 0 and prism_raw and x_raw == 17 and frame == 0
                    and ((stage == 3 and turns >= 51) or (stage >= 4 and boss_hp == 0 and turns >= 17))
                phase =
                    if win_plausible {
                        "won"
                    } else if lives == 0 or turns >= turns_cap {
                        "lost"
                    } else {
                        "in_progress"
                    }
                paused = if phase == "in_progress" { RocJson.get_bool_or(doc, "paused", Bool.False) } else { Bool.False }
                fresh = turns == 0
                # Unreachable in-progress cells: standing in a pit, or on an
                # already-open exit (that state would have advanced/won).
                x =
                    if fresh {
                        0
                    } else if phase == "in_progress" and frame == 0 and pit(stage, x_raw) {
                        0
                    } else if phase == "in_progress" and frame == 0 and x_raw == 17 and prism_raw and (stage < 4 or boss_hp == 0) {
                        16
                    } else {
                        x_raw
                    }
                combo_cap = if stage >= 4 { 2 } else { 2 * stage }
                breaker_cap = if stage >= 4 { 1 } else { stage - 1 }
                {
                    seed: safe_num_field(doc, "seed", 0) % 8,
                    difficulty: clamp_u64(safe_num_field(doc, "difficulty", 2), 1, 3),
                    stage: stage,
                    x: x,
                    left: RocJson.get_bool_or(doc, "left", Bool.False),
                    frame: if fresh { 0 } else { frame },
                    lives: lives,
                    prism: if fresh { Bool.False } else { prism_raw },
                    spark: if fresh { Bool.False } else { RocJson.get_bool_or(doc, "spark", Bool.False) },
                    bank: if fresh { 0 } else { clamp_u64(safe_num_field(doc, "bank", 0), 0, max_bank) },
                    pulse: RocJson.get_bool_or(doc, "pulse", Bool.True),
                    stun: clamp_u64(safe_num_field(doc, "stun", 0), 0, 2),
                    turns: turns,
                    phase: phase,
                    path: path,
                    notice: sanitize_str(RocJson.get_string_or(doc, "notice", ""), max_notice_bytes),
                    combo: if fresh { 0 } else { clamp_u64(safe_num_field(doc, "combo", 0), 0, combo_cap) },
                    paused: paused,
                    show_help: RocJson.get_bool_or(doc, "show_help", Bool.False),
                    drone_x: clamp_u64(safe_num_field(doc, "drone_x", 15), 10, 16),
                    drone_y: clamp_u64(safe_num_field(doc, "drone_y", 2), 1, 2),
                    drone_dir: RocJson.get_bool_or(doc, "drone_dir", Bool.True),
                    drone_mode: clamp_u64(safe_num_field(doc, "drone_mode", 0), 0, 2),
                    turret_cd: if has_turret(stage) { clamp_u64(safe_num_field(doc, "turret_cd", 0), 0, 2) } else { 0 },
                    circuit_open: has_breaker(stage) and RocJson.get_bool_or(doc, "circuit_open", Bool.False),
                    breaker_hits: clamp_u64(safe_num_field(doc, "breaker_hits", 0), 0, breaker_cap),
                    boss_hp: boss_hp,
                    shield_ready: RocJson.get_bool_or(doc, "shield_ready", Bool.True),
                    shield_on: RocJson.get_bool_or(doc, "shield_on", Bool.False),
                    overload: RocJson.get_bool_or(doc, "overload", Bool.False),
                    parries: clamp_u64(safe_num_field(doc, "parries", 0), 0, 8),
                    best_score: clamp_u64(safe_num_field(doc, "best_score", 0), 0, max_bank),
                    debt: clamp_u64(safe_num_field(doc, "debt", 0), 0, max_debt),
                    prism_banked: RocJson.get_bool_or(doc, "prism_banked", Bool.False),
                    spark_banked: RocJson.get_bool_or(doc, "spark_banked", Bool.False),
                    breaker_banked: RocJson.get_bool_or(doc, "breaker_banked", Bool.False),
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

## The run's audio cues ride along in the snapshot, so a world host that
## restores the snapshot publishes the same records (#32066). Older snapshots
## without them restore as before, and a refused one still restores the
## fresh game.
snapshot : Model -> Str
snapshot = |model| HistorySave.with_list(snapshot_body(model), "audio_cues", model.cues)

restore : Str -> Model
restore = |text| HistorySave.keep_list(text, "audio_cues", restore_body(text), |m| m.cues, |m, cues| { ..m, cues: cues }, snapshot)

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
        debt: 0,
        prism_banked: Bool.False,
        spark_banked: Bool.False,
        breaker_banked: Bool.False,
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
    # Pickups bank only on first claim per tower: dying and re-grabbing the
    # prism/spark reopens the exit / restores the spark, but pays nothing,
    # adds no combo, and does not recharge the shield again.
    claim_prism = got_prism and !m.prism_banked
    claim_spark = got_spark and !m.spark_banked
    shield_recharge = if claim_spark { Bool.True } else { m.shield_ready }
    # Combo & Overload 2x pickup bonus
    picked = (if claim_prism { 1 } else { 0 }) + (if claim_spark { 1 } else { 0 })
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
        } else if claim_prism {
            "Prism! Combo x${combo.to_str()} +${bonus.to_str()}"
        } else if claim_spark {
            "Spark! Combo x${combo.to_str()} +${bonus.to_str()}"
        } else if got_prism or got_spark {
            "Recovered (already banked this tower, no bonus)."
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
        prism_banked: m.prism_banked or got_prism,
        spark_banked: m.spark_banked or got_spark,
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
            debt: sat_sub(moved.debt, 25),
            bank: moved.bank + award,
            shield_ready: if moved.pulse { Bool.True } else { moved.shield_ready },
            notice: "Tower ${m.stage.to_str()} charged! +${award.to_str()}${saved}",
            cues: add_cue(c7, if m.stage == 3 or m.stage >= 4 { "win" } else { "levelup" }),
        }
        if m.stage == 3 or m.stage >= 4 {
            { ..charged, phase: "won", best_score: RocNum.max_u64(m.best_score, score(charged)) }
        } else {
            reenter({ ..charged, stage: m.stage + 1, prism_banked: Bool.False, spark_banked: Bool.False, breaker_banked: Bool.False })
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
score = |m| {
    raw =
        if m.phase == "won" {
            cap = max_turns_for_stage(m.stage)
            time_bonus = if cap > m.turns { cap - m.turns } else { 0 }
            m.bank + 100 + m.lives * 10 + time_bonus
        } else {
            m.bank
        }
    sat_sub(raw, m.debt)
}

# Grade is difficulty-adjusted so Easy cannot S on a Normal line and Hard
# is rewarded; S additionally requires actually winning. A strong loss
# still grades up to A, a scoreless blackout is F.
grade : Model -> Str
grade = |m| {
    eff = sat_sub(score(m) + (if m.difficulty >= 3 { 150 } else { 0 }), if m.difficulty <= 1 { 200 } else { 0 })
    if eff >= 1400 and m.phase == "won" {
        "S"
    } else if eff >= 1100 {
        "A"
    } else if eff >= 800 {
        "B"
    } else if eff >= 500 {
        "C"
    } else if eff >= 250 {
        "D"
    } else {
        "F"
    }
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
        "Tower ${m.stage.to_str()} (${stage_name(m.stage)}) | Skill: ${level(m)} | Debt ${m.debt.to_str()} | Grade ${grade(m)}",
        "GOAL: grab * to open H and charge every tower; a win escalates.",
        "DANGER: pits, Sentry, Spark-Drone, Arc-Turret, Core, and the turn clock.",
        "Commands: left right jump wait pulse shield overload breaker",
        "  hint (+10 debt) skill (before start) pause resume help",
        "  next (after a win) challenge (skip to Core, +300 debt)",
        "  restart (debt kept; after a loss it eases skill) quit (forfeit)",
        "  Overload toggles cost 25 debt each; clearing a tower pays 25 back.",
        "Legend: @ You  # Floor  ~ Pit  * Prism  + Spark  = Breaker",
        "  h Locked  H Open  !/o Sentry  d/q Spark-Drone  T/t Turret  C Core",
        "Tactics: pulse in mid-air is a Pulse Jump; saving pulse earns a bonus.",
        "  Pickups and the breaker bank once per tower, even across deaths.",
        if Str.starts_with(m.notice, "ERROR") { m.notice } else { "Buttons are exact commands: type or tap them as shown." },
        "Buttons: [resume] [restart] [quit]",
    ], "\n")

# Verbatim, state-aware buttons: every [label] is an exact command the
# parser accepts, and only currently legal/useful actions are offered.
buttons_for : Model -> Str
buttons_for = |m|
    if m.show_help {
        "Buttons: [resume] [restart] [quit]"
    } else if m.paused {
        "Buttons: [resume] [help] [restart] [quit]"
    } else if m.phase == "won" {
        "Buttons: [next] [restart] [help]"
    } else if m.phase == "lost" {
        "Buttons: [restart] [challenge] [help]"
    } else {
        jump_btn = if m.frame == 0 { " [jump]" } else { "" }
        pulse_btn = if m.pulse { " [pulse]" } else { "" }
        shield_btn = if m.shield_ready and !m.shield_on { " [shield]" } else { "" }
        breaker_btn =
            if has_breaker(m.stage) and !m.circuit_open and m.frame == 0 and m.x >= breaker_col(m.stage) - 1 and m.x <= breaker_col(m.stage) + 1 {
                " [breaker]"
            } else {
                ""
            }
        opening_btns = if m.turns == 0 and m.path == "" { " [skill] [challenge]" } else { "" }
        "Buttons: [left] [right]${jump_btn} [wait]${pulse_btn}${shield_btn} [overload]${breaker_btn} [hint]${opening_btns} [pause] [help] [restart] [quit]"
    }

goal_line : Model -> Str
goal_line = |m|
    if m.phase == "won" and m.stage >= 4 {
        "GOAL: Core cleared — next starts a harder rematch."
    } else if m.phase == "won" {
        "GOAL: three towers charged — next escalates to Tower 4: Overload Core."
    } else if m.phase == "lost" {
        "GOAL: restart retries one skill easier (debt kept), or challenge the Core at +300 debt."
    } else if m.stage >= 4 and m.boss_hp > 0 and m.prism {
        "GOAL: crack the Volt Core (${m.boss_hp.to_str()} HP left), then reach H."
    } else if m.stage >= 4 and m.boss_hp > 0 {
        "GOAL: grab * and crack the Volt Core (${m.boss_hp.to_str()} HP), then reach H."
    } else if m.prism and m.spark {
        "GOAL: reach open exit H."
    } else if m.prism {
        "GOAL: reach open exit H (spark + is a bonus)."
    } else if m.x > first_gap(m.stage) + 1 {
        "GOAL: prism * missed — head back and leap the first pit for it."
    } else {
        "GOAL: leap the first pit to grab *, opening exit H; charge all towers."
    }

danger_line : Model -> Str
danger_line = |m| {
    turns_cap = max_turns_for_stage(m.stage)
    time_left = if turns_cap > m.turns { turns_cap - m.turns } else { 0 }
    if m.phase == "won" {
        "DANGER: none — vault charged. Grade ${grade(m)}."
    } else if m.phase == "lost" {
        "DANGER: blackout. Grade ${grade(m)}; debt ${m.debt.to_str()} survives restart."
    } else if m.paused {
        "DANGER: paused; clock frozen with ${time_left.to_str()} turns left."
    } else {
        drone_txt =
            if m.stun > 0 or m.circuit_open {
                "drone offline"
            } else if m.drone_mode >= 2 {
                "drone CHASING you"
            } else if m.drone_mode == 1 {
                "drone alert"
            } else {
                "drone patrolling"
            }
        turret_txt =
            if has_turret(m.stage) and !m.circuit_open and m.stun == 0 and m.turret_cd == 1 {
                "; turret about to fire at the exit column"
            } else {
                ""
            }
        "DANGER: ${time_left.to_str()} turns left, ${m.lives.to_str()} lives; Sentry ${sentry(m, m.turns).to_str()}->${sentry(m, m.turns + 1).to_str()}, ${drone_txt}${turret_txt}; pits ~ kill."
    }
}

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
        turns_cap = max_turns_for_stage(m.stage)
        time_left = if turns_cap > m.turns { turns_cap - m.turns } else { 0 }
        hint =
            if m.paused {
                "PAUSED — resume to continue."
            } else if Str.starts_with(m.notice, "ERROR") or Str.starts_with(m.notice, "FORFEIT") {
                m.notice
            } else if m.phase == "won" and m.stage >= 4 {
                "CORE CLEARED! Score ${score(m).to_str()} Grade ${grade(m)} Combo x${m.combo.to_str()}"
            } else if m.phase == "won" {
                "WIN! Three towers charged. Score ${score(m).to_str()} Grade ${grade(m)} Combo x${m.combo.to_str()}"
            } else if m.phase == "lost" and m.turns >= turns_cap {
                "Out of time on tower ${m.stage.to_str()}. Score ${score(m).to_str()} Grade ${grade(m)}."
            } else if m.phase == "lost" {
                "Blackout on tower ${m.stage.to_str()}. Score ${score(m).to_str()} Grade ${grade(m)}."
            } else if m.notice != "" {
                m.notice
            } else if m.turns == 0 and m.stage >= 4 {
                "Crack the Core and reach H before the clock runs out; pulse recharges here."
            } else if m.turns == 0 {
                "Charge all 3 towers before the clock runs out."
            } else if m.prism {
                "Reach H."
            } else {
                "Grab the prism *."
            }
        stage_lbl = if m.stage >= 4 { "4/4 CORE" } else { "${m.stage.to_str()}/3" }
        core_lbl = if m.stage >= 4 and m.boss_hp > 0 { "  Core ${m.boss_hp.to_str()}/3" } else { "" }
        "VOLT VAULT  Tower ${stage_lbl}  ${level(m)}${ov}  ${score(m).to_str()} pts  Grade ${grade(m)}  Debt ${m.debt.to_str()}\n${board}\nLives ${m.lives.to_str()}  Time ${time_left.to_str()}  Aim ${aim}  Combo x${m.combo.to_str()}  Shield ${sh}${core_lbl}\nPrism ${prism}  Spark ${spark}  Pulse ${pulse}\n${goal_line(m)}\n${danger_line(m)}\n${hint}\n${buttons_for(m)}\nText: left right jump wait pulse shield overload breaker hint skill pause resume help next challenge restart quit"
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
expect Str.contains(view(init(0)), "[skill]") and Str.contains(view(init(0)), "[pulse]")
expect !Str.contains(view(play(init(0), "d")), "[skill]") and Str.contains(view(play(init(0), "d")), "[restart]")
expect Str.contains(view(init(0)), "Prism no") and Str.contains(view(init(0)), "Sentry 2->3")
expect Str.contains(view(play(init(0), "ddwd")), "Prism yes")
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:") and Str.contains(view(init(0)), "Grade F")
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
    r.stage == 4 and r.lives == 0 and r.phase == "lost" and r.x == 0 and r.bank == 0 and !Str.contains(r.notice, "\n")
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

# --- second pass: verbatim buttons, junk, debt, farming, grade, forge ---

# Buttons are exact parser commands and state-aware.
expect Str.contains(view(init(0)), "Buttons: [left] [right] [jump] [wait] [pulse] [shield] [overload] [hint] [skill] [challenge] [pause] [help] [restart] [quit]")
expect !Str.contains(view(play(init(0), "d")), "[skill]") and !Str.contains(view(play(init(0), "d")), "[challenge]")
expect !Str.contains(view(play(init(0), "ddw")), "[jump]") and Str.contains(view(play(init(0), "ddw")), "[right]")
expect !Str.contains(view(play(init(0), "x")), "[pulse]")
expect !Str.contains(view(update(init(0), 1, "shield")), "[shield]")
expect !Str.contains(view(tower_one), "[breaker]") and Str.contains(view({ ..tower_one, x: 10 }), "[breaker]")
expect Str.contains(view(update(play(init(0), "d"), 1, "pause")), "[resume]") and !Str.contains(view(update(play(init(0), "d"), 1, "pause")), "[left]")
expect Str.contains(view(update(init(0), 1, "help")), "Buttons: [resume] [restart] [quit]")
expect Str.contains(view(finish), "[next]") and !Str.contains(view(finish), "[left]")
expect Str.contains(view(play(init(0), "ddddddddd")), "[restart] [challenge] [help]")

# Button-only win (word commands exactly as labelled) and button-only loss.
expect {
    cmds = ["right", "right", "jump", "right", "right", "right", "right", "right", "pulse", "right", "right", "right", "jump", "right", "right", "right", "right", "right", "right", "right", "right", "jump", "right", "right", "right", "right", "pulse", "right", "right", "jump", "right", "right", "right", "right", "right", "right", "right", "jump", "right", "right", "right", "right", "right", "right", "pulse", "right", "right", "right", "jump", "right", "right", "right", "right", "right"]
    out = List.fold(cmds, init(0), |m, cmd| update(m, 1, cmd))
    out.phase == "won" and out.lives == 3 and grade(out) == "S"
}
expect {
    out = List.fold(List.repeat("right", 9), init(0), |m, cmd| update(m, 1, cmd))
    out.phase == "lost" and out.lives == 0 and grade(out) == "F"
}
expect update(init(0), 1, "[left]").x == 0 and update(play(init(0), "d"), 1, "[left]").x == 0

# Junk / extra-arg / illegal input: loud ERROR, zero game-state change.
expect {
    m = play(init(0), "dd")
    j = update(m, 1, "frobnicate")
    Str.starts_with(j.notice, "ERROR") and j.turns == m.turns and j.x == m.x and j.bank == m.bank and j.phase == m.phase
}
expect Str.starts_with(update(init(0), 1, "left right").notice, "ERROR") and update(init(0), 1, "left right").x == 0
expect Str.starts_with(update(init(0), 1, "jump now").notice, "ERROR") and update(init(0), 1, "jump now").turns == 0
expect Str.starts_with(update(init(0), 1, "").notice, "ERROR")
expect Str.starts_with(play(init(0), "ddww").notice, "ERROR")
expect Str.starts_with(play(init(0), "xx").notice, "ERROR")
expect Str.starts_with(update(play(init(0), "d"), 1, "skill").notice, "ERROR")
expect Str.starts_with(update(init(0), 1, "next").notice, "ERROR")
expect Str.starts_with(update(play(init(0), "d"), 1, "challenge").notice, "ERROR")
expect Str.starts_with(update(finish, 1, "right").notice, "ERROR") and update(finish, 1, "right").phase == "won"
expect {
    h = update(init(0), 1, "help")
    j = update(h, 1, "junk words")
    j.show_help and Str.contains(view(j), "ERROR")
}

# Debt economy: hint/overload/restart/challenge priced, debt survives reset.
expect update(init(0), 1, "hint").debt == 10
expect update(update(init(0), 1, "hint"), 1, "restart").debt == 10
expect update(play(init(0), "d"), 1, "restart").debt == 50
expect update(init(0), 1, "challenge").debt == 300 and update(init(0), 1, "challenge").stage == 4
expect update(finish, 1, "next").debt == 0 and update(finish, 1, "next").stage == 4
expect update(init(0), 1, "overload").debt == 25 and update(update(init(0), 1, "overload"), 1, "overload").debt == 50
expect !update(update(init(0), 1, "overload"), 1, "overload").overload
expect restore(snapshot(update(init(0), 1, "hint"))).debt == 10

# Quit forfeits; loss restart eases; win next escalates to a harder rematch.
expect update(play(init(0), "d"), 1, "quit").phase == "lost" and update(play(init(0), "d"), 1, "quit").lives == 0
expect Str.starts_with(update(finish, 1, "quit").notice, "ERROR")
expect {
    lost_hard = play(init(0), "vddddddddd")
    retry = update(lost_hard, 1, "restart")
    lost_hard.phase == "lost" and lost_hard.difficulty == 3 and retry.difficulty == 2 and retry.debt == 50
}
expect {
    won_c4 = play(update(init(0), 1, "c"), "ddwdddbddxdddxwdddxdd")
    rematch = update(won_c4, 1, "next")
    won_c4.phase == "won" and rematch.stage == 4 and rematch.boss_hp == 3 and rematch.difficulty == 3
}

# Pickup farming closed: re-grabbing the prism after death pays nothing.
expect {
    died = play(init(0), "ddwdaad")
    regrab = play(died, "ddwd")
    died.lives == 2 and died.bank == 25 and regrab.prism and regrab.bank == 25 and regrab.combo == 0
}
# Breaker farming closed: second flip after death opens circuit, pays 0.
expect {
    first = play(tower_one, "dddwddddxddb")
    died = play(first, "d")
    second = play(died, "dddwddddxddb")
    first.circuit_open and died.lives == 2 and second.circuit_open and second.bank == first.bank and second.breaker_hits == 2
}

# Grade reachable and difficulty-adjusted; loss graded, S needs a win.
expect grade(finish) == "S" and grade({ ..finish, difficulty: 1 }) == "A" and grade(play(init(0), "ddddddddd")) == "F"
expect Str.contains(view(finish), "Grade S") and Str.contains(view(finish), "GOAL:") and Str.contains(view(finish), "DANGER:")

# Snapshot forge bounds: unreachable wins/bank/lives/combo are clamped,
# legacy JSON without the new fields still restores with defaults.
expect {
    forged = restore("{\"v\":1,\"stage\":3,\"phase\":\"won\",\"prism\":true,\"x\":17,\"bank\":999999,\"lives\":5,\"combo\":64,\"turns\":0,\"path\":\"\"}")
    forged.phase == "in_progress" and forged.bank == 0 and forged.lives == 3 and forged.combo == 0 and forged.x == 0
}
expect {
    path54 = RocText.text_of(List.repeat(100, 54))
    forged = restore("{\"v\":1,\"stage\":3,\"phase\":\"won\",\"prism\":true,\"x\":17,\"bank\":999999,\"lives\":5,\"combo\":64,\"turns\":54,\"path\":\"${path54}\"}")
    forged.phase == "won" and forged.bank == 3000 and forged.lives == 3 and forged.combo == 6
}
expect restore("{\"v\":1,\"stage\":1,\"lives\":3}").debt == 0 and !restore("{\"v\":1,\"stage\":1,\"lives\":3}").prism_banked
expect restore(snapshot(play(init(0), "ddwdaad"))).bank == 25 and restore(snapshot(play(init(0), "ddwdaad"))).prism_banked

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 2
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 3
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 4
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 5
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 6
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 7
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 8
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 9
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 11
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 12
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 13
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 14
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 15
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 16
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 17
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 18
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 19
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 20
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 21
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 22
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 23
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 24
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 26
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 27
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 28
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 29
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 30
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 31
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 32
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 33
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 34
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 35
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 36
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 37
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 38
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 39
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 40
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 41
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 42
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 43
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 44
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 45
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 46
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 47
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 48
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 49
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 51
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 52
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 53
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 54
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 55
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 56
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 57
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 58
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 59
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 61
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 62
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 63
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 64
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 65
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 66
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 67
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 68
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 69
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 71
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 72
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 73
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 74
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 75
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 76
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 77
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 78
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 79
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 81
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 82
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 83
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 84
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 85
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 86
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 87
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 88
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 89
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 91
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 92
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 93
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 94
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 96
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 97
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 103
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 104
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 105
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 106
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 107
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 108
}

expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.turns == 109
}