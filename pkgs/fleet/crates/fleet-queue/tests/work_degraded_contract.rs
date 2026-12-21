use fleet_queue::work::degraded::{FailureLeg, Mode, ModeLine};

#[test]
fn failure_legs_map_to_distinct_degraded_modes() {
    assert_eq!(Mode::default(), Mode::Normal);
    assert_eq!(
        Mode::for_failed_leg(FailureLeg::GitHubWrite),
        Mode::GhWriteDegraded
    );
    assert_eq!(
        Mode::for_failed_leg(FailureLeg::GitHubRead),
        Mode::GhReadDegraded
    );
    assert_eq!(Mode::for_failed_leg(FailureLeg::Database), Mode::DbDegraded);

    let labels = [
        Mode::Normal.label(),
        Mode::GhWriteDegraded.label(),
        Mode::GhReadDegraded.label(),
        Mode::DbDegraded.label(),
    ];
    for (i, a) in labels.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &labels[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn mode_line_json_carries_verb_mode_and_route() {
    let line = ModeLine {
        verb: "claim",
        mode: Mode::DbDegraded,
        route: "local_replica",
    };
    let val = line.json_value();
    assert_eq!(val["verb"], "claim");
    assert_eq!(val["mode"], Mode::DbDegraded.label());
    assert_eq!(val["route"], "local_replica");
}
