#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{Consistency, ModeChoices, ReadMode};

#[test]
fn read_mode_and_consistency_names_are_stable() {
    assert_eq!(ReadMode::Live.name(), "live");
    assert_eq!(ReadMode::Materialized.name(), "materialized");
    assert_eq!(Consistency::PerRequest.name(), "per_request");
}

#[test]
fn mode_choices_tracks_per_relation_modes_and_errors_on_unknown() {
    let mut choices = ModeChoices::new();
    choices.choose("items", ReadMode::Live);
    choices.choose("snapshots", ReadMode::Materialized);

    assert_eq!(choices.mode_for("items").unwrap(), ReadMode::Live);
    assert_eq!(
        choices.mode_for("snapshots").unwrap(),
        ReadMode::Materialized
    );
    assert!(choices.mode_for("unregistered").is_err());

    choices.choose("items", ReadMode::Materialized);
    assert_eq!(choices.mode_for("items").unwrap(), ReadMode::Materialized);
}
