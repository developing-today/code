//! VecDeque ring-buffer benchmark tests (issue #24936).
//! Oracles: std `VecDeque::as_slices` (two runs in logical order,
//! no element movement), std `VecDeque::make_contiguous` (in-place
//! rotation to a single run), and `Write::write_vectored` /
//! `IoSlice` semantics (gathered write of the runs in order).

use idp_provider::vecdeque_ring::{PushError, RingBuffer, benchmark_wrapped};
use std::io::Write;

/// Build the canonical wrapped ring: capacity 64, push 0..48,
/// pop 32, push 48..80 → logical contents 32..80 in runs 32 + 16.
fn wrapped() -> RingBuffer {
    let mut ring = RingBuffer::new(64);
    ring.push_slice(&(0u8..48).collect::<Vec<u8>>()).unwrap();
    assert_eq!(ring.pop_slice(32), (0u8..32).collect::<Vec<u8>>());
    ring.push_slice(&(48u8..80).collect::<Vec<u8>>()).unwrap();
    ring
}

#[test]
fn wrapped_buffer_slices_are_in_logical_order() {
    let ring = wrapped();
    assert!(ring.is_wrapped());
    let (head, tail) = ring.as_slices();
    assert_eq!(head, &(32u8..64).collect::<Vec<u8>>()[..]);
    assert_eq!(tail, &(64u8..80).collect::<Vec<u8>>()[..]);
    assert_eq!(ring.gather_vectored(), (32u8..80).collect::<Vec<u8>>());
}

#[test]
fn vectored_write_emits_logical_bytes_with_zero_shifts() {
    let mut ring = wrapped();
    let (bh, bt) = ring.as_slices();
    let before = (bh.to_vec(), bt.to_vec());
    let mut sink: Vec<u8> = Vec::new();
    let n = ring.write_vectored_to(&mut sink).unwrap();
    assert_eq!(n, 48);
    assert_eq!(sink, (32u8..80).collect::<Vec<u8>>());
    // No rotation happened: runs and head position are untouched.
    let (ah, at) = ring.as_slices();
    assert_eq!((ah.to_vec(), at.to_vec()), before);
    assert_eq!(ring.stats().elements_shifted, 0);
    assert_eq!(ring.stats().contiguous_calls, 0);
    assert_eq!(ring.stats().vectored_bytes, 48);
}

#[test]
fn vectored_write_handles_partial_writes() {
    // A sink that accepts at most 5 bytes per write_vectored call.
    struct Dribble(Vec<u8>);
    impl Write for Dribble {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let n = buf.len().min(5);
            self.0.extend_from_slice(&buf[..n]);
            Ok(n)
        }
        fn write_vectored(&mut self, bufs: &[std::io::IoSlice<'_>]) -> std::io::Result<usize> {
            let mut budget = 5usize;
            let mut done = 0usize;
            for b in bufs {
                if budget == 0 {
                    break;
                }
                let n = b.len().min(budget);
                self.0.extend_from_slice(&b[..n]);
                budget -= n;
                done += n;
            }
            Ok(done)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut ring = wrapped();
    let mut sink = Dribble(Vec::new());
    let n = ring.write_vectored_to(&mut sink).unwrap();
    assert_eq!(n, 48);
    assert_eq!(sink.0, (32u8..80).collect::<Vec<u8>>());
}

#[test]
fn make_contiguous_rotates_and_charges_smaller_run() {
    let mut ring = wrapped();
    // Runs are 32 and 16; the rotation moves the smaller run.
    assert_eq!(ring.predicted_rotation_shifts(), 16);
    let bytes = ring.make_contiguous().to_vec();
    assert_eq!(bytes, (32u8..80).collect::<Vec<u8>>());
    assert!(!ring.is_wrapped());
    assert_eq!(ring.stats().contiguous_calls, 1);
    assert_eq!(ring.stats().elements_shifted, 16);
    // A second call on a contiguous buffer moves nothing.
    assert_eq!(ring.predicted_rotation_shifts(), 0);
    ring.make_contiguous();
    assert_eq!(ring.stats().elements_shifted, 16);
}

#[test]
fn contiguous_buffer_needs_no_rotation_and_one_slice() {
    let mut ring = RingBuffer::new(16);
    ring.push_slice(&[1, 2, 3, 4]).unwrap();
    assert!(!ring.is_wrapped());
    assert_eq!(ring.io_slices()[1].len(), 0);
    assert_eq!(ring.predicted_rotation_shifts(), 0);
    let mut sink: Vec<u8> = Vec::new();
    assert_eq!(ring.write_vectored_to(&mut sink).unwrap(), 4);
    assert_eq!(sink, vec![1, 2, 3, 4]);
}

#[test]
fn benchmark_vectored_matches_contiguous_bytes_at_zero_shifts() {
    let out = benchmark_wrapped(8);
    assert!(out.outputs_equal);
    assert_eq!(out.bytes_per_round, 48);
    assert_eq!(out.vectored_total_bytes, 8 * 48);
    assert_eq!(out.contiguous_total_bytes, 8 * 48);
    assert_eq!(out.vectored_shifts, 0);
    // Every round's buffer is wrapped 32+16, so every contiguous
    // drain pays the 16-element rotation the vectored drain avoids.
    assert_eq!(out.contiguous_shifts, 8 * 16);
}

#[test]
fn push_beyond_capacity_is_all_or_nothing() {
    let mut ring = RingBuffer::new(4);
    ring.push_slice(&[1, 2, 3]).unwrap();
    assert_eq!(
        ring.push_slice(&[4, 5]),
        Err(PushError::Full {
            capacity: 4,
            len: 3,
            offered: 2
        })
    );
    assert_eq!(ring.gather_vectored(), vec![1, 2, 3]);
    ring.push_slice(&[4]).unwrap();
    assert_eq!(ring.gather_vectored(), vec![1, 2, 3, 4]);
}

#[test]
fn wrap_cycles_preserve_logical_order_against_vec_model() {
    let mut ring = RingBuffer::new(32);
    let mut model: Vec<u8> = Vec::new();
    let mut next = 0u8;
    for _ in 0..50 {
        let chunk: Vec<u8> = (0..7)
            .map(|_| {
                let v = next;
                next = next.wrapping_add(1);
                v
            })
            .collect();
        if ring.len() + chunk.len() > 32 {
            let drained = ring.pop_slice(7);
            assert_eq!(drained, model.drain(..7).collect::<Vec<u8>>());
        }
        ring.push_slice(&chunk).unwrap();
        model.extend_from_slice(&chunk);
        assert_eq!(ring.gather_vectored(), model);
    }
}

#[test]
fn empty_ring_vectored_write_is_zero() {
    let mut ring = RingBuffer::new(8);
    let mut sink: Vec<u8> = Vec::new();
    assert_eq!(ring.write_vectored_to(&mut sink).unwrap(), 0);
    assert!(sink.is_empty());
    assert_eq!(ring.pop_slice(4), Vec::<u8>::new());
}
