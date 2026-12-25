use idp_provider::time_source_lint::{
    EpochExtraction, TimePurpose, TimeRule, TimeSource, TimeUse, lint_time_use,
};

fn u(name: &str, purpose: TimePurpose, source: TimeSource, epoch: EpochExtraction) -> TimeUse {
    TimeUse {
        name: name.into(),
        purpose,
        source,
        epoch_extraction: epoch,
    }
}

#[test]
fn instant_duration_measurement_passes() {
    assert!(
        lint_time_use(&u(
            "t",
            TimePurpose::DurationMeasurement,
            TimeSource::Instant,
            EpochExtraction::None
        ))
        .is_empty()
    );
}

#[test]
fn systemtime_duration_measurement_is_flagged() {
    let f = lint_time_use(&u(
        "t",
        TimePurpose::DurationMeasurement,
        TimeSource::SystemTime,
        EpochExtraction::Handled,
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == TimeRule::DurationMeasuredWithSystemTime)
    );
}

#[test]
fn wall_clock_timestamp_with_systemtime_passes() {
    assert!(
        lint_time_use(&u(
            "t",
            TimePurpose::WallClockTimestamp,
            TimeSource::SystemTime,
            EpochExtraction::Handled
        ))
        .is_empty()
    );
}

#[test]
fn unwrap_on_epoch_duration_is_flagged() {
    let f = lint_time_use(&u(
        "t",
        TimePurpose::WallClockTimestamp,
        TimeSource::SystemTime,
        EpochExtraction::Unwrap,
    ));
    assert!(f.iter().any(|x| x.rule == TimeRule::UnwrapOnEpochDuration));
}

#[test]
fn handled_epoch_extraction_passes() {
    assert!(
        lint_time_use(&u(
            "t",
            TimePurpose::WallClockTimestamp,
            TimeSource::SystemTime,
            EpochExtraction::Handled
        ))
        .is_empty()
    );
}
