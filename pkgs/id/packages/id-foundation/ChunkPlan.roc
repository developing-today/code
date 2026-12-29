## Pure deterministic fixed-size chunking planner portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Computes ceiling chunk counts, exact half-open `[start, end)` bounds for each chunk (including ragged tail chunks), offset-to-chunk lookup, and underflow-free remaining bytes.
ChunkPlan := {}.{
    State : {
        total_bytes : U64,
        chunk_size : U64,
    }

    ChunkBounds : {
        start : U64,
        end : U64,
        len : U64,
    }

    ## Create a chunk plan for `total_bytes` split into chunks of `chunk_size` bytes (`chunk_size > 0`).
    init : U64, U64 -> Try(State, [InvalidChunkSize])
    init = |total_bytes, chunk_size| {
        if chunk_size == 0 {
            Err(InvalidChunkSize)
        } else {
            Ok({
                total_bytes: total_bytes,
                chunk_size: chunk_size,
            })
        }
    }

    ## Total number of chunks needed (`0` when `total_bytes == 0`).
    chunk_count : State -> U64
    chunk_count = |plan| {
        if plan.total_bytes == 0 {
            0
        } else {
            ((plan.total_bytes - 1) // plan.chunk_size) + 1
        }
    }

    ## Half-open byte bounds `{ start, end, len }` for 0-based chunk `index`, or `Err(OutOfBounds)`.
    chunk_bounds : State, U64 -> Try(ChunkBounds, [OutOfBounds])
    chunk_bounds = |plan, index| {
        if index >= chunk_count(plan) {
            Err(OutOfBounds)
        } else {
            start = index * plan.chunk_size
            raw_end = start + plan.chunk_size
            end = if raw_end > plan.total_bytes { plan.total_bytes } else { raw_end }
            Ok({
                start: start,
                end: end,
                len: end - start,
            })
        }
    }

    ## 0-based chunk index containing byte `offset`, or `Err(OutOfBounds)`.
    chunk_index_for_offset : State, U64 -> Try(U64, [OutOfBounds])
    chunk_index_for_offset = |plan, offset| {
        if offset >= plan.total_bytes {
            Err(OutOfBounds)
        } else {
            Ok(offset // plan.chunk_size)
        }
    }

    ## Remaining bytes after `completed_chunks` have finished (saturates at `0`).
    remaining_after : State, U64 -> U64
    remaining_after = |plan, completed_chunks| {
        covered = completed_chunks * plan.chunk_size
        if covered >= plan.total_bytes {
            0
        } else {
            plan.total_bytes - covered
        }
    }

    ## True once `completed_chunks` covers all chunks in `plan`.
    is_complete : State, U64 -> Bool
    is_complete = |plan, completed_chunks| completed_chunks >= chunk_count(plan)
}

expect ChunkPlan.init(100, 0) == Err(InvalidChunkSize)
expect {
    match ChunkPlan.init(0, 64) {
        Ok(empty) =>
            ChunkPlan.chunk_count(empty) == 0
                and ChunkPlan.chunk_bounds(empty, 0) == Err(OutOfBounds)
                and ChunkPlan.chunk_index_for_offset(empty, 0) == Err(OutOfBounds)
                and ChunkPlan.remaining_after(empty, 0) == 0
                and ChunkPlan.is_complete(empty, 0) == Bool.True
        Err(_) => Bool.False
    }
}
expect {
    match ChunkPlan.init(25, 10) {
        Ok(plan) =>
            ChunkPlan.chunk_count(plan) == 3
                and ChunkPlan.chunk_bounds(plan, 0) == Ok({ start: 0, end: 10, len: 10 })
                and ChunkPlan.chunk_bounds(plan, 1) == Ok({ start: 10, end: 20, len: 10 })
                and ChunkPlan.chunk_bounds(plan, 2) == Ok({ start: 20, end: 25, len: 5 })
                and ChunkPlan.chunk_bounds(plan, 3) == Err(OutOfBounds)
                and ChunkPlan.chunk_index_for_offset(plan, 0) == Ok(0)
                and ChunkPlan.chunk_index_for_offset(plan, 19) == Ok(1)
                and ChunkPlan.chunk_index_for_offset(plan, 24) == Ok(2)
                and ChunkPlan.chunk_index_for_offset(plan, 25) == Err(OutOfBounds)
                and ChunkPlan.remaining_after(plan, 2) == 5
                and ChunkPlan.remaining_after(plan, 3) == 0
                and ChunkPlan.is_complete(plan, 2) == Bool.False
                and ChunkPlan.is_complete(plan, 3) == Bool.True
        Err(_) => Bool.False
    }
}
