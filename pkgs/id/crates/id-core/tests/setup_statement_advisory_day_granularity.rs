#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::setup_statement::{AdvisoryDay, SECONDS_PER_DAY, SetupError};

#[test]
fn advisory_day_rounds_containing_and_enforces_published_granularity() {
    let start = SECONDS_PER_DAY * 20_000;
    assert_eq!(AdvisoryDay::containing(start).unix_seconds(), start);
    assert_eq!(
        AdvisoryDay::containing(start + 12_345).unix_seconds(),
        start
    );
    assert_eq!(
        AdvisoryDay::containing(start + SECONDS_PER_DAY - 1).unix_seconds(),
        start
    );

    assert_eq!(
        AdvisoryDay::from_published(start).unwrap().unix_seconds(),
        start
    );
    assert_eq!(
        AdvisoryDay::from_published(start + 1),
        Err(SetupError::NotDayGranular(start + 1))
    );
    assert_eq!(
        AdvisoryDay::from_published(start + SECONDS_PER_DAY - 1),
        Err(SetupError::NotDayGranular(start + SECONDS_PER_DAY - 1))
    );
}
