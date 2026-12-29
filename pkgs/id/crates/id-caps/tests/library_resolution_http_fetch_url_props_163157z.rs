//! Property-based tests for `library_resolution` and `http_fetch_url` invariants.
//!
//! Covers transitive dependency resolution, cycle/unknown/pin-conflict refusals,
//! BLAKE3 URL pin verification in `library_resolution`, and host normalization,
//! strict port/wildcard/scheme/credential refusal, and allowlist admission in
//! `http_fetch_url`.

use std::collections::HashMap;

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionRefusal, UrlPinError,
    resolve_import, resolve_import_with_url_bytes,
};
use proptest::prelude::*;

#[derive(Default)]
struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.deps.insert(
            manifest.hash.clone(),
            deps.iter().map(|s| (*s).to_owned()).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self
            .deps
            .get(manifest_hash)
            .map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .iter()
            .map(|(n, pin)| PlatformRequirement {
                name: (*n).to_owned(),
                version_pin: *pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

proptest! {
    #[test]
    fn http_fetch_host_normalization_is_idempotent_and_exact(
        label_a in "[A-Za-z][A-Za-z0-9]{1,10}",
        label_b in "[A-Za-z]{2,6}",
        trailing_dot in any::<bool>(),
        port in 1u16..=65535u16,
    ) {
        let raw_host = if trailing_dot {
            format!("{label_a}.{label_b}.")
        } else {
            format!("{label_a}.{label_b}")
        };
        let norm = normalize_http_fetch_host(&raw_host);
        prop_assert_eq!(normalize_http_fetch_host(&norm), norm.clone());
        prop_assert!(!norm.ends_with('.'));
        prop_assert_eq!(norm.clone(), norm.to_ascii_lowercase());

        // Valid entry normalizes cleanly and admits exact host on default port only.
        let validated = match validate_http_fetch_entry(&raw_host) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected entry error: {err}"))),
        };
        prop_assert_eq!(&validated, &norm);

        let default_url = format!("https://{norm}/path");
        prop_assert_eq!(validate_http_fetch_url(&default_url).ok(), Some(norm.clone()));
        prop_assert!(http_fetch_entry_admits(&raw_host, &default_url));

        let src = HttpFetchSource {
            entry: raw_host.clone(),
            capture_lifetime_ms: None,
        };
        prop_assert!(http_fetch_source_admits(&src, &default_url));

        // Subdomain must never be implied.
        let sub_url = format!("https://sub.{norm}/path");
        prop_assert!(!http_fetch_entry_admits(&raw_host, &sub_url));

        // Non-default port is rejected by bare host, admitted by host:port.
        if port != 443 {
            let port_url = format!("https://{norm}:{port}/path");
            prop_assert!(!http_fetch_entry_admits(&raw_host, &port_url));
            let entry_with_port = format!("{norm}:{port}");
            prop_assert!(http_fetch_entry_admits(&entry_with_port, &port_url));
        }
    }

    #[test]
    fn http_fetch_rejects_wildcards_schemes_and_credentials(
        host in "[a-z]{3,10}\\.[a-z]{2,5}",
        user in "[a-z]{2,6}",
    ) {
        prop_assert!(validate_http_fetch_entry(&format!("*.{host}")).is_err());
        prop_assert!(validate_http_fetch_entry(&format!("https://{host}")).is_err());
        prop_assert!(validate_http_fetch_entry(&format!("{host}/api")).is_err());
        prop_assert!(validate_http_fetch_entry(&format!("{user}@{host}")).is_err());

        let cred_url = format!("https://{user}:secret@{host}/data");
        prop_assert!(validate_http_fetch_url(&cred_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &cred_url));

        let ftp_url = format!("ftp://{host}/file");
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &ftp_url));
    }

    #[test]
    fn library_resolution_url_pin_and_pin_conflict_invariants(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        pin_a in 1u32..=50u32,
        pin_b in 1u32..=50u32,
    ) {
        let digest = blake3::hash(&payload).to_hex().to_string();
        let full_hash = format!("blake3:{digest}");

        let mut reg = MapRegistry::default();
        reg.insert(make_manifest("root", &full_hash, &[("time.now", Some(pin_a))]), &["dep_hash"]);
        reg.insert(make_manifest("dep", "dep_hash", &[("time.now", Some(pin_b))]), &[]);

        let url_req = ImportRequest {
            importing_world: "world:alpha".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: full_hash,
            source: ImportSource::Url {
                url: "https://example.org/lib.roc".to_owned(),
            },
        };

        // Matching bytes succeed at URL pin verification.
        let rec = match resolve_import_with_url_bytes(&reg, &url_req, None, &payload) {
            Ok(rec) => rec,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected UrlPinError: {err:?}"))),
        };
        if pin_a == pin_b {
            prop_assert!(rec.is_resolved());
            prop_assert_eq!(rec.closure_len(), 2);
            prop_assert!(rec.requires("time.now"));
            prop_assert_eq!(rec.pinned_version("time.now"), Some(pin_a));
        } else {
            prop_assert!(!rec.is_resolved());
            let expected_pins = if pin_a < pin_b { vec![pin_a, pin_b] } else { vec![pin_b, pin_a] };
            prop_assert_eq!(
                rec.refusal(),
                Some(&ResolutionRefusal::PinConflict {
                    name: "time.now".to_owned(),
                    pins: expected_pins,
                })
            );
        }

        // Flipping one byte always fails closed with DigestMismatch.
        let mut tampered = payload;
        tampered[0] ^= 0xFF;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );
    }
}

#[test]
fn library_resolution_refuses_cycles_unknowns_and_non_url_pins() {
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    let mut reg = MapRegistry::default();
    reg.insert(make_manifest("a", "h_a", &[]), &["h_b"]);
    reg.insert(make_manifest("b", "h_b", &[]), &["h_a"]);

    let cyc_req = ImportRequest {
        importing_world: "world:test".to_owned(),
        library_name: "a".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h_a".to_owned(),
        source: ImportSource::Registry,
    };
    let cyc_rec = resolve_import(&reg, &cyc_req, None);
    assert!(matches!(cyc_rec.refusal(), Some(ResolutionRefusal::Cycle { .. })));
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &cyc_req, None, b"x"),
        Err(UrlPinError::NotUrlImport)
    );

    let missing_req = ImportRequest {
        importing_world: "world:test".to_owned(),
        library_name: "missing".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h_missing".to_owned(),
        source: ImportSource::Upload,
    };
    let missing_rec = resolve_import(&reg, &missing_req, None);
    assert_eq!(
        missing_rec.refusal(),
        Some(&ResolutionRefusal::UnknownManifest {
            hash: "h_missing".to_owned(),
        })
    );
}
