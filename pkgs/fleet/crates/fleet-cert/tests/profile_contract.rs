#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::profile::{
    CustomProfile, MAX_CUSTOM_VALIDITY_DAYS, is_tailnet_ip, leaf_profile, leaf_profiles,
    resolve_profile,
};
use std::net::IpAddr;

#[test]
fn leaf_profiles_custom_scaffold_and_tailnet_ips() {
    assert_eq!(MAX_CUSTOM_VALIDITY_DAYS, 1095);

    let profiles = leaf_profiles();
    assert!(!profiles.is_empty());
    let first = &profiles[0];
    let fetched = leaf_profile(first.name).unwrap();
    assert_eq!(fetched.name, first.name);

    let resolved = resolve_profile(first.name).unwrap();
    assert_eq!(resolved.name, first.name);
    assert!(leaf_profile("nonexistent-profile-xyz").is_err());

    let custom = CustomProfile::scaffold("team-service");
    let custom_resolved = custom.validate().unwrap();
    assert!(custom_resolved.is_custom);
    assert_eq!(custom_resolved.name, "team-service");

    let tailnet_v4: IpAddr = "100.64.0.1".parse().unwrap();
    let public_v4: IpAddr = "8.8.8.8".parse().unwrap();
    assert!(is_tailnet_ip(&tailnet_v4));
    assert!(!is_tailnet_ip(&public_v4));
}
