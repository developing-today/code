import spatial.GridLine
import spatial.Visibility

VisibilityBlockerConsumer := {}.{}

at : U64, U64 -> GridLine.Cell
at = |x, y| { x, y }

bounds = { columns: 5, rows: 5 }

expect {
    same_ends = |cell| cell.y == 0 and (cell.x == 0 or cell.x == 4)
    two_walls = |cell| cell.y == 0 and (cell.x == 2 or cell.x == 3)
    match (
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 5, same_ends),
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 5, two_walls),
        Visibility.inspect(bounds, at(0, 0), at(0, 0), 1, |_| Bool.True),
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 4, |_| Bool.False),
    ) {
        (Ok(Visibility.Hit.Clear), Ok(Visibility.Hit.BlockedAt(blocker)), Ok(Visibility.Hit.Clear), Err(GridLine.Failure.OverCellBudget)) =>
            blocker.x == 2 and blocker.y == 0
        _ => Bool.False
    }
}

expect {
    both = |cell| (cell.x == 0 and cell.y == 1) or (cell.x == 1 and cell.y == 0)
    match Visibility.inspect(bounds, at(0, 0), at(1, 1), 2, both) {
        Ok(Visibility.Hit.CornerBlocked(a, b)) => a.x == 0 and a.y == 1 and b.x == 1 and b.y == 0
        _ => Bool.False
    }
}

expect {
    fixture : GridLine.Cell -> Bool
    fixture = |p| (3 * p.x + 2 * p.y) % 5 == 1
    match (
        Visibility.inspect(bounds, at(0, 0), at(4, 4), 5, fixture),
        Visibility.clear(bounds, at(0, 0), at(4, 4), 5, fixture),
    ) {
        (Ok(Visibility.Hit.Clear), Ok(Bool.True)) => Bool.True
        (Ok(Visibility.Hit.BlockedAt(_)), Ok(Bool.False)) => Bool.True
        (Ok(Visibility.Hit.CornerBlocked(_, _)), Ok(Bool.False)) => Bool.True
        _ => Bool.False
    }
}

expect {
    ray_bounds = { columns: 4, rows: 4 }
    origin = { x: 0, y: 0 }
    end_cell = { x: 3, y: 0 }
    match (
        Visibility.visible_prefix(ray_bounds, origin, end_cell, 4, |tile| tile.x == 2),
        Visibility.visible_prefix(ray_bounds, origin, end_cell, 4, |tile| tile.x == 3),
        Visibility.visible_prefix(ray_bounds, origin, { x: 2, y: 2 }, 3, |tile| tile.x + tile.y == 1),
        Visibility.visible_prefix(ray_bounds, origin, end_cell, 3, |_| crash "trace budget comes first"),
    ) {
        (Ok(blocked), Ok(clear_ray), Ok(corner), Err(_)) => match (blocked.hit, clear_ray.hit, corner.hit) {
            (Visibility.Hit.BlockedAt(tile), Visibility.Hit.Clear, Visibility.Hit.CornerBlocked(_, _)) =>
                tile.x == 2 and List.map(blocked.cells, |cell| cell.x) == [0, 1]
                and List.map(clear_ray.cells, |cell| cell.x) == [0, 1, 2, 3]
                and List.map(corner.cells, |cell| (cell.x, cell.y)) == [(0, 0)]
            _ => Bool.False
        }
        _ => Bool.False
    }
}

## Stable comparison data for hit reports; endpoint order matters for shoulders.
prefix_hit_key : Visibility.Hit -> (U64, U64, U64, U64, U64)
prefix_hit_key = |hit| match hit {
    Visibility.Hit.Clear => (0, 0, 0, 0, 0)
    Visibility.Hit.BlockedAt(cell) => (1, cell.x, cell.y, 0, 0)
    Visibility.Hit.CornerBlocked(a, b) => (2, a.x, a.y, b.x, b.y)
}

prefix_oracle : GridLine.Cell, GridLine.Cell, U64 -> Bool
prefix_oracle = |start, finish, pattern| {
    board = { columns: 3, rows: 3 }
    opaque = |cell| {
        position = cell.y * 3 + cell.x
        (pattern / (U64.shl_wrap(1, U64.to_u8_wrap(position)))) % 2 == 1
    }
    match (
        GridLine.trace(board, start, finish, 3),
        Visibility.inspect(board, start, finish, 3, opaque),
        Visibility.visible_prefix(board, start, finish, 3, opaque),
    ) {
        (Ok(trace), Ok(hit), Ok(prefix)) => {
            count = List.len(prefix.cells)
            coords = |cells| List.map(cells, |cell| (cell.x, cell.y))
            prefix_hit_key(hit) == prefix_hit_key(prefix.hit) and count > 0
                and coords(prefix.cells) == coords(List.take_first(trace, count))
                and match hit {
                    Visibility.Hit.Clear => count == List.len(trace)
                    Visibility.Hit.BlockedAt(cell) => match List.get(trace, count) {
                        Ok(next) => next.x == cell.x and next.y == cell.y
                        Err(_) => Bool.False
                    }
                    Visibility.Hit.CornerBlocked(a, b) => match (List.get(trace, count - 1), List.get(trace, count)) {
                        (Ok(previous), Ok(next)) =>
                            a.x == previous.x and a.y == next.y and b.x == next.x and b.y == previous.y
                        _ => Bool.False
                    }
                }
        }
        _ => Bool.False
    }
}

expect {
    points = List.map_with_index(List.repeat(Bool.True, 9), |_, index| at(index % 3, index / 3))
    List.all([0.U64, 10, 56, 146, 341, 511], |pattern|
        List.all(points, |start| List.all(points, |finish| prefix_oracle(start, finish, pattern))))
}

## At the same interior step, a two-shoulder pinch takes precedence.
## Opening one shoulder exposes the opaque interior cell as the blocker.
expect {
    blocked_step = |cell| (cell.x == 1 and cell.y == 2) or (cell.x == 2 and cell.y == 2)
    pinched_step = |cell| blocked_step(cell) or (cell.x == 2 and cell.y == 1)
    origin = at(0, 0)
    finish = at(3, 3)
    match (
        Visibility.visible_prefix(bounds, origin, finish, 4, pinched_step),
        Visibility.visible_prefix(bounds, origin, finish, 4, blocked_step),
    ) {
        (Ok(pinched), Ok(interior)) =>
            prefix_hit_key(pinched.hit) == (2, 1, 2, 2, 1)
            and prefix_hit_key(interior.hit) == (1, 2, 2, 0, 0)
            and List.map(pinched.cells, |cell| (cell.x, cell.y)) == [(0, 0), (1, 1)]
            and List.map(interior.cells, |cell| (cell.x, cell.y)) == [(0, 0), (1, 1)]
        _ => Bool.False
    }
}
