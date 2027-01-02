import lib.RocNum
import lib.RocText
import lib.Line
import lib.Viewer
import live.Seed
import sim.SimSnapshot
import hidden.HiddenView
import graph.RunGraph
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

## Sonar Hunt (#26106): dual-mode submarine warfare on a 12x10 seeded ocean
## with thermal ridges (^).
##
## Mode 0 (Solo Hunt — default): hidden enemy submarine follows a pure
## deterministic patrol sub_pos(seed, ridges, tick). Issue active sonar pings
## for range bands (DIRECT/HOT/WARM/COOL/COLD + [THERMAL]), listen on passive
## hydrophone for quadrant bearings, and drop 14 depth charges within 24 turns.
##
## Mode 1 (2-Player LAN/Hosted Ping Duel): two 3-HP subs (p1, p2) with
## players seat binding + deterministic Tactical AI takeover, active ping
## sector exposure, decoys, Viewer + HiddenView.own_only zero-leak projection,
## salted commitment hashes, and post-match verified reveal.

Point : { x : U64, y : U64 }

Sub : {
    x : U64,
    y : U64,
    init_x : U64,
    init_y : U64,
    salt : U64,
    commit : Str,
    hp : U64,
    torpedoes : U64,
    decoys_left : U64,
    decoys : List(U64),
    last_ping : U64,
}

Model : {
    local_only : Bool,
    seed : U64,
    mode : U64,
    difficulty : U64,
    ticks : U64,
    seq : U64,
    ridges : List(U8),
    cx : U64,
    cy : U64,
    charges : U64,
    solo_hp : U64,
    solo_pings : List(U64),
    solo_blasts : List(U64),
    solo_last_band : Str,
    solo_bearing : Str,
    hints : U64,
    undos : U64,
    p1 : Sub,
    p2 : Sub,
    turn : U64,
    p1_pid : U64,
    p2_pid : U64,
    viewer_id : U64,
    blasts : List(U64),
    revealed : Bool,
    reveal_ok : Bool,
    phase : Str,
    milestone : Bool,
    notice : Str,
    tape : List(U8),
    wave : U64,
    banked : U64,
    endless : Bool,
    refused_caps : List(Str),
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

# --- constants -------------------------------------------------------------

grid_w : U64
grid_w = 12

grid_h : U64
grid_h = 10

grid_cells : U64
grid_cells = 120

no_cell : U64
no_cell = 999

solo_max_charges : U64
solo_max_charges = 14

solo_max_turns : U64
solo_max_turns = 24

duel_max_turns : U64
duel_max_turns = 40

max_tape_bytes : U64
max_tape_bytes = 1200

max_hints : U64
max_hints = 3

max_undos : U64
max_undos = 3

## Difficulty is real, not cosmetic (diff 2 keeps the legacy 14 charges /
## 24 turns / 8 rival torpedoes, so default-difficulty legacy snapshots
## replay unchanged): diff 1 is roomier, diff 3 is tighter.
solo_charges_for : U64 -> U64
solo_charges_for = |diff| if diff == 1 { 16 } else if diff == 3 { 12 } else { solo_max_charges }

solo_wave_charges : U64, U64 -> U64
solo_wave_charges = |diff, wave| {
    base = solo_charges_for(diff)
    drop = if wave <= 1 { 0 } else { wave - 1 }
    if base > 4 + drop { base - drop } else { 4 }
}

solo_turn_limit_for : U64 -> U64
solo_turn_limit_for = |diff| if diff == 1 { 28 } else if diff == 3 { 20 } else { solo_max_turns }

solo_wave_turns : U64, U64 -> U64
solo_wave_turns = |diff, wave| {
    base = solo_turn_limit_for(diff)
    drop = if wave <= 1 { 0 } else { (wave - 1) * 2 }
    if base > 12 + drop { base - drop } else { 12 }
}

duel_rival_torpedoes_for : U64 -> U64
duel_rival_torpedoes_for = |diff| if diff == 1 { 6 } else if diff == 3 { 10 } else { 8 }

# --- basic helpers ---------------------------------------------------------

cell_idx : U64, U64 -> U64
cell_idx = |x, y| y * grid_w + x

is_ridge : List(U8), U64, U64 -> Bool
is_ridge = |ridges, x, y|
    if x >= grid_w or y >= grid_h { Bool.True } else { (List.get(ridges, cell_idx(x, y)) ?? 0) == 1 }

set_u8 : List(U8), U64, U8 -> List(U8)
set_u8 = |xs, idx, v| List.set(xs, idx, v) ?? xs

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2| RocNum.abs_diff(x1, x2) + RocNum.abs_diff(y1, y2)

draw_range : Seed.State, U64 -> { seed : Seed.State, value : U64 }
draw_range = |st, bound| match Seed.bounded(st, bound) {
    Ok(res) => res
    Err(_) => { seed: st, value: 0 }
}

col_letter : U64 -> Str
col_letter = |x| RocText.text_of([65 + x.to_u8_wrap()])

coord_label : U64, U64 -> Str
coord_label = |x, y| "${col_letter(x)}${(y + 1).to_str()}"

parse_coord : List(U8) -> Try(Point, [BadCoord])
parse_coord = |bs| {
    n = List.len(bs)
    if n < 2 or n > 3 {
        Err(BadCoord)
    } else {
        c0 = List.get(bs, 0) ?? 0
        col_try = if c0 >= 65 and c0 <= 76 {
            Ok(U8.to_u64(c0 - 65))
        } else if c0 >= 97 and c0 <= 108 {
            Ok(U8.to_u64(c0 - 97))
        } else {
            Err(BadCoord)
        }
        match col_try {
            Err(_) => Err(BadCoord)
            Ok(col) => match parse_u64_bytes(List.drop_first(bs, 1)) {
                Ok(row_1) if row_1 >= 1 and row_1 <= grid_h => Ok({ x: col, y: row_1 - 1 })
                _ => Err(BadCoord)
            }
        }
    }
}

# --- bathymetry & thermal attenuation --------------------------------------

generate_ridges : U64 -> List(U8)
generate_ridges = |seed| {
    rng0 = Seed.split(Seed.from_u64(seed), 409)
    count_draw = draw_range(rng0, 5)
    target = 10 + count_draw.value
    placed = List.fold(RocList.indices(60), { seed: count_draw.seed, ridges: List.repeat(0, grid_cells), placed: 0 }, |acc, _i| {
        if acc.placed >= target {
            acc
        } else {
            xd = draw_range(acc.seed, grid_w - 2)
            yd = draw_range(xd.seed, grid_h - 2)
            x = 1 + xd.value
            y = 1 + yd.value
            idx = cell_idx(x, y)
            reserved = (x == 5 and y == 4) or (x == 1 and y == 1) or (x == 10 and y == 8)
            if reserved or (List.get(acc.ridges, idx) ?? 0) == 1 {
                { ..acc, seed: yd.seed }
            } else {
                { seed: yd.seed, ridges: set_u8(acc.ridges, idx, 1), placed: acc.placed + 1 }
            }
        }
    })
    placed.ridges
}

has_thermal_ridge : List(U8), U64, U64, U64, U64 -> Bool
has_thermal_ridge = |ridges, x0, y0, x1, y1|
    if x0 == x1 and y0 == y1 {
        Bool.False
    } else {
        dx = RocNum.abs_diff(x1, x0).to_i64_wrap()
        dy = RocNum.abs_diff(y1, y0).to_i64_wrap()
        sx : I64
        sx = if x0 < x1 { 1 } else if x0 > x1 { -1 } else { 0 }
        sy : I64
        sy = if y0 < y1 { 1 } else if y0 > y1 { -1 } else { 0 }
        thermal_walk(ridges, x0.to_i64_wrap(), y0.to_i64_wrap(), x1.to_i64_wrap(), y1.to_i64_wrap(), dx, dy, sx, sy, dx - dy, 0)
    }

thermal_walk : List(U8), I64, I64, I64, I64, I64, I64, I64, I64, I64, U64 -> Bool
thermal_walk = |ridges, cx, cy, tx, ty, dx, dy, sx, sy, err, step|
    if cx == tx and cy == ty {
        Bool.False
    } else if step > 0 and is_ridge(ridges, cx.to_u64_wrap(), cy.to_u64_wrap()) {
        Bool.True
    } else if step > 30 {
        Bool.False
    } else {
        e2 = err * 2
        nx = if e2 > 0 - dy { cx + sx } else { cx }
        ny = if e2 < dx { cy + sy } else { cy }
        nerr0 = if e2 > 0 - dy { err - dy } else { err }
        nerr = if e2 < dx { nerr0 + dx } else { nerr0 }
        thermal_walk(ridges, nx, ny, tx, ty, dx, dy, sx, sy, nerr, step + 1)
    }

band_code : U64 -> U64
band_code = |d|
    if d == 0 { 0 }
    else if d <= 2 { 1 }
    else if d <= 4 { 2 }
    else if d <= 7 { 3 }
    else { 4 }

band_name : U64 -> Str
band_name = |code|
    if code == 0 { "DIRECT" }
    else if code == 1 { "HOT" }
    else if code == 2 { "WARM" }
    else if code == 3 { "COOL" }
    else { "COLD" }

band_glyph : U64 -> Str
band_glyph = |code|
    if code == 0 { "!" }
    else if code == 1 { "H" }
    else if code == 2 { "W" }
    else if code == 3 { "C" }
    else { "." }

sonar_reading : List(U8), U64, U64, U64, U64 -> { band : U64, thermal : Bool, label : Str }
sonar_reading = |ridges, sx, sy, tx, ty| {
    raw_d = manhattan(sx, sy, tx, ty)
    thermal = has_thermal_ridge(ridges, sx, sy, tx, ty)
    eff_d = if thermal and raw_d > 0 { raw_d + 1 } else { raw_d }
    code = band_code(eff_d)
    suffix = if thermal { " [THERMAL]" } else { "" }
    { band: code, thermal, label: "${band_name(code)}${suffix}" }
}

# --- pure deterministic solo submarine patrol sub_pos(seed, tick) ----------

find_open_cell : List(U8), Seed.State, U64, U64 -> { seed : Seed.State, pt : Point }
find_open_cell = |ridges, rng0, min_x, max_x| {
    res = List.fold(RocList.indices(48), { seed: rng0, pt: { x: min_x, y: 1 }, found: Bool.False }, |acc, _i| {
        if acc.found {
            acc
        } else {
            xd = draw_range(acc.seed, max_x - min_x + 1)
            yd = draw_range(xd.seed, grid_h)
            cx = min_x + xd.value
            cy = yd.value
            if !is_ridge(ridges, cx, cy) {
                { seed: yd.seed, pt: { x: cx, y: cy }, found: Bool.True }
            } else {
                { ..acc, seed: yd.seed }
            }
        }
    })
    { seed: res.seed, pt: res.pt }
}

patrol_neighbors : List(U8), Point -> List(Point)
patrol_neighbors = |ridges, p| {
    cands = [
        if p.y > 0 { [{ x: p.x, y: p.y - 1 }] } else { [] },
        if p.x + 1 < grid_w { [{ x: p.x + 1, y: p.y }] } else { [] },
        if p.y + 1 < grid_h { [{ x: p.x, y: p.y + 1 }] } else { [] },
        if p.x > 0 { [{ x: p.x - 1, y: p.y }] } else { [] },
    ]
    List.keep_if(List.fold(cands, [], List.concat), |c| !is_ridge(ridges, c.x, c.y))
}

## Pure function of (seed, tick): deterministic submarine patrol avoiding all thermal ridges.
sub_pos : U64, List(U8), U64 -> Point
sub_pos = |seed, ridges, tick| {
    rng0 = Seed.split(Seed.from_u64(seed), 733)
    start_res = find_open_cell(ridges, rng0, 0, grid_w - 1)
    d_draw = draw_range(start_res.seed, 4)
    walk = List.fold(RocList.indices(tick), { seed: d_draw.seed, pt: start_res.pt, dir: d_draw.value }, |acc, _step| {
        nbrs = patrol_neighbors(ridges, acc.pt)
        nlen = List.len(nbrs)
        if nlen == 0 {
            acc
        } else {
            turn_draw = draw_range(acc.seed, 5)
            next_dir = if turn_draw.value == 0 { (acc.dir + 1) % 4 } else if turn_draw.value == 1 { (acc.dir + 3) % 4 } else { acc.dir }
            chosen = List.get(nbrs, next_dir % nlen) ?? acc.pt
            { seed: turn_draw.seed, pt: chosen, dir: next_dir }
        }
    })
    walk.pt
}

# --- commitment hashes & Viewer + HiddenView zero-leak projection ----------

compute_commit : U64, U64, U64, U64 -> Str
compute_commit = |seat, x, y, salt|
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s([seat, x, y, salt, 26106]))

verify_commit : U64, Sub -> Bool
verify_commit = |seat, sub| compute_commit(seat, sub.init_x, sub.init_y, sub.salt) == sub.commit

make_duel_sub : U64, List(U8), Seed.State, U64, U64 -> { seed : Seed.State, sub : Sub }
make_duel_sub = |seat, ridges, rng0, min_x, max_x| {
    pos = find_open_cell(ridges, rng0, min_x, max_x)
    salt_draw = Seed.next_u64(pos.seed)
    {
        seed: salt_draw.seed,
        sub: {
            x: pos.pt.x,
            y: pos.pt.y,
            init_x: pos.pt.x,
            init_y: pos.pt.y,
            salt: salt_draw.value,
            commit: compute_commit(seat, pos.pt.x, pos.pt.y, salt_draw.value),
            hp: 3,
            torpedoes: 8,
            decoys_left: 2,
            decoys: [],
            last_ping: no_cell,
        },
    }
}

current_viewer : Model -> Viewer
current_viewer = |m|
    if m.viewer_id == 1 { Viewer.Seat(1) }
    else if m.viewer_id == 2 { Viewer.Seat(2) }
    else { Viewer.Spectator }

viewer_seat_idx : Viewer -> U64
viewer_seat_idx = |v|
    if Viewer.is_eq(v, Viewer.Seat(1)) { 0 }
    else if Viewer.is_eq(v, Viewer.Seat(2)) { 1 }
    else { 99 }

viewer_label : Viewer -> Str
viewer_label = |v|
    if Viewer.is_eq(v, Viewer.Seat(1)) { "p1" }
    else if Viewer.is_eq(v, Viewer.Seat(2)) { "p2" }
    else { "spectator" }

## Project hidden submarine positions through HiddenView.own_only so only the
## authorized viewer sees their own coordinates (spectator sees Redacted for both).
projected_duel_subs : Model -> List(HiddenView.Hand(U64))
projected_duel_subs = |m| {
    hands = [
        [cell_idx(m.p1.x, m.p1.y)],
        [cell_idx(m.p2.x, m.p2.y)],
    ]
    if m.revealed {
        [Visible([cell_idx(m.p1.x, m.p1.y)]), Visible([cell_idx(m.p2.x, m.p2.y)])]
    } else {
        HiddenView.own_only(viewer_seat_idx(current_viewer(m)), hands)
    }
}

can_see_seat : Model, U64 -> Bool
can_see_seat = |m, seat| {
    proj = projected_duel_subs(m)
    idx = if seat == 1 { 0 } else { 1 }
    match List.get(proj, idx) {
        Ok(Visible(_)) => Bool.True
        _ => Bool.False
    }
}

# --- initialization --------------------------------------------------------

start : U64, U64, U64, Bool -> Model
start = |seed, mode, difficulty, local_only| {
    diff = if difficulty < 1 or difficulty > 3 { 2 } else { difficulty }
    md = if mode == 1 { 1 } else { 0 }
    ridges = generate_ridges(seed)
    rng0 = Seed.split(Seed.from_u64(seed), 919)
    s1 = make_duel_sub(1, ridges, rng0, 0, 5)
    s2 = make_duel_sub(2, ridges, s1.seed, 6, grid_w - 1)
    notice = if md == 0 {
        "Solo Hunt: Move WASD, X ping, F depth charge, Z hydrophone, H hint (-25, max 3). U=Duel, V=Diff."
    } else {
        "2P Ping Duel (p1 turn): WASD move, X ping (exposes sector!), F torpedo, Z decoy, H hint (-25, max 3)."
    }
    {
        seed,
        local_only,
        mode: md,
        difficulty: diff,
        ticks: 0,
        seq: 0,
        ridges,
        cx: 5,
        cy: 4,
        charges: solo_charges_for(diff),
        solo_hp: 2,
        solo_pings: [],
        solo_blasts: [],
        solo_last_band: "NONE",
        solo_bearing: "NONE",
        hints: 0,
        undos: 0,
        p1: s1.sub,
        p2: { ..s2.sub, torpedoes: duel_rival_torpedoes_for(diff) },
        turn: 1,
        p1_pid: 0,
        p2_pid: 0,
        viewer_id: 1,
        blasts: [],
        revealed: Bool.False,
        reveal_ok: Bool.False,
        phase: "in_progress",
        milestone: Bool.False,
        notice,
        tape: [],
        wave: 1,
        banked: 0,
        endless: Bool.False,
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed|
    if seed == 18446744073709551615 { start(0, 0, 2, Bool.True) }
    else { start(seed, 0, 2, Bool.False) }

# --- scoring & state hash --------------------------------------------------

solo_score : Model -> U64
solo_score = |m|
    if m.phase == "won" {
        turn_rem = if solo_turn_limit_for(m.difficulty) > m.ticks { solo_turn_limit_for(m.difficulty) - m.ticks } else { 0 }
        diff_bonus = if m.difficulty == 3 { 150 } else if m.difficulty == 1 { 0 } else { 50 }
        400 + m.charges * 50 + turn_rem * 20 + diff_bonus
    } else {
        (2 - m.solo_hp) * 100
    }

duel_score : Model -> U64
duel_score = |m|
    if m.phase == "p1" { 500 + m.p1.hp * 100 + m.p1.torpedoes * 25 }
    else if m.phase == "p2" { 500 + m.p2.hp * 100 + m.p2.torpedoes * 25 }
    else { (3 - m.p2.hp) * 100 }

## Live score: base score minus 25 per hint and per undo, floored at 0 for
## display; the debt is real because the capped hint/undo counts are taped
## and deducted from the final score too (hints at score 0 are not free).
current_score : Model -> U64
current_score = |m| {
    base = m.banked + (if m.mode == 0 { solo_score(m) } else { duel_score(m) })
    penalty = (m.hints + m.undos) * 25
    if base > penalty { base - penalty } else { 0 }
}

## Letter grade for a finished round ("-" while in progress).
grade_for : Model -> Str
grade_for = |m|
    if m.phase == "lost" {
        "F"
    } else if m.phase == "draw" {
        "C"
    } else if m.phase == "won" {
        sc = current_score(m)
        if sc >= 1250 { "S" } else if sc >= 1000 { "A" } else if sc >= 800 { "B" } else if sc >= 600 { "C" } else if sc >= 400 { "D" } else { "F" }
    } else if m.phase == "p1" or m.phase == "p2" {
        sc = current_score(m)
        if sc >= 900 { "S" } else if sc >= 800 { "A" } else if sc >= 700 { "B" } else if sc >= 600 { "C" } else if sc >= 500 { "D" } else { "F" }
    } else {
        "-"
    }

phase_code : Str -> U64
phase_code = |p|
    if p == "won" { 1 }
    else if p == "lost" { 2 }
    else if p == "p1" { 3 }
    else if p == "p2" { 4 }
    else if p == "draw" { 5 }
    else { 0 }

## Current (SH2) state hash. Hidden sub coordinates are deliberately NOT
## hashed: the old hash included p1/p2 x/y, so anyone holding records could
## brute-force the 120x120 position pairs against it. Hint/undo counts are
## appended when nonzero so neither can be forged away.
state_hash : Model -> Str
state_hash = |m| {
    vals = [
        m.seed, m.mode, m.difficulty, m.ticks, m.cx, m.cy, m.charges, m.solo_hp,
        m.p1.hp, m.p1.torpedoes, m.p1.decoys_left, List.len(m.p1.decoys), m.p1.last_ping,
        m.p2.hp, m.p2.torpedoes, m.p2.decoys_left, List.len(m.p2.decoys), m.p2.last_ping,
        m.turn, m.p1_pid, m.p2_pid, m.viewer_id,
        if m.revealed { 1 } else { 0 },
        phase_code(m.phase),
    ]
    with_hints = if m.hints == 0 { vals } else { List.append(vals, m.hints) }
    hashed = if m.undos == 0 { with_hints } else { List.append(with_hints, m.undos) }
    # Four is outside the hint/undo range. Bind the local preset to
    # the checksum without changing any SH2 or SH1 save.
    values = if m.local_only { List.append(hashed, 4) } else { hashed }
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(values))
}

## Legacy SH1 hash (positions included, hints appended when used), kept only
## so pre-SH2 snapshots still verify on restore. Never emitted any more.
legacy_state_hash : Model -> Str
legacy_state_hash = |m| {
    vals = [
        m.seed, m.mode, m.difficulty, m.ticks, m.cx, m.cy, m.charges, m.solo_hp,
        m.p1.x, m.p1.y, m.p1.hp, m.p1.torpedoes, m.p1.decoys_left, List.len(m.p1.decoys), m.p1.last_ping,
        m.p2.x, m.p2.y, m.p2.hp, m.p2.torpedoes, m.p2.decoys_left, List.len(m.p2.decoys), m.p2.last_ping,
        m.turn, m.p1_pid, m.p2_pid, m.viewer_id,
        if m.revealed { 1 } else { 0 },
        phase_code(m.phase),
    ]
    hashed = if m.hints == 0 { vals } else { List.append(vals, m.hints) }
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(hashed))
}

## Explanatory notice for an input that spends no turn and is not taped.
with_notice : Model, Str -> Model
with_notice = |m, msg| { ..m, notice: msg }

## Byte of the last real taped action, skipping undo-penalty markers (89).
## 0 when the tape holds no real action. A hint token (104) is single-byte
## and no other token ends in 104, so this also detects a trailing hint.
last_action_byte : List(U8) -> U64
last_action_byte = |tape| {
    b = List.last(tape) ?? 0
    if b == 0 {
        0
    } else if b == 89 {
        last_action_byte(List.drop_last(tape, 1))
    } else {
        U8.to_u64(b)
    }
}

# --- tape append helpers ---------------------------------------------------

push_tape : List(U8), List(U8) -> List(U8)
push_tape = |tape, tok|
    if List.len(tape) + List.len(tok) <= max_tape_bytes {
        List.concat(tape, tok)
    } else {
        tape
    }

three_digit_bytes : U64 -> List(U8)
three_digit_bytes = |n| {
    clamped = if n > 999 { 999 } else { n }
    [48 + (clamped / 100).to_u8_wrap(), 48 + ((clamped / 10) % 10).to_u8_wrap(), 48 + (clamped % 10).to_u8_wrap()]
}

# --- solo hunt actions -----------------------------------------------------

solo_move_cursor : Model, I64, I64, U8 -> Model
solo_move_cursor = |m, dx, dy, key_b| {
    nx_i = m.cx.to_i64_wrap() + dx
    ny_i = m.cy.to_i64_wrap() + dy
    if nx_i < 0 or nx_i >= grid_w.to_i64_wrap() or ny_i < 0 or ny_i >= grid_h.to_i64_wrap() {
        with_notice(m, "Cursor already at the edge of the ocean (${coord_label(m.cx, m.cy)}). No turn spent.")
    } else {
        nx = nx_i.to_u64_wrap()
        ny = ny_i.to_u64_wrap()
        {
            ..m,
            cx: nx,
            cy: ny,
            seq: m.seq + 1,
            milestone: Bool.False,
            notice: "Cursor at ${coord_label(nx, ny)}.",
            tape: push_tape(m.tape, [key_b]),
        }
    }
}

solo_check_loss : Model -> Model
solo_check_loss = |m|
    if m.phase != "in_progress" {
        m
    } else if m.charges == 0 {
        { ..m, phase: "lost", milestone: Bool.True, notice: "${m.notice} Out of depth charges — sub escaped!" }
    } else if m.ticks >= solo_turn_limit_for(m.difficulty) {
        { ..m, phase: "lost", milestone: Bool.True, notice: "${m.notice} ${solo_turn_limit_for(m.difficulty).to_str()} turns elapsed — sub slipped away!" }
    } else {
        m
    }

solo_ping : Model, U64, U64, List(U8) -> Model
solo_ping = |m, tx, ty, tok| {
    sp = sub_pos(m.seed, m.ridges, m.ticks)
    reading = sonar_reading(m.ridges, tx, ty, sp.x, sp.y)
    cidx = cell_idx(tx, ty)
    packed = cidx * 16 + reading.band
    kept = List.keep_if(m.solo_pings, |p| p / 16 != cidx)
    pings = List.append(kept, packed)
    next = {
        ..m,
        cx: tx,
        cy: ty,
        ticks: m.ticks + 1,
        seq: m.seq + 1,
        solo_pings: pings,
        solo_last_band: reading.label,
        milestone: Bool.False,
        notice: "PING ${coord_label(tx, ty)} -> ${reading.label}.",
        tape: push_tape(m.tape, tok),
    }
    solo_check_loss(next)
}

solo_drop : Model, U64, U64, List(U8) -> Model
solo_drop = |m, tx, ty, tok|
    if m.charges == 0 {
        with_notice(m, "No depth charges left. No turn spent.")
    } else {
        sp = sub_pos(m.seed, m.ridges, m.ticks)
        dist = manhattan(tx, ty, sp.x, sp.y)
        dmg = if dist == 0 { 2 } else if dist == 1 { 1 } else { 0 }
        nhp = if m.solo_hp > dmg { m.solo_hp - dmg } else { 0 }
        reading = sonar_reading(m.ridges, tx, ty, sp.x, sp.y)
        blasts = List.append(m.solo_blasts, cell_idx(tx, ty))
        rem = m.charges - 1
        nticks = m.ticks + 1
        if nhp == 0 {
            if m.endless {
                earned = current_score({ ..m, cx: tx, cy: ty, charges: rem, solo_hp: 0, ticks: nticks, phase: "won" })
                next_w = m.wave + 1
                next_ridges = generate_ridges(m.seed + next_w * 7919)
                {
                    ..m,
                    ridges: next_ridges,
                    cx: 5,
                    cy: 4,
                    charges: solo_wave_charges(m.difficulty, next_w),
                    solo_hp: 2,
                    ticks: 0,
                    seq: m.seq + 1,
                    solo_pings: [],
                    solo_blasts: [],
                    solo_last_band: "NONE",
                    solo_bearing: "NONE",
                    phase: "in_progress",
                    milestone: Bool.True,
                    wave: next_w,
                    banked: earned,
                    notice: "SUB SUNK! Endless Hunt Wave ${next_w.to_str()} - score ${earned.to_str()} banked, tighter charges (${solo_wave_charges(m.difficulty, next_w).to_str()}).",
                    tape: push_tape(m.tape, tok),
                }
            } else {
                {
                    ..m,
                    cx: tx,
                    cy: ty,
                    charges: rem,
                    solo_hp: 0,
                    ticks: nticks,
                    seq: m.seq + 1,
                    solo_blasts: blasts,
                    solo_last_band: "DIRECT",
                    phase: "won",
                    milestone: Bool.True,
                    notice: "DIRECT HIT at ${coord_label(tx, ty)}! Enemy submarine SUNK!",
                    tape: push_tape(m.tape, tok),
                }
            }
        } else {
            msg = if dmg == 1 {
                "SPLASH HIT at ${coord_label(tx, ty)}! Hull damaged (1 HP left)."
            } else {
                "Depth charge miss at ${coord_label(tx, ty)} (echo: ${reading.label})."
            }
            next = {
                ..m,
                cx: tx,
                cy: ty,
                charges: rem,
                solo_hp: nhp,
                ticks: nticks,
                seq: m.seq + 1,
                solo_blasts: blasts,
                solo_last_band: reading.label,
                milestone: dmg > 0,
                notice: msg,
                tape: push_tape(m.tape, tok),
            }
            solo_check_loss(next)
        }
    }

quadrant_bearing : U64, U64, U64, U64 -> Str
quadrant_bearing = |ox, oy, tx, ty| {
    ns = if ty < oy { "N" } else { "S" }
    ew = if tx < ox { "W" } else { "E" }
    "${ns}${ew}"
}

solo_listen : Model -> Model
solo_listen = |m| {
    sp = sub_pos(m.seed, m.ridges, m.ticks)
    bearing = quadrant_bearing(m.cx, m.cy, sp.x, sp.y)
    next = {
        ..m,
        ticks: m.ticks + 1,
        seq: m.seq + 1,
        solo_bearing: bearing,
        milestone: Bool.False,
        notice: "Hydrophone from ${coord_label(m.cx, m.cy)}: screws bearing ${bearing}.",
        tape: push_tape(m.tape, [122]),
    }
    solo_check_loss(next)
}

# --- 2-player duel actions & tactical AI -----------------------------------

active_sub : Model -> Sub
active_sub = |m| if m.turn == 1 { m.p1 } else { m.p2 }

rival_sub : Model -> Sub
rival_sub = |m| if m.turn == 1 { m.p2 } else { m.p1 }

set_active_sub : Model, Sub -> Model
set_active_sub = |m, s| if m.turn == 1 { { ..m, p1: s } } else { { ..m, p2: s } }

set_rival_sub : Model, Sub -> Model
set_rival_sub = |m, s| if m.turn == 1 { { ..m, p2: s } } else { { ..m, p1: s } }

closest_ping_target : Sub, U64, U64 -> Point
closest_ping_target = |enemy, ox, oy| {
    sub_pt = { x: enemy.x, y: enemy.y }
    sub_d = manhattan(ox, oy, enemy.x, enemy.y)
    res = List.fold(enemy.decoys, { pt: sub_pt, d: sub_d }, |best, dec_idx| {
        dx = dec_idx % grid_w
        dy = dec_idx / grid_w
        dd = manhattan(ox, oy, dx, dy)
        if dd < best.d { { pt: { x: dx, y: dy }, d: dd } } else { best }
    })
    res.pt
}

check_duel_end : Model -> Model
check_duel_end = |m|
    if m.p1.hp == 0 and m.p2.hp == 0 {
        { ..m, phase: "draw", milestone: Bool.True, notice: "Both submarines lost — DRAW!" }
    } else if m.p2.hp == 0 {
        { ..m, phase: "p1", milestone: Bool.True, notice: "P1 sank P2! Victory for P1! Run 'reveal' to verify commitments." }
    } else if m.p1.hp == 0 {
        { ..m, phase: "p2", milestone: Bool.True, notice: "P2 sank P1! Victory for P2! Run 'reveal' to verify commitments." }
    } else if m.ticks >= duel_max_turns or (m.p1.torpedoes == 0 and m.p2.torpedoes == 0) {
        if m.p1.hp > m.p2.hp {
            { ..m, phase: "p1", milestone: Bool.True, notice: "Time/ammo limit: P1 wins on hull integrity! Run 'reveal'." }
        } else if m.p2.hp > m.p1.hp {
            { ..m, phase: "p2", milestone: Bool.True, notice: "Time/ammo limit: P2 wins on hull integrity! Run 'reveal'." }
        } else {
            { ..m, phase: "draw", milestone: Bool.True, notice: "Time/ammo limit: equal hull — DRAW! Run 'reveal'." }
        }
    } else {
        next_turn = if m.turn == 1 { 2 } else { 1 }
        { ..m, turn: next_turn }
    }

## Ping exposure is a 3x3 sector (its centre cell), not the exact cell:
## an exact flash let the rival/AI score a guaranteed direct hit before the
## pinger could move, which made pinging strictly suicidal.
sector_center_idx : U64, U64 -> U64
sector_center_idx = |x, y| {
    sx = x / 3 * 3 + 1
    sy_raw = y / 3 * 3 + 1
    sy = if sy_raw >= grid_h { grid_h - 1 } else { sy_raw }
    cell_idx(sx, sy)
}

duel_ping_raw : Model, Bool -> Model
duel_ping_raw = |m, is_ai| {
    me = active_sub(m)
    enemy = rival_sub(m)
    target = closest_ping_target(enemy, me.x, me.y)
    reading = sonar_reading(m.ridges, me.x, me.y, target.x, target.y)
    flash = sector_center_idx(me.x, me.y)
    updated_me = { ..me, last_ping: flash }
    who = if m.turn == 1 { "P1" } else { "P2" }
    flash_lbl = coord_label(flash % grid_w, flash / grid_w)
    msg = if is_ai {
        "${m.notice} [AI P2 pinged — sector around ${flash_lbl} exposed!]"
    } else {
        "${who} active PING -> ${reading.label} (sector around ${flash_lbl} exposed!)."
    }
    set_active_sub(
        {
            ..m,
            ticks: m.ticks + 1,
            seq: m.seq + 1,
            milestone: Bool.False,
            notice: msg,
        },
        updated_me,
    )
}

duel_fire_raw : Model, U64, U64, Bool -> Model
duel_fire_raw = |m, tx, ty, is_ai| {
    me = active_sub(m)
    enemy = rival_sub(m)
    if me.torpedoes == 0 {
        { ..m, seq: m.seq + 1, notice: "No torpedoes left — stay silent and win on hull. No turn spent." }
    } else {
        dist = manhattan(tx, ty, enemy.x, enemy.y)
        dmg = if dist == 0 { 2 } else if dist == 1 { 1 } else { 0 }
        nhp = if enemy.hp > dmg { enemy.hp - dmg } else { 0 }
        t_idx = cell_idx(tx, ty)
        rem_decoys = List.keep_if(enemy.decoys, |d| d != t_idx)
        hit_decoy = List.len(rem_decoys) < List.len(enemy.decoys)
        updated_me = { ..me, torpedoes: me.torpedoes - 1 }
        updated_enemy = { ..enemy, hp: nhp, decoys: rem_decoys }
        who = if m.turn == 1 { "P1" } else { "P2" }
        outcome_txt = if dmg == 2 {
            "DIRECT TORPEDO HIT at ${coord_label(tx, ty)} (-2 HP)!"
        } else if dmg == 1 {
            "SPLASH TORPEDO HIT at ${coord_label(tx, ty)} (-1 HP)!"
        } else if hit_decoy {
            "Torpedo at ${coord_label(tx, ty)} shattered an acoustic decoy!"
        } else {
            "Torpedo at ${coord_label(tx, ty)} missed."
        }
        msg = if is_ai { "${m.notice} [AI P2: ${outcome_txt}]" } else { "${who}: ${outcome_txt}" }
        set_rival_sub(
            set_active_sub(
                {
                    ..m,
                    ticks: m.ticks + 1,
                    seq: m.seq + 1,
                    blasts: List.append(m.blasts, t_idx),
                    milestone: dmg > 0,
                    notice: msg,
                },
                updated_me,
            ),
            updated_enemy,
        )
    }
}

duel_decoy_raw : Model, Bool -> Model
duel_decoy_raw = |m, is_ai| {
    me = active_sub(m)
    if me.decoys_left == 0 {
        { ..m, seq: m.seq + 1, notice: "No decoys left. No turn spent." }
    } else {
        updated_me = {
            ..me,
            decoys_left: me.decoys_left - 1,
            decoys: List.append(me.decoys, cell_idx(me.x, me.y)),
        }
        who = if m.turn == 1 { "P1" } else { "P2" }
        msg = if is_ai {
            "${m.notice} [AI P2 deployed a silent countermeasure.]"
        } else {
            "${who} deployed an acoustic decoy."
        }
        set_active_sub(
            {
                ..m,
                ticks: m.ticks + 1,
                seq: m.seq + 1,
                milestone: Bool.False,
                notice: msg,
            },
            updated_me,
        )
    }
}

run_ai_p2 : Model -> Model
run_ai_p2 = |m| {
    s2 = m.p2
    acted = if m.p1.last_ping < grid_cells and s2.torpedoes > 0 and m.ticks % 2 == 1 {
        fx = m.p1.last_ping % grid_w
        fy = m.p1.last_ping / grid_w
        duel_fire_raw(m, fx, fy, Bool.True)
    } else if s2.hp <= 2 and s2.decoys_left > 0 and List.is_empty(s2.decoys) {
        duel_decoy_raw(m, Bool.True)
    } else if m.ticks % 3 == 0 {
        duel_ping_raw(m, Bool.True)
    } else {
        nbrs = patrol_neighbors(m.ridges, { x: s2.x, y: s2.y })
        nlen = List.len(nbrs)
        if nlen == 0 {
            duel_ping_raw(m, Bool.True)
        } else {
            pick = List.get(nbrs, (m.seed + m.ticks + s2.x + s2.y) % nlen) ?? { x: s2.x, y: s2.y }
            moved = { ..s2, x: pick.x, y: pick.y }
            {
                ..m,
                p2: moved,
                ticks: m.ticks + 1,
                seq: m.seq + 1,
                milestone: Bool.False,
                notice: "${m.notice} [AI P2 shifted silently.]",
            }
        }
    }
    check_duel_end(acted)
}

finish_duel_turn : Model -> Model
finish_duel_turn = |m| {
    checked = check_duel_end(m)
    if checked.phase == "in_progress" and checked.turn == 2 and checked.p2_pid == 0 {
        run_ai_p2(checked)
    } else {
        checked
    }
}

duel_move : Model, I64, I64, U8 -> Model
duel_move = |m, dx, dy, key_b| {
    me = active_sub(m)
    nx_i = me.x.to_i64_wrap() + dx
    ny_i = me.y.to_i64_wrap() + dy
    if nx_i < 0 or nx_i >= grid_w.to_i64_wrap() or ny_i < 0 or ny_i >= grid_h.to_i64_wrap() {
        with_notice(m, "Edge of the ocean — cannot move that way. No turn spent.")
    } else {
        nx = nx_i.to_u64_wrap()
        ny = ny_i.to_u64_wrap()
        if is_ridge(m.ridges, nx, ny) {
            with_notice(m, "Thermal ridge (^) blocks that move. No turn spent.")
        } else {
            moved = { ..me, x: nx, y: ny }
            who = if m.turn == 1 { "P1" } else { "P2" }
            next = set_active_sub(
                {
                    ..m,
                    ticks: m.ticks + 1,
                    seq: m.seq + 1,
                    milestone: Bool.False,
                    notice: "${who} moved silently.",
                    tape: push_tape(m.tape, [key_b]),
                },
                moved,
            )
            finish_duel_turn(next)
        }
    }
}

duel_ping_internal : Model, Bool -> Model
duel_ping_internal = |m, is_ai| finish_duel_turn(duel_ping_raw(m, is_ai))

duel_fire_internal : Model, U64, U64, Bool -> Model
duel_fire_internal = |m, tx, ty, is_ai| {
    after = duel_fire_raw(m, tx, ty, is_ai)
    if after.ticks == m.ticks { after } else { finish_duel_turn(after) }
}

duel_decoy_internal : Model, Bool -> Model
duel_decoy_internal = |m, is_ai| {
    after = duel_decoy_raw(m, is_ai)
    if after.ticks == m.ticks { after } else { finish_duel_turn(after) }
}

default_duel_target : Model -> Point
default_duel_target = |m| {
    enemy = rival_sub(m)
    if enemy.last_ping < grid_cells {
        { x: enemy.last_ping % grid_w, y: enemy.last_ping / grid_w }
    } else {
        { x: m.cx, y: m.cy }
    }
}

# --- players presence handling ---------------------------------------------

handle_player_join : Model, U64, List(U8) -> Model
handle_player_join = |m, pid, tok|
    if pid == 0 or m.p1_pid == pid or m.p2_pid == pid {
        with_notice(m, "Join ignored: participant already seated (or invalid id).")
    } else if m.p1_pid == 0 {
        {
            ..m,
            p1_pid: pid,
            seq: m.seq + 1,
            notice: "Participant #${pid.to_str()} seated at P1.",
            tape: push_tape(m.tape, tok),
        }
    } else if m.p2_pid == 0 {
        base = if m.mode == 0 and m.ticks == 0 {
            {
                ..start(m.seed, 1, m.difficulty, m.local_only),
                p1_pid: m.p1_pid,
                seq: 1,
                tape: List.concat([74], three_digit_bytes(m.p1_pid)),
            }
        } else {
            m
        }
        {
            ..base,
            p2_pid: pid,
            seq: base.seq + 1,
            notice: "Participant #${pid.to_str()} seated at P2 — 2P Ping Duel active!",
            tape: push_tape(base.tape, tok),
        }
    } else {
        with_notice(m, "Join ignored: both seats are taken.")
    }

handle_player_leave : Model, U64, List(U8) -> Model
handle_player_leave = |m, pid, tok|
    if pid == 0 {
        with_notice(m, "Leave ignored: invalid participant id.")
    } else if m.p2_pid == pid {
        opened = {
            ..m,
            p2_pid: 0,
            seq: m.seq + 1,
            notice: "P2 departed: Tactical AI taking over P2.",
            tape: push_tape(m.tape, tok),
        }
        if opened.mode == 1 and opened.phase == "in_progress" and opened.turn == 2 {
            run_ai_p2(opened)
        } else {
            opened
        }
    } else if m.p1_pid == pid {
        {
            ..m,
            p1_pid: 0,
            seq: m.seq + 1,
            notice: "P1 seat opened.",
            tape: push_tape(m.tape, tok),
        }
    } else {
        with_notice(m, "Leave ignored: participant is not seated.")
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

read_until_quote : List(U8), U64, U64, List(U8) -> List(U8)
read_until_quote = |bs, pos, n, acc|
    if pos >= n or List.len(acc) > 64 {
        acc
    } else {
        b = List.get(bs, pos) ?? 0
        if b == 34 { acc } else { read_until_quote(bs, pos + 1, n, List.append(acc, b)) }
    }

json_extract_u64 : List(U8), List(U8) -> U64
json_extract_u64 = |bs, key_quoted| {
    n = List.len(bs)
    match find_subseq(bs, key_quoted, 0, n) {
        Err(_) => 0
        Ok(after_key) => {
            p1 = skip_ws(bs, after_key, n)
            if (List.get(bs, p1) ?? 0) != 58 {
                0
            } else {
                p2 = skip_ws(bs, p1 + 1, n)
                parse_u64_bytes(read_digits(bs, p2, n, [])) ?? 0
            }
        }
    }
}

read_digits : List(U8), U64, U64, List(U8) -> List(U8)
read_digits = |bs, pos, n, acc|
    if pos >= n or List.len(acc) > 20 {
        acc
    } else {
        b = List.get(bs, pos) ?? 0
        if b >= 48 and b <= 57 { read_digits(bs, pos + 1, n, List.append(acc, b)) } else { acc }
    }

## Collapse runs of spaces/tabs to one space so "ping  C5" parses like
## "ping C5" (JSON player events carry no space-sensitive stored fields).
collapse_ws : List(U8) -> List(U8)
collapse_ws = |bs| List.fold(bs, [], |acc, b|
    if b == 32 or b == 9 {
        if List.is_empty(acc) or List.last(acc) == Ok(32) { acc } else { List.append(acc, 32) }
    } else {
        List.append(acc, b)
    },
)

seat_can_act : Model, U64 -> Bool
seat_can_act = |m, pid|
    if m.mode == 0 {
        Bool.True
    } else if m.turn == 1 {
        m.p1_pid == 0 or pid == m.p1_pid
    } else {
        m.p2_pid == 0 or pid == m.p2_pid
    }

## Who may look through a seat's eyes. Hotseat/AI games (no seats bound)
## may switch freely; once seats are bound only that seat's participant (or
## the host, pid 0, which snapshot replay uses) may view as that seat —
## otherwise any rival could type `as p2` and read the hidden sub position.
viewer_allowed : Model, U64, U64 -> Bool
viewer_allowed = |m, pid, seat|
    if seat == 0 or m.mode == 0 or pid == 0 {
        Bool.True
    } else if m.p1_pid == 0 and m.p2_pid == 0 {
        Bool.True
    } else if seat == 1 {
        pid == m.p1_pid
    } else {
        pid == m.p2_pid
    }

apply_reveal : Model -> Model
apply_reveal = |m|
    if m.phase == "in_progress" {
        with_notice(m, "Reveal is only available after the match ends. No turn spent.")
    } else if m.revealed {
        with_notice(m, "Already revealed — commitments were verified above.")
    } else {
        verified = verify_commit(1, m.p1) and verify_commit(2, m.p2)
        msg = if m.mode == 0 {
            sp = sub_pos(m.seed, m.ridges, m.ticks)
            "REVEAL: Enemy sub final position was ${coord_label(sp.x, sp.y)}."
        } else if verified {
            "REVEAL VERIFIED (p1=ok p2=ok): P1 ${coord_label(m.p1.init_x, m.p1.init_y)}->${coord_label(m.p1.x, m.p1.y)}, P2 ${coord_label(m.p2.init_x, m.p2.init_y)}->${coord_label(m.p2.x, m.p2.y)}."
        } else {
            "REVEAL MISMATCH!"
        }
        {
            ..m,
            revealed: Bool.True,
            reveal_ok: verified,
            seq: m.seq + 1,
            milestone: Bool.True,
            notice: msg,
            tape: push_tape(m.tape, [114]),
        }
    }

seated_or_host : Model, U64 -> Bool
seated_or_host = |m, pid|
    m.mode == 0 or pid == 0 or pid == m.p1_pid or pid == m.p2_pid or (m.p1_pid == 0 and m.p2_pid == 0)

next_seed : U64 -> U64
next_seed = |seed| if seed > 1000000000 { seed % 1000000000 + 1 } else { seed + 1 }

## Carry seats + viewer into a fresh start (reset/next) by taping the join
## and viewer tokens replay needs, so the snapshot still restores exactly.
## A lone P2 seat (P1 departed) or a P2 seat in solo mode cannot be taped
## faithfully and is dropped; the host/AI covers the open seat.
preserve_setup : Model, Model -> Model
preserve_setup = |base, m| {
    with_p1 = if m.p1_pid > 0 {
        { ..base, p1_pid: m.p1_pid, seq: base.seq + 1, tape: push_tape(base.tape, List.concat([74], three_digit_bytes(m.p1_pid))) }
    } else {
        base
    }
    with_p2 = if m.p2_pid > 0 and m.p1_pid > 0 and m.mode == 1 {
        { ..with_p1, p2_pid: m.p2_pid, seq: with_p1.seq + 1, tape: push_tape(with_p1.tape, List.concat([74], three_digit_bytes(m.p2_pid))) }
    } else {
        with_p1
    }
    if m.viewer_id != 1 {
        { ..with_p2, viewer_id: m.viewer_id, seq: with_p2.seq + 1, tape: push_tape(with_p2.tape, [86, 48 + m.viewer_id.to_u8_wrap()]) }
    } else {
        with_p2
    }
}

## Restart preserving mode/difficulty/seats/viewer. Once real play has
## happened (ticks or hints spent) the ocean advances to the next seed, so
## a memorised/hinted/revealed solution cannot be farmed for a clean score;
## a pristine setup reset stays on the same seed.
apply_reset : Model, U64 -> Model
apply_reset = |m, pid|
    if !seated_or_host(m, pid) {
        with_notice(m, "Reset refused: only a seated player (or the host) can restart this match.")
    } else {
        nseed = if m.ticks > 0 or m.hints > 0 { next_seed(m.seed) } else { m.seed }
        kept = preserve_setup(start(nseed, m.mode, m.difficulty, m.local_only), m)
        lead = if nseed == m.seed {
            "Reset: same ocean, setup preserved. "
        } else {
            "Reset: fresh ocean (seed ${nseed.to_str()}), setup preserved — no farming a memorised sub. "
        }
        { ..kept, notice: "${lead}${kept.notice}" }
    }

## Next game after a terminal phase: fresh seed (seed + 1), difficulty + 1
## (cap 3) after a win, difficulty - 1 (floor 1) after a loss so the retry
## eases off, same difficulty after a draw. Mode/seats/viewer preserved.
apply_next : Model, U64 -> Model
apply_next = |m, pid|
    if m.phase == "in_progress" {
        with_notice(m, "Next is only available after the round ends — finish this hunt first (or reset).")
    } else if !seated_or_host(m, pid) {
        with_notice(m, "Next refused: only a seated player (or the host) can start the rematch.")
    } else {
        won_round = m.phase == "won" or m.phase == "p1"
        lost_round = m.phase == "lost" or m.phase == "p2"
        ndiff = if won_round and m.difficulty < 3 {
            m.difficulty + 1
        } else if lost_round and m.difficulty > 1 {
            m.difficulty - 1
        } else {
            m.difficulty
        }
        kept = preserve_setup(start(next_seed(m.seed), m.mode, ndiff, m.local_only), m)
        { ..kept, notice: "Next hunt: seed ${kept.seed.to_str()}, difficulty ${ndiff.to_str()}. ${kept.notice}" }
    }

## Hint (taped as canonical "h", -25 live score, no tick/turn spent).
## Solo: bearing + echo band from the cursor (the info a ping+listen would
## give, without moving the sub). Duel: tactical advice from public state
## only -- never the rival's hidden coordinates (zero-leak preserved).
apply_hint : Model -> Model
apply_hint = |m|
    if m.phase != "in_progress" {
        with_notice(m, "Hints are only available during a hunt. Use next/reset.")
    } else if m.hints >= max_hints {
        with_notice(m, "Hint limit reached (${max_hints.to_str()} per hunt) — triangulate with ping + listen. No turn spent.")
    } else if m.mode == 0 {
        sp = sub_pos(m.seed, m.ridges, m.ticks)
        bearing = quadrant_bearing(m.cx, m.cy, sp.x, sp.y)
        reading = sonar_reading(m.ridges, m.cx, m.cy, sp.x, sp.y)
        {
            ..m,
            seq: m.seq + 1,
            hints: m.hints + 1,
            solo_bearing: bearing,
            milestone: Bool.False,
            notice: "HINT (-25 score): screws bearing ${bearing}, echo ${reading.label} from ${coord_label(m.cx, m.cy)}. Ping toward ${bearing}, drop on HOT/DIRECT. (${(max_hints - m.hints - 1).to_str()} hints left)",
            tape: push_tape(m.tape, [104]),
        }
    } else {
        enemy = rival_sub(m)
        me = active_sub(m)
        advice = if enemy.last_ping < grid_cells {
            "rival ping flash is public -- fire on the flash, or move before you ping"
        } else if me.hp < 3 and me.decoys_left > 0 {
            "hull damaged -- a decoy (Z) can draw the next enemy ping"
        } else if me.torpedoes == 0 {
            "torpedoes dry -- stay silent and win on hull at the turn limit"
        } else {
            "pinging exposes your sector -- ping once, then move before firing"
        }
        {
            ..m,
            seq: m.seq + 1,
            hints: m.hints + 1,
            milestone: Bool.False,
            notice: "HINT (-25 score): ${advice}. (${(max_hints - m.hints - 1).to_str()} hints left)",
            tape: push_tape(m.tape, [104]),
        }
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, ev), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, pid, raw|
    if m.local_only and pid == 0 { m } else { apply_command(m, pid, raw) }

# Internal tape replay uses zero for an unclaimed seat. It may replay
# commands but cannot import a players event into a local game.
apply_command : Model, U64, Str -> Model
apply_command = |m, pid, raw| {
    # Canonicalise: trim, collapse inner whitespace, lowercase, so WASD /
    # word / arrow / [button] aliases all tape the same canonical token and
    # snapshot replay of any alias spelling stays valid. Every rejected or
    # unknown input gets an explanatory notice and spends no turn.
    trimmed = trim_end(collapse_ws(trim_start(Str.to_utf8(raw))))
    cmd_bytes = List.map(trimmed, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    cmd = RocText.text_of(cmd_bytes)
    is_setup_cmd = cmd == "u" or cmd == "[u]" or cmd == "v" or cmd == "[v]" or cmd == "mode duel" or cmd == "mode solo" or cmd == "difficulty 1" or cmd == "difficulty 2" or cmd == "difficulty 3"
    setup_open = m.ticks == 0 and List.is_empty(m.tape)
    if cmd == "" {
        with_notice(m, "Empty command. Try w/a/s/d, x ping, f drop/fire, z listen/decoy, hint, help.")
    } else if cmd == "help" or cmd == "controls" {
        with_notice(m, "Commands: w/a/s/d move, x/ping [A1..L10], f/drop/fire [A1..L10], z listen/decoy, hint (-25, max 3), undo (-25, max 3), u mode, v difficulty (before play), as p1|p2|spectator, reveal (after match), next/reset.")
    } else if cmd == "reset" or cmd == "restart" or cmd == "[reset]" {
        apply_reset(m, pid)
    } else if cmd == "next" or cmd == "[next]" or cmd == "continue" {
        apply_next(m, pid)
    } else if cmd == "endless" or cmd == "[endless]" {
        if m.mode == 0 and m.phase == "won" {
            earned = current_score(m)
            next_w = m.wave + 1
            next_ridges = generate_ridges(m.seed + next_w * 7919)
            {
                ..m,
                ridges: next_ridges,
                cx: 5,
                cy: 4,
                charges: solo_wave_charges(m.difficulty, next_w),
                solo_hp: 2,
                ticks: 0,
                seq: m.seq + 1,
                solo_pings: [],
                solo_blasts: [],
                solo_last_band: "NONE",
                solo_bearing: "NONE",
                phase: "in_progress",
                milestone: Bool.True,
                wave: next_w,
                banked: earned,
                endless: Bool.True,
                notice: "Endless Hunt Wave ${next_w.to_str()}! Score ${earned.to_str()} banked.",
                tape: push_tape(m.tape, [69]),
            }
        } else {
            { ..m, endless: !m.endless, seq: m.seq + 1, notice: if !m.endless { "Endless mode ON: sinking a submarine launches the next tighter hunt." } else { "Endless mode OFF." }, tape: push_tape(m.tape, [69]) }
        }
    } else if cmd == "undo" or cmd == "[undo]" or cmd == "back" {
        apply_undo(m, pid)
    } else if cmd == "undopenalty" {
        # Taped undo-cost marker (byte Y); typing it only penalises yourself.
        if m.phase != "in_progress" or m.undos >= max_undos {
            with_notice(m, "Undo limit reached (${max_undos.to_str()} per hunt). No turn spent.")
        } else {
            {
                ..m,
                undos: m.undos + 1,
                seq: m.seq + 1,
                milestone: Bool.False,
                notice: "Undid last command (-25 score; ${(m.undos + 1).to_str()}/${max_undos.to_str()} undos used).",
                tape: push_tape(m.tape, [89]),
            }
        }
    } else if List.len(m.tape) + 4 > max_tape_bytes {
        with_notice(m, "Command tape full — reset or next to start a fresh hunt.")
    } else if cmd == "as p1" or cmd == "as p2" or cmd == "as spectator" {
        seat = if cmd == "as p1" { 1 } else if cmd == "as p2" { 2 } else { 0 }
        if viewer_allowed(m, pid, seat) {
            { ..m, viewer_id: seat, seq: m.seq + 1, tape: push_tape(m.tape, [86, 48 + seat.to_u8_wrap()]) }
        } else {
            with_notice(m, "Viewer refused: only that seat's player may look through its eyes (spectator is open).")
        }
    } else if cmd == "reveal" or cmd == "[reveal]" or cmd == "r" {
        apply_reveal(m)
    } else if List.first(cmd_bytes) == Ok(123) and List.last(cmd_bytes) == Ok(125) {
        cap = json_extract_str(cmd_bytes, [34, 99, 97, 112, 34])
        if m.local_only { m }
        else if cap == "players" {
            ev = json_extract_str(cmd_bytes, [34, 101, 118, 101, 110, 116, 34])
            part_id = json_extract_u64(cmd_bytes, [34, 105, 100, 34])
            if ev == "joined" and part_id > 0 and part_id <= 999 {
                handle_player_join(m, part_id, List.concat([74], three_digit_bytes(part_id)))
            } else if ev == "left" and part_id > 0 and part_id <= 999 {
                handle_player_leave(m, part_id, List.concat([76], three_digit_bytes(part_id)))
            } else {
                with_notice(m, "Ignored malformed players event.")
            }
        } else {
            with_notice(m, "Ignored unknown host event.")
        }
    } else if m.phase != "in_progress" {
        with_notice(m, "Round over (${m.phase}, grade ${grade_for(m)}). Use next for a rematch, reset for a fresh ocean, or reveal to verify.")
    } else if is_setup_cmd and !setup_open {
        with_notice(m, "Mode/difficulty are locked once play starts — reset first to change setup. No turn spent.")
    } else if is_setup_cmd and !seated_or_host(m, pid) {
        with_notice(m, "Setup refused: only a seated player (or the host) can change mode/difficulty.")
    } else if (cmd == "u" or cmd == "[u]" or cmd == "mode duel") and setup_open {
        next_mode = if cmd == "mode duel" { 1 } else if m.mode == 0 { 1 } else { 0 }
        start(m.seed, next_mode, m.difficulty, m.local_only)
    } else if cmd == "mode solo" and setup_open {
        start(m.seed, 0, m.difficulty, m.local_only)
    } else if (cmd == "v" or cmd == "[v]") and setup_open {
        start(m.seed, m.mode, 1 + m.difficulty % 3, m.local_only)
    } else if (cmd == "difficulty 1" or cmd == "difficulty 2" or cmd == "difficulty 3") and setup_open {
        start(m.seed, m.mode, U8.to_u64((List.last(cmd_bytes) ?? 50) - 48), m.local_only)
    } else if !seat_can_act(m, pid) {
        with_notice(m, "Not your turn — waiting for P${m.turn.to_str()}. No turn spent.")
    } else if cmd == "h" or cmd == "hint" or cmd == "[hint]" or cmd == "?" {
        apply_hint(m)
    } else if cmd == "w" or cmd == "[w]" or cmd == "move n" or cmd == "up" or cmd == "north" or cmd == "move north" or cmd == "↑" {
        if m.mode == 0 { solo_move_cursor(m, 0, -1, 119) } else { duel_move(m, 0, -1, 119) }
    } else if cmd == "s" or cmd == "[s]" or cmd == "move s" or cmd == "down" or cmd == "south" or cmd == "move south" or cmd == "↓" {
        if m.mode == 0 { solo_move_cursor(m, 0, 1, 115) } else { duel_move(m, 0, 1, 115) }
    } else if cmd == "a" or cmd == "[a]" or cmd == "move w" or cmd == "left" or cmd == "west" or cmd == "move west" or cmd == "←" {
        if m.mode == 0 { solo_move_cursor(m, -1, 0, 97) } else { duel_move(m, -1, 0, 97) }
    } else if cmd == "d" or cmd == "[d]" or cmd == "move e" or cmd == "right" or cmd == "east" or cmd == "move east" or cmd == "→" {
        if m.mode == 0 { solo_move_cursor(m, 1, 0, 100) } else { duel_move(m, 1, 0, 100) }
    } else if cmd == "x" or cmd == "[x]" or cmd == "ping" or cmd == "sonar" {
        if m.mode == 0 {
            solo_ping(m, m.cx, m.cy, [120])
        } else {
            duel_ping_internal({ ..m, tape: push_tape(m.tape, [120]) }, Bool.False)
        }
    } else if cmd == "f" or cmd == "[f]" or cmd == "drop" or cmd == "fire" or cmd == "charge" or cmd == "torpedo" {
        if m.mode == 0 {
            solo_drop(m, m.cx, m.cy, [102])
        } else {
            tgt = default_duel_target(m)
            duel_fire_internal({ ..m, tape: push_tape(m.tape, [102]) }, tgt.x, tgt.y, Bool.False)
        }
    } else if cmd == "z" or cmd == "[z]" or cmd == "listen" or cmd == "decoy" or cmd == "hydrophone" {
        if m.mode == 0 {
            solo_listen(m)
        } else {
            duel_decoy_internal({ ..m, tape: push_tape(m.tape, [122]) }, Bool.False)
        }
    } else if List.take_first(cmd_bytes, 5) == [112, 105, 110, 103, 32] {
        match parse_coord(List.drop_first(cmd_bytes, 5)) {
            Ok(pt) =>
                if m.mode == 0 {
                    solo_ping(m, pt.x, pt.y, List.concat([80], three_digit_bytes(cell_idx(pt.x, pt.y))))
                } else {
                    with_notice(m, "Duel pings originate from your own sub — use x/ping (the coordinate is ignored there). No turn spent.")
                }
            Err(_) => with_notice(m, "Bad coordinate — use ping/drop/fire plus A1..L10 (e.g. ping C5). No turn spent.")
        }
    } else if List.take_first(cmd_bytes, 5) == [100, 114, 111, 112, 32] or List.take_first(cmd_bytes, 5) == [102, 105, 114, 101, 32] {
        match parse_coord(List.drop_first(cmd_bytes, 5)) {
            Ok(pt) => {
                tok = List.concat([68], three_digit_bytes(cell_idx(pt.x, pt.y)))
                if m.mode == 0 {
                    solo_drop(m, pt.x, pt.y, tok)
                } else {
                    duel_fire_internal({ ..m, tape: push_tape(m.tape, tok) }, pt.x, pt.y, Bool.False)
                }
            }
            Err(_) => with_notice(m, "Bad coordinate — use ping/drop/fire plus A1..L10 (e.g. drop C5). No turn spent.")
        }
    } else {
        with_notice(m, "Unknown command '${cmd}'. Try w/a/s/d, x ping, f drop/fire, z listen/decoy, hint, help. No turn spent.")
    }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    }

# --- view rendering (zero hidden-info leak!) -------------------------------

solo_cell_glyph : Model, U64, U64 -> Str
solo_cell_glyph = |m, x, y| {
    idx = cell_idx(x, y)
    sub_now = sub_pos(m.seed, m.ridges, m.ticks)
    show_sub = m.phase != "in_progress" and (m.phase == "won" or m.revealed) and sub_now.x == x and sub_now.y == y
    if x == m.cx and y == m.cy {
        "+"
    } else if show_sub {
        "S"
    } else if is_ridge(m.ridges, x, y) {
        "^"
    } else if List.any(m.solo_blasts, |b| b == idx) {
        "*"
    } else {
        match List.first(List.keep_if(m.solo_pings, |p| p / 16 == idx)) {
            Ok(packed) => band_glyph(packed % 16)
            Err(_) => "~"
        }
    }
}

duel_cell_glyph : Model, U64, U64 -> Str
duel_cell_glyph = |m, x, y| {
    idx = cell_idx(x, y)
    see1 = can_see_seat(m, 1)
    see2 = can_see_seat(m, 2)
    is_p1 = see1 and m.p1.x == x and m.p1.y == y
    is_p2 = see2 and m.p2.x == x and m.p2.y == y
    is_dec1 = see1 and List.any(m.p1.decoys, |d| d == idx)
    is_dec2 = see2 and List.any(m.p2.decoys, |d| d == idx)
    is_flash = m.p1.last_ping == idx or m.p2.last_ping == idx
    if is_p1 {
        "1"
    } else if is_p2 {
        "2"
    } else if is_dec1 or is_dec2 {
        "D"
    } else if is_ridge(m.ridges, x, y) {
        "^"
    } else if List.any(m.blasts, |b| b == idx) {
        "*"
    } else if is_flash {
        "?"
    } else {
        "~"
    }
}

render_ocean : Model -> List(Str)
render_ocean = |m| {
    col_hdr = "   A B C D E F G H I J K L"
    rows = List.map(RocList.indices(grid_h), |y| {
        rn = y + 1
        pad = if rn < 10 { " ${rn.to_str()} " } else { "${rn.to_str()} " }
        cells = Str.join_with(
            List.map(RocList.indices(grid_w), |x|
                if m.mode == 0 { solo_cell_glyph(m, x, y) } else { duel_cell_glyph(m, x, y) },
            ),
            " ",
        )
        "${pad}${cells}"
    })
    List.concat([col_hdr], rows)
}

## State-aware button row: every label is a command that works verbatim
## when typed (the default-controls deck builds buttons from these), and
## only commands valid in the current state are listed.
undo_available : Model -> Bool
undo_available = |m|
    m.phase == "in_progress" and m.undos < max_undos and last_action_byte(m.tape) != 0 and last_action_byte(m.tape) != 104

buttons_line : Model -> Str
buttons_line = |m| {
    btns = if m.phase != "in_progress" {
        List.concat(["[next]", "[reset]"], if m.revealed { [] } else { ["[reveal]"] })
    } else {
        List.concat(
            List.concat(
                ["[w]", "[a]", "[s]", "[d]", "[x]"],
                List.concat(
                    if m.mode == 0 or active_sub(m).torpedoes > 0 { ["[f]"] } else { [] },
                    if m.mode == 0 or active_sub(m).decoys_left > 0 { ["[z]"] } else { [] },
                ),
            ),
            List.concat(
                if m.hints < max_hints { ["[hint]"] } else { [] },
                List.concat(
                    if undo_available(m) { ["[undo]"] } else { [] },
                    List.concat(
                        if m.ticks == 0 and List.is_empty(m.tape) { ["[u]", "[v]"] } else { [] },
                        ["[reset]"],
                    ),
                ),
            ),
        )
    }
    "Buttons: ${Str.join_with(btns, " ")}"
}

goal_line : Model -> Str
goal_line = |m|
    if m.mode == 0 {
        "GOAL: Sink the hidden sub (2 HP) before charges/turns run out — ping + listen to triangulate, drop on DIRECT/HOT."
    } else {
        "GOAL: Sink the rival sub (3 HP), or lead on hull at the turn/ammo limit — pinging exposes your sector."
    }

danger_line : Model -> Str
danger_line = |m|
    if m.phase != "in_progress" {
        ""
    } else if m.mode == 0 and (m.charges <= 3 or solo_turn_limit_for(m.difficulty) - m.ticks <= 4) {
        "DANGER: ${m.charges.to_str()} charges / ${(solo_turn_limit_for(m.difficulty) - m.ticks).to_str()} turns left — drop soon or the sub escapes!"
    } else if m.mode == 1 and (m.p1.hp == 1 or m.p2.hp == 1 or duel_max_turns - m.ticks <= 6) {
        "DANGER: hull critical or turn limit near (T${m.ticks.to_str()}/${duel_max_turns.to_str()}) — one direct hit ends it!"
    } else {
        ""
    }

view : Model -> Str
view = |m| {
    hdr = if m.mode == 0 {
        "SONAR HUNT [SOLO]  SEED ${m.seed.to_str()}  DIFF ${m.difficulty.to_str()}  SCORE ${current_score(m).to_str()}  GRADE ${grade_for(m)}  T${m.ticks.to_str()}/${solo_turn_limit_for(m.difficulty).to_str()}  CHG ${m.charges.to_str()}  SUB_HP ${m.solo_hp.to_str()}  LAST ${m.solo_last_band}  BRG ${m.solo_bearing}"
    } else {
        v_lbl = viewer_label(current_viewer(m))
        "SONAR HUNT [DUEL]  SEED ${m.seed.to_str()}  DIFF ${m.difficulty.to_str()}  SCORE ${current_score(m).to_str()}  GRADE ${grade_for(m)}  VIEW ${v_lbl}  TURN P${m.turn.to_str()}  T${m.ticks.to_str()}/${duel_max_turns.to_str()}  P1:${m.p1.hp.to_str()}HP(${m.p1.torpedoes.to_str()}T)  P2:${m.p2.hp.to_str()}HP(${m.p2.torpedoes.to_str()}T)"
    }
    ocean = render_ocean(m)
    controls = if m.mode == 0 {
        "WASD/arrows cursor  X ping  F charge  Z listen  H hint(-25)  U duel  V diff  help"
    } else {
        "WASD/arrows move  X ping  F fire  Z decoy  H hint(-25)  as p1|p2|spectator  reveal  help"
    }
    danger = danger_line(m)
    tail = List.concat(
        if danger == "" { [] } else { [danger] },
        [m.notice, controls, buttons_line(m)],
    )
    Str.join_with(List.concat([hdr, goal_line(m)], List.concat(ocean, tail)), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

# --- records (strictly ZERO hidden coordinate / salt leakage before reveal) -

persistence_hint : Model -> Str
persistence_hint = |m| if m.mode == 1 { "pinned_permanent" } else { "auto_saved" }

encode_hand_projection : HiddenView.Hand(U64) -> Str
encode_hand_projection = |h| match h {
    Visible(xs) => match List.first(xs) {
        Ok(idx) => "{\"visible\":true,\"coord\":${Line.json_quote(coord_label(idx % grid_w, idx / grid_w))}}"
        Err(_) => "{\"visible\":false}"
    }
    Redacted(n) => "{\"visible\":false,\"redacted\":${n.to_str()}}"
}

encode_flash_opt : U64 -> Str
encode_flash_opt = |idx|
    if idx < grid_cells {
        Line.json_quote(coord_label(idx % grid_w, idx / grid_w))
    } else {
        "null"
    }

graph_proposal : Model, U64, Str -> Str
graph_proposal = |m, score, cohort| {
    run_id = "sh-${m.seed.to_str()}-${m.mode.to_str()}-${m.difficulty.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "sonar-hunt",
        build_sha256: "sonar-v1",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{}"
    }
    if m.phase != "in_progress" {
        winner_id = if m.phase == "p2" { "p2" } else { "p1" }
        match RunGraph.plan_leaderboard_entry({
            app_id: "sonar-hunt",
            run_id,
            player_id: winner_id,
            cohort,
            score,
            metric: if m.mode == 0 { "score" } else { "match" },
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

result_kind_fields : U64 -> Str
result_kind_fields = |mode|
    if mode == 0 {
        "\"result_kind\":\"score\",\"metric\":\"score\""
    } else {
        "\"result_kind\":\"match\",\"metric\":\"match\""
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    score = current_score(m)
    mode_str = if m.mode == 0 { "solo" } else { "duel" }
    cohort = "${mode_str}-d${m.difficulty.to_str()}"
    hash = state_hash(m)
    hint = persistence_hint(m)
    ms_bool = if m.milestone { "true" } else { "false" }
    players_json = if m.mode == 0 { "[\"p1\"]" } else { "[\"p1\",\"p2\"]" }
    summary = "Sonar Hunt (${mode_str}) ${m.phase}, turn ${m.ticks.to_str()}, score ${score.to_str()}"
    score_field = if m.mode == 0 { ",\"score\":${score.to_str()}" } else { "" }
    app_result = Str.join_with([
        "{\"app_id\":\"sonar-hunt\"",
        result_kind_fields(m.mode),
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"provenance\":\"verified\"",
        "\"leaderboard_eligible\":true",
        "\"players\":${players_json}",
        "\"outcome\":${Line.json_quote(m.phase)}",
        "\"summary\":${Line.json_quote(summary)}${score_field}}",
    ], ",")
    proj = projected_duel_subs(m)
    proj_json = "[${Str.join_with(List.map(proj, encode_hand_projection), ",")}]"
    reveal_json = if m.revealed {
        if m.mode == 0 {
            sp = sub_pos(m.seed, m.ridges, m.ticks)
            "{\"revealed\":true,\"verified\":true,\"solo_sub\":${Line.json_quote(coord_label(sp.x, sp.y))}}"
        } else {
            v_str = if m.reveal_ok { "true" } else { "false" }
            Str.join_with([
                "{\"revealed\":true",
                "\"verified\":${v_str}",
                "\"p1_init\":${Line.json_quote(coord_label(m.p1.init_x, m.p1.init_y))}",
                "\"p1_final\":${Line.json_quote(coord_label(m.p1.x, m.p1.y))}",
                "\"p1_salt\":${Line.json_quote(m.p1.salt.to_str())}",
                "\"p2_init\":${Line.json_quote(coord_label(m.p2.init_x, m.p2.init_y))}",
                "\"p2_final\":${Line.json_quote(coord_label(m.p2.x, m.p2.y))}",
                "\"p2_salt\":${Line.json_quote(m.p2.salt.to_str())}}",
            ], ",")
        }
    } else {
        "{\"revealed\":false}"
    }
    gp = graph_proposal(m, score, cohort)
    c1 = m.p1.commit
    c2 = m.p2.commit
    Str.join_with([
        "{\"run_schema\":\"id.run/v1\"",
        "\"seed\":${m.seed.to_str()}",
        "\"tick\":${m.ticks.to_str()}",
        "\"seq\":${m.seq.to_str()}",
        "\"round\":1",
        "\"paused\":false",
        "\"last_step_mode\":\"play\"",
        "\"next_tick_assisted\":false",
        "\"adjusted\":false",
        "\"offline\":false",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"ranked\":true",
        "\"mode\":${Line.json_quote(mode_str)}",
        "\"difficulty\":${m.difficulty.to_str()}",
        "\"phase\":${Line.json_quote(m.phase)}",
        "\"score\":${score.to_str()}",
        "\"live_score\":${score.to_str()}",
        "\"hints\":${m.hints.to_str()}",
        "\"undos\":${m.undos.to_str()}",
        "\"grade\":${Line.json_quote(grade_for(m))}",
        "\"charges\":${m.charges.to_str()}",
        "\"solo_hp\":${m.solo_hp.to_str()}",
        "\"last_band\":${Line.json_quote(m.solo_last_band)}",
        "\"bearing\":${Line.json_quote(m.solo_bearing)}",
        "\"turn\":${m.turn.to_str()}",
        "\"viewer\":${Line.json_quote(viewer_label(current_viewer(m)))}",
        "\"p1_hp\":${m.p1.hp.to_str()}",
        "\"p2_hp\":${m.p2.hp.to_str()}",
        "\"p1_torpedoes\":${m.p1.torpedoes.to_str()}",
        "\"p2_torpedoes\":${m.p2.torpedoes.to_str()}",
        "\"p1_ping_flash\":${encode_flash_opt(m.p1.last_ping)}",
        "\"p2_ping_flash\":${encode_flash_opt(m.p2.last_ping)}",
        "\"commit_p1\":${Line.json_quote(c1)}",
        "\"commit_p2\":${Line.json_quote(c2)}",
        "\"projected_subs\":${proj_json}",
        "\"reveal\":${reveal_json}",
        "\"persistence_hint\":${Line.json_quote(hint)}",
        "\"autosave_milestone\":${ms_bool}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

# --- compact verified snapshot (SH2|<seed>|<mode>|<diff>|<hash16>|<tape>; SH1 restores via legacy hash) --

snapshot : Model -> Str
snapshot = |m| {
    hash = state_hash(m)
    magic = if m.local_only { "SHL" } else { "SH2" }
    "${magic}|${m.seed.to_str()}|${m.mode.to_str()}|${m.difficulty.to_str()}|${hash}|${RocText.text_of(m.tape)}"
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

parse_fixed_digits : List(U8) -> Try(U64, [Bad])
parse_fixed_digits = |bs|
    if List.is_empty(bs) {
        Err(Bad)
    } else {
        List.fold_until(bs, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) => if b < 48 or b > 57 { Break(Err(Bad)) } else { Continue(Ok(v * 10 + U8.to_u64(b - 48))) }
        })
    }

is_lower_hex : List(U8) -> Bool
is_lower_hex = |bs| List.all(bs, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

decode_tape_cmds : List(U8), U64, U64, List(Str) -> Try(List(Str), [BadTape])
decode_tape_cmds = |tape, pos, len, acc|
    if pos >= len {
        Ok(acc)
    } else {
        b = List.get(tape, pos) ?? 0
        if b == 89 {
            decode_tape_cmds(tape, pos + 1, len, List.append(acc, "undopenalty"))
        } else if b == 69 {
            decode_tape_cmds(tape, pos + 1, len, List.append(acc, "endless"))
        } else if b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 102 or b == 122 or b == 114 or b == 104 {
            decode_tape_cmds(tape, pos + 1, len, List.append(acc, RocText.text_of([b])))
        } else if b == 86 and pos + 1 < len {
            v = List.get(tape, pos + 1) ?? 0
            cmd = if v == 49 { "as p1" } else if v == 50 { "as p2" } else if v == 48 { "as spectator" } else { "" }
            if cmd == "" { Err(BadTape) } else { decode_tape_cmds(tape, pos + 2, len, List.append(acc, cmd)) }
        } else if (b == 80 or b == 68) and pos + 3 < len {
            match parse_fixed_digits(List.sublist(tape, { start: pos + 1, len: 3 })) {
                Ok(idx) if idx < grid_cells => {
                    lbl = coord_label(idx % grid_w, idx / grid_w)
                    cmd = if b == 80 { "ping ${lbl}" } else { "drop ${lbl}" }
                    decode_tape_cmds(tape, pos + 4, len, List.append(acc, cmd))
                }
                _ => Err(BadTape)
            }
        } else if (b == 74 or b == 76) and pos + 3 < len {
            match parse_fixed_digits(List.sublist(tape, { start: pos + 1, len: 3 })) {
                Ok(pid) if pid > 0 => {
                    ev = if b == 74 { "joined" } else { "left" }
                    js = "{\"cap\":\"players\",\"event\":\"${ev}\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"p${pid.to_str()}\"}}"
                    decode_tape_cmds(tape, pos + 4, len, List.append(acc, js))
                }
                _ => Err(BadTape)
            }
        } else {
            Err(BadTape)
        }
    }
tape_token_len : List(U8), U64, U64 -> U64
tape_token_len = |tape, pos, len| {
    b = List.get(tape, pos) ?? 0
    if b == 89 or b == 69 or b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 102 or b == 122 or b == 114 or b == 104 {
        1
    } else if b == 86 and pos + 1 < len {
        2
    } else if (b == 80 or b == 68 or b == 74 or b == 76) and pos + 3 < len {
        4
    } else {
        0
    }
}

tape_last_token_start : List(U8), U64, U64, U64 -> U64
tape_last_token_start = |tape, pos, len, last_start|
    if pos >= len {
        last_start
    } else {
        step = tape_token_len(tape, pos, len)
        b = List.get(tape, pos) ?? 0
        if step == 0 {
            len
        } else if b == 89 {
            tape_last_token_start(tape, pos + step, len, last_start)
        } else {
            tape_last_token_start(tape, pos + step, len, pos)
        }
    }

## Undo: remove the last real taped command, keep prior undo markers, and
## append a taped penalty marker (Y, -25 score) before replaying — so undo
## is capped (max_undos), costed even at score 0, survives snapshot/restore,
## and cannot be forged away. Refused after a finished round (no undoing
## death/victory/reveal) and when the last action was a hint (no refunds).
## In duel this also rolls back the derived Tactical AI reply.
apply_undo : Model, U64 -> Model
apply_undo = |m, pid|
    if m.phase != "in_progress" {
        with_notice(m, "Round finished — undo cannot rewrite a finished hunt. Use next/reset.")
    } else if !seated_or_host(m, pid) {
        with_notice(m, "Undo refused: only a seated player (or the host) can undo.")
    } else if m.undos >= max_undos {
        with_notice(m, "Undo limit reached (${max_undos.to_str()} per hunt). No turn spent.")
    } else if last_action_byte(m.tape) == 0 {
        with_notice(m, "Nothing to undo yet.")
    } else if last_action_byte(m.tape) == 104 {
        with_notice(m, "A hint cannot be undone or refunded — its bearing/echo stands.")
    } else {
        len = List.len(m.tape)
        cut = tape_last_token_start(m.tape, 0, len, len)
        if cut >= len {
            with_notice(m, "Nothing to undo yet.")
        } else {
            tok_len = tape_token_len(m.tape, cut, len)
            kept = List.concat(List.take_first(m.tape, cut), List.drop_first(m.tape, cut + tok_len))
            new_tape = List.append(kept, 89)
            match decode_tape_cmds(new_tape, 0, List.len(new_tape), []) {
                Ok(cmds) => List.fold(cmds, start(m.seed, m.mode, m.difficulty, m.local_only), |st, c| {
                    replay_pid = if Str.starts_with(c, "{") or Str.starts_with(c, "as ") or c == "reveal" or c == "r" or c == "undopenalty" {
                        0
                    } else if st.turn == 1 {
                        st.p1_pid
                    } else {
                        st.p2_pid
                    }
                    apply_command(st, replay_pid, c)
                })
                Err(_) => with_notice(m, "Undo failed: tape is unreadable.")
            }
        }
    }

restore : Str -> Model
restore = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) > 2047 {
        init(0)
    } else {
        parts = split_byte(bytes, 124)
        match parts {
            [magic_b, seed_b, mode_b, diff_b, hash_b, tape_b] => {
                local_only = magic_b == [83, 72, 76]
                is_sh2 = local_only or magic_b == [83, 72, 50]
                if !(is_sh2 or magic_b == [83, 72, 49])
                    or List.len(hash_b) != 16
                    or !is_lower_hex(hash_b)
                    or List.len(tape_b) > max_tape_bytes
                {
                    init(0)
                } else {
                    match (parse_u64_bytes(seed_b), parse_u64_bytes(mode_b), parse_u64_bytes(diff_b)) {
                        (Ok(seed), Ok(mode), Ok(diff)) if mode <= 1 and diff >= 1 and diff <= 3 => {
                            match decode_tape_cmds(tape_b, 0, List.len(tape_b), []) {
                                Ok(cmds) => {
                                    replayed = List.fold(cmds, start(seed, mode, diff, local_only), |st, c| {
                                        replay_pid = if Str.starts_with(c, "{") or Str.starts_with(c, "as ") or c == "reveal" or c == "r" or c == "undopenalty" {
                                            0
                                        } else if st.turn == 1 {
                                            st.p1_pid
                                        } else {
                                            st.p2_pid
                                        }
                                        apply_command(st, replay_pid, c)
                                    })
                                    expected_hash = RocText.text_of(hash_b)
                                    actual_hash = if is_sh2 { state_hash(replayed) } else { legacy_state_hash(replayed) }
                                    if actual_hash == expected_hash and replayed.tape == tape_b {
                                        replayed
                                    } else {
                                        init(0)
                                    }
                                }
                                Err(_) => init(0)
                            }
                        }
                        _ => init(0)
                    }
                }
            }
            _ => init(0)
        }
    }
}

# --- tests (>= 28 real expects) --------------------------------------------

play_keys : Model, Str -> Model
play_keys = |m, keys| List.fold(Str.to_utf8(keys), m, |st, b| update(st, 1, RocText.text_of([b])))

# 1: Seeded bathymetry generates 10..14 thermal ridges across seeds 0, 7, 42
expect {
    c0 = List.count_if(generate_ridges(0), |b| b == 1)
    c7 = List.count_if(generate_ridges(7), |b| b == 1)
    c42 = List.count_if(generate_ridges(42), |b| b == 1)
    c0 >= 10 and c0 <= 14 and c7 >= 10 and c7 <= 14 and c42 >= 10 and c42 <= 14
}

# 2: Pure deterministic patrol sub_pos(seed, ridges, tick) stays in-bounds and never enters ridges
expect {
    r0 = generate_ridges(0)
    r7 = generate_ridges(7)
    r42 = generate_ridges(42)
    ok0 = List.all(RocList.indices(24), |t| {
        p = sub_pos(0, r0, t)
        p.x < grid_w and p.y < grid_h and !is_ridge(r0, p.x, p.y)
    })
    ok7 = List.all(RocList.indices(24), |t| {
        p = sub_pos(7, r7, t)
        p.x < grid_w and p.y < grid_h and !is_ridge(r7, p.x, p.y)
    })
    ok42 = List.all(RocList.indices(24), |t| {
        p = sub_pos(42, r42, t)
        p.x < grid_w and p.y < grid_h and !is_ridge(r42, p.x, p.y)
    })
    ok0 and ok7 and ok42 and sub_pos(0, r0, 0) != sub_pos(42, r42, 0)
}

# 3: Sonar range bands DIRECT/HOT/WARM/COOL/COLD without ridges
expect {
    clear = List.repeat(0, grid_cells)
    sonar_reading(clear, 5, 5, 5, 5).label == "DIRECT"
    and sonar_reading(clear, 5, 5, 6, 5).label == "HOT"
    and sonar_reading(clear, 5, 5, 8, 5).label == "WARM"
    and sonar_reading(clear, 5, 5, 10, 5).label == "COOL"
    and sonar_reading(clear, 5, 5, 11, 9).label == "COLD"
}

# 4: Thermal ridge between ping and target adds +1 attenuation and appends [THERMAL]
expect {
    with_ridge = set_u8(List.repeat(0, grid_cells), cell_idx(6, 5), 1)
    r = sonar_reading(with_ridge, 5, 5, 7, 5)
    r.thermal and r.label == "WARM [THERMAL]"
}

# 5: Solo direct depth-charge hit deals 2 dmg and sinks sub immediately
expect {
    m0 = init(0)
    sp = sub_pos(0, m0.ridges, 0)
    won = update(m0, 1, "drop ${coord_label(sp.x, sp.y)}")
    won.phase == "won" and won.solo_hp == 0 and won.charges == 13 and won.milestone == Bool.True
}

# 6: Solo splash hit (distance 1) deals 1 dmg; second splash sinks sub
expect {
    m0 = init(0)
    sp0 = sub_pos(0, m0.ridges, 0)
    adj0 = if sp0.x > 0 { { x: sp0.x - 1, y: sp0.y } } else { { x: sp0.x + 1, y: sp0.y } }
    m1 = update(m0, 1, "drop ${coord_label(adj0.x, adj0.y)}")
    sp1 = sub_pos(0, m1.ridges, 1)
    adj1 = if sp1.x > 0 { { x: sp1.x - 1, y: sp1.y } } else { { x: sp1.x + 1, y: sp1.y } }
    m2 = update(m1, 1, "drop ${coord_label(adj1.x, adj1.y)}")
    m1.solo_hp == 1 and m1.phase == "in_progress" and m2.solo_hp == 0 and m2.phase == "won"
}

# 7: Solo exhausts all 14 charges without sinking -> phase "lost"
expect {
    m0 = init(7)
    after = List.fold(RocList.indices(14), m0, |st, _i| {
        sp = sub_pos(7, st.ridges, st.ticks)
        far_x = if sp.x < 6 { 11 } else { 0 }
        far_y = if sp.y < 5 { 9 } else { 0 }
        update(st, 1, "drop ${coord_label(far_x, far_y)}")
    })
    after.charges == 0 and after.phase == "lost" and after.milestone == Bool.True
}

# 8: Solo 24-turn timeout -> phase "lost"
expect {
    m0 = init(0)
    after = List.fold(RocList.indices(24), m0, |st, _i| update(st, 1, "x"))
    after.ticks == 24 and after.phase == "lost"
}

# 9: Solo passive hydrophone `z` / `listen` consumes 1 tick, 0 charges, returns valid quadrant bearing
expect {
    m0 = init(0)
    m1 = update(m0, 1, "z")
    m1.ticks == 1
    and m1.charges == 14
    and (m1.solo_bearing == "NW" or m1.solo_bearing == "NE" or m1.solo_bearing == "SW" or m1.solo_bearing == "SE")
}

# 10: Solo cursor movement `w/a/s/d` stays in bounds
expect {
    m0 = init(0)
    m1 = play_keys(m0, "wdas")
    m1.cx == m0.cx and m1.cy == m0.cy
}

# 11: wants() subscribes to "players"
expect Str.contains(wants(init(0)), "\"players\"")

# 12: Mode toggle `u` switches to Duel mode (mode == 1) and upgrades persistence_hint to "pinned_permanent"
expect {
    solo = init(0)
    duel = update(solo, 1, "u")
    persistence_hint(solo) == "auto_saved"
    and duel.mode == 1
    and persistence_hint(duel) == "pinned_permanent"
}

# 13: players JSON join binds p1 then p2 and automatically activates Duel mode; leave hands P2 to Tactical AI
expect {
    m0 = init(5)
    j1 = update(m0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"Alice\"}}")
    j2 = update(j1, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"Bob\"}}")
    left = update(j2, 0, "{\"cap\":\"players\",\"event\":\"left\",\"participant\":{\"id\":20,\"name\":\"Bob\"}}")
    j1.p1_pid == 10 and j2.p2_pid == 20 and j2.mode == 1 and left.p2_pid == 0
}

# 14: Tactical AI takes over open P2 seat automatically after P1 acts in Duel mode
expect {
    d0 = update(init(3), 1, "u")
    d1 = update(d0, 1, "x")
    d1.ticks == 2 and d1.turn == 1 and d1.p1.last_ping < grid_cells
}

# 15: Active ping exposes only the 3x3 sector centre in p1_ping_flash (not the exact cell)
expect {
    d0 = update(init(3), 1, "u")
    d1 = update(d0, 1, "x")
    flash = sector_center_idx(d0.p1.x, d0.p1.y)
    flash_lbl = coord_label(flash % grid_w, flash / grid_w)
    d1.p1.last_ping == flash
    and Str.contains(records(d1), "\"p1_ping_flash\":\"${flash_lbl}\"")
}

# 16: Decoy deploys and fools rival sonar ping toward decoy instead of sub
expect {
    d0 = update(init(9), 1, "mode duel")
    d1 = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":2,\"name\":\"B\"}}")
    far_p2 = { ..d1.p2, x: 11, y: 9, decoys: [cell_idx(d1.p1.x, d1.p1.y)] }
    d2 = { ..d1, p2: far_p2 }
    d3 = update(d2, 1, "x")
    Str.contains(d3.notice, "DIRECT")
}

# 17: ZERO-LEAK non-interference — P1 view & records NEVER contain P2's coordinates or ANY salt before reveal!
expect {
    d0 = update(init(11), 1, "mode duel")
    p2_coord = coord_label(d0.p2.x, d0.p2.y)
    p1_salt = d0.p1.salt.to_str()
    p2_salt = d0.p2.salt.to_str()
    r_p1 = records(d0)
    v_p1 = view(d0)
    !Str.contains(r_p1, p2_coord)
    and !Str.contains(v_p1, p2_coord)
    and !Str.contains(r_p1, p1_salt)
    and !Str.contains(r_p1, p2_salt)
    and duel_cell_glyph(d0, d0.p1.x, d0.p1.y) == "1"
    and duel_cell_glyph(d0, d0.p2.x, d0.p2.y) == "~"
}

# 18: ZERO-LEAK non-interference — P2 view & records NEVER contain P1's coordinates or ANY salt before reveal!
expect {
    d0 = update(update(init(11), 1, "mode duel"), 1, "as p2")
    p1_coord = coord_label(d0.p1.x, d0.p1.y)
    p1_salt = d0.p1.salt.to_str()
    p2_salt = d0.p2.salt.to_str()
    r_p2 = records(d0)
    v_p2 = view(d0)
    !Str.contains(r_p2, p1_coord)
    and !Str.contains(v_p2, p1_coord)
    and !Str.contains(r_p2, p1_salt)
    and !Str.contains(r_p2, p2_salt)
    and duel_cell_glyph(d0, d0.p2.x, d0.p2.y) == "2"
    and duel_cell_glyph(d0, d0.p1.x, d0.p1.y) == "~"
}

# 19: ZERO-LEAK non-interference — Spectator view & records NEVER contain P1 or P2 coordinates or salts before reveal!
expect {
    d0 = update(update(init(11), 1, "mode duel"), 1, "as spectator")
    p1_coord = coord_label(d0.p1.x, d0.p1.y)
    p2_coord = coord_label(d0.p2.x, d0.p2.y)
    p1_salt = d0.p1.salt.to_str()
    p2_salt = d0.p2.salt.to_str()
    r_spec = records(d0)
    !Str.contains(r_spec, p1_coord)
    and !Str.contains(r_spec, p2_coord)
    and !Str.contains(r_spec, p1_salt)
    and !Str.contains(r_spec, p2_salt)
    and Str.contains(r_spec, "\"redacted\":1")
}

# 20: Solo records NEVER leak hidden enemy sub coordinate while in_progress
expect {
    m0 = init(13)
    sp = sub_pos(13, m0.ridges, 0)
    r0 = records(m0)
    !Str.contains(r0, "\"solo_sub\"")
    and !Str.contains(r0, coord_label(sp.x, sp.y))
}

# 21: Premature `reveal` is refused while match is in_progress
expect {
    d0 = update(init(11), 1, "mode duel")
    d1 = update(d0, 1, "reveal")
    !d1.revealed and d1.ticks == d0.ticks and d1.tape == d0.tape and Str.contains(d1.notice, "after the match")
}

# 22: Post-match `reveal` succeeds and verifies both commitments (reveal_ok == True)
expect {
    d0 = update(init(11), 1, "mode duel")
    d1 = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":2,\"name\":\"B\"}}")
    tgt = coord_label(d1.p2.x, d1.p2.y)
    d2 = update(d1, 1, "fire ${tgt}")
    d3 = update(d2, 2, "x")
    d4 = update(d3, 1, "fire ${tgt}")
    d5 = update(d4, 1, "reveal")
    d4.phase == "p1"
    and d5.revealed
    and d5.reveal_ok
    and Str.contains(records(d5), "\"verified\":true")
    and Str.contains(records(d5), d5.p2.salt.to_str())
}

# 23: Wrong seated player cannot act on opponent's turn
expect {
    d0 = update(init(5), 1, "mode duel")
    d1 = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"B\"}}")
    d2 = update(d1, 20, "x")
    d2.ticks == d1.ticks and d2.tape == d1.tape and Str.contains(d2.notice, "Not your turn")
}

# 24: Difficulty toggle `v` cycles 2 -> 3 -> 1 -> 2 before play only
expect {
    m0 = init(0)
    m1 = update(m0, 1, "v")
    m2 = update(m1, 1, "v")
    m3 = update(m2, 1, "v")
    m1.difficulty == 3 and m2.difficulty == 1 and m3.difficulty == 2
}

# 25: Deterministic replay & snapshot/restore round-trip in Solo mode (< 2048 B)
expect {
    m1 = play_keys(init(7), "wdxszdxf")
    snap = snapshot(m1)
    rest = restore(snap)
    cont1 = play_keys(m1, "axz")
    cont2 = play_keys(rest, "axz")
    rest == m1 and cont1 == cont2 and Str.count_utf8_bytes(snap) < 2048
}

# 26: Seated 2P Duel snapshot/restore round-trip with players join (pid 10 & 20), turns, viewer & identical continuation
expect {
    j1 = update(init(5), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"Alice\"}}")
    j2 = update(j1, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"Bob\"}}")
    t1 = update(j2, 10, "x")
    t2 = update(t1, 20, "z")
    t3 = update(t2, 10, "as spectator")
    snap = snapshot(t3)
    rest = restore(snap)
    cont1 = update(t3, 10, "x")
    cont2 = update(rest, 10, "x")
    rest == t3
    and records(rest) == records(t3)
    and cont1 == cont2
    and Str.count_utf8_bytes(snap) < 2048
}

# 27: Malformed / tampered snapshot fails closed to init(0)
expect {
    snap = snapshot(play_keys(init(7), "wx"))
    restore("bad") == init(0)
    and restore("SH1|7|0|2|0000000000000000|wx") == init(0)
    and restore("SH1|7|9|2|0000000000000000|") == init(0)
    and restore("${snap}q") == init(0)
}

# 28: Reset after play advances to a fresh seed (no memorised-sub farming), preserving setup; records emits id.run/v1 + app_result + RunGraph
expect {
    m0 = init(0)
    m1 = play_keys(m0, "wdxz")
    m2 = update(m1, 1, "reset")
    r0 = records(m0)
    m2.seed == 1 and m2.mode == 0 and m2.difficulty == 2 and m2.ticks == 0 and List.is_empty(m2.tape)
    and snapshot(restore(snapshot(m2))) == snapshot(m2)
    and snapshot(update(m0, 1, "reset")) == snapshot(m0)
    and Str.contains(r0, "\"run_schema\":\"id.run/v1\"")
    and Str.contains(r0, "\"app_id\":\"sonar-hunt\"")
    and Str.contains(r0, "\"outcome\":\"in_progress\"")
    and Str.contains(r0, "id.run/v1:sonar-hunt")
}

# 29: Solo P1 join + solo cursor moves (w, d) + P2 join + P1 duel move restores identically with matching seq
expect {
    j1 = update(init(5), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"Alice\"}}")
    moved = update(update(j1, 10, "w"), 10, "d")
    j2 = update(moved, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"Bob\"}}")
    acted = update(j2, 10, "x")
    snap = snapshot(acted)
    rest = restore(snap)
    rest == acted and rest.seq == acted.seq and records(rest) == records(acted)
}

# 30: Seated P2 leave triggers Tactical AI takeover and restores identically
expect {
    j1 = update(init(5), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"Alice\"}}")
    j2 = update(j1, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"Bob\"}}")
    p1_turn = update(j2, 10, "x")
    ai_taken = update(p1_turn, 0, "{\"cap\":\"players\",\"event\":\"left\",\"participant\":{\"id\":20,\"name\":\"Bob\"}}")
    snap = snapshot(ai_taken)
    rest = restore(snap)
    ai_taken.p2_pid == 0
    and ai_taken.turn == 1
    and ai_taken.ticks == 2
    and rest == ai_taken
    and records(rest) == records(ai_taken)
}

# 31: Negative verify_commit check — tampering sub.init_x fails verification
expect {
    d0 = update(init(11), 1, "mode duel")
    tampered = { ..d0.p1, init_x: (d0.p1.init_x + 1) % grid_w }
    verify_commit(1, d0.p1) and !verify_commit(1, tampered)
}

# 32: Hint costs 25 live score, spends no tick/charge, live SCORE in view + records, button row in footer
expect {
    m0 = init(0)
    sp0 = sub_pos(0, m0.ridges, 0)
    adj0 = if sp0.x > 0 { { x: sp0.x - 1, y: sp0.y } } else { { x: sp0.x + 1, y: sp0.y } }
    m1 = update(m0, 1, "drop ${coord_label(adj0.x, adj0.y)}")
    hinted = update(m1, 1, "hint")
    current_score(m1) == 100
    and hinted.hints == 1
    and hinted.ticks == m1.ticks
    and hinted.charges == m1.charges
    and current_score(hinted) == 75
    and Str.contains(hinted.notice, "HINT (-25 score)")
    and Str.contains(view(hinted), "SCORE 75")
    and Str.contains(view(hinted), "Buttons: [w] [a] [s] [d] [x] [f] [z] [hint]")
    and !Str.contains(view(hinted), "[Hint]")
    and Str.contains(view(hinted), "GOAL:")
    and Str.contains(records(hinted), "\"live_score\":75")
    and Str.contains(records(hinted), "\"hints\":1")
}

# 33: Undo is costed/capped and cannot undo a finished round; empty-tape undo explains itself; snapshot stays valid
expect {
    m0 = init(7)
    m1 = play_keys(m0, "wdx")
    undone = update(m1, 1, "undo")
    before = play_keys(m0, "wd")
    w0 = init(0)
    sp = sub_pos(0, w0.ridges, 0)
    won = update(w0, 1, "drop ${coord_label(sp.x, sp.y)}")
    unwon = update(won, 1, "[undo]")
    undone.ticks == before.ticks and undone.cx == before.cx and undone.cy == before.cy
    and undone.undos == 1 and Str.contains(undone.notice, "-25 score")
    and restore(snapshot(undone)) == undone
    and Str.contains(update(m0, 1, "undo").notice, "Nothing to undo")
    and won.phase == "won"
    and unwon.phase == "won"
    and Str.contains(unwon.notice, "cannot rewrite a finished hunt")
}

# 34: Next after win = new seed + harder difficulty; after loss = new seed + eased difficulty; mid-game next explains itself; difficulty caps at 3
expect {
    w0 = init(0)
    sp = sub_pos(0, w0.ridges, 0)
    won = update(w0, 1, "drop ${coord_label(sp.x, sp.y)}")
    nxt = update(won, 1, "next")
    lost = List.fold(RocList.indices(24), init(0), |st, _i| update(st, 1, "x"))
    nxt_lost = update(lost, 1, "[Next]")
    hard0 = update(init(0), 1, "v")
    sp_hard = sub_pos(0, hard0.ridges, 0)
    won_hard = update(hard0, 1, "drop ${coord_label(sp_hard.x, sp_hard.y)}")
    nxt_hard = update(won_hard, 1, "next")
    Str.contains(update(w0, 1, "next").notice, "after the round ends")
    and update(w0, 1, "next").seed == w0.seed
    and nxt.seed == 1
    and nxt.difficulty == 3
    and nxt.mode == 0
    and nxt.phase == "in_progress"
    and List.is_empty(nxt.tape)
    and snapshot(restore(snapshot(nxt))) == snapshot(nxt)
    and lost.phase == "lost"
    and nxt_lost.seed == 1
    and nxt_lost.difficulty == 1
    and nxt_hard.seed == 1
    and nxt_hard.difficulty == 3
}

# 35: Word/arrow/uppercase/[Button] aliases canonicalise to the same tape token; restart preserves mode + difficulty
expect {
    m0 = init(0)
    north = update(m0, 1, "w")
    d0 = update(update(init(0), 1, "v"), 1, "u")
    d1 = update(d0, 1, "x")
    restarted = update(d1, 1, "[reset]")
    update(m0, 1, "up") == north
    and update(m0, 1, "north") == north
    and update(m0, 1, "↑") == north
    and update(m0, 1, "W") == north
    and north.tape == [119]
    and update(m0, 1, "[hint]") == update(m0, 1, "HINT")
    and update(m0, 1, "h").tape == [104]
    and d0.mode == 1
    and d0.difficulty == 3
    and restarted.mode == 1
    and restarted.difficulty == 3
    and restarted.seed == 1
    and restarted.ticks == 0
    and List.is_empty(restarted.tape)
    and snapshot(restore(snapshot(restarted))) == snapshot(restarted)
    and update(m0, 1, "difficulty 1").difficulty == 1
    and update(m0, 1, "difficulty 3").difficulty == 3
}

# 36: Full solo playthrough to completion: hint -> DIRECT ping -> sinking drop -> reveal -> undo refused (finished) -> next (harder) -> win again
expect {
    m0 = init(42)
    hinted = update(m0, 1, "hint")
    sp0 = sub_pos(42, hinted.ridges, hinted.ticks)
    pinged = update(hinted, 1, "ping ${coord_label(sp0.x, sp0.y)}")
    sp1 = sub_pos(42, pinged.ridges, pinged.ticks)
    won = update(pinged, 1, "drop ${coord_label(sp1.x, sp1.y)}")
    revealed = update(won, 1, "reveal")
    unrevealed = update(revealed, 1, "undo")
    nxt = update(unrevealed, 1, "next")
    sp_next = sub_pos(nxt.seed, nxt.ridges, 0)
    won_again = update(nxt, 1, "drop ${coord_label(sp_next.x, sp_next.y)}")
    Str.contains(pinged.notice, "DIRECT")
    and won.phase == "won"
    and current_score(won) > 0
    and Str.contains(view(won), "SCORE ${current_score(won).to_str()}")
    and revealed.revealed
    and unrevealed.phase == "won"
    and unrevealed.revealed
    and Str.contains(unrevealed.notice, "cannot rewrite a finished hunt")
    and nxt.seed == 43
    and nxt.difficulty == 3
    and won_again.phase == "won"
}

# 37: Hint tape round-trips through snapshot/restore; no-hint snapshot tape is unchanged; a hint cannot be undone/refunded
expect {
    hinted = play_keys(init(7), "wdhxz")
    legacy = play_keys(init(7), "wdxz")
    unhinted = update(play_keys(init(7), "wdh"), 1, "undo")
    hinted.hints == 1
    and restore(snapshot(hinted)) == hinted
    and legacy.hints == 0
    and Str.contains(snapshot(legacy), "|wdxz")
    and restore(snapshot(legacy)) == legacy
    and unhinted.hints == 1
    and unhinted.undos == 0
    and Str.contains(unhinted.notice, "cannot be undone or refunded")
}

# 38: Duel hint leaks no rival coordinate/salt and spends no turn; undo rolls back player ping + derived AI reply
expect {
    d0 = update(init(11), 1, "mode duel")
    hinted = update(d0, 1, "hint")
    pinged = update(d0, 1, "x")
    undone = update(pinged, 1, "undo")
    p2_coord = coord_label(d0.p2.x, d0.p2.y)
    hinted.hints == 1
    and hinted.ticks == 0
    and hinted.turn == 1
    and Str.contains(hinted.notice, "HINT (-25 score)")
    and !Str.contains(hinted.notice, p2_coord)
    and !Str.contains(view(hinted), p2_coord)
    and !Str.contains(records(hinted), d0.p2.salt.to_str())
    and pinged.ticks == 2
    and undone.ticks == 0
    and undone.turn == 1
    and undone.undos == 1
    and undone.p1.last_ping == no_cell
    and restore(snapshot(undone)) == undone
}

# 39: Duel played to completion vs Tactical AI, then next starts a harder rematch on a new seed in duel mode
expect {
    d0 = update(init(11), 1, "mode duel")
    tgt = coord_label(d0.p2.x, d0.p2.y)
    d1 = update(d0, 1, "fire ${tgt}")
    d2 = update(d1, 1, "fire ${tgt}")
    nxt = update(d2, 1, "next")
    d2.phase == "p1"
    and nxt.mode == 1
    and nxt.seed == 12
    and nxt.difficulty == 3
    and nxt.phase == "in_progress"
    and snapshot(restore(snapshot(nxt))) == snapshot(nxt)
}

# 40: Button-only solo win AND lose through the declared Buttons row; GOAL/DANGER/grade shown
expect {
    m0 = init(0)
    sp = sub_pos(0, m0.ridges, 0)
    hkey = if sp.x > 5 { "[d]" } else { "[a]" }
    vkey = if sp.y > 4 { "[s]" } else { "[w]" }
    moved_h = List.fold(RocList.indices(RocNum.abs_diff(sp.x, 5)), m0, |st, _i| update(st, 1, hkey))
    moved = List.fold(RocList.indices(RocNum.abs_diff(sp.y, 4)), moved_h, |st, _i| update(st, 1, vkey))
    won = update(moved, 1, "[f]")
    danger = List.fold(RocList.indices(20), init(0), |st, _i| update(st, 1, "[x]"))
    lost = List.fold(RocList.indices(4), danger, |st, _i| update(st, 1, "[x]"))
    moved.cx == sp.x and moved.cy == sp.y and moved.ticks == 0
    and won.phase == "won"
    and grade_for(won) != "-"
    and Str.contains(view(won), "GOAL:")
    and Str.contains(view(won), "Buttons: [next] [reset] [reveal]")
    and Str.contains(view(danger), "DANGER:")
    and lost.phase == "lost"
    and grade_for(lost) == "F"
    and Str.contains(view(lost), "GRADE F")
}

# 41: Invalid/unknown/locked/empty inputs get explanatory notices, spend no turn; case/space-insensitive coords work
expect {
    m0 = init(0)
    bogus = update(m0, 1, "bogus")
    bad_coord = update(m0, 1, "ping Z9")
    empty = update(m0, 1, "   ")
    help = update(m0, 1, "help")
    pinged = update(m0, 1, "  PING   C5 ")
    locked = update(pinged, 1, "u")
    Str.contains(bogus.notice, "Unknown command")
    and bogus.ticks == 0 and List.is_empty(bogus.tape)
    and Str.contains(bad_coord.notice, "Bad coordinate")
    and bad_coord.ticks == 0
    and Str.contains(empty.notice, "Empty command")
    and Str.contains(help.notice, "Commands:")
    and pinged.ticks == 1 and pinged.cx == 2 and pinged.cy == 4
    and Str.contains(locked.notice, "locked")
    and locked.mode == 0 and locked.ticks == 1
}

# 42: Hints are capped at 3 and the -25 debt is deducted from the final score even when live score was 0
expect {
    m0 = init(0)
    sp = sub_pos(0, m0.ridges, 0)
    h3 = update(update(update(m0, 1, "hint"), 1, "hint"), 1, "hint")
    h4 = update(h3, 1, "hint")
    won_hinted = update(h3, 1, "drop ${coord_label(sp.x, sp.y)}")
    won_clean = update(m0, 1, "drop ${coord_label(sp.x, sp.y)}")
    h3.hints == 3
    and h4.hints == 3
    and Str.contains(h4.notice, "Hint limit reached")
    and !Str.contains(view(h3), "[hint]")
    and won_hinted.phase == "won"
    and current_score(won_clean) == current_score(won_hinted) + 75
}

# 43: Undo is capped at 3 per hunt, costed, taped, and restores exactly;
# the at-cap refusal is a notice-only rejection (not taped, like every
# with_notice refusal), so restore reproduces the taped pre-refusal state
# exactly -- snapshot included -- rather than the ephemeral refusal notice
expect {
    m0 = init(7)
    u1 = update(update(m0, 1, "x"), 1, "undo")
    u2 = update(update(u1, 1, "x"), 1, "undo")
    u3 = update(update(u2, 1, "x"), 1, "undo")
    pinged_at_cap = update(u3, 1, "x")
    refused = update(pinged_at_cap, 1, "undo")
    restored = restore(snapshot(refused))
    u1.undos == 1 and u1.ticks == 0
    and u3.undos == 3 and u3.ticks == 0
    and refused.undos == 3 and refused.ticks == 1
    and Str.contains(refused.notice, "Undo limit reached")
    and restored == pinged_at_cap
    and snapshot(restored) == snapshot(refused)
    and Str.contains(records(refused), "\"undos\":3")
}

# 44: Difficulty really changes the hunt (charges/turns/rival torpedoes); diff 2 keeps legacy values
expect {
    easy = update(init(0), 1, "difficulty 1")
    hard = update(init(0), 1, "difficulty 3")
    easy_duel = update(easy, 1, "u")
    hard_duel = update(hard, 1, "u")
    easy.charges == 16 and hard.charges == 12 and init(0).charges == 14
    and Str.contains(view(easy), "T0/28")
    and Str.contains(view(hard), "T0/20")
    and easy_duel.p2.torpedoes == 6
    and hard_duel.p2.torpedoes == 10
}

# 45: Seated rival cannot switch viewer to read the hidden sub; own seat and spectator are allowed
expect {
    d0 = update(init(5), 1, "mode duel")
    seated = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"B\"}}")
    snooped = update(seated, 20, "as p1")
    own = update(seated, 20, "as p2")
    spec = update(seated, 20, "as spectator")
    snooped.viewer_id == 1
    and Str.contains(snooped.notice, "Viewer refused")
    and snooped.tape == seated.tape
    and own.viewer_id == 2
    and spec.viewer_id == 0
}

# 46: Reset and next preserve seats/mode/difficulty and restore exactly
expect {
    d0 = update(init(5), 1, "mode duel")
    seated = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"B\"}}")
    acted = update(seated, 10, "x")
    reset = update(acted, 10, "reset")
    tgt = coord_label(seated.p2.x, seated.p2.y)
    hit1 = update(seated, 10, "fire ${tgt}")
    reply = update(hit1, 20, "x")
    hit2 = update(reply, 10, "fire ${tgt}")
    rematch = update(hit2, 10, "next")
    reset.seed == 6 and reset.mode == 1 and reset.p1_pid == 10 and reset.p2_pid == 20
    and snapshot(restore(snapshot(reset))) == snapshot(reset)
    and hit2.phase == "p1"
    and rematch.seed == 6 and rematch.mode == 1 and rematch.difficulty == 3
    and rematch.p1_pid == 10 and rematch.p2_pid == 20
    and snapshot(restore(snapshot(rematch))) == snapshot(rematch)
}

# 47: Snapshots are SH2, round-trip exactly, and a forged extra hint token fails closed
expect {
    m1 = play_keys(init(7), "wdhxz")
    snap = snapshot(m1)
    Str.starts_with(snap, "SH2|")
    and restore(snap) == m1
    and restore("${snap}h") == init(0)
    and restore("SH2|7|0|2|0000000000000000|wdxz") == init(0)
}

# 48: Firing on the exposed ping sector is dangerous but not a guaranteed direct hit
expect {
    d0 = update(init(5), 1, "mode duel")
    seated = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"B\"}}")
    pinged = update(seated, 10, "x")
    flash = pinged.p1.last_ping
    shot = update(pinged, 20, "fire ${coord_label(flash % grid_w, flash / grid_w)}")
    flash == sector_center_idx(seated.p1.x, seated.p1.y)
    and shot.p1.hp >= 1
    and shot.phase == "in_progress"
}

# 49: Duel loss is reachable (P2 sinks P1) and next eases difficulty for the retry
expect {
    d0 = update(init(5), 1, "mode duel")
    seated = update(update(d0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":10,\"name\":\"A\"}}"), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":20,\"name\":\"B\"}}")
    tgt = coord_label(seated.p1.x, seated.p1.y)
    pinged = update(seated, 10, "x")
    hit1 = update(pinged, 20, "fire ${tgt}")
    decoyed = update(hit1, 10, "z")
    sunk = update(decoyed, 20, "fire ${tgt}")
    retry = update(sunk, 10, "next")
    sunk.phase == "p2"
    and sunk.p1.hp == 0
    and grade_for(sunk) != "-"
    and retry.mode == 1 and retry.seed == 6 and retry.difficulty == 1
    and snapshot(restore(snapshot(retry))) == snapshot(retry)
}

# Oracle: the reserved launch starts at seed zero with no live inputs.
# Ordinary saves stay compatible and participant commands survive restore.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = play_keys(local_start, "xddddssf")
    undo_local = update(update(local_start, 1, "x"), 1, "undo")
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and restore(snapshot(played)) == played
    and wants(played) == wants(local_start)
    and wants(update(played, 1, "reset")) == wants(local_start)
    and Str.starts_with(snapshot(live_start), "SH2|")
    and Str.starts_with(snapshot(played), "SHL|")
    and played.phase == "won" and played.ticks == 2
    and update(local_start, 1, join_event) == local_start
    and update(live_start, 0, join_event).p1_pid == 7
    and update(played, 1, "next").local_only
    and update(update(local_start, 1, "u"), 1, "v").local_only
    and undo_local.local_only and undo_local.undos == 1
    and restore(snapshot(undo_local)) == undo_local
}

# Endless mode auto-advances past sunk submarine without stopping on "won", banking score & tightening charges/turns.
expect {
    e0 = update(init(18446744073709551615), 1, "endless")
    e2 = play_keys(e0, "xddddssf")
    e0.endless
        and e2.phase == "in_progress"
        and e2.wave == 2
        and current_score(e2) >= 1000
        and e2.charges < init(0).charges
        and solo_wave_turns(e2.difficulty, e2.wave) < solo_wave_turns(e2.difficulty, 1)
        and restore(snapshot(e2)) == e2
}

# Oracle: OptionalCap refusal suppresses players in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":true}")
    Str.contains(wants(active), "players")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "players")
        and Str.contains(wants(granted), "players")
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
