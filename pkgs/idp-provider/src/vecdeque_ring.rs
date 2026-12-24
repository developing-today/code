//! VecDeque ring-buffer vectored I/O contract (issue #24936).
//!
//! Oracles: `VecDeque::as_slices` returns the buffer's two runs in
//! logical order — `(head..capacity, 0..tail)` when the buffer has
//! wrapped, `(0..len, empty)` when it has not — without moving any
//! element. Pairing those runs with `std::io::IoSlice` and
//! `Write::write_vectored` therefore drains a wrapped ring buffer
//! with **zero element shifts**. The alternative,
//! `VecDeque::make_contiguous`, rotates the buffer in place until
//! the head sits at index 0; its cost is proportional to the number
//! of elements it must move, modelled here as the size of the
//! smaller of the two runs (the side a rotation moves). In a hot
//! ring-buffer pipeline that wraps on every cycle, paying that
//! rotation per drain is pure overhead: the benchmark harness in
//! this module makes the comparison executable — identical bytes
//! out, zero shifts for the vectored path, positive shifts for the
//! contiguous path whenever the buffer is wrapped.
//!
//! This module is deliberately I/O-light (one `Write` sink trait
//! object at a time, no sockets or files) so the contract can be
//! tested in the crate's normal test path.

use std::collections::VecDeque;
use std::io::{self, IoSlice, Write};

/// Why a push may not proceed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PushError {
    /// The ring is at capacity; the producer must drain first.
    /// Nothing is written on this error (no partial pushes).
    Full {
        capacity: usize,
        len: usize,
        offered: usize,
    },
}

/// Cumulative cost counters for one ring buffer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RingStats {
    /// Times `make_contiguous` was invoked through this wrapper.
    pub contiguous_calls: u64,
    /// Total elements the rotations moved (smaller-run model).
    pub elements_shifted: u64,
    /// Total bytes emitted through the vectored path.
    pub vectored_bytes: u64,
}

/// A byte ring buffer over `VecDeque<u8>` with explicit cost
/// accounting for the contiguous path and a shift-free vectored
/// drain.
#[derive(Clone, Debug)]
pub struct RingBuffer {
    buf: VecDeque<u8>,
    capacity: usize,
    stats: RingStats,
}

impl RingBuffer {
    /// A ring with room for exactly `capacity` bytes.
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(capacity),
            capacity,
            stats: RingStats::default(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn stats(&self) -> RingStats {
        self.stats
    }

    /// Append bytes; all-or-nothing against the capacity bound.
    pub fn push_slice(&mut self, data: &[u8]) -> Result<(), PushError> {
        if self.buf.len() + data.len() > self.capacity {
            return Err(PushError::Full {
                capacity: self.capacity,
                len: self.buf.len(),
                offered: data.len(),
            });
        }
        self.buf.extend(data.iter().copied());
        Ok(())
    }

    /// Remove and return up to `n` bytes from the head, in order.
    pub fn pop_slice(&mut self, n: usize) -> Vec<u8> {
        let take = n.min(self.buf.len());
        self.buf.drain(..take).collect()
    }

    /// The buffer's two runs in logical order (std oracle:
    /// `VecDeque::as_slices`). The second run is empty iff the
    /// buffer is currently contiguous.
    pub fn as_slices(&self) -> (&[u8], &[u8]) {
        self.buf.as_slices()
    }

    /// True iff the buffer has wrapped (second run non-empty).
    pub fn is_wrapped(&self) -> bool {
        !self.buf.as_slices().1.is_empty()
    }

    /// Elements a `make_contiguous` rotation would move from the
    /// smaller run; 0 when the buffer is already contiguous.
    pub fn predicted_rotation_shifts(&self) -> usize {
        let (head, tail) = self.buf.as_slices();
        if tail.is_empty() {
            0
        } else {
            head.len().min(tail.len())
        }
    }

    /// Gather the logical contents into a fresh `Vec` via the two
    /// runs — no mutation, no shifts, head position unchanged.
    pub fn gather_vectored(&self) -> Vec<u8> {
        let (head, tail) = self.buf.as_slices();
        let mut out = Vec::with_capacity(head.len() + tail.len());
        out.extend_from_slice(head);
        out.extend_from_slice(tail);
        out
    }

    /// The two runs as `IoSlice`s, ready for `write_vectored`.
    pub fn io_slices(&self) -> [IoSlice<'_>; 2] {
        let (head, tail) = self.buf.as_slices();
        [IoSlice::new(head), IoSlice::new(tail)]
    }

    /// Write the full logical contents to `w` through
    /// `write_vectored`, looping over partial writes. Moves no
    /// element and does not change the head position; returns the
    /// number of bytes written (always `len` on success).
    pub fn write_vectored_to(&mut self, w: &mut impl Write) -> io::Result<usize> {
        let (head, tail) = self.buf.as_slices();
        let total = head.len() + tail.len();
        let mut written = 0usize;
        while written < total {
            // Rebuild the two IoSlices from the unconsumed suffix
            // each round: the runs themselves never move.
            let (h, t) = if written < head.len() {
                (&head[written..], tail)
            } else {
                (&[][..], &tail[written - head.len()..])
            };
            let slices = [IoSlice::new(h), IoSlice::new(t)];
            let n = w.write_vectored(&slices)?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "write_vectored accepted zero bytes before the ring was drained",
                ));
            }
            written += n;
        }
        self.stats.vectored_bytes += written as u64;
        Ok(written)
    }

    /// Rotate the buffer in place until it is one contiguous run
    /// (std oracle: `VecDeque::make_contiguous`), charging the
    /// smaller-run shift cost to the stats.
    pub fn make_contiguous(&mut self) -> &[u8] {
        let shifts = self.predicted_rotation_shifts();
        self.stats.contiguous_calls += 1;
        self.stats.elements_shifted += shifts as u64;
        self.buf.make_contiguous()
    }
}

/// Outcome of the deterministic wrapped-workload comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BenchOutcome {
    pub rounds: usize,
    /// Bytes emitted per round (identical for both paths).
    pub bytes_per_round: usize,
    pub vectored_total_bytes: usize,
    /// Always 0: the vectored path never shifts an element.
    pub vectored_shifts: u64,
    pub contiguous_total_bytes: usize,
    /// Sum over rounds of the smaller-run rotation cost.
    pub contiguous_shifts: u64,
    /// The two paths emitted byte-identical output every round.
    pub outputs_equal: bool,
}

/// Deterministic benchmark: build a wrapped ring (capacity 64:
/// push 48, pop 32, push 32 → runs of 32 and 16), then per round
/// drain a clone through the vectored path and a clone through
/// `make_contiguous`, comparing bytes and shift counts. This is a
/// cost-model benchmark, not a wall-clock one: it measures the
/// quantity the issue is about — element shifts per drain.
/// Build one wrapped ring (capacity 64: push 48, pop 32, push 32
/// → runs of 32 and 16). Rebuilt per drain rather than cloned:
/// `VecDeque::clone` may lay its copy out contiguously, which
/// would erase exactly the wrap this benchmark measures.
fn build_wrapped() -> RingBuffer {
    let mut ring = RingBuffer::new(64);
    let seed: Vec<u8> = (0u8..48).collect();
    ring.push_slice(&seed).expect("seed fits");
    let popped = ring.pop_slice(32);
    debug_assert_eq!(popped, (0u8..32).collect::<Vec<u8>>());
    let tail: Vec<u8> = (48u8..80).collect();
    ring.push_slice(&tail).expect("tail fits");
    debug_assert!(ring.is_wrapped());
    ring
}

pub fn benchmark_wrapped(rounds: usize) -> BenchOutcome {
    let mut out = BenchOutcome {
        rounds,
        bytes_per_round: build_wrapped().len(),
        vectored_total_bytes: 0,
        vectored_shifts: 0,
        contiguous_total_bytes: 0,
        contiguous_shifts: 0,
        outputs_equal: true,
    };
    for _ in 0..rounds {
        let mut v = build_wrapped();
        let mut sink: Vec<u8> = Vec::new();
        let n = v
            .write_vectored_to(&mut sink)
            .expect("Vec sink never fails");
        out.vectored_total_bytes += n;
        out.vectored_shifts += v.stats().elements_shifted;

        let mut c = build_wrapped();
        let bytes = c.make_contiguous().to_vec();
        out.contiguous_total_bytes += bytes.len();
        out.contiguous_shifts += c.stats().elements_shifted;

        if sink != bytes {
            out.outputs_equal = false;
        }
    }
    out
}
