use std::path::Path;

use fleet_search::server::{
    DEFAULT_SHARD_REFRESH_SECONDS, NO_SNAPSHOT_ID, default_service_config_path,
    resolve_service_config_path,
};

#[test]
fn server_constants_and_config_path_resolution() {
    assert_eq!(NO_SNAPSHOT_ID, "no-snapshot");
    assert_eq!(DEFAULT_SHARD_REFRESH_SECONDS, 60);

    let default_path = default_service_config_path();
    assert!(default_path.to_string_lossy().contains("atlas-search"));

    let explicit = Path::new("/tmp/custom-service.json");
    assert_eq!(resolve_service_config_path(Some(explicit)), explicit);
}
