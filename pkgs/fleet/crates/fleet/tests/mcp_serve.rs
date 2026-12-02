//! `fleet mcp serve` through the real binary (design #10405, slice S1).
#![cfg(feature = "mcp-serve")]

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-mcp-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fleet(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fleet"));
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
    let mut child = fleet(&dir)
        .args(["mcp", "serve"])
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
