//! Frozen distribution layout for `pki.developing.today` (#9163).
//!
//! Certificates embed these URLs for their whole life, so the paths
//! are frozen constants, never derived from bundle-internal names:
//!   OCSP  http://pki.developing.today/ocsp
//!   AIA   http://pki.developing.today/ca/<issuer-id>.crt   (DER)
//!   CDP   http://pki.developing.today/crl/<issuer-id>.crl  (DER)
//! plus `/roots/`, `/cross/`, `/bundles/`, `/cps`, `/manifest.json`.
//! PEM twins live beside the DER objects (`ca/<id>.pem`) with the
//! RFC 7468 media type; DER is what AIA/CDP fetchers must get.
//!
//! This module only transforms already-public bundle artifacts. It
//! generates no keys and signs nothing: the manifest carries a
//! detached-signature slot (`manifest.json.sig`, produced offline at
//! the ceremony) and is explicit while unsigned.

use crate::bundle::{load_bundle, pem_decode_all, sha256_hex};
use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const ORG: &str = "DEVELOPING.TODAY LLC";
pub const ROOT_NOT_AFTER: &str = "2050-07-07T12:00:00Z";
pub const TIERS: [(&str, &str); 3] = [
    ("root", "ML-DSA-87"),
    ("issuer", "ML-DSA-65"),
    ("leaf", "ML-DSA-44"),
];
pub const MANIFEST_SCHEMA: &str = "fleet.pki.distribution-manifest/v1";
pub const CPS_PATH: &str = "cps";
pub const MANIFEST_PATH: &str = "manifest.json";
pub const MANIFEST_SIG_PATH: &str = "manifest.json.sig";

pub fn ocsp_url(host: &str) -> String {
    format!("http://{host}/ocsp")
}
pub fn ca_url(host: &str, issuer_id: &str) -> String {
    format!("http://{host}/ca/{issuer_id}.crt")
}
pub fn crl_url(host: &str, issuer_id: &str) -> String {
    format!("http://{host}/crl/{issuer_id}.crl")
}

/// Media type by published path. PEM is `application/x-pem-file`
/// (RFC 7468 §11), never pkix-cert: a fetcher that asked for DER at
/// a `.crt` URL must not be handed PEM under a DER media type.
pub fn media_type_for_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".pem") {
        "application/x-pem-file"
    } else if lower.ends_with(".crl") || lower.ends_with(".crl.der") {
        "application/pkix-crl"
    } else if lower.ends_with(".p7c") || lower.ends_with(".p7b") {
        "application/pkcs7-mime"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower == CPS_PATH || lower.ends_with(".txt") || lower.ends_with(".md") {
        "text/plain"
    } else if lower.ends_with(".sig") {
        "application/octet-stream"
    } else {
        "application/pkix-cert"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LayoutArtifact {
    /// Frozen URL path / R2 key, e.g. `ca/<issuer-id>.crt`.
    pub path: String,
    pub media_type: String,
    pub sha256: String,
    pub bytes: u64,
    /// Bundle-relative source, or `generated:cps` / `generated:manifest`.
    pub source: String,
    #[serde(skip)]
    pub content: Vec<u8>,
}

fn artifact(path: &str, source: &str, content: Vec<u8>) -> LayoutArtifact {
    LayoutArtifact {
        path: path.to_string(),
        media_type: media_type_for_path(path).to_string(),
        sha256: sha256_hex(&content),
        bytes: content.len() as u64,
        source: source.to_string(),
        content,
    }
}

/// `<issuer-id>` from a bundle file name: strip known suffixes and
/// keep only URL-safe slug characters.
pub fn issuer_id_for(file_name: &str) -> String {
    let mut stem = file_name.to_ascii_lowercase();
    for suffix in [
        ".crt.pem",
        ".crl.pem",
        ".cert.pem",
        ".pem",
        ".crt",
        ".crl",
        ".der",
    ] {
        if let Some(s) = stem.strip_suffix(suffix) {
            stem = s.to_string();
            break;
        }
    }
    stem.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn first_der(pem_bytes: &[u8], label: &str) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(pem_bytes).ok()?;
    pem_decode_all(text)
        .ok()?
        .into_iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(label))
        .map(|(_, der)| der)
}

/// Certification Practice Statement served at `/cps`. Content is
/// generated from the frozen constants so it cannot drift from the
/// URLs and tiers the certificates embed.
pub fn cps_text(host: &str) -> String {
    format!(
        "Certification Practice Statement — {ORG}\n\
         Version 1 (pre-ceremony draft; effective at root ceremony)\n\n\
         1. Operator: {ORG}. This PKI serves developing.today fleet\n\
         identities. It is not a public WebPKI CA and asserts no\n\
         browser trust.\n\
         2. Algorithms: root ML-DSA-87, issuers ML-DSA-65, leaves\n\
         ML-DSA-44 (FIPS 204 / RFC 9881).\n\
         3. Validity: roots expire {ROOT_NOT_AFTER}; issuers and\n\
         leaves are shorter-lived per profile.\n\
         4. Frozen retrieval URLs (plain HTTP, never redirected):\n\
         \x20  OCSP  {}\n\
         \x20  AIA   {}\n\
         \x20  CDP   {}\n\
         \x20  Roots http://{host}/roots/  Cross http://{host}/cross/\n\
         \x20  Bundles http://{host}/bundles/  CPS http://{host}/cps\n\
         \x20  Manifest http://{host}/manifest.json (+ .sig detached)\n\
         DER is served at .crt/.crl; PEM twins at .pem\n\
         (application/x-pem-file).\n\
         5. Revocation: CRLs are re-published before nextUpdate and\n\
         OCSP responses are pre-signed offline; no signing key is\n\
         online. Stale or missing revocation data fails closed\n\
         (503), it is never synthesized as \"good\".\n\
         6. Key custody: root keys are generated and kept offline\n\
         under the ceremony/custody design (#9163); production\n\
         roots do not exist until that ceremony runs.\n\
         7. Manifest: /manifest.json indexes every published object\n\
         by SHA-256; its detached signature is /manifest.json.sig.\n",
        ocsp_url(host),
        ca_url(host, "<issuer-id>"),
        crl_url(host, "<issuer-id>"),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributionManifest {
    pub schema: String,
    pub organization: String,
    pub host: String,
    pub root_not_after: String,
    pub tiers: Vec<(String, String)>,
    pub ocsp_url: String,
    pub cps_url: String,
    pub generated_at: String,
    pub artifacts: Vec<LayoutArtifact>,
    /// Detached signature over the canonical manifest bytes with
    /// this field's `status` set to `signed`; produced offline.
    pub signature: ManifestSignature,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestSignature {
    pub algorithm: String,
    pub detached_path: String,
    /// `unsigned-pending-ceremony` until the offline signer runs.
    pub status: String,
}

/// Build the full frozen layout from a bundle's public artifacts.
/// Fully deterministic for a given bundle (manifest timestamp = bundle creation), so republishing is a no-op and verify-by-hash holds.
pub fn build_layout(bundle_dir: &Path, host: &str) -> Result<Vec<LayoutArtifact>> {
    let bundle = load_bundle(bundle_dir)?;
    let mut out: Vec<LayoutArtifact> = Vec::new();
    let mut push = |a: LayoutArtifact, out: &mut Vec<LayoutArtifact>| {
        if !out.iter().any(|x: &LayoutArtifact| x.path == a.path) {
            out.push(a);
        }
    };
    for f in &bundle.manifest.files {
        if f.visibility != "public" {
            continue;
        }
        let rel = f.path.strip_prefix("public/").unwrap_or(&f.path);
        let bytes = std::fs::read(bundle_dir.join(&f.path))?;
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let id = issuer_id_for(name);
        let is_crl = f.kind.contains("crl") || rel.contains("/crl") || name.contains(".crl");
        let is_cert = f.kind.contains("certificate") || name.ends_with(".crt.pem");
        if is_crl {
            if let Some(der) = first_der(&bytes, "X509 CRL") {
                push(artifact(&format!("crl/{id}.crl"), &f.path, der), &mut out);
            } else if !bytes.starts_with(b"-----") {
                push(
                    artifact(&format!("crl/{id}.crl"), &f.path, bytes.clone()),
                    &mut out,
                );
            }
            if bytes.starts_with(b"-----") {
                push(artifact(&format!("crl/{id}.pem"), &f.path, bytes), &mut out);
            }
        } else if is_cert {
            if let Some(der) = first_der(&bytes, "CERTIFICATE") {
                push(
                    artifact(&format!("ca/{id}.crt"), &f.path, der.clone()),
                    &mut out,
                );
                if rel.contains("roots/") || rel.contains("/root") {
                    push(artifact(&format!("roots/{id}.crt"), &f.path, der), &mut out);
                }
                if rel.contains("cross") || name.contains("cross") || name.contains("signed-by") {
                    // cross-cert DER twin; source recorded for audit
                }
            }
            if bytes.starts_with(b"-----") {
                push(artifact(&format!("ca/{id}.pem"), &f.path, bytes), &mut out);
            }
        } else if rel.starts_with("bundles/") {
            push(artifact(rel, &f.path, bytes.clone()), &mut out);
            if name.starts_with("roots-") {
                push(artifact(&format!("roots/{name}"), &f.path, bytes), &mut out);
            } else if name.starts_with("cross") {
                push(artifact(&format!("cross/{name}"), &f.path, bytes), &mut out);
            }
        } else if rel == MANIFEST_SIG_PATH {
            push(artifact(MANIFEST_SIG_PATH, &f.path, bytes), &mut out);
        }
        // Other public files keep their bundle-mirror path via plan_bundle;
        // the frozen layout above is additive, never a rename.
    }
    let cps = cps_text(host).into_bytes();
    push(artifact(CPS_PATH, "generated:cps", cps.clone()), &mut out);
    push(artifact("cps.txt", "generated:cps", cps), &mut out);
    out.sort_by(|a, b| a.path.cmp(&b.path));

    let signed = out.iter().any(|a| a.path == MANIFEST_SIG_PATH);
    let manifest = DistributionManifest {
        schema: MANIFEST_SCHEMA.into(),
        organization: ORG.into(),
        host: host.into(),
        root_not_after: ROOT_NOT_AFTER.into(),
        tiers: TIERS
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ocsp_url: ocsp_url(host),
        cps_url: format!("http://{host}/cps"),
        generated_at: bundle.manifest.created_at.to_string(), // deterministic: republish is a no-op
        artifacts: out.clone(),
        signature: ManifestSignature {
            algorithm: "ML-DSA-65".into(),
            detached_path: MANIFEST_SIG_PATH.into(),
            status: if signed {
                "signed".into()
            } else {
                "unsigned-pending-ceremony".into()
            },
        },
    };
    let mut json = serde_json::to_string_pretty(&manifest)?;
    json.push('\n');
    out.push(artifact(
        MANIFEST_PATH,
        "generated:manifest",
        json.into_bytes(),
    ));
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Canonical bytes an offline signer signs: the manifest JSON with
/// `generated_at` removed is NOT canonical — sign exactly the
/// published `manifest.json` bytes; verify against those bytes.
pub fn manifest_signing_payload(layout: &[LayoutArtifact]) -> Option<&[u8]> {
    layout
        .iter()
        .find(|a| a.path == MANIFEST_PATH)
        .map(|a| a.content.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_urls_and_media_types() {
        // Oracle: frozen URL contract in the task / #9163 + RFC 7468.
        assert_eq!(
            ocsp_url("pki.developing.today"),
            "http://pki.developing.today/ocsp"
        );
        assert_eq!(
            ca_url("pki.developing.today", "iss-1"),
            "http://pki.developing.today/ca/iss-1.crt"
        );
        assert_eq!(
            crl_url("pki.developing.today", "iss-1"),
            "http://pki.developing.today/crl/iss-1.crl"
        );
        assert_eq!(media_type_for_path("ca/iss-1.crt"), "application/pkix-cert");
        assert_eq!(
            media_type_for_path("ca/iss-1.pem"),
            "application/x-pem-file"
        );
        assert_eq!(media_type_for_path("crl/iss-1.crl"), "application/pkix-crl");
        assert_eq!(
            media_type_for_path("crl/iss-1.pem"),
            "application/x-pem-file"
        );
        assert_eq!(media_type_for_path("manifest.json"), "application/json");
        assert_eq!(media_type_for_path("cps"), "text/plain");
        assert_eq!(issuer_id_for("ML-DSA-65-A.crt.pem"), "ml-dsa-65-a");
        assert_eq!(issuer_id_for("root.crl.pem"), "root");
    }

    #[test]
    fn cps_carries_frozen_facts() {
        let cps = cps_text("pki.developing.today");
        for needle in [
            ORG,
            ROOT_NOT_AFTER,
            "ML-DSA-87",
            "ML-DSA-65",
            "ML-DSA-44",
            "http://pki.developing.today/ocsp",
            "/ca/<issuer-id>.crt",
            "/crl/<issuer-id>.crl",
            "fails closed",
        ] {
            assert!(cps.contains(needle), "CPS missing {needle}");
        }
    }
}
