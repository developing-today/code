//! Endpoint policy for the wider network: which relay servers an endpoint
//! uses, how it finds peers, and how long a dial may take.
//!
//! Every endpoint that talks to the wider network is built with
//! [`public_builder`] and dials with [`connect`], so the relay and lookup
//! policy lives in this one module. Loopback endpoints (to a running
//! `id serve`) and test endpoints do not use it.

use std::{collections::VecDeque, future::Future, net::IpAddr, sync::Arc, time::Duration};

use iroh::{
    EndpointAddr, RelayConfig, RelayMap, RelayUrl, TransportAddr,
    endpoint::{Builder, Connection, Endpoint, RelayMode, presets},
};

/// The owned ID relay, shared by graph transfers and live document sessions.
pub const OPERATOR_RELAY: &str = "https://relay.security.cab";

/// Explicit graph relay mode. No direct transports or public discovery.
pub fn operator_relay_builder() -> Result<Builder, RelayConfigError> {
    let map = build_custom_relay_map(&[OPERATOR_RELAY.to_owned()])?;
    Ok(Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .relay_mode(RelayMode::Custom(map)))
}

/// Which relay servers an endpoint may use.
///
/// `N0` is the default: n0's public relays, which also carry traffic when two
/// peers cannot reach each other directly. `Disabled` uses direct addresses
/// only, as the `--no-relay` flag does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayPolicy {
    /// n0's public relay servers.
    #[default]
    N0,
    /// No relay servers: direct addresses only.
    Disabled,
}

impl RelayPolicy {
    /// Maps the `--no-relay` flag to a policy.
    pub const fn from_no_relay(no_relay: bool) -> Self {
        if no_relay { Self::Disabled } else { Self::N0 }
    }

    /// Promotes a policy into a [`CustomRelayPolicy`] carrying custom
    /// self-hosted or community relay URLs.
    #[must_use]
    pub const fn with_custom_urls(urls: Vec<String>) -> CustomRelayPolicy {
        CustomRelayPolicy::Custom(urls)
    }
}

/// Extended relay selection supporting self-hosted or community encrypted
/// relays alongside [`RelayPolicy`] (`#23029`, `IDEA-0455`).
///
/// [`RelayPolicy`] remains `Copy` for static default configuration; callers
/// configuring custom relay URLs use [`CustomRelayPolicy`] with
/// [`public_builder_with_relays`].
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomRelayPolicy {
    /// n0's public relay servers.
    #[default]
    N0,
    /// No relay servers: direct addresses only.
    Disabled,
    /// Explicit self-hosted or community relay URLs validated fail-closed via
    /// [`validate_relay_urls`].
    Custom(Vec<String>),
}

impl CustomRelayPolicy {
    /// Maps the `--no-relay` flag to a policy.
    #[must_use]
    pub const fn from_no_relay(no_relay: bool) -> Self {
        if no_relay { Self::Disabled } else { Self::N0 }
    }

    /// Constructs a custom relay policy from the given relay URL list.
    #[must_use]
    pub const fn custom(urls: Vec<String>) -> Self {
        Self::Custom(urls)
    }
}

impl From<RelayPolicy> for CustomRelayPolicy {
    fn from(policy: RelayPolicy) -> Self {
        match policy {
            RelayPolicy::N0 => Self::N0,
            RelayPolicy::Disabled => Self::Disabled,
        }
    }
}

/// Fail-closed validation errors for custom relay URLs (`#23029`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelayUrlError {
    /// Custom relay policy supplied an empty URL list.
    #[error("custom relay policy requires at least one relay URL")]
    EmptyList,
    /// Relay URL string was empty.
    #[error("relay URL must not be empty")]
    EmptyUrl,
    /// Relay URL contained ASCII/Unicode whitespace or control characters.
    #[error("relay URL must not contain whitespace or control characters")]
    ContainsWhitespace,
    /// Relay URL contained a `#fragment`, which relays never accept.
    #[error("relay URL must not contain a fragment")]
    ContainsFragment,
    /// Relay URL embedded `user:pass@` credentials in its authority.
    #[error("relay URL must not embed credentials")]
    ContainsCredentials,
    /// Relay URL used a scheme other than `https` or loopback `http`.
    #[error("unsupported relay URL scheme `{scheme}`; use https:// (or http:// on loopback)")]
    UnsupportedScheme {
        /// The rejected scheme prefix.
        scheme: String,
    },
    /// Relay URL used cleartext `http://` to a non-loopback host.
    #[error("cleartext http:// relay URL is only permitted for loopback hosts, got `{host}`")]
    InsecureNonLoopbackHttp {
        /// The rejected non-loopback host.
        host: String,
    },
    /// Relay URL had no host component.
    #[error("relay URL is missing a host")]
    MissingHost,
    /// Relay URL failed `iroh::RelayUrl` parsing.
    #[error("invalid relay URL `{url}`: {reason}")]
    InvalidUrl {
        /// The rejected raw URL.
        url: String,
        /// The underlying parse reason.
        reason: String,
    },
}

/// Errors produced when configuring an endpoint builder with custom relays.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelayConfigError {
    /// One or more relay URLs failed fail-closed validation.
    #[error(transparent)]
    InvalidRelayUrl(#[from] RelayUrlError),
}

/// Returns `true` when `host` is a strict loopback host (`localhost`,
/// `127.0.0.1`, `[::1]`, or `::1`).
#[must_use]
pub fn is_loopback_relay_host(host: &str) -> bool {
    let trimmed = host.trim();
    trimmed.eq_ignore_ascii_case("localhost")
        || trimmed == "127.0.0.1"
        || trimmed == "::1"
        || trimmed == "[::1]"
}

/// Validates a single self-hosted/community relay URL fail-closed.
///
/// Accepts ONLY:
/// - `https://` URLs with a valid host and no embedded credentials, fragments,
///   or whitespace/control characters; OR
/// - cleartext `http://` URLs strictly targeting a loopback host (`localhost`,
///   `127.0.0.1`, `[::1]`).
pub fn validate_relay_url(raw: &str) -> Result<RelayUrl, RelayUrlError> {
    if raw.is_empty() {
        return Err(RelayUrlError::EmptyUrl);
    }
    if raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(RelayUrlError::ContainsWhitespace);
    }
    if raw.contains('#') {
        return Err(RelayUrlError::ContainsFragment);
    }
    let Some((scheme, rest)) = raw.split_once("://") else {
        let scheme = raw
            .split_once(':')
            .map_or_else(String::new, |(prefix, _)| prefix.to_owned());
        return Err(RelayUrlError::UnsupportedScheme { scheme });
    };
    let is_http = if scheme.eq_ignore_ascii_case("https") {
        false
    } else if scheme.eq_ignore_ascii_case("http") {
        true
    } else {
        return Err(RelayUrlError::UnsupportedScheme {
            scheme: scheme.to_owned(),
        });
    };

    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(RelayUrlError::MissingHost);
    }
    if authority.contains('@') {
        return Err(RelayUrlError::ContainsCredentials);
    }
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = bracketed.split_once(']') else {
            return Err(RelayUrlError::InvalidUrl {
                url: raw.to_owned(),
                reason: "unterminated IPv6 host literal".to_owned(),
            });
        };
        if !tail.is_empty() && !tail.starts_with(':') {
            return Err(RelayUrlError::InvalidUrl {
                url: raw.to_owned(),
                reason: "unexpected characters after IPv6 host literal".to_owned(),
            });
        }
        format!("[{ipv6}]")
    } else {
        authority
            .split_once(':')
            .map_or(authority, |(h, _)| h)
            .to_owned()
    };
    if host.is_empty() || host == "[]" {
        return Err(RelayUrlError::MissingHost);
    }
    if is_http && !is_loopback_relay_host(&host) {
        return Err(RelayUrlError::InsecureNonLoopbackHttp { host });
    }

    let parsed: RelayUrl = raw.parse().map_err(|err| RelayUrlError::InvalidUrl {
        url: raw.to_owned(),
        reason: format!("{err}"),
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(RelayUrlError::ContainsCredentials);
    }
    if parsed.fragment().is_some() {
        return Err(RelayUrlError::ContainsFragment);
    }
    let Some(parsed_host) = parsed.host_str() else {
        return Err(RelayUrlError::MissingHost);
    };
    if parsed_host.is_empty() {
        return Err(RelayUrlError::MissingHost);
    }
    if is_http && !is_loopback_relay_host(parsed_host) {
        return Err(RelayUrlError::InsecureNonLoopbackHttp {
            host: parsed_host.to_owned(),
        });
    }
    Ok(parsed)
}

/// Validates a non-empty list of custom relay URLs fail-closed.
pub fn validate_relay_urls(urls: &[String]) -> Result<Vec<RelayUrl>, RelayUrlError> {
    if urls.is_empty() {
        return Err(RelayUrlError::EmptyList);
    }
    urls.iter().map(|url| validate_relay_url(url)).collect()
}

/// Constructs an [`iroh::RelayMap`] from validated custom relay URLs.
pub fn build_custom_relay_map(urls: &[String]) -> Result<RelayMap, RelayConfigError> {
    let validated = validate_relay_urls(urls)?;
    let map = RelayMap::empty();
    for url in validated {
        map.insert(url.clone(), Arc::new(RelayConfig::from(url)));
    }
    Ok(map)
}

/// Starts an endpoint builder with n0's address lookup, then applies `relays`.
///
/// The N0 preset publishes to and resolves from n0's pkarr and DNS services.
/// `N0` keeps the preset's own relay mode. `Disabled` turns relays off.
pub fn public_builder(relays: RelayPolicy) -> Builder {
    let builder = Endpoint::builder(presets::N0);
    match relays {
        RelayPolicy::N0 => builder,
        RelayPolicy::Disabled => builder.relay_mode(RelayMode::Disabled),
    }
}

/// Starts an endpoint builder with n0's address lookup, then applies a
/// [`CustomRelayPolicy`] (`N0`, `Disabled`, or validated `Custom` relay URLs).
pub fn public_builder_with_relays(policy: &CustomRelayPolicy) -> Result<Builder, RelayConfigError> {
    let builder = Endpoint::builder(presets::N0);
    match policy {
        CustomRelayPolicy::N0 => Ok(builder),
        CustomRelayPolicy::Disabled => Ok(builder.relay_mode(RelayMode::Disabled)),
        CustomRelayPolicy::Custom(urls) => {
            let map = build_custom_relay_map(urls)?;
            Ok(builder.relay_mode(RelayMode::Custom(map)))
        }
    }
}

/// Default bounded capacity of [`PathTelemetryTracker`]'s transition log.
pub const DEFAULT_MAX_PATH_TRANSITIONS: usize = 64;

/// Classification of the active network path carrying an E2E-encrypted iroh
/// peer connection (`#23029`, `IDEA-0455`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionPathKind {
    /// Direct local-network UDP/QUIC socket (loopback, RFC1918, link-local, or IPv6 ULA).
    LanDirect,
    /// Direct globally-routable UDP/QUIC socket (for example, upgraded via NAT hole-punching).
    WanDirectHolePunched,
    /// Traffic carried over an end-to-end encrypted home or community relay.
    EncryptedRelay,
}

impl ConnectionPathKind {
    /// Stable lowercase wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanDirect => "lan_direct",
            Self::WanDirectHolePunched => "wan_direct_hole_punched",
            Self::EncryptedRelay => "encrypted_relay",
        }
    }

    /// Returns `true` for direct peer-to-peer UDP/QUIC paths (`LanDirect` or
    /// `WanDirectHolePunched`).
    #[must_use]
    pub const fn is_direct(self) -> bool {
        matches!(self, Self::LanDirect | Self::WanDirectHolePunched)
    }
}

/// Classifies a direct socket IP address as [`ConnectionPathKind::LanDirect`]
/// or [`ConnectionPathKind::WanDirectHolePunched`].
#[must_use]
pub const fn classify_ip_path(ip: IpAddr) -> ConnectionPathKind {
    match ip {
        IpAddr::V4(v4) => {
            if v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified() {
                ConnectionPathKind::LanDirect
            } else {
                ConnectionPathKind::WanDirectHolePunched
            }
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return classify_ip_path(IpAddr::V4(v4));
            }
            if v6.is_loopback()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6.is_unspecified()
            {
                ConnectionPathKind::LanDirect
            } else {
                ConnectionPathKind::WanDirectHolePunched
            }
        }
    }
}

/// Classifies an [`iroh::TransportAddr`] into its [`ConnectionPathKind`].
#[must_use]
pub const fn classify_transport_addr(addr: &TransportAddr) -> ConnectionPathKind {
    match addr {
        TransportAddr::Ip(sock) => classify_ip_path(sock.ip()),
        TransportAddr::Relay(_) | _ => ConnectionPathKind::EncryptedRelay,
    }
}

/// One recorded transition between connection paths.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathTransition {
    /// Previous path classification, or `None` for the initial observation.
    pub from: Option<ConnectionPathKind>,
    /// Newly observed active path classification.
    pub to: ConnectionPathKind,
    /// Caller-supplied monotonic or unix timestamp in milliseconds.
    pub at_ms: u64,
    /// Measured RTT in milliseconds, when known.
    pub rtt_ms: Option<u64>,
    /// Human-readable remote socket or relay address, when known.
    pub remote_addr: Option<String>,
    /// End-to-end encryption status (always `true` for iroh QUIC sessions).
    pub e2e_encrypted: bool,
}

/// Serializable snapshot of [`PathTelemetryTracker`] state.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathTelemetrySnapshot {
    /// Currently active path classification, if at least one observation occurred.
    pub current_path: Option<ConnectionPathKind>,
    /// Most recently observed RTT in milliseconds.
    pub last_rtt_ms: Option<u64>,
    /// Most recently observed remote socket or relay address.
    pub last_remote_addr: Option<String>,
    /// Number of upgrades from [`ConnectionPathKind::EncryptedRelay`] to a direct path.
    pub direct_upgrade_count: u64,
    /// Number of fallbacks from a direct path back to [`ConnectionPathKind::EncryptedRelay`].
    pub relay_fallback_count: u64,
    /// End-to-end encryption status (always `true` for iroh QUIC sessions).
    pub e2e_encrypted: bool,
    /// Timestamp of the most recent observation in milliseconds.
    pub observed_at_ms: Option<u64>,
    /// Bounded recent transition log, oldest to newest.
    pub transitions: Vec<PathTransition>,
}

impl PathTelemetrySnapshot {
    /// Captures an instantaneous path telemetry snapshot directly from a live
    /// iroh [`Connection`].
    #[must_use]
    pub fn from_connection(conn: &Connection, now_ms: u64) -> Self {
        let mut tracker = PathTelemetryTracker::new();
        tracker.observe_connection(conn, now_ms);
        tracker.snapshot()
    }
}

/// Bounded ring-buffer telemetry tracker recording live relay-to-direct
/// upgrades and direct-to-relay fallbacks for a peer connection (`#23029`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathTelemetryTracker {
    max_transitions: usize,
    current_path: Option<ConnectionPathKind>,
    last_rtt_ms: Option<u64>,
    last_remote_addr: Option<String>,
    direct_upgrade_count: u64,
    relay_fallback_count: u64,
    observed_at_ms: Option<u64>,
    transitions: VecDeque<PathTransition>,
}

impl Default for PathTelemetryTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl PathTelemetryTracker {
    /// Creates a tracker retaining up to [`DEFAULT_MAX_PATH_TRANSITIONS`] recent
    /// path transitions.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_PATH_TRANSITIONS)
    }

    /// Creates a tracker retaining at most `max_transitions` recent transitions
    /// (clamped to at least 1).
    #[must_use]
    pub fn with_capacity(max_transitions: usize) -> Self {
        let cap = max_transitions.max(1);
        Self {
            max_transitions: cap,
            current_path: None,
            last_rtt_ms: None,
            last_remote_addr: None,
            direct_upgrade_count: 0,
            relay_fallback_count: 0,
            observed_at_ms: None,
            transitions: VecDeque::with_capacity(cap.min(64)),
        }
    }

    /// Records a path observation. Returns `Some(PathTransition)` whenever the
    /// active [`ConnectionPathKind`] changes (including the first observation).
    pub fn observe_path(
        &mut self,
        kind: ConnectionPathKind,
        rtt_ms: Option<u64>,
        remote_addr: Option<String>,
        now_ms: u64,
    ) -> Option<PathTransition> {
        self.last_rtt_ms = rtt_ms;
        self.last_remote_addr.clone_from(&remote_addr);
        self.observed_at_ms = Some(now_ms);

        let previous = self.current_path;
        if previous == Some(kind) {
            return None;
        }
        if previous == Some(ConnectionPathKind::EncryptedRelay) && kind.is_direct() {
            self.direct_upgrade_count = self.direct_upgrade_count.saturating_add(1);
        } else if previous.is_some_and(ConnectionPathKind::is_direct)
            && kind == ConnectionPathKind::EncryptedRelay
        {
            self.relay_fallback_count = self.relay_fallback_count.saturating_add(1);
        }

        let transition = PathTransition {
            from: previous,
            to: kind,
            at_ms: now_ms,
            rtt_ms,
            remote_addr,
            e2e_encrypted: true,
        };
        if self.transitions.len() >= self.max_transitions {
            let _ = self.transitions.pop_front();
        }
        self.transitions.push_back(transition.clone());
        self.current_path = Some(kind);
        Some(transition)
    }

    /// Records an observation derived from an [`iroh::TransportAddr`].
    pub fn observe_transport_addr(
        &mut self,
        addr: &TransportAddr,
        rtt_ms: Option<u64>,
        now_ms: u64,
    ) -> Option<PathTransition> {
        let kind = classify_transport_addr(addr);
        let remote_addr = match addr {
            TransportAddr::Ip(sock) => Some(sock.to_string()),
            TransportAddr::Relay(url) => Some(url.to_string()),
            _ => None,
        };
        self.observe_path(kind, rtt_ms, remote_addr, now_ms)
    }

    /// Reads the currently selected path from a live iroh [`Connection`] and
    /// records it into the tracker.
    pub fn observe_connection(&mut self, conn: &Connection, now_ms: u64) -> Option<PathTransition> {
        let paths = conn.paths();
        let selected = paths
            .iter()
            .find(iroh::endpoint::Path::is_selected)
            .or_else(|| paths.iter().next())?;
        let rtt_ms = u64::try_from(selected.rtt().as_millis()).ok();
        self.observe_transport_addr(selected.remote_addr(), rtt_ms, now_ms)
    }

    /// Currently active path classification.
    #[must_use]
    pub const fn current_path(&self) -> Option<ConnectionPathKind> {
        self.current_path
    }

    /// Count of upgrades from [`ConnectionPathKind::EncryptedRelay`] to a direct path.
    #[must_use]
    pub const fn direct_upgrade_count(&self) -> u64 {
        self.direct_upgrade_count
    }

    /// Count of fallbacks from a direct path to [`ConnectionPathKind::EncryptedRelay`].
    #[must_use]
    pub const fn relay_fallback_count(&self) -> u64 {
        self.relay_fallback_count
    }

    /// Bounded recent transition log.
    #[must_use]
    pub const fn transitions(&self) -> &VecDeque<PathTransition> {
        &self.transitions
    }

    /// Produces a serializable snapshot of the tracker's current state.
    #[must_use]
    pub fn snapshot(&self) -> PathTelemetrySnapshot {
        PathTelemetrySnapshot {
            current_path: self.current_path,
            last_rtt_ms: self.last_rtt_ms,
            last_remote_addr: self.last_remote_addr.clone(),
            direct_upgrade_count: self.direct_upgrade_count,
            relay_fallback_count: self.relay_fallback_count,
            e2e_encrypted: true,
            observed_at_ms: self.observed_at_ms,
            transitions: self.transitions.iter().cloned().collect(),
        }
    }
}

/// How long one dial may take, covering the address lookup and the handshake.
///
/// The pkarr lookup over HTTP has no timeout of its own, and a single dead
/// address was measured holding a dial for about 30 s, so [`connect`] runs
/// every dial under this deadline.
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(45);

/// Runs `fut` for at most `limit`. On expiry the error says what was in
/// progress. An error from `fut` itself passes through unchanged.
pub async fn within<T>(
    limit: Duration,
    what: &str,
    fut: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    match tokio::time::timeout(limit, fut).await {
        Ok(result) => result,
        Err(_elapsed) => anyhow::bail!("timed out after {limit:?} while {what}"),
    }
}

/// Dials `target` for `alpn`, failing after [`DIAL_TIMEOUT`].
///
/// `target` is a node ID or a full [`EndpointAddr`]. A bare node ID is
/// resolved through the endpoint's address lookup, which is the step that
/// can hang.
pub async fn connect(
    endpoint: &Endpoint,
    target: impl Into<EndpointAddr>,
    alpn: &[u8],
) -> anyhow::Result<Connection> {
    within(DIAL_TIMEOUT, "connecting to a peer", async move {
        endpoint
            .connect(target, alpn)
            .await
            .map_err(anyhow::Error::from)
    })
    .await
}

/// How long startup waits for the home relay before carrying on without one.
pub const HOME_RELAY_DEADLINE: Duration = Duration::from_secs(10);

/// Waits until the endpoint has a connected home relay, for at most `limit`.
///
/// Only the home relay gates this wait. A map entry that is down must not hold
/// startup, so no other entry is waited for. Call it only when relays are on:
/// with [`RelayMode::Disabled`] no relay connects, and the wait ends at `limit`.
pub async fn await_home_relay(endpoint: &Endpoint, limit: Duration) -> anyhow::Result<()> {
    within(limit, "waiting for the home relay", async {
        endpoint.online().await;
        Ok(())
    })
    .await
}

/// Dials that cannot finish, for tests of the deadlines in the modules that dial.
#[cfg(any(test, feature = "test-utils"))]
#[allow(clippy::unwrap_used)]
pub mod silent {
    use std::net::{Ipv4Addr, SocketAddr};

    use futures_lite::stream;
    use iroh::{
        EndpointAddr, EndpointId, TransportAddr,
        address_lookup::{AddressLookup, Error, Item},
        endpoint::{Endpoint, RelayMode, presets},
    };
    use iroh_base::SecretKey;

    /// An address nothing answers on. TEST-NET-1 (192.0.2.0/24) is never routed,
    /// so a dial to it can only wait for its handshake to time out.
    pub fn unanswered_addr() -> EndpointAddr {
        let id = SecretKey::from_bytes(&[9; 32]).public();
        let socket = SocketAddr::new(Ipv4Addr::new(192, 0, 2, 1).into(), 9);
        EndpointAddr::from_parts(id, [TransportAddr::Ip(socket)])
    }

    /// An address lookup whose answer never comes, so a dial by node ID alone waits.
    #[derive(Debug)]
    pub struct NeverAnswers;

    impl AddressLookup for NeverAnswers {
        fn resolve(&self, _endpoint_id: EndpointId) -> Option<stream::Boxed<Result<Item, Error>>> {
            Some(Box::pin(stream::pending()))
        }
    }

    /// A loopback-only endpoint whose address lookup is [`NeverAnswers`].
    pub async fn endpoint_with_silent_lookup() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .address_lookup(NeverAnswers)
            .bind()
            .await
            .unwrap()
    }

    /// The node ID of no real endpoint, to dial by ID alone.
    pub fn unanswered_id() -> EndpointAddr {
        EndpointAddr::from(SecretKey::from_bytes(&[9; 32]).public())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use anyhow::Context as _;
    use iroh::{RelayConfig, RelayMap, RelayUrl, TransportAddr, Watcher as _};

    use super::*;

    const TEST_ALPN: &[u8] = b"/id-connectivity-test/1";

    #[test]
    fn test_from_no_relay_maps_the_flag() {
        assert_eq!(RelayPolicy::from_no_relay(false), RelayPolicy::N0);
        assert_eq!(RelayPolicy::from_no_relay(true), RelayPolicy::Disabled);
    }

    #[test]
    fn test_default_relay_policy_is_n0() {
        assert_eq!(RelayPolicy::default(), RelayPolicy::N0);
    }

    #[tokio::test]
    async fn test_within_returns_the_value() {
        let value = within(Duration::from_secs(5), "testing", async { anyhow::Ok(7) })
            .await
            .unwrap();
        assert_eq!(value, 7);
    }

    #[tokio::test]
    async fn test_within_passes_the_inner_error_through() {
        let err = within::<()>(Duration::from_secs(5), "testing", async {
            anyhow::bail!("inner failure")
        })
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "inner failure");
    }

    #[tokio::test]
    async fn test_within_times_out_and_names_the_step() {
        let err = within::<()>(
            Duration::from_millis(10),
            "waiting for a peer",
            std::future::pending(),
        )
        .await
        .unwrap_err();
        let message = err.to_string();
        assert!(message.contains("timed out"), "{message}");
        assert!(message.contains("waiting for a peer"), "{message}");
    }

    /// Address lookup is cleared so this test stays offline. The N0 preset
    /// would otherwise publish the endpoint to n0's pkarr service on bind.
    #[tokio::test]
    async fn test_disabled_endpoint_has_no_relay_address() {
        let endpoint = public_builder(RelayPolicy::Disabled)
            .clear_address_lookup()
            .bind()
            .await
            .unwrap();
        let addrs = endpoint.addr().addrs;
        endpoint.close().await;
        assert!(
            !addrs
                .iter()
                .any(|addr| matches!(addr, TransportAddr::Relay(_))),
            "{addrs:?}"
        );
    }

    /// Adds an entry on an address nothing answers on. TEST-NET-1 is never routed,
    /// so the entry stays dead and its handshake waits for a timeout.
    fn with_dead_entry(map: &RelayMap) {
        let url: RelayUrl = "https://192.0.2.1:443".parse().unwrap();
        map.insert(url.clone(), Arc::new(RelayConfig::from(url)));
    }

    /// A map whose only entry is dead cannot give a home relay. The wait must end
    /// at its deadline, and must not wait without one.
    #[tokio::test]
    async fn test_startup_wait_ends_at_the_deadline_with_only_a_dead_relay() {
        let map = RelayMap::empty();
        with_dead_entry(&map);
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(map))
            .bind()
            .await
            .unwrap();
        let limit = Duration::from_secs(2);
        let started = Instant::now();
        let result =
            tokio::time::timeout(Duration::from_secs(30), await_home_relay(&endpoint, limit))
                .await
                .expect("the startup wait had no deadline");
        let elapsed = started.elapsed();
        endpoint.close().await;
        let err = result.expect_err("a dead relay gave a home relay");
        assert!(err.to_string().contains("timed out"), "{err:#}");
        assert!(elapsed < limit + Duration::from_secs(2), "{elapsed:?}");
    }

    /// The home relay alone gates startup. A dead entry beside a live relay must
    /// not hold the wait, and the connected home relay is the live one.
    #[tokio::test]
    async fn test_startup_wait_is_gated_by_the_home_relay_alone() {
        let (map, live_url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        with_dead_entry(&map);
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(map))
            .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify())
            .bind()
            .await
            .unwrap();
        let started = Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            await_home_relay(&endpoint, HOME_RELAY_DEADLINE),
        )
        .await
        .expect("the startup wait had no deadline");
        let elapsed = started.elapsed();
        let homes = endpoint.home_relay_status().get();
        endpoint.close().await;
        result.unwrap();
        assert!(elapsed < HOME_RELAY_DEADLINE, "{elapsed:?}");
        assert!(
            homes
                .iter()
                .any(|home| home.is_connected() && home.url() == &live_url),
            "{homes:?}"
        );
    }

    /// The second endpoint dials the first by node ID alone, over n0's
    /// relays and lookup. Needs internet access, so it is ignored by default.
    /// Run it by hand with `cargo test --lib --features world connectivity -- --ignored`.
    #[ignore = "needs internet, run by hand"]
    #[tokio::test]
    async fn test_n0_endpoints_dial_by_id() {
        within(Duration::from_mins(4), "running the N0 dial test", async {
            let server = public_builder(RelayPolicy::N0)
                .alpns(vec![TEST_ALPN.to_vec()])
                .bind()
                .await?;
            let client = public_builder(RelayPolicy::N0).bind().await?;
            // Wait for a home relay on both sides. The server publishes its
            // address once the relay is known, so an early lookup can miss it.
            server.online().await;
            client.online().await;
            let server_id = server.id();

            let accepting = tokio::spawn({
                let server = server.clone();
                async move {
                    let incoming = server.accept().await.context("server closed")?;
                    anyhow::Ok(incoming.await?)
                }
            });
            let mut attempt = 1;
            let conn = loop {
                match connect(&client, server_id, TEST_ALPN).await {
                    Ok(conn) => break conn,
                    Err(err) if attempt < 3 => {
                        eprintln!("dial attempt {attempt} failed, retrying: {err:#}");
                        attempt += 1;
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    Err(err) => return Err(err),
                }
            };
            anyhow::ensure!(conn.remote_id() == server_id, "dialed a different endpoint");
            let accepted = accepting.await??;
            anyhow::ensure!(
                accepted.remote_id() == client.id(),
                "accepted from a different endpoint"
            );

            conn.close(0u32.into(), b"done");
            client.close().await;
            server.close().await;
            anyhow::Ok(())
        })
        .await
        .unwrap();
    }

    #[test]
    fn test_validate_relay_url_accepts_https_and_loopback_http() {
        for ok in [
            "https://relay.example.com",
            "https://relay.example.com:3340",
            "https://relay.example.com/relay",
            "http://localhost:3340",
            "http://127.0.0.1:3340",
            "http://[::1]:3340",
        ] {
            assert!(validate_relay_url(ok).is_ok(), "should accept {ok}");
        }
    }

    #[test]
    fn test_validate_relay_url_fails_closed_on_invalid_inputs() {
        assert_eq!(validate_relay_url(""), Err(RelayUrlError::EmptyUrl));
        assert_eq!(
            validate_relay_url("https://relay.example.com/path with space"),
            Err(RelayUrlError::ContainsWhitespace)
        );
        assert_eq!(
            validate_relay_url("https://relay.example.com/#frag"),
            Err(RelayUrlError::ContainsFragment)
        );
        assert_eq!(
            validate_relay_url("https://user:pass@relay.example.com"),
            Err(RelayUrlError::ContainsCredentials)
        );
        assert!(matches!(
            validate_relay_url("ws://relay.example.com"),
            Err(RelayUrlError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            validate_relay_url("ftp://relay.example.com"),
            Err(RelayUrlError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            validate_relay_url("file:///etc/passwd"),
            Err(RelayUrlError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            validate_relay_url("http://relay.example.com:3340"),
            Err(RelayUrlError::InsecureNonLoopbackHttp { .. })
        ));
        assert!(matches!(
            validate_relay_url("http://192.168.1.5:3340"),
            Err(RelayUrlError::InsecureNonLoopbackHttp { .. })
        ));
        assert_eq!(
            validate_relay_url("https://"),
            Err(RelayUrlError::MissingHost)
        );
        assert_eq!(validate_relay_urls(&[]), Err(RelayUrlError::EmptyList));
    }

    #[tokio::test]
    async fn test_public_builder_with_relays_custom_and_disabled() {
        let err = public_builder_with_relays(&CustomRelayPolicy::Custom(vec![
            "http://evil.example.com".to_owned(),
        ]));
        assert!(err.is_err());

        let (map, live_url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        drop(map);
        let builder =
            public_builder_with_relays(&CustomRelayPolicy::Custom(vec![live_url.to_string()]))
                .unwrap();
        let endpoint = builder
            .clear_address_lookup()
            .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify())
            .bind()
            .await
            .unwrap();
        await_home_relay(&endpoint, HOME_RELAY_DEADLINE)
            .await
            .unwrap();
        let homes = endpoint.home_relay_status().get();
        endpoint.close().await;
        assert!(
            homes
                .iter()
                .any(|home| home.is_connected() && home.url() == &live_url),
            "{homes:?}"
        );
    }

    #[test]
    fn test_classify_ip_path_lan_vs_wan_and_v4_mapped() {
        use std::net::{Ipv4Addr, Ipv6Addr};

        for lan in [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)),
            IpAddr::V4(Ipv4Addr::new(172, 16, 4, 2)),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
            IpAddr::V4(Ipv4Addr::new(169, 254, 10, 1)),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V6("fd12:3456:789a::1".parse().unwrap()),
            IpAddr::V6("fe80::1".parse().unwrap()),
            IpAddr::V6("::ffff:192.168.1.9".parse().unwrap()),
            IpAddr::V6("::ffff:127.0.0.1".parse().unwrap()),
        ] {
            assert_eq!(
                classify_ip_path(lan),
                ConnectionPathKind::LanDirect,
                "{lan} should be LanDirect"
            );
        }

        for wan in [
            IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
            IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7)),
            IpAddr::V6("2001:db8::1".parse().unwrap()),
            IpAddr::V6("::ffff:198.51.100.7".parse().unwrap()),
        ] {
            assert_eq!(
                classify_ip_path(wan),
                ConnectionPathKind::WanDirectHolePunched,
                "{wan} should be WanDirectHolePunched"
            );
        }
    }

    #[test]
    fn test_path_telemetry_tracker_records_upgrades_fallbacks_and_bounds_ring() {
        let mut tracker = PathTelemetryTracker::with_capacity(3);
        let relay: RelayUrl = "https://relay.example.com".parse().unwrap();
        let lan_sock: std::net::SocketAddr = "192.168.1.42:4000".parse().unwrap();
        let wan_sock: std::net::SocketAddr = "198.51.100.7:4000".parse().unwrap();

        let t1 = tracker
            .observe_transport_addr(&TransportAddr::Relay(relay.clone()), Some(45), 1_000)
            .unwrap();
        assert_eq!(t1.from, None);
        assert_eq!(t1.to, ConnectionPathKind::EncryptedRelay);
        assert!(t1.e2e_encrypted);

        // Same path does not emit duplicate transition.
        assert!(
            tracker
                .observe_transport_addr(&TransportAddr::Relay(relay.clone()), Some(42), 1_500)
                .is_none()
        );

        let t2 = tracker
            .observe_transport_addr(&TransportAddr::Ip(lan_sock), Some(2), 2_000)
            .unwrap();
        assert_eq!(t2.from, Some(ConnectionPathKind::EncryptedRelay));
        assert_eq!(t2.to, ConnectionPathKind::LanDirect);
        assert_eq!(tracker.direct_upgrade_count(), 1);
        assert_eq!(tracker.relay_fallback_count(), 0);

        let t3 = tracker
            .observe_transport_addr(&TransportAddr::Relay(relay), Some(50), 3_000)
            .unwrap();
        assert_eq!(t3.to, ConnectionPathKind::EncryptedRelay);
        assert_eq!(tracker.relay_fallback_count(), 1);

        let t4 = tracker
            .observe_transport_addr(&TransportAddr::Ip(wan_sock), Some(18), 4_000)
            .unwrap();
        assert_eq!(t4.to, ConnectionPathKind::WanDirectHolePunched);
        assert_eq!(tracker.direct_upgrade_count(), 2);
        // Bounded ring buffer keeps only the latest 3 transitions.
        let snap = tracker.snapshot();
        assert_eq!(snap.transitions.len(), 3);
        assert_eq!(snap.transitions[0].at_ms, 2_000);
        assert_eq!(snap.transitions[2].at_ms, 4_000);
        assert_eq!(
            snap.current_path,
            Some(ConnectionPathKind::WanDirectHolePunched)
        );
        assert!(snap.e2e_encrypted);
    }

    #[tokio::test]
    async fn test_live_loopback_connection_reports_lan_direct_path_telemetry() {
        let server = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .alpns(vec![TEST_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let client = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let server_addr = server.addr();

        let accept_task = tokio::spawn({
            let server = server.clone();
            async move {
                let incoming = server.accept().await.unwrap();
                incoming.await.unwrap()
            }
        });
        let conn = client.connect(server_addr, TEST_ALPN).await.unwrap();
        let accepted = accept_task.await.unwrap();

        let snap = PathTelemetrySnapshot::from_connection(&conn, 12_345);
        assert_eq!(snap.current_path, Some(ConnectionPathKind::LanDirect));
        assert!(snap.e2e_encrypted);
        assert_eq!(snap.observed_at_ms, Some(12_345));

        conn.close(0u32.into(), b"done");
        accepted.close(0u32.into(), b"done");
        client.close().await;
        server.close().await;
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    fn sample_transition() -> PathTransition {
        PathTransition {
            from: Some(ConnectionPathKind::EncryptedRelay),
            to: ConnectionPathKind::LanDirect,
            at_ms: 1_700_000_000_000,
            rtt_ms: Some(12),
            remote_addr: Some("192.168.1.10:4433".to_string()),
            e2e_encrypted: true,
        }
    }

    #[test]
    fn path_transition_round_trips_and_rejects_unknown_fields() {
        let transition = sample_transition();
        let json = serde_json::to_string(&transition).expect("serialize PathTransition");
        let parsed: PathTransition =
            serde_json::from_str(&json).expect("deserialize PathTransition");
        assert_eq!(parsed, transition);

        let mut val = serde_json::to_value(&transition).expect("to_value PathTransition");
        val.as_object_mut()
            .expect("object")
            .insert("unrecognized_field".to_string(), serde_json::json!(true));
        assert!(serde_json::from_value::<PathTransition>(val).is_err());
    }

    #[test]
    fn path_telemetry_snapshot_round_trips_and_rejects_unknown_fields() {
        let snapshot = PathTelemetrySnapshot {
            current_path: Some(ConnectionPathKind::LanDirect),
            last_rtt_ms: Some(12),
            last_remote_addr: Some("192.168.1.10:4433".to_string()),
            direct_upgrade_count: 1,
            relay_fallback_count: 0,
            e2e_encrypted: true,
            observed_at_ms: Some(1_700_000_000_000),
            transitions: vec![sample_transition()],
        };
        let json = serde_json::to_string(&snapshot).expect("serialize PathTelemetrySnapshot");
        let parsed: PathTelemetrySnapshot =
            serde_json::from_str(&json).expect("deserialize PathTelemetrySnapshot");
        assert_eq!(parsed, snapshot);

        let mut val = serde_json::to_value(&snapshot).expect("to_value PathTelemetrySnapshot");
        val.as_object_mut()
            .expect("object")
            .insert("unrecognized_field".to_string(), serde_json::json!("extra"));
        assert!(serde_json::from_value::<PathTelemetrySnapshot>(val).is_err());
    }
}
