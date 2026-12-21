import lib.Line
import lib.RocJson
import lib.Screen
import graph.RunGraph
import sim.SimSnapshot

# Burrow: Seeded Multi-Level Dig-Dug Arcade-Puzzle.
#
# Stage 1 (init(0) / init(1)) preserves the classic 4x3 entry shaft with rock at (3,1),
# exit at (3,2), and 3 soil cells for full backward compatibility.
# Entering NextLevel / DeepRun or init(seed) with seed >= 2 opens seeded 16x12 deep
# caverns with falling boulders, Pooka & Fygar enemies, directional pump attacks,
# buried gems, 3 lives, multi-level progression, id.run/v1 metadata, RunGraph
# proposals, and lossless v2 snapshots (accepting legacy v1 snapshots).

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

    boulder_count = clamp(2 + level, 3, 6)
    b_res = place_boulders(r_step3.rng, boulder_count, rocks, exit_pos, [])
    boulders = b_res.boulders

    enemy_count = clamp(1 + level, 2, 5)
    e_res = place_enemies(b_res.rng, enemy_count, 1, rocks, boulders, exit_pos, [])
    enemies = e_res.enemies

    gem_count = clamp(2 + (level % 3), 3, 5)
    g_res = place_gems(e_res.rng, gem_count, rocks, boulders, enemies, exit_pos, [])
    gems = g_res.gems

    soil = build_cavern_soil(rocks, boulders, enemies, exit_pos)
    req = clamp(6 + level * 2, 6, 18)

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

place_boulders : U64, U64, List(Pos), Pos, List(Boulder) -> { rng : U64, boulders : List(Boulder) }
place_boulders = |rng, rem, rocks, exit_pos, acc|
    if rem == 0 {
        { rng: rng, boulders: acc }
    } else {
        p_res = draw_pos(rng, 2, deep_width - 3, 2, 6)
        p = p_res.pos
        conflict = has_pos(rocks, p) or p == exit_pos or List.any(acc, |b| b.x == p.x and b.y == p.y)
        next_acc = if conflict { acc } else { List.append(acc, { x: p.x, y: p.y, state: "resting", fell: 0 }) }
        place_boulders(p_res.rng, rem - 1, rocks, exit_pos, next_acc)
    }

place_enemies : U64, U64, U64, List(Pos), List(Boulder), Pos, List(Enemy) -> { rng : U64, enemies : List(Enemy) }
place_enemies = |rng, rem, next_id, rocks, boulders, exit_pos, acc|
    if rem == 0 {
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
        place_enemies(p_res.rng, rem - 1, next_id + 1, rocks, boulders, exit_pos, next_acc)
    }

place_gems : U64, U64, List(Pos), List(Boulder), List(Enemy), Pos, List(Pos) -> { rng : U64, gems : List(Pos) }
place_gems = |rng, rem, rocks, boulders, enemies, exit_pos, acc|
    if rem == 0 {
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
        place_gems(p_res.rng, rem - 1, rocks, boulders, enemies, exit_pos, next_acc)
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
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        command(model, ev)
    }

command : Model, Str -> Model
command = |model, text| {
    stepped = match RocJson.decode(text) {
        Ok(cmd) => handle_json_cmd(model, cmd)
        Err(_) => handle_text_cmd(model, text)
    }
    if stepped.turn > model.turn and stepped.level >= 2 and stepped.phase == "digging" {
        resolve_cavern_turn(stepped)
    } else {
        stepped
    }
}

handle_json_cmd : Model, RocJson -> Model
handle_json_cmd = |model, cmd| {
    kind = string_field(cmd, "kind")
    direction = string_field(cmd, "direction")
    if kind == "Dig" {
        dig(model, direction)
    } else if kind == "Walk" {
        walk(model, direction)
    } else if kind == "Pump" {
        dir = if is_direction(direction) { direction } else { model.facing }
        pump(model, dir)
    } else if kind == "NextLevel" {
        next_level(model)
    } else if kind == "DeepRun" {
        raw_seed = number_field(cmd, "seed")
        use_seed = if raw_seed >= 2 { raw_seed } else if model.seed >= 2 { model.seed } else { 2 }
        build_deep_level(use_seed, 2, 3, 0, 0, "")
    } else if kind == "Reset" {
        if model.level <= 1 {
            stage1_initial(model.seed)
        } else {
            build_deep_level(if model.seed >= 2 { model.seed } else { 2 }, 2, 3, 0, 0, "")
        }
    } else {
        { ..model, outcome: "refused" }
    }
}

handle_text_cmd : Model, Str -> Model
handle_text_cmd = |model, raw|
    if raw == "w" or raw == "k" or raw == "\u(001b)[A" {
        move_or_dig(model, "N")
    } else if raw == "s" or raw == "j" or raw == "\u(001b)[B" {
        move_or_dig(model, "S")
    } else if raw == "d" or raw == "l" or raw == "\u(001b)[C" {
        move_or_dig(model, "E")
    } else if raw == "a" or raw == "h" or raw == "\u(001b)[D" {
        move_or_dig(model, "W")
    } else if raw == "f" or raw == " " or raw == "p" or raw == "pump" {
        pump(model, model.facing)
    } else if Str.starts_with(raw, "pump ") {
        pump(model, Str.drop_prefix(raw, "pump "))
    } else if Str.starts_with(raw, "dig ") {
        dig(model, Str.drop_prefix(raw, "dig "))
    } else if Str.starts_with(raw, "walk ") {
        walk(model, Str.drop_prefix(raw, "walk "))
    } else if raw == "next" or raw == "n" {
        next_level(model)
    } else if raw == "deep" {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        build_deep_level(use_seed, 2, 3, 0, 0, "")
    } else if raw == "reset" or raw == "r" {
        if model.level <= 1 {
            stage1_initial(model.seed)
        } else {
            build_deep_level(if model.seed >= 2 { model.seed } else { 2 }, 2, 3, 0, 0, "")
        }
    } else {
        { ..model, outcome: "refused" }
    }

move_or_dig : Model, Str -> Model
move_or_dig = |model, dir|
    match target_of(model, model.digger, dir) {
        Outside => { ..model, outcome: "refused" }
        Inside(target) =>
            if has_pos(model.soil, target) {
                dig(model, dir)
            } else {
                walk(model, dir)
            }
    }

next_level : Model -> Model
next_level = |model|
    if model.phase != "escaped" {
        { ..model, outcome: "refused" }
    } else {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        next_lvl = model.level + 1
        build_deep_level(
            use_seed,
            next_lvl,
            model.lives,
            model.score + 200,
            model.action_count + 1,
            push_action(model.action_log, "next"),
        )
    }

dig : Model, Str -> Model
dig = |model, direction|
    if model.phase == "escaped" or model.phase == "lost" {
        { ..model, outcome: "refused" }
    } else if !is_direction(direction) {
        { ..model, outcome: "refused" }
    } else {
        match target_of(model, model.digger, direction) {
            Outside => { ..model, outcome: "refused" }
            Inside(target) =>
                if has_pos(model.rocks, target) or has_boulder(model.boulders, target) {
                    { ..model, facing: direction, outcome: "blocked-rock" }
                } else if target == model.exit {
                    enter_exit(model, target, direction, "D:${direction}")
                } else if has_pos(model.soil, target) {
                    gem_hit = has_pos(model.gems, target)
                    next_gems = if gem_hit { List.keep_if(model.gems, |g| g != target) } else { model.gems }
                    gem_bonus = if gem_hit { 100 } else { 0 }
                    {
                        ..model,
                        digger: target,
                        facing: direction,
                        soil: List.keep_if(model.soil, |cell| cell != target),
                        gems: next_gems,
                        gems_collected: model.gems_collected + (if gem_hit { 1 } else { 0 }),
                        cleared: model.cleared + 1,
                        score: model.score + 10 + gem_bonus,
                        turn: model.turn + 1,
                        action_count: model.action_count + 1,
                        action_log: push_action(model.action_log, "D:${direction}"),
                        outcome: if gem_hit { "gem-cleared" } else { "cleared" },
                    }
                } else {
                    { ..model, outcome: "refused" }
                }
        }
    }

walk : Model, Str -> Model
walk = |model, direction|
    if model.phase == "escaped" or model.phase == "lost" {
        { ..model, outcome: "refused" }
    } else if !is_direction(direction) {
        { ..model, outcome: "refused" }
    } else {
        match target_of(model, model.digger, direction) {
            Outside => { ..model, outcome: "refused" }
            Inside(target) =>
                if has_pos(model.rocks, target) or has_boulder(model.boulders, target) {
                    { ..model, facing: direction, outcome: "blocked-rock" }
                } else if target == model.exit {
                    enter_exit(model, target, direction, "W:${direction}")
                } else if has_pos(model.soil, target) {
                    { ..model, facing: direction, outcome: "blocked-soil" }
                } else {
                    gem_hit = has_pos(model.gems, target)
                    next_gems = if gem_hit { List.keep_if(model.gems, |g| g != target) } else { model.gems }
                    gem_bonus = if gem_hit { 100 } else { 0 }
                    {
                        ..model,
                        digger: target,
                        facing: direction,
                        gems: next_gems,
                        gems_collected: model.gems_collected + (if gem_hit { 1 } else { 0 }),
                        score: model.score + gem_bonus,
                        turn: model.turn + 1,
                        action_count: model.action_count + 1,
                        action_log: push_action(model.action_log, "W:${direction}"),
                        outcome: if gem_hit { "gem" } else { "moved" },
                    }
                }
        }
    }

pump : Model, Str -> Model
pump = |model, direction|
    if model.phase == "escaped" or model.phase == "lost" {
        { ..model, outcome: "refused" }
    } else if !is_direction(direction) {
        { ..model, outcome: "refused" }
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
            }
            Hit(eid) => {
                res = apply_pump_to_enemy(model.enemies, eid)
                {
                    ..model,
                    facing: direction,
                    enemies: res.enemies,
                    score: model.score + res.points,
                    turn: model.turn + 1,
                    action_count: model.action_count + 1,
                    action_log: push_action(model.action_log, "P:${direction}"),
                    outcome: if res.popped { "pumped-pop" } else { "pumped" },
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

apply_pump_to_enemy : List(Enemy), U64 -> { enemies : List(Enemy), popped : Bool, points : U64 }
apply_pump_to_enemy = |enemies, eid|
    List.fold(enemies, { enemies: [], popped: Bool.False, points: 0 }, |acc, e|
        if e.id != eid {
            { ..acc, enemies: List.append(acc.enemies, e) }
        } else {
            next_hp = e.hp_pump + 1
            if next_hp >= 3 {
                pts = if e.kind == "fygar" { 250 } else { 150 }
                { enemies: acc.enemies, popped: Bool.True, points: acc.points + pts }
            } else {
                inflated = { ..e, hp_pump: next_hp, stunned: 2 }
                { ..acc, enemies: List.append(acc.enemies, inflated) }
            }
        })

enter_exit : Model, Pos, Str, Str -> Model
enter_exit = |model, target, direction, log_entry| {
    unlocked = model.cleared >= model.required_clears or (model.level >= 2 and List.len(model.gems) == 0)
    if unlocked {
        {
            ..model,
            digger: target,
            facing: direction,
            score: model.score + (if model.level >= 2 { 250 } else { 0 }),
            turn: model.turn + 1,
            action_count: model.action_count + 1,
            action_log: push_action(model.action_log, log_entry),
            phase: "escaped",
            outcome: "escaped",
        }
    } else {
        { ..model, facing: direction, outcome: "blocked-exit" }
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
    if res.digger_hit {
        damage_digger({ ..model, boulders: res.boulders, enemies: res.enemies, score: res.score }, "crushed")
    } else {
        out = if res.crushed_any { "boulder-crush" } else { model.outcome }
        { ..model, boulders: res.boulders, enemies: res.enemies, score: res.score, outcome: out }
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
                if blocked { acc } else { List.append(acc, p) }
            }
        })
    List.fold(candidates, { pos: cur, dist: manhattan(cur, model.digger) + 100 }, |best, p| {
        d = manhattan(p, model.digger)
        if d < best.dist { { pos: p, dist: d } } else { best }
    }).pos
}

damage_digger : Model, Str -> Model
damage_digger = |model, reason|
    if model.lives <= 1 {
        { ..model, lives: 0, phase: "lost", outcome: reason }
    } else {
        { ..model, lives: model.lives - 1, digger: { x: 1, y: 0 }, facing: "E", outcome: "${reason}-respawn" }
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

view : Model -> Str
view = |model|
    if model.level <= 1 {
        frame = Screen.boxed(Screen.new(36, 9), 0, 0, 36, 9, "burrow")
        grid = List.fold([0, 1, 2], frame, |screen, y|
            Screen.put_text(screen, 2, y + 2, row_text(model, y), plain))
        status = "soil left=${List.len(model.soil).to_str()} cleared=${model.cleared.to_str()}/${model.required_clears.to_str()}"
        detail = "phase=${model.phase} last=${model.outcome}"
        Screen.render_json(
            Screen.put_text(Screen.put_text(grid, 2, 6, status, plain), 2, 7, detail, plain),
        )
    } else {
        frame = Screen.boxed(Screen.new(40, 18), 0, 0, 40, 18, "burrow L${model.level.to_str()}")
        ys = range_u64(0, model.height)
        grid = List.fold(ys, frame, |screen, y|
            Screen.put_text(screen, 2, y + 2, row_text(model, y), plain))
        status = "L${model.level.to_str()} hp=${model.lives.to_str()} pts=${model.score.to_str()} gems=${model.gems_collected.to_str()} clr=${model.cleared.to_str()}/${model.required_clears.to_str()}"
        detail = "ph=${model.phase} foe=${List.len(model.enemies).to_str()} last=${model.outcome}"
        Screen.render_json(
            Screen.put_text(Screen.put_text(grid, 2, 15, status, plain), 2, 16, detail, plain),
        )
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
                    "X"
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
            score: if model.level <= 1 { model.cleared } else { model.score },
            metric: if model.level <= 1 { "cleared" } else { "score" },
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
records = |model| {
    display_score = if model.level <= 1 { model.cleared } else { model.score }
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
        "\"app_result\":{\"app_id\":\"burrow\",\"result_kind\":\"completion\",\"players\":[\"digger\"],\"score\":${display_score.to_str()},\"outcome\":${encode_str(model.phase)},\"leaderboard_eligible\":true,\"summary\":${encode_str(result_summary(model))}}}",
    ], ",")
}

wants : Model -> Str
wants = |_model| "{}"

# --- Snapshot / Restore (v2 lossless + legacy v1 accepted) -----------------

snapshot : Model -> Str
snapshot = |model| {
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
        "\"outcome\":${encode_str(model.outcome)}}",
    ], ",")
}

parse_pos_list : RocJson, Str, U64, U64 -> List(Pos)
parse_pos_list = |doc, key, w, h|
    List.keep_if(List.map(array_field(doc, key), pos_item), |p| p.x < w and p.y < h)

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) =>
                match RocJson.as_array(field(doc, "digger")) {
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
    raw_phase = string_field(doc, "phase")
    phase = if raw_phase == "escaped" { "escaped" } else { "digging" }
    {
        ..initial,
        digger: { x: clamp(digger.x, 0, stage1_width - 1), y: clamp(digger.y, 0, stage1_height - 1) },
        soil: parse_pos_list(doc, "soil", stage1_width, stage1_height),
        cleared: clamp(number_field(doc, "cleared_count"), 0, 12),
        phase: phase,
        outcome: string_field(doc, "outcome"),
    }
}

restore_v2 : RocJson -> Model
restore_v2 = |doc| {
    level = clamp(number_field(doc, "level"), 1, 999)
    w = clamp(number_field(doc, "width"), 4, deep_width)
    h = clamp(number_field(doc, "height"), 3, deep_height)
    digger = pos_of(doc, "digger")
    exit_p = pos_of_default(doc, "exit", { x: w - 1, y: h - 1 })
    raw_facing = string_field(doc, "facing")
    facing = if is_direction(raw_facing) { raw_facing } else { "E" }
    raw_phase = string_field(doc, "phase")
    phase = if raw_phase == "escaped" or raw_phase == "lost" { raw_phase } else { "digging" }
    {
        seed: number_field(doc, "seed"),
        level: level,
        width: w,
        height: h,
        digger: { x: clamp(digger.x, 0, w - 1), y: clamp(digger.y, 0, h - 1) },
        facing: facing,
        soil: parse_pos_list(doc, "soil", w, h),
        rocks: parse_pos_list(doc, "rocks", w, h),
        exit: { x: clamp(exit_p.x, 0, w - 1), y: clamp(exit_p.y, 0, h - 1) },
        required_clears: clamp(number_field(doc, "required_clears"), 1, w * h),
        cleared: clamp(number_field(doc, "cleared_count"), 0, w * h),
        boulders: List.keep_if(List.map(array_field(doc, "boulders"), boulder_item), |b| b.x < w and b.y < h),
        enemies: List.keep_if(List.map(array_field(doc, "enemies"), enemy_item), |e| e.x < w and e.y < h),
        gems: parse_pos_list(doc, "gems", w, h),
        gems_collected: number_field(doc, "gems_collected"),
        lives: clamp(number_field(doc, "lives"), 0, 9),
        score: number_field(doc, "score"),
        turn: number_field(doc, "turn"),
        action_count: number_field(doc, "action_count"),
        action_log: string_field(doc, "action_log"),
        phase: phase,
        outcome: string_field(doc, "outcome"),
    }
}

# --- JSON Helpers ----------------------------------------------------------

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

boulder_item : RocJson -> Boulder
boulder_item = |item| {
    raw_s = string_field(item, "state")
    st = if raw_s == "wobble" or raw_s == "falling" { raw_s } else { "resting" }
    { x: number_field(item, "x"), y: number_field(item, "y"), state: st, fell: number_field(item, "fell") }
}

enemy_item : RocJson -> Enemy
enemy_item = |item| {
    raw_k = string_field(item, "kind")
    k = if raw_k == "fygar" { "fygar" } else { "pooka" }
    {
        id: number_field(item, "id"),
        kind: k,
        x: number_field(item, "x"),
        y: number_field(item, "y"),
        hp_pump: clamp(number_field(item, "hp_pump"), 0, 3),
        stunned: clamp(number_field(item, "stunned"), 0, 5),
    }
}

pos_of : RocJson, Str -> Pos
pos_of = |doc, key| pos_of_default(doc, key, { x: 0, y: 1 })

pos_of_default : RocJson, Str, Pos -> Pos
pos_of_default = |doc, key, fallback|
    match RocJson.as_array(field(doc, key)) {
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

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

array_field = |value, key|
    match RocJson.as_array(field(value, key)) {
        Ok(items) => items
        Err(_) => []
    }

number_field = |value, key| number(field(value, key))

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
