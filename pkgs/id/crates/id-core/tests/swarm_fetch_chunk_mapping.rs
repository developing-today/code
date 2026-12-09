#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::swarm::{ByteRange, CHUNK_GROUP_BYTES};
use id_core::swarm_fetch::{CHUNK_BYTES, byte_range_to_chunks};

#[test]
fn byte_range_to_chunks_maps_aligned_and_partial_ranges() {
    assert_eq!(CHUNK_BYTES, 1024);
    assert_eq!(byte_range_to_chunks(ByteRange::new(0, 0)), (0, 0));
    assert_eq!(byte_range_to_chunks(ByteRange::new(0, 1)), (0, 1));
    assert_eq!(
        byte_range_to_chunks(ByteRange::new(0, CHUNK_BYTES)),
        (0, 1)
    );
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
