//! Pull root/trust material from Google Drive.
//!
//! Accepted references (`fleet cert trust fetch --from <ref> --out <dir>`):
//! - literal Drive web URLs: `https://drive.google.com/file/d/<id>/view`,
//!   `https://drive.google.com/open?id=<id>`,
//!   `https://drive.google.com/drive/folders/<id>`,
//!   `https://docs.google.com/<kind>/d/<id>/...`
//! - `drive://<subpath>` — path inside the default user's Drive
//!   (default user: `drewrypope`).
//! - `drive://<gmail-username>/<subpath>` — explicit user, e.g.
//!   `drive://drewrypope/pki/roots`; `drive://user:<name>/<subpath>`
//!   and `drive://<name>@gmail.com/<subpath>` also work.
//!
//! Credentials are discovered by standard secret name (see
//! `pkgs/fleet/doc/secrets-naming.md`), never ambient files:
//! `google.<user>.drive.service-account-key`, then the OAuth trio
//! `google.<user>.oauth.{client-id,client-secret,refresh-token}`,
//! then `google.<user>.drive.api-key` (public files only), then the
//! legacy aliases (`drive-door.service-account-key`,
//! `google.oauth-client-manager.service-account-key`,
//! `google.backup-<user>.refresh-token`, `google.cold-store-reaper.*`).
//! Secret values are fetched by name via `fleet secrets get` and
//! never logged.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::{CertError, Result};

pub const DEFAULT_DRIVE_USER: &str = "drewrypope";
const KNOWN_USERS: &[&str] = &["drewrypope", "popesdrew", "0x111dev"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriveRef {
    FileId { user: String, id: String },
    Path { user: String, segments: Vec<String> },
}

impl DriveRef {
    pub fn user(&self) -> &str {
        match self {
            DriveRef::FileId { user, .. } | DriveRef::Path { user, .. } => user,
        }
    }
}

fn usage(msg: impl Into<String>) -> CertError {
    CertError::usage(msg.into())
}

pub fn parse_drive_ref(raw: &str) -> Result<DriveRef> {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix("drive://") {
        let mut parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return Err(usage("drive:// needs a subpath, e.g. drive://pki/roots"));
        }
        let first = parts[0];
        let user = if let Some(u) = first.strip_prefix("user:") {
            parts.remove(0);
            u.to_string()
        } else if let Some(u) = first.strip_suffix("@gmail.com") {
            parts.remove(0);
            u.to_string()
        } else if KNOWN_USERS.contains(&first) && parts.len() > 1 {
            parts.remove(0);
            first.to_string()
        } else {
            DEFAULT_DRIVE_USER.to_string()
        };
        if parts.is_empty() {
            return Err(usage("drive://<user>/ needs a subpath after the user"));
        }
        return Ok(DriveRef::Path {
            user,
            segments: parts.iter().map(|s| percent_decode(s)).collect(),
        });
    }
    if raw.starts_with("https://drive.google.com/")
        || raw.starts_with("https://docs.google.com/")
    {
        if let Some(id) = extract_id(raw) {
            return Ok(DriveRef::FileId {
                user: DEFAULT_DRIVE_USER.to_string(),
                id,
            });
        }
        return Err(usage(format!(
            "no Drive file/folder id found in URL: {raw}"
        )));
    }
    Err(usage(format!(
        "not a Drive reference: {raw} (want drive://<subpath>, \
         drive://<gmail-username>/<subpath>, or a drive.google.com URL)"
    )))
}

fn extract_id(url: &str) -> Option<String> {
    for marker in ["/file/d/", "/folders/", "/d/"] {
        if let Some(pos) = url.find(marker) {
            let tail = &url[pos + marker.len()..];
            let id: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if id.len() >= 10 {
                return Some(id);
            }
        }
    }
    if let Some(pos) = url.find("id=") {
        let tail = &url[pos + 3..];
        let id: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if id.len() >= 10 {
            return Some(id);
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Ordered credential secret names for a Drive user: canonical first,
/// legacy aliases last. The kind is encoded in the suffix.
pub fn credential_names(user: &str) -> Vec<String> {
    vec![
        format!("google.{user}.drive.service-account-key"),
        format!("google.{user}.oauth.refresh-token"),
        format!("google.{user}.drive.api-key"),
        "drive-door.service-account-key".to_string(),
        "google.oauth-client-manager.service-account-key".to_string(),
        format!("google.backup-{user}.refresh-token"),
        "google.cold-store-reaper.refresh-token".to_string(),
    ]
}

pub fn oauth_client_names(user: &str) -> Vec<(String, String)> {
    vec![
        (
            format!("google.{user}.oauth.client-id"),
            format!("google.{user}.oauth.client-secret"),
        ),
        (
            "google.cold-store-reaper.client-id".to_string(),
            "google.cold-store-reaper.client-secret".to_string(),
        ),
    ]
}

/// Fetch a secret value by name via `fleet secrets get` (broker-first).
/// Returns None when the name does not resolve; never logs values.
pub fn secret_by_name(name: &str) -> Option<String> {
    let fleet = std::env::var("FLEET_BIN").unwrap_or_else(|_| "fleet".to_string());
    let out = Command::new(fleet)
        .args(["secrets", "get", name])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if v.is_empty() { None } else { Some(v) }
}

enum Auth {
    Bearer(String),
    ApiKey(String),
}

fn base64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        for i in 0..=chunk.len() {
            out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

fn service_account_token(key_json: &str) -> Result<String> {
    let v: serde_json::Value =
        serde_json::from_str(key_json).map_err(|e| usage(format!("service-account key is not JSON: {e}")))?;
    let email = v["client_email"].as_str().ok_or_else(|| usage("service-account key lacks client_email"))?;
    let pem = v["private_key"].as_str().ok_or_else(|| usage("service-account key lacks private_key"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let header = base64url(br#"{"alg":"RS256","typ":"JWT"}"#);
    let claims = base64url(
        serde_json::json!({
            "iss": email,
            "scope": "https://www.googleapis.com/auth/drive.readonly",
            "aud": "https://oauth2.googleapis.com/token",
            "iat": now, "exp": now + 3600
        })
        .to_string()
        .as_bytes(),
    );
    let signing_input = format!("{header}.{claims}");
    let pkey = openssl::pkey::PKey::private_key_from_pem(pem.as_bytes())
        .map_err(|e| usage(format!("service-account private_key unparseable: {e}")))?;
    let mut signer = openssl::sign::Signer::new(openssl::hash::MessageDigest::sha256(), &pkey)
        .map_err(|e| usage(format!("signer init: {e}")))?;
    signer
        .update(signing_input.as_bytes())
        .map_err(|e| usage(format!("sign update: {e}")))?;
    let sig = signer.sign_to_vec().map_err(|e| usage(format!("sign: {e}")))?;
    let jwt = format!("{signing_input}.{}", base64url(&sig));
    let resp = ureq::post("https://oauth2.googleapis.com/token")
        .send_form([
            ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
            ("assertion", jwt.as_str()),
        ])
        .map_err(|e| usage(format!("Google token exchange failed: {e}")))?;
    let body: serde_json::Value = resp
        .into_body()
        .read_json()
        .map_err(|e| usage(format!("token response unparseable: {e}")))?;
    body["access_token"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| usage("token response lacks access_token"))
}

fn refresh_token_auth(user: &str, refresh: &str) -> Result<String> {
    for (id_name, secret_name) in oauth_client_names(user) {
        if let (Some(id), Some(secret)) = (secret_by_name(&id_name), secret_by_name(&secret_name)) {
            let resp = ureq::post("https://oauth2.googleapis.com/token")
                .send_form([
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh),
                    ("client_id", id.as_str()),
                    ("client_secret", secret.as_str()),
                ])
                .map_err(|e| usage(format!("Google refresh exchange failed: {e}")))?;
            let body: serde_json::Value = resp
                .into_body()
                .read_json()
                .map_err(|e| usage(format!("token response unparseable: {e}")))?;
            if let Some(t) = body["access_token"].as_str() {
                return Ok(t.to_string());
            }
        }
    }
    Err(usage(format!(
        "no OAuth client pair found for {user} (want google.{user}.oauth.client-id/-secret)"
    )))
}

fn discover_auth(user: &str) -> Result<Auth> {
    let mut tried = Vec::new();
    for name in credential_names(user) {
        tried.push(name.clone());
        let Some(value) = secret_by_name(&name) else { continue };
        if name.ends_with("service-account-key") {
            return Ok(Auth::Bearer(service_account_token(&value)?));
        }
        if name.ends_with("refresh-token") {
            return Ok(Auth::Bearer(refresh_token_auth(user, &value)?));
        }
        if name.ends_with("api-key") {
            return Ok(Auth::ApiKey(value));
        }
    }
    Err(usage(format!(
        "no Drive credential resolved for user {user}; tried by name: {}",
        tried.join(", ")
    )))
}

fn drive_get(auth: &Auth, url: &str) -> Result<Vec<u8>> {
    let mut req = ureq::get(url);
    let url_owned;
    match auth {
        Auth::Bearer(t) => req = req.header("Authorization", &format!("Bearer {t}")),
        Auth::ApiKey(k) => {
            url_owned = format!(
                "{}{}key={k}",
                url,
                if url.contains('?') { "&" } else { "?" }
            );
            req = ureq::get(&url_owned);
        }
    }
    let resp = req
        .call()
        .map_err(|e| usage(format!("Drive request failed: {e}")))?;
    resp.into_body()
        .read_to_vec()
        .map_err(|e| usage(format!("Drive body read failed: {e}")))
}

fn drive_json(auth: &Auth, url: &str) -> Result<serde_json::Value> {
    let bytes = drive_get(auth, url)?;
    serde_json::from_slice(&bytes).map_err(|e| usage(format!("Drive JSON unparseable: {e}")))
}

fn query_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn resolve_path(auth: &Auth, segments: &[String]) -> Result<(String, String, bool)> {
    let mut parent = "root".to_string();
    for (i, seg) in segments.iter().enumerate() {
        let q = url_encode(&format!(
            "name = '{}' and '{}' in parents and trashed = false",
            query_escape(seg),
            parent
        ));
        let v = drive_json(
            auth,
            &format!(
                "https://www.googleapis.com/drive/v3/files?q={q}\
                 &fields=files(id,name,mimeType)&pageSize=10&supportsAllDrives=true&includeItemsFromAllDrives=true"
            ),
        )?;
        let files = v["files"].as_array().cloned().unwrap_or_default();
        let f = files
            .first()
            .ok_or_else(|| usage(format!("Drive path segment not found: {seg}")))?;
        parent = f["id"].as_str().unwrap_or_default().to_string();
        if i == segments.len() - 1 {
            let mime = f["mimeType"].as_str().unwrap_or_default();
            return Ok((
                parent,
                f["name"].as_str().unwrap_or(seg).to_string(),
                mime == "application/vnd.google-apps.folder",
            ));
        }
    }
    unreachable!()
}

fn download_into(auth: &Auth, id: &str, name: &str, is_folder: bool, out: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(out).map_err(|e| usage(format!("create {}: {e}", out.display())))?;
    if !is_folder {
        let bytes = drive_get(
            auth,
            &format!("https://www.googleapis.com/drive/v3/files/{id}?alt=media&supportsAllDrives=true"),
        )?;
        let dest = out.join(name);
        std::fs::write(&dest, bytes).map_err(|e| usage(format!("write {}: {e}", dest.display())))?;
        return Ok(vec![dest]);
    }
    let q = url_encode(&format!("'{id}' in parents and trashed = false"));
    let v = drive_json(
        auth,
        &format!(
            "https://www.googleapis.com/drive/v3/files?q={q}\
             &fields=files(id,name,mimeType)&pageSize=1000&supportsAllDrives=true&includeItemsFromAllDrives=true"
        ),
    )?;
    let mut written = Vec::new();
    for f in v["files"].as_array().cloned().unwrap_or_default() {
        let fid = f["id"].as_str().unwrap_or_default();
        let fname = f["name"].as_str().unwrap_or("unnamed");
        let folder = f["mimeType"].as_str() == Some("application/vnd.google-apps.folder");
        if folder {
            written.extend(download_into(auth, fid, fname, true, &out.join(fname))?);
        } else {
            written.extend(download_into(auth, fid, fname, false, out)?);
        }
    }
    Ok(written)
}

/// Fetch a Drive reference into `out`. Files land as-is; folders
/// recursively. Returns written paths.
pub fn fetch(reference: &DriveRef, out: &Path) -> Result<Vec<PathBuf>> {
    let auth = discover_auth(reference.user())?;
    match reference {
        DriveRef::FileId { id, .. } => {
            let meta = drive_json(
                &auth,
                &format!(
                    "https://www.googleapis.com/drive/v3/files/{id}?fields=id,name,mimeType&supportsAllDrives=true"
                ),
            )?;
            let name = meta["name"].as_str().unwrap_or("drive-file").to_string();
            let folder = meta["mimeType"].as_str() == Some("application/vnd.google-apps.folder");
            download_into(&auth, id, &name, folder, out)
        }
        DriveRef::Path { segments, .. } => {
            let (id, name, folder) = resolve_path(&auth, segments)?;
            download_into(&auth, &id, &name, folder, out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle: Drew's stated URL forms (2027-01-02) parse to the
    // user/path or id he named; default user is drewrypope.
    #[test]
    fn drive_url_forms() {
        assert_eq!(
            parse_drive_ref("drive://pki/roots/root.pem").unwrap(),
            DriveRef::Path {
                user: "drewrypope".into(),
                segments: vec!["pki".into(), "roots".into(), "root.pem".into()]
            }
        );
        assert_eq!(
            parse_drive_ref("drive://drewrypope/pki/roots").unwrap().user(),
            "drewrypope"
        );
        assert_eq!(
            parse_drive_ref("drive://0x111dev/backups").unwrap().user(),
            "0x111dev"
        );
        assert_eq!(
            parse_drive_ref("drive://user:someone/pki").unwrap().user(),
            "someone"
        );
        assert_eq!(
            parse_drive_ref("drive://drewrypope@gmail.com/pki").unwrap().user(),
            "drewrypope"
        );
        match parse_drive_ref("https://drive.google.com/file/d/1AbC_dEf-1234567890/view?usp=sharing")
            .unwrap()
        {
            DriveRef::FileId { id, .. } => assert_eq!(id, "1AbC_dEf-1234567890"),
            other => panic!("{other:?}"),
        }
        match parse_drive_ref("https://drive.google.com/drive/folders/1AbC_dEf-1234567890").unwrap() {
            DriveRef::FileId { id, .. } => assert_eq!(id, "1AbC_dEf-1234567890"),
            other => panic!("{other:?}"),
        }
        assert!(parse_drive_ref("https://example.com/x").is_err());
        assert!(parse_drive_ref("drive://").is_err());
    }

    #[test]
    fn credential_names_canonical_first() {
        let names = credential_names("drewrypope");
        assert_eq!(names[0], "google.drewrypope.drive.service-account-key");
        assert!(names.contains(&"drive-door.service-account-key".to_string()));
    }
}
