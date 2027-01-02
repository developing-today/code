//! Tests for the [`super`] CLI definitions: the command tree, argument
//! parsing, and result-limit parsing.

use super::*;
use clap::CommandFactory;

/// Names in the module-doc command list (the text block under
/// `Commands:` at the top of this file): the first token of each
/// non-empty line.
fn module_doc_entries(source: &str) -> Vec<&str> {
    let doc_list = source
        .split("Commands:")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("module-doc command list present");
    doc_list
        .lines()
        .filter_map(|line| {
            line.trim_start_matches('/')
                .trim_start_matches('!')
                .trim()
                .split_whitespace()
                .next()
        })
        .collect()
}

/// Names in the README CLI Commands table: the backticked first
/// cell of each table row.
fn readme_table_entries(readme: &str) -> Vec<&str> {
    let table = readme
        .split("## CLI Commands")
        .nth(1)
        .and_then(|rest| rest.split("### ").next())
        .expect("README CLI Commands table present");
    table
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split('`').next())
        .collect()
}

/// Both hand-maintained command lists must match the live clap
/// subcommands in BOTH directions (#6976): every subcommand is
/// listed (the original #3715 direction), and every listed entry
/// is still a real subcommand \— a renamed or removed subcommand
/// must not leave a stale entry behind with the guard green.
fn check_command_lists(
    names: &[String],
    doc_entries: &[&str],
    readme_entries: &[&str],
) -> Result<(), String> {
    for name in names {
        if !doc_entries.contains(&name.as_str()) {
            return Err(format!(
                "module-doc command list in cli/mod.rs omits `{name}`"
            ));
        }
        if !readme_entries.contains(&name.as_str()) {
            return Err(format!("README CLI Commands table omits `{name}`"));
        }
    }
    for entry in doc_entries {
        if !names.iter().any(|name| name == entry) {
            return Err(format!(
                "module-doc command list in cli/mod.rs lists `{entry}`, which is not a current clap subcommand"
            ));
        }
    }
    for entry in readme_entries {
        if !names.iter().any(|name| name == entry) {
            return Err(format!(
                "README CLI Commands table lists `{entry}`, which is not a current clap subcommand"
            ));
        }
    }
    Ok(())
}

fn clap_subcommand_names() -> Vec<String> {
    on_big_stack(|| {
        Cli::command()
            .get_subcommands()
            .map(|s| s.get_name().to_owned())
            .filter(|n| n != "help")
            .collect()
    })
}

#[test]
fn test_command_lists_cover_all_clap_subcommands() {
    let names = clap_subcommand_names();
    assert!(
        names.len() >= 20,
        "expected the full command set, got {names:?}"
    );
    let source = include_str!("mod.rs");
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README readable");
    check_command_lists(
        &names,
        &module_doc_entries(source),
        &readme_table_entries(&readme),
    )
    .expect("command lists match the clap subcommands in both directions");
}

/// #6976 mutation check: adding a bogus entry to either list must
/// make the bidirectional guard fail \— that is the drift class the
/// reverse direction exists to catch.
#[test]
fn test_command_lists_reject_stale_entries() {
    let names = clap_subcommand_names();
    let source = include_str!("mod.rs");
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README readable");

    let mut doc_entries = module_doc_entries(source);
    doc_entries.push("bogus-command");
    assert!(
        check_command_lists(&names, &doc_entries, &readme_table_entries(&readme)).is_err(),
        "guard accepted a stale module-doc entry"
    );

    let mut readme_entries = readme_table_entries(&readme);
    readme_entries.push("bogus-command");
    assert!(
        check_command_lists(&names, &module_doc_entries(source), &readme_entries).is_err(),
        "guard accepted a stale README table entry"
    );
}

#[test]
fn test_cli_parse_no_args() {
    let cli = parse_on_big_stack(["id"]);
    assert!(cli.command.is_none());
    assert!(!cli.debug);
    assert!(cli.log_level.is_none());
}

/// Oracle: the CLI contract maps retention and store flags without accepting
/// values outside the store's unsigned 32-bit retention window.
#[test]
fn test_cli_parse_compact_retention() {
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let cli = try_parse_on_big_stack(["id", "compact"]).unwrap();
            assert!(matches!(
                cli.command,
                Some(Command::Compact {
                    json: false,
                    retain_recent,
                    redb: false,
                    data_dir: None,
                })
                    if retain_recent == crate::commands::compact::DEFAULT_RETAIN_RECENT
            ));
            let cli = try_parse_on_big_stack([
                "id",
                "--event-store",
                "events",
                "compact",
                "--retain-recent",
                "0",
                "--json",
            ])
            .unwrap();
            assert_eq!(cli.event_store, Some(std::path::PathBuf::from("events")));
            assert!(matches!(
                cli.command,
                Some(Command::Compact {
                    json: true,
                    retain_recent: 0,
                    redb: false,
                    data_dir: None,
                })
            ));
            for invalid in ["-1", "not-a-number", "4294967296"] {
                assert!(
                    try_parse_on_big_stack(["id", "compact", "--retain-recent", invalid]).is_err()
                );
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

/// Parse via `normalize_args` on a big-stack thread: building this
/// CLI's clap tree is deep enough to overflow the default test
/// thread stack (the #3059 parse tests below spawn a thread for the
/// same reason).
fn parse_normalized(args: &[&str]) -> Cli {
    let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || parse_on_big_stack(normalize_args(owned)))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn test_cli_parse_new_space_form_subcommand_not_swallowed() {
    // #3144: `id --new serve` must run serve under a random instance
    // name, not create an instance literally named "serve".
    let cli = parse_normalized(&["id", "--new", "serve"]);
    assert_eq!(cli.new.as_deref(), Some(""));
    assert!(matches!(cli.command, Some(Command::Serve(..))));

    let cli = parse_normalized(&["id", "--new", "id"]);
    assert_eq!(cli.new.as_deref(), Some(""));
    assert!(matches!(cli.command, Some(Command::Id { .. })));

    let cli = parse_normalized(&["id", "--new", "list"]);
    assert_eq!(cli.new.as_deref(), Some(""));
    assert!(matches!(cli.command, Some(Command::List { .. })));
}

#[test]
fn test_cli_parse_new_forms_preserved() {
    // Named space form: the name is kept and the subcommand still runs.
    let cli = parse_normalized(&["id", "--new", "my-dev", "list"]);
    assert_eq!(cli.new.as_deref(), Some("my-dev"));
    assert!(matches!(cli.command, Some(Command::List { .. })));

    // Bare --new: random name, no subcommand.
    let cli = parse_normalized(&["id", "--new"]);
    assert_eq!(cli.new.as_deref(), Some(""));
    assert!(cli.command.is_none());

    // Equals form is passed through untouched, even when the name
    // spells a subcommand.
    let cli = parse_normalized(&["id", "--new=serve", "list"]);
    assert_eq!(cli.new.as_deref(), Some("serve"));
    assert!(matches!(cli.command, Some(Command::List { .. })));

    // Trailing --new after the subcommand keeps working.
    let cli = parse_normalized(&["id", "list", "--new"]);
    assert_eq!(cli.new.as_deref(), Some(""));
    assert!(matches!(cli.command, Some(Command::List { .. })));
}

#[test]
fn test_normalize_args_rewrites_only_the_ambiguous_form() {
    // Same big-stack thread as parse_normalized: collecting the
    // subcommand names builds the clap tree.
    let (rewritten, flag_value) = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            (
                normalize_args(["id", "--new", "serve"]),
                normalize_args(["id", "--log-level", "list", "--new", "id"]),
            )
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        rewritten,
        vec![
            OsString::from("id"),
            OsString::from("--new="),
            OsString::from("serve")
        ]
    );
    // A global flag value that spells a subcommand is not a subcommand.
    assert_eq!(
        flag_value,
        vec![
            OsString::from("id"),
            OsString::from("--log-level"),
            OsString::from("list"),
            OsString::from("--new="),
            OsString::from("id")
        ]
    );
}

#[test]
fn test_cli_parse_debug_flag() {
    let cli = parse_on_big_stack(["id", "--debug"]);
    assert!(cli.debug);
    assert!(cli.log_level.is_none());
}

#[test]
fn test_cli_parse_log_level_flag() {
    let cli = parse_on_big_stack(["id", "--log-level", "trace"]);
    assert!(!cli.debug);
    assert_eq!(cli.log_level, Some("trace".to_owned()));
}

#[test]
fn test_cli_parse_debug_with_subcommand() {
    let cli = parse_on_big_stack(["id", "--debug", "serve"]);
    assert!(cli.debug);
    assert!(matches!(cli.command, Some(Command::Serve(..))));
}

#[test]
fn test_cli_parse_log_level_with_subcommand() {
    let cli = parse_on_big_stack(["id", "--log-level", "warn", "repl"]);
    assert_eq!(cli.log_level, Some("warn".to_owned()));
    assert!(matches!(cli.command, Some(Command::Repl { .. })));
}

#[test]
fn test_cli_parse_debug_after_subcommand() {
    // Global flags should work after subcommand too
    let cli = parse_on_big_stack(["id", "serve", "--debug"]);
    assert!(cli.debug);
    assert!(matches!(cli.command, Some(Command::Serve(..))));
}

#[test]
fn test_cli_parse_serve() {
    let cli = parse_on_big_stack(["id", "serve"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                ephemeral,
                no_relay,
                no_gossip,
                web,
                port,
                bootstrap,
                topic,
                topic_secret,
                no_default_bootstrap,
                no_default_topic,
                no_mdns,
                iroh_port,
                bind,
                web_token,
                world,
                world_admin_token,
                world_module,
                world_name,
                world_ssh_port,
                world_checkpoint_every,
                world_min_tick_ms,
                world_max_open,
                world_max_sessions,
                world_idle_secs,
                world_boot_window_secs,
                world_caps,
                world_cap_policy,
                roc_bin,
                roc_platform,
                world_native,
                allow_node,
                open_writes,
                apps_dir,
                html_port,
                gopher_port,
                gemini_port,
                telnet_port,
                telnet_bind,
                telnet_allow_encrypted_overlay,
                telnet_line_mode,
                telnet_app,
                ..
            } = args;
            assert!(!ephemeral);
            assert!(!no_relay);
            assert!(!no_gossip);
            assert!(!web);
            assert_eq!(port, 3000);
            assert_eq!(bootstrap, [] as [String; 0]);
            assert!(topic.is_none());
            assert!(topic_secret.is_none());
            assert!(!no_default_bootstrap);
            assert!(!no_default_topic);
            assert!(!no_mdns);
            assert_eq!(iroh_port, 0);
            // Security defaults: loopback only, no token, nobody extra may write.
            assert_eq!(bind, "127.0.0.1".parse::<std::net::IpAddr>().unwrap());
            assert!(web_token.is_none());
            assert!(!world);
            assert!(world_admin_token.is_none());
            assert!(world_module.is_none());
            assert_eq!(world_name, "lobby");
            assert!(world_ssh_port.is_none());
            assert_eq!(world_checkpoint_every, 1000);
            assert_eq!(world_min_tick_ms, 1000);
            assert_eq!(world_max_open, 256);
            assert_eq!(world_max_sessions, 1024);
            assert_eq!(world_idle_secs, None);
            assert_eq!(world_boot_window_secs, 600);
            assert_eq!(world_caps, [] as [String; 0]);
            assert_eq!(world_cap_policy, "deny");
            assert!(roc_bin.is_none());
            assert!(roc_platform.is_none());
            assert!(!world_native);
            assert_eq!(allow_node, [] as [String; 0]);
            assert!(!open_writes);
            assert!(apps_dir.is_none());
            assert!(html_port.is_none());
            assert!(gopher_port.is_none());
            assert!(gemini_port.is_none());
            assert!(telnet_port.is_none());
            assert!(telnet_bind.is_none());
            assert!(!telnet_allow_encrypted_overlay);
            assert!(!telnet_line_mode);
            assert!(telnet_app.is_none());
        }
        _ => panic!("Expected Serve command"),
    }
}

/// Oracle: only an explicit world host can change the clock floor. The
/// existing grant policy and the default one-second interval stay intact.
#[test]
fn test_cli_parse_serve_world_min_tick_ms() {
    let host = ["id", "serve", "--world", "--world-admin-token", "fixture"];
    let Some(Command::Serve(defaults)) = parse_on_big_stack(host).command else {
        panic!("Expected Serve command");
    };
    assert_eq!(defaults.world_min_tick_ms, 1000);
    #[cfg(feature = "world-state")]
    assert_eq!(
        defaults.world_min_tick_ms,
        id_worlds::world::WorldLimits::default().min_tick_ms
    );
    for value in ["40", "50", "1000", "60000"] {
        let parsed = parse_on_big_stack(host.into_iter().chain(["--world-min-tick-ms", value]));
        let Some(Command::Serve(args)) = parsed.command else {
            panic!("Expected Serve command");
        };
        assert_eq!(args.world_min_tick_ms.to_string(), value);
        assert_eq!(args.world_cap_policy, "deny");
        assert!(args.world_caps.is_empty());
    }
    for value in [
        "0",
        "39",
        "60001",
        "-1",
        "50.5",
        "NaN",
        "18446744073709551616",
    ] {
        let args = host.into_iter().chain(["--world-min-tick-ms", value]);
        assert!(try_parse_on_big_stack(args).is_err(), "{value} must fail");
    }
    assert!(try_parse_on_big_stack(["id", "serve", "--world-min-tick-ms", "50"]).is_err());
}

proptest::proptest! {
    /// Oracle: every integer in the documented range survives parsing
    /// unchanged. Out-of-range values are rejected rather than clamped.
    #[test]
    fn test_cli_parse_serve_world_min_tick_ms_range(ms in 0_u64..=100_000) {
        let value = ms.to_string();
        let parsed = try_parse_on_big_stack([
            "id", "serve", "--world", "--world-admin-token", "fixture",
            "--world-min-tick-ms", &value,
        ]);
        let floor = match parsed.map(|cli| cli.command) {
            Ok(Some(Command::Serve(args))) => Some(args.world_min_tick_ms),
            _ => None,
        };
        proptest::prop_assert_eq!(floor, (40..=60_000).contains(&ms).then_some(ms));
    }
}

#[test]
fn test_cli_parse_serve_protocol_listener_flags() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--apps-dir",
        "/tmp/custom-apps",
        "--html-port",
        "8081",
        "--gopher-port",
        "7070",
        "--gemini-port",
        "1965",
        "--telnet-port",
        "2323",
        "--telnet-bind",
        "127.0.0.1",
        "--telnet-allow-encrypted-overlay",
        "--telnet-line-mode",
        "--telnet-app",
        "tic-tac-toe",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => {
            assert_eq!(args.apps_dir, Some(PathBuf::from("/tmp/custom-apps")));
            assert_eq!(args.html_port, Some(8081));
            assert_eq!(args.gopher_port, Some(7070));
            assert_eq!(args.gemini_port, Some(1965));
            assert_eq!(args.telnet_port, Some(2323));
            assert_eq!(
                args.telnet_bind,
                Some("127.0.0.1".parse::<std::net::IpAddr>().unwrap())
            );
            assert!(args.telnet_allow_encrypted_overlay);
            assert!(args.telnet_line_mode);
            assert_eq!(args.telnet_app.as_deref(), Some("tic-tac-toe"));
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_serve_with_flags() {
    let cli = parse_on_big_stack(["id", "serve", "--ephemeral", "--no-relay"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                ephemeral,
                no_relay,
                no_gossip,
                web,
                port,
                bootstrap,
                topic,
                topic_secret,
                no_default_bootstrap,
                no_default_topic,
                no_mdns,
                iroh_port,
                ..
            } = args;
            assert!(ephemeral);
            assert!(no_relay);
            assert!(!no_gossip);
            assert!(!web);
            assert_eq!(port, 3000);
            assert_eq!(bootstrap, [] as [String; 0]);
            assert!(topic.is_none());
            assert!(topic_secret.is_none());
            assert!(!no_default_bootstrap);
            assert!(!no_default_topic);
            assert!(!no_mdns);
            assert_eq!(iroh_port, 0);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_serve_with_bootstrap() {
    let cli = parse_on_big_stack(["id", "serve", "--bootstrap", "abc123,def456"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs { bootstrap, .. } = args;
            assert_eq!(bootstrap, vec!["abc123", "def456"]);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_serve_with_iroh_port() {
    let cli = parse_on_big_stack(["id", "serve", "--iroh-port", "7777"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs { iroh_port, .. } = args;
            assert_eq!(iroh_port, 7777);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_serve_with_topic() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--topic",
        "my-private-net",
        "--topic-secret",
        "my-secret",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                topic,
                topic_secret,
                ..
            } = args;
            assert_eq!(topic, Some("my-private-net".to_owned()));
            assert_eq!(topic_secret, Some("my-secret".to_owned()));
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_put_single_file() {
    let cli = parse_on_big_stack(["id", "put", "file.txt"]);
    match cli.command {
        Some(Command::Put {
            files,
            content,
            stdin,
            hash_only,
            no_relay,
        }) => {
            assert_eq!(files, vec!["file.txt"]);
            assert!(!content);
            assert!(!stdin);
            assert!(!hash_only);
            assert!(!no_relay);
        }
        _ => panic!("Expected Put command"),
    }
}

#[test]
fn test_cli_parse_put_multiple_files() {
    let cli = parse_on_big_stack(["id", "put", "file1.txt", "file2.txt", "file3.txt"]);
    match cli.command {
        Some(Command::Put { files, .. }) => {
            assert_eq!(files, vec!["file1.txt", "file2.txt", "file3.txt"]);
        }
        _ => panic!("Expected Put command"),
    }
}

#[test]
fn test_cli_parse_put_with_rename() {
    let cli = parse_on_big_stack(["id", "put", "local.txt:remote.txt"]);
    match cli.command {
        Some(Command::Put { files, .. }) => {
            assert_eq!(files, vec!["local.txt:remote.txt"]);
        }
        _ => panic!("Expected Put command"),
    }
}

#[test]
fn test_cli_parse_put_content_flag() {
    let cli = parse_on_big_stack(["id", "put", "--content", "name"]);
    match cli.command {
        Some(Command::Put { content, stdin, .. }) => {
            assert!(content);
            assert!(!stdin);
        }
        _ => panic!("Expected Put command"),
    }
}

#[test]
fn test_cli_parse_put_aliases() {
    // Test all aliases work
    for alias in ["put", "in", "add", "store", "import"] {
        let cli = parse_on_big_stack(["id", alias, "file.txt"]);
        assert!(matches!(cli.command, Some(Command::Put { .. })));
    }
}

#[test]
fn test_cli_parse_get_single() {
    let cli = parse_on_big_stack(["id", "get", "file.txt"]);
    match cli.command {
        Some(Command::Get {
            sources,
            hash,
            name_only,
            stdout,
            ..
        }) => {
            assert_eq!(sources, vec!["file.txt"]);
            assert!(!hash);
            assert!(!name_only);
            assert!(!stdout);
        }
        _ => panic!("Expected Get command"),
    }
}

#[test]
fn test_cli_parse_get_with_output() {
    let cli = parse_on_big_stack(["id", "get", "file.txt:output.txt"]);
    match cli.command {
        Some(Command::Get { sources, .. }) => {
            assert_eq!(sources, vec!["file.txt:output.txt"]);
        }
        _ => panic!("Expected Get command"),
    }
}

#[test]
fn test_cli_parse_get_hash_flag() {
    let cli = parse_on_big_stack(["id", "get", "--hash", "abc123"]);
    match cli.command {
        Some(Command::Get {
            hash, name_only, ..
        }) => {
            assert!(hash);
            assert!(!name_only);
        }
        _ => panic!("Expected Get command"),
    }
}

#[test]
fn test_cli_parse_get_stdout_flag() {
    let cli = parse_on_big_stack(["id", "get", "--stdout", "file.txt"]);
    match cli.command {
        Some(Command::Get { stdout, .. }) => {
            assert!(stdout);
        }
        _ => panic!("Expected Get command"),
    }
}

#[test]
fn test_cli_parse_cat() {
    let cli = parse_on_big_stack(["id", "cat", "file.txt"]);
    match cli.command {
        Some(Command::Cat { sources, .. }) => {
            assert_eq!(sources, vec!["file.txt"]);
        }
        _ => panic!("Expected Cat command"),
    }
}

#[test]
fn test_cli_parse_cat_graph_document() {
    let cli = parse_on_big_stack([
        "id",
        "cat",
        "--document-store",
        "workspace",
        "--document-key",
        "principal",
        "--document-owner",
        "publisher",
        "--document-head",
        "revision",
        "notes/work",
    ]);
    match cli.command {
        Some(Command::Cat {
            sources,
            document_store,
            document_owner,
            document_head,
            ..
        }) => {
            assert_eq!(
                document_store.as_deref(),
                Some(std::path::Path::new("workspace"))
            );
            assert_eq!(document_owner.as_deref(), Some("publisher"));
            assert_eq!(document_head.as_deref(), Some("revision"));
            assert_eq!(sources, vec!["notes/work"]);
        }
        _ => panic!("Expected document cat"),
    }
}

#[test]
fn test_cli_parse_cat_aliases() {
    for alias in ["cat", "output", "out"] {
        let cli = parse_on_big_stack(["id", alias, "file.txt"]);
        assert!(matches!(cli.command, Some(Command::Cat { .. })));
    }
}

#[test]
fn test_cli_parse_find() {
    let cli = parse_on_big_stack(["id", "find", "query"]);
    match cli.command {
        Some(Command::Find {
            queries,
            name,
            stdout,
            all,
            format,
            ..
        }) => {
            assert_eq!(queries, vec!["query"]);
            assert!(!name);
            assert!(!stdout);
            assert!(!all);
            assert_eq!(format, "tag");
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_multiple_queries() {
    let cli = parse_on_big_stack(["id", "find", "query1", "query2"]);
    match cli.command {
        Some(Command::Find { queries, .. }) => {
            assert_eq!(queries, vec!["query1", "query2"]);
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_format() {
    let cli = parse_on_big_stack(["id", "find", "--format", "group", "query"]);
    match cli.command {
        Some(Command::Find { format, .. }) => {
            assert_eq!(format, "group");
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_invalid_format() {
    for bad in ["gorup", "yaml", "GROUP", ""] {
        assert!(
            try_parse_on_big_stack(["id", "find", "--format", bad, "query"]).is_err(),
            "find --format {bad:?} must be rejected at parse time"
        );
    }
    for good in ["tag", "group", "union"] {
        assert!(
            try_parse_on_big_stack(["id", "find", "--format", good, "query"]).is_ok(),
            "find --format {good:?} must parse"
        );
    }
}

#[test]
fn test_cli_parse_search_with_invalid_format() {
    for bad in ["gorup", "yaml", "GROUP", ""] {
        assert!(
            try_parse_on_big_stack(["id", "search", "--format", bad, "query"]).is_err(),
            "search --format {bad:?} must be rejected at parse time"
        );
    }
    for good in ["tag", "group", "union"] {
        assert!(
            try_parse_on_big_stack(["id", "search", "--format", good, "query"]).is_ok(),
            "search --format {good:?} must parse"
        );
    }
}

#[test]
fn test_cli_parse_search() {
    let cli = parse_on_big_stack(["id", "search", "query"]);
    match cli.command {
        Some(Command::Search { queries, .. }) => {
            assert_eq!(queries, vec!["query"]);
        }
        _ => panic!("Expected Search command"),
    }
}

#[test]
fn test_cli_parse_list() {
    let cli = parse_on_big_stack(["id", "list"]);
    match cli.command {
        Some(Command::List { node, no_relay }) => {
            assert!(node.is_none());
            assert!(!no_relay);
        }
        _ => panic!("Expected List command"),
    }
}

#[test]
fn test_cli_parse_publish_listener() {
    let cli = parse_on_big_stack(["id", "publish", "arena", "--listen", "127.0.0.1:8080"]);
    match cli.command {
        Some(Command::Publish {
            world,
            listen,
            path,
            acknowledge_shadow,
        }) => {
            assert_eq!(world, "arena");
            assert_eq!(listen.as_deref(), Some("127.0.0.1:8080"));
            assert!(path.is_none());
            assert!(!acknowledge_shadow);
        }
        _ => panic!("Expected Publish command"),
    }
}

#[test]
fn test_cli_parse_publish_path_with_acknowledgement() {
    let cli = parse_on_big_stack([
        "id",
        "publish",
        "arena",
        "--path",
        "/world",
        "--acknowledge-shadow",
    ]);
    match cli.command {
        Some(Command::Publish {
            world,
            listen,
            path,
            acknowledge_shadow,
        }) => {
            assert_eq!(world, "arena");
            assert!(listen.is_none());
            assert_eq!(path.as_deref(), Some("/world"));
            assert!(acknowledge_shadow);
        }
        _ => panic!("Expected Publish command"),
    }
}

#[test]
fn test_cli_parse_unpublish_and_publications() {
    let cli = parse_on_big_stack(["id", "unpublish", "--path", "/world"]);
    match cli.command {
        Some(Command::Unpublish { listen, path }) => {
            assert!(listen.is_none());
            assert_eq!(path.as_deref(), Some("/world"));
        }
        _ => panic!("Expected Unpublish command"),
    }
    let cli = parse_on_big_stack(["id", "publications"]);
    assert!(matches!(cli.command, Some(Command::Publications)));
}

#[test]
fn test_cli_parse_list_remote() {
    let node_id = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let cli = parse_on_big_stack(["id", "list", node_id]);
    match cli.command {
        Some(Command::List { node, .. }) => {
            assert_eq!(node, Some(node_id.to_owned()));
        }
        _ => panic!("Expected List command"),
    }
}

#[test]
fn test_cli_parse_repl() {
    let cli = parse_on_big_stack(["id", "repl"]);
    match cli.command {
        Some(Command::Repl { node }) => {
            assert!(node.is_none());
        }
        _ => panic!("Expected Repl command"),
    }
}

#[test]
fn test_cli_parse_repl_alias() {
    let cli = parse_on_big_stack(["id", "shell"]);
    assert!(matches!(cli.command, Some(Command::Repl { .. })));
}

#[test]
fn test_cli_parse_id() {
    let cli = parse_on_big_stack(["id", "id"]);
    assert!(matches!(cli.command, Some(Command::Id { client: false })));
}

#[test]
fn test_cli_parse_key_export_and_import() {
    let export = parse_on_big_stack(["id", "key", "export", "backup.idkey", "--client"]);
    assert!(matches!(
        export.command,
        Some(Command::Key {
            command: KeyCommand::Export { client: true, .. }
        })
    ));

    let import = parse_on_big_stack(["id", "key", "import", "backup.idkey", "--replace"]);
    assert!(matches!(
        import.command,
        Some(Command::Key {
            command: KeyCommand::Import {
                client: false,
                replace: true,
                ..
            }
        })
    ));

    let export_seed = parse_on_big_stack(["id", "key", "export-seed", "--client"]);
    assert!(matches!(
        export_seed.command,
        Some(Command::Key {
            command: KeyCommand::ExportSeed { client: true }
        })
    ));

    let import_seed = parse_on_big_stack(["id", "key", "import-seed", "--replace"]);
    assert!(matches!(
        import_seed.command,
        Some(Command::Key {
            command: KeyCommand::ImportSeed {
                client: false,
                replace: true
            }
        })
    ));
}

#[test]
fn test_cli_parse_peers_default() {
    let cli = parse_on_big_stack(["id", "peers"]);
    match cli.command {
        Some(Command::Peers {
            gossip,
            rpc,
            depth,
            max_peers,
            timeout,
            bootstrap,
            topic,
            topic_secret,
            no_default_bootstrap,
            no_default_topic,
            no_relay,
            no_mdns,
            dht,
            node,
            abuse,
        }) => {
            assert!(!gossip);
            assert!(!rpc);
            assert_eq!(depth, 1);
            assert_eq!(max_peers, 1000);
            assert_eq!(timeout, 30);
            assert_eq!(bootstrap, [] as [String; 0]);
            assert!(topic.is_none());
            assert!(topic_secret.is_none());
            assert!(!no_default_bootstrap);
            assert!(!no_default_topic);
            assert!(!no_relay);
            assert!(!no_mdns);
            assert!(!dht);
            assert!(node.is_none());
            assert!(!abuse);
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_gossip_mode() {
    let cli = parse_on_big_stack([
        "id",
        "peers",
        "--gossip",
        "--topic",
        "my-net",
        "--topic-secret",
        "s3cret",
    ]);
    match cli.command {
        Some(Command::Peers {
            gossip,
            rpc,
            topic,
            topic_secret,
            ..
        }) => {
            assert!(gossip);
            assert!(!rpc);
            assert_eq!(topic, Some("my-net".to_owned()));
            assert_eq!(topic_secret, Some("s3cret".to_owned()));
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_abuse_flag() {
    let cli = parse_on_big_stack(["id", "peers", "--abuse"]);
    match cli.command {
        Some(Command::Peers { abuse, .. }) => assert!(abuse),
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_rpc_with_depth() {
    let cli = parse_on_big_stack(["id", "peers", "--rpc", "--depth", "3", "--max-peers", "50"]);
    match cli.command {
        Some(Command::Peers {
            rpc,
            gossip,
            depth,
            max_peers,
            ..
        }) => {
            assert!(rpc);
            assert!(!gossip);
            assert_eq!(depth, 3);
            assert_eq!(max_peers, 50);
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_peers_depth_rejects_negative_inline_value() {
    let err = try_parse_on_big_stack(["id", "peers", "--depth=-1"]).unwrap_err();
    assert!(
        err.to_string().contains("depth"),
        "error should name depth: {err}"
    );
}

#[test]
fn test_cli_peers_depth_rejects_negative_separate_value() {
    let err = try_parse_on_big_stack(["id", "peers", "--depth", "-1"]).unwrap_err();
    assert!(
        err.to_string().contains("depth"),
        "error should name depth: {err}"
    );
}

#[test]
fn test_cli_peers_depth_repeated_parse_sequence() {
    // A sequence of derived Clap command parses overflows libtest's small
    // default test-thread stack, although each invocation passes alone. Run
    // the repeated sequence with an 8 MiB CLI-sized stack so it checks the
    // parser inputs without failing on the test harness's stack limit.
    std::thread::Builder::new()
        .name("id-cli-peers-depth".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            for argv in [
                vec!["id", "peers", "--depth=-1"],
                vec!["id", "peers", "--depth", "-1"],
            ] {
                let err = try_parse_on_big_stack(argv).unwrap_err();
                assert!(
                    err.to_string().contains("depth"),
                    "error should name depth: {err}"
                );
            }

            assert_peers_depth("0", 0);
            assert_peers_depth("1", 1);
            assert_peers_depth("2", 2);
        })
        .expect("start CLI-sized parser test thread")
        .join()
        .expect("CLI depth parser sequence should not overflow its stack");
}

#[test]
fn test_cli_peers_depth_accepts_zero() {
    assert_peers_depth("0", 0);
}

#[test]
fn test_cli_peers_depth_accepts_one() {
    assert_peers_depth("1", 1);
}

#[test]
fn test_cli_peers_depth_accepts_two() {
    assert_peers_depth("2", 2);
}

fn assert_peers_depth(input: &str, expected: i32) {
    let cli = try_parse_on_big_stack(["id", "peers", "--depth", input]).unwrap();
    match cli.command {
        Some(Command::Peers { depth, .. }) => assert_eq!(depth, expected),
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_with_node() {
    let node_id = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let cli = parse_on_big_stack(["id", "peers", node_id]);
    match cli.command {
        Some(Command::Peers { node, .. }) => {
            assert_eq!(node, Some(node_id.to_owned()));
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_with_bootstrap() {
    let cli = parse_on_big_stack(["id", "peers", "--gossip", "--bootstrap", "abc123,def456"]);
    match cli.command {
        Some(Command::Peers { bootstrap, .. }) => {
            assert_eq!(bootstrap, vec!["abc123", "def456"]);
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_get_hash() {
    let cli = parse_on_big_stack(["id", "get-hash", "abc123", "output.txt"]);
    match cli.command {
        Some(Command::GetHash { hash, output }) => {
            assert_eq!(hash, "abc123");
            assert_eq!(output, "output.txt");
        }
        _ => panic!("Expected GetHash command"),
    }
}

#[test]
fn test_cli_parse_put_hash() {
    let cli = parse_on_big_stack(["id", "put-hash", "file.txt"]);
    match cli.command {
        Some(Command::PutHash { source }) => {
            assert_eq!(source, "file.txt");
        }
        _ => panic!("Expected PutHash command"),
    }
}

#[test]
fn test_cli_parse_doc_content() {
    let cli = parse_on_big_stack(["id", "doc", "content", "abc123"]);
    match cli.command {
        Some(Command::Doc {
            command: DocCommand::Content { document, output },
            ..
        }) => {
            assert_eq!(document, "abc123");
            assert_eq!(output, "-");
        }
        _ => panic!("Expected Doc::Content command"),
    }

    let cli = parse_on_big_stack(["id", "doc", "content", "abc123", "out.txt"]);
    match cli.command {
        Some(Command::Doc {
            command: DocCommand::Content { document, output },
            ..
        }) => {
            assert_eq!(document, "abc123");
            assert_eq!(output, "out.txt");
        }
        _ => panic!("Expected Doc::Content command"),
    }
}

#[test]
fn test_cli_parse_talk_post_and_list() {
    let cli = parse_on_big_stack([
        "id",
        "talk",
        "post",
        "abc123",
        "needs a source",
        "--supersedes",
        "content/raw-blake3-256.00",
    ]);
    match cli.command {
        Some(Command::Talk {
            json,
            command:
                TalkCommand::Post {
                    object,
                    body,
                    reply_to,
                    supersedes,
                },
        }) => {
            assert!(!json);
            assert_eq!(object, "abc123");
            assert_eq!(body, "needs a source");
            assert_eq!(reply_to, None);
            assert_eq!(supersedes.as_deref(), Some("content/raw-blake3-256.00"));
        }
        _ => panic!("Expected Talk::Post command"),
    }

    // `--json` is global to `talk`: it may follow the subcommand.
    let cli = parse_on_big_stack(["id", "talk", "list", "abc123", "--json"]);
    match cli.command {
        Some(Command::Talk {
            json,
            command: TalkCommand::List { object },
        }) => {
            assert!(json);
            assert_eq!(object, "abc123");
        }
        _ => panic!("Expected Talk::List command"),
    }

    // A post needs its body.
    assert!(try_parse_on_big_stack(["id", "talk", "post", "abc123"]).is_err());
}

#[test]
fn test_cli_parse_talk_thread_steps() {
    let cli = parse_on_big_stack([
        "id",
        "talk",
        "propose",
        "group1",
        "object1/key1",
        "--base",
        "rev1",
        "--content",
        "blob1/key1",
        "--thread",
        "thread1",
    ]);
    match cli.command {
        Some(Command::Talk {
            command:
                TalkCommand::Propose {
                    group,
                    object,
                    base,
                    content,
                    thread,
                    supersedes,
                },
            ..
        }) => {
            assert_eq!(group, "group1");
            assert_eq!(object, "object1/key1");
            assert_eq!(base, "rev1");
            assert_eq!(content, "blob1/key1");
            assert_eq!(thread, "thread1");
            assert_eq!(supersedes, None);
        }
        _ => panic!("Expected Talk::Propose command"),
    }

    let cli = parse_on_big_stack(["id", "talk", "resolve", "group1", "thread1", "--no-action"]);
    match cli.command {
        Some(Command::Talk {
            command:
                TalkCommand::Resolve {
                    edit,
                    object,
                    decision,
                    no_action,
                    ..
                },
            ..
        }) => {
            assert!(no_action);
            assert_eq!((edit, object, decision), (None, None, None));
        }
        _ => panic!("Expected Talk::Resolve command"),
    }
    // An edit names its object, and the outcomes exclude each other.
    assert!(try_parse_on_big_stack(["id", "talk", "resolve", "g", "t", "--edit", "e"]).is_err());
    assert!(
        try_parse_on_big_stack([
            "id",
            "talk",
            "resolve",
            "g",
            "t",
            "--decision",
            "b",
            "--no-action"
        ])
        .is_err()
    );

    let cli = parse_on_big_stack([
        "id",
        "talk",
        "accept",
        "group1",
        "proposal1",
        "edit.md",
        "--media-type",
        "text/markdown",
        "--parent",
        "rev1",
        "--parent",
        "rev2",
    ]);
    match cli.command {
        Some(Command::Talk {
            command:
                TalkCommand::Accept {
                    proposal,
                    file,
                    media_type,
                    parents,
                    ..
                },
            ..
        }) => {
            assert_eq!(proposal, "proposal1");
            assert_eq!(file, std::path::PathBuf::from("edit.md"));
            assert_eq!(media_type, "text/markdown");
            assert_eq!(parents, vec!["rev1".to_owned(), "rev2".to_owned()]);
        }
        _ => panic!("Expected Talk::Accept command"),
    }

    let cli = parse_on_big_stack(["id", "talk", "threads", "group1", "--json"]);
    match cli.command {
        Some(Command::Talk {
            json,
            command: TalkCommand::Threads { group },
        }) => {
            assert!(json);
            assert_eq!(group, "group1");
        }
        _ => panic!("Expected Talk::Threads command"),
    }
}

#[test]
fn test_cli_verify() {
    // Verify CLI structure is valid
    on_big_stack(|| Cli::command().debug_assert());
}

#[test]
fn test_cli_rejects_zero_result_limits() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            // #3059: an explicit zero limit is an error at the CLI boundary, never a
            // silent empty result (find/search/show/peek share the flag pair).
            for cmd in ["find", "search", "show", "peek"] {
                assert!(
                    try_parse_on_big_stack(["id", cmd, "--first", "0", "query"]).is_err(),
                    "{cmd} --first 0 must be rejected"
                );
                assert!(
                    try_parse_on_big_stack(["id", cmd, "--last", "0", "query"]).is_err(),
                    "{cmd} --last 0 must be rejected"
                );
            }
            assert!(try_parse_on_big_stack(["id", "peek", "--lines", "0", "query"]).is_err());
            assert!(try_parse_on_big_stack(["id", "peek", "-n", "0", "query"]).is_err());
            // Bare flags keep their defaults (1 / 1 / 5 lines).
            assert!(try_parse_on_big_stack(["id", "find", "query", "--first"]).is_ok());
            assert!(try_parse_on_big_stack(["id", "find", "query", "--last"]).is_ok());
            assert!(try_parse_on_big_stack(["id", "peek", "query"]).is_ok());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn test_cli_rejects_first_and_last_together() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            assert!(
                try_parse_on_big_stack(["id", "show", "--first", "2", "--last", "3", "query"])
                    .is_err()
            );
            assert!(
                try_parse_on_big_stack(["id", "peek", "--first", "2", "--last", "3", "query"])
                    .is_err()
            );
            assert!(
                try_parse_on_big_stack(["id", "find", "--first", "2", "--last", "3", "query"])
                    .is_err()
            );
            assert!(
                try_parse_on_big_stack(["id", "search", "--first", "2", "--last", "3", "query"])
                    .is_err()
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

// Tests for Show command
#[test]
fn test_cli_parse_show() {
    let cli = parse_on_big_stack(["id", "show", "query"]);
    match cli.command {
        Some(Command::Show {
            queries,
            name,
            all,
            output,
            first,
            last,
            exclude,
            ..
        }) => {
            assert_eq!(queries, vec!["query"]);
            assert!(!name);
            assert!(!all);
            assert!(output.is_none());
            assert!(first.is_none());
            assert!(last.is_none());
            assert_eq!(exclude, [] as [String; 0]);
        }
        _ => panic!("Expected Show command"),
    }
}

#[test]
fn test_cli_parse_show_alias_view() {
    let cli = parse_on_big_stack(["id", "view", "query"]);
    assert!(matches!(cli.command, Some(Command::Show { .. })));
}

#[test]
fn test_cli_parse_show_with_all() {
    let cli = parse_on_big_stack(["id", "show", "--all", "query"]);
    match cli.command {
        Some(Command::Show { all, .. }) => {
            assert!(all);
        }
        _ => panic!("Expected Show command"),
    }
}

#[test]
fn test_cli_parse_show_with_output() {
    let cli = parse_on_big_stack(["id", "show", "-o", "output.txt", "query"]);
    match cli.command {
        Some(Command::Show { output, .. }) => {
            assert_eq!(output, Some("output.txt".to_owned()));
        }
        _ => panic!("Expected Show command"),
    }
}

#[test]
fn test_cli_parse_show_with_filters() {
    let cli = parse_on_big_stack([
        "id",
        "show",
        "--first",
        "3",
        "--exclude",
        ".bak",
        "--exclude",
        ".tmp",
        "query",
    ]);
    match cli.command {
        Some(Command::Show { first, exclude, .. }) => {
            assert_eq!(first, Some(3));
            assert_eq!(exclude, vec![".bak", ".tmp"]);
        }
        _ => panic!("Expected Show command"),
    }
}

// Tests for Peek command
#[test]
fn test_cli_parse_peek() {
    let cli = parse_on_big_stack(["id", "peek", "query"]);
    match cli.command {
        Some(Command::Peek {
            queries,
            lines,
            head_only,
            tail_only,
            chars,
            words,
            quiet,
            ..
        }) => {
            assert_eq!(queries, vec!["query"]);
            assert_eq!(lines, 5); // default
            assert!(!head_only);
            assert!(!tail_only);
            assert!(!chars);
            assert!(!words);
            assert!(!quiet);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_with_lines() {
    let cli = parse_on_big_stack(["id", "peek", "-n", "10", "query"]);
    match cli.command {
        Some(Command::Peek { lines, .. }) => {
            assert_eq!(lines, 10);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_head_only() {
    let cli = parse_on_big_stack(["id", "peek", "--head-only", "query"]);
    match cli.command {
        Some(Command::Peek {
            head_only,
            tail_only,
            ..
        }) => {
            assert!(head_only);
            assert!(!tail_only);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_tail_only() {
    let cli = parse_on_big_stack(["id", "peek", "--tail-only", "query"]);
    match cli.command {
        Some(Command::Peek {
            head_only,
            tail_only,
            ..
        }) => {
            assert!(!head_only);
            assert!(tail_only);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_chars() {
    let cli = parse_on_big_stack(["id", "peek", "--chars", "-n", "100", "query"]);
    match cli.command {
        Some(Command::Peek {
            chars,
            words,
            lines,
            ..
        }) => {
            assert!(chars);
            assert!(!words);
            assert_eq!(lines, 100);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_words() {
    let cli = parse_on_big_stack(["id", "peek", "--words", "-n", "50", "query"]);
    match cli.command {
        Some(Command::Peek {
            chars,
            words,
            lines,
            ..
        }) => {
            assert!(!chars);
            assert!(words);
            assert_eq!(lines, 50);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_quiet() {
    let cli = parse_on_big_stack(["id", "peek", "-q", "query"]);
    match cli.command {
        Some(Command::Peek { quiet, .. }) => {
            assert!(quiet);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_with_output() {
    let cli = parse_on_big_stack(["id", "peek", "-o", "output.txt", "query"]);
    match cli.command {
        Some(Command::Peek { output, .. }) => {
            assert_eq!(output, Some("output.txt".to_owned()));
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_all() {
    let cli = parse_on_big_stack(["id", "peek", "--all", "query"]);
    match cli.command {
        Some(Command::Peek { all, .. }) => {
            assert!(all);
        }
        _ => panic!("Expected Peek command"),
    }
}

#[test]
fn test_cli_parse_peek_with_filters() {
    let cli = parse_on_big_stack(["id", "peek", "--first", "2", "--exclude", ".bak", "query"]);
    match cli.command {
        Some(Command::Peek { first, exclude, .. }) => {
            assert_eq!(first, Some(2));
            assert_eq!(exclude, vec![".bak"]);
        }
        _ => panic!("Expected Peek command"),
    }
}

// Tests for find/search with new flags
#[test]
fn test_cli_parse_find_with_first() {
    let cli = parse_on_big_stack(["id", "find", "--first", "3", "query"]);
    match cli.command {
        Some(Command::Find { first, .. }) => {
            assert_eq!(first, Some(3));
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_first_default() {
    // When --first is at the end, it uses the default value
    let cli = parse_on_big_stack(["id", "find", "query", "--first"]);
    match cli.command {
        Some(Command::Find { first, .. }) => {
            assert_eq!(first, Some(1)); // default missing value
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_last() {
    let cli = parse_on_big_stack(["id", "find", "--last", "5", "query"]);
    match cli.command {
        Some(Command::Find { last, .. }) => {
            assert_eq!(last, Some(5));
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_last_default() {
    // When --last is at the end, it uses the default value
    let cli = parse_on_big_stack(["id", "find", "query", "--last"]);
    match cli.command {
        Some(Command::Find { last, .. }) => {
            assert_eq!(last, Some(1)); // default missing value
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_count() {
    let cli = parse_on_big_stack(["id", "find", "--count", "query"]);
    match cli.command {
        Some(Command::Find { count, .. }) => {
            assert!(count);
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_find_with_exclude() {
    let cli = parse_on_big_stack([
        "id",
        "find",
        "--exclude",
        ".bak",
        "--exclude",
        ".tmp",
        "query",
    ]);
    match cli.command {
        Some(Command::Find { exclude, .. }) => {
            assert_eq!(exclude, vec![".bak", ".tmp"]);
        }
        _ => panic!("Expected Find command"),
    }
}

#[test]
fn test_cli_parse_search_with_first() {
    let cli = parse_on_big_stack(["id", "search", "--first", "3", "query"]);
    match cli.command {
        Some(Command::Search { first, .. }) => {
            assert_eq!(first, Some(3));
        }
        _ => panic!("Expected Search command"),
    }
}

#[test]
fn test_cli_parse_search_with_last() {
    let cli = parse_on_big_stack(["id", "search", "--last", "5", "query"]);
    match cli.command {
        Some(Command::Search { last, .. }) => {
            assert_eq!(last, Some(5));
        }
        _ => panic!("Expected Search command"),
    }
}

#[test]
fn test_cli_parse_search_with_count() {
    let cli = parse_on_big_stack(["id", "search", "--count", "query"]);
    match cli.command {
        Some(Command::Search { count, .. }) => {
            assert!(count);
        }
        _ => panic!("Expected Search command"),
    }
}

#[test]
fn test_cli_parse_search_with_exclude() {
    let cli = parse_on_big_stack([
        "id",
        "search",
        "--exclude",
        ".bak",
        "--exclude",
        ".tmp",
        "query",
    ]);
    match cli.command {
        Some(Command::Search { exclude, .. }) => {
            assert_eq!(exclude, vec![".bak", ".tmp"]);
        }
        _ => panic!("Expected Search command"),
    }
}

#[test]
fn test_cli_parse_find_combined_options() {
    let cli = parse_on_big_stack([
        "id",
        "find",
        "--first",
        "10",
        "--exclude",
        ".bak",
        "--count",
        "query",
    ]);
    match cli.command {
        Some(Command::Find {
            first,
            count,
            exclude,
            ..
        }) => {
            assert_eq!(first, Some(10));
            assert!(count);
            assert_eq!(exclude, vec![".bak"]);
        }
        _ => panic!("Expected Find command"),
    }
}

// Tests for new discovery flags
#[test]
fn test_cli_parse_serve_no_gossip() {
    let cli = parse_on_big_stack(["id", "serve", "--no-gossip"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs { no_gossip, .. } = args;
            assert!(no_gossip);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_serve_gossip_overrides_are_explicit_and_mutually_exclusive() {
    assert!(try_parse_on_big_stack(["id", "serve", "--gossip"]).is_ok());
    assert!(try_parse_on_big_stack(["id", "serve", "--gossip", "--no-gossip"]).is_err());
}

#[test]
fn test_cli_parse_serve_no_default_bootstrap() {
    let cli = parse_on_big_stack(["id", "serve", "--no-default-bootstrap"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                no_default_bootstrap,
                ..
            } = args;
            assert!(no_default_bootstrap);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_serve_no_default_topic() {
    let cli = parse_on_big_stack(["id", "serve", "--no-default-topic"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                no_default_topic, ..
            } = args;
            assert!(no_default_topic);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_rejects_serve_replace_defaults() {
    assert!(try_parse_on_big_stack(["id", "serve", "--replace-defaults"]).is_err());
}

#[test]
fn test_cli_rejects_top_level_ls() {
    // CLI-1 (#13363): top-level `list` has no `ls` alias in the clap
    // parser; `ls` exists only in the REPL and on `tag list`.
    assert!(try_parse_on_big_stack(["id", "ls"]).is_err());
}

#[test]
fn test_cli_parses_match_audit() {
    // CLI-10 (#13363): `match-audit` parses in every build, like
    // `world`; a build without the `sandbox` feature rejects it at
    // dispatch time instead of at parse time.
    let cli = try_parse_on_big_stack(["id", "match-audit", "verify", "log.bin"])
        .expect("match-audit verify should parse");
    assert!(matches!(
        cli.command,
        Some(Command::MatchAudit(MatchAuditCommand::Verify { .. }))
    ));
}

#[test]
fn test_cli_parse_serve_all_new_flags() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--no-gossip",
        "--no-default-bootstrap",
        "--no-default-topic",
        "--no-mdns",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                no_gossip,
                no_default_bootstrap,
                no_default_topic,
                no_mdns,
                ..
            } = args;
            assert!(no_gossip);
            assert!(no_default_bootstrap);
            assert!(no_default_topic);
            assert!(no_mdns);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_peers_no_default_bootstrap() {
    let cli = parse_on_big_stack(["id", "peers", "--gossip", "--no-default-bootstrap"]);
    match cli.command {
        Some(Command::Peers {
            no_default_bootstrap,
            ..
        }) => {
            assert!(no_default_bootstrap);
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_no_default_topic() {
    let cli = parse_on_big_stack(["id", "peers", "--gossip", "--no-default-topic"]);
    match cli.command {
        Some(Command::Peers {
            no_default_topic, ..
        }) => {
            assert!(no_default_topic);
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_rejects_peers_replace_defaults() {
    assert!(try_parse_on_big_stack(["id", "peers", "--gossip", "--replace-defaults"]).is_err());
}

#[test]
fn test_cli_parse_serve_no_mdns() {
    let cli = parse_on_big_stack(["id", "serve", "--no-mdns"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs { no_mdns, .. } = args;
            assert!(no_mdns);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_serve_dht() {
    let cli = parse_on_big_stack(["id", "serve", "--dht"]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs { dht, .. } = args;
            assert!(dht);
        }
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_peers_no_mdns() {
    let cli = parse_on_big_stack(["id", "peers", "--no-mdns"]);
    match cli.command {
        Some(Command::Peers { no_mdns, .. }) => {
            assert!(no_mdns);
        }
        _ => panic!("Expected Peers command"),
    }
}

#[test]
fn test_cli_parse_peers_dht() {
    // Oracle: S5.16 — DHT is strictly opt-in (false by default, true only with --dht).
    let default_cli = parse_on_big_stack(["id", "peers"]);
    match default_cli.command {
        Some(Command::Peers { dht, no_mdns, .. }) => {
            assert!(!dht);
            assert!(!no_mdns);
        }
        _ => panic!("Expected Peers command"),
    }
    let dht_cli = parse_on_big_stack(["id", "peers", "--dht"]);
    match dht_cli.command {
        Some(Command::Peers { dht, .. }) => {
            assert!(dht);
        }
        _ => panic!("Expected Peers command"),
    }
}

// ========================================================================
// Tag command and alias tests
// ========================================================================

#[test]
fn test_cli_parse_tag_set() {
    let cli = parse_on_big_stack(["id", "tag", "set", "README.md", "priority", "high"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Set {
            file, key, value, ..
        })) => {
            assert_eq!(file, "README.md");
            assert_eq!(key, "priority");
            assert_eq!(value, Some("high".to_owned()));
        }
        _ => panic!("Expected Tag Set command"),
    }
}

#[test]
fn test_cli_parse_tag_set_without_value() {
    let cli = parse_on_big_stack(["id", "tag", "set", "README.md", "pinned"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Set {
            file, key, value, ..
        })) => {
            assert_eq!(file, "README.md");
            assert_eq!(key, "pinned");
            assert!(value.is_none());
        }
        _ => panic!("Expected Tag Set command"),
    }
}

#[test]
fn test_cli_parse_tag_set_alias_add() {
    let cli = parse_on_big_stack(["id", "tag", "add", "file.txt", "label", "rust"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Set {
            file, key, value, ..
        })) => {
            assert_eq!(file, "file.txt");
            assert_eq!(key, "label");
            assert_eq!(value, Some("rust".to_owned()));
        }
        _ => panic!("Expected Tag Set (via add alias)"),
    }
}

#[test]
fn test_cli_parse_tag_del() {
    let cli = parse_on_big_stack(["id", "tag", "del", "file.txt", "label", "rust"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Del {
            file, key, value, ..
        })) => {
            assert_eq!(file, "file.txt");
            assert_eq!(key, "label");
            assert_eq!(value, Some("rust".to_owned()));
        }
        _ => panic!("Expected Tag Del command"),
    }
}

#[test]
fn test_cli_parse_tag_del_without_value() {
    let cli = parse_on_big_stack(["id", "tag", "del", "file.txt", "pinned"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Del {
            file, key, value, ..
        })) => {
            assert_eq!(file, "file.txt");
            assert_eq!(key, "pinned");
            assert!(value.is_none());
        }
        _ => panic!("Expected Tag Del command"),
    }
}

#[test]
fn test_cli_parse_tag_del_aliases() {
    for alias in ["del", "rm", "remove", "rem", "delete", "unset"] {
        let cli = parse_on_big_stack(["id", "tag", alias, "file.txt", "key"]);
        assert!(
            matches!(cli.command, Some(Command::Tag(TagCommand::Del { .. }))),
            "alias '{alias}' should parse as Tag Del"
        );
    }
}

#[test]
fn test_cli_parse_tag_list() {
    let cli = parse_on_big_stack(["id", "tag", "list"]);
    match cli.command {
        Some(Command::Tag(TagCommand::List { file, .. })) => {
            assert!(file.is_none());
        }
        _ => panic!("Expected Tag List command"),
    }
}

#[test]
fn test_cli_parse_tag_list_with_file() {
    let cli = parse_on_big_stack(["id", "tag", "list", "README.md"]);
    match cli.command {
        Some(Command::Tag(TagCommand::List { file, .. })) => {
            assert_eq!(file, Some("README.md".to_owned()));
        }
        _ => panic!("Expected Tag List command"),
    }
}

#[test]
fn test_cli_parse_tag_list_alias_ls() {
    let cli = parse_on_big_stack(["id", "tag", "ls"]);
    assert!(matches!(
        cli.command,
        Some(Command::Tag(TagCommand::List { .. }))
    ));
}

#[test]
fn test_cli_parse_tag_search() {
    let cli = parse_on_big_stack(["id", "tag", "search", "priority"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Search { query, .. })) => {
            assert_eq!(query, vec!["priority"]);
        }
        _ => panic!("Expected Tag Search command"),
    }
}

#[test]
fn test_cli_parse_tag_search_with_value() {
    let cli = parse_on_big_stack(["id", "tag", "search", "priority:high"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Search { query, .. })) => {
            assert_eq!(query, vec!["priority:high"]);
        }
        _ => panic!("Expected Tag Search command"),
    }
}

#[test]
fn test_cli_parse_tag_search_multi_terms() {
    let cli = parse_on_big_stack(["id", "tag", "search", "name:", ":high"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Search { query, .. })) => {
            assert_eq!(query, vec!["name:", ":high"]);
        }
        _ => panic!("Expected Tag Search command"),
    }
}

#[test]
fn test_cli_parse_tag_search_alias_find() {
    let cli = parse_on_big_stack(["id", "tag", "find", "label"]);
    assert!(matches!(
        cli.command,
        Some(Command::Tag(TagCommand::Search { .. }))
    ));
}

#[test]
fn test_cli_parse_label_alias() {
    // "label" should work as alias for "tag"
    let cli = parse_on_big_stack(["id", "label", "set", "file.txt", "key", "val"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Set {
            file, key, value, ..
        })) => {
            assert_eq!(file, "file.txt");
            assert_eq!(key, "key");
            assert_eq!(value, Some("val".to_owned()));
        }
        _ => panic!("Expected Tag Set via 'label' alias"),
    }
}

#[test]
fn test_cli_parse_link_alias() {
    // "link" should work as alias for "tag"
    let cli = parse_on_big_stack(["id", "link", "set", "file.txt", "key", "val"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Set {
            file, key, value, ..
        })) => {
            assert_eq!(file, "file.txt");
            assert_eq!(key, "key");
            assert_eq!(value, Some("val".to_owned()));
        }
        _ => panic!("Expected Tag Set via 'link' alias"),
    }
}

#[test]
fn test_cli_parse_label_del() {
    let cli = parse_on_big_stack(["id", "label", "del", "file.txt", "key"]);
    assert!(
        matches!(cli.command, Some(Command::Tag(TagCommand::Del { .. }))),
        "label del should parse as Tag Del"
    );
}

#[test]
fn test_cli_parse_link_list() {
    let cli = parse_on_big_stack(["id", "link", "list"]);
    assert!(
        matches!(cli.command, Some(Command::Tag(TagCommand::List { .. }))),
        "link list should parse as Tag List"
    );
}

#[test]
fn test_cli_parse_label_search() {
    let cli = parse_on_big_stack(["id", "label", "search", "priority"]);
    assert!(
        matches!(cli.command, Some(Command::Tag(TagCommand::Search { .. }))),
        "label search should parse as Tag Search"
    );
}

#[test]
fn test_cli_parse_world_mail_flags() {
    let smtp = [
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "x",
        "--world-mail-smtp",
        "127.0.0.1:25",
        "--world-mail-from",
        "id@example.test",
    ];
    let cli = match try_parse_on_big_stack(smtp) {
        Ok(cli) => cli,
        Err(error) => panic!("smtp mail with a sender should parse: {error}"),
    };
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                world_mail_smtp,
                world_mail_from,
                ..
            } = args;
            assert_eq!(world_mail_smtp, Some("127.0.0.1:25".parse().unwrap()));
            assert_eq!(world_mail_from.as_deref(), Some("id@example.test"));
        }
        _ => panic!("Expected Serve command"),
    }
    let refused = |args: &[&str]| {
        let mut full = vec!["id", "serve", "--world", "--world-admin-token", "x"];
        full.extend_from_slice(args);
        try_parse_on_big_stack(full).is_err()
    };
    assert!(
        refused(&["--world-mail-smtp", "127.0.0.1:25"]),
        "needs a sender"
    );
    assert!(
        refused(&["--world-mail-from", "id@example.test"]),
        "needs a relay"
    );
    assert!(refused(&[
        "--world-mail-smtp",
        "127.0.0.1:25",
        "--world-mail-from",
        "id@example.test",
        "--world-mail-outbox",
        "/tmp/mail",
    ]));
    assert!(refused(&[
        "--world-mail-smtp",
        "127.0.0.1:25",
        "--world-mail-from",
        "id@example.test",
        "--world-mail-command",
        "/bin/true",
    ]));
    assert!(refused(&[
        "--world-mail-outbox",
        "/tmp/mail",
        "--world-mail-command",
        "/bin/true"
    ]));
    assert!(
        try_parse_on_big_stack([
            "id",
            "serve",
            "--world-mail-smtp",
            "127.0.0.1:25",
            "--world-mail-from",
            "x@y.z"
        ])
        .is_err(),
        "mail needs --world"
    );
    assert!(
        try_parse_on_big_stack([
            "id",
            "serve",
            "--world",
            "--world-mail-smtp",
            "not-an-address",
            "--world-mail-from",
            "x@y.z"
        ])
        .is_err()
    );
}

#[test]
fn test_cli_parse_serve_web_listen_repeatable() {
    // #2145: --web-listen is repeatable and parses each IP:PORT.
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--web",
        "--web-listen",
        "127.0.0.1:4001",
        "--web-listen",
        "[::1]:4002",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs { web_listen, .. } = args;
            assert_eq!(
                web_listen,
                vec![
                    "127.0.0.1:4001".parse::<SocketAddr>().unwrap(),
                    "[::1]:4002".parse::<SocketAddr>().unwrap(),
                ]
            );
        }
        _ => panic!("Expected Serve command"),
    }
    // A malformed listener is a parse error, not a silent skip.
    assert!(try_parse_on_big_stack(["id", "serve", "--web-listen", "nope"]).is_err());
}

#[test]
fn test_cli_parse_serve_security_flags() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--bind",
        "0.0.0.0",
        "--web-token",
        "t0k",
        "--web",
        "--world",
        "--world-admin-token",
        "admin",
        "--allow-node",
        "aa,bb",
        "--allow-node",
        "cc",
        "--open-writes",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => {
            let ServeArgs {
                bind,
                web_token,
                web,
                world,
                world_admin_token,
                allow_node,
                open_writes,
                ..
            } = args;
            assert!(bind.is_unspecified());
            assert_eq!(web_token.as_deref(), Some("t0k"));
            assert!(web);
            assert!(world);
            assert_eq!(world_admin_token.as_deref(), Some("admin"));
            assert_eq!(allow_node, vec!["aa", "bb", "cc"]);
            assert!(open_writes);
        }
        _ => panic!("Expected Serve command"),
    }
    // Over Iroh the lobby needs no web server.
    assert!(try_parse_on_big_stack(["id", "serve", "--world", "--world-admin-token", "x"]).is_ok());
    // `--world` is refused before serve starts when its prerequisites are
    // missing (clap requirement plus the serve-time validation).
    assert!(try_parse_on_big_stack(["id", "serve", "--world"]).is_err());
    assert!(
        try_parse_on_big_stack(["id", "serve", "--web", "--world"]).is_err(),
        "an empty admin secret must not be accepted"
    );
}

#[test]
fn source_only_mode_is_opt_in_and_requires_world_mode() {
    let parsed = try_parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "admin",
        "--world-source-only",
    ])
    .unwrap();
    match parsed.command {
        Some(Command::Serve(args)) => assert!(args.world_source_only),
        _ => panic!("Expected Serve command"),
    }
    assert!(try_parse_on_big_stack(["id", "serve", "--world-source-only"]).is_err());
    assert!(
        try_parse_on_big_stack([
            "id",
            "serve",
            "--world",
            "--world-admin-token",
            "admin",
            "--world-source-only",
            "--world-module",
            "trusted.wasm",
        ])
        .is_err()
    );
}

#[test]
fn module_trust_keys_are_repeatable_and_require_world_mode() {
    let first = "11".repeat(32);
    let second = "22".repeat(32);
    let parsed = try_parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "admin",
        "--world-module-trust-key",
        &first,
        "--world-module-trust-key",
        &second,
    ])
    .unwrap();
    match parsed.command {
        Some(Command::Serve(args)) => {
            assert_eq!(args.world_module_trust_keys, vec![first.clone(), second])
        }
        _ => panic!("Expected Serve command"),
    }
    assert!(try_parse_on_big_stack(["id", "serve", "--world-module-trust-key", &first]).is_err());
}

#[test]
fn test_cli_parse_web_cookie_secure() {
    match parse_on_big_stack(["id", "serve", "--web", "--web-cookie-secure"]).command {
        Some(Command::Serve(args)) => assert!(args.web_cookie_secure),
        _ => panic!("Expected Serve command"),
    }
    match parse_on_big_stack(["id", "serve", "--web"]).command {
        Some(Command::Serve(args)) => assert!(!args.web_cookie_secure),
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_gallery_dir_and_publish() {
    match parse_on_big_stack(["id", "serve", "--web", "--gallery-dir", "/srv/gallery"]).command {
        Some(Command::Serve(args)) => assert_eq!(
            args.gallery_dir.as_deref(),
            Some(std::path::Path::new("/srv/gallery"))
        ),
        _ => panic!("Expected Serve command"),
    }
    match parse_on_big_stack(["id", "serve", "--web"]).command {
        Some(Command::Serve(args)) => assert!(args.gallery_dir.is_none()),
        _ => panic!("Expected Serve command"),
    }
    match parse_on_big_stack([
        "id",
        "serve",
        "--gallery-dir",
        "/srv/gallery",
        "--gallery-accept-publish",
    ])
    .command
    {
        Some(Command::Serve(args)) => {
            assert!(
                args.gallery_dir.is_some(),
                "the Iroh registry needs no --web"
            );
            assert!(args.gallery_accept_publish);
        }
        _ => panic!("Expected Serve command"),
    }
    assert!(try_parse_on_big_stack(["id", "serve", "--gallery-accept-publish"]).is_err());
}

#[test]
fn test_cli_parse_serve_registry_lists() {
    match parse_on_big_stack([
        "id",
        "serve",
        "--web",
        "--registry-list",
        "/lists",
        "--registry-list",
        "/more.registry",
        "--registry-key",
        "ab",
    ])
    .command
    {
        Some(Command::Serve(args)) => {
            assert_eq!(args.registry_lists.len(), 2);
            assert_eq!(args.registry_keys, ["ab"]);
        }
        _ => panic!("Expected Serve command"),
    }
    assert!(
        try_parse_on_big_stack(["id", "serve", "--registry-list", "/lists"]).is_err(),
        "the registry endpoint is a web surface"
    );
    assert!(
        try_parse_on_big_stack(["id", "serve", "--web", "--registry-key", "ab"]).is_err(),
        "a registry key needs a list to filter"
    );
}

#[test]
fn test_cli_parse_world_boot_window() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "x",
        "--world-boot-window-secs",
        "0",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => assert_eq!(args.world_boot_window_secs, 0),
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_world_max_per_account() {
    // #1067 F12.10: opt-in per-account world quota, `0` keeps the
    // unconfigured hub's behaviour.
    let cli = parse_on_big_stack(["id", "serve", "--world", "--world-admin-token", "x"]);
    match cli.command {
        Some(Command::Serve(args)) => assert_eq!(args.world_max_per_account, 0),
        _ => panic!("Expected Serve command"),
    }
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "x",
        "--world-max-per-account",
        "3",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => assert_eq!(args.world_max_per_account, 3),
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_world_storage_max_per_account() {
    // #1067 F12.10: opt-in per-account storage quota, `0` keeps the
    // unconfigured hub's behaviour.
    let cli = parse_on_big_stack(["id", "serve", "--world", "--world-admin-token", "x"]);
    match cli.command {
        Some(Command::Serve(args)) => assert_eq!(args.world_storage_max_per_account, 0),
        _ => panic!("Expected Serve command"),
    }
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "x",
        "--world-storage-max-per-account",
        "1073741824",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => assert_eq!(args.world_storage_max_per_account, 1_073_741_824),
        _ => panic!("Expected Serve command"),
    }
}

#[test]
fn test_cli_parse_world_partition() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "x",
        "--world-partition",
        "eu-west",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => {
            assert_eq!(args.world_partition.as_deref(), Some("eu-west"));
        }
        _ => panic!("Expected Serve command"),
    }
    let cli = parse_on_big_stack(["id", "serve", "--world", "--world-admin-token", "x"]);
    match cli.command {
        Some(Command::Serve(args)) => assert!(args.world_partition.is_none()),
        _ => panic!("Expected Serve command"),
    }
    for bad in ["", "EU", "eu/us", "../eu", &"a".repeat(64)] {
        assert!(
            try_parse_on_big_stack(["id", "serve", "--world", "--world-partition", bad]).is_err(),
            "{bad:?}"
        );
    }
    assert!(try_parse_on_big_stack(["id", "serve", "--world-partition", "eu"]).is_err());
    assert!(
        try_parse_on_big_stack([
            "id",
            "serve",
            "--world",
            "--world-host",
            "--world-partition",
            "eu"
        ])
        .is_err()
    );
    assert!(
        try_parse_on_big_stack([
            "id",
            "serve",
            "--world",
            "--ephemeral",
            "--world-partition",
            "eu"
        ])
        .is_err()
    );
}

#[test]
fn test_cli_parse_world_host() {
    let cli = parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "x",
        "--world-host",
    ]);
    match cli.command {
        Some(Command::Serve(args)) => assert!(args.world_host),
        _ => panic!("Expected Serve command"),
    }
    let cli = parse_on_big_stack(["id", "serve", "--world", "--world-admin-token", "x"]);
    match cli.command {
        Some(Command::Serve(args)) => assert!(!args.world_host),
        _ => panic!("Expected Serve command"),
    }
    assert!(try_parse_on_big_stack(["id", "serve", "--world-host"]).is_err());
    assert!(
        try_parse_on_big_stack([
            "id",
            "serve",
            "--world",
            "--world-admin-token",
            "x",
            "--world-host",
            "--ephemeral",
        ])
        .is_err()
    );
}

#[test]
fn test_cli_parse_id_client() {
    let cli = parse_on_big_stack(["id", "id", "--client"]);
    assert!(matches!(cli.command, Some(Command::Id { client: true })));
}

#[test]
fn test_cli_parse_tag_set_binary_inputs() {
    let cli = parse_on_big_stack(["id", "tag", "set", "f", "k", "--value-hex", "deadbeef"]);
    match cli.command {
        Some(Command::Tag(TagCommand::Set {
            value,
            value_hex,
            value_file,
            ..
        })) => {
            assert!(value.is_none());
            assert_eq!(value_hex.as_deref(), Some("deadbeef"));
            assert!(value_file.is_none());
        }
        _ => panic!("Expected Tag Set command"),
    }
    let cli = parse_on_big_stack(["id", "tag", "set", "f", "k", "--value-file", "-"]);
    assert!(matches!(
        cli.command,
        Some(Command::Tag(TagCommand::Set {
            value_file: Some(_),
            ..
        }))
    ));
}

#[test]
fn test_cli_tag_set_value_inputs_conflict() {
    assert!(
        try_parse_on_big_stack(["id", "tag", "set", "f", "k", "v", "--value-hex", "00"]).is_err()
    );
    assert!(
        try_parse_on_big_stack([
            "id",
            "tag",
            "set",
            "f",
            "k",
            "--value-hex",
            "00",
            "--value-file",
            "x"
        ])
        .is_err()
    );
    assert!(
        try_parse_on_big_stack(["id", "tag", "del", "f", "k", "v", "--value-hex", "00"]).is_err()
    );
}

#[test]
fn test_cli_parse_world_sharing_commands() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "cross-world-write",
        &node,
        "on",
        "--admin-token",
        "t",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::CrossWorldWrite(args) => {
                let WorldCrossWorldWriteArgs { mode, .. } = args;
                assert_eq!(mode, "on");
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    let cli = parse_on_big_stack([
        "id",
        "world",
        "force-cross-world-write",
        &node,
        "--admin-token",
        "t",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::ForceCrossWorldWrite(..))
    ));
    let cli = parse_on_big_stack([
        "id",
        "world",
        "file-scope",
        &node,
        "unrestricted",
        "--write-override",
        "on",
        "--admin-token",
        "t",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::FileScope(args) => {
                let WorldFileScopeArgs {
                    scope,
                    write_override,
                    ..
                } = args;
                assert_eq!(scope, "unrestricted");
                assert_eq!(write_override.as_deref(), Some("on"));
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "cross-world-write",
            &node,
            "maybe",
            "--admin-token",
            "t",
        ])
        .is_err()
    );
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "file-scope",
            &node,
            "everywhere",
            "--admin-token",
            "t",
        ])
        .is_err()
    );
}

#[test]
fn test_cli_parse_world_lock_and_tag() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "lock",
        &node,
        "set",
        "--file",
        "locks.toml",
        "--admin-token",
        "t",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Lock(args) => {
                assert_eq!(args.action, "set");
                assert_eq!(
                    args.file.as_deref(),
                    Some(std::path::Path::new("locks.toml"))
                );
                assert_eq!(args.verb, None);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    let cli = parse_on_big_stack([
        "id",
        "world",
        "lock",
        &node,
        "clear",
        "speak",
        "--admin-token",
        "t",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd))
            if matches!(&*cmd, WorldCommand::Lock(args) if args.verb.as_deref() == Some("speak"))
    ));
    let cli = parse_on_big_stack([
        "id",
        "world",
        "lock",
        &node,
        "test",
        "enter",
        "--subject",
        "ada",
        "--scope",
        "join",
        "--scope",
        "builder",
        "--admin-token",
        "t",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Lock(args) => {
                assert_eq!(args.action, "test");
                assert_eq!(args.verb.as_deref(), Some("enter"));
                assert_eq!(args.subject.as_deref(), Some("ada"));
                assert_eq!(args.scopes, vec!["join", "builder"]);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    // `set` needs a file, `clear` a verb, `test` a verb and a subject,
    // and a verb must be a known one.
    for bad in [
        vec!["id", "world", "lock", &node, "set", "--admin-token", "t"],
        vec!["id", "world", "lock", &node, "clear", "--admin-token", "t"],
        vec![
            "id",
            "world",
            "lock",
            &node,
            "test",
            "speak",
            "--admin-token",
            "t",
        ],
        vec![
            "id",
            "world",
            "lock",
            &node,
            "test",
            "--subject",
            "ada",
            "--admin-token",
            "t",
        ],
        vec![
            "id",
            "world",
            "lock",
            &node,
            "clear",
            "dance",
            "--admin-token",
            "t",
        ],
    ] {
        assert!(try_parse_on_big_stack(bad).is_err());
    }
    let cli = parse_on_big_stack([
        "id",
        "world",
        "tag",
        &node,
        "add",
        "ada",
        "muted",
        "--admin-token",
        "t",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Tag(args) => {
                assert_eq!(
                    (
                        args.action.as_str(),
                        args.subject.as_str(),
                        args.tag.as_str()
                    ),
                    ("add", "ada", "muted")
                );
                assert_eq!(args.petnames, None);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    // Petnames come as a pair: the journal and whose names to read.
    let owner = "b".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "tag",
        &node,
        "add",
        "alice",
        "vip",
        "--petnames",
        "petnames.jsonl",
        "--owner",
        &owner,
        "--admin-token",
        "t",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd))
            if matches!(&*cmd, WorldCommand::Tag(args)
                if args.petnames.as_deref() == Some(std::path::Path::new("petnames.jsonl"))
                    && args.owner.as_deref() == Some(owner.as_str()))
    ));
    for bad in [
        vec![
            "id",
            "world",
            "lock",
            &node,
            "set",
            "--file",
            "locks.toml",
            "--petnames",
            "petnames.jsonl",
            "--admin-token",
            "t",
        ],
        vec![
            "id",
            "world",
            "tag",
            &node,
            "add",
            "alice",
            "vip",
            "--owner",
            &owner,
            "--admin-token",
            "t",
        ],
    ] {
        assert!(try_parse_on_big_stack(bad).is_err());
    }
}

#[test]
fn test_cli_parse_world_commands() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "invite",
        &node,
        "--admin-token",
        "t",
        "--name",
        "ann",
        "--addr",
        "127.0.0.1:9",
        "--no-relay",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Invite(args) => {
                let WorldInviteArgs {
                    admin_token,
                    name,
                    addrs,
                    no_relay,
                    ..
                } = args;
                assert_eq!(admin_token, "t");
                assert_eq!(name, "ann");
                assert_eq!(addrs.len(), 1);
                assert!(no_relay);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    let cli = parse_on_big_stack([
        "id",
        "world",
        "invite",
        &node,
        "--admin-token",
        "t",
        "--name",
        "ann",
        "--expires-in",
        "3d",
        "--uses",
        "2",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Invite(args) => {
                let WorldInviteArgs {
                    expires_in, uses, ..
                } = args;
                assert_eq!(expires_in, Some(259_200));
                assert_eq!(uses, Some(2));
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "invite",
            &node,
            "--admin-token",
            "t",
            "--name",
            "ann",
            "--expires-in",
            "soon",
        ])
        .is_err()
    );
    let cli = parse_on_big_stack([
        "id",
        "world",
        "join",
        &node,
        "--capability",
        "c",
        "--after",
        "7",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Join(ref a) if a.after == Some(7))
    ));
    let cli = parse_on_big_stack([
        "id",
        "world",
        "join",
        &node,
        "--capability",
        "c",
        "--command-mode",
        "--json",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Join(ref a) if a.json)
    ));
    assert!(
        try_parse_on_big_stack(["id", "world", "join", &node, "--capability", "c", "--json",])
            .is_err()
    );
    let cli = parse_on_big_stack([
        "id",
        "world",
        "join",
        &node,
        "--capability",
        "c",
        "--module-hash",
        "m1",
        "--release-identity",
        "r1",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Join(ref a)
            if a.module_hash.as_deref() == Some("m1") && a.release_identity.as_deref() == Some("r1"))
    ));
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "join",
            &node,
            "--capability",
            "c",
            "--release-identity",
            "r1",
        ])
        .is_err(),
        "a release identity needs the module hash it belongs to"
    );
}

#[test]
fn test_world_client_commands_never_dispatch_serve() {
    // F13.8 client-only boundary (#3846): every `id world ...`
    // subcommand is a client command. It must parse to
    // `Command::World`, never to `Command::Serve` — `main` only
    // dispatches server startup from the `Serve` arm, so a client
    // argv reaching this parse can never start a listener, and
    // opening further world sessions starts no host or authority.
    let node = "a".repeat(64);
    let client_argvs: Vec<Vec<&str>> = vec![
        vec!["id", "world", "join", &node, "--capability", "c"],
        vec![
            "id",
            "world",
            "invite",
            &node,
            "--admin-token",
            "t",
            "--name",
            "ann",
        ],
        vec!["id", "world", "records", &node, "--capability", "c"],
        vec!["id", "world", "list", &node, "--admin-token", "t"],
    ];
    for argv in client_argvs {
        let cli = parse_on_big_stack(argv.iter().copied());
        assert!(
            matches!(cli.command, Some(Command::World(_))),
            "client argv {argv:?} must parse as a world client command"
        );
        assert!(
            !matches!(cli.command, Some(Command::Serve(..))),
            "client argv {argv:?} must never dispatch server startup"
        );
    }
    // Explicit `id serve` remains the only server entry point.
    let cli = parse_on_big_stack(["id", "serve"]);
    assert!(matches!(cli.command, Some(Command::Serve(..))));
    // There is deliberately no `--client-only` flag (#3846): no
    // world subcommand has a server mode such a flag could disable.
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "join",
            &node,
            "--capability",
            "c",
            "--client-only",
        ])
        .is_err()
    );
}

#[test]
fn world_announce_accepts_complete_pre_join_facts_inputs() {
    let node = "ab".repeat(32);
    let parsed = try_parse_on_big_stack([
        "id",
        "world",
        "announce",
        "--key-file",
        "world.key",
        "--node",
        &node,
        "--name",
        "Harbor",
        "--ruleset",
        "harbor-rules-v1",
        "--capability",
        "chat.say",
        "--capability",
        "players.list",
        "--persistence-policy",
        "local-durable",
        "--platform",
        "roc-world",
        "--facts-epoch",
        "2",
    ]);

    assert!(
        parsed.is_ok(),
        "pre-join facts flags should parse: {parsed:?}"
    );
}

#[test]
fn test_cli_parse_world_roles_and_list_json() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "invite",
        &node,
        "--admin-token",
        "t",
        "--name",
        "ann",
        "--role",
        "spectator",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Invite(args) => {
                let WorldInviteArgs { role, .. } = args;
                assert_eq!(role, Some("spectator".to_owned()));
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "invite",
            &node,
            "--admin-token",
            "t",
            "--name",
            "ann",
            "--role",
            "telepath",
        ])
        .is_err(),
        "an unknown role must be refused by the parser"
    );
    let cli = parse_on_big_stack(["id", "world", "list", &node, "--admin-token", "t", "--json"]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::List(ref a) if a.json)
    ));
}

#[test]
fn test_cli_parse_world_new_and_stats() {
    let cli = parse_on_big_stack(["id", "world", "new", "apps/ping", "--name", "ping"]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::New { dir, name } => {
                assert_eq!(name, "ping");
                assert!(dir.ends_with("apps/ping"));
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    #[cfg(feature = "sandbox-exec")]
    {
        let cli = parse_on_big_stack([
            "id", "world", "measure", "--module", "a.wasm", "--input", "ff", "--input", "00",
            "--width", "40", "--height", "20",
        ]);
        match cli.command {
            Some(Command::World(cmd)) => match *cmd {
                WorldCommand::Measure(args) => {
                    let WorldMeasureArgs {
                        inputs,
                        width,
                        height,
                        seed,
                        ..
                    } = args;
                    assert_eq!(inputs, ["ff", "00"]);
                    assert_eq!((width, height, seed), (Some(40), Some(20), 1));
                }
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
        // A width alone has no viewport to lay out.
        assert!(
            try_parse_on_big_stack(["id", "world", "measure", "--module", "a", "--width", "9"])
                .is_err()
        );
    }
    let node = "a".repeat(64);
    let cli = parse_on_big_stack(["id", "world", "stats", &node, "--capability", "c"]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Stats(..))
    ));
    let cli = parse_on_big_stack([
        "id",
        "world",
        "logs",
        &node,
        "--capability",
        "c",
        "--seconds",
        "9",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Logs(ref a) if a.seconds == 9)
    ));
}

#[test]
fn test_cli_parse_world_timeout_ranges() {
    let node = "a".repeat(64);
    let logs_args = |seconds: &str| {
        vec![
            "id".to_owned(),
            "world".to_owned(),
            "logs".to_owned(),
            node.clone(),
            "--capability".to_owned(),
            "c".to_owned(),
            "--seconds".to_owned(),
            seconds.to_owned(),
        ]
    };
    let mirror_args = |seconds: &str| {
        vec![
            "id".to_owned(),
            "world".to_owned(),
            "mirror".to_owned(),
            node.clone(),
            "--capability".to_owned(),
            "c".to_owned(),
            "--timeout-secs".to_owned(),
            seconds.to_owned(),
        ]
    };

    let logs = parse_on_big_stack(["id", "world", "logs", node.as_str(), "--capability", "c"]);
    assert!(matches!(
        logs.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Logs(ref a) if a.seconds == 5)
    ));
    let mirror = parse_on_big_stack(["id", "world", "mirror", node.as_str(), "--capability", "c"]);
    assert!(matches!(
        mirror.command,
        Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Mirror(ref a) if a.timeout_secs == 30)
    ));

    for seconds in ["0", "86400"] {
        let logs = try_parse_on_big_stack(logs_args(seconds)).unwrap();
        let mirror = try_parse_on_big_stack(mirror_args(seconds)).unwrap();
        let expected = seconds.parse::<u64>().unwrap();
        assert!(matches!(
            logs.command,
            Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Logs(ref a) if a.seconds == expected)
        ));
        assert!(matches!(
            mirror.command,
            Some(Command::World(cmd)) if matches!(*cmd, WorldCommand::Mirror(ref a) if a.timeout_secs == expected)
        ));
    }

    for seconds in ["86401", "18446744073709551615"] {
        let logs_error = try_parse_on_big_stack(logs_args(seconds)).unwrap_err();
        assert!(logs_error.to_string().contains("--seconds"));
        let mirror_error = try_parse_on_big_stack(mirror_args(seconds)).unwrap_err();
        assert!(mirror_error.to_string().contains("--timeout-secs"));
    }
}

#[test]
fn test_cli_parse_world_record() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "record",
        &node,
        "--admin-token",
        "admin-secret",
        "--out",
        "run.jsonl",
        "--no-relay",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Record(args) => {
                let WorldRecordArgs {
                    admin_token,
                    out,
                    no_relay,
                    ..
                } = args;
                assert_eq!(admin_token, "admin-secret");
                assert_eq!(out, Some(PathBuf::from("run.jsonl")));
                assert!(no_relay);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[cfg(feature = "sandbox-exec")]
#[test]
fn test_cli_parse_world_replay() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "replay",
        "--module",
        "game.wasm",
        "--fixture",
        "run.jsonl",
        "--seed",
        "7",
        "--allow-partial",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Replay(args) => {
                let WorldReplayArgs {
                    module,
                    fixture,
                    seed,
                    allow_partial,
                    ..
                } = args;
                assert_eq!(module, PathBuf::from("game.wasm"));
                assert_eq!(fixture, PathBuf::from("run.jsonl"));
                assert_eq!(seed, 7);
                assert!(allow_partial);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "replay",
            "--module",
            "game.wasm",
            "--fixture",
            "run.jsonl",
        ])
        .is_err(),
        "a replay needs the seed the module was installed with"
    );
}

#[cfg(feature = "sandbox-exec")]
#[test]
fn test_cli_parse_world_verify() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "verify",
        "--module",
        "game.wasm",
        "--fixture",
        "run.jsonl",
        "--seed",
        "7",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Verify(args) => {
                let WorldVerifyArgs {
                    module,
                    fixture,
                    seed,
                    allow_partial,
                    ..
                } = args;
                assert_eq!(module, PathBuf::from("game.wasm"));
                assert_eq!(fixture, PathBuf::from("run.jsonl"));
                assert_eq!(seed, 7);
                assert!(!allow_partial);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack([
            "id",
            "world",
            "verify",
            "--module",
            "game.wasm",
            "--fixture",
            "run.jsonl",
        ])
        .is_err(),
        "a verify needs the seed the module was installed with"
    );
}

#[test]
fn test_cli_parse_world_caps_ceiling() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "caps",
        &node,
        "--admin-token",
        "adm",
        "--ceiling",
        "time.now,chat.say",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Caps(args) => {
                let WorldCapsArgs {
                    admin_token,
                    ceiling,
                    ..
                } = args;
                assert_eq!(admin_token, Some("adm".to_owned()));
                assert_eq!(
                    ceiling,
                    Some(vec!["time.now".to_owned(), "chat.say".to_owned()])
                );
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn test_cli_parse_world_doctor_ceiling_and_profile() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "doctor",
        "--ceiling",
        "time.now,chat.say",
        "--profile",
        "profile.json",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Doctor(args) => {
                let WorldDoctorArgs {
                    ceiling, profile, ..
                } = args;
                assert_eq!(
                    ceiling,
                    Some(vec!["time.now".to_owned(), "chat.say".to_owned()])
                );
                assert_eq!(profile, Some(PathBuf::from("profile.json")));
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn test_cli_parse_world_profile() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "profile",
        &node,
        "--admin-token",
        "adm",
        "--wasm-fuel",
        "500000",
        "--wasm-memory",
        "16777216",
        "--native-cpu",
        "10",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Profile(args) => {
                let WorldProfileArgs {
                    admin_token,
                    wasm_fuel,
                    wasm_memory_bytes,
                    native_cpu_seconds,
                    capability,
                    ..
                } = args;
                assert_eq!(admin_token, Some("adm".to_owned()));
                assert_eq!(wasm_fuel, Some(500000));
                assert_eq!(wasm_memory_bytes, Some(16777216));
                assert_eq!(native_cpu_seconds, Some(10));
                assert!(capability.is_none());
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }

    let cli = parse_on_big_stack(["id", "world", "profile", &node, "--capability", "cap123"]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Profile(args) => {
                let WorldProfileArgs {
                    admin_token,
                    capability,
                    wasm_fuel,
                    ..
                } = args;
                assert_eq!(admin_token, None);
                assert_eq!(capability, Some("cap123".to_owned()));
                assert!(wasm_fuel.is_none());
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn test_cli_parse_world_presentation() {
    let node = "a".repeat(64);
    let cli = parse_on_big_stack(["id", "world", "presentation", &node]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Presentation(args) => {
                assert!(args.set.is_none());
                assert!(args.admin_token.is_none());
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }

    let cli = parse_on_big_stack([
        "id",
        "world",
        "presentation",
        &node,
        "--set",
        "policy.json",
        "--admin-token",
        "adm",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Presentation(args) => {
                assert_eq!(args.set, Some(std::path::PathBuf::from("policy.json")));
                assert_eq!(args.admin_token, Some("adm".to_owned()));
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn test_cli_parse_world_dev_fuzz() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "dev",
        "apps/ping",
        "--fuzz",
        "fuzz.json",
        "--fuzz-seed",
        "7",
        "--fuzz-cases",
        "12",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Dev(args) => {
                assert!(
                    args.fuzz
                        .as_deref()
                        .is_some_and(|f| f.ends_with("fuzz.json"))
                );
                assert_eq!(args.fuzz_seed, 7);
                assert_eq!(args.fuzz_cases, 12);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn test_cli_parse_world_dev() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "dev",
        "apps/ping",
        "--seed",
        "7",
        "--input",
        "inc",
        "--input",
        "dec",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Dev(args) => {
                assert!(args.dir.ends_with("apps/ping"));
                assert_eq!(args.seed, 7);
                assert_eq!(args.inputs, ["inc", "dec"]);
                assert!(args.platform.is_none());
                assert!(args.roc.is_none());
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn test_cli_parse_world_dev_watch() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "dev",
        "apps/ping",
        "--watch",
        "--watch-max-cycles",
        "25",
        "--watch-debounce-ms",
        "300",
    ]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Dev(args) => {
                assert!(args.watch);
                assert_eq!(args.watch_max_cycles, 25);
                assert_eq!(args.watch_debounce_ms, 300);
            }
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

/// F11.12: `id world journal check|backup` parse through the CLI
/// surface — the format-management commands the packet adds.
#[test]
fn world_journal_subcommands_parse() {
    let cli = parse_on_big_stack(["id", "world", "journal", "check", "/tmp/w", "--json"]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Journal(args) => match args.action {
                JournalCommand::Check { dir, json } => {
                    assert_eq!(dir, std::path::PathBuf::from("/tmp/w"));
                    assert!(json);
                }
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
    let cli = parse_on_big_stack(["id", "world", "journal", "backup", "/tmp/w", "/tmp/b.jsonl"]);
    match cli.command {
        Some(Command::World(cmd)) => match *cmd {
            WorldCommand::Journal(args) => match args.action {
                JournalCommand::Backup { dir, out } => {
                    assert_eq!(dir, std::path::PathBuf::from("/tmp/w"));
                    assert_eq!(out, std::path::PathBuf::from("/tmp/b.jsonl"));
                }
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        },
        other => panic!("unexpected: {other:?}"),
    }
}

/// #8546: `id world program updates|update|policy` parse through the CLI
/// surface, with `update` changing nothing unless `--approve` is given.
#[cfg(feature = "sandbox-exec")]
#[test]
fn world_program_subcommands_parse() {
    let program = |argv: &[&str]| {
        let mut full = vec!["id", "world", "program"];
        full.extend_from_slice(argv);
        match parse_on_big_stack(full).command {
            Some(Command::World(cmd)) => match *cmd {
                WorldCommand::Program(args) => args.action,
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    };
    match program(&[
        "updates", "/tmp/w", "--bundle", "a.bundle", "--bundle", "b.bundle",
    ]) {
        ProgramCommand::Updates { dir, bundles, json } => {
            assert_eq!(dir, std::path::PathBuf::from("/tmp/w"));
            assert_eq!(bundles.len(), 2);
            assert!(!json);
        }
        other => panic!("unexpected: {other:?}"),
    }
    match program(&["update", "/tmp/w", "--bundle", "v2.bundle"]) {
        ProgramCommand::Update {
            bundle,
            trust_keys,
            seed,
            approve,
            ..
        } => {
            assert_eq!(bundle, std::path::PathBuf::from("v2.bundle"));
            assert!(trust_keys.is_empty());
            assert_eq!(seed, 1);
            assert!(!approve, "an update is not approved unless asked");
        }
        other => panic!("unexpected: {other:?}"),
    }
    match program(&["update", "/tmp/w", "--bundle", "v2.bundle", "--approve"]) {
        ProgramCommand::Update { approve, .. } => assert!(approve),
        other => panic!("unexpected: {other:?}"),
    }
    match program(&["policy", "/tmp/w", "tracking", "--json"]) {
        ProgramCommand::Policy { policy, json, .. } => {
            assert_eq!(policy, ProgramPolicyArg::Tracking);
            assert!(json);
        }
        other => panic!("unexpected: {other:?}"),
    }
    match program(&["history", "/tmp/w"]) {
        ProgramCommand::History { dir, json } => {
            assert_eq!(dir, std::path::PathBuf::from("/tmp/w"));
            assert!(!json);
        }
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack(["id", "world", "program", "policy", "/tmp/w", "loose"]).is_err()
    );
    assert!(try_parse_on_big_stack(["id", "world", "program", "update", "/tmp/w"]).is_err());
}

/// #8341 (proving #796 item 9-8): full verb coverage. The existing
/// guard above proves the TOP-LEVEL verbs match the hand-maintained
/// command lists; this test proves the whole verb TREE: every verb
/// path, enumerated from the clap definition itself (never a
/// hand-maintained list), is documented (carries help text) and is
/// exercised at the dispatch level — clap routing must reach it and
/// answer . A verb that cannot meet either bar appears in
/// EXEMPTIONS with its reason, in this test, never as a silent gap;
/// a stale exemption (one naming a verb that no longer needs it, or
/// no longer exists) also fails, so the list cannot rot.
///
/// Oracle: the CLI's own clap definition (Cli::command()).
#[test]
fn test_every_verb_is_documented_and_dispatchable() {
    // The parse probes below recurse through the whole command
    // tree; run on a big stack like the other parse tests (#3059).
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            let cmd = Cli::command();
            let mut paths: Vec<Vec<String>> = Vec::new();
            fn walk(cmd: &clap::Command, prefix: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
                for sub in cmd.get_subcommands() {
                    if sub.get_name() == "help" {
                        continue;
                    }
                    prefix.push(sub.get_name().to_owned());
                    out.push(prefix.clone());
                    walk(sub, prefix, out);
                    prefix.pop();
                }
            }
            walk(&cmd, &mut Vec::new(), &mut paths);
            assert!(
                paths.len() >= 40,
                "expected the full verb tree, got {} paths",
                paths.len()
            );

            // Named exemptions: verb path -> why it is not required
            // to be documented and dispatchable. Empty today: every
            // verb meets both bars.
            const EXEMPTIONS: &[(&str, &str)] = &[];
            let exempt = |path: &[String]| {
                EXEMPTIONS
                    .iter()
                    .find(|(p, _)| *p == path.join(" "))
                    .map(|(_, why)| *why)
            };

            let mut failures: Vec<String> = Vec::new();
            for path in &paths {
                if exempt(path).is_some() {
                    continue;
                }
                // Documented: the verb carries help text of its own.
                let mut node = &cmd;
                for seg in path {
                    node = node
                        .get_subcommands()
                        .find(|s| s.get_name() == seg)
                        .expect("path from the same tree");
                }
                if node.get_about().is_none() && node.get_long_about().is_none() {
                    failures.push(format!("{}: no help text", path.join(" ")));
                }
                // Dispatchable: clap routing reaches the verb and
                // answers --help (DisplayHelp), rather than rejecting
                // the path as an unknown subcommand.
                let mut argv: Vec<String> = vec!["id".to_owned()];
                argv.extend(path.iter().cloned());
                argv.push("--help".to_owned());
                match try_parse_on_big_stack(&argv) {
                    Err(e) if e.kind() == clap::error::ErrorKind::DisplayHelp => {}
                    Err(e) => failures.push(format!(
                        "{}: --help dispatch gave {} ({}) instead of DisplayHelp",
                        path.join(" "),
                        e.kind(),
                        e
                    )),
                    Ok(_) => failures.push(format!(
                        "{}: --help parsed as a run instead of displaying help",
                        path.join(" ")
                    )),
                }
            }
            // Exemptions must not outlive their reason: each one has
            // to name a verb that still exists in the tree.
            for (p, _) in EXEMPTIONS {
                assert!(
                    paths.iter().any(|path| path.join(" ") == *p),
                    "stale exemption: no such verb in the tree: {}", p
                );
            }
            assert!(
                failures.is_empty(),
                "verb coverage failures (add the verb's help/dispatch, or a named exemption with its reason):\n{}",
                failures.join("\n")
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn test_cli_parse_gallery_admin() {
    use id_worlds::program_gallery_admission::{AdmissionPosture, ReasonClass};

    let hash = "a".repeat(64);
    match parse_on_big_stack([
        "id",
        "gallery",
        "--dir",
        "/srv/gallery",
        "remove",
        &hash,
        "--reason",
        "malware",
        "--note",
        "reported",
    ])
    .command
    {
        Some(Command::Gallery(GalleryArgs {
            dir,
            command:
                GalleryCommand::Remove {
                    content_hash,
                    reason,
                    note,
                },
        })) => {
            assert_eq!(dir, std::path::Path::new("/srv/gallery"));
            assert_eq!(content_hash, hash);
            assert_eq!(reason, ReasonClass::Malware);
            assert_eq!(note.as_deref(), Some("reported"));
        }
        _ => panic!("Expected gallery remove"),
    }
    match parse_on_big_stack(["id", "gallery", "--dir", "/g", "posture", "reviewed"]).command {
        Some(Command::Gallery(GalleryArgs {
            command: GalleryCommand::Posture { posture },
            ..
        })) => assert_eq!(posture, AdmissionPosture::Reviewed),
        _ => panic!("Expected gallery posture"),
    }
    assert!(
        try_parse_on_big_stack([
            "id", "gallery", "--dir", "/g", "remove", &hash, "--reason", "rude"
        ])
        .is_err()
    );
    assert!(try_parse_on_big_stack(["id", "gallery", "--dir", "/g", "tag", "board"]).is_err());
}

#[test]
fn test_cli_parse_registry_commands() {
    match parse_on_big_stack([
        "id",
        "registry",
        "--list",
        "/lists",
        "--list",
        "/more.registry",
        "--registry-key",
        "ab",
        "search",
        "harbor",
        "--tag",
        "sailing",
        "--occupancy",
        "near-full",
        "--json",
    ])
    .command
    {
        Some(Command::Registry(RegistryArgs {
            lists,
            registry_keys,
            json,
            command: RegistryCommand::Search { q, tag, occupancy },
        })) => {
            assert_eq!(lists.len(), 2);
            assert_eq!(registry_keys, ["ab"]);
            assert!(json);
            assert_eq!(q, "harbor");
            assert_eq!(tag.as_deref(), Some("sailing"));
            assert_eq!(occupancy, Some(id_sync::announcement::Occupancy::NearFull));
        }
        _ => panic!("Expected registry search"),
    }
    match parse_on_big_stack(["id", "registry", "--list", "/l", "browse"]).command {
        Some(Command::Registry(RegistryArgs {
            command: RegistryCommand::Browse { occupancy: None },
            json: false,
            ..
        })) => {}
        _ => panic!("Expected registry browse"),
    }
    match parse_on_big_stack(["id", "registry", "--list", "/l", "detail", "1a2b"]).command {
        Some(Command::Registry(RegistryArgs {
            command: RegistryCommand::Detail { world },
            ..
        })) => assert_eq!(world, "1a2b"),
        _ => panic!("Expected registry detail"),
    }
    assert!(try_parse_on_big_stack(["id", "registry", "browse"]).is_err());
    assert!(
        try_parse_on_big_stack([
            "id",
            "registry",
            "--list",
            "/l",
            "browse",
            "--occupancy",
            "busy"
        ])
        .is_err()
    );
}

#[test]
fn test_cli_parse_keyset_commands() {
    let show = parse_on_big_stack(["id", "keyset", "show", "--client"]);
    assert!(matches!(
        show.command,
        Some(Command::Keyset {
            command: KeysetCommand::Show { client: true }
        })
    ));
    let enrol = parse_on_big_stack(["id", "keyset", "enrol", "laptop.key", "--label", "laptop"]);
    assert!(matches!(
        enrol.command,
        Some(Command::Keyset {
            command: KeysetCommand::Enrol { client: false, .. }
        })
    ));
    let revoke = parse_on_big_stack(["id", "keyset", "revoke", "ab12"]);
    let Some(Command::Keyset {
        command: KeysetCommand::Revoke { reason, .. },
    }) = revoke.command
    else {
        panic!("expected keyset revoke");
    };
    assert_eq!(reason, "revoked");
    let rotate = parse_on_big_stack(["id", "keyset", "rotate", "new-admin.key"]);
    assert!(matches!(
        rotate.command,
        Some(Command::Keyset {
            command: KeysetCommand::Rotate { client: false, .. }
        })
    ));
    let guardians =
        parse_on_big_stack(["id", "keyset", "guardians", "aa", "bb", "--threshold", "2"]);
    let Some(Command::Keyset {
        command:
            KeysetCommand::Guardians {
                guardians,
                threshold,
                client: false,
            },
    }) = guardians.command
    else {
        panic!("expected keyset guardians");
    };
    assert_eq!((guardians.len(), threshold), (2, 2));
    assert!(try_parse_on_big_stack(["id", "keyset", "guardians", "--threshold", "1"]).is_err());
    let checkpoint = parse_on_big_stack(["id", "keyset", "checkpoint", "--client"]);
    assert!(matches!(
        checkpoint.command,
        Some(Command::Keyset {
            command: KeysetCommand::Checkpoint { client: true }
        })
    ));
}

#[test]
fn test_cli_parse_keyset_recovery_commands() {
    let request = parse_on_big_stack([
        "id",
        "keyset",
        "recovery",
        "request",
        "ab12",
        "--relay",
        "relay.jsonl",
    ]);
    let Some(Command::Keyset {
        command:
            KeysetCommand::Recovery {
                command:
                    RecoveryCommand::Request {
                        identity,
                        reason,
                        client: false,
                        ..
                    },
            },
    }) = request.command
    else {
        panic!("expected keyset recovery request");
    };
    assert_eq!(
        (identity.as_str(), reason.as_str()),
        ("ab12", "lost every key")
    );
    for step in ["approve", "cancel", "complete", "status"] {
        let parsed = parse_on_big_stack(["id", "keyset", "recovery", step, "cd34", "--relay", "r"]);
        assert!(matches!(
            parsed.command,
            Some(Command::Keyset {
                command: KeysetCommand::Recovery { .. }
            })
        ));
    }
    // Every step needs the relay file.
    assert!(try_parse_on_big_stack(["id", "keyset", "recovery", "status", "cd34"]).is_err());
    let publish = parse_on_big_stack([
        "id", "keyset", "recovery", "publish", "--relay", "r", "--client",
    ]);
    assert!(matches!(
        publish.command,
        Some(Command::Keyset {
            command: KeysetCommand::Recovery {
                command: RecoveryCommand::Publish { client: true, .. }
            }
        })
    ));
}

#[test]
fn test_cli_parse_host_pin_and_wake_mode() {
    let cli = parse_on_big_stack(["id", "host", "pin", "/data", "w", "--off"]);
    match cli.command {
        Some(Command::Host(HostCommand::Pin { world, off, .. })) => {
            assert_eq!(world, "w");
            assert!(off);
        }
        _ => panic!("Expected host pin"),
    }
    let cli = parse_on_big_stack(["id", "host", "wake-mode", "/data", "w", "operator"]);
    match cli.command {
        Some(Command::Host(HostCommand::WakeMode { mode, .. })) => assert_eq!(mode, "operator"),
        _ => panic!("Expected host wake-mode"),
    }
    assert!(try_parse_on_big_stack(["id", "host", "wake-mode", "/data", "w", "never"]).is_err());
    let cli = parse_on_big_stack(["id", "host", "disk-limit", "/data", "w", "off"]);
    match cli.command {
        Some(Command::Host(HostCommand::DiskLimit { world, limit, .. })) => {
            assert_eq!(world, "w");
            assert_eq!(limit, "off");
        }
        _ => panic!("Expected host disk-limit"),
    }
    let cli = parse_on_big_stack(["id", "host", "jurisdiction", "/data", "w", "eu"]);
    match cli.command {
        Some(Command::Host(HostCommand::Jurisdiction {
            world,
            jurisdiction,
            json,
            ..
        })) => {
            assert_eq!(world, "w");
            assert_eq!(jurisdiction, "eu");
            assert!(!json);
        }
        _ => panic!("Expected host jurisdiction"),
    }
    let cli = parse_on_big_stack([
        "id", "host", "region", "/data", "w", "north", "s1", "--json",
    ]);
    match cli.command {
        Some(Command::Host(HostCommand::Region {
            world,
            region,
            shard,
            json,
            ..
        })) => {
            assert_eq!(
                (world.as_str(), region.as_str(), shard.as_str()),
                ("w", "north", "s1")
            );
            assert!(json);
        }
        _ => panic!("Expected host region"),
    }
    let cli = parse_on_big_stack(["id", "host", "propose-archive", "/data", "1000"]);
    match cli.command {
        Some(Command::Host(HostCommand::ProposeArchive {
            asleep_bytes, json, ..
        })) => {
            assert_eq!(asleep_bytes, 1000);
            assert!(!json);
        }
        _ => panic!("Expected host propose-archive"),
    }
}

#[test]
fn test_cli_parse_host_adopt() {
    let cli = parse_on_big_stack(["id", "host", "adopt", "/data", "arrived"]);
    match cli.command {
        Some(Command::Host(HostCommand::Adopt { world, actor, .. })) => {
            assert_eq!(world, "arrived");
            assert_eq!(actor, "operator");
        }
        _ => panic!("Expected host adopt"),
    }
    let cli = parse_on_big_stack([
        "id", "host", "adopt", "/data", "arrived", "--actor", "alice", "--json",
    ]);
    match cli.command {
        Some(Command::Host(HostCommand::Adopt { actor, json, .. })) => {
            assert_eq!(actor, "alice");
            assert!(json);
        }
        _ => panic!("Expected host adopt"),
    }
}

#[test]
fn test_cli_parse_host_snapshots() {
    let cli = parse_on_big_stack([
        "id",
        "host",
        "snapshots",
        "/data",
        "--every",
        "6h",
        "--keep",
        "7",
        "--max-age",
        "30d",
    ]);
    match cli.command {
        Some(Command::Host(HostCommand::Snapshots {
            world,
            every,
            keep,
            max_age,
            off,
            inherit,
            ..
        })) => {
            assert_eq!(world, None);
            assert_eq!(every.as_deref(), Some("6h"));
            assert_eq!(keep, Some(7));
            assert_eq!(max_age.as_deref(), Some("30d"));
            assert!(!off && !inherit);
        }
        _ => panic!("Expected host snapshots"),
    }
    let cli = parse_on_big_stack([
        "id",
        "host",
        "snapshots",
        "/data",
        "--world",
        "w",
        "--inherit",
    ]);
    assert!(matches!(
        cli.command,
        Some(Command::Host(HostCommand::Snapshots { inherit: true, .. }))
    ));
    // A cadence needs a keep count, and inherit needs a world.
    assert!(try_parse_on_big_stack(["id", "host", "snapshots", "/data", "--every", "6h"]).is_err());
    assert!(try_parse_on_big_stack(["id", "host", "snapshots", "/data", "--inherit"]).is_err());
    assert!(
        try_parse_on_big_stack([
            "id",
            "host",
            "snapshots",
            "/data",
            "--off",
            "--every",
            "6h",
            "--keep",
            "1"
        ])
        .is_err()
    );
}

#[test]
fn test_cli_parse_host_key_export_import() {
    let cli = parse_on_big_stack(["id", "host", "key", "/data"]);
    assert!(matches!(
        cli.command,
        Some(Command::Host(HostCommand::Key { .. }))
    ));
    let cli = parse_on_big_stack(["id", "host", "export", "/data", "w", "w.export"]);
    match cli.command {
        Some(Command::Host(HostCommand::Export { world, file, .. })) => {
            assert_eq!(world, "w");
            assert_eq!(file, std::path::PathBuf::from("w.export"));
        }
        _ => panic!("Expected host export"),
    }
    let cli = parse_on_big_stack([
        "id", "host", "import", "/data", "w.export", "--source", "ab",
    ]);
    match cli.command {
        Some(Command::Host(HostCommand::Import { source, actor, .. })) => {
            assert_eq!(source, "ab");
            assert_eq!(actor, "operator");
        }
        _ => panic!("Expected host import"),
    }
    assert!(try_parse_on_big_stack(["id", "host", "import", "/data", "w.export"]).is_err());
}

const HOSTED_BINDING: &str = "0123456789abcdef0123456789abcdef";

fn parse_hosted(args: &[&str]) -> Result<(bool, HostedCommand), clap::Error> {
    let cli = try_parse_on_big_stack(args)?;
    match cli.command {
        Some(Command::Hosted { json, command }) => Ok((json, command)),
        other => panic!("expected `hosted`, got {other:?}"),
    }
}

#[test]
fn test_cli_parse_hosted_actions() {
    for (action, expect) in [("heads", 0), ("push", 1), ("pull", 2)] {
        let (json, command) = parse_hosted(&[
            "id",
            "hosted",
            action,
            "--url",
            "https://id.example/",
            "--binding",
            HOSTED_BINDING,
            "--key-file",
            "k.key",
            "--json",
        ])
        .expect("hosted parses");
        assert!(json);
        let index = match command {
            HostedCommand::Heads { .. } => 0,
            HostedCommand::Push { .. } => 1,
            HostedCommand::Pull { .. } => 2,
            HostedCommand::Sync { .. }
            | HostedCommand::Custody { .. }
            | HostedCommand::Export { .. } => {
                unreachable!("unexpected hosted subcommand: {action}")
            }
        };
        assert_eq!(index, expect, "{action}");
        let target = command.target();
        assert_eq!(target.url, "https://id.example");
        assert_eq!(target.binding, HOSTED_BINDING);
        assert_eq!(target.key_file, Some(std::path::PathBuf::from("k.key")));
    }
}

#[test]
fn test_cli_parse_hosted_export() {
    let args = [
        "id",
        "hosted",
        "export",
        "--url",
        "https://id.example",
        "--binding",
        HOSTED_BINDING,
        "--out",
        "backup",
    ];
    match parse_hosted(&args).expect("export parses").1 {
        HostedCommand::Export { out, target } => {
            assert_eq!(out, PathBuf::from("backup"));
            assert_eq!(target.binding, HOSTED_BINDING);
        }
        other => panic!("expected export, got {other:?}"),
    }
    assert!(parse_hosted(&args[..8]).is_err(), "--out is required");
}

#[test]
fn test_cli_parse_hosted_pull_log_options() {
    let base = [
        "id",
        "hosted",
        "pull",
        "--url",
        "https://id.example",
        "--binding",
        HOSTED_BINDING,
    ];
    let parse = |extra: &[&str]| {
        let mut args = base.to_vec();
        args.extend_from_slice(extra);
        parse_hosted(&args).map(|(_, command)| command)
    };
    match parse(&[]).expect("pull parses") {
        HostedCommand::Pull {
            log_group,
            per_author,
            ..
        } => {
            assert_eq!(log_group, None);
            assert!(!per_author);
        }
        other => panic!("expected pull, got {other:?}"),
    }
    match parse(&["--log-group", "peer:desk"]).expect("pull parses") {
        HostedCommand::Pull { log_group, .. } => {
            assert_eq!(log_group.as_deref(), Some("peer:desk"))
        }
        other => panic!("expected pull, got {other:?}"),
    }
    match parse(&["--per-author"]).expect("pull parses") {
        HostedCommand::Pull { per_author, .. } => assert!(per_author),
        other => panic!("expected pull, got {other:?}"),
    }
    assert!(parse(&["--per-author", "--log-group", "peer:desk"]).is_err());
}

#[test]
fn test_cli_parse_hosted_rejects_bad_targets() {
    let parse = |url: &str, binding: &str| {
        parse_hosted(&["id", "hosted", "push", "--url", url, "--binding", binding])
    };
    assert!(parse("https://id.example", HOSTED_BINDING).is_ok());
    assert!(parse("http://localhost:8787", HOSTED_BINDING).is_ok());
    assert!(parse("http://127.0.0.1", HOSTED_BINDING).is_ok());
    assert!(parse("http://id.example", HOSTED_BINDING).is_err());
    assert!(parse("http://localhost.evil.example", HOSTED_BINDING).is_err());
    assert!(parse("ftp://id.example", HOSTED_BINDING).is_err());
    assert!(parse("https://", HOSTED_BINDING).is_err());
    assert!(parse("https://id.example", "0123456789ABCDEF0123456789ABCDEF").is_err());
    assert!(parse("https://id.example", "abc").is_err());
}

fn parse_mcp(args: &[&str]) -> Result<McpCommand, clap::Error> {
    let mut line = vec!["id", "mcp", "serve"];
    line.extend_from_slice(args);
    match try_parse_on_big_stack(line)?.command {
        Some(Command::Mcp(command)) => Ok(command),
        other => panic!("expected `mcp`, got {other:?}"),
    }
}

#[test]
fn test_cli_parse_mcp_serve_board_view() {
    let board = "a".repeat(64);
    let McpCommand::Serve {
        nav,
        board_store,
        board: parsed,
        hide,
        mute,
        ..
    } = parse_mcp(&[
        "--nav",
        "--board-store",
        "boards.sqlite",
        "--board",
        &board,
        "--hide",
        "h1",
        "--hide",
        "h2",
        "--mute",
        "k1",
    ])
    .expect("board view parses");
    assert!(nav);
    assert_eq!(board_store, Some(PathBuf::from("boards.sqlite")));
    assert_eq!(parsed.as_deref(), Some(board.as_str()));
    assert_eq!(hide, ["h1", "h2"]);
    assert_eq!(mute, ["k1"]);

    let McpCommand::Serve { board_store, .. } = parse_mcp(&["--nav"]).expect("bare nav parses");
    assert!(board_store.is_none());

    // The board view only joins id_nav, names its board, and layers need a board.
    assert!(parse_mcp(&["--board-store", "s", "--board", &board]).is_err());
    assert!(parse_mcp(&["--nav", "--board-store", "s"]).is_err());
    assert!(parse_mcp(&["--nav", "--board", &board]).is_err());
    assert!(parse_mcp(&["--nav", "--hide", "h1"]).is_err());
    assert!(parse_mcp(&["--nav", "--mute", "k1"]).is_err());
}

#[test]
fn test_cli_parse_setup() {
    let Some(Command::Setup(args)) = parse_on_big_stack(["id", "setup", "--variant", "c"]).command
    else {
        panic!("expected setup");
    };
    assert_eq!(
        args.variant,
        Some(id_core::setup_statement::CustodyVariant::C)
    );
    assert_eq!(
        args.key_file,
        std::path::PathBuf::from(setup::NATIVE_KEY_FILE)
    );
    assert_eq!(args.journal, std::path::PathBuf::from(setup::GENESIS_DIR));
    assert!(!args.resume && !args.abort);

    let Some(Command::Setup(args)) = parse_on_big_stack([
        "id",
        "setup",
        "--variant",
        "d-ready",
        "--resume",
        "--key-file",
        "k",
        "--journal",
        "j",
    ])
    .command
    else {
        panic!("expected setup --resume");
    };
    assert_eq!(
        args.variant,
        Some(id_core::setup_statement::CustodyVariant::DReady)
    );
    assert!(args.resume);
    assert_eq!(args.key_file, std::path::PathBuf::from("k"));

    let Some(Command::Setup(args)) = parse_on_big_stack(["id", "setup", "--abort"]).command else {
        panic!("expected setup --abort");
    };
    assert!(args.abort && args.variant.is_none());

    // Service custody never starts from a local setup; unknown
    // variants and resume-with-abort are parse errors.
    assert!(try_parse_on_big_stack(["id", "setup", "--variant", "a"]).is_err());
    assert!(try_parse_on_big_stack(["id", "setup", "--variant", "e"]).is_err());
    assert!(try_parse_on_big_stack(["id", "setup", "--resume", "--abort"]).is_err());
}

#[test]
fn test_cli_parse_http_request_operator_credentials() {
    // Oracle: the ServeArgs parser must accept the operator's shared host
    // allowlist, binding file and host-only secret directory.
    let parsed = try_parse_on_big_stack([
        "id",
        "serve",
        "--world",
        "--world-admin-token",
        "synthetic-admin-token",
        "--world-http-fetch-host",
        "127.0.0.1:43210",
        "--world-http-request-bindings",
        "bindings.json",
        "--world-http-request-secret-dir",
        "secrets",
    ]);
    let Some(Command::Serve(args)) = parsed.unwrap().command else {
        panic!("expected serve command");
    };
    assert_eq!(
        args.world_http_fetch_hosts,
        vec!["127.0.0.1:43210".to_owned()]
    );
    assert_eq!(
        args.world_http_request_bindings,
        Some(std::path::PathBuf::from("bindings.json"))
    );
    assert_eq!(
        args.world_http_request_secret_dir,
        Some(std::path::PathBuf::from("secrets"))
    );
}

/// Oracle: Clap accepts the one-ticket shape and conversion fixes identity inputs.
/// This format-only fixture does not exercise invitation decoding or signatures.
#[test]
fn test_top_level_join_ticket_invitation_is_available() {
    let ticket = "id://ticket/IFBEGRCFIZDUQSKK";
    let parsed = try_parse_on_big_stack(["id", "join", ticket]);
    assert!(
        parsed.is_ok(),
        "id join must accept a self-contained ticket; parser returned: {parsed:?}"
    );
    let Some(Command::Join(args)) = parsed.unwrap().command else {
        panic!("expected the top-level join command");
    };
    // The ticket carries a capability; Debug must not print it.
    let debug = format!("{args:?}");
    assert!(!debug.contains(ticket), "ticket leaked in Debug: {debug}");
    assert!(debug.contains("<redacted>"));
    let WorldJoinArgs {
        node,
        capability,
        invitation,
        world,
        module_hash,
        release_identity,
        via,
        ..
    } = args.into_world_join();
    // Oracle: the ticket alone supplies identity; no override can slip in.
    assert!(node.is_none() && capability.is_none() && world.is_none());
    assert!(module_hash.is_none() && release_identity.is_none());
    assert_eq!(invitation.as_deref(), Some(ticket));
    assert_eq!(via, WorldVia::Iroh);
}

/// Oracle: the ticket surface must not allow caller-supplied identity/transport.
#[test]
fn test_top_level_join_rejects_identity_overrides() {
    let ticket = "id://ticket/IFBEGRCFIZDUQSKK";
    for flag in [
        "--capability",
        "--world",
        "--module-hash",
        "--release-identity",
        "--via",
        "--ssh-host-key",
    ] {
        let error = try_parse_on_big_stack(["id", "join", ticket, flag, "override"])
            .expect_err("ticket identity overrides must be rejected");
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::UnknownArgument,
            "{flag}"
        );
    }
    let error = try_parse_on_big_stack(["id", "join", ticket, "extra-node"])
        .expect_err("an extra positional node must be rejected");
    assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
}

/// Oracle: the pre-existing world join still accepts both its explicit identity
/// and invitation forms; the new shorthand must not narrow the legacy parser.
#[test]
fn test_legacy_world_join_keeps_identity_and_invitation_options() {
    let node = "01".repeat(32);
    let cli = parse_on_big_stack([
        "id",
        "world",
        "join",
        &node,
        "--capability",
        "cap",
        "--world",
        "world",
        "--module-hash",
        "module",
        "--release-identity",
        "release",
        "--via",
        "ssh",
        "--ssh-host-key",
        "SHA256:host",
    ]);
    let Some(Command::World(command)) = cli.command else {
        panic!("expected world command");
    };
    let WorldCommand::Join(args) = *command else {
        panic!("expected legacy join");
    };
    assert_eq!(args.node.as_deref(), Some(node.as_str()));
    assert_eq!(args.capability.as_deref(), Some("cap"));
    assert_eq!(args.world.as_deref(), Some("world"));
    assert_eq!(args.module_hash.as_deref(), Some("module"));
    assert_eq!(args.release_identity.as_deref(), Some("release"));
    assert_eq!(args.via, WorldVia::Ssh);
    assert_eq!(args.ssh_host_key.as_deref(), Some("SHA256:host"));
    assert!(args.invitation.is_none());

    let ticket = "id://ticket/IFBEGRCFIZDUQSKK";
    let cli = parse_on_big_stack([
        "id",
        "world",
        "join",
        "--invitation",
        ticket,
        "--receipt",
        "receipt.json",
    ]);
    let Some(Command::World(command)) = cli.command else {
        panic!("expected world command");
    };
    let WorldCommand::Join(args) = *command else {
        panic!("expected legacy invitation join");
    };
    assert_eq!(args.invitation.as_deref(), Some(ticket));
    assert_eq!(
        args.receipt.as_deref(),
        Some(std::path::Path::new("receipt.json"))
    );
}

/// Oracle: the public CLI accepts a complete share request without a redundant
/// --share flag, including QR output. No new symbols are needed for the red test.
#[test]
fn test_top_level_share_accepts_ticket_request() {
    let node = "01".repeat(32);
    let parsed = try_parse_on_big_stack([
        "id",
        "share",
        &node,
        "--admin-token",
        "test-admin-secret",
        "--name",
        "Friend",
        "--world",
        "garden",
        "--qr-svg",
        "invite.svg",
    ]);
    assert!(
        parsed.is_ok(),
        "id share must accept a ticket request; parser returned: {parsed:?}"
    );
}

/// Oracle: share is exactly the existing invite request with share enabled;
/// omitted limits stay unset so the handler retains its one-use/expiry defaults.
#[test]
fn test_top_level_share_adapter_defaults_and_redacted_debug() {
    let node = "01".repeat(32);
    let cli = parse_on_big_stack([
        "id",
        "share",
        &node,
        "--admin-token",
        "test-admin-secret",
        "--name",
        "Friend",
        "--world",
        "garden",
    ]);
    let debug = format!("{cli:?}");
    assert!(
        !debug.contains("test-admin-secret"),
        "admin token leaked: {debug}"
    );
    assert!(debug.contains("<redacted>"));
    let Some(Command::Share(args)) = cli.command else {
        panic!("expected share command");
    };
    let args = args.into_world_invite();
    assert!(args.share);
    assert_eq!(args.node, node);
    assert_eq!(args.name, "Friend");
    assert_eq!(args.admin_token, "test-admin-secret");
    assert_eq!(args.world.as_deref(), Some("garden"));
    assert!(args.role.is_none() && args.expires_in.is_none() && args.uses.is_none());
    assert!(args.addrs.is_empty() && !args.no_relay && args.qr_svg.is_none());
}

/// Oracle: all supported caller options survive unchanged; the legacy invite
/// parser independently specifies the same request, except for intrinsic share.
#[test]
fn test_top_level_share_preserves_invite_options() {
    let node = "01".repeat(32);
    let options = [
        &node,
        "--admin-token",
        "test-admin-secret",
        "--name",
        "Friend",
        "--world",
        "garden",
        "--role",
        "observer",
        "--expires-in",
        "12h",
        "--uses",
        "3",
        "--addr",
        "127.0.0.1:17001",
        "--addr",
        "[::1]:17002",
        "--no-relay",
        "--qr-svg",
        "invite.svg",
    ];
    let cli = parse_on_big_stack(["id", "share"].into_iter().chain(options.iter().copied()));
    let Some(Command::Share(args)) = cli.command else {
        panic!("expected share command");
    };
    let share = args.into_world_invite();
    let cli = parse_on_big_stack(
        ["id", "world", "invite", "--share"]
            .into_iter()
            .chain(options.iter().copied()),
    );
    let Some(Command::World(command)) = cli.command else {
        panic!("expected world command");
    };
    let WorldCommand::Invite(invite) = *command else {
        panic!("expected invite command");
    };
    assert_eq!(share.node, invite.node);
    assert_eq!(share.admin_token, invite.admin_token);
    assert_eq!(share.name, invite.name);
    assert_eq!(share.world, invite.world);
    assert_eq!(share.role, invite.role);
    assert_eq!(share.expires_in, Some(43_200));
    assert_eq!(share.expires_in, invite.expires_in);
    assert_eq!(share.uses, Some(3));
    assert_eq!(share.uses, invite.uses);
    assert_eq!(share.addrs, invite.addrs);
    assert_eq!(share.addrs.len(), 2);
    assert!(share.no_relay && invite.no_relay && share.share && invite.share);
    assert_eq!(share.qr_svg, invite.qr_svg);
    assert_eq!(
        share.qr_svg.as_deref(),
        Some(std::path::Path::new("invite.svg"))
    );
}

/// Oracle: required identities cannot be omitted, repeated or overridden, and
/// unsupported raw-capability, release and transport switches fail in Clap.
#[test]
fn test_top_level_share_rejects_incomplete_and_conflicting_requests() {
    let node = "01".repeat(32);
    let required = [
        &node,
        "--admin-token",
        "test-admin-secret",
        "--name",
        "Friend",
        "--world",
        "garden",
    ];
    // The admin token intentionally supports an environment source; do not mutate
    // process-global environment in a threaded unit suite to test its absence.
    for omitted in [0..1, 3..5, 5..7] {
        let args = required
            .iter()
            .enumerate()
            .filter(|(index, _)| !omitted.contains(index))
            .map(|(_, value)| *value);
        let error = try_parse_on_big_stack(["id", "share"].into_iter().chain(args))
            .expect_err("missing required share inputs must fail");
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }
    for flag in [
        "--capability",
        "--invitation",
        "--module-hash",
        "--release-identity",
        "--via",
        "--ssh-host-key",
        "--unknown",
    ] {
        let error = try_parse_on_big_stack(
            ["id", "share"]
                .into_iter()
                .chain(required.iter().copied())
                .chain([flag, "override"]),
        )
        .expect_err("unknown identity/transport arguments must fail");
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::UnknownArgument,
            "{flag}"
        );
    }
    for extra in [
        vec!["--world", "elsewhere"],
        vec!["extra-node"],
        vec!["--share"],
    ] {
        assert!(
            try_parse_on_big_stack(
                ["id", "share"]
                    .into_iter()
                    .chain(required.iter().copied())
                    .chain(extra),
            )
            .is_err(),
            "conflicting or redundant inputs must fail"
        );
    }
    assert!(
        try_parse_on_big_stack(
            ["id", "share"]
                .into_iter()
                .chain(required.iter().copied())
                .chain(["--role", "admin"]),
        )
        .is_err(),
        "unknown role must fail"
    );
}

proptest::proptest! {
    /// Oracle: share cannot be disabled by any supported limit/address option;
    /// adapting a request preserves caller inputs and never invents limits.
    #[test]
    fn test_share_adapter_preserves_limits(
        expires_in in proptest::option::of(1u64..=2_592_000),
        uses in proptest::option::of(1u32..=u32::MAX),
        no_relay in proptest::bool::ANY,
        port in 1u16..=u16::MAX,
    ) {
        let addrs = vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))];
        let args = ShareTicketArgs {
            node: "01".repeat(32), admin_token: "test-admin-secret".to_owned(),
            name: "Friend".to_owned(), world: "garden".to_owned(), role: None,
            expires_in, uses, no_relay, addrs: addrs.clone(), qr_svg: None,
        }.into_world_invite();
        proptest::prop_assert!(args.share);
        proptest::prop_assert_eq!(args.expires_in, expires_in);
        proptest::prop_assert_eq!(args.uses, uses);
        proptest::prop_assert_eq!(args.no_relay, no_relay);
        proptest::prop_assert_eq!(args.addrs, addrs);
        proptest::prop_assert_eq!(args.world.as_deref(), Some("garden"));
    }
}

/// Oracle: admin authorization remains required and uses the same hidden
/// environment source as the existing invite command, without global env mutation.
#[test]
fn test_top_level_share_admin_environment_contract() {
    on_big_stack(|| {
        let command = Cli::command();
        let share = command.find_subcommand("share").unwrap();
        let admin = share
            .get_arguments()
            .find(|arg| arg.get_id() == "admin_token")
            .unwrap();
        assert!(admin.is_required_set());
        assert_eq!(
            admin.get_env(),
            Some(std::ffi::OsStr::new("ID_WORLD_ADMIN_TOKEN"))
        );
        assert!(admin.is_hide_env_values_set());
        let world = share
            .get_arguments()
            .find(|arg| arg.get_id() == "world")
            .unwrap();
        assert!(world.is_required_set() && world.get_env().is_none());
    });
}

/// Oracle: the existing world invite keeps raw-capability mode by default;
/// only the new surface makes share intrinsic.
#[test]
fn test_legacy_world_invite_keeps_raw_default() {
    let cli = parse_on_big_stack([
        "id",
        "world",
        "invite",
        "node",
        "--admin-token",
        "test-admin-secret",
        "--name",
        "Friend",
    ]);
    let Some(Command::World(command)) = cli.command else {
        panic!("expected world command");
    };
    let WorldCommand::Invite(args) = *command else {
        panic!("expected invite command");
    };
    assert!(!args.share && args.uses.is_none());
}

/// Oracle: command counts in the book come from Clap's live command tree,
/// excluding generated help commands and the web-only `login serve` leaf.
/// This normalizes to the book's non-web profile under either feature set.
#[test]
fn test_book_command_counts_match_live_clap() {
    fn leaves(command: &clap::Command) -> usize {
        let children: Vec<_> = command
            .get_subcommands()
            .filter(|child| child.get_name() != "help")
            .filter(|child| !(command.get_name() == "login" && child.get_name() == "serve"))
            .collect();
        if children.is_empty() {
            1
        } else {
            children.into_iter().map(leaves).sum()
        }
    }
    let (top, leaf) = on_big_stack(|| {
        let command = Cli::command();
        (
            command
                .get_subcommands()
                .filter(|child| child.get_name() != "help")
                .count(),
            leaves(&command),
        )
    });
    println!("live Clap counts: {top} top-level commands and {leaf} leaf commands");
    let expected = format!("{top} top-level commands and {leaf} leaf commands");
    for (path, content) in [
        (
            "reference/cli.md",
            include_str!("../../../../book/reference/cli.md"),
        ),
        (
            "concepts/architecture.md",
            include_str!("../../../../book/concepts/architecture.md"),
        ),
        (
            "concepts/shells.md",
            include_str!("../../../../book/concepts/shells.md"),
        ),
        ("index.md", include_str!("../../../../book/index.md")),
        (
            "getting-started/shape.md",
            include_str!("../../../../book/getting-started/shape.md"),
        ),
    ] {
        assert!(
            content
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .contains(&expected),
            "{path}: expected live Clap counts: {expected}"
        );
    }
}

/// Oracle: every supported connection/UX option survives the world-join adapter.
#[test]
fn test_top_level_join_accepts_connection_options() {
    let cli = parse_on_big_stack([
        "id",
        "join",
        "id://ticket/IFBEGRCFIZDUQSKK",
        "--addr",
        "127.0.0.1:17001",
        "--addr",
        "[::1]:17002",
        "--no-relay",
        "--after",
        "7",
        "--command-mode",
        "--json",
        "--receipt",
        "receipt.json",
    ]);
    match cli.command {
        Some(Command::Join(args)) => {
            let args = args.into_world_join();
            assert_eq!(
                args.addrs,
                vec![
                    "127.0.0.1:17001".parse::<std::net::SocketAddr>().unwrap(),
                    "[::1]:17002".parse::<std::net::SocketAddr>().unwrap(),
                ]
            );
            assert!(args.no_relay && args.command_mode && args.json);
            assert_eq!(args.after, Some(7));
            assert_eq!(
                args.receipt.as_deref(),
                Some(std::path::Path::new("receipt.json"))
            );
        }
        other => panic!("unexpected: {other:?}"),
    }
    assert!(
        try_parse_on_big_stack(["id", "join", "id://ticket/IFBEGRCFIZDUQSKK", "--json"]).is_err(),
        "--json without --command-mode must be a clap error"
    );
}

#[test]
fn test_cli_parse_serve_journal_gossip() {
    let journal = "ab".repeat(32);
    match parse_on_big_stack([
        "id",
        "serve",
        "--journal-gossip-store",
        "/journals.redb",
        "--journal-gossip-journal",
        journal.as_str(),
        "--journal-gossip-journal",
        journal.as_str(),
    ])
    .command
    {
        Some(Command::Serve(args)) => {
            assert_eq!(
                args.journal_gossip_store.as_deref(),
                Some(std::path::Path::new("/journals.redb"))
            );
            assert_eq!(args.journal_gossip_journals.len(), 2);
        }
        _ => panic!("Expected Serve command"),
    }
    assert!(
        try_parse_on_big_stack(["id", "serve", "--journal-gossip-store", "/journals.redb"])
            .is_err(),
        "a gossip store needs at least one journal"
    );
    assert!(
        try_parse_on_big_stack(["id", "serve", "--journal-gossip-journal", journal.as_str()])
            .is_err(),
        "a gossiped journal needs a store"
    );
}
