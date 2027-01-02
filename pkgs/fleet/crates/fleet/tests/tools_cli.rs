//! `fleet opencode|openchamber|id|mcpx` through the real binary
//! (design #10390 slice S1): the canonical help tree, the endpoint
//! precedence chain end to end, and raw-mode safety refusals. No live
//! service is needed.
#![cfg(feature = "tools")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Resolves the `fleet` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_fleet` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn fleet_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_fleet")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_fleet")))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-tools-cli-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fleet(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(fleet_bin());
    command
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("FLEET_CONFIG", dir.join("fleet.toml"))
        .env("FLEET_INVOCATION_LEDGER", dir.join("ledger.jsonl"))
        .env("FLEET_SESSION_ID", "ses_toolsclitest")
        .env_remove("OPENCODE_SESSION_ID");
    for var in [
        "FLEET_OPENCODE_ENDPOINT",
        "FLEET_OPENCHAMBER_ENDPOINT",
        "FLEET_ID_ENDPOINT",
        "FLEET_MCPX_ENDPOINT",
        "OPENCODE_AUTH_FILE",
        "ID_WORLD_ADMIN_TOKEN",
        "ID_WORLD_CAPABILITY",
        "MCPX_TRANSPORT_BEARER_TOKEN",
    ] {
        command.env_remove(var);
    }
    for (k, v) in envs {
        command.env(k, v);
    }
    command.output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn help_lists_the_canonical_tree() {
    let dir = scratch("help");
    for tool in ["opencode", "openchamber", "mcpx"] {
        let out = fleet(&dir, &[tool, "--help"], &[]);
        assert!(out.status.success(), "{tool}: {}", stderr(&out));
        let text = stdout(&out);
        assert!(text.starts_with(&format!("fleet {tool} — ")), "{text}");
        assert!(text.contains("Commands: endpoint, raw"), "{text}");
    }
    let out = fleet(&dir, &["id", "--help"], &[]);
    assert!(stdout(&out).contains("endpoint, raw"), "{}", stdout(&out));
    let out = fleet(&dir, &["opencode", "raw", "--help"], &[]);
    assert!(out.status.success());
    assert!(stdout(&out).contains("--allow-remote"));
    let root = fleet(&dir, &["--help"], &[]);
    for tool in ["opencode", "openchamber", "mcpx"] {
        assert!(stdout(&root).contains(tool), "root help misses {tool}");
    }
}

fn endpoint_json(
    dir: &Path,
    tool: &str,
    extra: &[&str],
    envs: &[(&str, &str)],
) -> serde_json::Value {
    let mut args = vec![tool, "endpoint", "--json"];
    args.extend_from_slice(extra);
    let out = fleet(dir, &args, envs);
    assert!(out.status.success(), "{}", stderr(&out));
    serde_json::from_str(stdout(&out).trim()).unwrap()
}

#[test]
fn endpoint_precedence_end_to_end() {
    let dir = scratch("precedence");
    let v = endpoint_json(&dir, "opencode", &[], &[]);
    assert_eq!(v["endpoint"], "http://127.0.0.1:13420");
    assert_eq!(v["source"], "standard");
    assert_eq!(v["remote"], false);

    let env = [("FLEET_OPENCODE_ENDPOINT", "http://127.0.0.1:9001")];
    let v = endpoint_json(&dir, "opencode", &[], &env);
    assert_eq!(
        (v["endpoint"].as_str(), v["source"].as_str()),
        (Some("http://127.0.0.1:9001"), Some("env"))
    );

    fs::write(
        dir.join("fleet.toml"),
        "[opencode]\nendpoint = \"http://127.0.0.1:9002\"\n",
    )
    .unwrap();
    let v = endpoint_json(&dir, "opencode", &[], &env);
    assert_eq!(
        (v["endpoint"].as_str(), v["source"].as_str()),
        (Some("http://127.0.0.1:9002"), Some("setting"))
    );

    let v = endpoint_json(
        &dir,
        "opencode",
        &["--endpoint", "https://example.com/oc"],
        &env,
    );
    assert_eq!(v["source"], "flag");
    assert_eq!(v["endpoint"], "https://example.com/oc");
    assert_eq!(v["remote"], true);

    // A blank flag falls through to the setting.
    let v = endpoint_json(&dir, "opencode", &["--endpoint", "  "], &env);
    assert_eq!(v["source"], "setting");
}

#[test]
fn tools_without_a_standard_delegate() {
    let dir = scratch("delegate");
    for tool in ["openchamber", "id", "mcpx"] {
        let v = endpoint_json(&dir, tool, &[], &[]);
        assert_eq!(v["source"], "delegate", "{tool}");
        assert!(v["endpoint"].is_null(), "{tool}");
        let out = fleet(&dir, &[tool, "raw", "--raw-path", "/x"], &[]);
        assert_eq!(out.status.code(), Some(2), "{tool}");
        assert!(
            stderr(&out).contains("no fleet-owned standard"),
            "{}",
            stderr(&out)
        );
    }
    let v = endpoint_json(&dir, "mcpx", &[], &[("FLEET_MCPX_ENDPOINT", "ssh://box")]);
    assert_eq!(
        (v["endpoint"].as_str(), v["source"].as_str()),
        (Some("ssh://box"), Some("env"))
    );
}

#[test]
fn raw_refuses_remote_without_opt_in_and_never_prints_the_body() {
    let dir = scratch("raw");
    let out = fleet(
        &dir,
        &[
            "opencode",
            "raw",
            "--endpoint",
            "https://example.com",
            "--raw-path",
            "/api",
            "--raw-body",
            "secret-body",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--allow-remote"));
    assert!(!stderr(&out).contains("secret-body") && !stdout(&out).contains("secret-body"));

    let out = fleet(
        &dir,
        &[
            "opencode",
            "raw",
            "--raw-path",
            "//api/x?y=%2F",
            "--raw-body",
            "secret-body",
            "--method",
            "put",
            "--dry-run",
            "--no-auth",
        ],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("PUT http://127.0.0.1:13420//api/x?y=%2F"),
        "{text}"
    );
    assert!(text.contains("body: 11 bytes"), "{text}");
    assert!(text.contains("auth: none"), "{text}");
    assert!(!text.contains("secret-body"));
}

const CANARY: &str = "canary-41d9-not-a-real-secret";

#[test]
fn credentials_are_per_tool_and_never_printed() {
    let dir = scratch("creds");
    let auth_file = dir.join("oc.json");
    fs::write(&auth_file, format!("{{\"password\":\"{CANARY}\"}}")).unwrap();
    let auth_path = auth_file.to_str().unwrap();
    let envs = [
        ("OPENCODE_AUTH_FILE", auth_path),
        ("ID_WORLD_ADMIN_TOKEN", CANARY),
        ("MCPX_TRANSPORT_BEARER_TOKEN", CANARY),
    ];
    let mut outputs = Vec::new();

    // OpenCode: basic from its own file, shown by source only.
    let out = fleet(
        &dir,
        &["opencode", "raw", "--raw-path", "/x", "--dry-run"],
        &envs,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains(&format!("auth: authorization (basic from {auth_path})")),
        "{}",
        stdout(&out)
    );
    outputs.push(out);
    let out = fleet(&dir, &["opencode", "endpoint"], &envs);
    assert!(
        stdout(&out).contains("credential: basic from"),
        "{}",
        stdout(&out)
    );
    assert!(stdout(&out).contains("(present)"), "{}", stdout(&out));
    outputs.push(out);

    // OpenChamber: nothing, whatever else is set.
    let ep = ["--endpoint", "http://127.0.0.1:1"];
    let out = fleet(
        &dir,
        &[
            "openchamber",
            "raw",
            ep[0],
            ep[1],
            "--raw-path",
            "/x",
            "--dry-run",
        ],
        &envs,
    );
    assert!(stdout(&out).contains("auth: none"), "{}", stdout(&out));
    outputs.push(out);

    // ID: no admin authority unless --admin asks for it.
    let out = fleet(
        &dir,
        &["id", "raw", ep[0], ep[1], "--raw-path", "/x", "--dry-run"],
        &envs,
    );
    assert!(stdout(&out).contains("auth: none"), "{}", stdout(&out));
    outputs.push(out);
    let out = fleet(
        &dir,
        &[
            "id",
            "raw",
            ep[0],
            ep[1],
            "--raw-path",
            "/x",
            "--admin",
            "--dry-run",
        ],
        &envs,
    );
    assert!(
        stdout(&out).contains("auth: x-world-admin-token (admin token from ID_WORLD_ADMIN_TOKEN)"),
        "{}",
        stdout(&out)
    );
    outputs.push(out);
    let out = fleet(
        &dir,
        &["id", "raw", ep[0], ep[1], "--raw-path", "/x", "--admin"],
        &[],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("ID_WORLD_ADMIN_TOKEN"),
        "{}",
        stderr(&out)
    );
    let out = fleet(
        &dir,
        &[
            "opencode",
            "raw",
            "--raw-path",
            "/x",
            "--admin",
            "--dry-run",
        ],
        &envs,
    );
    assert_eq!(out.status.code(), Some(2));
    outputs.push(out);

    // mcpx: bearer from its own env var.
    let out = fleet(
        &dir,
        &["mcpx", "raw", ep[0], ep[1], "--raw-path", "/x", "--dry-run"],
        &envs,
    );
    assert!(
        stdout(&out).contains("auth: authorization (bearer from MCPX_TRANSPORT_BEARER_TOKEN)"),
        "{}",
        stdout(&out)
    );
    outputs.push(out);

    // A missing OpenCode source is a named refusal before anything is sent.
    let missing = dir.join("absent.json");
    let out = fleet(
        &dir,
        &["opencode", "raw", "--raw-path", "/x"],
        &[("OPENCODE_AUTH_FILE", missing.to_str().unwrap())],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("absent.json"), "{}", stderr(&out));

    for out in &outputs {
        assert!(
            !stdout(out).contains(CANARY) && !stderr(out).contains(CANARY),
            "canary leaked"
        );
    }
}

#[test]
fn subprograms_pick_a_path_and_leave_the_base_alone() {
    let dir = scratch("subprograms");
    fs::write(
        dir.join("fleet.toml"),
        "[opencode]\nendpoint = \"http://127.0.0.1:4096\"\n\n\
         [opencode.subprograms.sessions]\npath = \"/session\"\n\
         homepage = \"/\"\nunique_id_path = \"/session/{id}\"\n\n\
         [opencode.subprograms.bare]\nhomepage = \"/docs\"\n",
    )
    .unwrap();
    let raw = |extra: &[&str]| {
        let mut args = vec!["opencode", "raw", "--no-auth", "--dry-run"];
        args.extend_from_slice(extra);
        fleet(&dir, &args, &[])
    };

    let out = raw(&["--subprogram", "sessions"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.starts_with("GET http://127.0.0.1:4096/session\n"),
        "{text}"
    );
    assert!(text.contains("source: setting"), "{text}");

    let out = raw(&[
        "--subprogram",
        "sessions",
        "--subprogram-field",
        "unique-id-path",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("GET http://127.0.0.1:4096/session/{id}\n"),
        "{}",
        stdout(&out)
    );

    // --raw-path wins, but the subprogram name is still checked.
    let out = raw(&["--subprogram", "sessions", "--raw-path", "/config"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).starts_with("GET http://127.0.0.1:4096/config\n"));

    let out = raw(&["--subprogram", "nope"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains(
            "no subprogram 'nope' under [opencode.subprograms]; configured: bare, sessions"
        ),
        "{}",
        stderr(&out)
    );

    let out = raw(&["--subprogram", "bare"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("sets no path"), "{}", stderr(&out));

    let out = raw(&["--subprogram", "sessions", "--subprogram-field", "port"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("--subprogram-field must be"),
        "{}",
        stderr(&out)
    );

    let out = raw(&["--subprogram-field", "path", "--raw-path", "/x"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("needs --subprogram"),
        "{}",
        stderr(&out)
    );

    // Another tool's section has no subprograms of its own.
    let out = fleet(
        &dir,
        &[
            "mcpx",
            "raw",
            "--endpoint",
            "http://127.0.0.1:1",
            "--dry-run",
            "--subprogram",
            "sessions",
        ],
        &[],
    );
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("[mcpx.subprograms] is empty"),
        "{}",
        stderr(&out)
    );

    let out = fleet(
        &dir,
        &[
            "opencode",
            "endpoint",
            "--no-auth",
            "--json",
            "--subprogram",
            "sessions",
            "--subprogram-field",
            "homepage",
        ],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(v["endpoint"], "http://127.0.0.1:4096");
    assert_eq!(v["subprogram"]["name"], "sessions");
    assert_eq!(v["subprogram"]["field"], "homepage");
    assert_eq!(v["subprogram"]["path"], "/");
}

#[test]
fn opencode_typed_commands_plan_and_send_one_request() {
    use std::io::{BufRead, BufReader, Read, Write};
    let dir = scratch("typed");

    let out = fleet(&dir, &["opencode", "session", "--help"], &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("fleet opencode session prompt"),
        "{}",
        stdout(&out)
    );
    let out = fleet(&dir, &["opencode", "--help"], &[]);
    assert!(
        stdout(&out).contains("Commands: endpoint, raw, session, model, generate, media, server"),
        "{}",
        stdout(&out)
    );

    // Dry run: standard-local base, typed path, no body.
    let out = fleet(
        &dir,
        &[
            "opencode",
            "session",
            "list",
            "--limit",
            "3",
            "--search",
            "a b",
            "--no-auth",
            "--dry-run",
        ],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("GET http://127.0.0.1:13420/api/session?limit=3&search=a%20b\n"),
        "{}",
        stdout(&out)
    );

    // Refusals exit 2 before anything is read or sent.
    for (args, needle) in [
        (
            &["opencode", "session", "get", "../x", "--dry-run"][..],
            "session id must be",
        ),
        (
            &["opencode", "session", "active", "--via", "acp"][..],
            "not available over ACP",
        ),
        (
            &[
                "opencode",
                "session",
                "list",
                "--endpoint",
                "http://example.com",
                "--no-auth",
            ][..],
            "--allow-remote",
        ),
        (&["opencode", "chat"][..], "endpoint, raw, session, model"),
    ] {
        let out = fleet(&dir, args, &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(stderr(&out).contains(needle), "{args:?}: {}", stderr(&out));
    }

    // Live: a prompt goes out as one JSON POST with the Basic credential.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut headers = Vec::new();
        let mut length = 0usize;
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).unwrap();
            if h == "\r\n" {
                break;
            }
            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                length = v.trim().parse().unwrap();
            }
            headers.push(h.trim_end().to_ascii_lowercase());
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).unwrap();
        let reply = br#"{"data":{"id":"msg_1"}}"#;
        let mut out = stream;
        write!(
            out,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            reply.len()
        )
        .unwrap();
        out.write_all(reply).unwrap();
        (line, headers, body)
    });
    fs::write(dir.join("oc.json"), r#"{"password":"pw"}"#).unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let auth_file = dir.join("oc.json");
    let out = fleet(
        &dir,
        &[
            "opencode",
            "session",
            "prompt",
            "ses_1",
            "--text",
            "hello",
            "--no-resume",
            "--endpoint",
            &base,
        ],
        &[("OPENCODE_AUTH_FILE", auth_file.to_str().unwrap())],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), r#"{"data":{"id":"msg_1"}}"#);
    let (line, headers, body) = server.join().unwrap();
    assert_eq!(line, "POST /api/session/ses_1/prompt HTTP/1.1\r\n");
    assert!(
        headers
            .iter()
            .any(|h| h == "content-type: application/json"),
        "{headers:?}"
    );
    assert!(
        headers
            .iter()
            .any(|h| h.starts_with("authorization: basic ")),
        "{headers:?}"
    );
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body, serde_json::json!({"text": "hello", "resume": false}));
    assert!(!stderr(&out).contains("pw\""), "{}", stderr(&out));
}

#[test]
fn opencode_generate_and_media_dry_runs() {
    let dir = scratch("generate");
    let out = fleet(
        &dir,
        &[
            "opencode",
            "generate",
            "text",
            "--prompt",
            "hi",
            "--model",
            "p/m",
            "--no-auth",
            "--dry-run",
        ],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.starts_with("POST http://127.0.0.1:13420/api/experimental/generate/text\n"),
        "{text}"
    );
    assert!(text.contains("(application/json)"), "{text}");
    assert!(!text.contains("hi"), "the body is never printed: {text}");

    fs::write(
        dir.join("q.json"),
        r#"{"model":{"providerID":"p","id":"m"},"input":[],"questions":[]}"#,
    )
    .unwrap();
    let out = fleet(
        &dir,
        &[
            "opencode",
            "generate",
            "decisions",
            "--request-file",
            "q.json",
            "--no-auth",
            "--dry-run",
        ],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out)
            .starts_with("POST http://127.0.0.1:13420/api/experimental/generate/decisions\n")
    );

    let hash = "0".repeat(64);
    let out = fleet(
        &dir,
        &["opencode", "media", "get", &hash, "--no-auth", "--dry-run"],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).starts_with(&format!(
        "GET http://127.0.0.1:13420/api/experimental/media/{hash}\n"
    )));

    let out = fleet(&dir, &["opencode", "media", "get", "abc"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("64 lowercase hex"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn opencode_session_over_acp() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("acp");
    let agent = dir.join("fake-opencode");
    let log = dir.join("acp.log");
    fs::write(
        &agent,
        "#!/bin/sh\n\
         [ \"$1\" = acp ] || exit 9\n\
         read -r l1; echo \"$l1\" >> \"$FAKE_ACP_LOG\"\n\
         printf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1,\"agentCapabilities\":{\"loadSession\":true}}}'\n\
         read -r l2; echo \"$l2\" >> \"$FAKE_ACP_LOG\"\n\
         printf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"ses_fake\"}}'\n",
    )
    .unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let agent_path = agent.to_str().unwrap().to_string();
    let log_path = log.to_str().unwrap().to_string();
    let envs = [
        ("FLEET_OPENCODE_ACP_COMMAND", agent_path.as_str()),
        ("FAKE_ACP_LOG", log_path.as_str()),
    ];

    let out = fleet(
        &dir,
        &[
            "opencode",
            "session",
            "create",
            "--via",
            "acp",
            "--directory",
            "/tmp/w",
        ],
        &envs,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "{\"sessionId\":\"ses_fake\"}\n");
    let sent = fs::read_to_string(&log).unwrap();
    let lines: Vec<serde_json::Value> = sent
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["method"], "initialize");
    assert_eq!(lines[1]["method"], "session/new");
    assert_eq!(lines[1]["params"]["cwd"], "/tmp/w");

    let out = fleet(
        &dir,
        &[
            "opencode",
            "session",
            "prompt",
            "ses_1",
            "--text",
            "private words",
            "--via",
            "acp",
            "--dry-run",
        ],
        &envs,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.starts_with(&format!("ACP {agent_path} acp\n")),
        "{text}"
    );
    assert!(
        text.contains("session/prompt ses_1 text: 13 bytes"),
        "{text}"
    );
    assert!(!text.contains("private"), "{text}");

    for (args, needle) in [
        (
            &["opencode", "session", "list", "--via", "acp"][..],
            "not available over ACP",
        ),
        (
            &[
                "opencode",
                "session",
                "create",
                "--via",
                "acp",
                "--endpoint",
                "http://127.0.0.1:1",
            ][..],
            "apply to --via rest",
        ),
        (
            &["opencode", "session", "active", "--acp-command", "x"][..],
            "applies to --via acp only",
        ),
    ] {
        let out = fleet(&dir, args, &envs);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
        assert!(stderr(&out).contains(needle), "{args:?}: {}", stderr(&out));
    }
}

#[test]
fn opencode_server_info_real_cli_uses_scope_and_metadata_projection() {
    use std::io::{BufRead, BufReader, Write};
    let dir = scratch("server-info");
    let out = fleet(&dir, &["opencode", "server", "info", "--via", "acp"], &[]);
    assert_eq!(out.status.code(), Some(2));
    let out = fleet(
        &dir,
        &[
            "opencode",
            "server",
            "info",
            "--endpoint",
            "https://example.com",
            "--no-auth",
            "--dry-run",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--allow-remote"));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut request = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            request.push_str(&line);
            if line == "\r\n" || line.is_empty() {
                break;
            }
        }
        let reply = br#"{"version":"2.4.1","pid":12,"hostname":"private","urls":["private"],"paths":{"tmp":"private"},"capabilities":{"persistentPty":false}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            reply.len()
        )
        .unwrap();
        stream.write_all(reply).unwrap();
        request
    });
    fs::write(dir.join("oc.json"), r#"{"password":"synthetic-test"}"#).unwrap();
    let out = fleet(
        &dir,
        &["opencode", "server", "info", "--endpoint", &base],
        &[("OPENCODE_AUTH_FILE", dir.join("oc.json").to_str().unwrap())],
    );
    let request = server.join().unwrap();
    assert!(request.starts_with("GET /api/info HTTP/1.1\r\n"));
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: basic ")
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let info: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        info,
        serde_json::json!({"version":"2.4.1","capabilities":{"persistentPty":false}})
    );
    assert!(!stdout(&out).contains("private"));
}
