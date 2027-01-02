//! fleet-registry — the full domain registry for the `fleet` multicall
//! binary (epic developing-today/code#5412, design note §2/§3).
//!
//! This crate is strings and tables only: std-only, no I/O. It is compiled
//! into **every** variant — including the tiny `fleet-connect` build — so
//! any artifact can name the whole fleet: render the full help surface with
//! `[not in this build]` marks, and answer an invocation of a domain it
//! does not contain with the capability stub (exit 69, §3) instead of a
//! parser error.
//!
//! Three different sets of capabilities are kept distinct here, because
//! the dispatch layer's correctness depends on never confusing them:
//!
//! * the **compiled** set — what a build's Cargo features put in the
//!   artifact (supplied by the bin crate, which knows its `cfg`s);
//! * a **profile** — the capability ceiling a hyphenated variant name
//!   (`fleet-serve`, `fleet-connect`) imposes at invocation time
//!   (Refinement A: a name can only narrow, never widen);
//! * the **effective** set — compiled ∩ profile — the surface a given
//!   invocation actually has.

use std::collections::BTreeSet;
use std::fmt;

/// One unit of surface a build can have or lack. Capabilities are the
/// atoms of feature selection (§2), of the stub's "Enabled capabilities"
/// list (§3), and of the proxy hello frame's capability list (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// `fleet proxy connect` / `fleet proxy init` — the proxy client half.
    ProxyConnect,
    /// `fleet proxy serve` — the session broker.
    ProxyServe,
    /// `fleet proxy splice` — the raw TCP stream relay.
    ProxyRawSplice,
    /// `fleet queue …` — the repo-queue client surface.
    Queue,
    /// `fleet serve queue-broker` — the queue broker daemon role.
    QueueBroker,
    /// `fleet serve secrets-broker` — the secrets broker daemon role.
    SecretsBroker,
    /// `fleet search …` — atlas-search standalone/client surface.
    Search,
    /// `fleet serve search` — the atlas search service role.
    SearchServe,
    /// `fleet dispatch …` — thin client over pm-stack dispatch.
    Dispatch,
    /// `fleet dispatch-test …` — explicit-dispatch CI test surface.
    DispatchTest,
    /// `fleet laptop-agent …` — client for the (Python) laptop-agent daemon.
    LaptopAgent,
    /// `fleet secrets …` — resolve secrets by name (step 6, #5554):
    /// the fleet-secrets chain as a verb — broker first, `bws` fallback.
    Secrets,
    /// `fleet gh …` — the real `gh` CLI as a passthrough under a
    /// rotating token (personal + the developing.today App's
    /// installation tokens), code#8887.
    Gh,
    /// `fleet bridge …` — send and receive through the message bridge's
    /// fleet mailboxes: central commands one agent, a group or all;
    /// agents read, answer and ack.
    Bridge,
    /// `fleet agent …` and `fleet shell …` — the agent's front door:
    /// enrol an agent of any kind, check what this seat reaches, take
    /// the next piece of work down the intake ladder, and run a command
    /// where builds belong. Composes the other domains' verbs.
    Agent,
    /// `fleet commander …` — tier T1 (commander/fleet) of the laptop
    /// route forms (#13717): the Desktop Commander MCP endpoint.
    Commander,
    /// `fleet http …` — tier T2 (http/fleet) of the laptop route
    /// forms (#13717): the laptop-agent daemon HTTP API, HTTP legs
    /// only.
    LaptopHttp,
    /// `fleet ssh …` — tier T3 (ssh/fleet) of the laptop route forms
    /// (#13717): real SSH under a binary-owned client contract.
    LaptopSsh,
    /// `fleet laptop …` — tier T0 (tiered/fleet) of the laptop route
    /// forms (#13717): the generic tiered command and the form index.
    Laptop,
    /// `fleet cert …` (alias `fleet pki …`) — the PKI/X.509 domain:
    /// roots, issuers, leaves, chains and bundles (code#9157, fleet CA
    /// program #9155). A working-seat client surface, so full only.
    Cert,
    /// `fleet actions …` — live short-lived exec sessions inside
    /// GitHub Actions runners (#13774): the seat verbs, the
    /// runner-side agent, and the egress helper. A working-seat
    /// client surface, so full only.
    Actions,
    /// `fleet orgs …` — the Turso-backed GitHub org/App registry.
    Orgs,
    /// `fleet kv …` — identity-scoped key/value bytes in the host-local
    /// store (code#13314). A working-seat client surface, so full only.
    Kv,
    /// `fleet id …` — the iroh-native ID transport surface (design
    /// #10391 pass 2): session key lifecycle + stamping first
    /// (code#15430, §4.1); proxy (§4.2) and serve-ws (§4.5) landed
    /// as later slices of the same design. Full only.
    Id,
    /// The pass-1 tool adapters (design #10390 slice S1): the
    /// `opencode`, `openchamber` and `mcpx` domains and the
    /// `endpoint`/`raw` verbs of `id`. Full only.
    Tools,
    /// `fleet mcp serve --standalone` — fleet itself as a stdio MCP
    /// server whose tools are this build's effective domain set
    /// (design #10405 D1, slice S1). Full only.
    McpServe,
    /// `fleet remote …` — named connections to other fleet instances
    /// (design #10393 D3, slice S2). Full only.
    Remote,
    /// `fleet deploy …` — deployable-unit ownership registry checks and
    /// deterministic affected-unit planning (`deploy-units/v1`, `fu-hash/1`).
    /// Full only.
    Deploy,
    /// `fleet enroll …` — unified 4-mode enrollment for hosts and MCP clients
    /// (RFC 8628 device QR, OAuth 2.1 browser PKCE, manual client credentials,
    /// or temporary shortlink). Full only.
    Enroll,
}

impl Capability {
    /// The hyphenated id used in stub text, `fleet version`, `fleet
    /// capabilities` JSON, and the proxy hello frame.
    pub fn id(self) -> &'static str {
        match self {
            Capability::ProxyConnect => "proxy-connect",
            Capability::ProxyServe => "proxy-serve",
            Capability::ProxyRawSplice => "proxy-raw-splice",
            Capability::Queue => "queue",
            Capability::QueueBroker => "queue-broker",
            Capability::SecretsBroker => "secrets-broker",
            Capability::Search => "search",
            Capability::SearchServe => "search-serve",
            Capability::Dispatch => "dispatch",
            Capability::DispatchTest => "dispatch-test",
            Capability::LaptopAgent => "laptop-agent",
            Capability::Secrets => "secrets",
            Capability::Gh => "gh",
            Capability::Bridge => "bridge",
            Capability::Agent => "agent",
            Capability::Commander => "commander",
            Capability::LaptopHttp => "laptop-http",
            Capability::LaptopSsh => "laptop-ssh",
            Capability::Laptop => "laptop",
            Capability::Cert => "cert",
            Capability::Actions => "actions",
            Capability::Orgs => "orgs",
            Capability::Kv => "kv",
            Capability::Id => "id",
            Capability::Tools => "tools",
            Capability::McpServe => "mcp-serve",
            Capability::Remote => "remote",
            Capability::Deploy => "deploy",
            Capability::Enroll => "enroll",
        }
    }

    /// Every capability, in registry order (the order help and version
    /// output list them in).
    pub const ALL: &'static [Capability] = &[
        Capability::ProxyConnect,
        Capability::ProxyServe,
        Capability::ProxyRawSplice,
        Capability::Queue,
        Capability::QueueBroker,
        Capability::SecretsBroker,
        Capability::Search,
        Capability::SearchServe,
        Capability::Dispatch,
        Capability::DispatchTest,
        Capability::LaptopAgent,
        Capability::Secrets,
        Capability::Gh,
        Capability::Bridge,
        Capability::Agent,
        Capability::Commander,
        Capability::LaptopHttp,
        Capability::LaptopSsh,
        Capability::Laptop,
        Capability::Cert,
        Capability::Actions,
        Capability::Orgs,
        Capability::Kv,
        Capability::Id,
        Capability::Tools,
        Capability::McpServe,
        Capability::Remote,
        Capability::Deploy,
        Capability::Enroll,
    ];
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// A set of capabilities. A `BTreeSet` so every rendering (stub text,
/// version, JSON) is deterministic.
pub type CapabilitySet = BTreeSet<Capability>;

pub fn capability_set(caps: &[Capability]) -> CapabilitySet {
    caps.iter().copied().collect()
}

/// The `fleet` (full) build: every domain compiled in (§2).
pub fn full_capabilities() -> CapabilitySet {
    Capability::ALL.iter().copied().collect()
}

/// The `fleet-serve` build: daemon roles + proxy, no working-seat clients
/// (§2: registry, config, secrets, proxy serve+connect, queue brokers,
/// search serve only).
pub fn serve_capabilities() -> CapabilitySet {
    capability_set(&[
        Capability::ProxyConnect,
        Capability::ProxyServe,
        Capability::ProxyRawSplice,
        Capability::QueueBroker,
        Capability::SecretsBroker,
        Capability::SearchServe,
        Capability::Secrets,
    ])
}

/// The `fleet-connect` build: the proxy client and nothing else (§2).
pub fn connect_capabilities() -> CapabilitySet {
    capability_set(&[Capability::ProxyConnect, Capability::ProxyRawSplice])
}

/// Versioned Python CLI compatibility contract (developing-today/code#16088).
///
/// `pkgs/fleet/laptop-agent.py` is a strict compatibility selector: it execs
/// `<fleet> laptop-agent …` only when `fleet capabilities` advertises this
/// marker AND the laptop-agent domain is available. Advertising it promises
/// the entire legacy Python CLI's semantics — health, exec, exec-batch, run
/// (including accepted `--timeout`), poll, kill, jobs, fetch with `--chunk`
/// and resume, argument boundaries, stdio/exit conventions, and the
/// detached-job ownership/cursors — never just verb names.
pub const LAPTOP_AGENT_PYTHON_CLI_CONTRACT: &str = "laptop-agent-python-cli/v1";

/// The `compatibility_contracts` list for `fleet capabilities`: the Python
/// CLI contract when the laptop-agent domain is available to this
/// invocation, empty otherwise. Availability alone never advertises.
pub fn compatibility_contracts_for(laptop_agent_available: bool) -> &'static [&'static str] {
    if laptop_agent_available {
        &[LAPTOP_AGENT_PYTHON_CLI_CONTRACT]
    } else {
        &[]
    }
}

/// A shipped build variant (§2). The variant is a property of the
/// artifact; the same names double as invocation profiles (Refinement A).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Full,
    Serve,
    Connect,
}

impl Variant {
    /// The name the variant is installed under where several variants sit
    /// side by side (package/attr level — §2, Refinement A). Wherever a
    /// variant is actually used it is renamed plain `fleet`.
    pub fn name(self) -> &'static str {
        match self {
            Variant::Full => "fleet",
            Variant::Serve => "fleet-serve",
            Variant::Connect => "fleet-connect",
        }
    }

    /// The capabilities this variant compiles in — also the profile
    /// ceiling when the name is used at invocation time.
    pub fn capabilities(self) -> CapabilitySet {
        match self {
            Variant::Full => full_capabilities(),
            Variant::Serve => serve_capabilities(),
            Variant::Connect => connect_capabilities(),
        }
    }

    /// The variant a hyphenated invocation name selects, if any.
    /// Plain `fleet` selects no profile (the build's full surface).
    pub fn from_invocation_name(name: &str) -> Option<Variant> {
        match name {
            "fleet-serve" => Some(Variant::Serve),
            "fleet-connect" => Some(Variant::Connect),
            _ => None,
        }
    }
}

/// One fleet domain: the unit help lists, stubs name, and config disables.
#[derive(Debug, Clone, Copy)]
pub struct Domain {
    /// Canonical subcommand name (`fleet <name> …`).
    pub name: &'static str,
    /// One-line description for help and the registry JSON.
    pub summary: &'static str,
    /// Capabilities that make up this domain's surface. Headline
    /// availability (help marks, domain stubs) keys on `primary` below;
    /// individual subcommands and daemon roles gate on their specific
    /// capability from this list.
    pub capabilities: &'static [Capability],
    /// The capability the domain's headline surface needs. Stubs and
    /// `[not in this build]` marks key on this: on `fleet-serve`, the
    /// `search` domain is marked absent because its headline surface is
    /// the standalone client, even though `search-serve` exists under
    /// `serve`.
    pub primary: Capability,
    /// argv0 names that route to this domain (§3 argv0 map).
    pub aliases: &'static [&'static str],
    /// Subcommand names, for domain help. Descriptive only in step 1.
    pub subcommands: &'static [&'static str],
}

impl Domain {
    /// Is this domain's headline surface in the given capability set?
    pub fn available_in(&self, caps: &CapabilitySet) -> bool {
        caps.contains(&self.primary)
    }
}

/// The full registry, in help order. Every variant renders all of it.
pub const DOMAINS: &[Domain] = &[
    Domain {
        name: "queue",
        summary: "Repo work queue: enqueue, claim, and complete tasks through the queue broker; session inspect reads stored placement and coordinator claim diagnostics without dispatch.",
        capabilities: &[Capability::Queue],
        primary: Capability::Queue,
        aliases: &["repo-queue"],
        subcommands: &[
            "validate",
            "enqueue",
            "list",
            "meta",
            "claim",
            "release",
            "lane",
            "bind",
            "heartbeat",
            "checkpoint",
            "reprioritize",
            "resume-update",
            "manual-only-update",
            "park",
            "wake",
            "block",
            "unblock",
            "dep-recheck",
            "quarantine-recheck",
            "time-recheck",
            "repair",
            "resolution-backfill",
            "cancel",
            "revive",
            "fail",
            "complete",
            "verify-disposition",
            "timeline",
            "history",
            "staleness",
            "lane-share",
            "needs-user",
            "show",
            "note",
            "link",
            "models",
            "health",
            "signal",
            "fallback",
            "dispatch",
            "session",
            "surfaces",
            "placement-load",
            "outbox",
            "stack",
        ],
    },
    Domain {
        name: "serve",
        summary: "Run a fleet daemon role (queue-broker, secrets-broker, search, proxy) in the foreground.",
        capabilities: &[
            Capability::QueueBroker,
            Capability::SecretsBroker,
            Capability::SearchServe,
            Capability::ProxyServe,
        ],
        primary: Capability::QueueBroker,
        aliases: &["queue-broker", "secrets-broker"],
        subcommands: &["queue-broker", "secrets-broker", "search", "proxy"],
    },
    Domain {
        name: "proxy",
        summary: "The session proxy: serve the broker socket, connect or init through it, run recovery SSH, splice raw TCP streams, or transfer files (get/put/copy).",
        capabilities: &[
            Capability::ProxyServe,
            Capability::ProxyConnect,
            Capability::ProxyRawSplice,
        ],
        primary: Capability::ProxyConnect,
        aliases: &["laptop-agent-broker"],
        subcommands: &[
            "serve", "connect", "init", "ssh", "splice", "get", "put", "copy",
        ],
    },
    Domain {
        name: "dispatch",
        summary: "Thin client over pm-stack dispatch: status, launch, and enqueue verbs.",
        capabilities: &[Capability::Dispatch],
        primary: Capability::Dispatch,
        aliases: &[],
        subcommands: &["status", "launch", "enqueue"],
    },
    Domain {
        name: "dispatch-test",
        summary: "Explicit-dispatch CI test: scan fleet repos for free Actions capacity, submit a job, track its stored status.",
        capabilities: &[Capability::DispatchTest],
        primary: Capability::DispatchTest,
        aliases: &[],
        subcommands: &["scan", "submit", "status"],
    },
    Domain {
        name: "secrets",
        summary: "Resolve secrets by name: the laptop secrets-broker first, Bitwarden as fallback.",
        capabilities: &[Capability::Secrets],
        primary: Capability::Secrets,
        aliases: &[],
        subcommands: &["get", "list", "set", "put", "refresh"],
    },
    Domain {
        name: "gh",
        summary: "The real `gh` CLI, passed through under a rotating fleet token (the developing.today App's installations, then personal last); rate-limit and permission failures fail over to the next token.",
        capabilities: &[Capability::Gh],
        primary: Capability::Gh,
        aliases: &[],
        subcommands: &[
            "tiers",
            "cache-serve",
            "cache-status",
            "closures",
            "sync-labels",
            "sync-view",
            "sync-comment",
            "sync-issue-create",
            "sync-issue-get",
            "sync-labels-add",
            "sync-label-ensure",
            "sync-issue-close",
        ],
    },
    Domain {
        name: "bridge",
        summary: "Fleet messaging through the message bridge: central sends messages or commands to an agent, a group or all; agents read their mailbox, answer and ack.",
        capabilities: &[Capability::Bridge],
        primary: Capability::Bridge,
        aliases: &[],
        subcommands: &[
            "send",
            "offer",
            "offers",
            "agents",
            "log",
            "pipeline",
            "directory",
            "credentials",
            "revoke",
            "mint-enroll",
            "enroll-tokens",
            "revoke-enroll",
            "wake-hooks",
            "mint-credential",
            "hello",
            "inbox",
            "post",
            "ack",
            "work",
            "exchange",
            "notes",
            "health",
        ],
    },
    Domain {
        name: "orgs",
        summary: "Turso-backed GitHub org, App and installation registry.",
        capabilities: &[Capability::Orgs],
        primary: Capability::Orgs,
        aliases: &[],
        subcommands: &["list", "sync"],
    },
    Domain {
        name: "kv",
        summary: "Key/value bytes for this session in the host-local store: get, set, list, delete (masking tombstone), clear-override, rebase and revert, per --namespace; snapshot and restore back up the whole host store. --global pins get, set, list and delete to the central store (#13316): authoritative-head reads and compare-and-swap writes; sync sweeps local intents to central, and namespace/blob administer the central plane.",
        capabilities: &[Capability::Kv],
        primary: Capability::Kv,
        aliases: &[],
        subcommands: &[
            "get",
            "set",
            "list",
            "delete",
            "clear-override",
            "rebase",
            "revert",
            "sync",
            "backup",
            "snapshot",
            "restore",
            "namespace",
            "grant",
            "blob",
        ],
    },
    Domain {
        name: "deploy",
        summary: "Deployable-unit ownership registry checks and deterministic affected-unit planning (deploy-units/v1, deploy-plan/v1, fu-hash/1).",
        capabilities: &[Capability::Deploy],
        primary: Capability::Deploy,
        aliases: &[],
        subcommands: &["plan", "registry"],
    },
    Domain {
        name: "id",
        summary: "Iroh-native ID transport (design #10391 pass 2): session-key mints this session's NodeId stamp (FLEET_ID_NODE_ID / FLEET_ID_SECRET, §4.1); proxy-mode reports the §4.2 mode rule and proxy moves bytes to an ID peer (modes 1-2; mode 3 is the initiator surface); serve-ws serves the §4.5 conversion envelope over WebSocket.",
        capabilities: &[Capability::Id],
        primary: Capability::Id,
        aliases: &[],
        subcommands: &[
            "session-key",
            "proxy-mode",
            "proxy",
            "serve-ws",
            "endpoint",
            "raw",
        ],
    },
    Domain {
        name: "opencode",
        summary: "OpenCode through fleet (design #10390 pass 1): endpoint reports the resolved target and its source (flag, [opencode] setting, FLEET_OPENCODE_ENDPOINT, standard http://127.0.0.1:13420); raw sends an exact path and body to it; session, model, generate, media and server are typed OpenCode API commands (slice S4); server info returns limited version and capability metadata.",
        capabilities: &[Capability::Tools],
        primary: Capability::Tools,
        aliases: &[],
        subcommands: &[
            "endpoint", "raw", "session", "model", "generate", "media", "server",
        ],
    },
    Domain {
        name: "openchamber",
        summary: "OpenChamber through fleet (design #10390 pass 1): endpoint reports the resolved target and its source (no fleet-owned standard, so it delegates to the openchamber CLI unless one is set); raw sends an exact path and body to it.",
        capabilities: &[Capability::Tools],
        primary: Capability::Tools,
        aliases: &[],
        subcommands: &["endpoint", "raw"],
    },
    Domain {
        name: "mcpx",
        summary: "mcpx through fleet (design #10390 pass 1): endpoint reports the resolved target and its source (no fleet-owned standard; mcpx owns its socket resolution unless one is set); raw sends an exact path and body to it.",
        capabilities: &[Capability::Tools],
        primary: Capability::Tools,
        aliases: &[],
        subcommands: &["endpoint", "raw"],
    },
    Domain {
        name: "mcp",
        summary: "Fleet as an MCP server (design #10405): serve --standalone speaks MCP over stdio, one tool per command of this build's effective domain set, named fleet_<domain>_<verb>; --attach-id / --attach-mcpx <endpoint> add another stdio MCP server's tools as id_<tool> / mcpx_<tool>, re-read on its list_changed, fleet_mcp_refresh or SIGHUP. Without --standalone (design #10393) it registers fleet into mcpx as fleet or fleet_<hostname> and becomes mcpx serve, exiting 69 naming --standalone when mcpx cannot be reached.",
        capabilities: &[Capability::McpServe],
        primary: Capability::McpServe,
        aliases: &[],
        subcommands: &["serve"],
    },
    Domain {
        name: "remote",
        summary: "Named connections to other fleet instances (design #10393 D3): add, remove, list, show and stats. Each remote holds an endpoint (ssh://, an http(s) URL or an iroh node ID), the fleet secret route that authenticates it (the name, never the value), a pinned peer identity that fails closed, and a promotable flag. ssh remotes dial today; running any subcommand on them with --on is a later slice.",
        capabilities: &[Capability::Remote],
        primary: Capability::Remote,
        aliases: &[],
        subcommands: &["add", "remove", "list", "show", "stats"],
    },
    Domain {
        name: "agent",
        summary: "The agent's front door: enrol an agent of any kind, check what this seat reaches, and take the next piece of work down the intake ladder (pushed command, queue, local shortlist, highest priority).",
        capabilities: &[Capability::Agent],
        primary: Capability::Agent,
        aliases: &[],
        subcommands: &["kinds", "enroll", "doctor", "next", "shortlist"],
    },
    Domain {
        name: "shell",
        summary: "Run a command, or open a shell, where builds belong: the laptop, a codespace, or here.",
        capabilities: &[Capability::Agent],
        primary: Capability::Agent,
        aliases: &[],
        subcommands: &["targets"],
    },
    Domain {
        name: "search",
        summary: "Atlas corpus search over the session history (Snowflake hybrid, via atlas-search).",
        capabilities: &[Capability::Search],
        primary: Capability::Search,
        aliases: &["atlas-search"],
        subcommands: &["search", "get-chunk", "serve", "backup"],
    },
    Domain {
        name: "cert",
        summary: "PKI/X.509: root and issuer CAs, leaf certificates, chains and bundles (alias: pki).",
        capabilities: &[Capability::Cert],
        primary: Capability::Cert,
        aliases: &["pki"],
        subcommands: &[
            "root",
            "issuer",
            "leaf",
            "ocsp",
            "revoke",
            "crl",
            "chain",
            "bundle",
            "format",
            "inventory",
            "key",
            "publish",
            "dns",
            "batch",
            "trust",
            "profile",
            "algorithms",
            "explain",
            "doctor",
        ],
    },
    Domain {
        name: "laptop-agent",
        summary: "Client for the laptop-agent daemon: run and manage jobs on the laptop.",
        capabilities: &[Capability::LaptopAgent],
        primary: Capability::LaptopAgent,
        aliases: &["laptop-agent"],
        subcommands: &[
            "health",
            "jobs",
            "kill",
            "exec-batch",
            "exec",
            "run",
            "poll",
            "fetch",
        ],
    },
    Domain {
        name: "commander",
        summary: "Tier T1 (commander/fleet) of the laptop route forms (#13717): run commands on the laptop through the Desktop Commander MCP endpoint.",
        capabilities: &[Capability::Commander],
        primary: Capability::Commander,
        aliases: &[],
        subcommands: &["health", "exec"],
    },
    Domain {
        name: "http",
        summary: "Tier T2 (http/fleet) of the laptop route forms (#13717): the laptop-agent daemon HTTP API as a fleet subcommand (HTTP legs only; never ssh).",
        capabilities: &[Capability::LaptopHttp],
        primary: Capability::LaptopHttp,
        aliases: &[],
        subcommands: &[
            "health", "jobs", "kill", "exec", "run", "sessions", "poll", "attach", "fetch",
        ],
    },
    Domain {
        name: "ssh",
        summary: "Tier T3 (ssh/fleet) of the laptop route forms (#13717): real SSH to the laptop under a binary-owned client contract (pinned host key, proxy CONNECT, fleet-owned multiplexing).",
        capabilities: &[Capability::LaptopSsh],
        primary: Capability::LaptopSsh,
        aliases: &[],
        subcommands: &["health", "sessions", "sweep", "exec", "close"],
    },
    Domain {
        name: "laptop",
        summary: "Tier T0 (tiered/fleet) of the laptop route forms (#13717): the generic tiered command - walks T1 -> T2 -> T3 and reports the serving tier; `fleet laptop tiers` prints the matrix.",
        capabilities: &[Capability::Laptop],
        primary: Capability::Laptop,
        aliases: &[],
        subcommands: &["tiers", "exec"],
    },
    Domain {
        name: "host",
        summary: "Manage Fleet hosts (connect/sync/repair daemons, list/show/selftest/telemetry via fleet-hosted) or resolve a host name through the machine registry and fleet-pool (#14716); `fleet host laptop` resolves the amd record.",
        capabilities: &[Capability::Laptop],
        primary: Capability::Laptop,
        aliases: &[],
        subcommands: &[
            "connect",
            "sync",
            "repair",
            "list",
            "show",
            "selftest",
            "telemetry",
        ],
    },
    Domain {
        name: "actions",
        summary: "Live short-lived exec sessions inside GitHub Actions runners (#13774), coordinator-handed-off: start a session in a runner, run commands in it, stream its IO, renew or extend its lease, close it.",
        capabilities: &[Capability::Actions],
        primary: Capability::Actions,
        aliases: &[],
        subcommands: &["exec", "agent", "put"],
    },
    Domain {
        name: "enroll",
        summary: "Enroll a host or MCP client (RFC 8628 device QR, OAuth 2.1 browser PKCE, manual client credentials, or shortlink).",
        capabilities: &[Capability::Enroll],
        primary: Capability::Enroll,
        aliases: &[],
        subcommands: &[],
    },
];

/// Look a domain up by canonical name.
pub fn domain(name: &str) -> Option<&'static Domain> {
    DOMAINS.iter().find(|d| d.name == name)
}

/// Where an argv0 alias routes: the domain, plus a fixed first argument
/// the alias implies (e.g. `queue-broker` means `serve queue-broker`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AliasRoute {
    pub domain: &'static str,
    pub implied_arg: Option<&'static str>,
}

/// The §3 argv0 map. Aliases not listed here are not multicall names.
pub fn alias_route(argv0: &str) -> Option<AliasRoute> {
    match argv0 {
        "repo-queue" => Some(AliasRoute {
            domain: "queue",
            implied_arg: None,
        }),
        "queue-broker" => Some(AliasRoute {
            domain: "serve",
            implied_arg: Some("queue-broker"),
        }),
        "secrets-broker" => Some(AliasRoute {
            domain: "serve",
            implied_arg: Some("secrets-broker"),
        }),
        "laptop-agent-broker" => Some(AliasRoute {
            domain: "proxy",
            implied_arg: Some("serve"),
        }),
        "atlas-search" => Some(AliasRoute {
            domain: "search",
            implied_arg: None,
        }),
        "laptop-agent" => Some(AliasRoute {
            domain: "laptop-agent",
            implied_arg: None,
        }),
        "pki" => Some(AliasRoute {
            domain: "cert",
            implied_arg: None,
        }),
        _ => None,
    }
}

/// Every argv0 name the multicall dispatch recognizes, including `fleet`
/// itself and the hyphenated variant names.
pub fn is_known_invocation_name(name: &str) -> bool {
    name == "fleet" || Variant::from_invocation_name(name).is_some() || alias_route(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_ids_are_unique_and_stable() {
        let mut ids: Vec<&str> = Capability::ALL.iter().map(|c| c.id()).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "capability ids must be unique");
        assert!(ids.contains(&"proxy-connect"));
        assert!(ids.contains(&"proxy-raw-splice"));
        assert!(ids.contains(&"queue"));
    }

    #[test]
    fn variant_profiles_nest() {
        // connect ⊂ serve ⊂ full — names narrow, profiles must too.
        let full = full_capabilities();
        let serve = serve_capabilities();
        let connect = connect_capabilities();
        assert!(connect.is_subset(&serve));
        assert!(serve.is_subset(&full));
        assert_eq!(full.len(), Capability::ALL.len());
    }

    #[test]
    fn every_domain_primary_is_in_its_surface() {
        for d in DOMAINS {
            assert!(
                d.capabilities.contains(&d.primary),
                "domain {} primary {:?} not in its capabilities",
                d.name,
                d.primary
            );
        }
    }

    #[test]
    fn aliases_route_to_real_domains() {
        for name in [
            "repo-queue",
            "queue-broker",
            "secrets-broker",
            "laptop-agent-broker",
            "atlas-search",
            "laptop-agent",
            "pki",
        ] {
            let route = alias_route(name).unwrap_or_else(|| panic!("alias {name} must route"));
            assert!(
                domain(route.domain).is_some(),
                "alias {name} routes to unknown domain {}",
                route.domain
            );
        }
        assert!(alias_route("fleet").is_none());
        assert!(alias_route("bogus").is_none());
    }

    #[test]
    fn domain_aliases_match_the_argv0_map() {
        // The per-domain alias lists (rendered in help) and the routing
        // table are two views of one fact; keep them in lockstep.
        for d in DOMAINS {
            for alias in d.aliases {
                let route = alias_route(alias)
                    .unwrap_or_else(|| panic!("domain {} alias {alias} does not route", d.name));
                assert_eq!(route.domain, d.name, "alias {alias} routes elsewhere");
            }
        }
    }

    // Oracle: smoke.sh FULL_CAPS prefix ordering + P1-2/P1-3 registry contract.
    #[test]
    fn oracle_enroll_capability_is_appended_and_host_subcommands_registered() {
        assert_eq!(Capability::ALL.last(), Some(&Capability::Enroll));
        assert_eq!(Capability::Enroll.id(), "enroll");
        assert!(!serve_capabilities().contains(&Capability::Enroll));
        assert!(!connect_capabilities().contains(&Capability::Enroll));
        assert!(full_capabilities().contains(&Capability::Enroll));

        let enroll = domain("enroll").expect("enroll domain registered");
        assert_eq!(enroll.primary, Capability::Enroll);
        assert_eq!(enroll.capabilities, &[Capability::Enroll]);

        let host = domain("host").expect("host domain registered");
        assert_eq!(
            host.subcommands,
            &[
                "connect",
                "sync",
                "repair",
                "list",
                "show",
                "selftest",
                "telemetry",
            ]
        );
    }
}
