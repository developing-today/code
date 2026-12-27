## Pure deterministic resumable chunk-transfer progress tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks exact byte and chunk totals with tail-chunk handling and integer basis-point (`0..10000`) completion percentage.
ChunkProgress := {}.{
    State : {
        total_bytes : U64,
        chunk_bytes : U64,
        total_chunks : U64,
        completed_chunks : U64,
        completed_bytes : U64,
    }

    ## Initialize a transfer of `total_bytes` split into chunks of `chunk_bytes` (`chunk_bytes > 0`).
    init : U64, U64 -> Try(State, [InvalidChunkSize])
    init = |total_bytes, chunk_bytes| {
        if chunk_bytes == 0 {
            Err(InvalidChunkSize)
        } else {
            total_chunks = if total_bytes == 0 {
                0
            } else {
                ((total_bytes - 1) // chunk_bytes) + 1
            }
            Ok({
                total_bytes: total_bytes,
                chunk_bytes: chunk_bytes,
                total_chunks: total_chunks,
                completed_chunks: 0,
                completed_bytes: 0,
            })
        }
    }

    ## True when all chunks have been received.
    is_complete : State -> Bool
    is_complete = |state| state.completed_chunks >= state.total_chunks

    ## Number of chunks still remaining.
    remaining_chunks : State -> U64
    remaining_chunks = |state| {
        if state.total_chunks >= state.completed_chunks {
            state.total_chunks - state.completed_chunks
        } else {
            0
        }
    }

    ## Number of bytes still remaining.
    remaining_bytes : State -> U64
    remaining_bytes = |state| {
        if state.total_bytes >= state.completed_bytes {
            state.total_bytes - state.completed_bytes
        } else {
            0
        }
    }

    ## Record `count` newly completed chunks, capping bytes accurately at `total_bytes` for the tail chunk.
    record_chunks : State, U64 -> Try(State, [TooManyChunks])
    record_chunks = |state, count| {
        next_chunks = state.completed_chunks + count
        if next_chunks > state.total_chunks {
            Err(TooManyChunks)
        } else {
            raw_bytes = next_chunks * state.chunk_bytes
            next_bytes = if raw_bytes > state.total_bytes { state.total_bytes } else { raw_bytes }
            Ok({
                total_bytes: state.total_bytes,
                chunk_bytes: state.chunk_bytes,
                total_chunks: state.total_chunks,
                completed_chunks: next_chunks,
                completed_bytes: next_bytes,
            })
        }
    }

    ## Integer completion progress in basis points (`0..10000`, where `10000` is `100.00%`).
    percent_bps : State -> U64
    percent_bps = |state| {
        if state.total_bytes == 0 {
            10000
        } else {
            (state.completed_bytes * 10000) // state.total_bytes
        }
    }
}

expect ChunkProgress.init(1024, 0) == Err(InvalidChunkSize)
expect {
    match ChunkProgress.init(0, 512) {
        Ok(empty_tx) => {
            ChunkProgress.is_complete(empty_tx) == Bool.True
                and ChunkProgress.percent_bps(empty_tx) == 10000
                and ChunkProgress.remaining_chunks(empty_tx) == 0
        }
        Err(_) => Bool.False
    }
}
expect {
    match ChunkProgress.init(1000, 400) {
        Ok(s0) => {
            match ChunkProgress.record_chunks(s0, 2) {
                Ok(s2) => {
                    match ChunkProgress.record_chunks(s2, 1) {
                        Ok(s3) => {
                            s0.total_chunks == 3
                                and s2.completed_bytes == 800
                                and ChunkProgress.remaining_bytes(s2) == 200
                                and ChunkProgress.remaining_chunks(s2) == 1
                                and ChunkProgress.percent_bps(s2) == 8000
                                and ChunkProgress.is_complete(s2) == Bool.False
                                and s3.completed_bytes == 1000
                                and ChunkProgress.is_complete(s3) == Bool.True
                                and ChunkProgress.percent_bps(s3) == 10000
                                and ChunkProgress.record_chunks(s3, 1) == Err(TooManyChunks)
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
