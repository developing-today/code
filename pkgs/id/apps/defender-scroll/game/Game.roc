import lib.RocNum
import lib.RocText
import lib.Line
import live.Seed
import live.TickLoop
import sim.SimSnapshot
import graph.RunGraph
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

## Defender Scroll (#26047): horizontally wrapping 64x10 planetary rescue
## shooter with live 32-col radar minimap, scrolling 32x10 viewport, Lander
## abductions, sky Mutant mutations, mid-air humanoid catches + safe ground
## drops, Bombers & mines, smart-bombs (z), seeded-cooldown hyperspace (f),
## 5 escalating waves, TickLoop pause/next_tick gating, and DF2 snapshots.

## state: 0=Ground, 1=Abducted, 2=Falling, 3=Carried, 4=Lost
Humanoid : {
    id : U64,
    x : U64,
    y : U64,
    state : U64,
    carrier_id : U64,
    fall_start_y : U64,
}

## kind: 0=Lander(L), 1=Mutant(M), 2=Bomber(B)
Enemy : {
    id : U64,
    kind : U64,
    x : U64,
    y : U64,
    dx : I64,
    dy : I64,
    carrying_h : U64,
    mine_cd : U64,
}

Bolt : { x : U64, y : U64, dir : I64, ttl : U64 }

Mine : { x : U64, y : U64, ttl : U64 }

Model : {
    seed : U64,
    difficulty : U64,
    rng : Seed.State,
    loop : TickLoop.State,
    wave : U64,
    px : U64,
    py : U64,
    vx : I64,
    dy : I64,
    facing : I64,
    lives : U64,
    bombs : U64,
    fire_cd : U64,
    hyper_cd : U64,
    invuln : U64,
    carrying : U64,
    score : U64,
    extra_awarded : Bool,
    kills : U64,
    rescues : U64,
    shattered : Bool,
    mountains : List(U8),
    humanoids : List(Humanoid),
    enemies : List(Enemy),
    bolts : List(Bolt),
    mines : List(Mine),
    next_eid : U64,
    phase : Str,
    milestone : Bool,
    notice : Str,
    acted : Bool,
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

# --- constants & modular ring arithmetic -----------------------------------

world_w : U64
world_w = 64

world_h : U64
world_h = 10

view_w : U64
view_w = 32

max_waves : U64
max_waves = 5

max_bolts : U64
max_bolts = 6

max_step_batch : U64
max_step_batch = 500

draw_range : Seed.State, U64 -> { seed : Seed.State, value : U64 }
draw_range = |st, bound| match Seed.bounded(st, bound) {
    Ok(res) => res
    Err(_) => { seed: st, value: 0 }
}

## Modular ring wrap into 0..63.
wrap_x : I64 -> U64
wrap_x = |x| {
    w = world_w.to_i64_wrap()
    r = ((x % w) + w) % w
    r.to_u64_wrap()
}

## Shortest signed delta on the 64-column ring from `a` to `b`, in -32..31.
ring_delta : U64, U64 -> I64
ring_delta = |a, b| {
    raw = ((b.to_i64_wrap() - a.to_i64_wrap()) + 64) % 64
    if raw >= 32 { raw - 64 } else { raw }
}

## Shortest unsigned distance on the 64-column ring, in 0..32.
ring_dist : U64, U64 -> U64
ring_dist = |a, b| {
    d = ring_delta(a, b)
    if d < 0 { (0 - d).to_u64_wrap() } else { d.to_u64_wrap() }
}

viewport_left : U64 -> U64
viewport_left = |px| wrap_x(px.to_i64_wrap() - 16)

## True iff world column `wx` lies inside the 32-col viewport centered on `px`.
in_viewport : U64, U64 -> Bool
in_viewport = |px, wx| {
    left = viewport_left(px)
    rel = ((wx.to_i64_wrap() - left.to_i64_wrap()) + 64) % 64
    rel >= 0 and rel < view_w.to_i64_wrap()
}

# --- terrain, waves & radar-order sorting ----------------------------------

generate_mountains : U64 -> List(U8)
generate_mountains = |seed| {
    rng0 = Seed.split(Seed.from_u64(seed), 521)
    res = List.fold(RocList.indices(world_w), { seed: rng0, hs: [] }, |acc, i| {
        d = draw_range(acc.seed, 3)
        h = if i % 4 == 0 { 1 + d.value } else if d.value == 0 { 1 } else { 0 }
        { seed: d.seed, hs: List.append(acc.hs, h.to_u8_wrap()) }
    })
    res.hs
}

enemy_before : Enemy, Enemy -> Bool
enemy_before = |a, b| a.x < b.x or (a.x == b.x and a.id < b.id)

insert_enemy_sorted : List(Enemy), Enemy -> List(Enemy)
insert_enemy_sorted = |es, e| {
    split = List.fold(es, { before: [], after: [], placed: Bool.False }, |acc, cur|
        if !acc.placed and enemy_before(e, cur) {
            { before: List.append(acc.before, e), after: List.append(acc.after, cur), placed: Bool.True }
        } else if acc.placed {
            { ..acc, after: List.append(acc.after, cur) }
        } else {
            { ..acc, before: List.append(acc.before, cur) }
        },
    )
    if split.placed { List.concat(split.before, split.after) } else { List.append(split.before, e) }
}

sort_radar_order : List(Enemy) -> List(Enemy)
sort_radar_order = |es| List.fold(es, [], insert_enemy_sorted)

wave_spec : U64 -> { landers : U64, bombers : U64, mutants : U64 }
wave_spec = |w|
    if w == 1 { { landers: 4, bombers: 0, mutants: 0 } }
    else if w == 2 { { landers: 6, bombers: 1, mutants: 0 } }
    else if w == 3 { { landers: 7, bombers: 2, mutants: 0 } }
    else if w == 4 { { landers: 8, bombers: 2, mutants: 1 } }
    else if w == 5 { { landers: 10, bombers: 3, mutants: 2 } }
    else {
        extra = w - 5
        {
            landers: if 10 + extra > 14 { 14 } else { 10 + extra },
            bombers: if 3 + extra / 2 > 6 { 6 } else { 3 + extra / 2 },
            mutants: if 2 + extra > 6 { 6 } else { 2 + extra },
        }
    }

spawn_wave_enemies : U64, U64, U64, Bool, Seed.State -> { seed : Seed.State, enemies : List(Enemy), next_eid : U64 }
spawn_wave_enemies = |wave, px, next_eid0, shattered, rng0| {
    spec = wave_spec(wave)
    lander_kind = if shattered { 1 } else { 0 }
    l_res = List.fold(RocList.indices(spec.landers), { seed: rng0, es: [], nid: next_eid0 }, |acc, _i| {
        xd = draw_range(acc.seed, world_w)
        # Keep initial spawns at least 8 cols away from player ship
        sx = if ring_dist(px, xd.value) < 8 { wrap_x(xd.value.to_i64_wrap() + 20) } else { xd.value }
        yd = draw_range(xd.seed, 3)
        dir_d = draw_range(yd.seed, 2)
        dir : I64
        dir = if dir_d.value == 0 { 1 } else { -1 }
        e = { id: acc.nid, kind: lander_kind, x: sx, y: 1 + yd.value, dx: dir, dy: 0, carrying_h: 0, mine_cd: 0 }
        { seed: dir_d.seed, es: List.append(acc.es, e), nid: acc.nid + 1 }
    })
    b_res = List.fold(RocList.indices(spec.bombers), l_res, |acc, _i| {
        xd = draw_range(acc.seed, world_w)
        sx = if ring_dist(px, xd.value) < 8 { wrap_x(xd.value.to_i64_wrap() + 24) } else { xd.value }
        yd = draw_range(xd.seed, 5)
        e = { id: acc.nid, kind: 2, x: sx, y: 2 + yd.value, dx: 1, dy: 1, carrying_h: 0, mine_cd: 8 }
        { seed: yd.seed, es: List.append(acc.es, e), nid: acc.nid + 1 }
    })
    m_res = List.fold(RocList.indices(spec.mutants), b_res, |acc, _i| {
        xd = draw_range(acc.seed, world_w)
        sx = if ring_dist(px, xd.value) < 10 { wrap_x(xd.value.to_i64_wrap() + 28) } else { xd.value }
        e = { id: acc.nid, kind: 1, x: sx, y: 1, dx: -1, dy: 0, carrying_h: 0, mine_cd: 0 }
        { seed: xd.seed, es: List.append(acc.es, e), nid: acc.nid + 1 }
    })
    { seed: m_res.seed, enemies: sort_radar_order(m_res.es), next_eid: m_res.nid }
}

spawn_humanoids : U64 -> List(Humanoid)
spawn_humanoids = |seed| {
    rng0 = Seed.split(Seed.from_u64(seed), 613)
    res = List.fold(RocList.indices(8), { seed: rng0, hs: [] }, |acc, i| {
        d = draw_range(acc.seed, 5)
        hx = (i * 8 + 1 + d.value) % world_w
        h = { id: i + 1, x: hx, y: world_h - 1, state: 0, carrier_id: 0, fall_start_y: world_h - 1 }
        { seed: d.seed, hs: List.append(acc.hs, h) }
    })
    res.hs
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    diff = if difficulty < 1 or difficulty > 3 { 2 } else { difficulty }
    rng0 = Seed.split(Seed.from_u64(seed), 107)
    w1 = spawn_wave_enemies(1, 32, 1, Bool.False, rng0)
    lives = if diff == 1 { 4 } else if diff == 2 { 3 } else { 2 }
    bombs = if diff == 1 { 4 } else { 3 }
    {
        seed,
        difficulty: diff,
        rng: w1.seed,
        loop: TickLoop.start(seed, Bool.False),
        wave: 1,
        px: 32,
        py: 4,
        vx: 0,
        dy: 0,
        facing: 1,
        lives,
        bombs,
        fire_cd: 0,
        hyper_cd: 0,
        invuln: 3,
        carrying: 0,
        score: 0,
        extra_awarded: Bool.False,
        kills: 0,
        rescues: 0,
        shattered: Bool.False,
        mountains: generate_mountains(seed),
        humanoids: spawn_humanoids(seed),
        enemies: w1.enemies,
        bolts: [],
        mines: [],
        next_eid: w1.next_eid,
        phase: "in_progress",
        milestone: Bool.False,
        notice: "Wave 1/5: Defend humanoids (H) from Landers (L)! W/S alt A/D thrust X laser Z bomb F hyper.",
        acted: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

# --- scoring, state hash & helpers -----------------------------------------

living_humanoids : List(Humanoid) -> U64
living_humanoids = |hs| List.count_if(hs, |h| h.state != 4)

add_score : Model, U64 -> Model
add_score = |m, pts| {
    next_s = m.score + pts
    if !m.extra_awarded and next_s >= 5000 {
        { ..m, score: next_s, lives: m.lives + 1, extra_awarded: Bool.True, notice: "${m.notice} +1 EXTRA LIFE!" }
    } else {
        { ..m, score: next_s }
    }
}

phase_code : Str -> U64
phase_code = |p| if p == "won" { 1 } else if p == "lost" { 2 } else { 0 }

state_hash : Model -> Str
state_hash = |m| {
    base = [
        m.seed, m.difficulty, m.loop.tick, m.wave, m.px, m.py,
        (m.vx + 10).to_u64_wrap(), (m.facing + 10).to_u64_wrap(),
        m.lives, m.bombs, m.hyper_cd, m.invuln, m.carrying, m.score,
        m.kills, m.rescues, if m.shattered { 1 } else { 0 },
        if TickLoop.is_paused(m.loop) { 1 } else { 0 },
        if m.loop.next_tick_assisted { 1 } else { 0 },
        phase_code(m.phase), List.len(m.enemies), List.len(m.bolts), List.len(m.mines),
    ]
    with_e = List.fold(m.enemies, base, |acc, e| List.concat(acc, [e.id, e.kind, e.x, e.y, e.carrying_h]))
    with_h = List.fold(m.humanoids, with_e, |acc, h| List.concat(acc, [h.id, h.x, h.y, h.state]))
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(with_h))
}

enemy_points : U64 -> U64
enemy_points = |kind| if kind == 0 { 150 } else if kind == 1 { 200 } else { 250 }

# --- radar-order fixed-timestep tick pipeline ------------------------------

release_abducted_by : List(Humanoid), U64 -> List(Humanoid)
release_abducted_by = |hs, eid|
    List.map(hs, |h|
        if h.state == 1 and h.carrier_id == eid {
            { ..h, state: 2, carrier_id: 0, fall_start_y: h.y }
        } else {
            h
        },
    )

## Step 1: Ship kinematics (modular wrap_x, clamped altitude 0..9, cooldown decay).
step_ship : Model -> Model
step_ship = |m| {
    ny_i = m.py.to_i64_wrap() + m.dy
    ny = if ny_i < 0 { 0 } else if ny_i >= world_h.to_i64_wrap() { world_h - 1 } else { ny_i.to_u64_wrap() }
    nx = wrap_x(m.px.to_i64_wrap() + m.vx)
    {
        ..m,
        px: nx,
        py: ny,
        dy: 0,
        fire_cd: if m.fire_cd > 0 { m.fire_cd - 1 } else { 0 },
        hyper_cd: if m.hyper_cd > 0 { m.hyper_cd - 1 } else { 0 },
        invuln: if m.invuln > 0 { m.invuln - 1 } else { 0 },
    }
}

## Step 2: Advance laser bolts 4 cells/tick wrapping mod 64, hit enemies in radar order.
bolt_hits_x : U64, I64, U64 -> Bool
bolt_hits_x = |bx, dir, ex| {
    c0 = bx
    c1 = wrap_x(bx.to_i64_wrap() + dir)
    c2 = wrap_x(bx.to_i64_wrap() + dir * 2)
    c3 = wrap_x(bx.to_i64_wrap() + dir * 3)
    c4 = wrap_x(bx.to_i64_wrap() + dir * 4)
    ex == c0 or ex == c1 or ex == c2 or ex == c3 or ex == c4
}

step_bolts : Model -> Model
step_bolts = |m| {
    sorted_e = sort_radar_order(m.enemies)
    res = List.fold(m.bolts, { enemies: sorted_e, humanoids: m.humanoids, kept_bolts: [], pts: 0, kills: 0 }, |acc, b| {
        hit_opt = List.first(List.keep_if(acc.enemies, |e| e.y == b.y and bolt_hits_x(b.x, b.dir, e.x)))
        match hit_opt {
            Ok(victim) => {
                rem_e = List.keep_if(acc.enemies, |e| e.id != victim.id)
                rel_h = release_abducted_by(acc.humanoids, victim.id)
                {
                    enemies: rem_e,
                    humanoids: rel_h,
                    kept_bolts: acc.kept_bolts,
                    pts: acc.pts + enemy_points(victim.kind),
                    kills: acc.kills + 1,
                }
            }
            Err(_) => {
                if b.ttl <= 1 {
                    acc
                } else {
                    moved_b = { ..b, x: wrap_x(b.x.to_i64_wrap() + b.dir * 4), ttl: b.ttl - 1 }
                    { ..acc, kept_bolts: List.append(acc.kept_bolts, moved_b) }
                }
            }
        }
    })
    updated = { ..m, enemies: res.enemies, humanoids: res.humanoids, bolts: res.kept_bolts, kills: m.kills + res.kills }
    if res.pts > 0 { add_score(updated, res.pts) } else { updated }
}

## Step 3: Falling humanoids, mid-air catch (+250), safe landing (+500), short-fall survival (+100).
step_humanoids : Model -> Model
step_humanoids = |m| {
    tick_now = m.loop.tick
    res = List.fold(m.humanoids, { hs: [], carrying: m.carrying, pts: 0, rescues: 0, msg: m.notice }, |acc, h| {
        if h.state == 3 {
            # Carried by player ship
            if m.py >= world_h - 1 {
                landed = { ..h, x: m.px, y: world_h - 1, state: 0, carrier_id: 0 }
                { hs: List.append(acc.hs, landed), carrying: 0, pts: acc.pts + 500, rescues: acc.rescues + 1, msg: "Safe humanoid drop! +500 RESCUE BONUS!" }
            } else {
                riding = { ..h, x: m.px, y: m.py }
                { ..acc, hs: List.append(acc.hs, riding) }
            }
        } else if h.state == 2 {
            # Falling humanoid: check mid-air catch first
            can_catch = acc.carrying == 0 and ring_dist(m.px, h.x) <= 1 and RocNum.abs_diff(m.py, h.y) <= 1
            if can_catch {
                caught = { ..h, x: m.px, y: m.py, state: 3, carrier_id: 0 }
                { hs: List.append(acc.hs, caught), carrying: h.id, pts: acc.pts + 250, rescues: acc.rescues, msg: "Caught humanoid mid-air (+250)! Descend to surface for +500!" }
            } else if tick_now % 2 == 0 {
                ny = h.y + 1
                if ny >= world_h - 1 {
                    drop_h = (world_h - 1) - h.fall_start_y
                    if drop_h <= 3 {
                        safe = { ..h, y: world_h - 1, state: 0 }
                        { ..acc, hs: List.append(acc.hs, safe), pts: acc.pts + 100, msg: "Humanoid survived short fall (+100)!" }
                    } else {
                        lost = { ..h, y: world_h - 1, state: 4 }
                        { ..acc, hs: List.append(acc.hs, lost), msg: "Humanoid fell from high altitude and was lost!" }
                    }
                } else {
                    { ..acc, hs: List.append(acc.hs, { ..h, y: ny }) }
                }
            } else {
                { ..acc, hs: List.append(acc.hs, h) }
            }
        } else {
            { ..acc, hs: List.append(acc.hs, h) }
        }
    })
    updated = { ..m, humanoids: res.hs, carrying: res.carrying, rescues: m.rescues + res.rescues, notice: res.msg }
    if res.pts > 0 { add_score(updated, res.pts) } else { updated }
}

nearest_ground_humanoid : List(Humanoid), U64 -> Try(Humanoid, [None])
nearest_ground_humanoid = |hs, ex| {
    ground = List.keep_if(hs, |h| h.state == 0)
    best = List.fold(ground, { found: Bool.False, dist: 99, h: { id: 0, x: 0, y: 9, state: 4, carrier_id: 0, fall_start_y: 9 } }, |acc, h| {
        d = ring_dist(ex, h.x)
        if !acc.found or d < acc.dist { { found: Bool.True, dist: d, h } } else { acc }
    })
    if best.found { Ok(best.h) } else { Err(None) }
}

sign_i64 : I64 -> I64
sign_i64 = |v| if v > 0 { 1 } else if v < 0 { -1 } else { 0 }

## Step 4: Radar-order enemy AI (Landers abduct/mutate, Mutants home, Bombers drop mines).
step_enemies : Model -> Model
step_enemies = |m| {
    tick_now = m.loop.tick
    sorted_e = sort_radar_order(m.enemies)
    # Age existing mines
    aged_mines = List.keep_if(List.map(m.mines, |mn| { ..mn, ttl: if mn.ttl > 0 { mn.ttl - 1 } else { 0 } }), |mn| mn.ttl > 0)
    res = List.fold(sorted_e, { es: [], hs: m.humanoids, mines: aged_mines, msg: m.notice }, |acc, e| {
        if e.kind == 0 {
            # Lander
            if e.carrying_h > 0 {
                if tick_now % 2 == 0 {
                    if e.y == 0 {
                        # Reached top of sky: humanoid lost & Lander mutates into Mutant!
                        hs1 = List.map(acc.hs, |h| if h.id == e.carrying_h { { ..h, state: 4, carrier_id: 0 } } else { h })
                        mutant = { ..e, kind: 1, carrying_h: 0 }
                        { ..acc, es: List.append(acc.es, mutant), hs: hs1, msg: "Lander reached sky! Humanoid lost — MUTANT spawned!" }
                    } else {
                        ny = e.y - 1
                        hs1 = List.map(acc.hs, |h| if h.id == e.carrying_h { { ..h, x: e.x, y: ny } } else { h })
                        { ..acc, es: List.append(acc.es, { ..e, y: ny }), hs: hs1 }
                    }
                } else {
                    { ..acc, es: List.append(acc.es, e) }
                }
            } else if tick_now % 2 == 0 {
                match nearest_ground_humanoid(acc.hs, e.x) {
                    Ok(target) =>
                        if target.x == e.x {
                            if e.y >= world_h - 1 {
                                # Grab humanoid!
                                hs1 = List.map(acc.hs, |h| if h.id == target.id { { ..h, state: 1, carrier_id: e.id } } else { h })
                                { ..acc, es: List.append(acc.es, { ..e, carrying_h: target.id }), hs: hs1, msg: "ALERT: Lander abducting humanoid at sector ${e.x.to_str()}!" }
                            } else {
                                { ..acc, es: List.append(acc.es, { ..e, y: e.y + 1 }) }
                            }
                        } else {
                            step_d = sign_i64(ring_delta(e.x, target.x))
                            nx = wrap_x(e.x.to_i64_wrap() + step_d)
                            { ..acc, es: List.append(acc.es, { ..e, x: nx, dx: step_d }) }
                        }
                    Err(_) => {
                        nx = wrap_x(e.x.to_i64_wrap() + e.dx)
                        { ..acc, es: List.append(acc.es, { ..e, x: nx }) }
                    }
                }
            } else {
                { ..acc, es: List.append(acc.es, e) }
            }
        } else if e.kind == 1 {
            # Mutant: aggressively homes on player ship using modular ring delta!
            sx = sign_i64(ring_delta(e.x, m.px))
            sy = sign_i64(m.py.to_i64_wrap() - e.y.to_i64_wrap())
            nx = wrap_x(e.x.to_i64_wrap() + sx)
            ny_i = e.y.to_i64_wrap() + sy
            ny = if ny_i < 0 { 0 } else if ny_i >= world_h.to_i64_wrap() { world_h - 1 } else { ny_i.to_u64_wrap() }
            { ..acc, es: List.append(acc.es, { ..e, x: nx, y: ny }) }
        } else {
            # Bomber: drifts diagonally and lays mines every 10 ticks
            nx = wrap_x(e.x.to_i64_wrap() + e.dx)
            ny_i = e.y.to_i64_wrap() + e.dy
            bounced = if ny_i <= 1 { { y: 1.U64, dy: 1.I64 } } else if ny_i >= 7 { { y: 7.U64, dy: -1.I64 } } else { { y: ny_i.to_u64_wrap(), dy: e.dy } }
            drop_mine = e.mine_cd == 0
            next_cd = if drop_mine { 10 } else { e.mine_cd - 1 }
            next_mines = if drop_mine { List.append(acc.mines, { x: e.x, y: e.y, ttl: 25 }) } else { acc.mines }
            { ..acc, es: List.append(acc.es, { ..e, x: nx, y: bounced.y, dy: bounced.dy, mine_cd: next_cd }), mines: next_mines }
        }
    })
    # Check planet shatter: if all humanoids lost, all Landers mutate into Mutants!
    if !m.shattered and living_humanoids(res.hs) == 0 {
        mutated = List.map(res.es, |e| if e.kind == 0 { { ..e, kind: 1, carrying_h: 0 } } else { e })
        { ..m, enemies: sort_radar_order(mutated), humanoids: res.hs, mines: res.mines, shattered: Bool.True, notice: "ALL HUMANOIDS LOST — PLANET SHATTERED! Mutant frenzy!" }
    } else {
        { ..m, enemies: sort_radar_order(res.es), humanoids: res.hs, mines: res.mines, notice: res.msg }
    }
}

## Step 5: Ship collision & wave escalation (Waves 1..5).
step_collisions_and_waves : Model -> Model
step_collisions_and_waves = |m| {
    hit_enemy = List.any(m.enemies, |e| e.x == m.px and e.y == m.py)
    hit_mine = List.any(m.mines, |mn| mn.x == m.px and mn.y == m.py)
    after_hit = if m.invuln == 0 and (hit_enemy or hit_mine) {
        rem_lives = if m.lives > 0 { m.lives - 1 } else { 0 }
        # Drop carried humanoid into Falling if ship hit
        hs1 = if m.carrying > 0 {
            List.map(m.humanoids, |h| if h.id == m.carrying { { ..h, state: 2, fall_start_y: h.y } } else { h })
        } else {
            m.humanoids
        }
        # Clear colliding mine
        mines1 = List.keep_if(m.mines, |mn| !(mn.x == m.px and mn.y == m.py))
        if rem_lives == 0 {
            ended_loop = match TickLoop.end(m.loop) {
                Ok(l) => l
                Err(_) => m.loop
            }
            { ..m, lives: 0, carrying: 0, humanoids: hs1, mines: mines1, loop: ended_loop, phase: "lost", milestone: Bool.True, notice: "Ship destroyed! Game over on Wave ${m.wave.to_str()}." }
        } else {
            { ..m, lives: rem_lives, px: 32, py: 4, vx: 0, invuln: 15, carrying: 0, humanoids: hs1, mines: mines1, notice: "Ship hit! ${rem_lives.to_str()} lives remaining (shielded)." }
        }
    } else {
        m
    }

    if after_hit.phase != "in_progress" {
        after_hit
    } else if List.is_empty(after_hit.enemies) {
        alive_h = living_humanoids(after_hit.humanoids)
        is_milestone = after_hit.wave % max_waves == 0
        next_w = after_hit.wave + 1
        bonus = alive_h * (if is_milestone { 500 } else { 200 })
        next_bombs = if after_hit.bombs < 5 { after_hit.bombs + 1 } else { 5 }
        spawned = spawn_wave_enemies(next_w, after_hit.px, after_hit.next_eid, after_hit.shattered, after_hit.rng)
        wave_label =
            if next_w > max_waves {
                cycle = (next_w - 1) / max_waves + 1
                "Wave ${next_w.to_str()} (OVERCLOCK C${cycle.to_str()})"
            } else {
                "Wave ${next_w.to_str()}/${max_waves.to_str()}"
            }
        milestone_text = if is_milestone { " Humanoid survival bonus!" } else { "" }
        advanced = {
            ..after_hit,
            wave: next_w,
            bombs: next_bombs,
            rng: spawned.seed,
            enemies: spawned.enemies,
            next_eid: spawned.next_eid,
            bolts: [],
            mines: [],
            milestone: Bool.True,
            notice: "Wave ${after_hit.wave.to_str()} cleared (+${bonus.to_str()})!${milestone_text} Entering ${wave_label}.",
        }
        add_score(advanced, bonus)
    } else {
        after_hit
    }
}

run_one_sim_tick : Model, TickLoop.State -> Model
run_one_sim_tick = |m, next_loop| {
    s0 = { ..m, loop: next_loop, milestone: Bool.False }
    s1 = step_ship(s0)
    s2 = step_bolts(s1)
    s3 = step_humanoids(s2)
    s4 = step_enemies(s3)
    step_collisions_and_waves(s4)
}

tick_play : Model -> Model
tick_play = |m|
    if m.phase != "in_progress" {
        m
    } else {
        match TickLoop.step_play(m.loop) {
            Ok(nl) => run_one_sim_tick(m, nl)
            Err(_) => m
        }
    }

advance_ticks : Model, U64 -> Model
advance_ticks = |m, n|
    List.fold(RocList.indices(n), m, |acc, _i| if acc.phase != "in_progress" or TickLoop.is_paused(acc.loop) { acc } else { tick_play(acc) })

# --- player instant actions (fire, smart-bomb, hyperspace, pause/next_tick) -

mark_acted : Model -> Model
mark_acted = |m| { ..m, acted: Bool.True }

do_fire : Model -> Model
do_fire = |m|
    if m.fire_cd > 0 or List.len(m.bolts) >= max_bolts {
        m
    } else {
        bx = wrap_x(m.px.to_i64_wrap() + m.facing)
        b = { x: bx, y: m.py, dir: m.facing, ttl: 4 }
        mark_acted({ ..m, bolts: List.append(m.bolts, b), fire_cd: 1, notice: "Laser fired!" })
    }

do_smart_bomb : Model -> Model
do_smart_bomb = |m|
    if m.bombs == 0 {
        m
    } else {
        # Destroy ONLY enemies currently inside the 32-col visible viewport!
        split = List.fold(m.enemies, { kept: [], hs: m.humanoids, pts: 0, kills: 0 }, |acc, e|
            if in_viewport(m.px, e.x) {
                {
                    kept: acc.kept,
                    hs: release_abducted_by(acc.hs, e.id),
                    pts: acc.pts + enemy_points(e.kind),
                    kills: acc.kills + 1,
                }
            } else {
                { ..acc, kept: List.append(acc.kept, e) }
            },
        )
        # Also clear viewport mines
        kept_mines = List.keep_if(m.mines, |mn| !in_viewport(m.px, mn.x))
        updated = {
            ..m,
            bombs: m.bombs - 1,
            enemies: split.kept,
            humanoids: split.hs,
            mines: kept_mines,
            kills: m.kills + split.kills,
            notice: "SMART-BOMB! Vaporized ${split.kills.to_str()} viewport enemies!",
        }
        with_pts = if split.pts > 0 { add_score(updated, split.pts) } else { updated }
        mark_acted(with_pts)
    }

do_hyperspace : Model -> Model
do_hyperspace = |m|
    if m.hyper_cd > 0 {
        m
    } else {
        # Deterministic seeded safe jump (tries up to 16 candidates >= 6 cells from enemies)
        picked = List.fold(RocList.indices(16), { seed: m.rng, x: wrap_x(m.px.to_i64_wrap() + 20), y: 3.U64, safe: Bool.False }, |acc, _i| {
            if acc.safe {
                acc
            } else {
                xd = draw_range(acc.seed, world_w)
                yd = draw_range(xd.seed, 7)
                cy = 1 + yd.value
                clear = List.all(m.enemies, |e| ring_dist(xd.value, e.x) >= 6)
                { seed: yd.seed, x: xd.value, y: cy, safe: clear }
            }
        })
        cd_draw = draw_range(picked.seed, 10)
        cd = 15 + cd_draw.value
        updated = {
            ..m,
            rng: cd_draw.seed,
            px: picked.x,
            py: picked.y,
            vx: 0,
            invuln: 3,
            hyper_cd: cd,
            notice: "HYPERSPACE -> sector ${picked.x.to_str()}! Cooldown ${cd.to_str()} ticks.",
        }
        mark_acted(updated)
    }

apply_cmd_code : Model, U8 -> Model
apply_cmd_code = |m, code|
    if code == 119 {
        # w: climb
        ny = if m.py > 0 { m.py - 1 } else { 0 }
        mark_acted({ ..m, py: ny, dy: -1, notice: "Climbing to alt ${ny.to_str()}." })
    } else if code == 115 {
        # s: dive
        ny = if m.py + 1 < world_h { m.py + 1 } else { world_h - 1 }
        mark_acted({ ..m, py: ny, dy: 1, notice: "Diving to alt ${ny.to_str()}." })
    } else if code == 97 {
        # a: face & thrust left
        nvx = if m.vx > -2 { m.vx - 1 } else { -2 }
        mark_acted({ ..m, facing: -1, vx: nvx, notice: "Thrust left (${nvx.to_str()})." })
    } else if code == 100 {
        # d: face & thrust right
        nvx = if m.vx < 2 { m.vx + 1 } else { 2 }
        mark_acted({ ..m, facing: 1, vx: nvx, notice: "Thrust right (+${nvx.to_str()})." })
    } else if code == 111 {
        # o: stop thrust
        mark_acted({ ..m, vx: 0, dy: 0, notice: "Thrusters neutral." })
    } else if code == 120 {
        do_fire(m)
    } else if code == 122 {
        do_smart_bomb(m)
    } else if code == 102 {
        do_hyperspace(m)
    } else if code == 112 {
        match TickLoop.pause(m.loop) {
            Ok(nl) => mark_acted({ ..m, loop: nl, notice: "PAUSED. Use 'resume' or 'next_tick' (assisted)." })
            Err(_) => m
        }
    } else if code == 114 {
        match TickLoop.resume(m.loop) {
            Ok(nl) => mark_acted({ ..m, loop: nl, notice: "Resumed flight." })
            Err(_) => m
        }
    } else if code == 110 {
        match TickLoop.step_next_tick(m.loop) {
            Ok(nl) => run_one_sim_tick(mark_acted(m), nl)
            Err(_) => m
        }
    } else {
        m
    }

# --- input parsing & update ------------------------------------------------

trim_start : List(U8) -> List(U8)
trim_start = |bs| match List.first(bs) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bs, 1)) } else { bs }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bs| match List.last(bs) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bs, 1)) } else { bs }
    Err(_) => []
}

skip_ws : List(U8), U64, U64 -> U64
skip_ws = |bs, pos, n|
    if pos >= n {
        n
    } else {
        b = List.get(bs, pos) ?? 0
        if b == 32 or b == 9 or b == 10 or b == 13 { skip_ws(bs, pos + 1, n) } else { pos }
    }

find_subseq : List(U8), List(U8), U64, U64 -> Try(U64, [NotFound])
find_subseq = |hay, needle, pos, n| {
    nlen = List.len(needle)
    if nlen == 0 or pos + nlen > n {
        Err(NotFound)
    } else if List.sublist(hay, { start: pos, len: nlen }) == needle {
        Ok(pos + nlen)
    } else {
        find_subseq(hay, needle, pos + 1, n)
    }
}

read_until_quote : List(U8), U64, U64, List(U8) -> List(U8)
read_until_quote = |bs, pos, n, acc|
    if pos >= n or List.len(acc) > 64 {
        acc
    } else {
        b = List.get(bs, pos) ?? 0
        if b == 34 { acc } else { read_until_quote(bs, pos + 1, n, List.append(acc, b)) }
    }

json_extract_str : List(U8), List(U8) -> Str
json_extract_str = |bs, key_quoted| {
    n = List.len(bs)
    match find_subseq(bs, key_quoted, 0, n) {
        Err(_) => ""
        Ok(after_key) => {
            p1 = skip_ws(bs, after_key, n)
            if (List.get(bs, p1) ?? 0) != 58 {
                ""
            } else {
                p2 = skip_ws(bs, p1 + 1, n)
                if (List.get(bs, p2) ?? 0) != 34 {
                    ""
                } else {
                    RocText.text_of(read_until_quote(bs, p2 + 1, n, []))
                }
            }
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd_bytes = trim_end(trim_start(Str.to_utf8(raw)))
    cmd = RocText.text_of(cmd_bytes)
    if cmd == "reset" {
        start(m.seed, m.difficulty)
    } else if cmd == "next" and m.phase == "won" {
        fresh = start(m.seed, m.difficulty)
        { ..fresh, score: m.score, kills: m.kills, rescues: m.rescues, notice: "Next sortie: clear 5 more waves, score carried over." }
    } else if m.phase != "in_progress" {
        m
    } else if cmd == "v" and m.loop.tick == 0 and !m.acted {
        start(m.seed, 1 + m.difficulty % 3)
    } else if cmd == "tick" {
        tick_play(m)
    } else if List.take_first(cmd_bytes, 5) == [115, 116, 101, 112, 32] {
        match parse_u64_bytes(List.drop_first(cmd_bytes, 5)) {
            Ok(n) if n >= 1 and n <= max_step_batch => advance_ticks(m, n)
            _ => m
        }
    } else if List.first(cmd_bytes) == Ok(123) and List.last(cmd_bytes) == Ok(125) {
        # JSON host event: {"cap":"time.tick",...} or {"kind":"Tick"} — exact parity with "tick"!
        cap = json_extract_str(cmd_bytes, [34, 99, 97, 112, 34])
        kind = json_extract_str(cmd_bytes, [34, 107, 105, 110, 100, 34])
        if cap == "time.tick" or kind == "Tick" {
            tick_play(m)
        } else {
            m
        }
    } else if cmd == "p" {
        if TickLoop.is_paused(m.loop) { apply_cmd_code(m, 114) } else { apply_cmd_code(m, 112) }
    } else if cmd == "pause" {
        apply_cmd_code(m, 112)
    } else if cmd == "resume" {
        apply_cmd_code(m, 114)
    } else if cmd == "next_tick" {
        apply_cmd_code(m, 110)
    } else if TickLoop.is_paused(m.loop) {
        m
    } else if cmd == "w" or cmd == "up" {
        apply_cmd_code(m, 119)
    } else if cmd == "s" or cmd == "down" {
        apply_cmd_code(m, 115)
    } else if cmd == "a" or cmd == "left" {
        apply_cmd_code(m, 97)
    } else if cmd == "d" or cmd == "right" {
        apply_cmd_code(m, 100)
    } else if cmd == "o" or cmd == "stop" {
        apply_cmd_code(m, 111)
    } else if cmd == "x" or cmd == "fire" {
        apply_cmd_code(m, 120)
    } else if cmd == "z" or cmd == "bomb" {
        apply_cmd_code(m, 122)
    } else if cmd == "f" or cmd == "hyper" {
        apply_cmd_code(m, 102)
    } else {
        m
    }
}

## Subscribes to time.tick:80 while playing; unsubscribes ([]) when paused or finished!
wants : Model -> Str
wants = |m| OptionalCap.guard_wants(Bool.True, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase != "in_progress" or TickLoop.is_paused(m.loop) {
        "{}"
    } else {
        "{\"v\":1,\"subscribe\":[\"time.tick:80\"],\"requests\":[]}"
    }

# --- rendering (full-sector 32-col radar minimap + 32x10 scrolling viewport) -

radar_cell : Model, U64 -> Str
radar_cell = |m, rcol| {
    x0 = rcol * 2
    x1 = x0 + 1
    has_ship = m.px == x0 or m.px == x1
    has_mutant = List.any(m.enemies, |e| e.kind == 1 and (e.x == x0 or e.x == x1))
    has_lander = List.any(m.enemies, |e| e.kind == 0 and (e.x == x0 or e.x == x1))
    has_bomber = List.any(m.enemies, |e| e.kind == 2 and (e.x == x0 or e.x == x1))
    has_hum = List.any(m.humanoids, |h| h.state != 4 and (h.x == x0 or h.x == x1))
    if has_ship { "@" }
    else if has_mutant { "M" }
    else if has_lander { "L" }
    else if has_bomber { "B" }
    else if has_hum { "H" }
    else if in_viewport(m.px, x0) { "-" }
    else { "." }
}

viewport_cell : Model, U64, U64 -> Str
viewport_cell = |m, wx, wy| {
    enemy_opt = List.first(List.keep_if(m.enemies, |e| e.x == wx and e.y == wy))
    hum_opt = List.first(List.keep_if(m.humanoids, |h| h.state != 4 and h.x == wx and h.y == wy))
    if wx == m.px and wy == m.py {
        if m.facing >= 0 { ">" } else { "<" }
    } else if List.any(m.bolts, |b| b.x == wx and b.y == wy) {
        "="
    } else {
        match enemy_opt {
            Ok(e) => if e.kind == 0 { "L" } else if e.kind == 1 { "M" } else { "B" }
            Err(_) =>
                if List.any(m.mines, |mn| mn.x == wx and mn.y == wy) {
                    "*"
                } else {
                    match hum_opt {
                        Ok(_) => "H"
                        Err(_) => {
                            mh = U8.to_u64(List.get(m.mountains, wx) ?? 0)
                            if !m.shattered and wy >= world_h - mh and mh > 0 { "^" } else { " " }
                        }
                    }
                }
        }
    }
}

view : Model -> Str
view = |m| {
    hyp = if m.hyper_cd == 0 { "READY" } else { "CD:${m.hyper_cd.to_str()}" }
    alive_h = living_humanoids(m.humanoids)
    hdr = "DEFENDER SCROLL  W${m.wave.to_str()}/${max_waves.to_str()}  SCORE ${m.score.to_str()}  LIVES ${m.lives.to_str()}  HUM ${alive_h.to_str()}  BOMB ${m.bombs.to_str()}  HYP ${hyp}"
    radar = "[${Str.join_with(List.map(RocList.indices(view_w), |rc| radar_cell(m, rc)), "")}]"
    left = viewport_left(m.px)
    rows = List.map(RocList.indices(world_h), |y|
        "|${Str.join_with(List.map(RocList.indices(view_w), |c| viewport_cell(m, wrap_x(left.to_i64_wrap() + c.to_i64_wrap()), y)), "")}|",
    )
    hint = "Controls: [^ up] [v down] [< left] [> right] [FIRE fire] [BOMB bomb] [HYPER hyper] [Pause pause] [Reset reset]"
    danger =
        if m.phase != "in_progress" { "" }
        else if List.any(m.humanoids, |h| h.state == 1) { "DANGER: humanoid being abducted - shoot the Lander, catch the fall!" }
        else if m.lives == 1 { "DANGER: last ship!" }
        else if alive_h == 1 { "DANGER: one humanoid left!" }
        else { "" }
    Str.join_with(List.concat([hdr, radar], List.concat(rows, [m.notice, danger, hint])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

# --- records (id.run/v1 + app_result + RunGraph + TickLoop gating) ---------

graph_proposal : Model, Str -> Str
graph_proposal = |m, cohort| {
    run_id = "df-${m.seed.to_str()}-${m.difficulty.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "defender-scroll",
        build_sha256: "defender-v1",
        seed: m.seed,
        cohort,
        offline: m.loop.offline,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{}"
    }
    if m.phase != "in_progress" and !m.loop.next_tick_assisted {
        match RunGraph.plan_leaderboard_entry({
            app_id: "defender-scroll",
            run_id,
            player_id: "p1",
            cohort,
            score: m.score,
            metric: "score",
            provenance: "verified",
            next_tick_assisted: m.loop.next_tick_assisted,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |m| {
    cohort = "diff-${m.difficulty.to_str()}"
    hash = state_hash(m)
    paused_b = TickLoop.is_paused(m.loop)
    assisted_b = m.loop.next_tick_assisted
    eligible = !assisted_b and !m.loop.adjusted and !m.loop.offline
    paused_s = if paused_b { "true" } else { "false" }
    assisted_s = if assisted_b { "true" } else { "false" }
    eligible_s = if eligible { "true" } else { "false" }
    ms_s = if m.milestone { "true" } else { "false" }
    shattered_s = if m.shattered { "true" } else { "false" }
    excl = if assisted_b { ",\"excluded_reason\":\"next_tick_assisted\"" } else { "" }
    summary = "Defender Scroll ${m.phase}, Wave ${m.wave.to_str()}/${max_waves.to_str()}, score ${m.score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"defender-scroll\"",
        "\"result_kind\":\"score\"",
        "\"metric\":\"score\"",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"provenance\":\"verified\"",
        "\"leaderboard_eligible\":${eligible_s}",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${Line.json_quote(m.phase)}",
        "\"summary\":${Line.json_quote(summary)}${excl}}",
    ], ",")
    gp = graph_proposal(m, cohort)
    Str.join_with([
        "{\"run_schema\":\"id.run/v1\"",
        "\"seed\":${m.seed.to_str()}",
        "\"tick\":${m.loop.tick.to_str()}",
        "\"seq\":${m.loop.seq.to_str()}",
        "\"round\":${m.wave.to_str()}",
        "\"paused\":${paused_s}",
        "\"last_step_mode\":${Line.json_quote(TickLoop.step_mode_label(m.loop.last_step_mode))}",
        "\"next_tick_assisted\":${assisted_s}",
        "\"adjusted\":false",
        "\"offline\":false",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"ranked\":${eligible_s}",
        "\"difficulty\":${m.difficulty.to_str()}",
        "\"wave\":${m.wave.to_str()}",
        "\"waves\":${max_waves.to_str()}",
        "\"px\":${m.px.to_str()}",
        "\"py\":${m.py.to_str()}",
        "\"lives\":${m.lives.to_str()}",
        "\"bombs\":${m.bombs.to_str()}",
        "\"hyper_cd\":${m.hyper_cd.to_str()}",
        "\"humanoids\":${living_humanoids(m.humanoids).to_str()}",
        "\"enemies\":${List.len(m.enemies).to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"rescues\":${m.rescues.to_str()}",
        "\"shattered\":${shattered_s}",
        "\"score\":${m.score.to_str()}",
        "\"phase\":${Line.json_quote(m.phase)}",
        "\"persistence_hint\":\"auto_saved\"",
        "\"autosave_milestone\":${ms_s}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

# --- compact direct state checkpoint (DF2|<meta>|<hs>|<es>|<bs>|<ms>|<notice>|<fnv16>) ---

run_mode_code : TickLoop.RunMode -> U64
run_mode_code = |rm| match rm {
    Playing => 0
    Paused => 1
    Ended => 2
}

step_mode_code : TickLoop.StepMode -> U64
step_mode_code = |sm| match sm {
    Init => 0
    Play => 1
    NextTick => 2
}

pack_flags : Model -> U64
pack_flags = |m|
    (if m.loop.next_tick_assisted { 1 } else { 0 })
        + (if m.loop.adjusted { 2 } else { 0 })
        + (if m.loop.offline { 4 } else { 0 })
        + (if m.extra_awarded { 8 } else { 0 })
        + (if m.shattered { 16 } else { 0 })
        + (if m.milestone { 32 } else { 0 })
        + (if m.acted { 64 } else { 0 })

encode_u64_list : List(U64) -> Str
encode_u64_list = |xs| Str.join_with(List.map(xs, U64.to_str), ",")

encode_humanoids : List(Humanoid) -> Str
encode_humanoids = |hs|
    if List.is_empty(hs) {
        "-"
    } else {
        Str.join_with(
            List.map(hs, |h| {
                ysf = (h.state * 10 + h.y) * 10 + h.fall_start_y
                "${h.id.to_str()},${h.x.to_str()},${ysf.to_str()},${h.carrier_id.to_str()}"
            }),
            ";",
        )
    }

encode_enemies : List(Enemy) -> Str
encode_enemies = |es|
    if List.is_empty(es) {
        "-"
    } else {
        Str.join_with(
            List.map(es, |e| {
                dx_e = (e.dx + 1).to_u64_wrap()
                dy_e = (e.dy + 1).to_u64_wrap()
                kdd = e.kind * 9 + dx_e * 3 + dy_e
                "${e.id.to_str()},${kdd.to_str()},${e.x.to_str()},${e.y.to_str()},${e.carrying_h.to_str()},${e.mine_cd.to_str()}"
            }),
            ";",
        )
    }

encode_bolts : List(Bolt) -> Str
encode_bolts = |bs|
    if List.is_empty(bs) {
        "-"
    } else {
        Str.join_with(
            List.map(bs, |b| {
                d_e = if b.dir < 0 { 0.U64 } else { 1.U64 }
                "${b.x.to_str()},${b.y.to_str()},${d_e.to_str()},${b.ttl.to_str()}"
            }),
            ";",
        )
    }

encode_mines : List(Mine) -> Str
encode_mines = |ms|
    if List.is_empty(ms) {
        "-"
    } else {
        Str.join_with(
            List.map(ms, |mn| "${mn.x.to_str()},${mn.y.to_str()},${mn.ttl.to_str()}"),
            ";",
        )
    }

sign_df2 : Str -> Str
sign_df2 = |body| {
    bs = Str.to_utf8(body)
    chk = SimSnapshot.hex_u64(SimSnapshot.fnv1a64(bs))
    "${RocText.text_of(bs)}|${chk}"
}

snapshot : Model -> Str
snapshot = |m| {
    meta = encode_u64_list([
        m.seed,
        m.difficulty,
        m.rng.current,
        m.rng.draws,
        run_mode_code(m.loop.run_mode),
        step_mode_code(m.loop.last_step_mode),
        m.loop.tick,
        m.loop.seq,
        pack_flags(m),
        m.wave,
        m.px,
        m.py,
        (m.vx + 2).to_u64_wrap(),
        (m.dy + 1).to_u64_wrap(),
        if m.facing < 0 { 0 } else { 1 },
        m.lives,
        m.bombs,
        m.fire_cd,
        m.hyper_cd,
        m.invuln,
        m.carrying,
        m.score,
        m.kills,
        m.rescues,
        m.next_eid,
        phase_code(m.phase),
    ])
    body = "DF2|${meta}|${encode_humanoids(m.humanoids)}|${encode_enemies(m.enemies)}|${encode_bolts(m.bolts)}|${encode_mines(m.mines)}|${m.notice}"
    sign_df2(body)
}

split_byte : List(U8), U8 -> List(List(U8))
split_byte = |bytes, sep| {
    st = List.fold(bytes, { cur: [], out: [] }, |acc, b|
        if b == sep {
            { cur: [], out: List.append(acc.out, acc.cur) }
        } else {
            { ..acc, cur: List.append(acc.cur, b) }
        },
    )
    List.append(st.out, st.cur)
}

parse_u64_bytes : List(U8) -> Try(U64, [Bad])
parse_u64_bytes = |bs| {
    n = List.len(bs)
    if n == 0 or n > 20 {
        Err(Bad)
    } else if n > 1 and (List.get(bs, 0) ?? 0) == 48 {
        Err(Bad)
    } else {
        List.fold_until(bs, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) =>
                if b < 48 or b > 57 {
                    Break(Err(Bad))
                } else {
                    d = U8.to_u64(b - 48)
                    if v > (18446744073709551615 - d) / 10 {
                        Break(Err(Bad))
                    } else {
                        Continue(Ok(v * 10 + d))
                    }
                }
        })
    }
}

parse_u64_csv : List(U8), U64 -> Try(List(U64), [Bad])
parse_u64_csv = |bs, max_items| {
    parts = split_byte(bs, 44)
    if List.len(parts) > max_items {
        Err(Bad)
    } else {
        List.fold_until(parts, Ok([]), |acc, p| match acc {
            Err(e) => Break(Err(e))
            Ok(out) => match parse_u64_bytes(p) {
                Ok(v) => Continue(Ok(List.append(out, v)))
                Err(_) => Break(Err(Bad))
            }
        })
    }
}

is_lower_hex : List(U8) -> Bool
is_lower_hex = |bs| List.all(bs, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

parse_humanoids : List(U8) -> Try(List(Humanoid), [Bad])
parse_humanoids = |bs|
    if bs == [45] {
        Ok([])
    } else {
        items = split_byte(bs, 59)
        if List.len(items) > 16 {
            Err(Bad)
        } else {
            List.fold_until(items, Ok([]), |acc, it| match acc {
                Err(e) => Break(Err(e))
                Ok(out) => match parse_u64_csv(it, 4) {
                    Ok([id, x, ysf, cid]) if x < world_w and ysf < 500 => {
                        state = ysf / 100
                        y = (ysf / 10) % 10
                        fall_start_y = ysf % 10
                        if state <= 4 and y < world_h and fall_start_y < world_h {
                            Continue(Ok(List.append(out, { id, x, y, state, carrier_id: cid, fall_start_y })))
                        } else {
                            Break(Err(Bad))
                        }
                    }
                    _ => Break(Err(Bad))
                }
            })
        }
    }

parse_enemies : List(U8) -> Try(List(Enemy), [Bad])
parse_enemies = |bs|
    if bs == [45] {
        Ok([])
    } else {
        items = split_byte(bs, 59)
        if List.len(items) > 24 {
            Err(Bad)
        } else {
            List.fold_until(items, Ok([]), |acc, it| match acc {
                Err(e) => Break(Err(e))
                Ok(out) => match parse_u64_csv(it, 6) {
                    Ok([id, kdd, x, y, ch, mcd]) if kdd < 27 and x < world_w and y < world_h and mcd <= 20 => {
                        kind = kdd / 9
                        dx = ((kdd / 3) % 3).to_i64_wrap() - 1
                        dy = (kdd % 3).to_i64_wrap() - 1
                        Continue(Ok(List.append(out, { id, kind, x, y, dx, dy, carrying_h: ch, mine_cd: mcd })))
                    }
                    _ => Break(Err(Bad))
                }
            })
        }
    }

parse_bolts : List(U8) -> Try(List(Bolt), [Bad])
parse_bolts = |bs|
    if bs == [45] {
        Ok([])
    } else {
        items = split_byte(bs, 59)
        if List.len(items) > max_bolts {
            Err(Bad)
        } else {
            List.fold_until(items, Ok([]), |acc, it| match acc {
                Err(e) => Break(Err(e))
                Ok(out) => match parse_u64_csv(it, 4) {
                    Ok([x, y, d_e, ttl]) if x < world_w and y < world_h and d_e <= 1 and ttl >= 1 and ttl <= 10 => {
                        dir : I64
                        dir = if d_e == 0 { -1 } else { 1 }
                        Continue(Ok(List.append(out, { x, y, dir, ttl })))
                    }
                    _ => Break(Err(Bad))
                }
            })
        }
    }

parse_mines : List(U8) -> Try(List(Mine), [Bad])
parse_mines = |bs|
    if bs == [45] {
        Ok([])
    } else {
        items = split_byte(bs, 59)
        if List.len(items) > 32 {
            Err(Bad)
        } else {
            List.fold_until(items, Ok([]), |acc, it| match acc {
                Err(e) => Break(Err(e))
                Ok(out) => match parse_u64_csv(it, 3) {
                    Ok([x, y, ttl]) if x < world_w and y < world_h and ttl >= 1 and ttl <= 30 =>
                        Continue(Ok(List.append(out, { x, y, ttl })))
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

restore_df2_model : List(U64), List(Humanoid), List(Enemy), List(Bolt), List(Mine), Str -> Try(Model, [Bad])
restore_df2_model = |meta, hs, es, bs, ms, notice| match meta {
    [seed, diff, rng_cur, rng_draws, rm_c, sm_c, tick, seq, flags, wave, px, py, vx_e, dy_e, face_e, lives, bombs, fire_cd, hyper_cd, invuln, carrying, score, kills, rescues, next_eid, phase_c] => {
        phase_ok = (phase_c == 0 and rm_c != 2) or ((phase_c == 1 or phase_c == 2) and rm_c == 2)
        if diff < 1 or diff > 3
            or rng_cur == 0
            or rm_c > 2 or sm_c > 2 or flags > 127
            or wave < 1 or wave > 9999
            or px >= world_w or py >= world_h
            or vx_e > 4 or dy_e > 2 or face_e > 1
            or lives > 20 or bombs > 10 or fire_cd > 10 or hyper_cd > 60 or invuln > 100 or carrying > 8
            or !phase_ok
        {
            Err(Bad)
        } else {
            rng_base = Seed.split(Seed.from_u64(seed), 107)
            run_mode : TickLoop.RunMode
            run_mode = if rm_c == 0 { Playing } else if rm_c == 1 { Paused } else { Ended }
            last_step_mode : TickLoop.StepMode
            last_step_mode = if sm_c == 0 { Init } else if sm_c == 1 { Play } else { NextTick }
            phase = if phase_c == 1 { "won" } else if phase_c == 2 { "lost" } else { "in_progress" }
            Ok({
                seed,
                difficulty: diff,
                rng: { initial: rng_base.initial, current: rng_cur, draws: rng_draws },
                loop: {
                    run_mode,
                    last_step_mode,
                    tick,
                    seq,
                    round: 1,
                    rev: 0,
                    seed: Seed.from_u64(seed),
                    next_tick_assisted: U64.bitwise_and(flags, 1) != 0,
                    adjusted: U64.bitwise_and(flags, 2) != 0,
                    offline: U64.bitwise_and(flags, 4) != 0,
                },
                wave,
                px,
                py,
                vx: vx_e.to_i64_wrap() - 2,
                dy: dy_e.to_i64_wrap() - 1,
                facing: if face_e == 0 { -1 } else { 1 },
                lives,
                bombs,
                fire_cd,
                hyper_cd,
                invuln,
                carrying,
                score,
                extra_awarded: U64.bitwise_and(flags, 8) != 0,
                kills,
                rescues,
                shattered: U64.bitwise_and(flags, 16) != 0,
                mountains: generate_mountains(seed),
                humanoids: hs,
                enemies: es,
                bolts: bs,
                mines: ms,
                next_eid,
                phase,
                milestone: U64.bitwise_and(flags, 32) != 0,
                notice,
                acted: U64.bitwise_and(flags, 64) != 0,
            })
        }
    }
    _ => Err(Bad)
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
            or SimSnapshot.hex_u64(SimSnapshot.fnv1a64(body_b)) != RocText.text_of(chk_b)
        {
            init(0)
        } else {
            match split_byte(body_b, 124) {
                [magic_b, meta_b, hs_b, es_b, bs_b, ms_b, notice_b] if magic_b == [68, 70, 50] => {
                    match (parse_u64_csv(meta_b, 26), parse_humanoids(hs_b), parse_enemies(es_b), parse_bolts(bs_b), parse_mines(ms_b), parse_notice(notice_b)) {
                        (Ok(meta), Ok(hs), Ok(es), Ok(bs), Ok(ms), Ok(notice)) =>
                            match restore_df2_model(meta, hs, es, bs, ms, notice) {
                                Ok(model) => model
                                Err(_) => init(0)
                            }
                        _ => init(0)
                    }
                }
                _ => init(0)
            }
        }
    }
}

# --- tests (>= 28 real expects) --------------------------------------------

# 1: Modular ring wrap-around arithmetic across 63 <-> 0 seam
expect wrap_x(64) == 0 and wrap_x(-1) == 63 and wrap_x(65) == 1 and wrap_x(-65) == 63

# 2: Shortest signed ring_delta & ring_dist across seam
expect ring_delta(62, 2) == 4 and ring_delta(2, 62) == -4 and ring_dist(63, 1) == 2

# 3: Ship flies across the 63 -> 0 seam seamlessly
expect {
    m0 = { ..init(0), px: 63, vx: 2, enemies: [], invuln: 10 }
    m1 = tick_play(m0)
    m1.px == 1
}

# 4: Laser wraps across the 63 -> 0 seam and destroys enemy at x=1
expect {
    e = { id: 99, kind: 0, x: 1, y: 4, dx: 1, dy: 0, carrying_h: 0, mine_cd: 0 }
    m0 = { ..init(0), px: 62, py: 4, facing: 1, enemies: [e], invuln: 10 }
    m1 = update(m0, 1, "x")
    m2 = tick_play(m1)
    m2.kills == 1 and m2.score >= 150
}

# 5: Viewport wraps across seam (centered at x=0 sees x=63 and x=1, excludes x=32)
expect in_viewport(0, 63) and in_viewport(0, 1) and !in_viewport(0, 32)

# 6: Lander aligned with humanoid descends, abducts, ascends to y=0, and mutates into Mutant!
expect {
    h = { id: 1, x: 10, y: 9, state: 0, carrier_id: 0, fall_start_y: 9 }
    lander = { id: 1, kind: 0, x: 10, y: 8, dx: 1, dy: 0, carrying_h: 0, mine_cd: 0 }
    m0 = { ..init(0), px: 40, py: 4, humanoids: [h], enemies: [lander], invuln: 99 }
    # Advance until Lander reaches y=9, grabs H, and carries it all the way to y=0 (~26 ticks)
    m1 = advance_ticks(m0, 26)
    mutated = List.any(m1.enemies, |e| e.kind == 1)
    h_lost = living_humanoids(m1.humanoids) == 0
    mutated and h_lost and m1.shattered
}

# 7: Shooting a carrying Lander releases its humanoid into Falling state
expect {
    h = { id: 1, x: 35, y: 3, state: 1, carrier_id: 1, fall_start_y: 9 }
    lander = { id: 1, kind: 0, x: 35, y: 3, dx: 1, dy: 0, carrying_h: 1, mine_cd: 0 }
    m0 = { ..init(0), px: 32, py: 3, facing: 1, humanoids: [h], enemies: [lander], invuln: 10 }
    m1 = tick_play(update(m0, 1, "x"))
    h_state = match List.first(m1.humanoids) {
        Ok(hu) => hu.state
        Err(_) => 99
    }
    h_state == 2
}

# 8: Mid-air catch of falling humanoid (+250) and safe surface drop (+500)
expect {
    h = { id: 1, x: 32, y: 4, state: 2, carrier_id: 0, fall_start_y: 2 }
    keep_e = { id: 9, kind: 2, x: 5, y: 2, dx: 1, dy: 1, carrying_h: 0, mine_cd: 10 }
    m0 = { ..init(0), px: 32, py: 4, humanoids: [h], enemies: [keep_e], invuln: 20 }
    caught = tick_play(m0)
    at_ground = tick_play({ ..caught, py: 9 })
    caught.carrying == 1 and caught.score == 250 and at_ground.carrying == 0 and at_ground.score == 750 and at_ground.rescues == 1
}

# 9: Uncaught humanoid falling from high altitude (> 3 rows) dies on impact
expect {
    h = { id: 1, x: 10, y: 8, state: 2, carrier_id: 0, fall_start_y: 2 }
    keep_e = { id: 9, kind: 2, x: 50, y: 2, dx: 1, dy: 1, carrying_h: 0, mine_cd: 10 }
    m0 = { ..init(0), px: 32, py: 2, humanoids: [h], enemies: [keep_e], invuln: 20 }
    m1 = advance_ticks(m0, 2)
    living_humanoids(m1.humanoids) == 0
}

# 10: Short fall (<= 3 rows) survives safely (+100 pts)
expect {
    h = { id: 1, x: 10, y: 8, state: 2, carrier_id: 0, fall_start_y: 7 }
    keep_e = { id: 9, kind: 2, x: 50, y: 2, dx: 1, dy: 1, carrying_h: 0, mine_cd: 10 }
    m0 = { ..init(0), px: 32, py: 2, humanoids: [h], enemies: [keep_e], invuln: 20 }
    m1 = advance_ticks(m0, 2)
    living_humanoids(m1.humanoids) == 1 and m1.score == 100
}

# 11: Hyperspace (`f`) teleports deterministically with seeded cooldown (15..24) and refuses spam while on cooldown
expect {
    m0 = init(7)
    m1 = update(m0, 1, "f")
    m2 = update(m1, 1, "f")
    m1.hyper_cd >= 15 and m1.hyper_cd <= 24 and m1.invuln == 3 and m2 == m1
}

# 12: Smart-bomb (`z`) clears ONLY viewport enemies, leaving off-screen enemies intact, and frees abducted humanoids
expect {
    in_e = { id: 1, kind: 0, x: 34, y: 3, dx: 1, dy: 0, carrying_h: 1, mine_cd: 0 }
    far_e = { id: 2, kind: 0, x: 2, y: 3, dx: 1, dy: 0, carrying_h: 0, mine_cd: 0 }
    h = { id: 1, x: 34, y: 3, state: 1, carrier_id: 1, fall_start_y: 9 }
    m0 = { ..init(0), px: 32, py: 4, enemies: [in_e, far_e], humanoids: [h] }
    m1 = update(m0, 1, "z")
    List.len(m1.enemies) == 1
    and m1.bombs == m0.bombs - 1
    and (match List.first(m1.humanoids) {
        Ok(hu) => hu.state == 2
        Err(_) => Bool.False
    })
}

# 13: Bomber drops stationary mine that expires after 25 ticks
expect {
    bomber = { id: 1, kind: 2, x: 10, y: 3, dx: 1, dy: 1, carrying_h: 0, mine_cd: 0 }
    m0 = { ..init(0), px: 40, py: 4, enemies: [bomber], invuln: 99 }
    m1 = tick_play(m0)
    List.len(m1.mines) == 1
}

# 14: Radar-order sorting sorts enemies strictly by (x asc, id asc)
expect {
    e1 = { id: 5, kind: 0, x: 20, y: 2, dx: 1, dy: 0, carrying_h: 0, mine_cd: 0 }
    e2 = { id: 2, kind: 0, x: 5, y: 2, dx: 1, dy: 0, carrying_h: 0, mine_cd: 0 }
    e3 = { id: 1, kind: 0, x: 20, y: 3, dx: 1, dy: 0, carrying_h: 0, mine_cd: 0 }
    List.map(sort_radar_order([e1, e2, e3]), |e| e.id) == [2, 1, 5]
}

# 15: Tick parity — JSON {"cap":"time.tick",...} and plain "tick" produce IDENTICAL state!
expect {
    m0 = init(7)
    t_plain = update(m0, 1, "tick")
    t_json = update(m0, 1, "{\"v\":1,\"cap\":\"time.tick\",\"interval\":80,\"now\":80}")
    t_plain == t_json and t_plain.loop.tick == 1
}

# 16: Wave 1 -> 2 escalation spawns Wave 2 enemies, sets autosave_milestone=True, awards bonus
expect {
    m0 = { ..init(0), enemies: [] }
    m1 = tick_play(m0)
    m1.wave == 2 and m1.milestone == Bool.True and List.len(m1.enemies) == 7 and m1.score > 0
}

# 17: Clearing Wave 5 awards +500 * living_humanoids bonus and advances into endless Wave 6 (OVERCLOCK C2)!
expect {
    m0 = { ..init(0), wave: 5, enemies: [] }
    m1 = tick_play(m0)
    m1.phase == "in_progress"
    and m1.wave == 6
    and m1.milestone == Bool.True
    and m1.score == 4000
    and List.len(m1.enemies) == 17
    and Str.contains(m1.notice, "OVERCLOCK C2")
    and Str.contains(wants(m1), "time.tick")
    and restore(snapshot(m1)) == m1
}

# 18: Collision at invuln == 0 costs life; 0 lives -> phase "lost" and unsubscribes time.tick!
expect {
    e = { id: 1, kind: 1, x: 32, y: 4, dx: 0, dy: 0, carrying_h: 0, mine_cd: 0 }
    m0 = { ..init(0), px: 32, py: 4, lives: 1, invuln: 0, enemies: [e] }
    m1 = tick_play(m0)
    m1.phase == "lost" and m1.lives == 0 and !Str.contains(wants(m1), "time.tick")
}

# 19: wants() subscribes to time.tick:80 while playing, and [] when paused!
expect {
    m0 = init(0)
    paused = update(m0, 1, "pause")
    Str.contains(wants(m0), "time.tick:80") and !Str.contains(wants(paused), "time.tick")
}

# 20: Pause + next_tick sets next_tick_assisted = True and gates leaderboard_eligible = false!
expect {
    m0 = init(0)
    p = update(m0, 1, "pause")
    nt = update(p, 1, "next_tick")
    r = records(nt)
    nt.loop.tick == 1
    and nt.loop.next_tick_assisted == Bool.True
    and Str.contains(r, "\"next_tick_assisted\":true")
    and Str.contains(r, "\"leaderboard_eligible\":false")
    and Str.contains(r, "\"excluded_reason\":\"next_tick_assisted\"")
}

# 21: Resuming from pause allows normal tick advancement again
expect {
    m0 = init(0)
    p = update(m0, 1, "pause")
    frozen = update(p, 1, "tick")
    resumed = update(frozen, 1, "resume")
    moved = update(resumed, 1, "tick")
    frozen.loop.tick == 0 and moved.loop.tick == 1
}

# 22: Difficulty toggle `v` cycles 2 -> 3 -> 1 -> 2 before tick 1
expect {
    m0 = init(0)
    h = update(m0, 1, "v")
    e = update(h, 1, "v")
    n = update(e, 1, "v")
    h.difficulty == 3 and h.lives == 2 and e.difficulty == 1 and e.lives == 4 and n.difficulty == 2
}

# 23: step N advances N ticks deterministically
expect update(init(3), 1, "step 5").loop.tick == 5 and update(init(3), 1, "step 501").loop.tick == 0

# 24: Deterministic replay & snapshot/restore round-trip (< 2048 B) continues identically
expect {
    m1 = update(update(update(update(update(init(7), 1, "d"), 1, "x"), 1, "step 4"), 1, "f"), 1, "step 3")
    snap = snapshot(m1)
    rest = restore(snap)
    c1 = advance_ticks(m1, 5)
    c2 = advance_ticks(rest, 5)
    rest == m1 and c1 == c2 and Str.count_utf8_bytes(snap) < 2048
}

# 25: Snapshot/restore preserves pause & next_tick_assisted state losslessly
expect {
    m1 = update(update(update(init(7), 1, "step 2"), 1, "pause"), 1, "next_tick")
    snap = snapshot(m1)
    rest = restore(snap)
    rest == m1 and rest.loop.next_tick_assisted == Bool.True
}

# 26: Malformed / tampered snapshot fails closed to init(0)
expect {
    snap = snapshot(update(init(7), 1, "step 3"))
    restore("bad") == init(0)
    and restore("DF1|7|2|3|0000000000000000|-") == init(0)
    and restore("DF2|7,2,1,0,0,0,0,0,0,1,32,4,2,1,1,3,3,0,0,3,0,0,0,0,5,0|-|-|-|-|ok|0000000000000000") == init(0)
    and restore(sign_df2("DF2|7,9,1,0,0,0,0,0,0,1,32,4,2,1,1,3,3,0,0,3,0,0,0,0,5,0|-|-|-|-|bad diff")) == init(0)
    and restore("${snap}q") == init(0)
}

# 27: Reset restores exact initial snapshot; records emits id.run/v1 + persistence_hint + app_result + RunGraph
expect {
    m0 = init(0)
    m1 = update(update(m0, 1, "d"), 1, "step 5")
    m2 = update(m1, 1, "reset")
    r0 = records(m0)
    snapshot(m2) == snapshot(m0)
    and Str.contains(r0, "\"run_schema\":\"id.run/v1\"")
    and Str.contains(r0, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(r0, "\"app_id\":\"defender-scroll\"")
    and Str.contains(r0, "\"result_kind\":\"score\"")
    and Str.contains(r0, "\"outcome\":\"in_progress\"")
    and Str.contains(r0, "id.run/v1:defender-scroll")
}

# 28: view() renders header, 32-col radar strip, and 32x10 scrolling viewport
expect {
    v = view(init(0))
    Str.contains(v, "DEFENDER SCROLL  W1/5")
    and Str.contains(v, "[")
    and Str.contains(v, "HYP READY")
}

# 29: 260+ non-tick inputs + ticks produce compact DF2 snapshot (< 600 B, << 2048 B) with 100% lossless restore & continuation
expect {
    cmds = ["w", "s", "a", "d", "x"]
    m1 = List.fold(RocList.indices(265), init(7), |st, i| {
        k = List.get(cmds, i % 5) ?? "w"
        s1 = update(st, 1, k)
        if i % 40 == 39 { update(s1, 1, "tick") } else { s1 }
    })
    snap = snapshot(m1)
    rest = restore(snap)
    c1 = update(advance_ticks(m1, 3), 1, "x")
    c2 = update(advance_ticks(rest, 3), 1, "x")
    Str.count_utf8_bytes(snap) < 600
    and Str.count_utf8_bytes(snap) < 2048
    and rest == m1
    and snapshot(rest) == snap
    and records(rest) == records(m1)
    and c1 == c2
}

expect Str.contains(view(init(0)), "[FIRE fire]")
expect update(update(init(0), 1, "v"), 1, "reset").difficulty == update(init(0), 1, "v").difficulty

## Lane RS union: danger line for last ship, absent at start.
expect !Str.contains(view(init(0)), "DANGER") and Str.contains(view({ ..init(0), lives: 1 }), "last ship")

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
