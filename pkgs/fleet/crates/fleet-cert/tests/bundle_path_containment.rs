#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::bundle::{Artifact, append_artifacts, write_bundle};
use fleet_cert::model::BundleManifest;
use serde_json::json;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "fleet-cert-bundle-path-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manifest() -> BundleManifest {
    serde_json::from_value(json!({
        "schema": "fleet-cert-manifest/v1",
        "bundle_id": "test-bundle",
        "bundle_type": "root-set",
        "bundle_version": 1,
        "name": "Test Bundle",
        "slug": "test-bundle",
        "organization": "Test Org",
        "country": "US",
        "purpose": null,
        "generation": 1,
        "created_at": "2026-01-01T00:00:00Z",
        "engine_version": "test",
        "parent": null,
        "key_location": "bundle-private",
        "cross_signing": null,
        "certificates": [],
        "revocations": [],
        "files": [],
        "warnings": []
    }))
    .unwrap()
}

fn artifact(rel_path: impl Into<String>) -> Artifact {
    Artifact {
        rel_path: rel_path.into(),
        kind: "certificate-pem".into(),
        visibility: "public".into(),
        bytes: b"certificate bytes".to_vec(),
    }
}

// Oracle: the filesystem must show no write outside the requested bundle.
#[test]
fn write_bundle_rejects_absolute_artifact_path() {
    let tmp = TempDir::new();
    let bundle = tmp.path().join("bundle");
    let outside = tmp.path().join("outside.pem");

    let result = write_bundle(&bundle, manifest(), &[artifact(outside.to_string_lossy())]);

    assert!(result.is_err(), "absolute artifact path must be rejected");
    assert!(!outside.exists(), "rejected path must not be written");
}

// Oracle: the filesystem must show no write outside the requested bundle.
#[test]
fn append_artifacts_rejects_absolute_artifact_path() {
    let tmp = TempDir::new();
    let bundle = tmp.path().join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    let outside = tmp.path().join("outside.pem");

    let result = append_artifacts(&bundle, manifest(), &[artifact(outside.to_string_lossy())]);

    assert!(result.is_err(), "absolute artifact path must be rejected");
    assert!(!outside.exists(), "rejected path must not be written");
}

// Oracle: the public API rejects a parent-directory component before writing.
#[test]
fn write_bundle_rejects_parent_directory_component() {
    let tmp = TempDir::new();
    let bundle = tmp.path().join("bundle");

    let result = write_bundle(&bundle, manifest(), &[artifact("../outside.pem")]);

    assert!(result.is_err());
    assert!(!tmp.path().join("outside.pem").exists());
}

// Oracle: the public API rejects a parent-directory component before writing.
#[test]
fn append_artifacts_rejects_parent_directory_component() {
    let tmp = TempDir::new();
    let bundle = tmp.path().join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();

    let result = append_artifacts(&bundle, manifest(), &[artifact("../outside.pem")]);

    assert!(result.is_err());
    assert!(!tmp.path().join("outside.pem").exists());
}

// Oracle: valid bundle-relative paths are written at their exact in-bundle location.
#[test]
fn write_and_append_accept_benign_relative_artifact_paths() {
    let tmp = TempDir::new();
    let first_bundle = tmp.path().join("first");
    let written = write_bundle(
        &first_bundle,
        manifest(),
        &[artifact("public/certificate.pem")],
    )
    .unwrap();
    assert_eq!(written.files[0].path, "public/certificate.pem");
    assert_eq!(
        std::fs::read(first_bundle.join("public/certificate.pem")).unwrap(),
        b"certificate bytes"
    );

    let second_bundle = tmp.path().join("second");
    std::fs::create_dir_all(&second_bundle).unwrap();
    let appended = append_artifacts(
        &second_bundle,
        manifest(),
        &[artifact("public/certificate.pem")],
    )
    .unwrap();
    assert_eq!(appended.files[0].path, "public/certificate.pem");
    assert_eq!(
        std::fs::read(second_bundle.join("public/certificate.pem")).unwrap(),
        b"certificate bytes"
    );
}
