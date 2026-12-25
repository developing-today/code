import lib.Line
import lib.RocCap
import sim.BitBoard
import sim.SimSnapshot
import graph.RunGraph

## Pure simultaneous-move 8x8 AI duel snake arena (Refs #26001).
## Preserves tail-vacation collision semantics, adds 2-ply escape-exit AI
## lookahead, multi-round match progression, id.run/v1 + RunGraph records,
## a beat clock that quickens with pellets/rounds, first-to-three
## match end, and FNV-1a checksum-verified SA2 snapshots.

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

bytes_to_str : List(U8) -> Str
bytes_to_str = |bs| match Str.from_utf8(bs) {
    Ok(s) => s
    Err(_) => ""
}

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
        pellet: place_pellet(seed, r - 1, board, 0),
        outcome: "playing",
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

place_pellet : U64, U64, BitBoard.BitBoard, U64 -> U64
place_pellet = |seed, tick, occupied, offset|
    if offset >= grid_cells {
        grid_cells
    } else {
        cell = ((seed % grid_cells) + (tick % grid_cells) + offset) % grid_cells
        if cell_taken(occupied, cell) { place_pellet(seed, tick, occupied, offset + 1) } else { cell }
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

turn : U64, Str -> U64
turn = |direction, command|
    if (command == "north" or command == "w" or command == "up") and !opposite(direction, 0) { 0 }
    else if (command == "east" or command == "d" or command == "right") and !opposite(direction, 1) { 1 }
    else if (command == "south" or command == "s" or command == "down") and !opposite(direction, 2) { 2 }
    else if (command == "west" or command == "a" or command == "left") and !opposite(direction, 3) { 3 }
    else { direction }

is_direction : Str -> Bool
is_direction = |command|
    List.contains(["north", "east", "south", "west", "w", "a", "s", "d", "up", "down", "left", "right"], command)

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

## Count immediate safe escape exits from a simulated rival position (2-ply lookahead).
escape_exits : Snake, Snake, U64 -> U64
escape_exits = |sim_rival, other, direction| {
    dirs = [direction, (direction + 3) % 4, (direction + 1) % 4]
    List.fold(dirs, 0, |count, d| {
        n = next_cell(head(sim_rival), d)
        if n != head(other) and safe_cell(sim_rival, other, n, Bool.False, Bool.False) { count + 1 } else { count }
    })
}

choose_rival : Model, U64 -> U64
choose_rival = |model, player_target| {
    rival = model.rival
    choices = [rival.direction, (rival.direction + 3) % 4, (rival.direction + 1) % 4]
    initial = { direction: rival.direction, exits: 0, distance: 65, found: Bool.False }
    chosen = List.fold(choices, initial, |cur_best, direction| {
        cell = next_cell(head(rival), direction)
        eats = cell == model.pellet
        player_eats = player_target == model.pellet
        head_conflict = cell == player_target or
            (cell == head(model.player) and player_target == head(rival))
        safe = safe_cell(rival, model.player, cell, eats, player_eats) and !head_conflict
        if !safe {
            cur_best
        } else {
            sim_r = { ..rival, body: moved_body(rival.body, cell, eats), direction }
            exits = escape_exits(sim_r, model.player, direction)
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

resolve_moves : Model, U64, U64 -> Model
resolve_moves = |model, player_direction, rival_direction| {
    player_target = next_cell(head(model.player), player_direction)
    rival_target = next_cell(head(model.rival), rival_direction)
    player_eats = player_target == model.pellet
    rival_eats = rival_target == model.pellet
    heads_conflict = player_target == rival_target or
        (player_target == head(model.rival) and rival_target == head(model.player))
    player_safe = safe_cell(model.player, model.rival, player_target, player_eats, rival_eats)
    rival_safe = safe_cell(model.rival, model.player, rival_target, rival_eats, player_eats)
    player_dead = heads_conflict or !player_safe
    rival_dead = heads_conflict or !rival_safe
    if player_dead or rival_dead {
        outcome = if player_dead and rival_dead { "draw" }
            else if player_dead { "rival_won" }
            else { "player_won" }
        n_wins = if outcome == "player_won" { model.wins + 1 } else { model.wins }
        n_rwins = if outcome == "rival_won" { model.rival_wins + 1 } else { model.rival_wins }
        bonus : U64
        bonus = if outcome == "player_won" { 5 } else { 0 }
        next_tick = if model.tick < max_tick { model.tick + 1 } else { max_tick }
        {
            ..model,
            tick: next_tick,
            wins: n_wins,
            rival_wins: n_rwins,
            total_score: model.total_score + model.player.score + bonus,
            outcome,
        }
    } else {
        next_tick = if model.tick < max_tick { model.tick + 1 } else { max_tick }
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
        pellet = if player_eats or rival_eats { place_pellet(model.seed, next_tick, board, 0) } else { model.pellet }
        outcome = if pellet == grid_cells { "draw" } else { "playing" }
        next_total = if outcome == "draw" { model.total_score + player.score } else { model.total_score }
        { ..model, tick: next_tick, player, rival, pellet, total_score: next_total, outcome }
    }
}

advance : Model -> Model
advance = |model|
    if model.outcome != "playing" { model }
    else {
        player_target = next_cell(head(model.player), model.player.direction)
        rival_direction = choose_rival(model, player_target)
        resolve_moves(model, model.player.direction, rival_direction)
    }

indices : U64 -> List(U64)
indices = |n|
    if n == 0 { [] } else { List.map_with_index(List.repeat(0, n), |_, i| i) }

parse_step_n : Str -> U64
parse_step_n = |s| match U64.from_str(s) {
    Ok(n) if n >= 1 and n <= 200 => n
    _ => 0
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    command = Str.trim(raw)
    if command == "reset" { init(model.seed) }
    else if model.outcome != "playing" and (command == "next" or command == "x") {
        if model.wins >= 3 or model.rival_wins >= 3 {
            model
        } else if model.round < max_round {
            init_round(model.seed, model.round + 1, model.wins, model.rival_wins, model.total_score)
        } else {
            model
        }
    }
    else if model.outcome != "playing" { model }
    else if command == "tick" or command == "." or RocCap.is_beat(command) { advance(model) }
    else if Str.starts_with(command, "step ") {
        arg = bytes_to_str(List.drop_first(Str.to_utf8(command), 5))
        n = parse_step_n(Str.trim(arg))
        if n > 0 { List.fold(indices(n), model, |m, _| advance(m)) } else { model }
    }
    else if is_direction(command) {
        # Arcade controls: one press turns AND moves one cell. The old
        # turn-then-tick two-step made every move cost two inputs.
        direction = turn(model.player.direction, command)
        advance({ ..model, player: { ..model.player, direction } })
    } else {
        model
    }
}

persistence_hint : Model -> Str
persistence_hint = |model|
    if model.round >= 2 or model.wins >= 2 { "pinned_permanent" } else { "auto_saved" }

cells_text : List(U64) -> Str
cells_text = |cells| Str.join_with(List.map(cells, |cell| cell.to_str()), ",")

# --- FNV-1a checksum-verified snapshot (SA2|...|<fnv16>) ---

sign_sa2 : Str -> Str
sign_sa2 = |body| {
    bs = Str.to_utf8(body)
    chk = SimSnapshot.hex_u64(SimSnapshot.fnv1a64(bs))
    "${bytes_to_str(bs)}|${chk}"
}

snapshot : Model -> Str
snapshot = |model| {
    body = Str.join_with([
        "SA2",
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
        model.outcome,
    ], "|")
    sign_sa2(body)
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

number_b : List(U8) -> U64
number_b = |bs| if List.len(bs) > 20 { grid_cells } else { U64.from_str(bytes_to_str(bs)) ?? grid_cells }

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
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n > 512 or n < 24 {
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
                [magic_b, seed_b, tick_b, round_b, wins_b, rwins_b, total_b, pd_b, ps_b, pb_b, rd_b, rs_b, rb_b, pellet_b, out_b] if magic_b == [83, 65, 50] => {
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
                        outcome: bytes_to_str(out_b),
                    }
                    if valid(model) and snapshot(model) == bytes_to_str(bytes) { model } else { init(0) }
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

max_round_score : U64
max_round_score = 63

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
    pellet_valid = (model.pellet < grid_cells and !cell_taken(occupied, model.pellet)) or
        (model.pellet == grid_cells and model.outcome == "draw")
    base_ok = valid_snake(model.player) and valid_snake(model.rival) and no_overlap and
        model.round >= 1 and model.round <= max_round and
        model.tick <= max_tick and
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
grid_char = |m, cell|
    if cell == head(m.player) { "@" }
    else if cell == head(m.rival) { "R" }
    else if List.contains(m.player.body, cell) { "o" }
    else if List.contains(m.rival.body, cell) { "r" }
    else if cell == m.pellet { "*" }
    else { "." }

view : Model -> Str
view = |model| {
    hdr = "SNAKE ARENA  R${model.round.to_str()}  tick ${model.tick.to_str()}  W/L ${model.wins.to_str()}/${model.rival_wins.to_str()}  TOTAL ${model.total_score.to_str()}"
    rows = List.map(indices(8), |y| {
        line = Str.join_with(List.map(indices(8), |x| grid_char(model, y * 8 + x)), " ")
        "|${line}|"
    })
    status = "Player ${head(model.player).to_str()} (${model.player.score.to_str()})  Rival ${head(model.rival).to_str()} (${model.rival.score.to_str()})  Pellet ${model.pellet.to_str()}  ${model.outcome}"
    hint = if model.wins >= 3 { "CHAMPION! You take the match — reset to play again." }
        else if model.rival_wins >= 3 { "Rival takes the match — reset to retry." }
        else if model.outcome == "playing" { "WASD steers and moves; eat * , first to 3 rounds." }
        else { "Round ended — send next/x for next round, or reset." }
    Str.join_with(List.concat([hdr], List.concat(rows, [status, hint])), "\n")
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
records = |model| {
    hint = persistence_hint(model)
    hash = state_hash(model)
    cohort = "round-${model.round.to_str()}"
    app_outcome = if model.outcome == "playing" { "in_progress" }
        else if model.outcome == "player_won" { "won" }
        else if model.outcome == "rival_won" { "lost" }
        else { "draw" }
    summary = "Snake Arena R${model.round.to_str()} ${model.outcome}, W/L ${model.wins.to_str()}/${model.rival_wins.to_str()}, total ${model.total_score.to_str()}"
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
        "\"total_score\":${model.total_score.to_str()}",
        "\"player_score\":${model.player.score.to_str()}",
        "\"rival_score\":${model.rival.score.to_str()}",
        "\"outcome\":${Line.json_quote(model.outcome)}",
        "\"persistence_hint\":${Line.json_quote(hint)}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

wants : Model -> Str
wants = |model| {
    pace = (model.round - 1) * 40 + (model.player.score + model.rival.score) * 15
    ms = 420 - (if pace > 240 { 240 } else { pace })
    RocCap.beat_subscription(model.tick > 0 and model.outcome == "playing", ms)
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

## No clock before the first move; after it the beat runs and quickens.
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(wants(update(init(0), 1, "d")), "time.tick:420")
expect {
    hot = { ..init(0), round: 3, player: { body: [27, 26, 25], direction: 1, score: 4 } }
    Str.contains(wants(update(hot, 1, "d")), "time.tick:280")
}

## First to three round wins ends the match: next refused, view crowns.
expect {
    champ = { ..init(0), wins: 3, tick: 9, outcome: "player_won" }
    update(champ, 1, "next") == champ and Str.contains(view(champ), "CHAMPION")
    and update({ ..champ, wins: 2 }, 1, "next").round == 2
}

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
    and Str.contains(r, "id.run/v1:snake-arena")
}

## view() renders 8x8 arena grid with snakes & pellet
expect {
    v = view(init(7))
    Str.contains(v, "SNAKE ARENA  R1") and Str.contains(v, "@") and Str.contains(v, "R") and Str.contains(v, "*")
}

## Iter 3 regressions: forged valid-FNV-1a SA2 payloads & U64::MAX fail closed; round=1000 + next stays restorable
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
    r1000.round == max_round and after.round == max_round and restore(snapshot(after)) == after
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
