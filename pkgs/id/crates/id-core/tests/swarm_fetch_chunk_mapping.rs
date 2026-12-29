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
    for offset in [
        0,
        1,
        CHUNK_BYTES - 1,
        CHUNK_BYTES,
        CHUNK_BYTES + 1,
        u64::MAX,
    ] {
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

#[test]
fn chunk_intervals_match_enumerated_bytes_at_boundaries() {
    for boundary in [0, CHUNK_BYTES, CHUNK_GROUP_BYTES, u64::MAX] {
        for start in boundary.saturating_sub(3)..=boundary {
            for end in start..=boundary.saturating_add(3) {
                let mapped = byte_range_to_chunks(ByteRange::new(start, end));
                let touched: std::collections::BTreeSet<_> =
                    (start..end).map(|offset| offset / CHUNK_BYTES).collect();
                match (touched.first(), touched.last()) {
                    (Some(first), Some(last)) => {
                        assert_eq!(mapped, (*first, *last + 1), "range {start}..{end}");
                    }
                    _ => assert_eq!(mapped.0, mapped.1, "range {start}..{end}"),
                }
            }
        }
    }
}
