//! Typed OpenCode commands (design #10390 slice S4).
//!
//! `fleet opencode session|model|generate|media|server …` build the request
//! for one route of OpenCode's HTTP API (the `packages/protocol` route
//! groups) and send it through the same endpoint resolution, remote
//! opt-in and credential handoff as `fleet opencode raw`. The response
//! body is printed exactly as the server sent it, except server info
//! returns a deliberately limited metadata projection. Routes without a
//! typed command stay reachable through raw mode.
//!
//! `--via acp` carries `session create` and `session prompt` over the
//! Agent Client Protocol instead (design §4: ACP is a transport for the
//! session family, not a fifth tool tree); see [`acp`].

use super::{
    AuthOptions, EXIT_FAILED, EXIT_OK, auth_flag, build_raw_request, describe, home, process_env,
    read_file, resolve, resolve_credential, send, send_request, take_value,
};
use fleet_config::{Pass1Tool, ToolEndpointConfig};

mod acp;

/// The typed families `fleet opencode` accepts besides endpoint/raw.
pub const FAMILIES: [&str; 5] = ["session", "model", "generate", "media", "server"];

pub fn is_family(verb: &str) -> bool {
    FAMILIES.contains(&verb)
}

/// One planned request: method, path with its query, JSON body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub method: &'static str,
    pub path: String,
    pub body: Option<serde_json::Value>,
}

/// Flags every typed command shares.
#[derive(Default)]
struct Common<'a> {
    endpoint: Option<&'a str>,
    allow_remote: bool,
    dry_run: bool,
    opts: AuthOptions,
    /// `--via acp`: speak ACP to a local `opencode acp` child (S4c).
    via_acp: bool,
    /// `--acp-command PROGRAM`: the program started as `PROGRAM acp`.
    acp_command: Option<&'a str>,
}

pub fn usage() -> &'static str {
    "Usage: fleet opencode session list [--limit N] [--search TEXT] [--archived true|false]
                                   [--directory DIR] [--cursor C]
       fleet opencode session get <session-id>
       fleet opencode session active
       fleet opencode session messages <session-id> [--limit N] [--order asc|desc]
                                       [--cursor C] [--type TYPE]
       fleet opencode session message <session-id> <message-id>
       fleet opencode session create [--title TEXT] [--directory DIR] [--id SESSION-ID]
       fleet opencode session prompt <session-id> --text TEXT [--no-resume]
       fleet opencode session interrupt <session-id> [--force] [--resume]
       fleet opencode session forms <session-id>
       fleet opencode session form <session-id> <form-id>
       fleet opencode session form-reply <session-id> <form-id> --reply-file <file|->
       fleet opencode session form-cancel <session-id> <form-id> [--message TEXT]
       fleet opencode session log <session-id> [--after SEQ]
       fleet opencode model list [--directory DIR] [--type TYPE]...
       fleet opencode model default [--directory DIR]
       fleet opencode generate text --prompt TEXT [--model PROVIDER/MODEL[#VARIANT]]
       fleet opencode generate image --model M --prompt TEXT [--n N] [--aspect W:H]
                                     [--resolution R]
       fleet opencode generate video --model M --prompt TEXT [--duration SECONDS]
                                     [--aspect W:H|auto] [--resolution R] [--sound true|false]
       fleet opencode generate video-get <video-id>
       fleet opencode generate decisions --request-file <file|->
       fleet opencode media get <sha256>
       fleet opencode server info

Shared flags: [--via rest|acp] [--endpoint <target>] [--allow-remote] [--no-auth] [--dry-run]
              [--acp-command PROGRAM]

Each command sends one request to OpenCode's HTTP API (#10390 S4) with
the endpoint, remote opt-in and credential rules of 'fleet opencode raw'.
The response body is printed exactly as received, except server info
returns only version and known capability metadata. Ids may hold only
letters, digits, '_' and '-'; query values are percent-encoded. Routes
without a typed command stay reachable with 'fleet opencode raw'.
generate and media use OpenCode's experimental routes; decisions sends
the request file's JSON object as is, and media get writes the blob's
bytes to stdout. --via acp (session create and session prompt only) starts 'opencode acp'
locally, or --acp-command PROGRAM / FLEET_OPENCODE_ACP_COMMAND, and speaks
the Agent Client Protocol to it; permission requests are declined."
}

/// Percent-encode one query component (RFC 3986 unreserved kept).
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// An id that goes into a path segment: non-empty and only
/// `[A-Za-z0-9_-]`, so it can never add a segment or a query.
pub fn check_id<'a>(what: &str, id: &'a str) -> Result<&'a str, String> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(id)
    } else {
        Err(format!(
            "{what} must be letters, digits, '_' or '-', not '{id}'"
        ))
    }
}

fn check_limit(value: &str) -> Result<&str, String> {
    match value.parse::<u32>() {
        Ok(n) if (1..=200).contains(&n) => Ok(value),
        _ => Err(format!(
            "--limit must be a whole number from 1 to 200, not '{value}'"
        )),
    }
}

fn one_of<'a>(flag: &str, value: &'a str, allowed: &[&str]) -> Result<&'a str, String> {
    if allowed.contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "{flag} must be {}, not '{value}'",
            allowed.join(" or ")
        ))
    }
}

fn with_query(path: String, query: &[(String, String)]) -> String {
    if query.is_empty() {
        return path;
    }
    let pairs: Vec<String> = query
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect();
    format!("{path}?{}", pairs.join("&"))
}

/// Parse a shared flag at `args[*i]`. `Ok(true)` when it was one.
fn common_flag<'a>(
    args: &'a [String],
    i: &mut usize,
    common: &mut Common<'a>,
) -> Result<bool, String> {
    match args[*i].as_str() {
        "--endpoint" => common.endpoint = Some(take_value(args, i, "--endpoint")?),
        "--allow-remote" => common.allow_remote = true,
        "--dry-run" => common.dry_run = true,
        "--acp-command" => common.acp_command = Some(take_value(args, i, "--acp-command")?),
        "--via" => match take_value(args, i, "--via")? {
            "rest" => {}
            "acp" => common.via_acp = true,
            other => return Err(format!("--via must be rest or acp, not '{other}'")),
        },
        other => return auth_flag(Pass1Tool::OpenCode, other, &mut common.opts),
    }
    Ok(true)
}

/// Reads a request file named on the command line (`-` for stdin).
pub type ReadRequest<'r> = &'r dyn Fn(&str) -> Result<String, String>;

/// Split `args` into shared flags and the command's own words, then
/// plan the REST request. Reads only a named request file.
#[cfg(test)]
fn parse<'a>(
    family: &str,
    args: &'a [String],
    read: ReadRequest<'_>,
) -> Result<(Planned, Common<'a>), String> {
    let (own, common) = split(args)?;
    Ok((plan(family, &own, read)?, common))
}

/// Split `args` into shared flags and the command's own words.
fn split<'a>(args: &'a [String]) -> Result<(Vec<&'a str>, Common<'a>), String> {
    let mut common = Common::default();
    let mut own: Vec<&'a str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if !common_flag(args, &mut i, &mut common)? {
            own.push(args[i].as_str());
            // A command flag's value is taken as-is, even when it
            // looks like a flag (a title of "--dry-run" stays a title).
            if takes_value(args[i].as_str()) {
                i += 1;
                match args.get(i) {
                    Some(v) => own.push(v.as_str()),
                    None => return Err(format!("{} needs a value", args[i - 1])),
                }
            }
        }
        i += 1;
    }
    Ok((own, common))
}

fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--limit"
            | "--search"
            | "--archived"
            | "--directory"
            | "--cursor"
            | "--order"
            | "--type"
            | "--title"
            | "--id"
            | "--text"
            | "--prompt"
            | "--model"
            | "--n"
            | "--aspect"
            | "--resolution"
            | "--duration"
            | "--sound"
            | "--request-file"
            | "--reply-file"
            | "--message"
            | "--after"
    )
}

/// Plan the request for one typed command from its own words (shared
/// flags already removed).
pub fn plan(family: &str, words: &[&str], read: ReadRequest<'_>) -> Result<Planned, String> {
    let (verb, rest) = words
        .split_first()
        .ok_or_else(|| format!("'fleet opencode {family}' needs a command\n\n{}", usage()))?;
    let mut positional: Vec<&str> = Vec::new();
    let mut flags: Vec<(&str, &str)> = Vec::new();
    let mut switches: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let word = rest[i];
        if takes_value(word) {
            let value = rest
                .get(i + 1)
                .ok_or_else(|| format!("{word} needs a value"))?;
            flags.push((word, *value));
            i += 2;
            continue;
        }
        if word.starts_with("--") {
            switches.push(word);
        } else {
            positional.push(word);
        }
        i += 1;
    }
    let cmd = format!("{family} {verb}");
    let allow = |names: &[&str], sws: &[&str]| -> Result<(), String> {
        for (flag, _) in &flags {
            if !names.contains(flag) {
                return Err(format!("unexpected flag '{flag}' for '{cmd}'"));
            }
        }
        for sw in &switches {
            if !sws.contains(sw) {
                return Err(format!("unexpected argument '{sw}' for '{cmd}'"));
            }
        }
        Ok(())
    };
    let positionals = |n: usize, names: &str| -> Result<Vec<&str>, String> {
        if positional.len() == n {
            Ok(positional.clone())
        } else {
            Err(format!("'{cmd}' takes {names}"))
        }
    };
    let get = |name: &str| {
        flags
            .iter()
            .rev()
            .find(|(f, _)| *f == name)
            .map(|(_, v)| *v)
    };
    let mut query: Vec<(String, String)> = Vec::new();
    let planned = match (family, *verb) {
        ("server", "info") => {
            allow(&[], &[])?;
            positionals(0, "no positional arguments")?;
            get_route("/api/info".into())
        }
        ("session", "list") => {
            allow(
                &[
                    "--limit",
                    "--search",
                    "--archived",
                    "--directory",
                    "--cursor",
                ],
                &[],
            )?;
            positionals(0, "no positional arguments")?;
            if let Some(v) = get("--limit") {
                query.push(("limit".into(), check_limit(v)?.into()));
            }
            if let Some(v) = get("--search") {
                query.push(("search".into(), v.into()));
            }
            if let Some(v) = get("--archived") {
                query.push((
                    "archived".into(),
                    one_of("--archived", v, &["true", "false"])?.into(),
                ));
            }
            if let Some(v) = get("--directory") {
                query.push(("directory".into(), v.into()));
            }
            if let Some(v) = get("--cursor") {
                query.push(("cursor".into(), v.into()));
            }
            get_route(with_query("/api/session".into(), &query))
        }
        ("session", "get") => {
            allow(&[], &[])?;
            let p = positionals(1, "one session id")?;
            get_route(format!("/api/session/{}", check_id("session id", p[0])?))
        }
        ("session", "active") => {
            allow(&[], &[])?;
            positionals(0, "no positional arguments")?;
            get_route("/api/session/active".into())
        }
        ("session", "messages") => {
            allow(&["--limit", "--order", "--cursor", "--type"], &[])?;
            let p = positionals(1, "one session id")?;
            if get("--order").is_some() && get("--cursor").is_some() {
                return Err("--order and --cursor cannot be combined".to_string());
            }
            if let Some(v) = get("--limit") {
                query.push(("limit".into(), check_limit(v)?.into()));
            }
            if let Some(v) = get("--order") {
                query.push((
                    "order".into(),
                    one_of("--order", v, &["asc", "desc"])?.into(),
                ));
            }
            if let Some(v) = get("--cursor") {
                query.push(("cursor".into(), v.into()));
            }
            if let Some(v) = get("--type") {
                query.push(("type".into(), v.into()));
            }
            let id = check_id("session id", p[0])?;
            get_route(with_query(format!("/api/session/{id}/message"), &query))
        }
        ("session", "message") => {
            allow(&[], &[])?;
            let p = positionals(2, "a session id and a message id")?;
            get_route(format!(
                "/api/session/{}/message/{}",
                check_id("session id", p[0])?,
                check_id("message id", p[1])?
            ))
        }
        ("session", "create") => {
            allow(&["--title", "--directory", "--id"], &[])?;
            positionals(0, "no positional arguments")?;
            let mut body = serde_json::Map::new();
            if let Some(v) = get("--id") {
                body.insert("id".into(), check_id("--id", v)?.into());
            }
            if let Some(v) = get("--title") {
                body.insert("title".into(), v.into());
            }
            if let Some(v) = get("--directory") {
                query.push(("directory".into(), v.into()));
            }
            Planned {
                method: "POST",
                path: with_query("/api/session".into(), &query),
                body: Some(serde_json::Value::Object(body)),
            }
        }
        ("session", "prompt") => {
            allow(&["--text"], &["--no-resume"])?;
            let p = positionals(1, "one session id")?;
            let text = get("--text").ok_or("'session prompt' needs --text")?;
            let mut body = serde_json::json!({ "text": text });
            if switches.contains(&"--no-resume") {
                body["resume"] = false.into();
            }
            Planned {
                method: "POST",
                path: format!("/api/session/{}/prompt", check_id("session id", p[0])?),
                body: Some(body),
            }
        }
        ("session", "forms") => {
            allow(&[], &[])?;
            let p = positionals(1, "one session id")?;
            get_route(format!(
                "/api/session/{}/form",
                check_id("session id", p[0])?
            ))
        }
        ("session", "form") => {
            allow(&[], &[])?;
            let p = positionals(2, "a session id and a form id")?;
            get_route(format!(
                "/api/session/{}/form/{}",
                check_id("session id", p[0])?,
                check_id("form id", p[1])?
            ))
        }
        ("session", "form-reply") => {
            allow(&["--reply-file"], &[])?;
            let p = positionals(2, "a session id and a form id")?;
            let path = format!(
                "/api/session/{}/form/{}/reply",
                check_id("session id", p[0])?,
                check_id("form id", p[1])?
            );
            let file = get("--reply-file").ok_or("'session form-reply' needs --reply-file")?;
            post_json(
                &path,
                json_object_from(read, "--reply-file", file, "the form's answers")?,
            )
        }
        ("session", "form-cancel") => {
            allow(&["--message"], &[])?;
            let p = positionals(2, "a session id and a form id")?;
            if let Some(v) = get("--message") {
                query.push(("message".into(), v.into()));
            }
            Planned {
                method: "DELETE",
                path: with_query(
                    format!(
                        "/api/session/{}/form/{}",
                        check_id("session id", p[0])?,
                        check_id("form id", p[1])?
                    ),
                    &query,
                ),
                body: None,
            }
        }
        ("session", "log") => {
            allow(&["--after"], &[])?;
            let p = positionals(1, "one session id")?;
            if let Some(v) = get("--after") {
                if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(format!("--after must be a sequence number, not '{v}'"));
                }
                query.push(("after".into(), v.into()));
            }
            get_route(with_query(
                format!(
                    "/api/experimental/session/{}/log",
                    check_id("session id", p[0])?
                ),
                &query,
            ))
        }
        ("session", "interrupt") => {
            allow(&[], &["--force", "--resume"])?;
            let p = positionals(1, "one session id")?;
            if switches.contains(&"--resume") {
                query.push(("resume".into(), "true".into()));
            }
            if switches.contains(&"--force") {
                query.push(("force".into(), "true".into()));
            }
            Planned {
                method: "POST",
                path: with_query(
                    format!("/api/session/{}/interrupt", check_id("session id", p[0])?),
                    &query,
                ),
                body: None,
            }
        }
        ("model", "list") => {
            allow(&["--directory", "--type"], &[])?;
            positionals(0, "no positional arguments")?;
            if let Some(v) = get("--directory") {
                query.push(("location[directory]".into(), v.into()));
            }
            for (flag, v) in &flags {
                if *flag == "--type" {
                    query.push(("types".into(), (*v).into()));
                }
            }
            get_route(with_query("/api/model".into(), &query))
        }
        ("model", "default") => {
            allow(&["--directory"], &[])?;
            positionals(0, "no positional arguments")?;
            if let Some(v) = get("--directory") {
                query.push(("location[directory]".into(), v.into()));
            }
            get_route(with_query("/api/model/default".into(), &query))
        }
        ("generate", "text") => {
            allow(&["--prompt", "--model"], &[])?;
            positionals(0, "no positional arguments")?;
            let prompt = get("--prompt").ok_or("'generate text' needs --prompt")?;
            let mut body = serde_json::json!({ "prompt": prompt });
            if let Some(m) = get("--model") {
                body["model"] = model_ref(m)?;
            }
            post_json("/api/experimental/generate/text", body)
        }
        ("generate", "image") => {
            allow(
                &["--prompt", "--model", "--n", "--aspect", "--resolution"],
                &[],
            )?;
            positionals(0, "no positional arguments")?;
            let mut body = model_and_prompt(&cmd, get("--model"), get("--prompt"))?;
            if let Some(v) = get("--n") {
                body["n"] = positive("--n", v)?.into();
            }
            if let Some(v) = get("--aspect") {
                body["aspect"] = v.into();
            }
            if let Some(v) = get("--resolution") {
                body["resolution"] = v.into();
            }
            post_json("/api/experimental/generate/image", body)
        }
        ("generate", "video") => {
            allow(
                &[
                    "--prompt",
                    "--model",
                    "--duration",
                    "--aspect",
                    "--resolution",
                    "--sound",
                ],
                &[],
            )?;
            positionals(0, "no positional arguments")?;
            let mut body = model_and_prompt(&cmd, get("--model"), get("--prompt"))?;
            if let Some(v) = get("--duration") {
                body["duration"] = positive("--duration", v)?.into();
            }
            if let Some(v) = get("--aspect") {
                body["aspect"] = v.into();
            }
            if let Some(v) = get("--resolution") {
                body["resolution"] = v.into();
            }
            if let Some(v) = get("--sound") {
                body["sound"] = (one_of("--sound", v, &["true", "false"])? == "true").into();
            }
            post_json("/api/experimental/generate/video", body)
        }
        ("generate", "video-get") => {
            allow(&[], &[])?;
            let p = positionals(1, "one video id")?;
            get_route(format!(
                "/api/experimental/generate/video/{}",
                check_id("video id", p[0])?
            ))
        }
        ("generate", "decisions") => {
            allow(&["--request-file"], &[])?;
            positionals(0, "no positional arguments")?;
            let file = get("--request-file").ok_or("'generate decisions' needs --request-file")?;
            let body = json_object_from(read, "--request-file", file, "model, input, questions")?;
            post_json("/api/experimental/generate/decisions", body)
        }
        ("media", "get") => {
            allow(&[], &[])?;
            let p = positionals(1, "one media hash")?;
            let hash = p[0];
            if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                return Err(format!(
                    "media hash must be 64 lowercase hex characters (SHA-256), not '{hash}'"
                ));
            }
            get_route(format!("/api/experimental/media/{hash}"))
        }
        _ => {
            let verbs = match family {
                "session" => {
                    "list, get, active, messages, message, create, prompt, interrupt, forms, form, form-reply, form-cancel, log"
                }
                "model" => "list, default",
                "generate" => "text, image, video, video-get, decisions",
                "server" => "info",
                _ => "get",
            };
            return Err(format!(
                "unrecognized command '{family} {verb}' ({verbs}); other routes: 'fleet opencode raw'"
            ));
        }
    };
    Ok(planned)
}

/// Read `file` and require one JSON object (`what` names its fields).
fn json_object_from(
    read: ReadRequest<'_>,
    flag: &str,
    file: &str,
    what: &str,
) -> Result<serde_json::Value, String> {
    let text = read(file)?;
    let body: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{flag} {file} is not JSON: {e}"))?;
    if !body.is_object() {
        return Err(format!("{flag} {file} must hold a JSON object ({what})"));
    }
    Ok(body)
}

fn post_json(path: &str, body: serde_json::Value) -> Planned {
    Planned {
        method: "POST",
        path: path.to_string(),
        body: Some(body),
    }
}

fn positive(flag: &str, value: &str) -> Result<u64, String> {
    match value.parse::<u64>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(format!(
            "{flag} must be a whole number of 1 or more, not '{value}'"
        )),
    }
}

fn model_and_prompt(
    cmd: &str,
    model: Option<&str>,
    prompt: Option<&str>,
) -> Result<serde_json::Value, String> {
    let model = model.ok_or_else(|| format!("'{cmd}' needs --model provider/model"))?;
    let prompt = prompt.ok_or_else(|| format!("'{cmd}' needs --prompt"))?;
    Ok(serde_json::json!({ "model": model_ref(model)?, "prompt": prompt }))
}

/// `provider/model[#variant]` as OpenCode's `Model.Ref.parse` reads
/// it: no empty, padded or whitespace segment, and no `#` in the
/// provider or variant.
pub fn model_ref(input: &str) -> Result<serde_json::Value, String> {
    let bad = || format!("--model must be provider/model or provider/model#variant, not '{input}'");
    if input
        .split(['/', '#'])
        .any(|seg| seg.is_empty() || seg.chars().any(char::is_whitespace))
    {
        return Err(bad());
    }
    let (provider, rest) = input.split_once('/').ok_or_else(bad)?;
    if provider.contains('#') {
        return Err(bad());
    }
    let (id, variant) = match rest.split_once('#') {
        Some((id, variant)) if !variant.contains('#') => (id, Some(variant)),
        Some(_) => return Err(bad()),
        None => (rest, None),
    };
    let mut value = serde_json::json!({ "providerID": provider, "id": id });
    if let Some(v) = variant {
        value["variant"] = v.into();
    }
    Ok(value)
}

fn read_request_file(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
            .map_err(|e| format!("reading the request from stdin: {e}"))?;
        return Ok(text);
    }
    std::fs::read_to_string(path).map_err(|e| format!("reading --request-file {path}: {e}"))
}

fn get_route(path: String) -> Planned {
    Planned {
        method: "GET",
        path,
        body: None,
    }
}

/// Project a small, stable subset of OpenCode's ServerInfo schema.
fn server_metadata(body: &[u8]) -> Result<serde_json::Value, ()> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| ())?;
    let version = value["version"].as_str().ok_or(())?;
    if version.is_empty()
        || version.len() > 128
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    {
        return Err(());
    }
    let mut info = serde_json::json!({"version": version});
    if let Some(enabled) = value["capabilities"]["persistentPty"].as_bool() {
        info["capabilities"] = serde_json::json!({"persistentPty": enabled});
    }
    Ok(info)
}

/// Run one typed command: `args` starts after the family word.
pub fn cmd(
    family: &str,
    args: &[String],
    section: &ToolEndpointConfig,
    env: Option<&str>,
) -> Result<i32, String> {
    if args.is_empty() {
        println!("{}", usage());
        return Ok(EXIT_OK);
    }
    let (own, common) = split(args)?;
    if common.via_acp {
        if common.endpoint.is_some() || common.allow_remote {
            return Err(
                "--via acp starts a local 'opencode acp' child; --endpoint and --allow-remote apply to --via rest"
                    .to_string(),
            );
        }
        let plan = acp::plan(family, &own)?;
        let program = common
            .acp_command
            .map(str::to_string)
            .or_else(|| process_env(acp::ACP_COMMAND_ENV).filter(|v| !v.trim().is_empty()))
            .unwrap_or_else(|| "opencode".to_string());
        if common.dry_run {
            println!("{}", acp::describe(&program, &plan));
            return Ok(EXIT_OK);
        }
        return acp::run(&program, &plan);
    }
    if common.acp_command.is_some() {
        return Err("--acp-command applies to --via acp only".to_string());
    }
    let planned = plan(family, &own, &read_request_file)?;
    let tool = Pass1Tool::OpenCode;
    let resolved = resolve(tool, common.endpoint, section.endpoint.as_deref(), env);
    // OpenCode always has a standard-local endpoint, so this is set.
    let base = resolved
        .endpoint
        .ok_or("no OpenCode endpoint resolved; pass --endpoint")?;
    let body = planned
        .body
        .as_ref()
        .map(|b| b.to_string().into_bytes())
        .unwrap_or_default();
    let mut request = build_raw_request(
        &base,
        &planned.path,
        Some(planned.method),
        body,
        common.allow_remote,
    )?;
    if planned.body.is_some() {
        request.content_type = Some("application/json");
    }
    let home = home();
    request.auth =
        resolve_credential(tool, common.opts, &process_env, &read_file, home.as_deref())?;
    if common.dry_run {
        println!("{}", describe(&request, resolved.source));
        return Ok(EXIT_OK);
    }
    if family == "server" {
        // Do not print arbitrary response fields, error bodies, or transport diagnostics.
        return match send_request(&request) {
            Ok((status, body)) if (200..300).contains(&status) => match server_metadata(&body) {
                Ok(info) => {
                    println!("{info}");
                    Ok(EXIT_OK)
                }
                Err(_) => {
                    eprintln!("fleet opencode server info: invalid metadata response");
                    Ok(EXIT_FAILED)
                }
            },
            Ok((status, _)) => {
                eprintln!("fleet opencode server info: HTTP {status}");
                Ok(EXIT_FAILED)
            }
            Err(_) => {
                eprintln!("fleet opencode server info: request failed");
                Ok(EXIT_FAILED)
            }
        };
    }
    Ok(send(tool, &request))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_read(path: &str) -> Result<String, String> {
        Err(format!("unexpected read of {path}"))
    }

    fn p(family: &str, words: &[&str]) -> Result<Planned, String> {
        plan(family, words, &no_read)
    }

    #[test]
    fn server_info_has_one_fixed_route_and_redacts_host_details() {
        assert_eq!(
            p("server", &["info"]).unwrap(),
            get_route("/api/info".into())
        );
        for args in [
            &["info", "/other"][..],
            &["info", "--directory", "/tmp"][..],
            &["pair"][..],
        ] {
            assert!(p("server", args).is_err());
        }
        let body = br#"{"version":"2.4.1+062e669","hostname":"secret","urls":["secret"],"paths":{"tmp":"secret"},"capabilities":{"persistentPty":true,"unknown":"secret"}}"#;
        assert_eq!(
            server_metadata(body).unwrap(),
            serde_json::json!({"version":"2.4.1+062e669","capabilities":{"persistentPty":true}})
        );
        assert!(server_metadata(br#"{"version":"not a version"}"#).is_err());
        assert!(server_metadata(br#"{"some":"secret"}"#).is_err());
    }

    #[test]
    fn session_routes_match_the_protocol_groups() {
        let cases: &[(&str, &[&str], &str, &str)] = &[
            ("session", &["list"], "GET", "/api/session"),
            (
                "session",
                &[
                    "list",
                    "--limit",
                    "5",
                    "--search",
                    "a b&c",
                    "--archived",
                    "false",
                ],
                "GET",
                "/api/session?limit=5&search=a%20b%26c&archived=false",
            ),
            ("session", &["get", "ses_1"], "GET", "/api/session/ses_1"),
            ("session", &["active"], "GET", "/api/session/active"),
            (
                "session",
                &["messages", "ses_1", "--order", "desc", "--limit", "20"],
                "GET",
                "/api/session/ses_1/message?limit=20&order=desc",
            ),
            (
                "session",
                &["message", "ses_1", "msg_2"],
                "GET",
                "/api/session/ses_1/message/msg_2",
            ),
            (
                "session",
                &["create", "--directory", "/tmp/x"],
                "POST",
                "/api/session?directory=%2Ftmp%2Fx",
            ),
            (
                "session",
                &["prompt", "ses_1", "--text", "hi"],
                "POST",
                "/api/session/ses_1/prompt",
            ),
            (
                "session",
                &["interrupt", "ses_1", "--force"],
                "POST",
                "/api/session/ses_1/interrupt?force=true",
            ),
            ("model", &["list"], "GET", "/api/model"),
            (
                "model",
                &["list", "--type", "chat", "--type", "image"],
                "GET",
                "/api/model?types=chat&types=image",
            ),
            (
                "model",
                &["default", "--directory", "/w"],
                "GET",
                "/api/model/default?location%5Bdirectory%5D=%2Fw",
            ),
        ];
        for (family, words, method, path) in cases {
            let planned = p(family, words).unwrap_or_else(|e| panic!("{words:?}: {e}"));
            assert_eq!(planned.method, *method, "{words:?}");
            assert_eq!(planned.path, *path, "{words:?}");
        }
    }

    #[test]
    fn bodies_carry_only_what_was_given() {
        let planned = p("session", &["create", "--title", "t", "--id", "ses_9"]).unwrap();
        assert_eq!(
            planned.body,
            Some(serde_json::json!({"id": "ses_9", "title": "t"}))
        );
        let planned = p("session", &["create"]).unwrap();
        assert_eq!(planned.body, Some(serde_json::json!({})));
        let planned = p(
            "session",
            &["prompt", "ses_1", "--text", "x", "--no-resume"],
        )
        .unwrap();
        assert_eq!(
            planned.body,
            Some(serde_json::json!({"text": "x", "resume": false}))
        );
        assert_eq!(p("session", &["get", "ses_1"]).unwrap().body, None);
    }

    #[test]
    fn refusals_happen_before_any_request() {
        for (words, needle) in [
            (&["get", "../config"][..], "session id must be"),
            (&["get", "a/b"][..], "session id must be"),
            (&["get", ""][..], "session id must be"),
            (&["message", "ses_1", "m?x=1"][..], "message id must be"),
            (&["list", "--limit", "0"][..], "--limit must be"),
            (&["list", "--limit", "201"][..], "--limit must be"),
            (&["list", "--archived", "yes"][..], "--archived must be"),
            (&["messages", "s", "--order", "up"][..], "--order must be"),
            (
                &["messages", "s", "--order", "asc", "--cursor", "c"][..],
                "cannot be combined",
            ),
            (&["prompt", "ses_1"][..], "needs --text"),
            (&["get"][..], "takes one session id"),
            (&["get", "a", "b"][..], "takes one session id"),
            (&["list", "--text", "x"][..], "unexpected flag '--text'"),
            (
                &["get", "s", "--force"][..],
                "unexpected argument '--force'",
            ),
            (
                &["delete", "s"][..],
                "unrecognized command 'session delete'",
            ),
        ] {
            let err = p("session", words).unwrap_err();
            assert!(err.contains(needle), "{words:?}: {err}");
        }
        assert!(p("model", &["get"]).unwrap_err().contains("list, default"));
    }

    #[test]
    fn shared_flags_are_split_out_and_values_stay_literal() {
        let args: Vec<String> = [
            "create",
            "--title",
            "--dry-run",
            "--via",
            "rest",
            "--no-auth",
            "--dry-run",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (planned, common) = parse("session", &args, &no_read).unwrap();
        assert_eq!(
            planned.body,
            Some(serde_json::json!({"title": "--dry-run"}))
        );
        assert!(common.dry_run);
        assert!(common.opts.no_auth);
        let args: Vec<String> = ["active", "--via", "acp"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (own, common) = split(&args).unwrap();
        assert_eq!(own, ["active"]);
        assert!(common.via_acp);
        let args: Vec<String> = ["active", "--via", "grpc"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(
            split(&args)
                .err()
                .unwrap()
                .contains("--via must be rest or acp")
        );
        let args: Vec<String> = ["create", "--title"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(
            parse("session", &args, &no_read)
                .err()
                .unwrap()
                .contains("--title needs a value")
        );
    }

    #[test]
    fn generate_and_media_routes_and_bodies() {
        let planned = p("generate", &["text", "--prompt", "hi"]).unwrap();
        assert_eq!(
            (planned.method, planned.path.as_str()),
            ("POST", "/api/experimental/generate/text")
        );
        assert_eq!(planned.body, Some(serde_json::json!({"prompt": "hi"})));
        let planned = p(
            "generate",
            &["text", "--prompt", "hi", "--model", "anthropic/claude#fast"],
        )
        .unwrap();
        assert_eq!(
            planned.body,
            Some(serde_json::json!({
                "prompt": "hi",
                "model": {"providerID": "anthropic", "id": "claude", "variant": "fast"}
            }))
        );
        let planned = p(
            "generate",
            &[
                "image",
                "--model",
                "openai/gpt-image",
                "--prompt",
                "a cat",
                "--n",
                "2",
                "--aspect",
                "16:9",
            ],
        )
        .unwrap();
        assert_eq!(planned.path, "/api/experimental/generate/image");
        assert_eq!(
            planned.body,
            Some(serde_json::json!({
                "model": {"providerID": "openai", "id": "gpt-image"},
                "prompt": "a cat", "n": 2, "aspect": "16:9"
            }))
        );
        let planned = p(
            "generate",
            &[
                "video",
                "--model",
                "g/veo",
                "--prompt",
                "p",
                "--duration",
                "8",
                "--sound",
                "false",
            ],
        )
        .unwrap();
        assert_eq!(planned.path, "/api/experimental/generate/video");
        assert_eq!(planned.body.as_ref().unwrap()["duration"], 8);
        assert_eq!(planned.body.as_ref().unwrap()["sound"], false);
        let planned = p(
            "generate",
            &["video-get", "video_0123456789abABCDEFGHIJKLMN"],
        )
        .unwrap();
        assert_eq!(
            (planned.method, planned.path.as_str()),
            (
                "GET",
                "/api/experimental/generate/video/video_0123456789abABCDEFGHIJKLMN"
            )
        );
        let hash = "a".repeat(64);
        let planned = p("media", &["get", &hash]).unwrap();
        assert_eq!(planned.path, format!("/api/experimental/media/{hash}"));
        let read = |path: &str| {
            assert_eq!(path, "req.json");
            Ok(r#"{"model":{"providerID":"p","id":"m"},"input":[],"questions":[{"type":"predicate","name":"q"}]}"#.to_string())
        };
        let planned = plan(
            "generate",
            &["decisions", "--request-file", "req.json"],
            &read,
        )
        .unwrap();
        assert_eq!(planned.path, "/api/experimental/generate/decisions");
        assert_eq!(planned.body.as_ref().unwrap()["questions"][0]["name"], "q");
    }

    #[test]
    fn generate_and_media_refusals() {
        for (family, words, needle) in [
            ("generate", &["text"][..], "needs --prompt"),
            ("generate", &["image", "--prompt", "x"][..], "needs --model"),
            (
                "generate",
                &["image", "--model", "p/m"][..],
                "needs --prompt",
            ),
            (
                "generate",
                &["image", "--model", "p/m", "--prompt", "x", "--n", "0"][..],
                "--n must be",
            ),
            (
                "generate",
                &["video", "--model", "p/m", "--prompt", "x", "--sound", "yes"][..],
                "--sound must be",
            ),
            (
                "generate",
                &["text", "--prompt", "x", "--model", "nomodel"][..],
                "--model must be",
            ),
            (
                "generate",
                &["text", "--prompt", "x", "--model", "/m"][..],
                "--model must be",
            ),
            (
                "generate",
                &["text", "--prompt", "x", "--model", "p/m#"][..],
                "--model must be",
            ),
            (
                "generate",
                &["text", "--prompt", "x", "--model", "p/m#a#b"][..],
                "--model must be",
            ),
            (
                "generate",
                &["text", "--prompt", "x", "--model", "p/ m"][..],
                "--model must be",
            ),
            ("generate", &["video-get", "../x"][..], "video id must be"),
            ("generate", &["decisions"][..], "needs --request-file"),
            (
                "generate",
                &["audio"][..],
                "text, image, video, video-get, decisions",
            ),
            ("media", &["get", "ABC"][..], "64 lowercase hex"),
            (
                "media",
                &["get", "A".repeat(64).as_str()][..],
                "64 lowercase hex",
            ),
            (
                "media",
                &["put", "x"][..],
                "unrecognized command 'media put'",
            ),
        ] {
            let err = p(family, words).unwrap_err();
            assert!(err.contains(needle), "{words:?}: {err}");
        }
        let not_json = |_: &str| Ok("not json".to_string());
        assert!(
            plan("generate", &["decisions", "--request-file", "f"], &not_json)
                .unwrap_err()
                .contains("is not JSON")
        );
        let array = |_: &str| Ok("[]".to_string());
        assert!(
            plan("generate", &["decisions", "--request-file", "f"], &array)
                .unwrap_err()
                .contains("must hold a JSON object")
        );
    }

    #[test]
    fn form_and_log_routes() {
        let cases: &[(&[&str], &str, &str)] = &[
            (&["forms", "ses_1"], "GET", "/api/session/ses_1/form"),
            (
                &["form", "ses_1", "frm_2"],
                "GET",
                "/api/session/ses_1/form/frm_2",
            ),
            (
                &["form-cancel", "ses_1", "frm_2", "--message", "not now"],
                "DELETE",
                "/api/session/ses_1/form/frm_2?message=not%20now",
            ),
            (
                &["log", "ses_1"],
                "GET",
                "/api/experimental/session/ses_1/log",
            ),
            (
                &["log", "ses_1", "--after", "42"],
                "GET",
                "/api/experimental/session/ses_1/log?after=42",
            ),
        ];
        for (words, method, path) in cases {
            let planned = p("session", words).unwrap_or_else(|e| panic!("{words:?}: {e}"));
            assert_eq!((planned.method, planned.path.as_str()), (*method, *path));
        }
        let read = |f: &str| {
            assert_eq!(f, "answers.json");
            Ok(r#"{"answers":{"q1":"yes"}}"#.to_string())
        };
        let planned = plan(
            "session",
            &[
                "form-reply",
                "ses_1",
                "frm_2",
                "--reply-file",
                "answers.json",
            ],
            &read,
        )
        .unwrap();
        assert_eq!(
            (planned.method, planned.path.as_str()),
            ("POST", "/api/session/ses_1/form/frm_2/reply")
        );
        assert_eq!(
            planned.body,
            Some(serde_json::json!({"answers": {"q1": "yes"}}))
        );
        for (words, needle) in [
            (&["form-reply", "ses_1", "frm_2"][..], "needs --reply-file"),
            (&["form", "ses_1", "../x"][..], "form id must be"),
            (&["log", "ses_1", "--after", "-1"][..], "--after must be"),
            (&["forms"][..], "takes one session id"),
        ] {
            let err = p("session", words).unwrap_err();
            assert!(err.contains(needle), "{words:?}: {err}");
        }
    }

    #[test]
    fn encode_keeps_only_unreserved() {
        assert_eq!(encode("aZ09-._~"), "aZ09-._~");
        assert_eq!(encode("/ ?&=#%é"), "%2F%20%3F%26%3D%23%25%C3%A9");
    }
}
