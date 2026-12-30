//! Property-based audit tests for `id_worlds::input_framing`
//! (`pkgs/id/crates/id-worlds/src/input_framing.rs`, Refs #20785).
//!
//! Exercises arbitrary transport chunk-split invariance across UTF-8 scalars,
//! CSI sequences, and SS3 sequences, `ReplyFilter` ordering preservation,
//! EOF and deadline failure modes, and `TokenTooLong` cap enforcement.

#![allow(missing_docs)]

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, MAX_TOKEN_BYTES, ReplyDisposition,
    ReplyFilter,
};
use proptest::prelude::*;

fn arb_token() -> impl Strategy<Value = Vec<u8>> {
    let ascii_char = (0x20_u8..=0x7e_u8).prop_map(|b| vec![b]);
    let multibyte_char = prop_oneof![
        Just("é".as_bytes().to_vec()),
        Just("λ".as_bytes().to_vec()),
        Just("中".as_bytes().to_vec()),
        Just("🦀".as_bytes().to_vec()),
    ];
    let csi_seq = (
        prop::collection::vec(0x30_u8..=0x3f_u8, 0..=8),
        0x40_u8..=0x7e_u8,
    )
        .prop_map(|(params, final_byte)| {
            let mut v = Vec::with_capacity(params.len().saturating_add(3));
            v.push(0x1b);
            v.push(b'[');
            v.extend_from_slice(&params);
            v.push(final_byte);
            v
        });
    let ss3_seq = (0x40_u8..=0x7e_u8).prop_map(|final_byte| vec![0x1b, b'O', final_byte]);
    prop_oneof![ascii_char, multibyte_char, csi_seq, ss3_seq]
}

struct PrefixConsumeFilter {
    consume_csi: bool,
}

impl ReplyFilter for PrefixConsumeFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if self.consume_csi && token.starts_with(b"\x1b[") {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Splitting a stream of valid UTF-8, CSI, and SS3 tokens into arbitrary
    /// chunk sizes emits the exact same token sequence as whole-buffer feeding.
    #[test]
    fn arbitrary_chunk_splits_preserve_exact_token_stream(
        tokens in prop::collection::vec(arb_token(), 1..=16),
        chunk_sizes in prop::collection::vec(1_usize..=7_usize, 1..=32),
    ) {
        let mut wire = Vec::new();
        for tok in &tokens {
            wire.extend_from_slice(tok);
        }
        let now = Instant::now();

        let mut chunked = InputAssembler::new(Limits::default());
        let mut emitted = Vec::new();
        let mut offset = 0_usize;
        let mut idx = 0_usize;
        while offset < wire.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = offset.saturating_add(step).min(wire.len());
            let mut batch = chunked
                .push(&wire[offset..end], now)
                .map_err(|err| TestCaseError::fail(format!("chunked push: {err}")))?;
            emitted.append(&mut batch);
            offset = end;
            idx = idx.saturating_add(1);
        }
        chunked
            .finish()
            .map_err(|err| TestCaseError::fail(format!("chunked finish: {err}")))?;

        prop_assert_eq!(&emitted, &tokens);
    }

    /// `push_filtered` drops only `Consume` tokens and keeps every `Forward`
    /// token in its exact original order.
    #[test]
    fn push_filtered_drops_only_consumed_tokens_in_order(
        tokens in prop::collection::vec(arb_token(), 1..=16),
        consume_csi in any::<bool>(),
    ) {
        let mut wire = Vec::new();
        for tok in &tokens {
            wire.extend_from_slice(tok);
        }
        let expected: Vec<Vec<u8>> = tokens
            .iter()
            .filter(|tok| !(consume_csi && tok.starts_with(b"\x1b[")))
            .cloned()
            .collect();

        let mut assembler = InputAssembler::new(Limits::default());
        let mut filter = PrefixConsumeFilter { consume_csi };
        let got = assembler
            .push_filtered(&wire, Instant::now(), &mut filter)
            .map_err(|err| TestCaseError::fail(format!("push_filtered: {err}")))?;
        assembler
            .finish()
            .map_err(|err| TestCaseError::fail(format!("finish: {err}")))?;

        prop_assert_eq!(&got, &expected);
    }

    /// Feeding a partial CSI or multi-byte UTF-8 token fails with
    /// `IncompleteToken(Eof)` on `finish()` and `IncompleteToken(Deadline)`
    /// once the configured deadline elapses.
    #[test]
    fn incomplete_token_fails_on_eof_and_deadline(
        params in prop::collection::vec(0x30_u8..=0x3f_u8, 0..=8),
        deadline_ms in 1_u64..=5_000_u64,
    ) {
        let mut prefix = Vec::with_capacity(params.len().saturating_add(2));
        prefix.push(0x1b);
        prefix.push(b'[');
        prefix.extend_from_slice(&params);

        let limits = Limits::new(MAX_TOKEN_BYTES, Duration::from_millis(deadline_ms));
        let t0 = Instant::now();

        // EOF path
        let mut asm_eof = InputAssembler::new(limits);
        let emitted = asm_eof
            .push(&prefix, t0)
            .map_err(|err| TestCaseError::fail(format!("push prefix (eof): {err}")))?;
        prop_assert!(emitted.is_empty());
        prop_assert_eq!(
            asm_eof.finish(),
            Err(AssemblyError::IncompleteToken {
                token: prefix.clone(),
                reason: IncompleteReason::Eof,
            })
        );

        // Deadline path
        let mut asm_dl = InputAssembler::new(limits);
        let emitted_dl = asm_dl
            .push(&prefix, t0)
            .map_err(|err| TestCaseError::fail(format!("push prefix (deadline): {err}")))?;
        prop_assert!(emitted_dl.is_empty());
        let expired = t0
            .checked_add(Duration::from_millis(deadline_ms))
            .ok_or_else(|| TestCaseError::fail("Instant::checked_add overflow"))?;
        prop_assert_eq!(
            asm_dl.check_deadline(expired),
            Err(AssemblyError::IncompleteToken {
                token: prefix,
                reason: IncompleteReason::Deadline,
            })
        );
    }

    /// Any CSI sequence exceeding `Limits::max_token_bytes` fails with
    /// `AssemblyError::TokenTooLong { limit }`.
    #[test]
    fn oversized_csi_sequence_fails_with_token_too_long(
        cap in 4_usize..=32_usize,
        extra in 1_usize..=16_usize,
    ) {
        let limits = Limits::new(cap, Duration::from_secs(5));
        let mut asm = InputAssembler::new(limits);
        let mut seq = Vec::with_capacity(cap.saturating_add(extra));
        seq.push(0x1b);
        seq.push(b'[');
        seq.resize(cap.saturating_add(extra), b'1');
        seq.push(b'm');

        let res = asm.push(&seq, Instant::now());
        prop_assert_eq!(res, Err(AssemblyError::TokenTooLong { limit: cap }));
    }
}
