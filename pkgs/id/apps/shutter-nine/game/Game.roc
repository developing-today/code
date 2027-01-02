# Shutter Nine: hinged wooden tiles numbered from 1..9 (or 1..12).
# Each bit in a mask belongs to one tile. Only closing an exact match
# for the current dice target consumes a turn.
#
# Variants:
#   mode 0 = 9-tile       (tiles 1..9, max 45, 1-die after 7-9 shut)
#   mode 1 = 12-tile      (tiles 1..12, max 78, 1-die after 7-12 shut)
#   mode 2 = double-round (two 9-tile rounds, max 90 total)
import lib.RocText
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64,
    rng : U64,
    left : U64,
    right : U64,
    pos : U64,
    picked : U64,
    shut : U64,
    turns : U64,
    phase : Str,
    path : Str,
    mode : U64,
    round : U64,
    round_one_score : U64,
    best_nine : U64,
    best_twelve : U64,
    best_double : U64,
    rounds_played : U64,
    rounds_won : U64,
    total_score : U64,
    streak : U64,
    undo_stack : List(U64),
    show_hint : Bool,
    show_help : Bool,
    show_legend : Bool,
    paused : Bool,
    assists : U64,
    hint_seen : Bool,
    last_shut : U64,
    history : List(U64),
    series_history : List(U64),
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

# --- RNG & Platform Hooks ---

# A full-period LCG stream over 6000 states. Each die face occupies
# exactly 1000 consecutive states.
advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % 6000

face : U64 -> U64
face = |rng| 1 + rng / 1000

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# --- Rule Variants & Tile Geometry ---

mode_9_tile : U64
mode_9_tile = 0

mode_12_tile : U64
mode_12_tile = 1

mode_double_round : U64
mode_double_round = 2

mode_name : U64 -> Str
mode_name = |mode|
    if mode == mode_12_tile { "12-tile" }
    else if mode == mode_double_round { "double-round" }
    else { "9-tile" }

max_tile : U64 -> U64
max_tile = |mode| if mode == mode_12_tile { 12 } else { 9 }

full_mask : U64 -> U64
full_mask = |mode| if mode == mode_12_tile { 4095 } else { 511 }

# Tiles 7..9 sum bits = 64+128+256 = 448 (511 - 63).
# Tiles 7..12 sum bits = 4032 (4095 - 63).
top_mask : U64 -> U64
top_mask = |mode| if mode == mode_12_tile { 4032 } else { 448 }

max_round_score : U64 -> U64
max_round_score = |mode| if mode == mode_12_tile { 78 } else { 45 }

max_total_score : U64 -> U64
max_total_score = |mode|
    if mode == mode_12_tile { 78 }
    else if mode == mode_double_round { 90 }
    else { 45 }

tiles_nine : List(U64)
tiles_nine = [1, 2, 3, 4, 5, 6, 7, 8, 9]

tiles_twelve : List(U64)
tiles_twelve = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]

tiles_for : U64 -> List(U64)
tiles_for = |mode| if mode == mode_12_tile { tiles_twelve } else { tiles_nine }

bit : U64 -> U64
bit = |tile|
    if tile < 1 or tile > 12 {
        1
    } else {
        match List.get([1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048], tile - 1) {
            Ok(n) => n
            Err(_) => 1
        }
    }

marked : U64, U64 -> Bool
marked = |mask, tile| (mask / bit(tile)) % 2 == 1

value_for : U64, U64 -> U64
value_for = |mask, mode|
    List.fold(tiles_for(mode), 0, |acc, tile|
        if marked(mask, tile) { acc + tile } else { acc }
    )

# Preserved helper for classic 9-tile mask sums (and safe up to 12 tiles).
value : U64 -> U64
value = |mask| value_for(mask, if mask > 511 { mode_12_tile } else { mode_9_tile })

remaining_sum : U64, U64 -> U64
remaining_sum = |shut, mode| max_round_score(mode) - value_for(shut, mode)

one_die_active : U64, U64 -> Bool
one_die_active = |shut, mode| shut >= top_mask(mode)

current_score : Model -> U64
current_score = |m|
    if m.mode == mode_double_round and m.round == 2 {
        m.round_one_score + value_for(m.shut, m.mode)
    } else {
        value_for(m.shut, m.mode)
    }

current_best : Model -> U64
current_best = |m|
    if m.mode == mode_12_tile { m.best_twelve }
    else if m.mode == mode_double_round { m.best_double }
    else { m.best_nine }

# Grades reward a clean box: S needs every point with no assists,
# 1-2 assists cap at A, 3+ cap at B. Thresholds are ceilings of
# 30/50/70/85/100% of the variant maximum.
grade_threshold : U64, U64 -> U64
grade_threshold = |max_pts, pct| (max_pts * pct + 99) / 100

grade_rank : U64, U64, U64 -> U64
grade_rank = |score, max_pts, assists| {
    raw =
        if score >= grade_threshold(max_pts, 100) { 5 }
        else if score >= grade_threshold(max_pts, 85) { 4 }
        else if score >= grade_threshold(max_pts, 70) { 3 }
        else if score >= grade_threshold(max_pts, 50) { 2 }
        else if score >= grade_threshold(max_pts, 30) { 1 }
        else { 0 }
    cap = if assists == 0 { 5 } else if assists <= 2 { 4 } else { 3 }
    if raw < cap { raw } else { cap }
}

grade_name : U64 -> Str
grade_name = |rank|
    match rank {
        5 => "S"
        4 => "A"
        3 => "B"
        2 => "C"
        1 => "D"
        _ => "E"
    }

grade_for : U64, U64, U64 -> Str
grade_for = |score, max_pts, assists| grade_name(grade_rank(score, max_pts, assists))

# Next attainable grade goal (points, letter); need 0 means the cap
# grade is already reached and only score/box remain to chase.
next_goal : Model -> { pts : U64, letter : Str }
next_goal = |m| {
    score = current_score(m)
    max_pts = max_total_score(m.mode)
    cap = if m.assists == 0 { 5 } else if m.assists <= 2 { 4 } else { 3 }
    if score < grade_threshold(max_pts, 30) and cap >= 1 { { pts: grade_threshold(max_pts, 30), letter: "D" } }
    else if score < grade_threshold(max_pts, 50) and cap >= 2 { { pts: grade_threshold(max_pts, 50), letter: "C" } }
    else if score < grade_threshold(max_pts, 70) and cap >= 3 { { pts: grade_threshold(max_pts, 70), letter: "B" } }
    else if score < grade_threshold(max_pts, 85) and cap >= 4 { { pts: grade_threshold(max_pts, 85), letter: "A" } }
    else if score < max_pts and cap >= 5 { { pts: max_pts, letter: "S" } }
    else { { pts: score, letter: grade_for(score, max_pts, m.assists) } }
}

# Campaign rank from lifetime wins; streak is shown separately.
rank_name : U64 -> Str
rank_name = |wins|
    if wins >= 10 { "Box Master" }
    else if wins >= 5 { "Shutter Keeper" }
    else if wins >= 3 { "Tile Turner" }
    else if wins >= 1 { "Hinge Hand" }
    else { "Novice" }

# --- Combination Validation & Optimal-Move Probability Solver ---

possible : U64, U64, U64 -> Bool
possible = |shut, tile, target|
    if target == 0 { Bool.True }
    else if tile == 0 { Bool.False }
    else if tile > target or marked(shut, tile) { possible(shut, tile - 1, target) }
    else if possible(shut, tile - 1, target - tile) { Bool.True }
    else { possible(shut, tile - 1, target) }

# Enumerate all exact tile subsets from open tiles in 1..tile summing to target.
find_combos_acc : U64, U64, U64, U64, List(U64) -> List(U64)
find_combos_acc = |shut, tile, target, chosen, acc|
    if target == 0 {
        List.append(acc, chosen)
    } else if tile == 0 {
        acc
    } else if tile > target or marked(shut, tile) {
        find_combos_acc(shut, tile - 1, target, chosen, acc)
    } else {
        with_tile = find_combos_acc(shut, tile - 1, target - tile, chosen + bit(tile), acc)
        find_combos_acc(shut, tile - 1, target, chosen, with_tile)
    }

find_combos : U64, U64, U64 -> List(U64)
find_combos = |shut, mode, target|
    if target == 0 { [] } else { find_combos_acc(shut, max_tile(mode), target, 0, []) }

# Number of ways out of 36 to roll `sum` on two fair 6-sided dice.
two_die_weight : U64 -> U64
two_die_weight = |sum|
    match sum {
        2 => 1
        3 => 2
        4 => 3
        5 => 4
        6 => 5
        7 => 6
        8 => 5
        9 => 4
        10 => 3
        11 => 2
        12 => 1
        _ => 0
    }

# Exact next-roll survival score on a uniform /36 scale.
survival_out_of_36 : U64, U64 -> U64
survival_out_of_36 = |new_shut, mode|
    if new_shut == full_mask(mode) {
        36
    } else if one_die_active(new_shut, mode) {
        good_single = List.fold([1, 2, 3, 4, 5, 6], 0, |acc, r|
            if possible(new_shut, max_tile(mode), r) { acc + 1 } else { acc }
        )
        good_single * 6
    } else {
        List.fold([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 0, |acc, s|
            if possible(new_shut, max_tile(mode), s) { acc + two_die_weight(s) } else { acc }
        )
    }

survival_pct : U64 -> U64
survival_pct = |out_of_36| (out_of_36 * 100 + 18) / 36

combo_count : U64, U64 -> U64
combo_count = |mask, mode|
    List.fold(tiles_for(mode), 0, |acc, tile|
        if marked(mask, tile) { acc + 1 } else { acc }
    )

combo_max_tile : U64, U64 -> U64
combo_max_tile = |mask, mode|
    List.fold(tiles_for(mode), 0, |best, tile|
        if marked(mask, tile) and tile > best { tile } else { best }
    )

RankedMove : {
    mask : U64,
    odds36 : U64,
    pct : U64,
    one_die : Bool,
    shuts_box : Bool,
    tile_count : U64,
    top_tile : U64,
}

rank_move : U64, U64, U64 -> RankedMove
rank_move = |shut, mode, combo| {
    new_shut = shut + combo
    odds36 = survival_out_of_36(new_shut, mode)
    {
        mask: combo,
        odds36: odds36,
        pct: survival_pct(odds36),
        one_die: one_die_active(new_shut, mode),
        shuts_box: new_shut == full_mask(mode),
        tile_count: combo_count(combo, mode),
        top_tile: combo_max_tile(combo, mode),
    }
}

# Strategy order: win now, highest survival odds, fewest tiles (preserves
# flexible low tiles), highest largest tile cleared.
move_beats : RankedMove, RankedMove -> Bool
move_beats = |a, b|
    if a.shuts_box != b.shuts_box { a.shuts_box }
    else if a.odds36 != b.odds36 { a.odds36 > b.odds36 }
    else if a.tile_count != b.tile_count { a.tile_count < b.tile_count }
    else { a.top_tile > b.top_tile }

insert_ranked : List(RankedMove), RankedMove -> List(RankedMove)
insert_ranked = |sorted, item| {
    step = List.fold(sorted, { out: [], placed: Bool.False }, |st, cur|
        if !st.placed and move_beats(item, cur) {
            { out: List.append(List.append(st.out, item), cur), placed: Bool.True }
        } else {
            { ..st, out: List.append(st.out, cur) }
        }
    )
    if step.placed { step.out } else { List.append(step.out, item) }
}

ranked_moves : U64, U64, U64 -> List(RankedMove)
ranked_moves = |shut, mode, target|
    List.fold(find_combos(shut, mode, target), [], |acc, combo|
        insert_ranked(acc, rank_move(shut, mode, combo))
    )

best_move_mask : U64, U64, U64 -> U64
best_move_mask = |shut, mode, target|
    match List.first(ranked_moves(shut, mode, target)) {
        Ok(mv) => mv.mask
        Err(_) => 0
    }

tiles_desc : U64 -> List(U64)
tiles_desc = |mode|
    if mode == mode_12_tile {
        [12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]
    } else {
        [9, 8, 7, 6, 5, 4, 3, 2, 1]
    }

format_combo : U64, U64 -> Str
format_combo = |mask, mode| {
    parts = List.fold(tiles_desc(mode), "", |acc, tile|
        if marked(mask, tile) {
            if acc == "" { tile.to_str() } else { "${acc}+${tile.to_str()}" }
        } else {
            acc
        }
    )
    if parts == "" { "-" } else { "[${parts}]" }
}

# --- Core Game Mechanics & State Transitions ---

roll : Model -> Model
roll = |m| {
    first = advance(m.rng)
    one = one_die_active(m.shut, m.mode)
    rng = if one { first } else { advance(first) }
    left = face(first)
    right = if one { 0 } else { face(rng) }
    can_move = possible(m.shut, max_tile(m.mode), left + right)
    rolled = { ..m, rng: rng, left: left, right: right }
    if can_move { { ..rolled, phase: "in_progress" } } else { finalize_round(rolled, Bool.False) }
}

record_completion : Model, U64, Bool -> Model
record_completion = |m, final_score, won| {
    played = m.rounds_played + 1
    wins = if won { m.rounds_won + 1 } else { m.rounds_won }
    streak = if won { m.streak + 1 } else { 0 }
    total = m.total_score + final_score
    best_nine = if m.mode == mode_9_tile and final_score > m.best_nine { final_score } else { m.best_nine }
    best_twelve = if m.mode == mode_12_tile and final_score > m.best_twelve { final_score } else { m.best_twelve }
    best_double = if m.mode == mode_double_round and final_score > m.best_double { final_score } else { m.best_double }
    {
        ..m,
        phase: if won { "won" } else { "blocked" },
        best_nine: best_nine,
        best_twelve: best_twelve,
        best_double: best_double,
        rounds_played: played,
        rounds_won: wins,
        total_score: total,
        streak: streak,
    }
}

finalize_round : Model, Bool -> Model
finalize_round = |m, shut_all|
    if m.mode == mode_double_round and m.round == 1 {
        {
            ..m,
            phase: "round_over",
            round_one_score: value_for(m.shut, m.mode),
            series_history: m.history,
        }
    } else {
        record_completion(m, current_score(m), shut_all)
    }

init_mode : U64, U64 -> Model
init_mode = |seed, mode| {
    clean_mode = if mode <= mode_double_round { mode } else { mode_9_tile }
    s = seed % 6000
    roll({ difficulty: "normal",
        seed: s,
        rng: s,
        left: 0,
        right: 0,
        pos: 1,
        picked: 0,
        shut: 0,
        turns: 0,
        phase: "in_progress",
        path: "",
        mode: clean_mode,
        round: 1,
        round_one_score: 0,
        best_nine: 0,
        best_twelve: 0,
        best_double: 0,
        rounds_played: 0,
        rounds_won: 0,
        total_score: 0,
        streak: 0,
        undo_stack: [],
        show_hint: Bool.False,
        show_help: Bool.False,
        show_legend: Bool.False,
        paused: Bool.False,
        assists: 0,
        hint_seen: Bool.False,
        last_shut: 0,
        history: [],
        series_history: [],
    })
}

init : U64 -> Model
init = |seed| init_mode(seed, mode_9_tile)

switch_mode : Model, U64 -> Model
switch_mode = |m, new_mode| {
    fresh = init_mode(m.seed, new_mode)
    {
        ..fresh,
        best_nine: m.best_nine,
        best_twelve: m.best_twelve,
        best_double: m.best_double,
        rounds_played: m.rounds_played,
        rounds_won: m.rounds_won,
        total_score: m.total_score,
        streak: m.streak,
        show_help: m.show_help,
        show_legend: m.show_legend,
    }
}

# Winning earns a harder board on Next; a blocked round retries the
# same variant. Double-round is the top rung and replays at a new seed.
harder_mode : U64 -> U64
harder_mode = |mode|
    if mode == mode_9_tile { mode_12_tile }
    else { mode_double_round }

# Reset replays the same seed/variant but keeps session records and
# UI toggles, exactly like a mode switch to the current mode.
reset_game : Model -> Model
reset_game = |m| switch_mode(m, m.mode)

next_round : Model -> Model
next_round = |m|
    if m.phase == "round_over" and m.mode == mode_double_round and m.round == 1 {
        roll({
            ..m,
            round: 2,
            pos: 1,
            picked: 0,
            shut: 0,
            turns: 0,
            path: "",
            undo_stack: [],
            last_shut: 0,
            history: [],
            phase: "in_progress",
            paused: Bool.False,
        })
    } else if m.phase != "in_progress" {
        next_seed = (m.seed + 137) % 6000
        next_mode = if m.phase == "won" { harder_mode(m.mode) } else { m.mode }
        fresh = init_mode(next_seed, next_mode)
        {
            ..fresh,
            best_nine: m.best_nine,
            best_twelve: m.best_twelve,
            best_double: m.best_double,
            rounds_played: m.rounds_played,
            rounds_won: m.rounds_won,
            total_score: m.total_score,
            streak: m.streak,
            show_help: m.show_help,
            show_legend: m.show_legend,
        }
    } else {
        m
    }

code_for : U64, U64 -> Str
code_for = |mask, mode|
    if mode == mode_12_tile { (mask + 1000).to_str() } else { (mask + 100).to_str() }

close : Model -> Model
close = |m| {
    if value_for(m.picked, m.mode) != m.left + m.right or m.picked == 0 {
        m
    } else {
        shut = m.shut + m.picked
        moved = {
            ..m,
            shut: shut,
            pos: 1,
            picked: 0,
            turns: m.turns + 1,
            path: "${m.path}${code_for(m.picked, m.mode)}",
            undo_stack: [],
            last_shut: m.picked,
            history: List.append(m.history, m.picked),
        }
        if shut == full_mask(m.mode) { finalize_round(moved, Bool.True) } else { roll(moved) }
    }
}

push_undo : List(U64), U64 -> List(U64)
push_undo = |stack, prev|
    if List.len(stack) >= 16 {
        List.append(List.sublist(stack, { start: 1, len: 15 }), prev)
    } else {
        List.append(stack, prev)
    }

toggle_tile : Model, U64 -> Model
toggle_tile = |m, tile|
    if tile < 1 or tile > max_tile(m.mode) or marked(m.shut, tile) {
        m
    } else {
        flag = bit(tile)
        new_picked = if marked(m.picked, tile) { m.picked - flag } else { m.picked + flag }
        new_stack =
            if new_picked == 0 {
                []
            } else {
                match List.last(m.undo_stack) {
                    Ok(prev) =>
                        if prev == new_picked {
                            List.drop_last(m.undo_stack, 1)
                        } else {
                            push_undo(m.undo_stack, m.picked)
                        }
                    Err(_) => push_undo(m.undo_stack, m.picked)
                }
            }
        { ..m, pos: tile, picked: new_picked, undo_stack: new_stack }
    }

# Take back the last shut turn by deterministically replaying the
# remaining history from the seed (the same replay snapshot restore
# uses, so an undone state snapshots/restores identically). Session
# records and UI toggles carry over; dice/rng/shut/turns come from
# the replay. Only reachable mid-round: a finished round has already
# been recorded, so undo there stays a no-op via update's phase gate.
undo_last_turn : Model -> Model
undo_last_turn = |m|
    if List.is_empty(m.history) {
        m
    } else {
        kept = List.drop_last(m.history, 1)
        base_res =
            if m.mode == mode_double_round and m.round == 2 {
                match replay_shuts(init_mode(m.seed, m.mode), m.series_history) {
                    Ok(after_r1) =>
                        if after_r1.phase == "round_over" {
                            Ok(next_round(after_r1))
                        } else {
                            Err(BadMove)
                        }
                    Err(_) => Err(BadMove)
                }
            } else {
                Ok(init_mode(m.seed, m.mode))
            }
        replayed_res =
            match base_res {
                Err(_) => Err(BadMove)
                Ok(base) => replay_shuts(base, kept)
            }
        match replayed_res {
            Err(_) => m
            Ok(replayed) => {
                ..replayed,
                best_nine: m.best_nine,
                best_twelve: m.best_twelve,
                best_double: m.best_double,
                rounds_played: m.rounds_played,
                rounds_won: m.rounds_won,
                total_score: m.total_score,
                streak: m.streak,
                show_hint: m.show_hint,
                show_help: m.show_help,
                show_legend: m.show_legend,
                paused: m.paused,
                assists: m.assists,
                hint_seen: m.hint_seen,
            }
        }
    }

# Undo precedence: selection steps first, then a restored pick with
# no stack, then the last shut turn.
pop_undo : Model -> Model
pop_undo = |m|
    match List.last(m.undo_stack) {
        Ok(prev) => { ..m, picked: prev, undo_stack: List.drop_last(m.undo_stack, 1) }
        Err(_) => if m.picked != 0 { { ..m, picked: 0 } } else { undo_last_turn(m) }
    }

clear_picks : Model -> Model
clear_picks = |m|
    if m.picked == 0 {
        m
    } else {
        { ..m, picked: 0, undo_stack: push_undo(m.undo_stack, m.picked) }
    }

load_best : Model -> Model
load_best = |m| {
    best = best_move_mask(m.shut, m.mode, m.left + m.right)
    if best == 0 or best == m.picked {
        m
    } else {
        { ..m, picked: best, undo_stack: push_undo(m.undo_stack, m.picked), assists: m.assists + 1 }
    }
}

# A pick that no subset of the still-open, unpicked tiles can complete
# is dead: warn now instead of leaving the player guessing.
dead_pick : Model -> Bool
dead_pick = |m| {
    target = m.left + m.right
    picked_val = value_for(m.picked, m.mode)
    m.phase == "in_progress" and m.picked != 0 and picked_val < target
        and !possible(m.shut + m.picked, max_tile(m.mode), target - picked_val)
}

# Survival odds of the player's own exact pick (0 when not exact).
pick_survival36 : Model -> U64
pick_survival36 = |m|
    if m.picked != 0 and value_for(m.picked, m.mode) == m.left + m.right {
        survival_out_of_36(m.shut + m.picked, m.mode)
    } else {
        0
    }

parse_direct_tile : Str, U64 -> U64
parse_direct_tile = |key, mode|
    match parse_u64_strict(key) {
        Ok(n) => if n >= 1 and n <= max_tile(mode) { n } else { 0 }
        Err(_) => 0
    }

# Every alias (arrow/word/button label/capitalised form) folds to one
# canonical token before dispatch, so equivalent inputs always reach
# the same transition and snapshot/tape replay (which replays shut
# masks, never raw keys) stays valid regardless of which alias was used.
canonical_key : Str -> Str
canonical_key = |key|
    if key == "hint" or key == "Hint" or key == "HINT" or key == "[Hint]" or key == "[hint]" or key == "tip" or key == "advice" { "hint" }
    else if key == "undo" or key == "Undo" or key == "UNDO" or key == "[Undo]" or key == "[undo]" or key == "back" or key == "takeback" or key == "take-back" { "undo" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "[Next]" or key == "[next]" or key == "continue" or key == "advance" { "next" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "[Reset]" or key == "[reset]" or key == "restart" or key == "replay" { "reset" }
    else if key == "left" or key == "Left" or key == "LEFT" or key == "arrowleft" or key == "ArrowLeft" or key == "arrow-left" or key == "west" or key == "up" or key == "ArrowUp" or key == "arrowup" { "a" }
    else if key == "right" or key == "Right" or key == "RIGHT" or key == "arrowright" or key == "ArrowRight" or key == "arrow-right" or key == "east" or key == "down" or key == "ArrowDown" or key == "arrowdown" { "d" }
    else if key == "pick" or key == "toggle" or key == "select" or key == "space" or key == " " { "x" }
    else if key == "shut" or key == "close" or key == "confirm" or key == "enter" or key == "Enter" { "z" }
    else if key == "clear" or key == "Clear" or key == "[Clear]" { "clear" }
    else if key == "best" or key == "Best" or key == "[Best]" { "best" }
    else if key == "legend" or key == "Legend" or key == "[Legend]" { "legend" }
    else if key == "help" or key == "Help" or key == "[Help]" { "help" }
    else if key == "pause" or key == "Pause" or key == "[Pause]" or key == "[pause]" or key == "resume" { "pause" }
    else { key }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw_key| {
    key = canonical_key(raw_key)
    if key == "reset" { reset_game(m) }
    else if key == "m9" or key == "9-tile" or key == "classic" { switch_mode(m, mode_9_tile) }
    else if key == "m12" or key == "12-tile" or key == "twelve" { switch_mode(m, mode_12_tile) }
    else if key == "md" or key == "double-round" or key == "double" { switch_mode(m, mode_double_round) }
    else if key == "help" { { ..m, show_help: !m.show_help } }
    else if key == "l" or key == "legend" { { ..m, show_legend: !m.show_legend } }
    else if key == "p" or key == "pause" { { ..m, paused: !m.paused } }
    else if key == "h" or key == "hint" {
        if !m.show_hint and !m.hint_seen {
            { ..m, show_hint: Bool.True, hint_seen: Bool.True, assists: m.assists + 1 }
        } else {
            { ..m, show_hint: !m.show_hint }
        }
    }
    else if m.paused { m }
    else if key == "n" or key == "next" { next_round(m) }
    else if m.phase != "in_progress" { m }
    else if key == "u" or key == "undo" { pop_undo(m) }
    else if key == "c" or key == "clear" or key == "0" { clear_picks(m) }
    else if key == "b" or key == "best" { load_best(m) }
    else if key == "a" {
        n = max_tile(m.mode)
        { ..m, pos: 1 + (m.pos + n - 2) % n }
    }
    else if key == "d" {
        n = max_tile(m.mode)
        { ..m, pos: 1 + m.pos % n }
    }
    else if key == "x" { toggle_tile(m, m.pos) }
    else if key == "z" { close(m) }
    else {
        direct = parse_direct_tile(key, m.mode)
        if direct > 0 { toggle_tile(m, direct) } else { m }
    }
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

# --- Crisp Escape-Free ASCII UI (Strictly <= 78 cols) ---

inner_width : U64
inner_width = 70

repeat_char : Str, U64 -> Str
repeat_char = |ch, count|
    if count == 0 { "" } else { "${ch}${repeat_char(ch, count - 1)}" }

pad_right : Str, U64 -> Str
pad_right = |s, width| {
    len = List.len(Str.to_utf8(s))
    if len >= width {
        RocText.text_of(List.sublist(Str.to_utf8(s), { start: 0, len: width }))
    } else {
        "${s}${repeat_char(" ", width - len)}"
    }
}

pad_left : Str, U64 -> Str
pad_left = |s, width| {
    len = List.len(Str.to_utf8(s))
    if len >= width { s } else { "${repeat_char(" ", width - len)}${s}" }
}

frame_sep : Str
frame_sep = "+${repeat_char("-", inner_width + 2)}+"

frame_line : Str -> Str
frame_line = |s| "| ${pad_right(s, inner_width)} |"

tile_cell : Model, U64 -> Str
tile_cell = |m, tile| {
    label = if marked(m.shut, tile) { "#" } else { tile.to_str() }
    is_cur = m.pos == tile
    if tile >= 10 and !marked(m.shut, tile) {
        if is_cur { "[${label}] " } else { " ${label}  " }
    } else {
        if is_cur { " [${label}] " } else { "  ${label}  " }
    }
}

pick_cell : Model, U64 -> Str
pick_cell = |m, tile|
    if marked(m.picked, tile) { "  +  " }
    else if marked(m.shut, tile) { "     " }
    else { "  .  " }

hint_row_line : RankedMove, U64, U64, Bool -> Str
hint_row_line = |mv, mode, rem_after, is_best| {
    star = if is_best { "*" } else { " " }
    combo_s = pad_right(format_combo(mv.mask, mode), 14)
    odds_s = "${pad_left(mv.odds36.to_str(), 2)}/36 (${pad_left(mv.pct.to_str(), 3)}%)"
    tag = if mv.shuts_box { "SHUT BOX!" } else if mv.one_die { "1-die" } else { "2-die" }
    "${star} ${combo_s} ${odds_s}  ${pad_right(tag, 9)}  rem ${rem_after.to_str()}"
}

hint_lines : Model -> List(Str)
hint_lines = |m| {
    target = m.left + m.right
    picked_val = value_for(m.picked, m.mode)
    need = if picked_val <= target { (target - picked_val).to_str() } else { "over" }
    rem = remaining_sum(m.shut, m.mode)
    moves = ranked_moves(m.shut, m.mode, target)
    header = "HINT: Tgt ${target.to_str()} | Pick ${picked_val.to_str()} (need ${need}) | ${List.len(moves).to_str()} valid | Rem ${rem.to_str()}"
    if List.is_empty(moves) {
        [frame_sep, frame_line(header), frame_line("No exact subsets remain. Round blocked.")]
    } else {
        top = List.sublist(moves, { start: 0, len: 4 })
        rem_after = rem - target
        rows = List.fold(top, { lines: [], idx: 0 }, |st, mv| {
            line = frame_line(hint_row_line(mv, m.mode, rem_after, st.idx == 0))
            { lines: List.append(st.lines, line), idx: st.idx + 1 }
        })
        footer =
            if dead_pick(m) {
                frame_line("Dead pick: no completion exists. U undo / C clear, re-pick.")
            } else if pick_survival36(m) != 0 {
                match List.first(moves) {
                    Ok(best_mv) => frame_line("Your pick leaves ${pick_survival36(m).to_str()}/36; best leaves ${best_mv.odds36.to_str()}/36.")
                    Err(_) => frame_line("Tip: B loads best move into selection; Z shuts it.")
                }
            } else {
                frame_line("Tip: B loads best move (assist); Z shuts exact picks.")
            }
        List.concat([frame_sep, frame_line(header)], List.append(rows.lines, footer))
    }
}

legend_lines : List(Str)
legend_lines = [
    frame_sep,
    frame_line("LEGEND:  [n] cursor   # shut shutter   + picked   . open"),
    frame_line("1-die: 9-tile/double after 7-9 shut; 12-tile after 7-12 shut."),
    frame_line("Hint ranks by next-roll survival odds, fewest tiles, high tile."),
    frame_line("Grades D/C/B/A/S at 30/50/70/85/100%; assists cap S/A/B."),
    frame_line("Modes: 9-tile (45) | 12-tile (78) | double-round (90)."),
]

help_lines : List(Str)
help_lines = [
    frame_sep,
    frame_line("HELP:  A/D or Left/Right move  X/pick toggle  Z/shut exact"),
    frame_line("1-9 (10-12) direct pick   0/C clear   U/undo pick, then shut"),
    frame_line("H/hint + B/best = assists (cap grade)  L/legend  P pause"),
    frame_line("Buttons: [Hint] [Undo] [Next] [Reset] [Pause]  N next"),
    frame_line("M9/M12/MD mode   Reset replay same seed (keeps session best)"),
]

status_line : Model -> Str
status_line = |m| {
    target = m.left + m.right
    picked_val = value_for(m.picked, m.mode)
    score = current_score(m)
    max_pts = max_total_score(m.mode)
    grade = grade_for(score, max_pts, m.assists)
    moves_n = List.len(find_combos(m.shut, m.mode, target))
    last_tag =
        if m.last_shut == 0 { "" }
        else { "Last ${format_combo(m.last_shut, m.mode)} +${value_for(m.last_shut, m.mode).to_str()} | " }
    if m.paused {
        "PAUSED - P/[Pause] resume  Reset replay  H hint  Help"
    } else if m.phase == "won" {
        if m.mode == mode_double_round and score == 90 {
            "DOUBLE SHUT! Grade ${grade} 90/90 assists ${m.assists.to_str()}! N next Reset"
        } else if m.assists == 0 {
            "BOX SHUT! Grade S ${score.to_str()}/${max_pts.to_str()} clean! N next (harder)"
        } else {
            "BOX SHUT! Grade ${grade} ${score.to_str()}/${max_pts.to_str()} assists ${m.assists.to_str()} N next"
        }
    } else if m.phase == "round_over" {
        "Round 1 done (${m.round_one_score.to_str()}/45). Press N for Round 2!"
    } else if m.phase == "blocked" {
        if max_pts - score <= 3 {
            "Blocked - near miss! Grade ${grade} ${score.to_str()}/${max_pts.to_str()} N next Reset"
        } else {
            "Blocked! Grade ${grade} ${score.to_str()}/${max_pts.to_str()} no set for ${target.to_str()}. N next"
        }
    } else if dead_pick(m) {
        "DEAD PICK ${picked_val.to_str()}/${target.to_str()} need ${(target - picked_val).to_str()} - no open set makes it. U/C fix"
    } else if picked_val == target and m.picked != 0 {
        if pick_survival36(m) <= 12 {
            "EXACT ${picked_val.to_str()}/${target.to_str()} but risky: leaves ${pick_survival36(m).to_str()}/36. Z or U"
        } else {
            "Picked ${picked_val.to_str()}/${target.to_str()} EXACT leaves ${pick_survival36(m).to_str()}/36 - Z shut"
        }
    } else if picked_val > target {
        "Picked ${picked_val.to_str()}/${target.to_str()} -> TOO HIGH! U undo / X unpick."
    } else if moves_n == 1 {
        "ONLY MOVE for ${target.to_str()}: picked ${picked_val.to_str()}/${target.to_str()} need ${(target - picked_val).to_str()}"
    } else {
        "${last_tag}Picked ${picked_val.to_str()}/${target.to_str()} need ${(target - picked_val).to_str()}  Moves ${moves_n.to_str()}"
    }
}

goal_line : Model -> Str
goal_line = |m| {
    goal = next_goal(m)
    score = current_score(m)
    need = if goal.pts > score { goal.pts - score } else { 0 }
    goal_tag =
        if m.phase == "won" { "Goal cleared: grade ${grade_for(score, max_total_score(m.mode), m.assists)}" }
        else if need == 0 { "Goal: grade ${goal.letter} reached, chase the box" }
        else { "Goal: grade ${goal.letter} at ${goal.pts.to_str()} pts (need ${need.to_str()})" }
    "${goal_tag} | Best ${current_best(m).to_str()} | Rank ${rank_name(m.rounds_won)}"
}

view : Model -> Str
view = |m| {
    target = m.left + m.right
    other = if m.right == 0 { "-" } else { m.right.to_str() }
    die_tag = if one_die_active(m.shut, m.mode) { "1-die" } else { "2-die" }
    rem = remaining_sum(m.shut, m.mode)
    moves_n = List.len(find_combos(m.shut, m.mode, target))
    round_tag = if m.mode == mode_double_round { " R${m.round.to_str()}/2" } else { "" }
    header = "SHUTTER NINE [${mode_name(m.mode)}${round_tag}]"
    stats = "Score ${current_score(m).to_str()}/${max_total_score(m.mode).to_str()} Best ${current_best(m).to_str()} S:${m.seed.to_str()}"
    top_row = "${pad_right(header, 38)}${pad_left(stats, 32)}"
    dice_row = "Dice [${m.left.to_str()}] [${other}]  Tgt ${target.to_str()} | ${die_tag} | Rem ${rem.to_str()} | Moves ${moves_n.to_str()} | T:${m.turns.to_str()}"
    shutters = List.fold(tiles_for(m.mode), "Shutters: ", |s, t| "${s}${tile_cell(m, t)}")
    marks = List.fold(tiles_for(m.mode), "Selected: ", |s, t| "${s}${pick_cell(m, t)}")
    session_row = "Session: Won ${m.rounds_won.to_str()}/${m.rounds_played.to_str()} | Streak ${m.streak.to_str()} | Total ${m.total_score.to_str()} | Assist ${m.assists.to_str()}"
    live_pct = current_score(m) * 100 / max_total_score(m.mode)
    live_row = "Live: ${current_score(m).to_str()}/${max_total_score(m.mode).to_str()} pts (${live_pct.to_str()}%) | Best ${current_best(m).to_str()} | To shut ${rem.to_str()} | Turn ${m.turns.to_str()}"
    base = [
        frame_sep,
        frame_line(top_row),
        frame_sep,
        frame_line(dice_row),
        frame_line(live_row),
        frame_line(session_row),
        frame_line(goal_line(m)),
        frame_line(""),
        frame_line(shutters),
        frame_line(marks),
        frame_line(status_line(m)),
    ]
    with_hint = if m.show_hint { List.concat(base, hint_lines(m)) } else { base }
    with_legend = if m.show_legend { List.concat(with_hint, legend_lines) } else { with_hint }
    with_help = if m.show_help { List.concat(with_legend, help_lines) } else { with_legend }
    footer = [
        frame_sep,
        frame_line("[Hint] [Undo] [Next] [Reset] [Best] [Clear] [Legend] [Help] [Pause]"),
        frame_line("A/D move  X pick  Z shut  U undo  C clear  H hint  B best  P pause"),
        frame_line("1-9 jump  L legend  Help  M9/M12/MD mode  N next  Reset"),
        frame_sep,
    ]
    Str.join_with(List.concat(with_help, footer), "\n")
}

# --- Records JSON ---

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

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
id_raw_records = |m| {
    points = current_score(m)
    max_pts = max_total_score(m.mode)
    left = max_pts - points
    mname = mode_name(m.mode)
    valid_n = if m.phase == "in_progress" { List.len(find_combos(m.shut, m.mode, m.left + m.right)) } else { 0 }
    one_d = bool_str(one_die_active(m.shut, m.mode))
    goal = next_goal(m)
    goal_need = if goal.pts > points { goal.pts - points } else { 0 }
    only_m = bool_str(m.phase == "in_progress" and valid_n == 1)
    summary = "Shutter Nine (${mname}) ${m.phase}, ${points.to_str()} of ${max_pts.to_str()} points"
    result = "{\"app_id\":\"shutter-nine\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${points.to_str()},\"outcome\":\"${m.phase}\",\"mode\":\"${mname}\",\"summary\":\"${summary}\"}"
    "{\"turns\":${m.turns.to_str()},\"remaining\":${left.to_str()},\"score\":${points.to_str()},\"live_score\":${points.to_str()},\"score_pct\":${(points * 100 / max_pts).to_str()},\"phase\":\"${m.phase}\",\"target\":${(m.left + m.right).to_str()},\"picked_value\":${value_for(m.picked, m.mode).to_str()},\"max_score\":${max_pts.to_str()},\"shut\":${m.shut.to_str()},\"mode\":\"${mname}\",\"round\":${m.round.to_str()},\"best_score\":${current_best(m).to_str()},\"rounds_played\":${m.rounds_played.to_str()},\"rounds_won\":${m.rounds_won.to_str()},\"streak\":${m.streak.to_str()},\"one_die\":${one_d},\"valid_moves\":${valid_n.to_str()},\"grade\":\"${grade_for(points, max_pts, m.assists)}\",\"assists\":${m.assists.to_str()},\"paused\":${bool_str(m.paused)},\"dead_pick\":${bool_str(dead_pick(m))},\"only_move\":${only_m},\"pick_survival36\":${pick_survival36(m).to_str()},\"last_shut\":${m.last_shut.to_str()},\"last_shut_value\":${value_for(m.last_shut, m.mode).to_str()},\"rank\":\"${rank_name(m.rounds_won)}\",\"goal_grade\":\"${goal.letter}\",\"goal_next_pts\":${goal.pts.to_str()},\"goal_need\":${goal_need.to_str()},\"app_result\":${result}}"
}

# --- Text & Strict Parsing Helpers ---

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
        Ok(n) => n
        Err(_) => 0
    }

parse_u64_strict : Str -> Try(U64, [InvalidNum])
parse_u64_strict = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n == 0 {
        Err(InvalidNum)
    } else if n > 1 and List.first(bytes) == Ok(48) {
        Err(InvalidNum)
    } else {
        all_digits = List.all(bytes, |b| b >= 48 and b <= 57)
        if !all_digits {
            Err(InvalidNum)
        } else {
            match U64.from_str(s) {
                Ok(v) => Ok(v)
                Err(_) => Err(InvalidNum)
            }
        }
    }
}

join_u64s : List(U64) -> Str
join_u64s = |items|
    Str.join_with(List.map(items, |n| n.to_str()), ",")

parse_u64_list : Str -> Try(List(U64), [InvalidList])
parse_u64_list = |s|
    if s == "" {
        Ok([])
    } else {
        parts = Str.split_on(s, ",")
        List.fold(parts, Ok([]), |acc_res, part|
            match acc_res {
                Err(_) => Err(InvalidList)
                Ok(acc) =>
                    match parse_u64_strict(part) {
                        Ok(v) => Ok(List.append(acc, v))
                        Err(_) => Err(InvalidList)
                    }
            }
        )
    }

flags_of : Model -> U64
flags_of = |m|
    (if m.show_hint { 1 } else { 0 })
        + (if m.show_help { 2 } else { 0 })
        + (if m.show_legend { 4 } else { 0 })
        + (if m.paused { 8 } else { 0 })
        + (if m.hint_seen { 16 } else { 0 })

apply_flags : Model, U64 -> Model
apply_flags = |m, flags| {
    ..m,
    show_hint: flags % 2 == 1,
    show_help: (flags / 2) % 2 == 1,
    show_legend: (flags / 4) % 2 == 1,
    paused: (flags / 8) % 2 == 1,
    hint_seen: (flags / 16) % 2 == 1,
}

# --- Canonical S2 Snapshot & Restore (plus Strict Legacy S1 Fallback) ---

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
id_raw_snapshot = |m|
    Str.join_with(
        [
            "S2",
            "v=2",
            "m=${m.mode.to_str()}",
            "s=${m.seed.to_str()}",
            "r=${m.round.to_str()}",
            "r1=${m.round_one_score.to_str()}",
            "b9=${m.best_nine.to_str()}",
            "b12=${m.best_twelve.to_str()}",
            "bd=${m.best_double.to_str()}",
            "rp=${m.rounds_played.to_str()}",
            "rw=${m.rounds_won.to_str()}",
            "ts=${m.total_score.to_str()}",
            "sk=${m.streak.to_str()}",
            "p=${m.pos.to_str()}",
            "k=${m.picked.to_str()}",
            "f=${flags_of(m).to_str()}",
            "h=${join_u64s(m.history)}",
            "sh=${join_u64s(m.series_history)}",
            "u=${join_u64s(m.undo_stack)}",
            "a=${m.assists.to_str()}",
        ],
        "|",
    )

legal_mask : U64, U64, U64 -> Bool
legal_mask = |shut, picked, mode|
    picked <= full_mask(mode)
        and List.all(tiles_for(mode), |tile| !marked(shut, tile) or !marked(picked, tile))

select_set : Model, U64, U64 -> Model
select_set = |m, pos, code|
    if m.phase != "in_progress" or pos < 1 or pos > max_tile(m.mode) or code < 100 or code > 100 + full_mask(m.mode) {
        m
    } else {
        picked = code - 100
        if legal_mask(m.shut, picked, m.mode) { { ..m, picked: picked, pos: pos } } else { m }
    }

apply_shut_mask : Model, U64 -> Try(Model, [BadMove])
apply_shut_mask = |m, mask|
    if m.phase != "in_progress" or mask == 0 or !legal_mask(m.shut, mask, m.mode) {
        Err(BadMove)
    } else if value_for(mask, m.mode) != m.left + m.right {
        Err(BadMove)
    } else {
        Ok(close({ ..m, picked: mask }))
    }

replay_shuts : Model, List(U64) -> Try(Model, [BadMove])
replay_shuts = |start, masks|
    List.fold(masks, Ok(start), |acc_res, mask|
        match acc_res {
            Err(_) => Err(BadMove)
            Ok(m) => apply_shut_mask(m, mask)
        }
    )

valid_undo_stack : List(U64), U64, U64 -> Bool
valid_undo_stack = |stack, shut, mode|
    List.len(stack) <= 16
        and List.all(stack, |mask| legal_mask(shut, mask, mode))

legacy_s1_snapshot : Model -> Str
legacy_s1_snapshot = |m|
    "S1${(m.seed + 1000).to_str()}${m.path}${m.pos.to_str()}${(m.picked + 100).to_str()}"

restore_s1 : Str -> Model
restore_s1 = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 10 or n > 37 or n % 3 != 1 {
        init(0)
    } else {
        seed = (number(bytes, 2, 4) + 5000) % 6000
        played = List.fold(tiles_nine, init(seed), |m, tile| {
            offset = 3 + tile * 3
            if offset < n - 4 {
                update(select_set(m, 1, number(bytes, offset, 3)), 1, "z")
            } else {
                m
            }
        })
        result = select_set(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
        if legacy_s1_snapshot(result) == text { result } else { init(0) }
    }
}

parse_field : List(Str), U64, Str -> Try(Str, [BadField])
parse_field = |parts, idx, prefix|
    match List.get(parts, idx) {
        Ok(part) =>
            if Str.starts_with(part, prefix) {
                Ok(Str.drop_prefix(part, prefix))
            } else {
                Err(BadField)
            }
        Err(_) => Err(BadField)
    }

parse_u64_field : List(Str), U64, Str -> Try(U64, [BadField])
parse_u64_field = |parts, idx, prefix|
    match parse_field(parts, idx, prefix) {
        Err(_) => Err(BadField)
        Ok(raw) =>
            match parse_u64_strict(raw) {
                Ok(v) => Ok(v)
                Err(_) => Err(BadField)
            }
    }

parse_list_field : List(Str), U64, Str -> Try(List(U64), [BadField])
parse_list_field = |parts, idx, prefix|
    match parse_field(parts, idx, prefix) {
        Err(_) => Err(BadField)
        Ok(raw) =>
            match parse_u64_list(raw) {
                Ok(items) => Ok(items)
                Err(_) => Err(BadField)
            }
    }

restore_s2 : Str -> Model
restore_s2 = |text| {
    parts = Str.split_on(text, "|")
    if List.len(parts) != 19 and List.len(parts) != 20 {
        init(0)
    } else if parse_field(parts, 0, "S2") != Ok("") or parse_field(parts, 1, "v=") != Ok("2") {
        init(0)
    } else {
        fields = (
            parse_u64_field(parts, 2, "m="),
            parse_u64_field(parts, 3, "s="),
            parse_u64_field(parts, 4, "r="),
            parse_u64_field(parts, 5, "r1="),
            parse_u64_field(parts, 6, "b9="),
            parse_u64_field(parts, 7, "b12="),
            parse_u64_field(parts, 8, "bd="),
            parse_u64_field(parts, 9, "rp="),
            parse_u64_field(parts, 10, "rw="),
            parse_u64_field(parts, 11, "ts="),
            parse_u64_field(parts, 12, "sk="),
            parse_u64_field(parts, 13, "p="),
            parse_u64_field(parts, 14, "k="),
            parse_u64_field(parts, 15, "f="),
            parse_list_field(parts, 16, "h="),
            parse_list_field(parts, 17, "sh="),
            parse_list_field(parts, 18, "u="),
            if List.len(parts) == 20 { parse_u64_field(parts, 19, "a=") } else { Ok(0) },
        )
        match fields {
            (Ok(mode), Ok(seed), Ok(round), Ok(r1), Ok(b9), Ok(b12), Ok(bd), Ok(rp), Ok(rw), Ok(ts), Ok(sk), Ok(pos), Ok(picked), Ok(flags), Ok(hist), Ok(shist), Ok(ustack), Ok(assists)) => {
                valid_hdr =
                    mode <= mode_double_round
                        and seed < 6000
                        and (round == 1 or (mode == mode_double_round and round == 2))
                        and b9 <= 45
                        and b12 <= 78
                        and bd <= 90
                        and rw <= rp
                        and sk <= rw
                        and flags <= 31
                        and (List.len(parts) == 20 or flags <= 7)
                        and assists <= 999
                        and pos >= 1
                        and pos <= max_tile(mode)
                if !valid_hdr {
                    init(0)
                } else {
                    base_res =
                        if mode == mode_double_round and round == 2 {
                            match replay_shuts(init_mode(seed, mode), shist) {
                                Ok(after_r1) =>
                                    if after_r1.phase == "round_over" and after_r1.round_one_score == r1 {
                                        Ok(next_round(after_r1))
                                    } else {
                                        Err(BadMove)
                                    }
                                Err(_) => Err(BadMove)
                            }
                        } else if List.is_empty(shist) and ((mode != mode_double_round and r1 == 0) or (mode == mode_double_round and round == 1)) {
                            Ok(init_mode(seed, mode))
                        } else {
                            Err(BadMove)
                        }
                    replayed_res =
                        match base_res {
                            Err(_) => Err(BadMove)
                            Ok(b) => replay_shuts(b, hist)
                        }
                    match replayed_res {
                        Err(_) => init(0)
                        Ok(replayed) =>
                            if !legal_mask(replayed.shut, picked, mode)
                                or !valid_undo_stack(ustack, replayed.shut, mode)
                            {
                                init(0)
                            } else {
                                applied = apply_flags(
                                    {
                                        ..replayed,
                                        pos: pos,
                                        picked: picked,
                                        undo_stack: ustack,
                                        best_nine: b9,
                                        best_twelve: b12,
                                        best_double: bd,
                                        rounds_played: rp,
                                        rounds_won: rw,
                                        total_score: ts,
                                        streak: sk,
                                        assists: assists,
                                    },
                                    flags,
                                )
                                # Pre-assist saves grandfather a shown hint as seen.
                                hydrated =
                                    if List.len(parts) == 19 {
                                        { ..applied, hint_seen: applied.show_hint }
                                    } else {
                                        applied
                                    }
                                canonical =
                                    if List.len(parts) == 20 {
                                        snapshot(hydrated) == text and (!hydrated.show_hint or hydrated.hint_seen)
                                    } else {
                                        snapshot({ ..hydrated, hint_seen: Bool.False }) == "${text}|a=0"
                                    }
                                if canonical { hydrated } else { init(0) }
                            }
                    }
                }
            }
            _ => init(0)
        }
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.starts_with(text, "S2|") {
        restore_s2(text)
    } else if Str.starts_with(text, "S1") {
        restore_s1(text)
    } else {
        init(0)
    }

# --- Authored Expect Test Suite (50 Tests) ---

# Helper for view invariants: no ANSI escape byte (27) and every line <= 78 cols.
view_ok : Str -> Bool
view_ok = |text| {
    no_escape = List.all(Str.to_utf8(text), |b| b != 27)
    lines_fit = List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= 78)
    no_escape and lines_fit and !Str.is_empty(text)
}

# 1. Existing: possible() basic subset checks
expect possible(0, 9, 12) and !possible(510, 9, 2) and possible(510, 9, 1)

# 2. Existing: no-op keys and toggle round-trip return exact init(0)
expect play(init(0), "zxzx?") == init(0)

# 3. Existing: seed-0 first move shuts tile 7 and rolls target 8
expect {
    first = play(init(0), "aaaxz")
    selected = play(first, "aaax")
    first.shut == 64 and selected.picked == 0 and first.left + first.right == 8
}

# 4. Existing: pending selection snapshot/restore round-trip
expect {
    pending = play(init(0), "aaaxzaaxzdxddd")
    pending.picked == 2 and pending.pos == 5 and restore(snapshot(pending)) == pending
}

# 5. Existing: winning ("shut the box") in 9-tile mode gives 45 points
expect {
    start = init(0)
    final = play({ ..start, shut: 510, left: 1, right: 0 }, "xz")
    final.phase == "won" and value(final.shut) == 45 and final.best_nine == 45 and final.rounds_won == 1
}

# 6. Existing: seed-0 stuck loss ("blocked") with 44 points in 6 turns
box = play(init(0), "aaaxzaaxzdxdddxzdddxddxzddxzaxz")
expect box.phase == "blocked" and box.turns == 6 and box.left == 3 and box.right == 0

# 7. Existing: records JSON contains score 44 and app_result completion contract
expect value(box.shut) == 44 and Str.contains(records(box), "\"score\":44") and Str.contains(records(box), "\"app_result\"") and Str.contains(records(box), "\"result_kind\":\"completion\"")

# 8. Blocked snapshot/restore, post-game no-op, and reset (session kept)
expect {
    replayed = update(box, 1, "reset")
    restore(snapshot(box)) == box
        and play(box, "daxz") == box
        and replayed.seed == 0
        and replayed.shut == 0
        and replayed.phase == "in_progress"
        and replayed.best_nine == 44
        and replayed.rounds_played == 1
        and replayed.total_score == 44
}

# 9. Existing: malformed legacy S1 snapshots fall back to init(0)
expect restore("S110001641164") == init(0) and restore("S110010612") == init(0)

# 10. Existing: reset preserves non-zero seed deterministically
expect update(play(init(7891), "xd"), 1, "reset") == init(7891)

# 11. Determinism: same seed produces identical initial state; period wraps mod 6000
expect init(42) == init(6042) and init(42) != init(43)

# 12. Rule variant: 12-tile mode geometry, score cap, and 1-die rule
expect {
    m12 = update(init(0), 1, "m12")
    m12.mode == mode_12_tile
        and max_tile(m12.mode) == 12
        and max_total_score(m12.mode) == 78
        and !one_die_active(4031, mode_12_tile)
        and one_die_active(4032, mode_12_tile)
        and remaining_sum(0, mode_12_tile) == 78
}

# 13. Rule variant: 12-tile cursor wrap and direct tile toggles (10, 11, 12)
expect {
    m12 = update(init(0), 1, "12-tile")
    wrapped = update(m12, 1, "a")
    picked12 = update(update(wrapped, 1, "12"), 1, "10")
    wrapped.pos == 12 and marked(picked12.picked, 12) and marked(picked12.picked, 10) and value_for(picked12.picked, mode_12_tile) == 22
}

# 14. Rule variant: 12-tile win shuts all 4095 bits for 78 points
expect {
    m12 = update(init(5), 1, "m12")
    picked12 = update({ ..m12, shut: 4094, left: 1, right: 0 }, 1, "1")
    won12 = update(picked12, 1, "z")
    won12.phase == "won" and current_score(won12) == 78 and won12.best_twelve == 78
}

# 15. Rule variant: double-round transitions from round 1 to round 2 and totals 90 max
expect {
    md = update(init(0), 1, "double-round")
    r1_done = update(update({ ..md, shut: 510, left: 1, right: 0 }, 1, "1"), 1, "z")
    r2_start = update(r1_done, 1, "next")
    r2_done = update(update({ ..r2_start, shut: 510, left: 1, right: 0 }, 1, "1"), 1, "z")
    r1_done.phase == "round_over"
        and r1_done.round_one_score == 45
        and r2_start.round == 2
        and r2_start.shut == 0
        and r2_done.phase == "won"
        and current_score(r2_done) == 90
        and r2_done.best_double == 90
        and Str.contains(view(r2_done), "DOUBLE SHUT!")
}

# 16. Rule variant: double-round blocked round 1 still advances to round 2 cleanly
expect {
    md = update(init(0), 1, "md")
    r1_blk = play(md, "aaaxzaaxzdxdddxzdddxddxzddxzaxz")
    r2 = update(r1_blk, 1, "n")
    r1_blk.phase == "round_over" and r1_blk.round_one_score == 44 and r2.round == 2 and r2.phase == "in_progress" and current_score(r2) == 44
}

# 17. Combination solver: exact count and sums for target 7 on open 9-tile board
expect {
    combos = find_combos(0, mode_9_tile, 7)
    List.len(combos) == 5 and List.all(combos, |c| value_for(c, mode_9_tile) == 7)
}

# 18. Combination solver: two-dice probability weights sum to 36
expect List.fold([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 0, |acc, s| acc + two_die_weight(s)) == 36

# 19. Combination solver: shutting the final tile has 36/36 (100%) survival odds
expect survival_out_of_36(511, mode_9_tile) == 36 and survival_pct(36) == 100

# 20. Combination solver: ranked moves order winning move first and prefer fewer tiles on tie
expect {
    win_ranked = ranked_moves(510, mode_9_tile, 1)
    match List.first(win_ranked) {
        Ok(mv) => mv.shuts_box and mv.odds36 == 36 and mv.mask == 1
        Err(_) => Bool.False
    }
}

# 21. Hint toggle & best-move loader command select an exact valid subset
expect {
    m0 = init(0)
    with_hint = update(m0, 1, "hint")
    loaded = update(with_hint, 1, "best")
    with_hint.show_hint
        and value_for(loaded.picked, loaded.mode) == loaded.left + loaded.right
        and loaded.turns == 0
        and Str.contains(view(with_hint), "HINT:")
        and view_ok(view(with_hint))
}

# 22. Undo restores prior turn selection step-by-step
expect {
    m0 = init(0)
    s1 = update(m0, 1, "1")
    s2 = update(s1, 1, "3")
    u1 = update(s2, 1, "undo")
    u2 = update(u1, 1, "u")
    s2.picked == 5 and u1.picked == 1 and u2.picked == 0 and List.is_empty(u2.undo_stack)
}

# 23. Clear is undoable
expect {
    s1 = update(update(init(0), 1, "2"), 1, "4")
    cleared = update(s1, 1, "clear")
    restored = update(cleared, 1, "undo")
    cleared.picked == 0 and restored.picked == s1.picked
}

# 24. Invalid close (wrong sum or empty pick) leaves state unchanged
expect {
    m0 = init(0)
    one = update(m0, 1, "1")
    update(m0, 1, "z") == m0 and update(one, 1, "z") == one
}

# 25. Multi-round session tracker keeps best score, wins, streak, and total across `next`
expect {
    m0 = init(0)
    m1 = play(m0, "aaaxzaaxzdxdddxzdddxddxzddxzaxz")
    m2 = update(m1, 1, "next")
    m2.seed == 137
        and m2.best_nine == 44
        and m2.rounds_played == 1
        and m2.rounds_won == 0
        and m2.total_score == 44
        and m2.streak == 0
        and m2.phase == "in_progress"
}

# 26. Legend and help toggles render cleanly within 78 cols without ANSI escapes
expect {
    m_all = update(update(update(init(0), 1, "h"), 1, "l"), 1, "help")
    txt = view(m_all)
    m_all.show_hint
        and m_all.show_legend
        and m_all.show_help
        and Str.contains(txt, "HINT:")
        and Str.contains(txt, "LEGEND:")
        and Str.contains(txt, "HELP:")
        and view_ok(txt)
}

# 27. 12-tile view with hint, legend, and help all open fits <= 78 cols with no escapes
expect {
    m12 = update(update(update(update(init(0), 1, "m12"), 1, "h"), 1, "l"), 1, "help")
    view_ok(view(m12)) and view_ok(layout(m12, 80, 24))
}

# 28. Double-round S2 snapshot/restore preserves round 1 history, round 2 state, and stats
expect {
    md = update(init(0), 1, "md")
    r1 = play(md, "aaaxzaaxzdxdddxzdddxddxzddxzaxz")
    r2 = update(update(update(r1, 1, "n"), 1, "h"), 1, "1")
    snap = snapshot(r2)
    Str.starts_with(snap, "S2|") and restore(snap) == r2
}

# 29. 12-tile S2 snapshot/restore round-trip with picks and undo stack
expect {
    m12 = update(update(update(init(12), 1, "m12"), 1, "b"), 1, "z")
    m12b = update(update(m12, 1, "12"), 1, "l")
    snap = snapshot(m12b)
    Str.starts_with(snap, "S2|") and restore(snap) == m12b
}

# 30. Malformed S2 snapshots fall back safely to init(0)
expect {
    restore("S2|bad") == init(0)
        and restore("S2|v=9|m=0|s=0|r=1|r1=0|b9=0|b12=0|bd=0|rp=0|rw=0|ts=0|sk=0|p=1|k=0|f=0|h=|sh=|u=") == init(0)
        and restore("S2|v=2|m=0|s=00|r=1|r1=0|b9=0|b12=0|bd=0|rp=0|rw=0|ts=0|sk=0|p=1|k=0|f=0|h=|sh=|u=") == init(0)
        and restore("S2|v=2|m=0|s=0|r=1|r1=0|b9=0|b12=0|bd=0|rp=0|rw=0|ts=0|sk=0|p=1|k=0|f=0|h=999|sh=|u=") == init(0)
        and restore("S2|v=2|m=0|s=0|r=2|r1=0|b9=0|b12=0|bd=0|rp=0|rw=0|ts=0|sk=0|p=1|k=0|f=0|h=|sh=|u=") == init(0)
        and restore("garbage") == init(0)
}

# 31. Records JSON accurately reflects variant metadata for 12-tile and double-round
expect {
    m12 = update(init(0), 1, "m12")
    r12 = records(m12)
    md = update(init(0), 1, "md")
    rd = records(md)
    Str.contains(r12, "\"mode\":\"12-tile\"")
        and Str.contains(r12, "\"max_score\":78")
        and Str.contains(r12, "\"app_id\":\"shutter-nine\"")
        and Str.contains(rd, "\"mode\":\"double-round\"")
        and Str.contains(rd, "\"max_score\":90")
}

# 32. Strict number parser rejects leading zeros, empty strings, and non-digits
expect {
    parse_u64_strict("0") == Ok(0)
        and parse_u64_strict("42") == Ok(42)
        and parse_u64_strict("") == Err(InvalidNum)
        and parse_u64_strict("01") == Err(InvalidNum)
        and parse_u64_strict("1a") == Err(InvalidNum)
}

# 33. Arrow/word/button aliases canonicalise to the same transitions
expect {
    m0 = init(0)
    update(m0, 1, "ArrowLeft") == update(m0, 1, "a")
        and update(m0, 1, "right") == update(m0, 1, "d")
        and update(m0, 1, "pick") == update(m0, 1, "x")
        and update(m0, 1, "[Hint]") == update(m0, 1, "hint")
        and update(m0, 1, "tip").show_hint
        and canonical_key("takeback") == "undo"
        and canonical_key("[Next]") == "next"
        and canonical_key("[Reset]") == "reset"
        and canonical_key("shut") == "z"
}

# 34. Button row and live score render in view; records carry live fields
expect {
    moved = play(init(0), "aaaxz")
    txt = view(moved)
    rec = records(moved)
    Str.contains(txt, "[Hint] [Undo] [Next] [Reset]")
        and Str.contains(txt, "Live: 7/45 pts (15%)")
        and Str.contains(rec, "\"live_score\":7")
        and Str.contains(rec, "\"score_pct\":15")
        and Str.contains(rec, "\"phase\":\"in_progress\"")
        and Str.contains(rec, "\"target\":8")
        and view_ok(txt)
}

# 35. Undo takes back a shut turn once selection undo is exhausted
expect {
    one_turn = play(init(0), "aaaxz")
    two_turns = play(one_turn, "aaxz")
    picked = update(one_turn, 1, "1")
    update(one_turn, 1, "undo") == init(0)
        and update(two_turns, 1, "[Undo]").shut == 64
        and update(two_turns, 1, "undo").turns == 1
        and restore(snapshot(update(two_turns, 1, "undo"))) == update(two_turns, 1, "undo")
        and update(picked, 1, "undo").picked == 0
        and update(picked, 1, "undo").shut == 64
}

# 36. Next after a win escalates difficulty; after blocked it retries
expect {
    start = init(0)
    won9 = play({ ..start, shut: 510, left: 1, right: 0 }, "xz")
    harder = update(won9, 1, "[Next]")
    won12 = play({ ..harder, shut: 4094, left: 1, right: 0 }, "1z")
    hardest = update(won12, 1, "next")
    harder.mode == mode_12_tile
        and harder.seed == 137
        and harder.best_nine == 45
        and harder.phase == "in_progress"
        and won12.phase == "won"
        and hardest.mode == mode_double_round
        and hardest.seed == 274
        and update(box, 1, "next").mode == mode_9_tile
}

# 37. Reset/restart/[Reset] replay the seed and keep session records
expect {
    via_word = update(box, 1, "restart")
    via_button = update(box, 1, "[Reset]")
    via_word == via_button
        and via_word == update(box, 1, "reset")
        and via_word.best_nine == 44
        and via_word.rounds_played == 1
        and restore(snapshot(via_word)) == via_word
}

# 38. Hint stays available after the round ends; undo there is a no-op
expect {
    hinted = update(box, 1, "[Hint]")
    hinted.show_hint
        and Str.contains(view(hinted), "HINT:")
        and update(box, 1, "undo") == box
        and view_ok(view(hinted))
}

# Helper: load the best move and shut it, repeatedly, to completion.
auto_finish : Model, U64 -> Model
auto_finish = |m, steps|
    if m.phase != "in_progress" or steps == 0 {
        m
    } else {
        auto_finish(play(m, "bz"), steps - 1)
    }

# 39. Best-move autoplay plays a full game to completion from seed 0
expect {
    final = auto_finish(init(0), 12)
    (final.phase == "won" or final.phase == "blocked")
        and final.turns >= 1
        and final.turns <= 9
        and current_score(final) == value(final.shut)
        and final.rounds_played == 1
        and restore(snapshot(final)) == final
        and Str.contains(records(final), "\"live_score\":")
}

# 40. Alias-driven state snapshots/restores identically (tape stays valid)
expect {
    aliased = update(update(init(0), 1, "right"), 1, "pick")
    aliased.pos == 2
        and aliased.picked == 2
        and restore(snapshot(aliased)) == aliased
        and update(aliased, 1, "takeback").picked == 0
}

# 41. Pause blocks play, aliases resume, paused state snapshots/restores
expect {
    paused_m = update(play(init(0), "aaaxz"), 1, "[Pause]")
    txt = view(paused_m)
    paused_m.paused
        and update(paused_m, 1, "d") == paused_m
        and update(paused_m, 1, "z") == paused_m
        and update(paused_m, 1, "next") == paused_m
        and !update(paused_m, 1, "resume").paused
        and !update(paused_m, 1, "p").paused
        and canonical_key("[Pause]") == "pause"
        and Str.contains(txt, "PAUSED")
        and Str.contains(txt, "[Pause]")
        and restore(snapshot(paused_m)) == paused_m
        and view_ok(txt)
}

# 42. Dead pick is called out in view and records (need 1, tile 1 shut)
expect {
    dead = update({ ..init(0), shut: 1 }, 1, "6")
    dead_pick(dead)
        and Str.contains(view(dead), "DEAD PICK")
        and Str.contains(records(dead), "\"dead_pick\":true")
        and !dead_pick(update(init(0), 1, "6"))
}

# 43. Exact pick shows its survival odds; last shut tile is fed back
expect {
    one_turn = play(init(0), "aaaxz")
    exact = update(one_turn, 1, "8")
    Str.contains(view(one_turn), "Last [7] +7")
        and Str.contains(view(exact), "EXACT")
        and Str.contains(view(exact), "/36")
        and pick_survival36(exact) > 0
        and Str.contains(records(one_turn), "\"last_shut_value\":7")
        and view_ok(view(exact))
}

# 44. Assists: hint counts once per round, best counts, grade caps apply
expect {
    hinted = play(init(0), "hhh")
    loaded = update(hinted, 1, "best")
    hinted.assists == 1
        and hinted.show_hint
        and loaded.assists == 2
        and grade_for(45, 45, 0) == "S"
        and grade_for(45, 45, 1) == "A"
        and grade_for(45, 45, 3) == "B"
        and grade_for(44, 45, 0) == "A"
        and grade_for(0, 45, 0) == "E"
        and restore(snapshot(loaded)) == loaded
        and Str.contains(snapshot(loaded), "|a=2")
}

# 45. Goal and campaign rank render and record from the first turn
expect {
    m0 = init(0)
    txt = view(m0)
    Str.contains(txt, "Goal: grade D at 14 pts (need 14)")
        and Str.contains(txt, "Rank Novice")
        and rank_name(1) == "Hinge Hand"
        and rank_name(10) == "Box Master"
        and Str.contains(records(m0), "\"goal_next_pts\":14")
        and Str.contains(records(m0), "\"rank\":\"Novice\"")
        and view_ok(txt)
}

# 46. Only-move danger and a clean win to completion at grade S
expect {
    start = { ..init(0), shut: 510, left: 1, right: 0 }
    won = play(start, "xz")
    Str.contains(view(start), "ONLY MOVE")
        and Str.contains(records(start), "\"only_move\":true")
        and won.phase == "won"
        and Str.contains(view(won), "Grade S")
        and Str.contains(records(won), "\"grade\":\"S\"")
}

# 47. Blocked near-miss grades A; Next retries clean (hint/assists reset)
expect {
    hinted_box = update(box, 1, "hint")
    retried = update(hinted_box, 1, "next")
    Str.contains(view(box), "near miss")
        and Str.contains(view(box), "Grade A")
        and Str.contains(records(box), "\"grade\":\"A\"")
        and hinted_box.assists == 1
        and retried.assists == 0
        and !retried.show_hint
        and retried.mode == mode_9_tile
        and retried.seed == 137
}

# 48. Pre-assist 19-field S2 saves still restore (hint grandfathered)
expect {
    old_plain = "S2|v=2|m=0|s=0|r=1|r1=0|b9=0|b12=0|bd=0|rp=0|rw=0|ts=0|sk=0|p=1|k=0|f=0|h=|sh=|u="
    old_hint = "S2|v=2|m=0|s=0|r=1|r1=0|b9=0|b12=0|bd=0|rp=0|rw=0|ts=0|sk=0|p=1|k=0|f=1|h=|sh=|u="
    restored_hint = restore(old_hint)
    restore(old_plain) == init(0)
        and restored_hint.show_hint
        and restored_hint.hint_seen
        and restored_hint.assists == 0
        and restore(snapshot(restored_hint)) == restored_hint
}

# 49. Assisted autoplay still finishes win-or-blocked, grade capped
expect {
    final = auto_finish(init(0), 12)
    (final.phase == "won" or final.phase == "blocked")
        and final.assists >= 1
        and grade_for(current_score(final), 45, final.assists) != "S"
        and restore(snapshot(final)) == final
        and view_ok(view(final))
}

# 50. Double-round assists persist into round 2; undo keeps assists
expect {
    md = update(update(init(0), 1, "md"), 1, "hint")
    r1 = play(md, "aaaxzaaxzdxdddxzdddxddxzddxzaxz")
    r2 = update(r1, 1, "n")
    assisted = update(play(init(0), "aaaxz"), 1, "best")
    undone = play(assisted, "zu")
    r1.phase == "round_over"
        and r2.round == 2
        and r2.assists == 1
        and r2.show_hint
        and assisted.assists == 1
        and undone.assists == 1
        and undone.shut == 64
        and restore(snapshot(r2)) == r2
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
