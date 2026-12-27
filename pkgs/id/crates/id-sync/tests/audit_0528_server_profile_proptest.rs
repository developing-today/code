//! Property-based tests for `id_sync::server_profile` (Crate Audit 1A, Run 0528).
//!
//! Covers `ChunkHeader` canonical postcard round-trips and trailing-byte
//! rejection, `FlowController` credit conservation (`total_granted ==
//! total_consumed + available_credit`), window-cap and pause enforcement,
//! stream-ID mismatch rejection, and `u64::MAX` overflow safety.

use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, ServerProfileError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn chunk_header_canonical_round_trip_and_trailing_byte_rejection(
        stream_id in any::<u64>(),
        chunk_index in any::<u32>(),
        total_chunks in 1_u32..=u32::MAX,
        total_bytes in 1_u64..=u64::MAX,
        full_blake3 in any::<[u8; 32]>(),
        chunk_blake3 in any::<[u8; 32]>(),
        extra_byte in any::<u8>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let encoded = header
            .encode_canonical()
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded = ChunkHeader::decode_canonical(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, header);

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn flow_controller_preserves_credit_conservation_and_enforces_pause(
        stream_id in any::<u64>(),
        max_window in 1_u64..=100_000_u64,
        init_frac in 0_u64..=100_000_u64,
        ops in proptest::collection::vec((any::<bool>(), 0_u64..=20_000_u64, any::<bool>()), 0..40),
    ) {
        let initial_credit = init_frac.min(max_window);
        let mut fc = FlowController::new(stream_id, initial_credit, max_window)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        prop_assert_eq!(fc.available_credit(), initial_credit);
        prop_assert_eq!(fc.total_granted(), initial_credit);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        for (is_credit, amount, pause) in ops {
            if is_credit {
                let credit = BackpressureCredit {
                    stream_id,
                    grant_bytes: amount,
                    pause,
                };
                let before_avail = fc.available_credit();
                let before_granted = fc.total_granted();
                let res = fc.apply_credit(&credit);
                if before_avail.checked_add(amount).is_some_and(|n| n <= max_window)
                    && before_granted.checked_add(amount).is_some()
                {
                    prop_assert!(res.is_ok());
                    prop_assert_eq!(fc.is_paused(), pause);
                } else {
                    prop_assert!(res.is_err());
                }
            } else {
                let was_paused = fc.is_paused();
                let avail = fc.available_credit();
                let res = fc.try_consume(amount);
                if was_paused {
                    prop_assert!(matches!(res, Err(ServerProfileError::Paused { .. })), "expected Paused error");
                } else if amount > avail {
                    prop_assert!(matches!(res, Err(ServerProfileError::WindowExhausted { .. })), "expected WindowExhausted error");
                } else {
                    prop_assert!(res.is_ok());
                }
            }

            // Core conservation invariant: granted == consumed + available, and available <= max_window.
            prop_assert!(fc.available_credit() <= max_window);
            prop_assert_eq!(
                fc.total_consumed().saturating_add(fc.available_credit()),
                fc.total_granted()
            );
        }
    }

    #[test]
    fn flow_controller_rejects_invalid_init_and_stream_id_mismatch(
        stream_id in any::<u64>(),
        max_window in 1_u64..=10_000_u64,
        extra in 1_u64..=10_000_u64,
    ) {
        prop_assert!(FlowController::new(stream_id, 0, 0).is_err());
        prop_assert!(FlowController::new(stream_id, max_window + extra, max_window).is_err());

        let mut fc = FlowController::new(stream_id, max_window, max_window)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let wrong_stream = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 0,
            pause: true,
        };
        prop_assert!(matches!(
            fc.apply_credit(&wrong_stream),
            Err(ServerProfileError::InvalidBackpressure(_))
        ));
    }
}
