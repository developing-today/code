//! Typed OpenCode commands (design #10390 slice S4a).
//!
//! `fleet opencode session …` and `fleet opencode model …` build the
//! request for one route of OpenCode's HTTP API (the
//! `packages/protocol` route groups) and send it through the same
//! endpoint resolution, remote opt-in and credential handoff as
//! `fleet opencode raw`. The response body is printed exactly as the
//! server sent it. Routes without a typed command stay reachable
//! through raw mode.
//!
//! `--via rest` is the only transport wired here. ACP is the same
//! session family over another transport (design §4) and lands in a
//! later slice; `--via acp` is refused before anything is read or sent.

use super::{
    AuthOptions, EXIT_OK, auth_flag, build_raw_request, describe, home, process_env, read_file,
    resolve, resolve_credential, send, take_value,
};
use fleet_config::{Pass1Tool, ToolEndpointConfig};

/// The typed families `fleet opencode` accepts besides endpoint/raw.
pub const FAMILIES: [&str; 2] = ["session", "model"];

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
       fleet opencode model list [--directory DIR] [--type TYPE]...
       fleet opencode model default [--directory DIR]

Shared flags: [--via rest] [--endpoint <target>] [--allow-remote] [--no-auth] [--dry-run]

Each command sends one request to OpenCode's HTTP API (#10390 S4a) with
the endpoint, remote opt-in and credential rules of 'fleet opencode raw'.
The response body is printed exactly as received. Ids may hold only
letters, digits, '_' and '-'; query values are percent-encoded. Routes
without a typed command stay reachable with 'fleet opencode raw'.
--via acp is not wired yet."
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
        "--via" => match take_value(args, i, "--via")? {
            "rest" => {}
            "acp" => {
                return Err(
                    "--via acp is not wired yet (#10390 S4c); use --via rest or 'fleet opencode raw'"
                        .to_string(),
                );
            }
            other => return Err(format!("--via must be rest or acp, not '{other}'")),
        },
        other => return auth_flag(Pass1Tool::OpenCode, other, &mut common.opts),
    }
    Ok(true)
}

/// Split `args` into shared flags and the command's own words, then
/// plan the request. Pure: reads nothing and sends nothing.
fn parse<'a>(family: &str, args: &'a [String]) -> Result<(Planned, Common<'a>), String> {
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
    Ok((plan(family, &own)?, common))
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
    )
}

/// Plan the request for one typed command from its own words (shared
/// flags already removed).
pub fn plan(family: &str, words: &[&str]) -> Result<Planned, String> {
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
        _ => {
            let verbs = if family == "session" {
                "list, get, active, messages, message, create, prompt, interrupt"
            } else {
                "list, default"
            };
            return Err(format!(
                "unrecognized command '{family} {verb}' ({verbs}); other routes: 'fleet opencode raw'"
            ));
        }
    };
    Ok(planned)
}

fn get_route(path: String) -> Planned {
    Planned {
        method: "GET",
        path,
        body: None,
    }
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
    let (planned, common) = parse(family, args)?;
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
    Ok(send(tool, &request))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(family: &str, words: &[&str]) -> Result<Planned, String> {
        plan(family, words)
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
        let (planned, common) = parse("session", &args).unwrap();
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
        assert!(
            parse("session", &args)
                .err()
                .unwrap()
                .contains("--via acp is not wired")
        );
        let args: Vec<String> = ["create", "--title"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(
            parse("session", &args)
                .err()
                .unwrap()
                .contains("--title needs a value")
        );
    }

    #[test]
    fn encode_keeps_only_unreserved() {
        assert_eq!(encode("aZ09-._~"), "aZ09-._~");
        assert_eq!(encode("/ ?&=#%é"), "%2F%20%3F%26%3D%23%25%C3%A9");
    }
}
