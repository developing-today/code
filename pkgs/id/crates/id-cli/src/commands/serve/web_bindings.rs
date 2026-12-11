//! Web listener binding types, parsing, and resolution.

use std::collections::HashSet;
use std::net::SocketAddr;

use anyhow::{Result, ensure};

/// What a web listener serves: the content target of a binding
/// (#2146 design, phase 1: the surface contract and compatibility
/// layer). The design's phased plan adds this type and its validation
/// first, defaulting every existing binding to `Explorer`; routing
/// per target is the next phase and is not changed here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebContentTarget {
    /// The World Explorer surface: the legacy `--web` behaviour.
    Explorer,
    /// A world-backed program surface: the program in the named
    /// world is served as a website. The target selector is the
    /// existing world name, spelled `program:<world-name>` (the
    /// design's selector semantics); there is no separate program ID.
    Program(String),
}

impl Default for WebContentTarget {
    fn default() -> Self {
        Self::Explorer
    }
}

impl WebContentTarget {
    /// Build a `Program` target, validating the world name against
    /// the world-name rule ([`id_worlds::world_hub::validate_world_name`]):
    /// a program target names a world, so it must be a name a world
    /// can bear -- 1 to 64 bytes of `a-z`, `0-9`, `-` and `_`, never
    /// a path segment. The stored name is the trimmed one.
    ///
    /// # Errors
    ///
    /// Fails on an empty or all-whitespace world name, or on any
    /// name the world-name rule rejects.
    pub fn program(world: impl Into<String>) -> Result<Self> {
        let world = world.into();
        let world = world.trim();
        ensure!(
            !world.is_empty(),
            "program target world name must not be empty (expected program:<world-name>)"
        );
        id_worlds::world_hub::validate_world_name(world)
            .map_err(|e| anyhow::anyhow!("invalid program target world name {world:?}: {e}"))?;
        Ok(Self::Program(world.to_owned()))
    }

    /// Parse one target spec: `explorer` or `program:<world-name>`.
    /// This is the grammar a target is expressed in wherever a
    /// binding is written as text (the `web_bindings` entries in
    /// `defaults.json`), so a target always travels inside its own
    /// binding's spec -- never as a separate repeated flag paired
    /// with listener flags by position (the design forbids that).
    ///
    /// # Errors
    ///
    /// Fails on an unknown spec or a program world name the
    /// world-name rule rejects, naming the spec.
    pub fn parse(spec: &str) -> Result<Self> {
        match spec {
            "explorer" => Ok(Self::Explorer),
            _ => match spec.strip_prefix("program:") {
                Some(world) => Self::program(world)
                    .map_err(|e| anyhow::anyhow!("invalid content target {spec:?}: {e}")),
                None => {
                    return Err(anyhow::anyhow!(
                        "unknown content target {spec:?} (expected `explorer` or `program:<world-name>`)"
                    ));
                }
            },
        }
    }

    /// The canonical spelling of this target: `explorer` or
    /// `program:<world-name>`.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Explorer => "explorer".to_owned(),
            Self::Program(world) => format!("program:{world}"),
        }
    }
}

/// One web listener in the bindings model (#2145), with its #2146
/// content target (phase 1: carried and validated, not yet routed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebBinding {
    /// Full socket address, including any IPv6 scope ID (port 0 = OS-assigned).
    pub addr: SocketAddr,
    /// What this listener serves; `Explorer` for every binding the
    /// pre-#2146 sources produce.
    pub target: WebContentTarget,
}

impl WebBinding {
    /// An Explorer binding on `addr` (the legacy surface).
    #[must_use]
    pub fn explorer(addr: SocketAddr) -> Self {
        Self {
            addr,
            target: WebContentTarget::Explorer,
        }
    }

    /// A program binding on `addr` serving the named world.
    ///
    /// # Errors
    ///
    /// Fails on an empty or all-whitespace world name, or on any
    /// name the world-name rule rejects.
    pub fn program(addr: SocketAddr, world: impl Into<String>) -> Result<Self> {
        Ok(Self {
            addr,
            target: WebContentTarget::program(world)?,
        })
    }

    /// What this binding serves.
    #[must_use]
    pub fn target(&self) -> &WebContentTarget {
        &self.target
    }

    /// This binding's stable identity: its content target and socket
    /// address, e.g. `explorer@127.0.0.1:3000` or
    /// `program:arena@127.0.0.1:3001`. Content metadata attaches by
    /// this identity, never by position in the binding list. A
    /// port-0 binding's identity settles only once the OS assigns
    /// the port at bind time; callers must form the identity from
    /// the bound address (see `with_port`), not the requested one.
    #[must_use]
    pub fn identity(&self) -> String {
        format!("{}@{}", self.target.describe(), self.addr)
    }

    /// The socket address this binding listens on.
    #[must_use]
    pub fn socket_addr(&self) -> SocketAddr {
        self.addr
    }

    /// The same socket address with the port selected by the OS.
    #[must_use]
    pub fn with_port(&self, port: u16) -> SocketAddr {
        match self.addr {
            SocketAddr::V4(mut addr) => {
                addr.set_port(port);
                SocketAddr::V4(addr)
            }
            SocketAddr::V6(mut addr) => {
                addr.set_port(port);
                SocketAddr::V6(addr)
            }
        }
    }
}

/// Resolve the effective web listener set, exactly once at startup
/// (#2145 bindings model, designed in triage task 3155):
///
/// 1. `--web-listen` flags, when given at least once, win entirely.
///    Combining them with an explicitly-set `--bind` or `--port` is an
///    error naming the conflicting flag (clap defaults do not count).
/// 2. Else the `web_bindings` list from `defaults.json`, parsed here
///    so a malformed line fails startup naming the line. A config line
///    is `IP:PORT` (an Explorer binding) or `IP:PORT <target>` with a
///    #2146 content target (`explorer` / `program:<world-name>`); the
///    target travels inside the binding's own line, never as a
///    separate list paired by position.
/// 3. Else one binding synthesized from the legacy `--bind`/`--port`.
///
/// # Errors
///
/// Fails on the `--web-listen`/`--bind`/`--port` conflict, or on a
/// malformed `[web_bindings]` line (named in the error), or a duplicate
/// nonzero listener address in the selected source.
pub fn resolve_web_bindings(
    web_listen: &[SocketAddr],
    bind_explicit: bool,
    port_explicit: bool,
    legacy_bind: std::net::IpAddr,
    legacy_port: u16,
    config_bindings: &[String],
) -> Result<Vec<WebBinding>> {
    if !web_listen.is_empty() {
        ensure!(
            !bind_explicit,
            "--web-listen cannot be combined with --bind: pass listener              addresses with --web-listen only, or use --bind/--port for a              single listener"
        );
        ensure!(
            !port_explicit,
            "--web-listen cannot be combined with --port: pass listener              addresses with --web-listen only, or use --bind/--port for a              single listener"
        );
        ensure_unique_web_listener_addresses(web_listen.iter().copied(), "--web-listen")?;
        return Ok(web_listen
            .iter()
            .map(|addr| WebBinding::explorer(*addr))
            .collect());
    }
    if !config_bindings.is_empty() {
        let bindings: Result<Vec<_>> = config_bindings
            .iter()
            .map(|line| {
                parse_web_binding_line(line).map_err(|e| {
                    anyhow::anyhow!("invalid web_bindings entry {line:?} in defaults.json: {e}")
                })
            })
            .collect();
        let bindings = bindings?;
        ensure_unique_web_listener_addresses(
            bindings.iter().map(WebBinding::socket_addr),
            "web_bindings in defaults.json",
        )?;
        return Ok(bindings);
    }
    Ok(vec![WebBinding::explorer(SocketAddr::new(
        legacy_bind,
        legacy_port,
    ))])
}

/// Parse one `[web_bindings]` line: `IP:PORT` for an Explorer
/// binding, or `IP:PORT <target>` with a #2146 content target (see
/// [`WebContentTarget::parse`]).
///
/// # Errors
///
/// Fails naming the offending part: a malformed address, an unknown
/// or invalid target, or extra trailing text on the line.
pub fn parse_web_binding_line(line: &str) -> Result<WebBinding> {
    let mut parts = line.split_whitespace();
    let addr_part = parts.next().unwrap_or_default();
    let addr: SocketAddr = addr_part.parse().map_err(|e| {
        anyhow::anyhow!(
            "{e} (expected IP:PORT, e.g. 127.0.0.1:3000, optionally followed by a content target)"
        )
    })?;
    let target = match parts.next() {
        None => WebContentTarget::Explorer,
        Some(spec) => WebContentTarget::parse(spec)?,
    };
    ensure!(
        parts.next().is_none(),
        "unexpected extra text in web binding line {line:?} (expected IP:PORT [target])"
    );
    Ok(WebBinding { addr, target })
}

fn ensure_unique_web_listener_addresses(
    addresses: impl IntoIterator<Item = SocketAddr>,
    source: &str,
) -> Result<()> {
    let mut seen = HashSet::new();
    for addr in addresses {
        // Port 0 asks the OS for a fresh port on each bind, so repeated port-0
        // entries do not resolve to the same listener address.
        if addr.port() == 0 {
            continue;
        }
        ensure!(
            seen.insert(addr),
            "duplicate web listener address {addr} from {source}"
        );
    }
    Ok(())
}

