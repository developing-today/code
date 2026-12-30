#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::HostCapacitySnapshot;
use id_worlds::world::hotness::{HotnessBand, HotnessReport};
use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OverloadController, OverloadLevel, OverloadReport,
};

#[test]
fn overload_levels_map_to_monotone_shedding_actions() {
    assert_eq!(OVERLOAD_POLICY_VERSION, 1);

    let healthy = OverloadLevel::Healthy.actions();
    assert!(!healthy.coalesce_replaceable_presence);
    assert!(!healthy.bound_history);
    assert!(!healthy.refuse_new_guest_work);

    let refusing = OverloadLevel::RefusingNewWork.actions();
    assert!(refusing.coalesce_replaceable_presence);
    assert!(refusing.bound_history);
    assert!(refusing.refuse_new_guest_work);
}

#[test]
fn overload_controller_starts_healthy_and_observes_clean_snapshots() {
    let mut ctrl = OverloadController::default();
    assert_eq!(ctrl.report().level, OverloadReport::default().level);

    let hotness = HotnessReport {
        band: HotnessBand::Healthy,
        fired: Vec::new(),
        samples: 0,
    };
    let host = HostCapacitySnapshot::aggregate(&[]);
    let report = ctrl.observe(&hotness, &host);
    assert_eq!(report.level, OverloadLevel::Healthy);
}
