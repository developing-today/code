//! fleet — one multicall binary for the fleet's tools
//! (epic developing-today/code#5412; design note
//! doc/2026-11-04T11-45-48Z_design_fleet_multicall_binary/).
//!
//! Step 1 (#5429) built the skeleton: the platform crates, this
//! dispatch layer, the capability-stub machinery, and the variant
//! builds. Step 2 (#5430) landed the first real domain — queue: the
//! repo-queue client and the queue-broker / secrets-broker serve
//! roles run for real below; step 3 (#5431) the proxy domain; step 4
//! (#5432) the dispatch thin client; step 6 (#5554) the secrets verb;
//! step 5 (#5433) the search client domain, with its serve role
//! (`fleet serve search`, the Atlas service) following in #5604.
//! The cert domain (#9157, fleet CA program #9155) landed later:
//! `fleet cert` (alias `fleet pki`) — PKI/X.509 roots, issuers,
//! leaves, chains and bundles over the fleet-cert library crate. A
//! compiled-in domain that has
//! not landed yet answers with the "not implemented yet" form of
//! the stub — but the *surface* is complete and honest: every
//! variant renders the full registry, and every missing capability
//! answers with a branchable stub, never a parser error.
//!
//! Dispatch order (§3), extended by Refinement A (name-scoping):
//!
//!   argv0 alias → domain route
//!   argv0 variant name (`fleet-serve`/`fleet-connect`) → root dispatch
//!     with that profile as a capability ceiling (narrow, never widen)
//!   argv0 `fleet` → root dispatch
//!   domain → capability compiled in? in profile? not config-disabled?
//!     → domain (step 1: the not-implemented stub) : capability stub
//!   unknown name → usage error, exit 2
//!
//! Exit codes: 0 ok · 2 usage/unknown (clap's code) · **69**
//! `EX_UNAVAILABLE` for every capability stub (D3) — "not here", with
//! the text saying why: not in this build, narrowed out by this name,
//! disabled by config, or not implemented yet.
//!
//! The top-level dispatch is hand-rolled rather than clap: it must
//! behave identically in every variant — including the tiny connect
//! build, where the full registry and the stub machinery are the
//! product — and multicall routing happens before any per-domain
//! parsing exists. Domains adopt their own parsers as they land.

use fleet_registry::{
    Capability, CapabilitySet, Domain, Variant, alias_route, capability_set, domain,
    is_known_invocation_name,
};

#[cfg(feature = "secrets")]
mod secrets;

#[cfg(feature = "gh")]
mod gh;

#[cfg(feature = "actions")]
mod actions;
#[cfg(feature = "commander")]
mod commander;
#[cfg(feature = "deploy")]
mod deploy_cmd;
#[cfg(feature = "enroll")]
mod enroll;
#[cfg(any(
    feature = "commander",
    feature = "http",
    feature = "ssh",
    feature = "laptop"
))]
mod forms;
#[cfg(feature = "gh")]
mod gh_cache;
#[cfg(feature = "gh")]
mod gh_closure;
#[cfg(feature = "gh")]
mod gh_content_ledger;
#[cfg(feature = "gh")]
mod gh_content_throttle;
#[cfg(feature = "gh")]
mod gh_guard;
#[cfg(feature = "gh")]
mod gh_metadata;
#[cfg(feature = "gh")]
mod gh_sync;
#[cfg(feature = "host")]
mod host;
#[cfg(any(feature = "enroll", feature = "host"))]
mod host_creds;
#[cfg(feature = "host")]
mod host_telemetry;
#[cfg(feature = "http")]
mod http;
#[cfg(feature = "id")]
mod id_key;
#[cfg(feature = "id")]
mod id_postcard;
#[cfg(feature = "id")]
mod id_proxy;
#[cfg(feature = "id")]
mod id_serve;
#[cfg(feature = "id")]
mod id_stream;
mod invocation_ledger;
#[cfg(feature = "kv")]
mod kv;
#[cfg(feature = "laptop")]
mod laptop;
#[cfg(feature = "mcp-serve")]
mod mcp;
#[allow(dead_code)]
mod qr;
#[cfg(feature = "release")]
mod release_cli;
#[cfg(feature = "remote")]
mod remote;
mod session_state;
#[cfg(feature = "ssh")]
mod ssh;
#[cfg(feature = "tools")]
mod tools;

#[allow(dead_code)]
// the derivation runs in build.rs (which includes this module by path); the binary itself consumes only the baked FLEET_DERIVED_VERSION value, plus these unit tests
mod derived_version;

// The version core (derivation v2, #25900): the tag-version algebra of
// the landed spec. The deploy engine that drives it lands in later
// series items (#25901/#25902); here `fleet version` / `fleet
// capabilities` report the core's analysis of this build's own
// derived version.
mod version_core;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SOURCE_REV: &str = env!("FLEET_SOURCE_REV");
/// The derived per-app version (#8566; derivation in
/// `derived_version.rs`, baked by build.rs from the app's tags,
/// with `$FLEET_DERIVED_VERSION` as the packaged-build channel —
/// the same channel shape as `FLEET_SOURCE_REV`).
const DERIVED_VERSION: &str = env!("FLEET_DERIVED_VERSION");

const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
/// D3: sysexits.h `EX_UNAVAILABLE` — "a service is unavailable",
/// precisely the semantics of a capability that is not in this artifact.
const EXIT_UNAVAILABLE: i32 = 69;

/// The capabilities this artifact was compiled with (its Cargo feature
/// set). `proxy-connect` is unconditional: it is in every variant (§2).
fn compiled_capabilities() -> CapabilitySet {
    let mut caps = capability_set(&[Capability::ProxyConnect, Capability::ProxyRawSplice]);
    if cfg!(feature = "proxy-serve") {
        caps.insert(Capability::ProxyServe);
    }
    if cfg!(feature = "queue") {
        caps.insert(Capability::Queue);
    }
    if cfg!(feature = "queue-broker") {
        caps.insert(Capability::QueueBroker);
    }
    if cfg!(feature = "secrets-broker") {
        caps.insert(Capability::SecretsBroker);
    }
    if cfg!(feature = "search") {
        caps.insert(Capability::Search);
    }
    if cfg!(feature = "search-serve") {
        caps.insert(Capability::SearchServe);
    }
    if cfg!(feature = "dispatch") {
        caps.insert(Capability::Dispatch);
    }
    if cfg!(feature = "orgs") {
        caps.insert(Capability::Orgs);
    }
    if cfg!(feature = "kv") {
        caps.insert(Capability::Kv);
    }
    if cfg!(feature = "deploy") {
        caps.insert(Capability::Deploy);
    }
    if cfg!(feature = "mcp-serve") {
        caps.insert(Capability::McpServe);
    }
    if cfg!(feature = "remote") {
        caps.insert(Capability::Remote);
    }
    if cfg!(feature = "dispatch-test") {
        caps.insert(Capability::DispatchTest);
    }
    if cfg!(feature = "laptop-agent") {
        caps.insert(Capability::LaptopAgent);
    }
    if cfg!(feature = "commander") {
        caps.insert(Capability::Commander);
    }
    if cfg!(feature = "http") {
        caps.insert(Capability::LaptopHttp);
    }
    if cfg!(feature = "ssh") {
        caps.insert(Capability::LaptopSsh);
    }
    if cfg!(feature = "laptop") {
        caps.insert(Capability::Laptop);
    }
    if cfg!(feature = "secrets") {
        caps.insert(Capability::Secrets);
    }
    if cfg!(feature = "gh") {
        caps.insert(Capability::Gh);
    }
    if cfg!(feature = "bridge") {
        caps.insert(Capability::Bridge);
    }
    if cfg!(feature = "agent") {
        caps.insert(Capability::Agent);
    }
    if cfg!(feature = "cert") {
        caps.insert(Capability::Cert);
    }
    if cfg!(feature = "actions") {
        caps.insert(Capability::Actions);
    }
    if cfg!(feature = "id") {
        caps.insert(Capability::Id);
    }
    if cfg!(feature = "tools") {
        caps.insert(Capability::Tools);
    }
    if cfg!(feature = "enroll") {
        caps.insert(Capability::Enroll);
    }
    caps
}

/// The shipped variant this artifact's feature set corresponds to.
fn build_variant(compiled: &CapabilitySet) -> Option<Variant> {
    if *compiled == Variant::Full.capabilities() {
        Some(Variant::Full)
    } else if *compiled == Variant::Serve.capabilities() {
        Some(Variant::Serve)
    } else if *compiled == Variant::Connect.capabilities() {
        Some(Variant::Connect)
    } else {
        None
    }
}

fn build_name(compiled: &CapabilitySet) -> String {
    match build_variant(compiled) {
        Some(v) => v.name().to_string(),
        None => "fleet-custom".to_string(),
    }
}

/// Why a capability is not usable by this invocation, in check order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CapState {
    Available,
    NotInBuild,
    NarrowedByName,
    DisabledByConfig,
}

/// The invocation's whole surface: what was compiled, what the name
/// allows, what config disables.
struct Surface {
    compiled: CapabilitySet,
    profile: Option<Variant>,
    effective: CapabilitySet,
    config: fleet_config::Config,
}

impl Surface {
    fn new(profile: Option<Variant>, config: fleet_config::Config) -> Surface {
        let compiled = compiled_capabilities();
        let effective = match profile {
            Some(v) => compiled.intersection(&v.capabilities()).copied().collect(),
            None => compiled.clone(),
        };
        Surface {
            compiled,
            profile,
            effective,
            config,
        }
    }

    fn cap_state(&self, cap: Capability, domain_name: &str) -> CapState {
        if !self.compiled.contains(&cap) {
            CapState::NotInBuild
        } else if !self.effective.contains(&cap) {
            CapState::NarrowedByName
        } else if !self.config.domain_enabled(domain_name) {
            CapState::DisabledByConfig
        } else {
            CapState::Available
        }
    }

    fn domain_state(&self, d: &Domain) -> CapState {
        self.cap_state(d.primary, d.name)
    }

    /// Capabilities this invocation can actually use: effective, minus
    /// the surfaces of config-disabled domains.
    fn usable(&self) -> CapabilitySet {
        let mut set = self.effective.clone();
        for d in fleet_registry::DOMAINS {
            if !self.config.domain_enabled(d.name) {
                for cap in d.capabilities {
                    set.remove(cap);
                }
            }
        }
        set
    }
}

fn format_caps(caps: &CapabilitySet) -> String {
    if caps.is_empty() {
        return "none".to_string();
    }
    caps.iter().map(|c| c.id()).collect::<Vec<_>>().join(", ")
}

/// The §3 stub block, one form per reason. Always to stderr, always
/// exit 69; the first line names the domain and the reason class, the
/// second lists what this invocation *can* do.
fn stub(surface: &Surface, domain_name: &str, state: &CapState, invoked_as: &str) -> i32 {
    let build = build_name(&surface.compiled);
    let caps = format_caps(&surface.usable());
    let mut out = String::new();
    match state {
        CapState::NotInBuild => {
            out.push_str(&format!(
                "fleet: this build does not include '{domain_name}'.\n"
            ));
            out.push_str(&format!("Enabled capabilities: {caps}.\n"));
            out.push_str(&format!("This is the {build} build ({VERSION})."));
            if build != "fleet" {
                out.push_str(" The full build is 'fleet'.");
            }
            out.push('\n');
        }
        CapState::NarrowedByName => {
            let profile = surface.profile.map(|v| v.name()).unwrap_or("fleet-connect");
            out.push_str(&format!(
                "fleet: invoked as '{invoked_as}', this build does not include '{domain_name}'.\n"
            ));
            out.push_str(&format!("Enabled capabilities: {caps}.\n"));
            out.push_str(&format!(
                "This is the {build} build ({VERSION}), name-scoped to the {profile} profile. \
                 Invoked as 'fleet' it carries the full surface.\n"
            ));
        }
        CapState::DisabledByConfig => {
            out.push_str(&format!(
                "fleet: '{domain_name}' is disabled by config on this host.\n"
            ));
            out.push_str(&format!("Enabled capabilities: {caps}.\n"));
            out.push_str(&format!(
                "This is the {build} build ({VERSION}). Re-enable '{domain_name}' under [domains] in {}.\n",
                fleet_config::Config::file_path().display()
            ));
        }
        CapState::Available => {
            // Compiled in, nothing behind it yet: the not-implemented state.
            out.push_str(&format!(
                "fleet: '{domain_name}' is included in this build but not implemented yet.\n"
            ));
            out.push_str(&format!("Enabled capabilities: {caps}.\n"));
            out.push_str(&format!(
                "This is the {build} build ({VERSION}). '{domain_name}' is not implemented in this build.\n"
            ));
        }
    }
    eprint!("{out}");
    EXIT_UNAVAILABLE
}

/// `fleet version` — the surface the census found missing (§1):
/// workspace version + enabled capability list + source rev.
fn print_version(surface: &Surface, invoked_as: &str) {
    let build = build_name(&surface.compiled);
    println!("fleet {VERSION}");
    match surface.profile {
        Some(v) => println!(
            "Build: {build} (invoked as {invoked_as}; surface narrowed to the {} profile)",
            v.name()
        ),
        None => println!("Build: {build}"),
    }
    println!("Derived version: {DERIVED_VERSION}");
    match version_core::analyze_version(DERIVED_VERSION) {
        Some(analysis) => println!("Version core: {}", analysis.summary()),
        None => println!("Version core: unparseable under the version algebra"),
    }
    println!("Source rev: {SOURCE_REV}");
    println!("Enabled capabilities: {}", format_caps(&surface.usable()));
}

/// `fleet capabilities` — the registry as JSON, for agents.
fn print_capabilities(surface: &Surface, invoked_as: &str) {
    let build = build_name(&surface.compiled);
    let domains: Vec<serde_json::Value> = fleet_registry::DOMAINS
        .iter()
        .map(|d| {
            let state = match surface.domain_state(d) {
                CapState::Available => "available",
                CapState::NotInBuild => "not-in-build",
                CapState::NarrowedByName => "narrowed-by-name",
                CapState::DisabledByConfig => "disabled-by-config",
            };
            serde_json::json!({
                "name": d.name,
                "summary": d.summary,
                "aliases": d.aliases,
                "capabilities": d.capabilities.iter().map(|c| c.id()).collect::<Vec<_>>(),
                "available": surface.domain_state(d) == CapState::Available,
                "state": state,
            })
        })
        .collect();
    let doc = serde_json::json!({
        "build": {
            "name": build,
            "version": VERSION,
            "derived_version": DERIVED_VERSION,
            "version_core": version_core::analyze_version(DERIVED_VERSION).map(|a| {
                serde_json::json!({
                    "kind": match a.kind {
                        version_core::VersionKind::Clean => "clean",
                        version_core::VersionKind::MintedPrerelease => "minted-prerelease",
                        version_core::VersionKind::DerivedPrerelease => "derived-prerelease",
                    },
                    "core": a.core.to_string(),
                    "counter": a.counter,
                    "branch": a.branch,
                    "sha": a.sha,
                    "actor": a.actor,
                    "datetime": a.datetime,
                    "run": a.run,
                    "attempt": a.attempt,
                    "dirty": a.dirty,
                })
            }),
            "source_rev": SOURCE_REV,
            "invoked_as": invoked_as,
            "profile": surface.profile.map(|v| v.name()),
        },
        "capabilities": surface.usable().iter().map(|c| c.id()).collect::<Vec<_>>(),
        "compiled_capabilities": surface.compiled.iter().map(|c| c.id()).collect::<Vec<_>>(),
        "compatibility_contracts": fleet_registry::compatibility_contracts_for(
            fleet_registry::DOMAINS
                .iter()
                .find(|d| d.name == "laptop-agent")
                .is_some_and(|d| surface.domain_state(d) == CapState::Available),
        ),
        "domains": domains,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string())
    );
}

fn state_mark(state: &CapState) -> &'static str {
    match state {
        CapState::Available => "",
        CapState::NotInBuild => " [not in this build]",
        CapState::NarrowedByName => " [narrowed out by this name]",
        CapState::DisabledByConfig => " [disabled by config]",
    }
}

/// `--help` — the FULL registry on every variant (§3), absent domains
/// marked. This is registry data; it renders identically everywhere.
fn print_help(surface: &Surface) {
    print!("{}", help_text(surface));
}

fn help_text(surface: &Surface) -> String {
    let mut out = String::new();
    let build = build_name(&surface.compiled);
    out.push_str(&format!(
        "fleet {VERSION} — one multicall binary for the fleet's tools (build: {build})\n\n"
    ));
    out.push_str("Usage: fleet <domain> [args...]\n");
    out.push_str("       fleet <command>\n\n");
    out.push_str("Domains (the full registry — every build knows every domain):\n");
    let width = fleet_registry::DOMAINS
        .iter()
        .map(|d| d.name.len())
        .max()
        .unwrap_or(0);
    for d in fleet_registry::DOMAINS {
        let mark = state_mark(&surface.domain_state(d));
        let aliases = if d.aliases.is_empty() {
            String::new()
        } else {
            format!("  [aliases: {}]", d.aliases.join(", "))
        };
        out.push_str(&format!(
            "  {:<width$}  {}{}{}\n",
            d.name,
            d.summary,
            aliases,
            mark,
            width = width
        ));
    }
    out.push_str("\nBuilt-in commands:\n");
    out.push_str(
        "  init           Autostart this host's roles per the [host] manifest (no-op when running)\n",
    );
    out.push_str(
        "  session bind   Validate and persist an explicit or inherited session identity\n",
    );
    out.push_str(
        "  version        Print version, enabled capabilities, and source rev (or query lines)\n",
    );
    out.push_str("  pre-release    Mint -dev.N+meta prerelease tags only (spec §7.2)\n");
    out.push_str("  release        Promote or release verified units with atomic tags + ledger\n");
    out.push_str(
        "  build          Stamp derived local build version (R-PRE-5; no local compile)\n",
    );
    out.push_str("  capabilities   Print the registry and this build's capabilities as JSON\n");
    out.push_str("  help [domain]  Show this help, or one domain's help\n\n");
    out.push_str("A domain this invocation cannot use answers with a stub and exit code 69.\n");
    out
}

/// One domain's help — also registry data, always available (§3 help
/// pointers), whatever the build.
fn print_domain_help(surface: &Surface, d: &Domain) {
    println!("fleet {} — {}", d.name, d.summary);
    println!();
    println!("Usage: fleet {} <command> [args...]", d.name);
    if !d.aliases.is_empty() {
        println!("Aliases (argv0): {}", d.aliases.join(", "));
    }
    if !d.subcommands.is_empty() {
        println!("Commands: {}", d.subcommands.join(", "));
    }
    let status = match surface.domain_state(d) {
        CapState::Available => match d.name {
            "queue" => "included in this build",
            "dispatch" => "included in this build",
            "dispatch-test" => "included in this build",
            "secrets" => "included in this build",
            "search" => "included in this build (options: fleet search --help)",
            "proxy" => "included in this build",
            "bridge" => "included in this build (options: fleet bridge <command> --help)",
            "cert" => "included in this build (options: fleet cert <command> --help)",
            "agent" => "included in this build (options: fleet agent --help)",
            "shell" => "included in this build (options: fleet shell --help)",
            "gh" => "included in this build",
            "opencode" | "openchamber" | "mcpx" => {
                "included in this build (options: fleet <tool> endpoint --help)"
            }
            "laptop-agent" => "included in this build",
            "host" => "included in this build (options: fleet host --help)",
            "enroll" => "included in this build (options: fleet enroll --help)",
            "serve" => {
                "included in this build (queue-broker, secrets-broker, search and proxy roles)"
            }
            _ => "included in this build",
        },
        CapState::NotInBuild => {
            "not in this build — invoking it prints the capability stub (exit 69)"
        }
        CapState::NarrowedByName => {
            "narrowed out by this invocation name — invoking it prints the capability stub (exit 69)"
        }
        CapState::DisabledByConfig => "disabled by config on this host (exit 69 if invoked)",
    };
    println!("Status: {status}");
}

/// Resolve a root-level subcommand name to its domain. Canonical
/// names come from the registry; `pki` is the cert domain's
/// documented alias (spec §6: `fleet pki ...` ≡ `fleet cert ...`),
/// the same name the argv0 map routes to cert.
fn resolve_domain(name: &str) -> Option<&'static Domain> {
    match domain(name) {
        Some(d) => Some(d),
        None if name == "pki" => domain("cert"),
        None => None,
    }
}

fn usage_error(message: &str) -> i32 {
    eprintln!("error: {message}");
    eprintln!();
    eprintln!("Usage: fleet <domain> [args...]");
    eprintln!();
    eprintln!("For the full domain registry, run: fleet --help");
    EXIT_USAGE
}

/// The capability a concrete domain invocation needs.
fn required_capability(d: &Domain, args: &[String]) -> Result<Capability, i32> {
    match d.name {
        "serve" => {
            let role = args.first().map(|s| s.as_str());
            match role {
                Some("queue-broker") => Ok(Capability::QueueBroker),
                Some("secrets-broker") => Ok(Capability::SecretsBroker),
                Some("search") => Ok(Capability::SearchServe),
                Some("proxy") => Ok(Capability::ProxyServe),
                _ => Err(usage_error(
                    "'fleet serve' needs a role: queue-broker, secrets-broker, search, or proxy",
                )),
            }
        }
        // `search serve` (and so the standalone `atlas-search serve`
        // argv0 spelling) is the same service role as `serve search`
        // (#5604); every other search argument is the client surface.
        "search" if args.first().map(|s| s.as_str()) == Some("serve") => {
            Ok(Capability::SearchServe)
        }
        "proxy" => {
            let sub = args.first().map(|s| s.as_str());
            match sub {
                Some("serve") => Ok(Capability::ProxyServe),
                Some("connect") | Some("init") | Some("ssh") | Some("get") | Some("put")
                | Some("copy") => Ok(Capability::ProxyConnect),
                Some("splice") => Ok(Capability::ProxyRawSplice),
                _ => Err(usage_error(
                    "'fleet proxy' needs a command: serve, connect, init, ssh, splice, get, put, or copy",
                )),
            }
        }
        // #10390 S1: the shared pass-1 adapter verbs on the existing
        // id domain need the tools capability, not the iroh key surface.
        "id" if args
            .first()
            .is_some_and(|a| matches!(a.as_str(), "endpoint" | "raw")) =>
        {
            Ok(Capability::Tools)
        }
        _ => Ok(d.primary),
    }
}

fn is_help_flag(arg: &str) -> bool {
    matches!(arg, "--help" | "-h" | "help")
}

/// Does this domain invocation ask for the domain help? The plain form
/// puts the flag first (`fleet queue --help`). The `serve` domain's
/// first argument is a role, so its help flag sits one position later
/// (`fleet serve queue-broker --help`) — and the argv0 aliases
/// (`queue-broker --help`) land in exactly that shape after the implied
/// arg is prepended. The broker entry points take no arguments, so a
/// help flag they never see would otherwise start the daemon (#5488).
fn wants_domain_help(d: &Domain, args: &[String]) -> bool {
    if args.first().is_some_and(|a| is_help_flag(a)) {
        return true;
    }
    d.name == "serve" && args.get(1).is_some_and(|a| is_help_flag(a))
}

/// A broker role is a complete invocation: the broker entry point has
/// no argument parser, so reject a trailing argument rather than silently
/// starting the daemon with it discarded.
fn broker_argument_error(d: &Domain, args: &[String]) -> Option<String> {
    if d.name != "serve" {
        return None;
    }
    if parse_serve_list(args).is_some() {
        return None;
    }
    let role = args.first()?.as_str();
    if !matches!(role, "queue-broker" | "secrets-broker") {
        return None;
    }
    args.get(1)
        .map(|extra| format!("unexpected argument '{extra}' for 'fleet serve {role}'"))
}
/// The arguments after the role name when this invocation is the
/// search service role, in either spelling: `serve search ...` or
/// `search serve ...` (the `atlas-search serve` argv0 route).
#[cfg(feature = "search-serve")]
fn search_serve_tail<'a>(d: &Domain, args: &'a [String]) -> Option<&'a [String]> {
    let first = args.first().map(|s| s.as_str());
    match (d.name, first) {
        ("serve", Some("search")) | ("search", Some("serve")) => Some(&args[1..]),
        _ => None,
    }
}

/// One role of the `serve` domain, spelled as its registry token
/// (#6264, design #5698).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServeRole {
    QueueBroker,
    SecretsBroker,
    Search,
    Proxy,
}

impl ServeRole {
    fn from_token(token: &str) -> Option<ServeRole> {
        match token {
            "queue-broker" => Some(ServeRole::QueueBroker),
            "secrets-broker" => Some(ServeRole::SecretsBroker),
            "search" => Some(ServeRole::Search),
            "proxy" => Some(ServeRole::Proxy),
            _ => None,
        }
    }

    fn token(self) -> &'static str {
        match self {
            ServeRole::QueueBroker => "queue-broker",
            ServeRole::SecretsBroker => "secrets-broker",
            ServeRole::Search => "search",
            ServeRole::Proxy => "proxy",
        }
    }

    fn capability(self) -> Capability {
        match self {
            ServeRole::QueueBroker => Capability::QueueBroker,
            ServeRole::SecretsBroker => Capability::SecretsBroker,
            ServeRole::Search => Capability::SearchServe,
            ServeRole::Proxy => Capability::ProxyServe,
        }
    }
}

/// The complete current serve set (#6264): every role the serve
/// domain can run today. The serve list can express all of them in
/// one invocation — Drew's "equivalent of all" acceptance criterion
/// on design #5698 — and `serve_set_covers_every_serve_token` in the
/// tests pins this list to the tokens `required_capability` accepts.
const SERVE_SET: [ServeRole; 4] = [
    ServeRole::QueueBroker,
    ServeRole::SecretsBroker,
    ServeRole::Search,
    ServeRole::Proxy,
];

/// Parse a multi-role serve list (design #5698 option (i), impl
/// #6264): `fleet serve <role> [<role> ...]` with two or more
/// distinct role tokens and nothing else.
///
/// Returns None when the invocation is not a list — a single role,
/// or a role followed by its own tail (the search role's flags, a
/// help flag) — so those keep the existing single-role paths and
/// their per-role argument rules. Returns Some(Err) when the first
/// two tokens are roles but the rest of the list is malformed (a
/// stray token or a duplicate role): a list is validated as a
/// whole, never partially started.
fn parse_serve_list(args: &[String]) -> Option<Result<Vec<ServeRole>, String>> {
    if args.len() < 2 {
        return None;
    }
    ServeRole::from_token(&args[0])?;
    ServeRole::from_token(&args[1])?;
    let mut roles: Vec<ServeRole> = Vec::new();
    for token in args {
        match ServeRole::from_token(token) {
            Some(role) => {
                if roles.contains(&role) {
                    return Some(Err(format!(
                        "duplicate role '{token}' in 'fleet serve' list"
                    )));
                }
                roles.push(role);
            }
            None => {
                return Some(Err(format!(
                    "unexpected argument '{token}' in 'fleet serve' list: a serve list is role tokens only ({})",
                    SERVE_SET
                        .iter()
                        .map(|r| r.token())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
    }
    Some(Ok(roles))
}

/// Run one serve role in the calling thread. Only reached after the
/// role's capability state checked out Available, so a feature that
/// is not compiled in is unreachable here.
fn run_serve_role(role: ServeRole, config: &fleet_config::Config) -> i32 {
    match role {
        ServeRole::QueueBroker => {
            #[cfg(feature = "queue-broker")]
            {
                fleet_queue::queue_broker::run()
            }
            #[cfg(not(feature = "queue-broker"))]
            {
                unreachable!("queue-broker role gated by capability before spawn")
            }
        }
        ServeRole::SecretsBroker => {
            #[cfg(feature = "secrets-broker")]
            {
                fleet_queue::secrets_broker::run()
            }
            #[cfg(not(feature = "secrets-broker"))]
            {
                unreachable!("secrets-broker role gated by capability before spawn")
            }
        }
        ServeRole::Search => {
            #[cfg(feature = "search-serve")]
            {
                fleet_search::serve::run(&[])
            }
            #[cfg(not(feature = "search-serve"))]
            {
                unreachable!("search role gated by capability before spawn")
            }
        }
        ServeRole::Proxy => {
            #[cfg(feature = "proxy-serve")]
            {
                // Co-hosted: the proxy's idle-exit is disabled so an
                // idle proxy cannot exit the shared process (#8394
                // Codex P1); the supervisor above owns the lifetime.
                fleet_proxy::serve::run_cohosted(config)
            }
            #[cfg(not(feature = "proxy-serve"))]
            {
                unreachable!("proxy role gated by capability before spawn")
            }
        }
    }
}

/// Run a validated multi-role serve list in this one process
/// (#6264): every role's existing blocking serve loop on its own
/// thread, supervised from here. All roles are capability-checked
/// before anything binds — a role this invocation cannot run stubs
/// the whole list (exit 69) with no partial start. A role thread
/// that returns or panics is fatal to the process (the external
/// supervisor restarts the unit, per design #5698): the exit code
/// is the role's own when it reported one, else 1, and the role is
/// named on stderr either way.
fn run_serve_list(surface: &Surface, roles: &[ServeRole], invoked_as: &str) -> i32 {
    for role in roles {
        let state = surface.cap_state(role.capability(), "serve");
        if state != CapState::Available {
            eprintln!(
                "fleet serve: role '{}' cannot run in this invocation",
                role.token()
            );
            return stub(surface, "serve", &state, invoked_as);
        }
    }
    println!(
        "fleet serve: starting {} roles in one process: {}",
        roles.len(),
        roles
            .iter()
            .map(|r| r.token())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut handles = Vec::new();
    for role in roles {
        let role = *role;
        let config = surface.config.clone();
        handles.push((
            role,
            std::thread::spawn(move || run_serve_role(role, &config)),
        ));
    }
    loop {
        // The position scan's borrow ends before the finished
        // handle is taken out of the vector.
        let finished = handles.iter().position(|(_, h)| h.is_finished());
        if let Some(pos) = finished {
            let (role, handle) = handles
                .into_iter()
                .nth(pos)
                .expect("position was just observed");
            // The process exits with this role's outcome, which
            // ends the sibling threads with it.
            let code = match handle.join() {
                Ok(code) => code,
                Err(_) => {
                    eprintln!("fleet serve: role '{}' panicked", role.token());
                    return 1;
                }
            };
            if code == EXIT_OK {
                eprintln!(
                    "fleet serve: role '{}' exited; shutting the serve list down",
                    role.token()
                );
                return 1;
            }
            eprintln!(
                "fleet serve: role '{}' exited with code {code}; shutting the serve list down",
                role.token()
            );
            return code;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Run one domain invocation (also the argv0-alias landing pad).
fn run_domain(surface: &Surface, d: &Domain, args: &[String], invoked_as: &str) -> i32 {
    run_domain_with_initializer(surface, d, args, invoked_as, session_state::initialize)
}

fn run_domain_with_initializer(
    surface: &Surface,
    d: &Domain,
    args: &[String],
    invoked_as: &str,
    initialize: impl FnOnce(Option<&str>) -> Result<Option<String>, String>,
) -> i32 {
    // The search role takes real flags, so its own usage answers
    // `--help` wherever the role is actually usable; elsewhere the
    // flag falls through to the registry's domain help below.
    #[cfg(feature = "search-serve")]
    if let Some(tail) = search_serve_tail(d, args)
        && tail.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::SearchServe, d.name) == CapState::Available
    {
        println!("{}", fleet_search::serve::SERVE_USAGE);
        return EXIT_OK;
    }
    // The search client's own usage answers `fleet search --help`
    // (#12782): the registry's domain help names the verbs but not
    // the flags a cold session needs, and the client surface is
    // the documented one — the same carve-out the search serve
    // role gets above (#6400).
    #[cfg(feature = "search")]
    if d.name == "search"
        && args.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::Search, d.name) == CapState::Available
    {
        println!("{}", fleet_search::SEARCH_USAGE);
        return EXIT_OK;
    }
    // The cert domain's own usage answers `fleet cert --help`:
    // the registry's domain help names the verb groups but not the
    // flags, and the cert usage is the documented surface — the
    // same carve-out the search client gets above (#12782).
    #[cfg(feature = "cert")]
    if d.name == "cert"
        && args.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::Cert, d.name) == CapState::Available
    {
        println!("{}", fleet_cert::cli::CERT_USAGE);
        return EXIT_OK;
    }
    // The actions domain's own usage answers `fleet actions
    // --help` (#13774): the registry help names the leaves but not
    // the lease contract — the same carve-out the cert domain
    // gets above.
    #[cfg(feature = "actions")]
    if d.name == "actions"
        && args.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::Actions, d.name) == CapState::Available
    {
        println!("{}", actions::ACTIONS_USAGE);
        return EXIT_OK;
    }
    #[cfg(feature = "enroll")]
    if d.name == "enroll"
        && args.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::Enroll, d.name) == CapState::Available
    {
        print!("{}", enroll::USAGE);
        return EXIT_OK;
    }
    #[cfg(feature = "host")]
    if d.name == "host"
        && args.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::Laptop, d.name) == CapState::Available
    {
        println!("{}", host::HOST_USAGE);
        return EXIT_OK;
    }
    // The proxy role under its serve spelling has its own usage
    // (SERVE_PROXY_USAGE, #6770): `fleet serve proxy --help` asks for
    // the role's help, not the serve domain's — answer it before the
    // generic interception below, the same carve-out the search role
    // gets above (#6400).
    if d.name == "serve"
        && args.first().map(|s| s.as_str()) == Some("proxy")
        && args.get(1).is_some_and(|a| is_help_flag(a))
    {
        println!("{SERVE_PROXY_USAGE}");
        return EXIT_OK;
    }
    // The broker roles have their own usage too (#13175): `fleet
    // serve queue-broker --help` asks for the role's help, not the
    // serve domain's — the same carve-out the proxy role gets above.
    if d.name == "serve" && args.get(1).is_some_and(|a| is_help_flag(a)) {
        match args.first().map(|s| s.as_str()) {
            Some("queue-broker") => {
                println!("{SERVE_QUEUE_BROKER_USAGE}");
                return EXIT_OK;
            }
            Some("secrets-broker") => {
                println!("{SERVE_SECRETS_BROKER_USAGE}");
                return EXIT_OK;
            }
            _ => {}
        }
    }
    // A serve LIST has no single role to name: `fleet serve
    // queue-broker secrets-broker --help` used to die in the list
    // parser ("a serve list is role tokens only"). The serve
    // domain help answers it (#13175).
    if d.name == "serve"
        && args.len() > 2
        && ServeRole::from_token(&args[0]).is_some()
        && ServeRole::from_token(&args[1]).is_some()
        && args[2..].iter().any(|a| is_help_flag(a))
    {
        print_domain_help(surface, d);
        return EXIT_OK;
    }
    // The shell domain's own usage answers `fleet shell --help`
    // (#13175): the registry's domain help names only the `targets`
    // subcommand and hides every flag, while fleet-agent's shell
    // usage is the documented surface — the same carve-out the
    // search client gets above (#12782). Routing through run_shell
    // lets its own help handling print that usage.
    #[cfg(feature = "agent")]
    if d.name == "shell"
        && args.first().is_some_and(|a| is_help_flag(a))
        && surface.cap_state(Capability::Agent, d.name) == CapState::Available
    {
        return fleet_agent::run_shell(&surface.config, args);
    }
    // The kv domain's own parser answers `fleet kv --help`, usage
    // errors and the --force-blob refusal before session resolution, so
    // a malformed command line touches nothing (code#13314) — the
    // same carve-out the actions domain gets above.
    #[cfg(feature = "kv")]
    if d.name == "kv"
        && surface.cap_state(Capability::Kv, d.name) == CapState::Available
        && let Some(code) = kv::preflight(args)
    {
        return code;
    }
    // Domain help is registry data: always available, even where the
    // domain itself is not (§3).
    if wants_domain_help(d, args) {
        print_domain_help(surface, d);
        return EXIT_OK;
    }
    if let Some(message) = broker_argument_error(d, args) {
        return usage_error(&message);
    }
    let cap = match required_capability(d, args) {
        Ok(c) => c,
        Err(code) => return code,
    };
    // These dispatcher-owned forms are validated before session resolution:
    // malformed invocations must not inspect (or update) the worktree marker.
    let serve_list = if d.name == "serve" {
        match parse_serve_list(args) {
            Some(Ok(roles)) => Some(roles),
            Some(Err(message)) => return usage_error(&message),
            None => None,
        }
    } else {
        None
    };
    #[cfg(feature = "queue")]
    if d.name == "queue"
        && matches!(
            args.first().map(|s| s.as_str()),
            Some("--version") | Some("-V")
        )
        && let Some(extra) = args.get(1)
    {
        return usage_error(&format!(
            "unexpected argument '{extra}' for 'fleet queue {}'",
            args.first().map(|s| s.as_str()).unwrap_or("--version")
        ));
    }
    match surface.cap_state(cap, d.name) {
        CapState::Available => {
            // proxy init is dispatched through run_init_call, which validates
            // its leaf arguments and resolves session identity exactly once.
            let init_leaf = d.name == "proxy" && args.first().is_some_and(|arg| arg == "init");
            if !init_leaf && let Err(error) = initialize(None) {
                eprintln!("fleet {}: {error}", d.name);
                return EXIT_USAGE;
            }
            // #6264 (design #5698 option (i)): a multi-role serve
            // list runs every listed role in this one process. The
            // parse returns None for single-role invocations, which
            // keep the paths below unchanged.
            if let Some(roles) = serve_list {
                return run_serve_list(surface, &roles, invoked_as);
            }
            // Step 2 (#5430): the queue domain runs for real — the
            // repo-queue client surface and the two broker roles.
            // `--version` through the argv0 route is the census fix:
            // repo-queue had no version surface at all before this.
            #[cfg(feature = "queue")]
            if d.name == "queue" {
                if matches!(
                    args.first().map(|s| s.as_str()),
                    Some("--version") | Some("-V")
                ) {
                    // The version shortcut takes no trailing arguments:
                    // like the root built-ins (#5572), a trailing argument
                    // is a usage error naming it, not silently discarded
                    // success (#5603).
                    println!(
                        "{} {VERSION}",
                        if invoked_as == "repo-queue" {
                            "repo-queue"
                        } else {
                            "fleet"
                        }
                    );
                    println!("Derived version: {DERIVED_VERSION}");
                    return EXIT_OK;
                }
                return fleet_queue::client::run(args);
            }
            #[cfg(feature = "queue-broker")]
            if d.name == "serve" && args.first().map(|s| s.as_str()) == Some("queue-broker") {
                return fleet_queue::queue_broker::run();
            }
            #[cfg(feature = "secrets-broker")]
            if d.name == "serve" && args.first().map(|s| s.as_str()) == Some("secrets-broker") {
                return fleet_queue::secrets_broker::run();
            }
            // #5604: the Atlas service role, rehomed from the
            // atlas-search bin crate. Runs in the foreground; the
            // atlas user unit's ExecStart is `fleet serve search`.
            #[cfg(feature = "search-serve")]
            if let Some(tail) = search_serve_tail(d, args) {
                return fleet_search::serve::run(tail);
            }
            // #6770 (design #5687 §5): the proxy daemon role under
            // its serve spelling — the same leaf as `fleet proxy
            // serve`. fleet-proxy's spawn_serve spawns this
            // spelling since the rename, so this route is what
            // every auto-started broker now runs as.
            if d.name == "serve" && args.first().map(|s| s.as_str()) == Some("proxy") {
                return run_serve_proxy(surface, &args[1..]);
            }
            // Step 4 (#5432): the dispatch domain runs for real — a
            // thin client over pm-stack's pm-dispatch service.
            #[cfg(feature = "dispatch")]
            if d.name == "dispatch" {
                return fleet_dispatch::run(&surface.config, args);
            }
            // The dispatch-test domain (developing-today/code#6580):
            // explicit-dispatch CI test over GitHub Actions + the
            // Turso jobs store (full build only).
            #[cfg(feature = "dispatch-test")]
            if d.name == "dispatch-test" {
                return fleet_dispatch_test::run(&surface.config, args);
            }
            // Step 6 (#5554): the secrets domain runs for real —
            // the fleet-secrets resolver chain as a verb.
            #[cfg(feature = "secrets")]
            if d.name == "secrets" {
                return secrets::run(&surface.config, args);
            }
            // developing-today/code#10796: the laptop-agent domain runs for
            // real — the transport ladder and the verbs over the laptop daemon.
            #[cfg(feature = "laptop-agent")]
            if d.name == "laptop-agent" {
                return fleet_laptop_agent::cli::run(&surface.config, args);
            }
            // developing-today/code#13717: the laptop route forms -
            // T1 commander, T2 http, T3 ssh, and T0, the tiered
            // walker (`fleet laptop`).
            #[cfg(feature = "commander")]
            if d.name == "commander" {
                return commander::run(&surface.config, args);
            }
            #[cfg(feature = "http")]
            if d.name == "http" {
                return http::run(&surface.config, args);
            }
            #[cfg(feature = "ssh")]
            if d.name == "ssh" {
                return ssh::run(&surface.config, args);
            }
            #[cfg(feature = "laptop")]
            if d.name == "laptop" {
                return laptop::run(&surface.config, args);
            }
            // developing-today/code#14716 + P1-3: host control-plane verbs
            // (connect, sync, repair, list, show, selftest, telemetry) and
            // legacy machine-registry resolution through fleet-pool.
            #[cfg(feature = "host")]
            if d.name == "host" {
                return host::run(args);
            }
            // P1-2: unified 4-mode host & MCP client enrollment.
            #[cfg(feature = "enroll")]
            if d.name == "enroll" {
                return enroll::run(args);
            }
            // #13774: the actions domain runs for real — live exec
            // sessions inside Actions runners (seat + agent + put).
            #[cfg(feature = "actions")]
            if d.name == "actions" {
                return actions::run(&surface.config, args);
            }
            // code#8887: the gh domain runs for real — the real
            // `gh` binary as a passthrough under the token
            // rotation (App installations, then personal last).
            #[cfg(feature = "gh")]
            if d.name == "gh" {
                return gh::run(&surface.config, args);
            }
            #[cfg(feature = "orgs")]
            if d.name == "orgs" {
                return fleet_orgs::run(&surface.config, args);
            }
            #[cfg(feature = "kv")]
            if d.name == "kv" {
                return kv::run(args);
            }
            #[cfg(feature = "deploy")]
            if d.name == "deploy" {
                return deploy_cmd::run(args);
            }
            // Design #10405 D1, slice S1: fleet itself as a stdio MCP
            // server over this invocation's effective domain set; its
            // default mode registers into mcpx (#10393 D1, slice S1).
            #[cfg(feature = "mcp-serve")]
            if d.name == "mcp" {
                let tools = mcp::tools_for(
                    fleet_registry::DOMAINS
                        .iter()
                        .filter(|domain| surface.domain_state(domain) == CapState::Available),
                );
                return mcp::run(
                    args,
                    tools,
                    invoked_as,
                    surface.config.mcpx.endpoint.as_deref(),
                );
            }
            // Design #10393 D3, slice S2: named remotes.
            #[cfg(feature = "remote")]
            if d.name == "remote" {
                return remote::run(&surface.config, args);
            }
            // code#15430 (design #10391 §4.1): the id domain runs
            // for real — session key lifecycle + stamping. Slice 2
            // (#15434, design §4.2) adds the `fleet id proxy` entry
            // point; mode 1 is live and mode 2 currently fails closed.
            // Slice 5 (#15399, design §4.5) adds the `fleet id
            // serve-ws` conversion + WebSocket serving socket.
            // Every other id verb remains on the slice-1 key surface.
            // #10390 S1: the pass-1 tool adapters — `fleet opencode`,
            // `openchamber`, `mcpx`, and the `endpoint`/`raw` verbs on
            // `fleet id` — share one endpoint/raw surface.
            #[cfg(feature = "tools")]
            if let Some(tool) = tools::tool_for_domain(d.name)
                && (d.name != "id" || args.first().is_some_and(|a| tools::is_adapter_verb(a)))
            {
                return tools::run(&surface.config, tool, args);
            }
            #[cfg(feature = "id")]
            if d.name == "id" {
                return match args.first().map(|s| s.as_str()) {
                    Some("proxy") => id_proxy::run(args),
                    Some("serve-ws") => id_serve::run(args),
                    _ => id_key::run(args),
                };
            }
            // The bridge domain runs for real: fleet mailboxes on the
            // message bridge (central send/agents/log/pipeline/
            // directory/credentials/revoke; agent hello/inbox/post/ack).
            #[cfg(feature = "bridge")]
            if d.name == "bridge" {
                return fleet_bridge::run(&surface.config, args);
            }
            // The agent's front door: enrolment, the intake ladder and
            // `fleet shell`. Both domains compose the verbs above
            // through this same binary.
            #[cfg(feature = "agent")]
            if d.name == "agent" {
                return fleet_agent::run(&surface.config, args);
            }
            #[cfg(feature = "agent")]
            if d.name == "shell" {
                return fleet_agent::run_shell(&surface.config, args);
            }
            // The cert domain (#9157): PKI/X.509 roots, issuers,
            // leaves, chains and bundles — the fleet-cert library
            // crate's CLI shell (full build only).
            #[cfg(feature = "cert")]
            if d.name == "cert" {
                return fleet_cert::run(args);
            }
            // Step 5 (#5433): the search domain runs for real —
            // the atlas-search client surface over the live Atlas
            // service (full build only; the serve build carries
            // search-serve, so the client stubs 69 there, §2).
            #[cfg(feature = "search")]
            if d.name == "search" {
                return fleet_search::run(&surface.config, args);
            }
            if d.name == "proxy" {
                return run_proxy(surface, args);
            }
            if args.is_empty() && d.name != "serve" && d.name != "proxy" {
                // A bare compiled-in domain is a usage error, like the
                // tools being replaced — but say what it will be.
                print_domain_help(surface, d);
                return EXIT_USAGE;
            }
            stub(surface, d.name, &CapState::Available, invoked_as)
        }
        state => stub(surface, d.name, &state, invoked_as),
    }
}

const SERVE_QUEUE_BROKER_USAGE: &str = "\
Usage: fleet serve queue-broker

Run the queue broker in the foreground. The role takes no
arguments; configuration is by environment: QUEUE_BROKER_BIND
(default 100.99.113.103:4801), QUEUE_BROKER_TOKEN_FILE,
QUEUE_BROKER_BACKEND and the QUEUE_BROKER_TURSO_URL /
QUEUE_BROKER_TURSO_TOKEN_FILE pair for the Turso backend.";

const SERVE_SECRETS_BROKER_USAGE: &str = "\
Usage: fleet serve secrets-broker

Run the secrets broker in the foreground. The role takes no
arguments; configuration is by environment: SECRETS_BROKER_BIND
(default 100.99.113.103:4800), SECRETS_BROKER_TOKEN_FILE and
SECRETS_BROKER_TTL_S.";

const SERVE_PROXY_USAGE: &str = "\
Usage: fleet serve proxy

Run the session proxy (the broker) in the foreground, binding the
broker socket from fleet config (FLEET_BROKER_SOCKET / broker_socket).
The same leaf as 'fleet proxy serve'.

Takes no arguments.";

/// `fleet serve proxy` — the proxy daemon role under its serve
/// spelling (design #5687 §5, impl #6770). Argument handling is
/// the proxy serve leaf's own (`classify_proxy_serve_args`): the
/// leaf takes no arguments, so a trailing one is a usage error,
/// never something silently dropped before the socket is bound.
fn run_serve_proxy(surface: &Surface, tail: &[String]) -> i32 {
    match classify_proxy_serve_args(tail) {
        ProxyServeArgs::Help => {
            println!("{SERVE_PROXY_USAGE}");
            EXIT_OK
        }
        ProxyServeArgs::Reject(arg) => usage_error(&format!(
            "'fleet serve proxy' takes no arguments, got {arg:?}\n\n{SERVE_PROXY_USAGE}"
        )),
        ProxyServeArgs::Run => {
            #[cfg(feature = "proxy-serve")]
            {
                fleet_proxy::serve::run(&surface.config)
            }
            #[cfg(not(feature = "proxy-serve"))]
            {
                unreachable!("serve proxy dispatched without the proxy-serve capability")
            }
        }
    }
}

const PROXY_SERVE_USAGE: &str = "\
Usage: fleet proxy serve

Run the session proxy (the broker) in the foreground, binding the
broker socket from fleet config (FLEET_BROKER_SOCKET / broker_socket).

Takes no arguments.";

const PROXY_SSH_USAGE: &str = "\
Usage: fleet proxy ssh -- [ssh args...]

Run system OpenSSH through the fleet proxy as a recovery path. The destination,
identity, host-key policy, timeouts, keepalives, and ControlMaster settings are
pinned by fleet. SSH options go after `--`; an optional remote command may follow
the fixed destination. The fleet proxy credential stays in the environment and
is sent only by the CONNECT relay.

The inner SSH destination is fixed; do not pass an SSH `--` separator.";

const PROXY_SPLICE_USAGE: &str = "\
Usage: fleet proxy splice

Listen on 127.0.0.1:21118 and relay each accepted TCP stream through
the fleet broker to the laptop's RustDesk direct-access service.

Takes no arguments.";

/// What the arguments after `fleet proxy serve` ask for. The serve
/// leaf takes no arguments at all (`fleet_proxy::serve::run` is
/// config-only), so anything trailing is either a help request or a
/// mistake — never something to silently drop before the broker
/// socket is bound (#5575; the #5488/#5560 bug class on the proxy
/// leaf, reached directly and via the `laptop-agent-broker` argv0
/// alias, whose implied arg lands in exactly this position).
#[derive(Debug, PartialEq, Eq)]
enum ProxyServeArgs {
    Run,
    Help,
    Reject(String),
}

fn classify_proxy_serve_args(tail: &[String]) -> ProxyServeArgs {
    if tail.iter().any(|a| is_help_flag(a)) {
        ProxyServeArgs::Help
    } else if let Some(first) = tail.first() {
        ProxyServeArgs::Reject(first.clone())
    } else {
        ProxyServeArgs::Run
    }
}

/// The proxy domain's leaves (step 3, #5431). `required_capability`
/// has already mapped serve → ProxyServe and connect/init →
/// ProxyConnect, and cap_state has already stubbed at 69 where the
/// capability is unusable, so `serve` here implies the broker half
/// is compiled in.
fn run_proxy(surface: &Surface, args: &[String]) -> i32 {
    let config = &surface.config;
    let client = format!("fleet {} ({})", VERSION, build_name(&surface.compiled));
    let capabilities = fleet_proxy_proto::capability_ids(&surface.usable());
    match args.first().map(|s| s.as_str()) {
        Some("serve") => match classify_proxy_serve_args(&args[1..]) {
            ProxyServeArgs::Help => {
                println!("{PROXY_SERVE_USAGE}");
                EXIT_OK
            }
            ProxyServeArgs::Reject(arg) => usage_error(&format!(
                "'fleet proxy serve' takes no arguments, got {arg:?}\n\n{PROXY_SERVE_USAGE}"
            )),
            ProxyServeArgs::Run => {
                #[cfg(feature = "proxy-serve")]
                {
                    fleet_proxy::serve::run(config)
                }
                #[cfg(not(feature = "proxy-serve"))]
                {
                    unreachable!("proxy serve dispatched without the proxy-serve capability")
                }
            }
        },
        Some("connect") => {
            // A help flag in the tail asks for the leaf's usage:
            // print it to stdout and succeed, like the dispatch
            // verbs and proxy serve (#5560/#5575). ConnectArgs::parse
            // can only carry the text out as a usage error (exit 2),
            // so the help form is answered here (#5619).
            if args[1..]
                .iter()
                .any(|a| matches!(a.as_str(), "--help" | "-h"))
            {
                println!("{}", fleet_proxy::client::CONNECT_USAGE);
                return EXIT_OK;
            }
            let parsed = match fleet_proxy::client::ConnectArgs::parse(&args[1..]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    return e.exit_code();
                }
            };
            match fleet_proxy::client::run_connect(&parsed, config, &client, &capabilities) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    e.exit_code()
                }
            }
        }
        Some("init") => run_init_call(surface, &args[1..]),
        Some("get") => {
            if args[1..]
                .iter()
                .any(|a| matches!(a.as_str(), "--help" | "-h"))
            {
                println!("{}", fleet_proxy::files::GET_USAGE);
                return EXIT_OK;
            }
            let parsed = match fleet_proxy::files::GetArgs::parse(&args[1..]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    return e.exit_code();
                }
            };
            match fleet_proxy::files::run_get(&parsed, config, &client, &capabilities) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    e.exit_code()
                }
            }
        }
        Some("put") => {
            if args[1..]
                .iter()
                .any(|a| matches!(a.as_str(), "--help" | "-h"))
            {
                println!("{}", fleet_proxy::files::PUT_USAGE);
                return EXIT_OK;
            }
            let parsed = match fleet_proxy::files::PutArgs::parse(&args[1..]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    return e.exit_code();
                }
            };
            match fleet_proxy::files::run_put(&parsed, config, &client, &capabilities) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    e.exit_code()
                }
            }
        }
        Some("copy") => {
            if args[1..]
                .iter()
                .any(|a| matches!(a.as_str(), "--help" | "-h"))
            {
                println!("{}", fleet_proxy::copy::COPY_USAGE);
                return EXIT_OK;
            }
            let parsed = match fleet_proxy::copy::CopyArgs::parse(&args[1..]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    return e.exit_code();
                }
            };
            match fleet_proxy::copy::run_copy(&parsed, config, &client, &capabilities) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    e.exit_code()
                }
            }
        }
        Some("ssh") => run_proxy_ssh(&args[1..], config),
        Some("splice") => {
            if args[1..].iter().any(|a| is_help_flag(a)) {
                println!("{PROXY_SPLICE_USAGE}");
                return EXIT_OK;
            }
            if let Some(arg) = args.get(1) {
                return usage_error(&format!(
                    "'fleet proxy splice' takes no arguments, got {arg:?}\n\n{PROXY_SPLICE_USAGE}"
                ));
            }
            match fleet_proxy::raw_splice::run(config, &client, &capabilities) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("fleet: {e}");
                    e.exit_code()
                }
            }
        }
        _ => unreachable!("required_capability rejects other proxy commands first"),
    }
}

/// Split SSH's option prefix from its optional remote command. The fleet
/// supplies the destination between these parts so callers cannot redirect
/// the recovery command to an arbitrary host. Options (including their
/// separate operands) remain byte-for-byte argument values, not shell text.
fn split_ssh_options_and_command(args: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    // Operand-bearing ssh option characters, per ssh(1) -- including
    // `P` (tag), which a whole-argument table lookup missed along
    // with every clustered form such as `-vL` (#6679).
    const OPTIONS_WITH_OPERANDS: &[char] = &[
        'B', 'b', 'c', 'D', 'E', 'e', 'F', 'I', 'i', 'J', 'L', 'l', 'm', 'O', 'o', 'P', 'p', 'Q',
        'R', 'S', 'W', 'w',
    ];

    let mut options = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--" {
            return Err("the SSH destination is fixed; do not pass a second '--'".to_string());
        }
        if !arg.starts_with('-') || arg == "-" {
            return Ok((options, args[index..].to_vec()));
        }
        options.push(arg.clone());
        index += 1;
        // Walk the option cluster character by character: a
        // non-operand character continues the cluster, and an
        // operand-bearing character consumes the rest of the
        // cluster as its operand -- or, when it is the cluster's
        // last character, the next argument. Everything after the
        // operand belongs to the next argument, never this cluster.
        let cluster = &arg[1..];
        let mut operand_char = None;
        for (offset, ch) in cluster.char_indices() {
            if OPTIONS_WITH_OPERANDS.contains(&ch) {
                if offset + ch.len_utf8() == cluster.len() {
                    operand_char = Some(ch);
                }
                break;
            }
        }
        if let Some(ch) = operand_char {
            let operand = args
                .get(index)
                .ok_or_else(|| format!("SSH option -{ch} in {arg} needs an argument"))?;
            if operand == "--" {
                return Err(format!(
                    "SSH option -{ch} in {arg} needs an argument before '--'"
                ));
            }
            options.push(operand.clone());
            index += 1;
        }
    }
    Ok((options, Vec::new()))
}

fn shell_quote_executable(path: &std::path::Path) -> Result<String, String> {
    let path = path.to_str().ok_or_else(|| {
        "fleet executable path is not valid UTF-8 for OpenSSH ProxyCommand".to_string()
    })?;
    Ok(shell_quote(path))
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn build_proxy_ssh_argv(
    executable: &std::path::Path,
    config: &fleet_config::Config,
    ssh_args: &[String],
) -> Result<Vec<std::ffi::OsString>, String> {
    build_proxy_ssh_argv_with_home(
        executable,
        config,
        &fleet_config::Config::home_dir(),
        ssh_args,
    )
}

fn build_proxy_ssh_argv_with_home(
    executable: &std::path::Path,
    config: &fleet_config::Config,
    home: &std::path::Path,
    ssh_args: &[String],
) -> Result<Vec<std::ffi::OsString>, String> {
    // OpenSSH expands a literal `~` from the passwd database, not
    // from $HOME, so the recovery paths are resolved from Fleet's
    // $HOME-based home before the arguments are built (#6680) --
    // the same construction fleet-search's client uses.
    let known_hosts = home.join(".ssh/known_hosts_laptop");
    let identity = home.join(".ssh/id_ed25519");
    let control_path = home.join(".ssh/cm-%r@%h:%p");
    let (options, command) = split_ssh_options_and_command(ssh_args)?;
    let target_host = config.target_host();
    let proxy_command = format!(
        "ProxyCommand={} proxy connect --stdio --host {} --port %p",
        shell_quote_executable(executable)?,
        shell_quote(target_host)
    );
    let mut argv = vec![
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
        "-o".into(),
        format!("HostName={target_host}").into(),
        "-o".into(),
        "User=user".into(),
        "-o".into(),
        format!("UserKnownHostsFile={}", known_hosts.display()).into(),
        "-o".into(),
        "IdentitiesOnly=yes".into(),
        "-i".into(),
        identity.into(),
        "-o".into(),
        "ConnectTimeout=60".into(),
        "-o".into(),
        "ConnectionAttempts=3".into(),
        "-o".into(),
        "ServerAliveInterval=15".into(),
        "-o".into(),
        "ServerAliveCountMax=8".into(),
        "-o".into(),
        "ControlMaster=auto".into(),
        "-o".into(),
        format!("ControlPath={}", control_path.display()).into(),
        "-o".into(),
        "ControlPersist=3600".into(),
        "-o".into(),
        proxy_command.into(),
    ];
    argv.extend(options.into_iter().map(std::ffi::OsString::from));
    argv.push(format!("user@{target_host}").into());
    argv.extend(command.into_iter().map(std::ffi::OsString::from));
    Ok(argv)
}

fn run_proxy_ssh(tail: &[String], config: &fleet_config::Config) -> i32 {
    if tail.first().is_some_and(|arg| is_help_flag(arg)) {
        println!("{PROXY_SSH_USAGE}");
        return EXIT_OK;
    }
    if tail.first().map(String::as_str) != Some("--") {
        return usage_error(&format!(
            "'fleet proxy ssh' expects `--` before SSH arguments\n\n{PROXY_SSH_USAGE}"
        ));
    }
    let executable = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("fleet: cannot locate its executable for ProxyCommand: {error}");
            return EXIT_UNAVAILABLE;
        }
    };
    let argv = match build_proxy_ssh_argv(&executable, config, &tail[1..]) {
        Ok(argv) => argv,
        Err(error) => return usage_error(&format!("{error}\n\n{PROXY_SSH_USAGE}")),
    };

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = std::process::Command::new("ssh").args(argv).exec();
        eprintln!("fleet: cannot execute system ssh: {error}");
        EXIT_UNAVAILABLE
    }
    #[cfg(not(unix))]
    {
        let _ = argv;
        eprintln!("fleet: recovery SSH via system OpenSSH is supported on Unix only");
        EXIT_UNAVAILABLE
    }
}

fn run_init_call(surface: &Surface, argv: &[String]) -> i32 {
    if argv.iter().any(|arg| is_help_flag(arg)) {
        println!("{}", fleet_proxy::client::INIT_USAGE);
        return EXIT_OK;
    }
    if let Some(extra) = argv.first() {
        return usage_error(&format!("fleet init takes no arguments (got {extra:?})"));
    }
    if let Err(error) = session_state::initialize(None) {
        eprintln!("fleet init: {error}");
        return EXIT_USAGE;
    }
    let client = format!("fleet {} ({})", VERSION, build_name(&surface.compiled));
    let capabilities = fleet_proxy_proto::capability_ids(&surface.usable());
    match fleet_proxy::client::run_init(argv, &surface.config, &client, &capabilities) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("fleet: {e}");
            e.exit_code()
        }
    }
}

/// `fleet init` — the autostart door (design note §8): ensure the
/// session proxy is up, a strict no-op when it already answers.
/// (The verb went missing in step 2's dispatch rework; step 3
/// restores it — the note and #5431 both name it as the entry.)
/// The ladder mirrors the capability rules: a build whose usable
/// surface lacks proxy-serve can only stub (69).
fn cmd_init(surface: &Surface, args: &[String], invoked_as: &str) -> i32 {
    match surface.cap_state(Capability::ProxyServe, "proxy") {
        CapState::Available => run_init_call(surface, args),
        state => stub(surface, "proxy", &state, invoked_as),
    }
}

/// Root built-ins take no arguments: a trailing argument is a usage
/// error naming it (#5572), not silently discarded output.
fn reject_extra_args(args: &[String]) -> Option<i32> {
    args.get(1).map(|extra| {
        usage_error(&format!(
            "unexpected argument '{extra}' for 'fleet {}'",
            args.first().map(|s| s.as_str()).unwrap_or("")
        ))
    })
}

const VERSION_USAGE: &str = "\
usage: fleet version

Print the version, build, source revision and enabled
capabilities of this fleet binary. Takes no arguments.";

const CAPABILITIES_USAGE: &str = "\
usage: fleet capabilities

Print this invocation's capability report as JSON: every domain
with its state in this build, and the usable capability set.
Takes no arguments.";

const HELP_USAGE: &str = "\
usage: fleet help <domain>

Print one domain's registry help: its summary, commands and
status in this build. With no argument, `fleet --help` prints
the full registry.";

/// True when a built-in's tail is exactly one help flag: `fleet
/// version --help` asks what the built-in does (#13175) — it is
/// not an unexpected argument.
fn is_help_only_tail(tail: &[String]) -> bool {
    tail.len() == 1 && is_help_flag(&tail[0])
}

fn run_root(surface: &Surface, args: &[String], invoked_as: &str) -> i32 {
    let first = args.first().map(|s| s.as_str());
    match first {
        None => {
            // Bare `fleet`: clap-style missing-subcommand error —
            // message and help both to stderr, exit 2.
            eprintln!("error: 'fleet' requires a subcommand");
            eprintln!();
            eprint!("{}", help_text(surface));
            EXIT_USAGE
        }
        Some("--help") | Some("-h") | Some("help") if args.len() == 1 => {
            print_help(surface);
            EXIT_OK
        }
        Some("help") if is_help_only_tail(&args[1..]) => {
            println!("{HELP_USAGE}");
            EXIT_OK
        }
        Some("help") => match args.get(1).and_then(|name| resolve_domain(name)) {
            Some(d) => {
                // `help` takes exactly one argument — the domain name.
                // Anything after it is a usage error naming the first
                // extra, like the other root built-ins (#5572); this arm
                // was the one the #5572 sweep missed because its first
                // argument is legitimate (#5652).
                if let Some(extra) = args.get(2) {
                    return usage_error(&format!("unexpected argument '{extra}' for 'fleet help'"));
                }
                print_domain_help(surface, d);
                EXIT_OK
            }
            None => usage_error(&format!(
                "no domain named '{}' — run 'fleet --help' for the registry",
                args.get(1).map(|s| s.as_str()).unwrap_or("")
            )),
        },
        // Design #10393 D4, slice S3: run a subcommand on remotes.
        Some(flag) if flag == "--on" || flag.starts_with("--on=") => {
            let d = domain("remote").expect("the remote domain is registered");
            let state = surface.domain_state(d);
            if state != CapState::Available {
                return stub(surface, "remote", &state, invoked_as);
            }
            #[cfg(feature = "remote")]
            let code = remote::run_on(&surface.config, args);
            #[cfg(not(feature = "remote"))]
            let code = EXIT_UNAVAILABLE;
            code
        }
        Some("--version") | Some("-V") => {
            if let Some(code) = reject_extra_args(args) {
                return code;
            }
            println!("fleet {VERSION}");
            println!("Derived version: {DERIVED_VERSION}");
            EXIT_OK
        }
        Some("version") => {
            if is_help_only_tail(&args[1..]) {
                println!("{VERSION_USAGE}");
                return EXIT_OK;
            }
            if args.len() > 1 {
                #[cfg(feature = "release")]
                return release_cli::run_version_v2(&args[1..]);
                #[cfg(not(feature = "release"))]
                return reject_extra_args(args).unwrap_or(EXIT_UNAVAILABLE);
            }
            print_version(surface, invoked_as);
            EXIT_OK
        }
        Some("pre-release") => {
            #[cfg(feature = "release")]
            return release_cli::run_prerelease(&args[1..]);
            #[cfg(not(feature = "release"))]
            {
                let _ = surface;
                let _ = invoked_as;
                eprintln!(
                    "fleet pre-release: unavailable in this build (missing 'release' feature)"
                );
                EXIT_UNAVAILABLE
            }
        }
        Some("release") => {
            #[cfg(feature = "release")]
            return release_cli::run_release(&args[1..]);
            #[cfg(not(feature = "release"))]
            {
                let _ = surface;
                let _ = invoked_as;
                eprintln!("fleet release: unavailable in this build (missing 'release' feature)");
                EXIT_UNAVAILABLE
            }
        }
        Some("build") => {
            #[cfg(feature = "release")]
            return release_cli::run_build(&args[1..]);
            #[cfg(not(feature = "release"))]
            {
                let _ = surface;
                let _ = invoked_as;
                eprintln!("fleet build: unavailable in this build (missing 'release' feature)");
                EXIT_UNAVAILABLE
            }
        }
        Some("capabilities") => {
            if is_help_only_tail(&args[1..]) {
                println!("{CAPABILITIES_USAGE}");
                return EXIT_OK;
            }
            if let Some(code) = reject_extra_args(args) {
                return code;
            }
            print_capabilities(surface, invoked_as);
            EXIT_OK
        }
        Some("init") => cmd_init(surface, &args[1..], invoked_as),
        Some("session") => session_state::run(&args[1..]),
        // code#16577: the git credential helper over the gh
        // rotation — a root built-in like `session`, not a domain:
        // git invokes it directly as the credential helper, and the
        // rotation it walks is the gh domain's own.
        #[cfg(feature = "gh")]
        Some("git-credential") => gh::run_git_credential(&surface.config, &args[1..]),
        Some(name) => match resolve_domain(name) {
            Some(d) => run_domain(surface, d, &args[1..], invoked_as),
            None => usage_error(&format!("unrecognized subcommand '{name}'")),
        },
    }
}

/// Restore the default SIGPIPE disposition (#5569). The Rust
/// runtime ignores SIGPIPE, so a `println!` in any domain (queue,
/// search, secrets, ...) panics when a downstream pipe closes
/// early (`fleet secrets list | head`). With the default
/// disposition the process dies quietly by SIGPIPE, like a
/// well-behaved Unix filter, whichever verb is printing. Domains
/// that handle EPIPE explicitly (secrets) keep their quiet-exit
/// path; this covers the rest.
#[cfg(unix)]
fn restore_default_sigpipe() {
    // SAFETY: signal() with SIG_DFL for SIGPIPE is a plain
    // disposition reset, done before any other thread or I/O.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

#[cfg(not(unix))]
fn restore_default_sigpipe() {}

fn main() {
    let started = std::time::Instant::now();
    restore_default_sigpipe();
    let argv: Vec<String> = std::env::args().collect();
    let invoked_as = argv
        .first()
        .map(|a| {
            std::path::Path::new(a)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| a.clone())
        })
        .unwrap_or_else(|| "fleet".to_string());
    let args: Vec<String> = argv.iter().skip(1).cloned().collect();

    // Config decides the disable table; a malformed config is a loud
    // error on every path (a silently ignored disable would defeat
    // the §7 incident lever).
    let code = match fleet_config::Config::load() {
        Ok(config) => {
            if invoked_as == "fleet" {
                let surface = Surface::new(None, config);
                run_root(&surface, &args, &invoked_as)
            } else if let Some(variant) = Variant::from_invocation_name(&invoked_as) {
                // Refinement A: the hyphenated name narrows (never widens).
                let surface = Surface::new(Some(variant), config);
                run_root(&surface, &args, &invoked_as)
            } else if let Some(route) = alias_route(&invoked_as) {
                let surface = Surface::new(None, config);
                let d = domain(route.domain).expect("registry aliases route to real domains");
                let mut routed: Vec<String> = Vec::new();
                if let Some(implied) = route.implied_arg {
                    routed.push(implied.to_string());
                }
                routed.extend(args.iter().cloned());
                run_domain(&surface, d, &routed, &invoked_as)
            } else if is_known_invocation_name(&invoked_as) {
                unreachable!("known names are handled above");
            } else {
                eprintln!(
                    "fleet: invoked under unknown name '{invoked_as}'; expected 'fleet', a variant \
             name ('fleet-serve', 'fleet-connect'), or a known alias (repo-queue, queue-broker, \
             secrets-broker, laptop-agent, laptop-agent-broker, atlas-search)"
                );
                EXIT_USAGE
            }
        }
        Err(e) => {
            eprintln!("{e}");
            EXIT_USAGE
        }
    };
    // Telemetry is local, payload-free and best-effort: failure to write
    // the ledger must never alter the command's result.
    let _ = invocation_ledger::append(
        &invocation_ledger::path(),
        &invocation_ledger::record(&invoked_as, &args, code, started.elapsed().as_millis()),
    );
    std::process::exit(code);
}

// Keep the platform crates linked into every build that compiles this
// binary: the proxy protocol types are the fleet's wire contract, and
// the secrets path is platform surface even while domains are stubs.
#[allow(dead_code)]
fn _platform_linkage() {
    let _ = fleet_proxy_proto::PROTO_MAJOR;
    let _ = std::mem::size_of::<fleet_proxy_proto::Hello>();
    #[cfg(feature = "queue")]
    let _ = std::mem::size_of::<fleet_secrets::Resolver>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn help_flag_after_a_serve_role_asks_for_domain_help() {
        let serve = domain("serve").expect("serve domain exists");
        for flag in ["--help", "-h", "help"] {
            assert!(wants_domain_help(serve, &args(&["queue-broker", flag])));
            assert!(wants_domain_help(serve, &args(&["secrets-broker", flag])));
            assert!(wants_domain_help(serve, &args(&["search", flag])));
        }
        // A bare role still starts the daemon; extra args after the
        // flag position are the role's own business.
        assert!(!wants_domain_help(serve, &args(&["queue-broker"])));
        assert!(!wants_domain_help(
            serve,
            &args(&["queue-broker", "--bind", "--help"])
        ));
    }

    #[test]
    fn capabilities_marker_tracks_laptop_agent_availability() {
        // developing-today/code#16088: the Python selector execs the binary
        // only on marker AND an available laptop-agent domain.
        assert_eq!(
            fleet_registry::compatibility_contracts_for(true),
            &[fleet_registry::LAPTOP_AGENT_PYTHON_CLI_CONTRACT]
        );
        assert!(fleet_registry::compatibility_contracts_for(false).is_empty());

        let full = Surface::new(None, fleet_config::Config::default());
        let laptop_agent = fleet_registry::DOMAINS
            .iter()
            .find(|d| d.name == "laptop-agent")
            .expect("laptop-agent domain exists");
        let full_available = full.domain_state(laptop_agent) == CapState::Available;
        let expected: &[&str] = if cfg!(feature = "laptop-agent") {
            &[fleet_registry::LAPTOP_AGENT_PYTHON_CLI_CONTRACT]
        } else {
            &[]
        };
        assert_eq!(
            fleet_registry::compatibility_contracts_for(full_available),
            expected,
            "full build advertises exactly when it compiled the domain in"
        );

        // A narrowed profile must never advertise: availability alone is
        // not sufficient, and narrowing removes it.
        let serve = Surface::new(
            Some(fleet_registry::Variant::Serve),
            fleet_config::Config::default(),
        );
        assert_ne!(
            serve.domain_state(laptop_agent),
            CapState::Available,
            "serve profile narrows the laptop-agent client surface away"
        );
        assert!(
            fleet_registry::compatibility_contracts_for(
                serve.domain_state(laptop_agent) == CapState::Available
            )
            .is_empty()
        );
    }

    #[cfg(feature = "search-serve")]
    #[test]
    fn search_serve_is_one_role_in_both_spellings() {
        // `fleet serve search ...` and `atlas-search serve ...` (the
        // argv0 route into the search domain) are the same role, and
        // both need the search-serve capability, not the client's.
        let serve = domain("serve").unwrap();
        let search = domain("search").unwrap();
        let a = args(&["search", "--config", "x"]);
        let b = args(&["serve", "--config", "x"]);
        assert_eq!(search_serve_tail(serve, &a), Some(&a[1..]));
        assert_eq!(search_serve_tail(search, &b), Some(&b[1..]));
        assert_eq!(
            required_capability(serve, &a).ok(),
            Some(Capability::SearchServe)
        );
        assert_eq!(
            required_capability(search, &b).ok(),
            Some(Capability::SearchServe)
        );
        // Everything else under `search` stays the client surface; the
        // other serve roles are not the search role.
        for client in [
            &["q"][..],
            &["get-chunk", "1"][..],
            &["search", "q"][..],
            &[][..],
        ] {
            assert_eq!(search_serve_tail(search, &args(client)), None);
            assert_eq!(
                required_capability(search, &args(client)).ok(),
                Some(Capability::Search)
            );
        }
        assert_eq!(search_serve_tail(serve, &args(&["queue-broker"])), None);
        assert_eq!(search_serve_tail(search, &args(&["search"])), None);
    }

    #[test]
    fn broker_roles_reject_trailing_args_through_serve_and_argv0_aliases() {
        let serve = domain("serve").expect("serve domain exists");
        let surface = Surface::new(None, fleet_config::Config::default());

        for role in ["queue-broker", "secrets-broker"] {
            let trailing = args(&[role, "--bogus-junk", "extra"]);
            let expected = format!("unexpected argument '--bogus-junk' for 'fleet serve {role}'");
            assert_eq!(
                broker_argument_error(serve, &trailing).as_deref(),
                Some(expected.as_str()),
                "the first unexpected argument should be named"
            );
            assert_eq!(
                run_domain(&surface, serve, &trailing, "fleet"),
                EXIT_USAGE,
                "fleet serve {role} must reject extras before starting the daemon"
            );

            // The argv0 alias dispatch prepends its implied role and then
            // uses run_domain; exercise that same route without invoking run().
            let route = alias_route(role).expect("broker alias is registered");
            let routed_domain = domain(route.domain).expect("alias route has a domain");
            let mut routed = Vec::new();
            if let Some(implied) = route.implied_arg {
                routed.push(implied.to_string());
            }
            routed.push("--bogus-junk".to_string());
            assert_eq!(
                broker_argument_error(routed_domain, &routed).as_deref(),
                Some(expected.as_str())
            );
            assert_eq!(
                run_domain(&surface, routed_domain, &routed, role),
                EXIT_USAGE,
                "{role} alias must reject extras before starting the daemon"
            );

            // A bare role must retain the run path. Do not call run_domain
            // here: the real daemon intentionally blocks waiting for work.
            assert_eq!(broker_argument_error(serve, &args(&[role])), None);
        }

        assert_eq!(
            broker_argument_error(serve, &args(&["search", "subcommand"])),
            None,
            "the serve search role owns its own arguments"
        );
        for role in ["queue-broker", "secrets-broker"] {
            for flag in ["--help", "-h", "help"] {
                assert!(wants_domain_help(serve, &args(&[role, flag])));
                assert_eq!(
                    run_domain(&surface, serve, &args(&[role, flag]), "fleet"),
                    EXIT_OK,
                    "broker help must return before argument rejection or daemon startup"
                );
            }
        }
    }

    #[test]
    fn proxy_serve_args_classify_help_and_reject_strays() {
        // Bare serve runs the broker; the argv0 alias route
        // (laptop-agent-broker) lands here with the same tail.
        assert_eq!(classify_proxy_serve_args(&args(&[])), ProxyServeArgs::Run);
        for flag in ["--help", "-h", "help"] {
            assert_eq!(
                classify_proxy_serve_args(&args(&[flag])),
                ProxyServeArgs::Help,
                "{flag} after proxy serve must print usage, not bind the socket"
            );
        }
        // Help wins anywhere in the tail (mirrors verb_status, #5560);
        // any other stray is rejected, never silently dropped.
        assert_eq!(
            classify_proxy_serve_args(&args(&["--bogus", "--help"])),
            ProxyServeArgs::Help
        );
        assert_eq!(
            classify_proxy_serve_args(&args(&["--bogus"])),
            ProxyServeArgs::Reject("--bogus".to_string())
        );
        assert_eq!(
            classify_proxy_serve_args(&args(&["extra", "args"])),
            ProxyServeArgs::Reject("extra".to_string())
        );
    }

    #[test]
    fn proxy_connect_and_init_help_exit_ok() {
        // #5619: connect/init --help answered through the error
        // channel (exit 2, stderr). Both now print usage to stdout
        // and succeed, before any broker probe or spawn.
        let surface = Surface::new(None, fleet_config::Config::default());
        for flag in ["--help", "-h"] {
            assert_eq!(
                run_proxy(&surface, &args(&["connect", flag])),
                EXIT_OK,
                "proxy connect {flag} must succeed"
            );
            assert_eq!(
                run_proxy(&surface, &args(&["init", flag])),
                EXIT_OK,
                "proxy init {flag} must succeed"
            );
        }
    }

    #[test]
    fn proxy_ssh_uses_connect_capability_and_explicit_separator() {
        let proxy = domain("proxy").expect("proxy domain exists");
        assert_eq!(
            required_capability(proxy, &args(&["ssh"])),
            Ok(Capability::ProxyConnect)
        );
        assert_eq!(
            run_proxy_ssh(&args(&["--help"]), &fleet_config::Config::default()),
            EXIT_OK
        );
        assert_eq!(
            run_proxy_ssh(&args(&[]), &fleet_config::Config::default()),
            EXIT_USAGE
        );
        assert_eq!(
            run_proxy_ssh(
                &args(&["-L", "1234:localhost:22"]),
                &fleet_config::Config::default()
            ),
            EXIT_USAGE
        );
    }

    #[test]
    fn proxy_ssh_builds_pinned_argv_and_preserves_remote_arguments() {
        let ssh_args = args(&[
            "-L",
            "127.0.0.1:2222:localhost:22",
            "-o",
            "LogLevel=ERROR",
            "bash",
            "-s",
            "echo; touch /tmp/not-interpolated",
        ]);
        let executable = std::path::Path::new("/tmp/fleet path/fleet'bin");
        // A Fleet home that is not the passwd home: the recovery
        // paths must come from Fleet's home, never a literal `~`
        // (OpenSSH would expand that from the passwd database).
        let home = std::path::Path::new("/fleet-home");
        let argv = build_proxy_ssh_argv_with_home(
            executable,
            &fleet_config::Config::default(),
            home,
            &ssh_args,
        )
        .expect("valid SSH argv");
        let strings: Vec<&str> = argv.iter().map(|arg| arg.to_str().unwrap()).collect();
        for setting in [
            "StrictHostKeyChecking=yes",
            "HostName=100.99.113.103",
            "User=user",
            "UserKnownHostsFile=/fleet-home/.ssh/known_hosts_laptop",
            "IdentitiesOnly=yes",
            "ConnectTimeout=60",
            "ConnectionAttempts=3",
            "ServerAliveInterval=15",
            "ServerAliveCountMax=8",
            "ControlMaster=auto",
            "ControlPath=/fleet-home/.ssh/cm-%r@%h:%p",
            "ControlPersist=3600",
        ] {
            assert!(
                strings.windows(2).any(|pair| pair == ["-o", setting]),
                "missing fixed SSH option {setting}"
            );
        }
        assert!(strings.contains(&"/fleet-home/.ssh/id_ed25519"));
        assert!(
            strings.iter().all(|arg| !arg.contains('~')),
            "no literal ~ may reach OpenSSH: {strings:?}"
        );
        assert!(strings.iter().any(|arg| {
            *arg == "ProxyCommand='/tmp/fleet path/fleet'\\''bin' proxy connect --stdio --host '100.99.113.103' --port %p"
        }));
        assert!(strings.contains(&"-L"));
        assert!(strings.contains(&"127.0.0.1:2222:localhost:22"));
        let target = strings
            .iter()
            .position(|arg| *arg == "user@100.99.113.103")
            .expect("fixed destination");
        assert_eq!(strings[target + 1], "bash");
        assert_eq!(strings[target + 2], "-s");
        assert_eq!(strings[target + 3], "echo; touch /tmp/not-interpolated");
    }

    #[test]
    fn proxy_ssh_splits_clustered_options_and_operands() {
        // Clustered forwarding: `-vL` walks v (flag) then L
        // (operand-bearing, last in cluster) so the next argument is
        // L's operand and the command starts after it (#6679).
        let (options, command) = split_ssh_options_and_command(&args(&[
            "-vL",
            "127.0.0.1:2222:localhost:22",
            "bash",
            "-s",
        ]))
        .expect("clustered -vL splits");
        assert_eq!(options, args(&["-vL", "127.0.0.1:2222:localhost:22"]));
        assert_eq!(command, args(&["bash", "-s"]));

        // `-P` takes an operand (tag) even though the old
        // whole-argument table omitted it.
        let (options, command) =
            split_ssh_options_and_command(&args(&["-P", "mytag", "uptime"])).expect("-P splits");
        assert_eq!(options, args(&["-P", "mytag"]));
        assert_eq!(command, args(&["uptime"]));

        // Attached operand: the rest of the cluster is the operand,
        // so no following argument is consumed.
        let (options, command) =
            split_ssh_options_and_command(&args(&["-L127.0.0.1:2222:localhost:22", "uptime"]))
                .expect("attached -L splits");
        assert_eq!(options, args(&["-L127.0.0.1:2222:localhost:22"]));
        assert_eq!(command, args(&["uptime"]));

        // A clustered operand-bearing option with nothing after it
        // is an error, not a silent command start.
        assert!(
            split_ssh_options_and_command(&args(&["-vL"]))
                .unwrap_err()
                .contains("needs an argument")
        );
    }

    #[test]
    fn proxy_ssh_rejects_missing_option_operands_and_second_separator() {
        assert!(
            split_ssh_options_and_command(&args(&["-p"]))
                .unwrap_err()
                .contains("needs an argument")
        );
        assert!(
            split_ssh_options_and_command(&args(&["--", "other-host"]))
                .unwrap_err()
                .contains("destination is fixed")
        );
    }

    #[test]
    fn help_flag_positions_for_other_domains_are_unchanged() {
        let queue = domain("queue").expect("queue domain exists");
        assert!(wants_domain_help(queue, &args(&["--help"])));
        // A subcommand's own --help belongs to the domain's parser.
        assert!(!wants_domain_help(queue, &args(&["enqueue", "--help"])));
        assert!(!wants_domain_help(queue, &args(&[])));
    }

    #[test]
    fn root_builtins_reject_trailing_arguments() {
        // #5572: version / capabilities / --version silently discarded
        // trailing arguments and returned success.
        let surface = Surface::new(None, fleet_config::Config::default());
        for cmd in ["version", "capabilities", "--version", "-V"] {
            assert_eq!(
                run_root(&surface, &args(&[cmd, "--bogus"]), "fleet"),
                EXIT_USAGE,
                "{cmd} must reject a trailing argument"
            );
            assert_eq!(
                run_root(&surface, &args(&[cmd]), "fleet"),
                EXIT_OK,
                "bare {cmd} stays accepted"
            );
        }
    }

    #[test]
    fn root_help_rejects_arguments_after_the_domain_name() {
        // #5652: `fleet help queue --bogus` printed the queue help and
        // exited 0 — the help arm resolved args[1] as the domain and
        // never looked at args[2..], unlike every sibling built-in.
        let surface = Surface::new(None, fleet_config::Config::default());
        assert_eq!(
            run_root(&surface, &args(&["help", "queue", "--bogus"]), "fleet"),
            EXIT_USAGE,
            "help must reject an argument after the domain name"
        );
        assert_eq!(
            run_root(
                &surface,
                &args(&["help", "queue", "claim", "extra"]),
                "fleet"
            ),
            EXIT_USAGE,
            "help must reject the first of several extra arguments"
        );
        assert_eq!(
            run_root(&surface, &args(&["help", "queue"]), "fleet"),
            EXIT_OK,
            "help with exactly one domain name stays accepted"
        );
        assert_eq!(
            run_root(&surface, &args(&["help", "nosuchdomain"]), "fleet"),
            EXIT_USAGE,
            "an unknown domain name stays a usage error"
        );
    }

    #[test]
    fn builtin_help_flags_print_usage_instead_of_erroring() {
        // #13175: the root built-ins rejected --help as an unexpected
        // argument (exit 2). A lone help flag now prints the built-in's
        // own usage and exits 0; a further argument still errors.
        let surface = Surface::new(None, fleet_config::Config::default());
        for cmd in ["version", "capabilities", "help"] {
            assert_eq!(
                run_root(&surface, &args(&[cmd, "--help"]), "fleet"),
                EXIT_OK,
                "{cmd} --help must print its usage"
            );
            assert_eq!(
                run_root(&surface, &args(&[cmd, "--help", "extra"]), "fleet"),
                EXIT_USAGE,
                "{cmd} --help with a further argument still errors"
            );
        }
    }

    #[test]
    fn serve_broker_role_help_prints_the_role_usage() {
        // #13175: `fleet serve <broker-role> --help` used to print the
        // generic serve domain help; the role's own usage now answers,
        // like the proxy and search roles.
        let serve = domain("serve").expect("serve domain exists");
        let surface = Surface::new(None, fleet_config::Config::default());
        for role in ["queue-broker", "secrets-broker"] {
            assert_eq!(
                run_domain(&surface, serve, &args(&[role, "--help"]), "fleet"),
                EXIT_OK,
                "fleet serve {role} --help must print the role usage"
            );
        }
    }

    #[test]
    fn shell_help_prints_the_shell_usage() {
        // #13175: `fleet shell --help` used to print the registry's
        // domain help, which names only the `targets` subcommand and
        // hides every flag; the shell's own usage now answers.
        let shell = domain("shell").expect("shell domain exists");
        let surface = Surface::new(None, fleet_config::Config::default());
        assert_eq!(
            run_domain(&surface, shell, &args(&["--help"]), "fleet"),
            EXIT_OK,
            "fleet shell --help must print the shell usage"
        );
    }

    #[test]
    fn serve_list_help_prints_domain_help_instead_of_erroring() {
        // #13175: a role list plus --help was the list parser's hard
        // error ("a serve list is role tokens only"); the serve
        // domain help now answers it.
        let serve = domain("serve").expect("serve domain exists");
        let surface = Surface::new(None, fleet_config::Config::default());
        assert_eq!(
            run_domain(
                &surface,
                serve,
                &args(&["queue-broker", "secrets-broker", "--help"]),
                "fleet"
            ),
            EXIT_OK,
            "a serve list with --help must print help, not the list error"
        );
    }

    #[test]
    fn serve_list_parses_two_or_more_distinct_roles() {
        let list = parse_serve_list(&args(&["queue-broker", "secrets-broker"]))
            .expect("two role tokens are a list")
            .expect("distinct roles parse");
        assert_eq!(list, vec![ServeRole::QueueBroker, ServeRole::SecretsBroker]);
        let list = parse_serve_list(&args(&["search", "proxy", "queue-broker"]))
            .expect("three role tokens are a list")
            .expect("distinct roles parse");
        assert_eq!(
            list,
            vec![ServeRole::Search, ServeRole::Proxy, ServeRole::QueueBroker]
        );
    }

    #[test]
    fn serve_list_rejects_duplicates_and_stray_tokens() {
        let dup = parse_serve_list(&args(&["queue-broker", "queue-broker"]))
            .expect("role tokens are a list")
            .expect_err("a duplicate role is an error");
        assert!(dup.contains("duplicate role 'queue-broker'"), "{dup}");
        let stray = parse_serve_list(&args(&["queue-broker", "secrets-broker", "--bogus"]))
            .expect("leading role tokens are a list")
            .expect_err("a stray token is an error");
        assert!(stray.contains("--bogus"), "{stray}");
    }

    #[test]
    fn malformed_serve_list_does_not_resolve_session_state() {
        let surface = Surface::new(None, fleet_config::Config::default());
        let serve = domain("serve").expect("serve domain exists");
        let initialized = std::cell::Cell::new(false);
        let code = run_domain_with_initializer(
            &surface,
            serve,
            &args(&["queue-broker", "queue-broker"]),
            "fleet",
            |_| {
                initialized.set(true);
                Ok(None)
            },
        );
        assert_eq!(code, EXIT_USAGE);
        assert!(
            !initialized.get(),
            "invalid argv must not inspect the marker"
        );
    }

    #[test]
    fn malformed_proxy_init_does_not_resolve_session_state_twice() {
        let surface = Surface::new(None, fleet_config::Config::default());
        let proxy = domain("proxy").expect("proxy domain exists");
        let initialized = std::cell::Cell::new(false);
        let code = run_domain_with_initializer(
            &surface,
            proxy,
            &args(&["init", "--bogus"]),
            "fleet",
            |_| {
                initialized.set(true);
                Ok(None)
            },
        );
        assert_eq!(code, EXIT_USAGE, "proxy init rejects leaf arguments");
        assert!(
            !initialized.get(),
            "proxy init validates its leaf before session resolution"
        );
    }

    #[test]
    fn root_init_help_and_extra_args_return_before_session_resolution() {
        let surface = Surface::new(None, fleet_config::Config::default());
        assert_eq!(
            run_init_call(&surface, &args(&["--help"])),
            EXIT_OK,
            "help must be available even with a stale marker"
        );
        assert_eq!(
            run_init_call(&surface, &args(&["--bogus"])),
            EXIT_USAGE,
            "extra arguments must be rejected before marker access"
        );
    }

    #[test]
    fn serve_list_leaves_single_role_invocations_alone() {
        // One role: not a list.
        assert!(parse_serve_list(&args(&["queue-broker"])).is_none());
        // A role plus its own tail (the search role's flags, a help
        // flag after a broker role): not a list; the single-role
        // paths keep their own argument rules for these.
        assert!(parse_serve_list(&args(&["search", "--port", "1234"])).is_none());
        assert!(parse_serve_list(&args(&["queue-broker", "--help"])).is_none());
        // No role at all: not a list.
        assert!(parse_serve_list(&args(&["--help"])).is_none());
        assert!(parse_serve_list(&args(&[])).is_none());
    }

    #[test]
    fn serve_set_covers_every_serve_token() {
        // Drew's "equivalent of all" criterion (#5698, carried by
        // #6264): the serve list can express the complete current
        // serve set — exactly the role tokens required_capability
        // accepts for the serve domain.
        for token in ["queue-broker", "secrets-broker", "search", "proxy"] {
            let role = ServeRole::from_token(token).expect("serve token has a role");
            assert!(SERVE_SET.contains(&role), "{token} missing from SERVE_SET");
            assert_eq!(role.token(), token);
        }
        assert_eq!(SERVE_SET.len(), 4);
    }

    #[test]
    fn queue_domain_version_rejects_trailing_arguments() {
        // #5603: the queue domain's --version shortcut in run_domain
        // checked only the first argument, so `fleet queue --version
        // --bogus` (and the repo-queue argv0 form) returned success.
        let surface = Surface::new(None, fleet_config::Config::default());
        let queue = domain("queue").expect("queue domain exists");
        // The registry includes queue even when this build carries only
        // the unavailable stub. Both spellings must refuse extra arguments,
        // and neither refusal may initialize a worktree marker (#34276).
        let (invalid, bare) = if cfg!(feature = "queue") {
            (EXIT_USAGE, EXIT_OK)
        } else {
            (EXIT_UNAVAILABLE, EXIT_UNAVAILABLE)
        };
        for flag in ["--version", "-V"] {
            let initialized = std::cell::Cell::new(false);
            assert_eq!(
                run_domain_with_initializer(
                    &surface,
                    queue,
                    &args(&[flag, "--bogus"]),
                    "fleet",
                    |_| {
                        initialized.set(true);
                        Ok(None)
                    },
                ),
                invalid,
                "{flag} must reject a trailing argument"
            );
            assert!(
                !initialized.get(),
                "malformed {flag} must not inspect marker"
            );
            assert_eq!(
                run_domain(&surface, queue, &args(&[flag]), "fleet"),
                bare,
                "bare {flag} must honor the compiled queue capability"
            );
        }
    }
}
