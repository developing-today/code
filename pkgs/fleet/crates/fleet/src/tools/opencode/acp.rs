//! `--via acp` for the OpenCode session family (design #10390 slice S4c).
//!
//! Fleet starts `opencode acp` (or `--acp-command PROGRAM acp`) as a
//! local child and speaks the Agent Client Protocol to it: JSON-RPC 2.0,
//! one message per line on stdin/stdout. Only `session create`
//! (`session/new`) and `session prompt` (`session/load` then
//! `session/prompt`) map onto ACP; every other command stays on
//! `--via rest`.
//!
//! The client advertises no file-system or terminal capability, so the
//! agent may not ask fleet to read or write files or run commands. A
//! permission request is answered `cancelled`: fleet never grants a
//! tool permission on the operator's behalf. Any other agent request is
//! answered with JSON-RPC "method not found".

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

use super::super::{EXIT_FAILED, EXIT_OK};
use super::check_id;

/// Env var naming the program started as `PROGRAM acp`.
pub const ACP_COMMAND_ENV: &str = "FLEET_OPENCODE_ACP_COMMAND";

/// The ACP protocol version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// What one `--via acp` invocation will do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcpPlan {
    /// `session/new` in `cwd`.
    Create { cwd: String },
    /// `session/load` of `session_id` in `cwd`, then `session/prompt`.
    Prompt {
        session_id: String,
        cwd: String,
        text: String,
    },
}

/// Map a typed session command onto ACP. Pure apart from reading the
/// current directory when `--directory` is not given.
pub fn plan(family: &str, words: &[&str]) -> Result<AcpPlan, String> {
    plan_in(family, words, &|| {
        std::env::current_dir()
            .map(|d| d.to_string_lossy().into_owned())
            .map_err(|e| format!("reading the current directory: {e}"))
    })
}

fn plan_in(
    family: &str,
    words: &[&str],
    cwd: &dyn Fn() -> Result<String, String>,
) -> Result<AcpPlan, String> {
    let unsupported = || {
        format!(
            "'{family} {}' is not available over ACP; --via acp carries 'session create' and 'session prompt' only (use --via rest)",
            words.first().copied().unwrap_or("")
        )
    };
    if family != "session" {
        return Err(unsupported());
    }
    let Some((verb, rest)) = words.split_first() else {
        return Err(unsupported());
    };
    let mut positional = Vec::new();
    let mut directory = None;
    let mut text = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--directory" | "--text" => {
                let value = rest
                    .get(i + 1)
                    .ok_or_else(|| format!("{} needs a value", rest[i]))?;
                if rest[i] == "--directory" {
                    directory = Some(*value);
                } else {
                    text = Some(*value);
                }
                i += 2;
                continue;
            }
            flag if flag.starts_with("--") => {
                return Err(format!(
                    "'{flag}' is not available for 'session {verb}' over ACP (use --via rest)"
                ));
            }
            word => positional.push(word),
        }
        i += 1;
    }
    let cwd = match directory {
        Some(d) if d.starts_with('/') => d.to_string(),
        Some(d) => return Err(format!("--directory must be an absolute path, not '{d}'")),
        None => cwd()?,
    };
    match *verb {
        "create" => {
            if text.is_some() || !positional.is_empty() {
                return Err("'session create' over ACP takes only --directory".to_string());
            }
            Ok(AcpPlan::Create { cwd })
        }
        "prompt" => {
            let &[id] = positional.as_slice() else {
                return Err("'session prompt' takes one session id".to_string());
            };
            let text = text.ok_or("'session prompt' needs --text")?;
            Ok(AcpPlan::Prompt {
                session_id: check_id("session id", id)?.to_string(),
                cwd,
                text: text.to_string(),
            })
        }
        _ => Err(unsupported()),
    }
}

/// The `--dry-run` rendering: the child and the method sequence, never
/// the prompt text.
pub fn describe(program: &str, plan: &AcpPlan) -> String {
    match plan {
        AcpPlan::Create { cwd } => format!(
            "ACP {program} acp\ninitialize (protocol {PROTOCOL_VERSION})\nsession/new cwd={cwd}"
        ),
        AcpPlan::Prompt {
            session_id,
            cwd,
            text,
        } => format!(
            "ACP {program} acp\ninitialize (protocol {PROTOCOL_VERSION})\nsession/load {session_id} cwd={cwd}\nsession/prompt {session_id} text: {} bytes",
            text.len()
        ),
    }
}

/// The client's `initialize` parameters: no file-system or terminal
/// capability, so the agent cannot ask fleet to touch files or run
/// commands.
pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false
        },
        "clientInfo": { "name": "fleet", "version": env!("CARGO_PKG_VERSION") }
    })
}

/// What fleet answers to a request the agent sends it.
pub fn answer_agent_request(method: &str) -> Result<Value, (i64, String)> {
    match method {
        "session/request_permission" => Ok(json!({ "outcome": { "outcome": "cancelled" } })),
        other => Err((-32601, format!("fleet does not serve '{other}'"))),
    }
}

/// One JSON-RPC connection to an ACP agent over line-delimited streams.
pub struct Connection<R: BufRead, W: Write> {
    reader: R,
    writer: W,
    next_id: u64,
}

impl<R: BufRead, W: Write> Connection<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            next_id: 1,
        }
    }

    fn write(&mut self, message: &Value) -> Result<(), String> {
        let mut line = message.to_string();
        line.push('\n');
        self.writer
            .write_all(line.as_bytes())
            .and_then(|_| self.writer.flush())
            .map_err(|e| format!("writing to the ACP agent: {e}"))
    }

    /// Send one request and wait for its response. Notifications that
    /// arrive meanwhile go to `on_update`; requests from the agent are
    /// answered by [`answer_agent_request`] and reported to `on_declined`.
    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        on_update: &mut dyn FnMut(&Value),
        on_declined: &mut dyn FnMut(&str),
    ) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            let mut line = String::new();
            let n = self
                .reader
                .read_line(&mut line)
                .map_err(|e| format!("reading from the ACP agent: {e}"))?;
            if n == 0 {
                return Err(format!(
                    "the ACP agent closed its output before answering {method}"
                ));
            }
            if line.trim().is_empty() {
                continue;
            }
            let message: Value = serde_json::from_str(&line)
                .map_err(|e| format!("the ACP agent wrote a line that is not JSON-RPC: {e}"))?;
            let incoming_method = message.get("method").and_then(Value::as_str);
            match (incoming_method, message.get("id")) {
                (Some(m), Some(agent_id)) => {
                    let reply = match answer_agent_request(m) {
                        Ok(result) => {
                            on_declined(m);
                            json!({ "jsonrpc": "2.0", "id": agent_id, "result": result })
                        }
                        Err((code, text)) => {
                            on_declined(m);
                            json!({ "jsonrpc": "2.0", "id": agent_id, "error": { "code": code, "message": text } })
                        }
                    };
                    self.write(&reply)?;
                }
                (Some(_), None) => on_update(&message),
                (None, Some(got)) if got.as_u64() == Some(id) => {
                    if let Some(error) = message.get("error") {
                        let text = error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("no message");
                        let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
                        return Err(format!("{method} failed: {text} (code {code})"));
                    }
                    return Ok(message.get("result").cloned().unwrap_or(Value::Null));
                }
                _ => {
                    return Err(format!(
                        "the ACP agent sent an unexpected message while fleet waited for {method}"
                    ));
                }
            }
        }
    }
}

/// Run the plan against a connection. Prints one JSON line per
/// `session/update` of the prompt turn and the final result last.
/// Updates replayed by `session/load` are history, not output.
pub fn drive<R: BufRead, W: Write>(
    conn: &mut Connection<R, W>,
    plan: &AcpPlan,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), String> {
    let mut declined = |method: &str| {
        let _ = writeln!(
            err,
            "fleet opencode: declined the ACP agent's {method} request"
        );
    };
    let init = conn.request(
        "initialize",
        initialize_params(),
        &mut |_| {},
        &mut declined,
    )?;
    let version = init.get("protocolVersion").and_then(Value::as_u64);
    if version != Some(PROTOCOL_VERSION) {
        return Err(format!(
            "the ACP agent speaks protocol {}, fleet speaks {PROTOCOL_VERSION}",
            version.map_or("(none)".to_string(), |v| v.to_string())
        ));
    }
    let print = |out: &mut dyn Write, value: &Value| {
        writeln!(out, "{value}").map_err(|e| format!("writing output: {e}"))
    };
    match plan {
        AcpPlan::Create { cwd } => {
            let result = conn.request(
                "session/new",
                json!({ "cwd": cwd, "mcpServers": [] }),
                &mut |_| {},
                &mut declined,
            )?;
            print(out, &result)
        }
        AcpPlan::Prompt {
            session_id,
            cwd,
            text,
        } => {
            let can_load = init
                .pointer("/agentCapabilities/loadSession")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !can_load {
                return Err(
                    "the ACP agent cannot load an existing session (agentCapabilities.loadSession is not true); use --via rest"
                        .to_string(),
                );
            }
            conn.request(
                "session/load",
                json!({ "sessionId": session_id, "cwd": cwd, "mcpServers": [] }),
                &mut |_| {},
                &mut declined,
            )?;
            let mut failed = None;
            let result = conn.request(
                "session/prompt",
                json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] }),
                &mut |update| {
                    if failed.is_none()
                        && let Err(e) = print(out, update)
                    {
                        failed = Some(e);
                    }
                },
                &mut declined,
            )?;
            if let Some(e) = failed {
                return Err(e);
            }
            print(out, &result)
        }
    }
}

/// Start `PROGRAM acp`, drive the plan, and stop the child.
pub fn run(program: &str, plan: &AcpPlan) -> Result<i32, String> {
    let mut child: Child = Command::new(program)
        .arg("acp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("starting '{program} acp': {e}"))?;
    let stdin: ChildStdin = child.stdin.take().ok_or("the ACP child has no stdin")?;
    let stdout: ChildStdout = child.stdout.take().ok_or("the ACP child has no stdout")?;
    let mut conn = Connection::new(BufReader::new(stdout), stdin);
    let stdout_handle = std::io::stdout();
    let stderr_handle = std::io::stderr();
    let outcome = drive(
        &mut conn,
        plan,
        &mut stdout_handle.lock(),
        &mut stderr_handle.lock(),
    );
    drop(conn);
    let _ = child.kill();
    let _ = child.wait();
    match outcome {
        Ok(()) => Ok(EXIT_OK),
        Err(e) => {
            eprintln!("fleet opencode: {e}");
            Ok(EXIT_FAILED)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn fixed_cwd() -> Result<String, String> {
        Ok("/work".to_string())
    }

    #[test]
    fn only_create_and_prompt_map_onto_acp() {
        assert_eq!(
            plan_in("session", &["create"], &fixed_cwd).unwrap(),
            AcpPlan::Create {
                cwd: "/work".into()
            }
        );
        assert_eq!(
            plan_in("session", &["create", "--directory", "/d"], &fixed_cwd).unwrap(),
            AcpPlan::Create { cwd: "/d".into() }
        );
        assert_eq!(
            plan_in("session", &["prompt", "ses_1", "--text", "hi"], &fixed_cwd).unwrap(),
            AcpPlan::Prompt {
                session_id: "ses_1".into(),
                cwd: "/work".into(),
                text: "hi".into()
            }
        );
        for (family, words, needle) in [
            ("session", &["list"][..], "not available over ACP"),
            ("session", &["get", "s"][..], "not available over ACP"),
            ("model", &["list"][..], "not available over ACP"),
            (
                "session",
                &["create", "--title", "t"][..],
                "'--title' is not available",
            ),
            (
                "session",
                &["prompt", "s", "--text", "x", "--no-resume"][..],
                "'--no-resume' is not available",
            ),
            ("session", &["prompt", "s"][..], "needs --text"),
            (
                "session",
                &["prompt", "--text", "x"][..],
                "takes one session id",
            ),
            (
                "session",
                &["prompt", "a/b", "--text", "x"][..],
                "session id must be",
            ),
            (
                "session",
                &["create", "--directory", "rel"][..],
                "absolute path",
            ),
        ] {
            let err = plan_in(family, words, &fixed_cwd).unwrap_err();
            assert!(err.contains(needle), "{words:?}: {err}");
        }
    }

    #[test]
    fn dry_run_never_shows_the_prompt_text() {
        let plan = AcpPlan::Prompt {
            session_id: "ses_1".into(),
            cwd: "/w".into(),
            text: "secret words".into(),
        };
        let text = describe("opencode", &plan);
        assert!(
            text.contains("session/prompt ses_1 text: 12 bytes"),
            "{text}"
        );
        assert!(!text.contains("secret"), "{text}");
    }

    fn lines(messages: &[Value]) -> Cursor<Vec<u8>> {
        let mut buf = Vec::new();
        for m in messages {
            buf.extend_from_slice(m.to_string().as_bytes());
            buf.push(b'\n');
        }
        Cursor::new(buf)
    }

    fn sent(writer: &[u8]) -> Vec<Value> {
        String::from_utf8_lossy(writer)
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn create_initializes_then_opens_a_session() {
        let agent = lines(&[
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}),
            json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":"ses_new"}}),
        ]);
        let mut written = Vec::new();
        let mut conn = Connection::new(agent, &mut written);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        drive(
            &mut conn,
            &AcpPlan::Create { cwd: "/w".into() },
            &mut out,
            &mut err,
        )
        .unwrap();
        drop(conn);
        let sent = sent(&written);
        assert_eq!(sent[0]["method"], "initialize");
        assert_eq!(sent[0]["params"]["clientCapabilities"]["terminal"], false);
        assert_eq!(
            sent[0]["params"]["clientCapabilities"]["fs"]["writeTextFile"],
            false
        );
        assert_eq!(sent[1]["method"], "session/new");
        assert_eq!(sent[1]["params"], json!({"cwd": "/w", "mcpServers": []}));
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"sessionId\":\"ses_new\"}\n"
        );
    }

    #[test]
    fn prompt_streams_updates_declines_permission_and_hides_replay() {
        let agent = lines(&[
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"user_message_chunk"}}}),
            json!({"jsonrpc":"2.0","id":2,"result":null}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"agent_message_chunk"}}}),
            json!({"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"sessionId":"ses_1"}}),
            json!({"jsonrpc":"2.0","id":"fs-1","method":"fs/write_text_file","params":{}}),
            json!({"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}),
        ]);
        let mut written = Vec::new();
        let mut conn = Connection::new(agent, &mut written);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let plan = AcpPlan::Prompt {
            session_id: "ses_1".into(),
            cwd: "/w".into(),
            text: "hello".into(),
        };
        drive(&mut conn, &plan, &mut out, &mut err).unwrap();
        drop(conn);
        let sent = sent(&written);
        let methods: Vec<_> = sent
            .iter()
            .map(|m| m.get("method").and_then(Value::as_str).unwrap_or("(reply)"))
            .collect();
        assert_eq!(
            methods,
            [
                "initialize",
                "session/load",
                "session/prompt",
                "(reply)",
                "(reply)"
            ]
        );
        assert_eq!(
            sent[2]["params"]["prompt"],
            json!([{"type": "text", "text": "hello"}])
        );
        assert_eq!(sent[3]["id"], "perm-1");
        assert_eq!(sent[3]["result"]["outcome"]["outcome"], "cancelled");
        assert_eq!(sent[4]["id"], "fs-1");
        assert_eq!(sent[4]["error"]["code"], -32601);
        let out = String::from_utf8(out).unwrap();
        let printed: Vec<&str> = out.lines().collect();
        assert_eq!(printed.len(), 2, "{out}");
        assert!(printed[0].contains("agent_message_chunk"), "{out}");
        assert!(
            !out.contains("user_message_chunk"),
            "replayed history is not output: {out}"
        );
        assert_eq!(printed[1], "{\"stopReason\":\"end_turn\"}");
        let err = String::from_utf8(err).unwrap();
        assert!(
            err.contains("declined the ACP agent's session/request_permission"),
            "{err}"
        );
    }

    #[test]
    fn refusals_from_the_agent_side() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let plan = AcpPlan::Prompt {
            session_id: "ses_1".into(),
            cwd: "/w".into(),
            text: "x".into(),
        };
        let agent = lines(&[
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}),
        ]);
        let mut written = Vec::new();
        let e = drive(
            &mut Connection::new(agent, &mut written),
            &plan,
            &mut out,
            &mut err,
        )
        .unwrap_err();
        assert!(e.contains("cannot load an existing session"), "{e}");

        let agent = lines(&[json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":2}})]);
        let e = drive(
            &mut Connection::new(agent, Vec::new()),
            &plan,
            &mut out,
            &mut err,
        )
        .unwrap_err();
        assert!(e.contains("speaks protocol 2"), "{e}");

        let agent =
            lines(&[json!({"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"boom"}})]);
        let e = drive(
            &mut Connection::new(agent, Vec::new()),
            &plan,
            &mut out,
            &mut err,
        )
        .unwrap_err();
        assert!(e.contains("initialize failed: boom (code -32603)"), "{e}");

        let agent = Cursor::new(b"not json\n".to_vec());
        let e = drive(
            &mut Connection::new(agent, Vec::new()),
            &plan,
            &mut out,
            &mut err,
        )
        .unwrap_err();
        assert!(e.contains("not JSON-RPC"), "{e}");

        let agent = Cursor::new(Vec::new());
        let e = drive(
            &mut Connection::new(agent, Vec::new()),
            &plan,
            &mut out,
            &mut err,
        )
        .unwrap_err();
        assert!(
            e.contains("closed its output before answering initialize"),
            "{e}"
        );
    }
}
