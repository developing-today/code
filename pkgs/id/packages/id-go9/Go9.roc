## Pure 9x9 Go play phase. Captures, suicide and simple ko are implemented;
## two successive passes hand off to scoring, which is intentionally separate.
Go9 := {}.{
    Player := [Black, White].{}
    Position := { x : U64, y : U64 }.{}
    Tile := [Empty, BlackStone, WhiteStone].{}
    Status := [ToMove(Player), ScoringReady].{}
    Action := [Place({ player : Player, at : Position }), Pass(Player)].{}
    Failure := [Finished, WrongPlayer, OutOfBounds, Occupied, Suicide, Ko].{}
    State := {
        board : List(U64), previous : List(U64), status : Status,
        consecutive_passes : U64, ply : U64,
    }.{}
    Accepted := { state : State, captured : U64 }.{}
    Rejection := { ordinal : U64, reason : Failure }.{}

    start : State
    start = { board: List.repeat(0, 81), previous: [], status: Status.ToMove(Player.Black), consecutive_passes: 0, ply: 0 }

    tile : State, Position -> Try(Tile, Failure)
    tile = |state, at| {
        if at.x >= 9 or at.y >= 9 { Err(Failure.OutOfBounds) }
        else {
            value = cell(state.board, index_of(at))
            if value == 1 { Ok(Tile.BlackStone) }
            else if value == 2 { Ok(Tile.WhiteStone) }
            else { Ok(Tile.Empty) }
        }
    }

    ## Use states from start/apply/replay. A refusal does not mutate the board.
    apply : State, Action -> Try(Accepted, Failure)
    apply = |state, action| match state.status {
        Status.ScoringReady => Err(Failure.Finished)
        Status.ToMove(turn) => match action {
            Action.Pass(player) =>
                if code(player) != code(turn) { Err(Failure.WrongPlayer) }
                else { Ok(passing(state, turn)) }
            Action.Place(move) =>
                if code(move.player) != code(turn) { Err(Failure.WrongPlayer) }
                else if move.at.x >= 9 or move.at.y >= 9 { Err(Failure.OutOfBounds) }
                else { placing(state, turn, index_of(move.at)) }
        }
    }

    replay : List(Action) -> Try(State, Rejection)
    replay = |actions| replay_from(start, actions, 0)
}

code : Go9.Player -> U64
code = |side| match side {
    Go9.Player.Black => 1
    Go9.Player.White => 2
}

other : Go9.Player -> Go9.Player
other = |side| match side {
    Go9.Player.Black => Go9.Player.White
    Go9.Player.White => Go9.Player.Black
}

index_of : Go9.Position -> U64
index_of = |point| point.y * 9 + point.x

cell : List(U64), U64 -> U64
cell = |board, index| List.get(board, index) ?? 0

listed : List(U64), U64 -> Bool
listed = |indices, index| List.any(indices, |item| item == index)

neighbors : U64 -> List(U64)
neighbors = |position| {
    column = position % 9
    left = if column == 0 { [] } else { [position - 1] }
    right = if column == 8 { [] } else { [position + 1] }
    above = if position < 9 { [] } else { [position - 9] }
    below = if position >= 72 { [] } else { [position + 9] }
    List.concat(List.concat(left, right), List.concat(above, below))
}

paint : List(U64), List(U64), U64 -> List(U64)
paint = |board, positions, color| List.fold_with_index(board, [], |acc, value, index|
    List.append(acc, if listed(positions, index) { color } else { value })
)

same_board : List(U64), List(U64) -> Bool
same_board = |a, b| {
    List.len(a) == List.len(b) and List.fold_with_index(a, Bool.True, |same, value, index|
        same and value == cell(b, index)
    )
}

Group : { stones : List(U64), liberty : Bool }

group : List(U64), U64, U64 -> Group
group = |board, color, origin| visit(board, color, [origin], { stones: [], liberty: Bool.False })

visit : List(U64), U64, List(U64), Group -> Group
visit = |board, color, pending, seen| match List.first(pending) {
    Err(_) => seen
    Ok(point) => {
        remaining = List.drop_first(pending, 1)
        value = cell(board, point)
        if value == 0 {
            visit(board, color, remaining, { ..seen, liberty: Bool.True })
        } else if value != color or listed(seen.stones, point) {
            visit(board, color, remaining, seen)
        } else {
            visit(board, color, List.concat(remaining, neighbors(point)), { ..seen, stones: List.append(seen.stones, point) })
        }
    }
}

capture : List(U64), U64, U64 -> List(U64)
capture = |board, enemy, index| {
    result = List.fold(neighbors(index), { scanned: [], removed: [] }, |acc, point|
        if cell(board, point) != enemy or listed(acc.scanned, point) { acc }
        else {
            connected = group(board, enemy, point)
            scanned = List.concat(acc.scanned, connected.stones)
            removed = if connected.liberty { acc.removed } else { List.concat(acc.removed, connected.stones) }
            { scanned, removed }
        }
    )
    result.removed
}

passing : Go9.State, Go9.Player -> Go9.Accepted
passing = |state, player| {
    passes = state.consecutive_passes + 1
    status = if passes == 2 { Go9.Status.ScoringReady } else { Go9.Status.ToMove(other(player)) }
    { state: { ..state, previous: state.board, status, consecutive_passes: passes, ply: state.ply + 1 }, captured: 0 }
}

placing : Go9.State, Go9.Player, U64 -> Try(Go9.Accepted, Go9.Failure)
placing = |state, player, index| {
    if cell(state.board, index) != 0 {
        Err(Go9.Failure.Occupied)
    } else {
        own = code(player)
        opponent = other(player)
        with_stone = paint(state.board, [index], own)
        prisoners = capture(with_stone, code(opponent), index)
        board = paint(with_stone, prisoners, 0)
        own_group = group(board, own, index)
        if !own_group.liberty {
            Err(Go9.Failure.Suicide)
        } else if same_board(board, state.previous) {
            Err(Go9.Failure.Ko)
        } else {
            next = { board, previous: state.board, status: Go9.Status.ToMove(opponent), consecutive_passes: 0, ply: state.ply + 1 }
            Ok({ state: next, captured: List.len(prisoners) })
        }
    }
}

replay_from : Go9.State, List(Go9.Action), U64 -> Try(Go9.State, Go9.Rejection)
replay_from = |state, actions, index| match List.get(actions, index) {
    Err(_) => Ok(state)
    Ok(action) => match Go9.apply(state, action) {
        Err(reason) => Err({ ordinal: index + 1, reason })
        Ok(entry) => replay_from(entry.state, actions, index + 1)
    }
}

place : Go9.Player, U64, U64 -> Go9.Action
place = |player, x, y| Go9.Action.Place({ player, at: { x, y } })

fixture : List(U64), List(U64) -> Go9.State
fixture = |black, white| {
    black_board = paint(Go9.start.board, black, 1)
    { ..Go9.start, board: paint(black_board, white, 2) }
}

expect match Go9.tile(Go9.start, { x: 0, y: 0 }) {
    Ok(Go9.Tile.Empty) => List.len(Go9.start.board) == 81
    _ => Bool.False
}

expect match Go9.apply(Go9.start, place(Go9.Player.White, 0, 0)) {
    Err(Go9.Failure.WrongPlayer) => Bool.True
    _ => Bool.False
}

expect match Go9.apply(Go9.start, place(Go9.Player.Black, 9, 0)) {
    Err(Go9.Failure.OutOfBounds) => Bool.True
    _ => Bool.False
}

expect match Go9.replay([place(Go9.Player.Black, 0, 0), place(Go9.Player.White, 0, 0)]) {
    Err(rejected) => match rejected.reason {
        Go9.Failure.Occupied => rejected.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

# Direct row-boundary oracle: the flat neighboring indexes 8 and 9 are
# opposite edges on successive rows, not adjacent columns.
expect List.len(neighbors(8)) == 2 and listed(neighbors(8), 7) and listed(neighbors(8), 17) and
    List.len(neighbors(9)) == 3 and listed(neighbors(9), 0) and listed(neighbors(9), 10) and listed(neighbors(9), 18)

# Corner capture leaves an unrelated stone on the opposite edge.
expect match Go9.apply(fixture([1], [0, 8]), place(Go9.Player.Black, 0, 1)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 1 and cell(entry.state.board, 0) == 0 and cell(entry.state.board, 8) == 2
}

# Two whites on the near edge share just index 2 as their last liberty.
expect match Go9.apply(fixture([9, 10], [0, 1]), place(Go9.Player.Black, 2, 0)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 2 and cell(entry.state.board, 0) == 0 and cell(entry.state.board, 1) == 0
}

# One placement takes both distinct adjacent groups after it fills their shared liberty.
expect match Go9.apply(fixture([0, 2, 18], [1, 9]), place(Go9.Player.Black, 1, 1)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 2 and cell(entry.state.board, 1) == 0 and cell(entry.state.board, 9) == 0
}

# One move touches a single bent White group twice and must count each stone once.
expect match Go9.apply(fixture([2, 11, 18, 19], [0, 1, 9]), place(Go9.Player.Black, 1, 1)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 3 and cell(entry.state.board, 10) == 1
}

expect match Go9.apply(fixture([], [1, 9]), place(Go9.Player.Black, 0, 0)) {
    Err(Go9.Failure.Suicide) => Bool.True
    _ => Bool.False
}

# White (1,1) is captured by Black (1,2); immediate recapture would restore
# the original board. A passing turn followed by a remote play releases ko.
ko_position : Go9.State
ko_position = fixture([1, 9, 11], [10, 18, 20, 28])

expect match Go9.apply(ko_position, place(Go9.Player.Black, 1, 2)) {
    Err(_) => Bool.False
    Ok(black) => match Go9.apply(black.state, place(Go9.Player.White, 1, 1)) {
        Err(Go9.Failure.Ko) => black.captured == 1
        _ => Bool.False
    }
}

expect match Go9.apply(ko_position, place(Go9.Player.Black, 1, 2)) {
    Err(_) => Bool.False
    Ok(black) => match Go9.apply(black.state, Go9.Action.Pass(Go9.Player.White)) {
        Err(_) => Bool.False
        Ok(white_pass) => match Go9.apply(white_pass.state, place(Go9.Player.Black, 8, 8)) {
            Err(_) => Bool.False
            Ok(remote) => match Go9.apply(remote.state, place(Go9.Player.White, 1, 1)) {
                Err(_) => Bool.False
                Ok(white) => remote.state.consecutive_passes == 0 and white.captured == 1 and cell(white.state.board, 80) == 1
            }
        }
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(state) => match state.status {
        Go9.Status.ScoringReady => state.ply == 2 and state.consecutive_passes == 2
        _ => Bool.False
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White), place(Go9.Player.Black, 1, 1)]) {
    Err(rejected) => match rejected.reason {
        Go9.Failure.Finished => rejected.ordinal == 3
        _ => Bool.False
    }
    _ => Bool.False
}
