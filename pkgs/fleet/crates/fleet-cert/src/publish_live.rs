//! Live publication backends for `cert publish` (decision record
//! 2026-12-14, §§4–5; issue #9164).
//!
//! `publish.rs` stays the read-only/local half: plan rendering, local
//! staging apply, local mirror verify. This module is the live half:
//!
//! - `publish_r2` — PUT every public bundle artifact into the R2
//!   bucket that backs `pki.developing.today`, keyed by its URL path,
//!   with the §24.7 media type as the object content type. Objects
//!   whose current bytes already match the bundle manifest are left
//!   untouched (publication URLs are immutable; re-publishing the
//!   same bundle is a no-op).
//! - `publish_git` — stage the same tree into a fresh clone of the
//!   artifacts repo (`developing-today/pki`, the single publish
//!   source that GitHub Pages serves at `pki.developing-today.com`)
//!   and push one commit. No change → no commit.
//! - `verify_live` — GET every artifact from each live host and
//!   check, per artifact: HTTP 200 (a 3xx is a failure — retrieval
//!   paths must never redirect, §5), the §24.7 content type, and a
//!   byte-exact SHA-256 match against the bundle manifest (the
//!   manifest is the oracle, §7.1).
//!
//! Credentials come from the environment only, by variable name:
//! `FLEET_PKI_R2_ENDPOINT`, `FLEET_PKI_R2_ACCESS_KEY_ID`,
//! `FLEET_PKI_R2_SECRET_ACCESS_KEY`, optional `FLEET_PKI_R2_BUCKET`
//! (default `pki-artifacts`), `FLEET_PKI_REPO_URL` (default the
//! artifacts repo), `FLEET_PKI_REPO_BRANCH` (default `main`). Git
//! authentication is the ambient git credential setup's business,
//! exactly as for any other fleet git operation.

use crate::bundle::load_bundle;
use crate::chain::Check;
use crate::error::{CertError, Result};
use crate::model::PublishPlanRequest;
use crate::publish::{plan_bundle, url_path_for};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub const DEFAULT_R2_BUCKET: &str = "pki-artifacts";
pub const DEFAULT_REPO_URL: &str = "https://github.com/developing-today/pki.git";
pub const DEFAULT_LIVE_HOSTS: [&str; 2] = ["pki.developing.today", "pki.developing-today.com"];

/// Live-backend configuration, resolved from the environment.
#[derive(Debug, Clone)]
pub struct LiveConfig {
    pub r2_endpoint: Option<String>,
    pub r2_access_key_id: Option<String>,
    pub r2_secret_access_key: Option<String>,
    pub r2_bucket: String,
    pub repo_url: String,
    pub repo_branch: String,
}

impl LiveConfig {
    pub fn from_env() -> Self {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        LiveConfig {
            r2_endpoint: get("FLEET_PKI_R2_ENDPOINT"),
            r2_access_key_id: get("FLEET_PKI_R2_ACCESS_KEY_ID"),
            r2_secret_access_key: get("FLEET_PKI_R2_SECRET_ACCESS_KEY"),
            r2_bucket: get("FLEET_PKI_R2_BUCKET").unwrap_or_else(|| DEFAULT_R2_BUCKET.to_string()),
            repo_url: get("FLEET_PKI_REPO_URL").unwrap_or_else(|| DEFAULT_REPO_URL.to_string()),
            repo_branch: get("FLEET_PKI_REPO_BRANCH").unwrap_or_else(|| "main".to_string()),
        }
    }

    fn require_r2(&self) -> Result<(&str, &str, &str)> {
        match (
            self.r2_endpoint.as_deref(),
            self.r2_access_key_id.as_deref(),
            self.r2_secret_access_key.as_deref(),
        ) {
            (Some(e), Some(k), Some(s)) => Ok((e, k, s)),
            _ => Err(CertError::usage(
                "R2 publish needs FLEET_PKI_R2_ENDPOINT, FLEET_PKI_R2_ACCESS_KEY_ID and \
                 FLEET_PKI_R2_SECRET_ACCESS_KEY in the environment (values by name only; \
                 see the fleet secrets broker)",
            )),
        }
    }
}

/// Outcome of one live publish target.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePublishReport {
    pub bundle: String,
    /// `r2` or `git`.
    pub target: String,
    /// URL paths written this run.
    pub uploaded: Vec<String>,
    /// URL paths already byte-identical at the target.
    pub unchanged: Vec<String>,
    pub detail: String,
}

/// Outcome of a live verify across one or more hosts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveVerifyReport {
    pub bundle: String,
    pub hosts: Vec<String>,
    pub valid: bool,
    pub checks: Vec<Check>,
}

// ------------------------------------------------------------------
// HMAC-SHA256 + AWS Signature Version 4 (R2 is S3-compatible).
// Implemented on the crate's existing sha2 dependency; the test
// oracles are RFC 4231 (HMAC) and AWS's published SigV4 example.

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        let hashed = Sha256::digest(key);
        block[..32].copy_from_slice(&hashed);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= block[i];
        opad[i] ^= block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Percent-encode one S3 key segment (unreserved bytes pass through).
fn encode_segment(seg: &str) -> String {
    let mut out = String::new();
    for b in seg.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn encode_key(key: &str) -> String {
    key.split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

struct SigV4<'a> {
    access_key: &'a str,
    secret_key: &'a str,
    region: &'a str,
    service: &'a str,
}

/// Sign one request; returns the headers to attach (Authorization,
/// x-amz-date, and x-amz-content-sha256 when `include_content_sha`).
/// `host` is the URL authority, `canonical_uri` the already-encoded
/// path, `canonical_query` the sorted query string ("" when none),
/// `amz_date` the `YYYYMMDDTHHMMSSZ` timestamp (a parameter so tests
/// can pin it).
#[allow(clippy::too_many_arguments)]
fn sigv4_headers(
    sig: &SigV4,
    method: &str,
    host: &str,
    canonical_uri: &str,
    canonical_query: &str,
    payload: &[u8],
    amz_date: &str,
    extra: &[(&str, String)],
    include_content_sha: bool,
) -> Vec<(String, String)> {
    let payload_hash = hex(&Sha256::digest(payload));
    let date_stamp = &amz_date[..8];
    let mut signed: Vec<(String, String)> = vec![
        ("host".into(), host.to_string()),
        ("x-amz-date".into(), amz_date.to_string()),
    ];
    if include_content_sha {
        signed.push(("x-amz-content-sha256".into(), payload_hash.clone()));
    }
    for (k, v) in extra {
        signed.push((k.to_ascii_lowercase(), v.trim().to_string()));
    }
    signed.sort();
    let canonical_headers = signed
        .iter()
        .map(|(k, v)| format!("{k}:{v}\n"))
        .collect::<String>();
    let signed_headers = signed
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let scope = format!("{date_stamp}/{}/{}/aws4_request", sig.region, sig.service);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex(&Sha256::digest(canonical_request.as_bytes()))
    );
    let k_date = hmac_sha256(
        format!("AWS4{}", sig.secret_key).as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, sig.region.as_bytes());
    let k_service = hmac_sha256(&k_region, sig.service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        sig.access_key
    );
    let mut out = vec![
        ("Authorization".to_string(), authorization),
        ("x-amz-date".to_string(), amz_date.to_string()),
    ];
    if include_content_sha {
        out.push(("x-amz-content-sha256".to_string(), payload_hash));
    }
    for (k, v) in extra {
        out.push((k.to_string(), v.clone()));
    }
    out
}

fn amz_date_now() -> String {
    let now = crate::timeparse::Rfc3339::now();
    // Rfc3339 renders e.g. 2026-12-14T04:30:00Z; SigV4 wants basic format.
    now.to_string()
        .trim_end_matches('Z')
        .replace(['-', ':'], "")
        + "Z"
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

/// Split an endpoint URL into (base-without-trailing-slash, host).
fn endpoint_parts(endpoint: &str) -> (String, String) {
    let base = endpoint.trim_end_matches('/').to_string();
    let host = base
        .split("://")
        .nth(1)
        .unwrap_or(&base)
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    (base, host)
}

fn r2_request(
    cfg: &LiveConfig,
    method: &str,
    key: &str,
    body: &[u8],
    content_type: Option<&str>,
) -> Result<(u16, Vec<u8>)> {
    let (endpoint, access_key, secret_key) = cfg.require_r2()?;
    let (base, host) = endpoint_parts(endpoint);
    let canonical_uri = format!("/{}/{}", encode_segment(&cfg.r2_bucket), encode_key(key));
    let url = format!("{base}{canonical_uri}");
    let sig = SigV4 {
        access_key,
        secret_key,
        region: "auto",
        service: "s3",
    };
    let extra: Vec<(&str, String)> = match content_type {
        Some(ct) => vec![("content-type", ct.to_string())],
        None => Vec::new(),
    };
    let headers = sigv4_headers(
        &sig,
        method,
        &host,
        &canonical_uri,
        "",
        body,
        &amz_date_now(),
        &extra,
        true,
    );
    let agent = agent();
    // ureq types its request builders by body state (WithBody for
    // PUT, WithoutBody for GET), so the two cannot share one `req`
    // binding; build and send inside each arm — `send` and `call`
    // return the same response type.
    let mut resp = match method {
        "PUT" => {
            let mut req = agent.put(&url);
            for (k, v) in &headers {
                req = req.header(k, v);
            }
            req.send(body)
        }
        _ => {
            let mut req = agent.get(&url);
            for (k, v) in &headers {
                req = req.header(k, v);
            }
            req.call()
        }
    }
    .map_err(|e| CertError::engine(format!("R2 {method} {key}: {e}")))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .body_mut()
        .read_to_vec()
        .map_err(|e| CertError::engine(format!("R2 {method} {key}: reading body: {e}")))?;
    Ok((status, bytes))
}

/// Publish every public artifact of `bundle_dir` to the R2 bucket.
pub fn publish_r2(bundle_dir: &Path, cfg: &LiveConfig) -> Result<LivePublishReport> {
    cfg.require_r2()?;
    let bundle = load_bundle(bundle_dir)?;
    let plan = plan_bundle(&PublishPlanRequest {
        bundle: bundle_dir.to_path_buf(),
        host: DEFAULT_LIVE_HOSTS[0].to_string(),
        dns_target: None,
    })?;
    let mut uploaded = Vec::new();
    let mut unchanged = Vec::new();
    for art in &plan.artifacts {
        let key = url_path_for(&art.source).to_string();
        let (status, current) = r2_request(cfg, "GET", &key, &[], None)?;
        if status == 200 && crate::bundle::sha256_hex(&current) == art.sha256 {
            unchanged.push(key);
            continue;
        }
        if status != 200 && status != 404 {
            return Err(CertError::engine(format!(
                "R2 GET {key}: unexpected status {status}"
            )));
        }
        let bytes = match art.source.strip_prefix("layout:") {
            Some(path) => crate::publish_layout::build_layout(bundle_dir, DEFAULT_LIVE_HOSTS[0])?
                .into_iter()
                .find(|la| la.path == path)
                .map(|la| la.content)
                .ok_or_else(|| CertError::engine(format!("layout artifact {path} vanished")))?,
            None => std::fs::read(bundle_dir.join(&art.source))?,
        };
        let (put_status, _) = r2_request(cfg, "PUT", &key, &bytes, Some(&art.media_type))?;
        if !(200..300).contains(&put_status) {
            return Err(CertError::engine(format!(
                "R2 PUT {key}: status {put_status}"
            )));
        }
        uploaded.push(key);
    }
    Ok(LivePublishReport {
        bundle: bundle.manifest.bundle_id.clone(),
        target: "r2".into(),
        uploaded,
        unchanged,
        detail: format!("bucket {}", cfg.r2_bucket),
    })
}

fn git(dir: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.arg("-C").arg(d);
    }
    let out = cmd
        .args(args)
        .output()
        .map_err(|e| CertError::engine(format!("running git {args:?}: {e}")))?;
    if !out.status.success() {
        return Err(CertError::engine(format!(
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Publish the bundle tree to the artifacts git repo (one commit,
/// pushed). The clone is a throwaway temp directory; the repo is
/// the single publish source for both live hosts.
pub fn publish_git(bundle_dir: &Path, cfg: &LiveConfig) -> Result<LivePublishReport> {
    let bundle = load_bundle(bundle_dir)?;
    let plan = plan_bundle(&PublishPlanRequest {
        bundle: bundle_dir.to_path_buf(),
        host: DEFAULT_LIVE_HOSTS[1].to_string(),
        dns_target: None,
    })?;
    let tmp = std::env::temp_dir().join(format!(
        "fleet-pki-publish-{}-{}",
        std::process::id(),
        crate::timeparse::Rfc3339::now()
            .to_string()
            .replace([':', '-'], "")
    ));
    let cleanup = |tmp: &Path| {
        let _ = std::fs::remove_dir_all(tmp);
    };
    let result = (|| -> Result<LivePublishReport> {
        git(
            None,
            &[
                "clone",
                "--quiet",
                "--depth",
                "1",
                "--branch",
                &cfg.repo_branch,
                &cfg.repo_url,
                tmp.to_str()
                    .ok_or_else(|| CertError::engine("temp path not UTF-8"))?,
            ],
        )?;
        let staged = crate::publish::apply_staging(bundle_dir, &tmp)?;
        git(Some(&tmp), &["add", "-A"])?;
        let status = git(Some(&tmp), &["status", "--porcelain"])?;
        if status.trim().is_empty() {
            return Ok(LivePublishReport {
                bundle: bundle.manifest.bundle_id.clone(),
                target: "git".into(),
                uploaded: Vec::new(),
                unchanged: staged.written.clone(),
                detail: format!("{} already up to date", cfg.repo_url),
            });
        }
        let msg = format!(
            "fleet cert publish: {} ({} artifacts)",
            bundle.manifest.bundle_id,
            plan.artifacts.len()
        );
        git(
            Some(&tmp),
            &[
                "-c",
                "user.name=fleet cert publish",
                "-c",
                "user.email=fleet@localhost",
                "commit",
                "--quiet",
                "-m",
                &msg,
            ],
        )?;
        git(Some(&tmp), &["push", "--quiet", "origin", &cfg.repo_branch])?;
        Ok(LivePublishReport {
            bundle: bundle.manifest.bundle_id.clone(),
            target: "git".into(),
            uploaded: staged.written.clone(),
            unchanged: Vec::new(),
            detail: format!("pushed to {} {}", cfg.repo_url, cfg.repo_branch),
        })
    })();
    cleanup(&tmp);
    result
}

/// Publish both mirrors in source-first order: the Pages repository is
/// the authoritative publish source and R2 mirrors it. If R2 fails after
/// Pages succeeds, surface that partial state and its safe retry path.
pub fn publish_both(bundle_dir: &Path, cfg: &LiveConfig) -> Result<Vec<LivePublishReport>> {
    let pages = publish_git(bundle_dir, cfg)?;
    let r2 = publish_r2(bundle_dir, cfg).map_err(|error| {
        CertError::engine(format!(
            "Pages source is current ({}), but the R2 mirror may be partial; \
             retry `publish apply --to both`: {error}",
            pages.detail
        ))
    })?;
    Ok(vec![pages, r2])
}

/// Verify the bundle against the live hosts. Per artifact and host:
/// 200 (never a redirect), the §24.7 content type, and a byte-exact
/// SHA-256 match with the manifest.
pub fn verify_live(bundle_dir: &Path, hosts: &[String]) -> Result<LiveVerifyReport> {
    let bundle = load_bundle(bundle_dir)?;
    let plan = plan_bundle(&PublishPlanRequest {
        bundle: bundle_dir.to_path_buf(),
        host: DEFAULT_LIVE_HOSTS[0].to_string(),
        dns_target: None,
    })?;
    let agent = agent();
    let mut checks = Vec::new();
    for host in hosts {
        let base = if host.contains("://") {
            host.trim_end_matches('/').to_string()
        } else {
            format!("http://{host}")
        };
        for art in &plan.artifacts {
            let rel = url_path_for(&art.source);
            let url = format!("{base}/{rel}");
            let name = format!("live:{host}:{rel}");
            match agent.get(&url).call() {
                Ok(mut resp) => {
                    let status = resp.status().as_u16();
                    if status != 200 {
                        checks.push(Check {
                            name,
                            ok: false,
                            detail: format!(
                                "{url}: HTTP {status} (publication paths must answer 200, never redirect)"
                            ),
                        });
                        continue;
                    }
                    let ctype = resp
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    let body = resp
                        .body_mut()
                        .read_to_vec()
                        .map_err(|e| CertError::engine(format!("reading {url}: {e}")))?;
                    let digest = crate::bundle::sha256_hex(&body);
                    if ctype != art.media_type {
                        checks.push(Check {
                            name,
                            ok: false,
                            detail: format!(
                                "{url}: content-type {ctype:?}, want {}",
                                art.media_type
                            ),
                        });
                    } else if digest != art.sha256 || body.len() as u64 != art.bytes {
                        checks.push(Check {
                            name,
                            ok: false,
                            detail: format!(
                                "{url}: bytes differ from manifest (sha256 {digest}, {} bytes; want {} / {})",
                                body.len(),
                                art.sha256,
                                art.bytes
                            ),
                        });
                    } else {
                        checks.push(Check {
                            name,
                            ok: true,
                            detail: format!(
                                "{url} matches ({} bytes, {})",
                                art.bytes, art.media_type
                            ),
                        });
                    }
                }
                Err(e) => checks.push(Check {
                    name,
                    ok: false,
                    detail: format!("{url}: fetch failed: {e}"),
                }),
            }
        }
    }
    let valid = checks.iter().all(|c| c.ok);
    Ok(LiveVerifyReport {
        bundle: bundle.manifest.bundle_id.clone(),
        hosts: hosts.to_vec(),
        valid,
        checks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc4231_case1() {
        // Oracle: RFC 4231 test case 1 (key = 20 x 0x0b, data "Hi There").
        let out = hmac_sha256(&[0x0b; 20], b"Hi There");
        assert_eq!(
            hex(&out),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn sigv4_matches_aws_published_example() {
        // Oracle: AWS's documented SigV4 example (IAM ListUsers GET,
        // 2015-08-30T12:36:00Z, example credentials) — the expected
        // signature is the one printed in the AWS documentation.
        let sig = SigV4 {
            access_key: "AKIDEXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            region: "us-east-1",
            service: "iam",
        };
        let headers = sigv4_headers(
            &sig,
            "GET",
            "iam.amazonaws.com",
            "/",
            "Action=ListUsers&Version=2010-05-08",
            b"",
            "20150830T123600Z",
            &[(
                "content-type",
                "application/x-www-form-urlencoded; charset=utf-8".to_string(),
            )],
            false,
        );
        let auth = headers
            .iter()
            .find(|(k, _)| k == "Authorization")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        assert!(
            auth.contains(
                "Signature=5d672d79c15b13162d9279b0855cfba6789a8edb4c82c400e06b5924a6f2b5d7"
            ),
            "unexpected Authorization: {auth}"
        );
    }

    #[test]
    fn key_encoding_keeps_path_shape() {
        // Oracle: S3 key encoding rules (segments encoded, slashes kept).
        assert_eq!(
            encode_key("certs/roots/ml-dsa-87/gen 1/root.crt"),
            "certs/roots/ml-dsa-87/gen%201/root.crt"
        );
        assert_eq!(encode_key("bundles/roots-all.pem"), "bundles/roots-all.pem");
    }
}
