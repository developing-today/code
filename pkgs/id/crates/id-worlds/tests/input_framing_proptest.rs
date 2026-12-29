//! Property-based tests for `id_worlds::input_framing`.

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, INCOMPLETE_TOKEN_DEADLINE, IncompleteReason, InputAssembler, Limits,
    MAX_TOKEN_BYTES, ReplyDisposition, ReplyFilter,
};
use proptest::prelude::*;

#[derive(Debug)]
struct PrefixConsumeFilter {
    prefix: Vec<u8>,
}

impl ReplyFilter for PrefixConsumeFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(&self.prefix) {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

fn valid_token_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        // Single Unicode scalar (excluding ESC 0x1b).
        any::<char>()
            .prop_filter("non-ESC scalar", |c| *c != '\x1b')
            .prop_map(|c| c.to_string().into_bytes()),
        // ESC + ASCII non-CSI/non-SS3/non-ESC byte.
        (0x00_u8..0x80_u8)
            .prop_filter("plain alt-key", |b| *b != 0x1b && *b != b'[' && *b != b'O')
            .prop_map(|b| vec![0x1b, b]),
        // CSI sequence: ESC '[' <params 0x20..=0x3f>* <final 0x40..=0x7e>.
        (
            proptest::collection::vec(0x20_u8..=0x3f_u8, 0..16),
            0x40_u8..=0x7e_u8,
        )
            .prop_map(|(params, final_byte)| {
                let mut v = Vec::with_capacity(params.len().saturating_add(3));
                v.push(0x1b);
                v.push(b'[');
                v.extend_from_slice(&params);
                v.push(final_byte);
                v
            }),
        // SS3 sequence: ESC 'O' <params 0x20..=0x3f>* <final 0x40..=0x7e>.
        (
            proptest::collection::vec(0x20_u8..=0x3f_u8, 0..4),
            0x40_u8..=0x7e_u8,
        )
            .prop_map(|(params, final_byte)| {
                let mut v = Vec::with_capacity(params.len().saturating_add(3));
                v.push(0x1b);
                v.push(b'O');
                v.extend_from_slice(&params);
                v.push(final_byte);
                v
            }),
    ]
}

proptest! {
    #[test]
    fn valid_token_stream_is_chunk_boundary_invariant(
        tokens in proptest::collection::vec(valid_token_strategy(), 0..24),
        chunk_sizes in proptest::collection::vec(1_usize..=7_usize, 1..32),
    ) {
        let mut flat = Vec::new();
        for tok in &tokens {
            flat.extend_from_slice(tok);
        }

        let now = Instant::now();
        let mut asm = InputAssembler::default();
        let mut emitted = Vec::new();
        let mut cursor = 0_usize;
        let mut idx = 0_usize;

        while cursor < flat.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = cursor.saturating_add(step).min(flat.len());
            if let Some(chunk) = flat.get(cursor..end) {
                let batch = asm
                    .push(chunk, now)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                emitted.extend(batch);
            }
            cursor = end;
            idx = idx.saturating_add(1);
        }

        asm.finish().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(asm.is_empty());
        prop_assert_eq!(asm.pending_len(), 0);
        prop_assert_eq!(emitted, tokens);
    }

    #[test]
    fn push_filtered_preserves_order_of_forwarded_tokens(
        tokens in proptest::collection::vec(valid_token_strategy(), 0..24),
    ) {
        let mut flat = Vec::new();
        for tok in &tokens {
            flat.extend_from_slice(tok);
        }

        let mut filter = PrefixConsumeFilter {
            prefix: vec![0x1b, b'['],
        };
        let expected: Vec<Vec<u8>> = tokens
            .iter()
            .filter(|t| !t.starts_with(b"\x1b["))
            .cloned()
            .collect();

        let mut asm = InputAssembler::default();
        let forwarded = asm
            .push_filtered(&flat, Instant::now(), &mut filter)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        asm.finish().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(forwarded, expected);
    }

    #[test]
    fn incomplete_csi_fails_closed_at_eof_and_deadline(
        params in proptest::collection::vec(0x20_u8..=0x3f_u8, 0..16),
        deadline_ms in 1_u64..5_000_u64,
    ) {
        let mut partial = Vec::with_capacity(params.len().saturating_add(2));
        partial.push(0x1b);
        partial.push(b'[');
        partial.extend_from_slice(&params);

        let now = Instant::now();
        let deadline = Duration::from_millis(deadline_ms);

        // EOF refusal
        let mut asm_eof = InputAssembler::new(Limits::new(MAX_TOKEN_BYTES, deadline));
        let out = asm_eof
            .push(&partial, now)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(out.is_empty());
        prop_assert_eq!(asm_eof.pending_len(), partial.len());
        let eof_err = asm_eof.finish();
        prop_assert_eq!(
            eof_err,
            Err(AssemblyError::IncompleteToken {
                token: partial.clone(),
                reason: IncompleteReason::Eof,
            })
        );
        prop_assert!(asm_eof.is_empty());

        // Deadline refusal
        let mut asm_dl = InputAssembler::new(Limits::new(MAX_TOKEN_BYTES, deadline));
        let _ = asm_dl
            .push(&partial, now)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let expired_at = now.checked_add(deadline);
        if let Some(later) = expired_at {
            let dl_err = asm_dl.check_deadline(later);
            prop_assert_eq!(
                dl_err,
                Err(AssemblyError::IncompleteToken {
                    token: partial,
                    reason: IncompleteReason::Deadline,
                })
            );
            prop_assert!(asm_dl.is_empty());
        }
    }

    #[test]
    fn token_exceeding_max_token_bytes_returns_token_too_long(
        limit in 2_usize..=32_usize,
    ) {
        let mut asm = InputAssembler::new(Limits::new(limit, INCOMPLETE_TOKEN_DEADLINE));
        let mut oversized = Vec::with_capacity(limit.saturating_add(2));
        oversized.push(0x1b);
        oversized.push(b'[');
        oversized.resize(limit.saturating_add(1), b'1');
        oversized.push(b'u');

        let res = asm.push(&oversized, Instant::now());
        prop_assert_eq!(res, Err(AssemblyError::TokenTooLong { limit }));
    }

    #[test]
    fn queue_lost_clears_pending_and_returns_queue_loss(
        params in proptest::collection::vec(0x20_u8..=0x3f_u8, 0..8),
    ) {
        let mut partial = vec![0x1b, b'['];
        partial.extend_from_slice(&params);

        let mut asm = InputAssembler::default();
        let _ = asm
            .push(&partial, Instant::now())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(!asm.is_empty());

        let err = asm.queue_lost();
        prop_assert_eq!(err, AssemblyError::QueueLoss);
        prop_assert!(asm.is_empty());
        prop_assert_eq!(asm.pending_len(), 0);
    }

    #[test]
    fn arbitrary_bytes_never_panic_and_reject_invalid_utf8_lead_bytes(
        invalid_lead in prop_oneof![0x80_u8..=0xc1_u8, 0xf5_u8..=0xff_u8],
        raw in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut asm_bad = InputAssembler::default();
        let bad_res = asm_bad.push(&[invalid_lead], Instant::now());
        prop_assert!(matches!(bad_res, Err(AssemblyError::InvalidUtf8 { .. })), "expected InvalidUtf8");

        // Double ESC is always MalformedEscape.
        let mut asm_esc = InputAssembler::default();
        let esc_res = asm_esc.push(&[0x1b, 0x1b], Instant::now());
        prop_assert!(matches!(esc_res, Err(AssemblyError::MalformedEscape { .. })), "expected MalformedEscape");

        // Arbitrary byte stream never panics.
        let mut asm_any = InputAssembler::default();
        let _ = asm_any.push(&raw, Instant::now());
    }
}
