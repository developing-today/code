//! Property-based tests for `runtime_memo` (`RuntimeMemoKey`,
//! `RuntimeMemoRecord`, `RuntimeMemoSlot`) and `input_framing`
//! (`InputAssembler`, `Limits`, `ReplyFilter`).
//!
//! Refs #20785.

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};
use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSlot,
    RuntimeMemoSlotError,
};
use proptest::prelude::*;

struct ConsumePrefix(u8);

impl ReplyFilter for ConsumePrefix {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.first().copied() == Some(self.0) {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

fn arb_memo_input() -> impl Strategy<Value = RuntimeMemoInput> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(visibility_scope, program, runtime_profile, state, input)| RuntimeMemoInput {
                visibility_scope,
                program,
                runtime_profile,
                state,
                input,
            },
        )
}

proptest! {
    #[test]
    fn runtime_memo_key_and_slot_enforce_scope_fuel_and_payload_integrity(
        input in arb_memo_input(),
        entrypoint in "[a-zA-Z0-9_.:/-]{1,64}",
        fuel_spent in 0_u64..1_000_000,
        fuel_ceiling in 0_u64..1_000_000,
        payload in prop::collection::vec(any::<u8>(), 0..128),
        max_bytes in 0_usize..160,
    ) {
        let Ok(key1) = RuntimeMemoKey::derive(input, &entrypoint) else {
            return Err(TestCaseError::fail("valid ASCII entrypoint must derive key"));
        };
        let Ok(key2) = RuntimeMemoKey::derive(input, &entrypoint) else {
            return Err(TestCaseError::fail("key derivation must be deterministic"));
        };
        prop_assert_eq!(key1, key2);
        prop_assert_eq!(key1.bytes(), key2.bytes());

        // Empty or over-64-byte or whitespace entrypoints are rejected.
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &"a".repeat(65)),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, "bad space"),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        // Record verification checks call identity, fuel ceiling, and payload digest.
        let rec = RuntimeMemoRecord::from_execution(key1, fuel_spent, &payload);
        prop_assert_eq!(rec.call(), key1);
        prop_assert_eq!(rec.fuel_spent(), fuel_spent);
        if fuel_spent > fuel_ceiling {
            prop_assert_eq!(
                rec.verify(key1, fuel_ceiling, &payload),
                Err(RuntimeMemoError::FuelCeiling)
            );
        } else {
            prop_assert_eq!(rec.verify(key1, fuel_ceiling, &payload), Ok(()));
            let mut altered = payload.clone();
            altered.push(0xFF);
            prop_assert_eq!(
                rec.verify(key1, fuel_ceiling, &altered),
                Err(RuntimeMemoError::ResultMismatch)
            );
        }

        // Slot enforces scope isolation and max_result_bytes.
        let mut slot = RuntimeMemoSlot::new(input.visibility_scope, max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);

        let mut foreign = input;
        foreign.visibility_scope[0] ^= 0x01;
        prop_assert_eq!(
            slot.store_execution(foreign, &entrypoint, fuel_spent, &payload),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let stored = slot.store_execution(input, &entrypoint, fuel_spent, &payload);
        if payload.len() > max_bytes {
            prop_assert_eq!(stored, Err(RuntimeMemoSlotError::ResultTooLarge));
            prop_assert!(slot.is_empty());
        } else {
            prop_assert_eq!(stored, Ok(()));
            prop_assert!(!slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), payload.len());
            let looked = slot.lookup(input, &entrypoint, fuel_ceiling);
            if fuel_spent > fuel_ceiling {
                prop_assert_eq!(looked, Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling)));
            } else {
                prop_assert_eq!(looked, Ok(Some(payload.as_slice())));
            }
            slot.clear();
            prop_assert!(slot.is_empty());
            prop_assert_eq!(slot.lookup(input, &entrypoint, fuel_spent), Ok(None));
        }
    }

    #[test]
    fn input_assembler_is_chunking_invariant_for_utf8_and_csi_streams(
        text in "[a-zA-Z0-9\u{00e9}\u{2603}\u{1f600}]{1,32}",
        chunk_sizes in prop::collection::vec(1_usize..7, 1..20),
    ) {
        let mut stream = Vec::new();
        stream.extend_from_slice(text.as_bytes());
        stream.extend_from_slice(b"\x1b[A");
        stream.extend_from_slice(b"\x1b[1;5C");

        let now = Instant::now();
        let mut whole = InputAssembler::new(Limits::default());
        let Ok(expected) = whole.push(&stream, now) else {
            return Err(TestCaseError::fail("valid UTF-8 + CSI stream must assemble"));
        };
        prop_assert_eq!(whole.finish(), Ok(()));
        prop_assert!(whole.is_empty());

        let mut chunked = InputAssembler::new(Limits::default());
        let mut actual = Vec::new();
        let mut pos = 0;
        let mut idx = 0;
        while pos < stream.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = (pos + step).min(stream.len());
            let Ok(mut out) = chunked.push(&stream[pos..end], now) else {
                return Err(TestCaseError::fail("chunked valid stream must assemble"));
            };
            actual.append(&mut out);
            pos = end;
            idx += 1;
        }
        prop_assert_eq!(chunked.finish(), Ok(()));
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn input_assembler_enforces_deadline_eof_filter_and_queue_loss(
        deadline_ms in 10_u64..500,
    ) {
        let limits = Limits::new(16, Duration::from_millis(deadline_ms));
        let start = Instant::now();

        // Incomplete CSI sequence fails on EOF.
        let mut eof_asm = InputAssembler::new(limits);
        prop_assert_eq!(eof_asm.push(b"\x1b[1;", start), Ok(Vec::new()));
        prop_assert_eq!(eof_asm.pending_len(), 4);
        prop_assert_eq!(
            eof_asm.finish(),
            Err(AssemblyError::IncompleteToken {
                token: b"\x1b[1;".to_vec(),
                reason: IncompleteReason::Eof,
            })
        );

        // Incomplete token past deadline fails with IncompleteReason::Deadline.
        let mut dl_asm = InputAssembler::new(limits);
        prop_assert_eq!(dl_asm.push(b"\x1b[", start), Ok(Vec::new()));
        let after = start + Duration::from_millis(deadline_ms);
        prop_assert_eq!(
            dl_asm.check_deadline(after),
            Err(AssemblyError::IncompleteToken {
                token: b"\x1b[".to_vec(),
                reason: IncompleteReason::Deadline,
            })
        );

        // push_filtered drops consumed tokens while preserving remaining order.
        let mut filt_asm = InputAssembler::new(limits);
        let mut filter = ConsumePrefix(b'x');
        let Ok(kept) = filt_asm.push_filtered(b"axbxc", start, &mut filter) else {
            return Err(TestCaseError::fail("filtered push must succeed"));
        };
        prop_assert_eq!(kept, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);

        // queue_lost clears pending buffer and returns AssemblyError::QueueLoss.
        prop_assert_eq!(filt_asm.push(b"\x1b[", start), Ok(Vec::new()));
        prop_assert_eq!(filt_asm.queue_lost(), AssemblyError::QueueLoss);
        prop_assert!(filt_asm.is_empty());
    }
}
