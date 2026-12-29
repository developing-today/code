//! Property-based tests for `id_worlds::input_framing` chunk-boundary invariance,
//! reply-filter order preservation, token-size caps, deadlines, and fail-closed errors.

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, MAX_TOKEN_BYTES, ReplyDisposition,
    ReplyFilter,
};
use proptest::prelude::*;

fn valid_token_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        // Single ASCII byte excluding ESC (0x1b)
        (0x20u8..=0x7eu8).prop_map(|b| vec![b]),
        // Valid non-ASCII Unicode scalar
        prop::char::any()
            .prop_filter("non-ascii scalar", |c| !c.is_ascii())
            .prop_map(|c| c.to_string().into_bytes()),
        // ESC + ASCII (excluding ESC, '[', 'O')
        (0x20u8..=0x7eu8)
            .prop_filter("not CSI/SS3", |b| *b != b'[' && *b != b'O')
            .prop_map(|b| vec![0x1b, b]),
        // CSI sequence: ESC [ <params 0x20..=0x3f>* <final 0x40..=0x7e>
        (
            proptest::collection::vec(0x20u8..=0x3fu8, 0..=8),
            0x40u8..=0x7eu8,
        )
            .prop_map(|(mut params, fin)| {
                let mut v = Vec::with_capacity(params.len() + 3);
                v.push(0x1b);
                v.push(b'[');
                v.append(&mut params);
                v.push(fin);
                v
            }),
        // SS3 sequence: ESC O <params 0x20..=0x3f>* <final 0x40..=0x7e>
        (
            proptest::collection::vec(0x20u8..=0x3fu8, 0..=4),
            0x40u8..=0x7eu8,
        )
            .prop_map(|(mut params, fin)| {
                let mut v = Vec::with_capacity(params.len() + 3);
                v.push(0x1b);
                v.push(b'O');
                v.append(&mut params);
                v.push(fin);
                v
            }),
    ]
}

struct DropCsiFilter;

impl ReplyFilter for DropCsiFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(b"\x1b[") {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

proptest! {
    #[test]
    fn prop_chunk_boundary_invariance_preserves_exact_tokens(
        tokens in proptest::collection::vec(valid_token_strategy(), 1..=24),
        chunk_sizes in proptest::collection::vec(1usize..=7usize, 1..=32),
    ) {
        let mut wire = Vec::new();
        for tok in &tokens {
            wire.extend_from_slice(tok);
        }

        let now = Instant::now();
        let mut assembler = InputAssembler::default();
        let mut emitted = Vec::new();
        let mut offset = 0usize;
        let mut idx = 0usize;

        while offset < wire.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = (offset + step).min(wire.len());
            let Ok(mut batch) = assembler.push(&wire[offset..end], now) else {
                return Err(TestCaseError::fail("valid token stream must assemble cleanly"));
            };
            emitted.append(&mut batch);
            offset = end;
            idx += 1;
        }

        prop_assert!(assembler.is_empty());
        prop_assert_eq!(assembler.pending_len(), 0);
        prop_assert!(assembler.finish().is_ok());
        prop_assert_eq!(emitted, tokens);
    }

    #[test]
    fn prop_push_filtered_drops_consumed_and_preserves_forward_order(
        tokens in proptest::collection::vec(valid_token_strategy(), 1..=20),
        chunk_size in 1usize..=5usize,
    ) {
        let mut wire = Vec::new();
        for tok in &tokens {
            wire.extend_from_slice(tok);
        }
        let expected: Vec<Vec<u8>> = tokens
            .iter()
            .filter(|tok| !tok.starts_with(b"\x1b["))
            .cloned()
            .collect();

        let now = Instant::now();
        let mut assembler = InputAssembler::default();
        let mut filter = DropCsiFilter;
        let mut emitted = Vec::new();

        for chunk in wire.chunks(chunk_size) {
            let Ok(mut batch) = assembler.push_filtered(chunk, now, &mut filter) else {
                return Err(TestCaseError::fail("valid filtered stream must succeed"));
            };
            emitted.append(&mut batch);
        }
        prop_assert!(assembler.finish().is_ok());
        prop_assert_eq!(emitted, expected);
    }

    #[test]
    fn prop_incomplete_token_fails_on_eof_and_deadline_and_clears_state(
        params in proptest::collection::vec(0x20u8..=0x3fu8, 0..=12),
        deadline_ms in 10u64..=5_000u64,
    ) {
        let mut incomplete = Vec::with_capacity(params.len() + 2);
        incomplete.push(0x1b);
        incomplete.push(b'[');
        incomplete.extend_from_slice(&params);

        let limits = Limits::new(MAX_TOKEN_BYTES, Duration::from_millis(deadline_ms));
        let t0 = Instant::now();

        // EOF rejection
        let mut eof_asm = InputAssembler::new(limits);
        let Ok(out) = eof_asm.push(&incomplete, t0) else {
            return Err(TestCaseError::fail("incomplete CSI prefix should buffer"));
        };
        prop_assert!(out.is_empty());
        prop_assert_eq!(eof_asm.pending_len(), incomplete.len());
        prop_assert_eq!(
            eof_asm.finish(),
            Err(AssemblyError::IncompleteToken {
                token: incomplete.clone(),
                reason: IncompleteReason::Eof,
            })
        );
        prop_assert!(eof_asm.is_empty());

        // Deadline rejection
        let mut dl_asm = InputAssembler::new(limits);
        let Ok(_) = dl_asm.push(&incomplete, t0) else {
            return Err(TestCaseError::fail("incomplete CSI prefix should buffer before deadline"));
        };
        prop_assert!(dl_asm.check_deadline(t0).is_ok());
        let expired = t0 + Duration::from_millis(deadline_ms);
        prop_assert_eq!(
            dl_asm.check_deadline(expired),
            Err(AssemblyError::IncompleteToken {
                token: incomplete,
                reason: IncompleteReason::Deadline,
            })
        );
        prop_assert!(dl_asm.is_empty());
    }

    #[test]
    fn prop_malformed_escape_invalid_utf8_token_too_long_and_queue_loss(
        cap in 4usize..=24usize,
        bad_body in prop_oneof![0x00u8..=0x1fu8, 0x7fu8..=0xffu8],
        bad_lead in prop_oneof![0x80u8..=0xc1u8, 0xf5u8..=0xffu8],
    ) {
        let now = Instant::now();

        // Malformed CSI body byte fails closed
        let mut asm_bad_esc = InputAssembler::default();
        prop_assert!(matches!(
            asm_bad_esc.push(&[0x1b, b'[', bad_body], now),
            Err(AssemblyError::MalformedEscape { .. })
        ), "assertion failed");

        // Invalid UTF-8 lead byte fails closed
        let mut asm_bad_utf8 = InputAssembler::default();
        prop_assert!(matches!(
            asm_bad_utf8.push(&[bad_lead], now),
            Err(AssemblyError::InvalidUtf8 { .. })
        ), "assertion failed");

        // Overlong CSI sequence exceeding max_token_bytes fails closed
        let mut asm_long = InputAssembler::new(Limits::new(cap, Duration::from_secs(5)));
        let mut overlong = vec![0x1b, b'['];
        overlong.resize(cap + 1, b'1');
        prop_assert_eq!(
            asm_long.push(&overlong, now),
            Err(AssemblyError::TokenTooLong { limit: cap })
        );

        // Queue loss clears pending state and returns QueueLoss
        let mut asm_loss = InputAssembler::default();
        let _ = asm_loss.push(&[0x1b, b'['], now);
        prop_assert!(!asm_loss.is_empty());
        prop_assert_eq!(asm_loss.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(asm_loss.is_empty());
    }
}
