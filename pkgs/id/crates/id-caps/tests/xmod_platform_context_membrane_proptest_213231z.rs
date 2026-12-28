//! Cross-module property-based tests for `platform_context` and `membrane`
//! (`2026-12-26T21:32:31Z`, Refs #4403, Refs #25105).

use id_caps::composition_purity::CompositionMode;
use id_caps::declaration::ContractVersion;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_platform_context_ceiling_grant_require_and_narrow(
        major in 1u32..5,
        minor in 0u32..10,
        ceil_idx in prop::collection::vec(0u8..8, 1..=6),
        req_idx in prop::collection::vec(0u8..8, 0..=6),
        narrow_idx in prop::collection::vec(0u8..8, 0..=6),
    ) {
        let target = PlatformTarget::new("web", ContractVersion { major, minor });
        let ceiling: BTreeSet<String> = ceil_idx.iter().map(|i| format!("cap.{i}")).collect();
        let requested: BTreeSet<String> = req_idx.iter().map(|i| format!("cap.{i}")).collect();
        let narrowed: BTreeSet<String> = narrow_idx.iter().map(|i| format!("cap.{i}")).collect();

        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling.iter().cloned());
        prop_assert_eq!(table.ceiling(&target), Some(&ceiling));

        let manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: requested.clone(),
            targets: vec![target.clone()],
        };
        let violations = check_library(&manifest, &table);
        let grant_res = PlatformContext::grant(&table, target.clone(), requested.iter().cloned());

        if requested.is_subset(&ceiling) {
            prop_assert!(violations.is_empty());
            prop_assert!(grant_res.is_ok());
            if let Ok(ctx) = grant_res {
                prop_assert_eq!(ctx.target(), &target);
                prop_assert_eq!(ctx.granted(), &requested);
                for c in &requested {
                    prop_assert!(ctx.require(c).is_ok());
                }
                prop_assert!(matches!(
                    ctx.require("cap.never_granted"),
                    Err(ContextError::NotGranted(_))
                ));

                let narrow_res = ctx.narrow(narrowed.iter().cloned());
                if narrowed.is_subset(&requested) {
                    prop_assert!(narrow_res.is_ok());
                    if let Ok(sub) = narrow_res {
                        prop_assert_eq!(sub.granted(), &narrowed);
                        prop_assert!(sub.granted().is_subset(ctx.granted()));
                    }
                } else {
                    prop_assert!(matches!(narrow_res, Err(ContextError::Widening(_))));
                }
            }
        } else {
            prop_assert!(!violations.is_empty());
            prop_assert!(matches!(grant_res, Err(ContextError::Ceiling(_))));
        }

        // Unknown target always yields a violation.
        let missing_target = PlatformTarget::new("unknown_os", ContractVersion { major: 9, minor: 0 });
        let bad_manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: BTreeSet::new(),
            targets: vec![missing_target],
        };
        let bad_v = check_library(&bad_manifest, &table);
        prop_assert!(bad_v.iter().any(|v| matches!(v, CeilingViolation::UnknownTarget { .. })), "expected UnknownTarget");
    }

    #[test]
    fn prop_membrane_transitive_revocation_and_depth_invariants(
        chain_len in 1usize..=6,
        revoke_at in 0usize..6,
        boundary_code in 0u8..3,
    ) {
        let boundary = match boundary_code {
            0 => Boundary::from(CompositionMode::Embed),
            1 => Boundary::from(CompositionMode::Integrate),
            _ => Boundary::ExternalBridge,
        };
        prop_assert_eq!(boundary.is_in_process(), !boundary.is_external());
        prop_assert!(!boundary.as_str().is_empty());

        let mut membrane = Membrane::new();
        prop_assert!(membrane.is_empty());

        let root = membrane.grant("world.storage");
        prop_assert!(membrane.is_root(root));
        prop_assert_eq!(membrane.parent(root), None);
        prop_assert_eq!(membrane.depth(root), Some(0));

        let mut chain = vec![root];
        for step in 1..chain_len {
            let parent = chain[step - 1];
            let derived = membrane.derive(parent, boundary, "world.storage");
            prop_assert!(derived.is_ok());
            if let Ok(h) = derived {
                prop_assert!(!membrane.is_root(h));
                prop_assert_eq!(membrane.parent(h), Some(parent));
                prop_assert_eq!(membrane.depth(h), Some(step));
                prop_assert_eq!(membrane.boundary(h), Some(boundary));
                prop_assert_eq!(membrane.capability(h), Some("world.storage"));
                prop_assert!(membrane.children(parent).contains(&h));
                chain.push(h);
            }
        }

        prop_assert_eq!(membrane.len(), chain.len());
        prop_assert_eq!(membrane.live_count(), chain.len());
        prop_assert_eq!(membrane.revoked_count(), 0);

        let cut = revoke_at % chain.len();
        let target = chain[cut];
        let rev = membrane.revoke(target);
        prop_assert!(rev.is_ok());
        if let Ok(invalidated) = rev {
            let expected: BTreeSet<HandleId> = chain[cut..].iter().copied().collect();
            prop_assert_eq!(invalidated, expected);
        }

        // Everything before `cut` remains live; `cut` and descendants are revoked.
        for (i, &h) in chain.iter().enumerate() {
            if i < cut {
                prop_assert!(membrane.is_live(h));
                prop_assert!(membrane.check(h).is_ok());
            } else {
                prop_assert!(!membrane.is_live(h));
                prop_assert!(matches!(membrane.check(h), Err(MembraneError::Revoked(_))));
                // Dead subtree cannot regrow.
                let regrow = membrane.derive(h, boundary, "world.storage");
                prop_assert!(matches!(regrow, Err(MembraneError::Revoked(_))));
            }
        }
        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());

        // Second revocation is idempotent (empty newly-invalidated set).
        let rev2 = membrane.revoke(target);
        prop_assert_eq!(rev2, Ok(BTreeSet::new()));

        // Unknown handle is refused.
        let bogus = HandleId(u64::MAX);
        prop_assert!(matches!(membrane.check(bogus), Err(MembraneError::UnknownHandle(_))));
        prop_assert!(matches!(membrane.revoke(bogus), Err(MembraneError::UnknownHandle(_))));
    }
}
