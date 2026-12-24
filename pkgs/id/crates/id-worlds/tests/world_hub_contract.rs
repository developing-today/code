#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_hub::{
    DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, ResolveError, WorldInfo, directory_json,
    validate_world_name,
};

#[test]
fn world_name_validation_and_directory_json_shape() {
    assert_eq!(DEFAULT_WORLD_NAME, "lobby");
    assert_eq!(MAX_WORLD_NAME_BYTES, 64);

    assert!(validate_world_name("lobby").is_ok());
    assert!(validate_world_name("team-alpha_1").is_ok());
    assert!(validate_world_name("").is_err());
    assert!(validate_world_name(&"a".repeat(MAX_WORLD_NAME_BYTES + 1)).is_err());
    assert!(validate_world_name("../escape").is_err());

    let limits = HubLimits::default();
    assert!(limits.max_open_worlds > 0);
    assert!(limits.max_sessions > 0);

    for err in [
        ResolveError::UnknownWorld,
        ResolveError::InvalidName,
        ResolveError::Busy,
        ResolveError::TooManyWorlds,
        ResolveError::StorageQuota,
        ResolveError::Unavailable,
    ] {
        assert!(!err.message().is_empty());
    }

    let json = directory_json(
        &[WorldInfo {
            name: "lobby".to_owned(),
            open: true,
            presence: 2,
        }],
        "lobby",
    );
    assert_eq!(json["default"], "lobby");
    assert_eq!(json["worlds"][0]["name"], "lobby");
    assert_eq!(json["worlds"][0]["loaded"], true);
    assert_eq!(json["worlds"][0]["presence"], 2);
}
