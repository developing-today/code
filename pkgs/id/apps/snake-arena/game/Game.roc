import sim.BitBoard

Snake : {
    body : List(U64),
    direction : U64,
    score : U64,
}

Model : {
    seed : U64,
    tick : U64,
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

init : U64 -> Model
init = |seed| {
    player = { body: [27, 26, 25], direction: 1, score: 0 }
    rival = { body: [36, 37, 38], direction: 3, score: 0 }
    board = BitBoard.union(board_of(player.body), board_of(rival.body))
    {
        seed: seed,
        tick: 0,
        player: player,
        rival: rival,
        pellet: place_pellet(seed, 0, board, 0),
        outcome: "playing",
    }
}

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
    if command == "north" and !opposite(direction, 0) { 0 }
    else if command == "east" and !opposite(direction, 1) { 1 }
    else if command == "south" and !opposite(direction, 2) { 2 }
    else if command == "west" and !opposite(direction, 3) { 3 }
    else { direction }

body_blocks : Snake, Bool -> BitBoard.BitBoard
body_blocks = |snake, eats|
    segments = List.drop_first(snake.body, 1)
    moving_segments = if eats { segments } else { List.keep_if(segments, |cell| cell != tail(snake)) }
    board_of(moving_segments)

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

choose_rival : Model, U64 -> U64
choose_rival = |model, player_target| {
    rival = model.rival
    choices = [rival.direction, (rival.direction + 3) % 4, (rival.direction + 1) % 4]
    initial = { direction: rival.direction, distance: 65, found: Bool.False }
    best = List.fold(choices, initial, |best, direction| {
        cell = next_cell(head(rival), direction)
        eats = cell == model.pellet
        player_eats = player_target == model.pellet
        head_conflict = cell == player_target or
            (cell == head(model.player) and player_target == head(rival))
        safe = safe_cell(rival, model.player, cell, eats, player_eats) and !head_conflict
        score = if safe { distance(cell, model.pellet) } else { 65 }
        if safe and (!best.found or score < best.distance) {
            { direction: direction, distance: score, found: Bool.True }
        } else {
            best
        }
    })
    best.direction
}

moved_body : List(U64), U64, Bool -> List(U64)
moved_body = |body, cell, eats| {
    extended = List.prepend(cell, body)
    if eats { extended } else { List.take_first(extended, List.len(body)) }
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
        { ..model, tick: model.tick + 1, outcome: outcome }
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
        pellet = if player_eats or rival_eats { place_pellet(model.seed, model.tick + 1, board, 0) } else { model.pellet }
        outcome = if pellet == grid_cells { "draw" } else { "playing" }
        { ..model, tick: model.tick + 1, player: player, rival: rival, pellet: pellet, outcome: outcome }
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

update : Model, U64, Str -> Model
update = |model, _pid, command|
    if command == "reset" { init(model.seed) }
    else if model.outcome != "playing" { model }
    else if command == "tick" { advance(model) }
    else {
        direction = turn(model.player.direction, command)
        { ..model, player: { ..model.player, direction: direction } }
    }

cells_text : List(U64) -> Str
cells_text = |cells| Str.join_with(List.map(cells, |cell| cell.to_str()), ",")

snapshot : Model -> Str
snapshot = |model|
    Str.join_with([
        "SA1",
        model.seed.to_str(),
        model.tick.to_str(),
        model.player.direction.to_str(),
        model.player.score.to_str(),
        cells_text(model.player.body),
        model.rival.direction.to_str(),
        model.rival.score.to_str(),
        cells_text(model.rival.body),
        model.pellet.to_str(),
        model.outcome,
    ], "|")

part : List(Str), U64 -> Str
part = |parts, index| List.get(parts, index) ?? ""

number : Str -> U64
number = |text| if Str.count_utf8_bytes(text) > 20 { grid_cells } else { U64.from_str(text) ?? grid_cells }

parse_cells : Str -> List(U64)
parse_cells = |text|
    if text == "" { [] } else { List.map(Str.split_on(text, ","), number) }

parse_snake : List(Str), U64 -> Snake
parse_snake = |parts, start|
    {
        direction: number(part(parts, start)),
        score: number(part(parts, start + 1)),
        body: parse_cells(part(parts, start + 2)),
    }

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 512 { init(0) }
    else {
        parts = Str.split_on(text, "|")
        if List.len(parts) != 11 or part(parts, 0) != "SA1" { init(0) }
        else {
            model = {
                seed: number(part(parts, 1)),
                tick: number(part(parts, 2)),
                player: parse_snake(parts, 3),
                rival: parse_snake(parts, 6),
                pellet: number(part(parts, 9)),
                outcome: part(parts, 10),
            }
            if valid(model) and snapshot(model) == text { model } else { init(0) }
        }
    }

valid_snake : Snake -> Bool
valid_snake = |snake|
    List.len(snake.body) > 0 and List.len(snake.body) <= grid_cells and
        snake.direction < 4 and snake.score <= grid_cells and
        List.all(snake.body, |cell| cell < grid_cells) and
        BitBoard.count(board_of(snake.body)) == List.len(snake.body)

valid : Model -> Bool
valid = |model| {
    occupied = BitBoard.union(board_of(model.player.body), board_of(model.rival.body))
    no_overlap = BitBoard.count(BitBoard.intersect(board_of(model.player.body), board_of(model.rival.body))) == 0
    terminal = model.outcome == "player_won" or model.outcome == "rival_won" or model.outcome == "draw"
    pellet_valid = model.pellet < grid_cells and !cell_taken(occupied, model.pellet) or
        (model.pellet == grid_cells and model.outcome == "draw")
    valid_snake(model.player) and valid_snake(model.rival) and no_overlap and model.tick <= 1000000 and
        pellet_valid and (terminal or model.outcome == "playing")
}

view : Model -> Str
view = |model|
    "SNAKE ARENA  tick ${model.tick.to_str()}\nPlayer ${head(model.player)} (${model.player.score})  Rival ${head(model.rival)} (${model.rival.score})\nPellet ${model.pellet}\n${model.outcome}\nUse north/east/south/west, then tick."

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model|
    "{\"seed\":${model.seed.to_str()},\"ticks\":${model.tick.to_str()},\"player_score\":${model.player.score.to_str()},\"rival_score\":${model.rival.score.to_str()},\"outcome\":\"${model.outcome}\"}"

wants : Model -> Str
wants = |model|
    if model.outcome == "playing" { "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}" } else { "{}" }

## Oracle: seeded traces have byte-identical snapshots; restoring the exact
## midpoint and continuing produces the uninterrupted simultaneous result.
prefix = ["tick", "east", "tick", "north", "tick"]
suffix = ["tick", "west", "tick", "tick", "south", "tick"]
middle = List.fold(prefix, init(17), |model, command| update(model, 1, command))
continuous = List.fold(suffix, middle, |model, command| update(model, 1, command))
resumed = List.fold(suffix, restore(snapshot(middle)), |model, command| update(model, 1, command))
expect snapshot(List.fold(List.append(prefix, suffix), init(17), |model, command| update(model, 1, command))) == snapshot(continuous)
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
expect restore("not a snapshot") == init(0)
