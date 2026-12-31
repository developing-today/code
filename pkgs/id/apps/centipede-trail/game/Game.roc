import lib.RocNum
import lib.RocCap
import kit.Tape
import rng.Rng
import lib.RocText
import lib.Line
import kit.Record
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# Centipede Trail: shoot a segmented centipede winding down a mushroom field.
# Classic mode (default, Wave 1) preserves deterministic cabinet opening play.
# Campaign mode (press C) runs 3 escalating waves with 3 lives, smart enemy AI
# (bullet-dodging/chasing spider, density-seeking scorpion, lane-blocking flea,
# split-segment pincer heads), combo multipliers, dive-intercept bonuses,
# poisoned-mushroom purge rewards, and a Wave 3 Armored Queen boss.
Seg : { at : U64, right : Bool, down : Bool, head : Bool, dive : Bool }

Model : {
    seed : U64, difficulty : U64, rng : U64, hp : List(U8), poison : List(Bool),
    segs : List(Seg), at : U64, alive : Bool, bullet : U64, flea : U64, spider : U64,
    spider_right : Bool, spider_down : Bool, scorpion : U64, beats : U64, score : U64,
    kills : U64, intent : Str, phase : Str, path : Str,
    campaign : Bool, wave : U64, lives : U64, invuln : U64, queen_hp : U64,
    combo : U64, combo_timer : U64, splits : U64, pest_kills : U64,
    poison_cleared : U64, dive_kills : U64, cues : List(Str), event_msg : Str,
    hints_used : U64, carried_hints : U64,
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

cols : U64
cols = 15

rows : U64
rows = 14

cell_count : U64
cell_count = 210

## The top of the rows you can move in.
zone_top : U64
zone_top = 10

player_start : U64
player_start = 202

## A shot, visitor or segment that is not on the field.
gone : U64
gone = 999

max_beats : U64
max_beats = 900

max_path : U64
max_path = 1200

seed_count : U64
seed_count = 90

max_wave : U64
max_wave = 3

## Hints are capped per run and cost points, so they cannot be farmed.
max_hints : U64
max_hints = 3

hint_cost : U64
hint_cost = 25

hp_at : List(U8), U64 -> U8
hp_at = |hp, i| List.get(hp, i) ?? 0

flag_at : List(Bool), U64 -> Bool
flag_at = |flags, i| List.get(flags, i) ?? Bool.False

set_hp : List(U8), U64, U8 -> List(U8)
set_hp = |hp, at, value| List.map_with_index(hp, |h, i| if i == at { value } else { h })

set_flag : List(Bool), U64, Bool -> List(Bool)
set_flag = |flags, at, value| List.map_with_index(flags, |f, i| if i == at { value } else { f })

add_cue : List(Str), Str -> List(Str)
add_cue = |cues, cue| {
    is_terminal = cue == "win" or cue == "loss"
    if List.len(cues) < 4 {
        List.append(cues, cue)
    } else if is_terminal {
        List.append(List.drop_first(cues, 1), cue)
    } else {
        cues
    }
}

wave_segs : U64 -> List(Seg)
wave_segs = |wave|
    if wave <= 1 {
        List.map(RocList.indices(10), |k| { at: 9 - k, right: Bool.True, down: Bool.True, head: k == 0, dive: Bool.False })
    } else if wave == 2 {
        lead = List.map(RocList.indices(8), |k| { at: 7 - k, right: Bool.True, down: Bool.True, head: k == 0, dive: Bool.False })
        flank = List.map(RocList.indices(4), |k| { at: 11 + k, right: Bool.False, down: Bool.True, head: k == 0, dive: Bool.False })
        List.concat(lead, flank)
    } else {
        lead = List.map(RocList.indices(6), |k| { at: 20 - k, right: Bool.True, down: Bool.True, head: k == 0, dive: Bool.False })
        left = List.map(RocList.indices(4), |k| { at: 6 - k, right: Bool.True, down: Bool.True, head: k == 0, dive: Bool.False })
        right = List.map(RocList.indices(4), |k| { at: 11 + k, right: Bool.False, down: Bool.True, head: k == 0, dive: Bool.False })
        List.concat(List.concat(lead, left), right)
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    grown = List.fold(RocList.indices(cell_count), { rng: s + 1, hp: [] }, |acc, i| {
        row = i / cols
        if row >= 1 and row <= rows - 2 and i != player_start {
            d = Rng.park_miller_sample(acc.rng, 8)
            { rng: d.rng, hp: List.append(acc.hp, if d.index == 0 { 3 } else { 0 }) }
        } else {
            { ..acc, hp: List.append(acc.hp, 0) }
        }
    })
    {
        seed: s, difficulty, rng: grown.rng, hp: grown.hp, poison: List.repeat(Bool.False, cell_count),
        segs: wave_segs(1),
        at: player_start, alive: Bool.True, bullet: gone, flea: gone, spider: gone,
        spider_right: Bool.True, spider_down: Bool.True, scorpion: gone, beats: 0, score: 0,
        kills: 0, intent: "", phase: "in_progress", path: "",
        campaign: Bool.False, wave: 1, lives: 1, invuln: 0, queen_hp: 0,
        combo: 0, combo_timer: 0, splits: 0, pest_kills: 0,
        poison_cleared: 0, dive_kills: 0, cues: ["menu"], event_msg: "", hints_used: 0, carried_hints: 0,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

start_campaign : U64, U64 -> Model
start_campaign = |seed, difficulty| {
    base = start(seed, difficulty)
    { ..base, campaign: Bool.True, lives: 3, path: "c", event_msg: "CAMPAIGN W1: 3 lives + AI visitors + combo!" }
}

## Assist debt survives every fresh start (reset/next/campaign/difficulty):
## hints already spent stay spent, and each carried hint is a 25-point
## grade debt in the new run. Carried hints ride the snapshot tape as
## leading `j` marks (see tape_key), so restore rebuilds the same debt;
## typing `j` as a command is junk and changes nothing.
carry_assist : Model, Model -> Model
carry_assist = |fresh, old| {
    ..fresh,
    hints_used: old.hints_used,
    carried_hints: old.hints_used,
    path: "${Str.join_with(List.repeat("j", old.hints_used), "")}${fresh.path}",
}

## Difficulty past Hard (won via `next`) is Overdrive: visitors arrive faster.
overdrive : Model -> U64
overdrive = |m| if m.difficulty > 3 { m.difficulty - 3 } else { 0 }

## ---- the shot ------------------------------------------------------------------

acts : U64, U64 -> Bool
acts = |difficulty, beat| if difficulty == 1 { beat % 2 == 0 } else if difficulty == 2 { beat % 3 != 0 } else { Bool.True }

wave_acts : Model -> Bool
wave_acts = |m| if m.campaign and m.wave >= 3 { Bool.True } else if m.campaign and m.wave == 2 { m.beats % 4 != 0 } else { acts(m.difficulty, m.beats) }

combo_mult : Model -> U64
combo_mult = |m| if !m.campaign or m.combo <= 1 { 1 } else if m.combo >= 5 { 5 } else { m.combo }

bump_combo : Model -> { combo : U64, timer : U64 }
bump_combo = |m|
    if !m.campaign {
        { combo: m.combo, timer: m.combo_timer }
    } else {
        c = if m.combo >= 5 { 5 } else { m.combo + 1 }
        { combo: c, timer: 12 }
    }

seg_at : List(Seg), U64 -> Bool
seg_at = |segs, cell| List.any(segs, |s| s.at == cell)

## Removes the first segment on `cell`; the one behind it leads from now on.
## In Campaign mode, diving intercepts award +150 x combo and Wave 3 Queen head takes 3 hits.
kill_seg : Model, U64 -> Model
kill_seg = |m, cell| {
    numbered = List.map_with_index(m.segs, |s, i| { s, i })
    found = List.first(List.keep_if(numbered, |e| e.s.at == cell))
    k = match found {
        Ok(e) => e.i
        Err(_) => gone
    }
    hit_seg = match found {
        Ok(e) => e.s
        Err(_) => { at: gone, right: Bool.True, down: Bool.True, head: Bool.False, dive: Bool.False }
    }
    is_split = List.any(numbered, |e| e.i == k + 1)
    is_queen = m.campaign and m.wave >= 3 and m.queen_hp > 1 and k == 0 and hit_seg.head
    if is_queen {
        cues1 = add_cue(m.cues, "boss")
        { ..m, queen_hp: m.queen_hp - 1, score: m.score + 75, combo_timer: if m.combo > 0 { 12 } else { 0 }, cues: cues1, event_msg: "QUEEN ARMOR HIT! HP ${(m.queen_hp - 1).to_str()}" }
    } else {
        is_dive = m.campaign and hit_seg.dive
        cb = bump_combo(m)
        mult = if !m.campaign { 1 } else if cb.combo <= 1 { 1 } else { cb.combo }
        base_worth = if is_dive {
            150
        } else if m.campaign and m.wave >= 3 and m.queen_hp == 1 and k == 0 and hit_seg.head {
            300
        } else if hit_seg.head {
            100
        } else {
            10
        }
        worth = base_worth * mult
        left = List.map(List.keep_if(numbered, |e| e.i != k), |e| if e.i == k + 1 { { ..e.s, head: Bool.True } } else { e.s })
        qhp = if m.campaign and m.wave >= 3 and k == 0 and hit_seg.head { 0 } else { m.queen_hp }
        cue = if is_dive or cb.combo >= 3 { "combo" } else if hit_seg.head { "explosion" } else { "hit" }
        ev = if is_dive {
            "DIVE INTERCEPT +${worth.to_str()}"
        } else if m.campaign and cb.combo >= 2 {
            "COMBO x${mult.to_str()} +${worth.to_str()}"
        } else if hit_seg.head {
            "HEAD +${worth.to_str()}"
        } else {
            "Segment +${worth.to_str()} (the one behind leads now)"
        }
        {
            ..m,
            segs: left,
            queen_hp: qhp,
            score: m.score + worth,
            kills: m.kills + 1,
            splits: if is_split { m.splits + 1 } else { m.splits },
            dive_kills: if is_dive { m.dive_kills + 1 } else { m.dive_kills },
            combo: cb.combo,
            combo_timer: cb.timer,
            hp: set_hp(m.hp, cell, 3),
            poison: set_flag(m.poison, cell, Bool.False),
            cues: add_cue(m.cues, cue),
            event_msg: ev,
        }
    }
}

Hit : { m : Model, hit : Bool }

## What a shot does on reaching `cell`: the first thing there takes it.
strike : Model, U64 -> Hit
strike = |m, cell| {
    if seg_at(m.segs, cell) {
        { m: kill_seg(m, cell), hit: Bool.True }
    } else if cell == m.spider {
        cb = bump_combo(m)
        mult = if !m.campaign { 1 } else if cb.combo <= 1 { 1 } else { cb.combo }
        pts = 300 * mult
        {
            m: {
                ..m, spider: gone, score: m.score + pts, kills: m.kills + 1, pest_kills: m.pest_kills + 1,
                combo: cb.combo, combo_timer: cb.timer, cues: add_cue(m.cues, "explosion"),
                event_msg: "SPIDER +${pts.to_str()}!",
            },
            hit: Bool.True,
        }
    } else if cell == m.flea {
        cb = bump_combo(m)
        mult = if !m.campaign { 1 } else if cb.combo <= 1 { 1 } else { cb.combo }
        pts = 200 * mult
        {
            m: {
                ..m, flea: gone, score: m.score + pts, kills: m.kills + 1, pest_kills: m.pest_kills + 1,
                combo: cb.combo, combo_timer: cb.timer, cues: add_cue(m.cues, "explosion"),
                event_msg: "FLEA +${pts.to_str()}!",
            },
            hit: Bool.True,
        }
    } else if cell == m.scorpion {
        cb = bump_combo(m)
        mult = if !m.campaign { 1 } else if cb.combo <= 1 { 1 } else { cb.combo }
        pts = 1000 * mult
        {
            m: {
                ..m, scorpion: gone, score: m.score + pts, kills: m.kills + 1, pest_kills: m.pest_kills + 1,
                combo: cb.combo, combo_timer: cb.timer, cues: add_cue(m.cues, "score"),
                event_msg: "SCORPION +${pts.to_str()}!",
            },
            hit: Bool.True,
        }
    } else if hp_at(m.hp, cell) > 0 {
        left = hp_at(m.hp, cell) - 1
        was_poison = flag_at(m.poison, cell)
        if left == 0 {
            if was_poison {
                cb = bump_combo(m)
                mult = if !m.campaign { 1 } else if cb.combo <= 1 { 1 } else { cb.combo }
                pts = (if m.campaign { 15 } else { 1 }) * mult
                {
                    m: {
                        ..m, hp: set_hp(m.hp, cell, 0), poison: set_flag(m.poison, cell, Bool.False),
                        score: m.score + pts, poison_cleared: m.poison_cleared + 1,
                        combo: cb.combo, combo_timer: cb.timer, cues: add_cue(m.cues, "clear"),
                        event_msg: "POISON PURGED +${pts.to_str()}",
                    },
                    hit: Bool.True,
                }
            } else {
                { m: { ..m, hp: set_hp(m.hp, cell, 0), poison: set_flag(m.poison, cell, Bool.False), score: m.score + 1, cues: add_cue(m.cues, "hit"), event_msg: "Mushroom cleared +1" }, hit: Bool.True }
            }
        } else {
            { m: { ..m, hp: set_hp(m.hp, cell, left), cues: add_cue(m.cues, "hit"), event_msg: "Mushroom chipped" }, hit: Bool.True }
        }
    } else {
        { m, hit: Bool.False }
    }
}

shoot : Model -> Model
shoot = |m| {
    flown = List.fold(RocList.indices(3), { m, b: m.bullet, on: Bool.True }, |acc, _k| {
        if !(acc.on) {
            acc
        } else if acc.b < cols {
            { ..acc, b: gone, on: Bool.False }
        } else {
            up = acc.b - cols
            struck = strike(acc.m, up)
            if struck.hit { { m: struck.m, b: gone, on: Bool.False } } else { { m: struck.m, b: up, on: Bool.True } }
        }
    })
    { ..flown.m, bullet: flown.b }
}

## ---- the centipede & pincer AI -------------------------------------------------

pincer_ready : Model, Seg -> Bool
pincer_ready = |m, s|
    if !m.campaign or !s.head {
        Bool.False
    } else {
        pcol = m.at % cols
        scol = s.at % cols
        has_left = List.any(m.segs, |o| o.head and o.at % cols < pcol)
        has_right = List.any(m.segs, |o| o.head and o.at % cols > pcol)
        has_left and has_right and scol != pcol
    }

seg_move : Model, Seg -> Seg
seg_move = |m, s| {
    row = s.at / cols
    col = s.at % cols
    if s.dive {
        below = row + 1
        if below == rows - 1 {
            { ..s, at: below * cols + col, dive: Bool.False, down: Bool.False }
        } else {
            { ..s, at: below * cols + col }
        }
    } else {
        inside = if s.right { col + 1 < cols } else { col > 0 }
        ahead = if inside { if s.right { s.at + 1 } else { s.at - 1 } } else { s.at }
        if inside and hp_at(m.hp, ahead) == 0 {
            { ..s, at: ahead }
        } else {
            poisoned = inside and flag_at(m.poison, ahead)
            turn_up = if s.down { row == rows - 1 } else { row != zone_top }
            next_row = if turn_up { row - 1 } else { row + 1 }
            pincer_dive = m.campaign and m.wave >= 2 and row >= zone_top - 2 and row < rows - 2 and pincer_ready(m, s) and (m.beats + col) % 4 == 0
            { ..s, at: next_row * cols + col, right: !s.right, down: !turn_up, dive: (poisoned or pincer_dive) and next_row < rows - 1 }
        }
    }
}

## ---- visitors & AI -------------------------------------------------------------

col_lower_mushrooms : List(U8), U64 -> U64
col_lower_mushrooms = |hp, col|
    List.fold([5, 6, 7, 8, 9, 10, 11, 12], 0, |acc, r|
        if hp_at(hp, r * cols + col) > 0 { acc + 1 } else { acc })

## Flea AI: pick the sparsest lower firing lane (tie-broken near player col) to seed mushrooms.
flea_ai_spawn_col : Model -> U64
flea_ai_spawn_col = |m| {
    pcol = m.at % cols
    List.fold(RocList.indices(cols), { col: pcol, score: -999.I64 }, |acc, c| {
        cnt = col_lower_mushrooms(m.hp, c).to_i64_wrap()
        near_bonus = (14 - RocNum.abs_diff(c, pcol).to_i64_wrap()) * 2
        s = (8 - cnt) * 15 + near_bonus
        if s > acc.score { { col: c, score: s } } else { acc }
    }).col
}

flea_turn : Model -> Model
flea_turn = |m| {
    interval = (if m.campaign and m.wave >= 3 { 28 } else if m.campaign and m.wave == 2 { 32 } else { 40 }) - overdrive(m) * 5
    moved = if m.flea != gone {
        f = m.flea
        row = f / cols
        seeded = if row >= 1 and row <= rows - 2 and hp_at(m.hp, f) == 0 {
            d = Rng.park_miller_sample(m.rng, 3)
            { ..m, rng: d.rng, hp: if d.index == 0 { set_hp(m.hp, f, 3) } else { m.hp } }
        } else { m }
        { ..seeded, flea: if row < rows - 1 { f + cols } else { gone } }
    } else if m.beats % interval == 0 {
        if m.campaign {
            c = flea_ai_spawn_col(m)
            { ..m, flea: c, cues: add_cue(m.cues, "move") }
        } else {
            d = Rng.park_miller_sample(m.rng, cols)
            { ..m, rng: d.rng, flea: d.index }
        }
    } else { m }
    if moved.flea == moved.at and moved.invuln == 0 { { ..moved, alive: Bool.False } } else { moved }
}

eat : Model, U64 -> Model
eat = |m, cell| { ..m, hp: set_hp(m.hp, cell, 0), poison: set_flag(m.poison, cell, Bool.False) }

## Spider AI: evaluates candidate diagonal moves, dodging active vertical shots,
## chasing the player's column, and prioritizing mushroom clears in the player zone.
spider_ai_move : Model -> Model
spider_ai_move = |m| {
    row = m.spider / cols
    col = m.spider % cols
    prow = m.at / cols
    pcol = m.at % cols
    bcol = if m.bullet != gone { m.bullet % cols } else { 99 }
    brow = if m.bullet != gone { m.bullet / cols } else { 0 }
    dc = if m.spider_right { 1.I64 } else { -1.I64 }
    nc_i = col.to_i64_wrap() + dc
    if nc_i < 0 or nc_i >= cols.to_i64_wrap() {
        { ..m, spider: gone }
    } else {
        nc = nc_i.to_u64_wrap()
        cand_rows = List.keep_if([if row > zone_top { row - 1 } else { row }, if row < rows - 1 { row + 1 } else { row }], |r| r != row)
        best = List.fold(cand_rows, { row: row, down: m.spider_down, score: -9999.I64 }, |acc, nr| {
            cell = nr * cols + nc
            ## Bullet dodge: avoid stepping directly into an ascending shot line.
            in_line = m.bullet != gone and nc == bcol and nr <= brow and brow - nr <= 5
            dodge_pen = if in_line { 500.I64 } else { 0.I64 }
            ## Chase/weave pressure toward player zone.
            chase = (20 - RocNum.abs_diff(nc, pcol).to_i64_wrap() - RocNum.abs_diff(nr, prow).to_i64_wrap()) * 5
            mush_bonus = if hp_at(m.hp, cell) > 0 { 45.I64 } else { 0.I64 }
            weave = if (m.beats % 4 < 2) == (nr > row) { 25.I64 } else { 0.I64 }
            s = chase + mush_bonus + weave - dodge_pen
            if s > acc.score { { row: nr, down: nr > row, score: s } } else { acc }
        })
        cell = best.row * cols + nc
        eat({ ..m, spider: cell, spider_down: best.down }, cell)
    }
}

spider_turn : Model -> Model
spider_turn = |m| {
    interval = (if m.campaign and m.wave >= 3 { 20 } else if m.campaign and m.wave == 2 { 24 } else { 30 }) - overdrive(m) * 5
    offset = interval / 2
    moved = if m.spider != gone {
        if m.campaign {
            spider_ai_move(m)
        } else {
            row = m.spider / cols
            col = m.spider % cols
            turn_up = if m.spider_down { row == rows - 1 } else { row != zone_top }
            next_row = if turn_up { row - 1 } else { row + 1 }
            stays = if m.spider_right { col + 1 < cols } else { col > 0 }
            if stays {
                cell = next_row * cols + (if m.spider_right { col + 1 } else { col - 1 })
                eat({ ..m, spider: cell, spider_down: !turn_up }, cell)
            } else {
                { ..m, spider: gone, spider_down: !turn_up }
            }
        }
    } else if m.beats % interval == offset {
        d = Rng.park_miller_sample(m.rng, 2)
        cell = (zone_top + 1) * cols + (if d.index == 0 { 0 } else { cols - 1 })
        eat({ ..m, rng: d.rng, spider_right: d.index == 0, spider_down: Bool.True, spider: cell }, cell)
    } else { m }
    if moved.spider == moved.at and moved.invuln == 0 { { ..moved, alive: Bool.False } } else { moved }
}

poison_at : Model, U64 -> Model
poison_at = |m, cell| if hp_at(m.hp, cell) > 0 { { ..m, poison: set_flag(m.poison, cell, Bool.True) } } else { m }

## Scorpion AI: scan upper rows 1..8 and pick the row with the most unpoisoned mushrooms.
scorpion_ai_row : Model -> U64
scorpion_ai_row = |m|
    List.fold([1, 2, 3, 4, 5, 6, 7, 8], { row: 1, cnt: 0 }, |acc, r| {
        cnt = List.fold(RocList.indices(cols), 0, |c_acc, c| {
            idx = r * cols + c
            if hp_at(m.hp, idx) > 0 and !flag_at(m.poison, idx) { c_acc + 1 } else { c_acc }
        })
        if cnt > acc.cnt { { row: r, cnt } } else { acc }
    }).row

scorpion_turn : Model -> Model
scorpion_turn = |m| {
    interval = (if m.campaign and m.wave >= 3 { 45 } else if m.campaign and m.wave == 2 { 55 } else { 70 }) - overdrive(m) * 10
    offset = interval / 2
    if m.scorpion != gone {
        if m.scorpion % cols + 1 < cols {
            poison_at({ ..m, scorpion: m.scorpion + 1 }, m.scorpion + 1)
        } else {
            { ..m, scorpion: gone }
        }
    } else if m.beats % interval == offset {
        if m.campaign {
            r = scorpion_ai_row(m)
            cell = r * cols
            poison_at({ ..m, scorpion: cell }, cell)
        } else {
            d = Rng.park_miller_sample(m.rng, 8)
            cell = (1 + d.index) * cols
            poison_at({ ..m, rng: d.rng, scorpion: cell }, cell)
        }
    } else { m }
}

## ---- a beat --------------------------------------------------------------------

walk : Model, Str -> Model
walk = |m, key| {
    row = m.at / cols
    col = m.at % cols
    ok = if key == "w" { row > zone_top } else if key == "a" { col > 0 } else if key == "s" { row < rows - 1 } else { col + 1 < cols }
    t = if key == "w" { m.at - cols } else if key == "a" { m.at - 1 } else if key == "s" { m.at + cols } else { m.at + 1 }
    if !ok {
        { ..m, event_msg: "Blocked: that step leaves your four rows or the field." }
    } else if hp_at(m.hp, t) > 0 {
        { ..m, event_msg: "Blocked: a mushroom is in the way. Shoot it down first." }
    } else {
        touched = m.invuln == 0 and (seg_at(m.segs, t) or t == m.spider or t == m.flea or t == m.scorpion)
        { ..m, at: t, alive: m.alive and !touched }
    }
}

advance_wave : Model -> Model
advance_wave = |m| {
    next_w = m.wave + 1
    bonus = 500 * m.wave
    new_lives = if m.lives < 3 { m.lives + 1 } else { 3 }
    is_boss = next_w % max_wave == 0
    boss_tier = if is_boss { next_w / max_wave } else { 0 }
    boss_hp = if is_boss { 3 + (if boss_tier > 1 { if boss_tier - 1 > 5 { 5 } else { boss_tier - 1 } } else { 0 }) } else { 0 }
    next_segs = wave_segs(next_w)
    clean_hp = List.fold(next_segs, m.hp, |h, s| set_hp(h, s.at, 0))
    clean_p = List.fold(next_segs, m.poison, |p, s| set_flag(p, s.at, Bool.False))
    event_msg =
        if next_w == max_wave { "WAVE 3: SWARM QUEEN BOSS! +${bonus.to_str()}" }
        else if is_boss { "WAVE ${next_w.to_str()}: OVERCLOCK QUEEN BOSS! +${bonus.to_str()}" }
        else if next_w > max_wave { "WAVE ${next_w.to_str()} (OVERCLOCK)! +${bonus.to_str()} +1 LIFE" }
        else { "WAVE ${next_w.to_str()}! +${bonus.to_str()} +1 LIFE" }
    {
        ..m,
        wave: next_w,
        segs: next_segs,
        hp: clean_hp,
        poison: clean_p,
        queen_hp: boss_hp,
        bullet: gone,
        spider: gone,
        flea: gone,
        scorpion: gone,
        invuln: 6,
        lives: new_lives,
        score: m.score + bonus,
        cues: add_cue(m.cues, if is_boss { "boss" } else { "levelup" }),
        event_msg: event_msg,
    }
}

respawn_player : Model -> Model
respawn_player = |m| {
    rem = if m.lives > 0 { m.lives - 1 } else { 0 }
    if rem == 0 {
        { ..m, lives: 0, alive: Bool.False, phase: "lost", cues: add_cue(m.cues, "loss"), event_msg: "GAME OVER." }
    } else {
        cleared_hp = set_hp(m.hp, player_start, 0)
        cleared_p = set_flag(m.poison, player_start, Bool.False)
        {
            ..m,
            lives: rem,
            alive: Bool.True,
            at: player_start,
            bullet: gone,
            spider: gone,
            flea: gone,
            invuln: 8,
            combo: 0,
            combo_timer: 0,
            hp: cleared_hp,
            poison: cleared_p,
            cues: add_cue(m.cues, "hurt"),
            event_msg: "HIT! ${rem.to_str()} lives left (shielded)",
        }
    }
}

tick : Model -> Model
tick = |m| {
    dec_timer = if m.combo_timer > 0 { m.combo_timer - 1 } else { 0 }
    dec_combo = if dec_timer == 0 { 0 } else { m.combo }
    dec_inv = if m.invuln > 0 { m.invuln - 1 } else { 0 }
    beat = { ..m, beats: m.beats + 1, intent: "", path: "${m.path}.", cues: [], combo: dec_combo, combo_timer: dec_timer, invuln: dec_inv }
    key = m.intent
    acted = if key == "w" or key == "a" or key == "s" or key == "d" {
        walk(beat, key)
    } else if key == "x" and m.bullet == gone {
        { ..beat, bullet: m.at, cues: ["shoot"] }
    } else if key == "x" {
        { ..beat, event_msg: "Shot already in flight: one shot at a time." }
    } else { beat }
    shot = if acted.alive and acted.bullet != gone { shoot(acted) } else { acted }
    crawled = if shot.alive and wave_acts(shot) {
        moved = List.map(shot.segs, |s| seg_move(shot, s))
        hit_p = shot.invuln == 0 and List.any(moved, |s| s.at == shot.at)
        { ..shot, segs: moved, alive: !hit_p }
    } else { shot }
    fleas = if crawled.alive { flea_turn(crawled) } else { crawled }
    spiders = if fleas.alive { spider_turn(fleas) } else { fleas }
    after = if spiders.alive { scorpion_turn(spiders) } else { spiders }
    if !after.alive {
        if after.campaign {
            respawn_player(after)
        } else {
            { ..after, lives: 0, phase: "lost", cues: add_cue(after.cues, "loss"), event_msg: "CAUGHT." }
        }
    } else if List.is_empty(after.segs) {
        if after.campaign {
            advance_wave(after)
        } else {
            { ..after, phase: "won", score: after.score + 500, cues: add_cue(after.cues, "win"), event_msg: "CENTIPEDE CLEAR! +500" }
        }
    } else if !after.campaign and after.beats >= max_beats {
        { ..after, phase: "lost", cues: add_cue(after.cues, "loss"), event_msg: "TIME UP." }
    } else { after }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Arrow escapes, direction words, uppercase letters, and space map onto the
## tape keys so buttons/keyboard/text all record identically. Pause (`p`) and
## Help (`h`) are tape parity flags (snapshot-safe, overflow-proof).
canon : Str -> Str
canon = |key|
    if key == "up" or key == "\u(1b)[A" { "w" }
    else if key == "left" or key == "\u(1b)[D" { "a" }
    else if key == "down" or key == "\u(1b)[B" { "s" }
    else if key == "right" or key == "\u(1b)[C" { "d" }
    else if key == " " or key == "space" { "x" }
    else if key == "\u(1b)" { "esc" }
    else {
        lo = RocText.lowercase(Str.trim(key))
        if lo == "up" or lo == "[w]" { "w" }
        else if lo == "left" or lo == "[a]" { "a" }
        else if lo == "down" or lo == "[s]" { "s" }
        else if lo == "right" or lo == "[d]" { "d" }
        else if lo == "space" or lo == "fire" or lo == "shoot" or lo == "/fire" or lo == "[x]" { "x" }
        else if lo == "pause" or lo == "/pause" or lo == "[p]" { "p" }
        else if lo == "help" or lo == "/help" or lo == "?" or lo == "[h]" { "h" }
        else if lo == "escape" or lo == "esc" or lo == "[esc]" { "esc" }
        else if lo == "campaign" or lo == "arcade" or lo == "/campaign" or lo == "[c]" { "c" }
        else if lo == "hint" or lo == "/hint" or lo == "[hint]" { "i" }
        else if lo == "difficulty" or lo == "[v]" { "v" }
        else if lo == "restart" or lo == "retry" or lo == "/reset" or lo == "[reset]" { "reset" }
        else if lo == "n" or lo == "/next" or lo == "[next]" { "next" }
        else if lo == "north" { "w" }
        else if lo == "south" { "s" }
        else if lo == "west" { "a" }
        else if lo == "east" { "d" }
        else { lo }
    }

count_byte : Str, U8 -> U64
count_byte = |text, needle| List.len(List.keep_if(Str.to_utf8(text), |b| b == needle))

started : Model -> Bool
started = |m| List.any(Str.to_utf8(m.path), |b| b != 104 and b != 112 and b != 105 and b != 106)

toggle_byte : Str, U8 -> Str
toggle_byte = |path, byte| {
    bytes = Str.to_utf8(path)
    next_bytes = if List.contains(bytes, byte) {
        List.drop_if(bytes, |b| b == byte)
    } else {
        List.append(bytes, byte)
    }
    Str.from_utf8(next_bytes) ?? path
}

paused : Model -> Bool
paused = |m| count_byte(m.path, 112) % 2 == 1

help_open : Model -> Bool
help_open = |m| count_byte(m.path, 104) % 2 == 1

## Junk/mistimed input is an ERROR with zero gameplay change: no beat, no
## tape byte, no score or hint spent, snapshot identical. Only the
## feedback line differs, and it is not recorded, so a snapshot restores
## the run itself, not the last typo.
reject : Model, Str -> Model
reject = |m, msg| { ..m, event_msg: "ERROR: ${msg}" }

## Tactical hint from the visible field only: where the nearest head is
## relative to you, or to get clear of a diver. Never a route or answer.
hint_text : Model -> Str
hint_text = |m| {
    left_after = max_hints - (m.hints_used + 1)
    head = List.fold(m.segs, { col: 99, dist: 99 }, |acc, seg| {
        if seg.head and RocNum.abs_diff(seg.at % cols, m.at % cols) < acc.dist {
            { col: seg.at % cols, dist: RocNum.abs_diff(seg.at % cols, m.at % cols) }
        } else { acc }
    })
    diving = List.any(m.segs, |seg| seg.dive)
    in_zone = List.any(m.segs, |seg| seg.at / cols >= zone_top)
    tip = if diving {
        "a segment is diving: leave its column, then shoot it for the intercept"
    } else if in_zone {
        "segments are in your rows: keep moving sideways and fire up their column"
    } else if m.bullet != gone {
        "your shot is in flight: reposition under the next head while it climbs"
    } else if head.col == 99 {
        "no heads left to track: pick off the stragglers"
    } else if head.col == m.at % cols {
        "you are under a head (column ${head.col.to_str()}): fire, unless a mushroom blocks the lane"
    } else if head.col < m.at % cols {
        "nearest head is left of you (column ${head.col.to_str()}): move a, then fire from its column"
    } else {
        "nearest head is right of you (column ${head.col.to_str()}): move d, then fire from its column"
    }
    "HINT (-${hint_cost.to_str()} pts, ${left_after.to_str()} left); cap+debt carry across reset/next: ${tip}."
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canon(raw)
    if RocCap.is_beat(key) {
        # The clock is not a player command: it never ticks a title,
        # paused, help, or finished screen, and it is never an error.
        if started(m) and m.phase == "in_progress" and !(paused(m)) and !(help_open(m)) {
            capped(tick(m))
        } else { m }
    } else if key == "reset" or key == "r" {
        # Reset replays this exact seed/difficulty/mode, but spent hints
        # and their grade debt carry over: no hint farming by resetting.
        carry_assist(if m.campaign { start_campaign(m.seed, m.difficulty) } else { start(m.seed, m.difficulty) }, m)
    } else if key == "c" and (!(started(m)) or m.phase != "in_progress") {
        carry_assist(start_campaign(m.seed, m.difficulty), m)
    } else if key == "next" and m.phase != "in_progress" {
        # Next is a new field (seed + 1) keeping mode; a win escalates
        # difficulty (Hard, then Overdrive, capped at 5), a loss eases it
        # one step (floored at Easy). Assist debt carries either way.
        stepped = if m.phase == "won" and m.difficulty < 5 { m.difficulty + 1 } else if m.phase == "lost" and m.difficulty > 1 { m.difficulty - 1 } else { m.difficulty }
        carry_assist(if m.campaign { start_campaign(m.seed + 1, stepped) } else { start(m.seed + 1, stepped) }, m)
    } else if key == "h" {
        capped({ ..m, path: toggle_byte(m.path, 104), cues: ["click"], event_msg: "" })
    } else if key == "esc" {
        if help_open(m) {
            capped({ ..m, path: toggle_byte(m.path, 104), cues: ["click"], event_msg: "" })
        } else if m.phase == "in_progress" {
            capped({ ..m, path: toggle_byte(m.path, 112), cues: ["click"], event_msg: "" })
        } else {
            reject(m, "nothing to close here. next, reset, or c starts a run.")
        }
    } else if key == "i" {
        if m.phase != "in_progress" {
            reject(m, "the run is over. next, reset, or c starts a run.")
        } else if paused(m) or help_open(m) {
            reject(m, "close pause/help first; no hint was spent.")
        } else if !(started(m)) {
            reject(m, "make a move, fire, or start campaign (c) before asking for a hint.")
        } else if m.hints_used >= max_hints {
            reject(m, "all ${max_hints.to_str()} hints are spent this run.")
        } else {
            capped({
                ..m,
                hints_used: m.hints_used + 1,
                score: if m.score >= hint_cost { m.score - hint_cost } else { 0 },
                path: "${m.path}i",
                event_msg: hint_text(m),
            })
        }
    } else if m.phase != "in_progress" {
        reject(m, "the run is over. next, reset, or c starts a run (h for help).")
    } else if key == "p" {
        capped({ ..m, path: toggle_byte(m.path, 112), cues: ["click"], event_msg: "" })
    } else if paused(m) or help_open(m) {
        reject(m, if help_open(m) { "help is open: h or esc closes it first." } else { "paused: p or esc resumes first." })
    } else if key == "v" {
        if !(started(m)) {
            carry_assist(start(m.seed, 1 + m.difficulty % 3), m)
        } else {
            reject(m, "difficulty is locked once the run starts. reset, then v.")
        }
    } else if key == "c" {
        reject(m, "campaign (c) only starts before a run or after it ends.")
    } else if key == "next" {
        reject(m, "next only works after a win or loss. reset restarts this field.")
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" {
        capped({ ..m, intent: key, path: "${m.path}${key}", cues: [], event_msg: "" })
    } else {
        reject(m, "unknown command. Use the Buttons row below, or h for help.")
    }
}

wants : Model -> Str
wants = |m| OptionalCap.guard_wants(Bool.True, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !(paused(m)) and !(help_open(m)), 250)

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 4 { "Overdrive" } else if m.difficulty >= 5 { "Overdrive+" } else { Record.level_name(m.difficulty) }

goals_done : Model -> U64
goals_done = |m|
    (if m.splits >= 1 { 1 } else { 0 })
        + (if m.pest_kills >= 1 { 1 } else { 0 })
        + (if m.poison_cleared >= 1 { 1 } else { 0 })
        + (if m.dive_kills >= 1 or m.wave >= 3 { 1 } else { 0 })

mushroom : Model, U64 -> U8
mushroom = |m, i| {
    h = hp_at(m.hp, i)
    p = flag_at(m.poison, i)
    if h == 0 { 46 }
    else if h == 3 { if p { 80 } else { 77 } }
    else if h == 2 { if p { 112 } else { 109 } }
    else if p { 59 } else { 44 }
}

square : Model, U64 -> U8
square = |m, i| {
    if i == m.at {
        if m.alive { 64 } else { 88 }
    } else {
        match List.last(List.keep_if(m.segs, |s| s.at == i)) {
            Ok(s) =>
                if m.campaign and m.wave >= 3 and m.queen_hp > 0 and s.head and List.first(m.segs) == Ok(s) {
                    81
                } else if s.head {
                    79
                } else {
                    111
                }
            Err(_) => {
                if i == m.spider { 83 }
                else if i == m.flea { 70 }
                else if i == m.scorpion { 90 }
                else if i == m.bullet { 124 }
                else { mushroom(m, i) }
            }
        }
    }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(rows), |row| RocText.text_of(List.map(RocList.indices(cols), |col| square(m, row * cols + col)))), "\n")

mushrooms : Model -> U64
mushrooms = |m| List.len(List.keep_if(m.hp, |h| h > 0))

## Provisional while playing, final at win/loss. Grade score is the raw
## score minus carried hint debt, scaled by difficulty (Easy counts half,
## Hard/Overdrive more), so neither hints nor Easy farming buy a grade.
## S needs a win; the bands run S/A/B/C/D/E/F.
grade_score : Model -> U64
grade_score = |m| {
    debt = m.carried_hints * hint_cost
    raw = if m.score >= debt { m.score - debt } else { 0 }
    raw * m.difficulty / 2
}

grade : Model -> Str
grade = |m|
    if m.phase == "won" and grade_score(m) >= 1500 { "S" }
    else if grade_score(m) >= 1200 { "A" }
    else if grade_score(m) >= 900 { "B" }
    else if grade_score(m) >= 600 { "C" }
    else if grade_score(m) >= 300 { "D" }
    else if grade_score(m) >= 100 { "E" }
    else { "F" }

goal_line : Model -> Str
goal_line = |m|
    if m.campaign {
        "GOAL: clear wave ${m.wave.to_str()} of ${max_wave.to_str()} (every segment) before your ${m.lives.to_str()} lives run out."
    } else {
        "GOAL: shoot every segment before one touches you (one life, ${max_beats.to_str()} beats)."
    }

## Shown on its own line so a score message can never mask it.
danger_line : Model -> Str
danger_line = |m|
    if List.any(m.segs, |seg| seg.dive) {
        "DANGER: a segment is diving to the bottom row - leave its column!"
    } else if List.any(m.segs, |seg| seg.at / cols >= zone_top) {
        "DANGER: segments in your rows - keep moving!"
    } else if m.spider != gone {
        "DANGER: spider in your rows!"
    } else if m.flea != gone and m.flea / cols >= zone_top {
        "DANGER: flea dropping into your rows!"
    } else { "DANGER: none right now." }

## Declared controls, state-aware: every label works exactly as typed.
buttons : Model -> Str
buttons = |m|
    if help_open(m) and m.phase != "in_progress" {
        "Buttons: [h] [esc] [next] [reset] [c]"
    } else if help_open(m) {
        "Buttons: [h] [esc] [p] [reset]"
    } else if m.phase != "in_progress" {
        "Buttons: [next] [reset] [c] [h]"
    } else if paused(m) {
        "Buttons: [p] [esc] [h] [reset]"
    } else if !(started(m)) {
        "Buttons: [w] [a] [s] [d] [x] [c] [v] [p] [h] [reset]"
    } else if m.hints_used >= max_hints {
        # No dead buttons: an exhausted hint leaves the row.
        "Buttons: [w] [a] [s] [d] [x] [p] [h] [reset]"
    } else {
        "Buttons: [w] [a] [s] [d] [x] [hint] [p] [h] [reset]"
    }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if Str.starts_with(m.event_msg, "ERROR:") { m.event_msg }
    else if help_open(m) { "HELP OPEN. h, ?, or esc closes." }
    else if m.phase == "won" { "Won! GRADE: ${grade(m)} at ${m.score.to_str()} pts. next escalates, reset replays, c is Campaign." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. GRADE: ${grade(m)}. next or reset to retry." }
    else if m.phase == "lost" and m.alive { "Time is up. GRADE: ${grade(m)}. next or reset to retry." }
    else if m.phase == "lost" { "Caught. GRADE: ${grade(m)}. next, reset, or c for 3-life Campaign." }
    else if paused(m) { "PAUSED. p or esc resumes." }
    else if m.event_msg != "" { m.event_msg }
    else if !(started(m)) { "Queue a step (w/a/s/d) or shot (x) for the next beat; v sets difficulty, c starts Campaign." }
    else { "A hit segment turns into a mushroom and the one behind leads." }

help_overlay : Str
help_overlay = Str.join_with([
    "+---------- CENTIPEDE TRAIL HELP ----------+",
    "| Buttons row = exact commands. Words too: |",
    "| up/left/down/right, fire, pause, help,   |",
    "| campaign, hint, difficulty, next, reset. |",
    "| w/a/s/d move, x fires (one shot in air). |",
    "| Last key before a beat counts; queued    |",
    "| step shows in the status line.           |",
    "| c = 3-life Campaign, waves 1-3 + Queen.  |",
    "| v = difficulty, only before you start.   |",
    "| hint: max 3 ever, -25 pts; debt carries. |",
    "| next: after win/loss, new seed; a win    |",
    "|   raises difficulty, a loss eases it.    |",
    "|   reset replays seed/mode, debt carries. |",
    "| @ you  | shot  O head  o body  Q Queen   |",
    "| M/m/, mushroom   P/p/; poison (dives!)   |",
    "| F flea 200  S spider 300  Z scorpion 1k  |",
    "| GRADE S-F: score-debt, scaled by level.  |",
    "+------------------------------------------+",
], "\n")

view : Model -> Str
view = |m| {
    mode_tag = if m.campaign { "W${m.wave.to_str()}/${max_wave.to_str()} HP${m.lives.to_str()}" } else { level(m) }
    combo_s = if m.campaign and m.combo >= 2 { "  x${combo_mult(m).to_str()}" } else { "" }
    queued = if m.intent == "" { "" } else { "  Queued ${m.intent}" }
    hints_left = if m.hints_used >= max_hints { 0 } else { max_hints - m.hints_used }
    status_a = "Seed ${m.seed.to_str()}  Beat ${m.beats.to_str()}  Segments ${List.len(m.segs).to_str()}"
    status_b = "Mushrooms ${mushrooms(m).to_str()}  Goals ${goals_done(m).to_str()}/4  Hints ${hints_left.to_str()}  HintDebt ${(m.carried_hints * hint_cost).to_str()}${combo_s}${queued}"
    status = "${status_a}  ${status_b}"
    body = if help_open(m) { "${board(m)}\n${help_overlay}" } else { board(m) }
    controls_line = "Controls: w/a/s/d move, x fire, p pause, v diff, c campaign, ? help"
    "CENTIPEDE TRAIL  ${mode_tag}  SCORE: ${m.score.to_str()} pts  GRADE: ${grade(m)}\n${goal_line(m)}\n${body}\n${status}\n${notice(m)}\n${danger_line(m)}\n${buttons(m)}\n${controls_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

## ---- adaptive MML music, cues & declarative scene-canvas JSON -----------------

music_mml : Model -> Str
music_mml = |m|
    if m.phase == "won" {
        "t144 v11 o5 l8 c e g o6 c4 o5 g o6 c2"
    } else if m.phase == "lost" {
        "t100 v10 o3 l4 g f e- d2"
    } else if m.campaign and m.wave >= 3 {
        "t180 v12 o3 l16 e e g e a e g# e b e a e g e f# e d d f d a d g d"
    } else if List.any(m.segs, |s| s.at / cols >= rows - 4) {
        "t168 v12 o4 l16 c e g c8 o3 b8 g# o4 c e b8 a8 g# f# e"
    } else if m.campaign and m.wave == 2 {
        "t156 v11 o4 l8 d f a g f e d o3 a o4 c e g f e4 d4"
    } else {
        "t140 v10 o4 l8 c e g e a g e d c e g e f d o3 b o4 c"
    }

intensity_str : Model -> Str
intensity_str = |m|
    if m.phase != "in_progress" {
        "0.25"
    } else if m.campaign and m.wave >= 3 {
        "0.92"
    } else if List.any(m.segs, |s| s.at / cols >= rows - 4) {
        "0.80"
    } else if m.campaign and m.wave == 2 {
        "0.62"
    } else {
        "0.40"
    }

scene_theme : Model -> Str
scene_theme = |m|
    if m.wave >= 3 { "dusk" } else if m.wave == 2 { "copper" } else { "grove" }

scene_bg : Model -> Str
scene_bg = |m|
    if m.wave >= 3 { "#110e30" } else if m.wave == 2 { "#211411" } else { "#15182f" }

scene_tile_row : Model, U64 -> Str
scene_tile_row = |m, r| {
    chars = List.map(RocList.indices(cols), |c| {
        idx = r * cols + c
        h = hp_at(m.hp, idx)
        p = flag_at(m.poison, idx)
        if h == 0 { " " }
        else if h == 3 { if p { "P" } else { "M" } }
        else if h == 2 { if p { "p" } else { "m" } }
        else if p { ";" } else { "," }
    })
    Line.json_quote(Str.join_with(chars, ""))
}

ent_json : Str, Str, Str, U64, U64, Str, U64, U64, Bool, Bool -> Str
ent_json = |id, kind, role, cell, dir_flag, tint, hp_val, max_hp, angry, shield| {
    x = cell % cols
    y = cell / cols
    dir = if dir_flag == 0 { "-1" } else { "1" }
    Str.join_with([
        "{\"id\":${Line.json_quote(id)}",
        "\"kind\":${Line.json_quote(kind)}",
        "\"role\":${Line.json_quote(role)}",
        "\"x\":${x.to_str()},\"y\":${y.to_str()}",
        "\"w\":1,\"h\":1,\"dir\":${dir}",
        "\"hp\":${hp_val.to_str()},\"maxHp\":${max_hp.to_str()}",
        "\"tint\":${Line.json_quote(tint)}",
        "\"angry\":${if angry { "true" } else { "false" }}",
        "\"shield\":${if shield { "true" } else { "false" }}}",
    ], ",")
}

scene_json : Model -> Str
scene_json = |m| {
    rows_j = "[${Str.join_with(List.map(RocList.indices(rows), |r| scene_tile_row(m, r)), ",")}]"
    tile_colors = "{\"M\":\"#6ab844\",\"m\":\"#d8864e\",\",\":\"#9dacc2\",\"P\":\"#ff7ca6\",\"p\":\"#d497ff\",\";\":\"#9252b6\"}"
    danger = List.any(m.segs, |s| s.at / cols >= rows - 4)
    zone_col = if danger { "#e44948" } else { "#35d6bd" }
    beams_j = "[{\"x\":0,\"y\":${zone_top.to_str()},\"w\":${cols.to_str()},\"h\":4,\"color\":\"${zone_col}\",\"alpha\":0.16,\"kind\":\"rect\"}]"
    p_ent = ent_json("player", "player", "player", m.at, 1, "#5bbaf8", m.lives, if m.campaign { 3 } else { 1 }, Bool.False, m.invuln > 0)
    seg_ents = List.map_with_index(m.segs, |s, i| {
        is_q = m.campaign and m.wave >= 3 and m.queen_hp > 0 and i == 0 and s.head
        role = if is_q { "boss" } else { "enemy" }
        kind = if is_q { "queen" } else if s.head { "head" } else { "segment" }
        tint = if is_q { "#ff7ca6" } else if s.dive { "#ff8837" } else if s.head { "#ffc94c" } else { "#c4ea75" }
        ehp = if is_q { m.queen_hp } else { 1 }
        emhp = if is_q { 3 } else { 1 }
        ent_json("seg-${i.to_str()}", kind, role, s.at, if s.right { 1 } else { 0 }, tint, ehp, emhp, s.dive, Bool.False)
    })
    vis_ents = List.join([
        if m.spider != gone { [ent_json("spider", "spider", "hazard", m.spider, if m.spider_right { 1 } else { 0 }, "#e44948", 1, 1, Bool.True, Bool.False)] } else { [] },
        if m.flea != gone { [ent_json("flea", "flea", "hazard", m.flea, 1, "#c2eaff", 1, 1, Bool.False, Bool.False)] } else { [] },
        if m.scorpion != gone { [ent_json("scorpion", "scorpion", "hazard", m.scorpion, 1, "#ffc94c", 1, 1, Bool.True, Bool.False)] } else { [] },
    ])
    ents_j = "[${Str.join_with(List.join([[p_ent], seg_ents, vis_ents]), ",")}]"
    projs_j = if m.bullet != gone {
        bx = m.bullet % cols
        by = m.bullet / cols
        "[{\"kind\":\"bolt\",\"x\":${bx.to_str()},\"y\":${by.to_str()},\"w\":0.4,\"h\":0.8,\"color\":\"#fff191\"}]"
    } else {
        "[]"
    }
    is_boss = m.campaign and m.wave >= 3 and m.queen_hp > 0
    hud_j = if is_boss {
        "{\"bossHp\":${m.queen_hp.to_str()},\"bossMaxHp\":3,\"bossLabel\":\"SWARM QUEEN\"}"
    } else {
        "{\"bossHp\":0,\"bossMaxHp\":0,\"bossLabel\":\"\"}"
    }
    Str.join_with([
        "{\"w\":${cols.to_str()},\"h\":${rows.to_str()}",
        "\"theme\":${Line.json_quote(scene_theme(m))}",
        "\"bg\":${Line.json_quote(scene_bg(m))}",
        "\"stage\":${Line.json_quote(m.wave.to_str())}",
        "\"zone\":${Line.json_quote(if m.campaign { "campaign" } else { "classic" })}",
        "\"layers\":[{\"name\":\"mushrooms\",\"w\":${cols.to_str()},\"h\":${rows.to_str()},\"cells\":${rows_j},\"tileColors\":${tile_colors}}]",
        "\"beams\":${beams_j}",
        "\"entities\":${ents_j}",
        "\"projectiles\":${projs_j}",
        "\"hud\":${hud_j}}",
    ], ",")
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = m.score.to_str()
    mml = music_mml(m)
    is_boss = m.campaign and m.wave >= 3 and m.queen_hp > 0
    cues_j = "[${Str.join_with(List.map(m.cues, Line.json_quote), ",")}]"
    music_j = "{\"theme\":\"retro8bit\",\"boss\":${if is_boss { "true" } else { "false" }},\"intensity\":${intensity_str(m)},\"mml\":${Line.json_quote(mml)}}"
    summary = Line.json_quote("Centipede Trail ${m.phase} on ${level(m)}, ${pts} points, grade ${grade(m)}")
    result = "{\"app_id\":\"centipede-trail\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":${Line.json_quote(m.phase)},\"summary\":${summary}}"
    Str.join_with([
        "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts}",
        "\"kills\":${m.kills.to_str()},\"segments\":${List.len(m.segs).to_str()},\"beats\":${m.beats.to_str()}",
        "\"wave\":${m.wave.to_str()},\"lives\":${m.lives.to_str()},\"combo\":${m.combo.to_str()}",
        "\"campaign\":${if m.campaign { "true" } else { "false" }}",
        "\"paused\":${if paused(m) { "true" } else { "false" }}",
        "\"show_help\":${if help_open(m) { "true" } else { "false" }}",
        "\"goals_done\":${goals_done(m).to_str()},\"goals_total\":4",
        "\"splits\":${m.splits.to_str()},\"pest_kills\":${m.pest_kills.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()},\"carried_hints\":${m.carried_hints.to_str()},\"hint_debt\":${(m.carried_hints * hint_cost).to_str()},\"grade\":${Line.json_quote(grade(m))}",
        "\"poison_cleared\":${m.poison_cleared.to_str()},\"dive_kills\":${m.dive_kills.to_str()}",
        "\"audio_cues\":${cues_j},\"mml\":${Line.json_quote(mml)},\"music\":${music_j}",
        "\"scene\":${scene_json(m)},\"app_result\":${result}}",
    ], ",")
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick. A `j` mark is carried hint debt
## written by carry_assist: it only ever raises the hint count/debt
## (capped at max_hints), so forging marks can only hurt the forger.
## It is not a player command; update("j") is junk.
tape_key : Model, Str -> Model
tape_key = |m, key|
    if key == "." {
        update(m, 1, "tick")
    } else if key == "j" {
        bumped = if m.hints_used < max_hints { m.hints_used + 1 } else { m.hints_used }
        { ..m, hints_used: bumped, carried_hints: bumped, path: "${m.path}j" }
    } else {
        update(m, 1, key)
    }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the field and the run.
snapshot : Model -> Str
snapshot = |m| Tape.write("CT1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "CT1", { seeds: seed_count, levels: 5, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: split the centipede early, shoot the spider on its way
## through and pick off the rest as they come down (canonical playthroughs.mjs contract).
route_zero : Str
route_zero = "d.d.d.x.x.x.w.x....x.a.a.a.x.d.d.x.w.a.x.d.d.d.x.x.x.x.a.a.x.d.x..x.w.x..x."

# Oracle: canonical Classic playthroughs.mjs victory and exact snapshot roundtrip.
expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beats == 40 and out.kills == 11 and out.score == 1622 and out.flea == 12 and out.scorpion == 20 and restore(snapshot(out)) == out
}
# Oracle: deterministic seeded board layout and mushroom counts.
expect board(init(0)) == "oooooooooO.....\n....M.MM......M\n.M....M..M.....\n.........M...M.\n.....M.........\n.M......M......\n.....M.....M...\n.....M.........\n....M.M........\n...........MM..\n...............\n...............\n...M......M...M\n.......@......."
expect mushrooms(init(0)) == 22 and mushrooms(init(5)) == 21
# Oracle: hitting a middle segment splits the chain into two headed centipedes and increments splits.
expect {
    split = play(init(0), "d.d.d.x.x.x.w.x....x.")
    split.beats == 12 and split.score == 11 and split.kills == 1 and split.splits == 1 and List.map(split.segs, |s| s.at) == [27, 28, 29, 14, 13, 12, 24, 9, 8] and List.map(split.segs, |s| s.head) == [Bool.True, Bool.False, Bool.False, Bool.False, Bool.False, Bool.False, Bool.True, Bool.False, Bool.False]
}
expect Str.contains(view(play(init(0), "d.d.d.x.x.x.w.x....x.")), "........ooM.ooo\n....M.MM.O..Ooo\n")
expect {
    spun = play(init(0), "d.d.d.x.x.x.w.x....x.a.a.a.")
    spun.beats == 15 and spun.spider == 165 and spun.spider_right and spun.score == 111
}
expect {
    stung = play(init(0), "d.d.d.x.x.x.w.x....x.a.a.a.x.d.d.x.w.a.x.d.d.d.x.x.x.x.a.a.x.d.x..")
    stung.beats == 35 and stung.scorpion == 15 and stung.rng == 2099934937
}
expect play(init(0), "x.").bullet == 157 and play(init(0), "x..").bullet == 112 and play(init(0), "x...").bullet == 67
expect play(init(0), "w.w.w.w.").at == 157 and play(init(0), "s.").at == 202
# Oracle: poisoned mushroom triggers dive plunge to the bottom row.
expect {
    field = init(0)
    poisoned = { ..field, hp: set_hp(field.hp, 34, 3), poison: set_flag(field.poison, 34, Bool.True) }
    struck = seg_move(poisoned, { at: 33, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False })
    falling = seg_move(poisoned, { at: 33, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.True })
    landed = seg_move(poisoned, { at: 183, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.True })
    struck == { at: 48, right: Bool.False, down: Bool.True, head: Bool.True, dive: Bool.True } and falling.at == 48 and falling.right and landed == { at: 198, right: Bool.True, down: Bool.False, head: Bool.True, dive: Bool.False }
}
expect {
    field = init(0)
    bounced = seg_move(field, { at: 209, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False })
    rising = seg_move(field, { at: 150, right: Bool.False, down: Bool.False, head: Bool.True, dive: Bool.False })
    bounced == { at: 194, right: Bool.False, down: Bool.False, head: Bool.True, dive: Bool.False } and rising == { at: 165, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False }
}
expect acts(1, 2) and !(acts(1, 3)) and acts(2, 2) and !(acts(2, 3)) and acts(3, 3)
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "....").beats == 0 and play(init(0), "dq").path == "d" and play(init(0), "dddd").intent == "d"
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("CT1106") == init(0) and restore("CT1104").difficulty == 4 and restore("CT1002") == init(0) and restore("CT1") == init(0) and restore("bad") == init(0)
expect restore("CT19999999999999999999") == init(0) and restore("CT1-12") == init(0)
# Oracle: records emit completion fields, retro8bit MML, audio cues, and declarative scene.
expect {
    rec = records(play(init(0), route_zero))
    Str.contains(rec, "\"outcome\":\"won\"")
        and Str.contains(rec, "\"p1\":1622")
        and Str.contains(rec, "\"theme\":\"retro8bit\"")
        and Str.contains(rec, "\"mml\":\"")
        and Str.contains(rec, "\"audio_cues\":[")
        and Str.contains(rec, "\"scene\":{")
        and Str.contains(rec, "\"layers\":[")
}
# Oracle: wants() subscribes only when started, playing, unpaused, and help closed.
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !(Str.contains(wants(init(0)), "time.tick")) and !(Str.contains(wants(play(init(0), route_zero)), "time.tick"))
expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and update(init(0), 1, " ") == update(init(0), 1, "x")
# Oracle: pause, help, and Esc toggle cleanly, freeze wants() and ticks, and never leak Escape bytes.
expect {
    held = play(init(0), "dp")
    helped = update(held, 1, "?")
    esc_h = update(helped, 1, "Escape")
    esc_p = update(esc_h, 1, "\u(1b)")
    paused(held)
        and help_open(helped)
        and !(Str.contains(wants(held), "time.tick"))
        and !(Str.contains(wants(helped), "time.tick"))
        and update(held, 1, "tick") == held
        and update(helped, 1, "tick") == helped
        and Str.contains(view(helped), "CENTIPEDE TRAIL HELP")
        and !help_open(esc_h) and paused(esc_h)
        and !paused(esc_p)
        and !List.any(Str.to_utf8(view(helped)), |b| b == 27)
        and !List.any(Str.to_utf8(records(helped)), |b| b == 27)
        and !Str.contains(snapshot(esc_p), "escape")
        and !Str.contains(snapshot(esc_p), "Escape")
        and restore(snapshot(held)) == held
        and restore(snapshot(helped)) == helped
}
# Oracle: AI Campaign mode starts with 3 lives, bullet-dodging spider AI, density-seeking scorpion AI,
# sparse-lane flea AI, pincer awareness, wave escalation (W2 12 segs, W3 14 segs + Armored Queen), combo, and dive/poison bonuses.
expect {
    c0 = update(init(0), 1, "c")
    w2 = advance_wave(c0)
    w3 = advance_wave(w2)
    dive_m = { ..c0, segs: [{ at: 187, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.True }], bullet: 202 }
    intercepted = kill_seg(dive_m, 187)
    ## Spider dodge oracle: spider at (12,5) going right; ascending bullet at (12,6) threatens (11,6).
    ## Player at (10,7) with beats=2 makes (11,6) strictly better on chase+weave (115 vs 80), so only dodge_pen picks (13,6)=201.
    sp_base = { ..c0, hp: List.repeat(0, cell_count), spider: 185, spider_right: Bool.True, spider_down: Bool.False, bullet: 186, at: 157, beats: 2 }
    sp_moved = spider_ai_move(sp_base)
    ## Scorpion AI oracle: row 3 has 5 unpoisoned mushrooms vs 0 elsewhere.
    sc_hp = List.map_with_index(List.repeat(0, cell_count), |_, i| if i / cols == 3 and i % cols < 5 { 3 } else { 0 })
    s_row = scorpion_ai_row({ ..c0, hp: sc_hp, poison: List.repeat(Bool.False, cell_count) })
    ## Flea AI oracle: col 2 is empty in lower rows while every other col has 1 mushroom in row 6.
    fl_hp = List.map_with_index(List.repeat(0, cell_count), |_, i| if i / cols == 6 and i % cols != 2 { 3 } else { 0 })
    f_col = flea_ai_spawn_col({ ..c0, hp: fl_hp })
    ## Pincer oracle: heads on both sides of player col 7 enable pincer; single head does not.
    pincer_m = { ..c0, at: 202, segs: [{ at: 125, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False }, { at: 130, right: Bool.False, down: Bool.True, head: Bool.True, dive: Bool.False }] }
    solo_m = { ..c0, at: 202, segs: [{ at: 125, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False }] }
    ## Wave 3 Queen armor oracle: 3 hits to crack head (3 -> 2 -> 1 -> dead).
    q_hit1 = kill_seg(w3, 20)
    q_hit2 = kill_seg(q_hit1, 20)
    q_hit3 = kill_seg(q_hit2, 20)
    ## Poison purge oracle: clearing a 1-HP poisoned mushroom in Campaign awards +15.
    pm = { ..c0, hp: set_hp(List.repeat(0, cell_count), 155, 1), poison: set_flag(List.repeat(Bool.False, cell_count), 155, Bool.True), score: 0 }
    purged = strike(pm, 155).m
    resp = respawn_player(c0)
    dead = respawn_player({ ..c0, lives: 1 })
    w3_rec = records(w3)
    c0.campaign and c0.lives == 3 and restore(snapshot(c0)) == c0
        and w2.wave == 2 and List.len(w2.segs) == 12
        and w3.wave == 3 and List.len(w3.segs) == 14 and w3.queen_hp == 3
        and intercepted.dive_kills == 1 and intercepted.score == 150 and intercepted.combo == 1
        and sp_moved.spider == 201
        and s_row == 3
        and f_col == 2
        and pincer_ready(pincer_m, { at: 125, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False })
        and !pincer_ready(solo_m, { at: 125, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False })
        and q_hit1.queen_hp == 2 and List.len(q_hit1.segs) == 14
        and q_hit2.queen_hp == 1 and List.len(q_hit2.segs) == 14
        and q_hit3.queen_hp == 0 and List.len(q_hit3.segs) == 13
        and purged.poison_cleared == 1 and purged.score == 15
        and Str.contains(w3_rec, "\"boss\":true") and Str.contains(w3_rec, "\"SWARM QUEEN\"")
        and resp.lives == 2 and resp.alive and resp.invuln == 8
        and dead.lives == 0 and !dead.alive and dead.phase == "lost"
}
# Oracle: C1 regression — Wave 2 & 3 left-heading segments at (0,0) drop cleanly to row 1 without underflow.
expect {
    c0 = update(init(0), 1, "c")
    w2 = advance_wave(c0)
    w3 = advance_wave(w2)
    edge_seg = { at: 0, right: Bool.False, down: Bool.True, head: Bool.True, dive: Bool.False }
    w2_moved = seg_move(w2, edge_seg)
    w3_moved = seg_move(w3, edge_seg)
    w2_moved == { at: 15, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False }
        and w3_moved == { at: 15, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False }
}
# Oracle: every spawned squad in Waves 1, 2, and 3 places its head at the leading edge moving away from its body.
expect {
    leads_body = |segs| {
        pairs = List.map_with_index(segs, |s, i| { s, i })
        List.all(pairs, |e|
            if !(e.s.head) {
                Bool.True
            } else {
                match List.get(segs, e.i + 1) {
                    Err(_) => Bool.True
                    Ok(neck) =>
                        if e.s.right { e.s.at > neck.at } else { e.s.at < neck.at }
                }
            })
    }
    w3_spawn = wave_segs(3)
    w3_clear = List.all(w3_spawn, |s| hp_at(advance_wave(advance_wave(update(init(0), 1, "c"))).hp, s.at) == 0)
    leads_body(wave_segs(1)) and leads_body(wave_segs(2)) and leads_body(w3_spawn) and w3_clear
}
# Oracle: C2 & C3 regressions — unpaused Help freezes wants/tick; title h->h and p->p keep wants empty and c/v active; 1205 toggles never forfeit.
expect {
    helped_only = update(play(init(0), "d"), 1, "?")
    hh = update(update(init(0), 1, "h"), 1, "h")
    pp = update(update(init(0), 1, "p"), 1, "p")
    spam_h = List.fold(RocList.indices(1205), init(0), |m, _| update(m, 1, "h"))
    spam_p = List.fold(RocList.indices(1200), init(0), |m, _| update(m, 1, "p"))
    spam_alt = List.fold(RocList.indices(600), init(0), |m, _| update(update(m, 1, "p"), 1, "h"))
    !(Str.contains(wants(helped_only), "time.tick"))
        and update(helped_only, 1, "tick") == helped_only
        and !(Str.contains(wants(hh), "time.tick"))
        and !(Str.contains(wants(pp), "time.tick"))
        and update(hh, 1, "tick") == hh
        and update(pp, 1, "tick") == pp
        and update(hh, 1, "c").campaign
        and update(pp, 1, "c").campaign
        and update(hh, 1, "v").difficulty == 3
        and update(pp, 1, "v").difficulty == 3
        and spam_h.phase == "in_progress" and spam_h.beats == 0
        and spam_p.phase == "in_progress" and spam_p.beats == 0
        and spam_alt.phase == "in_progress" and spam_alt.beats == 0
        and List.last(add_cue(["a", "b", "c", "d"], "win")) == Ok("win")
        and List.last(add_cue(["a", "b", "c", "d"], "loss")) == Ok("loss")
}
# Oracle: Queen armor hit refreshes combo timer when a combo is active.
expect {
    w3 = advance_wave(advance_wave(update(init(0), 1, "c")))
    q_combo = kill_seg({ ..w3, combo: 3, combo_timer: 2 }, 20)
    q_combo.queen_hp == 2 and q_combo.combo == 3 and q_combo.combo_timer == 12
}
expect {
    out = play(init(0), route_zero)
    # next after a win escalates: new seed and difficulty Normal -> Hard.
    update(out, 1, "next") == start(1, 3) and update(play(init(0), "v"), 1, "reset").difficulty == 3
}

# Second pass: declared Buttons rows are state-aware and every label works
# exactly as typed; goal, grade and hints are visible from the title.
expect {
    title = view(init(0))
    playing = view(play(init(0), "d"))
    held = view(play(init(0), "dp"))
    helped = view(update(play(init(0), "d"), 1, "h"))
    won = view(play(init(0), route_zero))
    Str.contains(title, "Buttons: [w] [a] [s] [d] [x] [c] [v] [p] [h] [reset]")
        and Str.contains(title, "GOAL: shoot every segment")
        and Str.contains(title, "GRADE: F") and Str.contains(title, "SCORE: 0 pts") and Str.contains(title, "DANGER: none")
        and !(Str.contains(title, "[Fire X]"))
        and Str.contains(playing, "Buttons: [w] [a] [s] [d] [x] [hint] [p] [h] [reset]")
        and Str.contains(playing, "Queued d")
        and Str.contains(held, "Buttons: [p] [esc] [h] [reset]")
        and Str.contains(helped, "Buttons: [h] [esc] [p] [reset]")
        and Str.contains(won, "Buttons: [next] [reset] [c] [h]")
        and Str.contains(won, "GRADE: S")
        and update(init(0), 1, "w").intent == "w"
        and update(init(0), 1, "x").intent == "x"
        and update(init(0), 1, "c").campaign
        and update(init(0), 1, "v").difficulty == 3
        and paused(update(init(0), 1, "p"))
        and help_open(update(init(0), 1, "h"))
        and update(play(init(0), "d"), 1, "reset") == init(0)
        and !(paused(update(play(init(0), "dp"), 1, "esc")))
}
# Second pass: aliases canonicalise before tape recording, so snapshots
# stay canonical however the command was typed.
expect {
    update(init(0), 1, "UP") == update(init(0), 1, "w")
        and update(init(0), 1, " Fire ") == update(init(0), 1, "x")
        and update(init(0), 1, "shoot") == update(init(0), 1, "x")
        and update(init(0), 1, "Campaign") == update(init(0), 1, "c")
        and update(play(init(0), "d"), 1, "HINT") == update(play(init(0), "d"), 1, "hint")
        and update(play(init(0), "d"), 1, "hint").path == "di"
        and update(play(init(0), route_zero), 1, "Next") == update(play(init(0), route_zero), 1, "next")
        and update(play(init(0), "d"), 1, "Reset") == init(0)
}
# Second pass: hints are capped at 3, cost 25 points, are tape-recorded,
# and a fourth (or a pre-start) hint is rejected without spending anything.
expect {
    rich = play(init(0), "d.d.d.x.x.x.w.x....x.a.a.a.")
    hinted = update(rich, 1, "hint")
    spent = update(update(update(play(init(0), "d"), 1, "hint"), 1, "hint"), 1, "hint")
    fourth = update(spent, 1, "hint")
    early = update(init(0), 1, "hint")
    rich.score == 111 and hinted.score == 86 and hinted.hints_used == 1
        and Str.contains(view(hinted), "HINT (-25 pts, 2 left)")
        and restore(snapshot(hinted)) == hinted
        and spent.hints_used == 3 and spent.path == "diii"
        and fourth.hints_used == 3 and fourth.path == spent.path and fourth.beats == spent.beats
        and Str.contains(view(fourth), "ERROR:")
        and early.hints_used == 0 and early.path == "" and Str.contains(view(early), "ERROR:")
        and Str.contains(records(hinted), "\"hints_used\":1")
}
# Second pass: no silent no-ops. Unknown, mistimed, paused, and post-game
# commands explain themselves and consume no beat, tape, or score.
expect {
    base = play(init(0), "d.")
    bogus = update(base, 1, "bogus")
    late_v = update(base, 1, "v")
    early_next = update(base, 1, "next")
    mid_c = update(base, 1, "c")
    held_move = update(play(init(0), "dp"), 1, "a")
    won = play(init(0), route_zero)
    won_x = update(won, 1, "x")
    bogus.path == base.path and bogus.beats == base.beats and bogus.score == base.score
        and Str.contains(view(bogus), "ERROR: unknown command")
        and late_v.difficulty == base.difficulty and late_v.path == base.path and Str.contains(view(late_v), "difficulty is locked")
        and early_next.path == base.path and Str.contains(view(early_next), "next only works")
        and !(mid_c.campaign) and Str.contains(view(mid_c), "campaign (c) only starts")
        and held_move.path == "dp" and held_move.intent == "d" and Str.contains(view(held_move), "paused:")
        and won_x.phase == "won" and won_x.path == won.path and Str.contains(view(won_x), "run is over")
        and update(base, 1, "tick").beats == base.beats + 1
}
# Second pass: blocked steps and a busy shot explain themselves on the
# beat, and DANGER is its own line that score messages cannot mask.
expect {
    blocked = play(init(0), "s.")
    busy = play(init(0), "x.x.")
    danger_m = { ..play(init(0), "d."), segs: [{ at: 187, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.True }], event_msg: "Segment +10" }
    blocked.at == 202 and Str.contains(view(blocked), "Blocked:")
        and Str.contains(view(busy), "Shot already in flight")
        and Str.contains(view(danger_m), "DANGER: a segment is diving")
        and Str.contains(view(danger_m), "Segment +10")
}
# Second pass: a full loss plays to completion (caught or time up), and
# legacy snapshot strings still restore byte-for-byte at idle.
expect {
    idle_lost = List.fold(RocList.indices(900), play(init(0), "d"), |m, _| update(m, 1, "tick"))
    idle_lost.phase == "lost" and idle_lost.beats <= max_beats
        and restore(snapshot(idle_lost)) == idle_lost
        and Str.contains(view(idle_lost), "Buttons: [next] [reset] [c] [h]")
        and snapshot(init(0)) == "CT1102"
        and restore("CT1102") == init(0)
        and restore("CT1102d.").beats == 1 and restore("CT1102d.").at == 203
        and update(idle_lost, 1, "next").seed == 1 and update(idle_lost, 1, "next").difficulty == 1
        and update(idle_lost, 1, "reset") == init(0)
}

# Arcade-quarter pass: assist cap+debt survive reset/campaign/difficulty
# and restore; `j` is a tape debt mark, never a player command, and
# forged marks are capped and can only hurt the forger.
expect {
    spent_q = update(update(update(play(init(0), "d"), 1, "hint"), 1, "hint"), 1, "hint")
    reset_q = update(spent_q, 1, "reset")
    again_q = update(reset_q, 1, "d")
    hint_try_q = update(again_q, 1, "hint")
    camp_q = update(reset_q, 1, "c")
    diff_q = update(reset_q, 1, "v")
    forged_q = restore("CT1102jjjj")
    reset_q.hints_used == 3 and reset_q.carried_hints == 3 and reset_q.path == "jjj" and reset_q.score == 0
        and snapshot(reset_q) == "CT1102jjj" and restore(snapshot(reset_q)) == reset_q
        and Str.contains(view(reset_q), "HintDebt 75") and Str.contains(view(reset_q), "GRADE: F")
        and Str.contains(view(reset_q), "Buttons: [w] [a] [s] [d] [x] [c] [v] [p] [h] [reset]")
        and hint_try_q.hints_used == 3 and hint_try_q.path == "jjjd" and Str.contains(view(hint_try_q), "ERROR:")
        and camp_q.campaign and camp_q.path == "jjjc" and camp_q.hints_used == 3 and restore(snapshot(camp_q)) == camp_q
        and diff_q.difficulty == 3 and diff_q.path == "jjj" and restore(snapshot(diff_q)) == diff_q
        and Str.contains(records(reset_q), "\"carried_hints\":3") and Str.contains(records(reset_q), "\"hint_debt\":75")
        and update(init(0), 1, "j").path == "" and Str.contains(view(update(init(0), 1, "j")), "ERROR:")
        and forged_q.hints_used == 3 and forged_q.carried_hints == 3 and forged_q.path == "jjjj"
        and !(Str.contains(view(spent_q), "[hint]")) and Str.contains(view(spent_q), "Buttons: [w] [a] [s] [d] [x] [p] [h] [reset]")
}
# Arcade-quarter pass: WIN completion escalates (Normal->Hard->Overdrive,
# capped), LOSE completion eases (floored at Easy), grades run S-F with
# debt/difficulty scaling, and bracketed Button labels work verbatim.
expect {
    won_q = play(init(0), route_zero)
    won_next_q = update(won_q, 1, "[next]")
    hard_next_q = update({ ..won_q, difficulty: 3 }, 1, "next")
    cap_next_q = update({ ..won_q, difficulty: 5 }, 1, "next")
    lost_q = List.fold(RocList.indices(900), play(init(0), "d"), |m, _| update(m, 1, "tick"))
    lost_next_q = update(lost_q, 1, "next")
    easy_next_q = update({ ..lost_q, difficulty: 1 }, 1, "next")
    won_q.phase == "won" and grade(won_q) == "S"
        and won_next_q == start(1, 3)
        and hard_next_q.difficulty == 4 and hard_next_q.seed == 1 and Str.contains(view(hard_next_q), "Overdrive")
        and restore(snapshot(hard_next_q)) == hard_next_q
        and cap_next_q.difficulty == 5
        and lost_q.phase == "lost" and Str.contains(view(lost_q), "GRADE:")
        and lost_next_q.seed == 1 and lost_next_q.difficulty == 1
        and easy_next_q.difficulty == 1
        and grade({ ..init(0), score: 99 }) == "F" and grade({ ..init(0), score: 100 }) == "E"
        and grade({ ..won_q, score: 1520, carried_hints: 1 }) == "A"
        and grade({ ..won_q, score: 2400, difficulty: 1 }) == "A"
        and grade({ ..init(0), score: 3000 }) == "A"
        and update(init(0), 1, "[w]") == update(init(0), 1, "w")
        and update(play(init(0), "d"), 1, "[hint]") == update(play(init(0), "d"), 1, "hint")
        and !(paused(update(play(init(0), "dp"), 1, "[esc]")))
}
# Arcade-quarter pass: junk is an ERROR with zero gameplay change --
# identical snapshot, and the model differs only in the feedback line.
expect {
    base_q = play(init(0), "d.")
    bogus_q = update(base_q, 1, "bogus")
    quit_q = update(base_q, 1, "quit")
    snapshot(bogus_q) == snapshot(base_q)
        and bogus_q == { ..base_q, event_msg: bogus_q.event_msg }
        and Str.contains(view(bogus_q), "ERROR: unknown command")
        and snapshot(quit_q) == snapshot(base_q) and Str.contains(view(quit_q), "ERROR:")
        and restore("CT1106") == init(0) and restore("CT1105").difficulty == 5
}
# Endless campaign escalation: clearing wave 3 enters overclock wave 4 (never
# terminates in "won"), and every 3rd wave spawns a tougher Swarm Queen boss.
expect {
    c0 = update(init(0), 1, "c")
    w3_empty = { ..advance_wave(advance_wave(c0)), segs: [], queen_hp: 0, bullet: gone }
    w4 = tick(w3_empty)
    w6 = advance_wave(advance_wave(w4))
    w4.phase == "in_progress" and w4.wave == 4 and w4.queen_hp == 0 and
    Str.contains(w4.event_msg, "OVERCLOCK") and !List.is_empty(w4.segs) and
    w6.wave == 6 and w6.queen_hp == 4 and Str.contains(w6.event_msg, "OVERCLOCK QUEEN BOSS")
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
