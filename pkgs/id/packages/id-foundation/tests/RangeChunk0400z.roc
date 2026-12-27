import foundation.ByteRange
import foundation.ChunkPlan

RangeChunk0400z := {}.{}

# Empty and degenerate byte ranges: zero-length spans never overlap or contain offsets.
expect match ByteRange.init(12, 12) {
    Ok(empty) =>
        ByteRange.length(empty) == 0
            and ByteRange.is_empty(empty)
            and !ByteRange.contains_offset(empty, 12)
            and !ByteRange.overlaps(empty, ByteRange.from_length(0, 64))
            and ByteRange.intersect(empty, ByteRange.from_length(0, 64)) == Err(Disjoint)
            and ByteRange.split_at(empty, 12) == Ok({ left: empty, right: empty })
            and ByteRange.split_at(empty, 13) == Err(OutOfBounds)
    Err(_) => Bool.False
}

# Clamping past total_bytes collapses cleanly to an empty range at total_bytes.
expect {
    past = ByteRange.from_length(100, 50)
    clamped_past = ByteRange.clamp_to_total(past, 64)
    straddling = ByteRange.from_length(50, 30)
    clamped_mid = ByteRange.clamp_to_total(straddling, 64)
    clamped_past == { start: 64, end: 64 }
        and ByteRange.is_empty(clamped_past)
        and clamped_mid == { start: 50, end: 64 }
        and ByteRange.length(clamped_mid) == 14
}

# Split round-trip preserves total byte length and disjointness at both endpoints.
expect match ByteRange.init(8, 32) {
    Ok(span) => match (
        ByteRange.split_at(span, 8),
        ByteRange.split_at(span, 20),
        ByteRange.split_at(span, 32),
        ByteRange.split_at(span, 7),
        ByteRange.split_at(span, 33),
    ) {
        (Ok(at_start), Ok(at_mid), Ok(at_end), Err(OutOfBounds), Err(OutOfBounds)) =>
            ByteRange.is_empty(at_start.left)
                and ByteRange.length(at_start.right) == 24
                and ByteRange.length(at_mid.left) + ByteRange.length(at_mid.right) == ByteRange.length(span)
                and !ByteRange.overlaps(at_mid.left, at_mid.right)
                and ByteRange.length(at_end.left) == 24
                and ByteRange.is_empty(at_end.right)
        _ => Bool.False
    }
    Err(_) => Bool.False
}

# ChunkPlan exact-multiple vs ragged-tail bounds, offset lookup, and saturating completion.
expect match (ChunkPlan.init(32, 8), ChunkPlan.init(35, 8), ChunkPlan.init(1, 64)) {
    (Ok(exact), Ok(ragged), Ok(single)) =>
        ChunkPlan.chunk_count(exact) == 4
            and ChunkPlan.chunk_bounds(exact, 3) == Ok({ start: 24, end: 32, len: 8 })
            and ChunkPlan.chunk_bounds(exact, 4) == Err(OutOfBounds)
            and ChunkPlan.chunk_count(ragged) == 5
            and ChunkPlan.chunk_bounds(ragged, 4) == Ok({ start: 32, end: 35, len: 3 })
            and ChunkPlan.chunk_index_for_offset(ragged, 31) == Ok(3)
            and ChunkPlan.chunk_index_for_offset(ragged, 32) == Ok(4)
            and ChunkPlan.chunk_index_for_offset(ragged, 34) == Ok(4)
            and ChunkPlan.chunk_index_for_offset(ragged, 35) == Err(OutOfBounds)
            and ChunkPlan.remaining_after(ragged, 4) == 3
            and ChunkPlan.remaining_after(ragged, 5) == 0
            and ChunkPlan.remaining_after(ragged, 99) == 0
            and !ChunkPlan.is_complete(ragged, 4)
            and ChunkPlan.is_complete(ragged, 5)
            and ChunkPlan.chunk_count(single) == 1
            and ChunkPlan.chunk_bounds(single, 0) == Ok({ start: 0, end: 1, len: 1 })
    _ => Bool.False
}
