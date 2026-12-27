import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Tape

# Ribbon Rush — 3-stage neon arcade ribbon runner.
#
# Stage 1: Garden Grid   (6 fruits, 4 rocks, rail beetle)
# Stage 2: Rail Crossing (6 fruits, bunker rocks, rail beetle + vertical sentinel)
# Stage 3: Neon Gauntlet (7 fruits, pillars, rail beetle + sentinel + Stalker AI)
#
# Mechanics:
# - Only the oldest tail tip vacates on an ordinary move; eating fruit grows it.
# - One-shot Shed (X) drops your entire tail so you can reverse out of a knot.
# - Dash Boost (E) spends 2 tail segments to surge 2 tiles past hazards.
# - Golden Bonus Star ($) spawns briefly after fruit 3 for +150 pts & shed refill.
# - Near-miss Grazes earn bonus pts on Stages 2-3 or while dashing.
# - Pause (P/Esc) and Help (H/?/Esc) cleanly freeze wants() clock ticks.
Model : {
    seed : U64,
    difficulty : U64,
    stage : U64,
    pos : U64,
    tail : List(U64),
    fruit : U64,
    shed : Bool,
    lives : U64,
    turns : U64,
    combo : U64,
    last_fruit_turn : U64,
    bonus_pos : U64,
    bonus_ttl : U64,
    bonus_taken : Bool,
    bonus_pts : U64,
    grazes : U64,
    boost_cd : U64,
    invuln : U64,
    stalker : U64,
    heading_dir : Str,
    phase : Str,
    paused : Bool,
    show_help : Bool,
    path : Str,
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

board_w : U64
board_w = 11

board_h : U64
board_h = 9

max_stage : U64
max_stage = 3

max_tail_cap : U64
max_tail_cap = 32

max_cues_cap : U64
max_cues_cap = 8

max_path_bytes : U64
max_path_bytes = 96

no_bonus : U64
no_bonus = 99

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

tick_ms : Model -> U64
tick_ms = |m|
    if m.difficulty == 1 { 600 } else if m.difficulty == 3 { 300 } else { 420 }

wants : Model -> Str
wants = |m| {
    active = m.turns > 0 and m.phase == "in_progress" and !m.paused and !m.show_help
    RocCap.beat_subscription(active, tick_ms(m))
}

level_name : U64 -> Str
level_name = |difficulty|
    if difficulty == 1 { "Easy" } else if difficulty == 2 { "Normal" } else { "Hard" }

level : Model -> Str
level = |m| level_name(m.difficulty)

stage_name : U64 -> Str
stage_name = |stage|
    if stage == 1 { "Garden Grid" }
    else if stage == 2 { "Rail Crossing" }
    else { "Neon Gauntlet" }

fruit_target : U64 -> U64
fruit_target = |stage| if stage >= 3 { 7 } else { 6 }

turn_limit : U64 -> U64
turn_limit = |stage|
    if stage == 1 { 60 } else if stage == 2 { 68 } else { 76 }

init_stage : U64, U64, U64, U64, U64 -> Model
init_stage = |seed, difficulty, stage, lives, prior_bonus| {
    s = clamp(seed % 9, 0, 8)
    d = clamp(difficulty, 1, 3)
    st = clamp(stage, 1, max_stage)
    lv = clamp(lives, 1, 3)
    {
        seed: s,
        difficulty: d,
        stage: st,
        pos: 12,
        tail: [0, 11],
        fruit: 0,
        shed: Bool.False,
        lives: lv,
        turns: 0,
        combo: 0,
        last_fruit_turn: 0,
        bonus_pos: no_bonus,
        bonus_ttl: 0,
        bonus_taken: Bool.False,
        bonus_pts: prior_bonus,
        grazes: 0,
        boost_cd: 0,
        invuln: if st > 1 { 2 } else { 0 },
        stalker: if st >= 3 { 86 } else { no_bonus },
        heading_dir: "d",
        phase: "in_progress",
        paused: Bool.False,
        show_help: Bool.False,
        path: "",
        cues: [],
    }
}

init : U64 -> Model
init = |seed| init_stage(seed, 2, 1, 1, 0)

# Normalize incoming keyboard / control tokens without leaking raw control bytes.
is_escape : Str -> Bool
is_escape = |key|
    key == "Escape" or key == "esc" or key == "ESC" or Str.to_utf8(key) == [27]

normalize_key : Str -> Str
normalize_key = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) > 64 {
        ""
    } else if is_escape(raw) {
        "escape"
    } else if raw == "ArrowUp" or bytes == [27, 91, 65] {
        "w"
    } else if raw == "ArrowDown" or bytes == [27, 91, 66] {
        "s"
    } else if raw == "ArrowRight" or bytes == [27, 91, 67] {
        "d"
    } else if raw == "ArrowLeft" or bytes == [27, 91, 68] {
        "a"
    } else if raw == "Enter" or raw == "enter" or raw == "\n" or raw == "\r" {
        "enter"
    } else if raw == " " or raw == "Space" or raw == "space" {
        "space"
    } else if List.len(bytes) == 1 {
        b = List.first(bytes) ?? 0
        if b >= 65 and b <= 90 {
            RocText.text_of([b + 32])
        } else {
            raw
        }
    } else {
        raw
    }
}

push_cue : List(Str), Str -> List(Str)
push_cue = |cues, name|
    if List.contains(cues, name) or List.len(cues) >= max_cues_cap {
        cues
    } else {
        List.append(cues, name)
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    if key == "reset" or (key == "r" and (m.phase == "won" or m.phase == "lost" or m.paused)) {
        init(m.seed)
    } else if m.show_help {
        if key == "h" or key == "?" or key == "help" or key == "escape" or key == "enter" or key == "space" {
            close_cues = if m.paused or m.phase != "in_progress" or m.turns == 0 { [] } else { ["resume"] }
            { ..m, show_help: Bool.False, cues: close_cues }
        } else {
            m
        }
    } else if key == "h" or key == "?" or key == "help" {
        { ..m, show_help: Bool.True, cues: ["help"] }
    } else if key == "p" or key == "pause" or (key == "escape" and (m.phase == "in_progress" or m.paused)) {
        if m.paused {
            { ..m, paused: Bool.False, phase: "in_progress", cues: ["resume"] }
        } else if m.phase == "in_progress" {
            { ..m, paused: Bool.True, phase: "paused", cues: ["pause"] }
        } else {
            m
        }
    } else if key == "resume" and m.paused {
        { ..m, paused: Bool.False, phase: "in_progress", cues: ["resume"] }
    } else if m.paused {
        m
    } else if m.phase == "won" {
        if (key == "n" or key == "next" or key == "enter" or key == "space") and m.stage < max_stage {
            next_lives = clamp(m.lives + 1, 2, 3)
            carry_bonus = score(m)
            next_m = init_stage(m.seed, m.difficulty, m.stage + 1, next_lives, carry_bonus)
            { ..next_m, cues: ["start"] }
        } else {
            m
        }
    } else if m.phase != "in_progress" {
        m
    } else if key == "v" and m.path == "" and m.turns == 0 {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    } else if m.turns == 0 and m.path == "" and (key == "2" or key == "3") {
        target = if key == "2" { 2 } else { 3 }
        lives = if target >= 2 { 2 } else { 1 }
        { ..init_stage(m.seed, m.difficulty, target, lives, 0), cues: ["start"] }
    } else if m.turns > 0 and RocCap.is_beat(raw_key) {
        coast(m)
    } else if key == "e" or key == "dash" or key == "boost" {
        dash(m)
    } else {
        step(m, key)
    }
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Goal positions per stage & seed parity.
goal : Model -> U64
goal = |m| {
    order =
        if m.stage == 1 {
            if m.seed % 2 == 0 { [16, 31, 75, 83, 67, 49] } else { [16, 67, 83, 75, 31, 49] }
        } else if m.stage == 2 {
            if m.seed % 2 == 0 { [19, 41, 84, 79, 57, 24] } else { [19, 57, 79, 84, 41, 24] }
        } else {
            if m.seed % 2 == 0 { [20, 42, 85, 78, 34, 62, 50] } else { [20, 34, 78, 85, 42, 62, 50] }
        }
    match List.get(order, m.fruit) {
        Ok(p) => p
        Err(_) => 99
    }
}

bonus_spawn_tile : Model -> U64
bonus_spawn_tile = |m|
    if m.stage == 1 { 24 } else if m.stage == 2 { 6 } else { 15 }

rock_at : U64, U64 -> Bool
rock_at = |stage, p|
    if stage == 1 {
        p == 36 or p == 28 or p == 62 or p == 70
    } else if stage == 2 {
        p == 25 or p == 29 or p == 37 or p == 61 or p == 69 or p == 73
    } else {
        p == 24 or p == 30 or p == 36 or p == 40 or p == 58 or p == 68 or p == 74 or p == 82
    }

rock : U64 -> Bool
rock = |p| rock_at(1, p)

# Horizontal rail beetle(s) on row 4 (mirrored second beetle on Hard).
beetle : Model, U64, U64 -> Bool
beetle = |m, p, turn| {
    beats = if m.difficulty == 1 { turn / 2 } else { turn }
    t = (2 + m.seed + beats) % 20
    x = if t <= 10 { t } else { 20 - t }
    p == 44 + x or (m.difficulty == 3 and p == 54 - x)
}

beetle_positions : Model, U64 -> List(U64)
beetle_positions = |m, turn| {
    beats = if m.difficulty == 1 { turn / 2 } else { turn }
    t = (2 + m.seed + beats) % 20
    x = if t <= 10 { t } else { 20 - t }
    b1 = 44 + x
    if m.difficulty == 3 { [b1, 54 - x] } else { [b1] }
}

# Vertical sentinel patrolling col 5 on Stages 2 and 3.
sentinel_pos : Model, U64 -> U64
sentinel_pos = |m, turn|
    if m.stage < 2 {
        no_bonus
    } else {
        beats = if m.difficulty == 1 { turn / 2 } else { turn }
        t = (1 + m.seed + beats) % 16
        y = if t <= 8 { t } else { 16 - t }
        y * board_w + 5
    }

sentinel : Model, U64, U64 -> Bool
sentinel = |m, p, turn| m.stage >= 2 and p == sentinel_pos(m, turn)

# Stalker drone pursuit AI (Stage 3): moves 1 non-rock step toward player head.
stalker_next_pos : Model -> U64
stalker_next_pos = |m|
    if m.stage < 3 or m.stalker >= 99 {
        no_bonus
    } else {
        cadence = if m.difficulty == 3 { 1 } else { 2 }
        if (m.turns + 1) % cadence != 0 {
            m.stalker
        } else {
            sx = m.stalker % board_w
            sy = m.stalker / board_w
            px = m.pos % board_w
            py = m.pos / board_w
            dx = abs_diff(px, sx)
            dy = abs_diff(py, sy)
            cand_x = if px > sx { m.stalker + 1 } else if px < sx { m.stalker - 1 } else { m.stalker }
            cand_y = if py > sy { m.stalker + board_w } else if py < sy { m.stalker - board_w } else { m.stalker }
            valid = |c| c < 99 and !rock_at(m.stage, c)
            if dx >= dy {
                if cand_x != m.stalker and valid(cand_x) { cand_x }
                else if cand_y != m.stalker and valid(cand_y) { cand_y }
                else { m.stalker }
            } else {
                if cand_y != m.stalker and valid(cand_y) { cand_y }
                else if cand_x != m.stalker and valid(cand_x) { cand_x }
                else { m.stalker }
            }
        }
    }

stalker_at : Model, U64, U64 -> Bool
stalker_at = |m, p, next_flag|
    if m.stage < 3 {
        Bool.False
    } else if next_flag == 0 {
        p == m.stalker
    } else {
        p == stalker_next_pos(m)
    }

any_hazard : Model, U64, U64 -> Bool
any_hazard = |m, p, turn|
    beetle(m, p, turn) or sentinel(m, p, turn) or (m.stage >= 3 and p == m.stalker)

near_hazard : Model, U64, U64 -> Bool
near_hazard = |m, p, turn| {
    px = p % board_w
    py = p / board_w
    adj = |h|
        if h >= 99 {
            Bool.False
        } else {
            hx = h % board_w
            hy = h / board_w
            abs_diff(px, hx) + abs_diff(py, hy) == 1
        }
    List.any(beetle_positions(m, turn), adj)
    or adj(sentinel_pos(m, turn))
    or (m.stage >= 3 and adj(m.stalker))
}

move_to : U64, Str -> U64
move_to = |p, key|
    if key == "w" and p >= board_w { p - board_w }
    else if key == "s" and p < 88 { p + board_w }
    else if key == "a" and p % board_w != 0 { p - 1 }
    else if key == "d" and p % board_w != 10 { p + 1 }
    else { p }

tangled : List(U64), U64 -> Bool
tangled = |tail, p| List.any(tail, |v| v == p)

heading : Model -> Str
heading = |m| m.heading_dir

coast : Model -> Model
coast = |m| {
    direction = heading(m)
    if move_to(m.pos, direction) == m.pos { step(m, ".") } else { step(m, direction) }
}

opposite : Str, Str -> Bool
opposite = |a, b|
    (a == "w" and b == "s") or (a == "s" and b == "w") or (a == "a" and b == "d") or (a == "d" and b == "a")

# Dash Boost (E): spend 2 tail segments to surge 2 tiles along heading,
# phasing safely through a hazard on the mid tile.
dash : Model -> Model
dash = |m|
    if m.boost_cd > 0 or List.len(m.tail) < 2 {
        m
    } else {
        dir = heading(m)
        mid = move_to(m.pos, dir)
        if mid == m.pos or rock_at(m.stage, mid) {
            m
        } else {
            raw_end = move_to(mid, dir)
            dest = if raw_end == mid or rock_at(m.stage, raw_end) { mid } else { raw_end }
            turns = m.turns + 1
            next_stalker = stalker_next_pos(m)
            kept = List.drop_first(m.tail, 2)
            prev_tile = if dest == mid { m.pos } else { mid }
            tail = List.append(kept, prev_tile)
            grow = dest == goal(m)
            got_bonus = dest == m.bonus_pos and m.bonus_ttl > 0
            hit_hazard = m.invuln == 0 and (any_hazard(m, dest, turns) or (m.stage >= 3 and dest == next_stalker))
            hit = tangled(tail, dest) or hit_hazard
            resolve_outcome(m, dest, tail, turns, next_stalker, grow, got_bonus, hit, dir, Bool.True, Bool.False, "e")
        }
    }

step : Model, Str -> Model
step = |m, key| {
    # Ignore reversal directly into your own ribbon unless shed first.
    if opposite(key, heading(m)) and List.len(m.tail) >= 2 and m.turns > 0 {
        m
    } else {
        p = move_to(m.pos, key)
        cut = key == "x" and !m.shed
        if key == "." and m.turns > 0 and move_to(m.pos, heading(m)) == m.pos {
            apply_damage(m, m.pos, m.tail, m.turns + 1, ".", Bool.False)
        } else if p == m.pos and !cut {
            m
        } else {
            turns = m.turns + 1
            next_stalker = stalker_next_pos(m)
            grow = !cut and p == goal(m)
            got_bonus = !cut and p == m.bonus_pos and m.bonus_ttl > 0
            kept = if grow { m.tail } else { List.drop_first(m.tail, 1) }
            tail = if cut { [] } else { List.append(kept, m.pos) }
            next_dir = if key == "w" or key == "a" or key == "s" or key == "d" { key } else { m.heading_dir }
            hit_hazard = m.invuln == 0 and (any_hazard(m, p, m.turns) or any_hazard(m, p, turns) or (m.stage >= 3 and p == next_stalker))
            hit = rock_at(m.stage, p) or tangled(tail, p) or hit_hazard
            resolve_outcome(m, p, tail, turns, next_stalker, grow, got_bonus, hit, next_dir, Bool.False, cut, key)
        }
    }
}

apply_damage : Model, U64, List(U64), U64, Str, Bool -> Model
apply_damage = |m, p, tail, turns, key, cut| {
    next_lives = if m.lives > 0 { m.lives - 1 } else { 0 }
    limit = turn_limit(m.stage)
    next_path = append_path(m.path, key)
    if next_lives == 0 or turns >= limit {
        {
            ..m,
            pos: p,
            tail: tail,
            turns: turns,
            lives: 0,
            shed: m.shed or cut,
            combo: 0,
            phase: "lost",
            path: next_path,
            cues: ["hurt", "loss"],
        }
    } else {
        # Respawn safely with short invulnerability and shed tail so players can recover.
        {
            ..m,
            pos: 12,
            tail: [],
            turns: turns,
            lives: next_lives,
            invuln: 4,
            combo: 0,
            heading_dir: "d",
            path: next_path,
            cues: ["hurt"],
        }
    }
}

resolve_outcome : Model, U64, List(U64), U64, U64, Bool, Bool, Bool, Str, Bool, Bool, Str -> Model
resolve_outcome = |m, p, tail, turns, next_stalker, grow, got_bonus, hit, next_dir, is_dash, cut, key| {
    if hit {
        apply_damage(m, p, tail, turns, key, cut)
    } else {
        limit = turn_limit(m.stage)
        target = fruit_target(m.stage)
        fruit = if grow { m.fruit + 1 } else { m.fruit }
        combo =
            if grow {
                if m.fruit > 0 and turns >= m.last_fruit_turn and turns - m.last_fruit_turn <= 10 { clamp(m.combo + 1, 1, 6) } else { 1 }
            } else {
                m.combo
            }
        last_ft = if grow { turns } else { m.last_fruit_turn }
        # Spawn golden bonus star after collecting fruit 3 on each stage.
        spawn_bonus = grow and fruit == 3 and !m.bonus_taken and m.bonus_pos == no_bonus and bonus_spawn_tile(m) != p
        next_bonus_pos =
            if got_bonus { no_bonus }
            else if spawn_bonus { bonus_spawn_tile(m) }
            else if m.bonus_ttl <= 1 { no_bonus }
            else { m.bonus_pos }
        next_bonus_ttl =
            if got_bonus { 0 }
            else if spawn_bonus { 12 }
            else if m.bonus_ttl > 0 { m.bonus_ttl - 1 }
            else { 0 }
        grazed = !cut and near_hazard(m, p, turns)
        next_grazes = if grazed { m.grazes + 1 } else { m.grazes }
        # Preserve exact Stage 1 classic route score (781) while rewarding bonus stars,
        # dashes, Stage 2-3 combos, and risky grazes.
        combo_add = if grow and m.stage >= 2 and combo >= 2 { 25 * (combo - 1) } else { 0 }
        star_add = if got_bonus { 150 } else { 0 }
        dash_add = if is_dash { 25 } else { 0 }
        graze_add = if grazed and (m.stage >= 2 or is_dash) { 10 } else { 0 }
        next_bonus_pts = m.bonus_pts + combo_add + star_add + dash_add + graze_add
        next_shed = if got_bonus { Bool.False } else { m.shed or cut }
        next_invuln = if m.invuln > 0 { m.invuln - 1 } else { 0 }
        next_cd =
            if is_dash { 4 }
            else if m.boost_cd > 0 { m.boost_cd - 1 }
            else { 0 }
        phase =
            if fruit >= target { "won" }
            else if turns >= limit { "lost" }
            else { "in_progress" }
        c0 = []
        c1 = if is_dash { push_cue(c0, "dash") } else if cut { push_cue(c0, "shed") } else if m.turns == 0 { push_cue(c0, "start") } else { push_cue(c0, "move") }
        c2 = if grow { push_cue(c1, "fruit") } else { c1 }
        c3 = if grow and combo >= 2 { push_cue(c2, "combo") } else { c2 }
        c4 = if got_bonus { push_cue(c3, "bonus") } else { c3 }
        c5 = if grazed { push_cue(c4, "graze") } else { c4 }
        c6 = if phase == "won" { push_cue(c5, "win") } else if phase == "lost" { push_cue(c5, "loss") } else { c5 }
        {
            ..m,
            pos: p,
            tail: tail,
            turns: turns,
            fruit: fruit,
            shed: next_shed,
            combo: combo,
            last_fruit_turn: last_ft,
            bonus_pos: next_bonus_pos,
            bonus_ttl: next_bonus_ttl,
            bonus_taken: m.bonus_taken or got_bonus,
            bonus_pts: next_bonus_pts,
            grazes: next_grazes,
            boost_cd: next_cd,
            invuln: next_invuln,
            stalker: if m.stage >= 3 { next_stalker } else { no_bonus },
            heading_dir: next_dir,
            phase: phase,
            path: append_path(m.path, key),
            cues: c6,
        }
    }
}

append_path : Str, Str -> Str
append_path = |path, key| {
    cand = "${path}${key}"
    if List.len(Str.to_utf8(cand)) <= max_path_bytes { cand } else { path }
}

score : Model -> U64
score = |m| {
    limit = turn_limit(m.stage)
    left = if limit >= m.turns { limit - m.turns } else { 0 }
    clear_bonus = if m.phase == "won" { 120 + left + (if m.shed { 0 } else { 30 }) } else { 0 }
    100 * m.fruit + m.bonus_pts + clear_bonus
}

# --- Multi-track chiptune MML (verified against audio-bridge.mjs parseMml) ---
music_mml : Model -> Str
music_mml = |m|
    if m.stage == 1 {
        if m.difficulty == 3 or (m.fruit >= 4 and m.phase == "in_progress") {
            "T148O4L8V12[C E G B A G E D]2[F A >C< A G E D E]2"
        } else if m.difficulty == 1 {
            "T118O4L8V10[C E G E A G E D]2[F A >C< A G4 R4]2"
        } else {
            "T130O4L8V11[C E G B A G E D]2[F A >C< A G E D E]2"
        }
    } else if m.stage == 2 {
        "T144O3L8V12[A >E< A >C< G >D< G B]2[F >C< F A E B >E< G#]2"
    } else {
        if m.lives <= 1 or m.fruit >= 5 {
            "T166O4L16V13[E G B >D< B G E B D F# A >C< A F# D A]2[C E G B G E C G B4 R4]2"
        } else {
            "T156O4L16V12[E G B >D< B G E B D F# A >C< A F# D A]2[C E G B G E C G B4 R4]2"
        }
    }

intensity_lexeme : Model -> Str
intensity_lexeme = |m|
    if m.stage >= 3 and m.fruit >= 4 { "0.95" }
    else if m.stage >= 3 or m.difficulty == 3 { "0.80" }
    else if m.stage == 2 or m.fruit >= 4 { "0.60" }
    else if m.combo >= 2 { "0.45" }
    else { "0.30" }

# --- Declarative scene payload (scene-canvas.mjs compatible) -----------------
scene_json : Model -> RocJson
scene_json = |m| {
    rows = List.map_with_index(List.repeat("", board_h), |_z, y| {
        cells = List.map_with_index(List.repeat("", board_w), |_v, x| {
            p = y * board_w + x
            if rock_at(m.stage, p) { "#" } else { "." }
        })
        RocJson.String(Str.join_with(cells, ""))
    })
    tile_layer = RocJson.Object([
        { key: "name", value: RocJson.String("arena") },
        { key: "w", value: RocJson.Number("11") },
        { key: "h", value: RocJson.Number("9") },
        { key: "rows", value: RocJson.Array(rows) },
        {
            key: "tileColors",
            value: RocJson.Object([
                { key: "#", value: RocJson.String(if m.stage == 3 { "#754158" } else if m.stage == 2 { "#41528d" } else { "#564b84" }) },
                { key: ".", value: RocJson.String(if m.stage == 3 { "#1b112c" } else if m.stage == 2 { "#141d36" } else { "#1a1638" }) },
            ]),
        },
    ])
    tail_ents = List.map(List.take_first(m.tail, max_tail_cap), |tp| {
        RocJson.Object([
            { key: "kind", value: RocJson.String("prop") },
            { key: "role", value: RocJson.String("prop") },
            { key: "x", value: RocJson.Number((tp % board_w).to_str()) },
            { key: "y", value: RocJson.Number((tp / board_w).to_str()) },
            { key: "w", value: RocJson.Number("0.8") },
            { key: "h", value: RocJson.Number("0.8") },
            { key: "tint", value: RocJson.String(if m.invuln > 0 { "#abffee" } else { "#25b991" }) },
        ])
    })
    gp = goal(m)
    fruit_ents = if gp < 99 {
        [
            RocJson.Object([
                { key: "kind", value: RocJson.String("pickup") },
                { key: "role", value: RocJson.String("pickup") },
                { key: "x", value: RocJson.Number((gp % board_w).to_str()) },
                { key: "y", value: RocJson.Number((gp / board_w).to_str()) },
                { key: "tint", value: RocJson.String("#ffc94c") },
            ]),
        ]
    } else {
        []
    }
    bonus_ents = if m.bonus_pos < 99 and m.bonus_ttl > 0 {
        [
            RocJson.Object([
                { key: "kind", value: RocJson.String("star") },
                { key: "role", value: RocJson.String("pickup") },
                { key: "x", value: RocJson.Number((m.bonus_pos % board_w).to_str()) },
                { key: "y", value: RocJson.Number((m.bonus_pos / board_w).to_str()) },
                { key: "tint", value: RocJson.String("#fff191") },
                { key: "flash", value: RocJson.Bool(m.bonus_ttl <= 3) },
            ]),
        ]
    } else {
        []
    }
    beetle_ents = List.map(beetle_positions(m, m.turns), |bp| {
        RocJson.Object([
            { key: "kind", value: RocJson.String("hazard") },
            { key: "role", value: RocJson.String("hazard") },
            { key: "x", value: RocJson.Number((bp % board_w).to_str()) },
            { key: "y", value: RocJson.Number((bp / board_w).to_str()) },
            { key: "tint", value: RocJson.String("#e44948") },
            { key: "telegraph", value: RocJson.Number("1") },
        ])
    })
    sp = sentinel_pos(m, m.turns)
    sent_ents = if sp < 99 {
        [
            RocJson.Object([
                { key: "kind", value: RocJson.String("hazard") },
                { key: "role", value: RocJson.String("hazard") },
                { key: "x", value: RocJson.Number((sp % board_w).to_str()) },
                { key: "y", value: RocJson.Number((sp / board_w).to_str()) },
                { key: "tint", value: RocJson.String("#ff8837") },
                { key: "telegraph", value: RocJson.Number("1") },
            ]),
        ]
    } else {
        []
    }
    stalker_ents = if m.stage >= 3 and m.stalker < 99 {
        [
            RocJson.Object([
                { key: "kind", value: RocJson.String("drone") },
                { key: "role", value: RocJson.String("enemy") },
                { key: "x", value: RocJson.Number((m.stalker % board_w).to_str()) },
                { key: "y", value: RocJson.Number((m.stalker / board_w).to_str()) },
                { key: "tint", value: RocJson.String("#ff7ca6") },
                { key: "angry", value: RocJson.Bool(Bool.True) },
                { key: "telegraph", value: RocJson.Number("1") },
            ]),
        ]
    } else {
        []
    }
    entities = List.concat(List.concat(List.concat(List.concat(List.concat(tail_ents, fruit_ents), bonus_ents), beetle_ents), sent_ents), stalker_ents)
    next_b_beams = List.map(beetle_positions(m, m.turns + 1), |np| {
        RocJson.Object([
            { key: "kind", value: RocJson.String("glow") },
            { key: "x", value: RocJson.Number((np % board_w).to_str()) },
            { key: "y", value: RocJson.Number((np / board_w).to_str()) },
            { key: "w", value: RocJson.Number("1") },
            { key: "h", value: RocJson.Number("1") },
            { key: "color", value: RocJson.String("#ff6d5c") },
            { key: "alpha", value: RocJson.Number("0.35") },
        ])
    })
    particles = if List.contains(m.cues, "fruit") or List.contains(m.cues, "bonus") or List.contains(m.cues, "dash") {
        [
            RocJson.Object([
                { key: "x", value: RocJson.Number((m.pos % board_w).to_str()) },
                { key: "y", value: RocJson.Number((m.pos / board_w).to_str()) },
                { key: "size", value: RocJson.Number("0.8") },
                { key: "color", value: RocJson.String(if List.contains(m.cues, "bonus") { "#fff191" } else { "#35d6bd" }) },
                { key: "shape", value: RocJson.String("ring") },
            ]),
        ]
    } else {
        []
    }
    RocJson.Object([
        { key: "w", value: RocJson.Number("11") },
        { key: "h", value: RocJson.Number("9") },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "zone", value: RocJson.String("arcade") },
        { key: "theme", value: RocJson.String("dusk") },
        { key: "bg", value: RocJson.String(if m.stage == 3 { "#160a24" } else if m.stage == 2 { "#0d1329" } else { "#110e30" }) },
        { key: "starfield", value: RocJson.Bool(Bool.False) },
        { key: "layers", value: RocJson.Array([tile_layer]) },
        {
            key: "player",
            value: RocJson.Object([
                { key: "kind", value: RocJson.String("player") },
                { key: "role", value: RocJson.String("player") },
                { key: "x", value: RocJson.Number((m.pos % board_w).to_str()) },
                { key: "y", value: RocJson.Number((m.pos / board_w).to_str()) },
                { key: "dir", value: RocJson.String(m.heading_dir) },
                { key: "shield", value: RocJson.Bool(m.invuln > 0) },
                { key: "tint", value: RocJson.String("#35d6bd") },
            ]),
        },
        { key: "entities", value: RocJson.Array(entities) },
        { key: "beams", value: RocJson.Array(next_b_beams) },
        { key: "particles", value: RocJson.Array(particles) },
    ])
}

records : Model -> Str
records = |m| {
    pts = score(m).to_str()
    mml = music_mml(m)
    is_boss = m.stage >= 3
    summary = "Ribbon Rush ${m.phase} on ${level(m)} S${m.stage.to_str()}, ${pts} points"
    cue_vals = List.map(m.cues, |c| RocJson.String(c))
    encode_or_fallback(
        RocJson.Object([
            { key: "seat", value: RocJson.Number("1") },
            { key: "humans", value: RocJson.Number("1") },
            { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
            { key: "cpu", value: RocJson.Bool(Bool.False) },
            { key: "score", value: RocJson.Number(pts) },
            { key: "p1", value: RocJson.Number(pts) },
            { key: "turns", value: RocJson.Number(m.turns.to_str()) },
            { key: "stage", value: RocJson.Number(m.stage.to_str()) },
            { key: "lives", value: RocJson.Number(m.lives.to_str()) },
            { key: "combo", value: RocJson.Number(m.combo.to_str()) },
            { key: "grazes", value: RocJson.Number(m.grazes.to_str()) },
            { key: "paused", value: RocJson.Bool(m.paused) },
            { key: "cues", value: RocJson.Array(cue_vals) },
            { key: "audio_cues", value: RocJson.Array(cue_vals) },
            { key: "mml", value: RocJson.String(mml) },
            {
                key: "music",
                value: RocJson.Object([
                    { key: "theme", value: RocJson.String("synthwave") },
                    { key: "boss", value: RocJson.Bool(is_boss) },
                    { key: "intensity", value: RocJson.Number(intensity_lexeme(m)) },
                    { key: "mml", value: RocJson.String(mml) },
                ]),
            },
            { key: "scene", value: scene_json(m) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("ribbon-rush") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
                    { key: "score", value: RocJson.Number(pts) },
                    { key: "outcome", value: RocJson.String(m.phase) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

# --- Snapshot & hardened overflow-safe Restore -------------------------------
# Keeps legacy RR1 replay format for classic Stage 1 saves, and emits compact
# RR2 JSON for full multi-stage state (paused, help, combo, bonus, stalker, cues).
snapshot : Model -> Str
snapshot = |m|
    if m.stage == 1 and m.lives == 1 and !m.paused and !m.show_help and m.bonus_pos == no_bonus and !m.bonus_taken and m.bonus_pts == 0 and m.grazes == 0 and m.boost_cd == 0 and m.invuln == 0 and List.len(Str.to_utf8(m.path)) <= 60 {
        "RR1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"
    } else {
        tail_json = List.map(List.take_first(m.tail, max_tail_cap), |tp| RocJson.Number(tp.to_str()))
        cue_json = List.map(List.take_first(m.cues, max_cues_cap), |c| RocJson.String(c))
        payload = encode_or_fallback(
            RocJson.Object([
                { key: "v", value: RocJson.Number("2") },
                { key: "seed", value: RocJson.Number(m.seed.to_str()) },
                { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
                { key: "stage", value: RocJson.Number(m.stage.to_str()) },
                { key: "pos", value: RocJson.Number(m.pos.to_str()) },
                { key: "tail", value: RocJson.Array(tail_json) },
                { key: "fruit", value: RocJson.Number(m.fruit.to_str()) },
                { key: "shed", value: RocJson.Bool(m.shed) },
                { key: "lives", value: RocJson.Number(m.lives.to_str()) },
                { key: "turns", value: RocJson.Number(m.turns.to_str()) },
                { key: "combo", value: RocJson.Number(m.combo.to_str()) },
                { key: "last_ft", value: RocJson.Number(m.last_fruit_turn.to_str()) },
                { key: "bonus_pos", value: RocJson.Number(m.bonus_pos.to_str()) },
                { key: "bonus_ttl", value: RocJson.Number(m.bonus_ttl.to_str()) },
                { key: "bonus_taken", value: RocJson.Bool(m.bonus_taken) },
                { key: "bonus_pts", value: RocJson.Number(m.bonus_pts.to_str()) },
                { key: "grazes", value: RocJson.Number(m.grazes.to_str()) },
                { key: "boost_cd", value: RocJson.Number(m.boost_cd.to_str()) },
                { key: "invuln", value: RocJson.Number(m.invuln.to_str()) },
                { key: "stalker", value: RocJson.Number(m.stalker.to_str()) },
                { key: "dir", value: RocJson.String(m.heading_dir) },
                { key: "phase", value: RocJson.String(m.phase) },
                { key: "paused", value: RocJson.Bool(m.paused) },
                { key: "help", value: RocJson.Bool(m.show_help) },
                { key: "path", value: RocJson.String(sanitize_path(m.path)) },
                { key: "cues", value: RocJson.Array(cue_json) },
            ]),
        )
        "RR2${payload}"
    }

byte_digit : U8 -> U64
byte_digit = |b|
    match b {
        48 => 0
        49 => 1
        50 => 2
        51 => 3
        52 => 4
        53 => 5
        54 => 6
        55 => 7
        56 => 8
        57 => 9
        _ => 0
    }

digit : List(U8), U64 -> U64
digit = |bytes, offset| match List.get(bytes, offset) {
    Ok(b) => byte_digit(b)
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if Str.starts_with(text, "RR2") {
        if List.len(bytes) > 4096 {
            init(0)
        } else {
            json_text = RocText.text_of(List.drop_first(bytes, 3))
            restore_json(json_text)
        }
    } else if List.len(bytes) < 5 or List.len(bytes) > 65 or !Str.starts_with(text, "RR1") {
        init(0)
    } else {
        b3 = List.get(bytes, 3) ?? 0
        b4 = List.get(bytes, 4) ?? 0
        if b3 < 48 or b3 > 57 or b4 < 49 or b4 > 51 {
            init(0)
        } else {
            start = init(digit(bytes, 3))
            difficulty = digit(bytes, 4)
            replay = play({ ..start, difficulty: difficulty }, RocText.text_of(List.drop_first(bytes, 5)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

restore_json : Str -> Model
restore_json = |text| {
    match RocJson.decode_bounded(text, 4096) {
        Err(_) => init(0)
        Ok(doc) =>
            if json_u64(doc, "v", 0) != 2 {
                init(0)
            } else {
                seed = clamp(json_u64(doc, "seed", 0), 0, 8)
                difficulty = clamp(json_u64(doc, "difficulty", 2), 1, 3)
                stage = clamp(json_u64(doc, "stage", 1), 1, max_stage)
                lives = clamp(json_u64(doc, "lives", 1), 0, 3)
                fruit = clamp(json_u64(doc, "fruit", 0), 0, fruit_target(stage))
                turns = clamp(json_u64(doc, "turns", 0), 0, turn_limit(stage))
                raw_phase = json_str(doc, "phase", "in_progress")
                phase_ok =
                    if raw_phase == "won" or raw_phase == "lost" or raw_phase == "paused" { raw_phase }
                    else { "in_progress" }
                paused_flag = json_bool(doc, "paused", Bool.False) or phase_ok == "paused"
                active = phase_ok == "in_progress" or phase_ok == "paused"
                phase =
                    if active and lives == 0 { "lost" }
                    else if active and fruit >= fruit_target(stage) { "won" }
                    else if active and turns >= turn_limit(stage) { "lost" }
                    else if paused_flag and phase_ok == "in_progress" { "paused" }
                    else { phase_ok }
                paused = phase == "paused"
                raw_dir = json_str(doc, "dir", "d")
                dir = if raw_dir == "w" or raw_dir == "a" or raw_dir == "s" or raw_dir == "d" { raw_dir } else { "d" }
                {
                    seed: seed,
                    difficulty: difficulty,
                    stage: stage,
                    pos: clamp(json_u64(doc, "pos", 12), 0, 98),
                    tail: decode_tail(doc),
                    fruit: fruit,
                    shed: json_bool(doc, "shed", Bool.False),
                    lives: lives,
                    turns: turns,
                    combo: clamp(json_u64(doc, "combo", 0), 0, 6),
                    last_fruit_turn: clamp(json_u64(doc, "last_ft", 0), 0, turns),
                    bonus_pos: clamp(json_u64(doc, "bonus_pos", no_bonus), 0, no_bonus),
                    bonus_ttl: clamp(json_u64(doc, "bonus_ttl", 0), 0, 20),
                    bonus_taken: json_bool(doc, "bonus_taken", Bool.False),
                    bonus_pts: clamp(json_u64(doc, "bonus_pts", 0), 0, 50000),
                    grazes: clamp(json_u64(doc, "grazes", 0), 0, 200),
                    boost_cd: clamp(json_u64(doc, "boost_cd", 0), 0, 10),
                    invuln: clamp(json_u64(doc, "invuln", 0), 0, 10),
                    stalker: clamp(json_u64(doc, "stalker", if stage >= 3 { 86 } else { no_bonus }), 0, no_bonus),
                    heading_dir: dir,
                    phase: phase,
                    paused: paused,
                    show_help: json_bool(doc, "help", Bool.False),
                    path: sanitize_path(json_str(doc, "path", "")),
                    cues: decode_cues(doc),
                }
            }
    }
}

decode_tail : RocJson -> List(U64)
decode_tail = |doc|
    match RocJson.get(doc, "tail") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item|
                        if List.len(acc) >= max_tail_cap {
                            acc
                        } else {
                            List.append(acc, clamp(parse_json_u64(item, 0), 0, 98))
                        })
            }
    }

decode_cues : RocJson -> List(Str)
decode_cues = |doc|
    match RocJson.get(doc, "cues") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) =>
                    List.fold(items, [], |acc, item|
                        if List.len(acc) >= max_cues_cap {
                            acc
                        } else {
                            match RocJson.as_string(item) {
                                Ok(s) => {
                                    clean = sanitize_cue(s)
                                    if clean == "" { acc } else { List.append(acc, clean) }
                                }
                                Err(_) => acc
                            }
                        })
            }
    }

# --- Pure helpers (overflow-safe U64 parsing & sanitization) -----------------
clamp : U64, U64, U64 -> U64
clamp = |val, lo, hi| if val < lo { lo } else if val > hi { hi } else { val }

abs_diff : U64, U64 -> U64
abs_diff = |a, b| if a >= b { a - b } else { b - a }

parse_u64_safe : Str, U64 -> U64
parse_u64_safe = |text, fallback| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n == 0 or n > 18 {
        fallback
    } else if List.all(bytes, |b| b >= 48 and b <= 57) {
        List.fold(bytes, 0, |acc, b| acc * 10 + byte_digit(b))
    } else {
        fallback
    }
}

parse_json_u64 : RocJson, U64 -> U64
parse_json_u64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(num_str) => parse_u64_safe(num_str, fallback)
        Err(_) => fallback
    }

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => parse_json_u64(val, fallback)
        Err(_) => fallback
    }

json_str : RocJson, Str, Str -> Str
json_str = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => match RocJson.as_string(val) {
            Ok(s) => s
            Err(_) => fallback
        }
        Err(_) => fallback
    }

json_bool : RocJson, Str, Bool -> Bool
json_bool = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => match RocJson.as_bool(val) {
            Ok(b) => b
            Err(_) => fallback
        }
        Err(_) => fallback
    }

sanitize_path : Str -> Str
sanitize_path = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), max_path_bytes), [], |acc, b|
        if b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 101 or b == 46 {
            List.append(acc, b)
        } else {
            acc
        })
    RocText.text_of(kept)
}

sanitize_cue : Str -> Str
sanitize_cue = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), 20), [], |acc, b|
        if (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 95 {
            List.append(acc, b)
        } else {
            acc
        })
    RocText.text_of(kept)
}

encode_or_fallback : RocJson -> Str
encode_or_fallback = |val|
    match RocJson.encode(val) {
        Ok(text) => text
        Err(_) => "{}"
    }

# --- View & Overlays ---------------------------------------------------------
tile : Model, U64 -> Str
tile = |m, p|
    if p == m.pos { "@" }
    else if rock_at(m.stage, p) { "#" }
    else if beetle(m, p, m.turns) { "!" }
    else if sentinel(m, p, m.turns) { "S" }
    else if m.stage >= 3 and p == m.stalker { "K" }
    else if p == m.bonus_pos and m.bonus_ttl > 0 { "$" }
    else if p == goal(m) { "*" }
    else if tangled(m.tail, p) { "o" }
    else if beetle(m, p, m.turns + 1) or sentinel(m, p, m.turns + 1) or (m.stage >= 3 and p == stalker_next_pos(m)) { "+" }
    else { "." }

view_help : Model -> Str
view_help = |m|
    Str.join_with(
        [
            "RIBBON RUSH — HELP & LEGEND (S${m.stage.to_str()}: ${stage_name(m.stage)})",
            "+------------------------------------------------+",
            "| Goal: Collect all fruits (*) before time runs  |",
            "| out across 3 escalating stages:                |",
            "|   1. Garden Grid   (Rail beetle !)             |",
            "|   2. Rail Crossing (+ Vertical sentinel S)     |",
            "|   3. Neon Gauntlet (+ Stalker pursuit AI K)    |",
            "|                                                |",
            "| Symbols: @ Head  o Tail  # Rock  * Fruit       |",
            "|   $ Bonus Star (+150 & refills Shed)           |",
            "|   + Next-turn hazard telegraph                 |",
            "|                                                |",
            "| Tactics: X Sheds tail to reverse once/stage.   |",
            "|   E Dashes 2 tiles (costs 2 tail, skips mid!). |",
            "|   Graze near hazards for bonus style points.   |",
            "|                                                |",
            "| Controls: WASD/Arrows Move  X Shed  E Dash     |",
            "|   P/Esc Pause  H/? Help  V Skill  2/3 Stage    |",
            "|   N Next stage on clear  R Reset               |",
            "+------------------------------------------------+",
            "Press H, ?, Enter, Space or Esc to close help.",
        ],
        "\n",
    )

view : Model -> Str
view = |m|
    if m.show_help {
        view_help(m)
    } else {
        rows = List.map_with_index(List.repeat("", board_h), |_z, y| {
            cells = List.map_with_index(List.repeat("", board_w), |_v, x| tile(m, y * board_w + x))
            Str.join_with(cells, " ")
        })
        board = Str.join_with(rows, "\n")
        limit = turn_limit(m.stage)
        time_left = if limit >= m.turns { limit - m.turns } else { 0 }
        cut = if m.shed { "spent" } else { "ready" }
        dash_txt = if m.boost_cd > 0 { "cd:${m.boost_cd.to_str()}" } else if List.len(m.tail) >= 2 { "ready" } else { "need2" }
        combo_txt = if m.combo >= 2 { "  Combo x${m.combo.to_str()}" } else { "" }
        hint =
            if m.paused { "PAUSED — P/Esc to resume, H/? for help, R to reset" }
            else if m.phase == "won" and m.stage < max_stage { "WIN! Stage ${m.stage.to_str()} clear! Press N for ${stage_name(m.stage + 1)}." }
            else if m.phase == "won" { "GRAND VICTORY! All 3 stages conquered!" }
            else if m.phase == "lost" and rock_at(m.stage, m.pos) { "Hit a rock. Reset to retry." }
            else if m.phase == "lost" and tangled(m.tail, m.pos) { "Tangled! Reset to retry." }
            else if m.phase == "lost" { "Run ended. Reset to retry." }
            else if m.bonus_pos < 99 and m.bonus_ttl > 0 { "Bonus $ (${m.bonus_ttl.to_str()}t) at ${(1 + m.bonus_pos % board_w).to_str()},${(1 + m.bonus_pos / board_w).to_str()}   Fruit * at ${(1 + goal(m) % board_w).to_str()},${(1 + goal(m) / board_w).to_str()}" }
            else { "Eat * at ${(1 + goal(m) % board_w).to_str()},${(1 + goal(m) / board_w).to_str()}   Avoid ! S K and +" }
        "RIBBON RUSH  S${m.stage.to_str()}: ${stage_name(m.stage)}  ${level(m)}  ${score(m).to_str()} pts  HP:${m.lives.to_str()}${combo_txt}\n${board}\nFruit ${m.fruit.to_str()}/${fruit_target(m.stage).to_str()}  Time ${time_left.to_str()}  Shed ${cut}  Dash ${dash_txt}  Graze ${m.grazes.to_str()}\n${hint}\nControls: WASD/Arrows Move  X Shed  E Dash  P/Esc Pause  H/? Help  V Skill  R Reset"
    }

# --- Named-Oracle Expect Tests -----------------------------------------------

# Oracle 1: Classic Stage 1 route reproduces exact win outcome and score 781.
finish : Model
finish = play(init(0), "ddddddddssssssaaaaaaaawwwdddd")
expect finish.phase == "won" and finish.turns == 29 and score(finish) == 781
expect List.len(finish.tail) == 8 and finish.pos == 49
expect play(init(0), "dddd").fruit == 1 and List.len(play(init(0), "dddd").tail) == 3
expect play(init(0), "da") == play(init(0), "d") and play(init(0), "dxa").phase == "in_progress"
expect play(init(0), "xx") == play(init(0), "x")
expect play(init(0), "ddss").phase == "lost"
expect play(init(0), "sssddddddd").phase == "lost" and play(init(0), "sssddddddd").turns == 10
expect {
    out = List.fold(List.repeat("da", 30), play(init(0), "x"), |m, keys| play(m, keys))
    out.phase == "lost" and out.turns == 60 and restore(snapshot(out)) == out
}
expect move_to(0, "a") == 0 and move_to(98, "s") == 98 and move_to(10, "d") == 10
expect tile(init(0), 46) == "!" and tile(init(0), 47) == "+" and tile(init(0), 11) == "o"
expect beetle(play(init(0), "v"), 52, 0) and !beetle(init(0), 52, 0)
expect beetle(play(init(0), "vv"), 46, 1) and beetle(init(0), 47, 1)
expect goal(play(init(1), "dddd")) == 67 and goal(play(init(0), "dddd")) == 31
expect play(init(2), "dv") == play(init(2), "d")
expect {
    halfway = play(init(3), "vdddxds")
    restore(snapshot(halfway)) == halfway and halfway.shed
}

# Oracle 2: Legacy difficulty ring, reset, and RR1 snapshot safety.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvvz") == init(0)
expect play(init(0), "?").show_help and !play(init(0), "??").show_help
expect update(init(0), 0, "tick") == init(0)
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx") == finish
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("RR104") == init(0) and restore("RR152?") == init(0)
expect restore("RR102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

# Oracle 3: Pause & Help overlays freeze wants() and ticks, and Escape closes Help first.
expect {
    started = play(init(0), "d")
    paused = update(started, 1, "p")
    after_tick = update(paused, 1, "tick")
    resumed = update(paused, 1, "Escape")
    paused.paused
    and paused.phase == "paused"
    and after_tick.turns == started.turns
    and Str.contains(wants(paused), "\"subscribe\":[]")
    and !resumed.paused
    and resumed.phase == "in_progress"
    and Str.contains(wants(resumed), "time.tick:420")
}
expect {
    started = play(init(0), "d")
    helped = update(started, 1, "?")
    ticked = update(helped, 1, "tick")
    closed = update(helped, 1, "Escape")
    helped.show_help
    and ticked.turns == started.turns
    and Str.contains(wants(helped), "\"subscribe\":[]")
    and Str.contains(view(helped), "HELP & LEGEND")
    and !closed.show_help
    and !closed.paused
    and !Str.contains(closed.path, "e")
}

# Oracle 4: Multi-stage progression advances Stage 1 -> Stage 2 -> Stage 3 with distinct AI.
expect {
    s2 = update(finish, 1, "n")
    s3 = update(init(0), 1, "3")
    s2.stage == 2 and s2.lives == 2 and s2.bonus_pts == 781 and sentinel_pos(s2, 0) < 99
    and s3.stage == 3 and s3.stalker == 86 and stalker_next_pos({ ..s3, turns: 1 }) < 86
}

# Oracle 5: Dash boost spends 2 tail segments, moves 2 tiles, sets cooldown, and emits cue.
expect {
    m0 = init(0)
    dashed = update(m0, 1, "e")
    dashed.pos == 14 and List.len(dashed.tail) == 1 and dashed.boost_cd == 4 and List.contains(dashed.cues, "dash")
}

# Oracle 6: Hardened RR2 JSON restore safely clamps overflow/negative/malformed fields and lives==0.
expect {
    bad_huge = restore("RR2{\"v\":2,\"seed\":99999999999999999999,\"stage\":99,\"pos\":999,\"lives\":0,\"phase\":\"in_progress\",\"turns\":999,\"path\":\"wd<script>\"}")
    bad_neg = restore("RR2{\"v\":2,\"seed\":-5,\"difficulty\":-2,\"stage\":-1,\"pos\":-1,\"lives\":-3,\"phase\":\"paused\"}")
    bad_huge.stage == 3 and bad_huge.pos == 98 and bad_huge.phase == "lost" and bad_huge.lives == 0 and bad_huge.path == "wds"
    and bad_neg.stage == 1 and bad_neg.difficulty == 2 and bad_neg.phase == "paused"
}

# Oracle 7: Records emit valid MML, JSON-escaped cues, synthwave theme, and declarative scene.
expect {
    rec = records(play(init(0), "d"))
    Str.contains(rec, "\"theme\":\"synthwave\"")
    and Str.contains(rec, "\"mml\":\"T130")
    and Str.contains(rec, "\"scene\":{")
    and Str.contains(rec, "\"audio_cues\":[")
}

# Oracle 8: Stage 2/3 snapshots roundtrip identically via RR2 JSON format.
expect {
    s2 = play(update(finish, 1, "n"), "dd")
    Str.starts_with(snapshot(s2), "RR2") and restore(snapshot(s2)) == s2
}

# Oracle 9: Live-six idle tick equivalence preserved for opening "dx" -> coast "d".
expect {
    m_tick = update(play(init(0), "dx"), 0, "{\"cap\":\"time.tick\",\"interval\":420,\"now\":1}")
    m_manual = update(play(init(0), "dx"), 1, "d")
    snapshot(m_tick) == snapshot(m_manual) and Str.contains(wants(m_tick), "time.tick:420")
}

# Oracle 10: Dash 1 tile from a right wall (pos=20) or rock (pos=26, rock=28) survives without self-tangle.
expect {
    wall_pre = { ..init(0), pos: 20, tail: [17, 18, 19], heading_dir: "d", turns: 8, lives: 1 }
    wall_post = update(wall_pre, 1, "e")
    rock_pre = { ..init(0), pos: 26, tail: [23, 24, 25], heading_dir: "d", turns: 4, lives: 1 }
    rock_post = update(rock_pre, 1, "e")
    wall_post.phase == "in_progress"
    and wall_post.pos == 21
    and wall_post.lives == 1
    and !tangled(wall_post.tail, wall_post.pos)
    and rock_post.phase == "in_progress"
    and rock_post.pos == 27
    and rock_post.lives == 1
    and !tangled(rock_post.tail, rock_post.pos)
}

# Oracle 11: R resets cleanly while paused, and closing Help when not resuming gameplay omits "resume" cue.
expect {
    paused = update(play(init(0), "d"), 1, "p")
    reset_m = update(paused, 1, "r")
    help_paused = update(paused, 1, "?")
    closed_paused = update(help_paused, 1, "Escape")
    closed_title = update(update(init(0), 1, "?"), 1, "Escape")
    closed_won = update(update(finish, 1, "?"), 1, "Escape")
    reset_m == init(0)
    and !reset_m.paused
    and reset_m.phase == "in_progress"
    and closed_paused.paused
    and !List.contains(closed_paused.cues, "resume")
    and !List.contains(closed_title.cues, "resume")
    and !List.contains(closed_won.cues, "resume")
}

# Oracle 12: RR2 restore coerces turns >= turn_limit and fruit >= fruit_target to terminal states without active clock.
expect {
    expired = restore("RR2{\"v\":2,\"stage\":1,\"turns\":60,\"lives\":1,\"phase\":\"in_progress\"}")
    expired_paused = restore("RR2{\"v\":2,\"stage\":1,\"turns\":60,\"lives\":1,\"paused\":true,\"phase\":\"in_progress\"}")
    full_fruit = restore("RR2{\"v\":2,\"stage\":1,\"fruit\":6,\"turns\":10,\"lives\":1,\"phase\":\"in_progress\"}")
    full_fruit_paused = restore("RR2{\"v\":2,\"stage\":1,\"fruit\":6,\"turns\":10,\"lives\":1,\"paused\":true,\"phase\":\"in_progress\"}")
    expired.phase == "lost"
    and Str.contains(wants(expired), "\"subscribe\":[]")
    and expired_paused.phase == "lost"
    and !expired_paused.paused
    and full_fruit.phase == "won"
    and Str.contains(wants(full_fruit), "\"subscribe\":[]")
    and full_fruit_paused.phase == "won"
    and !full_fruit_paused.paused
}

# Oracle 13: Crafted RR2 saves with last_ft > turns clamp cleanly, resolve_outcome guards U64 underflow, and closing Help at turns==0 with non-empty path omits "resume".
expect {
    r50 = restore("RR2{\"v\":2,\"stage\":1,\"pos\":30,\"tail\":[18,29],\"fruit\":1,\"last_ft\":50,\"turns\":1,\"lives\":1,\"phase\":\"in_progress\"}")
    r50_after = update(r50, 1, "d")
    r3 = restore("RR2{\"v\":2,\"stage\":1,\"pos\":30,\"tail\":[18,29],\"fruit\":1,\"last_ft\":3,\"turns\":1,\"lives\":1,\"phase\":\"in_progress\"}")
    r3_after = update(r3, 1, "d")
    r60 = restore("RR2{\"v\":2,\"stage\":1,\"pos\":29,\"tail\":[17,18,28],\"fruit\":1,\"last_ft\":60,\"turns\":0,\"lives\":1,\"dir\":\"d\",\"phase\":\"in_progress\",\"boost_cd\":0,\"invuln\":0}")
    r60_after = update(r60, 1, "e")
    unguarded_in = { ..r50, last_fruit_turn: 50, combo: 3 }
    unguarded_after = update(unguarded_in, 1, "d")
    help_path = restore("RR2{\"v\":2,\"stage\":1,\"turns\":0,\"path\":\"d\",\"lives\":1,\"phase\":\"in_progress\",\"help\":true}")
    help_closed = update(help_path, 1, "Escape")
    r50.last_fruit_turn == 1
    and r50_after.phase == "in_progress"
    and r50_after.fruit == 2
    and r50_after.combo == 1
    and r50_after.last_fruit_turn == 2
    and r3.last_fruit_turn == 1
    and r3_after.phase == "in_progress"
    and r3_after.fruit == 2
    and r3_after.combo == 1
    and r3_after.last_fruit_turn == 2
    and r60.last_fruit_turn == 0
    and r60_after.phase == "in_progress"
    and r60_after.fruit == 2
    and r60_after.combo == 1
    and r60_after.last_fruit_turn == 1
    and unguarded_after.phase == "in_progress"
    and unguarded_after.fruit == 2
    and unguarded_after.combo == 1
    and unguarded_after.last_fruit_turn == 2
    and !help_closed.show_help
    and !List.contains(help_closed.cues, "resume")
    and Str.contains(wants(help_closed), "\"subscribe\":[]")
}

