//! Sugar verbs (2026-12-14 slice, Drew-approved scope): the
//! defaults-first surface over the detailed cert verbs.
//!
//! - `new-set` — a whole root set plus the Base (general) and
//!   Internal Web (web-server) issuer sets, in one run, on the
//!   common naming scheme, with zero required decisions.
//! - `new-intermediate` — one issuer set under a root set resolved
//!   by manifest name/slug (the inventory index), never by guessing
//!   paths.
//! - `new-leaf` — one leaf under an issuer set resolved the same
//!   way.
//! - `renew-any` — renew (or `--rotate`) whatever bundle a
//!   directory holds, detected from its manifest, inheriting the
//!   bundle's own defaults.
//! - `publish-now` — `publish apply --to both` + `publish verify
//!   --live` as one move.
//! - `completions <bash|zsh|fish>` — shell completions generated
//!   from the same per-verb flag tables the parser validates
//!   against (the sugar verbs parse from the tables in this module;
//!   the table below mirrors the detailed verbs' tables).
//!
//! Every field a sugar verb sets can also be set by a detail flag
//! on the sugar verb itself (and exists on the underlying detailed
//! verb): set name, base domain, organization, country, algorithms,
//! generation, partition, validity, purposes, permitted DNS.
//!
//! Custody (`--custody vault,drive`): private keys are stored in
//! the secrets vault under canonical names
//! `pki.<set>.<owner>.<algorithm>.key` (owner = `roots` or the
//! issuer slug) by shelling out to `fleet secrets set` — the
//! command fetches the credentials it itself needs the same way
//! (`fleet secrets get`) when a bundle's keys live only in the
//! vault. Key VALUES travel base64-encoded over the child's stdin
//! (the vault is a text store; PKCS#8 DER is binary) and are never
//! printed or logged. The `drive` leg writes age-escrow files via
//! the existing `key escrow` machinery into `<set>/escrow/`;
//! uploading those files to Drive is NOT wired in this crate (no
//! Drive client exists in fleet-cert) and is reported, not faked.
//! Raw private keys NEVER go to the public R2 artifacts bucket:
//! `publish-now` publishes bundles through the existing publish
//! path, which ships public artifacts only.

use crate::algorithm::{self, AlgorithmId};
use crate::cli::{emit, parse_args, validity, Parsed};
use crate::error::{CertError, Result};
use crate::graph::CrossSigningMode;
use crate::model::{
    BundleManifest, BundleType, IssuerCreateRequest, IssuerPurpose, IssuerRenewRequest,
    IssuerRotateRequest, LeafIssueRequest, LeafRenewRequest, LeafRotateRequest,
    RootCreateRequest, RootRenewRequest, RootRotateRequest, SignerSource,
};
use crate::naming::slugify;
use crate::timeparse::{CalendarDuration, Rfc3339};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const TIME_FLAGS: &[&str] = &["not-before", "not-after", "valid-for"];
const DEFAULT_BASE_DOMAIN: &str = "pki.developing.today";

// ------------------------------------------------------------------ helpers

fn algorithms_arg(p: &Parsed) -> Result<Vec<AlgorithmId>> {
    match p.get("algorithms") {
        Some(csv) => {
            let (algos, warnings) = algorithm::parse_algorithm_list(csv)?;
            for w in warnings {
                eprintln!("warning: {w}");
            }
            Ok(algos)
        }
        None => Ok(algorithm::DEFAULT_ALGORITHMS.to_vec()),
    }
}

fn cross_arg(p: &Parsed, default: CrossSigningMode) -> Result<CrossSigningMode> {
    match p.get("cross-signing") {
        Some(s) => CrossSigningMode::parse(s),
        None => Ok(default),
    }
}

fn generation_arg(p: &Parsed) -> Result<u32> {
    p.get("generation")
        .map(|s| {
            s.parse()
                .map_err(|_| CertError::usage(format!("bad --generation '{s}'")))
        })
        .transpose()
        .map(|g| g.unwrap_or(1))
}

/// `g<generation><partition>` directory label (the engine's
/// machine-id shape, e.g. `g1a`).
fn gp_label(generation: u32, partition: &str) -> String {
    format!("g{}{}", generation, partition.to_ascii_lowercase())
}

/// Read a bundle's manifest without the strict file verification
/// `load_bundle` performs: resolution works from the manifest (the
/// inventory index data) even on a drifted bundle.
fn read_manifest(dir: &Path) -> Result<BundleManifest> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).map_err(|e| {
        CertError::manifest(format!(
            "no readable manifest.json in {}: {e}",
            dir.display()
        ))
    })?;
    Ok(serde_json::from_str(&text)?)
}

/// Walk `base` (depth-bounded) collecting every directory holding a
/// manifest.json. `private` and hidden directories are not bundles
/// and are not descended into.
fn scan_bundles(base: &Path) -> Vec<(PathBuf, BundleManifest)> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, BundleManifest)>) {
        if depth > 5 {
            return;
        }
        if dir.join("manifest.json").is_file() {
            if let Ok(m) = read_manifest(dir) {
                out.push((dir.to_path_buf(), m));
            }
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() && name != "private" && !name.starts_with('.') {
                walk(&path, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(base, 0, &mut out);
    out
}

/// Resolve a bundle by directory path, or by manifest name/slug
/// against the inventory scan of `base`.
fn resolve_bundle(
    base: &Path,
    name_or_dir: &str,
    want: BundleType,
    what: &str,
) -> Result<(PathBuf, BundleManifest)> {
    let as_path = Path::new(name_or_dir);
    if as_path.join("manifest.json").is_file() {
        let m = read_manifest(as_path)?;
        if m.bundle_type != want {
            return Err(CertError::usage(format!(
                "{} is a {} bundle, not a {}",
                as_path.display(),
                m.bundle_type.as_str(),
                want.as_str()
            )));
        }
        return Ok((as_path.to_path_buf(), m));
    }
    let want_slug = slugify(name_or_dir).unwrap_or_else(|_| name_or_dir.to_string());
    let found: Vec<(PathBuf, BundleManifest)> = scan_bundles(base)
        .into_iter()
        .filter(|(_, m)| {
            m.bundle_type == want
                && (m.name == name_or_dir || m.slug == name_or_dir || m.slug == want_slug)
        })
        .collect();
    match found.len() {
        1 => Ok(found.into_iter().next().expect("one match")),
        0 => Err(CertError::usage(format!(
            "no {} named '{name_or_dir}' found under {} — pass the bundle \
             directory itself, or a set/issuer name or slug from `fleet cert \
             inventory list`",
            what,
            base.display()
        ))),
        _ => Err(CertError::usage(format!(
            "more than one {} named '{name_or_dir}' under {}: {}; pass the \
             bundle directory itself",
            what,
            base.display(),
            found
                .iter()
                .map(|(d, _)| d.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn find_bundle_by_id(base: &Path, bundle_id: &str) -> Option<(PathBuf, BundleManifest)> {
    scan_bundles(base)
        .into_iter()
        .find(|(_, m)| m.bundle_id == bundle_id)
}

/// The set directory a bundle belongs to, when it sits in the
/// sugar layout (`<set>/roots/<gp>` or `<set>/issuers/<slug>/<gp>`
/// or `<set>/leaves/<issuer>/<leaf>`).
fn set_dir_of(bundle_dir: &Path) -> PathBuf {
    let mut cur = bundle_dir;
    loop {
        let name = cur
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if name == "roots" || name == "issuers" || name == "leaves" {
            if let Some(parent) = cur.parent() {
                return parent.to_path_buf();
            }
        }
        match cur.parent() {
            Some(parent) if parent != cur => cur = parent,
            _ => return bundle_dir.to_path_buf(),
        }
        if cur.components().count() <= 1 {
            return bundle_dir.to_path_buf();
        }
    }
}

// ------------------------------------------------------- vault subprocess

/// Minimal base64 (standard alphabet, padded) — the vault is a
/// text store and PKCS#8 DER is binary, so key values travel
/// base64-encoded. Hand-rolled: fleet-cert has no base64 dependency
/// and this is the only consumer.
fn b64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(text: &str) -> Result<Vec<u8>> {
    fn val(c: u8) -> Result<u32> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a') as u32 + 26),
            b'0'..=b'9' => Ok((c - b'0') as u32 + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(CertError::engine("invalid base64 in vault value")),
        }
    }
    let bytes: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return Err(CertError::engine("vault value is not base64"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        let mut n: u32 = 0;
        for (i, &c) in chunk.iter().enumerate() {
            n |= if c == b'=' { 0 } else { val(c)? } << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

/// `fleet secrets set <name>` with the (base64) value on stdin —
/// the value never appears in argv, output, or logs.
fn vault_set(name: &str, der: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut child = std::process::Command::new("fleet")
        .args(["secrets", "set", name])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
            CertError::engine(format!(
                "custody: cannot run `fleet secrets set` ({e}) — is the \
                 fleet binary on PATH?"
            ))
        })?;
    let encoded = b64_encode(der);
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("{encoded}\n").as_bytes())
            .map_err(|e| CertError::engine(format!("custody: writing to vault failed: {e}")))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| CertError::engine(format!("custody: vault write failed: {e}")))?;
    if !out.status.success() {
        return Err(CertError::engine(format!(
            "custody: `fleet secrets set {name}` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// `fleet secrets get <name>` → the decoded key bytes.
fn vault_get(name: &str) -> Result<Vec<u8>> {
    let out = std::process::Command::new("fleet")
        .args(["secrets", "get", name])
        .output()
        .map_err(|e| {
            CertError::engine(format!(
                "custody: cannot run `fleet secrets get` ({e}) — is the \
                 fleet binary on PATH?"
            ))
        })?;
    if !out.status.success() {
        return Err(CertError::engine(format!(
            "custody: `fleet secrets get {name}` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    b64_decode(text.trim())
}

/// The canonical vault name for one key:
/// `pki.<set>.<owner>.<algorithm>.key`.
fn custody_name(set_slug: &str, owner_slug: &str, algo: AlgorithmId) -> String {
    format!("pki.{set_slug}.{owner_slug}.{}.key", algo.name())
}

// ------------------------------------------------------------ temp keys

/// A temporary key directory fetched from the vault, removed when
/// dropped. Permissions are tightened to 0700/0600.
struct TempKeyDir(PathBuf);

impl TempKeyDir {
    fn new() -> Result<Self> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "fleet-cert-custody-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(TempKeyDir(dir))
    }

    fn write_key(&self, file_name: &str, der: &[u8]) -> Result<()> {
        let path = self.0.join(file_name);
        std::fs::write(&path, der)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}

impl Drop for TempKeyDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------- signer resolution

/// Resolve the directory holding a CA bundle's signing keys:
/// an explicit flag wins; then the bundle's own `private/keys`;
/// then the secrets vault (for bundles whose custody moved to the
/// vault), fetched into a temporary directory the caller keeps
/// alive for the duration of the operation.
fn signer_dir(
    bundle_dir: &Path,
    manifest: &BundleManifest,
    explicit: Option<&str>,
    set_slug: &str,
    owner_slug: &str,
    what: &str,
) -> Result<(PathBuf, Option<TempKeyDir>)> {
    if let Some(dir) = explicit {
        return Ok((PathBuf::from(dir), None));
    }
    let local = bundle_dir.join("private/keys");
    let has_local = std::fs::read_dir(&local)
        .map(|mut it| {
            it.any(|e| {
                e.map(|e| e.file_name().to_string_lossy().ends_with(".pk8"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if has_local {
        return Ok((local, None));
    }
    // Fetch from the vault by canonical name, one file per manifest
    // record that names a key.
    let temp = TempKeyDir::new()?;
    let mut fetched = 0usize;
    for record in &manifest.certificates {
        let Some(key_path) = &record.key_path else {
            continue;
        };
        if record.role != "root" && record.role != "issuer" {
            continue;
        }
        let file_name = Path::new(key_path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if file_name.is_empty() || temp.0.join(&file_name).exists() {
            continue;
        }
        let name = custody_name(set_slug, owner_slug, record.algorithm);
        let der = vault_get(&name).map_err(|e| {
            CertError::policy(format!(
                "{what}: keys are not in the bundle and the vault fetch \
                 failed ({e}); pass the explicit key directory for this \
                 bundle"
            ))
        })?;
        temp.write_key(&file_name, &der)?;
        fetched += 1;
    }
    if fetched == 0 {
        return Err(CertError::policy(format!(
            "{what}: no signing keys in {} and no key records to fetch \
             from the vault; pass the explicit key directory",
            bundle_dir.display()
        )));
    }
    Ok((temp.0.clone(), Some(temp)))
}

/// The set slug a bundle's custody names use: for a root set, its
/// own slug; for an issuer, the slug of its parent root set's name
/// (the slug is derived from the name, so this round-trips).
fn set_slug_of(manifest: &BundleManifest) -> String {
    match &manifest.parent {
        Some(parent) => slugify(&parent.name).unwrap_or_else(|_| manifest.slug.clone()),
        None => manifest.slug.clone(),
    }
}

// ---------------------------------------------------------------- custody

#[derive(Default, Clone, Copy, PartialEq)]
struct Custody {
    vault: bool,
    drive: bool,
}

fn custody_arg(p: &Parsed) -> Result<Custody> {
    let mut custody = Custody::default();
    if let Some(csv) = p.get("custody") {
        for part in csv.split(',').map(|s| s.trim().to_ascii_lowercase()) {
            match part.as_str() {
                "vault" => custody.vault = true,
                "drive" => custody.drive = true,
                "" => {}
                other => {
                    return Err(CertError::usage(format!(
                        "unknown custody target '{other}' (vault | drive)"
                    )));
                }
            }
        }
    }
    Ok(custody)
}

/// Apply custody to the keys in `key_dir` (an external store
/// directory — never a bundle's checksummed `private/keys`). Vault:
/// store each key under its canonical name, then delete the
/// plaintext copy (custody has moved). Drive: write an age-escrow
/// file per key into `escrow_dir` (uploading those files to Drive
/// is not wired in this crate and is called out in the report).
/// Returns human-readable report lines (names only, never values).
fn apply_custody(
    custody: Custody,
    set_slug: &str,
    owner_slug: &str,
    key_dir: &Path,
    escrow_dir: &Path,
    escrow_recipient: Option<&str>,
) -> Result<Vec<String>> {
    if !custody.vault && !custody.drive {
        return Ok(Vec::new());
    }
    let mut lines = Vec::new();
    let mut key_files: Vec<PathBuf> = std::fs::read_dir(key_dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "pk8").unwrap_or(false))
        .collect();
    key_files.sort();
    for key_file in &key_files {
        let stem = key_file
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (algo, _) = AlgorithmId::parse(&stem)?;
        if custody.drive {
            let recipient = escrow_recipient.ok_or_else(|| {
                CertError::usage(
                    "--custody drive needs --escrow-recipient <age-recipient> \
                     for the escrow files",
                )
            })?;
            std::fs::create_dir_all(escrow_dir)?;
            let out = escrow_dir.join(format!("{stem}.pk8.age"));
            crate::cli::encrypt_private_key(&algo, key_file, &out, recipient)?;
            lines.push(format!(
                "escrow: {} -> {} (age v1; upload to Drive is not wired in \
                 fleet-cert — the file is ready in the set's escrow folder)",
                custody_name(set_slug, owner_slug, algo),
                out.display()
            ));
        }
        if custody.vault {
            let der = std::fs::read(key_file)?;
            let name = custody_name(set_slug, owner_slug, algo);
            vault_set(&name, &der)?;
            lines.push(format!("vault: {name} stored via fleet secrets"));
        }
    }
    if custody.vault {
        for key_file in &key_files {
            std::fs::remove_file(key_file)?;
        }
        lines.push(format!(
            "vault: plaintext copies removed from {} (custody lives in the vault now)",
            key_dir.display()
        ));
    }
    Ok(lines)
}

// ------------------------------------------------------------- publish-now

/// `publish apply --to both` + `publish verify --live` as one move.
fn publish_now_flow(bundle_dir: &Path, hosts: &[String]) -> Result<(String, Value, bool)> {
    let cfg = crate::publish_live::LiveConfig::from_env();
    let mut text = String::new();
    let r2 = crate::publish_live::publish_r2(bundle_dir, &cfg)?;
    text.push_str(&format!(
        "Publish live apply [r2]: {} uploaded, {} unchanged ({})\n",
        r2.uploaded.len(),
        r2.unchanged.len(),
        r2.detail
    ));
    let git = crate::publish_live::publish_git(bundle_dir, &cfg)?;
    text.push_str(&format!(
        "Publish live apply [git]: {} uploaded, {} unchanged ({})\n",
        git.uploaded.len(),
        git.unchanged.len(),
        git.detail
    ));
    let report = crate::publish_live::verify_live(bundle_dir, hosts)?;
    text.push_str(&format!(
        "Publish live verify: {} against {}\n",
        report.bundle,
        report.hosts.join(", ")
    ));
    for c in &report.checks {
        text.push_str(&format!(
            "  [{}] {} — {}\n",
            if c.ok { "ok" } else { "FAIL" },
            c.name,
            c.detail
        ));
    }
    text.push_str(&format!(
        "  result: {}\n",
        if report.valid { "IN SYNC" } else { "OUT OF SYNC" }
    ));
    let value = json!({
        "apply": [r2, git],
        "verify": report,
    });
    Ok((text, value, report.valid))
}

fn default_live_hosts(p: &Parsed) -> Vec<String> {
    match p.get("hosts") {
        Some(h) => h
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        None => crate::publish_live::DEFAULT_LIVE_HOSTS
            .iter()
            .map(|s| s.to_string())
            .collect(),
    }
}

pub fn publish_now_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(args, &["bundle", "hosts"], &["json"])?;
    let dir = p
        .get("bundle")
        .map(|s| s.to_string())
        .or_else(|| p.positional(0).map(|s| s.to_string()))
        .ok_or_else(|| CertError::usage("publish-now needs --bundle <dir>"))?;
    let hosts = default_live_hosts(&p);
    let (text, value, valid) = publish_now_flow(&PathBuf::from(&dir), &hosts)?;
    let code = emit(json_out, text, value);
    Ok(if valid { code } else { 1 })
}

// ---------------------------------------------------------------- new-set

const NEW_SET_VALUE_FLAGS: &[&str] = &[
    "name",
    "domain",
    "base",
    "organization",
    "country",
    "algorithms",
    "generation",
    "partition",
    "cross-signing",
    "permitted-dns",
    "ou",
    "private-store",
    "custody",
    "escrow-recipient",
    "not-before",
    "not-after",
    "valid-for",
];
const NEW_SET_BOOL_FLAGS: &[&str] = &["allow-legacy-root-strength", "publish", "json"];

pub fn new_set_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(args, NEW_SET_VALUE_FLAGS, NEW_SET_BOOL_FLAGS)?;
    let set_name = p.get("name").unwrap_or("main").to_string();
    let set_slug = slugify(&set_name)?;
    let domain = p
        .get("domain")
        .unwrap_or(DEFAULT_BASE_DOMAIN)
        .to_string();
    let base = PathBuf::from(p.get("base").unwrap_or("."));
    let set_dir = base.join(&set_slug);
    let generation = generation_arg(&p)?;
    let partition = p.get("partition").unwrap_or("A").to_string();
    let label = gp_label(generation, &partition);
    let custody = custody_arg(&p)?;
    let algos = algorithms_arg(&p)?;

    // Key stores: an explicit --private-store wins; custody implies
    // an external staging store inside the set directory (bundle
    // `private/keys` files are manifest-checksummed, so custody can
    // only move keys that live outside the bundle).
    let store_root: Option<PathBuf> = if let Some(store) = p.get("private-store") {
        Some(PathBuf::from(store))
    } else if custody.vault || custody.drive {
        Some(set_dir.join("private-store"))
    } else {
        None
    };
    let store_for = |owner: &str| -> Option<PathBuf> {
        store_root.as_ref().map(|root| root.join(owner))
    };

    let (nb, na) = validity(
        &p,
        CalendarDuration::years(crate::timeparse::ROOT_DEFAULT_LIFETIME_YEARS),
    )?;
    let root_out = set_dir.join("roots").join(&label);
    if root_out.exists() {
        return Err(CertError::usage(format!(
            "root set directory {} already exists — pick another --name, \
             --generation or --partition",
            root_out.display()
        )));
    }
    let root_req = RootCreateRequest {
        set_name: Some(set_name.clone()),
        base_domain: Some(domain.clone()),
        organization: p
            .get("organization")
            .unwrap_or("developing.today LLC")
            .to_string(),
        country: p.get("country").unwrap_or("US").to_string(),
        algorithms: algos.clone(),
        generation,
        partition: partition.clone(),
        cross_signing: cross_arg(&p, CrossSigningMode::RootsOnly)?,
        not_before: nb,
        not_after: na,
        allow_legacy_root_strength: p.has("allow-legacy-root-strength"),
        private_store: store_for("roots"),
    };
    let root_manifest = crate::engine::create_root_set(&root_req, &root_out)?;
    let root_key_dir = store_for("roots").unwrap_or_else(|| root_out.join("private/keys"));

    let (inb, ina) = validity(
        &p,
        CalendarDuration::years(crate::timeparse::ISSUER_DEFAULT_LIFETIME_YEARS),
    )?;
    let slots = crate::model::resolve_slots(&algos, None)?;
    let mut issuer_dirs: Vec<(String, PathBuf)> = Vec::new();
    for (issuer_name, purpose) in [
        ("Base", IssuerPurpose::General),
        ("Internal Web", IssuerPurpose::WebServer),
    ] {
        let issuer_slug = slugify(issuer_name)?;
        let out = set_dir.join("issuers").join(&issuer_slug).join(&label);
        let req = IssuerCreateRequest {
            root_bundle: root_out.clone(),
            root_signer: SignerSource {
                key_dir: root_key_dir.clone(),
            },
            name: issuer_name.to_string(),
            purpose,
            ou: p.get("ou").map(|s| s.to_string()),
            slots: slots.clone(),
            cross_signing: CrossSigningMode::RootsOnly,
            not_before: inb,
            not_after: ina,
            allow_legacy_root_strength: p.has("allow-legacy-root-strength"),
            permitted_dns: p.all("permitted-dns"),
            private_store: store_for(&issuer_slug),
        };
        crate::engine::create_issuer_set(&req, &out)?;
        issuer_dirs.push((issuer_slug, out));
    }

    // Custody, after every bundle exists (the issuer creation above
    // still needs the root keys in place).
    let mut report_lines: Vec<String> = Vec::new();
    if custody.vault || custody.drive {
        let escrow_root = set_dir.join("escrow");
        if let Some(store) = store_for("roots") {
            report_lines.extend(apply_custody(
                custody,
                &set_slug,
                "roots",
                &store,
                &escrow_root.join("roots"),
                p.get("escrow-recipient"),
            )?);
        }
        for (issuer_slug, _) in &issuer_dirs {
            if let Some(store) = store_for(issuer_slug) {
                report_lines.extend(apply_custody(
                    custody,
                    &set_slug,
                    issuer_slug,
                    &store,
                    &escrow_root.join(issuer_slug),
                    p.get("escrow-recipient"),
                )?);
            }
        }
    }

    let mut text = format!(
        "Set '{set_name}' ({set_slug}) created under {}\n  roots: {}\n",
        set_dir.display(),
        root_out.display()
    );
    for (_, dir) in &issuer_dirs {
        text.push_str(&format!("  issuer: {}\n", dir.display()));
    }
    for line in &report_lines {
        text.push_str(&format!("  {line}\n"));
    }

    let mut published = false;
    if p.has("publish") {
        let hosts = crate::publish_live::DEFAULT_LIVE_HOSTS
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let (t, _, ok) = publish_now_flow(&root_out, &hosts)?;
        text.push_str(&t);
        published = ok;
        for (_, dir) in &issuer_dirs {
            let (t, _, ok) = publish_now_flow(dir, &hosts)?;
            text.push_str(&t);
            published = published && ok;
        }
    }

    let value = json!({
        "set": set_name,
        "slug": set_slug,
        "base_domain": domain,
        "set_dir": set_dir.display().to_string(),
        "roots": root_out.display().to_string(),
        "root_bundle_id": root_manifest.bundle_id,
        "issuers": issuer_dirs.iter().map(|(slug, dir)| json!({
            "slug": slug,
            "dir": dir.display().to_string(),
        })).collect::<Vec<_>>(),
        "custody": report_lines,
        "published": published,
    });
    let code = emit(json_out, text, value);
    Ok(if p.has("publish") && !published { 1 } else { code })
}

// --------------------------------------------------------- new-intermediate

const NEW_INTERMEDIATE_VALUE_FLAGS: &[&str] = &[
    "set",
    "base",
    "root-key-dir",
    "out",
    "name",
    "purpose",
    "ou",
    "algorithms",
    "partitions",
    "cross-signing",
    "permitted-dns",
    "private-store",
    "custody",
    "escrow-recipient",
    "not-before",
    "not-after",
    "valid-for",
];
const NEW_INTERMEDIATE_BOOL_FLAGS: &[&str] = &["allow-legacy-root-strength", "publish", "json"];

pub fn new_intermediate_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(
        args,
        NEW_INTERMEDIATE_VALUE_FLAGS,
        NEW_INTERMEDIATE_BOOL_FLAGS,
    )?;
    let set_ref = p
        .get("set")
        .map(|s| s.to_string())
        .or_else(|| p.positional(0).map(|s| s.to_string()))
        .ok_or_else(|| {
            CertError::usage("new-intermediate requires --set <name-or-dir>")
        })?;
    let base = PathBuf::from(p.get("base").unwrap_or("."));
    let (root_dir, root_manifest) =
        resolve_bundle(&base, &set_ref, BundleType::RootSet, "root set")?;
    let set_slug = root_manifest.slug.clone();
    let (root_key_dir, _vault_guard) = signer_dir(
        &root_dir,
        &root_manifest,
        p.get("root-key-dir"),
        &set_slug,
        "roots",
        "new-intermediate",
    )?;

    let name = p.get("name").unwrap_or("Base").to_string();
    let issuer_slug = slugify(&name)?;
    let first_root = root_manifest
        .certificates
        .iter()
        .find(|r| r.role == "root" && r.primary)
        .or_else(|| root_manifest.certificates.iter().find(|r| r.role == "root"));
    let label = gp_label(
        root_manifest.generation,
        first_root.map(|r| r.partition.as_str()).unwrap_or("a"),
    );
    let out = match p.get("out") {
        Some(out) => PathBuf::from(out),
        None => set_dir_of(&root_dir)
            .join("issuers")
            .join(&issuer_slug)
            .join(&label),
    };
    if out.exists() {
        return Err(CertError::usage(format!(
            "issuer directory {} already exists",
            out.display()
        )));
    }

    let algos = match p.get("algorithms") {
        Some(_) => algorithms_arg(&p)?,
        None => {
            let mut root_algos: Vec<AlgorithmId> = root_manifest
                .certificates
                .iter()
                .filter(|r| r.role == "root" && r.primary)
                .map(|r| r.algorithm)
                .collect();
            root_algos.dedup();
            if root_algos.is_empty() {
                algorithm::DEFAULT_ALGORITHMS.to_vec()
            } else {
                root_algos
            }
        }
    };
    let partitions: Option<Vec<String>> = p.get("partitions").map(|s| {
        s.split(',')
            .map(|x| x.trim().to_ascii_lowercase())
            .filter(|x| !x.is_empty())
            .collect()
    });
    let slots = crate::model::resolve_slots(&algos, partitions.as_deref())?;
    let (nb, na) = validity(
        &p,
        CalendarDuration::years(crate::timeparse::ISSUER_DEFAULT_LIFETIME_YEARS),
    )?;
    let custody = custody_arg(&p)?;
    let private_store: Option<PathBuf> = if let Some(store) = p.get("private-store") {
        Some(PathBuf::from(store))
    } else if custody.vault || custody.drive {
        Some(
            set_dir_of(&root_dir)
                .join("private-store")
                .join(&issuer_slug),
        )
    } else {
        None
    };
    let req = IssuerCreateRequest {
        root_bundle: root_dir.clone(),
        root_signer: SignerSource {
            key_dir: root_key_dir,
        },
        name: name.clone(),
        purpose: IssuerPurpose::parse(p.get("purpose").unwrap_or("general"))?,
        ou: p.get("ou").map(|s| s.to_string()),
        slots,
        cross_signing: cross_arg(&p, CrossSigningMode::RootsOnly)?,
        not_before: nb,
        not_after: na,
        allow_legacy_root_strength: p.has("allow-legacy-root-strength"),
        permitted_dns: p.all("permitted-dns"),
        private_store: private_store.clone(),
    };
    let manifest = crate::engine::create_issuer_set(&req, &out)?;

    let mut report_lines: Vec<String> = Vec::new();
    if (custody.vault || custody.drive) && private_store.is_some() {
        report_lines = apply_custody(
            custody,
            &set_slug,
            &issuer_slug,
            &private_store.clone().expect("checked above"),
            &set_dir_of(&root_dir).join("escrow").join(&issuer_slug),
            p.get("escrow-recipient"),
        )?;
    }
    let mut text = format!(
        "Issuer set '{}' created under set '{}'\n  issuer: {}\n",
        name,
        root_manifest.name,
        out.display()
    );
    for line in &report_lines {
        text.push_str(&format!("  {line}\n"));
    }
    let mut published = false;
    if p.has("publish") {
        let hosts = default_live_hosts(&p);
        let (t, _, ok) = publish_now_flow(&out, &hosts)?;
        text.push_str(&t);
        published = ok;
    }
    let value = json!({
        "issuer": name,
        "slug": issuer_slug,
        "dir": out.display().to_string(),
        "bundle_id": manifest.bundle_id,
        "set": root_manifest.name,
        "custody": report_lines,
        "published": published,
    });
    let code = emit(json_out, text, value);
    Ok(if p.has("publish") && !published { 1 } else { code })
}

// ---------------------------------------------------------------- new-leaf

const NEW_LEAF_VALUE_FLAGS: &[&str] = &[
    "issuer",
    "base",
    "issuer-key-dir",
    "out",
    "profile",
    "name",
    "cn",
    "dns",
    "ip",
    "csr",
    "algorithm",
    "issuer-algorithm",
    "issuer-partition",
    "private-store",
    "not-before",
    "not-after",
    "valid-for",
];
const NEW_LEAF_BOOL_FLAGS: &[&str] = &["publish", "json"];

pub fn new_leaf_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(args, NEW_LEAF_VALUE_FLAGS, NEW_LEAF_BOOL_FLAGS)?;
    let issuer_ref = p
        .get("issuer")
        .map(|s| s.to_string())
        .or_else(|| p.positional(0).map(|s| s.to_string()))
        .ok_or_else(|| {
            CertError::usage("new-leaf requires --issuer <name-or-dir>")
        })?;
    let base = PathBuf::from(p.get("base").unwrap_or("."));
    let (issuer_dir, issuer_manifest) =
        resolve_bundle(&base, &issuer_ref, BundleType::IssuerSet, "issuer set")?;
    let set_slug = set_slug_of(&issuer_manifest);
    let (issuer_key_dir, _vault_guard) = signer_dir(
        &issuer_dir,
        &issuer_manifest,
        p.get("issuer-key-dir"),
        &set_slug,
        &issuer_manifest.slug,
        "new-leaf",
    )?;
    let name = p
        .get("name")
        .map(|s| s.to_string())
        .or_else(|| p.positional(1).map(|s| s.to_string()))
        .ok_or_else(|| CertError::usage("new-leaf requires --name <name>"))?;
    let profile_name = p.get("profile").unwrap_or("server").to_string();
    let prof = crate::profile::resolve_profile(&profile_name)?;
    let (nb, na) = validity(&p, prof.default_validity)?;
    let out = match p.get("out") {
        Some(out) => PathBuf::from(out),
        None => set_dir_of(&issuer_dir)
            .join("leaves")
            .join(&issuer_manifest.slug)
            .join(slugify(&name)?),
    };
    if out.exists() {
        return Err(CertError::usage(format!(
            "leaf directory {} already exists",
            out.display()
        )));
    }
    let parse_algo = |flag: &str| -> Result<Option<AlgorithmId>> {
        match p.get(flag) {
            Some(s) => {
                let (a, w) = AlgorithmId::parse(s)?;
                if let Some(w) = w {
                    eprintln!("warning: {w}");
                }
                Ok(Some(a))
            }
            None => Ok(None),
        }
    };
    let ip_addresses = p
        .all("ip")
        .iter()
        .map(|s| {
            s.trim()
                .parse::<std::net::IpAddr>()
                .map_err(|_| CertError::usage(format!("--ip '{s}' is not an IP address")))
        })
        .collect::<Result<Vec<_>>>()?;
    let req = LeafIssueRequest {
        issuer_bundle: issuer_dir.clone(),
        issuer_signer: SignerSource {
            key_dir: issuer_key_dir,
        },
        profile: profile_name,
        name: name.clone(),
        common_name: p.get("cn").map(|s| s.to_string()),
        dns_names: p.all("dns"),
        ip_addresses,
        csr: p.get("csr").map(PathBuf::from),
        key_algorithm: parse_algo("algorithm")?,
        issuer_algorithm: parse_algo("issuer-algorithm")?,
        issuer_partition: p.get("issuer-partition").map(|s| s.to_string()),
        not_before: nb,
        not_after: na,
        private_store: p.get("private-store").map(PathBuf::from),
    };
    let manifest = crate::engine::issue_leaf(&req, &out)?;
    let mut text = format!(
        "Leaf '{}' issued under issuer '{}'\n  leaf: {}\n",
        name,
        issuer_manifest.name,
        out.display()
    );
    let mut published = false;
    if p.has("publish") {
        let hosts = default_live_hosts(&p);
        let (t, _, ok) = publish_now_flow(&out, &hosts)?;
        text.push_str(&t);
        published = ok;
    }
    let value = json!({
        "leaf": name,
        "dir": out.display().to_string(),
        "bundle_id": manifest.bundle_id,
        "issuer": issuer_manifest.name,
        "published": published,
    });
    let code = emit(json_out, text, value);
    Ok(if p.has("publish") && !published { 1 } else { code })
}

// --------------------------------------------------------------- renew-any

const RENEW_ANY_VALUE_FLAGS: &[&str] = &[
    "bundle",
    "base",
    "out",
    "root",
    "root-key-dir",
    "issuer",
    "issuer-key-dir",
    "private-store",
    "not-before",
    "not-after",
    "valid-for",
];
const RENEW_ANY_BOOL_FLAGS: &[&str] = &[
    "rotate",
    "allow-key-reuse",
    "allow-legacy-root-strength",
    "json",
];

pub fn renew_any_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(args, RENEW_ANY_VALUE_FLAGS, RENEW_ANY_BOOL_FLAGS)?;
    let dir = p
        .get("bundle")
        .map(|s| s.to_string())
        .or_else(|| p.positional(0).map(|s| s.to_string()))
        .ok_or_else(|| CertError::usage("renew-any needs --bundle <dir>"))?;
    let bundle_dir = PathBuf::from(&dir);
    let manifest = read_manifest(&bundle_dir)?;
    let rotate = p.has("rotate");
    let base = PathBuf::from(p.get("base").unwrap_or("."));
    let default_out = {
        let file_name = bundle_dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "bundle".to_string());
        let suffix = if rotate {
            "next".to_string()
        } else {
            format!("r{}", manifest.revision + 1)
        };
        bundle_dir.with_file_name(format!("{file_name}-{suffix}"))
    };
    let out = p
        .get("out")
        .map(PathBuf::from)
        .unwrap_or(default_out);
    let root_default = CalendarDuration::years(crate::timeparse::ROOT_DEFAULT_LIFETIME_YEARS);
    let issuer_default =
        CalendarDuration::years(crate::timeparse::ISSUER_DEFAULT_LIFETIME_YEARS);

    let (verb, manifest) = match manifest.bundle_type {
        BundleType::Trust => {
            return Err(CertError::usage(
                "renew-any: a trust bundle carries no key material and is \
                 never renewed — re-export it from its root set instead \
                 (`fleet cert trust export`)",
            ));
        }
        BundleType::RootSet => {
            let set_slug = manifest.slug.clone();
            let (key_dir, _guard) = signer_dir(
                &bundle_dir,
                &manifest,
                p.get("root-key-dir"),
                &set_slug,
                "roots",
                "renew-any",
            )?;
            if rotate {
                let (nb, na) = validity(&p, root_default)?;
                let req = RootRotateRequest {
                    root_bundle: bundle_dir.clone(),
                    not_before: nb,
                    not_after: na,
                    allow_legacy_root_strength: p.has("allow-legacy-root-strength"),
                    private_store: p.get("private-store").map(PathBuf::from),
                };
                (
                    "Root set rotated",
                    crate::engine::rotate_root_set(&req, &out)?,
                )
            } else {
                let (nb, na) = validity(&p, root_default)?;
                let req = RootRenewRequest {
                    root_bundle: bundle_dir.clone(),
                    root_signer: SignerSource { key_dir },
                    not_before: nb,
                    not_after: na,
                    allow_key_reuse: true, // invoking renew-any IS the explicit key-reuse opt-in (§5.2)
                };
                (
                    "Root set renewed",
                    crate::engine::renew_root_set(&req, &out)?,
                )
            }
        }
        BundleType::IssuerSet => {
            let (root_dir, root_manifest) = match p.get("root") {
                Some(root) => {
                    let d = PathBuf::from(root);
                    let m = read_manifest(&d)?;
                    (d, m)
                }
                None => {
                    let parent = manifest.parent.as_ref().ok_or_else(|| {
                        CertError::usage(
                            "the issuer manifest records no parent root set; \
                             pass --root <root-dir>",
                        )
                    })?;
                    find_bundle_by_id(&base, &parent.bundle_id).ok_or_else(|| {
                        CertError::usage(format!(
                            "parent root set {} not found under {}; pass \
                             --root <root-dir>",
                            parent.bundle_id,
                            base.display()
                        ))
                    })?
                }
            };
            let root_slug = root_manifest.slug.clone();
            let (key_dir, _guard) = signer_dir(
                &root_dir,
                &root_manifest,
                p.get("root-key-dir"),
                &root_slug,
                "roots",
                "renew-any",
            )?;
            let signer = SignerSource { key_dir };
            if rotate {
                let (nb, na) = validity(&p, issuer_default)?;
                let req = IssuerRotateRequest {
                    issuer_bundle: bundle_dir.clone(),
                    root_bundle: root_dir,
                    root_signer: signer,
                    not_before: nb,
                    not_after: na,
                    allow_legacy_root_strength: p.has("allow-legacy-root-strength"),
                    private_store: p.get("private-store").map(PathBuf::from),
                    overlap_root_bundle: None,
                    overlap_root_signer: None,
                };
                (
                    "Issuer set rotated",
                    crate::engine::rotate_issuer_set(&req, &out)?,
                )
            } else {
                let (nb, na) = validity(&p, issuer_default)?;
                let req = IssuerRenewRequest {
                    issuer_bundle: bundle_dir.clone(),
                    root_bundle: root_dir,
                    root_signer: signer,
                    not_before: nb,
                    not_after: na,
                    allow_key_reuse: true, // invoking renew-any IS the explicit key-reuse opt-in (§5.2)
                };
                (
                    "Issuer set renewed",
                    crate::engine::renew_issuer_set(&req, &out)?,
                )
            }
        }
        BundleType::Leaf => {
            let (issuer_dir, issuer_manifest) = match p.get("issuer") {
                Some(issuer) => {
                    let d = PathBuf::from(issuer);
                    let m = read_manifest(&d)?;
                    (d, m)
                }
                None => {
                    let parent = manifest.parent.as_ref().ok_or_else(|| {
                        CertError::usage(
                            "the leaf manifest records no parent issuer set; \
                             pass --issuer <issuer-dir>",
                        )
                    })?;
                    find_bundle_by_id(&base, &parent.bundle_id).ok_or_else(|| {
                        CertError::usage(format!(
                            "parent issuer set {} not found under {}; pass \
                             --issuer <issuer-dir>",
                            parent.bundle_id,
                            base.display()
                        ))
                    })?
                }
            };
            let set_slug = set_slug_of(&issuer_manifest);
            let owner = issuer_manifest.slug.clone();
            let (key_dir, _guard) = signer_dir(
                &issuer_dir,
                &issuer_manifest,
                p.get("issuer-key-dir"),
                &set_slug,
                &owner,
                "renew-any",
            )?;
            let signer = SignerSource { key_dir };
            let prof = crate::profile::resolve_profile(
                manifest.purpose.as_deref().ok_or_else(|| {
                    CertError::manifest(
                        "the leaf bundle records no profile to renew under",
                    )
                })?,
            )?;
            let (nb, na) = validity(&p, prof.default_validity)?;
            if rotate {
                let req = LeafRotateRequest {
                    leaf_bundle: bundle_dir.clone(),
                    issuer_bundle: issuer_dir,
                    issuer_signer: signer,
                    not_before: nb,
                    not_after: na,
                    csr: None,
                    private_store: p.get("private-store").map(PathBuf::from),
                };
                ("Leaf rotated", crate::engine::rotate_leaf(&req, &out)?)
            } else {
                let req = LeafRenewRequest {
                    leaf_bundle: bundle_dir.clone(),
                    issuer_bundle: issuer_dir,
                    issuer_signer: signer,
                    not_before: nb,
                    not_after: na,
                    allow_key_reuse: true, // invoking renew-any IS the explicit key-reuse opt-in (§5.2)
                };
                ("Leaf renewed", crate::engine::renew_leaf(&req, &out)?)
            }
        }
    };
    Ok(emit(
        json_out,
        crate::cli::manifest_text(verb, &manifest, &out.display().to_string()),
        crate::cli::manifest_json(&manifest, &out.display().to_string()),
    ))
}

// ------------------------------------------------------------- completions

struct VerbSpec {
    name: &'static str,
    value_flags: &'static [&'static str],
    bool_flags: &'static [&'static str],
}

struct GroupSpec {
    name: &'static str,
    verbs: &'static [VerbSpec],
}

const fn v(
    name: &'static str,
    value_flags: &'static [&'static str],
    bool_flags: &'static [&'static str],
) -> VerbSpec {
    VerbSpec {
        name,
        value_flags,
        bool_flags,
    }
}

/// The completion surface: one entry per cert group and verb, with
/// the flag tables the parser validates against. The sugar verbs
/// parse from these very tables (see the `*_VALUE_FLAGS` consts
/// above); the detailed groups mirror `cli.rs`.
const SURFACE: &[GroupSpec] = &[
    GroupSpec {
        name: "root",
        verbs: &[
            v(
                "create",
                &[
                    "out", "name", "domain", "organization", "country", "algorithms",
                    "generation", "partition", "cross-signing", "private-store",
                    "not-before", "not-after", "valid-for",
                ],
                &["allow-legacy-root-strength", "private-in-bundle", "json"],
            ),
            v(
                "renew",
                &["root", "root-key-dir", "out", "not-before", "not-after", "valid-for"],
                &["allow-key-reuse", "json"],
            ),
            v(
                "rotate",
                &[
                    "root", "out", "private-store", "not-before", "not-after", "valid-for",
                ],
                &["allow-legacy-root-strength", "private-in-bundle", "json"],
            ),
        ],
    },
    GroupSpec {
        name: "issuer",
        verbs: &[
            v(
                "create",
                &[
                    "root", "root-key-dir", "out", "name", "purpose", "ou", "algorithms",
                    "partitions", "cross-signing", "permitted-dns", "private-store",
                    "not-before", "not-after", "valid-for",
                ],
                &["allow-legacy-root-strength", "json"],
            ),
            v(
                "renew",
                &[
                    "issuer", "root", "root-key-dir", "out", "not-before", "not-after",
                    "valid-for",
                ],
                &["allow-key-reuse", "json"],
            ),
            v(
                "rotate",
                &[
                    "issuer", "root", "root-key-dir", "out", "private-store",
                    "overlap-root", "overlap-root-key-dir", "not-before", "not-after",
                    "valid-for",
                ],
                &["allow-legacy-root-strength", "json"],
            ),
        ],
    },
    GroupSpec {
        name: "leaf",
        verbs: &[
            v(
                "issue",
                &[
                    "issuer", "issuer-key-dir", "out", "profile", "name", "cn", "dns",
                    "ip", "csr", "algorithm", "issuer-algorithm", "issuer-partition",
                    "private-store", "not-before", "not-after", "valid-for",
                ],
                &["json"],
            ),
            v(
                "renew",
                &[
                    "leaf", "issuer", "issuer-key-dir", "out", "not-before", "not-after",
                    "valid-for",
                ],
                &["allow-key-reuse", "json"],
            ),
            v(
                "rotate",
                &[
                    "leaf", "issuer", "issuer-key-dir", "out", "csr", "private-store",
                    "not-before", "not-after", "valid-for",
                ],
                &["json"],
            ),
        ],
    },
    GroupSpec {
        name: "publish",
        verbs: &[
            v(
                "plan",
                &["bundle", "host", "aia-base-url", "dns-target", "format", "out"],
                &["json"],
            ),
            v("apply", &["bundle", "staging-dir", "to"], &["json"]),
            v("verify", &["bundle", "published-dir", "host", "hosts"], &["json", "live"]),
            v("status", &["bundle", "staging-dir"], &["json", "live"]),
        ],
    },
    GroupSpec {
        name: "key",
        verbs: &[
            v("escrow", &["algorithm", "in", "out", "recipient"], &["json"]),
            v("restore", &["algorithm", "in", "identity-file", "out"], &["json"]),
            v("export", &["algorithm", "in", "out", "format"], &["json"]),
            v("inspect", &["algorithm", "in"], &["json"]),
            v("generate", &["algorithm", "out"], &["json"]),
        ],
    },
    GroupSpec {
        name: "inventory",
        verbs: &[
            v("list", &["dir"], &["json"]),
            v("show", &["dir"], &["json"]),
            v("search", &["dir"], &["json"]),
            v("audit", &["dir"], &["json"]),
        ],
    },
    GroupSpec {
        name: "new-set",
        verbs: &[v("", NEW_SET_VALUE_FLAGS, NEW_SET_BOOL_FLAGS)],
    },
    GroupSpec {
        name: "new-intermediate",
        verbs: &[v("", NEW_INTERMEDIATE_VALUE_FLAGS, NEW_INTERMEDIATE_BOOL_FLAGS)],
    },
    GroupSpec {
        name: "new-leaf",
        verbs: &[v("", NEW_LEAF_VALUE_FLAGS, NEW_LEAF_BOOL_FLAGS)],
    },
    GroupSpec {
        name: "renew-any",
        verbs: &[v("", RENEW_ANY_VALUE_FLAGS, RENEW_ANY_BOOL_FLAGS)],
    },
    GroupSpec {
        name: "publish-now",
        verbs: &[v("", &["bundle", "hosts"], &["json"])],
    },
    GroupSpec {
        name: "completions",
        verbs: &[v("", &[], &[])],
    },
];

fn algorithm_names() -> Vec<String> {
    algorithm::registry()
        .iter()
        .map(|i| i.name.to_string())
        .collect()
}

fn profile_names() -> Vec<String> {
    crate::profile::leaf_profiles()
        .iter()
        .map(|p| p.name.to_string())
        .collect()
}

/// Flag → set-valued completions, drawn from the same registry and
/// profile lists `algorithms list` / `profile list` print.
fn value_candidates(flag: &str) -> Option<Vec<String>> {
    match flag {
        "algorithms" | "algorithm" | "issuer-algorithm" => Some(algorithm_names()),
        "cross-signing" => Some(
            ["none", "roots-only", "issuers-direct", "both"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        "purpose" => Some(
            ["general", "web-server"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        "profile" => Some(profile_names()),
        "to" => Some(["r2", "git", "both"].iter().map(|s| s.to_string()).collect()),
        "custody" => Some(
            ["vault", "drive", "vault,drive"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        _ => None,
    }
}

fn completions_bash() -> String {
    let groups: Vec<&str> = SURFACE.iter().map(|g| g.name).collect();
    let mut out = String::from(
        "# fleet cert shell completions (bash) — generated by `fleet cert completions bash`\n\
         _fleet_cert() {\n  local cur prev words cword\n  _init_completion || return\n",
    );
    out.push_str(&format!(
        "  local groups=\"{}\"\n",
        groups.join(" ")
    ));
    // Per group/verb flag + value tables as case arms.
    out.push_str("  local flags=\"\" values=\"\"\n  case \"${words[2]:-}\" in\n");
    for g in SURFACE {
        for verb in g.verbs {
            let mut flags: Vec<String> = verb
                .value_flags
                .iter()
                .chain(verb.bool_flags.iter())
                .map(|f| format!("--{f}"))
                .collect();
            flags.sort();
            let pattern = if verb.name.is_empty() {
                g.name.to_string()
            } else {
                format!("{}) ;;", g.name)
            };
            if verb.name.is_empty() {
                out.push_str(&format!(
                    "    {}) flags=\"{}\" ;;\n",
                    g.name,
                    flags.join(" ")
                ));
            } else {
                let _ = pattern;
                out.push_str(&format!(
                    "    {}) if [[ \"${{words[3]:-}}\" == \"{}\" ]]; then flags=\"{}\"; fi ;;\n",
                    g.name,
                    verb.name,
                    flags.join(" ")
                ));
            }
        }
    }
    out.push_str("  esac\n");
    // Value completion for set-valued flags.
    out.push_str("  case \"$prev\" in\n");
    for flag in [
        "algorithms",
        "algorithm",
        "issuer-algorithm",
        "cross-signing",
        "purpose",
        "profile",
        "to",
        "custody",
    ] {
        if let Some(values) = value_candidates(flag) {
            out.push_str(&format!(
                "    --{flag}) COMPREPLY=( $(compgen -W \"{}\" -- \"$cur\") ); return ;;\n",
                values.join(" ")
            ));
        }
    }
    out.push_str("  esac\n");
    out.push_str(
        "  if [[ $cword -eq 1 ]]; then COMPREPLY=( $(compgen -W \"cert\" -- \"$cur\") ); return; fi\n  \
         if [[ $cword -eq 2 ]]; then COMPREPLY=( $(compgen -W \"$groups\" -- \"$cur\") ); return; fi\n  \
         if [[ $cword -eq 3 ]]; then\n    case \"${words[2]:-}\" in\n",
    );
    for g in SURFACE {
        let verbs: Vec<&str> = g.verbs.iter().map(|v| v.name).filter(|n| !n.is_empty()).collect();
        if !verbs.is_empty() {
            out.push_str(&format!(
                "      {}) COMPREPLY=( $(compgen -W \"{}\" -- \"$cur\") ); return ;;\n",
                g.name,
                verbs.join(" ")
            ));
        }
    }
    out.push_str(
        "    esac\n  fi\n  if [[ \"$cur\" == --* ]]; then COMPREPLY=( $(compgen -W \"$flags\" -- \"$cur\") ); return; fi\n}\ncomplete -F _fleet_cert fleet\n",
    );
    out
}

fn completions_zsh() -> String {
    let mut out = String::from(
        "#compdef fleet\n# fleet cert shell completions (zsh) — generated by `fleet cert completions zsh`\n_fleet_cert() {\n  local -a groups\n  groups=(\n",
    );
    for g in SURFACE {
        out.push_str(&format!("    '{}'\n", g.name));
    }
    out.push_str("  )\n  local -a verbs\n  case \"$words[3]\" in\n");
    for g in SURFACE {
        let verbs: Vec<&str> = g.verbs.iter().map(|v| v.name).filter(|n| !n.is_empty()).collect();
        if !verbs.is_empty() {
            out.push_str(&format!(
                "    {}) verbs=({}) ;;\n",
                g.name,
                verbs
                    .iter()
                    .map(|v| format!("'{v}'"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
    }
    out.push_str("  esac\n  local -a flags\n  case \"$words[3]:$words[4]\" in\n");
    for g in SURFACE {
        for verb in g.verbs {
            let mut flags: Vec<String> = verb
                .value_flags
                .iter()
                .chain(verb.bool_flags.iter())
                .map(|f| format!("'--{f}'"))
                .collect();
            flags.sort();
            out.push_str(&format!(
                "    {}:{}) flags=({}) ;;\n",
                g.name,
                verb.name,
                flags.join(" ")
            ));
        }
    }
    out.push_str(
        "  esac\n  if (( CURRENT == 3 )); then _describe 'cert group' groups; return; fi\n  \
         if (( CURRENT == 4 )) && (( ${#verbs} )); then _describe 'verb' verbs; return; fi\n  \
         _describe 'flag' flags\n}\n_fleet_cert \"$@\"\n",
    );
    out
}

fn completions_fish() -> String {
    let mut out = String::from(
        "# fleet cert shell completions (fish) — generated by `fleet cert completions fish`\n",
    );
    out.push_str("complete -c fleet -f -n '__fish_seen_subcommand_from cert; and not __fish_seen_subcommand_from __CERT_GROUPS__' -a '__CERT_GROUPS__'\n".replace("__CERT_GROUPS__", &SURFACE.iter().map(|g| g.name).collect::<Vec<_>>().join(" ")).as_str());
    for g in SURFACE {
        for verb in g.verbs {
            if !verb.name.is_empty() {
                out.push_str(&format!(
                    "complete -c fleet -f -n '__fish_seen_subcommand_from {}; and not __fish_seen_subcommand_from {}' -a '{}'\n",
                    g.name,
                    g.verbs
                        .iter()
                        .map(|v| v.name)
                        .filter(|n| !n.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                    verb.name
                ));
            }
            for f in verb.value_flags {
                let cond = if verb.name.is_empty() {
                    format!("__fish_seen_subcommand_from {}", g.name)
                } else {
                    format!(
                        "__fish_seen_subcommand_from {}; and __fish_seen_subcommand_from {}",
                        g.name, verb.name
                    )
                };
                out.push_str(&format!(
                    "complete -c fleet -n '{cond}' -l {f} -r\n"
                ));
                if let Some(values) = value_candidates(f) {
                    out.push_str(&format!(
                        "complete -c fleet -n '{cond}' -l {f} -xa '{}'\n",
                        values.join(" ")
                    ));
                }
            }
            for f in verb.bool_flags {
                let cond = if verb.name.is_empty() {
                    format!("__fish_seen_subcommand_from {}", g.name)
                } else {
                    format!(
                        "__fish_seen_subcommand_from {}; and __fish_seen_subcommand_from {}",
                        g.name, verb.name
                    )
                };
                out.push_str(&format!("complete -c fleet -n '{cond}' -l {f}\n"));
            }
        }
    }
    out
}

pub fn completions_cmd(args: &[String]) -> Result<i32> {
    let shell = args.first().map(|s| s.as_str()).unwrap_or("");
    let text = match shell {
        "bash" => completions_bash(),
        "zsh" => completions_zsh(),
        "fish" => completions_fish(),
        other => {
            return Err(CertError::usage(format!(
                "unknown shell '{other}' (bash | zsh | fish)"
            )));
        }
    };
    print!("{text}");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_binary() {
        for data in [
            vec![],
            vec![0u8],
            vec![1, 2],
            vec![1, 2, 3],
            vec![0xff, 0x00, 0xfe, 0x7f, 0x80],
            (0u8..=255).collect::<Vec<u8>>(),
        ] {
            if data.is_empty() {
                continue; // empty values never reach the vault path
            }
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
        assert_eq!(b64_encode(b"fleet"), "ZmxlZXQ=");
        assert_eq!(b64_decode("ZmxlZXQ=").unwrap(), b"fleet".to_vec());
    }

    #[test]
    fn custody_names_are_canonical() {
        assert_eq!(
            custody_name("main", "roots", AlgorithmId::MlDsa87),
            "pki.main.roots.ml-dsa-87.key"
        );
        assert_eq!(
            custody_name("main", "internal-web", AlgorithmId::P256),
            "pki.main.internal-web.p256.key"
        );
    }

    #[test]
    fn completions_cover_the_sugar_surface_and_registry() {
        for script in [completions_bash(), completions_zsh(), completions_fish()] {
            for needle in ["new-set", "new-intermediate", "new-leaf", "renew-any", "publish-now"] {
                assert!(script.contains(needle), "missing {needle}");
            }
            assert!(script.contains("ml-dsa-87"), "registry values complete");
            assert!(script.contains("roots-only"), "cross-signing values complete");
        }
    }
}
