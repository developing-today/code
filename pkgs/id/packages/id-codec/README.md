# ID codec helpers

`Rle.encode(bytes, max_bytes)` coalesces consecutive identical bytes into
`{ value, count }` records. `Rle.decode(runs, max_bytes)` restores the
original byte list. Both enforce the caller's uncompressed byte budget and
a 65,536-byte SDK ceiling; decoding checks run lengths before allocating
output, with no partial result on refusal. Counts must be positive.
Adjacent equal input runs decode normally; encoding produces one run for
each maximal sequence of equal bytes. Empty data is valid at budget zero.

This is an in-memory representation, not a wire format. RLE is useful for
repeated tile values; storing the run records can cost more for varied input.
There are no host calls or external dependencies.
