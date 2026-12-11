#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::central::CentralError;
use fleet_kv::sweep::{SweepError, SweepReport};

#[test]
fn sweep_report_empty_counts_and_error_codes() {
    let report = SweepReport {
        swept: Vec::new(),
        waiting: Vec::new(),
    };
    assert_eq!(report.committed(), 0);
    assert_eq!(report.conflicts(), 0);

    let err: SweepError = CentralError::Malformed("bad sweep").into();
    assert!(!err.code().is_empty());
    assert!(!err.to_string().is_empty());
}
