//! Additive property-based tests for `id_worlds::world::{audit, clock, util}`
//! (Run `20261224-222901`).

use id_worlds::world::{
    Clock, ManualClock, WorldAuditLog, export_otlp_json, hex_encode, replay_grants,
};
use id_worlds::world_session::decode_hex;
use proptest::prelude::*;

proptest! {
    #[test]
    fn manual_clock_advances_monotonically_and_saturates_without_wrap(
        epoch_ms in any::<u64>(),
        step1 in 0u64..10_000_000u64,
        step2 in 0u64..10_000_000u64,
    ) {
        let clock = ManualClock::new(epoch_ms);
        prop_assert_eq!(clock.now_ms(), epoch_ms);
        let t0 = clock.now_instant();

        clock.advance(step1);
        let expected_1 = epoch_ms.saturating_add(step1);
        prop_assert_eq!(clock.now_ms(), expected_1);
        let t1 = clock.now_instant();
        prop_assert!(t1 >= t0);

        clock.advance(step2);
        let expected_2 = epoch_ms.saturating_add(step1.saturating_add(step2));
        prop_assert_eq!(clock.now_ms(), expected_2);
        let t2 = clock.now_instant();
        prop_assert!(t2 >= t1);

        // Advancing by u64::MAX saturates cleanly at u64::MAX.
        clock.advance(u64::MAX);
        prop_assert_eq!(clock.now_ms(), u64::MAX);
    }

    #[test]
    fn world_hex_encode_is_lowercase_and_roundtrips_with_decode_hex(
        bytes in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let encoded = hex_encode(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert!(encoded.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(decode_hex(&encoded), Some(bytes));
    }

    #[test]
    fn empty_world_audit_log_and_otlp_export_are_well_formed(
        _dummy in 0u8..4u8,
    ) {
        let log = WorldAuditLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);
        prop_assert!(log.records().is_empty());
        prop_assert!(log.to_jsonl().is_empty());

        let grants = replay_grants(&[]);
        prop_assert!(grants.allowed.is_empty());
        prop_assert!(grants.ceiling.is_none());

        let otlp = export_otlp_json(&[]);
        prop_assert!(otlp.is_object());
        prop_assert!(otlp.get("resourceLogs").is_some());
    }
}
