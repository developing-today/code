//! Service configuration for the Atlas search service: runtime limits, the client table, and service settings loading.
//! Rehomed verbatim copy of pkgs/atlas-search's server_config.rs,
//! split from server.rs in #16255 to satisfy the production-line
//! limit: mirror every change in both copies. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.

use std::fs::OpenOptions;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use atlas_proto::Sensitivity as ProtoSensitivity;
use serde::Deserialize;

use super::{new_client_token, secure_eq};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeLimits {
    /// TTL for a completed/failed job's stored result: 10 minutes.
    pub job_ttl: Duration,
    /// GC bound for the snapshot-bound result cache (#9943): a
    /// cached ranking may be served for up to this long while its
    /// snapshot is current. Correctness never comes from this
    /// clock — a snapshot bump invalidates entries immediately —
    /// the TTL only bounds how long stale-snapshot / superseded
    /// entries occupy memory. Default 24h (design #5667 s3.2).
    pub result_cache_ttl: Duration,
    /// Hard cap from submit: 60 minutes.
    pub hard_ttl: Duration,
    /// Maximum jobs waiting in the global FIFO execution queue.
    /// Submissions beyond this bound are rejected with 429.
    pub max_queued_jobs: usize,
    pub max_concurrent_branch_executions: usize,
    pub max_concurrent_jobs_per_client: usize,
    pub max_queued_jobs_per_client: usize,
    pub retry_after_seconds: u64,
}

impl Default for RuntimeLimits {
    fn default() -> Self {
        RuntimeLimits {
            job_ttl: Duration::from_secs(600),
            result_cache_ttl: Duration::from_secs(24 * 3600),
            hard_ttl: Duration::from_secs(3600),
            max_queued_jobs: 8,
            max_concurrent_branch_executions: 4,
            max_concurrent_jobs_per_client: 2,
            max_queued_jobs_per_client: 8,
            retry_after_seconds: 5,
        }
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RuntimeLimitsFile {
    job_ttl_ms: Option<u64>,
    result_cache_ttl_ms: Option<u64>,
    hard_ttl_ms: Option<u64>,
    max_queued_jobs: Option<usize>,
    max_concurrent_branch_executions: Option<usize>,
    max_concurrent_jobs_per_client: Option<usize>,
    max_queued_jobs_per_client: Option<usize>,
    retry_after_seconds: Option<u64>,
}

impl RuntimeLimitsFile {
    fn into_limits(self) -> RuntimeLimits {
        let d = RuntimeLimits::default();
        RuntimeLimits {
            job_ttl: self
                .job_ttl_ms
                .map(Duration::from_millis)
                .unwrap_or(d.job_ttl),
            result_cache_ttl: self
                .result_cache_ttl_ms
                .map(Duration::from_millis)
                .unwrap_or(d.result_cache_ttl),
            hard_ttl: self
                .hard_ttl_ms
                .map(Duration::from_millis)
                .unwrap_or(d.hard_ttl),
            max_queued_jobs: self.max_queued_jobs.unwrap_or(d.max_queued_jobs),
            max_concurrent_branch_executions: self
                .max_concurrent_branch_executions
                .unwrap_or(d.max_concurrent_branch_executions),
            max_concurrent_jobs_per_client: self
                .max_concurrent_jobs_per_client
                .unwrap_or(d.max_concurrent_jobs_per_client),
            max_queued_jobs_per_client: self
                .max_queued_jobs_per_client
                .unwrap_or(d.max_queued_jobs_per_client),
            retry_after_seconds: self.retry_after_seconds.unwrap_or(d.retry_after_seconds),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    pub name: String,
    /// Secret. Held only in memory and in the 0600 service config;
    /// never logged, never serialized by this crate's responses.
    pub token: String,
    pub ceiling_cap: ProtoSensitivity,
    /// Whether this client may state a Launchpad user on a
    /// request (#30921). Default false: a request carrying
    /// `launchpad_user` from a client without the grant is
    /// refused, never silently unscoped. Only the Launchpad
    /// door's client carries the grant.
    pub launchpad: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawClientConfig {
    name: String,
    token: String,
    ceiling_cap: String,
    launchpad: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct ServiceConfigFile {
    listen: Option<String>,
    vec_table: Option<String>,
    /// Shard spec for serve-mode fan-out (#6666 slice 1): the
    /// standalone `--shards` grammar (`dir:<path>` or
    /// `turso[:<org>]`). Absent = monolith only, as before.
    shards: Option<String>,
    /// Seconds between shard re-discoveries in serve mode
    /// (#6666 slice 1). Default 60; ignored without `shards`.
    shard_refresh_seconds: Option<u64>,
    /// Path to the catalog/source-registry database for
    /// occurrence attribution (#3125 slice 7). Requires
    /// `shards`; absent = occurrence rows stay unattributed.
    source_registry: Option<String>,
    /// Path to the staging registry database whose corpus
    /// watermark the service reports (#18630). Requires `shards`;
    /// absent = `versions.corpus_watermark` stays null.
    stage_registry: Option<String>,
    limits: Option<RuntimeLimitsFile>,
    clients: Vec<RawClientConfig>,
}

#[derive(Debug, Clone)]
pub struct ServeSettings {
    pub listen: SocketAddr,
    pub clients: Vec<ClientConfig>,
    pub vec_table: String,
    pub limits: RuntimeLimits,
    /// Shard spec for serve-mode fan-out (#6666 slice 1), in the
    /// standalone `--shards` grammar. `None` = monolith only.
    pub shards: Option<String>,
    /// Interval between shard re-discoveries when `shards` is
    /// set; a changed shard set is swapped in atomically and the
    /// snapshot-bound result cache invalidates on the new
    /// snapshot id.
    pub shard_refresh: Duration,
    /// Path to the catalog/source-registry database for
    /// occurrence attribution (#3125 slice 7): opened at serve
    /// start and attached to the shard fan-out, so served
    /// get-chunk occurrence rows carry `root_id` for registered
    /// locators. Requires `shards`; `None` = unattributed rows,
    /// exactly as before slice 7.
    pub source_registry: Option<PathBuf>,
    /// Path to the staging registry database for the corpus
    /// watermark (#18630, design #9092 section 5.1): opened at
    /// serve start and attached to the shard fan-out, so every
    /// search response reports the promote gate's current
    /// watermark as `versions.corpus_watermark`. Requires
    /// `shards`; `None` = the field stays null, exactly as
    /// before A4.
    pub stage_registry: Option<PathBuf>,
}

/// Default shard re-discovery interval for serve mode (#6666).
pub const DEFAULT_SHARD_REFRESH_SECONDS: u64 = 60;

/// Optional serve-mode overrides from the command line. Durations
/// are milliseconds so tests and operators can tune TTL behavior
/// without editing the service config.
#[derive(Debug, Default, Clone, Copy)]
pub struct ServeOverrides {
    pub listen: Option<SocketAddr>,
    pub job_ttl_ms: Option<u64>,
    pub hard_ttl_ms: Option<u64>,
}

pub fn load_service_settings(
    path: &Path,
    overrides: ServeOverrides,
) -> Result<ServeSettings, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| {
        format!(
            "cannot read service config {}: {e}; run `atlas-search init` first",
            path.display()
        )
    })?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(format!(
            "service config {} must be a regular file, not a symlink",
            path.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        if mode & 0o077 != 0 {
            return Err(format!(
                "service config {} is mode {:04o}; it carries client tokens and must be 0600",
                path.display(),
                mode & 0o777
            ));
        }
    }
    let text = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "cannot read service config {}: {e}; run `atlas-search init` first",
            path.display()
        )
    })?;
    let raw: ServiceConfigFile =
        serde_json::from_str(&text).map_err(|e| format!("bad service config JSON: {e}"))?;
    if raw.clients.is_empty() {
        return Err("service config has no clients; run `atlas-search init`".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    let mut seen_tokens: Vec<String> = Vec::new();
    let mut clients = Vec::new();
    for c in raw.clients {
        if c.name.trim().is_empty()
            || c.token.trim().is_empty()
            || c.name.chars().any(char::is_control)
            || c.token.chars().any(char::is_control)
        {
            return Err(
                "service config client rows need a non-blank name and token without control characters"
                    .to_string(),
            );
        }
        if !seen.insert(c.name.clone()) {
            return Err(format!(
                "duplicate client name in service config: {}",
                c.name
            ));
        }
        if seen_tokens
            .iter()
            .any(|existing| secure_eq(existing, &c.token))
        {
            return Err(format!(
                "duplicate client token in service config for client: {}",
                c.name
            ));
        }
        seen_tokens.push(c.token.clone());
        let cap = ProtoSensitivity::from_ceiling_name(&c.ceiling_cap).ok_or_else(|| {
            format!(
                "client {}: ceiling_cap must be one of shareable, personal, local-only, secret-bearing (or public, internal, private, sensitive)",
                c.name
            )
        })?;
        clients.push(ClientConfig {
            name: c.name,
            token: c.token,
            ceiling_cap: cap,
            launchpad: c.launchpad.unwrap_or(false),
        });
    }
    let listen_s = raw.listen.as_deref().unwrap_or("127.0.0.1:18760");
    let listen: SocketAddr = listen_s
        .parse()
        .map_err(|e| format!("service config listen `{listen_s}` is not a socket address: {e}"))?;
    let listen = overrides.listen.unwrap_or(listen);
    require_loopback(listen)?;
    let mut limits = raw.limits.map(|l| l.into_limits()).unwrap_or_default();
    if let Some(ms) = overrides.job_ttl_ms {
        limits.job_ttl = Duration::from_millis(ms);
    }
    if let Some(ms) = overrides.hard_ttl_ms {
        limits.hard_ttl = Duration::from_millis(ms);
    }
    validate_limits(&limits)?;
    let shards = match raw.shards {
        Some(spec) if !spec.trim().is_empty() => Some(spec),
        Some(_) => {
            return Err("service config shards spec must not be empty".to_string());
        }
        None => None,
    };
    let shard_refresh_seconds = raw
        .shard_refresh_seconds
        .unwrap_or(DEFAULT_SHARD_REFRESH_SECONDS);
    if shard_refresh_seconds == 0 {
        return Err("service config shard_refresh_seconds must be at least 1".to_string());
    }
    let source_registry = match raw.source_registry {
        Some(p) if !p.trim().is_empty() => Some(PathBuf::from(p)),
        Some(_) => {
            return Err("service config source_registry path must not be empty".to_string());
        }
        None => None,
    };
    if source_registry.is_some() && shards.is_none() {
        return Err(
            "service config source_registry requires shards: occurrence attribution rides the shard fan-out (#3125)"
                .to_string(),
        );
    }
    let stage_registry = match raw.stage_registry {
        Some(p) if !p.trim().is_empty() => Some(PathBuf::from(p)),
        Some(_) => {
            return Err("service config stage_registry path must not be empty".to_string());
        }
        None => None,
    };
    if stage_registry.is_some() && shards.is_none() {
        return Err(
            "service config stage_registry requires shards: the corpus watermark rides the shard fan-out (#18630)"
                .to_string(),
        );
    }
    Ok(ServeSettings {
        listen,
        clients,
        vec_table: raw
            .vec_table
            .unwrap_or_else(|| atlas_core::DEFAULT_VEC_TABLE.to_string()),
        limits,
        shards,
        shard_refresh: Duration::from_secs(shard_refresh_seconds),
        source_registry,
        stage_registry,
    })
}

pub(super) fn require_loopback(addr: SocketAddr) -> Result<(), String> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(format!(
            "refusing to bind {addr}: serve mode binds loopback only in step 4; tailnet exposure is packaging work (#5355)"
        ))
    }
}

pub(super) fn validate_limits(limits: &RuntimeLimits) -> Result<(), String> {
    if limits.max_concurrent_branch_executions == 0 {
        return Err("max_concurrent_branch_executions must be at least 1".to_string());
    }
    if limits.max_concurrent_jobs_per_client == 0 {
        return Err("max_concurrent_jobs_per_client must be at least 1".to_string());
    }
    if limits.max_queued_jobs == 0 {
        return Err("max_queued_jobs must be at least 1".to_string());
    }
    if limits.max_queued_jobs_per_client == 0 {
        return Err("max_queued_jobs_per_client must be at least 1".to_string());
    }
    if limits.job_ttl.is_zero() || limits.hard_ttl.is_zero() {
        return Err("job TTLs must be positive".to_string());
    }
    if limits.result_cache_ttl.is_zero() {
        return Err("result_cache_ttl must be positive".to_string());
    }
    if limits.hard_ttl < limits.job_ttl {
        return Err("hard_ttl must be at least job_ttl".to_string());
    }
    Ok(())
}

/// The `init` verb: generate the v1 client table (design section
/// 3) into a new 0600 service config. Token values are written to
/// the file only — never printed. Returns the client names/caps
/// for the operator-facing summary.
pub fn init_service_config(
    path: &Path,
    force: bool,
) -> Result<Vec<(String, ProtoSensitivity)>, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.file_type().is_file() => {
            return Err(format!(
                "refusing to write service config to symlink or non-regular file: {}",
                path.display()
            ));
        }
        Ok(_) if !force => {
            return Err(format!(
                "service config {} already exists; pass --force to replace it (this rotates every client token)",
                path.display()
            ));
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "cannot stat service config {}: {e}",
                path.display()
            ));
        }
    }
    // #13507 A8: the laptop CLI identity is renamed `drew-cli`
    // -> `owner-cli` at the same secret-bearing ceiling. Both
    // names are seeded so existing client.json configs (which
    // present the name the service config knows) keep working
    // until they are moved; `drew-cli` is the legacy alias.
    let rows: [(&str, ProtoSensitivity); 5] = [
        ("owner-cli", ProtoSensitivity::Sensitive),
        ("drew-cli", ProtoSensitivity::Sensitive),
        ("openchamber", ProtoSensitivity::Internal),
        ("fork-server", ProtoSensitivity::Internal),
        ("sandbox-scripts", ProtoSensitivity::Internal),
    ];
    let mut clients = Vec::new();
    let mut summary = Vec::new();
    for (name, cap) in rows {
        clients.push(serde_json::json!({
            "name": name,
            "token": new_client_token()?,
            "ceiling_cap": cap.name(),
        }));
        summary.push((name.to_string(), cap));
    }
    let doc = serde_json::json!({
        "listen": "127.0.0.1:18760",
        "vec_table": atlas_core::DEFAULT_VEC_TABLE,
        "clients": clients,
    });
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(path)
        .map_err(|e| format!("cannot write service config {}: {e}", path.display()))?;
    let encoded = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("cannot serialize service config: {e}"))?;
    f.write_all(encoded.as_bytes())
        .and_then(|_| f.write_all(b"\n"))
        .map_err(|e| format!("cannot write service config {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot set 0600 on {}: {e}", path.display()))?;
    }
    Ok(summary)
}

impl ServeSettings {
    pub fn authenticate_client(&self, token: &str) -> Option<ClientConfig> {
        self.clients
            .iter()
            .find(|c| secure_eq(&c.token, token))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_0600(path: &Path, content: &str) {
        std::fs::write(path, content).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    #[test]
    fn load_service_settings_rejects_duplicate_tokens_and_blank_control_fields() {
        let dir = std::env::temp_dir().join(format!("fleet-search-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let dup_path = dir.join("dup.json");
        write_0600(
            &dup_path,
            r#"{
                "clients": [
                    {"name": "owner-cli", "token": "shared-secret", "ceiling_cap": "sensitive"},
                    {"name": "sandbox", "token": "shared-secret", "ceiling_cap": "internal"}
                ]
            }"#,
        );
        let err = load_service_settings(&dup_path, ServeOverrides::default()).unwrap_err();
        assert!(err.contains("duplicate client token"), "{err}");

        let ctrl_path = dir.join("ctrl.json");
        write_0600(
            &ctrl_path,
            r#"{
                "clients": [
                    {"name": "owner-cli", "token": "bad\ntoken", "ceiling_cap": "sensitive"}
                ]
            }"#,
        );
        assert!(load_service_settings(&ctrl_path, ServeOverrides::default()).is_err());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn load_and_init_service_config_reject_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("fleet-search-sym-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target.json");
        write_0600(
            &target,
            r#"{"clients":[{"name":"owner-cli","token":"tok-1","ceiling_cap":"sensitive"}]}"#,
        );
        let link = dir.join("config.json");
        symlink(&target, &link).unwrap();

        assert!(load_service_settings(&link, ServeOverrides::default()).is_err());
        assert!(init_service_config(&link, true).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
