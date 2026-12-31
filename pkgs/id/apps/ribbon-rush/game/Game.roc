import lib.RocNum
import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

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
# - Near-miss Grazes earn bonus pts on Stages 2-3 or while dashing
#   (capped at 10 scoring grazes per stage, never while invulnerable).
# - Hint (t/hint) suggests a safe step toward fruit: -25 pts, max 3/stage.
# - Every rejected input sets an ERROR notice with zero game-state change
#   (no silent dead controls); the view always shows
#   GOAL and DANGER lines plus a state-aware Buttons row listing verbatim
#   command tokens that work exactly as typed in the current state.
# - Stages unlock in order (no 2/3 stage-skip); r/reset restarts the current
#   stage preserving seed/difficulty with score reset. Skill (v) can only
#   change on Stage 1 before any move/hint; after a loss v re-picks skill
#   for the retry (easing) and the retry starts shielded. Clearing the
#   final stage escalates skill for the new run. Pause/Help freeze ticks.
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
    hints : U64,
    notice : Str,
}

Game := {}.{
    State : EndlessState
    program : {
        init : U64 -> EndlessState,
        update : EndlessState, U64, Str -> EndlessState,
        view : EndlessState -> Str,
        layout : EndlessState, U64, U64 -> Str,
        records : EndlessState -> Str,
        wants : EndlessState -> Str,
        snapshot : EndlessState -> Str,
        restore : Str -> EndlessState,
    }
    program = { init: endless_init, update: endless_update, view: endless_view, layout: endless_layout, records: endless_records, wants: endless_wants, snapshot: endless_snapshot, restore: endless_restore }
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
wants = |m| OptionalCap.guard_wants(Bool.True, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| {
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
        hints: 0,
        notice: "",
    }
}

# Feedback for every rejection: ERROR notice + cue, no turn/time consumed
# and no game-state change beyond the notice/cues themselves.
reject : Model, Str -> Model
reject = |m, msg| { ..m, notice: "ERROR: ${msg}", cues: ["reject"] }

# Restart the current stage preserving seed + difficulty (score resets, so
# retrying can never farm carried points).
restart : Model -> Model
restart = |m| {
    ..init_stage(m.seed, m.difficulty, m.stage, if m.stage >= 2 { 2 } else { 1 }, 0),
    notice: "Stage ${m.stage.to_str()} restarted - score reset; seed and skill kept. Steer to start the clock.",
    cues: ["start"],
}

# Loss easing: retrying after a loss starts shielded for 2 turns (score
# still resets; v on the loss screen re-picks skill for the retry).
loss_retry : Model -> Model
loss_retry = |m| {
    ..restart(m),
    invuln: 2,
    notice: "Retry Stage ${m.stage.to_str()} - score reset; shielded for 2 turns after the loss. Steer to start the clock.",
}

# Skill may only change before a fresh Stage 1 run starts: not after a
# move, a hint, or on Stages 2-3 (where the carried score is at stake).
can_skill : Model -> Bool
can_skill = |m|
    m.stage == 1 and m.turns == 0 and m.path == "" and m.hints == 0 and m.bonus_pts == 0 and m.fruit == 0 and m.phase == "in_progress" and !m.paused and !m.show_help

init : U64 -> Model
init = |seed| init_stage(seed, 2, 1, 1, 0)

# Normalize incoming keyboard / control tokens without leaking raw control bytes.
is_escape : Str -> Bool
is_escape = |key|
    key == "Escape" or key == "esc" or key == "ESC" or Str.to_utf8(key) == [27]

# Case-insensitive aliases for the verbatim Buttons tokens, arrows/WASD and
# word commands (text box / Quake terminal share this path). Bracketed or
# otherwise decorated tokens are junk and are rejected, never executed.
normalize_key : Str -> Str
normalize_key = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) > 64 {
        ""
    } else if is_escape(raw) {
        "escape"
    } else {
        inner = bytes
        lower = RocText.text_of(List.map(inner, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
        if lower == "arrowup" or lower == "up" or lower == "north" or bytes == [27, 91, 65] or inner == [226, 134, 145] {
            "w"
        } else if lower == "arrowdown" or lower == "down" or lower == "south" or bytes == [27, 91, 66] or inner == [226, 134, 147] {
            "s"
        } else if lower == "arrowright" or lower == "right" or lower == "east" or bytes == [27, 91, 67] or inner == [226, 134, 146] {
            "d"
        } else if lower == "arrowleft" or lower == "left" or lower == "west" or bytes == [27, 91, 68] or inner == [226, 134, 144] {
            "a"
        } else if lower == "enter" or lower == "return" or raw == "\n" or raw == "\r" {
            "enter"
        } else if lower == " " or lower == "space" or lower == "spacebar" {
            "space"
        } else if lower == "escape" or lower == "esc" {
            "escape"
        } else if lower == "shed" {
            "x"
        } else if lower == "dash" or lower == "boost" {
            "e"
        } else if lower == "skill" or lower == "difficulty" {
            "v"
        } else if lower == "restart" or lower == "retry" {
            "reset"
        } else if lower == "pause" {
            "p"
        } else {
            lower
        }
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
    clock_active = m.turns > 0 and m.phase == "in_progress" and !m.paused and !m.show_help
    if RocCap.is_beat(raw_key) and !clock_active {
        # Clock ticks outside active play are not player input: stay silent.
        # ("tick" is the host beat token, indistinguishable from typed input.)
        m
    } else if key == "reset" or key == "r" {
        if m.phase == "lost" { loss_retry(m) } else { restart(m) }
    } else if m.show_help {
        if key == "h" or key == "?" or key == "help" or key == "escape" or key == "enter" or key == "space" {
            close_cues = if m.paused or m.phase != "in_progress" or m.turns == 0 { [] } else { ["resume"] }
            { ..m, show_help: Bool.False, notice: "", cues: close_cues }
        } else {
            reject(m, "Help is open - press escape, h, enter or space to close it first.")
        }
    } else if key == "h" or key == "?" or key == "help" {
        { ..m, show_help: Bool.True, notice: "", cues: ["help"] }
    } else if key == "p" or (key == "escape" and (m.phase == "in_progress" or m.paused)) {
        if m.paused {
            { ..m, paused: Bool.False, phase: "in_progress", notice: "", cues: ["resume"] }
        } else if m.phase == "in_progress" {
            { ..m, paused: Bool.True, phase: "paused", notice: "", cues: ["pause"] }
        } else {
            reject(m, "Nothing to pause - the stage is over. Use the Buttons row below.")
        }
    } else if key == "resume" {
        if m.paused {
            { ..m, paused: Bool.False, phase: "in_progress", notice: "", cues: ["resume"] }
        } else {
            reject(m, "Not paused - use the Buttons row below for this state.")
        }
    } else if m.paused {
        reject(m, "Paused - press p, escape or resume to run, r to restart the stage.")
    } else if m.phase == "won" {
        if (key == "n" or key == "next" or key == "enter" or key == "space") and m.stage < max_stage {
            next_lives = clamp(m.lives + 1, 2, 3)
            carry_bonus = score(m)
            next_m = init_stage(m.seed, m.difficulty, m.stage + 1, next_lives, carry_bonus)
            { ..next_m, notice: "Stage ${next_m.stage.to_str()}: ${stage_name(next_m.stage)} - score carried over, +1 life. Steer to start the clock.", cues: ["start"] }
        } else if (key == "enter" or key == "space") and m.stage >= max_stage {
            # Tier escalation: the new run steps skill up (Hard stays Hard).
            next_diff = clamp(m.difficulty + 1, 1, 3)
            escalated = if next_diff > m.difficulty { "skill escalated to ${level_name(next_diff)}" } else { "still on Hard" }
            { ..init_stage(m.seed, next_diff, 1, 1, 0), notice: "New run, ${escalated} - Stage 1: Garden Grid. Steer to start the clock.", cues: ["start"] }
        } else if key == "n" or key == "next" {
            next_diff = clamp(m.difficulty + 1, 1, 3)
            next_lives = clamp(m.lives + 1, 2, 3)
            carry_bonus = score(m) + 500
            next_m = init_stage(m.seed + 1, next_diff, 1, next_lives, carry_bonus)
            { ..next_m, notice: "Endless loop! Stage 1: ${stage_name(1)} (${level_name(next_diff)}) - score carried (+500 loop bonus), +1 life. Steer to start.", cues: ["start"] }
        } else {
            reject(m, "Stage clear - press n for the next stage or r to replay this one.")
        }
    } else if m.phase == "lost" {
        if key == "enter" or key == "space" {
            loss_retry(m)
        } else if key == "v" {
            # Loss easing: re-pick skill for the retry before restarting.
            next_diff = 1 + m.difficulty % 3
            { ..m, difficulty: next_diff, notice: "Skill for retry: ${level_name(next_diff)} - press enter or r to retry shielded, v again to change.", cues: [] }
        } else {
            reject(m, "Run over - press enter or r to retry this stage shielded, or v to re-pick skill first.")
        }
    } else if m.phase != "in_progress" {
        reject(m, "Stage is over - use the Buttons row below.")
    } else if clock_active and RocCap.is_beat(raw_key) {
        coast(m)
    } else if key == "t" or key == "hint" {
        hint_action(m)
    } else if key == "v" {
        if can_skill(m) {
            next_diff = 1 + m.difficulty % 3
            { ..m, difficulty: next_diff, notice: "Skill: ${level_name(next_diff)} - clock ${tick_ms({ ..m, difficulty: next_diff }).to_str()} ms. v again to change, or steer to start." }
        } else {
            reject(m, "Skill is locked once the run starts - it can only change on Stage 1 before any move or hint.")
        }
    } else if key == "2" or key == "3" {
        reject(m, "Stages unlock in order - clear Stage ${m.stage.to_str()} to reach the next one. No stage-skip.")
    } else if key == "n" or key == "next" {
        reject(m, "Next stage unlocks when you clear this one - eat all ${fruit_target(m.stage).to_str()} fruits first.")
    } else if key == "enter" or key == "space" or key == "escape" {
        reject(m, "That does nothing mid-run - steer with w a s d, x shed, e dash, hint for a tip.")
    } else if key == "e" {
        dash(m)
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" {
        step(m, key)
    } else if key == "." and m.turns > 0 and move_to(m.pos, heading(m)) == m.pos {
        # Legacy replay token: coasting into a wall (recorded in RR1 paths).
        step(m, ".")
    } else if key == "." {
        reject(m, "No waiting - the clock coasts you forward. Steer, shed x, dash e or pause p.")
    } else {
        reject(m, "Unknown command - use the Buttons row below (labels work exactly as typed).")
    }
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Goal positions per stage & seed parity.
goal_at : U64, U64, U64 -> U64
goal_at = |stage, seed, fruit| {
    order =
        if stage == 1 {
            if seed % 2 == 0 { [16, 31, 75, 83, 67, 49] } else { [16, 67, 83, 75, 31, 49] }
        } else if stage == 2 {
            if seed % 2 == 0 { [19, 41, 84, 79, 57, 24] } else { [19, 57, 79, 84, 41, 24] }
        } else {
            if seed % 2 == 0 { [20, 42, 85, 78, 34, 62, 50] } else { [20, 34, 78, 85, 42, 62, 50] }
        }
    match List.get(order, fruit) {
        Ok(p) => p
        Err(_) => 99
    }
}

goal : Model -> U64
goal = |m| goal_at(m.stage, m.seed, m.fruit)

bonus_tile : U64 -> U64
bonus_tile = |stage|
    if stage == 1 { 24 } else if stage == 2 { 6 } else { 15 }

bonus_spawn_tile : Model -> U64
bonus_spawn_tile = |m| bonus_tile(m.stage)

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
            dx = RocNum.abs_diff(px, sx)
            dy = RocNum.abs_diff(py, sy)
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
            RocNum.abs_diff(px, hx) + RocNum.abs_diff(py, hy) == 1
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

# Hint (T/Hint): safest greedy step toward the fruit. Real cost (-25 pts,
# deducted in score) and a hard cap of 3 per stage, so it cannot be farmed
# as a free autopilot; it never advances the clock.
hint_dist : Model, Str -> U64
hint_dist = |m, dir|
    if dir == "" {
        999
    } else {
        dest = move_to(m.pos, dir)
        grow = dest == goal(m)
        kept = if grow { m.tail } else { List.drop_first(m.tail, 1) }
        blocked =
            dest == m.pos
            or (opposite(dir, heading(m)) and List.len(m.tail) >= 2 and m.turns > 0)
            or rock_at(m.stage, dest)
            or tangled(kept, dest)
            or (m.invuln == 0 and (any_hazard(m, dest, m.turns) or any_hazard(m, dest, m.turns + 1) or (m.stage >= 3 and dest == stalker_next_pos(m))))
        if blocked {
            999
        } else {
            RocNum.abs_diff(dest % board_w, goal(m) % board_w) + RocNum.abs_diff(dest / board_w, goal(m) / board_w)
        }
    }

hint_dir : Model -> Str
hint_dir = |m|
    List.fold(["w", "a", "s", "d"], "", |best, dir| if hint_dist(m, dir) < hint_dist(m, best) { dir } else { best })

dir_name : Str -> Str
dir_name = |dir|
    if dir == "w" { "north (w)" }
    else if dir == "s" { "south (s)" }
    else if dir == "a" { "west (a)" }
    else { "east (d)" }

hint_action : Model -> Model
hint_action = |m|
    if m.hints >= 3 {
        reject(m, "No hints left this stage (3/3 used) - trust the + telegraphs and the DANGER line.")
    } else {
        dir = hint_dir(m)
        used = m.hints + 1
        msg =
            if dir == "" {
                "Hint ${used.to_str()}/3 (-25 pts): no safe step - shed x to reverse, dash e through, or pause p to plan."
            } else {
                "Hint ${used.to_str()}/3 (-25 pts): head ${dir_name(dir)} toward the fruit at ${(1 + goal(m) % board_w).to_str()},${(1 + goal(m) / board_w).to_str()}."
            }
        { ..m, hints: used, notice: msg, cues: ["hint"] }
    }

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
    if m.boost_cd > 0 {
        reject(m, "Dash cooling down (${m.boost_cd.to_str()} turns) - steer or shed meanwhile.")
    } else if List.len(m.tail) < 2 {
        reject(m, "Dash needs 2 tail segments to spend - eat a fruit to grow first.")
    } else {
        dir = heading(m)
        mid = move_to(m.pos, dir)
        if mid == m.pos {
            reject(m, "Dash blocked by the wall ahead - turn first, then dash.")
        } else if rock_at(m.stage, mid) {
            reject(m, "Dash blocked by the rock ahead - turn first, then dash.")
        } else if tangled(List.drop_first(m.tail, 2), mid) {
            reject(m, "Dash blocked by your ribbon ahead - turn or shed x first, then dash.")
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
    # Reversal directly into your own ribbon is refused (free, with notice)
    # unless you shed first.
    if opposite(key, heading(m)) and List.len(m.tail) >= 2 and m.turns > 0 {
        if m.shed {
            reject(m, "Can't reverse into your ribbon - shed is spent, loop around instead.")
        } else {
            reject(m, "Can't reverse into your ribbon - press x to shed your tail first.")
        }
    } else {
        p = move_to(m.pos, key)
        cut = key == "x" and !m.shed
        if key == "x" and m.shed {
            reject(m, "Shed already spent this stage - the $ bonus star refills it.")
        } else if key == "x" and List.len(m.tail) == 0 {
            reject(m, "Nothing to shed - your tail is already empty, so x stays ready.")
        } else if key == "." and m.turns > 0 and move_to(m.pos, heading(m)) == m.pos {
            apply_damage(m, m.pos, m.tail, m.turns + 1, ".", Bool.False)
        } else if p == m.pos and !cut {
            reject(m, "Wall - that bump costs no time. Steer another way before the clock coasts you.")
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
            notice: "",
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
            notice: "Hit - life lost, respawned shielded for 4 turns. Fruit progress kept.",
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
        # Graze points cap at 10 scoring grazes/stage and never pay out
        # while invulnerable, so oscillating by a hazard cannot farm score.
        graze_add = if grazed and m.grazes < 10 and m.invuln == 0 and (m.stage >= 2 or is_dash) { 10 } else { 0 }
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
            notice: "",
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
    # Classic Normal clear bonus is unchanged (seed-0 route still scores 781);
    # Hard pays +100 more, Easy 100 less, so skill choice is scored honestly.
    clear_base = if m.difficulty == 3 { 220 } else if m.difficulty == 1 { 20 } else { 120 }
    clear_bonus = if m.phase == "won" { clear_base + left + (if m.shed { 0 } else { 30 }) } else { 0 }
    base = 100 * m.fruit + m.bonus_pts + clear_bonus
    penalty = 25 * m.hints
    if base >= penalty { base - penalty } else { 0 }
}

# Letter grade: clear grades scale with stage (carried score included);
# a loss grades D when one fruit short, F otherwise.
grade : Model -> Str
grade = |m|
    if m.phase == "won" {
        if score(m) >= 850 * m.stage { "S" }
        else if score(m) >= 750 * m.stage { "A" }
        else if score(m) >= 650 * m.stage { "B" }
        else { "C" }
    } else if m.phase == "lost" {
        if m.fruit + 1 >= fruit_target(m.stage) { "D" } else { "F" }
    } else {
        "-"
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
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |m| {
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
            { key: "hints", value: RocJson.Number(m.hints.to_str()) },
            { key: "grade", value: RocJson.String(grade(m)) },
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
snapshot = |m| {
    replay = play({ ..init(m.seed), difficulty: m.difficulty }, m.path)
    if m.stage == 1 and m.lives == 1 and !m.paused and !m.show_help and m.bonus_pos == no_bonus and !m.bonus_taken and m.bonus_pts == 0 and m.grazes == 0 and m.boost_cd == 0 and m.invuln == 0 and m.hints == 0 and m.notice == "" and List.len(Str.to_utf8(m.path)) <= 60 and replay == m {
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
                { key: "hints", value: RocJson.Number(m.hints.to_str()) },
                { key: "notice", value: RocJson.String(sanitize_notice(m.notice)) },
            ]),
        )
        "RR2${payload}"
    }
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
                # Lives can never exceed the stage number (Stage 1 starts
                # with 1, each clear adds one), so forged extra lives cap.
                lives = clamp(json_u64(doc, "lives", 1), 0, stage)
                turns = clamp(json_u64(doc, "turns", 0), 0, turn_limit(stage))
                # At most one fruit per turn: fruit beyond turns is forged.
                fruit = clamp(clamp(json_u64(doc, "fruit", 0), 0, fruit_target(stage)), 0, turns)
                raw_phase = json_str(doc, "phase", "in_progress")
                phase_ok =
                    if raw_phase == "won" or raw_phase == "lost" or raw_phase == "paused" { raw_phase }
                    else { "in_progress" }
                paused_flag = json_bool(doc, "paused", Bool.False) or phase_ok == "paused"
                active = phase_ok == "in_progress" or phase_ok == "paused"
                # Phase must be earned, not merely claimed: a forged "won"
                # without the fruit, or "lost" with lives/time left, is
                # downgraded to live play. (RR2 is unsigned, so this bounds
                # forgery to consistent states rather than eliminating it.)
                phase =
                    if phase_ok == "won" and fruit >= fruit_target(stage) and lives > 0 { "won" }
                    else if active and lives == 0 { "lost" }
                    else if active and fruit >= fruit_target(stage) { "won" }
                    else if active and turns >= turn_limit(stage) { "lost" }
                    else if phase_ok == "lost" and (lives == 0 or turns >= turn_limit(stage)) { "lost" }
                    else if paused_flag { "paused" }
                    else { "in_progress" }
                paused = phase == "paused"
                live = phase == "in_progress" or phase == "paused"
                entry = turns == 0
                raw_dir = json_str(doc, "dir", "d")
                dir = if entry { "d" } else if raw_dir == "w" or raw_dir == "a" or raw_dir == "s" or raw_dir == "d" { raw_dir } else { "d" }
                invuln = clamp(json_u64(doc, "invuln", 0), 0, if entry { 2 } else { 4 })
                raw_stalker = clamp(json_u64(doc, "stalker", if stage >= 3 { 86 } else { no_bonus }), 0, no_bonus)
                # The Stage 3 stalker never vanishes or sits in a rock.
                stalker = if stage < 3 { no_bonus } else if entry or raw_stalker >= 99 or rock_at(stage, raw_stalker) { 86 } else { raw_stalker }
                raw_pos = clamp(json_u64(doc, "pos", 12), 0, 98)
                probe = { ..init_stage(seed, difficulty, stage, 1, 0), turns: turns, stalker: stalker }
                # A live head can never sit in a rock, on the uneaten fruit,
                # or unshielded on a hazard tile; crafted saves respawn at
                # the stage entrance. A turns==0 state is a stage entry.
                pos =
                    if entry { 12 }
                    else if phase != "lost" and rock_at(stage, raw_pos) { 12 }
                    else if live and raw_pos == goal_at(stage, seed, fruit) { 12 }
                    else if live and invuln == 0 and any_hazard(probe, raw_pos, turns) { 12 }
                    else { raw_pos }
                bonus_taken = !entry and json_bool(doc, "bonus_taken", Bool.False)
                raw_bonus = clamp(json_u64(doc, "bonus_pos", no_bonus), 0, no_bonus)
                bonus_ttl_raw = clamp(json_u64(doc, "bonus_ttl", 0), 0, 12)
                # The bonus star only ever sits on its stage spawn tile,
                # after fruit 3, untaken, with time left on its clock.
                bonus_valid = !entry and raw_bonus == bonus_tile(stage) and fruit >= 3 and !bonus_taken and bonus_ttl_raw > 0 and raw_bonus != pos
                bonus_pos = if bonus_valid { raw_bonus } else { no_bonus }
                bonus_ttl = if bonus_valid { bonus_ttl_raw } else { 0 }
                # Bonus-point caps are the most a legit run can hold by
                # stage (carried score + combo/star/dash/graze earnings);
                # a stage entry can only hold the carried score.
                bonus_cap =
                    if stage == 1 { if entry { 0 } else { 450 } }
                    else if stage == 2 { if entry { 1300 } else { 2200 } }
                    else if entry { 3000 } else { 4000 }
                raw_path = sanitize_path(json_str(doc, "path", ""))
                {
                    seed: seed,
                    difficulty: difficulty,
                    stage: stage,
                    pos: pos,
                    tail: if entry { [0, 11] } else { decode_tail(doc, stage, pos, 3 + fruit, phase == "lost") },
                    fruit: fruit,
                    shed: !entry and json_bool(doc, "shed", Bool.False),
                    lives: lives,
                    turns: turns,
                    combo: clamp(json_u64(doc, "combo", 0), 0, fruit),
                    last_fruit_turn: if fruit == 0 { 0 } else { clamp(json_u64(doc, "last_ft", 1), 1, turns) },
                    bonus_pos: bonus_pos,
                    bonus_ttl: bonus_ttl,
                    bonus_taken: bonus_taken,
                    bonus_pts: clamp(json_u64(doc, "bonus_pts", 0), 0, bonus_cap),
                    grazes: clamp(json_u64(doc, "grazes", 0), 0, turns),
                    boost_cd: if entry { 0 } else { clamp(json_u64(doc, "boost_cd", 0), 0, 4) },
                    invuln: invuln,
                    stalker: stalker,
                    heading_dir: dir,
                    phase: phase,
                    paused: paused,
                    show_help: json_bool(doc, "help", Bool.False),
                    path: RocText.text_of(List.take_first(Str.to_utf8(raw_path), turns)),
                    cues: decode_cues(doc),
                    hints: clamp(json_u64(doc, "hints", 0), 0, 3),
                    notice: sanitize_notice(json_str(doc, "notice", "")),
                }
            }
    }
}

# Tail length is at most 3 + fruit (start 2, +1 per fruit, +1 for the
# segment appended on a fatal fruit step); segments are unique, never in
# rocks. A terminal collision can leave the head on its own ribbon.
# The last segment always touches the head.
decode_tail : RocJson, U64, U64, U64, Bool -> List(U64)
decode_tail = |doc, stage, pos, cap, lost|
    match RocJson.get(doc, "tail") {
        Err(_) => []
        Ok(val) =>
            match RocJson.as_array(val) {
                Err(_) => []
                Ok(items) => {
                    folded = List.fold(items, [], |acc, item| {
                        tp = clamp(parse_json_u64(item, 0), 0, 98)
                        if List.len(acc) >= cap or List.len(acc) >= max_tail_cap or rock_at(stage, tp) or (!lost and tp == pos) or List.contains(acc, tp) {
                            acc
                        } else {
                            List.append(acc, tp)
                        }
                    })
                    if List.len(folded) == 0 {
                        folded
                    } else {
                        last = List.get(folded, List.len(folded) - 1) ?? 99
                        if RocNum.abs_diff(last % board_w, pos % board_w) + RocNum.abs_diff(last / board_w, pos / board_w) == 1 {
                            folded
                        } else {
                            []
                        }
                    }
                }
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
                                    known = List.contains(["start", "move", "fruit", "combo", "bonus", "shed", "dash", "graze", "hurt", "win", "loss", "pause", "resume", "help", "hint", "reject"], clean)
                                    if known and !List.contains(acc, clean) { List.append(acc, clean) } else { acc }
                                }
                                Err(_) => acc
                            }
                        })
            }
    }

# --- Pure helpers (overflow-safe U64 parsing & sanitization) -----------------
clamp : U64, U64, U64 -> U64
clamp = |val, lo, hi| if val < lo { lo } else if val > hi { hi } else { val }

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

sanitize_notice : Str -> Str
sanitize_notice = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), 140), [], |acc, b|
        if b >= 32 and b <= 126 {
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

# Dash is only offered when it would actually fire: off cooldown, enough
# tail to spend, and the mid tile is not a wall, rock, or kept ribbon.
dash_available : Model -> Bool
dash_available = |m| {
    mid = move_to(m.pos, heading(m))
    m.boost_cd == 0 and List.len(m.tail) >= 2 and mid != m.pos and !rock_at(m.stage, mid) and !tangled(List.drop_first(m.tail, 2), mid)
}

# State-aware Buttons row: verbatim command tokens, each valid exactly as
# typed in the current state (deck, text box, and Quake terminal alike).
buttons : Model -> Str
buttons = |m|
    if m.show_help {
        "Buttons: h ? help enter space escape r reset"
    } else if m.paused {
        "Buttons: p escape resume h ? help r reset"
    } else if m.phase == "won" and m.stage < max_stage {
        "Buttons: n next enter space r reset h ? help"
    } else if m.phase == "won" {
        "Buttons: n next enter space r reset h ? help"
    } else if m.phase == "lost" {
        "Buttons: enter space r reset v skill h ? help"
    } else {
        shed_btn = if !m.shed and List.len(m.tail) > 0 { " x shed" } else { "" }
        dash_btn = if dash_available(m) { " e dash" } else { "" }
        hint_btn = if m.hints < 3 { " t hint" } else { "" }
        skill_btn = if can_skill(m) { " v skill" } else { "" }
        "Buttons: w a s d up down left right${shed_btn}${dash_btn}${hint_btn}${skill_btn} p pause escape h ? help r reset"
    }

goal_line : Model -> Str
goal_line = |m|
    if m.phase == "won" and m.stage < max_stage {
        "GOAL: Stage ${m.stage.to_str()}/3 clear (grade ${grade(m)}) - press n for Stage ${(m.stage + 1).to_str()}; clear all 3 stages to win the run."
    } else if m.phase == "won" {
        "GOAL: Complete - all 3 stages clear (grade ${grade(m)}, ${score(m).to_str()} pts). n loops endlessly (+500 bonus), enter starts fresh at escalated skill."
    } else if m.phase == "lost" {
        "GOAL: Eat ${fruit_target(m.stage).to_str()} fruits (*) on Stage ${m.stage.to_str()}/3 - run ended at ${m.fruit.to_str()}/${fruit_target(m.stage).to_str()} (grade ${grade(m)}). enter retries shielded; v re-picks skill."
    } else {
        "GOAL: Eat ${fruit_target(m.stage).to_str()} fruits (*) on Stage ${m.stage.to_str()}/3 (${stage_name(m.stage)}) before ${turn_limit(m.stage).to_str()} turns run out; clear all 3 stages to win."
    }

danger_line : Model -> Str
danger_line = |m| {
    limit = turn_limit(m.stage)
    time_left = if limit >= m.turns { limit - m.turns } else { 0 }
    ahead = move_to(m.pos, heading(m))
    tip = List.first(m.tail) ?? 99
    if m.phase == "won" or m.phase == "lost" {
        "DANGER: none - stage over."
    } else if m.paused {
        "DANGER: frozen while paused - the clock is stopped."
    } else if m.invuln > 0 {
        "DANGER: shielded for ${m.invuln.to_str()} more turns - hazards cannot hurt you, but rocks and your tail can."
    } else if any_hazard(m, m.pos, m.turns + 1) or (m.stage >= 3 and m.pos == stalker_next_pos(m)) {
        "DANGER: hazard moving onto your tile (+) - move now; do not shed or wait."
    } else if ahead == m.pos {
        "DANGER: wall straight ahead - turn now; coasting into it costs a life."
    } else if rock_at(m.stage, ahead) {
        "DANGER: rock straight ahead - turn; dash cannot pass a rock."
    } else if any_hazard(m, ahead, m.turns) or any_hazard(m, ahead, m.turns + 1) or (m.stage >= 3 and ahead == stalker_next_pos(m)) {
        "DANGER: hazard moving onto the tile ahead (+) - turn, shed or dash through."
    } else if tangled(m.tail, ahead) and (ahead != tip or ahead == goal(m)) {
        "DANGER: your own ribbon is straight ahead - turn or shed x."
    } else if near_hazard(m, m.pos, m.turns) {
        "DANGER: hazard adjacent - slip past for a graze bonus, do not step onto +."
    } else if time_left <= 8 {
        "DANGER: only ${time_left.to_str()} turns left for ${(fruit_target(m.stage) - m.fruit).to_str()} fruit - hurry."
    } else if m.lives <= 1 {
        "DANGER: last life - one hit ends the run. Hazards telegraph with +."
    } else {
        "DANGER: clear ahead - hazards telegraph their next tile with +."
    }
}

view_help : Model -> Str
view_help = |m| {
    notice_line =
        if m.notice == "" { "Press h, ?, enter, space or escape to close help." }
        else if Str.starts_with(m.notice, "ERROR:") { m.notice }
        else { "Notice: ${m.notice}" }
    Str.join_with(
        [
            "RIBBON RUSH — HELP & LEGEND (S${m.stage.to_str()}: ${stage_name(m.stage)})",
            goal_line(m),
            danger_line(m),
            "+------------------------------------------------+",
            "| Stages unlock in order:                        |",
            "|   1. Garden Grid   (Rail beetle !)             |",
            "|   2. Rail Crossing (+ Vertical sentinel S)     |",
            "|   3. Neon Gauntlet (+ Stalker pursuit AI K)    |",
            "|                                                |",
            "| Symbols: @ Head  o Tail  # Rock  * Fruit       |",
            "|   $ Bonus Star (+150 & refills Shed)           |",
            "|   + Next-turn hazard telegraph                 |",
            "|                                                |",
            "| Tactics: x sheds tail to reverse once/stage.   |",
            "|   e dashes 2 tiles (costs 2 tail, skips mid!). |",
            "|   hint/t: safe-step tip, -25 pts, max 3/stage. |",
            "|   Graze near hazards: +10, max 10 scored.      |",
            "|                                                |",
            "| Controls: w a s d / arrows / up-down-left-right|",
            "|   p/escape pause  h/? help  v skill (pre-run)  |",
            "|   n next stage on clear  r restart stage       |",
            "|   (r keeps seed+skill; score resets)           |",
            "+------------------------------------------------+",
            notice_line,
            buttons(m),
        ],
        "\n",
    )
}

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
        status =
            if m.paused { "PAUSED - p/escape to resume, h/? for help, r to restart stage" }
            else if m.phase == "won" and m.stage < max_stage { "WIN! Stage ${m.stage.to_str()} clear (grade ${grade(m)})! Press n for ${stage_name(m.stage + 1)}." }
            else if m.phase == "won" { "GRAND VICTORY! All 3 stages conquered (grade ${grade(m)})!" }
            else if m.phase == "lost" and rock_at(m.stage, m.pos) { "Hit a rock. enter retries this stage shielded." }
            else if m.phase == "lost" and tangled(m.tail, m.pos) { "Tangled in your ribbon! enter retries this stage shielded." }
            else if m.phase == "lost" and m.turns >= limit { "Time up! enter retries this stage shielded." }
            else if m.phase == "lost" { "Run ended. enter retries this stage shielded; v re-picks skill." }
            else if m.bonus_pos < 99 and m.bonus_ttl > 0 { "Bonus $ (${m.bonus_ttl.to_str()}t) at ${(1 + m.bonus_pos % board_w).to_str()},${(1 + m.bonus_pos / board_w).to_str()}   Fruit * at ${(1 + goal(m) % board_w).to_str()},${(1 + goal(m) / board_w).to_str()}" }
            else { "Eat * at ${(1 + goal(m) % board_w).to_str()},${(1 + goal(m) / board_w).to_str()}   Avoid ! S K and +" }
        notice_line = if m.notice == "" { "" } else if Str.starts_with(m.notice, "ERROR:") { "\n${m.notice}" } else { "\nNotice: ${m.notice}" }
        "RIBBON RUSH  S${m.stage.to_str()}: ${stage_name(m.stage)}  ${level(m)}  ${score(m).to_str()} pts  HP:${m.lives.to_str()}${combo_txt}\n${goal_line(m)}\n${board}\nFruit ${m.fruit.to_str()}/${fruit_target(m.stage).to_str()}  Time ${time_left.to_str()}  Shed ${cut}  Dash ${dash_txt}  Graze ${m.grazes.to_str()}  Hints ${m.hints.to_str()}/3\n${danger_line(m)}\n${status}${notice_line}\n${buttons(m)}"
    }

# --- Named-Oracle Expect Tests -----------------------------------------------

# Oracle 1: Classic Stage 1 route reproduces exact win outcome and score 781.
finish : Model
finish = play(init(0), "ddddddddssssssaaaaaaaawwwdddd")
expect finish.phase == "won" and finish.turns == 29 and score(finish) == 781
expect List.len(finish.tail) == 8 and finish.pos == 49
expect play(init(0), "dddd").fruit == 1 and List.len(play(init(0), "dddd").tail) == 3
expect play(init(0), "da").pos == play(init(0), "d").pos and play(init(0), "da").turns == 1 and Str.contains(play(init(0), "da").notice, "reverse") and play(init(0), "dxa").phase == "in_progress"
expect play(init(0), "xx").turns == play(init(0), "x").turns and Str.contains(play(init(0), "xx").notice, "Shed already spent")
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
expect play(init(2), "dv").pos == play(init(2), "d").pos and Str.contains(play(init(2), "dv").notice, "Skill is locked")
expect {
    halfway = play(init(3), "vdddxds")
    restore(snapshot(halfway)) == halfway and halfway.shed
}

# Oracle 2: Legacy difficulty ring, reset, and RR1 snapshot safety.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvvz").difficulty == 2 and play(init(0), "vvvz").turns == 0 and Str.contains(play(init(0), "vvvz").notice, "Unknown command")
expect play(init(0), "?").show_help and !play(init(0), "??").show_help
expect update(init(0), 0, "tick").turns == 0 and !Str.starts_with(update(init(0), 0, "tick").notice, "ERROR:")
expect update(finish, 1, "reset").stage == 1 and update(finish, 1, "reset").turns == 0 and score(update(finish, 1, "reset")) == 0 and Str.contains(update(finish, 1, "reset").notice, "score reset")
expect play(finish, "vwasdx").phase == "won" and play(finish, "vwasdx").pos == finish.pos and score(play(finish, "vwasdx")) == 781 and Str.contains(play(finish, "vwasdx").notice, "Stage clear")
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("RR104") == init(0) and restore("RR152?") == init(0)
expect restore("RR102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect (wants(init(0)) == "{}")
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
    and (wants(paused) == "{}")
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
    and (wants(helped) == "{}")
    and Str.contains(view(helped), "HELP & LEGEND")
    and !closed.show_help
    and !closed.paused
    and !Str.contains(closed.path, "e")
}

# Oracle 4: Multi-stage progression advances Stage 1 -> Stage 2 -> Stage 3 with
# distinct AI; the old 2/3 stage-skip is refused (stages unlock in order).
expect {
    s2 = update(finish, 1, "n")
    skip = update(init(0), 1, "3")
    s3 = init_stage(0, 2, 3, 2, 0)
    s2.stage == 2 and s2.lives == 2 and s2.bonus_pts == 781 and sentinel_pos(s2, 0) < 99
    and skip.stage == 1 and skip.turns == 0 and Str.contains(skip.notice, "unlock in order")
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
    reset_m.stage == 1 and reset_m.turns == 0 and reset_m.pos == 12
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
    and (wants(expired) == "{}")
    and expired_paused.phase == "lost"
    and !expired_paused.paused
    and full_fruit.phase == "won"
    and (wants(full_fruit) == "{}")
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
    and r60.last_fruit_turn == 0 and r60.pos == 12 and r60.fruit == 0 and r60.tail == [0, 11]
    and r60_after.phase == "in_progress"
    and r60_after.pos == 14 and r60_after.fruit == 0
    and r60_after.combo == 0
    and r60_after.last_fruit_turn == 0
    and unguarded_after.phase == "in_progress"
    and unguarded_after.fruit == 2
    and unguarded_after.combo == 1
    and unguarded_after.last_fruit_turn == 2
    and !help_closed.show_help
    and !List.contains(help_closed.cues, "resume")
    and (wants(help_closed) == "{}")
}

# Oracle 14: Stage 2 played to completion by hand-traced route (fruit at turns
# 7/9/18/23/25/28, combo adds 25+50+75+100+125, no grazes/dashes/star):
# score = 600 fruit + (781 carried + 375 combo) + 120 clear + 40 time + 30 shed.
expect {
    s2 = update(finish, 1, "n")
    s2_win = play(s2, "dddddddssddssasasaaaaaawwwww")
    s3 = update(s2_win, 1, "n")
    s2_win.phase == "won" and s2_win.turns == 28 and s2_win.fruit == 6
    and score(s2_win) == 1946 and grade(s2_win) == "S"
    and s3.stage == 3 and s3.lives == 3 and s3.bonus_pts == 1946 and s3.stalker == 86
}

# Oracle 15: Stage 3 final fruit wins the run; enter starts a new run with
# skill escalated, n on the final stage is refused. Derivation: seed 0
# Stage 3 fruit order ends at 50, so "w" from 61 eats fruit 7 on turn 41.
# No combo add (last_fruit_turn 0 is >10 turns back, combo resets to 1) and
# no graze (turn-41 beetle 47 / sentinel 71 / stalker 86 are all >=3 tiles
# from 50), so score = 700 fruit + 1946 carried + 120 clear + 35 time left
# (76 - 41, post-move turns) + 30 unused shed = 2831.
expect {
    pre = { ..init_stage(0, 2, 3, 3, 1946), pos: 61, tail: [63, 62], fruit: 6, turns: 40, heading_dir: "a", stalker: 86, invuln: 0 }
    won = update(pre, 1, "w")
    again = update(won, 1, "enter")
    looped = update(won, 1, "n")
    won.phase == "won" and won.fruit == 7 and score(won) == 2831 and grade(won) == "S"
    and Str.contains(view(won), "GRAND VICTORY") and Str.contains(view(won), "Buttons: n next enter space r reset h ? help")
    and looped.stage == 1 and looped.difficulty == 3 and looped.bonus_pts == 3331
    and Str.contains(looped.notice, "Endless loop!")
    and again.stage == 1 and again.difficulty == 3 and again.turns == 0 and again.bonus_pts == 0
    and Str.contains(again.notice, "skill escalated to Hard")
}

# Oracle 16: Rock death loses the run; enter retries the same stage keeping
# seed+skill with score reset, shielded. Mid-run r also preserves setup.
expect {
    pre = { ..init_stage(0, 3, 2, 1, 900), pos: 24, tail: [22, 23], turns: 5, heading_dir: "d", invuln: 0 }
    dead = update(pre, 1, "d")
    retry = update(dead, 1, "Enter")
    mid_reset = update(play(update(finish, 1, "Next"), "dd"), 1, "r")
    hard_reset = update(play(init(0), "vd"), 1, "r")
    dead.phase == "lost" and dead.lives == 0 and grade(dead) == "F"
    and Str.contains(view(dead), "GOAL:") and Str.contains(view(dead), "DANGER: none")
    and Str.contains(view(dead), "Buttons: enter space r reset v skill h ? help")
    and retry.stage == 2 and retry.difficulty == 3 and retry.lives == 2 and retry.turns == 0 and retry.bonus_pts == 0 and retry.invuln == 2
    and mid_reset.stage == 2 and mid_reset.difficulty == 2 and mid_reset.bonus_pts == 0 and mid_reset.turns == 0
    and hard_reset.stage == 1 and hard_reset.difficulty == 3 and hard_reset.turns == 0
}

# Oracle 17: GOAL/DANGER/Buttons rows are state-aware and every verbatim
# Buttons token works exactly as typed; bracketed labels are junk.
expect {
    paused = update(play(init(0), "d"), 1, "p")
    helped = update(init(0), 1, "?")
    Str.contains(view(init(0)), "GOAL: Eat 6 fruits")
    and Str.contains(view(init(0)), "DANGER:")
    and Str.contains(view(init(0)), "Buttons: w a s d up down left right x shed e dash t hint v skill p pause escape h ? help r reset")
    and !Str.contains(view(play(init(0), "d")), " v skill")
    and update(init(0), 1, "v").difficulty == 3 and update(init(0), 1, "skill").difficulty == 3
    and update(init(0), 1, "UP").pos == 1 and update(init(0), 1, "↑").pos == 1
    and update(init(0), 1, "hint").hints == 1
    and Str.starts_with(update(init(0), 1, "[hint]").notice, "ERROR:") and update(init(0), 1, "[hint]").hints == 0
    and Str.contains(view(paused), "Buttons: p escape resume h ? help r reset") and !update(paused, 1, "resume").paused
    and Str.contains(view(finish), "Buttons: n next enter space r reset h ? help") and update(finish, 1, "n").stage == 2
    and Str.contains(view(helped), "Buttons: h ? help enter space escape r reset")
}

# Oracle 18: No silent dead controls - wall, dash cooldown/short tail, empty
# shed, paused input, unknown words, mid-run Enter, stray Resume all notice.
expect {
    wall = play(init(0), "ww")
    dash_cd = play(init(0), "ee")
    dash_short = update({ ..init(0), tail: [11] }, 1, "e")
    shed_empty = update({ ..init(0), tail: [] }, 1, "x")
    paused_move = update(update(play(init(0), "d"), 1, "p"), 1, "d")
    wall.turns == 1 and wall.pos == 1 and Str.contains(wall.notice, "Wall")
    and dash_cd.turns == 1 and Str.contains(dash_cd.notice, "cooling down")
    and Str.contains(dash_short.notice, "needs 2 tail")
    and Str.contains(shed_empty.notice, "Nothing to shed") and !shed_empty.shed
    and paused_move.turns == 1 and Str.contains(paused_move.notice, "Paused")
    and Str.contains(update(init(0), 1, "frobnicate").notice, "Unknown command")
    and Str.contains(update(play(init(0), "d"), 1, "enter").notice, "mid-run")
    and Str.contains(update(init(0), 1, "resume").notice, "Not paused")
}

# Oracle 19: Hint suggests a safe step, costs 25 pts each, caps at 3/stage,
# and round-trips through the additive RR2 hints/notice fields.
expect {
    m = play(init(0), "dddd")
    h1 = update(m, 1, "hint")
    h3 = update(update(h1, 1, "t"), 1, "Hint")
    h4 = update(h3, 1, "t")
    m.fruit == 1 and score(m) == 100
    and h1.hints == 1 and h1.turns == 4 and score(h1) == 75 and Str.contains(h1.notice, "south (s)")
    and h3.hints == 3 and score(h3) == 25
    and h4.hints == 3 and score(h4) == 25 and Str.contains(h4.notice, "No hints left")
    and Str.starts_with(snapshot(h1), "RR2") and restore(snapshot(h1)) == h1
}

# Oracle 20: Graze points pay once per near miss but cap at 10 scoring
# grazes/stage and never pay while invulnerable (no oscillation farming).
# Derivation: grazes are judged at the post-move turn (near_hazard at the
# new turn count in resolve_outcome). From pos 45, "d" lands on 46; with
# base turns 14 -> 15 the row-4 beetle moves 48 -> 47, ending adjacent
# east of 46 (sentinel 16 -> 5, nowhere near), so it grazes without a hit.
# (Base turns 1 -> 2 would end the beetle on 48, two tiles away: no graze.)
expect {
    base = { ..init_stage(0, 2, 2, 2, 0), pos: 45, tail: [43, 44], turns: 14, heading_dir: "d", invuln: 0 }
    paid = update(base, 1, "d")
    capped = update({ ..base, grazes: 10 }, 1, "d")
    shielded = update({ ..base, invuln: 2 }, 1, "d")
    paid.pos == 46 and paid.grazes == 1 and paid.bonus_pts == 10
    and capped.grazes == 11 and capped.bonus_pts == 0
    and shielded.grazes == 1 and shielded.bonus_pts == 0
}

# Oracle 21: Forged RR2 phases are downgraded to live play, bonus points are
# bounded, live heads/tails are sanitized out of rocks, and pre-hint RR2
# saves (no hints/notice fields) still restore with defaults.
expect {
    forged_win = restore("RR2{\"v\":2,\"stage\":1,\"fruit\":0,\"lives\":1,\"turns\":5,\"phase\":\"won\"}")
    forged_loss = restore("RR2{\"v\":2,\"stage\":1,\"fruit\":0,\"lives\":2,\"turns\":5,\"phase\":\"lost\"}")
    rich = restore("RR2{\"v\":2,\"stage\":1,\"lives\":1,\"bonus_pts\":99999,\"phase\":\"in_progress\"}")
    in_rock = restore("RR2{\"v\":2,\"stage\":1,\"pos\":36,\"tail\":[36,11],\"lives\":1,\"phase\":\"in_progress\"}")
    old_save = restore("RR2{\"v\":2,\"stage\":2,\"pos\":12,\"lives\":2,\"phase\":\"in_progress\"}")
    forged_win.phase == "in_progress" and forged_loss.phase == "in_progress"
    and rich.bonus_pts == 0
    and in_rock.pos == 12 and in_rock.tail == [0, 11]
    and old_save.hints == 0 and old_save.notice == ""
}

# Oracle 22: Grade and difficulty scoring - classic Normal clear is an A at
# 781, Hard pays +100 more, Easy 100 less, and records carry the grade.
expect {
    grade(finish) == "A"
    and score({ ..finish, difficulty: 3 }) == 881
    and score({ ..finish, difficulty: 1 }) == 681
    and Str.contains(records(finish), "\"grade\":\"A\"")
}

# Oracle 23: Junk input (unknown words, bracketed labels,
# multi-token and empty input) is an ERROR with zero game-state change,
# in live play and in paused/help/won states alike.
expect {
    started = play(init(0), "dddd")
    junk = List.all(["frobnicate", "[w]", "w w", "", "[hint]"], |k| {
        out = update(started, 1, k)
        Str.starts_with(out.notice, "ERROR:")
        and out.pos == started.pos and out.turns == started.turns
        and out.fruit == started.fruit and out.lives == started.lives
        and out.path == started.path and out.hints == started.hints
        and score(out) == score(started)
    })
    paused = update(started, 1, "p")
    helped = update(started, 1, "?")
    junk
    and Str.starts_with(update(paused, 1, "d").notice, "ERROR:") and update(paused, 1, "d").turns == started.turns
    and Str.starts_with(update(helped, 1, "w").notice, "ERROR:") and update(helped, 1, "w").turns == started.turns
    and Str.starts_with(update(finish, 1, "w").notice, "ERROR:") and score(update(finish, 1, "w")) == 781
    and Str.contains(view(update(started, 1, "zzz")), "\nERROR: Unknown command")
}

# Oracle 24: Skill cannot change on Stage 2 entry or after using a hint on
# Stage 1 (carried score / hint penalty cannot be re-priced mid-run).
expect {
    s2 = update(finish, 1, "n")
    hinted = update(init(0), 1, "hint")
    s2.stage == 2
    and update(s2, 1, "v").difficulty == 2
    and Str.contains(update(s2, 1, "v").notice, "ERROR: Skill is locked")
    and !Str.contains(view(s2), " v skill")
    and update(hinted, 1, "v").difficulty == 2
    and Str.contains(update(hinted, 1, "v").notice, "Skill is locked")
    and update(init(0), 1, "v").difficulty == 3
}

# Oracle 25: Dash into your own kept ribbon is refused (no duplicated tail
# segment), and the Buttons row omits e dash when it cannot fire.
expect {
    m = { ..init(0), pos: 30, tail: [10, 21, 31, 29], turns: 4, heading_dir: "d" }
    out = update(m, 1, "e")
    out.pos == 30 and out.turns == 4 and out.tail == m.tail
    and Str.contains(out.notice, "ERROR: Dash blocked by your ribbon")
    and !Str.contains(view(m), " e dash")
    and Str.contains(view(init(0)), " e dash")
}

# Oracle 26: Pause/resume and help-close states snapshot via RR2 (their
# resume cue is not replayable from the path) and restore exactly.
expect {
    started = play(init(0), "d")
    resumed = update(update(started, 1, "p"), 1, "escape")
    helped_closed = update(update(started, 1, "?"), 1, "escape")
    Str.starts_with(snapshot(resumed), "RR2")
    and restore(snapshot(resumed)) == resumed
    and restore(snapshot(helped_closed)) == helped_closed
    and restore(snapshot(finish)) == finish
}

# Oracle 27: Forged RR2 fields are bounded to reachable states: lives by
# stage, fruit/combo/grazes by turns/fruit, cooldowns, bonus tile/points,
# stalker presence, path length, cue allowlist, and stage-entry shape.
expect {
    rich_mid = restore("RR2{\"v\":2,\"stage\":1,\"turns\":5,\"pos\":12,\"tail\":[11],\"lives\":3,\"fruit\":6,\"combo\":6,\"grazes\":99,\"boost_cd\":99,\"invuln\":99,\"bonus_pts\":99999,\"bonus_pos\":13,\"bonus_ttl\":99,\"path\":\"dddddddddd\",\"cues\":[\"win\",\"bogus\",\"win\"],\"phase\":\"in_progress\"}")
    entry_forged = restore("RR2{\"v\":2,\"stage\":1,\"turns\":0,\"pos\":50,\"tail\":[49],\"lives\":3,\"fruit\":3,\"bonus_pts\":999,\"invuln\":99,\"phase\":\"in_progress\"}")
    bonus_ok = restore("RR2{\"v\":2,\"stage\":1,\"turns\":10,\"pos\":12,\"tail\":[11],\"lives\":1,\"fruit\":3,\"bonus_pos\":24,\"bonus_ttl\":5,\"path\":\"dddddddddd\",\"phase\":\"in_progress\"}")
    stalker_gone = restore("RR2{\"v\":2,\"stage\":3,\"turns\":5,\"pos\":12,\"tail\":[11],\"lives\":3,\"fruit\":0,\"stalker\":99,\"phase\":\"in_progress\"}")
    rich_mid.lives == 1 and rich_mid.fruit == 5 and rich_mid.combo == 5
    and rich_mid.grazes == 5 and rich_mid.boost_cd == 4 and rich_mid.invuln == 4
    and rich_mid.bonus_pts == 450 and rich_mid.bonus_pos == 99 and rich_mid.bonus_ttl == 0
    and rich_mid.path == "ddddd" and rich_mid.cues == ["win"]
    and entry_forged.pos == 12 and entry_forged.tail == [0, 11] and entry_forged.lives == 1
    and entry_forged.fruit == 0 and entry_forged.bonus_pts == 0 and entry_forged.invuln == 2
    and bonus_ok.bonus_pos == 24 and bonus_ok.bonus_ttl == 5
    and stalker_gone.stalker == 86 and stalker_gone.lives == 3
}

# Oracle 28: Loss easing - v on the loss screen re-picks skill for the
# retry (Normal -> Hard -> Easy), and the retry starts shielded, score 0.
expect {
    lost = play(init(0), "ddss")
    eased = update(update(lost, 1, "v"), 1, "v")
    retry = update(eased, 1, "enter")
    lost.phase == "lost"
    and eased.difficulty == 1 and Str.contains(eased.notice, "Skill for retry: Easy")
    and retry.stage == 1 and retry.difficulty == 1 and retry.lives == 1
    and retry.turns == 0 and retry.bonus_pts == 0 and retry.invuln == 2 and score(retry) == 0
    and Str.contains(retry.notice, "shielded for 2 turns")
    and update(lost, 1, "r").invuln == 2
}

# Oracle 29: Buttons rows are verbatim and state-aware in every phase, and
# the listed word tokens (up/shed/dash/skill) work exactly as typed.
expect {
    paused = update(play(init(0), "d"), 1, "p")
    helped = update(init(0), 1, "?")
    lost = play(init(0), "ddss")
    Str.contains(view(init(0)), "Buttons: w a s d up down left right x shed e dash t hint v skill p pause escape h ? help r reset")
    and Str.contains(view(paused), "Buttons: p escape resume h ? help r reset")
    and Str.contains(view(helped), "Buttons: h ? help enter space escape r reset")
    and Str.contains(view(finish), "Buttons: n next enter space r reset h ? help")
    and Str.contains(view(lost), "Buttons: enter space r reset v skill h ? help")
    and update(init(0), 1, "up").pos == 1
    and update(init(0), 1, "shed").tail == []
    and update(init(0), 1, "dash").pos == 14
    and update(init(0), 1, "skill").difficulty == 3
}

# Oracle 30: A non-fatal hit respawns shielded with an explanatory notice,
# and DANGER warns when a hazard is moving onto your own tile.
expect {
    pre = { ..init_stage(0, 2, 2, 2, 0), pos: 24, tail: [22, 23], turns: 5, heading_dir: "d", invuln: 0 }
    hit = update(pre, 1, "d")
    incoming = { ..init(0), pos: 47, tail: [45, 46], turns: 0, heading_dir: "d" }
    hit.phase == "in_progress" and hit.pos == 12 and hit.lives == 1 and hit.invuln == 4
    and Str.contains(hit.notice, "Hit - life lost, respawned shielded")
    and Str.contains(danger_line(incoming), "hazard moving onto your tile")
}

expect {
    hit = step({ ..init(2), lives: 1 }, "a")
    hit.phase == "lost" and List.contains(hit.tail, hit.pos)
    and snapshot(restore(snapshot(hit))) == snapshot(hit)
}

EndlessState : {
    core : Model,
    endless_mode : Bool,
    endless_wave : U64,
    endless_seed : U64,
}

endless_init : U64 -> EndlessState
endless_init = |seed| {
    core: (init)(seed),
    endless_mode: Bool.False,
    endless_wave: 0,
    endless_seed: seed,
}

endless_update : EndlessState, U64, Str -> EndlessState
endless_update = |st, pid, ev|
    if Cohort.is_endless_cmd(ev) {
        next_w = Cohort.endless_wave_next(Bool.True, st.endless_wave)
        next_s = Cohort.next_seed(st.endless_seed)
        stepped = (update)(st.core, pid, "next")
        escalated = if Str.contains((records)(stepped), "\"won\"") {
            (init)(next_s)
        } else {
            stepped
        }
        { core: escalated, endless_mode: Bool.True, endless_wave: next_w, endless_seed: next_s }
    } else {
        next_core = (update)(st.core, pid, ev)
        if st.endless_mode and Str.contains((records)(next_core), "\"won\"") {
            next_w = Cohort.endless_wave_next(Bool.True, st.endless_wave)
            next_s = Cohort.next_seed(st.endless_seed)
            { core: (init)(next_s), endless_mode: Bool.True, endless_wave: next_w, endless_seed: next_s }
        } else {
            { ..st, core: next_core }
        }
    }

endless_view : EndlessState -> Str
endless_view = |st| {
    rendered = (view)(st.core)
    if st.endless_mode and !Str.starts_with(Str.trim(rendered), "{") {
        "${rendered}\n[endless wave ${U64.to_str(st.endless_wave)} | speed ${U64.to_str(Cohort.endless_speed_pct(st.endless_wave))}%]"
    } else {
        rendered
    }
}

endless_layout : EndlessState, U64, U64 -> Str
endless_layout = |st, w, h| (layout)(st.core, w, h)

endless_records : EndlessState -> Str
endless_records = |st| Cohort.inject_endless_json((records)(st.core), st.endless_mode, st.endless_wave)

endless_wants : EndlessState -> Str
endless_wants = |st| (wants)(st.core)

endless_snapshot : EndlessState -> Str
endless_snapshot = |st| Cohort.inject_endless_snapshot((snapshot)(st.core), st.endless_mode, st.endless_wave, st.endless_seed)

endless_restore : Str -> EndlessState
endless_restore = |raw| {
    core: (restore)(Cohort.strip_endless_suffix(raw)),
    endless_mode: Cohort.parse_endless_flag(raw),
    endless_wave: Cohort.parse_endless_wave(raw),
    endless_seed: Cohort.parse_endless_seed(raw),
}

expect {
    es0 = endless_init(7)
    es1 = endless_update(es0, 1, "endless")
    es2 = endless_update(es1, 1, "endless")
    erestored = endless_restore(endless_snapshot(es2))
    !es0.endless_mode
    and es1.endless_mode
    and es1.endless_wave == 1
    and Str.contains(endless_records(es1), "\"endless_mode\":true")
    and es2.endless_wave == 2
    and erestored.endless_mode
    and erestored.endless_wave == 2
}
