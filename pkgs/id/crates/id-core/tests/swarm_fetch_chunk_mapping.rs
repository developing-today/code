#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::swarm::{ByteRange, CHUNK_GROUP_BYTES};
use id_core::swarm_fetch::{CHUNK_BYTES, byte_range_to_chunks};

#[test]
fn byte_range_to_chunks_maps_aligned_and_partial_ranges() {
    assert_eq!(CHUNK_BYTES, 1024);
    assert_eq!(byte_range_to_chunks(ByteRange::new(0, 0)), (0, 0));
    assert_eq!(byte_range_to_chunks(ByteRange::new(0, 1)), (0, 1));
    assert_eq!(byte_range_to_chunks(ByteRange::new(0, CHUNK_BYTES)), (0, 1));
    assert_eq!(
        byte_range_to_chunks(ByteRange::new(0, CHUNK_BYTES + 1)),
        (0, 2)
    );
    assert_eq!(
        byte_range_to_chunks(ByteRange::new(0, CHUNK_GROUP_BYTES)),
        (0, 16)
    );
    assert_eq!(
        byte_range_to_chunks(ByteRange::new(CHUNK_GROUP_BYTES, 2 * CHUNK_GROUP_BYTES + 5)),
        (16, 33)
    );
}

#[test]
fn empty_byte_range_never_selects_a_chunk() {
    for offset in [0, 1, CHUNK_BYTES - 1, CHUNK_BYTES, CHUNK_BYTES + 1, u64::MAX] {
        let first = offset / CHUNK_BYTES;
        assert_eq!(
            byte_range_to_chunks(ByteRange::new(offset, offset)),
            (first, first),
            "empty range at offset {offset}"
        );
    }
    assert_eq!(
        byte_range_to_chunks(ByteRange::new(u64::MAX - 1, u64::MAX)),
        (u64::MAX / CHUNK_BYTES, u64::MAX.div_ceil(CHUNK_BYTES))
    );
}
