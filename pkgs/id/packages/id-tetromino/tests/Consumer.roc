import tetromino.PieceCells
import tetromino.Well
import tetromino.Bag
import tetromino.Game
import tetromino.Replay
import tetromino.Score

Consumer := {}.{}

coords : List(PieceCells.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |cell| (cell.x, cell.y))

expect
    coords(PieceCells.cells(PieceCells.Kind.T, PieceCells.Facing.Spawn)) == [(1, 0), (0, 1), (1, 1), (2, 1)] and
    coords(PieceCells.cells(PieceCells.Kind.T, PieceCells.Facing.Right)) == [(2, 1), (1, 0), (1, 1), (1, 2)] and
    coords(PieceCells.cells(PieceCells.Kind.I, PieceCells.Facing.Right)) == [(2, 0), (2, 1), (2, 2), (2, 3)] and
    coords(PieceCells.cells(PieceCells.Kind.I, PieceCells.Facing.Left)) == [(1, 3), (1, 2), (1, 1), (1, 0)]

expect {
    kinds = [PieceCells.Kind.I, PieceCells.Kind.J, PieceCells.Kind.L, PieceCells.Kind.O, PieceCells.Kind.S, PieceCells.Kind.T, PieceCells.Kind.Z]
    orientations = [PieceCells.Facing.Spawn, PieceCells.Facing.Right, PieceCells.Facing.Reverse, PieceCells.Facing.Left]
    List.all(kinds, |kind| List.all(orientations, |facing| {
        all = PieceCells.cells(kind, facing)
        List.len(all) == 4 and List.all(all, |p| {
            equal = List.fold(all, 0.U64, |sum, another| if p.x == another.x and p.y == another.y { sum + 1 } else { sum })
            p.x < 4 and p.y < 4 and equal == 1
        })
    }))
}

expect {
    spawn = PieceCells.Facing.Spawn
    next = PieceCells.clockwise(spawn)
    final = PieceCells.clockwise(PieceCells.clockwise(PieceCells.clockwise(next)))
    square = PieceCells.Kind.O
    match final {
        PieceCells.Facing.Spawn => coords(PieceCells.cells(square, next)) == coords(PieceCells.cells(square, spawn))
        _ => Bool.False
    }
}

expect match Well.hard_drop(Well.empty, PieceCells.Kind.O, PieceCells.Facing.Spawn, 3, 0) {
    Ok(landed) => landed.distance == 18 and landed.y == 18 and
        Well.row_masks(landed.board) == List.concat(List.repeat(0, 18), [48, 48]) and
        Well.row_masks(Well.empty) == List.repeat(0, 20)
    Err(_) => Bool.False
}

expect {
    rows = List.concat(List.repeat(0, 19), [16])
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => match Well.hard_drop(board, PieceCells.Kind.O, PieceCells.Facing.Right, 3, 0) {
            Ok(landed) => landed.y == 17 and landed.distance == 17 and
                Well.row_masks(landed.board) == List.concat(List.repeat(0, 17), [48, 48, 16]) and
                Well.row_masks(board) == rows
            Err(_) => Bool.False
        }
    }
}

expect match (
    Well.from_rows(List.repeat(0, 19)),
    Well.from_rows(List.repeat(1024, 20)),
    Well.hard_drop(Well.empty, PieceCells.Kind.I, PieceCells.Facing.Spawn, 7, 0),
    Well.hard_drop(Well.empty, PieceCells.Kind.I, PieceCells.Facing.Spawn, 18_446_744_073_709_551_615, 0),
) {
    (Err(Well.Failure.InvalidRows), Err(Well.Failure.InvalidRows),
     Err(Well.Failure.CannotPlace), Err(Well.Failure.CannotPlace)) => Bool.True
    _ => Bool.False
}

expect match Well.from_rows(List.concat([16], List.repeat(0, 19))) {
    Err(_) => Bool.False
    Ok(board) => match Well.hard_drop(board, PieceCells.Kind.O, PieceCells.Facing.Spawn, 3, 0) {
        Err(Well.Failure.CannotPlace) =>
            Well.can_place(Well.empty, PieceCells.Kind.I, PieceCells.Facing.Spawn, 6, 0) and
            !Well.can_place(Well.empty, PieceCells.Kind.I, PieceCells.Facing.Spawn, 7, 0)
        _ => Bool.False
    }
}

expect {
    input = List.concat(List.repeat(0, 15), [1, 1023, 2, 1023, 4])
    match Well.from_rows(input) {
        Err(_) => Bool.False
        Ok(board) => {
            cleared = Well.clear_full(board)
            cleared.rows == [16, 18] and Well.row_masks(cleared.board) == List.concat(List.repeat(0, 17), [1, 2, 4]) and
            Well.row_masks(board) == input and List.len(Well.clear_full(cleared.board).rows) == 0
        }
    }
}

expect {
    input = List.concat(List.repeat(0, 19), [3])
    match Well.from_rows(input) {
        Err(_) => Bool.False
        Ok(board) => {
            cleared = Well.clear_full(board)
            List.len(cleared.rows) == 0 and Well.row_masks(cleared.board) == input
        }
    }
}

expect match Well.from_rows(List.repeat(1023, 20)) {
    Err(_) => Bool.False
    Ok(board) => {
        cleared = Well.clear_full(board)
        cleared.rows == List.map_with_index(List.repeat(0.U64, 20), |_, i| i) and
        Well.row_masks(cleared.board) == List.repeat(0, 20)
    }
}

# The O spawn footprint occupies columns 1 and 2 at x=0.
expect match Well.from_rows(List.concat(List.repeat(0, 19), [1017])) {
    Err(_) => Bool.False
    Ok(board) => match Well.hard_drop(board, PieceCells.Kind.O, PieceCells.Facing.Spawn, 0, 0) {
        Err(_) => Bool.False
        Ok(landing) => {
            cleared = Well.clear_full(landing.board)
            landing.y == 18 and Well.row_masks(landing.board) == List.concat(List.repeat(0, 18), [6, 1023]) and
            cleared.rows == [19] and Well.row_masks(cleared.board) == List.concat(List.repeat(0, 19), [6])
        }
    }
}

piece_name : PieceCells.Kind -> Str
piece_name = |kind| match kind {
    PieceCells.Kind.I => "I"
    PieceCells.Kind.J => "J"
    PieceCells.Kind.L => "L"
    PieceCells.Kind.O => "O"
    PieceCells.Kind.S => "S"
    PieceCells.Kind.T => "T"
    PieceCells.Kind.Z => "Z"
}

expect {
    bag = Bag.draw(0)
    List.map(bag.pieces, piece_name) == ["T", "Z", "I", "J", "L", "O", "S"] and bag.next_seed == 1105902161
}

expect {
    seeds = List.concat(List.map_with_index(List.repeat(0.U64, 64), |_, i| i), [18_446_744_073_709_551_615])
    List.all(seeds, |seed| {
        bag = Bag.draw(seed)
        next = Bag.draw(bag.next_seed)
        full_bag(bag.pieces) and full_bag(next.pieces) and bag.next_seed > 0 and bag.next_seed < 2147483647
    })
}

full_bag : List(PieceCells.Kind) -> Bool
full_bag = |pieces| {
    names = List.map(pieces, piece_name)
    List.len(names) == 7 and List.all(["I", "J", "L", "O", "S", "T", "Z"], |name| List.any(names, |actual| actual == name))
}

expect {
    original = Game.new(0)
    match Game.drop(original, PieceCells.Facing.Spawn, 0) {
        Ok(turn) => piece_name(original.current) == "T" and piece_name(turn.state.current) == "Z" and
            turn.landing_row == 18 and turn.distance == 18 and List.len(turn.cleared) == 0 and
            Well.row_masks(turn.state.board) == List.concat(List.repeat(0, 18), [2, 7]) and
            Well.row_masks(original.board) == List.repeat(0, 20)
        Err(_) => Bool.False
    }
}

expect match Well.from_rows(List.concat(List.repeat(0, 19), [1016])) {
    Err(_) => Bool.False
    Ok(board) => match Game.drop(Game.start_on(0, board), PieceCells.Facing.Spawn, 0) {
        Err(_) => Bool.False
        Ok(turn) => turn.cleared == [19] and piece_name(turn.state.current) == "Z" and
            Well.row_masks(turn.state.board) == List.concat(List.repeat(0, 19), [2])
    }
}

expect match Well.from_rows(List.concat([16], List.repeat(0, 19))) {
    Err(_) => Bool.False
    Ok(board) => {
        state = Game.start_on(0, board)
        match Game.drop(state, PieceCells.Facing.Spawn, 0) {
            Err(Game.Failure.GameOver) => state.topped_out and Well.row_masks(state.board) == Well.row_masks(board)
            _ => Bool.False
        }
    }
}

expect {
    original = Game.new(0)
    match (Game.drop(original, PieceCells.Facing.Spawn, 9), Game.drop(original, PieceCells.Facing.Spawn, 0)) {
        (Err(Game.Failure.InvalidDrop), Ok(turn)) =>
            !original.topped_out and piece_name(turn.state.current) == "Z" and List.len(turn.state.queue) == 5
        _ => Bool.False
    }
}

drop_at : U64 -> Replay.Move
drop_at = |column| { column, facing: PieceCells.Facing.Spawn }

expect match Replay.play(0, [drop_at(0), drop_at(4)]) {
    Err(_) => Bool.False
    Ok(proof) => List.map(proof.turns, |turn| turn.landed) == [18, 18] and
        List.map(proof.turns, |turn| turn.distance) == [18, 18] and
        List.all(proof.turns, |turn| List.len(turn.cleared) == 0) and
        Well.row_masks(proof.final.board) == List.concat(List.repeat(0, 18), [50, 103]) and
        piece_name(proof.final.current) == "I"
}

expect match Replay.play(0, [drop_at(0), drop_at(9), drop_at(4)]) {
    Err(Replay.Failure.InvalidAt({ index, reason: Game.Failure.InvalidDrop })) => index == 1
    _ => Bool.False
}

expect match (Replay.play(0, []), Replay.play(0, List.repeat(drop_at(0), 257))) {
    (Ok(empty), Err(Replay.Failure.TooManyMoves)) =>
        List.len(empty.turns) == 0 and Well.row_masks(empty.final.board) == List.repeat(0, 20)
    _ => Bool.False
}

expect match Score.evaluate(0, [drop_at(0), drop_at(4)]) {
    Ok(total) => total.points == 72 and total.lines == 0 and total.turns == 2
    Err(_) => Bool.False
}

expect {
    last : Replay.Move
    last = { facing: PieceCells.Facing.Reverse, column: 7 }
    match Score.evaluate(0, [drop_at(0), drop_at(2), drop_at(5), last]) {
        Ok(total) => total.points == 242 and total.lines == 1 and total.turns == 4
        Err(_) => Bool.False
    }
}

expect match (Score.evaluate(0, []), Score.evaluate(0, [drop_at(0), drop_at(9)])) {
    (Ok(empty), Err(Replay.Failure.InvalidAt({ index, reason: Game.Failure.InvalidDrop }))) =>
        empty.points == 0 and empty.lines == 0 and empty.turns == 0 and index == 1
    _ => Bool.False
}

preview_id : PieceCells.Kind -> U64
preview_id = |piece| match piece {
    PieceCells.Kind.I => 0
    PieceCells.Kind.J => 1
    PieceCells.Kind.L => 2
    PieceCells.Kind.O => 3
    PieceCells.Kind.S => 4
    PieceCells.Kind.T => 5
    PieceCells.Kind.Z => 6
}

expect {
    state = Game.new(42)
    expected = List.map(List.take_first(List.drop_first(Bag.draw(42).pieces, 1), 3), preview_id)
    actual = List.map(Game.next_three(state), preview_id)
    match Game.drop(state, PieceCells.Facing.Spawn, 0) {
        Ok(turn) => actual == expected and List.len(actual) == 3 and List.get(actual, 0) == Ok(preview_id(turn.state.current))
        Err(_) => Bool.False
    }
}

expect {
    model = Game.new(42)
    edge : Game.State
    edge = { ..model, queue: [PieceCells.Kind.O], seed: 55 }
    out : Game.State
    out = { ..edge, topped_out: Bool.True }
    expected = List.prepend(List.map(List.take_first(Bag.draw(55).pieces, 2), preview_id), 3)
    List.map(Game.next_three(edge), preview_id) == expected and List.len(Game.next_three(out)) == 0
}

clear_moves : List(Replay.Move)
clear_moves = [drop_at(0), drop_at(2), drop_at(5), { facing: PieceCells.Facing.Reverse, column: 7 }]

expect match Score.audit(0, clear_moves) {
    Ok(result) => result.summary.points == 242 and result.summary.lines == 1 and result.summary.turns == 4 and
        result.drop_points == 142 and result.clear_points == 100 and result.singles == 1 and
        result.doubles == 0 and result.triples == 0 and result.quads == 0 and result.best_clear_streak == 1
    Err(_) => Bool.False
}

expect match Score.audit(0, [drop_at(0), drop_at(4)]) {
    Ok(result) => result.drop_points == 72 and result.clear_points == 0 and result.summary.points == 72 and
        result.singles == 0 and result.doubles == 0 and result.triples == 0 and result.quads == 0 and
        result.best_clear_streak == 0
    Err(_) => Bool.False
}

expect match Score.audit(0, []) {
    Ok(result) => result.drop_points == 0 and result.clear_points == 0 and result.summary.lines == 0 and result.summary.turns == 0
    Err(_) => Bool.False
}

expect match (Score.audit(0, [drop_at(0), drop_at(9)]), Score.audit(0, List.repeat(drop_at(0), 257))) {
    (Err(Replay.Failure.InvalidAt({ index, reason: Game.Failure.InvalidDrop })), Err(Replay.Failure.TooManyMoves)) => index == 1
    _ => Bool.False
}

expect match (Score.audit(0, clear_moves), Score.evaluate(0, clear_moves)) {
    (Ok(audit), Ok(ordinary)) => audit.summary.points == ordinary.points and
        audit.summary.lines == ordinary.lines and audit.summary.turns == ordinary.turns and
        audit.drop_points + audit.clear_points == audit.summary.points
    _ => Bool.False
}
