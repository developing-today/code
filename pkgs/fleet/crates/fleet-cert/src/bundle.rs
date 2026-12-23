//! Bundle directories: the on-disk form of root sets, issuer sets
//! and leaf deliveries (spec §7).
//!
//! A bundle is a directory with a canonical `manifest.json`
//! (§7.1) plus the artifacts it indexes. The manifest's file index
//! carries a SHA-256 per file; loading a bundle verifies every
//! indexed file, so a tampered or truncated bundle fails loudly
//! instead of issuing from corrupt state. Private key files are
//! written `0600` under a `0700` directory and are never included
//! in any public artifact.

use crate::error::{CertError, Result};
use crate::model::{BundleManifest, BundleType, FileRecord, MANIFEST_SCHEMA};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// SHA-256 of `bytes`, lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Encode DER bytes as a PEM block with 64-column lines.
pub fn pem_encode(label: &str, der: &[u8]) -> String {
    let b64 = base64_encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

/// Decode every PEM block in `text` into (label, DER) pairs.
/// Non-PEM text between blocks is ignored.
pub fn pem_decode_all(text: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(begin) = rest.find("-----BEGIN ") {
        let after = &rest[begin + 11..];
        let label_end = after
            .find("-----")
            .ok_or_else(|| CertError::manifest("malformed PEM: unterminated BEGIN line"))?;
        let label = after[..label_end].trim().to_string();
        let body_start = begin + 11 + label_end + 5;
        let end_marker = format!("-----END {label}-----");
        let body_end = rest[body_start..]
            .find(&end_marker)
            .ok_or_else(|| CertError::manifest(format!("malformed PEM: no END for {label}")))?
            + body_start;
        let der = base64_decode(&rest[body_start..body_end])?;
        out.push((label, der));
        rest = &rest[body_end + end_marker.len()..];
    }
    Ok(out)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

pub fn base64_decode(text: &str) -> Result<Vec<u8>> {
    let mut vals = Vec::new();
    for c in text.chars() {
        match c {
            'A'..='Z' => vals.push(c as u32 - 'A' as u32),
            'a'..='z' => vals.push(c as u32 - 'a' as u32 + 26),
            '0'..='9' => vals.push(c as u32 - '0' as u32 + 52),
            '+' => vals.push(62),
            '/' => vals.push(63),
            '=' => break,
            c if c.is_whitespace() => {}
            other => {
                return Err(CertError::manifest(format!(
                    "invalid base64 character '{other}'"
                )));
            }
        }
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let n = (chunk[0] << 18)
            | (chunk[1] << 12)
            | (*chunk.get(2).unwrap_or(&0) << 6)
            | *chunk.get(3).unwrap_or(&0);
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

/// One artifact to write into a bundle.
#[derive(Debug, Clone)]
pub struct Artifact {
    /// Bundle-relative path (`public/...` or `private/...`).
    pub rel_path: String,
    /// File-index kind: `certificate-pem`, `private-key-pkcs8`,
    /// `trust-bundle-pem`, `chain-pem`.
    pub kind: String,
    /// `public` | `private`.
    pub visibility: String,
    pub bytes: Vec<u8>,
}

fn validate_artifact_path(rel_path: &str) -> Result<&Path> {
    let path = Path::new(rel_path);
    if path.as_os_str().is_empty()
        || path == Path::new("manifest.json")
        || path.components().any(|component| {
            matches!(
                component,
                Component::Prefix(_)
                    | Component::RootDir
                    | Component::ParentDir
                    | Component::CurDir
            )
        })
    {
        return Err(CertError::usage(format!(
            "artifact path '{rel_path}' must be canonical bundle-relative and cannot contain root, parent, current-dir, or manifest.json components"
        )));
    }
    Ok(path)
}

/// Write a complete bundle: artifacts first (so their checksums can
/// be indexed), then the manifest. The target directory must not
/// already contain a manifest — overwriting a CA bundle is a
/// ceremony, not a default.
pub fn write_bundle(
    dir: &Path,
    mut manifest: BundleManifest,
    artifacts: &[Artifact],
) -> Result<BundleManifest> {
    if dir.join("manifest.json").exists() {
        return Err(CertError::policy(format!(
            "bundle already exists at {} (manifest.json present); refusing to overwrite a CA bundle",
            dir.display()
        )));
    }
    std::fs::create_dir_all(dir)?;
    let mut records = Vec::new();
    let mut seen_paths = HashSet::new();
    for art in artifacts {
        let relative_path = validate_artifact_path(&art.rel_path)?;
        if !seen_paths.insert(art.rel_path.as_str()) {
            return Err(CertError::policy(format!(
                "duplicate artifact path '{}' in bundle write",
                art.rel_path
            )));
        }
        let path = dir.join(relative_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            if art.visibility == "private" {
                set_dir_private(parent);
            }
        }
        std::fs::write(&path, &art.bytes)?;
        if art.visibility == "private" {
            set_file_private(&path);
        }
        records.push(FileRecord {
            path: art.rel_path.clone(),
            kind: art.kind.clone(),
            sha256: sha256_hex(&art.bytes),
            bytes: art.bytes.len() as u64,
            visibility: art.visibility.clone(),
        });
    }
    records.sort_by(|a, b| a.path.cmp(&b.path));
    manifest.files = records;
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    std::fs::write(dir.join("manifest.json"), manifest_json + "\n")?;
    Ok(manifest)
}

/// Add artifacts to an existing bundle: each new file is checksummed
/// into the manifest's file index and the manifest is rewritten. Paths
/// already indexed are refused, so an existing artifact is never
/// silently replaced.
pub fn append_artifacts(
    dir: &Path,
    mut manifest: BundleManifest,
    artifacts: &[Artifact],
) -> Result<BundleManifest> {
    for art in artifacts {
        let relative_path = validate_artifact_path(&art.rel_path)?;
        if manifest.files.iter().any(|f| f.path == art.rel_path) {
            return Err(CertError::policy(format!(
                "{} is already indexed in {}",
                art.rel_path,
                dir.display()
            )));
        }
        let path = dir.join(relative_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            if art.visibility == "private" {
                set_dir_private(parent);
            }
        }
        std::fs::write(&path, &art.bytes)?;
        if art.visibility == "private" {
            set_file_private(&path);
        }
        manifest.files.push(FileRecord {
            path: art.rel_path.clone(),
            kind: art.kind.clone(),
            sha256: sha256_hex(&art.bytes),
            bytes: art.bytes.len() as u64,
            visibility: art.visibility.clone(),
        });
    }
    manifest.files.sort_by(|a, b| a.path.cmp(&b.path));
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    std::fs::write(dir.join("manifest.json"), manifest_json + "\n")?;
    Ok(manifest)
}

#[cfg(unix)]
fn set_file_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_file_private(_path: &Path) {}

#[cfg(unix)]
fn set_dir_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_dir_private(_path: &Path) {}

/// A loaded, checksum-verified bundle.
#[derive(Debug)]
pub struct Bundle {
    pub dir: PathBuf,
    pub manifest: BundleManifest,
}

/// Load a bundle and verify it: schema, file presence, and every
/// indexed file's SHA-256 (§7.1 read mode: strict verification).
pub fn load_bundle(dir: &Path) -> Result<Bundle> {
    let manifest_path = dir.join("manifest.json");
    let text = std::fs::read_to_string(&manifest_path).map_err(|e| {
        CertError::manifest(format!(
            "no readable manifest.json in {}: {e}",
            dir.display()
        ))
    })?;
    let manifest: BundleManifest = serde_json::from_str(&text)?;
    if manifest.schema != MANIFEST_SCHEMA {
        return Err(CertError::manifest(format!(
            "unsupported manifest schema '{}' (this build reads {MANIFEST_SCHEMA})",
            manifest.schema
        )));
    }
    let mut failures = Vec::new();
    let mut seen_paths = HashSet::new();
    for file in &manifest.files {
        let relative_path = match validate_artifact_path(&file.path) {
            Ok(path) => path,
            Err(e) => {
                failures.push(format!("{}: invalid path ({e})", file.path));
                continue;
            }
        };
        if !seen_paths.insert(file.path.as_str()) {
            failures.push(format!("{}: duplicate manifest path", file.path));
            continue;
        }
        let path = dir.join(relative_path);
        match std::fs::read(&path) {
            Ok(bytes) => {
                if sha256_hex(&bytes) != file.sha256 {
                    failures.push(format!("{}: checksum mismatch", file.path));
                } else if bytes.len() as u64 != file.bytes {
                    failures.push(format!("{}: size mismatch", file.path));
                }
            }
            Err(e) => failures.push(format!("{}: unreadable ({e})", file.path)),
        }
    }
    if !failures.is_empty() {
        return Err(CertError::manifest(format!(
            "bundle at {} fails verification: {}",
            dir.display(),
            failures.join("; ")
        )));
    }
    Ok(Bundle {
        dir: dir.to_path_buf(),
        manifest,
    })
}

/// Read a bundle's manifest without checksum verification (for
/// listing damaged bundles honestly). Returns `None` when the
/// directory is not a bundle.
pub fn read_manifest_unverified(dir: &Path) -> Option<BundleManifest> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// List bundles under a parent directory: the parent itself when it
/// is a bundle, plus each immediate subdirectory that is one.
/// Optionally filtered by bundle type.
pub fn list_bundles(parent: &Path, want: Option<BundleType>) -> Vec<(PathBuf, BundleManifest)> {
    let mut out = Vec::new();
    let consider = |dir: &Path, out: &mut Vec<(PathBuf, BundleManifest)>| {
        if let Some(m) = read_manifest_unverified(dir) {
            if want.is_none() || want == Some(m.bundle_type) {
                out.push((dir.to_path_buf(), m));
            }
        }
    };
    consider(parent, &mut out);
    if let Ok(entries) = std::fs::read_dir(parent) {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for d in dirs {
            consider(&d, &mut out);
        }
    }
    out
}

/// Read one indexed artifact's bytes from a loaded bundle after verifying
/// bundle-relative containment and re-checking its manifest checksum and size.
pub fn read_artifact(bundle: &Bundle, rel_path: &str) -> Result<Vec<u8>> {
    let relative_path = validate_artifact_path(rel_path)?;
    let record = bundle
        .manifest
        .files
        .iter()
        .find(|file| file.path == rel_path)
        .ok_or_else(|| {
            CertError::manifest(format!(
                "artifact '{rel_path}' is not indexed in bundle {}",
                bundle.dir.display()
            ))
        })?;
    let bytes = std::fs::read(bundle.dir.join(relative_path))?;
    if sha256_hex(&bytes) != record.sha256 {
        return Err(CertError::manifest(format!(
            "artifact '{rel_path}' in {} failed checksum verification on read",
            bundle.dir.display()
        )));
    }
    if bytes.len() as u64 != record.bytes {
        return Err(CertError::manifest(format!(
            "artifact '{rel_path}' in {} failed size verification on read",
            bundle.dir.display()
        )));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pem_round_trip() {
        let der = vec![0x30, 0x82, 0x01, 0x00, 0xff, 0x10, 0x42];
        let pem = pem_encode("CERTIFICATE", &der);
        let blocks = pem_decode_all(&pem).unwrap();
        assert_eq!(blocks, vec![("CERTIFICATE".to_string(), der)]);
        // Multi-block and noise tolerance.
        let two = format!("noise\n{pem}{pem}");
        assert_eq!(pem_decode_all(&two).unwrap().len(), 2);
    }

    #[test]
    fn base64_vectors() {
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
        assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
        assert_eq!(base64_decode("TW\nE=").unwrap(), b"Ma");
        assert!(base64_decode("T!Fu").is_err());
    }

    struct TestTempDir(PathBuf);

    impl TestTempDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "fleet-cert-bundle-hardening-{tag}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample_manifest() -> BundleManifest {
        serde_json::from_value(serde_json::json!({
            "schema": MANIFEST_SCHEMA,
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

    fn sample_artifact(rel_path: &str, bytes: &[u8]) -> Artifact {
        Artifact {
            rel_path: rel_path.to_owned(),
            kind: "certificate-pem".to_owned(),
            visibility: "public".to_owned(),
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn load_bundle_rejects_parent_and_absolute_manifest_paths() {
        let tmp = TestTempDir::new("load-traversal");
        let outside = tmp.path().join("outside.pem");
        std::fs::write(&outside, b"outside secret").unwrap();
        let bundle_dir = tmp.path().join("bundle");
        std::fs::create_dir_all(&bundle_dir).unwrap();

        for bad_path in [
            "../outside.pem",
            outside.to_str().unwrap(),
            "./public/cert.pem",
            "manifest.json",
        ] {
            let mut manifest = sample_manifest();
            manifest.files.push(FileRecord {
                path: bad_path.to_owned(),
                kind: "certificate-pem".to_owned(),
                sha256: sha256_hex(b"outside secret"),
                bytes: b"outside secret".len() as u64,
                visibility: "public".to_owned(),
            });
            std::fs::write(
                bundle_dir.join("manifest.json"),
                serde_json::to_string_pretty(&manifest).unwrap(),
            )
            .unwrap();
            assert!(
                load_bundle(&bundle_dir).is_err(),
                "load_bundle must reject invalid manifest path '{bad_path}'"
            );
        }
    }

    #[test]
    fn load_bundle_rejects_duplicate_manifest_paths() {
        let tmp = TestTempDir::new("dup-manifest");
        let bundle_dir = tmp.path().join("bundle");
        let mut manifest = write_bundle(
            &bundle_dir,
            sample_manifest(),
            &[sample_artifact("public/cert.pem", b"cert-bytes")],
        )
        .unwrap();
        let dup = manifest.files[0].clone();
        manifest.files.push(dup);
        std::fs::write(
            bundle_dir.join("manifest.json"),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
        assert!(load_bundle(&bundle_dir).is_err());
    }

    #[test]
    fn read_artifact_enforces_containment_index_and_post_load_integrity() {
        let tmp = TestTempDir::new("read-artifact");
        let outside = tmp.path().join("outside.pem");
        std::fs::write(&outside, b"outside").unwrap();
        let bundle_dir = tmp.path().join("bundle");
        write_bundle(
            &bundle_dir,
            sample_manifest(),
            &[sample_artifact("public/cert.pem", b"cert-bytes")],
        )
        .unwrap();
        std::fs::write(bundle_dir.join("public/unindexed.pem"), b"extra").unwrap();

        let bundle = load_bundle(&bundle_dir).unwrap();
        assert!(read_artifact(&bundle, "../outside.pem").is_err());
        assert!(read_artifact(&bundle, outside.to_str().unwrap()).is_err());
        assert!(read_artifact(&bundle, "public/unindexed.pem").is_err());
        assert_eq!(
            read_artifact(&bundle, "public/cert.pem").unwrap(),
            b"cert-bytes"
        );

        // Post-load tampering on disk must be caught on read_artifact.
        std::fs::write(bundle_dir.join("public/cert.pem"), b"tampered!!").unwrap();
        assert!(read_artifact(&bundle, "public/cert.pem").is_err());
    }
}
