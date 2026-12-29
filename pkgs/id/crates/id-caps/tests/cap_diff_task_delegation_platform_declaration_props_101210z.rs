#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `cap_diff`, `task_delegation`, and `platform_declaration`
//! (`id-caps` audit batch `20261223-101210z`, Refs #4403, Refs #25105).
//!
//! # ABI Boundary Note
//!
//! Host-side Rust property tests exercising `cap_diff`, `task_delegation`, and
//! `platform_declaration` (`roc_world_platform_declaration`,
//! `gemini_platform_declaration`) strictly above the Roc host ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-world/platform.roc`.
//! No C/Wasm FFI symbols or Roc platform bindings are declared or crossed here.

use ed25519_dalek::SigningKey;
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, MAX_REASON_BYTES, TaskDelegation, delegation_board,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

proptest! {
    #[test]
    fn cap_diff_reflexivity_maximal_idempotence_and_uncomputable(
        a in r"[a-z]{3,10}\.[a-z]{3,10}",
        b in r"[a-z]{3,10}\.[a-z]{3,10}",
    ) {
        prop_assert!(subsumes(&a, &a));
        let set: BTreeSet<&str> = [a.as_str(), b.as_str()].into_iter().collect();
        prop_assert!(covered_by(&set, &a));
        let max1 = maximal_classes(&set);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(max1, max2);

        let same = compare(&set, &set);
        prop_assert!(!same.triggers());
        prop_assert!(same.new_classes.is_empty());

        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(!uncomp.new_classes.is_empty());
    }

    #[test]
    fn task_delegation_board_and_assignee_invariants(
        world in "[a-z][a-z0-9_-]{1,18}",
        board_name in "[a-z][a-z0-9_-]{1,18}",
        role in "[a-z][a-z0-9_-]{1,14}",
    ) {
        let board = delegation_board(&board_name);
        prop_assert_eq!(board.name.as_str(), board_name.as_str());
        prop_assert_eq!(DELEGATION_STATES.len(), 5);
        prop_assert!(MAX_REASON_BYTES >= 1);

        let assignee = Assignee::role(&role);
        prop_assert_eq!(assignee.acting_role(), role.as_str());

        let delegation = TaskDelegation::new(world);
        prop_assert!(delegation.events().is_empty());
        prop_assert!(delegation.assignment(&board_name, 1).is_none());
    }

    #[test]
    fn platform_declaration_sign_verify_and_epoch_monotonicity(
        key_bytes in any::<[u8; 32]>(),
        epoch in 2u64..10_000u64,
        issued_at in 1u64..1_000_000u64,
        use_gemini in any::<bool>(),
    ) {
        prop_assert_eq!(PLATFORM_FORMAT_VERSION, 1);
        prop_assert!(!RESERVED_EXTENSIONS.is_empty());

        let key = SigningKey::from_bytes(&key_bytes);
        // verify_signature checks against the declaration identity's own
        // key, so the identity must be built from the signing key.
        let identity = ProviderIdentity(key.verifying_key().to_bytes());
        let _ = default_surface_identity(BuiltinSurface::Gemini);
        let decl = if use_gemini {
            gemini_platform_declaration(identity, epoch, issued_at)
        } else {
            roc_world_platform_declaration(identity, epoch, issued_at)
        };
        prop_assert!(!decl.canonical_bytes().is_empty());
        prop_assert_eq!(decl.digest().len(), 64);

        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch + 1)).is_err());
    }
}
