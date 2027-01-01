//! `fleet secrets` — resolve secrets by name, as a verb
//! (step 6, developing-today/code#5554).
//!
//! The domain layer over the fleet-secrets platform: until this
//! step the resolver chain existed with no shipped consumer (the
//! bin's only reference was a type assertion). Three verbs:
//!
//!   * `get <name>` — the default chain (#36355): local seat cache
//!     when present, then the Cloudflare secrets door as the
//!     PRIMARY broker leg, then the laptop broker fallback-only,
//!     then the stores (fleet-secrets' `Resolver::default_chain`,
//!     reused as-is). The value goes to stdout and nowhere else —
//!     errors are the platform's value-free shapes, printed to
//!     stderr.
//!   * `list` — names only, from the Cloudflare door first
//!     (#36355), then the broker legs. Total failure is loud
//!     (stderr + exit 3): a `bws` listing has different semantics
//!     (it enumerates the vault, not the broker's cache), so it is
//!     never silently substituted.
//!   * `set <name>` — write a secret (#15433, #10358 S4/D11): the
//!     value is read from stdin, never argv, the name is mapped by
//!     the profile's `Scope` exactly as `get` maps it, and the
//!     write goes through fleet-secrets' `BwsStore` (or `OpStore`
//!     for `--store 1password`, since #17143 added the `op` write
//!     path). `--store` / `--vault` select the write store for
//!     this call.
//!   * `put <name>` — the dual-write put (#13948 S5, #17143): one
//!     call writes BOTH stores (Bitwarden primary, 1Password
//!     mirror), each stamped at write time with the sync metadata
//!     naming the other side as counterpart. A one-sided outcome
//!     is reported by store name, never claimed as both, and
//!     leaves a name-only pending record in the store that landed
//!     for the reconcile to close.
//!   * `refresh` — force the local broker through its peer/upstream
//!     legs now (#13948 S5 §5.4) instead of at the next tick, wait
//!     for it to settle, and report which leg served it (`peer` |
//!     `upstream-delta` | `upstream-full`) with the resulting set
//!     size. A broker predating the leg field reports `unknown`.
//!
//! Exit codes: 0 ok · 2 usage · 3 unresolved / broker unavailable
//! (3 matches the dispatch domain's unresolved-token exit, #5432).

use fleet_config::Config;
use fleet_secrets::{
    BrokerSource, BwsStore, DirectBrokerSource, OpSource, OpStore, OpTokenRunner, Resolver, Scope,
    SecretError, SecretStore, StoreKind, StoreSelection, dual_put, pending_record_name,
};

const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
const EXIT_UNRESOLVED: i32 = 3;

/// Write one line to a writer, classifying the outcome (#5569).
/// A broken pipe means the downstream consumer closed early
/// (`fleet secrets list | head`): that is a quiet, successful exit
/// for a Unix filter, not an error. Every other write error stays
/// loud. `println!` must not be used for streamed output: it panics
/// on EPIPE.
#[derive(Debug, PartialEq, Eq)]
enum LineWrite {
    Written,
    BrokenPipe,
    Failed(std::io::ErrorKind),
}

fn write_line(w: &mut impl std::io::Write, line: &str) -> LineWrite {
    match writeln!(w, "{line}") {
        Ok(()) => LineWrite::Written,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => LineWrite::BrokenPipe,
        Err(e) => LineWrite::Failed(e.kind()),
    }
}

/// Print `text` (a single value) to stdout; broken pipe is a quiet
/// success (#5569), other write errors are loud.
fn print_value(text: &str) -> i32 {
    let mut out = std::io::stdout().lock();
    match write_line(&mut out, text) {
        LineWrite::Written | LineWrite::BrokenPipe => EXIT_OK,
        LineWrite::Failed(kind) => {
            eprintln!("fleet secrets: failed writing to stdout: {kind}");
            EXIT_UNRESOLVED
        }
    }
}

fn usage() -> i32 {
    eprintln!("usage: fleet secrets <command> [args...]");
    eprintln!();
    eprintln!("Commands:");
    eprintln!(
        "  get <name>   Resolve a secret by name (broker first, Bitwarden fallback); value to stdout"
    );
    eprintln!("  list         List the secrets-broker's cached names");
    eprintln!(
        "  set <name>   Store a secret in one store (Bitwarden by default); the value is read from stdin, never argv"
    );
    eprintln!(
        "  put <name>   Dual-write a secret to BOTH stores (Bitwarden + 1Password mirror); value from stdin"
    );
    eprintln!("  refresh      Force the local broker to refresh now; report the serving leg");
    eprintln!();
    eprintln!("get and list accept --store <bitwarden|1password> and --vault <vault>");
    EXIT_USAGE
}

pub fn run(config: &Config, args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("get") => cmd_get(config, &args[1..]),
        Some("list") => cmd_list(config, &args[1..]),
        Some("set") => cmd_set(config, &args[1..]),
        Some("put") => cmd_put(config, &args[1..]),
        Some("refresh") => cmd_refresh(config, &args[1..]),
        _ => usage(),
    }
}

const GET_USAGE: &str = "\
Usage: fleet secrets get [--store <store>] [--vault <vault>] <name>

Resolve a secret by name: the secrets-broker first, Bitwarden (`bws`)
as fallback. The value goes to stdout and nowhere else.

With a prefix configured ($FLEET_SECRETS_PREFIX, else `[secrets] prefix`
in fleet.toml), a name reads `<prefix>.<name>`; a name that already
starts with `<prefix>.` is used as is.

--store (bitwarden|1password) and --vault select the store for this
call, over $FLEET_SECRETS_STORE/$FLEET_SECRETS_VAULT, over `[secrets]
store`/`vault` in fleet.toml. A vault with no store, or an unknown
store, is a usage error (exit 2).

--upstream bypasses the local broker cache and resolves through the
broker network path and the stores (#13948 S5 §5.4); --no-cache
bypasses every broker leg and goes straight to the stores. The two
are mutually exclusive.";

const LIST_USAGE: &str = "\
Usage: fleet secrets list [--store <store>] [--vault <vault>]

List the names in the secrets-broker's cache (names only, never values).

With a prefix configured ($FLEET_SECRETS_PREFIX, else `[secrets] prefix`
in fleet.toml), only names under `<prefix>.` are listed, shown without
it. A broker that does not support a scoped list is exit 3.

--store/--vault select the store as for `get`. With store
`bitwarden` and a vault, only that project's names are listed. With
store `1password`, names come from `op item list` in the vault.";

const SET_USAGE: &str = "\
Usage: fleet secrets set <name> [--store <store>] [--vault <vault>]

Store a secret in Bitwarden through `bws`. The value is read from
stdin (a single trailing newline is stripped) and never taken from
argv, printed, or logged.

With a prefix configured ($FLEET_SECRETS_PREFIX, else `[secrets] prefix`
in fleet.toml), the name is written as `<prefix>.<name>`; a name that
already starts with `<prefix>.` is used as is — the same mapping `get`
applies, so a scoped `set` is read back by a scoped `get`.

--store is `bitwarden` (the default) or `1password`; --vault names
the Bitwarden project to write into, overriding `[secrets]
bws_project_id` / $FLEET_BWS_PROJECT_ID, or the 1Password vault for
a 1password write. The $FLEET_SECRETS_STORE and $FLEET_SECRETS_VAULT
variables are the flag fallbacks. For a dual write to both stores
in one call, use `fleet secrets put`.";

const PUT_USAGE: &str = "\
Usage: fleet secrets put <name>

Dual-write a secret to BOTH stores in one call (#13948 S5): the
Bitwarden Secrets project is the primary — its write is the commit
point — and the 1Password vault is the mirror. The value is read
from stdin (a single trailing newline is stripped) and never taken
from argv, printed, or logged.

Each side is stamped at write time with the sync metadata
(`fleet-sync/1 counterpart=<other-store>:<name> kind=secret
hash=<anchor>`), so the reconcile can prove both sides hold the
same write from the stamps alone.

Outcomes are reported by store name, never values:

    put <name>: bitwarden ok, 1password ok

A mirror failure after the primary landed exits 3, reports the
one-sided state by store name, and leaves a name-only pending
record (`fleet-sync.pending.<name>`) in the primary for the
reconcile to close. A primary failure lands nothing and exits 3.

A seat holding only the primary store escalates the put to the
secrets broker (#18693, #13948 S5 §5.5): the broker seat holds
both stores and performs the same stamped dual write, answering
the same name-only outcome (its report lines carry `(via broker
escalation)`). The value travels in the authenticated request
body only. A seat missing the primary store exits 3 naming it —
put never falls back to a silent single-store write.

With a prefix configured ($FLEET_SECRETS_PREFIX, else `[secrets]
prefix` in fleet.toml), the name is written as `<prefix>.<name>`,
the same mapping `get` and `set` apply.";

const REFRESH_USAGE: &str = "\
Usage: fleet secrets refresh

Force the local secrets broker to refresh now — through its peer
leg first, then the upstream store legs — wait for it to settle,
and report which leg served it with the resulting set size:

    refresh complete: leg=peer secrets=244 last_refresh_unix=1764123456

The leg is `peer`, `upstream-delta`, or `upstream-full` (#13948 S5
§5.4); a broker predating the leg field reports `unknown`. Output
carries counts only, never secret names or values. Exit 3 when the
broker is unreachable, the refresh fails, or it does not settle
within the wait bound.";

/// The usage a `--help`/`-h` flag anywhere in a leaf verb's arguments
/// asks for, if any (#5627). Every other fleet leaf verb answers a help
/// flag with its usage on stdout at exit 0 (dispatch, search, proxy —
/// #5560, #5619); the help check runs before arity and before any
/// resolver or broker contact, so a help request is never mistaken for
/// a secret name or a listing attempt. Non-help stray arguments keep
/// the usage-error path in the verbs below.
fn leaf_help_usage(verb: &str, args: &[String]) -> Option<&'static str> {
    if !args.iter().any(|a| a == "--help" || a == "-h") {
        return None;
    }
    match verb {
        "get" => Some(GET_USAGE),
        "list" => Some(LIST_USAGE),
        "set" => Some(SET_USAGE),
        "put" => Some(PUT_USAGE),
        "refresh" => Some(REFRESH_USAGE),
        _ => None,
    }
}

/// The `--store` / `--vault` flags of a leaf verb (#10358 S3),
/// separated from its positional arguments. A flag missing its
/// value, or an unknown flag, is `Err(())` — a usage error.
/// `get` additionally accepts `--upstream` and `--no-cache`
/// (#13948 S5 §5.4), which are mutually exclusive: both together
/// is a usage error.
#[derive(Debug)]
struct StoreFlags {
    store: Option<String>,
    vault: Option<String>,
    upstream: bool,
    no_cache: bool,
    positional: Vec<String>,
}

fn parse_store_flags(args: &[String]) -> Result<StoreFlags, ()> {
    let mut flags = StoreFlags {
        store: None,
        vault: None,
        upstream: false,
        no_cache: false,
        positional: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--store" => {
                i += 1;
                flags.store = Some(args.get(i).ok_or(())?.clone());
            }
            "--vault" => {
                i += 1;
                flags.vault = Some(args.get(i).ok_or(())?.clone());
            }
            "--upstream" => {
                flags.upstream = true;
            }
            "--no-cache" => {
                flags.no_cache = true;
            }
            other if other.starts_with('-') => return Err(()),
            other => flags.positional.push(other.to_string()),
        }
        i += 1;
    }
    if flags.upstream && flags.no_cache {
        return Err(());
    }
    Ok(flags)
}

/// The store selection for a call: flags over env over config (D9).
/// An unusable selection is a usage error (exit 2).
fn selection_for(config: &Config, flags: &StoreFlags) -> Result<StoreSelection, i32> {
    StoreSelection::from_flags_and_config(flags.store.as_deref(), flags.vault.as_deref(), config)
        .map_err(|e| {
            eprintln!("fleet secrets: {e}");
            EXIT_USAGE
        })
}

fn cmd_get(config: &Config, args: &[String]) -> i32 {
    if let Some(usage_text) = leaf_help_usage("get", args) {
        println!("{usage_text}");
        return EXIT_OK;
    }
    let flags = match parse_store_flags(args) {
        Ok(flags) => flags,
        Err(()) => {
            eprintln!(
                "usage: fleet secrets get [--store <store>] [--vault <vault>] [--upstream | --no-cache] <name>"
            );
            return EXIT_USAGE;
        }
    };
    // Exactly one name, and not a flag: a leading '-' would be a
    // caller bug (help flags are answered above), never a secret
    // name worth resolving.
    if flags.positional.len() != 1 || flags.positional[0].starts_with('-') {
        eprintln!(
            "usage: fleet secrets get [--store <store>] [--vault <vault>] [--upstream | --no-cache] <name>"
        );
        return EXIT_USAGE;
    }
    let name = &flags.positional[0];
    let selection = match selection_for(config, &flags) {
        Ok(selection) => selection,
        Err(code) => return code,
    };
    // #13948 S5 §5.4: explicit cache controls ride the same store
    // selection — only the broker legs drop out.
    let bypass = if flags.upstream {
        fleet_secrets::CacheBypass::Upstream
    } else if flags.no_cache {
        fleet_secrets::CacheBypass::NoCache
    } else {
        fleet_secrets::CacheBypass::None
    };
    // #10358 S1: a configured prefix maps the name once, before any
    // source sees it; with none configured the scope is the identity.
    let scope = match Scope::from_config(config) {
        Ok(scope) => scope,
        Err(e) => {
            eprintln!("fleet secrets: secrets prefix: {e}");
            return EXIT_USAGE;
        }
    };
    match Resolver::chain_for_with_bypass(config, &selection, bypass).resolve_scoped(&scope, name) {
        Ok(value) => print_value(value.expose()),
        Err(e) => {
            eprintln!("fleet secrets: {e}");
            EXIT_UNRESOLVED
        }
    }
}

/// The parsed arguments of `fleet secrets set` (#15433). The value
/// is deliberately not a field: it arrives on stdin only, so it can
/// never be supplied (or leaked) through argv.
#[derive(Debug, PartialEq, Eq)]
struct SetArgs {
    name: String,
    store: Option<String>,
    vault: Option<String>,
}

/// Parse `set` arguments: exactly one positional name plus the
/// `--store` / `--vault` flags, in any order. Anything else — no
/// name, a second positional (the shape a value-on-argv attempt
/// takes), an unknown flag, a flag without its value — is a usage
/// error. An empty flag value counts as unset (#10358 D9).
fn parse_set_args(args: &[String]) -> Result<SetArgs, ()> {
    let mut parsed = SetArgs {
        name: String::new(),
        store: None,
        vault: None,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--store" | "--vault" => {
                let value = iter.next().ok_or(())?;
                if value.starts_with('-') {
                    return Err(());
                }
                let slot = if arg == "--store" {
                    &mut parsed.store
                } else {
                    &mut parsed.vault
                };
                *slot = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                };
            }
            _ if arg.starts_with('-') => return Err(()),
            _ => {
                if !parsed.name.is_empty() {
                    return Err(());
                }
                parsed.name = arg.clone();
            }
        }
    }
    if parsed.name.is_empty() {
        return Err(());
    }
    Ok(parsed)
}

/// Which store a `set` writes to, decided before stdin is read or
/// any store is contacted. `Err` carries the exit code and a
/// value-free message: an unknown store is a usage error (exit 2,
/// #10358 §5), and `--vault` without a store is a usage error (the
/// D8 rule that a vault needs its store named). A `1password` write
/// goes through `OpStore` (#17143 added the `op` write path; before
/// it, #15433 refused the store outright).
#[derive(Debug, PartialEq, Eq)]
enum SetStore {
    /// Bitwarden through `BwsStore`; the vault, when present, is the
    /// project id the write goes into, overriding `bws_project_id`.
    Bitwarden { project: Option<String> },
    /// 1Password through `OpStore`; the vault, when present, names
    /// the vault to write into, overriding the configured vault.
    OnePassword { vault: Option<String> },
}

fn set_store_choice(store: Option<&str>, vault: Option<&str>) -> Result<SetStore, (i32, String)> {
    match store {
        None => {
            if vault.is_some() {
                Err((
                    EXIT_USAGE,
                    "--vault needs --store: a vault is only meaningful for a named store"
                        .to_string(),
                ))
            } else {
                Ok(SetStore::Bitwarden { project: None })
            }
        }
        Some("bitwarden") => Ok(SetStore::Bitwarden {
            project: vault.map(str::to_string),
        }),
        Some("1password") => Ok(SetStore::OnePassword {
            vault: vault.map(str::to_string),
        }),
        Some(other) => Err((
            EXIT_USAGE,
            format!("unknown secrets store {other:?}: expected \"bitwarden\" or \"1password\""),
        )),
    }
}

/// The value `set` stores, from the raw stdin text: a single
/// trailing newline (and the `\r` of a CRLF pair) is the line
/// terminator a pipe or heredoc adds, not part of the secret.
/// Everything else is stored exactly as read.
fn stdin_value(raw: &str) -> &str {
    match raw.strip_suffix('\n') {
        Some(body) => body.strip_suffix('\r').unwrap_or(body),
        None => raw,
    }
}

/// A secret writer for `set`: the seam the §6 matrix tests drive
/// with a fake store. Production writes through [`BwsStore`].
trait SecretWriter {
    fn write_secret(&self, name: &str, value: &str) -> Result<(), SecretError>;
}

impl SecretWriter for BwsStore {
    fn write_secret(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.store(name, value)
    }
}

impl SecretWriter for OpStore {
    fn write_secret(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.store(name, value)
    }
}

/// Store `value` under `name` mapped through `scope` (#10358 D11:
/// `set` is symmetric with `get`). The oracle is the design record's
/// §6 matrix: the writer is asked for exactly `scope.to_full(name)`,
/// a refused mapping never reaches the writer, and the exit codes
/// match `get` — 0 stored, 3 on a refused name or a failed write.
fn run_set_with_writer(writer: &dyn SecretWriter, scope: &Scope, name: &str, value: &str) -> i32 {
    let full = match scope.to_full(name) {
        Ok(full) => full,
        Err(e) => {
            eprintln!("fleet secrets: {e}");
            return EXIT_UNRESOLVED;
        }
    };
    match writer.write_secret(&full, value) {
        Ok(()) => EXIT_OK,
        Err(e) => {
            eprintln!("fleet secrets: {e}");
            EXIT_UNRESOLVED
        }
    }
}

fn cmd_set(config: &Config, args: &[String]) -> i32 {
    if let Some(usage_text) = leaf_help_usage("set", args) {
        println!("{usage_text}");
        return EXIT_OK;
    }
    let parsed = match parse_set_args(args) {
        Ok(parsed) => parsed,
        Err(()) => {
            eprintln!("usage: fleet secrets set <name> [--store <store>] [--vault <vault>]");
            return EXIT_USAGE;
        }
    };
    // Flag, then environment (#10358 D9 precedence, applied to the
    // set-only store/vault selection until S3 generalises it).
    let env_store = std::env::var("FLEET_SECRETS_STORE").ok();
    let env_vault = std::env::var("FLEET_SECRETS_VAULT").ok();
    let store = parsed
        .store
        .as_deref()
        .or_else(|| env_store.as_deref().filter(|v| !v.is_empty()));
    let vault = parsed
        .vault
        .as_deref()
        .or_else(|| env_vault.as_deref().filter(|v| !v.is_empty()));
    let choice = match set_store_choice(store, vault) {
        Ok(choice) => choice,
        Err((code, message)) => {
            eprintln!("fleet secrets: {message}");
            return code;
        }
    };
    let scope = match Scope::from_config(config) {
        Ok(scope) => scope,
        Err(e) => {
            eprintln!("fleet secrets: secrets prefix: {e}");
            return EXIT_USAGE;
        }
    };
    let writer: Box<dyn SecretWriter> = match choice {
        SetStore::Bitwarden { project } => match project {
            Some(project) => Box::new(BwsStore::new(project)),
            None => match BwsStore::from_config(config) {
                Some(store) => Box::new(store),
                None => {
                    eprintln!(
                        "fleet secrets: no Bitwarden project is configured for writes: set \
                         [secrets] bws_project_id or $FLEET_BWS_PROJECT_ID, or pass \
                         --store bitwarden --vault <project-id>"
                    );
                    return EXIT_UNRESOLVED;
                }
            },
        },
        SetStore::OnePassword { vault } => {
            let store = match vault {
                Some(vault) => OpStore::from_values(
                    Some(&vault),
                    None,
                    Box::new(OpTokenRunner::from_environment()),
                ),
                None => OpStore::from_config_or_discovery(config),
            };
            match store {
                Some(store) => Box::new(store),
                None => {
                    eprintln!(
                        "fleet secrets: no 1Password vault is configured for writes: set \
                         [secrets] op_vault or $FLEET_OP_VAULT, or pass \
                         --store 1password --vault <vault>"
                    );
                    return EXIT_UNRESOLVED;
                }
            }
        }
    };
    let mut raw = String::new();
    if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut raw) {
        eprintln!("fleet secrets: failed reading the value from stdin: {e}");
        return EXIT_UNRESOLVED;
    }
    run_set_with_writer(writer.as_ref(), &scope, &parsed.name, stdin_value(&raw))
}

/// The parsed arguments of `fleet secrets put` (#17143): exactly
/// one positional name and no flags — a put is dual by definition,
/// so a `--store` flag would be a lie about what the verb does.
/// Anything else is a usage error, including a second positional
/// (the shape a value-on-argv attempt takes).
fn parse_put_args(args: &[String]) -> Result<String, ()> {
    let mut name: Option<String> = None;
    for arg in args {
        if arg.starts_with('-') || name.is_some() {
            return Err(());
        }
        name = Some(arg.clone());
    }
    name.ok_or(())
}

/// Run a dual-write put through two stores and render its outcome
/// as one report line (names and store kinds only, never values).
/// The seam the `put` tests drive with fake stores. Exit codes
/// match `set`: 0 when the put landed — for `put` that means BOTH
/// stores — and 3 for a refused name, a failed primary, or a
/// one-sided outcome.
fn run_put_with_stores(
    primary: &dyn SecretStore,
    mirror: &dyn SecretStore,
    scope: &Scope,
    name: &str,
    value: &str,
) -> (i32, String) {
    let full = match scope.to_full(name) {
        Ok(full) => full,
        Err(e) => return (EXIT_UNRESOLVED, format!("fleet secrets: {e}")),
    };
    match dual_put(primary, mirror, &full, value) {
        Ok(report) if report.both_landed() => (
            EXIT_OK,
            format!(
                "put {full}: {} ok, {} ok",
                primary.store_kind(),
                mirror.store_kind()
            ),
        ),
        Ok(report) => {
            let (failed_kind, detail) = report
                .failed
                .clone()
                .unwrap_or_else(|| (mirror.store_kind(), "unknown failure".to_string()));
            let pending = match &report.pending_record {
                Some(Ok(())) => format!(
                    "; pending record {} left in {} for the reconcile",
                    pending_record_name(&full),
                    primary.store_kind()
                ),
                Some(Err(pe)) => format!("; pending record could not be written: {pe}"),
                None => String::new(),
            };
            (
                EXIT_UNRESOLVED,
                format!(
                    "put {full}: {} ok, {failed_kind} FAILED ({detail}){pending}",
                    primary.store_kind()
                ),
            )
        }
        Err(e) => (
            EXIT_UNRESOLVED,
            format!(
                "put {full}: {} FAILED ({e}), {} not attempted",
                primary.store_kind(),
                mirror.store_kind()
            ),
        ),
    }
}

/// The broker escalation a one-store-node `put` rides (#18693):
/// one `POST /put` exchange, answered as status + JSON body. The
/// seam the escalation tests drive with a fake exchange.
trait PutEscalation {
    fn post_put(
        &self,
        name: &str,
        value: &str,
    ) -> Result<(u16, serde_json::Value), fleet_secrets::SecretError>;
}

impl PutEscalation for fleet_secrets::DirectBrokerSource {
    fn post_put(
        &self,
        name: &str,
        value: &str,
    ) -> Result<(u16, serde_json::Value), fleet_secrets::SecretError> {
        fleet_secrets::DirectBrokerSource::post_put(self, name, value)
    }
}

impl PutEscalation for fleet_secrets::BrokerSource {
    fn post_put(
        &self,
        name: &str,
        value: &str,
    ) -> Result<(u16, serde_json::Value), fleet_secrets::SecretError> {
        let response = fleet_secrets::BrokerSource::post_put(self, name, value)?;
        Ok((response.status, response.body))
    }
}

/// The name-only outcome of a broker-escalated put (#18693), read
/// from the broker's answer. A body that does not carry the
/// committed flag is an error, never a report — a put is not
/// claimed on a shape the broker never sent.
#[derive(Debug, PartialEq, Eq)]
enum BrokerPutOutcome {
    Complete,
    Pending {
        failed_store: String,
        detail: String,
        pending_record: bool,
    },
}

fn broker_put_outcome(status: u16, body: &serde_json::Value) -> Result<BrokerPutOutcome, String> {
    if status == 401 {
        return Err("broker refused the put (unauthorized)".to_string());
    }
    if status != 200 {
        let detail = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("no detail");
        return Err(format!("broker answered HTTP {status}: {detail}"));
    }
    if body.get("committed").and_then(|v| v.as_bool()) != Some(true) {
        return Err("broker answered 200 without committing the put".to_string());
    }
    match body.get("propagation").and_then(|v| v.as_str()) {
        Some("complete") => Ok(BrokerPutOutcome::Complete),
        Some("pending") => Ok(BrokerPutOutcome::Pending {
            failed_store: body
                .get("failed_store")
                .and_then(|v| v.as_str())
                .unwrap_or("1password")
                .to_string(),
            detail: body
                .get("detail")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown failure")
                .to_string(),
            pending_record: body
                .get("pending_record")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        }),
        _ => Err("broker answered 200 without a propagation state".to_string()),
    }
}

/// Run a put through the broker escalation and render its outcome
/// as one report line (names and store kinds only, never values).
/// Exit codes match the local dual write: 0 when both stores
/// landed, 3 for a one-sided outcome or a refused put.
fn run_put_with_escalation(
    escalation: &dyn PutEscalation,
    scope: &Scope,
    name: &str,
    value: &str,
) -> (i32, String) {
    let full = match scope.to_full(name) {
        Ok(full) => full,
        Err(e) => return (EXIT_UNRESOLVED, format!("fleet secrets: {e}")),
    };
    match escalation.post_put(&full, value) {
        Ok((status, body)) => match broker_put_outcome(status, &body) {
            Ok(BrokerPutOutcome::Complete) => (
                EXIT_OK,
                format!(
                    "put {full}: {} ok, {} ok (via broker escalation)",
                    "bitwarden", "1password"
                ),
            ),
            Ok(BrokerPutOutcome::Pending {
                failed_store,
                detail,
                pending_record,
            }) => {
                let pending = if pending_record {
                    format!(
                        "; pending record {} left in {} for the reconcile",
                        pending_record_name(&full),
                        "bitwarden"
                    )
                } else {
                    "; pending record could not be written".to_string()
                };
                (
                    EXIT_UNRESOLVED,
                    format!(
                        "put {full}: {} ok, {failed_store} FAILED ({detail}) — committed, \
                         propagation pending{pending} (via broker escalation)",
                        "bitwarden"
                    ),
                )
            }
            Err(detail) => (
                EXIT_UNRESOLVED,
                format!("put {full}: escalation failed: {detail}"),
            ),
        },
        Err(e) => (
            EXIT_UNRESOLVED,
            format!("put {full}: escalation failed: {e}"),
        ),
    }
}

fn cmd_put(config: &Config, args: &[String]) -> i32 {
    if let Some(usage_text) = leaf_help_usage("put", args) {
        println!("{usage_text}");
        return EXIT_OK;
    }
    let name = match parse_put_args(args) {
        Ok(name) => name,
        Err(()) => {
            eprintln!("usage: fleet secrets put <name>");
            return EXIT_USAGE;
        }
    };
    let scope = match Scope::from_config(config) {
        Ok(scope) => scope,
        Err(e) => {
            eprintln!("fleet secrets: secrets prefix: {e}");
            return EXIT_USAGE;
        }
    };
    // Both stores must be configured before stdin is read: a put
    // that cannot dual-write fails here, naming the missing store,
    // rather than writing one side silently (#17143).
    let primary = match BwsStore::from_config(config) {
        Some(store) => store,
        None => {
            eprintln!(
                "fleet secrets: put needs the primary store: no Bitwarden project is \
                 configured for writes: set [secrets] bws_project_id or $FLEET_BWS_PROJECT_ID"
            );
            return EXIT_UNRESOLVED;
        }
    };
    let mirror = OpStore::from_config_or_discovery(config);
    let mut raw = String::new();
    if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut raw) {
        eprintln!("fleet secrets: failed reading the value from stdin: {e}");
        return EXIT_UNRESOLVED;
    }
    // #18693 (#13948 S5 §5.5): a seat holding only the primary
    // store escalates the put to the broker — the dual-store
    // writer seat — instead of refusing. The escalation is chosen
    // only in that one-store shape: with both stores configured
    // the local dual write below is the path, and with the
    // primary missing the put already refused above.
    let Some(mirror) = mirror else {
        let escalation: Box<dyn PutEscalation> =
            match fleet_secrets::DirectBrokerSource::from_config(config) {
                Some(direct) => Box::new(direct),
                None => Box::new(fleet_secrets::BrokerSource::new(
                    config.broker_socket(),
                    config.secrets_token_file(),
                )),
            };
        let (code, line) =
            run_put_with_escalation(escalation.as_ref(), &scope, &name, stdin_value(&raw));
        if code == EXIT_OK {
            println!("{line}");
        } else {
            eprintln!("{line}");
        }
        return code;
    };
    let (code, line) = run_put_with_stores(&primary, &mirror, &scope, &name, stdin_value(&raw));
    if code == EXIT_OK {
        println!("{line}");
    } else {
        eprintln!("{line}");
    }
    code
}

/// The parsed arguments of `fleet secrets refresh`: none. A
/// refresh names no secret and takes no flags — anything past a
/// help flag is a usage error, so a mistyped secret name can never
/// be mistaken for a refresh.
fn refresh_args_ok(args: &[String]) -> bool {
    args.is_empty()
}

/// How long `refresh` waits for the broker to settle: a full
/// upstream list lands in seconds (§3: 0.89 s for 244 secrets), so
/// two minutes is a generous bound, not a hang.
const REFRESH_DEADLINE_SECS: u64 = 120;
const REFRESH_POLL_INTERVAL_MS: u64 = 500;

/// The settled refresh `refresh` reports (#13948 S5 §5.4): the
/// serving leg and the resulting set size. Counts only — never
/// names or values.
#[derive(Debug, PartialEq, Eq)]
struct RefreshReport {
    leg: String,
    secrets: u64,
    last_refresh_unix: Option<u64>,
}

/// Read a broker `/health` body as a settled report. A non-serving
/// broker is an error, never a report; a broker predating the S5
/// leg field reports `unknown` rather than failing, so `refresh`
/// keeps working across a mixed-fleet rollout.
fn refresh_report_from_health(body: &serde_json::Value) -> Result<RefreshReport, String> {
    if body.get("serving").and_then(|v| v.as_bool()) != Some(true) {
        return Err("broker is not serving".to_string());
    }
    Ok(RefreshReport {
        leg: body
            .get("last_refresh_leg")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string(),
        secrets: body.get("secrets").and_then(|v| v.as_u64()).unwrap_or(0),
        last_refresh_unix: body.get("last_refresh_unix").and_then(|v| v.as_u64()),
    })
}

/// The broker exchange `refresh` drives: trigger plus health poll.
/// Two transports, one contract — the direct socket on the laptop
/// (#6218), the framed session-broker route elsewhere.
enum RefreshExchange {
    Direct(fleet_secrets::DirectBrokerSource),
    Framed(fleet_secrets::BrokerSource),
}

impl RefreshExchange {
    fn post_refresh(&self) -> Result<(u16, serde_json::Value), fleet_secrets::SecretError> {
        match self {
            RefreshExchange::Direct(d) => d.post_refresh(),
            RefreshExchange::Framed(f) => f.post_refresh().map(|r| (r.status, r.body)),
        }
    }

    fn health(&self) -> Result<(u16, serde_json::Value), fleet_secrets::SecretError> {
        match self {
            RefreshExchange::Direct(d) => d.health(),
            RefreshExchange::Framed(f) => f.health().map(|r| (r.status, r.body)),
        }
    }
}

fn cmd_refresh(config: &Config, args: &[String]) -> i32 {
    if let Some(usage_text) = leaf_help_usage("refresh", args) {
        println!("{usage_text}");
        return EXIT_OK;
    }
    if !refresh_args_ok(args) {
        eprintln!("usage: fleet secrets refresh");
        return EXIT_USAGE;
    }
    // #6218: on the laptop the broker's own socket answers
    // directly (no session broker exists there); elsewhere the
    // session-broker source reads the same route.
    let exchange = match fleet_secrets::DirectBrokerSource::from_config(config) {
        Some(direct) => RefreshExchange::Direct(direct),
        None => RefreshExchange::Framed(fleet_secrets::BrokerSource::new(
            config.broker_socket(),
            config.secrets_token_file(),
        )),
    };
    match exchange.post_refresh() {
        Ok((202, _)) => {}
        Ok((status, _)) => {
            eprintln!("fleet secrets: broker refused the refresh (status {status})");
            return EXIT_UNRESOLVED;
        }
        Err(e) => {
            eprintln!("fleet secrets: {e}");
            return EXIT_UNRESOLVED;
        }
    }
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_secs(REFRESH_DEADLINE_SECS);
    loop {
        match exchange.health() {
            Ok((_, body)) => {
                let refreshing = body
                    .get("refreshing")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !refreshing {
                    return match refresh_report_from_health(&body) {
                        Ok(report) => {
                            let unix = report
                                .last_refresh_unix
                                .map(|u| u.to_string())
                                .unwrap_or_else(|| "none".to_string());
                            println!(
                                "refresh complete: leg={} secrets={} last_refresh_unix={unix}",
                                report.leg, report.secrets
                            );
                            EXIT_OK
                        }
                        Err(detail) => {
                            eprintln!("fleet secrets: refresh settled but {detail}");
                            EXIT_UNRESOLVED
                        }
                    };
                }
            }
            Err(e) => {
                eprintln!("fleet secrets: {e}");
                return EXIT_UNRESOLVED;
            }
        }
        if std::time::Instant::now() >= deadline {
            eprintln!("fleet secrets: refresh did not settle within {REFRESH_DEADLINE_SECS}s");
            return EXIT_UNRESOLVED;
        }
        std::thread::sleep(std::time::Duration::from_millis(REFRESH_POLL_INTERVAL_MS));
    }
}

/// The names a scoped `list` prints (#10358 D5): only stored names
/// under the prefix, each shown as [`Scope::display`] gives it, in the
/// broker's order.
fn scoped_listing(scope: &Scope, stored: &[String]) -> Vec<String> {
    stored
        .iter()
        .filter_map(|name| scope.display(name))
        .collect()
}

fn cmd_list(config: &Config, args: &[String]) -> i32 {
    if let Some(usage_text) = leaf_help_usage("list", args) {
        println!("{usage_text}");
        return EXIT_OK;
    }
    let flags = match parse_store_flags(args) {
        Ok(flags) => flags,
        Err(()) => {
            eprintln!("usage: fleet secrets list [--store <store>] [--vault <vault>]");
            return EXIT_USAGE;
        }
    };
    if !flags.positional.is_empty() {
        eprintln!("usage: fleet secrets list [--store <store>] [--vault <vault>]");
        return EXIT_USAGE;
    }
    // Cache controls are a `get` surface (#13948 S5 §5.4): a
    // broker names listing is already the cache contents, so
    // `--upstream` / `--no-cache` on `list` is a usage error,
    // never a silently ignored flag.
    if flags.upstream || flags.no_cache {
        eprintln!("usage: fleet secrets list [--store <store>] [--vault <vault>]");
        return EXIT_USAGE;
    }
    let selection = match selection_for(config, &flags) {
        Ok(selection) => selection,
        Err(code) => return code,
    };
    // #6218: on the laptop the broker's own socket answers
    // directly (no session broker exists there); elsewhere the
    // session-broker source reads the same route.
    // #10358 S2: a configured prefix asks the broker for its names only
    // (`GET /secrets?prefix=P`) and filters again here, so output is
    // right against any broker; an unscoped list sends no query.
    let scope = match Scope::from_config(config) {
        Ok(scope) => scope,
        Err(e) => {
            eprintln!("fleet secrets: secrets prefix: {e}");
            return EXIT_USAGE;
        }
    };
    // #10358 S3 (D8): a 1password selection lists from `op`, never
    // the broker. The vault is the selection's, else $FLEET_OP_VAULT;
    // with no usable vault the listing fails loud (exit 3) rather
    // than printing an empty success.
    if selection.store == StoreKind::OnePassword {
        let vault = selection
            .vault
            .clone()
            .or_else(|| std::env::var(OpSource::VAULT_ENV).ok());
        let field = std::env::var(OpSource::FIELD_ENV).ok();
        let names_result = match OpSource::from_values(
            vault.as_deref(),
            field.as_deref(),
            Box::new(fleet_secrets::ProcessRunner::new()),
        ) {
            Some(op) => op.list_names(),
            None => Err(fleet_secrets::SecretError::Unavailable {
                source: "op",
                name: "names".to_string(),
                detail: "list is not supported for 1password yet: no vault is named \
                         (set --vault, $FLEET_SECRETS_VAULT, [secrets] vault, or \
                         $FLEET_OP_VAULT)"
                    .to_string(),
            }),
        };
        return print_listing(names_result, &scope);
    }
    // #36355: the Cloudflare door is the primary broker, so its
    // names listing answers first and `list` works with the laptop
    // asleep. A vault-scoped selection skips the door (the door
    // holds the synced set, not one Bitwarden project); an empty
    // or failed door listing falls through to the broker legs,
    // whose failure stays loud.
    if selection.vault.is_none() {
        if let Some(door) = fleet_secrets::CloudflareDoorSource::from_config(config) {
            if let Ok(names) = door.list_names() {
                if !names.is_empty() {
                    return print_listing(Ok(names), &scope);
                }
            }
        }
    }
    let names_result = match fleet_secrets::DirectBrokerSource::from_config(config) {
        Some(direct) => direct.list_names_scoped(&scope, &selection),
        None => BrokerSource::new(config.broker_socket(), config.secrets_token_file())
            .list_names_scoped(&scope, &selection),
    };
    print_listing(names_result, &scope)
}

/// Print a listing's names through the scope's display filter, or
/// fail loud: a listing error is stderr + exit 3, never an empty
/// success.
fn print_listing(
    names_result: Result<Vec<String>, fleet_secrets::SecretError>,
    scope: &Scope,
) -> i32 {
    match names_result {
        Ok(names) => {
            let mut out = std::io::stdout().lock();
            for name in &scoped_listing(&scope, &names) {
                match write_line(&mut out, name) {
                    LineWrite::Written => {}
                    // Downstream closed early (`| head`): quiet exit.
                    LineWrite::BrokenPipe => return EXIT_OK,
                    LineWrite::Failed(kind) => {
                        eprintln!("fleet secrets: failed writing to stdout: {kind}");
                        return EXIT_UNRESOLVED;
                    }
                }
            }
            EXIT_OK
        }
        Err(e) => {
            eprintln!("fleet secrets: {e}");
            EXIT_UNRESOLVED
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn get_help_forms_name_the_get_usage() {
        for form in [
            args(&["--help"]),
            args(&["-h"]),
            args(&["some-name", "--help"]),
            args(&["--help", "some-name"]),
        ] {
            assert_eq!(leaf_help_usage("get", &form), Some(GET_USAGE));
        }
    }

    #[test]
    fn scoped_list_shows_only_names_under_the_prefix() {
        // #10358 S2, design record §6.
        let stored = args(&["alpha", "42.alpha", "42.42.x", "420.y", "43.z"]);
        let scope = Scope::prefixed("42").unwrap();
        assert_eq!(scoped_listing(&scope, &stored), ["alpha", "42.42.x"]);
        // No prefix: every name, in the broker's order.
        assert_eq!(scoped_listing(&Scope::none(), &stored), stored);
    }

    #[test]
    fn store_flags_parse_around_the_positional_name() {
        // #10358 S3: flags may precede or follow the name; values are
        // consumed, positionals keep their order.
        let flags = parse_store_flags(&args(&["--store", "bitwarden", "alpha"])).unwrap();
        assert_eq!(flags.store.as_deref(), Some("bitwarden"));
        assert_eq!(flags.positional, ["alpha"]);
        let flags = parse_store_flags(&args(&[
            "alpha",
            "--vault",
            "proj-1",
            "--store",
            "1password",
        ]))
        .unwrap();
        assert_eq!(flags.vault.as_deref(), Some("proj-1"));
        assert_eq!(flags.store.as_deref(), Some("1password"));
        assert_eq!(flags.positional, ["alpha"]);
        // A flag without a value, and an unknown flag, are usage errors.
        assert!(parse_store_flags(&args(&["--store"])).is_err());
        assert!(parse_store_flags(&args(&["--bogus", "x"])).is_err());
        assert!(parse_store_flags(&args(&[])).is_ok());
    }

    #[test]
    fn get_cache_flags_parse_and_conflict() {
        // #13948 S5 §5.4: each cache control parses in any
        // position; both together is a usage error, never a
        // silent precedence.
        let flags = parse_store_flags(&args(&["--upstream", "alpha"])).unwrap();
        assert!(flags.upstream);
        assert!(!flags.no_cache);
        assert_eq!(flags.positional, ["alpha"]);
        let flags = parse_store_flags(&args(&["alpha", "--no-cache"])).unwrap();
        assert!(flags.no_cache);
        assert!(!flags.upstream);
        assert!(parse_store_flags(&args(&["alpha", "--upstream", "--no-cache"])).is_err());
        assert!(parse_store_flags(&args(&["--upstream", "--no-cache"])).is_err());
        // Plain calls default to no bypass.
        let flags = parse_store_flags(&args(&["alpha"])).unwrap();
        assert!(!flags.upstream);
        assert!(!flags.no_cache);
    }

    #[test]
    fn list_help_forms_name_the_list_usage() {
        for form in [args(&["--help"]), args(&["-h"]), args(&["--help", "x"])] {
            assert_eq!(leaf_help_usage("list", &form), Some(LIST_USAGE));
        }
    }

    struct FailingWriter(std::io::ErrorKind);

    impl std::io::Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(self.0))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_line_maps_broken_pipe_to_quiet_outcome() {
        let mut w = FailingWriter(std::io::ErrorKind::BrokenPipe);
        assert_eq!(write_line(&mut w, "name"), LineWrite::BrokenPipe);
    }

    #[test]
    fn write_line_keeps_other_errors_loud() {
        let mut w = FailingWriter(std::io::ErrorKind::StorageFull);
        assert_eq!(
            write_line(&mut w, "name"),
            LineWrite::Failed(std::io::ErrorKind::StorageFull)
        );
    }

    #[test]
    fn write_line_reports_success() {
        let mut w: Vec<u8> = Vec::new();
        assert_eq!(write_line(&mut w, "name"), LineWrite::Written);
        assert_eq!(String::from_utf8(w).unwrap(), "name\n");
    }

    #[test]
    fn set_help_forms_name_the_set_usage() {
        for form in [
            args(&["--help"]),
            args(&["-h"]),
            args(&["some-name", "--help"]),
        ] {
            assert_eq!(leaf_help_usage("set", &form), Some(SET_USAGE));
        }
    }

    #[test]
    fn set_args_take_one_name_and_the_store_flags() {
        let plain = parse_set_args(&args(&["alpha"])).unwrap();
        assert_eq!(plain.name, "alpha");
        assert_eq!(plain.store, None);
        assert_eq!(plain.vault, None);
        let flagged = parse_set_args(&args(&[
            "--store",
            "bitwarden",
            "alpha",
            "--vault",
            "proj-1",
        ]))
        .unwrap();
        assert_eq!(flagged.name, "alpha");
        assert_eq!(flagged.store.as_deref(), Some("bitwarden"));
        assert_eq!(flagged.vault.as_deref(), Some("proj-1"));
        // An empty flag value counts as unset (#10358 D9).
        let empty = parse_set_args(&args(&["--store", "", "alpha"])).unwrap();
        assert_eq!(empty.store, None);
    }

    #[test]
    fn set_args_refuse_usage_errors() {
        // No name; a second positional — the shape of a value passed
        // on argv, which `set` never accepts; an unknown flag; a
        // flag without its value; a flag value that is itself a flag.
        for form in [
            args(&[]),
            args(&["alpha", "the-value-on-argv"]),
            args(&["--bogus", "alpha"]),
            args(&["alpha", "--store"]),
            args(&["alpha", "--store", "--vault"]),
            args(&["-x"]),
        ] {
            assert!(parse_set_args(&form).is_err(), "{form:?}");
        }
    }

    #[test]
    fn set_store_choice_covers_the_store_matrix() {
        // Unconfigured: Bitwarden with the configured project.
        assert_eq!(
            set_store_choice(None, None).unwrap(),
            SetStore::Bitwarden { project: None }
        );
        // bitwarden + vault: the vault is the write project (D8).
        assert_eq!(
            set_store_choice(Some("bitwarden"), Some("proj-9")).unwrap(),
            SetStore::Bitwarden {
                project: Some("proj-9".to_string())
            }
        );
        // 1password + vault: the vault names the write vault
        // (#17143 — the `op` write path exists now; #15433's refusal
        // is retired).
        assert_eq!(
            set_store_choice(Some("1password"), Some("vault")).unwrap(),
            SetStore::OnePassword {
                vault: Some("vault".to_string())
            }
        );
        assert_eq!(
            set_store_choice(Some("1password"), None).unwrap(),
            SetStore::OnePassword { vault: None }
        );
        // Unknown store and vault-without-store are usage errors.
        assert_eq!(
            set_store_choice(Some("vaultwarden"), None).unwrap_err().0,
            EXIT_USAGE
        );
        assert_eq!(
            set_store_choice(None, Some("proj-9")).unwrap_err().0,
            EXIT_USAGE
        );
    }

    #[test]
    fn put_help_forms_name_the_put_usage() {
        assert_eq!(leaf_help_usage("put", &args(&["--help"])), Some(PUT_USAGE));
    }

    #[test]
    fn put_args_take_exactly_one_name_and_no_flags() {
        assert_eq!(parse_put_args(&args(&["alpha"])).unwrap(), "alpha");
        for form in [
            args(&[]),
            args(&["alpha", "the-value-on-argv"]),
            args(&["--store", "bitwarden", "alpha"]),
            args(&["-x"]),
        ] {
            assert!(parse_put_args(&form).is_err(), "{form:?}");
        }
    }

    /// A scripted SecretStore for the `put` tests: records writes,
    /// fails on demand.
    struct ScriptedStore {
        kind: &'static str,
        writes: std::cell::RefCell<Vec<String>>,
        fail: bool,
    }

    impl ScriptedStore {
        fn new(kind: &'static str, fail: bool) -> ScriptedStore {
            ScriptedStore {
                kind,
                writes: std::cell::RefCell::new(Vec::new()),
                fail,
            }
        }
    }

    impl SecretStore for ScriptedStore {
        fn store_kind(&self) -> &'static str {
            self.kind
        }
        fn write_secret(
            &self,
            name: &str,
            _value: &str,
            _stamp: Option<&str>,
        ) -> Result<(), SecretError> {
            self.writes.borrow_mut().push(name.to_string());
            if self.fail {
                return Err(SecretError::Unavailable {
                    source: "fake",
                    name: name.to_string(),
                    detail: "scripted failure".to_string(),
                });
            }
            Ok(())
        }
    }

    #[test]
    fn put_reports_both_stores_by_name_and_maps_the_scope() {
        let primary = ScriptedStore::new("bitwarden", false);
        let mirror = ScriptedStore::new("1password", false);
        let scope = Scope::prefixed("42").unwrap();
        let (code, line) = run_put_with_stores(&primary, &mirror, &scope, "alpha", "fixture-value");
        assert_eq!(code, EXIT_OK);
        assert_eq!(line, "put 42.alpha: bitwarden ok, 1password ok");
        assert_eq!(primary.writes.borrow().as_slice(), ["42.alpha"]);
        assert_eq!(mirror.writes.borrow().as_slice(), ["42.alpha"]);
    }

    #[test]
    fn put_one_sided_outcome_exits_3_and_names_the_failed_store() {
        let primary = ScriptedStore::new("bitwarden", false);
        let mirror = ScriptedStore::new("1password", true);
        let (code, line) =
            run_put_with_stores(&primary, &mirror, &Scope::none(), "alpha", "fixture-value");
        assert_eq!(code, EXIT_UNRESOLVED);
        assert!(line.contains("bitwarden ok"), "{line}");
        assert!(line.contains("1password FAILED"), "{line}");
        assert!(
            line.contains("fleet-sync.pending.alpha"),
            "the pending record is named: {line}"
        );
        assert!(
            !line.contains("fixture-value"),
            "no value in the report: {line}"
        );
    }

    /// A fake broker escalation for the #18693 tests: answers a
    /// scripted status + body and records the names it was asked
    /// to put (never asserted on a value).
    struct ScriptedEscalation {
        answer: (u16, serde_json::Value),
        fail_transport: bool,
        names: std::cell::RefCell<Vec<String>>,
    }

    impl PutEscalation for ScriptedEscalation {
        fn post_put(
            &self,
            name: &str,
            _value: &str,
        ) -> Result<(u16, serde_json::Value), SecretError> {
            self.names.borrow_mut().push(name.to_string());
            if self.fail_transport {
                return Err(SecretError::Unavailable {
                    source: "secrets-broker",
                    name: name.to_string(),
                    detail: "socket missing".to_string(),
                });
            }
            Ok(self.answer.clone())
        }
    }

    #[test]
    fn escalated_put_reports_both_stores_and_maps_the_scope() {
        // #18693 oracle: a committed/complete broker answer renders
        // as the local both-landed line plus the escalation mark,
        // exit 0, under the scoped name.
        let escalation = ScriptedEscalation {
            answer: (
                200,
                serde_json::json!({"name": "42.alpha", "committed": true, "propagation": "complete"}),
            ),
            fail_transport: false,
            names: std::cell::RefCell::new(Vec::new()),
        };
        let scope = Scope::prefixed("42").unwrap();
        let (code, line) = run_put_with_escalation(&escalation, &scope, "alpha", "fixture-value");
        assert_eq!(code, EXIT_OK);
        assert_eq!(
            line,
            "put 42.alpha: bitwarden ok, 1password ok (via broker escalation)"
        );
        assert_eq!(escalation.names.borrow().as_slice(), ["42.alpha"]);
        assert!(!line.contains("fixture-value"));
    }

    #[test]
    fn escalated_put_pending_exits_3_and_names_the_pending_record() {
        // #18693 oracle: a committed/pending answer is reported as
        // committed, propagation pending — never as both-landed —
        // with the pending record named, exit 3.
        let escalation = ScriptedEscalation {
            answer: (
                200,
                serde_json::json!({
                    "name": "alpha",
                    "committed": true,
                    "propagation": "pending",
                    "failed_store": "1password",
                    "detail": "op exit status",
                    "pending_record": true,
                }),
            ),
            fail_transport: false,
            names: std::cell::RefCell::new(Vec::new()),
        };
        let (code, line) =
            run_put_with_escalation(&escalation, &Scope::none(), "alpha", "fixture-value");
        assert_eq!(code, EXIT_UNRESOLVED);
        assert!(line.contains("committed, propagation pending"), "{line}");
        assert!(line.contains("1password FAILED"), "{line}");
        assert!(line.contains("fleet-sync.pending.alpha"), "{line}");
        assert!(!line.contains("fixture-value"), "{line}");
    }

    #[test]
    fn escalated_put_refusals_exit_3_without_claiming_a_write() {
        // #18693 oracle: a 401 (refused before either store was
        // touched), a 503 (no writer on the broker), and a transport
        // failure each exit 3 with a line that claims no write.
        for (answer, fail_transport) in [
            ((401, serde_json::json!({"error": "unauthorized"})), false),
            (
                (
                    503,
                    serde_json::json!({"error": "put writer not configured on this broker"}),
                ),
                false,
            ),
            ((200, serde_json::json!({"name": "alpha"})), false),
            ((0, serde_json::Value::Null), true),
        ] {
            let escalation = ScriptedEscalation {
                answer,
                fail_transport,
                names: std::cell::RefCell::new(Vec::new()),
            };
            let (code, line) =
                run_put_with_escalation(&escalation, &Scope::none(), "alpha", "fixture-value");
            assert_eq!(code, EXIT_UNRESOLVED, "{line}");
            assert!(line.contains("escalation failed"), "{line}");
            assert!(!line.contains("ok,"), "no write claimed: {line}");
        }
    }

    #[test]
    fn stdin_value_strips_one_trailing_newline_only() {
        assert_eq!(stdin_value("value\n"), "value");
        assert_eq!(stdin_value("value\r\n"), "value");
        assert_eq!(stdin_value("value"), "value");
        assert_eq!(stdin_value("value\n\n"), "value\n");
        assert_eq!(stdin_value("va\nlue\n"), "va\nlue");
        assert_eq!(stdin_value(""), "");
    }

    /// A fake store for the `set` matrix: records the names it was
    /// asked to write, never a value.
    struct RecordingStore {
        names: std::cell::RefCell<Vec<String>>,
        fail: bool,
    }

    impl RecordingStore {
        fn new(fail: bool) -> RecordingStore {
            RecordingStore {
                names: std::cell::RefCell::new(Vec::new()),
                fail,
            }
        }
    }

    impl SecretWriter for RecordingStore {
        fn write_secret(&self, name: &str, _value: &str) -> Result<(), SecretError> {
            self.names.borrow_mut().push(name.to_string());
            if self.fail {
                return Err(SecretError::Unavailable {
                    source: "fake",
                    name: name.to_string(),
                    detail: "fake store failure".to_string(),
                });
            }
            Ok(())
        }
    }

    #[test]
    fn set_runs_the_design_matrix_through_a_fake_store() {
        // #10358 design record §6, the `set` half of the nine rows:
        // (caller name, stored name the fake store must see).
        let rows = [
            ("alpha", Some("42.alpha")),
            ("42.alpha", Some("42.alpha")),
            ("42.x", Some("42.x")),
            ("42.42.x", Some("42.42.x")),
            ("42", Some("42.42")),
            ("42.", None),
            ("420.x", Some("42.420.x")),
        ];
        let scope = Scope::prefixed("42").unwrap();
        for (caller, stored) in rows {
            let fake = RecordingStore::new(false);
            let code = run_set_with_writer(&fake, &scope, caller, "fixture-value");
            match stored {
                Some(expected) => {
                    assert_eq!(code, EXIT_OK, "{caller}");
                    assert_eq!(
                        fake.names.borrow().as_slice(),
                        [expected.to_string()],
                        "{caller}"
                    );
                }
                None => {
                    // Row 8: refused before the store is contacted.
                    assert_eq!(code, EXIT_UNRESOLVED, "{caller}");
                    assert!(fake.names.borrow().is_empty(), "{caller}");
                }
            }
        }
    }

    #[test]
    fn set_with_no_config_writes_the_name_unchanged() {
        // The no-config oracle (#15433): Scope::none() is the
        // identity, so every §6 row is written exactly as named.
        let fake = RecordingStore::new(false);
        for caller in ["alpha", "42.alpha", "42.42.x", "420.x"] {
            assert_eq!(
                run_set_with_writer(&fake, &Scope::none(), caller, "fixture-value"),
                EXIT_OK,
                "{caller}"
            );
        }
        assert_eq!(
            fake.names.borrow().join(","),
            "alpha,42.alpha,42.42.x,420.x"
        );
    }

    #[test]
    fn set_store_failure_is_exit_3() {
        let fake = RecordingStore::new(true);
        assert_eq!(
            run_set_with_writer(&fake, &Scope::none(), "alpha", "fixture-value"),
            EXIT_UNRESOLVED
        );
    }

    #[test]
    fn refresh_help_forms_name_the_refresh_usage() {
        for form in [args(&["--help"]), args(&["-h"]), args(&["--help", "stray"])] {
            assert_eq!(leaf_help_usage("refresh", &form), Some(REFRESH_USAGE));
        }
    }

    #[test]
    fn refresh_takes_no_arguments() {
        // A refresh names no secret and takes no flags: anything
        // past a help flag is a usage error, so a mistyped name is
        // never mistaken for a refresh.
        assert!(refresh_args_ok(&[]));
        assert!(!refresh_args_ok(&args(&["some-name"])));
        assert!(!refresh_args_ok(&args(&["--upstream"])));
    }

    #[test]
    fn refresh_report_reads_the_settled_health_body() {
        // #13948 S5 §5.4: the settled body becomes the report —
        // leg, set size, watermark — carrying counts only.
        let body = serde_json::json!({
            "serving": true,
            "secrets": 244,
            "last_refresh_unix": 1764123456,
            "last_refresh_leg": "peer",
            "refreshing": false,
        });
        assert_eq!(
            refresh_report_from_health(&body).unwrap(),
            RefreshReport {
                leg: "peer".to_string(),
                secrets: 244,
                last_refresh_unix: Some(1764123456),
            }
        );
    }

    #[test]
    fn refresh_report_tolerates_a_predate_leg_broker() {
        // Mixed-fleet rollout: a broker predating the S5 leg field
        // reports `unknown` instead of failing the verb.
        let body = serde_json::json!({
            "serving": true,
            "secrets": 10,
            "last_refresh_unix": null,
            "refreshing": false,
        });
        let report = refresh_report_from_health(&body).unwrap();
        assert_eq!(report.leg, "unknown");
        assert_eq!(report.last_refresh_unix, None);
    }

    #[test]
    fn refresh_report_refuses_a_non_serving_broker() {
        // A settled-but-not-serving broker is exit 3, never a
        // report claiming a leg that did not serve.
        let body = serde_json::json!({
            "serving": false,
            "secrets": 0,
            "last_refresh_unix": null,
            "last_refresh_leg": null,
            "refreshing": false,
        });
        assert_eq!(
            refresh_report_from_health(&body).unwrap_err(),
            "broker is not serving"
        );
    }

    #[test]
    fn non_help_arguments_ask_for_no_usage() {
        assert_eq!(leaf_help_usage("get", &args(&["some-name"])), None);
        assert_eq!(leaf_help_usage("get", &args(&[])), None);
        assert_eq!(leaf_help_usage("list", &args(&["stray"])), None);
        assert_eq!(leaf_help_usage("bogus", &args(&["--help"])), None);
    }
}
