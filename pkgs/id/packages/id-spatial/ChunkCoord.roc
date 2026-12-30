## Pure 2D integer tile-to-chunk coordinate mapping with Euclidean floor division.
# ABI boundary: pure Roc 2D integer tile-to-chunk coordinate module; defines no
# host FFI exports, ABI shims, or platform bindings. Audited against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
ChunkCoord := {}.{
    Chunk : {
        cx : I64,
        cy : I64,
    }

    Local : {
        lx : U64,
        ly : U64,
    }

    Tile : {
        tx : I64,
        ty : I64,
    }

    ## Euclidean floor division of signed `coord` by positive `size`.
    floor_div : I64, U64 -> Try(I64, [InvalidChunkSize])
    floor_div = |coord, size| {
        if size == 0 {
            Err(InvalidChunkSize)
        } else {
            s = U64.to_i64_wrap(size)
            q = coord / s
            r = coord % s
            if r < 0 {
                Ok(q - 1)
            } else {
                Ok(q)
            }
        }
    }

    ## Euclidean remainder of signed `coord` modulo positive `size`, always in `0..size`.
    floor_mod : I64, U64 -> Try(U64, [InvalidChunkSize])
    floor_mod = |coord, size| {
        if size == 0 {
            Err(InvalidChunkSize)
        } else {
            s = U64.to_i64_wrap(size)
            r = coord % s
            adjusted = if r < 0 { r + s } else { r }
            Ok(I64.to_u64_wrap(adjusted))
        }
    }

    ## Map world tile `(tx, ty)` to its containing chunk coordinate for square `chunk_size`.
    tile_to_chunk : I64, I64, U64 -> Try(Chunk, [InvalidChunkSize])
    tile_to_chunk = |tx, ty, chunk_size| {
        match floor_div(tx, chunk_size) {
            Err(e) => Err(e)
            Ok(cx) => match floor_div(ty, chunk_size) {
                Err(e) => Err(e)
                Ok(cy) => Ok({ cx: cx, cy: cy })
            }
        }
    }

    ## Map world tile `(tx, ty)` to its intra-chunk local offset `(lx, ly)` in `0..chunk_size`.
    tile_to_local : I64, I64, U64 -> Try(Local, [InvalidChunkSize])
    tile_to_local = |tx, ty, chunk_size| {
        match floor_mod(tx, chunk_size) {
            Err(e) => Err(e)
            Ok(lx) => match floor_mod(ty, chunk_size) {
                Err(e) => Err(e)
                Ok(ly) => Ok({ lx: lx, ly: ly })
            }
        }
    }

    ## Top-left world tile coordinate of `chunk` for square `chunk_size`.
    chunk_origin : Chunk, U64 -> Try(Tile, [InvalidChunkSize])
    chunk_origin = |chunk, chunk_size| {
        if chunk_size == 0 {
            Err(InvalidChunkSize)
        } else {
            s = U64.to_i64_wrap(chunk_size)
            Ok({ tx: chunk.cx * s, ty: chunk.cy * s })
        }
    }

    ## Row-major flat index `ly * chunk_size + lx` inside a square chunk.
    local_index : Local, U64 -> Try(U64, [InvalidChunkSize, OutOfBounds])
    local_index = |local, chunk_size| {
        if chunk_size == 0 {
            Err(InvalidChunkSize)
        } else if local.lx >= chunk_size or local.ly >= chunk_size {
            Err(OutOfBounds)
        } else {
            Ok(local.ly * chunk_size + local.lx)
        }
    }
}

expect ChunkCoord.floor_div(0, 16) == Ok(0)
expect ChunkCoord.floor_div(15, 16) == Ok(0)
expect ChunkCoord.floor_div(16, 16) == Ok(1)
expect ChunkCoord.floor_div(-1, 16) == Ok(-1)
expect ChunkCoord.floor_div(-16, 16) == Ok(-1)
expect ChunkCoord.floor_div(-17, 16) == Ok(-2)
expect ChunkCoord.floor_div(5, 0) == Err(InvalidChunkSize)
expect ChunkCoord.floor_mod(-1, 16) == Ok(15)
expect ChunkCoord.floor_mod(-16, 16) == Ok(0)
expect ChunkCoord.floor_mod(-17, 16) == Ok(15)
expect ChunkCoord.tile_to_chunk(-1, 16, 16) == Ok({ cx: -1, cy: 1 })
expect ChunkCoord.tile_to_local(-1, 16, 16) == Ok({ lx: 15, ly: 0 })
expect ChunkCoord.chunk_origin({ cx: -1, cy: 2 }, 16) == Ok({ tx: -16, ty: 32 })
expect ChunkCoord.local_index({ lx: 3, ly: 2 }, 16) == Ok(35)
expect ChunkCoord.local_index({ lx: 16, ly: 0 }, 16) == Err(OutOfBounds)
