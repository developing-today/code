//! Cross-module property-based tests for `input_framing`, `chat_anchor_render`, and `shell_contract`.
//!
//! Additive audit coverage for `developing-today/code` (`pkgs/id/crates/id-worlds`, Refs #20785).

#![allow(missing_docs)]

use std::time::{Duration, Instant};

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};
use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_VERSION, ShellContract, check_transcript,
};
use proptest::prelude::*;

struct ConsumeCharFilter(u8);

impl ReplyFilter for ConsumeCharFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token == [self.0] {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

proptest! {
    #[test]
    fn input_assembler_chunk_invariance_filtering_and_error_guards(
        ascii in "[a-zA-Z0-9 ]{1,32}",
        drop_char in b'a'..=b'z',
        deadline_ms in 10_u64..=5_000_u64,
    ) {
        let limits = Limits::new(64, Duration::from_millis(deadline_ms));
        let start = Instant::now();

        let mut whole = InputAssembler::new(limits);
        let Ok(tokens_whole) = whole.push(ascii.as_bytes(), start) else {
            return Err(TestCaseError::fail("valid ASCII must assemble"));
        };
        prop_assert!(whole.is_empty());
        prop_assert!(whole.finish().is_ok());

        // Byte-by-byte chunking produces identical tokens.
        let mut chunked = InputAssembler::new(limits);
        let mut tokens_chunked = Vec::new();
        for b in ascii.as_bytes() {
            let Ok(mut out) = chunked.push(&[*b], start) else {
                return Err(TestCaseError::fail("byte-by-byte ASCII must assemble"));
            };
            tokens_chunked.append(&mut out);
        }
        prop_assert_eq!(&tokens_whole, &tokens_chunked);

        // ReplyFilter drops only consumed tokens.
        let mut filtered = InputAssembler::new(limits);
        let mut rf = ConsumeCharFilter(drop_char);
        let Ok(kept) = filtered.push_filtered(ascii.as_bytes(), start, &mut rf) else {
            return Err(TestCaseError::fail("filtered push must succeed"));
        };
        let expected_kept: Vec<Vec<u8>> = tokens_whole
            .into_iter()
            .filter(|t| t.as_slice() != [drop_char])
            .collect();
        prop_assert_eq!(kept, expected_kept);

        // Trailing ESC triggers IncompleteReason::Eof on finish and Deadline after deadline.
        let mut eof_asm = InputAssembler::new(limits);
        prop_assert!(eof_asm.push(b"\x1b", start).is_ok());
        prop_assert_eq!(eof_asm.pending_len(), 1);
        prop_assert!(matches!(
            eof_asm.finish(),
            Err(AssemblyError::IncompleteToken {
                reason: IncompleteReason::Eof,
                ..
            })
        ), "expected Err(AssemblyError::IncompleteToken)");

        let mut dl_asm = InputAssembler::new(limits);
        prop_assert!(dl_asm.push(b"\x1b", start).is_ok());
        let later = start + Duration::from_millis(deadline_ms);
        prop_assert!(matches!(
            dl_asm.check_deadline(later),
            Err(AssemblyError::IncompleteToken {
                reason: IncompleteReason::Deadline,
                ..
            })
        ), "expected Err(AssemblyError::IncompleteToken)");

        // queue_lost returns QueueLoss and clears pending bytes.
        let mut ql_asm = InputAssembler::new(limits);
        prop_assert!(ql_asm.push(b"\x1b", start).is_ok());
        prop_assert_eq!(ql_asm.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(ql_asm.is_empty());
    }

    #[test]
    fn chat_anchor_render_state_sanitization_and_fragment_invariants(
        target_id in "[a-z0-9_-]{3,16}",
        relation in prop_oneof![
            Just("about"),
            Just("anchored-to-part"),
            Just("derived-from"),
            Just("talk-for"),
        ],
        surface in prop::option::of("[a-zA-Z0-9 \t\n\r_-]{1,20}"),
        part_label in prop::option::of("[a-zA-Z0-9 \n_-]{1,12}"),
        fragment in prop::option::of("p[0-9]{1,4}"),
        state_idx in 0_usize..=4_usize,
    ) {
        let state = match state_idx {
            0 => LinkState::Current,
            1 => LinkState::Relocated,
            2 => LinkState::Disputed,
            3 => LinkState::Tombstoned,
            _ => LinkState::Unbound,
        };
        let rendered = render_anchor_header(
            &target_id,
            relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        if state == LinkState::Unbound {
            prop_assert_eq!(rendered, None);
            return Ok(());
        }
        let Some(line) = rendered else {
            return Err(TestCaseError::fail("non-Unbound state must render a header"));
        };
        // Output is always single-line and starts with `anchored: `.
        prop_assert!(line.starts_with("anchored: "));
        prop_assert!(!line.contains('\n'));
        prop_assert!(!line.contains('\r'));

        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        prop_assert!(line.contains(&expected_ref));
        { let __prop_ok = (line.contains(&format!("({relation})"))); prop_assert!(__prop_ok); };

        match state {
            LinkState::Disputed => prop_assert!(line.ends_with(" [disputed]")),
            LinkState::Tombstoned => {
                prop_assert!(line.contains("[deleted]("));
                prop_assert!(line.ends_with(" [tombstoned]"));
            }
            LinkState::Current | LinkState::Relocated => {
                prop_assert!(!line.ends_with(" [disputed]"));
                prop_assert!(!line.ends_with(" [tombstoned]"));
            }
            LinkState::Unbound => {}
        }
    }

    #[test]
    fn shell_contract_embedded_invariants_and_unknown_frame_rejection(
        unknown_kind in "unknown_[a-z]{3,12}",
    ) {
        let Ok(contract) = ShellContract::embedded() else {
            return Err(TestCaseError::fail("embedded shell contract must parse"));
        };
        prop_assert_eq!(contract.version, SHELL_CONTRACT_VERSION);
        prop_assert!(contract.max_frame_bytes > 0);

        let conf = Conformance::new(contract);
        prop_assert_eq!(conf.phase(), Phase::Opening);
        prop_assert!(conf.violations().is_empty());

        let bad_frame = serde_json::json!({ "type": unknown_kind });
        prop_assert!(contract.check_client_frame(&bad_frame, Phase::Opening).is_err());
        prop_assert!(contract.check_server_frame(&bad_frame).is_err());

        // Malformed JSON transcript line returns an error cleanly.
        { let __prop_ok = (check_transcript(contract, "{not valid json\n").is_err()); prop_assert!(__prop_ok); }
    }
}
