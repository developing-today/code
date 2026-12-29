//! Property-based tests for `id_worlds::input_framing`:
//! chunk-split invariance across UTF-8 / CSI / SS3 / legacy-Alt tokens,
//! `ReplyFilter` ordering preservation, deadline & EOF boundaries, and
//! fatal framing error classification (`Refs #20785`).

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, INCOMPLETE_TOKEN_DEADLINE, IncompleteReason, InputAssembler, Limits,
    MAX_TOKEN_BYTES, ReplyDisposition, ReplyFilter,
};
use proptest::prelude::*;

struct PrefixConsumeFilter(&'static [u8]);

impl ReplyFilter for PrefixConsumeFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(self.0) {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

fn csi_param_byte() -> impl Strategy<Value = u8> {
    0x20_u8..=0x3f_u8
}

fn csi_final_byte() -> impl Strategy<Value = u8> {
    0x40_u8..=0x7e_u8
}

fn valid_token_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        // Printable ASCII (excluding ESC 0x1b)
        (0x20_u8..=0x7e_u8).prop_map(|b| vec![b]),
        // Multi-byte UTF-8 Unicode scalar (2, 3, or 4 bytes)
        prop_oneof![
            prop::char::range('\u{0080}', '\u{07ff}'),
            prop::char::range('\u{0800}', '\u{d7ff}'),
            prop::char::range('\u{10000}', '\u{10ffff}'),
        ]
        .prop_map(|ch| {
            let mut buf = [0_u8; 4];
            ch.encode_utf8(&mut buf).as_bytes().to_vec()
        }),
        // CSI sequence: ESC [ <0..12 params> <final>
        (
            proptest::collection::vec(csi_param_byte(), 0..12),
            csi_final_byte(),
        )
            .prop_map(|(params, final_b)| {
                let mut out = Vec::with_capacity(params.len().saturating_add(3));
                out.push(0x1b);
                out.push(b'[');
                out.extend(params);
                out.push(final_b);
                out
            }),
        // SS3 sequence: ESC O <0..6 params> <final>
        (
            proptest::collection::vec(csi_param_byte(), 0..6),
            csi_final_byte(),
        )
            .prop_map(|(params, final_b)| {
                let mut out = Vec::with_capacity(params.len().saturating_add(3));
                out.push(0x1b);
                out.push(b'O');
                out.extend(params);
                out.push(final_b);
                out
            }),
        // Legacy Alt+ASCII (excluding ESC, '[', 'O')
        (0x20_u8..=0x7e_u8)
            .prop_filter("not CSI or SS3 introducer", |&b| b != b'[' && b != b'O')
            .prop_map(|b| vec![0x1b, b]),
    ]
}

#[test]
fn framing_constants_and_defaults_match_contract() {
    assert_eq!(MAX_TOKEN_BYTES, 256);
    assert_eq!(INCOMPLETE_TOKEN_DEADLINE, Duration::from_secs(5));
    let defaults = Limits::default();
    assert_eq!(defaults.max_token_bytes, MAX_TOKEN_BYTES);
    assert_eq!(defaults.incomplete_deadline, INCOMPLETE_TOKEN_DEADLINE);
}

proptest! {
    #[test]
    fn arbitrary_chunk_splits_reassemble_identical_tokens(
        expected in proptest::collection::vec(valid_token_strategy(), 1..20),
        chunk_sizes in proptest::collection::vec(1_usize..9_usize, 1..32),
    ) {
        let mut stream = Vec::new();
        for tok in &expected {
            stream.extend_from_slice(tok);
        }

        let now = Instant::now();
        let mut whole_asm = InputAssembler::default();
        let Ok(whole) = whole_asm.push(&stream, now) else {
            return Err(TestCaseError::fail("whole-stream assembly failed"));
        };
        prop_assert_eq!(&whole, &expected);
        prop_assert!(whole_asm.is_empty());
        prop_assert_eq!(whole_asm.pending_len(), 0);
        prop_assert!(whole_asm.finish().is_ok());

        let mut split_asm = InputAssembler::default();
        let mut emitted = Vec::new();
        let mut cursor = 0_usize;
        let mut idx = 0_usize;
        while cursor < stream.len() {
            let step = chunk_sizes.get(idx % chunk_sizes.len()).copied().unwrap_or(1);
            let next = cursor.saturating_add(step).min(stream.len());
            if let Some(slice) = stream.get(cursor..next) {
                let Ok(mut batch) = split_asm.push(slice, now) else {
                    return Err(TestCaseError::fail("chunked assembly failed"));
                };
                emitted.append(&mut batch);
            }
            cursor = next;
            idx = idx.saturating_add(1);
        }
        prop_assert_eq!(&emitted, &expected);
        prop_assert!(split_asm.is_empty());
        prop_assert!(split_asm.finish().is_ok());
    }

    #[test]
    fn push_filtered_drops_only_probe_replies_preserving_order(
        tokens in proptest::collection::vec(valid_token_strategy(), 1..16),
        split_at in 0_usize..64_usize,
    ) {
        let probe_reply = b"\x1b[?1u".to_vec();
        let mut combined = Vec::new();
        let mut expected_forwarded = Vec::new();
        for (i, tok) in tokens.iter().enumerate() {
            if i % 3 == 0 {
                combined.extend_from_slice(&probe_reply);
            }
            combined.extend_from_slice(tok);
            if !tok.starts_with(b"\x1b[?") {
                expected_forwarded.push(tok.clone());
            }
        }

        let cut = split_at.min(combined.len());
        let (left, right) = combined.split_at(cut);
        let now = Instant::now();
        let mut asm = InputAssembler::default();
        let mut filter = PrefixConsumeFilter(b"\x1b[?");
        let Ok(mut out) = asm.push_filtered(left, now, &mut filter) else {
            return Err(TestCaseError::fail("left filtered push failed"));
        };
        let Ok(mut rest) = asm.push_filtered(right, now, &mut filter) else {
            return Err(TestCaseError::fail("right filtered push failed"));
        };
        out.append(&mut rest);
        prop_assert_eq!(out, expected_forwarded);
        prop_assert!(asm.finish().is_ok());
    }

    #[test]
    fn incomplete_deadline_eof_and_queue_loss_fail_closed(
        deadline_ms in 10_u64..5_000_u64,
        params in proptest::collection::vec(csi_param_byte(), 0..8),
    ) {
        let mut prefix = Vec::with_capacity(params.len().saturating_add(2));
        prefix.push(0x1b);
        prefix.push(b'[');
        prefix.extend(params);

        let limits = Limits::new(MAX_TOKEN_BYTES, Duration::from_millis(deadline_ms));
        let start = Instant::now();

        // Deadline expiry
        let mut asm_deadline = InputAssembler::new(limits);
        let Ok(empty) = asm_deadline.push(&prefix, start) else {
            return Err(TestCaseError::fail("prefix push failed"));
        };
        prop_assert!(empty.is_empty());
        prop_assert_eq!(asm_deadline.pending_len(), prefix.len());
        prop_assert!(asm_deadline
            .check_deadline(start + Duration::from_millis(deadline_ms.saturating_sub(1)))
            .is_ok());
        let expired = asm_deadline.check_deadline(start + Duration::from_millis(deadline_ms));
        prop_assert_eq!(
            expired,
            Err(AssemblyError::IncompleteToken {
                token: prefix.clone(),
                reason: IncompleteReason::Deadline,
            })
        );
        prop_assert!(asm_deadline.is_empty());

        // EOF on pending token
        let mut asm_eof = InputAssembler::new(limits);
        let _ = asm_eof.push(&prefix, start);
        let eof_err = asm_eof.finish();
        prop_assert_eq!(
            eof_err,
            Err(AssemblyError::IncompleteToken {
                token: prefix.clone(),
                reason: IncompleteReason::Eof,
            })
        );
        prop_assert!(asm_eof.is_empty());

        // Queue loss clears pending state
        let mut asm_loss = InputAssembler::new(limits);
        let _ = asm_loss.push(&prefix, start);
        prop_assert_eq!(asm_loss.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(asm_loss.is_empty());
    }

    #[test]
    fn malformed_escape_invalid_utf8_and_token_too_long_rejected(
        limit in 4_usize..32_usize,
        bad_utf8_lead in prop_oneof![0x80_u8..=0xc1_u8, 0xf5_u8..=0xff_u8],
    ) {
        let now = Instant::now();

        // Double ESC is malformed
        let mut asm_esc = InputAssembler::default();
        let esc_err = asm_esc.push(&[0x1b, 0x1b], now);
        prop_assert!(matches!(esc_err, Err(AssemblyError::MalformedEscape { .. })), "expected Err");
        if let Err(err) = esc_err {
            prop_assert!(err.to_string().contains("malformed escape"));
        }

        // Invalid UTF-8 lead byte
        let mut asm_utf8 = InputAssembler::default();
        let utf8_err = asm_utf8.push(&[bad_utf8_lead], now);
        prop_assert!(matches!(utf8_err, Err(AssemblyError::InvalidUtf8 { .. })), "expected Err");
        if let Err(err) = utf8_err {
            prop_assert!(err.to_string().contains("invalid UTF-8"));
        }

        // CSI exceeding custom max_token_bytes
        let mut over = Vec::with_capacity(limit.saturating_add(2));
        over.push(0x1b);
        over.push(b'[');
        over.extend(std::iter::repeat_n(b'1', limit));
        over.push(b'u');
        let mut asm_cap = InputAssembler::new(Limits::new(limit, INCOMPLETE_TOKEN_DEADLINE));
        let cap_err = asm_cap.push(&over, now);
        prop_assert_eq!(cap_err, Err(AssemblyError::TokenTooLong { limit }));
    }
}
