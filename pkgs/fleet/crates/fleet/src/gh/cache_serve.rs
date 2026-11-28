//! The gh cache flags and the `cache-serve` / `cache-status` shadow
//! subcommands (code#10742), split out of `gh.rs` for the
//! production-line guard (#16255 slice 14). The parent module
//! re-exports the flag parsing and the two subcommand entries.

use super::{EXIT_OK, EXIT_UNRESOLVED, RawMinter, usage_error};
use crate::gh_cache;
use fleet_config::{Config, DEFAULT_GH_CACHE_PORT};

/// Leading cache flags (code#10742): `--cache-addr <addr>`
/// (repeatable, also `--cache-addr=<addr>`) and `--no-cache`.
/// Parsing stops at the first non-flag, which with everything
/// after it belongs to `gh` (the `--raw` rule).
pub(crate) struct CacheFlags {
    pub(crate) addrs: Vec<String>,
    pub(crate) no_cache: bool,
    pub(crate) rest: Vec<String>,
}

pub(crate) fn split_cache_flags(args: &[String]) -> Result<CacheFlags, String> {
    let mut addrs = Vec::new();
    let mut no_cache = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--no-cache" => {
                no_cache = true;
                i += 1;
            }
            "--cache-addr" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "--cache-addr needs an address".to_string())?;
                if value.trim().is_empty() {
                    return Err("--cache-addr must not be empty".to_string());
                }
                addrs.push(value.clone());
                i += 1;
            }
            arg if arg.starts_with("--cache-addr=") => {
                let value = arg["--cache-addr=".len()..].to_string();
                if value.trim().is_empty() {
                    return Err("--cache-addr must not be empty".to_string());
                }
                addrs.push(value);
                i += 1;
            }
            _ => break,
        }
    }
    Ok(CacheFlags {
        addrs,
        no_cache,
        rest: args[i..].to_vec(),
    })
}

/// Daemon addresses for one call (code#10742 precedence):
/// `--cache-addr` flag beats `FLEET_GH_CACHE` beats config beats
/// defaults (the env/config/default legs live in
/// [`Config::gh_cache_addrs`]). `--no-cache` empties the route:
/// in-process resolution only.
pub(crate) fn cache_addrs(config: &Config, flags: &CacheFlags) -> Vec<String> {
    if flags.no_cache {
        return Vec::new();
    }
    if !flags.addrs.is_empty() {
        return flags
            .addrs
            .iter()
            .map(|a| Config::with_default_port(a))
            .collect();
    }
    config.gh_cache_addrs()
}

const CACHE_SERVE_USAGE: &str = "\
Usage: fleet gh cache-serve [--bind <addr>]

Run the gh credential/token cache daemon in the foreground (code#10742):
secret resolutions, App JWTs, installation tokens and per-App
installation lists, memory-only with single-flight minting. Nothing is
written to disk; a restart is a cold cache, never a stale one.

The bind address defaults to 127.0.0.1:4802 (FLEET_GH_CACHE_BIND beats
the default; --bind beats both; a bind without a port gets 4802).";

/// `fleet gh cache-serve`: the cache daemon role. The bind leaf
/// takes only `--bind` (or help); anything else is a usage error,
/// never something silently dropped before the socket is bound.
pub(crate) fn run_cache_serve(config: &Config, tail: &[String]) -> i32 {
    let mut bind: Option<String> = None;
    let mut i = 0;
    while i < tail.len() {
        match tail[i].as_str() {
            "--help" | "-h" => {
                println!("{CACHE_SERVE_USAGE}");
                return EXIT_OK;
            }
            "--bind" => {
                i += 1;
                match tail.get(i) {
                    Some(v) if !v.trim().is_empty() => bind = Some(v.clone()),
                    _ => {
                        return usage_error(&format!(
                            "'--bind' needs an address\n\n{CACHE_SERVE_USAGE}"
                        ));
                    }
                }
            }
            arg if arg.starts_with("--bind=") => {
                let value = arg["--bind=".len()..].to_string();
                if value.trim().is_empty() {
                    return usage_error(&format!(
                        "'--bind' must not be empty\n\n{CACHE_SERVE_USAGE}"
                    ));
                }
                bind = Some(value);
            }
            other => {
                return usage_error(&format!(
                    "unexpected argument '{other}' for 'fleet gh cache-serve'\n\n{CACHE_SERVE_USAGE}"
                ));
            }
        }
        i += 1;
    }
    let raw = bind
        .or_else(|| {
            std::env::var("FLEET_GH_CACHE_BIND")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
        .unwrap_or_else(|| format!("127.0.0.1:{DEFAULT_GH_CACHE_PORT}"));
    let bind = Config::with_default_port(&raw);
    eprintln!("fleet gh cache-serve: listening on {bind}");
    gh_cache::serve(RawMinter::new(config), &bind)
}

const CACHE_STATUS_USAGE: &str = "\
Usage: fleet gh cache-status

Probe the configured cache daemons (code#10742) and print each one's
snapshot: entry counts by kind, hit/miss counters, and the soonest
expiry. Key names and values never leave the daemon — counts only.
Exits 3 when no daemon answered.";

pub(crate) fn run_cache_status(tail: &[String], addrs: &[String]) -> i32 {
    if tail.first().is_some_and(|a| a == "--help" || a == "-h") {
        println!("{CACHE_STATUS_USAGE}");
        return EXIT_OK;
    }
    if let Some(extra) = tail.first() {
        return usage_error(&format!(
            "unexpected argument '{extra}' for 'fleet gh cache-status'\n\n{CACHE_STATUS_USAGE}"
        ));
    }
    let req = gh_cache::request("status", None, None, None);
    let mut any_up = false;
    for addr in addrs {
        match gh_cache::fetch_one(addr, &req, gh_cache::CONNECT_TIMEOUT) {
            Ok(resp) => {
                if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                    any_up = true;
                    println!("{addr}\tUP\t{}", summarize_status(&resp));
                } else {
                    let e = resp
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("reported failure");
                    println!("{addr}\tDOWN\t{e}");
                }
            }
            Err(e) => println!("{addr}\tDOWN\t{e}"),
        }
    }
    if addrs.is_empty() {
        println!("no cache daemon configured (--no-cache); nothing to probe");
    }
    if any_up { EXIT_OK } else { EXIT_UNRESOLVED }
}

/// One daemon's status object as a single tab-separated line:
/// counts by kind, hits/misses, soonest expiry — nothing keyed by
/// name, per the kind-only status rule.
fn summarize_status(resp: &serde_json::Value) -> String {
    let status = &resp["status"];
    let kinds = status
        .get("kinds")
        .and_then(|k| k.as_object())
        .map(|m| {
            let mut rows: Vec<String> = m.iter().map(|(k, v)| format!("{k}={v}")).collect();
            rows.sort();
            rows.join(" ")
        })
        .unwrap_or_default();
    format!(
        "entries={} kinds:[{kinds}] hits={} misses={} min_ttl={}s uptime={}s",
        status
            .get("live_entries")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        status.get("hits").and_then(|v| v.as_u64()).unwrap_or(0),
        status.get("misses").and_then(|v| v.as_u64()).unwrap_or(0),
        status
            .get("min_ttl_secs")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        status
            .get("uptime_secs")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
    )
}
