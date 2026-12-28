//! Property-based tests for `id_caps::library_manifest` and `id_caps::pinned_deps`.
//!
//! Covers `LibraryManifest::parse` KDL profile parsing, purity predicates,
//! kind/build-mode/source-url validation, and `PinnedDeps` / `VerifiedClosure`
//! / `DepRead` / `UrlImport` content-addressed verification and early-cutoff
//! key invariants.

use std::collections::BTreeMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, MAX_PINNED_DEPS, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

fn content_id(bytes: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|e| TestCaseError::fail(format!("{e:?}")))
}

proptest! {
    #[test]
    fn prop_pinned_deps_verify_dep_read_and_closure_key_stability(
        prog_a in prop::collection::vec(any::<u8>(), 1..32),
        prog_b in prop::collection::vec(any::<u8>(), 1..32),
        dep1_bytes in prop::collection::vec(any::<u8>(), 1..32),
        dep2_bytes in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let p_a = content_id(&prog_a)?;
        let p_b = content_id(&prog_b)?;
        let d1 = content_id(&dep1_bytes)?;
        let d2 = content_id(&dep2_bytes)?;

        let toml = format!(
            "[dependencies.pinned]\nalpha = \"{d1}\"\nbeta = \"{d2}\"\n"
        );
        let deps = PinnedDeps::from_toml(&toml)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(deps.pins().len(), 2);

        let mut store = BTreeMap::new();
        store.insert(d1, dep1_bytes.clone());
        store.insert(d2, dep2_bytes.clone());

        let dispatch = ProfileDispatch::default();
        let closure1 = deps
            .verify(&p_a, &dispatch, |id| store.get(id).cloned())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let closure2 = deps
            .verify(&p_a, &dispatch, |id| store.get(id).cloned())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(closure1.closure_key(), closure2.closure_key());

        let closure_b = deps
            .verify(&p_b, &dispatch, |id| store.get(id).cloned())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        if p_a != p_b {
            prop_assert_ne!(closure1.closure_key(), closure_b.closure_key());
        }

        // DepRead serves only verified pins by name or digest.
        let reader = closure1.dep_read();
        prop_assert_eq!(reader.by_name("alpha"), Some(dep1_bytes.as_slice()));
        prop_assert_eq!(reader.by_name("beta"), Some(dep2_bytes.as_slice()));
        prop_assert_eq!(reader.by_name("gamma"), None);
        prop_assert_eq!(reader.by_digest(&d1), Some(dep1_bytes.as_slice()));

        // Tampered bytes fail closed with Mismatch.
        let mut bad_bytes = dep1_bytes.clone();
        bad_bytes.push(0xFF);
        let mismatch = deps.verify(&p_a, &dispatch, |id| {
            if id == &d1 {
                Some(bad_bytes.clone())
            } else {
                store.get(id).cloned()
            }
        });
        prop_assert_eq!(
            mismatch,
            Err(PinnedDepError::Mismatch {
                name: "alpha".to_owned(),
            })
        );

        // Missing bytes fail closed with Missing.
        let missing = deps.verify(&p_a, &dispatch, |_| None);
        prop_assert_eq!(
            missing,
            Err(PinnedDepError::Missing {
                name: "alpha".to_owned(),
            })
        );
    }

    #[test]
    fn prop_url_import_status_transitions_only_on_matching_bytes(
        payload in prop::collection::vec(any::<u8>(), 1..32),
        other in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let pin = content_id(&payload)?;
        let pin_text = pin.to_string();
        let dispatch = ProfileDispatch::default();

        let mut imp = UrlImport::new("https://cdn.example.com/lib.wasm", &pin_text)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(imp.url(), "https://cdn.example.com/lib.wasm");
        prop_assert_eq!(imp.status(), RequirementStatus::DeclaredNotChecked);

        if other != payload {
            prop_assert!(imp.verify(&dispatch, &other).is_err());
            prop_assert_eq!(imp.status(), RequirementStatus::DeclaredNotChecked);
        }

        prop_assert_eq!(imp.verify(&dispatch, &payload), Ok(()));
        prop_assert_eq!(imp.status(), RequirementStatus::Verified);
    }

    #[test]
    fn prop_library_manifest_pure_and_required_variants(
        lib_name in "[a-z][a-z0-9-]{1,10}",
        major in 0u32..10,
        minor in 0u32..10,
        patch in 0u32..10,
        include_time_now in any::<bool>(),
    ) {
        let version = format!("{major}.{minor}.{patch}");
        let platform_block = if include_time_now {
            "    platform {\n        requires \"time.now\" version=1\n    }\n"
        } else {
            ""
        };
        let kdl = format!(
            "library \"{lib_name}\" version=\"{version}\" {{\n\
             \x20   kind \"source-library\"\n\
             \x20   build-mode \"compile-in\"\n\
             \x20   hash \"blake3:deadbeef\"\n\
             \x20   license \"MIT\"\n\
             {platform_block}\
             }}\n"
        );

        let parsed = LibraryManifest::parse(&kdl)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(&parsed.name, &lib_name);
        prop_assert_eq!(&parsed.version, &version);
        prop_assert_eq!(parsed.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(parsed.build_mode, BuildMode::CompileIn);
        prop_assert!(!parsed.is_url_library());
        prop_assert_eq!(parsed.is_pure(), !include_time_now);
        prop_assert_eq!(parsed.requires("time.now"), include_time_now);
        prop_assert_eq!(
            parsed.pinned_version("time.now"),
            if include_time_now { Some(1) } else { None }
        );
        if !include_time_now {
            prop_assert!(parsed.is_structurally_pure(&PROVIDER_REGISTRY));
        }
    }
}

#[test]
fn library_manifest_and_pinned_deps_rejections() {
    // World kind, unknown capability, and wildcard requirement rejected.
    let world_kind = r#"
library "bad" version="1.0.0" {
    kind "world"
    build-mode "compile-in"
    hash "blake3:abc"
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(world_kind).is_err());

    let wildcard_req = r#"
library "bad" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:abc"
    license "MIT"
    platform {
        requires "*"
    }
}
"#;
    assert!(LibraryManifest::parse(wildcard_req).is_err());

    // PinnedDeps name, count, and non-digest rejections.
    assert_eq!(
        PinnedDeps::from_toml("[dependencies.pinned]\nfoo = \"not-a-digest\"\n"),
        Err(PinnedDepError::NotADigest {
            name: "foo".to_owned(),
        })
    );
    let sample_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"x");
    assert!(sample_id.is_ok());
    if let Ok(cid) = sample_id {
        assert_eq!(
            PinnedDeps::new([("".to_owned(), cid)]),
            Err(PinnedDepError::BadName)
        );
        assert_eq!(
            PinnedDeps::new([("a".repeat(MAX_DEP_NAME_BYTES + 1), cid)]),
            Err(PinnedDepError::BadName)
        );
        let too_many: Vec<(String, ContentId)> = (0..=MAX_PINNED_DEPS)
            .map(|i| (format!("dep-{i}"), cid))
            .collect();
        assert_eq!(PinnedDeps::new(too_many), Err(PinnedDepError::TooMany));
    }
}
