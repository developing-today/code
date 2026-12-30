## Pure turn-based 7x7 maze chase with deterministic shortest-path behavior.
Maze := {}.{
    Direction := [North, East, South, West, Wait].{}
    Status := [Playing, Won, Lost].{}
    State := { tiles : List(U8), player : U64, ghost : U64, spawn : U64, power : U64, points : U64, status : Status }.{}
    Failure := [BadLayout, BadState, Blocked, Finished].{}

    ## Flat row-major ASCII: # wall, . pellet, o power, space floor,
    ## P player, G ghost. Exactly one P and G, closed border, at least one pellet.
    from_map : Str -> Try(State, Failure)
    from_map = |raw| {
        bytes = Str.to_utf8(raw)
        if List.len(bytes) != 49 { Err(Failure.BadLayout) }
        else {
            entries = List.map_with_index(bytes, |tile, i| { tile, i })
            starts = List.keep_if(entries, |entry| entry.tile == 80)
            ghosts = List.keep_if(entries, |entry| entry.tile == 71)
            if List.len(starts) != 1 or List.len(ghosts) != 1 or
                !List.all(entries, |entry| acceptable(entry.tile, entry.i)) or !List.any(bytes, is_food) {
                Err(Failure.BadLayout)
            } else { match (List.get(starts, 0), List.get(ghosts, 0)) {
                (Ok(player), Ok(ghost)) => {
                    tiles = List.map(bytes, |tile| if tile == 80 or tile == 71 { 32 } else { tile })
                    Ok({ tiles, player: player.i, ghost: ghost.i, spawn: ghost.i, power: 0, points: 0, status: Status.Playing })
                }
                _ => Err(Failure.BadLayout)
            } }
        }
    }

    remaining : State -> U64
    remaining = |state| List.len(List.keep_if(state.tiles, is_food))

    ## Report accepted inputs in north/east/south/west/wait order without
    ## advancing a turn. A legal move can still lead to capture.
    legal_moves : State -> Try(List(Direction), Failure)
    legal_moves = |state| match state.status {
        Status.Won | Status.Lost => Ok([])
        Status.Playing => if !valid_turn_state(state) { Err(Failure.BadState) }
            else { Ok(List.keep_if([Direction.North, Direction.East, Direction.South, Direction.West, Direction.Wait],
                |direction| open(state.tiles, adjacent(state.player, direction)))) }
    }

    ## Refused moves take no turn. A pellet worth 10, a power pellet 50,
    ## and a caught ghost 200. Power applies for four turns including its pickup.
    play : State, Direction -> Try(State, Failure)
    play = |state, direction| match state.status {
        Status.Won => Err(Failure.Finished)
        Status.Lost => Err(Failure.Finished)
        Status.Playing => {
            if !valid_turn_state(state) {
                Err(Failure.BadState)
            } else {
                player = adjacent(state.player, direction)
                if !open(state.tiles, player) { Err(Failure.Blocked) }
                else { Ok(evaluate_turn(state, player)) }
            }
        }
    }
}

valid_turn_state : Maze.State -> Bool
valid_turn_state = |state| List.len(state.tiles) == 49 and state.power <= 4
    and open(state.tiles, state.player) and open(state.tiles, state.ghost) and open(state.tiles, state.spawn)
    and List.all(state.tiles, |tile| tile == 35 or tile == 32 or is_food(tile))

acceptable : U8, U64 -> Bool
acceptable = |tile, i| {
    row = i / 7
    col = i - row * 7
    if row == 0 or row == 6 or col == 0 or col == 6 { tile == 35 }
    else { tile == 35 or tile == 32 or tile == 80 or tile == 71 or is_food(tile) }
}

is_food : U8 -> Bool
is_food = |tile| tile == 46 or tile == 111

open : List(U8), U64 -> Bool
open = |tiles, cell| cell < 49 and (List.get(tiles, cell) ?? 35) != 35

adjacent : U64, Maze.Direction -> U64
adjacent = |cell, direction| {
    row = cell / 7
    col = cell - row * 7
    match direction {
        Maze.Direction.North => if row > 0 { cell - 7 } else { 49 }
        Maze.Direction.East => if col < 6 { cell + 1 } else { 49 }
        Maze.Direction.South => if row < 6 { cell + 7 } else { 49 }
        Maze.Direction.West => if col > 0 { cell - 1 } else { 49 }
        Maze.Direction.Wait => cell
    }
}

neighbors : List(U8), U64 -> List(U64)
neighbors = |tiles, cell| {
    directions = [Maze.Direction.North, Maze.Direction.East, Maze.Direction.South, Maze.Direction.West]
    List.keep_if(List.map(directions, |direction| adjacent(cell, direction)), |candidate| open(tiles, candidate))
}

evaluate_turn : Maze.State, U64 -> Maze.State
evaluate_turn = |state, player| {
    tile = List.get(state.tiles, player) ?? 32
    points = add_points(state.points, if tile == 111 { 50 } else if tile == 46 { 10 } else { 0 })
    power = if tile == 111 { 4 } else { state.power }
    tiles = if is_food(tile) { List.map_with_index(state.tiles, |old, i| if i == player { 32 } else { old }) }
        else { state.tiles }
    moved : Maze.State
    moved = { ..state, player, points, power, tiles }
    if moved.player == moved.ghost { contact(moved) }
    else if Maze.remaining(moved) == 0 { finish(moved) }
    else {
        ghost = move_ghost(moved)
        if ghost == moved.player { contact({ ..moved, ghost }) }
        else { finish({ ..moved, ghost }) }
    }
}

contact : Maze.State -> Maze.State
contact = |state| {
    if state.power == 0 { { ..state, status: Maze.Status.Lost } }
    else {
        spawn = if state.spawn != state.player { state.spawn }
            else { List.get(neighbors(state.tiles, state.spawn), 0) ?? state.spawn }
        finish({ ..state, ghost: spawn, points: add_points(state.points, 200) })
    }
}

finish : Maze.State -> Maze.State
finish = |state| {
    power = if state.power == 0 { 0 } else { state.power - 1 }
    { ..state, power, status: if Maze.remaining(state) == 0 { Maze.Status.Won } else { Maze.Status.Playing } }
}

add_points : U64, U64 -> U64
add_points = |n, added| if n > 18446744073709551615 - added { 18446744073709551615 } else { n + added }

move_ghost : Maze.State -> U64
move_ghost = |state| {
    distances = distances_from(state.tiles,
        { queue: [state.player], head: 0, known: Dict.insert(Dict.empty(), state.player, 0) })
    chosen = List.fold(neighbors(state.tiles, state.ghost), { cell: state.ghost, distance: 99, found: Bool.False },
        |best, cell| {
            distance = Dict.get(distances, cell) ?? 99
            better = if state.power > 0 { distance > best.distance } else { distance < best.distance }
            if distance < 99 and (!best.found or better) { { cell, distance, found: Bool.True } }
            else { best }
        })
    chosen.cell
}

Frontier : { queue : List(U64), head : U64, known : Dict(U64, U64) }

## Mark tiles when queued, so a reachable cell is expanded only once.
distances_from : List(U8), Frontier -> Dict(U64, U64)
distances_from = |tiles, frontier| match List.get(frontier.queue, frontier.head) {
    Err(_) => frontier.known
    Ok(current) => {
        distance = (Dict.get(frontier.known, current) ?? 0) + 1
        updated = List.fold(neighbors(tiles, current), { ..frontier, head: frontier.head + 1 },
            |acc, candidate| {
                if Dict.contains(acc.known, candidate) { acc }
                else { { ..acc, queue: List.append(acc.queue, candidate),
                    known: Dict.insert(acc.known, candidate, distance) } }
            })
        distances_from(tiles, updated)
    }
}
