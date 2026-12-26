//! Level 5 (fetch-impure) declarative fetch policy and response recording (IDEA-0619, refs
//! #22909).
//!
//! A world at purity level 5 may fetch from the network, but only as its manifest declares. The
//! declaration is a list of `[[purity.fetch_allow]]` rules, and this module is the pure check
//! every fetch goes through:
//!
//! - **Exact rules.** A [`FetchAllowRule`] names one host with an optional port, in the
//!   allowlist's exact-match form ([`crate::http_fetch_url::http_fetch_entry_admits`]). It also
//!   names the schemes (`https` by default), the methods (`GET` by default), the path prefixes
//!   (matched on segment boundaries), the largest response body, and an optional freshness TTL.
//! - **SSRF closed.** [`FetchPolicy::admit`] refuses loopback, private, link-local, unique-local,
//!   unspecified, multicast and broadcast addresses, `localhost`, and the `.local`, `.localhost`
//!   and `.internal` names, whatever a rule says. A rule cannot open the host's own network.
//! - **Credentials stripped.** [`strip_credential_headers`] removes every credential-bearing
//!   request header. That is not a rule option: a declared fetch never carries the caller's
//!   secrets.
//! - **Redirects checked per hop.** [`RedirectChain::follow`] resolves each `Location` against
//!   the URL it came from, admits the result under the policy as if it were a new fetch, refuses
//!   an `https` to `http` downgrade, and stops at the hop limit.
//! - **Optional recording.** A [`RecordingStore`] keeps responses by BLAKE3 digest, with an
//!   index from `(method, url)` to the latest [`FetchRecording`]. [`RecordingStore::replay`]
//!   serves a recording only while it is inside its rule's freshness TTL, so an offline replay is
//!   exactly what was fetched and never older than the world allowed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::http_fetch_url::{http_fetch_entry_admits, validate_http_fetch_entry};

/// The most redirect hops one fetch follows.
pub const MAX_REDIRECT_HOPS: usize = 5;

/// Request headers that carry credentials and are always stripped (lowercase).
pub const CREDENTIAL_HEADERS: &[&str] = &[
    "authorization",
    "cookie",
    "proxy-authorization",
    "x-api-key",
    "x-auth-token",
];

/// One `[[purity.fetch_allow]]` rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FetchAllowRule {
    /// The host, optionally with `:port`, in the allowlist's exact-match form.
    pub host: String,
    /// The schemes allowed. Defaults to `https` only.
    #[serde(default = "default_schemes")]
    pub schemes: BTreeSet<String>,
    /// The methods allowed, uppercase. Defaults to `GET` only.
    #[serde(default = "default_methods")]
    pub methods: BTreeSet<String>,
    /// The path prefixes allowed, each starting with `/`. Defaults to the whole host.
    #[serde(default = "default_prefixes")]
    pub path_prefixes: Vec<String>,
    /// The largest response body allowed, in bytes.
    pub max_bytes: u64,
    /// How long a recorded response may be replayed, in milliseconds. `None` means it is never
    /// replayed and every read fetches.
    #[serde(default)]
    pub freshness_ttl_ms: Option<u64>,
}

fn default_schemes() -> BTreeSet<String> {
    BTreeSet::from(["https".to_owned()])
}

fn default_methods() -> BTreeSet<String> {
    BTreeSet::from(["GET".to_owned()])
}

fn default_prefixes() -> Vec<String> {
    vec!["/".to_owned()]
}

/// Why a fetch, a redirect, a response or a policy was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchRefusal {
    /// The policy file is malformed or a rule is invalid.
    Policy(String),
    /// The URL is malformed, not http(s), or carries credentials.
    BadUrl(String),
    /// The URL's host is on the host's own network.
    PrivateAddress(String),
    /// No rule admits this method and URL.
    NotAllowed {
        /// The method.
        method: String,
        /// The URL.
        url: String,
    },
    /// A redirect went from `https` to `http`.
    Downgrade(String),
    /// The redirect chain passed [`MAX_REDIRECT_HOPS`].
    TooManyRedirects,
    /// The response body is larger than the rule allows.
    TooLarge {
        /// The body's size.
        bytes: u64,
        /// The rule's limit.
        max_bytes: u64,
    },
}

impl fmt::Display for FetchRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Policy(why) => write!(f, "fetch policy: {why}"),
            Self::BadUrl(why) => write!(f, "fetch url: {why}"),
            Self::PrivateAddress(host) => write!(f, "fetch to the host network refused: {host}"),
            Self::NotAllowed { method, url } => {
                write!(f, "no fetch_allow rule admits {method} {url}")
            }
            Self::Downgrade(url) => write!(f, "redirect downgrades to http: {url}"),
            Self::TooManyRedirects => write!(f, "more than {MAX_REDIRECT_HOPS} redirects"),
            Self::TooLarge { bytes, max_bytes } => {
                write!(
                    f,
                    "response of {bytes} bytes is over the {max_bytes}-byte limit"
                )
            }
        }
    }
}

impl std::error::Error for FetchRefusal {}

/// The declared fetch rules of one app or world.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FetchPolicy {
    rules: Vec<FetchAllowRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PurityTable {
    #[serde(default)]
    fetch_allow: Vec<FetchAllowRule>,
}

impl FetchPolicy {
    /// A policy of `rules`, each checked.
    ///
    /// # Errors
    ///
    /// [`FetchRefusal::Policy`] naming the first invalid rule.
    pub fn new(rules: Vec<FetchAllowRule>) -> Result<Self, FetchRefusal> {
        let mut checked = Vec::with_capacity(rules.len());
        for mut rule in rules {
            rule.host = validate_http_fetch_entry(&rule.host)
                .map_err(|error| FetchRefusal::Policy(error.to_string()))?;
            if rule.schemes.is_empty() || rule.schemes.iter().any(|s| s != "http" && s != "https") {
                return Err(FetchRefusal::Policy(format!(
                    "{}: schemes must be http or https",
                    rule.host
                )));
            }
            if rule.methods.is_empty()
                || rule
                    .methods
                    .iter()
                    .any(|m| m.is_empty() || !m.bytes().all(|b| b.is_ascii_uppercase()))
            {
                return Err(FetchRefusal::Policy(format!(
                    "{}: methods must be uppercase names",
                    rule.host
                )));
            }
            if rule.path_prefixes.is_empty()
                || rule.path_prefixes.iter().any(|p| !p.starts_with('/'))
            {
                return Err(FetchRefusal::Policy(format!(
                    "{}: path prefixes must start with /",
                    rule.host
                )));
            }
            checked.push(rule);
        }
        Ok(Self { rules: checked })
    }

    /// Reads the `purity` table of a manifest: `[[purity.fetch_allow]]` rules.
    ///
    /// # Errors
    ///
    /// [`FetchRefusal::Policy`] for bad TOML, an unknown key, or an invalid rule.
    pub fn from_manifest_toml(text: &str) -> Result<Self, FetchRefusal> {
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| FetchRefusal::Policy(error.to_string()))?;
        let Some(purity) = table.get("purity") else {
            return Ok(Self::default());
        };
        let purity: PurityTable = purity
            .clone()
            .try_into()
            .map_err(|error: toml::de::Error| FetchRefusal::Policy(error.to_string()))?;
        Self::new(purity.fetch_allow)
    }

    /// The rules.
    #[must_use]
    pub fn rules(&self) -> &[FetchAllowRule] {
        &self.rules
    }

    /// The rule that admits `method` on `url`.
    ///
    /// # Errors
    ///
    /// [`FetchRefusal::BadUrl`], [`FetchRefusal::PrivateAddress`] or
    /// [`FetchRefusal::NotAllowed`].
    pub fn admit(&self, method: &str, url: &str) -> Result<&FetchAllowRule, FetchRefusal> {
        let parsed =
            url::Url::parse(url).map_err(|error| FetchRefusal::BadUrl(error.to_string()))?;
        crate::http_fetch_url::validate_http_fetch_url(url)
            .map_err(|error| FetchRefusal::BadUrl(error.to_string()))?;
        let host = parsed
            .host()
            .ok_or_else(|| FetchRefusal::BadUrl("no host".to_owned()))?;
        if is_host_network(&host) {
            return Err(FetchRefusal::PrivateAddress(host.to_string()));
        }
        self.rules
            .iter()
            .find(|rule| {
                rule.schemes.contains(parsed.scheme())
                    && rule.methods.contains(method)
                    && http_fetch_entry_admits(&rule.host, url)
                    && rule
                        .path_prefixes
                        .iter()
                        .any(|prefix| path_within(parsed.path(), prefix))
            })
            .ok_or_else(|| FetchRefusal::NotAllowed {
                method: method.to_owned(),
                url: url.to_owned(),
            })
    }
}

/// Whether `path` is `prefix` or below it, on a segment boundary.
fn path_within(path: &str, prefix: &str) -> bool {
    if prefix == "/" {
        return true;
    }
    let prefix = prefix.trim_end_matches('/');
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether a URL host names the host's own network.
fn is_host_network(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            name == "localhost"
                || [".localhost", ".local", ".internal"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
        }
        url::Host::Ipv4(address) => ipv4_is_host_network(*address),
        url::Host::Ipv6(address) => ipv6_is_host_network(*address),
    }
}

fn ipv4_is_host_network(address: Ipv4Addr) -> bool {
    let [a, b, ..] = address.octets();
    address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_broadcast()
        || a == 0
        // Shared address space (RFC 6598) and benchmarking (RFC 2544).
        || (a == 100 && (64..128).contains(&b))
        || (a == 198 && (b == 18 || b == 19))
}

fn ipv6_is_host_network(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return ipv4_is_host_network(mapped);
    }
    let first = address.segments()[0];
    address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        // Unique local fc00::/7 and link-local fe80::/10.
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
}

/// Whether an IP address is on the host's own network, for a resolver to check each address a
/// name resolves to before connecting (the DNS-rebinding half of the SSRF check).
#[must_use]
pub fn resolved_address_is_host_network(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => ipv4_is_host_network(v4),
        IpAddr::V6(v6) => ipv6_is_host_network(v6),
    }
}

/// Removes every credential-bearing header, matching names without regard to case. Returns the
/// names removed, lowercase, in the order found.
pub fn strip_credential_headers(headers: &mut Vec<(String, String)>) -> Vec<String> {
    let mut removed = Vec::new();
    headers.retain(|(name, _)| {
        let lower = name.to_ascii_lowercase();
        if CREDENTIAL_HEADERS.contains(&lower.as_str()) {
            removed.push(lower);
            false
        } else {
            true
        }
    });
    removed
}

/// Checks a response body's size against the rule that admitted the fetch.
///
/// # Errors
///
/// [`FetchRefusal::TooLarge`] when it is over the rule's `max_bytes`.
pub const fn check_response_size(rule: &FetchAllowRule, bytes: u64) -> Result<(), FetchRefusal> {
    if bytes > rule.max_bytes {
        Err(FetchRefusal::TooLarge {
            bytes,
            max_bytes: rule.max_bytes,
        })
    } else {
        Ok(())
    }
}

/// One fetch's redirect chain, admitted hop by hop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectChain {
    method: String,
    current: String,
    hops: usize,
}

impl RedirectChain {
    /// Starts a chain at `url`, which `policy` must admit for `method`.
    ///
    /// # Errors
    ///
    /// The refusal [`FetchPolicy::admit`] gives for the first URL.
    pub fn start(policy: &FetchPolicy, method: &str, url: &str) -> Result<Self, FetchRefusal> {
        policy.admit(method, url)?;
        Ok(Self {
            method: method.to_owned(),
            current: url.to_owned(),
            hops: 0,
        })
    }

    /// The URL the chain is at.
    #[must_use]
    pub fn current(&self) -> &str {
        &self.current
    }

    /// How many redirects were followed.
    #[must_use]
    pub const fn hops(&self) -> usize {
        self.hops
    }

    /// Follows a `Location` header: resolves it against the current URL and admits the result
    /// as a new fetch. Returns the rule that admits it.
    ///
    /// # Errors
    ///
    /// [`FetchRefusal::TooManyRedirects`], [`FetchRefusal::Downgrade`], or the policy's refusal
    /// of the new URL.
    pub fn follow<'p>(
        &mut self,
        policy: &'p FetchPolicy,
        location: &str,
    ) -> Result<&'p FetchAllowRule, FetchRefusal> {
        if self.hops >= MAX_REDIRECT_HOPS {
            return Err(FetchRefusal::TooManyRedirects);
        }
        let base = url::Url::parse(&self.current)
            .map_err(|error| FetchRefusal::BadUrl(error.to_string()))?;
        let next = base
            .join(location)
            .map_err(|error| FetchRefusal::BadUrl(format!("redirect: {error}")))?;
        if base.scheme() == "https" && next.scheme() == "http" {
            return Err(FetchRefusal::Downgrade(next.to_string()));
        }
        let rule = policy.admit(&self.method, next.as_str())?;
        self.current = next.to_string();
        self.hops += 1;
        Ok(rule)
    }
}

/// One recorded response, addressed by its body's digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FetchRecording {
    /// The method.
    pub method: String,
    /// The final URL, after redirects.
    pub url: String,
    /// The HTTP status.
    pub status: u16,
    /// The BLAKE3 digest of the body, hex.
    pub body_digest: String,
    /// The body's length.
    pub body_len: u64,
    /// When it was fetched, in world-clock milliseconds.
    pub fetched_at_ms: u64,
}

/// Recorded responses for offline replay, content-addressed.
#[derive(Debug, Clone, Default)]
pub struct RecordingStore {
    bodies: BTreeMap<String, Vec<u8>>,
    latest: BTreeMap<(String, String), FetchRecording>,
}

impl RecordingStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a response under `rule`, after checking its size. Identical bodies are stored
    /// once.
    ///
    /// # Errors
    ///
    /// [`FetchRefusal::TooLarge`] when the body is over the rule's limit.
    pub fn record(
        &mut self,
        rule: &FetchAllowRule,
        method: &str,
        url: &str,
        status: u16,
        body: &[u8],
        fetched_at_ms: u64,
    ) -> Result<FetchRecording, FetchRefusal> {
        let body_len = u64::try_from(body.len()).unwrap_or(u64::MAX);
        check_response_size(rule, body_len)?;
        let body_digest = blake3::hash(body).to_hex().to_string();
        self.bodies
            .entry(body_digest.clone())
            .or_insert_with(|| body.to_vec());
        let recording = FetchRecording {
            method: method.to_owned(),
            url: url.to_owned(),
            status,
            body_digest,
            body_len,
            fetched_at_ms,
        };
        self.latest
            .insert((method.to_owned(), url.to_owned()), recording.clone());
        Ok(recording)
    }

    /// The latest recording for `method` on `url` and its body, if `rule` lets it be replayed at
    /// `now_ms`: the rule has a TTL and the recording is inside it.
    #[must_use]
    pub fn replay(
        &self,
        rule: &FetchAllowRule,
        method: &str,
        url: &str,
        now_ms: u64,
    ) -> Option<(&FetchRecording, &[u8])> {
        let ttl = rule.freshness_ttl_ms?;
        let recording = self.latest.get(&(method.to_owned(), url.to_owned()))?;
        let age = now_ms.checked_sub(recording.fetched_at_ms)?;
        if age > ttl {
            return None;
        }
        let body = self.bodies.get(&recording.body_digest)?;
        Some((recording, body.as_slice()))
    }

    /// How many distinct bodies are stored.
    #[must_use]
    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
[purity]
[[purity.fetch_allow]]
host = "API.Example.com"
path_prefixes = ["/v1/weather"]
max_bytes = 1024
freshness_ttl_ms = 60000

[[purity.fetch_allow]]
host = "upload.example.com:8443"
schemes = ["https"]
methods = ["POST"]
max_bytes = 16
"#;

    fn policy() -> FetchPolicy {
        FetchPolicy::from_manifest_toml(MANIFEST).unwrap()
    }

    #[test]
    fn a_rule_admits_only_its_host_scheme_method_and_path() {
        let policy = policy();
        assert_eq!(
            policy.rules()[0].host,
            "api.example.com",
            "the host is canonical"
        );
        let ok = policy
            .admit("GET", "https://api.example.com/v1/weather/today")
            .unwrap();
        assert_eq!(ok.max_bytes, 1024);
        assert!(
            policy
                .admit("GET", "https://api.example.com/v1/weather")
                .is_ok()
        );
        for (method, url) in [
            ("GET", "https://api.example.com/v1/weatherman"),
            ("GET", "https://api.example.com/v2/weather"),
            ("GET", "http://api.example.com/v1/weather"),
            ("POST", "https://api.example.com/v1/weather"),
            ("GET", "https://api.example.com:8443/v1/weather"),
            ("GET", "https://evil.example.com/v1/weather"),
            ("GET", "https://upload.example.com:8443/"),
        ] {
            assert!(
                matches!(
                    policy.admit(method, url),
                    Err(FetchRefusal::NotAllowed { .. })
                ),
                "{method} {url}"
            );
        }
        assert!(
            policy
                .admit("POST", "https://upload.example.com:8443/x")
                .is_ok()
        );
    }

    #[test]
    fn the_host_network_is_refused_whatever_the_rules_say() {
        let open: Vec<FetchAllowRule> = [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "[::1]",
            "[fd00::1]",
            "localhost",
            "db.internal",
            "printer.local",
            "0.0.0.0",
            "100.64.0.1",
        ]
        .iter()
        .map(|host| FetchAllowRule {
            host: (*host).to_owned(),
            schemes: default_schemes(),
            methods: default_methods(),
            path_prefixes: default_prefixes(),
            max_bytes: 1,
            freshness_ttl_ms: None,
        })
        .collect();
        let policy = FetchPolicy::new(open).unwrap();
        for url in [
            "https://127.0.0.1/",
            "https://10.1.2.3/",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/",
            "https://[fd00::1]/",
            "https://[::ffff:127.0.0.1]/",
            "https://localhost/",
            "https://db.internal/",
            "https://printer.local./",
            "https://0.0.0.0/",
            "https://100.64.0.1/",
        ] {
            assert!(
                matches!(
                    policy.admit("GET", url),
                    Err(FetchRefusal::PrivateAddress(_))
                ),
                "{url}"
            );
        }
        assert!(resolved_address_is_host_network(
            "192.168.1.1".parse().unwrap()
        ));
        assert!(!resolved_address_is_host_network(
            "93.184.216.34".parse().unwrap()
        ));
    }

    #[test]
    fn credentials_are_always_stripped() {
        let mut headers = vec![
            ("Accept".to_owned(), "*/*".to_owned()),
            ("Authorization".to_owned(), "Bearer x".to_owned()),
            ("COOKIE".to_owned(), "a=b".to_owned()),
            ("X-Api-Key".to_owned(), "k".to_owned()),
        ];
        let removed = strip_credential_headers(&mut headers);
        assert_eq!(removed, vec!["authorization", "cookie", "x-api-key"]);
        assert_eq!(headers, vec![("Accept".to_owned(), "*/*".to_owned())]);
    }

    #[test]
    fn each_redirect_hop_is_admitted_and_downgrades_and_long_chains_stop() {
        let policy = policy();
        let mut chain =
            RedirectChain::start(&policy, "GET", "https://api.example.com/v1/weather/a").unwrap();
        chain.follow(&policy, "/v1/weather/b").unwrap();
        assert_eq!(chain.current(), "https://api.example.com/v1/weather/b");
        assert!(matches!(
            chain.follow(&policy, "https://evil.example.com/v1/weather"),
            Err(FetchRefusal::NotAllowed { .. })
        ));
        assert!(matches!(
            chain.follow(&policy, "http://api.example.com/v1/weather/c"),
            Err(FetchRefusal::Downgrade(_))
        ));
        assert!(matches!(
            chain.follow(&policy, "https://127.0.0.1/"),
            Err(FetchRefusal::PrivateAddress(_))
        ));
        for _ in 1..MAX_REDIRECT_HOPS {
            chain.follow(&policy, "/v1/weather/again").unwrap();
        }
        assert_eq!(chain.hops(), MAX_REDIRECT_HOPS);
        assert_eq!(
            chain.follow(&policy, "/v1/weather/once-more"),
            Err(FetchRefusal::TooManyRedirects)
        );
    }

    #[test]
    fn recordings_are_content_addressed_size_checked_and_replayed_within_ttl() {
        let policy = policy();
        let weather = &policy.rules()[0];
        let upload = &policy.rules()[1];
        let mut store = RecordingStore::new();
        let url = "https://api.example.com/v1/weather/today";
        let first = store
            .record(weather, "GET", url, 200, b"sunny", 1_000)
            .unwrap();
        store
            .record(
                weather,
                "GET",
                "https://api.example.com/v1/weather/copy",
                200,
                b"sunny",
                1_000,
            )
            .unwrap();
        assert_eq!(store.body_count(), 1, "identical bodies are stored once");
        assert_eq!(
            first.body_digest,
            blake3::hash(b"sunny").to_hex().to_string()
        );

        let (replayed, body) = store.replay(weather, "GET", url, 61_000).unwrap();
        assert_eq!(replayed, &first);
        assert_eq!(body, b"sunny");
        assert!(
            store.replay(weather, "GET", url, 61_001).is_none(),
            "past the TTL"
        );
        assert!(
            store.replay(weather, "GET", url, 999).is_none(),
            "from the future"
        );
        assert!(
            store.replay(upload, "GET", url, 1_000).is_none(),
            "no TTL, no replay"
        );

        assert_eq!(
            store.record(
                upload,
                "POST",
                "https://upload.example.com:8443/x",
                200,
                &[0; 17],
                0
            ),
            Err(FetchRefusal::TooLarge {
                bytes: 17,
                max_bytes: 16
            })
        );
    }

    #[test]
    fn bad_policies_are_refused() {
        for bad in [
            "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\nretry = 3",
            "[purity]\n[[purity.fetch_allow]]\nhost = \"https://a.example\"\nmax_bytes = 1",
            "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\nschemes = [\"ftp\"]",
            "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\nmethods = [\"get\"]",
            "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\npath_prefixes = [\"v1\"]",
            "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"",
        ] {
            assert!(
                matches!(
                    FetchPolicy::from_manifest_toml(bad),
                    Err(FetchRefusal::Policy(_))
                ),
                "{bad}"
            );
        }
        assert_eq!(
            FetchPolicy::from_manifest_toml("").unwrap().rules().len(),
            0
        );
    }

    #[test]
    fn fetch_recording_rejects_unknown_fields() {
        let rec = FetchRecording {
            method: "GET".to_owned(),
            url: "https://a.example/v1/item".to_owned(),
            status: 200,
            body_digest: "00".repeat(32),
            body_len: 42,
            fetched_at_ms: 1_700_000_000_000,
        };
        let mut val = serde_json::to_value(&rec).unwrap();
        assert_eq!(
            serde_json::from_value::<FetchRecording>(val.clone()).unwrap(),
            rec
        );
        val.as_object_mut()
            .unwrap()
            .insert("bypass_policy".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<FetchRecording>(val).is_err());
    }
}
