//! `fleet mcp serve` through the real binary (design #10405, slice S1).
#![cfg(feature = "mcp-serve")]

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// Resolves the `fleet` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_fleet` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn fleet_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_fleet")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_fleet")))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-mcp-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fleet(dir: &Path) -> Command {
    let mut command = Command::new(fleet_bin());
    command
        .current_dir(dir)
        .env("HOME", dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("FLEET_INVOCATION_LEDGER", dir.join("ledger.jsonl"))
        .env("FLEET_SESSION_ID", "ses_mcpservetest")
        .env_remove("OPENCODE_SESSION_ID");
    command
}

/// The tool names the registry's effective set predicts for this
/// build: one per command of every available domain but mcp itself.
fn expected_tools(dir: &Path) -> BTreeSet<String> {
    let output = fleet(dir).arg("capabilities").output().unwrap();
    assert!(output.status.success(), "fleet capabilities failed");
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut names = BTreeSet::new();
    for entry in doc["domains"].as_array().unwrap() {
        if entry["available"] != true || entry["name"] == "mcp" {
            continue;
        }
        let d = fleet_registry::domain(entry["name"].as_str().unwrap()).unwrap();
        if d.subcommands.is_empty() {
            names.insert(format!("fleet_{}", d.name).replace('-', "_"));
        }
        for verb in d.subcommands {
            names.insert(format!("fleet_{}_{verb}", d.name).replace('-', "_"));
        }
    }
    names
}

#[test]
fn standalone_mcp_lists_only_effective_set() {
    let dir = scratch("list");
    let expected = expected_tools(&dir);
    assert!(!expected.is_empty());

    let mut child = fleet(&dir)
        .args(["mcp", "serve", "--standalone"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut ask = |line: &str| -> Value {
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap()
    };

    let init = ask(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
    );
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["capabilities"]["tools"]["listChanged"], true);
    assert_eq!(init["result"]["serverInfo"]["name"], "fleet");

    // A notification gets no reply: the next line answers the ping.
    let pong = ask(
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}",
    );
    assert_eq!(pong["id"], 2);

    let list = ask(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#);
    let listed: Vec<String> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    let unique: BTreeSet<String> = listed.iter().cloned().collect();
    assert_eq!(
        unique.len(),
        listed.len(),
        "duplicate tool names: {listed:?}"
    );
    assert_eq!(unique, expected);
    assert!(!unique.iter().any(|n| n.starts_with("fleet_mcp_")));

    // A call round-trips through the same binary: `fleet kv get` with
    // no key is kv's own usage error (exit 2), before any store access.
    let call = ask(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"fleet_kv_get","arguments":{"args":[]}}}"#,
    );
    assert_eq!(call["id"], 4);
    assert_eq!(call["result"]["isError"], true, "{call}");
    let text = call["result"]["content"].to_string();
    assert!(text.contains("exit status: 2"), "{call}");

    let unknown = ask(
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"fleet_mcp_serve"}}"#,
    );
    assert_eq!(unknown["error"]["code"], -32602);

    drop(stdin);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "server exit at end of input: {status}");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "server did not exit at end of input"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn default_mode_without_mcpx_names_standalone() {
    let dir = scratch("default");
    // stdin stays open: a started server would block, so a prompt exit
    // shows no server was started.
    // No mcpx on PATH, so the default mode cannot reach one.
    let empty = dir.join("no-bin");
    fs::create_dir_all(&empty).unwrap();
    let mut child = fleet(&dir)
        .args(["mcp", "serve"])
        .env("PATH", &empty)
        .env_remove("FLEET_MCPX_ENDPOINT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "default mode started a server");
        std::thread::sleep(Duration::from_millis(50));
    };
    let output = child.wait_with_output().unwrap();
    assert!(!status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--standalone"), "stderr: {stderr}");
    assert!(output.stdout.is_empty(), "no protocol output expected");
}

#[test]
fn serve_profile_narrows_the_mcp_domain_out() {
    use std::os::unix::process::CommandExt;
    let dir = scratch("profile");
    let output = fleet(&dir)
        .arg0("fleet-serve")
        .args(["mcp", "serve", "--standalone"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(69));
}

// ---- S2: start-time attach, refresh, list_changed relay ----

/// A fake upstream MCP server in POSIX sh. Its tools/list answers go
/// [a], then [a, b] from the second list on; after the first and
/// second list it announces `tools/list_changed`. So it sends two
/// notifications and only one of them is a real change.
const FAKE_UPSTREAM: &str = r#"
n=0
while read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  [ -n "$id" ] || continue
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"fake","version":"0"}}}\n' "$id"
      ;;
    *'"method":"tools/list"'*)
      n=$((n + 1))
      if [ "$n" -eq 1 ]; then
        tools='{"name":"a","inputSchema":{"type":"object"}}'
      else
        tools='{"name":"a","inputSchema":{"type":"object"}},{"name":"b","inputSchema":{"type":"object"}}'
      fi
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[%s]}}\n' "$id" "$tools"
      if [ "$n" -le 2 ]; then
        printf '{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}\n'
      fi
      ;;
    *'"method":"tools/call"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"fake ran"}]}}\n' "$id"
      ;;
    *)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"no"}}\n' "$id"
      ;;
  esac
done
"#;

/// A running `fleet mcp serve --standalone` with its output read on a
/// thread, so a test can wait with a deadline and count notifications.
struct Session {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    lines: std::sync::mpsc::Receiver<Value>,
    notifications: usize,
}

impl Session {
    fn start(dir: &Path, extra: &[&str]) -> Session {
        let script = dir.join("fake-upstream.sh");
        fs::write(&script, FAKE_UPSTREAM).unwrap();
        let endpoint = format!(
            "sh '{}'",
            script.display().to_string().replace('\'', "'\\''")
        );
        Session::start_endpoint(dir, &endpoint, extra)
    }

    fn start_endpoint(dir: &Path, endpoint: &str, extra: &[&str]) -> Session {
        let mut child = fleet(dir)
            .args(["mcp", "serve", "--standalone", "--attach-mcpx", endpoint])
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let value: Value = serde_json::from_str(&line).unwrap();
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        Session {
            child,
            stdin,
            lines,
            notifications: 0,
        }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// The next message that is not a list_changed notification;
    /// notifications seen on the way are counted.
    fn reply(&mut self) -> Value {
        loop {
            let value = self
                .lines
                .recv_timeout(Duration::from_secs(20))
                .expect("server answered in time");
            if value["method"] == "notifications/tools/list_changed" {
                self.notifications += 1;
                continue;
            }
            return value;
        }
    }

    /// Count notifications that arrive within `quiet`.
    fn drain(&mut self, quiet: Duration) {
        let deadline = Instant::now() + quiet;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.lines.recv_timeout(left) {
                Ok(value) => {
                    assert_eq!(
                        value["method"], "notifications/tools/list_changed",
                        "unexpected message: {value}"
                    );
                    self.notifications += 1;
                }
                Err(_) => break,
            }
        }
    }

    fn handshake(&mut self) {
        self.send(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
        );
        assert_eq!(self.reply()["id"], 1);
        self.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    }

    fn tool_names(&mut self, id: u64) -> BTreeSet<String> {
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/list"}}"#
        ));
        let list = self.reply();
        assert_eq!(list["id"], id);
        list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    fn finish(mut self) {
        drop(self.stdin);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "server exit at end of input: {status}");
                return;
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!("server did not exit at end of input");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn upstream_list_changed_relays_once() {
    let dir = scratch("relay");
    let mut session = Session::start(&dir, &[]);
    session.handshake();
    // The upstream sends two list_changed notifications; only the first
    // changes the merged list, so the client is told exactly once.
    session.drain(Duration::from_secs(3));
    assert_eq!(
        session.notifications, 1,
        "one real change, one notification"
    );

    let names = session.tool_names(2);
    assert!(names.contains("mcpx_a"), "{names:?}");
    assert!(names.contains("mcpx_b"), "{names:?}");
    assert!(names.contains("fleet_mcp_refresh"), "{names:?}");
    assert!(names.contains("fleet_kv_get"), "{names:?}");

    session.send(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mcpx_b","arguments":{}}}"#,
    );
    let call = session.reply();
    assert_eq!(call["id"], 3);
    assert_eq!(call["result"]["content"][0]["text"], "fake ran", "{call}");

    // A refresh with nothing new announces nothing.
    session.send(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"fleet_mcp_refresh","arguments":{}}}"#,
    );
    let refresh = session.reply();
    assert_eq!(refresh["id"], 4);
    let text = refresh["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("list unchanged"), "{text}");
    session.drain(Duration::from_millis(500));
    assert_eq!(session.notifications, 1);
    session.finish();
}

/// What the fake HTTP upstream saw.
#[cfg(feature = "mcp-http")]
#[derive(Default)]
struct HttpSeen {
    /// Messages after `initialize` that came without the session id.
    without_session: usize,
    /// The session was ended with DELETE.
    deleted: bool,
}

/// The same fake upstream as [`FAKE_UPSTREAM`], over MCP Streamable
/// HTTP on a loopback port: `initialize` hands out session `s-1`,
/// `tools/list` answers as an SSE stream that carries the
/// `list_changed` notification before the response, and `tools/call`
/// answers as plain JSON. Each connection serves one request.
#[cfg(feature = "mcp-http")]
fn fake_http_upstream() -> (String, std::sync::Arc<std::sync::Mutex<HttpSeen>>) {
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(HttpSeen::default()));
    let record = Arc::clone(&seen);
    std::thread::spawn(move || {
        let mut lists = 0;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                continue;
            }
            let mut length = 0;
            let mut session = None;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let header = header.trim_end();
                if header.is_empty() {
                    break;
                }
                let (name, value) = header.split_once(':').unwrap();
                match name.to_ascii_lowercase().as_str() {
                    "content-length" => length = value.trim().parse().unwrap(),
                    "mcp-session-id" => session = Some(value.trim().to_string()),
                    _ => {}
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let respond = |stream: &mut std::net::TcpStream,
                           status: &str,
                           kind: &str,
                           extra: &str,
                           body: &str| {
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            };
            if request_line.starts_with("DELETE") {
                record.lock().unwrap().deleted = session.as_deref() == Some("s-1");
                respond(&mut stream, "200 OK", "text/plain", "", "");
                continue;
            }
            let message: Value = serde_json::from_slice(&body).unwrap();
            let method = message["method"].as_str().unwrap_or_default().to_string();
            if method != "initialize" && session.as_deref() != Some("s-1") {
                record.lock().unwrap().without_session += 1;
                respond(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain",
                    "",
                    "no session",
                );
                continue;
            }
            let id = message["id"].clone();
            match method.as_str() {
                "initialize" => respond(
                    &mut stream,
                    "200 OK",
                    "application/json",
                    "Mcp-Session-Id: s-1\r\n",
                    &serde_json::json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"fake-http","version":"0"}}}).to_string(),
                ),
                "notifications/initialized" => respond(&mut stream, "202 Accepted", "text/plain", "", ""),
                "tools/list" => {
                    lists += 1;
                    let mut tools = vec![serde_json::json!({"name":"a","inputSchema":{"type":"object"}})];
                    if lists > 1 {
                        tools.push(serde_json::json!({"name":"b","inputSchema":{"type":"object"}}));
                    }
                    let mut events = String::new();
                    if lists <= 2 {
                        events.push_str("event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n");
                    }
                    events.push_str(&format!(
                        "event: message\ndata: {}\n\n",
                        serde_json::json!({"jsonrpc":"2.0","id":id,"result":{"tools":tools}})
                    ));
                    respond(&mut stream, "200 OK", "text/event-stream", "", &events);
                }
                "tools/call" => respond(
                    &mut stream,
                    "200 OK",
                    "application/json",
                    "",
                    &serde_json::json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":"fake ran over http"}]}}).to_string(),
                ),
                _ => respond(
                    &mut stream,
                    "200 OK",
                    "application/json",
                    "",
                    &serde_json::json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"no"}}).to_string(),
                ),
            }
        }
    });
    (url, seen)
}

#[cfg(feature = "mcp-http")]
#[test]
fn http_upstream_attaches_relays_once_and_ends_its_session() {
    let dir = scratch("http");
    let (url, seen) = fake_http_upstream();
    let mut session = Session::start_endpoint(&dir, &url, &[]);
    session.handshake();
    // Two list_changed notifications arrive inside tools/list replies;
    // only the first changes the merged list.
    session.drain(Duration::from_secs(3));
    assert_eq!(
        session.notifications, 1,
        "one real change, one notification"
    );

    let names = session.tool_names(2);
    assert!(names.contains("mcpx_a"), "{names:?}");
    assert!(names.contains("mcpx_b"), "{names:?}");

    session.send(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mcpx_b","arguments":{}}}"#,
    );
    let call = session.reply();
    assert_eq!(call["id"], 3);
    assert_eq!(
        call["result"]["content"][0]["text"], "fake ran over http",
        "{call}"
    );
    session.finish();

    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.without_session, 0,
        "every message after initialize carried the session"
    );
    assert!(seen.deleted, "the session was ended with DELETE");
}

#[cfg(feature = "mcp-http")]
#[test]
fn http_upstream_that_refuses_initialize_fails_the_attach() {
    let dir = scratch("http-refused");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                if line == "\r\n" {
                    break;
                }
                line.clear();
            }
            let _ = write!(
                stream,
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
    });
    let output = fleet(&dir)
        .args(["mcp", "serve", "--standalone", "--attach-id", &url])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(69));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot attach id"), "{stderr}");
    assert!(stderr.contains("HTTP 503"), "{stderr}");
}

#[test]
fn refresh_never_attaches_new_provider() {
    let dir = scratch("refresh");
    let mut session = Session::start(&dir, &[]);
    session.handshake();
    let before = session.tool_names(2);
    // A new ID endpoint appears in config after start; refresh re-reads
    // only what was attached at start.
    let config = dir.join("config").join("fleet");
    fs::create_dir_all(&config).unwrap();
    let marker = dir.join("id-attached");
    fs::write(
        config.join("fleet.toml"),
        format!(
            "[id]\nendpoint = \"touch '{}'; exit 1\"\n",
            marker.display()
        ),
    )
    .unwrap();
    session.send(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"fleet_mcp_refresh","arguments":{}}}"#,
    );
    let refresh = session.reply();
    assert_eq!(refresh["id"], 3);
    let text = refresh["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("mcpx:"), "{text}");
    assert!(!text.contains("id:"), "refresh attached a provider: {text}");
    let after = session.tool_names(4);
    let prefixes = |names: &BTreeSet<String>| -> BTreeSet<String> {
        names
            .iter()
            .filter(|n| !n.starts_with("fleet_"))
            .map(|n| n.split('_').next().unwrap().to_string())
            .collect()
    };
    assert_eq!(prefixes(&after), prefixes(&before));
    assert_eq!(prefixes(&after), BTreeSet::from(["mcpx".to_string()]));
    assert!(!marker.exists(), "refresh ran the new provider's endpoint");
    session.finish();
}

#[test]
fn attach_failure_names_the_alias_and_starts_nothing() {
    let dir = scratch("attach-fail");
    let output = fleet(&dir)
        .args(["mcp", "serve", "--standalone", "--attach-id", "exit 3"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(69));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot attach id"), "stderr: {stderr}");
    assert!(output.stdout.is_empty());
}

// ---------------------------------------------------------------------
// The default mode against a stand-in mcpx (design #10393, slice S1).
// The stand-in keeps its server entries in a file and answers the three
// surfaces fleet uses: `--json servers list`, `servers add` and `serve`.

const FAKE_MCPX: &str = r#"#!/bin/sh
state='@STATE@'
[ "$1" = "--json" ] && shift
case "$1" in
servers)
  case "$2" in
  list)
    printf '{"servers":['
    sep=''
    if [ -f "$state/entries" ]; then
      while IFS='|' read -r name command args; do
        printf '%s{"name":"%s","namespace":"%s","command":"%s","args":[' "$sep" "$name" "$name" "$command"
        asep=''
        for a in $args; do printf '%s"%s"' "$asep" "$a"; asep=','; done
        printf ']}'
        sep=','
      done < "$state/entries"
    fi
    printf ']}\n'
    ;;
  add)
    shift 2
    name=''
    replace=no
    while [ $# -gt 0 ] && [ "$1" != "--" ]; do
      case "$1" in
      --scope|--description) shift 2 ;;
      --replace) replace=yes; shift ;;
      *) name=$1; shift ;;
      esac
    done
    shift
    command=$1
    shift
    echo "$name $replace" >> "$state/adds"
    if [ "$replace" = yes ] && [ -f "$state/entries" ]; then
      grep -v "^$name|" "$state/entries" > "$state/entries.new"
      mv "$state/entries.new" "$state/entries"
    fi
    echo "$name|$command|$*" >> "$state/entries"
    echo "added $name"
    ;;
  *) echo "stand-in mcpx: unexpected servers $2" >&2; exit 2 ;;
  esac
  ;;
serve)
  while IFS= read -r line; do
    id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
    case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"stand-in-mcpx","version":"0"}}}\n' "$id" ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"execute","description":"code mode","inputSchema":{"type":"object"}},{"name":"search","description":"find a tool","inputSchema":{"type":"object"}}]}}\n' "$id" ;;
    esac
  done
  ;;
*) echo "stand-in mcpx: unexpected $*" >&2; exit 2 ;;
esac
"#;

/// A scratch dir with the stand-in mcpx installed in `bin/`.
fn with_fake_mcpx(name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch(name);
    let state = dir.join("mcpx-state");
    fs::create_dir_all(&state).unwrap();
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = bin.join("mcpx");
    fs::write(
        &script,
        FAKE_MCPX.replace("@STATE@", state.to_str().unwrap()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// `fleet mcp serve` (default mode) with the stand-in first on PATH.
fn default_mode(dir: &Path) -> Command {
    let path = std::env::var("PATH").unwrap_or_default();
    let mut command = fleet(dir);
    command
        .args(["mcp", "serve"])
        .env("PATH", format!("{}:{path}", dir.join("bin").display()))
        .env_remove("FLEET_MCPX_ENDPOINT")
        .env_remove("MCPX_DAEMON_ENDPOINT");
    command
}

fn entries(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("mcpx-state/entries"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn register_into_mcpx_is_idempotent() {
    let dir = with_fake_mcpx("register");
    for run in 0..2 {
        let output = default_mode(&dir).stdin(Stdio::null()).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "run {run} stderr: {stderr}");
        let expected = if run == 0 {
            "registered fleet in mcpx as `fleet`"
        } else {
            "fleet is registered in mcpx as `fleet` (unchanged)"
        };
        assert!(stderr.contains(expected), "run {run} stderr: {stderr}");
    }
    let listed = entries(&dir);
    assert_eq!(listed.len(), 1, "entries: {listed:?}");
    let exe = fleet_bin();
    assert_eq!(
        listed[0],
        format!("fleet|{}|mcp serve --standalone", exe.display())
    );
    let adds = fs::read_to_string(dir.join("mcpx-state/adds")).unwrap();
    assert_eq!(adds.lines().count(), 1, "adds: {adds}");
}

#[test]
fn registration_takes_hostname_namespace_on_collision() {
    let dir = with_fake_mcpx("collision");
    let foreign = "fleet|/usr/bin/other-tool|serve";
    fs::write(dir.join("mcpx-state/entries"), format!("{foreign}\n")).unwrap();
    let output = default_mode(&dir).stdin(Stdio::null()).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stderr: {stderr}");
    let listed = entries(&dir);
    assert_eq!(listed.len(), 2, "entries: {listed:?}");
    assert_eq!(listed[0], foreign, "the foreign entry is never overwritten");
    let namespace = listed[1].split('|').next().unwrap();
    assert!(
        namespace.starts_with("fleet_") && namespace != "fleet",
        "namespace: {namespace}"
    );
    assert!(
        namespace[6..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$'),
        "namespace is a TypeScript identifier: {namespace}"
    );
    assert!(
        stderr.contains(&format!("registered fleet in mcpx as `{namespace}`")),
        "the receipt names the namespace: {stderr}"
    );
}

#[test]
fn shim_forwards_tools_list_to_mcpx() {
    let dir = with_fake_mcpx("shim");
    let mut child = default_mode(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}},"clientInfo":{{"name":"t","version":"0"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stderr: {stderr}");
    let replies: Vec<Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 2, "replies: {replies:?}");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "stand-in-mcpx");
    let names: Vec<&str> = replies[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    // Exactly the daemon's list: nothing of fleet's own is mixed in.
    assert_eq!(names, ["execute", "search"]);
}
