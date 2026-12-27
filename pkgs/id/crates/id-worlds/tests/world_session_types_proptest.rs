#![allow(missing_docs)]

use std::time::Duration;

use id_worlds::world_session::{
    INVITE_DEFAULT_SECS, INVITE_MAX_SECS, InstallError, InviteError, MAX_ADMIN_TOKEN_BYTES,
    MAX_WORLD_MODULE_BYTES, MAX_WORLD_MODULE_CHUNK_BYTES, SessionConfig, check_invite_bounds,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn check_invite_bounds_accepts_valid_lifetime_and_uses(
        expires in prop::option::of(1u64..=INVITE_MAX_SECS),
        uses in prop::option::of(1u32..=u32::MAX),
    ) {
        prop_assert!(check_invite_bounds(expires, uses).is_ok());
    }

    #[test]
    fn check_invite_bounds_rejects_zero_or_over_max_lifetime(
        over_by in 1u64..=10_000_000u64,
        uses in prop::option::of(1u32..=100u32),
    ) {
        prop_assert!(check_invite_bounds(Some(0), uses).is_err());
        let too_long = INVITE_MAX_SECS.saturating_add(over_by);
        prop_assume!(too_long > INVITE_MAX_SECS);
        prop_assert!(check_invite_bounds(Some(too_long), uses).is_err());
    }

    #[test]
    fn check_invite_bounds_rejects_zero_uses_for_any_valid_lifetime(
        expires in prop::option::of(1u64..=INVITE_MAX_SECS),
    ) {
        prop_assert!(check_invite_bounds(expires, Some(0)).is_err());
    }

    #[test]
    fn session_config_default_and_size_constants_are_consistent(_dummy in 0u8..2u8) {
        prop_assert!(INVITE_DEFAULT_SECS >= 1);
        prop_assert!(INVITE_DEFAULT_SECS <= INVITE_MAX_SECS);
        prop_assert!(MAX_ADMIN_TOKEN_BYTES > 0);
        prop_assert!(MAX_WORLD_MODULE_CHUNK_BYTES > 0);
        prop_assert!(MAX_WORLD_MODULE_BYTES >= MAX_WORLD_MODULE_CHUNK_BYTES);

        let cfg = SessionConfig::default();
        prop_assert!(cfg.join_timeout > Duration::ZERO);
        prop_assert!(cfg.idle_timeout >= cfg.join_timeout);
        prop_assert!(cfg.carrier.is_none());
        prop_assert!(cfg.join_policy.is_none());
    }

    #[test]
    fn invite_and_install_error_debug_and_equality(idx in 0usize..4usize) {
        let invite_errs = [
            InviteError::Disabled,
            InviteError::Unauthorized,
            InviteError::Unavailable,
            InviteError::InvalidBounds("out of range"),
        ];
        let install_errs = [
            InstallError::Disabled,
            InstallError::Unauthorized,
            InstallError::InvalidUpload,
            InstallError::RawModuleDisabled,
        ];
        let inv = invite_errs[idx];
        let inst = install_errs[idx];
        prop_assert_eq!(inv, inv);
        prop_assert_eq!(inst, inst);
        prop_assert!(!format!("{inv:?}").is_empty(), "formatted value should be non-empty");
        prop_assert!(!format!("{inst:?}").is_empty(), "formatted value should be non-empty");
    }
}
