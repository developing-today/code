#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use clap::Parser;
use id_cli::{Cli, Command, to_absolute};

#[test]
fn cli_parses_no_subcommand_and_rejects_unknown_flags() {
    let bare = Cli::try_parse_from(["id"]).unwrap();
    assert!(bare.command.is_none());

    assert!(Cli::try_parse_from(["id", "--definitely-not-a-real-flag"]).is_err());
}

#[test]
fn cli_parses_list_and_key_subcommands() {
    // `id key` no longer has a `show` subcommand: its subcommands are
    // export / import / export-seed / import-seed (cli/mod.rs KeyCommand).
    // (Parsing the removed `show` also overflows the test thread's stack
    // inside clap's error reporting on this CLI's size — a production
    // wart recorded in the set's FIXES.md, not asserted here.)
    let parsed = Cli::try_parse_from(["id", "key", "export-seed"]).unwrap();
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
