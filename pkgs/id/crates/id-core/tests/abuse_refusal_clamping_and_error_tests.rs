#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{
    RETRY_CAP_MS, RETRY_FLOOR_MS, Refusal, RefusalError, RefusalReason,
};

#[test]
fn refusal_clamps_temporary_delays_and_omits_retry_for_permanent_blocks() {
    let low = Refusal::new(RefusalReason::RateLimited, 5);
    assert_eq!(low.retry_after_ms, Some(RETRY_FLOOR_MS));
    assert_eq!(low.retry_after_secs_ceil(), Some(1));

    let mid = Refusal::new(RefusalReason::BudgetExhausted, 1_001);
    assert_eq!(mid.retry_after_ms, Some(1_001));
    assert_eq!(mid.retry_after_secs_ceil(), Some(2));

    let high = Refusal::new(RefusalReason::Unauthorized, 999_999);
    assert_eq!(high.retry_after_ms, Some(RETRY_CAP_MS));
    assert_eq!(high.retry_after_secs_ceil(), Some(60));

    let blocked = Refusal::new(RefusalReason::BlockedByOperator, 5_000);
    assert_eq!(blocked, Refusal::blocked_by_operator());
    assert_eq!(blocked.retry_after_ms, None);
    assert_eq!(blocked.retry_after_secs_ceil(), None);

    let big = Refusal::new(RefusalReason::RequestTooLarge, 5_000);
    assert_eq!(big, Refusal::request_too_large());
    assert_eq!(big.retry_after_ms, None);

    let err_temp: RefusalError = mid.into();
    assert!(format!("{err_temp}").contains("retry after 1001 ms"));
    let err_perm: RefusalError = blocked.into();
    assert!(format!("{err_perm}").contains("no retry offered"));
}
