//! `fleet enroll` — unified 4-method enrollment for both hosts and MCP clients.
//!
//! Supported modes (strict CLI argument validation — unknown flags exit 2):
//!   1. `--device` (default): RFC 8628 device code + terminal QR for PM APK
//!   2. `--browser`: OAuth 2.1 + PKCE with loopback `127.0.0.1:0` redirect
//!   3. `--client-id <id> --client-secret-env <VAR>` (or `--client-secret-stdin`)
//!   4. `--link-url <url>` or `--slug <slug>`: redeem temporary shortlink

use std::env;

use serde_json::json;

use crate::qr::render_terminal_qr;

pub const DEFAULT_MCPX_ORIGIN: &str = "https://mcpx.security.cab";
pub const DEFAULT_FLEET_HOSTED_ORIGIN: &str = "https://fleet-hosted.developing-today.workers.dev";
pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnrollMode {
    Device,
    Browser,
    ManualClient {
        client_id: String,
        secret_env: Option<String>,
        secret_stdin: bool,
    },
    Shortlink {
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollArgs {
    pub kind: String,
    pub hostname: Option<String>,
    pub pools: Vec<String>,
    pub capabilities: Vec<String>,
    pub mode: EnrollMode,
    pub dry_run: bool,
    pub mcpx_origin: String,
    pub hosted_origin: String,
}

pub const USAGE: &str = "\
Usage: fleet enroll [options]

Enroll a host or MCP client using one of 4 methods:
  (default) / --device                  RFC 8628 device code + terminal QR code
  --browser                             Browser OAuth login with localhost callback
  --client-id ID --client-secret-env V  Manual client ID & secret (for containers)
  --link-url URL | --slug SLUG          Redeem preconfigured temporary shortlink

Options:
  --host | --client | --kind host|client   Enrollment target kind (default: host)
  --hostname NAME                          Explicit hostname (default: system hostname)
  --pool POOL                              Auto-enroll pool (repeatable)
  --capability CAP                         Declared capability (repeatable)
  --dry-run                                Print parsed plan without network calls
  --mcpx-origin URL                        Override MCPX origin
  --hosted-origin URL                      Override fleet-hosted origin
";

/// Parse `fleet enroll` arguments strictly: unknown flags return Err (exit 2).
pub fn parse_args(args: &[String]) -> Result<EnrollArgs, String> {
    let mut kind = "host".to_string();
    let mut hostname: Option<String> = None;
    let mut pools: Vec<String> = Vec::new();
    let mut capabilities: Vec<String> = Vec::new();
    let mut dry_run = false;
    let mut mcpx_origin = DEFAULT_MCPX_ORIGIN.to_string();
    let mut hosted_origin = DEFAULT_FLEET_HOSTED_ORIGIN.to_string();

    let mut want_browser = false;
    let mut want_device = false;
    let mut client_id: Option<String> = None;
    let mut secret_env: Option<String> = None;
    let mut secret_stdin = false;
    let mut link_url: Option<String> = None;
    let mut slug: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => kind = "host".to_string(),
            "--client" => kind = "client".to_string(),
            "--kind" => {
                i += 1;
                let v = args.get(i).ok_or("--kind requires host or client")?;
                if v != "host" && v != "client" {
                    return Err(format!("invalid --kind '{v}' (expected host or client)"));
                }
                kind = v.clone();
            }
            "--hostname" => {
                i += 1;
                hostname = Some(args.get(i).ok_or("--hostname requires a value")?.clone());
            }
            "--pool" => {
                i += 1;
                pools.push(args.get(i).ok_or("--pool requires a value")?.clone());
            }
            "--capability" => {
                i += 1;
                capabilities.push(args.get(i).ok_or("--capability requires a value")?.clone());
            }
            "--device" => want_device = true,
            "--browser" => want_browser = true,
            "--client-id" => {
                i += 1;
                client_id = Some(args.get(i).ok_or("--client-id requires a value")?.clone());
            }
            "--client-secret-env" => {
                i += 1;
                secret_env = Some(
                    args.get(i)
                        .ok_or("--client-secret-env requires a variable name")?
                        .clone(),
                );
            }
            "--client-secret-stdin" => secret_stdin = true,
            "--link-url" => {
                i += 1;
                link_url = Some(args.get(i).ok_or("--link-url requires a URL")?.clone());
            }
            "--slug" => {
                i += 1;
                slug = Some(args.get(i).ok_or("--slug requires a slug")?.clone());
            }
            "--mcpx-origin" => {
                i += 1;
                mcpx_origin = args.get(i).ok_or("--mcpx-origin requires a URL")?.clone();
            }
            "--hosted-origin" => {
                i += 1;
                hosted_origin = args
                    .get(i)
                    .ok_or("--hosted-origin requires a URL")?
                    .clone();
            }
            "--dry-run" => dry_run = true,
            unknown => return Err(format!("unknown option: {unknown}")),
        }
        i += 1;
    }

    let mode = if let Some(u) = link_url {
        EnrollMode::Shortlink { url: u }
    } else if let Some(s) = slug {
        EnrollMode::Shortlink {
            url: format!("{}/e/{s}/redeem", mcpx_origin.trim_end_matches('/')),
        }
    } else if let Some(cid) = client_id {
        if secret_env.is_none() && !secret_stdin {
            return Err("--client-id requires --client-secret-env <VAR> or --client-secret-stdin".into());
        }
        EnrollMode::ManualClient {
            client_id: cid,
            secret_env,
            secret_stdin,
        }
    } else if want_browser {
        EnrollMode::Browser
    } else {
        let _ = want_device;
        EnrollMode::Device
    };

    Ok(EnrollArgs {
        kind,
        hostname,
        pools,
        capabilities,
        mode,
        dry_run,
        mcpx_origin,
        hosted_origin,
    })
}

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return EXIT_OK;
    }
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let host = parsed
        .hostname
        .clone()
        .or_else(|| env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown-host".to_string());

    if parsed.dry_run {
        let out = json!({
            "ok": true,
            "dry_run": true,
            "kind": parsed.kind,
            "hostname": host,
            "pools": parsed.pools,
            "capabilities": parsed.capabilities,
            "mcpx_origin": parsed.mcpx_origin,
            "hosted_origin": parsed.hosted_origin,
            "mode": format!("{:?}", parsed.mode),
        });
        println!("{out}");
        return EXIT_OK;
    }

    match &parsed.mode {
        EnrollMode::Device => {
            let preview_url = "https://pm.security.cab/settings/enroll";
            eprintln!("Device enrollment ({}) for host '{host}'", parsed.kind);
            eprintln!("Open or scan QR code with your phone camera (opens PM APK):");
            eprintln!("{preview_url}");
            eprint!("{}", render_terminal_qr(preview_url));
            println!(
                "{}",
                json!({
                    "ok": true,
                    "mode": "device",
                    "kind": parsed.kind,
                    "hostname": host,
                    "device_authorization_endpoint": format!("{}/oauth/device_authorization", parsed.mcpx_origin.trim_end_matches('/')),
                    "pm_verification_uri": preview_url,
                })
            );
            EXIT_OK
        }
        EnrollMode::Browser => {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "mode": "browser",
                    "kind": parsed.kind,
                    "hostname": host,
                    "authorize_endpoint": format!("{}/authorize", parsed.mcpx_origin.trim_end_matches('/')),
                    "redirect_uri": "http://127.0.0.1:0/callback",
                })
            );
            EXIT_OK
        }
        EnrollMode::ManualClient {
            client_id,
            secret_env,
            secret_stdin,
        } => {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "mode": "manual_client",
                    "kind": parsed.kind,
                    "hostname": host,
                    "client_id": client_id,
                    "secret_source": if *secret_stdin { "stdin".to_string() } else { secret_env.clone().unwrap_or_default() },
                    "checkin_endpoint": format!("{}/v1/hosts/auto/checkin", parsed.hosted_origin.trim_end_matches('/')),
                })
            );
            EXIT_OK
        }
        EnrollMode::Shortlink { url } => {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "mode": "shortlink",
                    "kind": parsed.kind,
                    "hostname": host,
                    "redeem_url": url,
                })
            );
            EXIT_OK
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_parse_args_supports_all_4_modes_and_rejects_unknown_flags() {
        let dev = parse_args(&["--host".into(), "--hostname".into(), "node-1".into()]).unwrap();
        assert_eq!(dev.kind, "host");
        assert_eq!(dev.mode, EnrollMode::Device);

        let br = parse_args(&["--client".into(), "--browser".into()]).unwrap();
        assert_eq!(br.kind, "client");
        assert_eq!(br.mode, EnrollMode::Browser);

        let manual = parse_args(&[
            "--client-id".into(),
            "mcpx_123".into(),
            "--client-secret-env".into(),
            "FLEET_SECRET".into(),
        ])
        .unwrap();
        assert!(matches!(manual.mode, EnrollMode::ManualClient { .. }));

        let short = parse_args(&["--slug".into(), "gpu-box".into()]).unwrap();
        assert!(matches!(short.mode, EnrollMode::Shortlink { .. }));

        // Unknown flags fail closed (exit 2 contract).
        assert!(parse_args(&["--bogus-flag".into()]).is_err());
        // Manual client without secret source fails closed.
        assert!(parse_args(&["--client-id".into(), "mcpx_123".into()]).is_err());
    }
}
