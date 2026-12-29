#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    DO_WRITE_LEASE_HOLDER, FileMode, FileScope, Isolation, JoinCapability,
    MAX_CHECKPOINT_PART_BYTES, WRITE_LEASE_RENEWAL_INTERVAL_MS, WRITE_LEASE_TERM_MS, WorldLimits,
    WorldPolicy, WriteLease,
};

#[test]
fn join_capability_redacts_debug_and_exposes_wire_token() {
    let cap = JoinCapability::from_wire("secret-token-123".to_owned());
    assert_eq!(cap.expose(), "secret-token-123");
    assert_eq!(format!("{cap:?}"), "JoinCapability([REDACTED])");
    assert!(MAX_CHECKPOINT_PART_BYTES > 0);
    assert!(WorldLimits::default().participants > 0);
}

#[test]
fn write_lease_applies_grant_renew_and_revoke_and_validates_writer() {
    assert!(!DO_WRITE_LEASE_HOLDER.is_empty());
    assert!(WRITE_LEASE_TERM_MS > WRITE_LEASE_RENEWAL_INTERVAL_MS);

    let mut lease = WriteLease::bootstrap();
    assert!(lease.is_bootstrap());
    lease.apply_revoke("do", 1, "handoff", 1).unwrap();
    lease.apply_grant("node-1", 2, Some(10_000), 2).unwrap();
    assert!(lease.check_writer("node-1", 2, 5_000).is_ok());
    assert!(lease.check_writer("node-2", 2, 5_000).is_err());
    assert!(lease.check_writer("node-1", 2, 10_001).is_err());

    lease.apply_renew("node-1", 2, 20_000, 3).unwrap();
    assert!(lease.check_writer("node-1", 2, 15_000).is_ok());

    lease.apply_revoke("node-1", 3, "handoff", 4).unwrap();
    assert!(lease.check_writer("node-1", 3, 15_000).is_err());
    assert!(lease.validate_history().is_ok());
}

#[test]
fn world_policy_file_allowed_enforces_scope_and_mode() {
    let policy = WorldPolicy {
        isolation: Isolation::Isolated,
        cross_world_write: false,
        cross_world_forced: false,
        file_scope: FileScope::Confined,
        file_write_override: false,
    };
    assert_eq!(policy.file_scope, FileScope::Confined);
    assert!(policy.file_allowed(FileMode::Read, true));
    assert!(!policy.file_allowed(FileMode::Read, false));
}
