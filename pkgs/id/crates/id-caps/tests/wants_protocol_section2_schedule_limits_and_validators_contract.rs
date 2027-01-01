//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `schedule.at` limit
//! constants and `validate_schedule_recurrence` / `validate_schedule_id` boundaries):
//! - `MAX_SCHEDULE_ID_BYTES == 64`, `MAX_SCHEDULE_HORIZON_DAYS == 30`,
//!   `MAX_SCHEDULE_HORIZON_MS == 30 * 86_400_000`, `MAX_SCHEDULE_FIRES_PER_WAKEUP == 64`,
//!   `MAX_SCHEDULE_RECURRENCES == 1024`
//! - `validate_schedule_recurrence`: one-shot `(None, None)` passes; half-specified fails;
//!   `interval_ms` in `1..=MAX_SCHEDULE_HORIZON_MS` and `count` in `2..=MAX_SCHEDULE_RECURRENCES`
//! - `validate_schedule_id`: 1..=64 printable ASCII bytes (`0x20..=0x7e`)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, validate_schedule_id,
    validate_schedule_recurrence,
};

#[test]
fn schedule_limit_constants_and_recurrence_boundaries() {
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 30 * 24 * 60 * 60 * 1000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1024);

    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );

    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), None).is_err());
    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn schedule_id_length_and_printable_ascii_boundaries() {
    assert!(validate_schedule_id(" ").is_ok());
    assert!(validate_schedule_id("~").is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());

    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\nid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());
    assert!(validate_schedule_id("café").is_err());
}
