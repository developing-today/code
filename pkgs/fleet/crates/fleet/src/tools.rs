//! Pass-1 tool adapters (design mill #10389, pass 1 #10390, build
//! slice S1; design record
//! `doc/2026-11-24_design_id10390_fleet-subcommands-pass1.md` §4–§5).
//!
//! One shared surface for the four pass-1 tools — `fleet opencode`,
//! `fleet openchamber`, `fleet id` and `fleet mcpx`:
//!
//! - `endpoint` reports the endpoint an invocation would use and which
//!   level of the #10390 chain supplied it: `--endpoint` flag →
//!   `[tool].endpoint` setting → `FLEET_<TOOL>_ENDPOINT` env → the
//!   adapter's standard-local target. Blank levels count as unset; the
//!   winner passes through byte-for-byte. A tool with no fleet-owned
//!   standard (OpenChamber, ID, mcpx) reports `delegate` rather than a
//!   guessed endpoint.
//! - `raw` sends `--raw-path` / `--raw-body` to the resolved base
//!   exactly as supplied: the URL is the base followed by the path with
//!   no joining, trimming or normalisation, and the body bytes are sent
//!   unchanged. It is not a shell command, does no path discovery, and
//!   never bypasses the target's own authorisation.
//!
//! Safety defaults from §4: a non-loopback target needs an explicit
//! `--allow-remote`, so a pasted URL cannot silently send a raw body
//! off the machine. Raw bodies are never echoed or logged — `--dry-run`
//! prints the method, URL and body length only. Credential handoff is
//! slice S2: no credential is attached by this slice.

use std::io::{Read, Write};

use fleet_config::{Config, Pass1Tool};

/// Exit code for a successful command.
const EXIT_OK: i32 = 0;
/// Exit code for a request that reached the target but did not succeed
/// (non-2xx) or could not be sent.
const EXIT_FAILED: i32 = 1;
/// Exit code for usage errors and safety refusals made before sending.
const EXIT_USAGE: i32 = 2;

/// The canonical command name for a pass-1 tool.
pub fn command_name(tool: Pass1Tool) -> &'static str {
    match tool {
        Pass1Tool::OpenCode => "opencode",
        Pass1Tool::OpenChamber => "openchamber",
        Pass1Tool::Id => "id",
        Pass1Tool::Mcpx => "mcpx",
    }
}

/// The pass-1 tool a domain name names, if any.
pub fn tool_for_domain(name: &str) -> Option<Pass1Tool> {
    match name {
        "opencode" => Some(Pass1Tool::OpenCode),
        "openchamber" => Some(Pass1Tool::OpenChamber),
        "id" => Some(Pass1Tool::Id),
        "mcpx" => Some(Pass1Tool::Mcpx),
        _ => None,
    }
}

/// Is this verb one of the shared pass-1 adapter verbs?
pub fn is_adapter_verb(verb: &str) -> bool {
    matches!(verb, "endpoint" | "raw")
}

/// Which level of the resolution chain supplied an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Flag,
    Setting,
    Env,
    Standard,
    /// No explicit level and no fleet-owned standard: the caller
    /// delegates to the tool's own CLI/socket resolution.
    Delegate,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Flag => "flag",
            Source::Setting => "setting",
            Source::Env => "env",
            Source::Standard => "standard",
            Source::Delegate => "delegate",
        }
    }
}

/// A resolved endpoint and the level that supplied it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub endpoint: Option<String>,
    pub source: Source,
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.trim().is_empty())
}

/// Resolve with provenance. Same chain and blank rule as
/// [`fleet_config::resolve_pass1_tool_endpoint`]; a test pins the two
/// to the same answer.
pub fn resolve(
    tool: Pass1Tool,
    flag: Option<&str>,
    setting: Option<&str>,
    env: Option<&str>,
) -> Resolved {
    for (value, source) in [
        (flag, Source::Flag),
        (setting, Source::Setting),
        (env, Source::Env),
    ] {
        if let Some(v) = non_blank(value) {
            return Resolved {
                endpoint: Some(v.to_string()),
                source,
            };
        }
    }
    match tool.standard_local_endpoint() {
        Some(standard) => Resolved {
            endpoint: Some(standard.to_string()),
            source: Source::Standard,
        },
        None => Resolved {
            endpoint: None,
            source: Source::Delegate,
        },
    }
}

/// The `[tool].endpoint` setting for one tool.
fn setting_for(config: &Config, tool: Pass1Tool) -> Option<&str> {
    let section = match tool {
        Pass1Tool::OpenCode => &config.opencode,
        Pass1Tool::OpenChamber => &config.openchamber,
        Pass1Tool::Id => &config.id,
        Pass1Tool::Mcpx => &config.mcpx,
    };
    section.endpoint.as_deref()
}

/// The host part of an `http(s)://` URL, without brackets, port or
/// userinfo. `None` when the value is not an http(s) URL.
pub fn http_host(url: &str) -> Option<&str> {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let rest = if lower.starts_with("http://") {
        &url[7..]
    } else if lower.starts_with("https://") {
        &url[8..]
    } else {
        return None;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    if let Some(stripped) = host_port.strip_prefix('[') {
        return stripped.find(']').map(|end| &stripped[..end]);
    }
    Some(match host_port.find(':') {
        Some(colon) => &host_port[..colon],
        None => host_port,
    })
}

/// Is this host the local machine (loopback only)?
pub fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// A raw request, built exactly as supplied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawRequest {
    pub method: String,
    pub url: String,
    pub body: Vec<u8>,
}

/// Build the raw request: URL is `base` followed by `path` verbatim.
/// Refuses a base that is not http(s), a path that does not start with
/// `/`, and a non-loopback host without `allow_remote`.
pub fn build_raw_request(
    base: &str,
    path: &str,
    method: Option<&str>,
    body: Vec<u8>,
    allow_remote: bool,
) -> Result<RawRequest, String> {
    let host = http_host(base).ok_or_else(|| {
        format!("raw needs an http(s) base URL; '{base}' is not one (pass --endpoint http://…)")
    })?;
    if !path.starts_with('/') {
        return Err(format!("--raw-path must start with '/': '{path}'"));
    }
    if !is_loopback_host(host) && !allow_remote {
        return Err(format!(
            "'{host}' is not a loopback host; pass --allow-remote to send to it"
        ));
    }
    let method = match method {
        Some(m) if m.is_empty() || !m.bytes().all(|b| b.is_ascii_alphabetic()) => {
            return Err(format!("--method must be an HTTP method name, not '{m}'"));
        }
        Some(m) => m.to_ascii_uppercase(),
        None if body.is_empty() => "GET".to_string(),
        None => "POST".to_string(),
    };
    Ok(RawRequest {
        method,
        url: format!("{base}{path}"),
        body,
    })
}

fn usage(tool: Pass1Tool) -> String {
    let name = command_name(tool);
    let standard = match tool.standard_local_endpoint() {
        Some(s) => format!("standard-local target {s}"),
        None => "no fleet-owned standard: with nothing set, fleet delegates to the tool's own CLI"
            .to_string(),
    };
    format!(
        "Usage: fleet {name} endpoint [--endpoint <target>] [--json]
       fleet {name} raw --raw-path <path> [--raw-body <text> | --raw-body-file <file|->]
                        [--endpoint <target>] [--method <METHOD>] [--allow-remote] [--dry-run]

Endpoint resolution (#10390): --endpoint flag, then [{name}].endpoint in the
fleet config, then {env}, then the {standard}.
Blank levels count as unset; the winner is used exactly as given.

raw sends the path and body exactly as supplied (URL = base + path, no
joining or normalisation). A non-loopback target needs --allow-remote.
The body is never printed or logged; --dry-run shows method, URL and
body length only. No credential is attached by this slice.",
        env = tool.endpoint_env(),
    )
}

fn take_value<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("{flag} needs a value"))
}

/// Entry point: `args` starts at the verb (`endpoint` / `raw`).
pub fn run(config: &Config, tool: Pass1Tool, args: &[String]) -> i32 {
    let name = command_name(tool);
    let Some(verb) = args.first().map(|s| s.as_str()) else {
        eprintln!("{}", usage(tool));
        return EXIT_USAGE;
    };
    let rest = &args[1..];
    if rest.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!("{}", usage(tool));
        return EXIT_OK;
    }
    let env = std::env::var(tool.endpoint_env()).ok();
    let setting = setting_for(config, tool);
    let result = match verb {
        "endpoint" => cmd_endpoint(tool, rest, setting, env.as_deref()),
        "raw" => cmd_raw(tool, rest, setting, env.as_deref()),
        other => Err(format!("unrecognized command '{other}' (endpoint, raw)")),
    };
    match result {
        Ok(code) => code,
        Err(message) => {
            eprintln!("fleet {name}: {message}");
            EXIT_USAGE
        }
    }
}

fn cmd_endpoint(
    tool: Pass1Tool,
    args: &[String],
    setting: Option<&str>,
    env: Option<&str>,
) -> Result<i32, String> {
    let mut flag = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--endpoint" => flag = Some(take_value(args, &mut i, "--endpoint")?),
            "--json" => json = true,
            other => return Err(format!("unexpected argument '{other}' for 'endpoint'")),
        }
        i += 1;
    }
    let resolved = resolve(tool, flag, setting, env);
    let remote = resolved
        .endpoint
        .as_deref()
        .and_then(http_host)
        .map(|h| !is_loopback_host(h));
    if json {
        let value = serde_json::json!({
            "tool": command_name(tool),
            "endpoint": resolved.endpoint,
            "source": resolved.source.as_str(),
            "remote": remote,
        });
        println!("{value}");
    } else {
        match &resolved.endpoint {
            Some(e) => println!("endpoint: {e}"),
            None => println!(
                "endpoint: (none; delegates to the installed {} CLI)",
                command_name(tool)
            ),
        }
        println!("source: {}", resolved.source.as_str());
        if let Some(r) = remote {
            println!("remote: {r}");
        }
    }
    Ok(EXIT_OK)
}

fn read_body_file(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut buf = Vec::new();
        std::io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| format!("reading the raw body from stdin: {e}"))?;
        return Ok(buf);
    }
    std::fs::read(path).map_err(|e| format!("reading --raw-body-file {path}: {e}"))
}

fn cmd_raw(
    tool: Pass1Tool,
    args: &[String],
    setting: Option<&str>,
    env: Option<&str>,
) -> Result<i32, String> {
    let mut flag = None;
    let mut path = None;
    let mut body: Option<Vec<u8>> = None;
    let mut method = None;
    let mut allow_remote = false;
    let mut dry_run = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--endpoint" => flag = Some(take_value(args, &mut i, "--endpoint")?),
            "--raw-path" => path = Some(take_value(args, &mut i, "--raw-path")?),
            "--raw-body" | "--raw-body-file" if body.is_some() => {
                return Err("give one of --raw-body / --raw-body-file".to_string());
            }
            "--raw-body" => {
                body = Some(take_value(args, &mut i, "--raw-body")?.as_bytes().to_vec())
            }
            "--raw-body-file" => {
                body = Some(read_body_file(take_value(
                    args,
                    &mut i,
                    "--raw-body-file",
                )?)?)
            }
            "--method" => method = Some(take_value(args, &mut i, "--method")?),
            "--allow-remote" => allow_remote = true,
            "--dry-run" => dry_run = true,
            other => return Err(format!("unexpected argument '{other}' for 'raw'")),
        }
        i += 1;
    }
    let path = path.ok_or("raw needs --raw-path")?;
    let resolved = resolve(tool, flag, setting, env);
    let base = resolved.endpoint.ok_or_else(|| {
        format!(
            "{} has no fleet-owned standard endpoint; pass --endpoint, set [{}].endpoint, or set {}",
            command_name(tool),
            command_name(tool),
            tool.endpoint_env()
        )
    })?;
    let request = build_raw_request(&base, path, method, body.unwrap_or_default(), allow_remote)?;
    if dry_run {
        println!("{} {}", request.method, request.url);
        println!("source: {}", resolved.source.as_str());
        println!("body: {} bytes", request.body.len());
        return Ok(EXIT_OK);
    }
    Ok(send(tool, &request))
}

/// Send a raw request; the response body goes to stdout byte-for-byte
/// and the status line to stderr.
fn send(tool: Pass1Tool, request: &RawRequest) -> i32 {
    let name = command_name(tool);
    match send_request(request) {
        Ok((status, body)) => {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(&body);
            let _ = out.flush();
            eprintln!("fleet {name} raw: HTTP {status}");
            if (200..300).contains(&status) {
                EXIT_OK
            } else {
                EXIT_FAILED
            }
        }
        Err(e) => {
            eprintln!(
                "fleet {name} raw: {} {} failed: {e}",
                request.method, request.url
            );
            EXIT_FAILED
        }
    }
}

/// One HTTP round trip without status-as-error, so the caller sees the
/// target's own answer whatever its status.
pub fn send_request(request: &RawRequest) -> Result<(u16, Vec<u8>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let http_request = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(request.url.as_str())
        .body(request.body.clone())
        .map_err(|e| e.to_string())?;
    let mut response = agent.run(http_request).map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("reading the response: {e}"))?;
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    const TOOLS: [Pass1Tool; 4] = [
        Pass1Tool::OpenCode,
        Pass1Tool::OpenChamber,
        Pass1Tool::Id,
        Pass1Tool::Mcpx,
    ];

    #[test]
    fn precedence_is_flag_setting_env_standard() {
        let t = Pass1Tool::OpenCode;
        let r = resolve(
            t,
            Some("http://flag:1"),
            Some("http://set:2"),
            Some("http://env:3"),
        );
        assert_eq!(
            (r.endpoint.as_deref(), r.source),
            (Some("http://flag:1"), Source::Flag)
        );
        let r = resolve(t, None, Some("http://set:2"), Some("http://env:3"));
        assert_eq!(
            (r.endpoint.as_deref(), r.source),
            (Some("http://set:2"), Source::Setting)
        );
        let r = resolve(t, None, None, Some("http://env:3"));
        assert_eq!(
            (r.endpoint.as_deref(), r.source),
            (Some("http://env:3"), Source::Env)
        );
        let r = resolve(t, None, None, None);
        assert_eq!(
            (r.endpoint.as_deref(), r.source),
            (Some("http://127.0.0.1:13420"), Source::Standard)
        );
    }

    #[test]
    fn blank_levels_fall_through_and_winner_is_untrimmed() {
        let r = resolve(
            Pass1Tool::OpenCode,
            Some("  "),
            Some(""),
            Some(" http://env:3/ "),
        );
        assert_eq!(r.source, Source::Env);
        assert_eq!(r.endpoint.as_deref(), Some(" http://env:3/ "));
    }

    #[test]
    fn tools_without_a_standard_delegate() {
        for t in [Pass1Tool::OpenChamber, Pass1Tool::Id, Pass1Tool::Mcpx] {
            let r = resolve(t, Some(" "), None, Some("\t"));
            assert_eq!(
                r,
                Resolved {
                    endpoint: None,
                    source: Source::Delegate
                }
            );
        }
    }

    #[test]
    fn agrees_with_the_fleet_config_resolver() {
        let levels = [None, Some(""), Some("  "), Some("http://a:1")];
        for t in TOOLS {
            for f in levels {
                for s in levels {
                    for e in levels {
                        assert_eq!(
                            resolve(t, f, s, e).endpoint,
                            fleet_config::resolve_pass1_tool_endpoint(t, f, s, e),
                            "{t:?} {f:?} {s:?} {e:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn domain_names_round_trip() {
        for t in TOOLS {
            assert_eq!(tool_for_domain(command_name(t)), Some(t));
        }
        assert_eq!(tool_for_domain("queue"), None);
    }

    #[test]
    fn host_parsing_and_loopback() {
        assert_eq!(http_host("http://127.0.0.1:13420"), Some("127.0.0.1"));
        assert_eq!(
            http_host("HTTPS://user:pw@Example.com/x"),
            Some("Example.com")
        );
        assert_eq!(http_host("http://[::1]:8080/a"), Some("::1"));
        assert_eq!(http_host("localhost:80"), None);
        assert_eq!(http_host("/run/mcpx.sock"), None);
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("127.8.0.1"));
        assert!(is_loopback_host("::1"));
        assert!(!is_loopback_host("10.0.0.1"));
        assert!(!is_loopback_host("example.com"));
        // userinfo cannot smuggle a loopback-looking host past the check
        assert_eq!(
            http_host("http://127.0.0.1@evil.example/"),
            Some("evil.example")
        );
    }

    #[test]
    fn raw_preserves_path_and_body_exactly() {
        let body = b"{\"a\": 1}\n\x00\xff".to_vec();
        let r = build_raw_request(
            "http://127.0.0.1:13420/",
            "//api/session?x=%2F&y=a b#frag",
            None,
            body.clone(),
            false,
        )
        .unwrap();
        assert_eq!(
            r.url,
            "http://127.0.0.1:13420///api/session?x=%2F&y=a b#frag"
        );
        assert_eq!(r.body, body);
        assert_eq!(r.method, "POST");
        let r = build_raw_request("http://localhost:1", "/x", None, Vec::new(), false).unwrap();
        assert_eq!(r.method, "GET");
        let r = build_raw_request("http://localhost:1", "/x", Some("patch"), Vec::new(), false)
            .unwrap();
        assert_eq!(r.method, "PATCH");
    }

    #[test]
    fn raw_refusals() {
        assert!(
            build_raw_request("http://example.com", "/x", None, vec![], false)
                .unwrap_err()
                .contains("--allow-remote")
        );
        assert!(build_raw_request("http://example.com", "/x", None, vec![], true).is_ok());
        assert!(build_raw_request("/run/mcpx.sock", "/x", None, vec![], false).is_err());
        assert!(build_raw_request("http://localhost", "x", None, vec![], false).is_err());
        assert!(build_raw_request("http://localhost", "/x", Some("GE T"), vec![], false).is_err());
    }

    /// Mock target: accept one request, capture its request line and
    /// body bytes, answer 201 with a fixed body.
    #[test]
    fn raw_send_delivers_exact_path_and_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            let mut out = stream;
            out.write_all(
                b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            )
            .unwrap();
            (request_line, body)
        });
        let body = b"{\"k\":\"v\"}\x01".to_vec();
        let request = build_raw_request(
            &format!("http://127.0.0.1:{port}"),
            "/api/session/ses_1/message?dir=%2Ftmp",
            Some("PUT"),
            body.clone(),
            false,
        )
        .unwrap();
        let (status, response) = send_request(&request).unwrap();
        assert_eq!(status, 201);
        assert_eq!(response, b"ok");
        let (line, received) = server.join().unwrap();
        assert_eq!(
            line,
            "PUT /api/session/ses_1/message?dir=%2Ftmp HTTP/1.1\r\n"
        );
        assert_eq!(received, body);
    }
}
