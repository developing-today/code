//! Bundle/SSH sugar (2027-01-02, Drew): one-command purpose bundles.
//!
//! - `new-root-bundle` — alias of `new-set` (full root bundle:
//!   Ed25519 + P-256 + RSA-4096 + ML-DSA-44 quantum root, cross
//!   graph, Base + Internal Web intermediates).
//! - `cycle-intermediate --set <set> [--name Base] [--rotate]` —
//!   renew (or rotate) an intermediate resolved by name.
//! - `revoke-any --bundle <dir> [--reason <r>]` — revoke whatever
//!   kind of bundle the directory holds.
//! - `intermediate-for --set <set> --algorithm <crypto>
//!   [--name Base] [--fetch <dir>]` — canonical secrets-store name
//!   for an intermediate key; `--fetch` materializes it owner-only.
//! - `ssh new [--name id] [--out <dir>]
//!   [--install user|machine|dir:<path>|none]` — Ed25519 SSH keypair
//!   in OpenSSH format, installed at the chosen scope.
//! - `make-bundle --kind ssh|http|signing|client --issuer <set>
//!   --name <leaf> [--dns <name>]... [--out <dir>] [--install …]` —
//!   purpose leaf + folder AND zip with every format/chain and
//!   setup scripts for common locations/apps. `--renew <leaf-dir>`
//!   renews first, then packages.
//! - `package-leaf --bundle <leaf-dir> [--kind …] [--out <dir>]` —
//!   folder+zip packaging for an existing leaf.
//!
//! No new URLs: AIA/CRL/OCSP ride the existing pki.developing.today
//! and pki.developing-today.com hosts recorded in the bundles.

use crate::algorithm::AlgorithmId;
use crate::bundle::{pem_decode_all, pem_encode};
use crate::cli::{emit, parse_args};
use crate::error::{CertError, Result};
use crate::model::{BundleManifest, BundleType};
use crate::naming::slugify;
use serde_json::json;
use std::path::{Path, PathBuf};

fn read_manifest(dir: &Path) -> Result<BundleManifest> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).map_err(|e| {
        CertError::manifest(format!(
            "no readable manifest.json in {}: {e}",
            dir.display()
        ))
    })?;
    Ok(serde_json::from_str(&text)?)
}

fn scan(base: &Path) -> Vec<(PathBuf, BundleManifest)> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, BundleManifest)>) {
        if depth > 5 {
            return;
        }
        if let Ok(m) = read_manifest(dir) {
            out.push((dir.to_path_buf(), m));
        }
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if p.is_dir() && name != "private" && !name.starts_with('.') {
                    walk(&p, depth + 1, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(base, 0, &mut out);
    out
}

/// Resolve an issuer set by `--set` (root set name/slug or dir) and
/// intermediate `--name` (default Base), or directly by dir/name.
fn resolve_issuer(base: &Path, set_ref: &str, name: &str) -> Result<(PathBuf, BundleManifest)> {
    let direct = PathBuf::from(set_ref);
    if direct.join("manifest.json").exists() {
        let m = read_manifest(&direct)?;
        if m.bundle_type == BundleType::IssuerSet {
            return Ok((direct, m));
        }
    }
    let want_set = slugify(set_ref).unwrap_or_else(|_| set_ref.to_ascii_lowercase());
    let want_name = slugify(name).unwrap_or_else(|_| name.to_ascii_lowercase());
    let mut hits: Vec<(PathBuf, BundleManifest)> = scan(base)
        .into_iter()
        .filter(|(_, m)| m.bundle_type == BundleType::IssuerSet)
        .filter(|(_, m)| {
            let parent_slug = m
                .parent
                .as_ref()
                .map(|p| slugify(&p.name).unwrap_or_default())
                .unwrap_or_default();
            (parent_slug == want_set || m.slug == want_set) && m.slug == want_name
        })
        .collect();
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err(CertError::usage(format!(
            "no intermediate '{name}' under set '{set_ref}' under {} — run new-intermediate first",
            base.display()
        ))),
        n => Err(CertError::usage(format!(
            "{n} intermediates named '{name}' under '{set_ref}'; pass the bundle directory"
        ))),
    }
}

fn write_owner_only(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

// ------------------------------------------------------------ cycle / revoke

pub fn cycle_intermediate_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(
        args,
        &[
            "set",
            "name",
            "base",
            "out",
            "root",
            "root-key-dir",
            "valid-for",
            "not-before",
            "not-after",
        ],
        &["rotate", "json"],
    )?;
    let set_ref = p.require("set", "cycle-intermediate")?;
    let base = PathBuf::from(p.get("base").unwrap_or("."));
    let (dir, _m) = resolve_issuer(&base, &set_ref, p.get("name").unwrap_or("Base"))?;
    let mut fwd: Vec<String> = vec!["--bundle".into(), dir.display().to_string()];
    // renew-any resolves the parent root set under "."; name it
    // explicitly from the standard layout issuers/<slug>/<gp> ->
    // roots/<gp> so cycle works from any cwd.
    if p.get("root").is_none() {
        if let Some(set_dir) = dir.ancestors().nth(3) {
            if let Some(gp) = dir.file_name() {
                let roots = set_dir.join("roots").join(gp);
                if roots.join("manifest.json").exists() {
                    fwd.push("--root".into());
                    fwd.push(roots.display().to_string());
                }
            }
        }
    }
    for flag in [
        "out",
        "root",
        "root-key-dir",
        "valid-for",
        "not-before",
        "not-after",
    ] {
        if let Some(v) = p.get(flag) {
            fwd.push(format!("--{flag}"));
            fwd.push(v.to_string());
        }
    }
    if p.has("rotate") {
        fwd.push("--rotate".into());
    }
    crate::cli_sugar::renew_any_cmd(&fwd, json_out)
}

pub fn revoke_any_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(args, &["bundle", "reason", "at"], &["json"])?;
    let dir = p
        .get("bundle")
        .map(|s| s.to_string())
        .or_else(|| p.positional(0).map(|s| s.to_string()))
        .ok_or_else(|| CertError::usage("revoke-any needs --bundle <dir>"))?;
    let m = read_manifest(Path::new(&dir))?;
    let target = match m.bundle_type {
        BundleType::Leaf => "leaf",
        BundleType::IssuerSet => "issuer",
        BundleType::RootSet => "root",
        BundleType::Trust => {
            return Err(CertError::usage("revoke-any refuses trust bundles"));
        }
    };
    let mut fwd: Vec<String> = vec![target.into(), "--bundle".into(), dir];
    for flag in ["reason", "at"] {
        if let Some(v) = p.get(flag) {
            fwd.push(format!("--{flag}"));
            fwd.push(v.to_string());
        }
    }
    crate::cli::revoke_cmd_pub(&fwd, json_out)
}

// ------------------------------------------------------------ intermediate-for

pub fn intermediate_for_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(
        args,
        &["set", "name", "base", "algorithm", "fetch"],
        &["json"],
    )?;
    let set_ref = p.require("set", "intermediate-for")?;
    let algo_raw = p.require("algorithm", "intermediate-for")?;
    let (algo, warning) = AlgorithmId::parse(&algo_raw)?;
    if let Some(w) = warning {
        eprintln!("warning: {w}");
    }
    let base = PathBuf::from(p.get("base").unwrap_or("."));
    let (_dir, m) = resolve_issuer(&base, &set_ref, p.get("name").unwrap_or("Base"))?;
    let set_slug = m
        .parent
        .as_ref()
        .map(|par| slugify(&par.name).unwrap_or_else(|_| m.slug.clone()))
        .unwrap_or_else(|| m.slug.clone());
    let secret = format!("pki.{set_slug}.{}.{}.key", m.slug, algo.name());
    let mut fetched: Option<String> = None;
    if let Some(dest) = p.get("fetch") {
        let out = std::process::Command::new("fleet")
            .args(["secrets", "get", &secret])
            .output()
            .map_err(|e| CertError::policy(format!("cannot run `fleet secrets get` ({e})")))?;
        if !out.status.success() {
            return Err(CertError::policy(format!(
                "`fleet secrets get {secret}` failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        let der = b64_decode(String::from_utf8_lossy(&out.stdout).trim())?;
        let path = PathBuf::from(dest).join(format!("{}-{}.pk8", m.slug, algo.name()));
        write_owner_only(&path, &der)?;
        fetched = Some(path.display().to_string());
    }
    let text = format!(
        "intermediate '{}' ({}) secret: {secret}{}\n",
        m.name,
        algo.name(),
        fetched
            .as_ref()
            .map(|f| format!("\n  fetched: {f}"))
            .unwrap_or_default()
    );
    Ok(emit(
        json_out,
        text,
        json!({"set": set_slug, "intermediate": m.slug, "algorithm": algo.name(),
               "secret": secret, "fetched": fetched}),
    ))
}

fn b64_decode(s: &str) -> Result<Vec<u8>> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut vals = Vec::new();
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = T
            .iter()
            .position(|&t| t == c)
            .ok_or_else(|| CertError::policy("vault value is not base64"))?;
        vals.push(v as u32);
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        let mut acc = 0u32;
        for (i, v) in chunk.iter().enumerate() {
            acc |= v << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    Ok(out)
}

fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let mut acc = 0u32;
        for (i, b) in chunk.iter().enumerate() {
            acc |= (*b as u32) << (16 - 8 * i);
        }
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((acc >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ------------------------------------------------------------ ssh

fn ssh_string(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

/// OpenSSH unencrypted private key (openssh-key-v1) for Ed25519.
fn openssh_private(seed: &[u8], public: &[u8], comment: &str) -> String {
    let mut pub_blob = Vec::new();
    ssh_string(&mut pub_blob, b"ssh-ed25519");
    ssh_string(&mut pub_blob, public);
    let mut priv_section = Vec::new();
    let check = 0x464c_4545u32; // "FLEE"
    priv_section.extend_from_slice(&check.to_be_bytes());
    priv_section.extend_from_slice(&check.to_be_bytes());
    ssh_string(&mut priv_section, b"ssh-ed25519");
    ssh_string(&mut priv_section, public);
    let mut keypair = seed.to_vec();
    keypair.extend_from_slice(public);
    ssh_string(&mut priv_section, &keypair);
    ssh_string(&mut priv_section, comment.as_bytes());
    let mut pad = 1u8;
    while priv_section.len() % 8 != 0 {
        priv_section.push(pad);
        pad += 1;
    }
    let mut blob = Vec::new();
    blob.extend_from_slice(b"openssh-key-v1\0");
    ssh_string(&mut blob, b"none");
    ssh_string(&mut blob, b"none");
    ssh_string(&mut blob, b"");
    blob.extend_from_slice(&1u32.to_be_bytes());
    ssh_string(&mut blob, &pub_blob);
    ssh_string(&mut blob, &priv_section);
    let b64 = b64_encode(&blob);
    let mut out = String::from("-----BEGIN OPENSSH PRIVATE KEY-----\n");
    for chunk in b64.as_bytes().chunks(70) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str("-----END OPENSSH PRIVATE KEY-----\n");
    out
}

fn openssh_public(public: &[u8], comment: &str) -> String {
    let mut blob = Vec::new();
    ssh_string(&mut blob, b"ssh-ed25519");
    ssh_string(&mut blob, public);
    format!("ssh-ed25519 {} {comment}\n", b64_encode(&blob))
}

/// Generate an Ed25519 SSH keypair; returns (private openssh, public line).
pub fn ssh_keypair(comment: &str) -> Result<(String, String)> {
    let key = crate::engine::generate_key(AlgorithmId::Ed25519)?;
    let pkcs8 = key.serialize_der();
    // PKCS#8 Ed25519: SEQ { version, algId, OCTET STRING {
    // OCTET STRING seed }, [1] public }. Walk the DER to the seed;
    // the trailing bytes are the public key, not the seed.
    fn read_tlv<'a>(buf: &'a [u8]) -> Result<(u8, &'a [u8], &'a [u8])> {
        if buf.len() < 2 {
            return Err(CertError::policy("truncated PKCS#8"));
        }
        let (tag, mut len, mut hdr) = (buf[0], buf[1] as usize, 2usize);
        if len & 0x80 != 0 {
            let n = len & 0x7f;
            if buf.len() < 2 + n {
                return Err(CertError::policy("truncated PKCS#8 length"));
            }
            len = 0;
            for i in 0..n {
                len = (len << 8) | buf[2 + i] as usize;
            }
            hdr = 2 + n;
        }
        if buf.len() < hdr + len {
            return Err(CertError::policy("truncated PKCS#8 value"));
        }
        Ok((tag, &buf[hdr..hdr + len], &buf[hdr + len..]))
    }
    let (_, body, _) = read_tlv(&pkcs8)?;
    let (_, _, rest) = read_tlv(body)?; // version
    let (_, _, rest) = read_tlv(rest)?; // algorithm
    let (_, inner, _) = read_tlv(rest)?; // privateKey octet string
    let (_, seed, _) = read_tlv(inner)?; // CurvePrivateKey
    if seed.len() != 32 {
        return Err(CertError::policy("unexpected Ed25519 seed length"));
    }
    let public = crate::engine::inspect_key(AlgorithmId::Ed25519, &pkcs8)?;
    Ok((
        openssh_private(seed, &public, comment),
        openssh_public(&public, comment),
    ))
}

fn install_ssh(name: &str, private: &str, public: &str, scope: &str) -> Result<Vec<String>> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let (dir, authorized): (PathBuf, Option<PathBuf>) = if scope == "user" || scope == "this-user" {
        (PathBuf::from(&home).join(".ssh"), None)
    } else if scope == "machine" {
        (
            PathBuf::from("/etc/ssh"),
            Some(PathBuf::from("/etc/ssh/authorized_keys")),
        )
    } else if let Some(p) = scope.strip_prefix("dir:") {
        (PathBuf::from(p), None)
    } else if scope == "this-dir" || scope == "dir" {
        (PathBuf::from("."), None)
    } else if scope == "none" {
        return Ok(Vec::new());
    } else {
        return Err(CertError::usage(format!(
            "bad --install '{scope}' (user|machine|dir:<path>|this-dir|none)"
        )));
    };
    let priv_path = dir.join(name);
    let pub_path = dir.join(format!("{name}.pub"));
    if priv_path.exists() {
        return Err(CertError::usage(format!(
            "{} already exists; refusing to overwrite",
            priv_path.display()
        )));
    }
    write_owner_only(&priv_path, private.as_bytes())?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&pub_path, public)?;
    let mut done = vec![
        priv_path.display().to_string(),
        pub_path.display().to_string(),
    ];
    if let Some(ak) = authorized {
        let mut existing = std::fs::read_to_string(&ak).unwrap_or_default();
        if !existing.contains(public.trim()) {
            existing.push_str(public);
            std::fs::write(&ak, existing)?;
        }
        done.push(ak.display().to_string());
    }
    Ok(done)
}

pub fn ssh_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let verb = args.first().map(|s| s.as_str()).unwrap_or("");
    if verb != "new" {
        return Err(CertError::usage("ssh needs a verb: new"));
    }
    let p = parse_args(
        &args[1..],
        &["name", "out", "install", "comment"],
        &["json"],
    )?;
    let name = p.get("name").unwrap_or("id_ed25519").to_string();
    let comment = p
        .get("comment")
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}@fleet", name));
    let (private, public) = ssh_keypair(&comment)?;
    let mut paths: Vec<String> = Vec::new();
    if let Some(out) = p.get("out") {
        let dir = PathBuf::from(out);
        write_owner_only(&dir.join(&name), private.as_bytes())?;
        std::fs::write(dir.join(format!("{name}.pub")), &public)?;
        paths.push(dir.join(&name).display().to_string());
    }
    let scope = p.get("install").unwrap_or(if p.get("out").is_some() {
        "none"
    } else {
        "user"
    });
    paths.extend(install_ssh(&name, &private, &public, scope)?);
    let text = format!(
        "SSH keypair '{name}' ({scope})\n{}\n  {}\n",
        public.trim(),
        paths.join("\n  ")
    );
    Ok(emit(
        json_out,
        text,
        json!({"name": name, "public": public.trim(),
        "install": scope, "paths": paths}),
    ))
}

// ------------------------------------------------------------ packaging

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Minimal stored (no compression) zip writer.
fn write_zip(path: &Path, files: &[(String, Vec<u8>, bool)]) -> Result<()> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data, owner_only) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let mode: u32 = if *owner_only { 0o100600 } else { 0o100644 };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0x21u16.to_le_bytes()); // date 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&0x0314u16.to_le_bytes()); // unix, v20
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x21u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&(mode << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    write_owner_only(path, &out)
}

fn install_scripts(kind: &str, name: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    match kind {
        "http" => {
            v.push(("install/nginx.conf".into(), format!(
                "# {name}\nssl_certificate     /etc/ssl/{name}/fullchain.pem;\nssl_certificate_key /etc/ssl/{name}/key.pem;\n")));
            v.push((
                "install/caddy.txt".into(),
                format!(
                    "{name} {{\n    tls /etc/ssl/{name}/fullchain.pem /etc/ssl/{name}/key.pem\n}}\n"
                ),
            ));
            v.push(("install/apache.conf".into(), format!(
                "SSLEngine on\nSSLCertificateFile /etc/ssl/{name}/cert.pem\nSSLCertificateKeyFile /etc/ssl/{name}/key.pem\nSSLCertificateChainFile /etc/ssl/{name}/chain.pem\n")));
            v.push(("install/install.sh".into(), format!(
                "#!/bin/sh\nset -eu\ninstall -d -m 755 /etc/ssl/{name}\ninstall -m 644 cert.pem chain.pem fullchain.pem /etc/ssl/{name}/\ninstall -m 600 key.pem /etc/ssl/{name}/\necho installed to /etc/ssl/{name}\n")));
        }
        "ssh" => {
            v.push(("install/install.sh".into(),
                "#!/bin/sh\nset -eu\n# scope: user (default) | machine | dir:<path>\nscope=\"${1:-user}\"\ncase \"$scope\" in\n  user) d=\"$HOME/.ssh\" ;;\n  machine) d=/etc/ssh ;;\n  dir:*) d=\"${scope#dir:}\" ;;\n  *) echo \"bad scope $scope\" >&2; exit 2 ;;\nesac\nmkdir -p \"$d\"\ninstall -m 600 id_ed25519 \"$d/\"\ninstall -m 644 id_ed25519.pub \"$d/\"\necho \"installed in $d; add the .pub line to authorized_keys on servers\"\n".into()));
            v.push((
                "install/ssh-config.txt".into(),
                format!(
                    "Host {name}\n    IdentityFile ~/.ssh/id_ed25519\n    IdentitiesOnly yes\n"
                ),
            ));
        }
        "signing" => {
            v.push(("install/git-signing.sh".into(), format!(
                "#!/bin/sh\nset -eu\n# X.509 signing identity for {name}\ngit config --global user.signingkey \"$(pwd)/cert.pem\"\necho 'use gpgsm/smimesign with cert.pem + key.pem; chain in chain.pem'\n")));
            v.push(("install/install.sh".into(), format!(
                "#!/bin/sh\nset -eu\ninstall -d -m 755 \"$HOME/.config/fleet-signing/{name}\"\ninstall -m 644 cert.pem chain.pem \"$HOME/.config/fleet-signing/{name}/\"\ninstall -m 600 key.pem \"$HOME/.config/fleet-signing/{name}/\"\n")));
        }
        _ => {
            v.push(("install/install.sh".into(), format!(
                "#!/bin/sh\nset -eu\ninstall -d -m 755 \"$HOME/.config/fleet-client/{name}\"\ninstall -m 644 cert.pem chain.pem fullchain.pem \"$HOME/.config/fleet-client/{name}/\"\ninstall -m 600 key.pem \"$HOME/.config/fleet-client/{name}/\"\necho 'mTLS client identity in ~/.config/fleet-client/{name}'\n")));
            v.push((
                "install/curl.txt".into(),
                format!("curl --cert cert.pem --key key.pem --cacert chain.pem https://{name}/\n"),
            ));
        }
    }
    v
}

/// Package a leaf bundle directory into `<out>/<slug>-<kind>/` + zip.
pub fn package_leaf(leaf_dir: &Path, kind: &str, out_base: &Path) -> Result<(PathBuf, PathBuf)> {
    let m = read_manifest(leaf_dir)?;
    let record = m
        .certificates
        .iter()
        .find(|r| r.role == "leaf")
        .ok_or_else(|| CertError::manifest("leaf bundle has no leaf certificate record"))?;
    let cert_pem = std::fs::read_to_string(leaf_dir.join(&record.cert_path))?;
    let cert_der = pem_decode_all(&cert_pem)?
        .into_iter()
        .next()
        .map(|(_, d)| d)
        .ok_or_else(|| CertError::manifest("leaf cert PEM did not decode"))?;
    let chain_pem =
        std::fs::read_to_string(leaf_dir.join("chain.pem")).unwrap_or_else(|_| cert_pem.clone());
    // chain.pem is leaf+issuer; ca.pem is everything after the leaf.
    let ca_pem = chain_pem
        .splitn(2, "-----END CERTIFICATE-----")
        .nth(1)
        .map(|rest| rest.trim_start_matches(['\r', '\n']).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    let mut files: Vec<(String, Vec<u8>, bool)> = vec![
        ("cert.pem".into(), cert_pem.clone().into_bytes(), false),
        ("cert.der".into(), cert_der, false),
        ("chain.pem".into(), chain_pem.clone().into_bytes(), false),
        ("fullchain.pem".into(), chain_pem.into_bytes(), false),
        ("ca.pem".into(), ca_pem.into_bytes(), false),
        (
            "manifest.json".into(),
            std::fs::read(leaf_dir.join("manifest.json")).unwrap_or_default(),
            false,
        ),
    ];
    if let Some(key_path) = &record.key_path {
        let pk8 = std::fs::read(leaf_dir.join(key_path))?;
        files.push(("key.pk8".into(), pk8.clone(), true));
        files.push((
            "key.pem".into(),
            pem_encode("PRIVATE KEY", &pk8).into_bytes(),
            true,
        ));
        if let Ok(public) = crate::engine::inspect_key(record.algorithm, &pk8) {
            files.push(("key.pub.der".into(), public.clone(), false));
            files.push((
                "key.pub.pem".into(),
                pem_encode("PUBLIC KEY", &public).into_bytes(),
                false,
            ));
        }
    }
    if kind == "ssh" {
        let (private, public) = ssh_keypair(&format!("{}@fleet", m.slug))?;
        files.push(("id_ed25519".into(), private.into_bytes(), true));
        files.push(("id_ed25519.pub".into(), public.into_bytes(), false));
    }
    let readme = format!(
        "# {name} ({kind} bundle)\n\nLeaf `{name}` from issuer `{issuer}`, algorithm {algo}, \
         valid {nb} .. {na}.\n\nFiles: cert.pem/cert.der, key.pem/key.pk8 (owner-only), \
         chain.pem/fullchain.pem (leaf+issuer), ca.pem (issuer), key.pub.*, \
         install/ setup scripts for common locations/apps{ssh}.\n\n\
         Renew: `fleet cert make-bundle --kind {kind} --renew <leaf-dir>`\n\
         Revoke: `fleet cert revoke-any --bundle <leaf-dir>`\n",
        name = m.name,
        issuer = m.parent.as_ref().map(|p| p.name.as_str()).unwrap_or("?"),
        algo = record.algorithm.name(),
        nb = record.not_before.to_string_canonical(),
        na = record.not_after.to_string_canonical(),
        ssh = if kind == "ssh" {
            ", id_ed25519(.pub)"
        } else {
            ""
        },
    );
    files.push(("README.md".into(), readme.into_bytes(), false));
    for (path, body) in install_scripts(kind, &m.slug) {
        files.push((path, body.into_bytes(), false));
    }
    let folder = out_base.join(format!("{}-{kind}", m.slug));
    if folder.exists() {
        return Err(CertError::usage(format!(
            "{} already exists",
            folder.display()
        )));
    }
    for (rel, data, owner_only) in &files {
        let path = folder.join(rel);
        if *owner_only {
            write_owner_only(&path, data)?;
        } else {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, data)?;
        }
    }
    let zip_path = out_base.join(format!("{}-{kind}.zip", m.slug));
    let zip_files: Vec<(String, Vec<u8>, bool)> = files
        .into_iter()
        .map(|(rel, data, oo)| (format!("{}-{kind}/{rel}", m.slug), data, oo))
        .collect();
    write_zip(&zip_path, &zip_files)?;
    Ok((folder, zip_path))
}

fn kind_profile(kind: &str) -> Result<&'static str> {
    match kind {
        "http" | "web" | "server" => Ok("server"),
        "client" => Ok("client"),
        "signing" => Ok("oidc-signing"),
        "ssh" => Ok("client"),
        other => Err(CertError::usage(format!(
            "bad --kind '{other}' (ssh|http|signing|client)"
        ))),
    }
}

pub fn make_bundle_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(
        args,
        &[
            "kind",
            "issuer",
            "name",
            "dns",
            "ip",
            "cn",
            "out",
            "base",
            "issuer-key-dir",
            "algorithm",
            "issuer-algorithm",
            "renew",
            "install",
            "key-usage",
            "extended-key-usage",
        ],
        &["json"],
    )?;
    let kind = p.get("kind").unwrap_or("http").to_string();
    let profile = kind_profile(&kind)?;
    let out_base = PathBuf::from(p.get("out").unwrap_or("."));
    let leaf_dir: PathBuf = if let Some(renew) = p.get("renew") {
        let fwd = vec!["--bundle".to_string(), renew.to_string()];
        let code = crate::cli_sugar::renew_any_cmd(&fwd, false)?;
        if code != 0 {
            return Ok(code);
        }
        PathBuf::from(renew)
    } else {
        let issuer = p.require("issuer", "make-bundle")?;
        let name = p.require("name", "make-bundle")?;
        let base = p.get("base").unwrap_or(".");
        let leaf_out = out_base.join(format!("{}-leaf", slugify(&name)?));
        let mut fwd: Vec<String> = vec![
            "--issuer".into(),
            issuer,
            "--name".into(),
            name,
            "--profile".into(),
            profile.into(),
            "--base".into(),
            base.into(),
            "--out".into(),
            leaf_out.display().to_string(),
        ];
        for flag in ["cn", "issuer-key-dir", "algorithm", "issuer-algorithm"] {
            if let Some(v) = p.get(flag) {
                fwd.push(format!("--{flag}"));
                fwd.push(v.to_string());
            }
        }
        for dns in p.all("dns") {
            fwd.push("--dns".into());
            fwd.push(dns);
        }
        for ku in p.all("key-usage") {
            fwd.push("--key-usage".into());
            fwd.push(ku);
        }
        for eku in p.all("extended-key-usage") {
            fwd.push("--extended-key-usage".into());
            fwd.push(eku);
        }
        for ip in p.all("ip") {
            fwd.push("--ip".into());
            fwd.push(ip);
        }
        let code = crate::cli_sugar::new_leaf_cmd(&fwd, false)?;
        if code != 0 {
            return Ok(code);
        }
        leaf_out
    };
    let (folder, zip) = package_leaf(&leaf_dir, &kind, &out_base)?;
    let mut installed: Vec<String> = Vec::new();
    if let Some(scope) = p.get("install") {
        if kind == "ssh" {
            let private = std::fs::read_to_string(folder.join("id_ed25519"))?;
            let public = std::fs::read_to_string(folder.join("id_ed25519.pub"))?;
            installed = install_ssh("id_ed25519", &private, &public, scope)?;
        } else {
            return Err(CertError::usage(
                "--install applies to --kind ssh; other kinds ship install/install.sh",
            ));
        }
    }
    let text = format!(
        "{kind} bundle ready\n  folder: {}\n  zip:    {}\n{}",
        folder.display(),
        zip.display(),
        if installed.is_empty() {
            String::new()
        } else {
            format!("  installed: {}\n", installed.join(", "))
        }
    );
    Ok(emit(
        json_out,
        text,
        json!({"kind": kind, "leaf": leaf_dir.display().to_string(),
        "folder": folder.display().to_string(), "zip": zip.display().to_string(),
        "installed": installed}),
    ))
}

pub fn package_leaf_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let p = parse_args(args, &["bundle", "kind", "out"], &["json"])?;
    let dir = p
        .get("bundle")
        .map(|s| s.to_string())
        .or_else(|| p.positional(0).map(|s| s.to_string()))
        .ok_or_else(|| CertError::usage("package-leaf needs --bundle <leaf-dir>"))?;
    let kind = p.get("kind").unwrap_or("http").to_string();
    kind_profile(&kind)?;
    let out_base = PathBuf::from(p.get("out").unwrap_or("."));
    let (folder, zip) = package_leaf(Path::new(&dir), &kind, &out_base)?;
    let text = format!("folder: {}\nzip:    {}\n", folder.display(), zip.display());
    Ok(emit(
        json_out,
        text,
        json!({"kind": kind,
        "folder": folder.display().to_string(), "zip": zip.display().to_string()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_keypair_shape() {
        let (private, public) = ssh_keypair("test@fleet").unwrap();
        assert!(private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(public.starts_with("ssh-ed25519 "));
        assert!(public.ends_with("test@fleet\n"));
    }

    #[test]
    fn zip_roundtrip_header() {
        let dir = std::env::temp_dir().join(format!("fleet-cert-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.zip");
        write_zip(&path, &[("a/b.txt".into(), b"hello".to_vec(), false)]).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], &0x0403_4b50u32.to_le_bytes());
        assert!(bytes.windows(5).any(|w| w == b"hello"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn b64_roundtrip() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"hello world"] {
            assert_eq!(b64_decode(&b64_encode(data)).unwrap(), data);
        }
    }
}
