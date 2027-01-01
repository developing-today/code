//! ABI.md drift audit (2026-12-26): pure safe Rust `proptest` integration
//! suite for `library_manifest`, `library_resolution`, and `library_attach`;
//! defines no `extern "C"`, `#[no_mangle]`, or `unsafe` FFI symbols and does
//! not drift from `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! Cross-module property-based tests for `library_manifest`, `library_resolution`,
//! and `library_attach` invariants (`id-caps` audit 2026-12-24T18:09:36Z).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{LibraryOffer, LibraryVersion};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, UrlPinError, resolve_import, resolve_import_with_url_bytes,
};
use proptest::prelude::*;

struct MemRegistry {
    manifests: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for MemRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.manifests
            .get(manifest_hash)
            .map(|(m, deps)| RegistryEntry {
                manifest: m,
                dependencies: deps.as_slice(),
            })
    }
}

fn manifest_kdl(name: &str, version: &str, req_pin: Option<u32>) -> String {
    let req_block = match req_pin {
        Some(v) => format!("    platform {{\n        requires \"time.now\" version={v}\n    }}\n"),
        None => String::new(),
    };
    format!(
        "library \"{name}\" version=\"{version}\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"blake3:abcd1234\"\n    license \"MIT\"\n{req_block}}}\n"
    )
}

proptest! {
    #[test]
    fn library_manifest_parse_roundtrips_version_and_purity(
        major in 0u64..100,
        minor in 0u64..100,
        patch in 0u64..100,
        has_req in any::<bool>(),
    ) {
        let ver = format!("{major}.{minor}.{patch}");
        let kdl = manifest_kdl("sample-lib", &ver, has_req.then_some(1));
        let m = LibraryManifest::parse(&kdl).expect("valid KDL manifest must parse");
        prop_assert_eq!(&m.name, "sample-lib");
        prop_assert_eq!(&m.version, &ver);
        prop_assert_eq!(m.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(m.build_mode, BuildMode::CompileIn);
        prop_assert_eq!(m.is_pure(), !has_req);

        let parsed_ver = LibraryVersion::parse(&m.version).expect("semver must parse");
        prop_assert_eq!(parsed_ver.to_string(), m.version.clone());
        let offer = LibraryOffer::from_manifest(&m).expect("offer must build from manifest");
        prop_assert_eq!(offer.version, parsed_ver);
    }

    #[test]
    fn library_version_parse_ordering_is_lexicographic(
        a_maj in 0u64..50,
        a_min in 0u64..50,
        a_pat in 0u64..50,
        b_maj in 0u64..50,
        b_min in 0u64..50,
        b_pat in 0u64..50,
    ) {
        let va = LibraryVersion::parse(&format!("{a_maj}.{a_min}.{a_pat}")).expect("va");
        let vb = LibraryVersion::parse(&format!("{b_maj}.{b_min}.{b_pat}")).expect("vb");
        prop_assert_eq!(va.cmp(&vb), (a_maj, a_min, a_pat).cmp(&(b_maj, b_min, b_pat)));
    }

    #[test]
    fn library_resolution_detects_cycles_and_unknown_manifests(
        ver_a in 1u64..10,
        ver_b in 1u64..10,
    ) {
        let ma = LibraryManifest::parse(&manifest_kdl("lib-a", &format!("{ver_a}.0.0"), None))
            .expect("ma");
        let mb = LibraryManifest::parse(&manifest_kdl("lib-b", &format!("{ver_b}.0.0"), None))
            .expect("mb");

        let mut manifests = BTreeMap::new();
        manifests.insert("hash-a".to_owned(), (ma, vec!["hash-b".to_owned()]));
        manifests.insert("hash-b".to_owned(), (mb, vec!["hash-a".to_owned()]));
        let reg = MemRegistry { manifests };

        let cycle_req = ImportRequest {
            importing_world: "w1".to_owned(),
            library_name: "lib-a".to_owned(),
            library_version: format!("{ver_a}.0.0"),
            manifest_hash: "hash-a".to_owned(),
            source: ImportSource::Registry,
        };
        let cycle_rec = resolve_import(&reg, &cycle_req, None);
        prop_assert!(matches!(
            cycle_rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
        ), "expected ResolutionOutcome::Refused");

        let missing_req = ImportRequest {
            manifest_hash: "hash-missing".to_owned(),
            ..cycle_req
        };
        let missing_rec = resolve_import(&reg, &missing_req, None);
        prop_assert!(matches!(
            missing_rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest { .. })
        ), "expected ResolutionOutcome::Refused");
    }

    #[test]
    fn library_resolution_merges_pinned_and_rejects_conflicting_pins(
        pin_a in 1u32..10,
        pin_b in 1u32..10,
    ) {
        // Requirement pins are bound to the catalog at parse time:
        // "time.now" carries catalog version 1, so any other pin is
        // refused by parse itself and the merge below only ever sees
        // the catalog pin. (PinConflict between two parsed manifests
        // is unreachable through this path in the current design.)
        let ma = LibraryManifest::parse(&manifest_kdl("lib-a", "1.0.0", Some(pin_a)));
        let mb = LibraryManifest::parse(&manifest_kdl("lib-b", "1.0.0", Some(pin_b)));
        if pin_a != 1 || pin_b != 1 {
            prop_assert!(ma.is_err() || mb.is_err());
            return Ok(());
        }
        let ma = ma.expect("ma");
        let mb = mb.expect("mb");
        let mut manifests = BTreeMap::new();
        manifests.insert("hash-a".to_owned(), (ma, vec!["hash-b".to_owned()]));
        manifests.insert("hash-b".to_owned(), (mb, Vec::new()));
        let reg = MemRegistry { manifests };

        let req = ImportRequest {
            importing_world: "w1".to_owned(),
            library_name: "lib-a".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "hash-a".to_owned(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(rec.is_resolved());
        prop_assert_eq!(rec.pinned_version("time.now"), Some(pin_a));
    }

    #[test]
    fn cross_module_url_bytes_pin_verification_and_manifest_offer_consistency(
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let digest = blake3::hash(&payload);
        let pin = format!("blake3:{}", digest.to_hex());
        let m = LibraryManifest::parse(&manifest_kdl("url-lib", "2.1.0", None)).expect("manifest");
        let mut manifests = BTreeMap::new();
        manifests.insert(pin.clone(), (m.clone(), Vec::new()));
        let reg = MemRegistry { manifests };

        let req = ImportRequest {
            importing_world: "w-url".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "2.1.0".to_owned(),
            manifest_hash: pin,
            source: ImportSource::Url {
                url: "https://example.invalid/url-lib.tar.gz".to_owned(),
            },
        };
        let ok_rec = resolve_import_with_url_bytes(&reg, &req, None, &payload)
            .expect("matching bytes must resolve");
        prop_assert!(ok_rec.is_resolved());
        prop_assert!(!ok_rec.declared_only);

        let mut bad_payload = payload;
        bad_payload[0] ^= 0xFF;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &req, None, &bad_payload),
            Err(UrlPinError::DigestMismatch)
        );

        let offer = LibraryOffer::from_manifest(&m).expect("offer");
        prop_assert_eq!(&offer.library_id, &m.hash);
        let names: BTreeSet<&str> = m.requirement_names();
        prop_assert!(names.is_empty());
    }
}
