//! The gh cache flags and the `cache-serve` / `cache-status` shadow
//! subcommands (code#10742), split out of `gh.rs` for the
//! production-line guard (#16255 slice 14). The parent module
//! re-exports the flag parsing and the two subcommand entries.

use super::{EXIT_OK, EXIT_UNRESOLVED, RawMinter, chain, usage_error};
use crate::gh_cache;
use fleet_config::{Config, DEFAULT_GH_CACHE_PORT};
use fleet_secrets::Resolver;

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

/// The fallback chain for one call (code#10742 precedence,
/// extended by code#16826): `--cache-addr` flag beats
/// `FLEET_GH_CACHE` beats config beats defaults (the env /
/// config / default TCP legs live in
/// [`Config::gh_cache_addrs`]). Entries parse through
/// [`chain::parse_tier_entry`]: an `https://` entry is the
/// tier-3 Cloudflare endpoint and list position is chain
/// position; `http://` is a hard parse error. When the list
/// comes from config/defaults, a configured
/// `[gh] cache_cf_url` inserts the CF tier after the local
/// daemons — Drew's order (2026-11-30, #17141 item 3 /
/// slice #17174): local → Cloudflare → laptop. An explicit
/// `https://` entry in the list itself keeps its list
/// position (operator-ordered) and suppresses the insert.
/// `--no-cache` empties the chain: in-process resolution only.
pub(crate) fn cache_addrs(
    config: &Config,
    flags: &CacheFlags,
) -> Result<Vec<chain::CacheTier>, String> {
    if flags.no_cache {
        return Ok(Vec::new());
    }
    if !flags.addrs.is_empty() {
        return flags.addrs.iter().map(|a| parse_chain_entry(a)).collect();
    }
    // Config/env entries arrive with TCP ports already
    // defaulted by `gh_cache_addrs`; only URL entries still
    // need classification (an `http://` entry errors here,
    // loudly, instead of being dialled as a daemon).
    let mut tiers: Vec<chain::CacheTier> = Vec::new();
    for entry in config.gh_cache_addrs() {
        if entry.starts_with("https://") || entry.starts_with("http://") {
            tiers.push(chain::parse_tier_entry(&entry)?);
        } else {
            tiers.push(chain::CacheTier::Tcp(entry));
        }
    }
    if let Some(url) = config.gh_cache_cf_url() {
        let cf = chain::parse_tier_entry(&url)?;
        if tiers
            .iter()
            .any(|t| matches!(t, chain::CacheTier::Https(_)))
        {
            // An explicit list entry already placed a CF tier;
            // list position is chain position — do not add a
            // second one.
        } else if tiers.is_empty() {
            tiers.push(cf);
        } else {
            // Drew's order (#17141 item 3): the config CF tier
            // sits after the local daemon and ahead of every
            // later TCP leg (the laptop daemon).
            tiers.insert(1, cf);
        }
    }
    Ok(tiers)
}

/// One flag/env entry into a chain tier: TCP entries get the
/// default port as today; HTTPS entries pass through as-is.
fn parse_chain_entry(raw: &str) -> Result<chain::CacheTier, String> {
    match chain::parse_tier_entry(raw)? {
        chain::CacheTier::Tcp(addr) => Ok(chain::CacheTier::Tcp(Config::with_default_port(&addr))),
        https => Ok(https),
    }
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

Probe the configured cache tiers (code#10742, code#16826) and print
each one's snapshot: for a daemon, entry counts by kind, hit/miss
counters, and the soonest expiry; for the Cloudflare tier, the HTTP
status, the token's remaining TTL, and the probe latency. Key names
and values never leave the daemon — counts only; the tier-3 token
is discarded, never printed. Exits 3 when no tier answered.";

pub(crate) fn run_cache_status(
    tail: &[String],
    tiers: &[chain::CacheTier],
    config: &Config,
) -> i32 {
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
    let mut saw_cf = false;
    for tier in tiers {
        match tier {
            chain::CacheTier::Tcp(addr) => {
                match gh_cache::fetch_one(
                    addr,
                    &req,
                    gh_cache::CONNECT_TIMEOUT,
                    gh_cache::STATUS_PROBE_TIMEOUT_TCP,
                ) {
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
            chain::CacheTier::Https(url) => {
                saw_cf = true;
                if probe_cf_status(url, config) {
                    any_up = true;
                }
            }
        }
    }
    if tiers.is_empty() {
        println!("no cache daemon configured (--no-cache); nothing to probe");
    } else if !saw_cf && config.gh_cache_cf_url().is_none() {
        // Design §7: the tier exists in the chain design even
        // when unset — print the line so an operator can see
        // it is the missing leg, not a missing command.
        println!("https://-\tNOT-CONFIGURED");
    }
    if any_up { EXIT_OK } else { EXIT_UNRESOLVED }
}

/// Probe the tier-3 endpoint for `cache-status`: `GET /token`
/// with the configured bearer (the contract guarantees only
/// `/token`, so there is no separate health endpoint to depend
/// on). The returned token is discarded — the line reports the
/// HTTP status, latency, and `token_ttl` from `expires_at`
/// only. Returns whether the tier answered (HTTP 200).
fn probe_cf_status(url: &str, config: &Config) -> bool {
    let Some(name) = config.gh_cache_cf_token_name() else {
        println!("{url}\tNOT-CONFIGURED\tcache_cf_token_name unset");
        return false;
    };
    let bearer = match Resolver::default_chain(config).resolve(&name) {
        Ok(v) => v.expose().to_string(),
        Err(_) => {
            println!("{url}\tDOWN\tbearer name unresolved in the secrets broker");
            return false;
        }
    };
    let agent = chain::cf_agent(gh_cache::STATUS_PROBE_TIMEOUT_CF);
    let started = std::time::Instant::now();
    match chain::fetch_cf_token(
        &agent,
        url,
        &bearer,
        None,
        gh_cache::STATUS_PROBE_TIMEOUT_CF,
    ) {
        Ok(token) => {
            let ttl = token.expires_at_unix.saturating_sub(chain::now_unix());
            println!(
                "{url}\tUP\thttp=200 token_ttl={ttl}s latency={}ms",
                started.elapsed().as_millis()
            );
            true
        }
        Err(fail) => {
            let what = match &fail {
                chain::TierFail::HttpStatus(status) => format!("http={status}"),
                other => other.describe(),
            };
            println!(
                "{url}\tDOWN\t{what} latency={}ms",
                started.elapsed().as_millis()
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(addrs: &[&str], no_cache: bool) -> CacheFlags {
        CacheFlags {
            addrs: addrs.iter().map(|s| s.to_string()).collect(),
            no_cache,
            rest: Vec::new(),
        }
    }

    // Oracle: design §8/§10 — `--cache-addr` entries keep list
    // order across kinds: a bare TCP entry gets port 4802, an
    // `https://` entry is the CF tier, `http://` is a hard
    // parse error, and `--no-cache` empties the chain.
    #[test]
    fn chain_flag_entries_parse_kinds_and_order() {
        let config = Config::default();
        let tiers = cache_addrs(
            &config,
            &flags(&["127.0.0.1", "https://cf.example.workers.dev/"], false),
        )
        .unwrap();
        assert_eq!(
            tiers,
            vec![
                chain::CacheTier::Tcp(format!("127.0.0.1:{}", DEFAULT_GH_CACHE_PORT)),
                chain::CacheTier::Https("https://cf.example.workers.dev".to_string()),
            ]
        );
        assert!(cache_addrs(&config, &flags(&["http://cf.example"], false)).is_err());
        assert!(cache_addrs(&config, &flags(&[], true)).unwrap().is_empty());
    }

    // Oracle: #17141 item 3 / slice #17174 — with no flag
    // override, the chain is local daemon → CF → laptop
    // daemon (Drew's 2026-11-30 order), the CF tier inserted
    // from `[gh] cache_cf_url` when configured, and absent
    // (skipped instantly) when it is not.
    #[test]
    fn chain_config_inserts_cf_after_local_before_laptop() {
        let mut config = Config::default();
        let tiers = cache_addrs(&config, &flags(&[], false)).unwrap();
        assert_eq!(tiers.len(), 2, "no CF tier without configuration");
        assert!(tiers.iter().all(|t| matches!(t, chain::CacheTier::Tcp(_))));
        config.gh.cache_cf_url = Some("https://cf.example.workers.dev".to_string());
        let tiers = cache_addrs(&config, &flags(&[], false)).unwrap();
        assert_eq!(tiers.len(), 3);
        assert_eq!(
            tiers[1],
            chain::CacheTier::Https("https://cf.example.workers.dev".to_string()),
            "CF sits between the local and laptop daemons by construction"
        );
        assert!(
            matches!(tiers[2], chain::CacheTier::Tcp(_)),
            "the laptop daemon remains in the chain, after CF"
        );
    }

    // Oracle: design §7 — `cache-status` exits 3 only when NO
    // tier answered: a refused TCP tier and a not-configured
    // CF tier both leave the exit at 3 (a CF UP would make it
    // 0; that path needs a live Worker + broker and is covered
    // by the tier-3 client contract test in `chain`).
    #[test]
    fn cache_status_exits_3_when_no_tier_answers() {
        let config = Config::default();
        let tiers = vec![chain::CacheTier::Tcp("127.0.0.1:1".to_string())];
        assert_eq!(run_cache_status(&[], &tiers, &config), EXIT_UNRESOLVED);
        let tiers = vec![chain::CacheTier::Https(
            "https://cf.example.workers.dev".to_string(),
        )];
        assert_eq!(run_cache_status(&[], &tiers, &config), EXIT_UNRESOLVED);
    }

    // Oracle: #26144 — the status line carries the mint path's
    // health as `mint=<word>`, which the init-ensure gate reads; a
    // status object without it (an older daemon, the CF tier)
    // leaves the line as it was.
    #[test]
    fn status_line_carries_the_mint_health() {
        let resp = serde_json::json!({"status": {
            "live_entries": 0, "hits": 0, "misses": 3, "min_ttl_secs": 0,
            "uptime_secs": 40, "kinds": {},
            "mint": {"health": "dead", "consecutive_failures": 3},
        }});
        let line = summarize_status(&resp);
        assert!(line.ends_with(" uptime=40s mint=dead"), "{line}");
        let older = serde_json::json!({"status": {"uptime_secs": 40}});
        assert!(summarize_status(&older).ends_with(" uptime=40s"));
    }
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
    // The mint path's health (#26144), when the daemon reports it:
    // the init-ensure gate restarts a daemon whose line says
    // `mint=dead` even though its status plane answers.
    let mint = status
        .get("mint")
        .and_then(|m| m.get("health"))
        .and_then(|h| h.as_str())
        .map(|h| format!(" mint={h}"))
        .unwrap_or_default();
    format!(
        "entries={} kinds:[{kinds}] hits={} misses={} min_ttl={}s uptime={}s{mint}",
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
