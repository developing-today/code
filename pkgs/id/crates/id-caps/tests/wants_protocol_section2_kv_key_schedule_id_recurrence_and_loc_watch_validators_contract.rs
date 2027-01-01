//! Contract tests for `WANTS_PROTOCOL.md` Section 2 ("Enforced Limits")
//! scalar validators in `id_caps::world_caps`:
//! - `validate_kv_key` (`1..=MAX_KV_KEY_BYTES`, printable ASCII `0x20..=0x7e`)
//! - `validate_schedule_id` (`1..=MAX_SCHEDULE_ID_BYTES`, printable ASCII `0x20..=0x7e`)
//! - `validate_schedule_recurrence` (paired `interval_ms` in `1..=MAX_SCHEDULE_HORIZON_MS`
//!   and `count` in `2..=MAX_SCHEDULE_RECURRENCES`)
//! - `parse_loc_watch_interval_ms` (`loc.watch` default and `loc.watch:<ms>` floor
//!   at `MIN_LOC_WATCH_INTERVAL_MS`)

use id_caps::world_caps::{
    CapError, MAX_KV_KEY_BYTES, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_SCHEDULE_RECURRENCES, MIN_LOC_WATCH_INTERVAL_MS, parse_loc_watch_interval_ms,
    validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};

#[test]
fn validate_kv_key_enforces_section2_length_and_printable_ascii_bounds() {
    assert_eq!(MAX_KV_KEY_BYTES, 256);

    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(" ").is_ok());
    assert!(validate_kv_key("~").is_ok());
    assert!(validate_kv_key("session/user:42").is_ok());

    let max_key = "k".repeat(MAX_KV_KEY_BYTES);
    assert!(validate_kv_key(&max_key).is_ok());

    let over_max_key = "k".repeat(MAX_KV_KEY_BYTES + 1);
    assert!(validate_kv_key(&over_max_key).is_err());

    for invalid in ["\x1f", "\t", "\n", "\r", "\x7f", "caf\u{00e9}"] {
        assert!(
            validate_kv_key(invalid).is_err(),
            "expected kv key {invalid:?} to be rejected"
        );
    }
}

#[test]
fn validate_schedule_id_enforces_section2_length_and_printable_ascii_bounds() {
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);

    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(" ").is_ok());
    assert!(validate_schedule_id("~").is_ok());
    assert!(validate_schedule_id("sched-01_daily").is_ok());

    let max_id = "s".repeat(MAX_SCHEDULE_ID_BYTES);
    assert!(validate_schedule_id(&max_id).is_ok());

    let over_max_id = "s".repeat(MAX_SCHEDULE_ID_BYTES + 1);
    assert!(validate_schedule_id(&over_max_id).is_err());

    for invalid in ["\x1f", "\t", "\n", "\r", "\x7f", "r\u{00e9}cur"] {
        assert!(
            validate_schedule_id(invalid).is_err(),
            "expected schedule id {invalid:?} to be rejected"
        );
    }
}

#[test]
fn validate_schedule_recurrence_enforces_section2_pairing_horizon_and_count_bounds() {
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 30 * 24 * 60 * 60 * 1_000);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1024);

    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), None).is_err());

    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES),
        )
        .is_ok()
    );

    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), Some(0)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn parse_loc_watch_interval_ms_enforces_section2_default_floor_and_syntax() {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:60000"), Ok(60_000));

    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:4999"),
        Err(CapError::bad_args_with(
            "loc.watch interval below the floor"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:0"),
        Err(CapError::bad_args_with(
            "loc.watch interval below the floor"
        ))
    );

    for non_numeric in ["loc.watch:", "loc.watch:abc", "loc.watch:-5000"] {
        assert_eq!(
            parse_loc_watch_interval_ms(non_numeric),
            Err(CapError::bad_args_with(
                "loc.watch interval is not a number"
            )),
            "expected non-numeric error for {non_numeric:?}"
        );
    }

    for foreign in ["loc.position", "loc.watch_extra", "loc.watch/5000"] {
        assert_eq!(
            parse_loc_watch_interval_ms(foreign),
            Err(CapError::bad_args_with("not a loc.watch spec")),
            "expected foreign spec error for {foreign:?}"
        );
    }
}
