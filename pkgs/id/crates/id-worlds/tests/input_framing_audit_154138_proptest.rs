//! Property-based and fail-closed framing tests for `id_worlds::input_framing`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/input_framing.rs` (Refs #20785).

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, INCOMPLETE_TOKEN_DEADLINE, IncompleteReason, InputAssembler, Limits,
    MAX_TOKEN_BYTES, ReplyDisposition, ReplyFilter,
};
use proptest::prelude::*;

fn ascii_non_esc_token() -> impl Strategy<Value = Vec<u8>> {
    (0u8..0x80)
        .prop_filter("exclude ESC", |byte| *byte != 0x1b)
        .prop_map(|byte| vec![byte])
}

fn utf8_scalar_token() -> impl Strategy<Value = Vec<u8>> {
    any::<char>()
        .prop_filter("exclude ESC", |ch| *ch != '\x1b')
        .prop_map(|ch| {
            let mut buf = [0u8; 4];
            ch.encode_utf8(&mut buf).as_bytes().to_vec()
        })
}

fn esc_alt_ascii_token() -> impl Strategy<Value = Vec<u8>> {
    (0u8..0x80)
        .prop_filter("exclude ESC, CSI, SS3", |byte| {
            *byte != 0x1b && *byte != b'[' && *byte != b'O'
        })
        .prop_map(|byte| vec![0x1b, byte])
}

fn csi_token() -> impl Strategy<Value = Vec<u8>> {
    (
        proptest::collection::vec(0x20u8..=0x3fu8, 0..=8),
        0x40u8..=0x7eu8,
    )
        .prop_map(|(params, final_byte)| {
            let mut token = Vec::with_capacity(params.len().saturating_add(3));
            token.push(0x1b);
            token.push(b'[');
            token.extend_from_slice(&params);
            token.push(final_byte);
            token
        })
}

fn ss3_token() -> impl Strategy<Value = Vec<u8>> {
    (0x40u8..=0x7eu8).prop_map(|final_byte| vec![0x1b, b'O', final_byte])
}

fn valid_token() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        ascii_non_esc_token(),
        utf8_scalar_token(),
        esc_alt_ascii_token(),
        csi_token(),
        ss3_token(),
    ]
}

fn incomplete_prefix() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        Just(vec![0x1b]),
        proptest::collection::vec(0x20u8..=0x3fu8, 0..=6).prop_map(|params| {
            let mut prefix = Vec::with_capacity(params.len().saturating_add(2));
            prefix.push(0x1b);
            prefix.push(b'[');
            prefix.extend_from_slice(&params);
            prefix
        }),
        Just(vec![0xc3]),
        Just(vec![0xe2, 0x82]),
        Just(vec![0xf0, 0x9f, 0x98]),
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

fn split_by_sizes(stream: &[u8], sizes: &[usize]) -> Vec<Vec<u8>> {
    let mut chunks = Vec::new();
    let mut offset = 0usize;
    let mut idx = 0usize;
    while offset < stream.len() {
        let raw_size = sizes.get(idx).copied().unwrap_or(1);
        let step = raw_size.max(1);
        let end = offset.saturating_add(step).min(stream.len());
        chunks.push(stream[offset..end].to_vec());
        offset = end;
        idx = idx.saturating_add(1);
    }
    chunks
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_chunk_boundary_invariance_preserves_exact_tokens(
        tokens in proptest::collection::vec(valid_token(), 1..=24),
        chunk_sizes in proptest::collection::vec(1usize..=7, 1..=48),
    ) {
        let mut stream = Vec::new();
        for tok in &tokens {
            stream.extend_from_slice(tok);
        }

        let chunks = split_by_sizes(&stream, &chunk_sizes);
        let now = Instant::now();
        let mut assembler = InputAssembler::default();
        let mut emitted = Vec::new();

        for chunk in &chunks {
            let batch = assembler
                .push(chunk, now)
                .map_err(|err| TestCaseError::fail(format!("unexpected framing error: {err}")))?;
            emitted.extend(batch);
        }

        prop_assert_eq!(emitted, tokens);
        prop_assert!(assembler.is_empty());
        prop_assert_eq!(assembler.pending_len(), 0);
        prop_assert!(assembler.finish().is_ok());
    }

    #[test]
    fn prop_push_filtered_drops_consumed_tokens_and_preserves_order(
        tokens in proptest::collection::vec(valid_token(), 1..=20),
        chunk_sizes in proptest::collection::vec(1usize..=5, 1..=40),
    ) {
        let expected: Vec<Vec<u8>> = tokens
            .iter()
            .filter(|tok| !tok.starts_with(b"\x1b["))
            .cloned()
            .collect();

        let mut stream = Vec::new();
        for tok in &tokens {
            stream.extend_from_slice(tok);
        }

        let chunks = split_by_sizes(&stream, &chunk_sizes);
        let now = Instant::now();
        let mut assembler = InputAssembler::default();
        let mut filter = DropCsiFilter;
        let mut forwarded = Vec::new();

        for chunk in &chunks {
            let batch = assembler
                .push_filtered(chunk, now, &mut filter)
                .map_err(|err| TestCaseError::fail(format!("push_filtered failed: {err}")))?;
            forwarded.extend(batch);
        }

        prop_assert_eq!(forwarded, expected);
        prop_assert!(assembler.is_empty());
        prop_assert!(assembler.finish().is_ok());
    }

    #[test]
    fn prop_incomplete_token_fails_on_eof_and_deadline(
        prefix in incomplete_prefix(),
        deadline_ms in 10u64..=5_000,
    ) {
        let deadline = Duration::from_millis(deadline_ms);
        let limits = Limits::new(MAX_TOKEN_BYTES, deadline);
        let start = Instant::now();

        // EOF path
        let mut eof_asm = InputAssembler::new(limits);
        let emitted = eof_asm
            .push(&prefix, start)
            .map_err(|err| TestCaseError::fail(format!("prefix push failed: {err}")))?;
        prop_assert!(emitted.is_empty());
        prop_assert!(!eof_asm.is_empty());
        prop_assert_eq!(eof_asm.pending_len(), prefix.len());
        let eof_err = eof_asm.finish();
        prop_assert_eq!(
            eof_err,
            Err(AssemblyError::IncompleteToken {
                token: prefix.clone(),
                reason: IncompleteReason::Eof,
            })
        );
        prop_assert!(eof_asm.is_empty());

        // Deadline path: before deadline succeeds, at deadline fails and clears pending.
        let mut dl_asm = InputAssembler::new(limits);
        let emitted_dl = dl_asm
            .push(&prefix, start)
            .map_err(|err| TestCaseError::fail(format!("prefix push failed: {err}")))?;
        prop_assert!(emitted_dl.is_empty());

        let before = start + deadline.saturating_sub(Duration::from_nanos(1));
        prop_assert!(dl_asm.check_deadline(before).is_ok());
        prop_assert_eq!(dl_asm.pending_len(), prefix.len());

        let at_deadline = start + deadline;
        let dl_err = dl_asm.check_deadline(at_deadline);
        prop_assert_eq!(
            dl_err,
            Err(AssemblyError::IncompleteToken {
                token: prefix,
                reason: IncompleteReason::Deadline,
            })
        );
        prop_assert!(dl_asm.is_empty());
    }

    #[test]
    fn prop_token_too_long_enforces_configured_cap(
        cap in 2usize..=32,
    ) {
        let mut assembler = InputAssembler::new(Limits::new(cap, INCOMPLETE_TOKEN_DEADLINE));
        let now = Instant::now();
        let mut oversized = Vec::with_capacity(cap.saturating_add(1));
        oversized.push(0x1b);
        oversized.push(b'[');
        oversized.resize(cap.saturating_add(1), b'0');

        let res = assembler.push(&oversized, now);
        prop_assert_eq!(res, Err(AssemblyError::TokenTooLong { limit: cap }));
    }

    #[test]
    fn prop_malformed_escape_and_invalid_utf8_fail_closed(
        bad_csi_byte in prop_oneof![0x00u8..0x20u8, 0x7fu8..=0xffu8],
        bad_utf8_lead in prop_oneof![0x80u8..=0xc1u8, 0xf5u8..=0xffu8],
    ) {
        let now = Instant::now();

        let mut esc_asm = InputAssembler::default();
        let esc_err = esc_asm.push(&[0x1b, 0x1b], now);
        prop_assert!(matches!(esc_err, Err(AssemblyError::MalformedEscape { .. })), "expected Err");

        let mut csi_asm = InputAssembler::default();
        let csi_err = csi_asm.push(&[0x1b, b'[', bad_csi_byte], now);
        prop_assert!(matches!(csi_err, Err(AssemblyError::MalformedEscape { .. })), "expected Err");

        let mut utf8_asm = InputAssembler::default();
        let utf8_err = utf8_asm.push(&[bad_utf8_lead], now);
        prop_assert!(matches!(utf8_err, Err(AssemblyError::InvalidUtf8 { .. })), "expected Err");
    }
}

#[test]
fn queue_lost_and_error_display_contracts() -> Result<(), String> {
    let defaults = Limits::default();
    if defaults.max_token_bytes != MAX_TOKEN_BYTES
        || defaults.incomplete_deadline != INCOMPLETE_TOKEN_DEADLINE
    {
        return Err("Limits::default did not match module constants".to_owned());
    }

    let mut assembler = InputAssembler::default();
    let emitted = assembler
        .push(&[0x1b, b'['], Instant::now())
        .map_err(|err| format!("prefix push failed: {err}"))?;
    if !emitted.is_empty() || assembler.pending_len() != 2 {
        return Err("expected 2 pending bytes before queue_lost".to_owned());
    }

    let loss = assembler.queue_lost();
    if loss != AssemblyError::QueueLoss || !assembler.is_empty() || assembler.pending_len() != 0 {
        return Err("queue_lost did not clear pending state or return QueueLoss".to_owned());
    }

    let variants = [
        AssemblyError::MalformedEscape {
            token: vec![0x1b, 0x1b],
        },
        AssemblyError::InvalidUtf8 { token: vec![0xff] },
        AssemblyError::TokenTooLong { limit: 16 },
        AssemblyError::IncompleteToken {
            token: vec![0x1b],
            reason: IncompleteReason::Eof,
        },
        AssemblyError::IncompleteToken {
            token: vec![0x1b],
            reason: IncompleteReason::Deadline,
        },
        AssemblyError::QueueLoss,
    ];
    for variant in &variants {
        if variant.to_string().is_empty() {
            return Err(format!("empty Display output for {variant:?}"));
        }
    }

    Ok(())
}
