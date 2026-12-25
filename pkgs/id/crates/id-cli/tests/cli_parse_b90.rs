#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use clap::Parser;
use id_cli::{Cli, Command, to_absolute};

#[test]
fn cli_parses_no_subcommand_and_rejects_unknown_flags() {
    // The error path (unknown flag) also needs the big stack: clap's
    // suggestion generation walks this CLI's whole command tree.
    let (bare_ok, unknown_flag_err) = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let bare = Cli::try_parse_from(["id"]).unwrap();
            (
                bare.command.is_none(),
                Cli::try_parse_from(["id", "--definitely-not-a-real-flag"]).is_err(),
            )
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(bare_ok);
    assert!(unknown_flag_err);
}

#[test]
fn cli_parses_list_and_key_subcommands() {
    // `id key` no longer has a `show` subcommand: its subcommands are
    // export / import / export-seed / import-seed (cli/mod.rs KeyCommand).
    // Parsing this CLI needs a big stack — production's own parse tests
    // spawn a 32 MiB-stack thread (cli/tests.rs TEST_PARSE_STACK_BYTES);
    // do the same here.
    let parsed = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| Cli::try_parse_from(["id", "key", "export-seed"]).unwrap())
        .unwrap()
        .join()
        .unwrap();
    assert!(matches!(parsed.command, Some(Command::Key { .. })));
}

#[test]
fn to_absolute_resolves_relative_and_preserves_absolute_paths() {
    let rel = PathBuf::from("Cargo.toml");
    let abs = to_absolute(&rel).unwrap();
    assert!(abs.is_absolute());
    assert!(abs.ends_with("Cargo.toml"));

    let dir = tempfile::tempdir().unwrap();
    let already_abs = dir.path().to_path_buf();
    assert_eq!(to_absolute(&already_abs).unwrap(), already_abs);
}
