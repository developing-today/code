//! Read-only client for the `fleet-git-rehost` (`git.security.cab`)
//! freshness-tagged JSON query API (IC-1, Epic #32234).
//!
//! Consumes:
//! - `GET /api/v1/<owner>/<repo>/status`
//! - `GET /api/v1/<owner>/<repo>/refs?prefix=...&cursor=...&limit=...`
//! - `GET /api/v1/<owner>/<repo>/pulls?state=...&cursor=...&limit=...`
//!
//! Safety and offline semantics:
//! - Repository identifiers are strictly validated as `owner/repo` with
//!   no traversal (`..`, `.`), percent-encoding tricks, or extra slashes.
//! - Pagination is bounded by a hard page cap and detects cyclic/repeated
//!   cursors so a faulty mirror can never loop infinitely or claim a
//!   truncated census is complete.
//! - Staleness fails closed: a missing or unparseable `generated_at`, or
//!   `age_seconds > stale_after_seconds`, always marks `stale = true`.
//! - On `503`, `404`, timeout, or unreachable mirror, `fetch_status_or_offline`
//!   returns an explicit offline `ReplicaReport` (`CensusSource::Unavailable`,
//!   `offline_mode = true`, `read_only = true`, `stale = true`) and never
//!   panics or claims fresh data.

use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

use serde_json::Value;

/// Production base URL for `fleet-git-rehost`.
pub const DEFAULT_REHOST_BASE_URL: &str = "https://git.security.cab";

/// Default per-request HTTP timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// IC-1 upper bound on `/refs` page size.
pub const MAX_REFS_LIMIT: u16 = 500;

/// IC-1 upper bound on `/pulls` page size.
pub const MAX_PULLS_LIMIT: u16 = 100;

/// Default hard cap on pagination loops across `/refs` and `/pulls`.
pub const DEFAULT_MAX_PAGES: usize = 100;

/// Where a branch/PR census snapshot came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CensusSource {
    RehostMirror {
        stale: bool,
        generated_at: Option<String>,
    },
    GitHubLive,
    Unavailable,
}

impl CensusSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            CensusSource::RehostMirror { .. } => "rehost_mirror",
            CensusSource::GitHubLive => "github_live",
            CensusSource::Unavailable => "unavailable",
        }
    }

    pub fn is_stale(&self) -> bool {
        match self {
            CensusSource::RehostMirror { stale, .. } => *stale,
            CensusSource::GitHubLive => false,
            CensusSource::Unavailable => true,
        }
    }
}

/// Typed status snapshot from `GET /api/v1/<owner>/<repo>/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicaStatus {
    pub repo: String,
    pub read_only: bool,
    pub offline_mode: bool,
    pub stale: bool,
    pub age_seconds: Option<u64>,
    pub stale_after_seconds: Option<u64>,
    pub generation_id: Option<String>,
    pub head_ref: Option<String>,
    pub head: Option<String>,
    pub generated_at: Option<String>,
    pub refs_count: Option<u64>,
    pub heads_count: Option<u64>,
    pub tags_count: Option<u64>,
    pub pull_refs_count: Option<u64>,
    pub tombstones_count: Option<u64>,
    pub pack_bytes: Option<u64>,
    pub incremental: Option<bool>,
    pub source_provenance: Option<String>,
}

impl ReplicaStatus {
    pub fn census_source(&self) -> CensusSource {
        CensusSource::RehostMirror {
            stale: self.stale,
            generated_at: self.generated_at.clone(),
        }
    }
}

/// Graceful status report returned by [`RehostCensusClient::fetch_status_or_offline`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicaReport {
    pub repo: String,
    pub source: CensusSource,
    pub read_only: bool,
    pub offline_mode: bool,
    pub stale: bool,
    pub status: Option<ReplicaStatus>,
    pub error: Option<String>,
}

/// IC-1 ref classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Head,
    Tag,
    Pull,
    Other,
}

impl RefKind {
    fn from_api(value: Option<&str>, name: &str) -> Self {
        match value {
            Some("head") => RefKind::Head,
            Some("tag") => RefKind::Tag,
            Some("pull") => RefKind::Pull,
            Some("other") => RefKind::Other,
            _ if name.starts_with("refs/heads/") => RefKind::Head,
            _ if name.starts_with("refs/tags/") => RefKind::Tag,
            _ if name.starts_with("refs/pull/") => RefKind::Pull,
            _ => RefKind::Other,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            RefKind::Head => "head",
            RefKind::Tag => "tag",
            RefKind::Pull => "pull",
            RefKind::Other => "other",
        }
    }
}

/// One ref entry from `/api/v1/<owner>/<repo>/refs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefEntry {
    pub name: String,
    pub oid: String,
    pub kind: RefKind,
}

/// One page from `/api/v1/<owner>/<repo>/refs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefsPage {
    pub repo: String,
    pub generation_id: Option<String>,
    pub generated_at: Option<String>,
    pub stale: bool,
    pub refs: Vec<RefEntry>,
    pub next_cursor: Option<String>,
}

/// Full paginated result from `/api/v1/<owner>/<repo>/refs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefsCensus {
    pub repo: String,
    pub generation_id: Option<String>,
    pub generated_at: Option<String>,
    pub stale: bool,
    pub source: CensusSource,
    pub pages_fetched: usize,
    pub refs: Vec<RefEntry>,
}

/// Filter parameter for `/api/v1/<owner>/<repo>/pulls`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    Open,
    Closed,
    All,
}

impl PullState {
    pub fn as_str(self) -> &'static str {
        match self {
            PullState::Open => "open",
            PullState::Closed => "closed",
            PullState::All => "all",
        }
    }
}

/// Whether pull request metadata came from a manifest snapshot or is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullsSource {
    PullsManifest,
    Unavailable,
}

impl PullsSource {
    fn from_api(value: Option<&str>) -> Self {
        match value {
            Some("pulls_manifest") => PullsSource::PullsManifest,
            _ => PullsSource::Unavailable,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            PullsSource::PullsManifest => "pulls_manifest",
            PullsSource::Unavailable => "unavailable",
        }
    }
}

/// One pull request summary from `/api/v1/<owner>/<repo>/pulls`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullSummary {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub draft: bool,
    pub merged: bool,
    pub merged_at: Option<String>,
    pub head_ref: Option<String>,
    pub head_sha: Option<String>,
    pub head_repo: Option<String>,
    pub is_fork: bool,
    pub base_ref: Option<String>,
    pub labels: Vec<String>,
    pub author: Option<String>,
    pub html_url: Option<String>,
    pub gh_updated_at: Option<String>,
}

/// One page from `/api/v1/<owner>/<repo>/pulls`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullsPage {
    pub repo: String,
    pub generated_at: Option<String>,
    pub stale: bool,
    pub source: PullsSource,
    pub pulls: Vec<PullSummary>,
    pub next_cursor: Option<String>,
}

/// Full paginated result from `/api/v1/<owner>/<repo>/pulls`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullsCensus {
    pub repo: String,
    pub generated_at: Option<String>,
    pub stale: bool,
    pub source: CensusSource,
    pub pulls_source: PullsSource,
    pub pages_fetched: usize,
    pub pulls: Vec<PullSummary>,
}

/// Errors produced by [`RehostCensusClient`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CensusError {
    InvalidBaseUrl(String),
    InvalidRepo(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Transport(String),
    InvalidJson(String),
    CyclicCursor {
        cursor: String,
    },
    PaginationLimitExceeded {
        max_pages: usize,
    },
}

impl fmt::Display for CensusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CensusError::InvalidBaseUrl(msg) => write!(f, "invalid rehost base URL: {msg}"),
            CensusError::InvalidRepo(msg) => write!(f, "invalid repository: {msg}"),
            CensusError::Http {
                status,
                code,
                message,
            } => match code {
                Some(code) => write!(f, "rehost HTTP {status} ({code}): {message}"),
                None => write!(f, "rehost HTTP {status}: {message}"),
            },
            CensusError::Transport(msg) => write!(f, "rehost transport error: {msg}"),
            CensusError::InvalidJson(msg) => write!(f, "invalid rehost JSON: {msg}"),
            CensusError::CyclicCursor { cursor } => {
                write!(f, "rehost pagination repeated cursor '{cursor}'")
            }
            CensusError::PaginationLimitExceeded { max_pages } => {
                write!(f, "rehost pagination exceeded cap of {max_pages} pages")
            }
        }
    }
}

impl std::error::Error for CensusError {}

/// Validate `owner/repo` strictly, rejecting traversal and unsafe URL syntax.
pub fn validate_repo(repo: &str) -> Result<(&str, &str), CensusError> {
    if repo.is_empty() {
        return Err(CensusError::InvalidRepo("empty repository".to_string()));
    }
    if repo.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CensusError::InvalidRepo(
            "repository must not contain whitespace or control characters".to_string(),
        ));
    }
    let Some((owner, name)) = repo.split_once('/') else {
        return Err(CensusError::InvalidRepo(format!(
            "expected 'owner/repo', got '{repo}'"
        )));
    };
    if name.contains('/') {
        return Err(CensusError::InvalidRepo(format!(
            "repository must contain exactly one '/': '{repo}'"
        )));
    }
    let valid_segment = |seg: &str| -> bool {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && !seg.contains("..")
            && seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    if !valid_segment(owner) || !valid_segment(name) {
        return Err(CensusError::InvalidRepo(format!(
            "unsafe or malformed owner/repo segment in '{repo}'"
        )));
    }
    Ok((owner, name))
}

fn validate_base_url(raw: &str) -> Result<String, CensusError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(CensusError::InvalidBaseUrl("empty URL".to_string()));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CensusError::InvalidBaseUrl(
            "base URL must not contain whitespace or control characters".to_string(),
        ));
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(CensusError::InvalidBaseUrl(
            "base URL must not contain query parameters or fragments".to_string(),
        ));
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| {
            CensusError::InvalidBaseUrl("base URL must use http:// or https://".to_string())
        })?;
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(CensusError::InvalidBaseUrl("missing host".to_string()));
    }
    if authority.contains('@') {
        return Err(CensusError::InvalidBaseUrl(
            "base URL must not embed credentials".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn is_valid_iso8601(raw: &str) -> bool {
    let s = raw.trim();
    let bytes = s.as_bytes();
    // Minimum: YYYY-MM-DDTHH:MM:SSZ (20 bytes)
    if bytes.len() < 20 {
        return false;
    }
    let parse_digits = |slice: &[u8]| -> Option<u32> {
        let mut val = 0u32;
        for &b in slice {
            if !b.is_ascii_digit() {
                return None;
            }
            val = val.checked_mul(10)?.checked_add((b - b'0') as u32)?;
        }
        Some(val)
    };
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return false;
    }
    let (Some(year), Some(month), Some(day), Some(hour), Some(min), Some(sec)) = (
        parse_digits(&bytes[0..4]),
        parse_digits(&bytes[5..7]),
        parse_digits(&bytes[8..10]),
        parse_digits(&bytes[11..13]),
        parse_digits(&bytes[14..16]),
        parse_digits(&bytes[17..19]),
    ) else {
        return false;
    };
    if !(1..=12).contains(&month) || hour > 23 || min > 59 || sec > 60 {
        return false;
    }
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if day < 1 || day > max_day {
        return false;
    }
    let mut rest = &bytes[19..];
    if rest.starts_with(b".") {
        rest = &rest[1..];
        let frac_len = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        if frac_len == 0 {
            return false;
        }
        rest = &rest[frac_len..];
    }
    match rest {
        [b'Z'] | [b'z'] => true,
        [b'+' | b'-', oh1, oh2, b':', om1, om2] => {
            let Some(oh) = parse_digits(&[*oh1, *oh2]) else {
                return false;
            };
            let Some(om) = parse_digits(&[*om1, *om2]) else {
                return false;
            };
            oh <= 23 && om <= 59
        }
        _ => false,
    }
}

/// Fail-closed freshness rule matching IC-1.
///
/// Marks the snapshot stale if the server reported `stale: true`, if
/// `generated_at` is missing/blank/unparseable as ISO-8601, if
/// `age_seconds > stale_after_seconds`, or if the server omitted an explicit
/// `stale: false`.
pub fn resolve_stale(
    server_stale: Option<bool>,
    generated_at: Option<&str>,
    age_seconds: Option<u64>,
    stale_after_seconds: Option<u64>,
) -> bool {
    if server_stale == Some(true) {
        return true;
    }
    if generated_at.is_none_or(|s| !is_valid_iso8601(s)) {
        return true;
    }
    if let (Some(age), Some(limit)) = (age_seconds, stale_after_seconds)
        && age > limit
    {
        return true;
    }
    match server_stale {
        Some(false) => false,
        _ => true,
    }
}

/// RFC 3986 percent-encoding for query parameter values.
fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(hex_upper(byte >> 4));
            out.push(hex_upper(byte & 0x0f));
        }
    }
    out
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

fn opt_string(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn opt_u64(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(|val| match val {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f as u64)
        }),
        _ => None,
    })
}

fn parse_next_cursor(v: &Value) -> Option<String> {
    v.get("next_cursor")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_status(doc: &Value, requested_repo: &str) -> Result<ReplicaStatus, CensusError> {
    if doc.get("ok").and_then(Value::as_bool) == Some(false) {
        let code = opt_string(doc, "error");
        let msg = code
            .clone()
            .unwrap_or_else(|| "replica returned ok=false".to_string());
        return Err(CensusError::InvalidJson(msg));
    }
    let generated_at = opt_string(doc, "generated_at");
    let age_seconds = opt_u64(doc, "age_seconds");
    let stale_after_seconds = opt_u64(doc, "stale_after_seconds");
    let server_stale = doc.get("stale").and_then(Value::as_bool);
    let stale = resolve_stale(
        server_stale,
        generated_at.as_deref(),
        age_seconds,
        stale_after_seconds,
    );
    Ok(ReplicaStatus {
        repo: opt_string(doc, "repo").unwrap_or_else(|| requested_repo.to_string()),
        read_only: doc
            .get("read_only")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        offline_mode: doc
            .get("offline_mode")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        stale,
        age_seconds,
        stale_after_seconds,
        generation_id: opt_string(doc, "generation_id"),
        head_ref: opt_string(doc, "head_ref"),
        head: opt_string(doc, "head"),
        generated_at,
        refs_count: opt_u64(doc, "refs_count"),
        heads_count: opt_u64(doc, "heads_count"),
        tags_count: opt_u64(doc, "tags_count"),
        pull_refs_count: opt_u64(doc, "pull_refs_count"),
        tombstones_count: opt_u64(doc, "tombstones_count"),
        pack_bytes: opt_u64(doc, "pack_bytes"),
        incremental: doc.get("incremental").and_then(Value::as_bool),
        source_provenance: opt_string(doc, "source_provenance"),
    })
}

fn parse_refs_page(doc: &Value, requested_repo: &str) -> Result<RefsPage, CensusError> {
    let items = doc
        .get("refs")
        .and_then(Value::as_array)
        .ok_or_else(|| CensusError::InvalidJson("missing 'refs' array".to_string()))?;
    let mut refs = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CensusError::InvalidJson("ref entry missing 'name'".to_string()))?
            .to_string();
        let oid = item
            .get("oid")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CensusError::InvalidJson("ref entry missing 'oid'".to_string()))?
            .to_string();
        let kind = RefKind::from_api(item.get("kind").and_then(Value::as_str), &name);
        refs.push(RefEntry { name, oid, kind });
    }
    let generated_at = opt_string(doc, "generated_at");
    let stale = resolve_stale(
        doc.get("stale").and_then(Value::as_bool),
        generated_at.as_deref(),
        None,
        None,
    );
    Ok(RefsPage {
        repo: opt_string(doc, "repo").unwrap_or_else(|| requested_repo.to_string()),
        generation_id: opt_string(doc, "generation_id"),
        generated_at,
        stale,
        refs,
        next_cursor: parse_next_cursor(doc),
    })
}

fn parse_pulls_page(doc: &Value, requested_repo: &str) -> Result<PullsPage, CensusError> {
    let items = doc
        .get("pulls")
        .and_then(Value::as_array)
        .ok_or_else(|| CensusError::InvalidJson("missing 'pulls' array".to_string()))?;
    let mut pulls = Vec::with_capacity(items.len());
    for item in items {
        let number = item
            .get("number")
            .and_then(Value::as_u64)
            .ok_or_else(|| CensusError::InvalidJson("pull entry missing 'number'".to_string()))?;
        let labels = item
            .get("labels")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        pulls.push(PullSummary {
            number,
            title: opt_string(item, "title").unwrap_or_default(),
            state: opt_string(item, "state").unwrap_or_else(|| "unknown".to_string()),
            draft: item.get("draft").and_then(Value::as_bool).unwrap_or(false),
            merged: item.get("merged").and_then(Value::as_bool).unwrap_or(false),
            merged_at: opt_string(item, "merged_at"),
            head_ref: opt_string(item, "head_ref"),
            head_sha: opt_string(item, "head_sha"),
            head_repo: opt_string(item, "head_repo"),
            is_fork: item
                .get("is_fork")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            base_ref: opt_string(item, "base_ref"),
            labels,
            author: opt_string(item, "author"),
            html_url: opt_string(item, "html_url"),
            gh_updated_at: opt_string(item, "gh_updated_at"),
        });
    }
    let generated_at = opt_string(doc, "generated_at");
    let source = PullsSource::from_api(doc.get("source").and_then(Value::as_str));
    let stale = if source == PullsSource::Unavailable {
        true
    } else {
        resolve_stale(
            doc.get("stale").and_then(Value::as_bool),
            generated_at.as_deref(),
            None,
            None,
        )
    };
    Ok(PullsPage {
        repo: opt_string(doc, "repo").unwrap_or_else(|| requested_repo.to_string()),
        generated_at,
        stale,
        source,
        pulls,
        next_cursor: parse_next_cursor(doc),
    })
}

/// Typed read-only HTTP client for `fleet-git-rehost` (`git.security.cab`).
#[derive(Clone)]
pub struct RehostCensusClient {
    base_url: String,
    agent: ureq::Agent,
    timeout: Duration,
    max_pages: usize,
}

impl fmt::Debug for RehostCensusClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RehostCensusClient")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("max_pages", &self.max_pages)
            .finish()
    }
}

impl Default for RehostCensusClient {
    fn default() -> Self {
        Self::new(DEFAULT_REHOST_BASE_URL).expect("default rehost URL is valid")
    }
}

impl RehostCensusClient {
    /// Construct a client targeting `base_url` (e.g. `https://git.security.cab`
    /// or a local mock server URL `http://127.0.0.1:<port>`).
    pub fn new(base_url: impl Into<String>) -> Result<Self, CensusError> {
        Self::with_timeout(base_url, DEFAULT_TIMEOUT)
    }

    /// Construct a client with an explicit per-request timeout.
    pub fn with_timeout(
        base_url: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, CensusError> {
        let base_url = validate_base_url(&base_url.into())?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(timeout))
            .http_status_as_error(false)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        Ok(Self {
            base_url,
            agent,
            timeout,
            max_pages: DEFAULT_MAX_PAGES,
        })
    }

    /// Override the maximum number of pages fetched by paginated helpers.
    pub fn with_max_pages(mut self, max_pages: usize) -> Self {
        self.max_pages = max_pages.max(1);
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn get_json(&self, url: &str) -> Result<Value, CensusError> {
        let mut response = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(self.timeout))
            .build()
            .header("Accept", "application/json")
            .call()
            .map_err(|e| CensusError::Transport(e.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| CensusError::Transport(format!("reply unreadable: {e}")))?;
        if !(200..300).contains(&status) {
            let parsed = serde_json::from_str::<Value>(&body).ok();
            let code = parsed.as_ref().and_then(|v| opt_string(v, "error"));
            let message = code
                .clone()
                .unwrap_or_else(|| body.lines().next().unwrap_or("").trim().to_string());
            return Err(CensusError::Http {
                status,
                code,
                message,
            });
        }
        serde_json::from_str::<Value>(&body).map_err(|e| CensusError::InvalidJson(e.to_string()))
    }

    /// Fetch `GET /api/v1/<owner>/<repo>/status`.
    pub fn fetch_status(&self, repo: &str) -> Result<ReplicaStatus, CensusError> {
        let (owner, name) = validate_repo(repo)?;
        let url = format!("{}/api/v1/{owner}/{name}/status", self.base_url);
        let doc = self.get_json(&url)?;
        parse_status(&doc, repo)
    }

    /// Fetch replica status, returning an explicit offline/unavailable report
    /// on `503`, `404`, timeout, unreachable mirror, or malformed responses.
    /// Invalid `owner/repo` input still returns `Err(CensusError::InvalidRepo)`.
    pub fn fetch_status_or_offline(&self, repo: &str) -> Result<ReplicaReport, CensusError> {
        validate_repo(repo)?;
        match self.fetch_status(repo) {
            Ok(status) => {
                let source = status.census_source();
                Ok(ReplicaReport {
                    repo: status.repo.clone(),
                    source,
                    read_only: status.read_only,
                    offline_mode: status.offline_mode,
                    stale: status.stale,
                    status: Some(status),
                    error: None,
                })
            }
            Err(err) => Ok(ReplicaReport {
                repo: repo.to_string(),
                source: CensusSource::Unavailable,
                read_only: true,
                offline_mode: true,
                stale: true,
                status: None,
                error: Some(err.to_string()),
            }),
        }
    }

    /// Fetch one page of `GET /api/v1/<owner>/<repo>/refs`.
    pub fn fetch_refs_page(
        &self,
        repo: &str,
        prefix: Option<&str>,
        cursor: Option<&str>,
        limit: u16,
    ) -> Result<RefsPage, CensusError> {
        let (owner, name) = validate_repo(repo)?;
        let bounded_limit = limit.clamp(1, MAX_REFS_LIMIT);
        let mut url = format!(
            "{}/api/v1/{owner}/{name}/refs?limit={bounded_limit}",
            self.base_url
        );
        if let Some(prefix) = prefix.filter(|p| !p.is_empty()) {
            url.push_str("&prefix=");
            url.push_str(&encode_query_component(prefix));
        }
        if let Some(cursor) = cursor.filter(|c| !c.is_empty()) {
            url.push_str("&cursor=");
            url.push_str(&encode_query_component(cursor));
        }
        let doc = self.get_json(&url)?;
        parse_refs_page(&doc, repo)
    }

    /// Fetch all pages of `/api/v1/<owner>/<repo>/refs` with bounded page
    /// cap and cyclic-cursor protection.
    pub fn fetch_refs(
        &self,
        repo: &str,
        prefix: Option<&str>,
        limit: u16,
    ) -> Result<RefsCensus, CensusError> {
        validate_repo(repo)?;
        let mut refs = Vec::new();
        let mut seen_cursors = BTreeSet::new();
        let mut cursor: Option<String> = None;
        let mut generation_id = None;
        let mut generated_at = None;
        let mut stale = false;
        let mut pages_fetched = 0usize;
        let mut resolved_repo = repo.to_string();

        loop {
            if pages_fetched >= self.max_pages {
                return Err(CensusError::PaginationLimitExceeded {
                    max_pages: self.max_pages,
                });
            }
            let page = self.fetch_refs_page(repo, prefix, cursor.as_deref(), limit)?;
            pages_fetched += 1;
            if pages_fetched == 1 {
                resolved_repo = page.repo;
                generation_id = page.generation_id;
                generated_at = page.generated_at;
            }
            stale |= page.stale;
            refs.extend(page.refs);
            match page.next_cursor {
                None => break,
                Some(next) => {
                    if !seen_cursors.insert(next.clone())
                        || cursor.as_deref() == Some(next.as_str())
                    {
                        return Err(CensusError::CyclicCursor { cursor: next });
                    }
                    cursor = Some(next);
                }
            }
        }

        let source = CensusSource::RehostMirror {
            stale,
            generated_at: generated_at.clone(),
        };
        Ok(RefsCensus {
            repo: resolved_repo,
            generation_id,
            generated_at,
            stale,
            source,
            pages_fetched,
            refs,
        })
    }

    /// Fetch one page of `GET /api/v1/<owner>/<repo>/pulls`.
    pub fn fetch_pulls_page(
        &self,
        repo: &str,
        state: PullState,
        cursor: Option<&str>,
        limit: u16,
    ) -> Result<PullsPage, CensusError> {
        let (owner, name) = validate_repo(repo)?;
        let bounded_limit = limit.clamp(1, MAX_PULLS_LIMIT);
        let mut url = format!(
            "{}/api/v1/{owner}/{name}/pulls?state={}&limit={bounded_limit}",
            self.base_url,
            encode_query_component(state.as_str())
        );
        if let Some(cursor) = cursor.filter(|c| !c.is_empty()) {
            url.push_str("&cursor=");
            url.push_str(&encode_query_component(cursor));
        }
        let doc = self.get_json(&url)?;
        parse_pulls_page(&doc, repo)
    }

    /// Fetch all pages of `/api/v1/<owner>/<repo>/pulls` with bounded page
    /// cap and cyclic-cursor protection.
    pub fn fetch_pulls(
        &self,
        repo: &str,
        state: PullState,
        limit: u16,
    ) -> Result<PullsCensus, CensusError> {
        validate_repo(repo)?;
        let mut pulls = Vec::new();
        let mut seen_cursors = BTreeSet::new();
        let mut cursor: Option<String> = None;
        let mut generated_at = None;
        let mut pulls_source = PullsSource::PullsManifest;
        let mut stale = false;
        let mut pages_fetched = 0usize;
        let mut resolved_repo = repo.to_string();

        loop {
            if pages_fetched >= self.max_pages {
                return Err(CensusError::PaginationLimitExceeded {
                    max_pages: self.max_pages,
                });
            }
            let page = self.fetch_pulls_page(repo, state, cursor.as_deref(), limit)?;
            pages_fetched += 1;
            if pages_fetched == 1 {
                resolved_repo = page.repo;
                generated_at = page.generated_at;
                pulls_source = page.source;
            } else if page.source == PullsSource::Unavailable {
                pulls_source = PullsSource::Unavailable;
            }
            stale |= page.stale;
            pulls.extend(page.pulls);
            match page.next_cursor {
                None => break,
                Some(next) => {
                    if !seen_cursors.insert(next.clone())
                        || cursor.as_deref() == Some(next.as_str())
                    {
                        return Err(CensusError::CyclicCursor { cursor: next });
                    }
                    cursor = Some(next);
                }
            }
        }

        let source = if pulls_source == PullsSource::Unavailable {
            CensusSource::Unavailable
        } else {
            CensusSource::RehostMirror {
                stale,
                generated_at: generated_at.clone(),
            }
        };
        Ok(PullsCensus {
            repo: resolved_repo,
            generated_at,
            stale,
            source,
            pulls_source,
            pages_fetched,
            pulls,
        })
    }
}

#[cfg(test)]
mod tests {
    //! Oracles:
    //! - IC-1 JSON contract in `PROJECT.md` § IC-1 (exact status/refs/pulls schemas & staleness rule).
    //! - Repo validation invariant: only clean `owner/repo` with safe ASCII segments passes;
    //!   traversal (`..`, `.`), slashes, whitespace, control chars, and encoded separators are refused.
    //! - Pagination invariant: acyclic cursor chains terminate returning all entries in order;
    //!   repeated/cyclic cursors or exceeding `max_pages` always fail explicitly instead of looping.
    //! - Offline/fail-closed invariant: `503`, `404`, unreachable hosts, and malformed JSON yield
    //!   `CensusSource::Unavailable` with `offline_mode = true`, `read_only = true`, `stale = true`.

    use super::*;
    use proptest::prelude::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    struct MockServer {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl MockServer {
        fn start<F>(expected: usize, handler: F) -> Self
        where
            F: Fn(usize, &str) -> (u16, &'static str, String) + Send + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
            let addr = listener.local_addr().expect("local addr");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let req_log = Arc::clone(&requests);
            let handle = thread::spawn(move || {
                for idx in 0..expected {
                    let (mut stream, _) = listener.accept().expect("accept");
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let path = raw
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    req_log.lock().unwrap().push(path.clone());
                    let (status, reason, body) = handler(idx, &path);
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
            });
            Self {
                url: format!("http://{addr}"),
                requests,
                handle: Some(handle),
            }
        }

        fn recorded_requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    #[test]
    fn parses_ic1_status_and_reports_fresh_mirror_source() {
        // Oracle: IC-1 GET /api/v1/<owner>/<repo>/status schema & fields.
        let body = json!({
            "ok": true,
            "repo": "developing-today/code",
            "read_only": true,
            "offline_mode": false,
            "generation_id": "gen-2026-12-26-01",
            "head_ref": "refs/heads/main",
            "head": "e83bd713d9dbf8ac845e036aab6a559e73cc5c53",
            "generated_at": "2026-12-26T04:00:00Z",
            "age_seconds": 120,
            "stale_after_seconds": 3600,
            "stale": false,
            "refs_count": 319,
            "heads_count": 223,
            "tags_count": 102,
            "pull_refs_count": 4,
            "tombstones_count": 1,
            "source_provenance": "github-hosted-sync",
            "pack_bytes": 123456,
            "incremental": true
        })
        .to_string();
        let server = MockServer::start(1, move |_, _| (200, "OK", body.clone()));
        let client = RehostCensusClient::new(&server.url).unwrap();

        let report = client
            .fetch_status_or_offline("developing-today/code")
            .unwrap();
        assert_eq!(
            server.recorded_requests(),
            vec!["/api/v1/developing-today/code/status"]
        );
        assert_eq!(
            report.source,
            CensusSource::RehostMirror {
                stale: false,
                generated_at: Some("2026-12-26T04:00:00Z".to_string()),
            }
        );
        assert!(report.read_only);
        assert!(!report.offline_mode);
        assert!(!report.stale);
        let status = report.status.unwrap();
        assert_eq!(status.generation_id.as_deref(), Some("gen-2026-12-26-01"));
        assert_eq!(status.age_seconds, Some(120));
        assert_eq!(status.stale_after_seconds, Some(3600));
        assert_eq!(status.refs_count, Some(319));
        assert_eq!(status.heads_count, Some(223));
        assert_eq!(status.tags_count, Some(102));
        assert_eq!(status.pull_refs_count, Some(4));
        assert_eq!(status.tombstones_count, Some(1));
        assert_eq!(status.pack_bytes, Some(123456));
        assert_eq!(status.incremental, Some(true));
        assert_eq!(
            status.source_provenance.as_deref(),
            Some("github-hosted-sync")
        );
    }

    #[test]
    fn status_503_and_malformed_json_fall_back_to_offline_unavailable() {
        // Oracle: IC-1 manifest_unavailable (503) & fail-closed offline semantics.
        let server = MockServer::start(2, |idx, _| match idx {
            0 => (
                503,
                "Service Unavailable",
                json!({
                    "ok": false,
                    "error": "manifest_unavailable",
                    "stale": true,
                    "read_only": true
                })
                .to_string(),
            ),
            _ => (200, "OK", "{not valid json".to_string()),
        });
        let client = RehostCensusClient::new(&server.url).unwrap();

        let r503 = client
            .fetch_status_or_offline("developing-today/code")
            .unwrap();
        assert_eq!(r503.source, CensusSource::Unavailable);
        assert!(r503.offline_mode);
        assert!(r503.read_only);
        assert!(r503.stale);
        assert!(r503.status.is_none());
        assert!(
            r503.error
                .as_deref()
                .unwrap()
                .contains("manifest_unavailable"),
            "{r503:?}"
        );

        let rbad = client
            .fetch_status_or_offline("developing-today/code")
            .unwrap();
        assert_eq!(rbad.source, CensusSource::Unavailable);
        assert!(rbad.offline_mode);
        assert!(rbad.read_only);
        assert!(rbad.stale);
        assert!(rbad.status.is_none());
    }

    #[test]
    fn unreachable_mirror_returns_offline_report_without_panicking() {
        // Oracle: fail-closed offline fallback when TCP connection is refused.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);

        let client =
            RehostCensusClient::with_timeout(format!("http://{addr}"), Duration::from_secs(2))
                .unwrap();
        let report = client
            .fetch_status_or_offline("developing-today/code")
            .unwrap();
        assert_eq!(report.source, CensusSource::Unavailable);
        assert!(report.offline_mode);
        assert!(report.read_only);
        assert!(report.stale);
        assert!(report.error.is_some());
    }

    #[test]
    fn paginates_refs_and_pulls_and_clamps_limits() {
        // Oracle: IC-1 paginated /refs (max 500) and /pulls (max 100) contract.
        let server = MockServer::start(4, |idx, _| match idx {
            0 => (
                200,
                "OK",
                json!({
                    "ok": true,
                    "repo": "developing-today/code",
                    "generation_id": "g1",
                    "generated_at": "2026-12-26T04:00:00Z",
                    "stale": false,
                    "refs": [
                        {"name": "refs/heads/main", "oid": "aaa", "kind": "head"}
                    ],
                    "next_cursor": "c 2/next"
                })
                .to_string(),
            ),
            1 => (
                200,
                "OK",
                json!({
                    "ok": true,
                    "repo": "developing-today/code",
                    "generation_id": "g1",
                    "generated_at": "2026-12-26T04:00:00Z",
                    "stale": true,
                    "refs": [
                        {"name": "refs/pull/42/head", "oid": "bbb", "kind": "pull"}
                    ],
                    "next_cursor": null
                })
                .to_string(),
            ),
            2 => (
                200,
                "OK",
                json!({
                    "ok": true,
                    "repo": "developing-today/code",
                    "generated_at": "2026-12-26T04:00:00Z",
                    "stale": false,
                    "source": "pulls_manifest",
                    "pulls": [
                        {
                            "number": 42,
                            "title": "Add sync",
                            "state": "open",
                            "draft": false,
                            "merged": false,
                            "head_ref": "feat/sync",
                            "head_sha": "bbb",
                            "head_repo": "developing-today/code",
                            "is_fork": false,
                            "base_ref": "main",
                            "labels": ["roadmap/fleet-health"],
                            "author": "bot"
                        }
                    ],
                    "next_cursor": "p2"
                })
                .to_string(),
            ),
            _ => (
                200,
                "OK",
                json!({
                    "ok": true,
                    "repo": "developing-today/code",
                    "generated_at": "2026-12-26T04:00:00Z",
                    "stale": false,
                    "source": "pulls_manifest",
                    "pulls": [
                        {"number": 43, "title": "Second", "state": "open", "is_fork": true}
                    ],
                    "next_cursor": null
                })
                .to_string(),
            ),
        });
        let client = RehostCensusClient::new(&server.url).unwrap();

        let refs = client
            .fetch_refs("developing-today/code", Some("refs/heads/"), 999)
            .unwrap();
        assert_eq!(refs.pages_fetched, 2);
        assert!(refs.stale, "staleness on any page must mark census stale");
        assert_eq!(refs.refs.len(), 2);
        assert_eq!(refs.refs[0].kind, RefKind::Head);
        assert_eq!(refs.refs[1].kind, RefKind::Pull);

        let pulls = client
            .fetch_pulls("developing-today/code", PullState::Open, 999)
            .unwrap();
        assert_eq!(pulls.pages_fetched, 2);
        assert!(!pulls.stale);
        assert_eq!(pulls.pulls_source, PullsSource::PullsManifest);
        assert_eq!(pulls.pulls.len(), 2);
        assert_eq!(pulls.pulls[0].number, 42);
        assert_eq!(pulls.pulls[1].is_fork, true);

        let reqs = server.recorded_requests();
        assert_eq!(
            reqs[0],
            "/api/v1/developing-today/code/refs?limit=500&prefix=refs%2Fheads%2F"
        );
        assert_eq!(
            reqs[1],
            "/api/v1/developing-today/code/refs?limit=500&prefix=refs%2Fheads%2F&cursor=c%202%2Fnext"
        );
        assert_eq!(
            reqs[2],
            "/api/v1/developing-today/code/pulls?state=open&limit=100"
        );
        assert_eq!(
            reqs[3],
            "/api/v1/developing-today/code/pulls?state=open&limit=100&cursor=p2"
        );
    }

    #[test]
    fn cyclic_cursor_and_page_cap_terminate_with_error() {
        // Oracle: pagination invariant — repeated cursor and page cap never loop infinitely.
        let cyclic = MockServer::start(2, |_, _| {
            (
                200,
                "OK",
                json!({
                    "ok": true,
                    "repo": "developing-today/code",
                    "generated_at": "2026-12-26T04:00:00Z",
                    "stale": false,
                    "refs": [{"name": "refs/heads/a", "oid": "1", "kind": "head"}],
                    "next_cursor": "loop-me"
                })
                .to_string(),
            )
        });
        let err = RehostCensusClient::new(&cyclic.url)
            .unwrap()
            .fetch_refs("developing-today/code", None, 10)
            .unwrap_err();
        assert_eq!(
            err,
            CensusError::CyclicCursor {
                cursor: "loop-me".to_string()
            }
        );

        let capped = MockServer::start(2, |idx, _| {
            (
                200,
                "OK",
                json!({
                    "ok": true,
                    "repo": "developing-today/code",
                    "generated_at": "2026-12-26T04:00:00Z",
                    "stale": false,
                    "refs": [],
                    "next_cursor": format!("c{idx}")
                })
                .to_string(),
            )
        });
        let err = RehostCensusClient::new(&capped.url)
            .unwrap()
            .with_max_pages(2)
            .fetch_refs("developing-today/code", None, 10)
            .unwrap_err();
        assert_eq!(err, CensusError::PaginationLimitExceeded { max_pages: 2 });
    }

    #[test]
    fn rejects_traversal_and_malformed_repos_and_credentialed_base_urls() {
        // Oracle: repo validation invariant — path traversal and unsafe chars are always refused.
        for bad in [
            "",
            "code",
            "../code",
            "owner/../code",
            "owner/..",
            "./code",
            "owner/./code",
            "owner/repo/extra",
            "/owner/repo",
            "owner/repo/",
            "owner/repo?x=1",
            "owner/repo#frag",
            "owner/%2e%2e",
            "owner/re\\po",
            "owner/repo ",
            "owner/repo\n",
        ] {
            assert!(
                matches!(validate_repo(bad), Err(CensusError::InvalidRepo(_))),
                "expected rejection for {bad:?}"
            );
        }
        assert_eq!(
            validate_repo("developing-today/code").unwrap(),
            ("developing-today", "code")
        );
        assert!(matches!(
            RehostCensusClient::new("https://user:pass@git.security.cab"),
            Err(CensusError::InvalidBaseUrl(_))
        ));
        assert!(matches!(
            RehostCensusClient::new("https://git.security.cab?token=abc"),
            Err(CensusError::InvalidBaseUrl(_))
        ));
    }

    #[test]
    fn resolve_stale_fails_closed_on_unparseable_generated_at() {
        // Oracle: Challenger 2 #10 — unparseable generated_at must fail closed (stale = true).
        for bad in [
            "not-a-timestamp",
            "2026-13-01T00:00:00Z",
            "2026-02-30T00:00:00Z",
            "2026-12-26",
            "2026-12-26T04:00:00",
            "2026-12-26T04:00:00.Z",
            "",
            "   ",
        ] {
            assert!(
                resolve_stale(Some(false), Some(bad), Some(0), Some(300)),
                "expected stale=true for bad timestamp {bad:?}"
            );
        }
        for good in [
            "2026-12-26T04:00:00Z",
            "2026-12-26T04:00:00.123Z",
            "2026-12-26T04:00:00+00:00",
            "2024-02-29T12:34:56-05:00",
        ] {
            assert!(
                !resolve_stale(Some(false), Some(good), Some(0), Some(300)),
                "expected stale=false for valid timestamp {good:?}"
            );
        }
    }

    proptest! {
        #[test]
        fn freshness_boundary_oracle(
            age in 0u64..100_000,
            limit in 0u64..100_000,
            server_stale in any::<Option<bool>>(),
            has_generated_at in any::<bool>(),
        ) {
            // Oracle: IC-1 staleness rule — fresh iff server explicitly says false,
            // generated_at is present, and age <= limit.
            let generated_at = has_generated_at.then_some("2026-12-26T04:00:00Z");
            let actual = resolve_stale(server_stale, generated_at, Some(age), Some(limit));
            let expected_fresh = server_stale == Some(false) && has_generated_at && age <= limit;
            prop_assert_eq!(actual, !expected_fresh);
        }

        #[test]
        fn valid_repo_segments_round_trip(
            owner in "[A-Za-z0-9][A-Za-z0-9_-]{0,20}",
            repo in "[A-Za-z0-9][A-Za-z0-9_-]{0,20}",
        ) {
            // Oracle: any alphanumeric/hyphen/underscore owner & repo pair passes validation unchanged.
            let full = format!("{owner}/{repo}");
            prop_assert_eq!(validate_repo(&full).unwrap(), (owner.as_str(), repo.as_str()));
        }

        #[test]
        fn double_dot_repo_is_always_rejected(
            prefix in "[A-Za-z0-9_-]{0,6}",
            suffix in "[A-Za-z0-9_-]{0,6}",
            in_owner in any::<bool>(),
        ) {
            // Oracle: traversal invariant — any segment containing ".." is rejected.
            let repo = if in_owner {
                format!("{prefix}..{suffix}/safe")
            } else {
                format!("safe/{prefix}..{suffix}")
            };
            prop_assert!(matches!(validate_repo(&repo), Err(CensusError::InvalidRepo(_))));
        }
    }
}
