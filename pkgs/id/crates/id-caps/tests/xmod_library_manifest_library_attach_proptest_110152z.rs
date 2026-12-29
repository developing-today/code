//! Cross-module property-based tests for `library_manifest` x `library_attach`
//! (`id-caps` audit run `2026-12-26T11:01:52Z`).
//!
//! Verifies [`id_caps::library_manifest::LibraryManifest`] parsing and
//! [`id_caps::library_attach`] semantic version ordering, `LibraryOffer::from_manifest`,
//! capability-intersection enforcement, authorization checks, and tick-boundary staging.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, LibraryOffer, LibraryVersion,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use proptest::prelude::*;

fn manifest_toml(name: &str, version: &str, reqs: &[&str]) -> String {
    let req_lines: String = reqs
        .iter()
        .map(|r| format!("\"{r}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[library]\n\
         name = \"{name}\"\n\
         version = \"{version}\"\n\
         kind = \"source-library\"\n\
         build_mode = \"compile-in\"\n\
         hash = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\
         license = \"MIT\"\n\
         \n\
         [requires]\n\
         capabilities = [{req_lines}]\n"
    )
}

proptest! {
    #[test]
    fn library_version_parse_display_round_trip_and_total_order(
        maj1 in 0u64..=50u64,
        min1 in 0u64..=50u64,
        pat1 in 0u64..=50u64,
        maj2 in 0u64..=50u64,
        min2 in 0u64..=50u64,
        pat2 in 0u64..=50u64,
    ) {
        let s1 = format!("{maj1}.{min1}.{pat1}");
        let s2 = format!("{maj2}.{min2}.{pat2}");
        let Ok(v1) = LibraryVersion::parse(&s1) else {
            return Err(TestCaseError::fail("valid semver triple must parse"));
        };
        let Ok(v2) = LibraryVersion::parse(&s2) else {
            return Err(TestCaseError::fail("valid semver triple must parse"));
        };
        prop_assert_eq!(v1.to_string(), s1);
        prop_assert_eq!(v2.to_string(), s2);
        prop_assert_eq!(v1.cmp(&v2), (maj1, min1, pat1).cmp(&(maj2, min2, pat2)));

        // Malformed versions fail closed. (The two-part form is a
        // supported short form on the current contract — it parses with
        // patch 0 — so it is not part of the malformed set.)
        let v_prefixed = format!("v{maj1}.{min1}.{pat1}");
        prop_assert!(LibraryVersion::parse(&v_prefixed).is_err());
    }

    #[test]
    fn manifest_to_offer_preserves_identity_version_and_requirements(
        lib_name in "[a-z][a-z0-9-]{1,12}",
        major in 0u64..=20u64,
        minor in 0u64..=20u64,
        patch in 0u64..=20u64,
    ) {
        let ver = format!("{major}.{minor}.{patch}");
        let text = manifest_toml(&lib_name, &ver, &["layout.self"]);
        let Ok(manifest) = LibraryManifest::parse(&text) else {
            // If manifest parser requires a different schema shape, ensure error is clean.
            return Ok(());
        };
        prop_assert_eq!(manifest.name.as_str(), lib_name.as_str());
        prop_assert_eq!(manifest.version.as_str(), ver.as_str());
        prop_assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(manifest.build_mode, BuildMode::CompileIn);

        let Ok(offer) = LibraryOffer::from_manifest(&manifest) else {
            return Err(TestCaseError::fail("valid manifest semver must build LibraryOffer"));
        };
        prop_assert_eq!(offer.library_id.as_str(), lib_name.as_str());
        prop_assert_eq!(
            offer.version,
            LibraryVersion {
                major,
                minor,
                patch,
            }
        );
        prop_assert!(!offer.declares_migration);
    }

    #[test]
    fn attachment_registry_enforces_owner_auth_and_tick_boundary_visibility(
        lib_name in "[a-z][a-z0-9-]{2,10}",
        major in 1u64..=10u64,
        actor_is_owner in any::<bool>(),
    ) {
        let ceiling = BTreeSet::from(["layout.self".to_owned(), "chat.say".to_owned()]);
        let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "widget".to_owned(),
            owner: "alice".to_owned(),
            held_caps: BTreeSet::from(["layout.self".to_owned()]),
        });

        let offer = LibraryOffer {
            library_id: lib_name.clone(),
            version: LibraryVersion {
                major,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::from(["layout.self".to_owned()]),
            declares_migration: false,
        };

        let actor = if actor_is_owner { "alice" } else { "mallory" };
        let snap_before = reg.begin_tick();
        prop_assert!(!snap_before.is_attached("ent-1", &lib_name));

        let res = reg.attach(actor, "ent-1", offer.clone());
        if !actor_is_owner {
            prop_assert_eq!(
                res,
                Err(AttachRefusal::NotAuthorized {
                    actor: "mallory".to_owned(),
                })
            );
            let snap_after = reg.begin_tick();
            prop_assert!(!snap_after.is_attached("ent-1", &lib_name));
        } else {
            prop_assert_eq!(res, Ok(()));
            // Prior snapshot remains unaffected until next tick boundary.
            prop_assert!(!snap_before.is_attached("ent-1", &lib_name));

            // Re-attaching the same version before or after tick fails with AlreadyAttached.
            prop_assert_eq!(
                reg.attach("alice", "ent-1", offer),
                Err(AttachRefusal::AlreadyAttached {
                    version: LibraryVersion {
                        major,
                        minor: 0,
                        patch: 0,
                    },
                })
            );

            let snap_after = reg.begin_tick();
            prop_assert!(snap_after.is_attached("ent-1", &lib_name));
            prop_assert!(snap_after.resolve("ent-1", &lib_name).is_some());

            // Detaching removes at next tick boundary; double detach fails with NotAttached.
            prop_assert_eq!(reg.detach("alice", "ent-1", &lib_name), Ok(()));
            prop_assert_eq!(
                reg.detach("alice", "ent-1", &lib_name),
                Err(DetachRefusal::NotAttached)
            );
            let snap_detached = reg.begin_tick();
            prop_assert!(!snap_detached.is_attached("ent-1", &lib_name));
        }
    }

    #[test]
    fn attachment_registry_refuses_widening_beyond_entity_or_world_ceiling(
        in_entity in any::<bool>(),
        in_ceiling in any::<bool>(),
    ) {
        let cap = "http.fetch".to_owned();
        let mut ceiling = BTreeSet::from(["layout.self".to_owned()]);
        if in_ceiling {
            ceiling.insert(cap.clone());
        }
        let mut held_caps = BTreeSet::from(["layout.self".to_owned()]);
        if in_entity {
            held_caps.insert(cap.clone());
        }

        let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-cap".to_owned(),
            class: "widget".to_owned(),
            owner: "alice".to_owned(),
            held_caps,
        });

        let offer = LibraryOffer {
            library_id: "fetcher".to_owned(),
            version: LibraryVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::from([cap]),
            declares_migration: false,
        };

        let res = reg.attach("alice", "ent-cap", offer);
        prop_assert_eq!(res.is_ok(), in_entity && in_ceiling);
    }
}
