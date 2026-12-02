//! `fleet mcp serve --standalone` — design #10405 D1, slice S1.
//!
//! Fleet itself as a basic MCP server over stdio (newline-delimited
//! JSON-RPC 2.0). The tool list is generated from the registry: one
//! tool per command of every domain this invocation can use (the
//! compiled set, narrowed by the invocation name's profile and by
//! config-disabled domains), named `fleet_<domain>_<verb>` with hyphens
//! folded to underscores. A domain the build cannot run is never
//! listed, so the server cannot advertise what this build cannot do.
//!
//! A call runs the same binary under the same invocation name as a
//! child process (`fleet <domain> <verb> <args…>`, stdin closed) and
//! returns its stdout and stderr as text, with `isError` set on a
//! non-zero exit. There is no exec runtime and no provider changes at
//! runtime (D1 "What it does not do").
//!
//! Not in this slice: the default mode that registers into mcpx (it
//! refuses and names `--standalone`; there is no silent fallback),
//! `--attach-id` / `--attach-mcpx` and the refresh triggers (S2), and
//! the HTTP transport. The server already declares
//! `tools.listChanged: true` (D2); S1's list never changes, so it never
//! sends the notification.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::process::{Command, Stdio};

use fleet_registry::Domain;
use serde_json::{Value, json};

const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
const EXIT_UNAVAILABLE: i32 = 69;

/// Protocol revisions this server speaks. A client asking for one of
/// them gets it back; anything else gets the newest.
const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

pub const USAGE: &str = "\
fleet mcp serve --standalone — fleet as an MCP server over stdio (design #10405, slice S1)

Usage: fleet mcp serve --standalone

Speaks newline-delimited JSON-RPC 2.0 (MCP) on stdin/stdout. Tools are
generated from this invocation's effective domain set, one per command,
named fleet_<domain>_<verb>; each takes {\"args\": [string, ...]} and runs
`fleet <domain> <verb> <args...>` with stdin closed.

The default mode (registering into mcpx and forwarding) is a later slice:
`fleet mcp serve` without --standalone refuses (exit 69) rather than
falling back silently.";

/// One generated tool: its MCP name and the argv prefix it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// `[domain]` or `[domain, verb]`.
    pub argv: Vec<String>,
}

/// The tool name for a domain command: `fleet_<domain>[_<verb>]`, with
/// hyphens folded to underscores.
pub fn tool_name(domain: &str, verb: Option<&str>) -> String {
    let mut name = format!("fleet_{domain}");
    if let Some(verb) = verb {
        name.push('_');
        name.push_str(verb);
    }
    name.replace('-', "_")
}

/// Tools for the given (usable) domains. The mcp domain itself is
/// never listed: a server that can start servers is not a tool.
pub fn tools_for<'a>(domains: impl IntoIterator<Item = &'a Domain>) -> Vec<Tool> {
    let mut tools = Vec::new();
    for d in domains {
        if d.name == "mcp" {
            continue;
        }
        if d.subcommands.is_empty() {
            tools.push(Tool {
                name: tool_name(d.name, None),
                description: format!("fleet {}: {}", d.name, d.summary),
                argv: vec![d.name.to_string()],
            });
            continue;
        }
        for verb in d.subcommands {
            tools.push(Tool {
                name: tool_name(d.name, Some(verb)),
                description: format!(
                    "Runs `fleet {} {verb} <args...>`. Domain: {}",
                    d.name, d.summary
                ),
                argv: vec![d.name.to_string(), verb.to_string()],
            });
        }
    }
    tools
}

/// Entry point for `fleet mcp …`.
pub fn run(args: &[String], tools: Vec<Tool>, invoked_as: &str) -> i32 {
    let mut rest = args.iter().map(String::as_str);
    match rest.next() {
        Some("serve") => {}
        Some("-h") | Some("--help") | Some("help") | None => {
            println!("{USAGE}");
            return EXIT_OK;
        }
        Some(other) => {
            eprintln!("error: 'fleet mcp' has one command, serve; got '{other}'");
            eprintln!();
            eprintln!("{USAGE}");
            return EXIT_USAGE;
        }
    }
    let mut standalone = false;
    for arg in rest {
        match arg {
            "--standalone" => standalone = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return EXIT_OK;
            }
            other => {
                eprintln!("error: unexpected argument '{other}' for 'fleet mcp serve'");
                eprintln!();
                eprintln!("{USAGE}");
                return EXIT_USAGE;
            }
        }
    }
    if !standalone {
        eprintln!(
            "fleet mcp serve: the default mode registers fleet into mcpx and forwards, \
             and that mode is not built yet (design #10405 slice S2), so no mcpx is \
             reachable from here; there is no silent fallback. Run \
             `fleet mcp serve --standalone` for fleet's own stdio MCP server."
        );
        return EXIT_UNAVAILABLE;
    }
    let child_name = invoked_as.to_string();
    serve(tools, move |argv: &[String]| run_child(&child_name, argv))
}

/// What one tool call produced.
pub struct CallOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn run_child(invoked_as: &str, argv: &[String]) -> Result<CallOutput, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate fleet: {e}"))?;
    let mut command = Command::new(exe);
    // Same invocation name, so a profile ceiling (fleet-serve, …)
    // narrows the child exactly as it narrowed this server.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.arg0(invoked_as);
    }
    let output = command
        .args(argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("cannot run fleet: {e}"))?;
    Ok(CallOutput {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// The stdio loop: one JSON-RPC message per line in, one response per
/// request out. Ends cleanly at end of input.
fn serve(tools: Vec<Tool>, runner: impl Fn(&[String]) -> Result<CallOutput, String>) -> i32 {
    let server = Server::new(tools);
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(e) => {
                eprintln!("fleet mcp serve: reading stdin: {e}");
                return 1;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = server.handle_line(&line, &runner) {
            let mut out = stdout.lock();
            let written = serde_json::to_writer(&mut out, &response)
                .map_err(std::io::Error::other)
                .and_then(|()| out.write_all(b"\n"))
                .and_then(|()| out.flush());
            if written.is_err() {
                // The client went away; nothing left to answer.
                return EXIT_OK;
            }
        }
    }
    EXIT_OK
}

pub struct Server {
    tools: Vec<Tool>,
    by_name: BTreeMap<String, usize>,
}

impl Server {
    pub fn new(tools: Vec<Tool>) -> Server {
        let by_name = tools
            .iter()
            .enumerate()
            .map(|(i, t)| (t.name.clone(), i))
            .collect();
        Server { tools, by_name }
    }

    /// Answer one line. `None` for notifications (and responses a
    /// client sends us), which get no reply.
    pub fn handle_line(
        &self,
        line: &str,
        runner: &impl Fn(&[String]) -> Result<CallOutput, String>,
    ) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        let Some(object) = message.as_object() else {
            return Some(error(
                Value::Null,
                -32600,
                "invalid request: expected one JSON-RPC object per line",
            ));
        };
        let id = object.get("id").cloned();
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            // A response (result/error) from the client: nothing to say.
            return match id {
                Some(_) if object.contains_key("result") || object.contains_key("error") => None,
                Some(id) => Some(error(id, -32600, "invalid request: no method")),
                None => None,
            };
        };
        // Notifications (no id) never get a reply.
        let id = id?;
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        Some(match method {
            "initialize" => success(id, self.initialize(&params)),
            "ping" => success(id, json!({})),
            "tools/list" => success(id, self.list()),
            "tools/call" => match self.call(&params, runner) {
                Ok(result) => success(id, result),
                Err(message) => error(id, -32602, &message),
            },
            other => error(id, -32601, &format!("method not found: {other}")),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let version = asked
            .filter(|v| PROTOCOL_VERSIONS.contains(v))
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": true } },
            "serverInfo": { "name": "fleet", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Each tool runs one fleet command: pass its remaining \
                arguments as {\"args\": [...]}. Pass [\"--help\"] for a command's usage.",
        })
    }

    pub fn list(&self) -> Value {
        let tools: Vec<Value> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "args": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": format!(
                                    "Arguments after `fleet {}`.", t.argv.join(" ")
                                ),
                            }
                        },
                        "additionalProperties": false,
                    },
                })
            })
            .collect();
        json!({ "tools": tools })
    }

    fn call(
        &self,
        params: &Value,
        runner: &impl Fn(&[String]) -> Result<CallOutput, String>,
    ) -> Result<Value, String> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or("tools/call needs a tool name")?;
        let tool = self
            .by_name
            .get(name)
            .map(|&i| &self.tools[i])
            .ok_or_else(|| format!("unknown tool: {name}"))?;
        let mut argv = tool.argv.clone();
        match params.get("arguments").and_then(|a| a.get("args")) {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                for item in items {
                    let arg = item
                        .as_str()
                        .ok_or_else(|| format!("{name}: every entry of args must be a string"))?;
                    argv.push(arg.to_string());
                }
            }
            Some(_) => return Err(format!("{name}: args must be an array of strings")),
        }
        Ok(match runner(&argv) {
            Ok(out) => {
                let mut content = Vec::new();
                if !out.stdout.is_empty() {
                    content.push(json!({ "type": "text", "text": out.stdout }));
                }
                if !out.stderr.is_empty() {
                    content.push(
                        json!({ "type": "text", "text": format!("stderr:\n{}", out.stderr) }),
                    );
                }
                if out.code != 0 {
                    content.push(
                        json!({ "type": "text", "text": format!("exit status: {}", out.code) }),
                    );
                }
                if content.is_empty() {
                    content.push(json!({ "type": "text", "text": "" }));
                }
                json!({ "content": content, "isError": out.code != 0 })
            }
            Err(message) => json!({
                "content": [{ "type": "text", "text": message }],
                "isError": true,
            }),
        })
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn domain(name: &'static str, subcommands: &'static [&'static str]) -> Domain {
        Domain {
            name,
            summary: "s",
            capabilities: &[],
            primary: fleet_registry::Capability::ProxyConnect,
            aliases: &[],
            subcommands,
        }
    }

    fn echo(argv: &[String]) -> Result<CallOutput, String> {
        Ok(CallOutput {
            code: if argv.iter().any(|a| a == "fail") {
                3
            } else {
                0
            },
            stdout: argv.join(" "),
            stderr: String::new(),
        })
    }

    fn server() -> Server {
        let domains = [
            domain("dispatch-test", &["scan", "submit"]),
            domain("host", &[]),
            domain("mcp", &["serve"]),
        ];
        Server::new(tools_for(domains.iter()))
    }

    #[test]
    fn names_fold_hyphens_and_skip_the_mcp_domain() {
        let names: Vec<_> = server().tools.iter().map(|t| t.name.clone()).collect();
        assert_eq!(
            names,
            [
                "fleet_dispatch_test_scan",
                "fleet_dispatch_test_submit",
                "fleet_host"
            ]
        );
    }

    #[test]
    fn initialize_declares_list_changed_and_echoes_a_known_version() {
        let reply = server()
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(
            reply["result"]["capabilities"]["tools"]["listChanged"],
            true
        );
        let reply = server()
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_reply_and_unknown_methods_are_32601() {
        let s = server();
        assert!(
            s.handle_line(
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                &echo
            )
            .is_none()
        );
        let reply = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":"x","method":"resources/list"}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(reply["error"]["code"], -32601);
        assert_eq!(reply["id"], "x");
        let reply = s.handle_line("not json", &echo).unwrap();
        assert_eq!(reply["error"]["code"], -32700);
    }

    #[test]
    fn call_runs_the_command_and_marks_failures() {
        let s = server();
        let ok = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"fleet_dispatch_test_scan","arguments":{"args":["--json"]}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(ok["result"]["isError"], false);
        assert_eq!(
            ok["result"]["content"][0]["text"],
            "dispatch-test scan --json"
        );
        let bad = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"fleet_host","arguments":{"args":["fail"]}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        let unknown = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"fleet_mcp_serve"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
        let typed = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"fleet_host","arguments":{"args":[1]}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(typed["error"]["code"], -32602);
    }
}
