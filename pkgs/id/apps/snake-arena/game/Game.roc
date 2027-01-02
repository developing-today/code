import lib.RocText
import lib.Line
import sim.BitBoard
import sim.SimSnapshot
import graph.RunGraph
import primitives.OptionalCap
import primitives.Cohort

## Pure simultaneous-move 8x8 AI duel snake arena (Refs #26001).
## Goal: eat the round's pellet target before the rival (or make it crash)
## to win the round; first to 3 round wins takes the match. Rounds escalate:
## the pellet target grows, the host tick speeds up, the win bonus grows, and
## a lethal ring shrinks the arena late in every round so a round cannot
## stall forever. Preserves tail-vacation collision semantics and 2-ply
## escape-exit AI lookahead. Snapshots are FNV-1a checksum-verified SA3
## (SA3 adds a notice code); legacy SA2 snapshots still restore.

Snake : {
    body : List(U64),
    direction : U64,
    score : U64,
}

Model : {
    seed : U64,
    tick : U64,
    round : U64,
    wins : U64,
    rival_wins : U64,
    total_score : U64,
    player : Snake,
    rival : Snake,
    pellet : U64,
    outcome : Str,
    notice : U64,
    paused : Bool,
    endless_mode : Bool,
    difficulty : Str,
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

grid_cells : U64
grid_cells = 64

match_wins_needed : U64
match_wins_needed = 3

## Notice codes: the last thing the player needs to hear about. Stored as a
## small code (not free text) so snapshots stay canonical and forge-proof.
notice_none : U64
notice_none = 0
notice_unknown : U64
notice_unknown = 1
notice_help : U64
notice_help = 2
notice_reverse : U64
notice_reverse = 3
notice_next_blocked : U64
notice_next_blocked = 4
notice_round_over : U64
notice_round_over = 5
notice_bad_step : U64
notice_bad_step = 6
notice_ate : U64
notice_ate = 7
notice_rival_ate : U64
notice_rival_ate = 8
notice_won_crash : U64
notice_won_crash = 9
notice_lost_crash : U64
notice_lost_crash = 10
notice_draw : U64
notice_draw = 11
notice_reset_round : U64
notice_reset_round = 12
notice_rematch : U64
notice_rematch = 13
notice_new_match : U64
notice_new_match = 14
notice_won_target : U64
notice_won_target = 15
notice_lost_target : U64
notice_lost_target = 16
notice_round_start : U64
notice_round_start = 17
notice_shrink : U64
notice_shrink = 18
notice_max : U64
notice_max = 18

## Pellets needed to win a round outright. Escalates, then caps.
target_pellets : U64 -> U64
target_pellets = |round|
    if round <= 1 { 2 }
    else if round == 2 { 3 }
    else if round == 3 { 4 }
    else { 5 }

## Tick at which the outer ring turns lethal (a second ring follows 18
## ticks later). Starts earlier in later rounds.
shrink_start : U64 -> U64
shrink_start = |round|
    if round <= 1 { 48 }
    else if round == 2 { 42 }
    else if round == 3 { 36 }
    else { 28 }

hazard_depth : U64, U64 -> U64
hazard_depth = |round, tick|
    if tick >= shrink_start(round) + 18 { 2 }
    else if tick >= shrink_start(round) { 1 }
    else { 0 }

is_hazard : U64, U64 -> Bool
is_hazard = |cell, depth| {
    x = cell % 8
    y = cell / 8
    cell < grid_cells and depth > 0 and
        (x < depth or x >= 8 - depth or y < depth or y >= 8 - depth)
}

## Round-win bonus banked on top of the pellets eaten. Escalates by round;
## taking the match adds a flat championship bonus.
base_bonus : U64 -> U64
base_bonus = |round|
    if round <= 1 { 5 }
    else if round == 2 { 7 }
    else if round == 3 { 9 }
    else if round == 4 { 11 }
    else { 13 }

win_bonus : Model -> U64
win_bonus = |model|
    base_bonus(model.round) + (if model.wins + 1 == match_wins_needed { 10 } else { 0 })

match_over : Model -> Bool
match_over = |model|
    (!model.endless_mode and model.wins >= match_wins_needed) or model.rival_wins >= match_wins_needed or model.round >= max_round

init_round : U64, U64, U64, U64, U64 -> Model
init_round = |seed, round, wins, rival_wins, total_score| {
    r = if round < 1 { 1 } else { round }
    player = { body: [27, 26, 25], direction: 1, score: 0 }
    rival = { body: [36, 37, 38], direction: 3, score: 0 }
    board = BitBoard.union(board_of(player.body), board_of(rival.body))
    {
        seed,
        tick: 0,
        round: r,
        wins,
        rival_wins,
        total_score,
        player,
        rival,
        pellet: place_pellet(seed, r - 1, board, 0, 0),
        outcome: "playing",
        notice: notice_none,
        paused: Bool.False,
        endless_mode: Bool.False,
        difficulty: "normal",
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| init_round(seed, 1, 0, 0, 0)

board_of : List(U64) -> BitBoard.BitBoard
board_of = |cells| List.fold(cells, BitBoard.empty, |board, cell| match BitBoard.insert(board, cell) {
    Ok(updated) => updated
    Err(_) => board
})

cell_taken : BitBoard.BitBoard, U64 -> Bool
cell_taken = |board, cell| match BitBoard.contains(board, cell) {
    Ok(taken) => taken
    Err(_) => Bool.True
}

## Deterministic pellet placement; never lands on a snake or inside the
## lethal shrink ring, so the goal is always reachable.
place_pellet : U64, U64, BitBoard.BitBoard, U64, U64 -> U64
place_pellet = |seed, tick, occupied, offset, depth|
    if offset >= grid_cells {
        grid_cells
    } else {
        cell = ((seed % grid_cells) + (tick % grid_cells) + offset) % grid_cells
        if cell_taken(occupied, cell) or is_hazard(cell, depth) {
            place_pellet(seed, tick, occupied, offset + 1, depth)
        } else {
            cell
        }
    }

head : Snake -> U64
head = |snake| List.get(snake.body, 0) ?? grid_cells

tail : Snake -> U64
tail = |snake| List.get(snake.body, List.len(snake.body) - 1) ?? grid_cells

next_cell : U64, U64 -> U64
next_cell = |cell, direction| {
    x = cell % 8
    y = cell / 8
    if cell >= grid_cells { grid_cells }
    else if direction == 0 { if y > 0 { cell - 8 } else { grid_cells } }
    else if direction == 1 { if x < 7 { cell + 1 } else { grid_cells } }
    else if direction == 2 { if y < 7 { cell + 8 } else { grid_cells } }
    else if direction == 3 { if x > 0 { cell - 1 } else { grid_cells } }
    else { grid_cells }
}

opposite : U64, U64 -> Bool
opposite = |left, right| (left + 2) % 4 == right

direction_of : Str -> U64
direction_of = |command|
    if command == "north" or command == "w" or command == "up" or command == "\u(1b)[A" { 0 }
    else if command == "east" or command == "d" or command == "right" or command == "\u(1b)[C" { 1 }
    else if command == "south" or command == "s" or command == "down" or command == "\u(1b)[B" { 2 }
    else if command == "west" or command == "a" or command == "left" or command == "\u(1b)[D" { 3 }
    else { 4 }

turn : U64, Str -> U64
turn = |direction, command| {
    wanted = direction_of(command)
    if wanted < 4 and !opposite(direction, wanted) { wanted } else { direction }
}

is_direction : Str -> Bool
is_direction = |command| direction_of(command) < 4

## The declared button row sends its labels verbatim ("Up", "[Up]", ...);
## the text box / Quake terminal accept the same words. Canonicalize every
## label and legacy glyph to one command so no advertised control is dead.
canonical : Str -> Str
canonical = |command|
    if command == "[Up]" or command == "Up" or command == "^" { "up" }
    else if command == "[Left]" or command == "Left" or command == "<" { "left" }
    else if command == "[Down]" or command == "Down" or command == "v" or command == "V" { "down" }
    else if command == "[Right]" or command == "Right" or command == ">" { "right" }
    else if command == "[Tick]" or command == "Tick" { "tick" }
    else if command == "[Next]" or command == "Next" { "next" }
    else if command == "[Reset]" or command == "Reset" or command == "restart" { "reset" }
    else if command == "[Help]" or command == "Help" or command == "?" or command == "h" { "help" }
    else if command == "again" { "rematch" }
    else { command }

body_blocks : Snake, Bool -> BitBoard.BitBoard
body_blocks = |snake, eats| {
    segments = List.drop_first(snake.body, 1)
    moving_segments = if eats { segments } else { List.keep_if(segments, |cell| cell != tail(snake)) }
    board_of(moving_segments)
}

safe_cell : Snake, Snake, U64, Bool, Bool -> Bool
safe_cell = |own, other, cell, own_eats, other_eats|
    cell < grid_cells and
        !cell_taken(body_blocks(own, own_eats), cell) and
        !cell_taken(body_blocks(other, other_eats), cell)

distance : U64, U64 -> U64
distance = |left, right| {
    lx = left % 8
    ly = left / 8
    rx = right % 8
    ry = right / 8
    dx = if lx > rx { lx - rx } else { rx - lx }
    dy = if ly > ry { ly - ry } else { ry - ly }
    dx + dy
}

moved_body : List(U64), U64, Bool -> List(U64)
moved_body = |body, cell, eats| {
    extended = List.prepend(body, cell)
    if eats { extended } else { List.take_first(extended, List.len(body)) }
}

next_tick_of : Model -> U64
next_tick_of = |model| if model.tick < max_tick { model.tick + 1 } else { max_tick }

## Count immediate safe escape exits from a simulated rival position (2-ply lookahead).
escape_exits : Snake, Snake, U64, U64 -> U64
escape_exits = |sim_rival, other, direction, depth| {
    dirs = [direction, (direction + 3) % 4, (direction + 1) % 4]
    List.fold(dirs, 0, |count, d| {
        n = next_cell(head(sim_rival), d)
        if n != head(other) and safe_cell(sim_rival, other, n, Bool.False, Bool.False) and !is_hazard(n, depth) {
            count + 1
        } else {
            count
        }
    })
}

choose_rival : Model, U64 -> U64
choose_rival = |model, player_target| {
    rival = model.rival
    depth = hazard_depth(model.round, next_tick_of(model))
    exit_depth = hazard_depth(model.round, next_tick_of(model) + 1)
    choices = [rival.direction, (rival.direction + 3) % 4, (rival.direction + 1) % 4]
    initial = { direction: rival.direction, exits: 0, distance: 65, found: Bool.False }
    chosen = List.fold(choices, initial, |cur_best, direction| {
        cell = next_cell(head(rival), direction)
        eats = cell == model.pellet
        player_eats = player_target == model.pellet
        head_conflict = cell == player_target or
            (cell == head(model.player) and player_target == head(rival))
        safe = safe_cell(rival, model.player, cell, eats, player_eats) and
            !head_conflict and !is_hazard(cell, depth)
        if !safe {
            cur_best
        } else {
            sim_r = { ..rival, body: moved_body(rival.body, cell, eats), direction }
            exits = escape_exits(sim_r, model.player, direction, exit_depth)
            dist = distance(cell, model.pellet)
            # Prefer moves with at least one escape exit (avoid dead ends), then closest to pellet
            better = !cur_best.found or
                (exits > 0 and cur_best.exits == 0) or
                ((exits > 0) == (cur_best.exits > 0) and (dist < cur_best.distance or (dist == cur_best.distance and exits > cur_best.exits)))
            if better {
                { direction, exits, distance: dist, found: Bool.True }
            } else {
                cur_best
            }
        }
    })
    chosen.direction
}

## Bank a finished round: pellets eaten always count, a round win adds the
## escalating bonus, and the total is clamped to the snapshot sanity bound
## so every reachable terminal state stays restorable.
finish_round : Model, Str, Snake, Snake, U64, U64, U64 -> Model
finish_round = |model, outcome, player, rival, pellet, tick, notice| {
    n_wins = if outcome == "player_won" { model.wins + 1 } else { model.wins }
    n_rwins = if outcome == "rival_won" { model.rival_wins + 1 } else { model.rival_wins }
    bonus = if outcome == "player_won" { win_bonus(model) } else { 0 }
    banked = model.total_score + player.score + bonus
    cap = model.round * max_round_score
    total_score = if banked > cap { cap } else { banked }
    { ..model, tick, wins: n_wins, rival_wins: n_rwins, total_score, player, rival, pellet, outcome, notice }
}

resolve_moves : Model, U64, U64 -> Model
resolve_moves = |model, player_direction, rival_direction| {
    next_tick = next_tick_of(model)
    depth = hazard_depth(model.round, next_tick)
    player_target = next_cell(head(model.player), player_direction)
    rival_target = next_cell(head(model.rival), rival_direction)
    player_eats = player_target == model.pellet
    rival_eats = rival_target == model.pellet
    heads_conflict = player_target == rival_target or
        (player_target == head(model.rival) and rival_target == head(model.player))
    player_safe = safe_cell(model.player, model.rival, player_target, player_eats, rival_eats) and
        !is_hazard(player_target, depth)
    rival_safe = safe_cell(model.rival, model.player, rival_target, rival_eats, player_eats) and
        !is_hazard(rival_target, depth)
    player_dead = heads_conflict or !player_safe
    rival_dead = heads_conflict or !rival_safe
    if player_dead or rival_dead {
        outcome = if player_dead and rival_dead { "draw" }
            else if player_dead { "rival_won" }
            else { "player_won" }
        notice = if outcome == "draw" { notice_draw }
            else if outcome == "rival_won" { notice_lost_crash }
            else { notice_won_crash }
        finish_round(model, outcome, model.player, model.rival, model.pellet, next_tick, notice)
    } else {
        player = {
            body: moved_body(model.player.body, player_target, player_eats),
            direction: player_direction,
            score: if player_eats { model.player.score + 1 } else { model.player.score },
        }
        rival = {
            body: moved_body(model.rival.body, rival_target, rival_eats),
            direction: rival_direction,
            score: if rival_eats { model.rival.score + 1 } else { model.rival.score },
        }
        board = BitBoard.union(board_of(player.body), board_of(rival.body))
        # A pellet swallowed by the shrink ring relocates instead of
        # becoming unreachable bait inside the lethal zone.
        pellet = if player_eats or rival_eats or is_hazard(model.pellet, depth) {
            place_pellet(model.seed, next_tick, board, 0, depth)
        } else {
            model.pellet
        }
        target = target_pellets(model.round)
        if player_eats and player.score >= target {
            finish_round(model, "player_won", player, rival, pellet, next_tick, notice_won_target)
        } else if rival_eats and rival.score >= target {
            finish_round(model, "rival_won", player, rival, pellet, next_tick, notice_lost_target)
        } else if pellet == grid_cells {
            finish_round(model, "draw", player, rival, pellet, next_tick, notice_draw)
        } else {
            shrank = hazard_depth(model.round, model.tick) < depth
            notice = if player_eats { notice_ate }
                else if rival_eats { notice_rival_ate }
                else if shrank { notice_shrink }
                else { notice_none }
            { ..model, tick: next_tick, player, rival, pellet, notice }
        }
    }
}

advance_with : Model, U64 -> Model
advance_with = |model, fallback_notice|
    if model.outcome != "playing" {
        model
    } else {
        player_target = next_cell(head(model.player), model.player.direction)
        rival_direction = choose_rival(model, player_target)
        resolved = resolve_moves(model, model.player.direction, rival_direction)
        if resolved.notice == notice_none and fallback_notice != notice_none {
            { ..resolved, notice: fallback_notice }
        } else {
            resolved
        }
    }

advance : Model -> Model
advance = |model| advance_with(model, notice_none)

indices : U64 -> List(U64)
indices = |n|
    if n == 0 { [] } else { List.map_with_index(List.repeat(0, n), |_, i| i) }

parse_step_n : Str -> U64
parse_step_n = |s| match U64.from_str(s) {
    Ok(n) if n >= 1 and n <= 200 => n
    _ => 0
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d }
                Err(_) => m_cap
            }
        } else {
            { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    command = canonical(Str.trim(raw))
    if command == "help" {
        { ..model, notice: notice_help }
    } else if Cohort.is_endless_cmd(raw) {
        { ..model, endless_mode: Bool.True }
    } else if command == "p" or command == "pause" or command == "resume" {
        if model.outcome != "playing" {
            model
        } else if command == "resume" or model.paused {
            { ..model, paused: Bool.False }
        } else {
            { ..model, paused: Bool.True }
        }
    } else if command == "reset" {
        # Mid-round, reset restarts this round only: seed, round (difficulty),
        # match wins and banked total all survive. After a round ends the
        # score is already banked, so reset there starts a fresh match.
        if model.outcome == "playing" {
            { ..init_round(model.seed, model.round, model.wins, model.rival_wins, model.total_score), endless_mode: model.endless_mode, difficulty: model.difficulty, refused_caps: model.refused_caps, notice: notice_reset_round }
        } else {
            { ..init(model.seed), difficulty: model.difficulty, refused_caps: model.refused_caps, notice: notice_rematch }
        }
    } else if command == "rematch" {
        { ..init(model.seed), difficulty: model.difficulty, refused_caps: model.refused_caps, notice: notice_rematch }
    } else if command == "next" or command == "x" {
        if model.outcome == "playing" {
            { ..model, notice: notice_next_blocked }
        } else if match_over(model) {
            # Match decided (or the round cap reached): next always starts a
            # fresh match on the next seed instead of dead-ending.
            fresh_seed = if model.seed < 18446744073709551615 { model.seed + 1 } else { 0 }
            { ..init(fresh_seed), difficulty: model.difficulty, refused_caps: model.refused_caps, notice: notice_new_match }
        } else {
            { ..init_round(model.seed, model.round + 1, model.wins, model.rival_wins, model.total_score), endless_mode: model.endless_mode, difficulty: model.difficulty, refused_caps: model.refused_caps, notice: notice_round_start }
        }
    } else if Str.contains(command, "time.tick") {
        # Host clock: advances a live round, never stomps a terminal banner or paused state.
        if model.outcome == "playing" and !model.paused { advance(model) } else { model }
    } else if model.paused {
        model
    } else if model.outcome != "playing" {
        if is_direction(command) or command == "tick" or command == "." or Str.starts_with(command, "step") {
            { ..model, notice: notice_round_over }
        } else {
            { ..model, notice: notice_unknown }
        }
    } else if command == "tick" or command == "." {
        advance(model)
    } else if Str.starts_with(command, "step ") {
        arg = RocText.text_of(List.drop_first(Str.to_utf8(command), 5))
        n = parse_step_n(Str.trim(arg))
        if n > 0 {
            List.fold(indices(n), model, |m, _| advance(m))
        } else {
            { ..model, notice: notice_bad_step }
        }
    } else if is_direction(command) {
        # Arcade controls: one press turns AND moves one cell. A 180-degree
        # press keeps the snake going straight, and says so.
        wanted = direction_of(command)
        direction = turn(model.player.direction, command)
        fallback = if opposite(model.player.direction, wanted) { notice_reverse } else { notice_none }
        advance_with({ ..model, player: { ..model.player, direction } }, fallback)
    } else {
        { ..model, notice: notice_unknown }
    }
}

persistence_hint : Model -> Str
persistence_hint = |model|
    if model.round >= 2 or model.wins >= 2 { "pinned_permanent" } else { "auto_saved" }

cells_text : List(U64) -> Str
cells_text = |cells| Str.join_with(List.map(cells, |cell| cell.to_str()), ",")

# --- FNV-1a checksum-verified snapshot (SA3|...|notice|outcome|<fnv16>) ---
# Legacy SA2 bodies (no notice field) still restore with notice = none;
# tampered, non-canonical, or out-of-bounds payloads fail closed to init(0).

sign_sa2 : Str -> Str
sign_sa2 = |body| {
    bs = Str.to_utf8(body)
    chk = SimSnapshot.hex_u64(SimSnapshot.fnv1a64(bs))
    "${RocText.text_of(bs)}|${chk}"
}

snapshot_body : Model, Str, Bool -> Str
snapshot_body = |model, magic, include_notice| {
    fields = [
        magic,
        model.seed.to_str(),
        model.tick.to_str(),
        model.round.to_str(),
        model.wins.to_str(),
        model.rival_wins.to_str(),
        model.total_score.to_str(),
        model.player.direction.to_str(),
        model.player.score.to_str(),
        cells_text(model.player.body),
        model.rival.direction.to_str(),
        model.rival.score.to_str(),
        cells_text(model.rival.body),
        model.pellet.to_str(),
    ]
    tail_fields = if include_notice {
        [model.notice.to_str(), model.outcome]
    } else {
        [model.outcome]
    }
    Str.join_with(List.concat(fields, tail_fields), "|")
}

base_snapshot : Model -> Str
base_snapshot = |model| sign_sa2(snapshot_body(model, "SA3", Bool.True))

snapshot : Model -> Str
snapshot = |model| {
    s0 = base_snapshot(model)
    s1 = if model.difficulty != "normal" { "${s0}|diff:${model.difficulty}" } else { s0 }
    s2 = if model.endless_mode { "${s1}|endless" } else { s1 }
    if model.paused { "${s2}|paused" } else { s2 }
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| sign_sa2(snapshot_body(model, "SA2", Bool.False))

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

number_b : List(U8) -> U64
number_b = |bs| if List.len(bs) > 20 { grid_cells } else { U64.from_str(RocText.text_of(bs)) ?? grid_cells }

parse_cells_b : List(U8) -> List(U64)
parse_cells_b = |bs|
    if List.is_empty(bs) { [] } else { List.map(split_byte(bs, 44), number_b) }

parse_snake_b : List(U8), List(U8), List(U8) -> Snake
parse_snake_b = |dir_b, score_b, body_b|
    {
        direction: number_b(dir_b),
        score: number_b(score_b),
        body: parse_cells_b(body_b),
    }

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    no_pause = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    was_endless = Str.ends_with(no_pause, "|endless")
    no_endless = if was_endless { Str.drop_suffix(no_pause, "|endless") } else { no_pause }
    diff_split = Str.split_on(no_endless, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    core = List.get(diff_split, 0) ?? no_endless
    bytes = Str.to_utf8(core)
    n = List.len(bytes)
    if !diff_ok or n > 512 or n < 24 {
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
                [magic_b, seed_b, tick_b, round_b, wins_b, rwins_b, total_b, pd_b, ps_b, pb_b, rd_b, rs_b, rb_b, pellet_b, out_b] if magic_b == [83, 65, 50] => {
                    out_str = RocText.text_of(out_b)
                    model = {
                        seed: number_b(seed_b),
                        tick: number_b(tick_b),
                        round: number_b(round_b),
                        wins: number_b(wins_b),
                        rival_wins: number_b(rwins_b),
                        total_score: number_b(total_b),
                        player: parse_snake_b(pd_b, ps_b, pb_b),
                        rival: parse_snake_b(rd_b, rs_b, rb_b),
                        pellet: number_b(pellet_b),
                        outcome: out_str,
                        notice: notice_none,
                        paused: was_paused and out_str == "playing",
                        endless_mode: was_endless,
                        difficulty: difficulty,
                        refused_caps: [],
                    }
                    if valid(model) and legacy_snapshot(model) == RocText.text_of(bytes) { model } else { init(0) }
                }
                [magic_b, seed_b, tick_b, round_b, wins_b, rwins_b, total_b, pd_b, ps_b, pb_b, rd_b, rs_b, rb_b, pellet_b, notice_b, out_b] if magic_b == [83, 65, 51] => {
                    out_str = RocText.text_of(out_b)
                    model = {
                        seed: number_b(seed_b),
                        tick: number_b(tick_b),
                        round: number_b(round_b),
                        wins: number_b(wins_b),
                        rival_wins: number_b(rwins_b),
                        total_score: number_b(total_b),
                        player: parse_snake_b(pd_b, ps_b, pb_b),
                        rival: parse_snake_b(rd_b, rs_b, rb_b),
                        pellet: number_b(pellet_b),
                        outcome: out_str,
                        notice: number_b(notice_b),
                        paused: was_paused and out_str == "playing",
                        endless_mode: was_endless,
                        difficulty: difficulty,
                        refused_caps: [],
                    }
                    if valid(model) and base_snapshot(model) == RocText.text_of(bytes) { model } else { init(0) }
                }
                _ => init(0)
            }
        }
    }
}

max_round : U64
max_round = 1000

max_tick : U64
max_tick = 1000000

## Sanity bound on banked score per round: legacy bodies can carry up to 61
## pellets, plus the largest win/match bonus (23) stays under this cap.
max_round_score : U64
max_round_score = 96

valid_snake : Snake -> Bool
valid_snake = |snake|
    List.len(snake.body) >= 3 and List.len(snake.body) <= grid_cells and
        snake.direction < 4 and snake.score == List.len(snake.body) - 3 and
        List.all(snake.body, |cell| cell < grid_cells) and
        BitBoard.count(board_of(snake.body)) == List.len(snake.body)

valid : Model -> Bool
valid = |model| {
    occupied = BitBoard.union(board_of(model.player.body), board_of(model.rival.body))
    no_overlap = BitBoard.count(BitBoard.intersect(board_of(model.player.body), board_of(model.rival.body))) == 0
    # A terminal round may legitimately have no pellet left to place.
    pellet_valid = (model.pellet < grid_cells and !cell_taken(occupied, model.pellet)) or
        (model.pellet == grid_cells and model.outcome != "playing")
    base_ok = valid_snake(model.player) and valid_snake(model.rival) and no_overlap and
        model.round >= 1 and model.round <= max_round and
        model.tick <= max_tick and
        model.notice <= notice_max and
        pellet_valid
    if !base_ok {
        Bool.False
    } else if model.outcome == "playing" {
        model.wins <= model.round and model.rival_wins <= model.round and
            model.wins + model.rival_wins < model.round and
            model.total_score <= (model.round - 1) * max_round_score
    } else if model.outcome == "player_won" {
        model.tick >= 1 and model.wins >= 1 and
            model.wins <= model.round and model.rival_wins <= model.round and
            model.wins + model.rival_wins <= model.round and
            model.total_score >= model.player.score + 5 and
            model.total_score <= model.round * max_round_score
    } else if model.outcome == "rival_won" {
        model.tick >= 1 and model.rival_wins >= 1 and
            model.wins <= model.round and model.rival_wins <= model.round and
            model.wins + model.rival_wins <= model.round and
            model.total_score >= model.player.score and
            model.total_score <= model.round * max_round_score
    } else if model.outcome == "draw" {
        model.tick >= 1 and
            model.wins <= model.round and model.rival_wins <= model.round and
            model.wins + model.rival_wins < model.round and
            model.total_score >= model.player.score and
            model.total_score <= model.round * max_round_score
    } else {
        Bool.False
    }
}

grid_char : Model, U64 -> Str
grid_char = |m, cell| {
    depth = hazard_depth(m.round, m.tick)
    start = shrink_start(m.round)
    warning = depth == 0 and m.tick < start and start - m.tick <= 8
    if cell == head(m.player) { "@" }
    else if cell == head(m.rival) { "R" }
    else if List.contains(m.player.body, cell) { "o" }
    else if List.contains(m.rival.body, cell) { "r" }
    else if cell == m.pellet { "*" }
    else if is_hazard(cell, depth) { "#" }
    else if warning and is_hazard(cell, 1) { "+" }
    else { "." }
}

pellet_hint : Model -> Str
pellet_hint = |model|
    if model.pellet >= grid_cells {
        "none left"
    } else {
        hx = head(model.player) % 8
        hy = head(model.player) / 8
        px = model.pellet % 8
        py = model.pellet / 8
        ns = if py < hy {
            d = hy - py
            "${d.to_str()}N"
        } else if py > hy {
            d = py - hy
            "${d.to_str()}S"
        } else {
            ""
        }
        ew = if px < hx {
            d = hx - px
            "${d.to_str()}W"
        } else if px > hx {
            d = px - hx
            "${d.to_str()}E"
        } else {
            ""
        }
        steps = distance(head(model.player), model.pellet)
        if ns == "" and ew == "" { "under you" }
        else if ns == "" { "${ew} (${steps.to_str()} steps)" }
        else if ew == "" { "${ns} (${steps.to_str()} steps)" }
        else { "${ns} ${ew} (${steps.to_str()} steps)" }
    }

danger_line : Model -> Str
danger_line = |model|
    if model.outcome != "playing" {
        if match_over(model) {
            "Match decided — [Next] starts a fresh match, [Reset] replays this seed."
        } else {
            "[Next] starts the next round; [Reset] replays the match on this seed."
        }
    } else {
        ahead = next_cell(head(model.player), model.player.direction)
        depth = hazard_depth(model.round, next_tick_of(model))
        lethal_ahead = ahead >= grid_cells or is_hazard(ahead, depth) or
            !safe_cell(model.player, model.rival, ahead, ahead == model.pellet, Bool.False)
        start = shrink_start(model.round)
        if lethal_ahead {
            "!! DANGER: straight ahead is lethal — turn now !!"
        } else if depth > 0 {
            "The # ring is lethal and still closing in — stay central."
        } else if model.tick < start and start - model.tick <= 8 {
            left = start - model.tick
            "Arena shrinks in ${left.to_str()} ticks — the + ring turns lethal (#)."
        } else {
            "Arena shrinks at tick ${start.to_str()}; the outer ring then kills."
        }
    }

notice_text : Model -> Str
notice_text = |model| {
    target = target_pellets(model.round)
    bonus = base_bonus(model.round) + (if model.wins == match_wins_needed { 10 } else { 0 })
    next_round = model.round + 1
    if model.notice == notice_unknown {
        "Unknown command — use the buttons below, or type help."
    } else if model.notice == notice_help {
        "HELP: first to ${target.to_str()} pellets (or a rival crash) wins the round; first to 3 rounds wins the match. Walls, bodies, head-on hits and the # shrink ring kill. [Reset] restarts the round mid-play; rematch restarts the match."
    } else if model.notice == notice_reverse {
        "No 180-degree turns — kept going straight."
    } else if model.notice == notice_next_blocked {
        "Round still live — first to ${target.to_str()} pellets wins it."
    } else if model.notice == notice_round_over {
        "Round over — press [Next] to continue or [Reset] for a fresh match."
    } else if model.notice == notice_bad_step {
        "Step needs a count from 1 to 200, e.g. step 3."
    } else if model.notice == notice_ate {
        "*** PELLET! You ${model.player.score.to_str()}/${target.to_str()} — keep racing. ***"
    } else if model.notice == notice_rival_ate {
        "Rival ate a pellet — Rival ${model.rival.score.to_str()}/${target.to_str()}. Beat it to the next *!"
    } else if model.notice == notice_won_crash or model.notice == notice_won_target {
        if model.wins >= match_wins_needed {
            "=== MATCH WON ${model.wins.to_str()}-${model.rival_wins.to_str()}! Bonus +${bonus.to_str()} banked, TOTAL ${model.total_score.to_str()}. [Next] starts a fresh match. ==="
        } else if model.notice == notice_won_target {
            "=== TARGET REACHED — ROUND WON! Bonus +${bonus.to_str()} banked. [Next] for round ${next_round.to_str()}. ==="
        } else {
            "=== ROUND WON — rival crashed! Bonus +${bonus.to_str()} banked. [Next] for round ${next_round.to_str()}. ==="
        }
    } else if model.notice == notice_lost_crash or model.notice == notice_lost_target {
        if model.rival_wins >= match_wins_needed {
            "=== MATCH LOST ${model.wins.to_str()}-${model.rival_wins.to_str()}. TOTAL ${model.total_score.to_str()}. [Next] starts a fresh match — run it back. ==="
        } else if model.notice == notice_lost_target {
            "=== Rival hit the pellet target — round lost. [Next] for round ${next_round.to_str()}. ==="
        } else {
            "=== You crashed — round lost. [Next] for round ${next_round.to_str()}. ==="
        }
    } else if model.notice == notice_draw {
        "=== DRAW — nobody banks a round win. [Next] for round ${next_round.to_str()}. ==="
    } else if model.notice == notice_reset_round {
        "Round restarted — match score ${model.wins.to_str()}-${model.rival_wins.to_str()} and TOTAL ${model.total_score.to_str()} kept."
    } else if model.notice == notice_rematch {
        "Fresh match on this seed — first to 3 round wins."
    } else if model.notice == notice_new_match {
        "New match, new seed — first to ${target.to_str()} pellets wins round 1."
    } else if model.notice == notice_round_start {
        "Round ${model.round.to_str()} — first to ${target.to_str()} pellets. The ring closes sooner; do not stall."
    } else if model.notice == notice_shrink {
        "!! The arena shrank — the # ring is lethal now !!"
    } else if model.outcome == "player_won" {
        "=== ROUND WON. [Next] to continue. ==="
    } else if model.outcome == "rival_won" {
        "=== Round lost. [Next] to continue. ==="
    } else if model.outcome == "draw" {
        "=== DRAW. [Next] to continue. ==="
    } else {
        "Eat * before the rival does — or bait it into a crash."
    }
}

view : Model -> Str
view = |model| {
    target = target_pellets(model.round)
    pause_tag = if model.paused { "  [PAUSED]" } else { "" }
    endless_tag = if model.endless_mode { " [ENDLESS]" } else { "" }
    hdr = "SNAKE ARENA${endless_tag}  R${model.round.to_str()}  tick ${model.tick.to_str()}  Match ${model.wins.to_str()}-${model.rival_wins.to_str()} (first to 3)  TOTAL ${model.total_score.to_str()}${pause_tag}"
    goal = "GOAL: first to ${target.to_str()} pellets wins the round (a crash loses it); first to 3 rounds wins the match."
    rows = List.map(indices(8), |y| {
        line = Str.join_with(List.map(indices(8), |x| grid_char(model, y * 8 + x)), " ")
        "|${line}|"
    })
    race = "Pellets You ${model.player.score.to_str()}/${target.to_str()}  Rival ${model.rival.score.to_str()}/${target.to_str()}   Pellet ${pellet_hint(model)}   @ you  R rival  * pellet"
    buttons = if model.paused { "[Resume] [Help] [Reset]" } else { "[Up] [Left] [Down] [Right] [Tick] [Next] [Help] [Reset]" }
    controls = if model.paused { "PAUSED — press [p] or resume to continue." } else { "Buttons, WASD, arrows, or north/east/south/west turn+move one cell; tick/. step <n> advance; p/pause; next/x; reset; rematch; help — same commands in the text box / terminal." }
    lines = List.concat([hdr, goal], rows)
    Str.join_with(List.concat(lines, [race, danger_line(model), notice_text(model), buttons, controls]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

state_hash : Model -> Str
state_hash = |m| SimSnapshot.hex_u64(SimSnapshot.fnv1a64(Str.to_utf8(snapshot(m))))

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "sa-${m.seed.to_str()}-r${m.round.to_str()}"
    cohort = "round-${m.round.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "snake-arena",
        build_sha256: "snake-arena-v2",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{}"
    }
    if m.outcome != "playing" {
        match RunGraph.plan_leaderboard_entry({
            app_id: "snake-arena",
            run_id,
            player_id: "p1",
            cohort,
            score: m.total_score,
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
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.round)

id_raw_records : Model -> Str
id_raw_records = |model| {
    hint = persistence_hint(model)
    hash = state_hash(model)
    cohort = "round-${model.round.to_str()}"
    target = target_pellets(model.round)
    app_outcome = if model.outcome == "playing" { "in_progress" }
        else if model.outcome == "player_won" { "won" }
        else if model.outcome == "rival_won" { "lost" }
        else { "draw" }
    summary = "Snake Arena R${model.round.to_str()} ${model.outcome}, match ${model.wins.to_str()}-${model.rival_wins.to_str()}, pellets ${model.player.score.to_str()}/${target.to_str()}, total ${model.total_score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"snake-arena\"",
        "\"result_kind\":\"score\"",
        "\"metric\":\"score\"",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"provenance\":\"verified\"",
        "\"leaderboard_eligible\":true",
        "\"players\":[\"p1\"]",
        "\"score\":${model.total_score.to_str()}",
        "\"outcome\":${Line.json_quote(app_outcome)}",
        "\"summary\":${Line.json_quote(summary)}}",
    ], ",")
    gp = graph_proposal(model)
    Str.join_with([
        "{\"run_schema\":\"id.run/v1\"",
        "\"app_id\":\"snake-arena\"",
        "\"seed\":${model.seed.to_str()}",
        "\"ticks\":${model.tick.to_str()}",
        "\"round\":${model.round.to_str()}",
        "\"wins\":${model.wins.to_str()}",
        "\"rival_wins\":${model.rival_wins.to_str()}",
        "\"match_wins_needed\":${match_wins_needed.to_str()}",
        "\"target_pellets\":${target.to_str()}",
        "\"total_score\":${model.total_score.to_str()}",
        "\"player_score\":${model.player.score.to_str()}",
        "\"rival_score\":${model.rival.score.to_str()}",
        "\"notice\":${model.notice.to_str()}",
        "\"outcome\":${Line.json_quote(model.outcome)}",
        "\"persistence_hint\":${Line.json_quote(hint)}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

## Host clock subscription; the interval tightens as rounds escalate.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.paused or model.outcome != "playing" {
        "{}"
    } else {
        # The host accepts only an integer suffix, never a decimal like 400.0.
        base_interval : U64
        base_interval = if model.round <= 1 { 400 }
            else if model.round == 2 { 360 }
            else if model.round == 3 { 320 }
            else if model.endless_mode and model.round >= 5 { 220 }
            else { 280 }
        interval : U64
        interval = if model.difficulty == "easy" { base_interval + 60 }
            else if model.difficulty == "hard" { base_interval - 40 }
            else if model.difficulty == "insane" { base_interval - 80 }
            else { base_interval }
        "{\"v\":1,\"subscribe\":[\"time.tick:${interval.to_str()}\"],\"requests\":[]}"
    }

## Oracle: seeded traces have byte-identical snapshots; restoring the exact
## midpoint and continuing produces the uninterrupted simultaneous result.
prefix = ["tick", "east", "tick", "north", "tick"]
suffix = ["tick", "west", "tick", "tick", "south", "tick"]
middle = List.fold(prefix, init(17), |model, command| update(model, 1, command))
continuous = List.fold(suffix, middle, |model, command| update(model, 1, command))
resumed = List.fold(suffix, restore(snapshot(middle)), |model, command| update(model, 1, command))
expect snapshot(List.fold(List.concat(prefix, suffix), init(17), |model, command| update(model, 1, command))) == snapshot(continuous)
expect restore(snapshot(middle)) == middle and snapshot(resumed) == snapshot(continuous)

## Tail-vacation oracle: moving into the other snake's tail is legal when it
## does not eat, and illegal when growth keeps that tail on the board.
tail_player = { body: [10, 11, 19, 18], direction: 2, score: 0 }
tail_rival = { body: [54, 53, 52], direction: 3, score: 0 }
expect safe_cell(tail_player, tail_rival, 18, Bool.False, Bool.False)
expect !safe_cell(tail_player, tail_rival, 18, Bool.True, Bool.False)

## A same-cell head-on collision kills both snakes in the same tick.
collision = {
    ..init(3),
    player: { body: [26, 25, 24], direction: 1, score: 0 },
    rival: { body: [28, 29, 30], direction: 3, score: 0 },
    pellet: 0,
}
expect resolve_moves(collision, 1, 3).outcome == "draw"

## Match the complete clock request at each speed, including the round cap.
expect wants(init(0)) == "{\"v\":1,\"subscribe\":[\"time.tick:400\"],\"requests\":[]}"
expect wants({ ..init(0), round: 2 }) == "{\"v\":1,\"subscribe\":[\"time.tick:360\"],\"requests\":[]}"
expect wants({ ..init(0), round: 3 }) == "{\"v\":1,\"subscribe\":[\"time.tick:320\"],\"requests\":[]}"
expect wants({ ..init(0), round: 4 }) == "{\"v\":1,\"subscribe\":[\"time.tick:280\"],\"requests\":[]}"
expect wants({ ..init(0), round: max_round }) == "{\"v\":1,\"subscribe\":[\"time.tick:280\"],\"requests\":[]}"

## 2-ply AI avoids stepping into a dead-end corner even if it is the pellet
trapped = {
    ..init(1),
    player: { body: [8, 16, 24], direction: 1, score: 0 },
    rival: { body: [1, 2, 3], direction: 3, score: 0 },
    pellet: 0,
}
expect choose_rival(trapped, 9) == 2 or choose_rival(trapped, 17) == 2
expect choose_rival(trapped, 17) == 2

## Winning a round increments wins & total_score; advancing to Round 2 upgrades persistence_hint
expect {
    m0 = {
        ..init(5),
        player: { body: [27, 26, 25], direction: 1, score: 2 },
        rival: { body: [7, 6, 5], direction: 1, score: 0 },
        pellet: 40,
    }
    won = resolve_moves(m0, 1, 1)
    r2 = update(won, 1, "next")
    persistence_hint(m0) == "auto_saved"
    and won.outcome == "player_won"
    and won.wins == 1
    and won.total_score == 7
    and r2.round == 2
    and r2.wins == 1
    and r2.total_score == 7
    and persistence_hint(r2) == "pinned_permanent"
    and Str.contains(records(won), "id.leaderboard/v1")
}

## Tampered / corrupt / legacy snapshots fail closed to init(0)
expect {
    snap = snapshot(middle)
    restore("not a snapshot") == init(0)
    and restore("SA1|17|0|1|0|27,26,25|3|0|36,37,38|17|playing") == init(0)
    and restore("${snap}q") == init(0)
    and restore(sign_sa2("SA2|17|0|0|0|0|0|1|0|27,26,25|3|0|36,37,38|17|playing")) == init(0)
    and restore("SA2|17|0|1|0|0|0|1|0|27,26,25|3|0|36,37,38|17|playing|0000000000000000") == init(0)
}

## records() emits id.run/v1, persistence_hint, app_result, RunGraph proposal
expect {
    r = records(init(7))
    Str.contains(r, "\"run_schema\":\"id.run/v1\"")
    and Str.contains(r, "\"app_id\":\"snake-arena\"")
    and Str.contains(r, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(r, "\"result_kind\":\"score\"")
    and Str.contains(r, "\"target_pellets\":2")
    and Str.contains(r, "id.run/v1:snake-arena")
}

## view() renders 8x8 arena grid with snakes & pellet, the goal, and the
## declared button row every control surface shares.
expect {
    v = view(init(7))
    Str.contains(v, "SNAKE ARENA  R1") and Str.contains(v, "@") and Str.contains(v, "R") and Str.contains(v, "*")
    and Str.contains(v, "GOAL: first to 2 pellets")
    and Str.contains(v, "[Up] [Left] [Down] [Right] [Tick] [Next] [Help] [Reset]")
}

## Iter 3 regressions: forged valid-FNV-1a SA2 payloads & U64::MAX fail closed.
## (Round-cap behavior changed intentionally: next at round 1000 now starts a
## fresh match instead of dead-ending — covered by its own expect below.)
expect {
    won_tick0 = sign_sa2("SA2|17|0|1|0|0|0|1|0|27,26,25|3|0|36,37,38|17|player_won")
    wins_999 = sign_sa2("SA2|17|0|1|999|999|18446744073709551615|1|64|27,26,25|3|64|36,37,38|17|playing")
    wins_max = sign_sa2("SA2|5|0|1|18446744073709551615|0|18446744073709551615|1|2|15,14,13|0|0|7,6,5|40|playing")
    bad_body_score = sign_sa2("SA2|17|5|1|0|0|0|1|2|27,26,25|3|0|36,37,38|17|playing")
    won_no_win = sign_sa2("SA2|17|5|1|0|0|5|1|0|27,26,25|3|0|36,37,38|17|player_won")
    draw_tick0 = sign_sa2("SA2|17|0|1|0|0|0|1|0|27,26,25|3|0|36,37,38|17|draw")
    restore(won_tick0) == init(0)
    and restore(wins_999) == init(0)
    and restore(wins_max) == init(0)
    and restore(bad_body_score) == init(0)
    and restore(won_no_win) == init(0)
    and restore(draw_tick0) == init(0)
}
expect {
    r1000 = restore(sign_sa2("SA2|1|10|1000|0|1000|112|1|0|27,26,25|3|0|36,37,38|41|rival_won"))
    after = update(r1000, 1, "next")
    r1000.round == max_round and after.round == 1 and after.seed == 2
    and after.outcome == "playing" and restore(snapshot(after)) == after
}

## Iter 4 regression (F-2): snake.score near U64::MAX fails closed without overflow crash
expect {
    ps_u64max = sign_sa2("SA2|17|0|1|0|0|0|1|18446744073709551615|27,26,25|3|0|36,37,38|17|playing")
    ps_u64max_minus2 = sign_sa2("SA2|17|0|1|0|0|0|1|18446744073709551613|27,26,25|3|0|36,37,38|17|playing")
    rs_u64max = sign_sa2("SA2|17|0|1|0|0|0|1|0|27,26,25|3|18446744073709551615|36,37,38|17|playing")
    restore(ps_u64max) == init(0)
    and restore(ps_u64max_minus2) == init(0)
    and restore(rs_u64max) == init(0)
}

## Lane QU: one direction press turns AND moves (no separate tick needed);
## arrow words work; a full scripted run reaches a round outcome.
expect update(init(7), 1, "east").tick == 1
expect update(init(7), 1, "right").tick == 1 and update(init(7), 1, "up").tick == 1
expect {
    played = List.fold(List.repeat("east", 12), init(7), |m, cmd| update(m, 1, cmd))
    played.tick >= 1 and played.outcome != "playing"
}

## Host tick advances the arena; driving east into the wall ends the round.
expect {
    ticked = update(init(7), 1, "{\"cap\":\"time.tick\",\"interval\":400,\"now\":1}")
    walled = List.fold(List.repeat("east", 5), init(7), |m, c| update(m, 1, c))
    ticked.tick == 1 and walled.outcome == "rival_won"
    and update(init(7), 1, "\u(1b)[A").player.direction == 0
}

## WIN to completion: seed 25 lines pellets up east, so racing straight
## hits the escalating target (2, then 3, then 4) and takes the match 3-0.
## Bonuses 5 + 7 + (9+10 match) on pellets 2+3+4 bank TOTAL 40; [Next]
## then starts a fresh match on the next seed instead of dead-ending.
expect {
    r1 = List.fold(["east", "east"], init(25), |m, c| update(m, 1, c))
    r2 = List.fold(["east", "east", "east"], update(r1, 1, "next"), |m, c| update(m, 1, c))
    r3 = List.fold(["east", "east", "east", "east"], update(r2, 1, "next"), |m, c| update(m, 1, c))
    fresh = update(r3, 1, "Next")
    r1.outcome == "player_won" and r1.player.score == 2 and r1.total_score == 7
    and r2.outcome == "player_won" and r2.player.score == 3 and r2.total_score == 17
    and r3.outcome == "player_won" and r3.wins == 3 and r3.rival_wins == 0
    and r3.total_score == 40 and r3.notice == notice_won_target
    and Str.contains(view(r3), "MATCH WON")
    and fresh.round == 1 and fresh.seed == 26 and fresh.wins == 0
    and fresh.total_score == 0 and fresh.outcome == "playing"
    and restore(snapshot(r3)) == r3
}

## LOSE to completion: driving east into the wall drops three straight
## rounds and the match 0-3; [Next] still offers a fresh match.
expect {
    r1 = List.fold(List.repeat("east", 5), init(7), |m, c| update(m, 1, c))
    r2 = List.fold(List.repeat("east", 5), update(r1, 1, "next"), |m, c| update(m, 1, c))
    r3 = List.fold(List.repeat("east", 5), update(r2, 1, "next"), |m, c| update(m, 1, c))
    fresh = update(r3, 1, "[Next]")
    r1.outcome == "rival_won" and r2.outcome == "rival_won"
    and r3.outcome == "rival_won" and r3.rival_wins == 3 and r3.wins == 0
    and Str.contains(view(r3), "MATCH LOST")
    and fresh.round == 1 and fresh.seed == 8 and fresh.outcome == "playing"
    and restore(snapshot(r3)) == r3
}

## Declared buttons, legacy glyphs, and terminal words are the same live
## commands; nothing advertised is dead, and bad input answers back
## without advancing the arena.
expect {
    start = init(7)
    up_btn = update(start, 1, "[Up]")
    glyph = update(start, 1, "^")
    bogus = update(start, 1, "flibberty")
    helped = update(start, 1, "[Help]")
    early_next = update(start, 1, "Next")
    bad_step = update(start, 1, "step lots")
    reverse = update(start, 1, "[Left]")
    up_btn.tick == 1 and up_btn.player.direction == 0
    and glyph.tick == 1 and glyph.player.direction == 0
    and bogus.tick == 0 and bogus.notice == notice_unknown
    and Str.contains(view(bogus), "Unknown command")
    and helped.tick == 0 and Str.contains(view(helped), "HELP: first to 2 pellets")
    and early_next.tick == 0 and early_next.notice == notice_next_blocked
    and bad_step.tick == 0 and bad_step.notice == notice_bad_step
    and reverse.tick == 1 and reverse.player.direction == 1
    and reverse.notice == notice_reverse
}

## Reset mid-round keeps the match setup (round/difficulty, wins, banked
## total) and only replays the round; rematch is the full restart.
expect {
    lost = List.fold(List.repeat("east", 5), init(7), |m, c| update(m, 1, c))
    round2 = update(lost, 1, "next")
    moved = update(round2, 1, "east")
    reset = update(moved, 1, "[Reset]")
    rematch = update(moved, 1, "rematch")
    reset.round == 2 and reset.tick == 0 and reset.rival_wins == 1
    and reset.total_score == round2.total_score and reset.outcome == "playing"
    and rematch.round == 1 and rematch.rival_wins == 0 and rematch.seed == 7
}

## The shrink ring is real danger: at tick 48 the outer ring turns lethal,
## and driving into it loses the round exactly like a wall.
expect {
    edge = {
        ..init(7),
        tick: 47,
        player: { body: [30, 29, 28], direction: 1, score: 0 },
        pellet: 40,
    }
    shrunk = update(edge, 1, "east")
    hazard_depth(1, 47) == 0 and hazard_depth(1, 48) == 1 and hazard_depth(1, 66) == 2
    and is_hazard(31, 1) and !is_hazard(30, 1)
    and shrunk.outcome == "rival_won" and shrunk.notice == notice_lost_crash
}

## Legacy SA2 snapshots restore into the new model; new SA3 snapshots
## round-trip the notice, and a forged notice code fails closed.
expect {
    legacy = restore(sign_sa2("SA2|7|0|1|0|0|0|1|0|27,26,25|3|0|36,37,38|7|playing"))
    noticed = update(init(7), 1, "bogus")
    forged = restore(sign_sa2("SA3|7|0|1|0|0|0|1|0|27,26,25|3|0|36,37,38|7|99|playing"))
    legacy == init(7)
    and restore(snapshot(noticed)) == noticed
    and Str.starts_with(snapshot(noticed), "SA3|")
    and forged == init(0)
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    m0 = init(17)
    paused = update(m0, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":400,\"now\":400}")
    resumed_m = update(paused, 1, "resume")
    after_resume_tick = update(resumed_m, 0, "{\"cap\":\"time.tick\",\"interval\":400,\"now\":800}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.tick == paused.tick
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and !resumed_m.paused
    and Str.contains(wants(resumed_m), "time.tick")
    and after_resume_tick.tick == resumed_m.tick + 1
}

# Genuine in-loop endless escalation: winning 3+ rounds in endless mode keeps going into round 4+ preserving total_score & wins with faster tick interval.
expect {
    em = update(init(7), 1, "endless")
    r3_won = { ..em, round: 3, wins: 3, rival_wins: 0, total_score: 42, outcome: "won" }
    r4 = update(r3_won, 1, "next")
    restored_r4 = restore(snapshot(r4))
    !match_over(r3_won)
    and r4.endless_mode
    and r4.round == 4
    and r4.wins == 3
    and r4.total_score == 42
    and Str.contains(wants(r4), "time.tick:280")
    and restored_r4.endless_mode
    and restored_r4.round == 4
    and restored_r4.total_score == 42
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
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

# Regression (P4-I2): difficulty and refused_caps survive reset/next, difficulty round-trips via snapshot/restore and scales tick cadence.
expect {
    m0 = update(update(init(0), 1, "difficulty hard"), 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_reset = update(m0, 1, "reset")
    r_hard = restore(snapshot(update(init(0), 1, "difficulty hard")))
    m_reset.difficulty == "hard"
        and OptionalCap.is_refused(m_reset.refused_caps, "time.tick")
        and r_hard.difficulty == "hard"
        and !Str.contains(snapshot(init(0)), "|diff:")
        and Str.contains(wants(update(init(0), 1, "difficulty hard")), "time.tick:360")
}
