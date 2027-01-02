//! Contract tests for `WANTS_PROTOCOL.md` §2.2 (`Enforced Limits` — `chat.history`,
//! `schedule.*`, and `notify` provider-specific limits):
//! - `chat.history`: `MAX_CHAT_HISTORY_LINES` (`64`)
//! - `schedule.*`: `MAX_PENDING_SCHEDULES` (`64`), `MAX_SCHEDULE_ID_BYTES` (`64`),
//!   `MAX_SCHEDULE_HORIZON_DAYS` (`30`), `MAX_SCHEDULE_HORIZON_MS` (`2_592_000_000`),
//!   `MAX_SCHEDULE_FIRES_PER_WAKEUP` (`64`), `MAX_SCHEDULE_RECURRENCES` (`1024`)
//! - `notify`: `MAX_NOTIFY_BURST` (`5`), `NOTIFY_RATE_WINDOW_MS` (`60_000`)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_CHAT_HISTORY_LINES, MAX_NOTIFY_BURST, MAX_PENDING_SCHEDULES, MAX_SCHEDULE_FIRES_PER_WAKEUP,
    MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_SCHEDULE_RECURRENCES, NOTIFY_RATE_WINDOW_MS,
};

#[test]
fn chat_history_schedule_and_notify_limits_match_section_2_2() {
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);

    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
}
