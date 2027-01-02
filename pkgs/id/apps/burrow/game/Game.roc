# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Pure Roc game logic module (`Pos`, `Boulder`, `Enemy`, `Model`, `RunGraph`,
# `SimSnapshot`) with zero FFI exports or Roc host ABI shims.
# Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

import lib.Line
import lib.RocJson
import lib.Screen
import graph.RunGraph
import sim.SimSnapshot
import primitives.Cohort

# Burrow: Seeded Multi-Level Dig-Dug Arcade-Puzzle.
#
# Stage 1 (init(0) / init(1)) preserves the classic 4x3 entry shaft with rock at (3,1),
# exit at (3,2), and 3 soil cells for full backward compatibility.
# Entering NextLevel / DeepRun or init(seed) with seed >= 2 opens seeded 16x12 deep
# caverns with falling boulders, Pooka & Fygar enemies, directional pump attacks,
# buried gems, 3 lives, multi-level progression, id.run/v1 metadata, RunGraph
# proposals, and lossless v2 snapshots (accepting legacy v1 snapshots).
#
# Arcade rules: every dig/walk/pump/wait spends one turn of air; running out of
# air costs a life and restarts the level (game over at zero lives). Deeper
# levels demand more soil, field more foes and boulders, and allow less air.
# Escape a level, then `next` descends keeping seed, lives, and score (bonus
# grows with depth); `reset` retries the same level from its starting
# lives/score, at most twice per level so it cannot farm lives; after game
# over `next` starts a fresh run on the same seed. `help` is free; `hint`
# is capped at 3 per level and costs 25 points (unpaid cost becomes hint
# debt, repaid from the next points earned, so a 0-score hint is not free).

Pos : { x : U64, y : U64 }

Boulder : {
    x : U64,
    y : U64,
    state : Str,
    fell : U64,
}

Enemy : {
    id : U64,
    kind : Str,
    x : U64,
    y : U64,
    hp_pump : U64,
    stunned : U64,
}

Model : {
    seed : U64,
    level : U64,
    width : U64,
    height : U64,
    digger : Pos,
    facing : Str,
    soil : List(Pos),
    rocks : List(Pos),
    exit : Pos,
    required_clears : U64,
    cleared : U64,
    boulders : List(Boulder),
    enemies : List(Enemy),
    gems : List(Pos),
    gems_collected : U64,
    lives : U64,
    score : U64,
    turn : U64,
    action_count : U64,
    action_log : Str,
    phase : Str,
    outcome : Str,
    # Appended after the original fields: human feedback for the last command,
    # plus the lives/score the current level started with (so `reset` and
    # air-death can retry the level without dropping or farming setup).
    message : Str,
    level_start_score : U64,
    level_start_lives : U64,
    # Appended later still: hint debt/cap, per-level reset cap, and whether
    # this state arrived via a checksum-matching snapshot (leaderboard
    # eligibility); legacy snapshots restore playable but unverified.
    hint_debt : U64,
    hints_used : U64,
    resets_used : U64,
    verified : Bool,
    difficulty : Str,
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

stage1_width : U64
stage1_width = 4

stage1_height : U64
stage1_height = 3

stage1_rock : Pos
stage1_rock = { x: 3, y: 1 }

stage1_exit : Pos
stage1_exit = { x: 3, y: 2 }

stage1_required : U64
stage1_required = 3

deep_width : U64
deep_width = 16

deep_height : U64
deep_height = 12

stage1_initial : U64 -> Model
stage1_initial = |seed| {
    seed: seed,
    level: 1,
    width: stage1_width,
    height: stage1_height,
    digger: { x: 0, y: 1 },
    facing: "E",
    soil: [{ x: 1, y: 1 }, { x: 2, y: 1 }, { x: 2, y: 2 }],
    rocks: [stage1_rock],
    exit: stage1_exit,
    required_clears: stage1_required,
    cleared: 0,
    boulders: [],
    enemies: [],
    gems: [],
    gems_collected: 0,
    lives: 3,
    score: 0,
    turn: 0,
    action_count: 0,
    action_log: "",
    phase: "digging",
    outcome: "",
    message: "Dig 3 soil to unlock the exit, then escape east.",
    level_start_score: 0,
    level_start_lives: 3,
    hint_debt: 0,
    hints_used: 0,
    resets_used: 0,
    verified: Bool.True,
    difficulty: "normal",
}

initial : Model
initial = stage1_initial(0)

init : U64 -> Model
init = |seed|
    if seed <= 1 {
        stage1_initial(seed)
    } else {
        build_deep_level(seed, 2, 3, 0, 0, "")
    }

build_deep_level : U64, U64, U64, U64, U64, Str -> Model
build_deep_level = |seed, level, lives, score, action_count, action_log| {
    rng0 = SimSnapshot.mix_seed(seed, level * 97 + 13)
    start_pos = { x: 1, y: 0 }
    exit_pos = { x: deep_width - 1, y: deep_height - 1 }

    r_step1 = draw_pos(rng0, 3, deep_width - 2, 3, deep_height - 2)
    r_step2 = draw_pos(r_step1.rng, 3, deep_width - 2, 3, deep_height - 2)
    r_step3 = draw_pos(r_step2.rng, 3, deep_width - 2, 3, deep_height - 2)
    rocks = dedup_pos(List.keep_if([r_step1.pos, r_step2.pos, r_step3.pos], |p| p != start_pos and p != exit_pos))

    # Escalation keeps rising past the old caps: more boulders and foes,
    # more required soil, and (via air_allowance) less air per level.
    boulder_count = clamp(2 + level, 3, 10)
    b_res = place_boulders(r_step3.rng, boulder_count, boulder_count * 8, rocks, exit_pos, [])
    boulders = b_res.boulders

    enemy_count = clamp(1 + level, 2, 10)
    e_res = place_enemies(b_res.rng, enemy_count, enemy_count * 8, 1, rocks, boulders, exit_pos, [])
    enemies = e_res.enemies

    gem_count = clamp(2 + (level % 3), 3, 5)
    g_res = place_gems(e_res.rng, gem_count, gem_count * 8, rocks, boulders, enemies, exit_pos, [])
    gems = g_res.gems

    soil = build_cavern_soil(rocks, boulders, enemies, exit_pos)
    req = clamp(6 + level * 2, 6, 30)

    {
        seed: seed,
        level: level,
        width: deep_width,
        height: deep_height,
        digger: start_pos,
        facing: "E",
        soil: soil,
        rocks: rocks,
        exit: exit_pos,
        required_clears: req,
        cleared: 0,
        boulders: boulders,
        enemies: enemies,
        gems: gems,
        gems_collected: 0,
        lives: lives,
        score: score,
        turn: 0,
        action_count: action_count,
        action_log: action_log,
        phase: "digging",
        outcome: "level-${level.to_str()}",
        message: "Level ${level.to_str()}: dig ${req.to_str()} soil or grab all gems.",
        level_start_score: score,
        level_start_lives: lives,
        hint_debt: 0,
        hints_used: 0,
        resets_used: 0,
        verified: Bool.True,
        difficulty: "normal",
    }
}

draw_range : U64, U64, U64 -> { rng : U64, value : U64 }
draw_range = |rng, lo, hi| {
    span = if hi > lo { hi - lo + 1 } else { 1 }
    next_r = SimSnapshot.mix_seed(rng, span + 17)
    { rng: next_r, value: lo + (next_r % span) }
}

draw_pos : U64, U64, U64, U64, U64 -> { rng : U64, pos : Pos }
draw_pos = |rng, x0, x1, y0, y1| {
    rx = draw_range(rng, x0, x1)
    ry = draw_range(rx.rng, y0, y1)
    { rng: ry.rng, pos: { x: rx.value, y: ry.value } }
}

# Placement retries on conflict (bounded by an attempt budget) so a level
# really fields its boulders/foes/gems instead of silently dropping any that
# collided on the first draw -- a zero-gem level would even start unlocked.
place_boulders : U64, U64, U64, List(Pos), Pos, List(Boulder) -> { rng : U64, boulders : List(Boulder) }
place_boulders = |rng, target, attempts, rocks, exit_pos, acc|
    if List.len(acc) >= target or attempts == 0 {
        { rng: rng, boulders: acc }
    } else {
        p_res = draw_pos(rng, 2, deep_width - 3, 2, 6)
        p = p_res.pos
        conflict = has_pos(rocks, p) or p == exit_pos or List.any(acc, |b| b.x == p.x and b.y == p.y)
        next_acc = if conflict { acc } else { List.append(acc, { x: p.x, y: p.y, state: "resting", fell: 0 }) }
        place_boulders(p_res.rng, target, attempts - 1, rocks, exit_pos, next_acc)
    }

place_enemies : U64, U64, U64, U64, List(Pos), List(Boulder), Pos, List(Enemy) -> { rng : U64, enemies : List(Enemy) }
place_enemies = |rng, target, attempts, next_id, rocks, boulders, exit_pos, acc|
    if List.len(acc) >= target or attempts == 0 {
        { rng: rng, enemies: acc }
    } else {
        p_res = draw_pos(rng, 3, deep_width - 2, 4, deep_height - 2)
        p = p_res.pos
        conflict =
            has_pos(rocks, p)
            or p == exit_pos
            or List.any(boulders, |b| b.x == p.x and b.y == p.y)
            or List.any(acc, |e| e.x == p.x and e.y == p.y)
        kind = if next_id % 2 == 0 { "fygar" } else { "pooka" }
        next_acc =
            if conflict {
                acc
            } else {
                List.append(acc, { id: next_id, kind: kind, x: p.x, y: p.y, hp_pump: 0, stunned: 0 })
            }
        next_next_id = if conflict { next_id } else { next_id + 1 }
        place_enemies(p_res.rng, target, attempts - 1, next_next_id, rocks, boulders, exit_pos, next_acc)
    }

place_gems : U64, U64, U64, List(Pos), List(Boulder), List(Enemy), Pos, List(Pos) -> { rng : U64, gems : List(Pos) }
place_gems = |rng, target, attempts, rocks, boulders, enemies, exit_pos, acc|
    if List.len(acc) >= target or attempts == 0 {
        { rng: rng, gems: acc }
    } else {
        p_res = draw_pos(rng, 1, deep_width - 2, 2, deep_height - 2)
        p = p_res.pos
        conflict =
            has_pos(rocks, p)
            or p == exit_pos
            or List.any(boulders, |b| b.x == p.x and b.y == p.y)
            or List.any(enemies, |e| e.x == p.x and e.y == p.y)
            or has_pos(acc, p)
        next_acc = if conflict { acc } else { List.append(acc, p) }
        place_gems(p_res.rng, target, attempts - 1, rocks, boulders, enemies, exit_pos, next_acc)
    }

build_cavern_soil : List(Pos), List(Boulder), List(Enemy), Pos -> List(Pos)
build_cavern_soil = |rocks, boulders, enemies, exit_pos| {
    ys = range_u64(1, deep_height)
    xs = range_u64(0, deep_width)
    List.fold(ys, [], |acc_y, y|
        List.fold(xs, acc_y, |acc_x, x| {
            p = { x: x, y: y }
            in_pocket = List.any(enemies, |e| (e.x == x and e.y == y) or (e.y == y and (e.x + 1 == x or x + 1 == e.x)))
            blocked =
                p == exit_pos
                or has_pos(rocks, p)
                or List.any(boulders, |b| b.x == x and b.y == y)
                or in_pocket
            if blocked { acc_x } else { List.append(acc_x, p) }
        }))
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
id_cohort_base_update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        command(model, ev)
    }

command : Model, Str -> Model
command = |model, text| {
    stepped0 = match RocJson.decode(text) {
        Ok(cmd) => handle_json_cmd(model, cmd)
        Err(_) => handle_text_cmd(model, text)
    }
    stepped =
        if stepped0.turn > model.turn and stepped0.level >= 2 and stepped0.phase == "digging" {
            resolve_cavern_turn(stepped0)
        } else {
            stepped0
        }
    # The air clock: a turn spent digging at/past the allowance runs the
    # digger out of air (escaping on the final turn still counts as a win).
    if stepped.phase == "digging" and stepped.turn > model.turn and stepped.turn >= air_allowance(stepped) {
        out_of_air(stepped)
    } else {
        stepped
    }
}

# --- Air, exit lock, and run/level lifecycle ------------------------------

air_allowance_for : U64 -> U64
air_allowance_for = |level|
    if level <= 1 {
        14
    } else if level >= 13 {
        45
    } else {
        85 - level * 3
    }

air_allowance : Model -> U64
air_allowance = |model| air_allowance_for(model.level)

air_left : Model -> U64
air_left = |model| {
    allow = air_allowance(model)
    if model.turn >= allow { 0 } else { allow - model.turn }
}

exit_unlocked : Model -> Bool
exit_unlocked = |model|
    model.cleared >= model.required_clears
    or (model.level >= 2 and List.len(model.gems) == 0 and model.gems_collected > 0)

out_of_air : Model -> Model
out_of_air = |model|
    if model.lives <= 1 {
        {
            ..model,
            lives: 0,
            phase: "lost",
            outcome: "out-of-air",
            message: "Out of air! Game over. Next=new run, Reset=retry.",
        }
    } else {
        retry = reset_level(model, model.lives - 1)
        {
            ..retry,
            outcome: "out-of-air",
            message: "Out of air! Life lost, level restarted. Lives ${retry.lives.to_str()}.",
        }
    }

# Retry the current level on the same seed, restoring the lives/score the
# level started with (no dropped setup, no gem farming via reset).
reset_level : Model, U64 -> Model
reset_level = |model, lives|
    if model.level <= 1 {
        {
            ..stage1_initial(model.seed),
            lives: lives,
            level_start_lives: lives,
            score: model.level_start_score,
            level_start_score: model.level_start_score,
            action_count: model.action_count,
            action_log: model.action_log,
            hint_debt: model.hint_debt,
            hints_used: model.hints_used,
            resets_used: model.resets_used,
            verified: model.verified,
            outcome: "reset",
            message: "Level 1 restarted. Dig 3 soil.",
        }
    } else {
        built = build_deep_level(
            if model.seed >= 2 { model.seed } else { model.seed + 2 },
            model.level,
            lives,
            model.level_start_score,
            model.action_count,
            model.action_log,
        )
        {
            ..built,
            hint_debt: model.hint_debt,
            hints_used: model.hints_used,
            resets_used: model.resets_used,
            verified: model.verified,
            outcome: "reset",
            message: "Level ${model.level.to_str()} restarted.",
        }
    }

reset_cmd : Model -> Model
reset_cmd = |model|
    if model.resets_used >= 2 {
        refuse(model, "NOTICE: reset cap reached (2 per level). Play it out or Next after escape.")
    } else {
        retry = reset_level(model, model.level_start_lives)
        {
            ..retry,
            resets_used: model.resets_used + 1,
            action_count: model.action_count + 1,
            action_log: push_action(model.action_log, "reset"),
            message: "${retry.message} Resets left: ${(1 - model.resets_used).to_str()}.",
        }
    }

new_run : Model -> Model
new_run = |model|
    if model.level <= 1 {
        { ..stage1_initial(model.seed), outcome: "new-run", message: "New run. Dig 3 soil to unlock the exit." }
    } else {
        built = build_deep_level(if model.seed >= 2 { model.seed } else { model.seed + 2 }, 2, 3, 0, 0, "")
        { ..built, outcome: "new-run", message: "New run, same seed. Level 2: dig ${built.required_clears.to_str()} soil." }
    }

start_deep : Model, U64 -> Model
start_deep = |model, seed|
    # Deep is an entry point, not a mid-run escape hatch: it cannot be used
    # to dodge death, refill lives, or discard a deep run in progress.
    if model.phase == "escaped" {
        refuse(model, "NOTICE: you escaped - Next descends keeping score and lives.")
    } else if model.level >= 2 and model.phase == "digging" {
        refuse(model, "NOTICE: already in the deep caverns. Reset retries this level.")
    } else {
        use_seed = if seed >= 2 { seed } else if model.seed >= 2 { model.seed } else { model.seed + 2 }
        built = build_deep_level(use_seed, 2, 3, 0, 0, "")
        { ..built, outcome: "deep-run" }
    }

next_level : Model -> Model
next_level = |model|
    if model.phase == "lost" {
        new_run(model)
    } else if model.phase != "escaped" {
        refuse(model, "NOTICE: not yet - unlock and reach the exit, then Next.")
    } else {
        use_seed = if model.seed >= 2 { model.seed } else { model.seed + 2 }
        next_lvl = model.level + 1
        # Descent bonus grows with depth instead of staying flat, and any
        # hint debt is repaid out of it before it reaches the score.
        bonus = 100 + model.level * 50
        paid = pay_debt(model.score, model.hint_debt, bonus)
        built = build_deep_level(
            use_seed,
            next_lvl,
            model.lives,
            paid.score,
            model.action_count + 1,
            push_action(model.action_log, "next"),
        )
        {
            ..built,
            hint_debt: paid.debt,
            verified: model.verified,
            message: "Escaped! +${bonus.to_str()} descent bonus. Level ${next_lvl.to_str()}: dig ${built.required_clears.to_str()} soil.",
        }
    }

wait_turn : Model -> Model
wait_turn = |model|
    if model.phase == "escaped" {
        refuse(model, "NOTICE: you escaped! Press Next to descend deeper.")
    } else if model.phase == "lost" {
        refuse(model, "NOTICE: game over. Next=new run, Reset=retry level.")
    } else {
        {
            ..model,
            turn: model.turn + 1,
            action_count: model.action_count + 1,
            action_log: push_action(model.action_log, "Z"),
            outcome: "waited",
            message: "You wait. Air and foes keep moving.",
        }
    }

help_cmd : Model -> Model
help_cmd = |model| {
    ..model,
    outcome: "help",
    message: "Legend: A you, s soil, # rock, $ gem, P/F foe, x/X exit.",
}

hint_cost : U64
hint_cost = 25

hint_cap : U64
hint_cap = 3

# Points earned repay hint debt first, so hints bought at score 0 still
# cost exactly as much as hints bought with points in hand.
pay_debt : U64, U64, U64 -> { score : U64, debt : U64 }
pay_debt = |score, debt, points|
    if points <= debt {
        { score: score, debt: debt - points }
    } else {
        { score: score + points - debt, debt: 0 }
    }

hint_cmd : Model -> Model
hint_cmd = |model|
    if model.phase != "digging" {
        { ..model, outcome: "hint", message: "${hint_text(model)} (free: run decided)" }
    } else if model.hints_used >= hint_cap {
        refuse(model, "NOTICE: hint cap reached (3 this level). Help is free; trust the board.")
    } else {
        from_score = if model.score >= hint_cost { hint_cost } else { model.score }
        new_debt = model.hint_debt + (hint_cost - from_score)
        {
            ..model,
            score: model.score - from_score,
            hint_debt: new_debt,
            hints_used: model.hints_used + 1,
            outcome: "hint",
            message: "${hint_text(model)} (-25, debt ${new_debt.to_str()}, ${(hint_cap - model.hints_used - 1).to_str()} left)",
        }
    }

refuse : Model, Str -> Model
refuse = |model, msg| { ..model, outcome: "refused", message: msg }

# Arcade grade from score pace for the depth reached.
grade_for : Model -> Str
grade_for = |model|
    if model.score >= 350 * model.level {
        "S"
    } else if model.score >= 250 * model.level {
        "A"
    } else if model.score >= 150 * model.level {
        "B"
    } else if model.score >= 75 * model.level {
        "C"
    } else {
        "D"
    }

# --- Command decoding: JSON kinds and text/keys, case-insensitive ---------

lower_ascii : Str -> Str
lower_ascii = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(lowered) => lowered
        Err(_) => text
    }
}

canonical_kind : Str -> Str
canonical_kind = |text| {
    bytes = List.keep_if(Str.to_utf8(lower_ascii(text)), |b| b >= 97 and b <= 122)
    match Str.from_utf8(bytes) {
        Ok(cleaned) => cleaned
        Err(_) => ""
    }
}

strip_brackets : Str -> Str
strip_brackets = |text| {
    bytes = List.keep_if(Str.to_utf8(text), |b| b != 91 and b != 93)
    match Str.from_utf8(bytes) {
        Ok(stripped) => stripped
        Err(_) => text
    }
}

# Short, bracket-free echo of unknown input for the feedback message, so a
# typed "[Foo]" can never masquerade as a declared view button.
echo_cmd : Str -> Str
echo_cmd = |text| {
    bytes = List.take_first(Str.to_utf8(text), 16)
    match Str.from_utf8(bytes) {
        Ok(echo) => strip_brackets(echo)
        Err(_) => ""
    }
}

dir_of_word : Str -> Str
dir_of_word = |word|
    if word == "n" or word == "north" or word == "up" {
        "N"
    } else if word == "s" or word == "south" or word == "down" {
        "S"
    } else if word == "e" or word == "east" or word == "right" {
        "E"
    } else if word == "w" or word == "west" or word == "left" {
        "W"
    } else {
        ""
    }

dir_name : Str -> Str
dir_name = |dir|
    if dir == "N" {
        "north"
    } else if dir == "S" {
        "south"
    } else if dir == "E" {
        "east"
    } else if dir == "W" {
        "west"
    } else {
        dir
    }

handle_json_cmd : Model, RocJson -> Model
handle_json_cmd = |model, cmd| {
    kind = canonical_kind(RocJson.get_string_or(cmd, "kind", ""))
    raw_direction = RocJson.get_string_or(cmd, "direction", "")
    dir = dir_of_word(lower_ascii(raw_direction))
    if kind == "dig" {
        if dir == "" and raw_direction != "" {
            refuse(model, "NOTICE: dig where? Direction must be N, S, E, or W.")
        } else {
            dig(model, if dir == "" { model.facing } else { dir })
        }
    } else if kind == "walk" or kind == "move" or kind == "go" {
        if dir == "" and raw_direction != "" {
            refuse(model, "NOTICE: walk where? Direction must be N, S, E, or W.")
        } else {
            walk(model, if dir == "" { model.facing } else { dir })
        }
    } else if kind == "pump" or kind == "fire" {
        if dir == "" and raw_direction != "" {
            refuse(model, "NOTICE: pump where? Direction must be N, S, E, or W.")
        } else {
            pump(model, if dir == "" { model.facing } else { dir })
        }
    } else if kind == "nextlevel" or kind == "next" or kind == "continue" {
        next_level(model)
    } else if kind == "deeprun" or kind == "deep" {
        start_deep(model, number_field(cmd, "seed"))
    } else if kind == "reset" or kind == "restart" or kind == "retry" {
        reset_cmd(model)
    } else if kind == "help" {
        help_cmd(model)
    } else if kind == "hint" {
        hint_cmd(model)
    } else if kind == "wait" or kind == "z" {
        wait_turn(model)
    } else {
        refuse(model, "NOTICE: unknown kind. Use Dig, Walk, Pump, Next, Reset.")
    }
}

handle_text_cmd : Model, Str -> Model
handle_text_cmd = |model, raw|
    if raw == " " {
        pump(model, model.facing)
    } else if raw == "\u(001b)[A" {
        move_or_dig(model, "N")
    } else if raw == "\u(001b)[B" {
        move_or_dig(model, "S")
    } else if raw == "\u(001b)[C" {
        move_or_dig(model, "E")
    } else if raw == "\u(001b)[D" {
        move_or_dig(model, "W")
    } else {
        # Brackets are stripped so a literally typed "[Right]" also works.
        cmd = strip_brackets(lower_ascii(Str.trim(raw)))
        parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
        verb = match List.first(parts) {
            Ok(found) => found
            Err(_) => ""
        }
        arg = match List.get(parts, 1) {
            Ok(found) => found
            Err(_) => ""
        }
        if verb == "up" or verb == "north" or verb == "n" or verb == "k" or verb == "w" {
            move_or_dig(model, "N")
        } else if verb == "down" or verb == "south" or verb == "j" or verb == "s" {
            move_or_dig(model, "S")
        } else if verb == "right" or verb == "east" or verb == "l" or verb == "d" or verb == "e" {
            move_or_dig(model, "E")
        } else if verb == "left" or verb == "west" or verb == "h" or verb == "a" {
            move_or_dig(model, "W")
        } else if verb == "dig" {
            dir = dir_of_word(arg)
            if arg == "" {
                dig(model, model.facing)
            } else if dir == "" {
                refuse(model, "NOTICE: dig where? Try: dig east, dig e, dig right.")
            } else {
                dig(model, dir)
            }
        } else if verb == "walk" or verb == "move" or verb == "go" {
            dir = dir_of_word(arg)
            if arg == "" {
                walk(model, model.facing)
            } else if dir == "" {
                refuse(model, "NOTICE: walk where? Try: walk east, walk e, walk right.")
            } else {
                walk(model, dir)
            }
        } else if verb == "pump" or verb == "fire" or verb == "f" or verb == "p" or verb == "space" {
            dir = dir_of_word(arg)
            if arg == "" {
                pump(model, model.facing)
            } else if dir == "" {
                refuse(model, "NOTICE: pump where? Try: pump east, pump e, pump right.")
            } else {
                pump(model, dir)
            }
        } else if verb == "next" or verb == "nextlevel" or verb == "next-level" or verb == "continue" {
            next_level(model)
        } else if verb == "deep" or verb == "deeprun" or verb == "deep-run" {
            start_deep(model, 0)
        } else if verb == "reset" or verb == "r" or verb == "restart" or verb == "retry" {
            reset_cmd(model)
        } else if verb == "help" or verb == "?" or verb == "commands" or verb == "legend" {
            help_cmd(model)
        } else if verb == "hint" or verb == "tip" {
            hint_cmd(model)
        } else if verb == "wait" or verb == "z" or verb == "." {
            wait_turn(model)
        } else if verb == "" {
            refuse(model, "NOTICE: type a command: Up, Dig, Pump, Hint, Help.")
        } else {
            refuse(model, "NOTICE: unknown '${echo_cmd(cmd)}'. Type help for commands.")
        }
    }

move_or_dig : Model, Str -> Model
move_or_dig = |model, dir|
    match target_of(model, model.digger, dir) {
        Outside => refuse(model, "NOTICE: edge of the cavern: no way ${dir_name(dir)}.")
        Inside(target) =>
            if has_pos(model.soil, target) {
                dig(model, dir)
            } else {
                walk(model, dir)
            }
    }

# --- Hint ------------------------------------------------------------------

hint_text : Model -> Str
hint_text = |model|
    if model.phase == "escaped" {
        "Hint: press Next to descend to level ${(model.level + 1).to_str()}."
    } else if model.phase == "lost" {
        "Hint: Next starts a new run; Reset retries level ${model.level.to_str()}."
    } else {
        match pump_hint_dir(model) {
            FoundDir(dir) => "Hint: pump ${dir_name(dir)}, foe in range!"
            NoDir => move_hint_text(model)
        }
    }

pump_hint_dir : Model -> [FoundDir(Str), NoDir]
pump_hint_dir = |model|
    List.fold(["N", "E", "S", "W"], NoDir, |acc, dir|
        match acc {
            FoundDir(_) => acc
            NoDir =>
                match find_pump_target(model, target_of(model, model.digger, dir), dir) {
                    None => NoDir
                    Hit(eid) =>
                        if List.any(model.enemies, |e| e.id == eid and (e.hp_pump > 0 or manhattan({ x: e.x, y: e.y }, model.digger) <= 1)) {
                            FoundDir(dir)
                        } else {
                            NoDir
                        }
                }
        })

move_hint_text : Model -> Str
move_hint_text = |model| {
    goal = if exit_unlocked(model) { model.exit } else { nearest_gem_or(model, model.exit) }
    best = List.fold(["N", "E", "S", "W"], { dir: model.facing, score: -10000, target: model.digger }, |acc, dir|
        match target_of(model, model.digger, dir) {
            Outside => acc
            Inside(target) => {
                scored = hint_score(model, goal, target)
                if scored > acc.score { { dir: dir, score: scored, target: target } } else { acc }
            }
        })
    verb =
        if best.target == model.exit {
            "enter the exit"
        } else if has_pos(model.soil, best.target) {
            "dig"
        } else {
            "move"
        }
    tail =
        if exit_unlocked(model) {
            " The exit is open!"
        } else if model.level >= 2 {
            " Or all gems."
        } else {
            " Then exit."
        }
    "Hint: ${verb} ${dir_name(best.dir)}.${tail}"
}

hint_score : Model, Pos, Pos -> I64
hint_score = |model, goal, target| {
    base =
        if has_pos(model.rocks, target) or has_boulder(model.boulders, target) {
            -10000
        } else if target == model.exit {
            if exit_unlocked(model) { 500 } else { -200 }
        } else {
            match enemy_at(model.enemies, target) {
                Found(_) => -500
                NotFound =>
                    if has_pos(model.gems, target) {
                        220
                    } else if has_pos(model.soil, target) {
                        if model.cleared < model.required_clears { 130 } else { 50 }
                    } else {
                        70
                    }
            }
        }
    foe_near = if List.any(model.enemies, |e| manhattan({ x: e.x, y: e.y }, target) <= 1) { 90 } else { 0 }
    rockfall = if List.any(model.boulders, |b| b.x == target.x and b.y + 1 == target.y and b.state != "resting") { 90 } else { 0 }
    here = manhattan(model.digger, goal)
    there = manhattan(target, goal)
    progress = if there < here { 30 } else if there == here { 0 } else { -30 }
    base - foe_near - rockfall + progress
}

nearest_gem_or : Model, Pos -> Pos
nearest_gem_or = |model, fallback|
    List.fold(model.gems, { pos: fallback, dist: 1000000 }, |acc, gem| {
        dist = manhattan(model.digger, gem)
        if dist < acc.dist { { pos: gem, dist: dist } } else { acc }
    }).pos

blocked_phase_msg : Model -> Str
blocked_phase_msg = |model|
    if model.phase == "escaped" {
        "NOTICE: you escaped! Press Next to descend deeper."
    } else if model.phase == "lost" {
        "NOTICE: game over. Next=new run, Reset=retry level."
    } else {
        ""
    }

dig : Model, Str -> Model
dig = |model, direction|
    if model.phase == "escaped" or model.phase == "lost" {
        refuse(model, blocked_phase_msg(model))
    } else if !is_direction(direction) {
        refuse(model, "NOTICE: dig where? Direction must be N, S, E, or W.")
    } else {
        match target_of(model, model.digger, direction) {
            Outside => refuse(model, "NOTICE: edge of the cavern: no way ${dir_name(direction)}.")
            Inside(target) =>
                if has_pos(model.rocks, target) or has_boulder(model.boulders, target) {
                    { ..model, facing: direction, outcome: "blocked-rock", message: "NOTICE: rock blocks ${dir_name(direction)}. Dig around it." }
                } else if foe_at(model, target) {
                    { ..model, facing: direction, outcome: "blocked-foe", message: "NOTICE: a foe blocks that cell - pump it, do not touch it!" }
                } else if target == model.exit {
                    enter_exit(model, target, direction, "D:${direction}")
                } else if has_pos(model.soil, target) {
                    gem_hit = has_pos(model.gems, target)
                    next_gems = if gem_hit { List.keep_if(model.gems, |g| g != target) } else { model.gems }
                    gem_bonus = if gem_hit { 100 } else { 0 }
                    paid = pay_debt(model.score, model.hint_debt, 10 + gem_bonus)
                    new_cleared = model.cleared + 1
                    msg =
                        if gem_hit and List.len(next_gems) == 0 and model.level >= 2 {
                            "Gem! +110. Every gem grabbed: exit unlocked!"
                        } else if gem_hit {
                            "Gem! +110. Dug ${new_cleared.to_str()}/${model.required_clears.to_str()} soil."
                        } else if new_cleared >= model.required_clears {
                            "Dug ${new_cleared.to_str()}/${model.required_clears.to_str()}. Exit unlocked - reach it!"
                        } else {
                            "Dug ${new_cleared.to_str()}/${model.required_clears.to_str()} soil. Exit still locked."
                        }
                    {
                        ..model,
                        digger: target,
                        facing: direction,
                        soil: List.keep_if(model.soil, |cell| cell != target),
                        gems: next_gems,
                        gems_collected: model.gems_collected + (if gem_hit { 1 } else { 0 }),
                        cleared: new_cleared,
                        score: paid.score,
                        hint_debt: paid.debt,
                        turn: model.turn + 1,
                        action_count: model.action_count + 1,
                        action_log: push_action(model.action_log, "D:${direction}"),
                        outcome: if gem_hit { "gem-cleared" } else { "cleared" },
                        message: msg,
                    }
                } else {
                    # Digging into an open tunnel just moves: the Dig button
                    # must never be a silent no-op.
                    walk(model, direction)
                }
        }
    }

walk : Model, Str -> Model
walk = |model, direction|
    if model.phase == "escaped" or model.phase == "lost" {
        refuse(model, blocked_phase_msg(model))
    } else if !is_direction(direction) {
        refuse(model, "NOTICE: walk where? Direction must be N, S, E, or W.")
    } else {
        match target_of(model, model.digger, direction) {
            Outside => refuse(model, "NOTICE: edge of the cavern: no way ${dir_name(direction)}.")
            Inside(target) =>
                if has_pos(model.rocks, target) or has_boulder(model.boulders, target) {
                    { ..model, facing: direction, outcome: "blocked-rock", message: "NOTICE: rock blocks ${dir_name(direction)}. Dig around it." }
                } else if foe_at(model, target) {
                    { ..model, facing: direction, outcome: "blocked-foe", message: "NOTICE: a foe blocks that cell - pump it, do not touch it!" }
                } else if target == model.exit {
                    enter_exit(model, target, direction, "W:${direction}")
                } else if has_pos(model.soil, target) {
                    { ..model, facing: direction, outcome: "blocked-soil", message: "NOTICE: soil blocks walking. Dig it to pass." }
                } else {
                    gem_hit = has_pos(model.gems, target)
                    next_gems = if gem_hit { List.keep_if(model.gems, |g| g != target) } else { model.gems }
                    gem_bonus = if gem_hit { 100 } else { 0 }
                    paid = pay_debt(model.score, model.hint_debt, gem_bonus)
                    {
                        ..model,
                        digger: target,
                        facing: direction,
                        gems: next_gems,
                        gems_collected: model.gems_collected + (if gem_hit { 1 } else { 0 }),
                        score: paid.score,
                        hint_debt: paid.debt,
                        turn: model.turn + 1,
                        action_count: model.action_count + 1,
                        action_log: push_action(model.action_log, "W:${direction}"),
                        outcome: if gem_hit { "gem" } else { "moved" },
                        message: if gem_hit { "Gem! +100 points." } else { "Moved ${dir_name(direction)}." },
                    }
                }
        }
    }

foe_at : Model, Pos -> Bool
foe_at = |model, target|
    match enemy_at(model.enemies, target) {
        Found(_) => Bool.True
        NotFound => Bool.False
    }

pump : Model, Str -> Model
pump = |model, direction|
    if model.phase == "escaped" or model.phase == "lost" {
        refuse(model, blocked_phase_msg(model))
    } else if !is_direction(direction) {
        refuse(model, "NOTICE: pump where? Direction must be N, S, E, or W.")
    } else {
        p1 = target_of(model, model.digger, direction)
        hit_target = find_pump_target(model, p1, direction)
        match hit_target {
            None => {
                ..model,
                facing: direction,
                turn: model.turn + 1,
                action_count: model.action_count + 1,
                action_log: push_action(model.action_log, "P:${direction}"),
                outcome: "pump-miss",
                message: if List.len(model.enemies) == 0 {
                    "No foe to pump here. Dig soil instead."
                } else {
                    "Pump missed! Foes advance - face one within 2."
                },
            }
            Hit(eid) => {
                res = apply_pump_to_enemy(model.enemies, eid, pump_hits_needed(model.level))
                paid = pay_debt(model.score, model.hint_debt, res.points)
                {
                    ..model,
                    facing: direction,
                    enemies: res.enemies,
                    score: paid.score,
                    hint_debt: paid.debt,
                    turn: model.turn + 1,
                    action_count: model.action_count + 1,
                    action_log: push_action(model.action_log, "P:${direction}"),
                    outcome: if res.popped { "pumped-pop" } else { "pumped" },
                    message: if res.popped {
                        "Popped a foe! +${res.points.to_str()} points."
                    } else {
                        "Pumped! Keep pumping: ${pump_hits_needed(model.level).to_str()} hits pop a foe here."
                    },
                }
            }
        }
    }

find_pump_target : Model, [Inside(Pos), Outside], Str -> [Hit(U64), None]
find_pump_target = |model, step1, direction|
    match step1 {
        Outside => None
        Inside(pos1) =>
            match enemy_at(model.enemies, pos1) {
                Found(e) => Hit(e.id)
                NotFound =>
                    if has_pos(model.rocks, pos1) or has_pos(model.soil, pos1) or has_boulder(model.boulders, pos1) {
                        None
                    } else {
                        match target_of(model, pos1, direction) {
                            Outside => None
                            Inside(pos2) =>
                                match enemy_at(model.enemies, pos2) {
                                    Found(e2) => Hit(e2.id)
                                    NotFound => None
                                }
                        }
                    }
            }
    }

pump_hits_needed : U64 -> U64
pump_hits_needed = |level|
    if level >= 15 {
        5
    } else if level >= 9 {
        4
    } else {
        3
    }

apply_pump_to_enemy : List(Enemy), U64, U64 -> { enemies : List(Enemy), popped : Bool, points : U64 }
apply_pump_to_enemy = |enemies, eid, hits_needed|
    List.fold(enemies, { enemies: [], popped: Bool.False, points: 0 }, |acc, e|
        if e.id != eid {
            { ..acc, enemies: List.append(acc.enemies, e) }
        } else {
            next_hp = e.hp_pump + 1
            if next_hp >= hits_needed {
                pts = if e.kind == "fygar" { 250 } else { 150 }
                { enemies: acc.enemies, popped: Bool.True, points: acc.points + pts }
            } else {
                inflated = { ..e, hp_pump: next_hp, stunned: 2 }
                { ..acc, enemies: List.append(acc.enemies, inflated) }
            }
        })

enter_exit : Model, Pos, Str, Str -> Model
enter_exit = |model, target, direction, log_entry| {
    if exit_unlocked(model) {
        # Escape bonus rewards leftover air, so fast clean runs score more.
        bonus = (if model.level >= 2 { 250 } else { 100 }) + air_left(model) * (if model.level >= 2 { 2 } else { 5 })
        paid = pay_debt(model.score, model.hint_debt, bonus)
        {
            ..model,
            digger: target,
            facing: direction,
            score: paid.score,
            hint_debt: paid.debt,
            turn: model.turn + 1,
            action_count: model.action_count + 1,
            action_log: push_action(model.action_log, log_entry),
            phase: "escaped",
            outcome: "escaped",
            message: "Escaped level ${model.level.to_str()}! Bonus +${bonus.to_str()}. Press Next.",
        }
    } else {
        remaining = model.required_clears - model.cleared
        msg =
            if model.level >= 2 {
                "NOTICE: exit locked: dig ${remaining.to_str()} more soil or grab all gems."
            } else {
                "Exit locked: dig ${remaining.to_str()} more soil first."
            }
        { ..model, facing: direction, outcome: "blocked-exit", message: msg }
    }
}

# --- Deep Cavern Physics: Boulders, Pooka & Fygar --------------------------

resolve_cavern_turn : Model -> Model
resolve_cavern_turn = |model0| {
    # 1. Step boulders (wobble -> fall, crushing enemies or digger)
    model1 = step_boulders(model0)
    if model1.phase == "lost" {
        model1
    } else {
        # 2. Step enemies (Pooka chases in open tunnels; Fygar tunnels every 3rd turn & breathes flame)
        step_enemies(model1)
    }
}

step_boulders : Model -> Model
step_boulders = |model| {
    res = List.fold(model.boulders, {
        boulders: [],
        enemies: model.enemies,
        score: model.score,
        digger_hit: Bool.False,
        crushed_any: Bool.False,
    }, |acc, b| {
        below = { x: b.x, y: b.y + 1 }
        can_drop =
            b.y + 1 < model.height
            and !has_pos(model.soil, below)
            and !has_pos(model.rocks, below)
            and below != model.exit
            and !List.any(acc.boulders, |ob| ob.x == below.x and ob.y == below.y)
            and !List.any(model.boulders, |ob| ob.x == below.x and ob.y == below.y)

        if b.state == "resting" {
            next_b = if can_drop { { ..b, state: "wobble" } } else { b }
            { ..acc, boulders: List.append(acc.boulders, next_b) }
        } else if b.state == "wobble" {
            if can_drop {
                drop_boulder(model, acc, { ..b, state: "falling" })
            } else {
                { ..acc, boulders: List.append(acc.boulders, { ..b, state: "resting" }) }
            }
        } else {
            if can_drop {
                drop_boulder(model, acc, b)
            } else if b.fell >= 2 {
                # Shatter after falling 2+ cells
                acc
            } else {
                { ..acc, boulders: List.append(acc.boulders, { ..b, state: "resting", fell: 0 }) }
            }
        }
    })
    paid = pay_debt(model.score, model.hint_debt, res.score - model.score)
    if res.digger_hit {
        damage_digger({ ..model, boulders: res.boulders, enemies: res.enemies, score: paid.score, hint_debt: paid.debt }, "crushed")
    } else if res.crushed_any {
        {
            ..model,
            boulders: res.boulders,
            enemies: res.enemies,
            score: paid.score,
            hint_debt: paid.debt,
            outcome: "boulder-crush",
            message: "A boulder crushed a foe! +${(res.score - model.score).to_str()} points.",
        }
    } else {
        { ..model, boulders: res.boulders, enemies: res.enemies, score: paid.score, hint_debt: paid.debt }
    }
}

drop_boulder : Model, { boulders : List(Boulder), enemies : List(Enemy), score : U64, digger_hit : Bool, crushed_any : Bool }, Boulder -> { boulders : List(Boulder), enemies : List(Enemy), score : U64, digger_hit : Bool, crushed_any : Bool }
drop_boulder = |model, acc, b| {
    next_pos = { x: b.x, y: b.y + 1 }
    hit_digger = next_pos == model.digger
    crushed = List.keep_if(acc.enemies, |e| e.x == next_pos.x and e.y == next_pos.y)
    surviving = List.keep_if(acc.enemies, |e| !(e.x == next_pos.x and e.y == next_pos.y))
    n_crushed = List.len(crushed)
    bonus = n_crushed * 250 * (if n_crushed > 1 { n_crushed } else { 1 })
    moved_b = { x: next_pos.x, y: next_pos.y, state: "falling", fell: b.fell + 1 }
    {
        boulders: List.append(acc.boulders, moved_b),
        enemies: surviving,
        score: acc.score + bonus,
        digger_hit: acc.digger_hit or hit_digger,
        crushed_any: acc.crushed_any or n_crushed > 0,
    }
}

step_enemies : Model -> Model
step_enemies = |model| {
    res = List.fold(model.enemies, {
        enemies: [],
        soil: model.soil,
        digger_hit: Bool.False,
        hit_reason: "",
    }, |acc, e| {
        if e.stunned > 0 {
            next_hp = if e.stunned == 1 and e.hp_pump > 0 { e.hp_pump - 1 } else { e.hp_pump }
            { ..acc, enemies: List.append(acc.enemies, { ..e, stunned: e.stunned - 1, hp_pump: next_hp }) }
        } else if e.x == model.digger.x and e.y == model.digger.y {
            { ..acc, enemies: List.append(acc.enemies, e), digger_hit: Bool.True, hit_reason: "caught" }
        } else if e.kind == "fygar" and fygar_flame_hits(model, acc.soil, e) {
            { ..acc, enemies: List.append(acc.enemies, e), digger_hit: Bool.True, hit_reason: "flame" }
        } else {
            can_tunnel = e.kind == "fygar" and (model.turn % 3 == 0)
            best = choose_enemy_step(model, acc.soil, acc.enemies, e, can_tunnel)
            next_soil = if can_tunnel { List.keep_if(acc.soil, |s| s != best) } else { acc.soil }
            moved_e = { ..e, x: best.x, y: best.y }
            caught = best == model.digger
            {
                enemies: List.append(acc.enemies, moved_e),
                soil: next_soil,
                digger_hit: acc.digger_hit or caught,
                hit_reason: if caught { "caught" } else { acc.hit_reason },
            }
        }
    })
    if res.digger_hit {
        damage_digger({ ..model, enemies: res.enemies, soil: res.soil }, res.hit_reason)
    } else {
        { ..model, enemies: res.enemies, soil: res.soil }
    }
}

fygar_flame_hits : Model, List(Pos), Enemy -> Bool
fygar_flame_hits = |model, soil, e|
    if e.y != model.digger.y {
        Bool.False
    } else if model.digger.x > e.x and model.digger.x - e.x <= 2 {
        mid = { x: e.x + 1, y: e.y }
        !has_pos(model.rocks, mid) and !has_pos(soil, mid)
    } else if e.x > model.digger.x and e.x - model.digger.x <= 2 {
        mid = { x: e.x - 1, y: e.y }
        !has_pos(model.rocks, mid) and !has_pos(soil, mid)
    } else {
        Bool.False
    }

choose_enemy_step : Model, List(Pos), List(Enemy), Enemy, Bool -> Pos
choose_enemy_step = |model, soil, placed, e, can_tunnel| {
    cur = { x: e.x, y: e.y }
    dirs = ["N", "S", "E", "W"]
    candidates = List.fold(dirs, [], |acc, d|
        match target_of(model, cur, d) {
            Outside => acc
            Inside(p) => {
                blocked =
                    has_pos(model.rocks, p)
                    or has_boulder(model.boulders, p)
                    or p == model.exit
                    or (!can_tunnel and has_pos(soil, p))
                    or List.any(placed, |oe| oe.x == p.x and oe.y == p.y)
                    or List.any(model.enemies, |oe| oe.id != e.id and oe.x == p.x and oe.y == p.y)
                if blocked { acc } else { List.append(acc, p) }
            }
        })
    # Chase, do not wander: only step sideways or closer, never away.
    List.fold(candidates, { pos: cur, dist: manhattan(cur, model.digger) + 1 }, |best, p| {
        d = manhattan(p, model.digger)
        if d < best.dist { { pos: p, dist: d } } else { best }
    }).pos
}

damage_digger : Model, Str -> Model
damage_digger = |model, reason| {
    cause =
        if reason == "crushed" {
            "Crushed by a boulder!"
        } else if reason == "flame" {
            "Torched by Fygar flame!"
        } else {
            "Caught by a foe!"
        }
    if model.lives <= 1 {
        {
            ..model,
            lives: 0,
            phase: "lost",
            outcome: reason,
            message: "${cause} Game over. Next=new run, Reset=retry.",
        }
    } else {
        # Respawn at the shaft with foes stunned and air topped back up to
        # at least half, so one death cannot chain into the next.
        half_air_turn = air_allowance(model) / 2
        {
            ..model,
            lives: model.lives - 1,
            digger: { x: 1, y: 0 },
            facing: "E",
            enemies: List.map(model.enemies, |e| { ..e, stunned: if e.stunned < 2 { 2 } else { e.stunned } }),
            turn: if model.turn > half_air_turn { half_air_turn } else { model.turn },
            outcome: "${reason}-respawn",
            message: "${cause} Lives ${(model.lives - 1).to_str()} left; back at the shaft.",
        }
    }
}

# --- Geometry & Helpers ----------------------------------------------------

is_direction : Str -> Bool
is_direction = |direction| direction == "N" or direction == "S" or direction == "E" or direction == "W"

target_of : Model, Pos, Str -> [Inside(Pos), Outside]
target_of = |model, from, direction|
    if direction == "E" and from.x + 1 < model.width {
        Inside({ x: from.x + 1, y: from.y })
    } else if direction == "W" and from.x > 0 {
        Inside({ x: from.x - 1, y: from.y })
    } else if direction == "S" and from.y + 1 < model.height {
        Inside({ x: from.x, y: from.y + 1 })
    } else if direction == "N" and from.y > 0 {
        Inside({ x: from.x, y: from.y - 1 })
    } else {
        Outside
    }

has_pos : List(Pos), Pos -> Bool
has_pos = |items, pos| List.any(items, |cell| cell == pos)

has_boulder : List(Boulder), Pos -> Bool
has_boulder = |boulders, pos| List.any(boulders, |b| b.x == pos.x and b.y == pos.y)

enemy_at : List(Enemy), Pos -> [Found(Enemy), NotFound]
enemy_at = |enemies, pos|
    List.fold(enemies, NotFound, |acc, e|
        match acc {
            Found(_) => acc
            NotFound => if e.x == pos.x and e.y == pos.y { Found(e) } else { NotFound }
        })

manhattan : Pos, Pos -> U64
manhattan = |a, b| {
    dx = if a.x >= b.x { a.x - b.x } else { b.x - a.x }
    dy = if a.y >= b.y { a.y - b.y } else { b.y - a.y }
    dx + dy
}

dedup_pos : List(Pos) -> List(Pos)
dedup_pos = |items|
    List.fold(items, [], |acc, p| if has_pos(acc, p) { acc } else { List.append(acc, p) })

range_u64 : U64, U64 -> List(U64)
range_u64 = |start, stop| range_go(start, stop, [])

range_go : U64, U64, List(U64) -> List(U64)
range_go = |cur, stop, acc|
    if cur >= stop {
        acc
    } else {
        range_go(cur + 1, stop, List.append(acc, cur))
    }

push_action : Str, Str -> Str
push_action = |log, entry| {
    joined = if log == "" { entry } else { "${log},${entry}" }
    if Str.count_utf8_bytes(joined) > 128 {
        bytes = Str.to_utf8(joined)
        match Str.from_utf8(List.drop_first(bytes, List.len(bytes) - 128)) {
            Ok(s) => s
            Err(_) => entry
        }
    } else {
        joined
    }
}

# --- View ------------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

# One cabinet for both stages: goal line, board, live score/air status,
# last-command feedback, a danger warning, and the declared button rows.
# Every bracketed label is a real text command (case-insensitive), and no
# other line uses brackets, so the button deck parses exactly these.
view : Model -> Str
view = |model| {
    scr_w = 58
    scr_h = model.height + 9
    frame = Screen.boxed(Screen.new(scr_w, scr_h), 0, 0, scr_w, scr_h, "burrow L${model.level.to_str()}")
    grid = List.fold(range_u64(0, model.height), frame, |screen, y|
        Screen.put_text(screen, 2, y + 2, row_text(model, y), plain))
    base = model.height + 2
    lines = [
        { y: 1, text: goal_line(model) },
        { y: base, text: status_line(model) },
        { y: base + 1, text: model.message },
        { y: base + 2, text: warning_line(model) },
        { y: base + 3, text: buttons_row1(model) },
        { y: base + 4, text: buttons_row2(model) },
        { y: base + 5, text: "Keys: WASD/arrows dig+move, F pump, Z wait, ? help" },
    ]
    Screen.render_json(
        List.fold(lines, grid, |screen, line| Screen.put_text(screen, 2, line.y, line.text, plain)),
    )
}

goal_line : Model -> Str
goal_line = |model|
    if model.phase == "escaped" {
        "GOAL met: you escaped level ${model.level.to_str()}. Press Next."
    } else if model.phase == "lost" {
        "GOAL missed: run over on level ${model.level.to_str()}. Next or Reset."
    } else if exit_unlocked(model) {
        "GOAL: exit is OPEN - reach it before air runs out!"
    } else if model.level <= 1 {
        "GOAL: dig ${model.required_clears.to_str()} soil to unlock the exit, then escape."
    } else {
        gems_total = model.gems_collected + List.len(model.gems)
        "GOAL: dig ${model.required_clears.to_str()} soil or grab all ${gems_total.to_str()} gems, then exit."
    }

# Declared, state-aware button rows: every bracketed label works typed
# verbatim (case-insensitive); no other view line uses brackets.
buttons_row1 : Model -> Str
buttons_row1 = |model|
    if model.phase == "escaped" {
        "Buttons: [Next] [Reset] [Hint] [Help]"
    } else if model.phase == "lost" {
        "Buttons: [Next] [Reset] [Deep] [Hint] [Help]"
    } else {
        "Buttons: [Up] [Down] [Left] [Right] [Dig] [Pump]"
    }

buttons_row2 : Model -> Str
buttons_row2 = |model|
    if model.phase == "escaped" {
        "Next descends deeper; Reset replays this level."
    } else if model.phase == "lost" {
        "Next is a new run; Reset retries this level."
    } else if model.level <= 1 {
        "Buttons: [Hint] [Wait] [Reset] [Help] [Deep]"
    } else {
        "Buttons: [Hint] [Wait] [Reset] [Help]"
    }

status_line : Model -> Str
status_line = |model| {
    gems_total = model.gems_collected + List.len(model.gems)
    "Score ${model.score.to_str()} Lives ${model.lives.to_str()} Air ${air_left(model).to_str()} Dug ${model.cleared.to_str()}/${model.required_clears.to_str()} Gems ${model.gems_collected.to_str()}/${gems_total.to_str()} Foes ${List.len(model.enemies).to_str()} Grade ${grade_for(model)}"
}

warning_line : Model -> Str
warning_line = |model|
    if model.phase == "escaped" {
        "ESCAPED! Score ${model.score.to_str()}, grade ${grade_for(model)}. Next: level ${(model.level + 1).to_str()}."
    } else if model.phase == "lost" {
        "GAME OVER. Final score ${model.score.to_str()}, grade ${grade_for(model)}. Next or Reset."
    } else if List.any(model.boulders, |b| b.x == model.digger.x and b.y + 1 == model.digger.y and b.state != "resting") {
        "DANGER: boulder overhead - move out from under it!"
    } else if List.any(model.enemies, |e| e.kind == "fygar" and e.stunned == 0 and fygar_flame_hits(model, model.soil, e)) {
        "DANGER: in Fygar flame range - move or pump it!"
    } else if List.any(model.enemies, |e| e.stunned == 0 and manhattan({ x: e.x, y: e.y }, model.digger) <= 1) {
        "DANGER: a foe is next to you - pump it or flee!"
    } else if air_left(model) <= 5 {
        "DANGER: air low (${air_left(model).to_str()} left) - hurry to the exit!"
    } else if exit_unlocked(model) {
        "Exit OPEN. Facing ${dir_name(model.facing)}; reach the exit to escape."
    } else if model.hint_debt > 0 {
        "Exit locked. Hint debt ${model.hint_debt.to_str()} pts. Facing ${dir_name(model.facing)}."
    } else {
        "Exit locked. Facing ${dir_name(model.facing)}. Hint costs 25 (3/level)."
    }

row_text : Model, U64 -> Str
row_text = |model, y| Str.join_with(List.map(range_u64(0, model.width), |x| glyph(model, { x: x, y: y })), " ")

glyph : Model, Pos -> Str
glyph = |model, pos|
    if pos == model.digger {
        "A"
    } else if has_boulder_state(model.boulders, pos, "wobble") {
        "!"
    } else if has_boulder_state(model.boulders, pos, "falling") {
        "v"
    } else if has_boulder(model.boulders, pos) {
        "O"
    } else {
        match enemy_at(model.enemies, pos) {
            Found(e) => if e.kind == "fygar" { "F" } else { "P" }
            NotFound =>
                if has_pos(model.rocks, pos) {
                    "#"
                } else if pos == model.exit {
                    # Lowercase while locked, uppercase once open.
                    if exit_unlocked(model) { "X" } else { "x" }
                } else if has_pos(model.gems, pos) {
                    "$"
                } else if has_pos(model.soil, pos) {
                    "s"
                } else {
                    "."
                }
        }
    }

has_boulder_state : List(Boulder), Pos, Str -> Bool
has_boulder_state = |boulders, pos, st| List.any(boulders, |b| b.x == pos.x and b.y == pos.y and b.state == st)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, RunGraph & Persistence ---------------------------------------

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    vals = [
        model.seed,
        model.level,
        model.digger.x,
        model.digger.y,
        model.cleared,
        model.score,
        model.lives,
        model.turn,
        List.len(model.soil),
        List.len(model.enemies),
        List.len(model.boulders),
        List.len(model.gems),
        model.hint_debt,
        model.hints_used,
        model.resets_used,
        model.gems_collected,
        model.required_clears,
        model.exit.x,
        model.exit.y,
        model.action_count,
        model.level_start_score,
        model.level_start_lives,
    ]
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(vals))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "burrow-s${model.seed.to_str()}-l${model.level.to_str()}"
    if model.phase == "escaped" or model.phase == "lost" {
        match RunGraph.plan_leaderboard_entry({
            app_id: "burrow",
            run_id: run_id,
            player_id: "digger",
            cohort: "default",
            score: model.score,
            metric: "score",
            provenance: "self_reported",
            next_tick_assisted: Bool.False,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "burrow",
            build_sha256: "burrow-v2",
            seed: model.seed,
            cohort: "default",
            offline: Bool.True,
            started_at: model.turn,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "escaped" {
        "Burrow L${model.level.to_str()} escaped with ${model.cleared.to_str()} soil cells cleared (score ${model.score.to_str()})"
    } else if model.phase == "lost" {
        "Burrow L${model.level.to_str()} lost (${model.outcome}, score ${model.score.to_str()})"
    } else {
        "Burrow L${model.level.to_str()} digging (${model.cleared.to_str()}/${model.required_clears.to_str()} cleared)"
    }

pos_str : Pos -> Str
pos_str = |p| "[${p.x.to_str()},${p.y.to_str()}]"

pos_list_str : List(Pos) -> Str
pos_list_str = |items| "[${Str.join_with(List.map(items, pos_str), ",")}]"

boulder_str : Boulder -> Str
boulder_str = |b| "{\"x\":${b.x.to_str()},\"y\":${b.y.to_str()},\"state\":\"${b.state}\",\"fell\":${b.fell.to_str()}}"

enemy_str : Enemy -> Str
enemy_str = |e| "{\"id\":${e.id.to_str()},\"kind\":\"${e.kind}\",\"x\":${e.x.to_str()},\"y\":${e.y.to_str()},\"hp_pump\":${e.hp_pump.to_str()},\"stunned\":${e.stunned.to_str()}}"

encode_str : Str -> Str
encode_str = Line.json_quote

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
id_raw_records = |model| {
    milestone = if model.phase == "escaped" or model.phase == "lost" { "true" } else { "false" }
    Str.join_with([
        "{\"digger\":${pos_str(model.digger)}",
        "\"soil\":${pos_list_str(model.soil)}",
        "\"cleared_count\":${model.cleared.to_str()}",
        "\"phase\":${encode_str(model.phase)}",
        "\"outcome\":${encode_str(model.outcome)}",
        "\"run_schema\":\"id.run/v1\"",
        "\"seed\":${model.seed.to_str()}",
        "\"level\":${model.level.to_str()}",
        "\"width\":${model.width.to_str()}",
        "\"height\":${model.height.to_str()}",
        "\"lives\":${model.lives.to_str()}",
        "\"score\":${model.score.to_str()}",
        "\"gems_remaining\":${List.len(model.gems).to_str()}",
        "\"gems_collected\":${model.gems_collected.to_str()}",
        "\"enemies_remaining\":${List.len(model.enemies).to_str()}",
        "\"boulders_count\":${List.len(model.boulders).to_str()}",
        "\"turn\":${model.turn.to_str()}",
        "\"action_count\":${model.action_count.to_str()}",
        "\"persistence_hint\":\"auto_saved\"",
        "\"autosave_milestone\":${milestone}",
        "\"state_hash\":\"${state_hash_hex(model)}\"",
        "\"graph_proposal\":${encode_str(graph_proposal_json(model))}",
        "\"message\":${encode_str(model.message)}",
        "\"air_remaining\":${air_left(model).to_str()}",
        "\"exit_unlocked\":${if exit_unlocked(model) { "true" } else { "false" }}",
        "\"grade\":${encode_str(grade_for(model))}",
        "\"hint_debt\":${model.hint_debt.to_str()}",
        "\"hints_used\":${model.hints_used.to_str()}",
        "\"app_result\":{\"app_id\":\"burrow\",\"result_kind\":\"completion\",\"players\":[\"digger\"],\"score\":${model.score.to_str()},\"outcome\":${encode_str(model.phase)},\"leaderboard_eligible\":${if model.verified { "true" } else { "false" }},\"summary\":${encode_str(result_summary(model))}}}",
    ], ",")
}

wants : Model -> Str
wants = |_model| "{}"

# --- Snapshot / Restore (v2 lossless + legacy v1 accepted) -----------------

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
id_raw_snapshot = |model| {
    bs = "[${Str.join_with(List.map(model.boulders, boulder_str), ",")}]"
    es = "[${Str.join_with(List.map(model.enemies, enemy_str), ",")}]"
    Str.join_with([
        "{\"v\":2",
        "\"seed\":${model.seed.to_str()}",
        "\"level\":${model.level.to_str()}",
        "\"width\":${model.width.to_str()}",
        "\"height\":${model.height.to_str()}",
        "\"digger\":${pos_str(model.digger)}",
        "\"facing\":\"${model.facing}\"",
        "\"soil\":${pos_list_str(model.soil)}",
        "\"rocks\":${pos_list_str(model.rocks)}",
        "\"exit\":${pos_str(model.exit)}",
        "\"required_clears\":${model.required_clears.to_str()}",
        "\"cleared_count\":${model.cleared.to_str()}",
        "\"boulders\":${bs}",
        "\"enemies\":${es}",
        "\"gems\":${pos_list_str(model.gems)}",
        "\"gems_collected\":${model.gems_collected.to_str()}",
        "\"lives\":${model.lives.to_str()}",
        "\"score\":${model.score.to_str()}",
        "\"turn\":${model.turn.to_str()}",
        "\"action_count\":${model.action_count.to_str()}",
        "\"action_log\":${encode_str(model.action_log)}",
        "\"phase\":${encode_str(model.phase)}",
        "\"outcome\":${encode_str(model.outcome)}",
        # Appended fields: older snapshots simply lack them (see restore).
        "\"message\":${encode_str(model.message)}",
        "\"level_start_score\":${model.level_start_score.to_str()}",
        "\"level_start_lives\":${model.level_start_lives.to_str()}",
        "\"hint_debt\":${model.hint_debt.to_str()}",
        "\"hints_used\":${model.hints_used.to_str()}",
        "\"resets_used\":${model.resets_used.to_str()}",
        "\"check\":\"${state_hash_hex(model)}\"}",
    ], ",")
}

parse_pos_list : RocJson, Str, U64, U64 -> List(Pos)
parse_pos_list = |doc, key, w, h|
    List.keep_if(List.map(RocJson.get_array_or(doc, key, []), pos_item), |p| p.x < w and p.y < h)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) =>
                match RocJson.as_array(RocJson.get_or_null(doc, "digger")) {
                    Err(_) => initial
                    Ok(_) => {
                        v = number_field(doc, "v")
                        if v == 2 {
                            restore_v2(doc)
                        } else {
                            restore_v1(doc)
                        }
                    }
                }
        }
    }

restore_v1 : RocJson -> Model
restore_v1 = |doc| {
    digger = pos_of(doc, "digger")
    clamped_digger = { x: clamp(digger.x, 0, stage1_width - 1), y: clamp(digger.y, 0, stage1_height - 1) }
    cleared = clamp(number_field(doc, "cleared_count"), 0, stage1_required)
    raw_phase = RocJson.get_string_or(doc, "phase", "")
    # A claimed escape must actually stand on the exit with the quota met;
    # anything else restores as still digging. Legacy saves are playable
    # but unverified (no checksum), so they are not leaderboard-eligible.
    phase =
        if raw_phase == "escaped" and clamped_digger == stage1_exit and cleared >= stage1_required {
            "escaped"
        } else {
            "digging"
        }
    {
        ..initial,
        digger: clamped_digger,
        soil: dedup_pos(parse_pos_list(doc, "soil", stage1_width, stage1_height)),
        cleared: cleared,
        phase: phase,
        outcome: strip_brackets(RocJson.get_string_or(doc, "outcome", "")),
        verified: Bool.False,
    }
}

restore_v2 : RocJson -> Model
restore_v2 = |doc| {
    level = clamp(number_field(doc, "level"), 1, 999)
    w = clamp(number_field(doc, "width"), 4, deep_width)
    h = clamp(number_field(doc, "height"), 3, deep_height)
    digger_raw = pos_of(doc, "digger")
    digger = { x: clamp(digger_raw.x, 0, w - 1), y: clamp(digger_raw.y, 0, h - 1) }
    exit_raw = pos_of_default(doc, "exit", { x: w - 1, y: h - 1 })
    exit_p = { x: clamp(exit_raw.x, 0, w - 1), y: clamp(exit_raw.y, 0, h - 1) }
    raw_facing = RocJson.get_string_or(doc, "facing", "")
    facing = if is_direction(raw_facing) { raw_facing } else { "E" }
    score = clamp(number_field(doc, "score"), 0, 1000000)
    lives = clamp(number_field(doc, "lives"), 0, 9)
    required = clamp(number_field(doc, "required_clears"), 1, w * h)
    cleared = clamp(number_field(doc, "cleared_count"), 0, w * h)
    gems = dedup_pos(parse_pos_list(doc, "gems", w, h))
    gems_collected = clamp(number_field(doc, "gems_collected"), 0, 99)
    raw_phase = RocJson.get_string_or(doc, "phase", "")
    quota_met = cleared >= required or (level >= 2 and List.len(gems) == 0 and gems_collected > 0)
    phase =
        if raw_phase == "escaped" and digger == exit_p and quota_met {
            "escaped"
        } else if raw_phase == "lost" or lives == 0 {
            "lost"
        } else {
            "digging"
        }
    raw_turn = number_field(doc, "turn")
    # Snapshots from before the air clock may carry a turn count past the
    # allowance; leave a digging restore one turn of air instead of an
    # instant death on the next move.
    turn = if phase == "digging" and raw_turn >= air_allowance_for(level) { air_allowance_for(level) - 1 } else { raw_turn }
    level_start_score = match opt_number_field(doc, "level_start_score") {
        Some(found) => clamp(found, 0, 1000000)
        None => score
    }
    level_start_lives = match opt_number_field(doc, "level_start_lives") {
        Some(found) => clamp(found, 0, 9)
        None => lives
    }
    hint_debt = clamp(match opt_number_field(doc, "hint_debt") {
        Some(found) => found
        None => 0
    }, 0, 10000)
    hints_used = clamp(match opt_number_field(doc, "hints_used") {
        Some(found) => found
        None => 0
    }, 0, 99)
    resets_used = clamp(match opt_number_field(doc, "resets_used") {
        Some(found) => found
        None => 0
    }, 0, 99)
    candidate = {
        seed: number_field(doc, "seed"),
        level: level,
        width: w,
        height: h,
        digger: digger,
        facing: facing,
        soil: dedup_pos(parse_pos_list(doc, "soil", w, h)),
        rocks: dedup_pos(parse_pos_list(doc, "rocks", w, h)),
        exit: exit_p,
        required_clears: required,
        cleared: cleared,
        boulders: dedup_boulders(List.keep_if(List.map(RocJson.get_array_or(doc, "boulders", []), boulder_item), |b| b.x < w and b.y < h)),
        enemies: dedup_enemies(List.keep_if(List.map(RocJson.get_array_or(doc, "enemies", []), enemy_item), |e| e.x < w and e.y < h)),
        gems: gems,
        gems_collected: gems_collected,
        lives: lives,
        score: score,
        turn: turn,
        action_count: clamp(number_field(doc, "action_count"), 0, 1000000),
        action_log: clamp_log(strip_brackets(RocJson.get_string_or(doc, "action_log", ""))),
        phase: phase,
        outcome: strip_brackets(RocJson.get_string_or(doc, "outcome", "")),
        # Brackets are stripped so a restored message can never inject a
        # fake declared button into the view.
        message: strip_brackets(RocJson.get_string_or(doc, "message", "")),
        level_start_score: level_start_score,
        level_start_lives: level_start_lives,
        hint_debt: hint_debt,
        hints_used: hints_used,
        resets_used: resets_used,
        verified: Bool.False,
        difficulty: "normal",
    }
    # A snapshot whose checksum matches its contents restores verified
    # (leaderboard-eligible); edited or legacy snapshots still play, but
    # their score is not eligible. This is tamper-evidence, not a secret.
    check = RocJson.get_string_or(doc, "check", "")
    if check != "" and check == state_hash_hex(candidate) {
        { ..candidate, verified: Bool.True }
    } else {
        candidate
    }
}

dedup_boulders : List(Boulder) -> List(Boulder)
dedup_boulders = |items|
    List.fold(items, [], |acc, b| if List.any(acc, |o| o.x == b.x and o.y == b.y) { acc } else { List.append(acc, b) })

dedup_enemies : List(Enemy) -> List(Enemy)
dedup_enemies = |items|
    List.fold(items, [], |acc, e|
        if List.any(acc, |o| o.id == e.id or (o.x == e.x and o.y == e.y)) { acc } else { List.append(acc, e) })

clamp_log : Str -> Str
clamp_log = |text|
    if Str.count_utf8_bytes(text) > 128 {
        match Str.from_utf8(List.take_first(Str.to_utf8(text), 128)) {
            Ok(short) => short
            Err(_) => ""
        }
    } else {
        text
    }

# --- JSON Helpers ----------------------------------------------------------

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

boulder_item : RocJson -> Boulder
boulder_item = |item| {
    raw_s = RocJson.get_string_or(item, "state", "")
    st = if raw_s == "wobble" or raw_s == "falling" { raw_s } else { "resting" }
    { x: number_field(item, "x"), y: number_field(item, "y"), state: st, fell: number_field(item, "fell") }
}

enemy_item : RocJson -> Enemy
enemy_item = |item| {
    raw_k = RocJson.get_string_or(item, "kind", "")
    k = if raw_k == "fygar" { "fygar" } else { "pooka" }
    {
        id: number_field(item, "id"),
        kind: k,
        x: number_field(item, "x"),
        y: number_field(item, "y"),
        hp_pump: clamp(number_field(item, "hp_pump"), 0, 5),
        stunned: clamp(number_field(item, "stunned"), 0, 5),
    }
}

pos_of : RocJson, Str -> Pos
pos_of = |doc, key| pos_of_default(doc, key, { x: 0, y: 1 })

pos_of_default : RocJson, Str, Pos -> Pos
pos_of_default = |doc, key, fallback|
    match RocJson.as_array(RocJson.get_or_null(doc, key)) {
        Ok(items) => { x: item_number(items, 0), y: item_number(items, 1) }
        Err(_) => fallback
    }

pos_item : RocJson -> Pos
pos_item = |item|
    match RocJson.as_array(item) {
        Ok(items) => { x: item_number(items, 0), y: item_number(items, 1) }
        Err(_) => { x: 0, y: 0 }
    }

item_number : List(RocJson), U64 -> U64
item_number = |items, index|
    match List.get(items, index) {
        Ok(found) => number(found)
        Err(_) => 0
    }

number_field = |value, key| number(RocJson.get_or_null(value, key))

# Like number_field, but distinguishes an absent field (legacy snapshot)
# from a field that is present and zero.
opt_number_field : RocJson, Str -> [Some(U64), None]
opt_number_field = |value, key|
    match RocJson.as_number(RocJson.get_or_null(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(found) => Some(found)
                Err(_) => None
            }
        Err(_) => None
    }

number = |value|
    match RocJson.as_number(value) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(found) => found
                Err(_) => 0
            }
        Err(_) => 0
    }

# --- tests -----------------------------------------------------------------

bur1 = update(init(1), 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d1\"}")
bur2 = update(bur1, 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d2\"}")
bur_rock = update(bur2, 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d3-rock\"}")
bur3 = update(bur2, 1, "{\"kind\":\"Dig\",\"direction\":\"S\",\"event\":\"d3\"}")
bur4 = update(bur3, 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d4\"}")

expect bur1.outcome == "cleared" and bur1.cleared == 1
expect bur_rock.outcome == "blocked-rock" and bur_rock.digger == bur2.digger and bur_rock.cleared == bur2.cleared
expect bur4.phase == "escaped" and bur4.outcome == "escaped" and bur4.cleared == 3
expect update(init(1), 1, "{\"kind\":\"Walk\",\"direction\":\"W\"}").outcome == "refused"
expect update(init(1), 1, "not-valid-json").outcome == "refused"
expect restore(snapshot(bur3)) == bur3
expect restore("<<<malformed>>>") == initial
expect Str.contains(records(bur4), "\"result_kind\":\"completion\"")
expect Str.contains(records(bur4), "\"persistence_hint\":\"auto_saved\"")
expect Str.contains(records(bur4), "\"run_schema\":\"id.run/v1\"")
expect Str.contains(records(bur4), "id.leaderboard/v1")

# Legacy v1 snapshot compatibility
v1_snap = "{\"digger\":[2,1],\"soil\":[[2,2]],\"cleared_count\":2,\"phase\":\"digging\",\"outcome\":\"cleared\"}"
v1_restored = restore(v1_snap)
expect v1_restored.digger == { x: 2, y: 1 } and v1_restored.cleared == 2 and v1_restored.level == 1

# Deep cavern progression from Stage 1 and direct seed >= 2
deep_from_next = update(bur4, 1, "{\"kind\":\"NextLevel\"}")
expect deep_from_next.level == 2 and deep_from_next.width == 16 and deep_from_next.height == 12
expect List.len(deep_from_next.enemies) >= 1 and List.len(deep_from_next.boulders) >= 1 and List.len(deep_from_next.gems) >= 1

deep_seed = init(42)
expect deep_seed.level == 2 and deep_seed.seed == 42 and deep_seed.width == 16
expect restore(snapshot(deep_seed)) == deep_seed
expect deep_seed == init(42)

# Pump attack inflates and pops an adjacent enemy
pump_setup = {
    ..deep_seed,
    digger: { x: 2, y: 0 },
    facing: "E",
    enemies: [{ id: 9, kind: "pooka", x: 3, y: 0, hp_pump: 0, stunned: 0 }],
    boulders: [],
}
p1_state = update(pump_setup, 1, "{\"kind\":\"Pump\",\"direction\":\"E\"}")
p2_state = update(p1_state, 1, "{\"kind\":\"Pump\",\"direction\":\"E\"}")
p3_state = update(p2_state, 1, "{\"kind\":\"Pump\",\"direction\":\"E\"}")
expect p1_state.outcome == "pumped"
expect p3_state.outcome == "pumped-pop" and List.len(p3_state.enemies) == 0 and p3_state.score >= 150

# Falling boulder wobbles then crushes enemy below
boulder_setup = {
    ..deep_seed,
    digger: { x: 1, y: 0 },
    soil: [{ x: 4, y: 2 }],
    rocks: [],
    boulders: [{ x: 4, y: 1, state: "resting", fell: 0 }],
    enemies: [{ id: 7, kind: "pooka", x: 4, y: 3, hp_pump: 0, stunned: 3 }],
}
b_dig = update({ ..boulder_setup, digger: { x: 3, y: 2 } }, 1, "{\"kind\":\"Dig\",\"direction\":\"E\"}")
# After digging (4,2), boulder at (4,1) enters wobble; digger walks W away from (4,2)
b_walk = update(b_dig, 1, "{\"kind\":\"Walk\",\"direction\":\"W\"}")
# Boulder falls to (4,2); next step falls to (4,3) and crushes enemy
b_walk2 = update(b_walk, 1, "{\"kind\":\"Walk\",\"direction\":\"W\"}")
expect b_walk2.outcome == "boulder-crush" and List.len(b_walk2.enemies) == 0 and b_walk2.score >= 250

# --- Arcade-quarter behavior: buttons, aliases, feedback, air, lifecycle ---

# Declared buttons, goal line, and live score/air are in the view text
expect Str.contains(view(init(1)), "Buttons: [Up] [Down] [Left] [Right] [Dig] [Pump]")
expect Str.contains(view(init(1)), "Buttons: [Hint] [Wait] [Reset] [Help] [Deep]")
expect Str.contains(view(init(1)), "GOAL: dig 3 soil") and Str.contains(view(init(1)), "Score 0")
expect Str.contains(view(init(1)), "Air 14") and Str.contains(view(deep_seed), "GOAL: dig 10 soil")

# Button labels and word/key aliases work case-insensitively
expect update(init(1), 1, "Right").outcome == "cleared"
expect update(init(1), 1, "UP").outcome == "moved"
expect update(init(1), 1, "dig east").outcome == "cleared"
expect update(init(1), 1, "DIG E").outcome == "cleared"
expect update(init(1), 1, "{\"kind\":\"dig\",\"direction\":\"east\"}").outcome == "cleared"
expect update(init(1), 1, "Pump").outcome == "pump-miss"
expect Str.contains(update(init(1), 1, "Pump").message, "No foe to pump")
expect update(init(1), 1, "Help").outcome == "help"
expect update(init(1), 1, "Hint").outcome == "hint"
expect Str.contains(update(init(1), 1, "Hint").message, "dig east")
expect update(init(1), 1, "Hint").turn == 0 and update(init(1), 1, "Help").turn == 0

# Illegal and unknown input explains itself instead of a silent refusal
expect update(init(1), 1, "xyzzy").outcome == "refused"
expect Str.contains(update(init(1), 1, "xyzzy").message, "NOTICE: unknown 'xyzzy'")
expect !Str.contains(update(init(1), 1, "[Foo]").message, "[")
expect Str.contains(update(init(1), 1, "").message, "NOTICE: type a command")
expect Str.contains(update(init(1), 1, "dig sideways").message, "NOTICE: dig where?")
expect Str.contains(update(init(1), 1, "{\"kind\":\"Dance\"}").message, "NOTICE: unknown kind")
expect update(init(1), 1, "walk east").outcome == "blocked-soil"
expect Str.contains(update(init(1), 1, "walk east").message, "Dig it")
expect update(init(1), 1, "Left").outcome == "refused"
expect Str.contains(update(init(1), 1, "Left").message, "no way west")
expect Str.contains(update(init(1), 1, "Next").message, "NOTICE: not yet")

# Locked exit says what is missing; Dig into an open tunnel moves
exit_probe = update({ ..init(1), digger: { x: 2, y: 2 } }, 1, "Right")
expect exit_probe.outcome == "blocked-exit" and Str.contains(exit_probe.message, "dig 3 more soil")
dig_open = update(update(update(init(1), 1, "Up"), 1, "Right"), 1, "Dig")
expect dig_open.outcome == "moved" and dig_open.digger == { x: 2, y: 0 }

# Bumping a foe is blocked with a warning, not a silent death
foe_bump = update(pump_setup, 1, "Right")
expect foe_bump.outcome == "blocked-foe" and foe_bump.turn == pump_setup.turn
expect Str.contains(view(pump_setup), "DANGER: a foe is next to you")
expect Str.contains(update(pump_setup, 1, "Hint").message, "pump east")

# Play to completion on buttons alone: win stage 1, Next keeps score/lives
btn_win = update(update(update(update(init(1), 1, "Right"), 1, "Right"), 1, "Down"), 1, "Right")
expect btn_win.phase == "escaped" and btn_win.score == 185
expect Str.contains(view(btn_win), "ESCAPED!")
btn_next = update(btn_win, 1, "Next")
expect btn_next.level == 2 and btn_next.score == 335 and btn_next.lives == 3 and btn_next.phase == "digging"

# Deep win: cleared quota unlocks the exit; Next descends keeping setup
deep_win_setup = { ..deep_seed, digger: { x: 14, y: 11 }, facing: "E", cleared: deep_seed.required_clears }
deep_win = update(deep_win_setup, 1, "Right")
expect deep_win.phase == "escaped" and deep_win.score == 408
deep_next = update(deep_win, 1, "next")
expect deep_next.level == 3 and deep_next.score == 608 and deep_next.seed == 42

# Air clock: waiting out stage 1 costs a life and restarts, then game over
wait_n : Model, U64 -> Model
wait_n = |model, n| if n == 0 { model } else { wait_n(update(model, 1, "Wait"), n - 1) }
air_retry = wait_n(init(1), 14)
expect air_retry.outcome == "out-of-air" and air_retry.lives == 2 and air_retry.turn == 0
air_dead = wait_n(air_retry, 28)
expect air_dead.phase == "lost" and air_dead.lives == 0 and air_dead.outcome == "out-of-air"
expect Str.contains(view(air_dead), "GAME OVER")
air_new_run = update(air_dead, 1, "Next")
expect air_new_run.phase == "digging" and air_new_run.level == 1 and air_new_run.lives == 3
expect update(air_dead, 1, "Right").outcome == "refused"

# Deep air death is a loss; Next starts a fresh run on the same seed
deep_air_dead = update({ ..deep_seed, lives: 1, turn: 78 }, 1, "Wait")
expect deep_air_dead.phase == "lost" and deep_air_dead.outcome == "out-of-air"
deep_new_run = update(deep_air_dead, 1, "Next")
expect deep_new_run.level == 2 and deep_new_run.seed == 42 and deep_new_run.lives == 3 and deep_new_run.score == 0

# Reset retries the same level from its starting lives/score, seed kept
reset_probe = update(
    { ..deep_seed, level: 5, score: 900, level_start_score: 700, lives: 2, level_start_lives: 3, cleared: 9 },
    1,
    "Reset",
)
expect reset_probe.level == 5 and reset_probe.score == 700 and reset_probe.lives == 3
expect reset_probe.cleared == 0 and reset_probe.seed == 42 and reset_probe.outcome == "reset"
expect reset_probe.required_clears == 16

# Escalation: deeper levels demand more soil and allow less air
expect air_allowance_for(1) == 14 and air_allowance_for(2) == 79 and air_allowance_for(13) == 45
expect List.len(deep_seed.enemies) >= 2 and List.len(deep_seed.boulders) >= 3 and List.len(deep_seed.gems) >= 3

# Snapshot roundtrip carries the new fields; legacy v2 without them restores
hint_state = update(init(1), 1, "Hint")
expect restore(snapshot(hint_state)) == hint_state

# Two stacked boulders can currently resolve out of order, overlapping in
# one cell and making the app's own checksum fail on restore.
stacked = {
    ..init(0),
    width: 4,
    height: 4,
    digger: { x: 0, y: 0 },
    soil: [{ x: 1, y: 3 }],
    rocks: [],
    exit: { x: 3, y: 3 },
    boulders: [
        { x: 1, y: 1, state: "falling", fell: 0 },
        { x: 1, y: 2, state: "falling", fell: 0 },
    ],
}
stacked_step = step_boulders(stacked)
expect List.len(dedup_boulders(stacked_step.boulders)) == List.len(stacked_step.boulders)
expect restore(snapshot(stacked_step)) == stacked_step

legacy_v2 = "{\"v\":2,\"seed\":42,\"level\":2,\"width\":16,\"height\":12,\"digger\":[1,0],\"facing\":\"E\",\"soil\":[],\"rocks\":[],\"exit\":[15,11],\"required_clears\":10,\"cleared_count\":0,\"boulders\":[],\"enemies\":[],\"gems\":[[3,3]],\"gems_collected\":0,\"lives\":2,\"score\":300,\"turn\":500,\"action_count\":9,\"action_log\":\"\",\"phase\":\"digging\",\"outcome\":\"moved\"}"
legacy_restored = restore(legacy_v2)
expect legacy_restored.level == 2 and legacy_restored.score == 300 and legacy_restored.message == ""
expect legacy_restored.level_start_score == 300 and legacy_restored.level_start_lives == 2
expect legacy_restored.turn == 78
expect Str.contains(records(btn_win), "\"air_remaining\":")
expect Str.contains(records(btn_win), "\"exit_unlocked\":true")
expect Str.contains(records(btn_win), "\"score\":185")

# --- Second pass: hint economy, caps, buttons, forged snapshots ---

# Hint at score 0 becomes debt; the next points earned repay it first
hint1 = update(init(1), 1, "Hint")
expect hint1.score == 0 and hint1.hint_debt == 25 and hint1.hints_used == 1
hint_dig = update(hint1, 1, "Right")
expect hint_dig.score == 0 and hint_dig.hint_debt == 15 and hint_dig.cleared == 1
# Hint with points in hand pays from score; cap is 3 per level
hint_paid = update({ ..init(1), score: 100 }, 1, "hint")
expect hint_paid.score == 75 and hint_paid.hint_debt == 0
hint_cap_state = update(update(update(init(1), 1, "Hint"), 1, "Hint"), 1, "Hint")
expect hint_cap_state.hints_used == 3 and hint_cap_state.hint_debt == 75
hint_refused = update(hint_cap_state, 1, "Hint")
expect hint_refused.outcome == "refused" and Str.contains(hint_refused.message, "NOTICE: hint cap")
expect hint_refused.hint_debt == 75
# Reset does not refill hints or erase debt
hint_reset = update(hint_cap_state, 1, "Reset")
expect hint_reset.hints_used == 3 and hint_reset.hint_debt == 75

# Reset cap: two retries per level, then a NOTICE refusal (no life farming)
reset1 = update(init(1), 1, "Reset")
reset2 = update(reset1, 1, "Reset")
reset3 = update(reset2, 1, "Reset")
expect reset2.resets_used == 2 and reset3.outcome == "refused"
expect Str.contains(reset3.message, "NOTICE: reset cap")

# Deep is not a mid-run escape hatch; n means north, not Next
expect update(deep_seed, 1, "Deep").outcome == "refused"
expect Str.contains(update(deep_seed, 1, "Deep").message, "NOTICE: already in the deep")
expect update(init(1), 1, "n").outcome == "moved"
expect update(btn_win, 1, "Deep").outcome == "refused"
expect update(air_dead, 1, "Deep").level == 2

# State-aware Buttons rows, labels typed verbatim
expect Str.contains(view(btn_win), "Buttons: [Next] [Reset] [Hint] [Help]")
expect Str.contains(view(air_dead), "Buttons: [Next] [Reset] [Deep] [Hint] [Help]")
expect Str.contains(view(deep_seed), "Buttons: [Hint] [Wait] [Reset] [Help]")
expect !Str.contains(view(deep_seed), "[Deep]")
expect Str.contains(view(btn_win), "grade B")

# Empty gem list alone never unlocks the exit
expect !exit_unlocked({ ..deep_seed, gems: [], gems_collected: 0, cleared: 0 })
expect exit_unlocked({ ..deep_seed, gems: [], gems_collected: 3, cleared: 0 })

# Forged/edited snapshots play but are unverified and cannot claim escape
forged = restore("{\"v\":2,\"seed\":42,\"level\":2,\"width\":16,\"height\":12,\"digger\":[1,0],\"facing\":\"E\",\"soil\":[],\"rocks\":[],\"exit\":[15,11],\"required_clears\":10,\"cleared_count\":0,\"boulders\":[],\"enemies\":[],\"gems\":[],\"gems_collected\":0,\"lives\":3,\"score\":99999,\"turn\":0,\"action_count\":0,\"action_log\":\"\",\"phase\":\"escaped\",\"outcome\":\"escaped\",\"message\":\"[Next] free\"}")
expect forged.phase == "digging" and !forged.verified
expect !Str.contains(forged.message, "[")
expect Str.contains(records(forged), "\"leaderboard_eligible\":false")
expect Str.contains(records(btn_win), "\"leaderboard_eligible\":true")
expect restore(snapshot(btn_win)) == btn_win and restore(snapshot(btn_win)).verified
expect !legacy_restored.verified and legacy_restored.hint_debt == 0

# Canonicalised JSON kind aliases
expect update(btn_win, 1, "{\"kind\":\"next_level\"}").level == 2
expect update(init(1), 1, "{\"kind\":\"WAIT\"}").outcome == "waited"

# Depth keeps escalating: tougher foes and a growing descent bonus
expect pump_hits_needed(2) == 3 and pump_hits_needed(9) == 4 and pump_hits_needed(15) == 5
tough_setup = { ..pump_setup, level: 9, enemies: [{ id: 9, kind: "pooka", x: 3, y: 0, hp_pump: 2, stunned: 0 }] }
expect List.len(update(tough_setup, 1, "Pump").enemies) == 1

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
