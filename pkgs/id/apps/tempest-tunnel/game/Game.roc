import lib.Line
import live.Seed
import sim.SimSnapshot
import graph.RunGraph

## Pure fixed-timestep geometric tunnel-web rim shooter (Refs #26025).
##
## Web shapes cycle across 5 waves:
##   0 = CIRCLE (12 lanes, closed rim)
##   1 = SQUARE (12 lanes, closed rim)
##   2 = V-WING (9 lanes, open rim)
## Enemies:
##   0 = Flipper (100 pts, climbs to rim and flips into adjacent lanes)
##   1 = Tanker  (150 pts, splits into 2 flippers when hit below the rim)
##   2 = Spiker  (200 pts, grows lane spikes and fires upward bolts)

Enemy : {
    id : U64,
    kind : U64,
    lane : U64,
    depth : U64,
    dir : I64,
}

Bolt : {
    lane : U64,
    depth : U64,
}

Model : {
    seed : U64,
    difficulty : U64,
    rng : Seed.State,
    tick : U64,
    web : U64,
    lane : U64,
    lives : U64,
    zapper : U64,
    invuln : U64,
    score : U64,
    kills : U64,
    remaining : U64,
    spawn_cd : U64,
    next_eid : U64,
    enemies : List(Enemy),
    bolts : List(Bolt),
    ebolts : List(Bolt),
    spikes : List(U64),
    phase : Str,
    paused : Bool,
    milestone : Bool,
    notice : Str,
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

## The campaign is five webs; winning offers a continue into endless
## webs (shapes keep cycling, spawn tables keep growing), bounded only
## by this sanity cap for snapshot validation.
max_waves : U64
max_waves = 5

max_endless_web : U64
max_endless_web = 999

max_depth : U64
max_depth = 8

max_bolts : U64
max_bolts = 8

max_enemies : U64
max_enemies = 20

max_ebolts : U64
max_ebolts = 12

max_rng_draws : U64
max_rng_draws = 1000000000000

shape_for_web : U64 -> U64
shape_for_web = |web|
    if web <= 1 { 0 }
    else { (web - 1) % 3 }

shape_name : U64 -> Str
shape_name = |shape|
    if shape == 0 { "CIRCLE" }
    else if shape == 1 { "SQUARE" }
    else { "V-WING" }

lanes_for_shape : U64 -> U64
lanes_for_shape = |shape|
    if shape == 2 { 9 } else { 12 }

is_closed_shape : U64 -> Bool
is_closed_shape = |shape| shape != 2

lives_for_diff : U64 -> U64
lives_for_diff = |diff|
    if diff == 1 { 4 }
    else if diff == 3 { 2 }
    else { 3 }

wave_spawn_count : U64, U64 -> U64
wave_spawn_count = |web, diff| {
    base = 4 + web * 2
    if diff == 1 { base - 1 }
    else if diff == 3 { base + 2 }
    else { base }
}

indices : U64 -> List(U64)
indices = |n|
    if n == 0 { [] }
    else { List.map_with_index(List.repeat(0, n), |_, i| i) }

bytes_to_str : List(U8) -> Str
bytes_to_str = |bs| match Str.from_utf8(bs) {
    Ok(s) => s
    Err(_) => ""
}

draw_range : Seed.State, U64 -> { seed : Seed.State, value : U64 }
draw_range = |st, bound|
    if bound == 0 {
        { seed: st, value: 0 }
    } else {
        safe_st = if st.draws >= max_rng_draws { { ..st, draws: max_rng_draws - 1 } } else { st }
        d = Seed.next_u64(safe_st)
        { seed: d.seed, value: d.value % bound }
    }

move_lane : U64, I64, U64 -> U64
move_lane = |lane, delta, shape| {
    n = lanes_for_shape(shape)
    if is_closed_shape(shape) {
        ni = (lane.to_i64_wrap() + delta + n.to_i64_wrap()) % n.to_i64_wrap()
        ni.to_u64_wrap()
    } else {
        ni = lane.to_i64_wrap() + delta
        if ni < 0 { 0 }
        else if ni >= n.to_i64_wrap() { n - 1 }
        else { ni.to_u64_wrap() }
    }
}

spawn_kind_for_web : U64, U64 -> U64
spawn_kind_for_web = |shape, roll|
    if shape == 0 {
        # CIRCLE favors flippers with occasional tankers
        if roll < 7 { 0 } else { 1 }
    } else if shape == 1 {
        # SQUARE mixes flippers, tankers, and spikers
        if roll < 5 { 0 } else if roll < 8 { 1 } else { 2 }
    } else {
        # V-WING features spikers and fast flippers
        if roll < 4 { 0 } else if roll < 6 { 1 } else { 2 }
    }

spawn_one_enemy : U64, U64, U64, Seed.State -> { seed : Seed.State, enemy : Enemy }
spawn_one_enemy = |web, eid, depth_init, rng0| {
    shape = shape_for_web(web)
    nlanes = lanes_for_shape(shape)
    r_lane = draw_range(rng0, nlanes)
    r_kind = draw_range(r_lane.seed, 10)
    r_dir = draw_range(r_kind.seed, 2)
    kind = spawn_kind_for_web(shape, r_kind.value)
    dir : I64
    dir = if r_dir.value == 0 { -1 } else { 1 }
    {
        seed: r_dir.seed,
        enemy: { id: eid, kind, lane: r_lane.value, depth: depth_init, dir },
    }
}

spawn_initial_wave : U64, U64, U64, Seed.State -> { seed : Seed.State, enemies : List(Enemy), next_eid : U64, remaining : U64 }
spawn_initial_wave = |web, diff, eid0, rng0| {
    total = wave_spawn_count(web, diff)
    opening = if total < 3 { total } else { 3 }
    seeded = List.fold(indices(opening), { seed: rng0, enemies: [], next_eid: eid0 }, |acc, idx| {
        d0 = if idx == 0 { 1 } else { idx % 3 }
        sp = spawn_one_enemy(web, acc.next_eid, d0, acc.seed)
        { seed: sp.seed, enemies: List.append(acc.enemies, sp.enemy), next_eid: acc.next_eid + 1 }
    })
    {
        seed: seeded.seed,
        enemies: seeded.enemies,
        next_eid: seeded.next_eid,
        remaining: total - opening,
    }
}

build_model : U64, U64 -> Model
build_model = |seed, diff| {
    d = if diff < 1 or diff > 3 { 2 } else { diff }
    rng0 = Seed.split(Seed.from_u64(seed), 26025)
    web : U64
    web = 1
    shape = shape_for_web(web)
    sp = spawn_initial_wave(web, d, 1, rng0)
    {
        seed,
        difficulty: d,
        rng: sp.seed,
        tick: 0,
        web,
        lane: 0,
        lives: lives_for_diff(d),
        zapper: 1,
        invuln: 0,
        score: 0,
        kills: 0,
        remaining: sp.remaining,
        spawn_cd: 2,
        next_eid: sp.next_eid,
        enemies: sp.enemies,
        bolts: [],
        ebolts: [],
        spikes: List.repeat(0, lanes_for_shape(shape)),
        phase: "in_progress",
        paused: Bool.False,
        milestone: Bool.False,
        notice: "Web 1 (${shape_name(shape)}): clear all tunnel climbers!",
    }
}

init : U64 -> Model
init = |seed| build_model(seed, 2)

persistence_hint : Model -> Str
persistence_hint = |m|
    if m.web >= 2 { "pinned_permanent" } else { "auto_saved" }

enemy_points : U64 -> U64
enemy_points = |kind|
    if kind == 1 { 150 }
    else if kind == 2 { 200 }
    else { 100 }

enemy_glyph : U64 -> Str
enemy_glyph = |kind|
    if kind == 1 { "T" }
    else if kind == 2 { "S" }
    else { "F" }

wants : Model -> Str
wants = |_m| "{}"

fire_bolt : Model -> Model
fire_bolt = |m|
    if m.phase != "in_progress" or List.len(m.bolts) >= max_bolts {
        m
    } else {
        # Check immediate point-blank hit at the rim or depth max_depth - 1
        bolt = { lane: m.lane, depth: max_depth }
        { ..m, bolts: List.append(m.bolts, bolt), notice: "Fired down lane ${m.lane.to_str()}." }
    }

trigger_zapper : Model -> Model
trigger_zapper = |m|
    if m.phase != "in_progress" or m.zapper == 0 {
        m
    } else {
        hit_count = List.len(m.enemies)
        pts = List.fold(m.enemies, 0, |acc, e| acc + enemy_points(e.kind))
        cleared = {
            ..m,
            zapper: m.zapper - 1,
            enemies: [],
            ebolts: [],
            score: m.score + pts,
            kills: m.kills + hit_count,
            notice: "SUPERZAPPER! Vaporized ${hit_count.to_str()} climber(s) (+${pts.to_str()})!",
        }
        check_wave_clear(cleared)
    }

hit_enemy_split : Enemy, U64, U64 -> { enemies : List(Enemy), next_eid : U64 }
hit_enemy_split = |e, shape, next_eid|
    if e.kind == 1 and e.depth < max_depth {
        f1 = { id: next_eid, kind: 0, lane: move_lane(e.lane, -1, shape), depth: e.depth, dir: -1 }
        f2 = { id: next_eid + 1, kind: 0, lane: move_lane(e.lane, 1, shape), depth: e.depth, dir: 1 }
        { enemies: [f1, f2], next_eid: next_eid + 2 }
    } else {
        { enemies: [], next_eid }
    }

set_spike : List(U64), U64, U64 -> List(U64)
set_spike = |spikes, lane, val| match List.set(spikes, lane, val) {
    Ok(updated) => updated
    Err(_) => spikes
}

step_bolts : Model -> Model
step_bolts = |m| {
    shape = shape_for_web(m.web)
    moved = List.fold(m.bolts, [], |acc, b|
        if b.depth == 0 { acc }
        else { List.append(acc, { ..b, depth: b.depth - 1 }) }
    )
    resolved = List.fold(moved, { kept_bolts: [], enemies: m.enemies, spikes: m.spikes, score: m.score, kills: m.kills, next_eid: m.next_eid, notice: m.notice }, |acc, b| {
        # First check collision against enemies in the same lane within 1 depth step
        found = List.fold(acc.enemies, { hit: Bool.False, hit_e: { id: 0, kind: 0, lane: 0, depth: 0, dir: 1 }, rest: [] }, |st, e|
            if !st.hit and e.lane == b.lane and (e.depth == b.depth or e.depth == b.depth + 1) {
                { hit: Bool.True, hit_e: e, rest: st.rest }
            } else {
                { ..st, rest: List.append(st.rest, e) }
            }
        )
        if found.hit {
            split = hit_enemy_split(found.hit_e, shape, acc.next_eid)
            capped_es = List.take_first(List.concat(found.rest, split.enemies), max_enemies)
            {
                ..acc,
                enemies: capped_es,
                score: acc.score + enemy_points(found.hit_e.kind),
                kills: acc.kills + 1,
                next_eid: split.next_eid,
                notice: "${if found.hit_e.kind == 1 { "Tanker" } else if found.hit_e.kind == 2 { "Spiker" } else { "Flipper" }} down! +${enemy_points(found.hit_e.kind).to_str()}${if List.is_empty(split.enemies) { "" } else { " It split in two!" }}",
            }
        } else {
            # Also trim spikes if bolt hits tip
            sp_h = List.get(acc.spikes, b.lane) ?? 0
            if sp_h > 0 and b.depth < sp_h {
                new_sp = set_spike(acc.spikes, b.lane, sp_h - 1)
                { ..acc, spikes: new_sp, score: acc.score + 10 }
            } else if b.depth > 0 {
                { ..acc, kept_bolts: List.append(acc.kept_bolts, b) }
            } else {
                acc
            }
        }
    })
    {
        ..m,
        bolts: resolved.kept_bolts,
        enemies: resolved.enemies,
        spikes: resolved.spikes,
        score: resolved.score,
        kills: resolved.kills,
        next_eid: resolved.next_eid,
        notice: resolved.notice,
    }
}

step_enemies : Model -> Model
step_enemies = |m| {
    shape = shape_for_web(m.web)
    st = List.fold(m.enemies, { es: [], ebolts: m.ebolts, spikes: m.spikes, rng: m.rng }, |acc, e| {
        if e.kind == 0 {
            # Flipper climbs toward rim and flips lane on rim or every 2 ticks
            if e.depth < max_depth {
                flip_now = (m.tick + e.id) % 2 == 1 and e.depth >= 2
                n_lane = if flip_now { move_lane(e.lane, e.dir, shape) } else { e.lane }
                { ..acc, es: List.append(acc.es, { ..e, lane: n_lane, depth: e.depth + 1 }) }
            } else {
                # Stalk along rim; reverse direction at open-web boundaries so flippers never clamp forever
                max_lane = lanes_for_shape(shape) - 1
                if e.lane == m.lane {
                    { ..acc, es: List.append(acc.es, e) }
                } else {
                    cur_dir : I64
                    cur_dir =
                        if !is_closed_shape(shape) and e.lane == 0 and e.dir < 0 { 1 }
                        else if !is_closed_shape(shape) and e.lane == max_lane and e.dir > 0 { -1 }
                        else { e.dir }
                    next_lane = move_lane(e.lane, cur_dir, shape)
                    next_dir : I64
                    next_dir =
                        if !is_closed_shape(shape) and next_lane == 0 and cur_dir < 0 { 1 }
                        else if !is_closed_shape(shape) and next_lane == max_lane and cur_dir > 0 { -1 }
                        else { cur_dir }
                    { ..acc, es: List.append(acc.es, { ..e, lane: next_lane, dir: next_dir }) }
                }
            }
        } else if e.kind == 1 {
            # Tanker advances steadily every other tick
            nd = if m.tick % 2 == 0 and e.depth < max_depth { e.depth + 1 } else { e.depth }
            { ..acc, es: List.append(acc.es, { ..e, depth: nd }) }
        } else {
            # Spiker grows lane spike and occasionally shoots upward
            cur_sp = List.get(acc.spikes, e.lane) ?? 0
            next_sp = if cur_sp < 6 and e.depth >= cur_sp and m.tick % 2 == 0 {
                set_spike(acc.spikes, e.lane, cur_sp + 1)
            } else {
                acc.spikes
            }
            nd = if e.depth < 6 { e.depth + 1 } else { e.depth }
            fire_r = draw_range(acc.rng, 4)
            next_eb = if fire_r.value == 0 and List.len(acc.ebolts) < max_ebolts {
                List.append(acc.ebolts, { lane: e.lane, depth: nd })
            } else {
                acc.ebolts
            }
            { ..acc, es: List.append(acc.es, { ..e, depth: nd }), ebolts: next_eb, spikes: next_sp, rng: fire_r.seed }
        }
    })
    { ..m, enemies: st.es, ebolts: st.ebolts, spikes: st.spikes, rng: st.rng }
}

step_ebolts : Model -> Model
step_ebolts = |m| {
    moved = List.fold(m.ebolts, [], |acc, eb|
        if eb.depth >= max_depth { acc }
        else { List.append(acc, { ..eb, depth: eb.depth + 1 }) }
    )
    { ..m, ebolts: moved }
}

step_spawns : Model -> Model
step_spawns = |m|
    if m.remaining == 0 or List.len(m.enemies) >= max_enemies {
        m
    } else if m.spawn_cd > 0 {
        { ..m, spawn_cd: m.spawn_cd - 1 }
    } else {
        sp = spawn_one_enemy(m.web, m.next_eid, 0, m.rng)
        {
            ..m,
            rng: sp.seed,
            enemies: List.append(m.enemies, sp.enemy),
            next_eid: m.next_eid + 1,
            remaining: m.remaining - 1,
            spawn_cd: if m.web >= 4 { 1 } else { 2 },
        }
    }

step_rim_collisions : Model -> Model
step_rim_collisions = |m| {
    enemy_hit = List.any(m.enemies, |e| e.lane == m.lane and e.depth >= max_depth)
    bolt_hit = List.any(m.ebolts, |eb| eb.lane == m.lane and eb.depth >= max_depth)
    if m.invuln > 0 {
        { ..m, invuln: m.invuln - 1 }
    } else if enemy_hit or bolt_hit {
        rem_lives = if m.lives > 0 { m.lives - 1 } else { 0 }
        kept_es = List.keep_if(m.enemies, |e| !(e.lane == m.lane and e.depth >= max_depth))
        kept_eb = List.keep_if(m.ebolts, |eb| !(eb.lane == m.lane and eb.depth >= max_depth))
        if rem_lives == 0 {
            {
                ..m,
                lives: 0,
                enemies: kept_es,
                ebolts: kept_eb,
                phase: "lost",
                milestone: Bool.True,
                notice: "Claw breached on Web ${m.web.to_str()}! Game over.",
            }
        } else {
            {
                ..m,
                lives: rem_lives,
                invuln: 3,
                enemies: kept_es,
                ebolts: kept_eb,
                notice: "Claw hit! ${rem_lives.to_str()} life/lives left (shielded).",
            }
        }
    } else {
        m
    }
}

## Deal the next web (campaign or endless), recharging the zapper.
warp_to : Model, U64, U64 -> Model
warp_to = |m, next_web, bonus| {
    next_shape = shape_for_web(next_web)
    sp = spawn_initial_wave(next_web, m.difficulty, m.next_eid, m.rng)
    # Every fifth web cleared banks an extra life (max nine): the
    # milestone a quarter player chases.
    bonus_life = if next_web % 5 == 1 and next_web > 1 and m.lives < 9 { 1 } else { 0 }
    {
        ..m,
        web: next_web,
        lane: 0,
        lives: m.lives + bonus_life,
        zapper: 1,
        invuln: 2,
        score: m.score + bonus,
        rng: sp.seed,
        enemies: sp.enemies,
        next_eid: sp.next_eid,
        remaining: sp.remaining,
        spawn_cd: if next_web > max_waves { 1 } else { 2 },
        bolts: [],
        ebolts: [],
        spikes: List.repeat(0, lanes_for_shape(next_shape)),
        phase: "in_progress",
        milestone: Bool.True,
        notice: "Warped to Web ${next_web.to_str()} (${shape_name(next_shape)})! +${bonus.to_str()} bonus, zapper recharged.${if bonus_life == 1 { " Extra life!" } else { "" }}",
    }
}

check_wave_clear : Model -> Model
check_wave_clear = |m|
    if m.phase != "in_progress" or !List.is_empty(m.enemies) or m.remaining > 0 {
        m
    } else if m.web == max_waves {
        bonus : U64
        bonus = 1000
        {
            ..m,
            score: m.score + bonus,
            phase: "won",
            milestone: Bool.True,
            notice: "ALL 5 WEBS CLEARED! Warp bonus +${bonus.to_str()}! C continues into endless webs.",
        }
    } else {
        warp_to(m, m.web + 1, 250 * m.web)
    }

## Winning is not the end of the quarter: continue deals web 6 and the
## tunnel keeps escalating from there.
continue_run : Model -> Model
continue_run = |m| warp_to(m, max_waves + 1, 0)

max_tick : U64
max_tick = 1000000

step_tick : Model -> Model
step_tick = |m|
    if m.phase != "in_progress" or m.paused {
        m
    } else {
        next_tick = if m.tick < max_tick { m.tick + 1 } else { max_tick }
        s0 = { ..m, tick: next_tick, milestone: Bool.False }
        s1 = step_bolts(s0)
        s2 = step_ebolts(s1)
        s3 = step_enemies(s2)
        s4 = step_spawns(s3)
        s5 = step_rim_collisions(s4)
        check_wave_clear(s5)
    }

advance_ticks : Model, U64 -> Model
advance_ticks = |m, n|
    List.fold(indices(n), m, |acc, _| if acc.phase != "in_progress" or acc.paused { acc } else { step_tick(acc) })

parse_step_n : Str -> U64
parse_step_n = |s| match U64.from_str(s) {
    Ok(n) if n >= 1 and n <= 500 => n
    _ => 0
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = Str.trim(raw)
    if cmd == "reset" {
        build_model(m.seed, m.difficulty)
    } else if m.phase == "in_progress" and (cmd == "p" or cmd == "P" or cmd == "pause") {
        next_paused = !m.paused
        next_notice = if next_paused { "Paused. Press p/pause to resume." } else { "Resumed." }
        { ..m, paused: next_paused, notice: next_notice }
    } else if cmd == "v" or cmd == "diff" {
        if m.tick == 0 and m.phase == "in_progress" and !m.paused {
            nd = if m.difficulty == 2 { 3 } else if m.difficulty == 3 { 1 } else { 2 }
            build_model(m.seed, nd)
        } else {
            m
        }
    } else if m.phase == "won" and (cmd == "c" or cmd == "continue") {
        continue_run(m)
    } else if m.phase != "in_progress" or m.paused {
        m
    } else if cmd == "a" or cmd == "A" or cmd == "left" or cmd == "j" {
        shape = shape_for_web(m.web)
        nl = move_lane(m.lane, -1, shape)
        { ..m, lane: nl, notice: "Lane ${nl.to_str()}/${lanes_for_shape(shape).to_str()}" }
    } else if cmd == "d" or cmd == "D" or cmd == "right" or cmd == "l" {
        shape = shape_for_web(m.web)
        nl = move_lane(m.lane, 1, shape)
        { ..m, lane: nl, notice: "Lane ${nl.to_str()}/${lanes_for_shape(shape).to_str()}" }
    } else if cmd == "x" or cmd == "X" or cmd == "f" or cmd == "fire" {
        fire_bolt(m)
    } else if cmd == "z" or cmd == "Z" or cmd == "zap" or cmd == "zapper" {
        trigger_zapper(m)
    } else if cmd == "tick" or cmd == "wait" or cmd == "." {
        step_tick(m)
    } else if Str.starts_with(cmd, "step ") {
        bs = Str.to_utf8(cmd)
        arg = bytes_to_str(List.drop_first(bs, 5))
        n = parse_step_n(Str.trim(arg))
        if n > 0 { advance_ticks(m, n) } else { m }
    } else {
        m
    }
}

cell_glyph : Model, U64, U64 -> Str
cell_glyph = |m, lane, depth| {
    if depth == max_depth {
        if m.lane == lane { "C" }
        else if List.any(m.enemies, |e| e.lane == lane and e.depth >= max_depth) { "!" }
        else { "=" }
    } else {
        match List.find_first(m.enemies, |e| e.lane == lane and e.depth == depth) {
            Ok(e) => enemy_glyph(e.kind)
            Err(_) =>
                if List.any(m.bolts, |b| b.lane == lane and b.depth == depth) { "|" }
                else if List.any(m.ebolts, |eb| eb.lane == lane and eb.depth == depth) { "*" }
                else if depth < (List.get(m.spikes, lane) ?? 0) { ":" }
                else { "." }
        }
    }
}

view : Model -> Str
view = |m| {
    shape = shape_for_web(m.web)
    nlanes = lanes_for_shape(shape)
    zap_s = if m.zapper > 0 { "READY" } else { "EMPTY" }
    web_label = if m.web > max_waves { "W${m.web.to_str()} ENDLESS" } else { "W${m.web.to_str()}/${max_waves.to_str()}" }
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    hdr = "TEMPEST TUNNEL  ${web_label} (${shape_name(shape)})${paused_tag}  SCORE ${m.score.to_str()}  LIVES ${m.lives.to_str()}  ZAP ${zap_s}"
    lane_hdr = "   ${Str.join_with(List.map(indices(nlanes), |l| (l % 10).to_str()), " ")}"
    rows = List.map(indices(max_depth + 1), |d| {
        cells = Str.join_with(List.map(indices(nlanes), |l| cell_glyph(m, l, d)), " ")
        label = if d == max_depth { "R" } else { d.to_str() }
        "${label}: ${cells}"
    })
    hint = if m.paused {
        "PAUSED  p/pause resume  reset restart"
    } else {
        "a/d (j/l) lane  x/f fire  z zap  p/pause  tick/step n  v diff  c continue (after win)  reset"
    }
    Str.join_with(List.concat([hdr, lane_hdr], List.concat(rows, [m.notice, hint])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

state_hash : Model -> Str
state_hash = |m| SimSnapshot.hex_u64(SimSnapshot.fnv1a64(Str.to_utf8(snapshot(m))))

graph_proposal : Model, Str -> Str
graph_proposal = |m, cohort| {
    run_id = "tt-${m.seed.to_str()}-${m.difficulty.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "tempest-tunnel",
        build_sha256: "tempest-v1",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{}"
    }
    if m.phase != "in_progress" {
        match RunGraph.plan_leaderboard_entry({
            app_id: "tempest-tunnel",
            run_id,
            player_id: "p1",
            cohort,
            score: m.score,
            metric: "score",
            provenance: "verified",
            next_tick_assisted: Bool.False,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| {
    shape = shape_for_web(m.web)
    cohort = "diff-${m.difficulty.to_str()}"
    hint = persistence_hint(m)
    ms_s = if m.milestone { "true" } else { "false" }
    hash = state_hash(m)
    summary = "Tempest Tunnel ${m.phase}, Web ${m.web.to_str()}/${max_waves.to_str()} (${shape_name(shape)}), score ${m.score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"tempest-tunnel\"",
        "\"result_kind\":\"score\"",
        "\"metric\":\"score\"",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"provenance\":\"verified\"",
        "\"leaderboard_eligible\":true",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${Line.json_quote(m.phase)}",
        "\"summary\":${Line.json_quote(summary)}}",
    ], ",")
    gp = graph_proposal(m, cohort)
    Str.join_with([
        "{\"run_schema\":\"id.run/v1\"",
        "\"app_id\":\"tempest-tunnel\"",
        "\"seed\":${m.seed.to_str()}",
        "\"tick\":${m.tick.to_str()}",
        "\"difficulty\":${m.difficulty.to_str()}",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"web\":${m.web.to_str()}",
        "\"waves\":${max_waves.to_str()}",
        "\"shape\":${Line.json_quote(shape_name(shape))}",
        "\"lanes\":${lanes_for_shape(shape).to_str()}",
        "\"lane\":${m.lane.to_str()}",
        "\"lives\":${m.lives.to_str()}",
        "\"zapper\":${m.zapper.to_str()}",
        "\"enemies\":${List.len(m.enemies).to_str()}",
        "\"remaining\":${m.remaining.to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"phase\":${Line.json_quote(m.phase)}",
        "\"paused\":${if m.paused { "true" } else { "false" }}",
        "\"persistence_hint\":${Line.json_quote(hint)}",
        "\"autosave_milestone\":${ms_s}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

# --- compact FNV-1a checksum-verified snapshot (TT1|...|<fnv16>) ---

phase_code : Str, Bool -> U64
phase_code = |p, paused|
    if p == "won" { 1 }
    else if p == "lost" { 2 }
    else if paused { 3 }
    else { 0 }

encode_enemies : List(Enemy) -> Str
encode_enemies = |es|
    if List.is_empty(es) { "-" }
    else {
        Str.join_with(List.map(es, |e| {
            de : U64
            de = if e.dir < 0 { 0 } else { 1 }
            "${e.id.to_str()},${e.kind.to_str()},${e.lane.to_str()},${e.depth.to_str()},${de.to_str()}"
        }), ";")
    }

encode_bolts : List(Bolt) -> Str
encode_bolts = |bs|
    if List.is_empty(bs) { "-" }
    else { Str.join_with(List.map(bs, |b| "${b.lane.to_str()},${b.depth.to_str()}"), ";") }

encode_u64_list : List(U64) -> Str
encode_u64_list = |xs| Str.join_with(List.map(xs, U64.to_str), ",")

sign_tt1 : Str -> Str
sign_tt1 = |body| {
    bs = Str.to_utf8(body)
    chk = SimSnapshot.hex_u64(SimSnapshot.fnv1a64(bs))
    "${bytes_to_str(bs)}|${chk}"
}

snapshot : Model -> Str
snapshot = |m| {
    ms_c : U64
    ms_c = if m.milestone { 1 } else { 0 }
    meta = encode_u64_list([
        m.seed,
        m.difficulty,
        m.rng.current,
        m.rng.draws,
        m.tick,
        m.web,
        m.lane,
        m.lives,
        m.zapper,
        m.invuln,
        m.score,
        m.kills,
        m.remaining,
        m.spawn_cd,
        m.next_eid,
        phase_code(m.phase, m.paused),
        ms_c,
    ])
    body = "TT1|${meta}|${encode_enemies(m.enemies)}|${encode_bolts(m.bolts)}|${encode_bolts(m.ebolts)}|${encode_u64_list(m.spikes)}|${m.notice}"
    sign_tt1(body)
}

split_byte : List(U8), U8 -> List(List(U8))
split_byte = |bytes, sep| {
    st = List.fold(bytes, { cur: [], out: [] }, |acc, b|
        if b == sep { { cur: [], out: List.append(acc.out, acc.cur) } }
        else { { ..acc, cur: List.append(acc.cur, b) } }
    )
    List.append(st.out, st.cur)
}

is_lower_hex : List(U8) -> Bool
is_lower_hex = |bs| List.all(bs, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

parse_u64_bytes : List(U8) -> Try(U64, [Bad])
parse_u64_bytes = |bs| {
    n = List.len(bs)
    if n == 0 or n > 20 { Err(Bad) }
    else if n > 1 and (List.get(bs, 0) ?? 0) == 48 { Err(Bad) }
    else {
        List.fold_until(bs, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) =>
                if b < 48 or b > 57 { Break(Err(Bad)) }
                else {
                    d = U8.to_u64(b - 48)
                    if v > (18446744073709551615 - d) / 10 { Break(Err(Bad)) }
                    else { Continue(Ok(v * 10 + d)) }
                }
        })
    }
}

parse_u64_csv : List(U8), U64 -> Try(List(U64), [Bad])
parse_u64_csv = |bs, max_items| {
    parts = split_byte(bs, 44)
    if List.len(parts) > max_items { Err(Bad) }
    else {
        List.fold_until(parts, Ok([]), |acc, p| match acc {
            Err(e) => Break(Err(e))
            Ok(out) => match parse_u64_bytes(p) {
                Ok(v) => Continue(Ok(List.append(out, v)))
                Err(_) => Break(Err(Bad))
            }
        })
    }
}

parse_enemies : List(U8), U64 -> Try(List(Enemy), [Bad])
parse_enemies = |bs, nlanes|
    if bs == [45] { Ok([]) }
    else {
        items = split_byte(bs, 59)
        if List.len(items) > max_enemies { Err(Bad) }
        else {
            List.fold_until(items, Ok([]), |acc, it| match acc {
                Err(e) => Break(Err(e))
                Ok(out) => match parse_u64_csv(it, 5) {
                    Ok([id, kind, lane, depth, de]) if kind <= 2 and lane < nlanes and depth <= max_depth and de <= 1 => {
                        dir : I64
                        dir = if de == 0 { -1 } else { 1 }
                        Continue(Ok(List.append(out, { id, kind, lane, depth, dir })))
                    }
                    _ => Break(Err(Bad))
                }
            })
        }
    }

parse_bolts : List(U8), U64, U64 -> Try(List(Bolt), [Bad])
parse_bolts = |bs, nlanes, cap|
    if bs == [45] { Ok([]) }
    else {
        items = split_byte(bs, 59)
        if List.len(items) > cap { Err(Bad) }
        else {
            List.fold_until(items, Ok([]), |acc, it| match acc {
                Err(e) => Break(Err(e))
                Ok(out) => match parse_u64_csv(it, 2) {
                    Ok([lane, depth]) if lane < nlanes and depth <= max_depth =>
                        Continue(Ok(List.append(out, { lane, depth })))
                    _ => Break(Err(Bad))
                }
            })
        }
    }

parse_notice : List(U8) -> Try(Str, [Bad])
parse_notice = |bs|
    if List.len(bs) > 160 or !List.all(bs, |b| b >= 32 and b != 127 and b != 124) {
        Err(Bad)
    } else {
        match Str.from_utf8(bs) {
            Ok(s) => Ok(s)
            Err(_) => Err(Bad)
        }
    }

max_kills_up_to : U64, U64 -> U64
max_kills_up_to = |web, diff|
    List.fold(indices(web), 0, |acc, idx| acc + 3 * wave_spawn_count(idx + 1, diff))

wave_bonus_max : U64, Str -> U64
wave_bonus_max = |web, phase| {
    # Campaign warps pay 250*web, the web-5 win pays 1000 instead of
    # 1250, and endless warps resume at 250*web.
    cleared_prev = List.fold(indices(web - 1), 0, |acc, idx| acc + (if idx + 1 == max_waves { 1000 } else { 250 * (idx + 1) }))
    if phase == "won" { cleared_prev + 1000 } else { cleared_prev }
}

unique_enemy_ids : List(Enemy) -> Bool
unique_enemy_ids = |es|
    List.fold(es, { seen: [], ok: Bool.True }, |acc, e|
        if !acc.ok or List.contains(acc.seen, e.id) {
            { ..acc, ok: Bool.False }
        } else {
            { seen: List.append(acc.seen, e.id), ok: Bool.True }
        }
    ).ok

valid : Model -> Bool
valid = |m| {
    shape = shape_for_web(m.web)
    nlanes = lanes_for_shape(shape)
    base_ok =
        m.difficulty >= 1 and m.difficulty <= 3
        and m.rng.current != 0
        and m.rng.draws <= max_rng_draws
        and m.tick <= max_tick
        and m.web >= 1 and m.web <= max_endless_web
        and m.lane < nlanes
        and m.lives <= 9
        and m.zapper <= 1
        and m.invuln <= 3
        and m.remaining <= wave_spawn_count(m.web, m.difficulty)
        and m.kills <= max_kills_up_to(m.web, m.difficulty)
        and m.next_eid >= 1 and m.next_eid <= 1000000
        and List.len(m.enemies) <= max_enemies
        and List.len(m.bolts) <= max_bolts
        and List.len(m.ebolts) <= max_ebolts
        and List.len(m.spikes) == nlanes
        and List.all(m.spikes, |h| h <= 6)
        and List.all(m.enemies, |e| e.id >= 1 and e.id < m.next_eid and e.kind <= 2 and e.lane < nlanes and e.depth <= max_depth and (e.dir == -1 or e.dir == 1))
        and unique_enemy_ids(m.enemies)
        and List.all(m.bolts, |b| b.lane < nlanes and b.depth <= max_depth)
        and List.all(m.ebolts, |eb| eb.lane < nlanes and eb.depth <= max_depth)
    if !base_ok {
        Bool.False
    } else {
        spike_pts_max = if m.web == 1 { 0 } else { m.tick * 80 }
        max_score = m.kills * 200 + wave_bonus_max(m.web, m.phase) + spike_pts_max
        circle_ok = if shape == 0 {
            List.all(m.spikes, |h| h == 0)
            and List.is_empty(m.ebolts)
            and List.all(m.enemies, |e| e.kind <= 1)
        } else {
            Bool.True
        }
        score_ok = m.score >= m.kills * 100 and m.score <= max_score
        if !circle_ok or !score_ok {
            Bool.False
        } else if m.phase == "won" {
            !m.paused and m.web == max_waves and List.is_empty(m.enemies) and m.remaining == 0 and m.lives >= 1 and m.milestone
        } else if m.phase == "lost" {
            !m.paused and m.lives == 0 and m.milestone
        } else if m.phase == "in_progress" {
            m.lives >= 1 and (m.web > 1 or !m.milestone)
        } else {
            Bool.False
        }
    }
}

restore : Str -> Model
restore = |raw| {
    bytes = Str.to_utf8(raw)
    n = List.len(bytes)
    if n > 2047 or n < 22 {
        init(0)
    } else {
        sep_idx = n - 17
        chk_b = List.sublist(bytes, { start: n - 16, len: 16 })
        body_b = List.sublist(bytes, { start: 0, len: sep_idx })
        if (List.get(bytes, sep_idx) ?? 0) != 124
            or !is_lower_hex(chk_b)
            or SimSnapshot.hex_u64(SimSnapshot.fnv1a64(body_b)) != bytes_to_str(chk_b)
        {
            init(0)
        } else {
            match split_byte(body_b, 124) {
                [magic_b, meta_b, es_b, bs_b, ebs_b, sp_b, notice_b] if magic_b == [84, 84, 49] =>
                    match parse_u64_csv(meta_b, 17) {
                        Ok([seed, diff, rng_cur, rng_draws, tick, web, lane, lives, zapper, invuln, score, kills, remaining, spawn_cd, next_eid, phase_c, ms_c]) => {
                            shape = shape_for_web(web)
                            nlanes = lanes_for_shape(shape)
                            if diff < 1 or diff > 3 or rng_cur == 0 or web < 1 or web > max_endless_web
                                or lane >= nlanes or lives > 9 or zapper > 1 or invuln > 3
                                or phase_c > 3 or ms_c > 1
                            {
                                init(0)
                            } else {
                                match (parse_enemies(es_b, nlanes), parse_bolts(bs_b, nlanes, max_bolts), parse_bolts(ebs_b, nlanes, max_ebolts), parse_u64_csv(sp_b, 12), parse_notice(notice_b)) {
                                    (Ok(es), Ok(bs), Ok(ebs), Ok(sps), Ok(notice)) if List.len(sps) == nlanes and List.all(sps, |h| h <= 6) => {
                                        rng_base = Seed.split(Seed.from_u64(seed), 26025)
                                        phase = if phase_c == 1 { "won" } else if phase_c == 2 { "lost" } else { "in_progress" }
                                        candidate = {
                                            seed,
                                            difficulty: diff,
                                            rng: { initial: rng_base.initial, current: rng_cur, draws: rng_draws },
                                            tick,
                                            web,
                                            lane,
                                            lives,
                                            zapper,
                                            invuln,
                                            score,
                                            kills,
                                            remaining,
                                            spawn_cd,
                                            next_eid,
                                            enemies: es,
                                            bolts: bs,
                                            ebolts: ebs,
                                            spikes: sps,
                                            phase,
                                            paused: phase_c == 3,
                                            milestone: ms_c == 1,
                                            notice,
                                        }
                                        if valid(candidate) and snapshot(candidate) == bytes_to_str(bytes) {
                                            candidate
                                        } else {
                                            init(0)
                                        }
                                    }
                                    _ => init(0)
                                }
                            }
                        }
                        _ => init(0)
                    }
                _ => init(0)
            }
        }
    }
}

# --- Unit Tests (>= 20 real expects) ---------------------------------------

# 1: Pure wants() returns literal "{}"
expect wants(init(0)) == "{}"

# 2: Web shape cycling (CIRCLE 12 closed, SQUARE 12 closed, V-WING 9 open)
expect shape_for_web(1) == 0 and shape_name(shape_for_web(1)) == "CIRCLE" and lanes_for_shape(0) == 12 and is_closed_shape(0)
expect shape_for_web(2) == 1 and shape_name(shape_for_web(2)) == "SQUARE" and lanes_for_shape(1) == 12 and is_closed_shape(1)
expect shape_for_web(3) == 2 and shape_name(shape_for_web(3)) == "V-WING" and lanes_for_shape(2) == 9 and !is_closed_shape(2)

# 3: Rim lane wrapping on closed webs & clamping on open V-WING web
expect move_lane(0, -1, 0) == 11 and move_lane(11, 1, 0) == 0
expect move_lane(0, -1, 2) == 0 and move_lane(8, 1, 2) == 8

# 4: Movement commands update lane deterministically
expect update(init(7), 1, "a").lane == 11
expect update(update(init(7), 1, "a"), 1, "d").lane == 0

# 5: Firing adds a bolt down the active lane up to max_bolts
expect {
    m1 = update(init(7), 1, "x")
    List.len(m1.bolts) == 1 and (List.first(m1.bolts) == Ok({ lane: 0, depth: max_depth }))
}
expect {
    m_many = List.fold(indices(12), init(7), |st, _| update(st, 1, "x"))
    List.len(m_many.bolts) == max_bolts
}

# 6: Bolt kills Flipper in same lane and awards 100 pts
expect {
    f = { id: 1, kind: 0, lane: 3, depth: 7, dir: 1 }
    m0 = { ..init(1), lane: 3, enemies: [f], remaining: 1 }
    m1 = step_tick(update(m0, 1, "x"))
    m1.kills == 1 and m1.score == 100 and List.is_empty(m1.enemies)
}
expect {
    f = { id: 1, kind: 0, lane: 3, depth: 5, dir: 1 }
    m0 = { ..init(1), lane: 3, enemies: [f], remaining: 1, spawn_cd: 10 }
    m1 = advance_ticks(update(m0, 1, "x"), 2)
    m1.kills == 1 and m1.score == 100 and List.is_empty(m1.enemies)
}

# 7: Tanker hit below rim splits into two Flippers in adjacent lanes
expect {
    t = { id: 1, kind: 1, lane: 5, depth: 4, dir: 1 }
    m0 = { ..init(1), lane: 5, enemies: [t], bolts: [{ lane: 5, depth: 5 }], remaining: 2 }
    m1 = step_bolts(m0)
    m1.kills == 1 and m1.score == 150 and List.len(m1.enemies) == 2 and List.all(m1.enemies, |e| e.kind == 0)
}

# 8: Spiker grows spike on its lane
expect {
    sp = { id: 1, kind: 2, lane: 2, depth: 3, dir: 1 }
    m0 = { ..init(1), enemies: [sp], tick: 0 }
    m1 = step_enemies(m0)
    (List.get(m1.spikes, 2) ?? 0) == 1
}

# 9: Superzapper vaporizes all active enemies once per wave
expect {
    m0 = init(7)
    before = List.len(m0.enemies)
    m1 = update(m0, 1, "z")
    m2 = update(m1, 1, "z")
    before > 0 and List.is_empty(m1.enemies) and m1.zapper == 0 and m1.kills == before and m1.score > 0 and m2 == m1
}

# 10: Clearing Web 1 warps to Web 2, recharges zapper, and upgrades persistence_hint to pinned_permanent
expect {
    m0 = init(7)
    m1 = { ..m0, enemies: [], remaining: 0 }
    m2 = check_wave_clear(m1)
    persistence_hint(m0) == "auto_saved"
    and m2.web == 2
    and m2.zapper == 1
    and m2.milestone
    and persistence_hint(m2) == "pinned_permanent"
    and m2.score == 250
}

# 11: Clearing Web 5 wins the game with +1000 bonus and emits leaderboard entry in RunGraph
expect {
    m0 = { ..init(7), web: 5, enemies: [], remaining: 0 }
    m1 = check_wave_clear(m0)
    r = records(m1)
    m1.phase == "won" and m1.score == 1000 and Str.contains(r, "id.leaderboard/v1")
}

# 12: Rim collision costs a life; losing last life sets phase to "lost"
expect {
    e = { id: 1, kind: 0, lane: 0, depth: max_depth, dir: 1 }
    m0 = { ..init(1), lane: 0, lives: 1, invuln: 0, enemies: [e], remaining: 1 }
    m1 = step_rim_collisions(m0)
    m1.lives == 0 and m1.phase == "lost" and m1.milestone
}

# 13: Difficulty toggle cycles 2 -> 3 -> 1 -> 2 before tick 1, locked after tick 1
expect {
    m0 = init(5)
    h = update(m0, 1, "v")
    e = update(h, 1, "v")
    n = update(e, 1, "v")
    moved = update(m0, 1, "tick")
    h.difficulty == 3 and h.lives == 2 and e.difficulty == 1 and e.lives == 4 and n.difficulty == 2 and update(moved, 1, "v").difficulty == 2
}

# 14: Determinism — identical seed & inputs produce byte-identical snapshots
expect {
    cmds = ["d", "x", "step 3", "a", "x", "tick", "z", "step 2"]
    run_once = |s| List.fold(cmds, init(s), |st, c| update(st, 1, c))
    snapshot(run_once(42)) == snapshot(run_once(42)) and snapshot(run_once(42)) != snapshot(run_once(43))
}

# 15: Mid-run snapshot/restore round-trip continues identically
expect {
    mid = List.fold(["d", "d", "x", "step 3", "a", "x"], init(19), |st, c| update(st, 1, c))
    snap = snapshot(mid)
    rest = restore(snap)
    cont1 = advance_ticks(mid, 5)
    cont2 = advance_ticks(rest, 5)
    Str.count_utf8_bytes(snap) < 1024 and rest == mid and snapshot(cont1) == snapshot(cont2)
}

# 16: Tampered / corrupt / oversized snapshots fail closed to init(0)
expect {
    snap = snapshot(update(init(7), 1, "step 2"))
    restore("") == init(0)
    and restore("garbage") == init(0)
    and restore("${snap}x") == init(0)
    and restore(sign_tt1("TT1|7,9,1,0,0,1,0,3,1,0,0,0,3,2,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|bad diff")) == init(0)
    and restore(sign_tt1("TT1|7,2,1,0,0,9,0,3,1,0,0,0,3,2,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|bad web")) == init(0)
    and restore("TT1|7,2,1,0,0,1,0,3,1,0,0,0,3,2,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|bad chk|0000000000000000") == init(0)
}

# 17: records() emits id.run/v1, persistence_hint, app_result, RunGraph proposal
expect {
    r = records(init(7))
    Str.contains(r, "\"run_schema\":\"id.run/v1\"")
    and Str.contains(r, "\"app_id\":\"tempest-tunnel\"")
    and Str.contains(r, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(r, "\"result_kind\":\"score\"")
    and Str.contains(r, "\"outcome\":\"in_progress\"")
    and Str.contains(r, "id.run/v1:tempest-tunnel")
}

# 18: view() renders header, web shape, claw, and rim
expect {
    v = view(init(7))
    Str.contains(v, "TEMPEST TUNNEL  W1/5 (CIRCLE)") and Str.contains(v, "ZAP READY") and Str.contains(v, "R:") and Str.contains(v, "C")
}

# 19: reset returns clean initial state on current seed & difficulty
expect {
    m0 = update(init(11), 1, "v")
    m1 = update(m0, 1, "step 5")
    snapshot(update(m1, 1, "reset")) == snapshot(m0)
}

# 20: step 0 and step 501 are ignored cleanly
expect update(init(3), 1, "step 0").tick == 0 and update(init(3), 1, "step 501").tick == 0

# 21: Open V-WING rim flippers reverse at lanes 0 and 8 instead of clamping forever
expect {
    f_right = { id: 1, kind: 0, lane: 6, depth: max_depth, dir: 1 }
    m_right0 = { ..init(3), web: 3, lane: 0, lives: 3, invuln: 0, enemies: [f_right], remaining: 1, spawn_cd: 100, spikes: List.repeat(0, 9) }
    m_right_turn = step_enemies(step_enemies(m_right0))
    m_right_end = advance_ticks(m_right0, 11)
    f_left = { id: 2, kind: 0, lane: 1, depth: max_depth, dir: -1 }
    m_left0 = { ..init(3), web: 3, lane: 8, lives: 3, invuln: 0, enemies: [f_left], remaining: 1, spawn_cd: 100, spikes: List.repeat(0, 9) }
    m_left_turn = step_enemies(m_left0)
    m_left_end = advance_ticks(m_left0, 10)
    (List.first(m_right_turn.enemies) == Ok({ id: 1, kind: 0, lane: 8, depth: max_depth, dir: -1 }))
    and m_right_end.lives == 2
    and (List.first(m_left_turn.enemies) == Ok({ id: 2, kind: 0, lane: 0, depth: max_depth, dir: 1 }))
    and m_left_end.lives == 2
}

# 22: Forged valid-FNV-1a TT1 snapshots with inconsistent cross-field state or non-canonical encoding fail closed
expect {
    forged_won = sign_tt1("TT1|7,2,1,0,0,1,0,3,1,0,999999,999,0,2,4,1,1|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|fake win")
    forged_lost = sign_tt1("TT1|7,2,1,0,0,1,0,3,1,0,0,0,3,2,4,2,1|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|fake loss")
    forged_leading_zero = sign_tt1("TT1|07,2,1,0,0,1,0,3,1,0,0,0,3,2,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|leading zero")
    restore(forged_won) == init(0)
    and restore(forged_lost) == init(0)
    and restore(forged_leading_zero) == init(0)
}

# 23: Iter 3 regressions — chal2 forged TT1 payloads, U64::MAX overflow traps, CIRCLE spikes/ebolts, tick cap alignment
expect {
    bad_score = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,999999999,0,3,2,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    max_score_snap = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,18446744073709551615,0,3,2,4,0,0|1,0,0,1,1|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    max_eid_snap = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,0,0,3,2,18446744073709551615,0,0|1,0,0,1,1|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    dup_eid = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,0,0,3,2,4,0,0|1,0,0,1,1;1,0,1,2,1|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    zero_eid = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,0,0,3,2,4,0,0|0,0,0,1,1|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    oob_eid = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,0,0,3,2,4,0,0|99,0,0,1,1|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    web1_spikes = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,0,0,3,2,4,0,0|-|-|-|6,6,6,6,6,6,6,6,6,6,6,6|ok")
    web1_ebolt = sign_tt1("TT1|7,2,1,0,5,1,0,3,1,0,0,0,3,2,4,0,0|-|-|0,4|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    restore(bad_score) == init(0)
    and restore(max_score_snap) == init(0)
    and restore(max_eid_snap) == init(0)
    and restore(dup_eid) == init(0)
    and restore(zero_eid) == init(0)
    and restore(oob_eid) == init(0)
    and restore(web1_spikes) == init(0)
    and restore(web1_ebolt) == init(0)
}
expect {
    at_cap = restore(sign_tt1("TT1|7,2,1,0,1000000,1,0,3,1,0,0,0,3,2,4,0,0|1,0,0,1,1|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok"))
    after = step_tick(at_cap)
    at_cap.tick == max_tick and after.tick == max_tick and restore(snapshot(after)) == after
}

# 24: Iter 4 regression (F-4) — unbounded rng_draws fails closed; cap saturates safely across step_tick
expect {
    rng_u64max = sign_tt1("TT1|7,2,1,18446744073709551615,0,1,0,3,1,0,0,0,3,0,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok")
    at_rng_cap = restore(sign_tt1("TT1|7,2,1,1000000000000,0,1,0,3,1,0,0,0,3,0,4,0,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|ok"))
    after_rng = step_tick(at_rng_cap)
    restore(rng_u64max) == init(0)
    and at_rng_cap.rng.draws == max_rng_draws
    and after_rng.rng.draws <= max_rng_draws
    and restore(snapshot(after_rng)) == after_rng
}

# 25: Endless continue — win, continue to web 6, clear it into web 7;
# snapshot/restore round-trips the endless state, aliases work, and a
# bolt kill reports itself in the notice.
expect {
    won = check_wave_clear({ ..init(7), web: 5, enemies: [], remaining: 0 })
    cont = update(won, 1, "c")
    cleared = check_wave_clear({ ..cont, enemies: [], remaining: 0 })
    won.phase == "won"
    and cont.phase == "in_progress" and cont.web == 6 and cont.zapper == 1
    and List.len(cont.enemies) == 3 and cont.remaining == wave_spawn_count(6, 2) - 3
    and cleared.web == 7 and cleared.phase == "in_progress" and cleared.score == cont.score + 1500
    and restore(snapshot(cont)) == cont
    and Str.contains(view(cont), "W6 ENDLESS")
    and update(init(7), 1, "A").lane == 11 and List.len(update(init(7), 1, "f").bolts) == 1
}
expect {
    f = { id: 1, kind: 0, lane: 3, depth: 7, dir: 1 }
    m1 = step_tick(update({ ..init(1), lane: 3, enemies: [f], remaining: 1 }, 1, "x"))
    Str.contains(m1.notice, "Flipper down! +100")
}

# 26: Controls legend accurately names accepted lowercase commands without ANSI escapes
expect {
    v = view(init(7))
    Str.contains(v, "a/d (j/l) lane  x/f fire  z zap  p/pause  tick/step n  v diff  c continue (after win)  reset")
    and !Str.contains(v, "RESET")
    and !Str.contains(v, "TICK/STEP N")
    and !Str.contains(v, "\u(001b)")
}

# 27: Pause/resume freezes ticks, step, movement, fire, zapper, and diff; persists via TT1 phase_c=3
expect {
    m0 = init(7)
    paused = update(m0, 1, "pause")
    resumed = update(paused, 1, "p")
    p_upper = update(m0, 1, "P")
    won = check_wave_clear({ ..init(7), web: 5, enemies: [], remaining: 0 })
    bad_phase = sign_tt1("TT1|7,2,1,0,0,1,0,3,1,0,0,0,3,2,4,4,0|-|-|-|0,0,0,0,0,0,0,0,0,0,0,0|bad phase")
    paused.paused
    and p_upper.paused
    and !resumed.paused
    and update(paused, 1, "tick") == paused
    and update(paused, 1, "step 5") == paused
    and update(paused, 1, "a") == paused
    and update(paused, 1, "d") == paused
    and update(paused, 1, "x") == paused
    and update(paused, 1, "z") == paused
    and update(paused, 1, "v") == paused
    and step_tick(paused) == paused
    and advance_ticks(paused, 3) == paused
    and Str.contains(view(paused), "PAUSED")
    and Str.contains(records(paused), "\"paused\":true")
    and !Str.contains(records(paused), "id.leaderboard/v1")
    and restore(snapshot(paused)) == paused
    and restore(bad_phase) == init(0)
    and update(resumed, 1, "tick").tick == 1
    and update(won, 1, "pause") == won
}

# 28: Reset from paused state returns exact initial state
expect {
    m0 = init(11)
    paused = update(update(m0, 1, "step 2"), 1, "p")
    snapshot(update(paused, 1, "reset")) == snapshot(m0)
}

# 29: Unrecognized commands and malformed step arguments are safe no-ops
expect {
    m0 = init(3)
    update(m0, 1, "unknown_cmd") == m0
    and update(m0, 1, "step abc") == m0
    and update(m0, 1, "step -1") == m0
}

# 30: Multi-seed invariant — pause + frozen commands + TT1 restore + resume matches direct tick continuation
expect List.all([0, 3, 7, 19, 42], |seed| {
    mid = List.fold(["d", "x", "tick"], init(seed), |st, c| update(st, 1, c))
    paused = update(mid, 1, "p")
    frozen = List.fold(["tick", "wait", ".", "step 3", "a", "d", "x", "z"], paused, |st, c| update(st, 1, c))
    restored = restore(snapshot(frozen))
    resumed = update(restored, 1, "pause")
    t_direct = step_tick(mid)
    t_resumed = step_tick(resumed)
    frozen == paused
    and restored == paused
    and resumed.notice == "Resumed."
    and snapshot({ ..t_resumed, notice: t_direct.notice }) == snapshot(t_direct)
})
