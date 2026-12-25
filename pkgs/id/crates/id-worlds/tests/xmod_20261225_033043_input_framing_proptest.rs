//! Property-based tests for `input_framing` (`Refs #20785`).
//!
//! Covers `InputAssembler` chunk-boundary invariance across ASCII and multi-byte
//! UTF-8 scalar streams, `Limits` token-size and incomplete-token deadline
//! enforcement, `finish()` EOF behavior, `ReplyFilter` order preservation,
//! and `queue_lost()` pending-state reset.

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};
use proptest::prelude::*;

#[derive(Debug)]
struct ConsumeTarget {
    needle: Vec<u8>,
}

impl ReplyFilter for ConsumeTarget {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token == self.needle.as_slice() {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

proptest! {
    #[test]
    fn assembler_chunking_invariance_over_utf8_streams(
        text in "[a-zA-Z0-9 _\\-\\u{00e9}\\u{2603}\\u{1f600}]{1,32}",
        chunk_sizes in prop::collection::vec(1_usize..7_usize, 1..20),
    ) {
        let bytes = text.as_bytes();
        let now = Instant::now();

        let mut single = InputAssembler::default();
        let expected = match single.push(bytes, now) {
            Ok(tokens) => tokens,
            Err(err) => return Err(TestCaseError::fail(format!("single push failed: {err}"))),
        };
        prop_assert!(single.is_empty());
        prop_assert_eq!(single.pending_len(), 0);
        prop_assert_eq!(single.finish(), Ok(()));
        prop_assert_eq!(expected.len(), text.chars().count());

        let mut chunked = InputAssembler::default();
        let mut actual = Vec::new();
        let mut offset = 0_usize;
        let mut step = 0_usize;
        while offset < bytes.len() {
            let size = chunk_sizes[step % chunk_sizes.len()];
            let end = offset.saturating_add(size).min(bytes.len());
            let mut out = match chunked.push(&bytes[offset..end], now) {
                Ok(tokens) => tokens,
                Err(err) => return Err(TestCaseError::fail(format!("chunk push failed: {err}"))),
            };
            actual.append(&mut out);
            offset = end;
            step = step.saturating_add(1);
        }
        prop_assert_eq!(actual, expected);
        prop_assert!(chunked.is_empty());
        prop_assert_eq!(chunked.finish(), Ok(()));
    }

    #[test]
    fn assembler_enforces_token_cap_deadline_and_eof(
        limit in 3_usize..24_usize,
        deadline_ms in 10_u64..500_u64,
    ) {
        let limits = Limits::new(limit, Duration::from_millis(deadline_ms));
        let now = Instant::now();

        // Exceeding max_token_bytes with an unterminated CSI parameter sequence fails closed.
        let mut over = InputAssembler::new(limits);
        let mut seq = Vec::with_capacity(limit.saturating_add(2));
        seq.push(0x1b);
        seq.push(b'[');
        seq.resize(limit.saturating_add(1), b'1');
        let err = over.push(&seq, now);
        prop_assert_eq!(err, Err(AssemblyError::TokenTooLong { limit }));

        // Incomplete token expires at deadline.
        let mut expiring = InputAssembler::new(limits);
        let partial = [0x1b_u8, b'['];
        let out = match expiring.push(&partial, now) {
            Ok(tokens) => tokens,
            Err(e) => return Err(TestCaseError::fail(format!("partial push failed: {e}"))),
        };
        prop_assert!(out.is_empty());
        prop_assert_eq!(expiring.pending_len(), 2);
        prop_assert!(!expiring.is_empty());

        let expired = expiring.check_deadline(now + Duration::from_millis(deadline_ms));
        prop_assert_eq!(
            expired,
            Err(AssemblyError::IncompleteToken {
                token: partial.to_vec(),
                reason: IncompleteReason::Deadline,
            })
        );
        prop_assert!(expiring.is_empty());

        // Incomplete token at EOF fails with IncompleteReason::Eof.
        let mut eof_asm = InputAssembler::new(limits);
        let _ = match eof_asm.push(&partial, now) {
            Ok(tokens) => tokens,
            Err(e) => return Err(TestCaseError::fail(format!("eof partial push failed: {e}"))),
        };
        prop_assert_eq!(
            eof_asm.finish(),
            Err(AssemblyError::IncompleteToken {
                token: partial.to_vec(),
                reason: IncompleteReason::Eof,
            })
        );
        prop_assert!(eof_asm.is_empty());
    }

    #[test]
    fn assembler_filter_preserves_order_and_queue_loss_resets_state(
        chars in prop::collection::vec(prop::sample::select(vec![b'a', b'b', b'c', b'x']), 1..24),
    ) {
        let now = Instant::now();
        let mut asm = InputAssembler::default();
        let mut filter = ConsumeTarget { needle: vec![b'x'] };
        let filtered = match asm.push_filtered(&chars, now, &mut filter) {
            Ok(tokens) => tokens,
            Err(err) => return Err(TestCaseError::fail(format!("push_filtered failed: {err}"))),
        };

        let expected: Vec<Vec<u8>> = chars
            .iter()
            .copied()
            .filter(|&b| b != b'x')
            .map(|b| vec![b])
            .collect();
        prop_assert_eq!(filtered, expected);

        // Queue loss clears any pending partial sequence and returns QueueLoss.
        let _ = match asm.push(&[0x1b_u8], now) {
            Ok(tokens) => tokens,
            Err(err) => return Err(TestCaseError::fail(format!("esc push failed: {err}"))),
        };
        prop_assert_eq!(asm.pending_len(), 1);
        prop_assert_eq!(asm.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(asm.is_empty());
    }
}
