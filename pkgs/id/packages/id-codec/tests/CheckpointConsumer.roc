import codec.FrameDelta
import codec.Rle

CheckpointConsumer := {}.{}

expect {
    checkpoint = List.repeat(0.U8, 16)
    changed = List.append(List.take_first(checkpoint, 15), 42)
    match (Rle.encode(checkpoint, 16), FrameDelta.measure_between(checkpoint, changed, 16)) {
        (Ok(runs), Ok(measured)) => match (measured.smaller, Rle.decode(runs, 16),
            FrameDelta.encode_between(checkpoint, changed, 16)) {
            (FrameDelta.Storage.Sparse, Ok(base), Ok(wire)) =>
                List.len(runs) == 1 and measured.sparse_bytes == List.len(wire)
                and match (
                    FrameDelta.decode_and_apply(base, wire, 16),
                    FrameDelta.decode_and_apply(List.take_first(base, 15), wire, 16),
                ) {
                    (Ok(restored), Err(FrameDelta.Failure.LengthMismatch)) => restored == changed
                    _ => Bool.False
                }
            _ => Bool.False
        }
        _ => Bool.False
    }
}
