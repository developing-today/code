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
//! prints the method, URL and body length only.
//!
//! Credential handoff (slice S2, design §4 "Credential source per
//! service") is target-specific and never crosses tools:
//!
//! - **OpenCode:** Basic auth, user `opencode`, password from the JSON
//!   file `OPENCODE_AUTH_FILE` (default
//!   `~/.local/state/opencode/service-prod.json`). A missing file or
//!   field is a refusal naming the path; `--no-auth` sends without it.
//! - **OpenChamber:** nothing. Fleet has no verified OpenChamber source
//!   and never reuses OpenCode's password for it.
//! - **ID:** nothing by default (a guest capability travels in the join
//!   body, not a header). `--admin` attaches `x-world-admin-token` from
//!   `ID_WORLD_ADMIN_TOKEN` and refuses when it is unset; without
//!   `--admin` no admin authority is ever sent.
//! - **mcpx:** the mcpx client's own rule (`withDaemonAuth`):
//!   `Authorization: Bearer` from `MCPX_TRANSPORT_BEARER_TOKEN` when it
//!   is set, nothing otherwise, so mcpx refuses a missing credential.
//!
//! Credential values never reach stdout, stderr or `Debug` output:
//! only the header name and the source are ever shown.

use std::io::{Read, Write};

use base64::Engine;

use fleet_config::{Config, Pass1Tool, SubprogramField, ToolEndpointConfig};

mod opencode;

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

/// The `[tool]` section for one tool.
fn section_for(config: &Config, tool: Pass1Tool) -> &ToolEndpointConfig {
    match tool {
        Pass1Tool::OpenCode => &config.opencode,
        Pass1Tool::OpenChamber => &config.openchamber,
        Pass1Tool::Id => &config.id,
        Pass1Tool::Mcpx => &config.mcpx,
    }
}

/// The path a `--subprogram NAME [--subprogram-field FIELD]` pair names
/// (#10390 S3). Only the path changes; the base endpoint is resolved
/// exactly as without a subprogram.
pub fn subprogram_path<'a>(
    section: &'a ToolEndpointConfig,
    tool: Pass1Tool,
    name: &str,
    field: Option<&str>,
) -> Result<&'a str, String> {
    let field = match field {
        Some(f) => SubprogramField::parse(f).ok_or_else(|| {
            format!("--subprogram-field must be path, homepage or unique-id-path, not '{f}'")
        })?,
        None => SubprogramField::Path,
    };
    section.subprogram_path(command_name(tool), name, field)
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

/// A raw request, built exactly as supplied. `Debug` shows header
/// names and the body length only, never a credential or body byte.
#[derive(Clone, PartialEq, Eq)]
pub struct RawRequest {
    pub method: String,
    pub url: String,
    pub body: Vec<u8>,
    pub auth: Option<AuthHeader>,
    /// `Content-Type` for the body. Raw mode sends none (the body is
    /// passed through as supplied); typed commands send JSON.
    pub content_type: Option<&'static str>,
}

impl std::fmt::Debug for RawRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("body_len", &self.body.len())
            .field("auth", &self.auth)
            .field("content_type", &self.content_type)
            .finish()
    }
}

/// One credential header to attach. The value is secret: `Debug`
/// prints the name and source only.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthHeader {
    pub name: &'static str,
    value: String,
    /// Where the value came from, e.g. `basic from /path/file.json`.
    pub source: String,
}

impl std::fmt::Debug for AuthHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthHeader")
            .field("name", &self.name)
            .field("value", &"<redacted>")
            .field("source", &self.source)
            .finish()
    }
}

/// Env var naming the OpenCode credential file.
pub const OPENCODE_AUTH_FILE_ENV: &str = "OPENCODE_AUTH_FILE";
/// Env var holding the ID world admin token.
pub const ID_ADMIN_TOKEN_ENV: &str = "ID_WORLD_ADMIN_TOKEN";
/// Env var holding the mcpx daemon bearer (mcpx's own name).
pub const MCPX_BEARER_ENV: &str = "MCPX_TRANSPORT_BEARER_TOKEN";

/// Credential choices from the command line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AuthOptions {
    /// `--no-auth`: attach nothing.
    pub no_auth: bool,
    /// `--admin` (id only): attach the world admin token.
    pub admin: bool,
}

/// What a tool's credential source is, for display: kind, source
/// and whether it is present. Never the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialSource {
    pub kind: &'static str,
    pub source: String,
    pub present: bool,
}

fn opencode_auth_path(env: &dyn Fn(&str) -> Option<String>, home: Option<&str>) -> Option<String> {
    if let Some(path) = env(OPENCODE_AUTH_FILE_ENV).filter(|v| !v.trim().is_empty()) {
        return Some(path.trim().to_string());
    }
    home.filter(|h| !h.is_empty())
        .map(|h| format!("{h}/.local/state/opencode/service-prod.json"))
}

fn opencode_password(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value
        .get("password")?
        .as_str()
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

fn non_empty_env(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name).filter(|v| !v.is_empty())
}

/// Describe a tool's credential source without reading a value out.
pub fn credential_source(
    tool: Pass1Tool,
    opts: AuthOptions,
    env: &dyn Fn(&str) -> Option<String>,
    read: &dyn Fn(&str) -> Option<String>,
    home: Option<&str>,
) -> Option<CredentialSource> {
    if opts.no_auth {
        return None;
    }
    match tool {
        Pass1Tool::OpenCode => {
            let path = opencode_auth_path(env, home);
            let present = path
                .as_deref()
                .and_then(read)
                .and_then(|t| opencode_password(&t))
                .is_some();
            Some(CredentialSource {
                kind: "basic",
                source: path.unwrap_or_else(|| format!("{OPENCODE_AUTH_FILE_ENV} (no HOME)")),
                present,
            })
        }
        Pass1Tool::OpenChamber => None,
        Pass1Tool::Id if opts.admin => Some(CredentialSource {
            kind: "x-world-admin-token",
            source: ID_ADMIN_TOKEN_ENV.to_string(),
            present: non_empty_env(env, ID_ADMIN_TOKEN_ENV).is_some(),
        }),
        Pass1Tool::Id => None,
        Pass1Tool::Mcpx => Some(CredentialSource {
            kind: "bearer",
            source: MCPX_BEARER_ENV.to_string(),
            present: non_empty_env(env, MCPX_BEARER_ENV).is_some(),
        }),
    }
}

/// Resolve the credential header for one tool. Errors name the source
/// that is missing and never carry a value.
pub fn resolve_credential(
    tool: Pass1Tool,
    opts: AuthOptions,
    env: &dyn Fn(&str) -> Option<String>,
    read: &dyn Fn(&str) -> Option<String>,
    home: Option<&str>,
) -> Result<Option<AuthHeader>, String> {
    if opts.admin && tool != Pass1Tool::Id {
        return Err("--admin applies to 'fleet id' only".to_string());
    }
    if opts.admin && opts.no_auth {
        return Err("give one of --admin / --no-auth".to_string());
    }
    if opts.no_auth {
        return Ok(None);
    }
    match tool {
        Pass1Tool::OpenCode => {
            let path = opencode_auth_path(env, home).ok_or_else(|| {
                format!(
                    "OpenCode credential: set {OPENCODE_AUTH_FILE_ENV} or HOME, or pass --no-auth"
                )
            })?;
            let password = read(&path).and_then(|t| opencode_password(&t)).ok_or_else(|| {
                format!(
                    "OpenCode credential source {path} is unavailable (missing file or `password` field); pass --no-auth to send without it"
                )
            })?;
            let encoded =
                base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}"));
            Ok(Some(AuthHeader {
                name: "authorization",
                value: format!("Basic {encoded}"),
                source: format!("basic from {path}"),
            }))
        }
        Pass1Tool::OpenChamber => Ok(None),
        Pass1Tool::Id if opts.admin => {
            let token = non_empty_env(env, ID_ADMIN_TOKEN_ENV)
                .ok_or_else(|| format!("--admin needs {ID_ADMIN_TOKEN_ENV}; it is unset"))?;
            Ok(Some(AuthHeader {
                name: "x-world-admin-token",
                value: token,
                source: format!("admin token from {ID_ADMIN_TOKEN_ENV}"),
            }))
        }
        Pass1Tool::Id => Ok(None),
        Pass1Tool::Mcpx => Ok(non_empty_env(env, MCPX_BEARER_ENV).map(|token| AuthHeader {
            name: "authorization",
            value: format!("Bearer {token}"),
            source: format!("bearer from {MCPX_BEARER_ENV}"),
        })),
    }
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
        auth: None,
        content_type: None,
    })
}

fn usage(tool: Pass1Tool) -> String {
    let name = command_name(tool);
    let standard = match tool.standard_local_endpoint() {
        Some(s) => format!("standard-local target {s}"),
        None => "no fleet-owned standard: with nothing set, fleet delegates to the tool's own CLI"
            .to_string(),
    };
    let credential = match tool {
        Pass1Tool::OpenCode => format!(
            "Basic auth (user opencode) from the JSON file {OPENCODE_AUTH_FILE_ENV}, default\n~/.local/state/opencode/service-prod.json; refused when missing (--no-auth skips it)."
        ),
        Pass1Tool::OpenChamber => "none: fleet attaches no OpenChamber credential.".to_string(),
        Pass1Tool::Id => format!(
            "none by default; --admin attaches x-world-admin-token from {ID_ADMIN_TOKEN_ENV}\n(refused when unset). A guest capability travels in the request body."
        ),
        Pass1Tool::Mcpx => format!(
            "Bearer from {MCPX_BEARER_ENV} when it is set, nothing otherwise\n(the mcpx client's own rule; --no-auth skips it)."
        ),
    };
    let typed = if tool == Pass1Tool::OpenCode {
        "\n\nTyped commands (#10390 S4): fleet opencode session|model|generate|media|server, see\n'fleet opencode session --help'."
    } else {
        ""
    };
    let admin = if tool == Pass1Tool::Id {
        " [--admin]"
    } else {
        ""
    };
    format!(
        "Usage: fleet {name} endpoint [--endpoint <target>] [--subprogram <name>
                             [--subprogram-field <field>]] [--no-auth]{admin} [--json]
       fleet {name} raw (--raw-path <path> | --subprogram <name> [--subprogram-field <field>])
                        [--raw-body <text> | --raw-body-file <file|->]
                        [--endpoint <target>] [--method <METHOD>] [--allow-remote]
                        [--no-auth]{admin} [--dry-run]

Endpoint resolution (#10390): --endpoint flag, then [{name}].endpoint in the
fleet config, then {env}, then the {standard}.
Blank levels count as unset; the winner is used exactly as given.

Credential: {credential}
Values are never printed; only the header name and source are shown.

raw sends the path and body exactly as supplied (URL = base + path, no
joining or normalisation).

--subprogram NAME takes the path from [{name}.subprograms.NAME] in the
fleet config: its path, or with --subprogram-field homepage or
unique-id-path that field. A subprogram never changes the base endpoint,
and --raw-path wins over it when both are given. A non-loopback target needs --allow-remote.
The body is never printed or logged; --dry-run shows method, URL, the
credential source and body length only.{typed}",
        env = tool.endpoint_env(),
    )
}

fn take_value<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn read_file(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn home() -> Option<String> {
    std::env::var("HOME").ok().filter(|h| !h.is_empty())
}

/// Entry point: `args` starts at the verb (`endpoint` / `raw`).
pub fn run(config: &Config, tool: Pass1Tool, args: &[String]) -> i32 {
    let name = command_name(tool);
    let Some(verb) = args.first().map(|s| s.as_str()) else {
        eprintln!("{}", usage(tool));
        return EXIT_USAGE;
    };
    let rest = &args[1..];
    let typed = tool == Pass1Tool::OpenCode && opencode::is_family(verb);
    if rest.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        if typed {
            println!("{}", opencode::usage());
        } else {
            println!("{}", usage(tool));
        }
        return EXIT_OK;
    }
    let env = std::env::var(tool.endpoint_env()).ok();
    let section = section_for(config, tool);
    let result = match verb {
        "endpoint" => cmd_endpoint(tool, rest, section, env.as_deref()),
        "raw" => cmd_raw(tool, rest, section, env.as_deref()),
        family if typed => opencode::cmd(family, rest, section, env.as_deref()),
        other if tool == Pass1Tool::OpenCode => Err(format!(
            "unrecognized command '{other}' (endpoint, raw, {})",
            opencode::FAMILIES.join(", ")
        )),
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

/// Parse the flags shared by both verbs that pick a credential.
fn auth_flag(tool: Pass1Tool, arg: &str, opts: &mut AuthOptions) -> Result<bool, String> {
    match arg {
        "--no-auth" => opts.no_auth = true,
        "--admin" if tool == Pass1Tool::Id => opts.admin = true,
        "--admin" => return Err("--admin applies to 'fleet id' only".to_string()),
        _ => return Ok(false),
    }
    Ok(true)
}

fn cmd_endpoint(
    tool: Pass1Tool,
    args: &[String],
    section: &ToolEndpointConfig,
    env: Option<&str>,
) -> Result<i32, String> {
    let setting = section.endpoint.as_deref();
    let mut flag = None;
    let mut subprogram = None;
    let mut subprogram_field = None;
    let mut json = false;
    let mut opts = AuthOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--endpoint" => flag = Some(take_value(args, &mut i, "--endpoint")?),
            "--json" => json = true,
            "--subprogram" => subprogram = Some(take_value(args, &mut i, "--subprogram")?),
            "--subprogram-field" => {
                subprogram_field = Some(take_value(args, &mut i, "--subprogram-field")?)
            }
            other if auth_flag(tool, other, &mut opts)? => {}
            other => return Err(format!("unexpected argument '{other}' for 'endpoint'")),
        }
        i += 1;
    }
    if subprogram.is_none() && subprogram_field.is_some() {
        return Err("--subprogram-field needs --subprogram".to_string());
    }
    let sub_path = match subprogram {
        Some(name) => Some(subprogram_path(section, tool, name, subprogram_field)?),
        None => None,
    };
    let resolved = resolve(tool, flag, setting, env);
    let remote = resolved
        .endpoint
        .as_deref()
        .and_then(http_host)
        .map(|h| !is_loopback_host(h));
    let home = home();
    let credential = credential_source(tool, opts, &process_env, &read_file, home.as_deref());
    if json {
        let value = serde_json::json!({
            "tool": command_name(tool),
            "endpoint": resolved.endpoint,
            "source": resolved.source.as_str(),
            "remote": remote,
            "subprogram": subprogram.map(|name| serde_json::json!({
                "name": name,
                "field": subprogram_field.unwrap_or("path"),
                "path": sub_path,
            })),
            "credential": credential.as_ref().map(|c| serde_json::json!({
                "kind": c.kind,
                "source": c.source,
                "present": c.present,
            })),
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
        if let (Some(name), Some(p)) = (subprogram, sub_path) {
            println!(
                "subprogram: {name} {}: {p}",
                subprogram_field.unwrap_or("path")
            );
        }
        match &credential {
            Some(c) => println!(
                "credential: {} from {} ({})",
                c.kind,
                c.source,
                if c.present { "present" } else { "missing" }
            ),
            None => println!("credential: none"),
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

/// The `--dry-run` rendering: method, URL, source, credential source
/// and body length. Never a credential value or a body byte.
pub fn describe(request: &RawRequest, source: Source) -> String {
    let auth = match &request.auth {
        Some(a) => format!("{} ({})", a.name, a.source),
        None => "none".to_string(),
    };
    let content_type = request
        .content_type
        .map(|c| format!(" ({c})"))
        .unwrap_or_default();
    format!(
        "{} {}\nsource: {}\nauth: {auth}\nbody: {} bytes{content_type}",
        request.method,
        request.url,
        source.as_str(),
        request.body.len()
    )
}

fn cmd_raw(
    tool: Pass1Tool,
    args: &[String],
    section: &ToolEndpointConfig,
    env: Option<&str>,
) -> Result<i32, String> {
    let setting = section.endpoint.as_deref();
    let mut flag = None;
    let mut path = None;
    let mut subprogram = None;
    let mut subprogram_field = None;
    let mut body: Option<Vec<u8>> = None;
    let mut method = None;
    let mut allow_remote = false;
    let mut dry_run = false;
    let mut opts = AuthOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--endpoint" => flag = Some(take_value(args, &mut i, "--endpoint")?),
            "--raw-path" => path = Some(take_value(args, &mut i, "--raw-path")?),
            "--subprogram" => subprogram = Some(take_value(args, &mut i, "--subprogram")?),
            "--subprogram-field" => {
                subprogram_field = Some(take_value(args, &mut i, "--subprogram-field")?)
            }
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
            other if auth_flag(tool, other, &mut opts)? => {}
            other => return Err(format!("unexpected argument '{other}' for 'raw'")),
        }
        i += 1;
    }
    if subprogram.is_none() && subprogram_field.is_some() {
        return Err("--subprogram-field needs --subprogram".to_string());
    }
    // The subprogram is looked up even when --raw-path overrides it, so
    // a misspelled name never passes silently.
    let sub_path = match subprogram {
        Some(name) => Some(subprogram_path(section, tool, name, subprogram_field)?),
        None => None,
    };
    let path = path
        .or(sub_path)
        .ok_or("raw needs --raw-path or --subprogram")?;
    let resolved = resolve(tool, flag, setting, env);
    let base = resolved.endpoint.ok_or_else(|| {
        format!(
            "{} has no fleet-owned standard endpoint; pass --endpoint, set [{}].endpoint, or set {}",
            command_name(tool),
            command_name(tool),
            tool.endpoint_env()
        )
    })?;
    let mut request =
        build_raw_request(&base, path, method, body.unwrap_or_default(), allow_remote)?;
    // Resolved after the request is built, so a malformed or refused
    // request fails before any credential source is read.
    let home = home();
    request.auth = resolve_credential(tool, opts, &process_env, &read_file, home.as_deref())?;
    if dry_run {
        println!("{}", describe(&request, resolved.source));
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
/// target's own answer whatever its status. Transport errors are
/// reported without the request's headers.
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
    let mut builder = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(request.url.as_str());
    if let Some(auth) = &request.auth {
        builder = builder.header(auth.name, auth.value.as_str());
    }
    if let Some(content_type) = request.content_type {
        builder = builder.header("content-type", content_type);
    }
    let http_request = builder
        .body(request.body.clone())
        .map_err(|_| "the request could not be built (check the method and URL)".to_string())?;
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
            let mut headers = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                headers.push(line.trim_end().to_string());
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            let mut out = stream;
            out.write_all(
                b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            )
            .unwrap();
            (request_line, body, headers)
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
        let mut request = request;
        request.auth = resolve_credential(
            Pass1Tool::OpenCode,
            AuthOptions::default(),
            &|_| None,
            &|_| Some(r#"{"password":"secret"}"#.to_string()),
            Some("/home/test"),
        )
        .unwrap();
        let (status, response) = send_request(&request).unwrap();
        assert_eq!(status, 201);
        assert_eq!(response, b"ok");
        let (line, received, headers) = server.join().unwrap();
        assert_eq!(
            line,
            "PUT /api/session/ses_1/message?dir=%2Ftmp HTTP/1.1\r\n"
        );
        assert_eq!(received, body);
        assert!(
            headers
                .iter()
                .any(|h| h.eq_ignore_ascii_case("authorization: Basic b3BlbmNvZGU6c2VjcmV0")),
            "{headers:?}"
        );
    }

    const CANARY: &str = "canary-7f3e-not-a-real-secret";

    fn env_with(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        }
    }

    fn no_file(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn opencode_reads_only_its_basic_source() {
        let env = env_with(&[
            ("OPENCODE_AUTH_FILE", "/tmp/oc.json"),
            ("MCPX_TRANSPORT_BEARER_TOKEN", "other"),
            ("ID_WORLD_ADMIN_TOKEN", "other"),
        ]);
        let read =
            |path: &str| (path == "/tmp/oc.json").then(|| r#"{"password":"secret"}"#.to_string());
        let auth = resolve_credential(
            Pass1Tool::OpenCode,
            AuthOptions::default(),
            &env,
            &read,
            Some("/h"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(auth.name, "authorization");
        assert_eq!(auth.value, "Basic b3BlbmNvZGU6c2VjcmV0");
        assert_eq!(auth.source, "basic from /tmp/oc.json");
        // Default path under HOME when the env var is blank.
        let env = env_with(&[("OPENCODE_AUTH_FILE", "  ")]);
        let read = |path: &str| {
            (path == "/h/.local/state/opencode/service-prod.json")
                .then(|| r#"{"password":"p"}"#.to_string())
        };
        assert!(
            resolve_credential(
                Pass1Tool::OpenCode,
                AuthOptions::default(),
                &env,
                &read,
                Some("/h")
            )
            .unwrap()
            .is_some()
        );
    }

    #[test]
    fn missing_sources_refuse_by_name_without_values() {
        let env = env_with(&[("OPENCODE_AUTH_FILE", "/tmp/missing.json")]);
        let err = resolve_credential(
            Pass1Tool::OpenCode,
            AuthOptions::default(),
            &env,
            &no_file,
            Some("/h"),
        )
        .unwrap_err();
        assert!(
            err.contains("/tmp/missing.json") && err.contains("--no-auth"),
            "{err}"
        );
        // A file without a password field is the same refusal.
        let read = |_: &str| Some(format!(r#"{{"user":"{CANARY}"}}"#));
        let err = resolve_credential(
            Pass1Tool::OpenCode,
            AuthOptions::default(),
            &env,
            &read,
            Some("/h"),
        )
        .unwrap_err();
        assert!(!err.contains(CANARY), "{err}");
        let admin = AuthOptions {
            admin: true,
            ..Default::default()
        };
        let err =
            resolve_credential(Pass1Tool::Id, admin, &env_with(&[]), &no_file, None).unwrap_err();
        assert!(err.contains("ID_WORLD_ADMIN_TOKEN"), "{err}");
        // --no-auth sends nothing, even with a source present.
        let none = AuthOptions {
            no_auth: true,
            ..Default::default()
        };
        let env = env_with(&[("MCPX_TRANSPORT_BEARER_TOKEN", "t")]);
        assert_eq!(
            resolve_credential(Pass1Tool::Mcpx, none, &env, &no_file, None).unwrap(),
            None
        );
    }

    #[test]
    fn id_guest_and_admin_stay_distinct() {
        let env = env_with(&[
            ("ID_WORLD_ADMIN_TOKEN", "adm"),
            ("ID_WORLD_CAPABILITY", "cap"),
        ]);
        // Without --admin, no admin authority is ever attached.
        assert_eq!(
            resolve_credential(Pass1Tool::Id, AuthOptions::default(), &env, &no_file, None)
                .unwrap(),
            None
        );
        let admin = AuthOptions {
            admin: true,
            ..Default::default()
        };
        let auth = resolve_credential(Pass1Tool::Id, admin, &env, &no_file, None)
            .unwrap()
            .unwrap();
        assert_eq!(
            (auth.name, auth.value.as_str()),
            ("x-world-admin-token", "adm")
        );
        // --admin is id-only.
        for t in [Pass1Tool::OpenCode, Pass1Tool::OpenChamber, Pass1Tool::Mcpx] {
            assert!(resolve_credential(t, admin, &env, &no_file, None).is_err());
        }
        let both = AuthOptions {
            admin: true,
            no_auth: true,
        };
        assert!(resolve_credential(Pass1Tool::Id, both, &env, &no_file, None).is_err());
    }

    #[test]
    fn mcpx_follows_its_client_rule_and_openchamber_gets_nothing() {
        let env = env_with(&[("MCPX_TRANSPORT_BEARER_TOKEN", "tok")]);
        let auth = resolve_credential(
            Pass1Tool::Mcpx,
            AuthOptions::default(),
            &env,
            &no_file,
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (auth.name, auth.value.as_str()),
            ("authorization", "Bearer tok")
        );
        let empty = env_with(&[("MCPX_TRANSPORT_BEARER_TOKEN", "")]);
        assert_eq!(
            resolve_credential(
                Pass1Tool::Mcpx,
                AuthOptions::default(),
                &empty,
                &no_file,
                None
            )
            .unwrap(),
            None
        );
        // OpenChamber never receives OpenCode's (or anyone's) secret.
        let all = env_with(&[
            ("OPENCODE_AUTH_FILE", "/tmp/oc.json"),
            ("MCPX_TRANSPORT_BEARER_TOKEN", "tok"),
            ("ID_WORLD_ADMIN_TOKEN", "adm"),
        ]);
        let read = |_: &str| Some(r#"{"password":"secret"}"#.to_string());
        assert_eq!(
            resolve_credential(
                Pass1Tool::OpenChamber,
                AuthOptions::default(),
                &all,
                &read,
                Some("/h")
            )
            .unwrap(),
            None
        );
        assert_eq!(
            credential_source(
                Pass1Tool::OpenChamber,
                AuthOptions::default(),
                &all,
                &read,
                Some("/h")
            ),
            None
        );
    }

    #[test]
    fn canary_never_appears_in_debug_describe_or_source() {
        let read = |_: &str| Some(format!(r#"{{"password":"{CANARY}"}}"#));
        let env = env_with(&[("OPENCODE_AUTH_FILE", "/tmp/oc.json")]);
        let mut request = build_raw_request(
            "http://127.0.0.1:1",
            "/x",
            None,
            CANARY.as_bytes().to_vec(),
            false,
        )
        .unwrap();
        request.auth = resolve_credential(
            Pass1Tool::OpenCode,
            AuthOptions::default(),
            &env,
            &read,
            None,
        )
        .unwrap();
        let encoded =
            base64::engine::general_purpose::STANDARD.encode(format!("opencode:{CANARY}"));
        for text in [
            format!("{request:?}"),
            describe(&request, Source::Standard),
            format!(
                "{:?}",
                credential_source(
                    Pass1Tool::OpenCode,
                    AuthOptions::default(),
                    &env,
                    &read,
                    None
                )
            ),
        ] {
            assert!(!text.contains(CANARY) && !text.contains(&encoded), "{text}");
        }
        assert!(
            describe(&request, Source::Standard)
                .contains("auth: authorization (basic from /tmp/oc.json)")
        );
    }
}
