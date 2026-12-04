## Pure 8x8 Reversi. Coordinates are zero-based (column, row).
## Black moves first, and a pass is derived rather than accepted from a caller.
Reversi := {}.{
    Player := [Black, White].{}
    Position := { x : I64, y : I64 }.{}
    Tile := [Empty, BlackDisc, WhiteDisc].{}
    Score := { black : U64, white : U64 }.{}
    Status := [ToMove(Player), Won(Player), Draw].{}
    State := { board : List(U64), status : Status, ply : U64 }.{}
    Move := { player : Player, position : Position }.{}
    Accepted := { state : State, flipped : U64, opponent_passed : Bool }.{}
    Failure := [WrongPlayer, OutOfBounds, Occupied, NoCapture, Finished].{}
    Rejection := { ordinal : U64, reason : Failure }.{}

    start : State
    start = {
        board: [
            0,0,0,0,0,0,0,0,
            0,0,0,0,0,0,0,0,
            0,0,0,0,0,0,0,0,
            0,0,0,2,1,0,0,0,
            0,0,0,1,2,0,0,0,
            0,0,0,0,0,0,0,0,
            0,0,0,0,0,0,0,0,
            0,0,0,0,0,0,0,0,
        ],
        status: Status.ToMove(Player.Black),
        ply: 0,
    }

    score : State -> Score
    score = |state| count_at(state.board, 0, { black: 0, white: 0 })

    tile : State, Position -> Try(Tile, Failure)
    tile = |state, position| {
        if inside(position) {
            value = cell(state.board, position)
            if value == 1 { Ok(Tile.BlackDisc) } else if value == 2 { Ok(Tile.WhiteDisc) } else { Ok(Tile.Empty) }
        } else { Err(Failure.OutOfBounds) }
    }

    ## Available moves for the requested color, even if it is not that color's turn.
    legal : State, Player -> List(Position)
    legal = |state, player| list_moves(state.board, color(player), { x: 0, y: 0 }, [])

    ## Use only states returned by start/play/replay.
    play : State, Move -> Try(Accepted, Failure)
    play = |state, action| match state.status {
        Status.ToMove(current) =>
            if color(action.player) != color(current) { Err(Failure.WrongPlayer) }
            else if inside(action.position) == Bool.False { Err(Failure.OutOfBounds) }
            else if cell(state.board, action.position) != 0 { Err(Failure.Occupied) }
            else {
                own = color(current)
                captures = all_captures(state.board, own, action.position)
                if List.len(captures) == 0 { Err(Failure.NoCapture) }
                else {
                    changed = List.append(captures, index_of(action.position))
                    board = recolor(state.board, changed, own, 0, [])
                    opponent = opposite(current)
                    opponent_can_move = List.len(list_moves(board, color(opponent), { x: 0, y: 0 }, [])) > 0
                    current_can_move = if opponent_can_move { Bool.False } else { List.len(list_moves(board, own, { x: 0, y: 0 }, [])) > 0 }
                    status =
                        if opponent_can_move { Status.ToMove(opponent) }
                        else if current_can_move { Status.ToMove(current) }
                        else { terminal(count_at(board, 0, { black: 0, white: 0 })) }
                    Ok({
                        state: { board, status, ply: state.ply + 1 },
                        flipped: List.len(captures),
                        opponent_passed: (opponent_can_move == Bool.False) and current_can_move,
                    })
                }
            }
        Status.Won(_) => Err(Failure.Finished)
        Status.Draw => Err(Failure.Finished)
    }

    replay : List(Move) -> Try(State, Rejection)
    replay = |moves| replay_at(start, moves, 0)
}

color : Reversi.Player -> U64
color = |player| match player {
    Reversi.Player.Black => 1
    Reversi.Player.White => 2
}

opposite : Reversi.Player -> Reversi.Player
opposite = |player| match player {
    Reversi.Player.Black => Reversi.Player.White
    Reversi.Player.White => Reversi.Player.Black
}

inside : Reversi.Position -> Bool
inside = |pos| pos.x >= 0 and pos.x < 8 and pos.y >= 0 and pos.y < 8

index_of : Reversi.Position -> U64
index_of = |pos| (pos.y * 8 + pos.x).to_u64_wrap()

cell : List(U64), Reversi.Position -> U64
cell = |board, pos| match List.get(board, index_of(pos)) {
    Ok(value) => value
    Err(_) => 0
}

terminal : Reversi.Score -> Reversi.Status
terminal = |score| {
    if score.black > score.white { Reversi.Status.Won(Reversi.Player.Black) }
    else if score.white > score.black { Reversi.Status.Won(Reversi.Player.White) }
    else { Reversi.Status.Draw }
}

count_at : List(U64), U64, Reversi.Score -> Reversi.Score
count_at = |board, cursor, counted| match List.get(board, cursor) {
    Err(_) => counted
    Ok(value) => {
        black = if value == 1 { counted.black + 1 } else { counted.black }
        white = if value == 2 { counted.white + 1 } else { counted.white }
        count_at(board, cursor + 1, { black, white })
    }
}

directions : List(Reversi.Position)
directions = [
    { x: 0 - 1, y: 0 - 1 }, { x: 0, y: 0 - 1 }, { x: 1, y: 0 - 1 },
    { x: 0 - 1, y:  0 },                   { x: 1, y:  0 },
    { x: 0 - 1, y:  1 }, { x: 0, y:  1 }, { x: 1, y:  1 },
]

advance : Reversi.Position, Reversi.Position -> Reversi.Position
advance = |pos, delta| { x: pos.x + delta.x, y: pos.y + delta.y }

ray : List(U64), U64, Reversi.Position, Reversi.Position, List(U64), List(U64) -> List(U64)
ray = |board, own, pos, delta, found, pending| {
    if inside(pos) == Bool.False { found }
    else {
        occupant = cell(board, pos)
        if occupant == 0 { found }
        else if occupant == own { append_all(found, pending, 0) }
        else { ray(board, own, advance(pos, delta), delta, found, List.append(pending, index_of(pos))) }
    }
}

append_all : List(U64), List(U64), U64 -> List(U64)
append_all = |start, more, cursor| match List.get(more, cursor) {
    Err(_) => start
    Ok(value) => append_all(List.append(start, value), more, cursor + 1)
}

all_captures : List(U64), U64, Reversi.Position -> List(U64)
all_captures = |board, own, pos| scan_directions(board, own, pos, 0, [])

scan_directions : List(U64), U64, Reversi.Position, U64, List(U64) -> List(U64)
scan_directions = |board, own, pos, cursor, found| match List.get(directions, cursor) {
    Err(_) => found
    Ok(delta) => scan_directions(board, own, pos, cursor + 1, ray(board, own, advance(pos, delta), delta, found, []))
}

list_moves : List(U64), U64, Reversi.Position, List(Reversi.Position) -> List(Reversi.Position)
list_moves = |board, own, pos, moves| {
    if pos.y >= 8 { moves }
    else {
        next = if pos.x == 7 { { x: 0, y: pos.y + 1 } } else { { x: pos.x + 1, y: pos.y } }
        has_capture = cell(board, pos) == 0 and List.len(all_captures(board, own, pos)) > 0
        new_moves = if has_capture { List.append(moves, pos) } else { moves }
        list_moves(board, own, next, new_moves)
    }
}

listed : List(U64), U64, U64 -> Bool
listed = |indices, wanted, cursor| match List.get(indices, cursor) {
    Err(_) => Bool.False
    Ok(item) => item == wanted or listed(indices, wanted, cursor + 1)
}

recolor : List(U64), List(U64), U64, U64, List(U64) -> List(U64)
recolor = |board, indices, own, cursor, updated| match List.get(board, cursor) {
    Err(_) => updated
    Ok(value) => {
        next = if listed(indices, cursor, 0) { own } else { value }
        recolor(board, indices, own, cursor + 1, List.append(updated, next))
    }
}

replay_at : Reversi.State, List(Reversi.Move), U64 -> Try(Reversi.State, Reversi.Rejection)
replay_at = |state, moves, cursor| match List.get(moves, cursor) {
    Err(_) => Ok(state)
    Ok(action) => match Reversi.play(state, action) {
        Err(reason) => Err({ ordinal: cursor + 1, reason })
        Ok(entry) => replay_at(entry.state, moves, cursor + 1)
    }
}

black_move : I64, I64 -> Reversi.Move
black_move = |x, y| { player: Reversi.Player.Black, position: { x, y } }

expect List.len(Reversi.legal(Reversi.start, Reversi.Player.Black)) == 4
expect match Reversi.play(Reversi.start, black_move(3, 2)) {
    Err(_) => Bool.False
    Ok(entry) => {
        totals = Reversi.score(entry.state)
        match entry.state.status {
            Reversi.Status.ToMove(Reversi.Player.White) => totals.black == 4 and totals.white == 1 and entry.flipped == 1 and (entry.opponent_passed == Bool.False)
            _ => Bool.False
        }
    }
}
expect match Reversi.play(Reversi.start, black_move(0 - 1, 2)) {
    Err(Reversi.Failure.OutOfBounds) => Bool.True
    _ => Bool.False
}
expect match Reversi.play(Reversi.start, black_move(3, 3)) {
    Err(Reversi.Failure.Occupied) => Bool.True
    _ => Bool.False
}
expect match Reversi.play(Reversi.start, black_move(0, 0)) {
    Err(Reversi.Failure.NoCapture) => Bool.True
    _ => Bool.False
}
expect match Reversi.replay([black_move(3, 2), black_move(2, 2)]) {
    Err(rejected) => match rejected.reason {
        Reversi.Failure.WrongPlayer => rejected.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

## Eight simultaneous brackets, one opponent in every ray.
multi_board : List(U64)
multi_board = [
    0,0,0,0,0,0,0,0,
    0,1,0,1,0,1,0,0,
    0,0,2,2,2,0,0,0,
    0,1,2,0,2,1,0,0,
    0,0,2,2,2,0,0,0,
    0,1,0,1,0,1,0,0,
    0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
]

expect match Reversi.play({ board: multi_board, ply: 0, status: Reversi.Status.ToMove(Reversi.Player.Black) }, black_move(3, 3)) {
    Err(_) => Bool.False
    Ok(entry) => match entry.state.status {
        Reversi.Status.Won(Reversi.Player.Black) => entry.flipped == 8 and (Reversi.score(entry.state)).black == 17 and (entry.opponent_passed == Bool.False)
        _ => Bool.False
    }
}

## At (7,0) the opponent on (0,1) is not horizontally adjacent.
edge_board : List(U64)
edge_board = [
    0,0,0,0,0,0,0,0,
    2,1,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,
]
expect match Reversi.play({ board: edge_board, ply: 0, status: Reversi.Status.ToMove(Reversi.Player.Black) }, black_move(7, 0)) {
    Err(Reversi.Failure.NoCapture) => Bool.True
    _ => Bool.False
}

## After (0,0), White has no move; Black can still play (0,7).
pass_board : List(U64)
pass_board = [
    0,2,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    0,2,1,1,1,1,1,1,
]
expect match Reversi.play({ board: pass_board, ply: 58, status: Reversi.Status.ToMove(Reversi.Player.Black) }, black_move(0, 0)) {
    Err(_) => Bool.False
    Ok(passed) => match passed.state.status {
        Reversi.Status.ToMove(Reversi.Player.Black) => match Reversi.play(passed.state, black_move(0, 7)) {
            Err(_) => Bool.False
            Ok(finished) => match finished.state.status {
                Reversi.Status.Won(Reversi.Player.Black) => passed.opponent_passed and (finished.opponent_passed == Bool.False) and (Reversi.score(finished.state)).black == 64
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}

## Black places at (0,0), captures one horizontally and fills the board 32–32.
draw_board : List(U64)
draw_board = [
    0,2,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    1,1,1,1,1,1,1,1,
    2,2,2,2,2,2,2,2,
    2,2,2,2,2,2,2,2,
    2,2,2,2,2,2,2,2,
    2,2,2,2,2,2,2,2,
]
expect match Reversi.play({ board: draw_board, ply: 59, status: Reversi.Status.ToMove(Reversi.Player.Black) }, black_move(0, 0)) {
    Err(_) => Bool.False
    Ok(entry) => match entry.state.status {
        Reversi.Status.Draw => {
            totals = Reversi.score(entry.state)
            totals.black == 32 and totals.white == 32 and entry.flipped == 1
        }
        _ => Bool.False
    }
}

auto_book : Reversi.State, List(Reversi.Move), U64 -> Try(List(Reversi.Move), Reversi.Failure)
auto_book = |state, moves, budget| match state.status {
    Reversi.Status.Won(_) => Ok(moves)
    Reversi.Status.Draw => Ok(moves)
    Reversi.Status.ToMove(player) =>
        if budget == 0 { Err(Reversi.Failure.Finished) }
        else { match List.get(Reversi.legal(state, player), 0) {
            Err(_) => Err(Reversi.Failure.NoCapture)
            Ok(position) => {
                action = { player, position }
                match Reversi.play(state, action) {
                    Err(reason) => Err(reason)
                    Ok(entry) => auto_book(entry.state, List.append(moves, action), budget - 1)
                }
            }
        } }
}
expect match auto_book(Reversi.start, [], 60) {
    Err(_) => Bool.False
    Ok(moves) => match Reversi.replay(moves) {
        Err(_) => Bool.False
        Ok(state) => {
            totals = Reversi.score(state)
            finished = match state.status {
                Reversi.Status.ToMove(_) => Bool.False
                _ => Bool.True
            }
            finished and state.ply > 30 and state.ply == List.len(moves) and totals.black + totals.white == state.ply + 4
        }
    }
}
