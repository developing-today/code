//! `fleet opencode|openchamber|id|mcpx` through the real binary
//! (design #10390 slice S1): the canonical help tree, the endpoint
//! precedence chain end to end, and raw-mode safety refusals. No live
//! service is needed.
#![cfg(feature = "tools")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-tools-cli-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fleet(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fleet"));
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
         homepage = \"/\"\nunique-id-path = \"/session/{id}\"\n\n\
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
