# Strictly additive id-spatial ChunkCoord and GridLine invariant tests (Refs #5199).
import spatial.ChunkCoord
import spatial.GridLine

ChunkGrid0629z := {}.{}

coords : List(GridLine.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |cell| (cell.x, cell.y))

# ChunkCoord: Euclidean division/modulo identity and tile -> chunk/local -> tile round-trip.
expect {
    offsets : List(I64)
    offsets = [-33, -17, -16, -1, 0, 1, 15, 16, 33]
    List.all(offsets, |tx|
        match (
            ChunkCoord.tile_to_chunk(tx, -tx, 16),
            ChunkCoord.tile_to_local(tx, -tx, 16),
        ) {
            (Ok(chunk), Ok(local)) =>
                match (ChunkCoord.chunk_origin(chunk, 16), ChunkCoord.local_index(local, 16)) {
                    (Ok(origin), Ok(idx)) =>
                        origin.tx + U64.to_i64_wrap(local.lx) == tx
                            and origin.ty + U64.to_i64_wrap(local.ly) == -tx
                            and local.lx < 16
                            and local.ly < 16
                            and idx < 256
                    _ => Bool.False
                }
            _ => Bool.False
        }
    )
}

expect ChunkCoord.chunk_origin({ cx: 0, cy: 0 }, 0) == Err(InvalidChunkSize)
    and ChunkCoord.local_index({ lx: 0, ly: 0 }, 0) == Err(InvalidChunkSize)
    and ChunkCoord.local_index({ lx: 0, ly: 16 }, 16) == Err(OutOfBounds)

# GridLine: bounds validation, row-major index round-trip, boundary detection, and clamping.
expect {
    bounds = { columns: 5, rows: 4 }
    cell = { x: 3, y: 2 }
    GridLine.is_valid_bounds(bounds)
        and !GridLine.is_valid_bounds({ columns: 0, rows: 4 })
        and !GridLine.is_valid_bounds({ columns: 4097, rows: 1 })
        and GridLine.area(bounds) == 20
        and GridLine.contains(bounds, cell)
        and !GridLine.is_boundary(bounds, cell)
        and GridLine.is_boundary(bounds, { x: 4, y: 2 })
        and match (
            GridLine.to_index(bounds, cell),
            GridLine.from_index(bounds, 13),
            GridLine.from_index(bounds, 20),
            GridLine.clamp(bounds, { x: 99, y: 50 }),
        ) {
            (Ok(13), Ok({ x: 3, y: 2 }), Err(GridLine.Failure.Outside), Ok({ x: 4, y: 3 })) => Bool.True
            _ => Bool.False
        }
}

# GridLine: deterministic N/W/E/S neighbors4, row-major neighbors8, and adjacency metrics.
expect {
    bounds = { columns: 3, rows: 3 }
    center = { x: 1, y: 1 }
    corner = { x: 0, y: 0 }
    match (
        GridLine.neighbors4(bounds, corner),
        GridLine.neighbors4(bounds, center),
        GridLine.neighbors8(bounds, corner),
    ) {
        (Ok(edge), Ok(around), Ok(diagonal)) =>
            coords(edge) == [(1, 0), (0, 1)]
                and coords(around) == [(1, 0), (0, 1), (2, 1), (1, 2)]
                and coords(diagonal) == [(1, 0), (0, 1), (1, 1)]
        _ => Bool.False
    }
        and GridLine.is_adjacent(corner, center)
        and !GridLine.is_orthogonal_adjacent(corner, center)
        and GridLine.chebyshev_distance(corner, { x: 2, y: 1 }) == 2
        and GridLine.manhattan_distance(corner, { x: 2, y: 1 }) == 3
        and GridLine.cell_count(corner, { x: 2, y: 1 }) == 3
}

# GridLine: trace endpoint reversal symmetry and budget/bounds guards.
expect {
    bounds = { columns: 8, rows: 8 }
    a = { x: 1, y: 1 }
    z = { x: 6, y: 4 }
    match (
        GridLine.trace(bounds, a, z, 16),
        GridLine.trace(bounds, z, a, 16),
        GridLine.trace(bounds, a, z, 5),
        GridLine.trace({ columns: 0, rows: 8 }, a, z, 16),
    ) {
        (Ok(fwd), Ok(rev), Err(GridLine.Failure.OverCellBudget), Err(GridLine.Failure.InvalidBounds)) =>
            List.len(fwd) == 6 and coords(fwd) == List.fold(coords(rev), [], |acc, point| List.concat([point], acc))
        _ => Bool.False
    }
}
