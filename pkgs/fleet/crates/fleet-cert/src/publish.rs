//! Publication planning and verification (spec §4 + §3.5,
//! program phase §13 F; tree §6.1).
//!
//! Governing-section note (slice-1 resolution for #13723 vs #9157):
//! `cli.rs` historically labelled `publish` as "§13 phase F"
//! machinery while the issue scopes to "§3.5 distribution points".
//! Both are true and neither contradicts the other:
//! - §4 (esp. §4.4) defines the publication manifest contract
//!   (`publish-plan.yaml`, schema `fleet.pki.publish/v1`) and the
//!   AIA/CDP/OCSP distribution rules;
//! - §3.5 defines what gets distributed (root trust bundles such as
//!   `public/bundles/roots-all.pem` plus per-algorithm roots and
//!   cross-certificates);
//! - §13 phase F is the program phase that schedules this work,
//!   not a competing spec section.
//! `plan` renders without touching live points, `verify` checks a
//! mirror read-only, and `apply_staging` writes public bytes only to
//! an explicit local staging directory. CLI `status` reuses `verify_bundle`
//! to inspect that directory without writing, even when it is absent.
//! Live publication is opt-in and targets only the two public mirrors
//! selected in the 2026-12-14 decision; plan and local staging stay offline.

use crate::bundle::load_bundle;
use crate::chain::Check;
use crate::error::Result;
use crate::model::{PublishPlanRequest, PublishVerifyRequest};
use crate::timeparse::Rfc3339;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Schema id for the §4.4 publication plan.
pub const PUBLISH_SCHEMA: &str = "fleet.pki.publish/v1";

/// Default distribution host proposal (§4.1: `pki.developing.today`
/// is a proposed convention, not an assertion it exists).
pub const DEFAULT_PUBLISH_HOST: &str = "pki.developing.today";

/// One publishable artifact: a public bundle file plus where it must
/// be served from and with what MIME type (§4.4 `artifacts`,
/// §24.7 MIME rules).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublishArtifact {
    /// Bundle-relative source path (e.g. `public/bundles/roots-all.pem`).
    pub source: String,
    /// Target HTTP URL (immutable object URL, never a bare host).
    pub url: String,
    /// `application/pkix-cert` | `application/pkix-crl` |
    /// `application/pkcs7-mime`.
    pub media_type: String,
    pub visibility: String,
    pub sha256: String,
    pub bytes: u64,
}

/// One DNS change proposal (§4.4 `records`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DnsRecord {
    #[serde(rename = "type")]
    pub record_type: String,
    pub name: String,
    pub ttl: u32,
    pub value: String,
    pub action: String,
}

/// The §4.4 publication plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishPlan {
    pub schema: String,
    pub bundle: String,
    pub bundle_id: String,
    pub bundle_type: String,
    pub host: String,
    pub base_url: String,
    pub artifacts: Vec<PublishArtifact>,
    pub dns_records: Vec<DnsRecord>,
    pub prerequisites: Vec<String>,
    pub generated_at: Rfc3339,
}

/// Verify report: one check per planned artifact plus a manifest
/// checksum gate. Oracle: the bundle manifest's own SHA-256 index
/// (§7.1) — a mirror file must byte-match the manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishVerifyReport {
    pub bundle: String,
    pub published_dir: String,
    pub valid: bool,
    pub checks: Vec<Check>,
}

/// Result of applying public artifacts to a local staging mirror.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishApplyReport {
    pub bundle: String,
    pub staging_dir: String,
    pub written: Vec<String>,
}

/// MIME type for a published object path (§24.7).
pub fn media_type_for(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".p7c") || lower.ends_with(".p7b") {
        "application/pkcs7-mime"
    } else if lower.ends_with(".crl") || lower.ends_with(".crl.pem") || lower.ends_with(".crl.der")
    {
        "application/pkix-crl"
    } else if lower.ends_with(".md") {
        "text/markdown"
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        "text/html"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        "text/yaml"
    } else if lower.ends_with(".txt") {
        "text/plain"
    } else if lower.ends_with(".zip") {
        "application/zip"
    } else if lower.ends_with(".gz") || lower.ends_with(".zst") {
        "application/octet-stream"
    } else if [".crt", ".cer", ".der", ".pem"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    {
        "application/pkix-cert"
    } else {
        "application/octet-stream"
    }
}

/// URL path for a bundle-relative source: strip the leading
/// `public/` so `public/bundles/roots-all.pem` serves at
/// `http://<host>/bundles/roots-all.pem` (§4.4 example shape).
pub fn url_path_for(source: &str) -> &str {
    source.strip_prefix("public/").unwrap_or(source)
}

fn normalize_host(req_host: &str) -> String {
    let h = req_host.trim().trim_end_matches('/');
    if h.contains("://") {
        // Caller passed a full base URL as host; keep it verbatim.
        h.to_string()
    } else {
        h.to_string()
    }
}

/// Render the publication plan read-only: loads the bundle (which
/// verifies its §7.1 checksums) and enumerates public files. Never
/// touches the network or any live endpoint.
pub fn plan_bundle(req: &PublishPlanRequest) -> Result<PublishPlan> {
    let bundle = load_bundle(&req.bundle)?;
    let host = normalize_host(&req.host);
    let base_url = if host.contains("://") {
        host.clone()
    } else {
        format!("http://{host}")
    };
    let mut artifacts = Vec::new();
    for f in &bundle.manifest.files {
        if f.visibility != "public" {
            continue;
        }
        let url_path = url_path_for(&f.path);
        artifacts.push(PublishArtifact {
            source: f.path.clone(),
            url: format!("{}/{}", base_url.trim_end_matches('/'), url_path),
            media_type: media_type_for(&f.path).to_string(),
            visibility: f.visibility.clone(),
            sha256: f.sha256.clone(),
            bytes: f.bytes,
        });
    }
    artifacts.sort_by(|a, b| a.source.cmp(&b.source));
    let (dns_records, mut prerequisites) = match &req.dns_target {
        Some(ip) => (
            vec![DnsRecord {
                record_type: "A".to_string(),
                name: format!("{host}.").trim_start_matches("http://").trim_start_matches("https://").to_string(),
                ttl: 3600,
                value: ip.clone(),
                action: "conditional-create".to_string(),
            }],
            vec![
                "Serve each artifact at its exact URL with the listed content-type; no redirects for AIA/CDP paths.".to_string(),
            ],
        ),
        None => (
            Vec::new(),
            vec![
                "Replace placeholder DNS target; never publish a literal placeholder (§4.4).".to_string(),
                "Provide --dns-target <ip> to render an executable A record.".to_string(),
            ],
        ),
    };
    prerequisites.push(
        "Publishing is not equivalent to DNS changes; validate reachability and content-type after upload.".to_string(),
    );
    Ok(PublishPlan {
        schema: PUBLISH_SCHEMA.to_string(),
        bundle: req.bundle.display().to_string(),
        bundle_id: bundle.manifest.bundle_id.clone(),
        bundle_type: bundle.manifest.bundle_type.as_str().to_string(),
        host: host.clone(),
        base_url,
        artifacts,
        dns_records,
        prerequisites,
        generated_at: Rfc3339::now(),
    })
}

/// Apply only public bundle artifacts to an explicit local staging mirror.
/// This function has no network or live-endpoint path. Existing symlinks,
/// path traversal, and non-directory parents are refused before writing.
pub fn apply_staging(bundle_dir: &Path, staging_dir: &Path) -> Result<PublishApplyReport> {
    let bundle = load_bundle(bundle_dir)?;
    ensure_staging_root(staging_dir)?;
    let canonical_root = std::fs::canonicalize(staging_dir)?;
    let mut public_files = Vec::new();
    for file in &bundle.manifest.files {
        if file.visibility != "public" {
            continue;
        }
        let rel = url_path_for(&file.path);
        let rel_path = Path::new(rel);
        if rel_path.as_os_str().is_empty()
            || rel_path
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(crate::error::CertError::policy(format!(
                "unsafe publication path '{}'",
                file.path
            )));
        }
        let source = bundle_dir.join(&file.path);
        let bytes = std::fs::read(&source)?;
        if bytes.len() as u64 != file.bytes || crate::bundle::sha256_hex(&bytes) != file.sha256 {
            return Err(crate::error::CertError::validation(format!(
                "bundle artifact checksum/size mismatch: {}",
                file.path
            )));
        }
        public_files.push((rel_path.to_path_buf(), bytes));
    }

    // Validate the complete destination tree before any artifact write.
    for (rel, _) in &public_files {
        ensure_safe_parents(&canonical_root, rel)?;
        let target = canonical_root.join(rel);
        match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
                return Err(crate::error::CertError::policy(format!(
                    "unsafe staging destination: {}",
                    target.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut written = Vec::new();
    for (rel, bytes) in public_files {
        let target = canonical_root.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, bytes)?;
        written.push(rel.display().to_string());
    }
    written.sort();
    Ok(PublishApplyReport {
        bundle: bundle_dir.display().to_string(),
        staging_dir: canonical_root.display().to_string(),
        written,
    })
}

/// Apply the two live backends in one explicit order. The Pages repository is
/// the durable publish source; R2 mirrors the accumulated source tree.
fn publish_live_backends(
    publish_pages: impl FnOnce() -> Result<bool>,
    sync_r2: impl FnOnce() -> Result<Vec<String>>,
) -> Result<(bool, Vec<String>)> {
    let repository_changed = publish_pages()?;
    // Pages is the durable source; never update the R2 mirror unless its
    // source tree is already current. If the mirror fails, the source commit
    // remains valid and a retry safely replays the complete tree.
    let uploaded = sync_r2().map_err(|error| {
        crate::error::CertError::engine(format!(
            "R2 mirror synchronization failed after the Pages source is current; retry publish apply: {error}"
        ))
    })?;
    Ok((repository_changed, uploaded))
}

/// Publish a prepared local tree to the explicitly selected public backends.
/// The repo is fixed to the Pages artifacts source for this program; the R2
/// bucket and endpoint are operator inputs, while credentials are resolved by
/// the CLI from Fleet's secret broker.
pub fn apply_live(
    staging_dir: &Path,
    artifacts_repo: &str,
    r2_bucket: &str,
    r2_endpoint: &str,
    r2_access_key: &str,
    r2_secret_key: &str,
) -> Result<LivePublishReport> {
    if artifacts_repo != "developing-today/pki" {
        return Err(crate::error::CertError::policy(
            "live publication is restricted to developing-today/pki",
        ));
    }
    validate_bucket_arg(r2_bucket)?;
    validate_r2_endpoint_arg(r2_endpoint)?;
    let root = std::fs::canonicalize(staging_dir)?;
    if !std::fs::metadata(&root)?.is_dir() {
        return Err(crate::error::CertError::policy(
            "staging path must be a directory",
        ));
    }
    let staged_files = collect_publish_files(&root)?;
    if staged_files.is_empty() {
        return Err(crate::error::CertError::policy(
            "refusing to publish an empty artifact tree",
        ));
    }

    // Prepare and validate the Pages tree before uploading any public bytes.
    let clone = TempPath::new("fleet-cert-pages")?;
    run_git(
        &clone.0,
        &[
            "clone",
            "--depth",
            "1",
            &format!("https://github.com/{artifacts_repo}.git"),
            ".",
        ],
    )?;
    let branch = git_output(&clone.0, &["symbolic-ref", "--short", "HEAD"])?;
    overlay_staged_files(&clone.0, &staged_files)?;
    run_git(&clone.0, &["add", "--all"])?;
    let changed = git_output(&clone.0, &["status", "--porcelain"])?;
    // Keep prior immutable publication keys and Pages control files. The full
    // accumulated artifact tree in the source repo is the input to the R2
    // mirror on every run, so the two serving targets stay in parity.
    let files = collect_repo_artifacts(&clone.0)?;

    let (repository_changed, uploaded) = publish_live_backends(
        || {
            if !changed.is_empty() {
                run_git(
                    &clone.0,
                    &[
                        "-c",
                        "user.name=Fleet cert publisher",
                        "-c",
                        "user.email=fleet-cert@users.noreply.github.com",
                        "commit",
                        "-m",
                        "Publish synthetic PKI artifacts",
                    ],
                )?;
                run_git(&clone.0, &["push", "origin", &format!("HEAD:{branch}")])?;
            }
            Ok(!changed.is_empty())
        },
        || {
            // R2 accepts the same relative object keys as Pages. Each PUT
            // carries the spec MIME type and SHA-256 signed headers. The tree
            // is small and files are uploaded individually for exact metadata.
            let mut uploaded = Vec::with_capacity(files.len());
            for (relative, bytes) in &files {
                let key = relative.to_string_lossy().replace('\\', "/");
                r2_put_object(
                    r2_endpoint,
                    r2_bucket,
                    &key,
                    media_type_for(&key),
                    r2_access_key,
                    r2_secret_key,
                    bytes,
                )
                .map_err(crate::error::CertError::engine)?;
                uploaded.push(relative.display().to_string());
            }
            Ok(uploaded)
        },
    )?;
    Ok(LivePublishReport {
        artifacts_repo: artifacts_repo.to_string(),
        branch,
        r2_bucket: r2_bucket.to_string(),
        uploaded,
        repository_changed,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePublishReport {
    pub artifacts_repo: String,
    pub branch: String,
    pub r2_bucket: String,
    pub uploaded: Vec<String>,
    pub repository_changed: bool,
}

/// Check both recorded public mirrors directly. Redirects are surfaced as
/// failures (the underlying HTTP agent never follows them), and both the
/// declared MIME type and manifest bytes must match.
pub fn verify_public(bundle_dir: &Path) -> Result<PublishVerifyReport> {
    let bundle = load_bundle(bundle_dir)?;
    let plan = plan_bundle(&PublishPlanRequest {
        bundle: bundle_dir.to_path_buf(),
        host: DEFAULT_PUBLISH_HOST.to_string(),
        dns_target: None,
    })?;
    let hosts = ["pki.developing.today", "pki.developing-today.com"];
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut checks = vec![Check {
        name: "manifest-checksums".into(),
        ok: true,
        detail: format!(
            "{} files verified in source bundle",
            bundle.manifest.files.len()
        ),
    }];
    for host in hosts {
        for art in &plan.artifacts {
            checks.push(check_public_object(&agent, "https", host, art));
        }
    }
    let valid = checks.iter().all(|c| c.ok);
    Ok(PublishVerifyReport {
        bundle: bundle_dir.display().to_string(),
        published_dir: hosts.map(|h| format!("https://{h}")).join(", "),
        valid,
        checks,
    })
}

fn check_public_object(
    agent: &ureq::Agent,
    scheme: &str,
    host: &str,
    art: &PublishArtifact,
) -> Check {
    let rel = url_path_for(&art.source);
    let url = format!("{scheme}://{host}/{rel}");
    let name = format!("public:{host}:{}", art.source);
    match agent.get(&url).call() {
        Ok(mut response) => {
            let status = response.status().as_u16();
            let mime = response
                .header("content-type")
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("")
                .trim();
            let body = response.body_mut().read_to_vec();
            let (bytes, read_error) = match body {
                Ok(bytes) => (bytes, None),
                Err(e) => (Vec::new(), Some(e.to_string())),
            };
            let digest = sha256_hex_bytes(&bytes);
            let good = status == 200
                && mime.eq_ignore_ascii_case(&art.media_type)
                && digest == art.sha256
                && bytes.len() as u64 == art.bytes
                && read_error.is_none();
            Check {
                name,
                ok: good,
                detail: if good {
                    format!("{url}: HTTP 200, {} and {} bytes match", mime, bytes.len())
                } else {
                    format!(
                        "{url}: HTTP {status}, content-type '{}', sha256 {} / {} bytes{}",
                        mime,
                        digest,
                        bytes.len(),
                        read_error
                            .map(|e| format!(", body read failed: {e}"))
                            .unwrap_or_default()
                    )
                },
            }
        }
        Err(e) => Check {
            name,
            ok: false,
            detail: format!("{url}: request failed without following redirects: {e}"),
        },
    }
}

fn collect_publish_files(root: &Path) -> Result<Vec<(std::path::PathBuf, Vec<u8>)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(std::path::PathBuf, Vec<u8>)>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let meta = std::fs::symlink_metadata(entry.path())?;
            let rel = entry
                .path()
                .strip_prefix(root)
                .map_err(|e| crate::error::CertError::engine(e.to_string()))?
                .to_path_buf();
            if rel
                .components()
                .any(|c| matches!(c, std::path::Component::Normal(n) if n == ".git"))
            {
                return Err(crate::error::CertError::policy(
                    "artifact tree may not contain a .git path",
                ));
            }
            if meta.file_type().is_symlink() {
                return Err(crate::error::CertError::policy(
                    "artifact tree may not contain symlinks",
                ));
            } else if meta.is_dir() {
                walk(root, &entry.path(), out)?;
            } else if meta.is_file() {
                out.push((rel, std::fs::read(entry.path())?));
            } else {
                return Err(crate::error::CertError::policy(
                    "artifact tree contains a non-file entry",
                ));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

struct TempPath(std::path::PathBuf);
impl TempPath {
    fn new(prefix: &str) -> Result<Self> {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_git(cwd: &Path, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new("git")
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        return Err(crate::error::CertError::engine(format!(
            "git {} failed",
            args.first().copied().unwrap_or("command")
        )));
    }
    Ok(())
}
fn git_output(cwd: &Path, args: &[&str]) -> Result<String> {
    let out = std::process::Command::new("git")
        .current_dir(cwd)
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(crate::error::CertError::engine(format!(
            "git {} failed",
            args.first().copied().unwrap_or("command")
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
fn collect_repo_artifacts(root: &Path) -> Result<Vec<(std::path::PathBuf, Vec<u8>)>> {
    let mut files = Vec::new();
    for (rel, bytes) in collect_publish_files_excluding_git(root)? {
        if rel == Path::new("CNAME") || rel == Path::new(".nojekyll") || rel.starts_with(".github")
        {
            continue;
        }
        files.push((rel, bytes));
    }
    if files.is_empty() {
        return Err(crate::error::CertError::policy(
            "artifacts repo contains no publishable files",
        ));
    }
    Ok(files)
}

fn overlay_staged_files(
    repo_root: &Path,
    staged_files: &[(std::path::PathBuf, Vec<u8>)],
) -> Result<()> {
    // Refuse symlinks from the checked-out repo before creating paths, then
    // validate every destination before writing any staged artifact.
    collect_publish_files_excluding_git(repo_root)?;
    let root = std::fs::canonicalize(repo_root)?;
    let mut targets = Vec::new();
    for (relative, _) in staged_files {
        if relative == Path::new("CNAME")
            || relative == Path::new(".nojekyll")
            || relative.starts_with(".github")
        {
            return Err(crate::error::CertError::policy(
                "artifact tree may not replace Pages control files",
            ));
        }
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(crate::error::CertError::policy(
                "artifact tree contains an unsafe relative path",
            ));
        }
        let target = root.join(relative);
        let mut current = root.clone();
        let components: Vec<_> = relative.components().collect();
        for (index, component) in components.iter().enumerate() {
            let std::path::Component::Normal(name) = component else {
                return Err(crate::error::CertError::policy(
                    "artifact tree contains an unsafe relative path",
                ));
            };
            current.push(name);
            match std::fs::symlink_metadata(&current) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(crate::error::CertError::policy(
                        "artifacts repo destination contains a symlink",
                    ));
                }
                Ok(meta) if index + 1 < components.len() && !meta.is_dir() => {
                    return Err(crate::error::CertError::policy(
                        "artifacts repo destination parent is not a directory",
                    ));
                }
                Ok(meta) if index + 1 == components.len() && !meta.is_file() => {
                    return Err(crate::error::CertError::policy(
                        "artifacts repo destination is not a regular file",
                    ));
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        targets.push(target);
    }
    for ((_, bytes), target) in staged_files.iter().zip(targets) {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, bytes)?;
    }
    Ok(())
}

fn collect_publish_files_excluding_git(root: &Path) -> Result<Vec<(std::path::PathBuf, Vec<u8>)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(std::path::PathBuf, Vec<u8>)>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if dir == root && (entry.file_name() == ".git" || entry.file_name() == ".github") {
                continue;
            }
            let meta = std::fs::symlink_metadata(entry.path())?;
            let rel = entry
                .path()
                .strip_prefix(root)
                .map_err(|e| crate::error::CertError::engine(e.to_string()))?
                .to_path_buf();
            if meta.file_type().is_symlink() {
                return Err(crate::error::CertError::policy(
                    "artifacts repo may not contain symlinks",
                ));
            } else if meta.is_dir() {
                walk(root, &entry.path(), out)?;
            } else if meta.is_file() {
                out.push((rel, std::fs::read(entry.path())?));
            } else {
                return Err(crate::error::CertError::policy(
                    "artifacts repo contains a non-file entry",
                ));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

pub fn validate_bucket_arg(bucket: &str) -> Result<()> {
    if bucket.len() < 3
        || bucket.len() > 63
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || bucket.starts_with('-')
        || bucket.ends_with('-')
    {
        return Err(crate::error::CertError::usage(
            "--r2-bucket must be a lowercase R2 bucket name",
        ));
    }
    Ok(())
}
pub fn validate_r2_endpoint_arg(endpoint: &str) -> Result<()> {
    let rest = endpoint
        .strip_prefix("https://")
        .ok_or_else(|| crate::error::CertError::usage("R2 endpoint must use https://"))?;
    let authority = rest.split('/').next().unwrap_or("");
    let suffix = &rest[authority.len()..];
    if authority.is_empty()
        || !suffix.trim_matches('/').is_empty()
        || rest.contains('?')
        || rest.contains('#')
    {
        return Err(crate::error::CertError::usage("invalid R2 endpoint"));
    }
    Ok(())
}

fn sha256_hex_bytes(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    let mut block = if key.len() > 64 {
        sha2::Sha256::digest(key).to_vec()
    } else {
        key.to_vec()
    };
    block.resize(64, 0);
    let mut inner: Vec<u8> = block.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(data);
    let ih = sha2::Sha256::digest(&inner);
    let mut outer: Vec<u8> = block.iter().map(|b| b ^ 0x5c).collect();
    outer.extend_from_slice(&ih);
    sha2::Sha256::digest(&outer).to_vec()
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn signing_key(secret: &str, date: &str) -> Vec<u8> {
    let date_key = hmac_sha256(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let region_key = hmac_sha256(&date_key, b"auto");
    let service_key = hmac_sha256(&region_key, b"s3");
    hmac_sha256(&service_key, b"aws4_request")
}
fn aws_date() -> (String, String) {
    let now = time::OffsetDateTime::now_utc();
    (
        format!(
            "{:04}{:02}{:02}",
            now.year(),
            u8::from(now.month()),
            now.day()
        ),
        format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        ),
    )
}
fn aws_uri_part(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn r2_put_object(
    endpoint: &str,
    bucket: &str,
    key: &str,
    content_type: &str,
    access: &str,
    secret: &str,
    bytes: &[u8],
) -> std::result::Result<(), String> {
    let endpoint = endpoint.trim_end_matches('/');
    let rest = if let Some(rest) = endpoint.strip_prefix("https://") {
        rest
    } else {
        #[cfg(test)]
        {
            let rest = endpoint
                .strip_prefix("http://")
                .ok_or("R2 endpoint must use HTTPS")?;
            let authority = rest.split('/').next().unwrap_or("");
            if authority != "localhost" && !authority.starts_with("127.0.0.1:") {
                return Err("test-only HTTP R2 endpoint must be loopback".into());
            }
            rest
        }
        #[cfg(not(test))]
        {
            return Err("R2 endpoint must use HTTPS".into());
        }
    };
    let host = rest.split('/').next().unwrap_or("");
    let path = format!("/{}/{}", bucket, aws_uri_part(key));
    let url = format!("{endpoint}{path}");
    let payload = sha256_hex_bytes(bytes);
    let (date, amzdate) = aws_date();
    let canonical_headers = format!(
        "content-type:{content_type}\nhost:{host}\nx-amz-content-sha256:{payload}\nx-amz-date:{amzdate}\n"
    );
    let signed = "content-type;host;x-amz-content-sha256;x-amz-date";
    let canonical = format!("PUT\n{path}\n\n{canonical_headers}\n{signed}\n{payload}");
    let scope = format!("{date}/auto/s3/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{amzdate}\n{scope}\n{}",
        sha256_hex_bytes(canonical.as_bytes())
    );
    let signature = hex(&hmac_sha256(
        &signing_key(secret, &date),
        to_sign.as_bytes(),
    ));
    let auth = format!(
        "AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed}, Signature={signature}"
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .put(&url)
        .header("Authorization", &auth)
        .header("Content-Type", content_type)
        .header("x-amz-content-sha256", &payload)
        .header("x-amz-date", &amzdate)
        .send(bytes)
        .map_err(|e| format!("R2 PUT transport: {e}"))?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("R2 PUT returned HTTP {status}"))
    }
}

fn ensure_staging_root(root: &Path) -> Result<()> {
    if root.exists() {
        let meta = std::fs::symlink_metadata(root)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(crate::error::CertError::policy(format!(
                "staging directory must be a real directory: {}",
                root.display()
            )));
        }
    } else {
        std::fs::create_dir_all(root)?;
    }
    Ok(())
}

fn ensure_safe_parents(root: &Path, rel: &Path) -> Result<()> {
    let mut current = root.to_path_buf();
    for component in rel.parent().into_iter().flat_map(Path::components) {
        match component {
            std::path::Component::Normal(name) => current.push(name),
            _ => {
                return Err(crate::error::CertError::policy(
                    "unsafe staging path component",
                ));
            }
        }
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                return Err(crate::error::CertError::policy(format!(
                    "unsafe staging parent: {}",
                    current.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Verify a published mirror read-only: every public bundle file
/// must exist under `published_dir` at its URL path with identical
/// SHA-256. Never writes, never fetches over the network.
pub fn verify_bundle(req: &PublishVerifyRequest) -> Result<PublishVerifyReport> {
    let bundle = load_bundle(&req.bundle)?;
    let plan_req = PublishPlanRequest {
        bundle: req.bundle.clone(),
        host: req
            .host
            .clone()
            .unwrap_or_else(|| DEFAULT_PUBLISH_HOST.to_string()),
        dns_target: None,
    };
    let plan = plan_bundle(&plan_req)?;
    let mut checks = vec![Check {
        name: "manifest-checksums".into(),
        ok: true,
        detail: format!(
            "{} files verified in source bundle",
            bundle.manifest.files.len()
        ),
    }];
    for art in &plan.artifacts {
        let rel = url_path_for(&art.source);
        let path = req.published_dir.join(rel);
        let name = format!("published:{}", art.source);
        match std::fs::read(&path) {
            Ok(bytes) => {
                let digest = crate::bundle::sha256_hex(&bytes);
                if digest == art.sha256 && bytes.len() as u64 == art.bytes {
                    checks.push(Check {
                        name,
                        ok: true,
                        detail: format!("{} matches ({} bytes)", art.url, art.bytes),
                    });
                } else {
                    checks.push(Check {
                        name,
                        ok: false,
                        detail: format!(
                            "checksum/size mismatch for {}: expected sha256 {} / {} bytes, got {} / {} bytes",
                            art.source,
                            art.sha256,
                            art.bytes,
                            digest,
                            bytes.len()
                        ),
                    });
                }
            }
            Err(e) => checks.push(Check {
                name,
                ok: false,
                detail: format!(
                    "missing published file {} ({}): {e}",
                    path.display(),
                    art.url
                ),
            }),
        }
    }
    let valid = checks.iter().all(|c| c.ok);
    Ok(PublishVerifyReport {
        bundle: req.bundle.display().to_string(),
        published_dir: req.published_dir.display().to_string(),
        valid,
        checks,
    })
}

/// Minimal `publish-plan.yaml` renderer (§4.4 shape). Hand-rolled so
/// this slice adds no YAML dependency; output is informational, the
/// JSON form is canonical.
pub fn render_plan_yaml(plan: &PublishPlan) -> String {
    let mut out = String::new();
    out.push_str(&format!("schema: {}\n", plan.schema));
    out.push_str(&format!("host: {}\n", plan.host));
    out.push_str("records:\n");
    if plan.dns_records.is_empty() {
        out.push_str("  []\n");
    } else {
        for r in &plan.dns_records {
            out.push_str(&format!(
                "  - type: {}\n    name: {}\n    ttl: {}\n    value: \"{}\"\n    action: {}\n",
                r.record_type, r.name, r.ttl, r.value, r.action
            ));
        }
    }
    out.push_str("artifacts:\n");
    for a in &plan.artifacts {
        out.push_str(&format!(
            "  - source: {}\n    url: {}\n    media_type: {}\n    visibility: {}\n    sha256: {}\n    bytes: {}\n",
            a.source, a.url, a.media_type, a.visibility, a.sha256, a.bytes
        ));
    }
    out.push_str("prerequisites:\n");
    for p in &plan.prerequisites {
        out.push_str(&format!("  - \"{}\"\n", p.replace('"', "'")));
    }
    out
}

/// Human-readable plan text.
pub fn render_plan_text(plan: &PublishPlan) -> String {
    let mut out = format!(
        "Publish plan: {} ({}, {})\n  host: {} (base {})\n  artifacts: {}\n",
        plan.bundle,
        plan.bundle_id,
        plan.bundle_type,
        plan.host,
        plan.base_url,
        plan.artifacts.len()
    );
    for a in &plan.artifacts {
        out.push_str(&format!(
            "  {} -> {}\n    {} {} bytes sha256:{}..\n",
            a.source,
            a.url,
            a.media_type,
            a.bytes,
            &a.sha256[..12.min(a.sha256.len())]
        ));
    }
    if plan.dns_records.is_empty() {
        out.push_str("  dns: (no changes — supply --dns-target for an executable record)\n");
    } else {
        for r in &plan.dns_records {
            out.push_str(&format!(
                "  dns: {} {} {} ttl={} ({})\n",
                r.record_type, r.name, r.value, r.ttl, r.action
            ));
        }
    }
    for p in &plan.prerequisites {
        out.push_str(&format!("  prerequisite: {p}\n"));
    }
    out.push_str("  note: read-only plan; nothing was uploaded (apply is a later gated slice).\n");
    out
}

pub fn published_path(published_dir: &Path, source: &str) -> std::path::PathBuf {
    published_dir.join(url_path_for(source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn live_apply_pushes_pages_source_before_r2_mirroring() {
        // Oracle: the Pages repo is the single publish source, so R2 must not
        // change before that source commit/push succeeds.
        use std::cell::RefCell;
        let calls = RefCell::new(Vec::new());
        let result = publish_live_backends(
            || {
                calls.borrow_mut().push("pages");
                Ok(true)
            },
            || {
                calls.borrow_mut().push("r2");
                Ok(vec!["certs/test.crt".to_owned()])
            },
        );
        assert!(result.is_ok());
        assert_eq!(*calls.borrow(), ["pages", "r2"]);
    }

    #[test]
    fn live_apply_does_not_touch_r2_when_pages_push_fails() {
        // Oracle: a failed source push must happen before any public R2 write.
        use std::cell::{Cell, RefCell};
        let calls = RefCell::new(Vec::new());
        let r2_called = Cell::new(false);
        let result = publish_live_backends(
            || {
                calls.borrow_mut().push("pages");
                Err(crate::error::CertError::engine(
                    "synthetic Pages push failure",
                ))
            },
            || {
                calls.borrow_mut().push("r2");
                r2_called.set(true);
                Ok(Vec::new())
            },
        );
        assert!(result.is_err());
        assert_eq!(*calls.borrow(), ["pages"]);
        assert!(!r2_called.get());
    }

    #[test]
    fn live_apply_reports_r2_partial_failure_after_pages_source_is_ready() {
        // Oracle: after the Pages source is pushed, an R2 failure is explicitly
        // reported as a potentially partial mirror update with a safe retry.
        use std::cell::RefCell;
        let calls = RefCell::new(Vec::new());
        let error = publish_live_backends(
            || {
                calls.borrow_mut().push("pages");
                Ok(true)
            },
            || {
                calls.borrow_mut().push("r2");
                Err(crate::error::CertError::engine("synthetic R2 failure"))
            },
        )
        .unwrap_err();
        assert_eq!(*calls.borrow(), ["pages", "r2"]);
        let message = error.to_string();
        assert!(
            message.contains("R2 mirror synchronization failed"),
            "{message}"
        );
        assert!(message.contains("retry publish apply"), "{message}");
    }

    #[test]
    fn url_and_mime_rules() {
        // Oracle: §4.4 example shape + §24.7 MIME table.
        assert_eq!(
            url_path_for("public/bundles/roots-all.pem"),
            "bundles/roots-all.pem"
        );
        assert_eq!(url_path_for("leaf.crt.pem"), "leaf.crt.pem");
        assert_eq!(media_type_for("ca.crt.pem"), "application/pkix-cert");
        assert_eq!(media_type_for("issuers.p7c"), "application/pkcs7-mime");
        assert_eq!(media_type_for("root.crl.pem"), "application/pkix-crl");
        // Oracle: distribution MIME mapping for the two live mirrors.
        assert_eq!(media_type_for("ca.crt"), "application/pkix-cert");
        assert_eq!(media_type_for("issuer.crl"), "application/pkix-crl");
        assert_eq!(media_type_for("issuer.p7c"), "application/pkcs7-mime");
        assert_eq!(media_type_for("PUBLISH.md"), "text/markdown");
        assert_eq!(media_type_for("manifest.json"), "application/json");
    }

    #[test]
    fn redirecting_public_host_fails_without_following_location() {
        // Oracle: an HTTP redirect is a publication failure; the verifier must
        // not follow it and accept the destination's otherwise matching body.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        let body = b"artifact";
        let artifact = PublishArtifact {
            source: "public/certs/test.crt".into(),
            url: String::new(),
            media_type: "application/pkix-cert".into(),
            visibility: "public".into(),
            sha256: sha256_hex_bytes(body),
            bytes: body.len() as u64,
        };
        let check = check_public_object(&agent, "http", &addr.to_string(), &artifact);
        server.join().unwrap();
        assert!(!check.ok, "302 must not verify: {check:?}");
        assert!(check.detail.contains("HTTP 302"), "{check:?}");
    }

    #[test]
    fn public_object_verification_requires_status_type_and_manifest_bytes() {
        // Oracle: a successful response is accepted only when all three
        // independent public-serving facts match the plan.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/pkix-cert\r\nContent-Length: 8\r\nConnection: close\r\n\r\nartifact")
                .unwrap();
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        let body = b"artifact";
        let artifact = PublishArtifact {
            source: "public/certs/test.crt".into(),
            url: String::new(),
            media_type: "application/pkix-cert".into(),
            visibility: "public".into(),
            sha256: sha256_hex_bytes(body),
            bytes: body.len() as u64,
        };
        let check = check_public_object(&agent, "http", &addr.to_string(), &artifact);
        server.join().unwrap();
        assert!(check.ok, "valid public object failed: {check:?}");
    }

    #[test]
    fn explicit_r2_inputs_are_validated_before_publication() {
        // Oracle: only a lowercase bucket and HTTPS account endpoint may reach
        // the signing/upload path.
        assert!(validate_bucket_arg("pki-public").is_ok());
        assert!(validate_bucket_arg("PKI").is_err());
        assert!(validate_bucket_arg("../pki").is_err());
        assert!(validate_r2_endpoint_arg("https://account.r2.cloudflarestorage.com").is_ok());
        assert!(validate_r2_endpoint_arg("http://account.r2.cloudflarestorage.com").is_err());
        assert!(validate_r2_endpoint_arg("https://account.example/path").is_err());
    }

    #[test]
    fn scratch_pages_push_and_r2_sync_have_identical_artifact_trees() {
        // Oracle: a staged synthetic file is pushed to a scratch Pages repo,
        // then the exact accumulated artifact tree and MIME headers are sent
        // to a scratch S3-compatible bucket; site controls stay in Pages only.
        use std::io::{Read, Write};

        let temp = TempPath::new("fleet-cert-parity").unwrap();
        let remote = temp.0.join("pki.git");
        let seed = temp.0.join("seed");
        let checkout = temp.0.join("checkout");
        std::fs::create_dir_all(&seed).unwrap();
        std::fs::create_dir_all(&checkout).unwrap();
        run_git(
            &temp.0,
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                remote.to_str().unwrap(),
            ],
        )
        .unwrap();
        run_git(
            &temp.0,
            &["clone", remote.to_str().unwrap(), seed.to_str().unwrap()],
        )
        .unwrap();
        run_git(&seed, &["config", "user.name", "Fleet test"]).unwrap();
        run_git(
            &seed,
            &["config", "user.email", "fleet-test@example.invalid"],
        )
        .unwrap();
        std::fs::create_dir_all(seed.join(".github/workflows")).unwrap();
        std::fs::create_dir_all(seed.join("certs/old")).unwrap();
        std::fs::write(seed.join("CNAME"), b"pki.example.test\n").unwrap();
        std::fs::write(
            seed.join(".github/workflows/pages.yml"),
            b"pages workflow\n",
        )
        .unwrap();
        std::fs::write(
            seed.join("certs/old/ca.crt"),
            b"synthetic old certificate\n",
        )
        .unwrap();
        run_git(&seed, &["add", "--all"]).unwrap();
        run_git(&seed, &["commit", "-m", "seed scratch Pages repo"]).unwrap();
        run_git(&seed, &["push", "origin", "HEAD:main"]).unwrap();
        run_git(
            &checkout,
            &["clone", "--depth", "1", remote.to_str().unwrap(), "."],
        )
        .unwrap();

        let staged = vec![(
            PathBuf::from("certs/new/ca.crt"),
            b"synthetic new certificate\n".to_vec(),
        )];
        overlay_staged_files(&checkout, &staged).unwrap();
        run_git(&checkout, &["add", "--all"]).unwrap();
        run_git(
            &checkout,
            &[
                "-c",
                "user.name=Fleet test",
                "-c",
                "user.email=fleet-test@example.invalid",
                "commit",
                "-m",
                "publish synthetic fixture",
            ],
        )
        .unwrap();
        run_git(&checkout, &["push", "origin", "HEAD:main"]).unwrap();
        assert_eq!(
            std::fs::read(checkout.join("CNAME")).unwrap(),
            b"pki.example.test\n"
        );

        let files = collect_repo_artifacts(&checkout).unwrap();
        assert_eq!(files.len(), 2, "prior immutable artifact must remain");
        let expected: std::collections::BTreeMap<_, _> = files
            .iter()
            .map(|(path, bytes)| {
                (
                    path.to_string_lossy().to_string(),
                    (
                        media_type_for(&path.to_string_lossy()).to_string(),
                        bytes.clone(),
                    ),
                )
            })
            .collect();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let count = files.len();
        let server = std::thread::spawn(move || {
            let mut received = std::collections::BTreeMap::new();
            for _ in 0..count {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&request[..end]);
                        let length = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if request.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
                let headers = String::from_utf8_lossy(&request[..end]);
                let first = headers.lines().next().unwrap();
                let key = first
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .trim_start_matches("/pki/")
                    .to_string();
                let content_type = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-type")
                            .then(|| value.trim().to_string())
                    })
                    .unwrap();
                let body = request[end + 4..].to_vec();
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains("authorization: aws4-hmac-sha256")
                );
                received.insert(key, (content_type, body));
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
            received
        });

        let endpoint = format!("http://{addr}");
        for (path, bytes) in &files {
            let key = path.to_string_lossy().replace('\\', "/");
            r2_put_object(
                &endpoint,
                "pki",
                &key,
                media_type_for(&key),
                "test-access",
                "test-secret",
                bytes,
            )
            .unwrap();
        }
        let received = server.join().unwrap();
        assert_eq!(
            received, expected,
            "R2 objects and Pages repo artifact tree must match byte-for-byte"
        );
        assert!(checkout.join(".github/workflows/pages.yml").exists());
    }

    #[test]
    fn yaml_renderer_keeps_schema_shape() {
        // Oracle: §4.4 field names (schema/host/records/artifacts/prerequisites).
        let plan = PublishPlan {
            schema: PUBLISH_SCHEMA.into(),
            bundle: "b".into(),
            bundle_id: "id".into(),
            bundle_type: "root-set".into(),
            host: "pki.example.test".into(),
            base_url: "http://pki.example.test".into(),
            artifacts: vec![PublishArtifact {
                source: "public/bundles/roots-all.pem".into(),
                url: "http://pki.example.test/bundles/roots-all.pem".into(),
                media_type: "application/pkix-cert".into(),
                visibility: "public".into(),
                sha256: "abc".into(),
                bytes: 3,
            }],
            dns_records: vec![],
            prerequisites: vec!["x".into()],
            generated_at: Rfc3339::now(),
        };
        let y = render_plan_yaml(&plan);
        assert!(y.contains("schema: fleet.pki.publish/v1"));
        assert!(y.contains("source: public/bundles/roots-all.pem"));
        assert!(y.contains("url: http://pki.example.test/bundles/roots-all.pem"));
    }
}
